//! Reading a tool's output in bounded records: lines split at CR or LF (`FFmpeg` rewrites its
//! status line with CR), each held to a fixed size with the rest of an oversized one dropped,
//! and a bounded tail of the last diagnostics with the job's paths taken out, so a chatty or
//! hostile tool can never grow memory or put a file name in the log.
//!
//! `read_bounded_records` is ported from Vidcord (<https://github.com/cyroz1/vidcord>, revision
//! `347b5ec8df62566f8f4321dcad9f2378abda9b9d`, `src-tauri/src/commands/compression.rs`), MIT
//! licence, copyright (c) 2026 cyroz1; the licence is `LICENSE-vidcord-MIT.txt` beside this
//! file. Changed in the port: the record limit is a parameter. `Tail` is Papo's, after the
//! donor's bounded diagnostic deque and its path redaction.

use std::collections::VecDeque;
use std::io::BufRead;

/// The longest record kept, in bytes; the rest of a longer one is dropped.
pub(super) const MAX_RECORD_BYTES: usize = 16 * 1024;

/// Calls `on_record` with each record of `reader` (split at CR or LF, empty ones skipped) and
/// whether it was cut at `max_record` bytes.
///
/// # Errors
/// The reader's own.
pub(super) fn read_bounded_records<R, F>(
    reader: &mut R,
    max_record: usize,
    mut on_record: F,
) -> std::io::Result<()>
where
    R: BufRead,
    F: FnMut(&[u8], bool),
{
    let mut record = Vec::with_capacity(4096.min(max_record));
    let mut truncated = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            break;
        }
        let consumed = available.len();
        // Copy whole runs between delimiters instead of pushing byte by byte.
        let mut offset = 0;
        while offset < consumed {
            let remaining = &available[offset..];
            let delimiter = remaining
                .iter()
                .position(|&byte| byte == b'\r' || byte == b'\n');
            let chunk_len = delimiter.unwrap_or(remaining.len());
            if chunk_len > 0 {
                let chunk = &remaining[..chunk_len];
                let room = max_record.saturating_sub(record.len());
                if chunk.len() <= room {
                    record.extend_from_slice(chunk);
                } else {
                    record.extend_from_slice(&chunk[..room]);
                    truncated = true;
                }
            }
            match delimiter {
                Some(position) => {
                    if !record.is_empty() || truncated {
                        on_record(&record, truncated);
                        record.clear();
                        truncated = false;
                    }
                    offset += position + 1;
                }
                None => offset = consumed,
            }
        }
        reader.consume(consumed);
    }
    if !record.is_empty() || truncated {
        on_record(&record, truncated);
    }
    Ok(())
}

/// The last diagnostics a tool wrote, at most `lines` of them and `bytes` in all, with the
/// job's own paths replaced by a placeholder.
pub(super) struct Tail {
    kept: VecDeque<String>,
    bytes: usize,
    max_lines: usize,
    max_bytes: usize,
    redact: Vec<String>,
}

impl Tail {
    pub(super) fn new(max_lines: usize, max_bytes: usize, redact: Vec<String>) -> Self {
        Self {
            kept: VecDeque::with_capacity(max_lines.min(64)),
            bytes: 0,
            max_lines,
            max_bytes,
            redact,
        }
    }

    /// Keeps `record`, dropping the oldest to stay within the bounds.
    pub(super) fn push(&mut self, record: &[u8], truncated: bool) {
        let text = String::from_utf8_lossy(record);
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let mut line = if truncated {
            format!("{text} …")
        } else {
            text.to_owned()
        };
        for path in &self.redact {
            if !path.is_empty() {
                line = line.replace(path.as_str(), "<file>");
            }
        }
        while !self.kept.is_empty()
            && (self.kept.len() >= self.max_lines
                || self.bytes.saturating_add(line.len()) > self.max_bytes)
        {
            if let Some(removed) = self.kept.pop_front() {
                self.bytes = self.bytes.saturating_sub(removed.len());
            }
        }
        if line.len() <= self.max_bytes {
            self.bytes += line.len();
            self.kept.push_back(line);
        }
    }

    /// The lines kept, oldest first.
    pub(super) fn lines(&self) -> impl Iterator<Item = &str> {
        self.kept.iter().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    //! The donor's two vectors, and the tail's bounds and redaction.

    use super::*;

    #[test]
    fn records_split_at_cr_and_lf() {
        let mut reader = std::io::Cursor::new(b"first\nsecond\r\nthird".as_slice());
        let mut records = Vec::new();
        read_bounded_records(&mut reader, MAX_RECORD_BYTES, |record, truncated| {
            records.push((record.to_vec(), truncated));
        })
        .unwrap();
        assert_eq!(
            records,
            vec![
                (b"first".to_vec(), false),
                (b"second".to_vec(), false),
                (b"third".to_vec(), false),
            ]
        );
    }

    #[test]
    fn an_oversized_record_keeps_its_head_and_drops_its_tail() {
        let mut input = vec![b'x'; MAX_RECORD_BYTES + 4096];
        input.extend_from_slice(b"\nnext\r");
        let mut reader = std::io::Cursor::new(input);
        let mut records = Vec::new();
        read_bounded_records(&mut reader, MAX_RECORD_BYTES, |record, truncated| {
            records.push((record.len(), truncated));
        })
        .unwrap();
        assert_eq!(records, vec![(MAX_RECORD_BYTES, true), (4, false)]);
    }

    #[test]
    fn the_tail_keeps_the_last_lines_within_its_bounds_and_hides_paths() {
        let mut tail = Tail::new(2, 64, vec!["/home/someone/clip.mp4".to_owned()]);
        tail.push(b"one", false);
        tail.push(b"Error opening /home/someone/clip.mp4", false);
        tail.push(b"three", true);
        let lines: Vec<&str> = tail.lines().collect();
        assert_eq!(lines, vec!["Error opening <file>", "three …"]);
        tail.push(&[b'y'; 100], false);
        assert_eq!(
            tail.lines().count(),
            0,
            "a line over the byte bound is not kept"
        );
    }
}
