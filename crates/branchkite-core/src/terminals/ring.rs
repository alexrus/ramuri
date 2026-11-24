//! Bounded byte buffer with absolute stream offsets.

use std::collections::VecDeque;

use super::TerminalBuffer;

/// Keeps the newest `capacity` bytes of a stream; `start()` is the stream
/// offset of the oldest kept byte.
pub struct RingBuffer {
    capacity: usize,
    start: u64,
    data: VecDeque<u8>,
}

impl RingBuffer {
    pub fn new(capacity: usize) -> Self {
        RingBuffer {
            capacity,
            start: 0,
            data: VecDeque::new(),
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        let bytes = if bytes.len() > self.capacity {
            // The cut prefix still counts towards the stream offset.
            let cut = bytes.len() - self.capacity;
            self.start += self.data.len() as u64 + cut as u64;
            self.data.clear();
            &bytes[cut..]
        } else {
            bytes
        };
        let total = self.data.len() + bytes.len();
        if total > self.capacity {
            let drop = total - self.capacity;
            self.data.drain(..drop);
            self.start += drop as u64;
        }
        self.data.extend(bytes);
    }

    pub fn snapshot(&self) -> TerminalBuffer {
        TerminalBuffer {
            offset: self.start,
            bytes: self.data.iter().copied().collect(),
        }
    }

    /// Offset of the oldest kept byte.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// Offset one past the newest byte.
    pub fn end(&self) -> u64 {
        self.start + self.data.len() as u64
    }

    /// Bytes from `offset` to the end; `None` when `offset` was already
    /// dropped. An offset past the end yields an empty vec.
    pub fn slice_from(&self, offset: u64) -> Option<Vec<u8>> {
        self.slice(offset, usize::MAX)
    }

    /// At most `max_len` bytes from `offset`; same rules as `slice_from`.
    pub fn slice(&self, offset: u64, max_len: usize) -> Option<Vec<u8>> {
        if offset < self.start {
            return None;
        }
        let from = (offset - self.start).min(self.data.len() as u64) as usize;
        let to = from + (self.data.len() - from).min(max_len);
        Some(self.data.range(from..to).copied().collect())
    }

    /// Empties the buffer; offsets keep counting.
    pub fn clear(&mut self) {
        self.start = self.end();
        self.data.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MIB: usize = 1024 * 1024;

    #[test]
    fn ring_drops_oldest_over_capacity() {
        let mut r = RingBuffer::new(2 * MIB);
        let data: Vec<u8> = (0..3 * MIB).map(|i| (i % 251) as u8).collect();
        r.push(&data);
        let s = r.snapshot();
        assert_eq!(s.offset, MIB as u64);
        assert_eq!(s.bytes.len(), 2 * MIB);
        assert_eq!(s.bytes[0], data[MIB]);
    }

    #[test]
    fn ring_clear_keeps_offset() {
        let mut r = RingBuffer::new(64);
        r.push(&[1; 10]);
        r.clear();
        assert_eq!(
            r.snapshot(),
            TerminalBuffer {
                offset: 10,
                bytes: vec![]
            }
        );
        assert_eq!(r.end(), 10);
    }

    #[test]
    fn ring_slice_from_dropped_is_none() {
        let mut r = RingBuffer::new(8);
        r.push(&[7; 20]);
        assert_eq!(r.start(), 12);
        assert!(r.slice_from(0).is_none());
        assert_eq!(r.slice_from(r.end()).unwrap().len(), 0);
        assert_eq!(r.slice_from(18).unwrap(), vec![7, 7]);
    }

    #[test]
    fn ring_slice_caps_length() {
        let mut r = RingBuffer::new(8);
        r.push(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(r.slice(3, 2).unwrap(), vec![4, 5]);
        assert_eq!(r.slice(9, 5).unwrap(), vec![10]);
        assert!(r.slice(1, 1).is_none());
    }
}
