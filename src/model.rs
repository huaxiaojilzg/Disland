use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::settings::Settings;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Obsidian,
    Cloud,
    Aurora,
    Dusk,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Running,
    Completed,
    Failed,
    Interrupted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Task {
    pub thread: String,
    pub turn: String,
    pub title: String,
    pub phase: Phase,
    /// Milliseconds since epoch, at start for running tasks or finish otherwise.
    pub at: u64,
    pub note: String,
}

impl Task {
    pub fn id(&self) -> String {
        format!("{}/{}", self.thread, self.turn)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Unread,
    Running,
    Read,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DisplayTask {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub phase: Phase,
    pub at: u64,
    pub note: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    #[default]
    Ready,
    Partial,
    Offline,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub tasks: Vec<DisplayTask>,
    pub shortlist: Vec<String>,
    pub theme: Theme,
    pub health: Health,
    pub last_sync: Option<u64>,
    pub save_failed: bool,
}

impl Board {
    pub fn from_tasks(tasks: &[Task], settings: &Settings) -> Self {
        let mut rows: Vec<_> = tasks
            .iter()
            .map(|task| {
                let id = task.id();
                let kind = if task.phase == Phase::Running {
                    Kind::Running
                } else if settings.is_read(&id, task.at) {
                    Kind::Read
                } else {
                    Kind::Unread
                };
                DisplayTask {
                    id,
                    title: task.title.clone(),
                    kind,
                    phase: task.phase,
                    at: task.at,
                    note: task.note.clone(),
                }
            })
            .collect();
        rows.sort_unstable_by(|a, b| {
            a.kind
                .cmp(&b.kind)
                .then_with(|| b.at.cmp(&a.at))
                .then_with(|| a.id.cmp(&b.id))
        });

        // One place for the most recent unread result. Keep the other slots
        // useful even if multiple turns of a conversation finished in a burst.
        let mut unread = rows.iter().filter(|t| t.kind == Kind::Unread);
        let first = unread.next();
        let running = rows.iter().filter(|t| t.kind == Kind::Running);
        let mut threads = HashSet::new();
        let shortlist = first
            .into_iter()
            .chain(running)
            .chain(unread)
            .filter(|t| threads.insert(t.id.split_once('/').unwrap().0))
            .take(3)
            .map(|t| t.id.clone())
            .collect();

        Self {
            tasks: rows,
            shortlist,
            theme: settings.theme,
            ..Self::default()
        }
    }

    pub fn counts(&self) -> (usize, usize) {
        let count = |kind| self.tasks.iter().filter(|t| t.kind == kind).count();
        (count(Kind::Running), count(Kind::Unread))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(thread: &str, phase: Phase, at: u64) -> Task {
        Task {
            thread: thread.into(),
            turn: at.to_string(),
            title: String::new(),
            phase,
            at,
            note: String::new(),
        }
    }

    #[test]
    fn newest_unread_then_two_running_distinct_threads() {
        use Phase::*;
        let tasks = [
            task("a", Completed, 22),
            task("b", Failed, 18),
            task("a", Running, 23),
            task("c", Running, 17),
            task("d", Running, 19),
            task("e", Running, 11),
        ];
        let mut settings = Settings {
            baseline: Some(1),
            ..Settings::default()
        };
        let board = Board::from_tasks(&tasks, &settings);
        assert_eq!(board.counts(), (4, 2));
        assert_eq!(board.shortlist, ["a/22", "d/19", "c/17"]);
        settings.mark("a/22", 22, true);
        assert_eq!(
            Board::from_tasks(&tasks, &settings).shortlist,
            ["b/18", "a/23", "d/19"]
        );
    }

    #[test]
    fn no_ghost_columns_and_unread_fills_remaining_space() {
        let settings = Settings {
            baseline: Some(10),
            ..Settings::default()
        };
        let mut data = vec![task("old", Phase::Completed, 5)];
        assert!(Board::from_tasks(&data, &settings).shortlist.is_empty());
        data.push(task("a", Phase::Completed, 11));
        data.push(task("b", Phase::Interrupted, 12));
        assert_eq!(
            Board::from_tasks(&data, &settings).shortlist,
            ["b/12", "a/11"]
        );
        data.push(task("c", Phase::Running, 7));
        let board = Board::from_tasks(&data, &settings);
        assert_eq!(board.shortlist, ["b/12", "c/7", "a/11"]);
        assert_eq!(board.tasks.last().unwrap().kind, Kind::Read);
    }
}
