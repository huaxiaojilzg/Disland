//! Read-only local adapter. Windows may defer mtime updates while another
//! process holds the log open, so query lengths through fresh file handles.
use crate::diagnostics::{Issue, Records, Report};
use crate::events::{self, Session, Timeline};
use crate::model::{Health, Task};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const FIRST_TAIL: u64 = 128 * 1024;
const MAX_RECORD: u64 = 2 * 1024 * 1024;

pub struct Source {
    root: PathBuf,
    index: Names,
    files: HashMap<PathBuf, Log>,
}

pub struct Scan {
    pub health: Health,
    pub tasks: Vec<Task>,
    pub report: Report,
}

#[derive(Default)]
struct Names {
    records: Records,
    values: HashMap<String, String>,
    duplicates: HashSet<String>,
    stamp: Option<Stamp>,
}

#[derive(Default)]
struct Log {
    stamp: Option<Stamp>,
    boundary: u64,
    // Revisit the final half-written line when more data arrives.
    offset: u64,
    thread: Option<String>,
    timeline: Timeline,
    skipped: bool,
    unfinished: bool,
}

// Truncating and rewriting a Windows file can keep its creation time even
// when the new length exceeds the old length. Compare a small sample at the
// old end before resuming. Only a transient checksum stays in memory.
fn boundary(file: &mut File, end: u64) -> io::Result<u64> {
    let mut bytes = [0u8; 256];
    let n = end.min(bytes.len() as u64) as usize;
    file.seek(SeekFrom::Start(end - n as u64))?;
    file.read_exact(&mut bytes[..n])?;
    let mut hash = DefaultHasher::new();
    hash.write(&bytes[..n]);
    Ok(hash.finish())
}

#[derive(PartialEq, Eq)]
struct Stamp {
    length: u64,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn for_file(file: &File) -> io::Result<Self> {
        let info = file.metadata()?;
        Ok(Self {
            length: info.len(),
            created: info.created().ok(),
            modified: info.modified().ok(),
        })
    }
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

/// Read only complete records from the file length observed at the start of
/// this scan. A single inline image or tool result cannot grow the buffer forever.
fn records(
    file: &mut File,
    start: u64,
    end: u64,
    mut use_line: impl FnMut(&[u8]),
) -> io::Result<(u64, usize)> {
    let mut oversized = 0;
    file.seek(SeekFrom::Start(start))?;
    let mut reader = BufReader::with_capacity(64 * 1024, file.take(end.saturating_sub(start)));
    let mut offset = start;
    let mut line = Vec::new();
    while offset < end {
        line.clear();
        let n = reader
            .by_ref()
            .take(MAX_RECORD)
            .read_until(b'\n', &mut line)? as u64;
        if line.last() == Some(&b'\n') {
            use_line(&line);
            offset += n;
        } else if n == MAX_RECORD {
            // Skip the rest in bounded memory, retaining our checkpoint if
            // the writer hasn't terminated the large record yet.
            let skipped = reader.skip_until(b'\n')? as u64;
            if offset + n + skipped >= end {
                file.seek(SeekFrom::Start(end - 1))?;
                let mut b = [0];
                file.read_exact(&mut b)?;
                return Ok(if b[0] == b'\n' {
                    (end, oversized + 1)
                } else {
                    (offset, oversized)
                });
            }
            oversized += 1;
            offset += n + skipped;
        } else {
            break;
        }
    }
    Ok((offset, oversized))
}

impl Names {
    fn refresh(&mut self, path: &Path) -> io::Result<()> {
        let info = match fs::symlink_metadata(path) {
            Ok(info) => info,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                *self = Self::default();
                return Ok(());
            }
            Err(e) => return Err(e),
        };
        if !info.is_file() || is_link(&info) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut file = File::open(path)?;
        let stamp = Stamp::for_file(&file)?;
        if self.stamp.as_ref() != Some(&stamp) {
            let mut values = HashMap::new();
            let mut stats = Records::default();
            let (end, oversized) = records(&mut file, 0, stamp.length, |line| {
                if let Some((id, name)) = events::name(line) {
                    values.insert(id, name);
                } else {
                    stats.malformed += 1;
                }
            })?;
            stats.oversized = oversized;
            stats.unfinished = usize::from(end < stamp.length);
            // Count final names per thread, not historical rename records.
            let mut seen = HashSet::new();
            self.duplicates = values
                .values()
                .filter(|name| !seen.insert(*name))
                .cloned()
                .collect();
            self.records = stats;
            self.values = values;
            self.stamp = Some(stamp);
        }
        Ok(())
    }
}

