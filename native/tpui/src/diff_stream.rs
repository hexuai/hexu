//! Reads the uncommitted changes of a folder from the daemon's diff stream, which sends the list
//! of files first and their lines after it. The frames are those of
//! `packages/protocol/src/binary-frames/diff.ts`.

use crate::protocol::{DiffHunk, DiffLine, ParsedDiffFile, build_release_subscription};
use std::collections::HashMap;

const BEGIN: u8 = 0x40;
const BODIES: u8 = 0x41;
const END: u8 = 0x42;
const VERSION: u8 = 1;

/// The changes of one folder, on their way from the daemon.
#[derive(Debug)]
pub struct DiffRead {
    pub request_id: String,
    pub cwd: String,
    pub ignore_whitespace: bool,
    /// The number on the frames and the subscription they come from, once the daemon has told them.
    stream: Option<(u8, String)>,
    /// The daemon starts over with a higher one when a file changes while it reads.
    revision: u64,
    pub files: Vec<ParsedDiffFile>,
    /// Where a path is in `files`.
    index: HashMap<String, usize>,
}

/// What a frame adds to what can be shown.
#[derive(Debug, PartialEq, Eq)]
pub enum DiffProgress {
    /// The files are known, their lines are not.
    Listed,
    Finished { error: Option<String> },
}

impl DiffRead {
    pub fn new(request_id: String, cwd: String, ignore_whitespace: bool) -> Self {
        Self {
            request_id,
            cwd,
            ignore_whitespace,
            stream: None,
            revision: 0,
            files: Vec::new(),
            index: HashMap::new(),
        }
    }

    pub fn started(&mut self, slot: u8, subscription_id: String) {
        self.stream = Some((slot, subscription_id));
    }

    /// The message that stops the daemon from sending more, if it has begun.
    pub fn release(&self, request_id: &str) -> Option<String> {
        let (_, subscription_id) = self.stream.as_ref()?;
        Some(build_release_subscription(request_id, subscription_id))
    }

    /// Takes a frame. One that belongs to something else is ignored.
    pub fn receive(&mut self, frame: &[u8]) -> Option<DiffProgress> {
        let &[opcode @ (BEGIN | BODIES | END), slot, version, ref rest @ ..] = frame else {
            return None;
        };
        if self.stream.as_ref().is_none_or(|(own, _)| *own != slot) {
            return None;
        }
        let progress = if version == VERSION { self.read(opcode, Reader(rest)) } else { None };
        progress.unwrap_or_else(|| {
            let error = "The daemon sent changes that cannot be read".to_owned();
            Some(DiffProgress::Finished { error: Some(error) })
        })
    }

    /// `None` for a malformed frame.
    fn read(&mut self, opcode: u8, mut frame: Reader) -> Option<Option<DiffProgress>> {
        let revision = frame.uint()?;
        if opcode == BEGIN {
            self.revision = revision;
            // The revision this one builds on, which is none for a new subscription, and the
            // commits that are compared.
            frame.uint()?;
            for _ in 0..3 {
                frame.text()?;
            }
            self.files = frame.list(Reader::entry)?;
            let paths = self.files.iter().enumerate();
            self.index = paths.map(|(i, file)| (file.path.clone(), i)).collect();
            return Some(Some(DiffProgress::Listed));
        }
        if revision != self.revision {
            return Some(None);
        }
        if opcode == BODIES {
            for (path, hunks) in frame.list(|frame| Some((frame.text()?, frame.list(Reader::hunk)?)))? {
                if let Some(&i) = self.index.get(&path) {
                    self.files[i].hunks = hunks;
                }
            }
            return Some(None);
        }
        frame.byte()?;
        let omitted = frame.list(Reader::text)?;
        let failed = frame.byte()? != 0;
        let message = frame.text()?;
        for file in &mut self.files {
            if file.is_loading() {
                file.status = None;
            }
        }
        for path in omitted {
            if let Some(&i) = self.index.get(&path) {
                self.files[i].status = Some("too_large".to_owned());
            }
        }
        Some(Some(DiffProgress::Finished { error: failed.then_some(message) }))
    }
}

/// What is left of a frame. Everything it reads is `None` past the end.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(first)
    }

    /// Seven bits a byte, the lowest first.
    fn uint(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..56).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }

    fn number(&mut self) -> Option<u32> {
        Some(u32::try_from(self.uint()?).unwrap_or(u32::MAX))
    }

    fn text(&mut self) -> Option<String> {
        let size = usize::try_from(self.uint()?).ok()?;
        let (text, rest) = self.0.split_at_checked(size)?;
        self.0 = rest;
        Some(std::str::from_utf8(text).ok()?.to_owned())
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        let count = usize::try_from(self.uint()?).ok()?;
        // Every item takes at least a byte.
        if count > self.0.len() {
            return None;
        }
        (0..count).map(|_| item(self)).collect()
    }

    fn entry(&mut self) -> Option<ParsedDiffFile> {
        let path = self.text()?;
        self.text()?; // The path before a rename.
        let change = self.byte()?;
        let is_binary = self.byte()? == 1;
        let (additions, deletions) = (self.number()?, self.number()?);
        self.byte()?; // Whether lines follow.
        Some(ParsedDiffFile {
            path,
            status: Some(if is_binary { "binary" } else { ParsedDiffFile::LOADING }.to_owned()),
            is_new: change == 0,
            is_deleted: change == 2,
            additions,
            deletions,
            is_binary,
            hunks: Vec::new(),
        })
    }

    fn hunk(&mut self) -> Option<DiffHunk> {
        let old_start = self.number()?;
        self.uint()?;
        let new_start = self.number()?;
        self.uint()?;
        Some(DiffHunk {
            header: None,
            old_start: Some(old_start),
            new_start: Some(new_start),
            lines: self.list(Self::line)?,
        })
    }

    fn line(&mut self) -> Option<DiffLine> {
        let kind = match self.byte()? & 0x7f {
            0 => "context",
            1 => "add",
            2 => "remove",
            3 => "header",
            _ => return None,
        };
        let content = self.text()?;
        // The colours of the line, which were not asked for.
        self.list(|frame| Some((frame.byte()?, frame.uint()?)))?;
        Some(DiffLine {
            kind: kind.to_owned(),
            content,
            old_line_number: None,
            new_line_number: None,
        })
    }
}

