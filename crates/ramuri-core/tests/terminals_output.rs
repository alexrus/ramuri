//! Terminal output path: batching, offsets, back-pressure, resync, marks.

use std::io::{PipeWriter, Write};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ramuri_core::terminals::{OutputSink, ShellMark, TerminalOutput};
use ramuri_core::{TerminalBuffer, TerminalsConfig};

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;
const WAIT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Frame(u64, Vec<u8>),
    Resync,
}

/// Records every sink call; tests wait on its condvar.
#[derive(Default)]
struct Recorder {
    events: Mutex<Vec<Event>>,
    changed: Condvar,
}

impl Recorder {
    fn events(&self) -> Vec<Event> {
        self.events.lock().unwrap().clone()
    }

    fn frames(&self) -> Vec<(u64, Vec<u8>)> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                Event::Frame(o, b) => Some((o, b)),
                Event::Resync => None,
            })
            .collect()
    }

    fn frame_bytes(&self) -> usize {
        self.frames().iter().map(|(_, b)| b.len()).sum()
    }

    /// Waits until `done` holds for the events; panics after `WAIT`.
    fn wait_until(&self, what: &str, done: impl Fn(&[Event]) -> bool) {
        let deadline = Instant::now() + WAIT;
        let mut events = self.events.lock().unwrap();
        while !done(&events) {
            let now = Instant::now();
            assert!(now < deadline, "timed out waiting for {what}");
            events = self.changed.wait_timeout(events, deadline - now).unwrap().0;
        }
    }
}

impl OutputSink for Recorder {
    fn frame(&self, offset: u64, bytes: &[u8]) -> bool {
        self.events
            .lock()
            .unwrap()
            .push(Event::Frame(offset, bytes.to_vec()));
        self.changed.notify_all();
        true
    }

    fn resync(&self) {
        self.events.lock().unwrap().push(Event::Resync);
        self.changed.notify_all();
    }
}

fn frame_total(events: &[Event]) -> usize {
    events
        .iter()
        .map(|e| match e {
            Event::Frame(_, b) => b.len(),
            Event::Resync => 0,
        })
        .sum()
}

fn start_with_marks(
    on_marks: Box<dyn Fn(Vec<ShellMark>) + Send>,
) -> (Arc<TerminalOutput>, PipeWriter) {
    let (reader, writer) = std::io::pipe().unwrap();
    let output = TerminalOutput::spawn(Box::new(reader), TerminalsConfig::default(), on_marks);
    (output, writer)
}

fn start() -> (Arc<TerminalOutput>, PipeWriter) {
    start_with_marks(Box::new(|_| {}))
}

/// Closes the pipe and checks both threads end.
fn finish(output: &TerminalOutput, writer: PipeWriter) {
    drop(writer);
    output.join();
}