impl Log {
    fn refresh(&mut self, path: &Path, baseline: u64) -> io::Result<()> {
        let mut file = File::open(path)?;
        let stamp = Stamp::for_file(&file)?;
        if self.stamp.as_ref() == Some(&stamp) {
            return Ok(());
        }
        let appending = match &self.stamp {
            Some(old) if stamp.created == old.created && stamp.length > old.length => {
                boundary(&mut file, old.length)? == self.boundary
            }
            _ => false,
        };
        let next_boundary = boundary(&mut file, stamp.length)?;
        if !appending {
            file.rewind()?;
            let mut header = Vec::new();
            BufReader::new((&mut file).take(MAX_RECORD)).read_until(b'\n', &mut header)?;
            if header.last() != Some(&b'\n') {
                if stamp.length >= MAX_RECORD || self.thread.is_some() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                self.unfinished = stamp.length > 0;
                return Ok(());
            }
            match events::session(&header) {
                Session::Skip => {
                    *self = Self {
                        skipped: true,
                        ..Self::default()
                    }
                }
                Session::Unknown => return Err(io::ErrorKind::InvalidData.into()),
                Session::User(thread) => {
                    let (timeline, offset) = read_tail(&mut file, stamp.length, baseline)?;
                    *self = Self {
                        thread: Some(thread),
                        timeline,
                        offset,
                        ..Self::default()
                    };
                }
            }
        } else if !self.skipped {
            let (offset, oversized) = records(&mut file, self.offset, stamp.length, |line| {
                self.timeline.accept(line, baseline);
            })?;
            self.timeline.records.oversized += oversized;
            self.offset = offset;
        }
        self.unfinished = !self.skipped && self.offset < stamp.length;
        self.boundary = next_boundary;
        self.stamp = Some(stamp);
        Ok(())
    }
}

// Align a tail window to a record boundary. If the first record extends
// farther back than the limit, include enough of it for records() to count
// it as oversized instead of silently discarding a leading fragment.
fn align_tail(file: &mut File, end: u64) -> io::Result<u64> {
    let limit = end.saturating_sub(MAX_RECORD);
    let mut pos = end;
    let mut block = [0_u8; 8192];
    while pos > limit {
        let size = (pos - limit).min(block.len() as u64) as usize;
        pos -= size as u64;
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut block[..size])?;
        if let Some(index) = block[..size].iter().rposition(|b| *b == b'\n') {
            return Ok(pos + index as u64 + 1);
        }
    }
    Ok(limit)
}

fn read_tail(file: &mut File, length: u64, baseline: u64) -> io::Result<(Timeline, u64)> {
    let mut window = FIRST_TAIL;
    loop {
        let start = align_tail(file, length.saturating_sub(window))?;
        let mut timeline = Timeline::default();
        let (offset, oversized) = records(file, start, length, |line| {
            timeline.accept(line, baseline);
        })?;
        timeline.records.oversized = oversized;
        if start == 0 || timeline.reached_history {
            return Ok((timeline, offset));
        }
        window = window.saturating_mul(2);
    }
}

fn discover(dir: &Path, depth: usize, paths: &mut HashSet<PathBuf>) -> io::Result<()> {
    if is_link(&fs::symlink_metadata(dir)?) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let info = entry.metadata()?;
        if is_link(&info) {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if depth < 3 && info.is_dir() && name.bytes().all(|c| c.is_ascii_digit()) {
            discover(&entry.path(), depth + 1, paths)?;
        } else if info.is_file() && name.starts_with("rollout-") && name.ends_with(".jsonl") {
            paths.insert(entry.path());
        }
    }
    Ok(())
}