/// Frames as `encodeDiffFrame` writes them, for slot 7 and revision 300.
#[cfg(test)]
pub mod samples {
    fn bytes(hex: &str) -> Vec<u8> {
        let digits: Vec<_> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
        digits.chunks(2).map(|pair| (pair[0] * 16 + pair[1]) as u8).collect()
    }

    /// `a.rs` modified, `new.rs` added, the binary `b.png` deleted and `old` renamed to `big`.
    pub fn begin() -> Vec<u8> {
        bytes(
            "400701ac0200026162026364000404612e7273000100010101066e65772e7273000000ac020001\
             05622e706e6700020100000003626967036f6c640300090901",
        )
    }

    /// The lines of `a.rs`, one of them with colours.
    pub fn bodies() -> Vec<u8> {
        bytes("410701ac020104612e727301c80102c901020403024040000002c3a900820178010101010000")
    }

    /// Leaves out `big`.
    pub fn end() -> Vec<u8> {
        bytes("420701ac020101036269670000")
    }

    pub fn failed() -> Vec<u8> {
        bytes("420701ac02000005026e6f")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read() -> DiffRead {
        let mut read = DiffRead::new("diff-1".into(), "/w".into(), false);
        read.started(7, "sub".into());
        read
    }

    #[test]
    fn the_files_are_known_before_their_lines() {
        let mut read = read();
        assert_eq!(read.receive(&samples::begin()), Some(DiffProgress::Listed));
        let listed: Vec<_> = read
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.is_new, f.is_deleted, f.additions, f.deletions))
            .collect();
        assert_eq!(
            listed,
            [
                ("a.rs", false, false, 1, 1),
                ("new.rs", true, false, 300, 0),
                ("b.png", false, true, 0, 0),
                ("big", false, false, 9, 9),
            ]
        );
        let loading: Vec<_> = read.files.iter().map(ParsedDiffFile::is_loading).collect();
        assert_eq!(loading, [true, true, false, true]);

        assert_eq!(read.receive(&samples::bodies()), None);
        assert_eq!(read.receive(&samples::end()), Some(DiffProgress::Finished { error: None }));
        let hunk = &read.files[0].hunks[0];
        assert_eq!((hunk.old_start, hunk.new_start), (Some(200), Some(201)));
        let lines: Vec<_> = hunk.lines.iter().map(|l| (l.kind.as_str(), l.content.as_str())).collect();
        assert_eq!(lines, [("header", "@@"), ("context", "é"), ("remove", "x"), ("add", "")]);
        let status: Vec<_> = read.files.iter().map(|f| f.status.as_deref()).collect();
        assert_eq!(status, [None, None, Some("binary"), Some("too_large")]);
    }

    #[test]
    fn frames_of_something_else_are_ignored() {
        let mut early = DiffRead::new("diff-1".into(), "/w".into(), false);
        assert_eq!(early.receive(&samples::begin()), None);

        let mut read = read();
        let mut other_slot = samples::begin();
        other_slot[1] = 8;
        assert_eq!(read.receive(&other_slot), None);
        assert_eq!(read.receive(&[0x20, 7, 1, 0]), None);
        assert_eq!(read.receive(&[]), None);

        // The daemon started over before it finished the revision it had begun.
        read.receive(&samples::begin());
        read.revision += 1;
        assert_eq!(read.receive(&samples::bodies()), None);
        assert_eq!(read.receive(&samples::end()), None);
        assert!(read.files[0].hunks.is_empty() && read.files[0].is_loading());
    }

    #[test]
    fn a_broken_frame_ends_the_read_with_an_error() {
        for frame in [samples::begin(), samples::bodies(), samples::end(), samples::failed()] {
            for length in 3..frame.len() {
                let mut read = read();
                if frame[0] != BEGIN {
                    read.receive(&samples::begin());
                }
                let progress = read.receive(&frame[..length]);
                assert!(
                    matches!(progress, Some(DiffProgress::Finished { error: Some(_) })),
                    "{length} bytes of {:#x}: {progress:?}",
                    frame[0]
                );
            }
        }
        let mut newer = samples::begin();
        newer[2] = VERSION + 1;
        assert!(matches!(read().receive(&newer), Some(DiffProgress::Finished { error: Some(_) })));
        // A count that no frame of this size can hold.
        let huge = [END, 7, VERSION, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f];
        assert!(matches!(read().receive(&huge), Some(DiffProgress::Finished { error: Some(_) })));
    }
}
