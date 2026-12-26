//! Read-only local adapter. Windows may defer mtime updates while another
//! process holds the log open, so query lengths through fresh file handles.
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
}

#[derive(Default)]
struct Names {
    values: HashMap<String, String>,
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
) -> io::Result<u64> {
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
                return Ok(if b[0] == b'\n' { end } else { offset });
            }
            offset += n + skipped;
        } else {
            break;
        }
    }
    Ok(offset)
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
            records(&mut file, 0, stamp.length, |line| {
                if let Some((id, name)) = events::name(line) {
                    values.insert(id, name);
                }
            })?;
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
            self.offset = records(&mut file, self.offset, stamp.length, |line| {
                self.timeline.accept(line, baseline);
            })?;
        }
        self.boundary = next_boundary;
        self.stamp = Some(stamp);
        Ok(())
    }
}

fn read_tail(file: &mut File, length: u64, baseline: u64) -> io::Result<(Timeline, u64)> {
    let mut window = FIRST_TAIL;
    loop {
        let start = length.saturating_sub(window);
        let mut timeline = Timeline::default();
        let mut fragment = start != 0;
        let offset = records(file, start, length, |line| {
            if fragment {
                fragment = false;
            } else {
                timeline.accept(line, baseline);
            }
        })?;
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
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            files: HashMap::new(),
            index: Names::default(),
        }
    }

    pub fn scan(&mut self, baseline: u64) -> io::Result<Scan> {
        let mut paths = HashSet::new();
        discover(&self.root.join("sessions"), 0, &mut paths)?;
        let mut partial = self
            .index
            .refresh(&self.root.join("session_index.jsonl"))
            .is_err();
        self.files.retain(|p, _| paths.contains(p));
        for path in paths {
            let log = self.files.entry(path.clone()).or_default();
            // Keep a previous observation on a sharing violation. A temporarily
            // unavailable file is not evidence of a completed turn.
            if log.refresh(&path, baseline).is_err() {
                partial = true;
            }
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
                .unwrap_or_default();
            for turn in &log.timeline.turns {
                let task = Task {
                    thread: thread.clone(),
                    turn: turn.id.clone(),
                    title: title.into(),
                    at: turn.at,
                    phase: turn.phase,
                    activity: turn.activity,
                    duration_ms: turn.duration_ms,
                };
                let entry = tasks.entry(task.id()).or_insert_with(|| task.clone());
                if entry.at < task.at {
                    *entry = task;
                }
            }
        }
        Ok(Scan {
            health: if partial {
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
        assert_eq!(records(&mut file, 0, end, &mut collect).unwrap(), 0);
        file.write_all(b"\n").unwrap();
        assert_eq!(
            records(&mut file, 0, end + 1, &mut collect).unwrap(),
            end + 1
        );
        file.write_all(b"ok\nlast").unwrap();
        assert_eq!(
            records(&mut file, 0, end + 8, &mut collect).unwrap(),
            end + 4
        );
        file.write_all(b"\n").unwrap();
        assert_eq!(
            records(&mut file, end + 4, end + 9, &mut collect).unwrap(),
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
