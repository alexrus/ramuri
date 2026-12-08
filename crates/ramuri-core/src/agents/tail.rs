//! Incremental reader for append-only JSONL transcripts. Reads only the bytes
//! added since the last call and hands out complete lines.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Result of [`TailReader::read_new`].
#[derive(Debug, PartialEq, Eq)]
pub enum TailRead {
    /// Complete new lines (no line terminator, empty lines skipped).
    Lines(Vec<String>),
    /// The file got shorter than the read offset; the caller starts over.
    Truncated,
}

pub struct TailReader {
    path: PathBuf,
    /// File position of the first byte not yet read from disk.
    offset: u64,
    /// Bytes after the last newline seen so far (an incomplete line).
    partial: Vec<u8>,
    /// Still inside a line whose start was not read; drop up to its newline.
    skip_to_newline: bool,
    /// `open` started at `len - window`: the start of the file was not read.
    mid_file: bool,
}

impl TailReader {
    /// First read. Files over `full_limit` bytes start at `len - window`
    /// and drop the first line when it is only partly inside the window.
    pub fn open(
        path: &Path,
        full_limit: u64,
        window: u64,
    ) -> io::Result<(TailReader, Vec<String>)> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let mut reader = TailReader {
            path: path.to_path_buf(),
            offset: 0,
            partial: Vec::new(),
            skip_to_newline: false,
            mid_file: false,
        };
        if len > full_limit && window < len {
            let start = len - window;
            // Look one byte back: a window starting on a line start keeps its first line.
            file.seek(SeekFrom::Start(start - 1))?;
            let mut prev = [0u8; 1];
            file.read_exact(&mut prev)?;
            reader.skip_to_newline = prev[0] != b'\n';
            reader.offset = start;
            reader.mid_file = true;
        } else {
            file.seek(SeekFrom::Start(0))?;
        }
        let lines = reader.consume(&mut file, len)?;
        Ok((reader, lines))
    }

    /// `open` skipped the start of the file (read only the tail window).
    pub fn started_mid_file(&self) -> bool {
        self.mid_file
    }

    /// Complete new lines since the last read.
    pub fn read_new(&mut self) -> io::Result<TailRead> {
        let mut file = File::open(&self.path)?;
        let len = file.metadata()?.len();
        if len < self.offset {
            return Ok(TailRead::Truncated);
        }
        file.seek(SeekFrom::Start(self.offset))?;
        Ok(TailRead::Lines(self.consume(&mut file, len)?))
    }

    /// Reads from the file's current position up to `len`, returns finished lines.
    fn consume(&mut self, file: &mut File, len: u64) -> io::Result<Vec<String>> {
        let mut fresh = Vec::new();
        file.take(len.saturating_sub(self.offset))
            .read_to_end(&mut fresh)?;
        self.offset += fresh.len() as u64;

        if self.skip_to_newline {
            match fresh.iter().position(|b| *b == b'\n') {
                Some(i) => {
                    fresh.drain(..=i);
                    self.skip_to_newline = false;
                }
                None => return Ok(Vec::new()),
            }
        }

        let Some(last_nl) = fresh.iter().rposition(|b| *b == b'\n') else {
            self.partial.extend_from_slice(&fresh);
            return Ok(Vec::new());
        };
        let rest = fresh.split_off(last_nl + 1);
        let mut complete = std::mem::take(&mut self.partial);
        complete.extend_from_slice(&fresh);
        self.partial = rest;

        Ok(complete
            .split(|b| *b == b'\n')
            .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
            .filter(|l| !l.is_empty())
            .map(|l| String::from_utf8_lossy(l).into_owned())
            .collect())
    }
}
