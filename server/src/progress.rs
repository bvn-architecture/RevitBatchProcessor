//! Reads script progress out of the console output of `BatchRvt.exe`.
//!
//! A script reports progress by printing a line which ends in `label: 3 of 12`, optionally
//! followed by `in <time>`. This is what duHast's `ProgressRBPConsole` prints.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use crate::report::Progress;

pub fn parse(line: &str) -> Option<Progress> {
    let line = line.trim_end();
    // Text before the last " of " holds the count; text after it starts with the total.
    let (before, after) = line.rsplit_once(" of ")?;
    let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (total, rest) = after.split_at(digits);
    if !(rest.is_empty() || rest.starts_with(" in ")) {
        return None;
    }
    let (label, current) = before.rsplit_once(": ")?;
    let current: u64 = current.trim().parse().ok()?;
    let total: u64 = total.parse().ok()?;
    if total == 0 || current > total {
        return None;
    }
    // Drop the time stamp and the "- " which BatchRvt puts before script output.
    let label = label.rsplit("- ").next().unwrap_or(label);
    let label = label.rsplit(" : ").next().unwrap_or(label).trim();
    Some(Progress {
        label: (!label.is_empty() && label != "None").then(|| label.to_string()),
        current,
        total,
    })
}

/// Follows a growing log file.
pub struct Tail {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
}

impl Tail {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// The newest progress among the lines added since the last call.
    pub fn latest(&mut self) -> Option<Progress> {
        let mut file = File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(self.offset)).ok()?;
        let read = file.read_to_end(&mut self.partial).ok()?;
        self.offset += read as u64;
        let end = self.partial.iter().rposition(|&b| b == b'\n')? + 1;
        let complete: Vec<u8> = self.partial.drain(..end).collect();
        String::from_utf8_lossy(&complete)
            .lines()
            .rev()
            .find_map(parse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Option<(Option<String>, u64, u64)> {
        parse(line).map(|p| (p.label, p.current, p.total))
    }

    #[test]
    fn reads_duhast_progress_lines() {
        assert_eq!(
            parsed("12:00:01 : \t- Purging families: 3 of 12 in 00:00:01\r"),
            Some((Some("Purging families".into()), 3, 12))
        );
        assert_eq!(parsed("None: 2 of 2"), Some((None, 2, 2)));
    }

    #[test]
    fn ignores_other_output() {
        for line in [
            "Processing file (1 of 1): C:\\models\\a.rvt",
            "Processing Revit file (1 of 1) in Revit 2026 session.",
            "Found: 3 of the walls",
            "Level: 5 of 2",
            "Done",
        ] {
            assert_eq!(parsed(line), None, "{line}");
        }
    }
}