fn wait_buffer_end(output: &TerminalOutput, end: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let b = output.buffer();
        if b.offset + b.bytes.len() as u64 >= end {
            return;
        }
        assert!(Instant::now() < deadline, "reader never reached {end}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[test]
fn frames_batched_by_time_and_size() {
    let (output, mut writer) = start();
    let sink = Arc::new(Recorder::default());
    assert_eq!(output.attach(sink.clone()), 0);

    let data = pattern(200 * KIB);
    writer.write_all(&data).unwrap();
    sink.wait_until("200 KiB", |e| frame_total(e) >= data.len());
    let frames = sink.frames();
    assert!(frames.iter().all(|(_, b)| b.len() <= 64 * KIB));
    assert_eq!(frames.concat_bytes(), data);

    let before = frames.len();
    let started = Instant::now();
    writer.write_all(b"x").unwrap();
    sink.wait_until("1 byte", |e| e.len() > before);
    let elapsed = started.elapsed();
    // Sent by the 16ms flush interval, not held for size; the bound leaves
    // room for CI runners, which took 84ms here.
    assert!(elapsed < Duration::from_millis(500), "took {elapsed:?}");
    assert_eq!(sink.frames()[before], (data.len() as u64, b"x".to_vec()));

    finish(&output, writer);
}

trait ConcatBytes {
    fn concat_bytes(&self) -> Vec<u8>;
}

impl ConcatBytes for Vec<(u64, Vec<u8>)> {
    fn concat_bytes(&self) -> Vec<u8> {
        self.iter().flat_map(|(_, b)| b.iter().copied()).collect()
    }
}

#[test]
fn offsets_contiguous() {
    let (output, mut writer) = start();
    writer.write_all(b"before attach").unwrap();
    wait_buffer_end(&output, 13);

    let sink = Arc::new(Recorder::default());
    let first = output.attach(sink.clone());
    assert_eq!(first, 13);

    let mut total = 0;
    for i in 0..20 {
        let chunk = pattern(1000 + i * 7919);
        writer.write_all(&chunk).unwrap();
        total += chunk.len();
        if i % 5 == 0 {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    sink.wait_until("all chunks", |e| frame_total(e) >= total);

    let frames = sink.frames();
    assert_eq!(frames[0].0, first);
    for pair in frames.windows(2) {
        assert_eq!(pair[1].0, pair[0].0 + pair[0].1.len() as u64);
    }
    assert_eq!(frame_total(&sink.events()), total);

    finish(&output, writer);
}

#[test]
fn buffer_available_without_subscriber() {
    let (output, mut writer) = start();
    writer.write_all(b"hello").unwrap();
    wait_buffer_end(&output, 5);
    assert!(output.buffer().bytes.ends_with(b"hello"));
    finish(&output, writer);
}

#[test]
fn slow_consumer_gets_resync() {
    let (output, mut writer) = start();
    let sink = Arc::new(Recorder::default());
    output.attach(sink.clone());

    let data = pattern(5 * MIB);
    // A first frame puts bytes in flight, so the pause waits for an ack
    // (with nothing in flight the core resyncs at once, tested below).
    writer.write_all(&data[..128 * KIB]).unwrap();
    sink.wait_until("first frame", |e| !e.is_empty());
    writer.write_all(&data[128 * KIB..]).unwrap();
    wait_buffer_end(&output, data.len() as u64);
    let deadline = Instant::now() + WAIT;
    while !output.is_paused() {
        assert!(Instant::now() < deadline, "never paused");
        std::thread::sleep(Duration::from_millis(1));
    }

    assert!(
        sink.frame_bytes() <= 2 * MIB + 64 * KIB,
        "{}",
        sink.frame_bytes()
    );
    let buffer = output.buffer();
    assert_eq!(buffer.bytes.len(), 2 * MIB);
    assert_eq!(buffer.bytes[..], data[3 * MIB..]);
    let resync_at = buffer.offset + buffer.bytes.len() as u64;

    assert!(!sink.events().contains(&Event::Resync));
    let (last_offset, last_bytes) = sink.frames().last().cloned().unwrap();
    let before = sink.events().len();
    output.ack(last_offset + last_bytes.len() as u64);
    sink.wait_until("resync", |e| e.len() > before);
    assert_eq!(sink.events()[before], Event::Resync);
    // The UI reloads the buffer and acks its end.
    output.ack(resync_at);

    writer.write_all(b"tail").unwrap();
    sink.wait_until("tail frame", |e| e.len() > before + 1);
    let after = &sink.events()[before..];
    assert_eq!(after[1], Event::Frame(resync_at, b"tail".to_vec()));

    std::thread::sleep(Duration::from_millis(50));
    let resyncs = sink
        .events()
        .iter()
        .filter(|e| **e == Event::Resync)
        .count();
    assert_eq!(resyncs, 1);

    finish(&output, writer);
}

#[test]
fn dropped_with_nothing_in_flight_resyncs_without_ack() {
    let (reader, mut writer) = std::io::pipe().unwrap();
    let config = TerminalsConfig {
        ring_capacity: 16,
        flush_bytes: 1000,
        flush_interval: Duration::from_millis(100),
        ..TerminalsConfig::default()
    };
    let output = TerminalOutput::spawn(Box::new(reader), config, Box::new(|_| {}));
    let sink = Arc::new(Recorder::default());
    output.attach(sink.clone());

    // Fills the 16-byte ring past the unsent offset 0 within one batch.
    writer.write_all(&pattern(100)).unwrap();
    sink.wait_until("resync", |e| !e.is_empty());
    // The UI reloads the buffer and acks its end.
    output.ack(100);
    writer.write_all(b"z").unwrap();
    sink.wait_until("frame", |e| e.len() >= 2);
    assert_eq!(
        sink.events(),
        vec![Event::Resync, Event::Frame(100, b"z".to_vec())]
    );
    assert!(!output.is_paused());

    finish(&output, writer);
}

#[test]
fn ack_beyond_sent_does_not_stall() {
    // The UI may ack bytes it loaded from `buffer()` before the flusher
    // sent them; the ack comes over IPC and must not break the flusher.
    let (output, mut writer) = start();
    let sink = Arc::new(Recorder::default());
    assert_eq!(output.attach(sink.clone()), 0);
    output.ack(1000);
    writer.write_all(b"hello").unwrap();
    sink.wait_until("hello", |e| frame_total(e) >= 5);
    writer.write_all(b"world").unwrap();
    sink.wait_until("world", |e| frame_total(e) >= 10);
    assert_eq!(sink.frames().concat_bytes(), b"helloworld");
    assert!(!sink.events().contains(&Event::Resync));
    finish(&output, writer);
}

#[test]
fn clear_empties_buffer_sends_nothing_to_shell() {
    // `TerminalOutput` holds no PTY writer, so nothing can reach the shell;
    // the clear must also produce no frame.
    let (output, mut writer) = start();
    let sink = Arc::new(Recorder::default());
    output.attach(sink.clone());
    writer.write_all(b"abc").unwrap();
    sink.wait_until("abc", |e| frame_total(e) >= 3);
    let before = sink.events();

    output.clear();
    assert_eq!(
        output.buffer(),
        TerminalBuffer {
            offset: 3,
            bytes: vec![]
        }
    );
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(sink.events(), before);

    finish(&output, writer);
}

#[test]
fn marks_reported() {
    let (tx, rx) = mpsc::channel();
    let (output, mut writer) = start_with_marks(Box::new(move |m| tx.send(m).unwrap()));
    writer.write_all(b"\x1b]133;D;2\x07").unwrap();
    assert_eq!(
        rx.recv_timeout(WAIT).unwrap(),
        vec![ShellMark::CommandEnd(Some(2))]
    );
    finish(&output, writer);
}

#[test]
fn append_goes_to_buffer_and_frames_not_marks() {
    let (tx, rx): (_, Receiver<Vec<ShellMark>>) = mpsc::channel();
    let (output, writer) = start_with_marks(Box::new(move |m| tx.send(m).unwrap()));
    let sink = Arc::new(Recorder::default());
    output.attach(sink.clone());

    output.append(b"\x1b]133;D;1\x07");
    sink.wait_until("appended frame", |e| frame_total(e) >= 9);
    assert_eq!(sink.frames()[0], (0, b"\x1b]133;D;1\x07".to_vec()));
    assert!(output.buffer().bytes.ends_with(b"\x1b]133;D;1\x07"));
    assert!(rx.recv_timeout(Duration::from_millis(50)).is_err());

    finish(&output, writer);
}

#[test]
fn eof_drains_pending_then_threads_exit() {
    let (output, mut writer) = start();
    let sink = Arc::new(Recorder::default());
    output.attach(sink.clone());
    let data = pattern(300 * KIB);
    writer.write_all(&data).unwrap();
    drop(writer);
    output.join();
    assert_eq!(sink.frames().concat_bytes(), data);
}

#[test]
fn append_after_eof_still_delivered() {
    let (output, writer) = start();
    let sink = Arc::new(Recorder::default());
    output.attach(sink.clone());
    drop(writer);
    output.join();

    output.append(b"\r\n[Process exited with 1]\r\n");
    assert_eq!(
        sink.frames(),
        vec![(0, b"\r\n[Process exited with 1]\r\n".to_vec())]
    );
}

#[test]
fn stop_ends_threads() {
    let (output, writer) = start();
    let sink = Arc::new(Recorder::default());
    output.attach(sink.clone());
    output.stop();
    output.append(b"after stop");
    finish(&output, writer);
    assert_eq!(sink.events(), vec![]);
}

#[test]
fn sink_gone_detaches() {
    struct Gone(Mutex<u32>);
    impl OutputSink for Gone {
        fn frame(&self, _: u64, _: &[u8]) -> bool {
            *self.0.lock().unwrap() += 1;
            false
        }
        fn resync(&self) {}
    }
    let (output, mut writer) = start();
    let gone = Arc::new(Gone(Mutex::new(0)));
    output.attach(gone.clone());
    writer.write_all(b"one").unwrap();
    wait_buffer_end(&output, 3);
    std::thread::sleep(Duration::from_millis(50));
    writer.write_all(b"two").unwrap();
    drop(writer);
    output.join();
    assert_eq!(*gone.0.lock().unwrap(), 1);
}

#[test]
fn join_within_gives_up_on_blocked_reader() {
    let (output, writer) = start();
    output.stop();
    let began = Instant::now();
    assert!(!output.join_within(Duration::from_millis(200)));
    assert!(began.elapsed() < Duration::from_secs(1));
    drop(writer);
    assert!(output.join_within(Duration::from_secs(2)));
}

/// Small ring and batches, so a few `append`s overflow it deterministically.
fn start_small() -> (Arc<TerminalOutput>, PipeWriter, Arc<Recorder>) {
    let (reader, writer) = std::io::pipe().unwrap();
    let config = TerminalsConfig {
        ring_capacity: 16,
        flush_bytes: 4,
        flush_interval: Duration::from_millis(1),
        ..TerminalsConfig::default()
    };
    let output = TerminalOutput::spawn(Box::new(reader), config, Box::new(|_| {}));
    let sink = Arc::new(Recorder::default());
    assert_eq!(output.attach(sink.clone()), 0);
    (output, writer, sink)
}

fn wait_paused(output: &TerminalOutput) {
    let deadline = Instant::now() + WAIT;
    while !output.is_paused() {
        assert!(Instant::now() < deadline, "never paused");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn no_frames_between_resync_and_its_ack() {
    let (output, writer, sink) = start_small();
    output.append(b"abcd");
    sink.wait_until("first frame", |e| frame_total(e) >= 4);
    // Drops the unsent bytes from the 16-byte ring while "abcd" is in flight.
    output.append(&pattern(32));
    wait_paused(&output);
    let before = sink.events().len();
    output.ack(4);
    sink.wait_until("resync", |e| e.len() > before);
    assert_eq!(sink.events()[before], Event::Resync);
    let buffer = output.buffer();
    let resync_at = buffer.offset + buffer.bytes.len() as u64;
    assert_eq!(resync_at, 36);

    // Until the UI acks its reload, nothing is sent (an older ack changes nothing).
    output.append(b"more");
    output.ack(10);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(sink.events().len(), before + 1);

    output.ack(resync_at);
    sink.wait_until("frame after resync ack", |e| e.len() > before + 1);
    assert_eq!(
        sink.events()[before + 1],
        Event::Frame(resync_at, b"more".to_vec())
    );
    assert!(!output.is_paused());

    finish(&output, writer);
}

#[test]
fn stale_ack_does_not_unpause() {
    let (output, writer, sink) = start_small();
    output.append(b"abcd");
    sink.wait_until("first frame", |e| frame_total(e) >= 4);
    output.append(b"efgh");
    sink.wait_until("second frame", |e| frame_total(e) >= 8);
    output.ack(4);
    output.append(&pattern(32));
    wait_paused(&output);

    output.ack(4);
    std::thread::sleep(Duration::from_millis(50));
    assert!(output.is_paused());
    assert!(!sink.events().contains(&Event::Resync));

    output.ack(5);
    sink.wait_until("resync", |e| e.contains(&Event::Resync));
    assert!(!output.is_paused());

    finish(&output, writer);
}

#[test]
fn clear_resets_in_flight() {
    let (output, writer, sink) = start_small();
    output.append(b"0123456789");
    sink.wait_until("first frames", |e| frame_total(e) >= 10);
    // Not acked: the clear drops those bytes from the in-flight count.
    output.clear();
    output.append(&pattern(16));
    sink.wait_until("frames after clear", |e| frame_total(e) >= 26);
    assert!(!output.is_paused());
    assert!(!sink.events().contains(&Event::Resync));

    finish(&output, writer);
}

#[test]
fn resync_ack_past_the_end_skips_to_the_end() {
    // A UI that could not reload the buffer acks `u64`-large to go on live.
    let (output, writer, sink) = start_small();
    output.append(b"abcd");
    sink.wait_until("first frame", |e| frame_total(e) >= 4);
    output.append(&pattern(32));
    wait_paused(&output);
    output.ack(4);
    sink.wait_until("resync", |e| e.contains(&Event::Resync));
    output.append(b"lost");
    output.ack(9_007_199_254_740_991);
    output.append(b"live");
    sink.wait_until("live frame", |e| matches!(e.last(), Some(Event::Frame(..))));
    let frames = sink.frames();
    let (offset, bytes) = frames.last().unwrap();
    assert!(bytes.ends_with(b"live"), "{bytes:?}");
    assert_eq!(*offset + bytes.len() as u64, 44);
    assert!(!output.is_paused());

    finish(&output, writer);
}