impl Source {
    pub fn unique_index_title(&self, thread: &str, title: &str) -> bool {
        !title.is_empty()
            && self.index.records == Records::default()
            && self
                .index
                .values
                .get(thread)
                .is_some_and(|name| name == title)
            && !self.index.duplicates.contains(title)
    }

    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            files: HashMap::new(),
            index: Names::default(),
        }
    }

    pub fn invalidate(&mut self) {
        for log in self.files.values_mut() {
            log.stamp = None;
        }
        self.index = Names::default();
    }

    pub fn scan(&mut self, baseline: u64) -> io::Result<Scan> {
        let mut paths = HashSet::new();
        discover(&self.root.join("sessions"), 0, &mut paths)?;
        let mut report = Report::default();
        match self.index.refresh(&self.root.join("session_index.jsonl")) {
            Err(error) => {
                self.index = Names::default();
                report.index = Some(Issue::from(&error));
            }
            Ok(()) if self.index.stamp.is_none() => report.index = Some(Issue::Missing),
            Ok(()) => {
                report.records = self.index.records;
                if self.index.records.has_errors() {
                    report.index = Some(Issue::Damaged);
                }
            }
        }
        self.files.retain(|p, _| paths.contains(p));
        for path in paths {
            let log = self.files.entry(path.clone()).or_default();
            // Keep a previous observation on a sharing violation. A temporarily
            // unavailable file is not evidence of a completed turn.
            if let Err(error) = log.refresh(&path, baseline) {
                if error.kind() == io::ErrorKind::InvalidData {
                    report.records.malformed += 1;
                } else {
                    report.unreadable += 1;
                }
            }
            report.records.add(log.timeline.records);
            report.records.unfinished += usize::from(log.unfinished);
            report.logs += usize::from(!log.skipped);
        }
        let mut tasks = HashMap::new();
        for log in self.files.values() {
            let Some(thread) = log.thread.as_ref() else {
                continue;
            };
            let title = self
                .index
                .values
                .get(thread)
                .map(String::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    report.unnamed += usize::from(!log.timeline.turns.is_empty());
                    ""
                });
            for turn in &log.timeline.turns {
                let task = Task {
                    thread: thread.clone(),
                    turn: turn.id.clone(),
                    title: title.into(),
                    at: turn.at,
                    last_event: turn.last_event,
                    phase: turn.phase,
                    activity: turn.activity,
                    duration_ms: turn.duration_ms,
                };
                let entry = tasks.entry(task.id()).or_insert_with(|| task.clone());
                if (entry.at, entry.last_event, !entry.phase.unresolved())
                    < (task.at, task.last_event, !task.phase.unresolved())
                {
                    *entry = task;
                }
            }
        }
        Ok(Scan {
            report,
            health: if report.unreadable > 0
                || report.records.has_errors()
                || report.index.is_some_and(|issue| issue != Issue::Missing)
            {
                Health::Partial
            } else {
                Health::Ready
            },
            tasks: tasks.into_values().collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Phase;
    use std::io::Write;

    #[test]
    fn oversized_and_incomplete_rows_do_not_hide_later_events() {
        let mut file = tempfile::tempfile().unwrap();
        let large = vec![b'x'; MAX_RECORD as usize + 10];
        file.write_all(&large).unwrap();
        let mut lines = Vec::new();
        let mut collect = |line: &[u8]| lines.push(line.to_owned());
        let end = large.len() as u64;
        assert_eq!(records(&mut file, 0, end, &mut collect).unwrap().0, 0);
        file.write_all(b"\n").unwrap();
        assert_eq!(
            records(&mut file, 0, end + 1, &mut collect).unwrap().0,
            end + 1
        );
        file.write_all(b"ok\nlast").unwrap();
        assert_eq!(
            records(&mut file, 0, end + 8, &mut collect).unwrap().0,
            end + 4
        );
        file.write_all(b"\n").unwrap();
        assert_eq!(
            records(&mut file, end + 4, end + 9, &mut collect)
                .unwrap()
                .0,
            end + 9
        );
        assert_eq!(lines, [b"ok\n".to_vec(), b"last\n".to_vec()]);
    }

    #[test]
    fn starts_inside_a_long_record_and_expands_to_find_running_turn() {
        let mut file = tempfile::tempfile().unwrap();
        writeln!(file, r#"{{"type":"event_msg","payload":{{"type":"task_started","turn_id":"job","started_at":20}}}}"#).unwrap();
        file.write_all(&vec![b'x'; (FIRST_TAIL * 3) as usize])
            .unwrap();
        writeln!(file).unwrap();
        writeln!(file, r#"{{"type":"event_msg","payload":{{"type":"item_completed","turn_id":"job","item":{{"type":"CommandExecution"}}}}}}"#).unwrap();
        let length = file.metadata().unwrap().len();
        let (timeline, end) = read_tail(&mut file, length, 30_000).unwrap();
        assert_eq!(end, length);
        assert_eq!(timeline.turns.len(), 1);
        assert_eq!(timeline.turns[0].phase, Phase::Running);
        assert_eq!(
            timeline.turns[0].activity,
            Some(crate::model::Activity::Command)
        );
    }

    #[test]
    fn large_history_keeps_one_baseline_result_and_all_new_turns() {
        let mut file = tempfile::tempfile().unwrap();
        for i in 1..=2000 {
            writeln!(file, r#"{{"type":"event_msg","payload":{{"type":"task_complete","turn_id":"t{i}","completed_at":{i}}}}}"#).unwrap();
        }
        let length = file.metadata().unwrap().len();
        let (timeline, end) = read_tail(&mut file, length, 1_999_000).unwrap();
        assert_eq!(end, length);
        let ids: Vec<_> = timeline.turns.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["t1998", "t1999", "t2000"]);
    }
}
