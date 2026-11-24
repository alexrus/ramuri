//! Terminal output over a Tauri channel.

use branchkite_core::OutputSink;
use tauri::ipc::{Channel, Response};

/// Header of a resync message: no real offset is `u64::MAX`.
pub const RESYNC_OFFSET: u64 = u64::MAX;

/// Sends frames to the UI: 8-byte little-endian offset, then the bytes.
pub struct ChannelSink(pub Channel<Response>);

/// `offset` as 8 little-endian bytes followed by `bytes`.
pub fn with_header(offset: u64, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

impl OutputSink for ChannelSink {
    fn frame(&self, offset: u64, bytes: &[u8]) -> bool {
        self.0
            .send(Response::new(with_header(offset, bytes)))
            .is_ok()
    }

    fn resync(&self) {
        let _ = self.0.send(Response::new(with_header(RESYNC_OFFSET, &[])));
    }
}

/// Only web links open from a terminal.
pub fn is_web_link(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_is_little_endian_offset() {
        assert_eq!(with_header(1, b"ab"), [1, 0, 0, 0, 0, 0, 0, 0, b'a', b'b']);
        assert_eq!(with_header(RESYNC_OFFSET, &[]), [0xff; 8]);
    }

    #[test]
    fn web_links_only() {
        assert!(is_web_link("https://example.com"));
        assert!(is_web_link("HTTP://example.com"));
        assert!(!is_web_link("file:///etc/passwd"));
        assert!(!is_web_link("javascript:alert(1)"));
        assert!(!is_web_link("http:/x"));
        assert!(!is_web_link(""));
    }
}
