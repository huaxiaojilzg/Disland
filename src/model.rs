use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::language::{Language, Locale};
use crate::settings::Settings;

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Running,
    Completed,
    Failed,
    Interrupted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Activity {
    Command,
    FileChange,
    Tool,
    Search,
    Image,
    Progress,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Task {
    pub thread: String,
    pub turn: String,
    pub title: String,
    pub phase: Phase,
    /// Milliseconds since epoch, at start for running tasks or finish otherwise.
    pub at: u64,
    pub activity: Option<Activity>,
    pub duration_ms: Option<u64>,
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
#[serde(rename_all = "camelCase")]
pub struct DisplayTask {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub kept_unread: bool,
    pub previous: bool,
    pub phase: Phase,
    pub at: u64,
    pub activity: Option<Activity>,
    pub duration_ms: Option<u64>,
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
    pub language: Language,
    pub locale: Locale,
    pub hide_tether: bool,
    pub mute_greeting: bool,
    // Passed to the native notification controller on startup. The WebView
    // only gets the filtered view, never the saved application identifiers.
    #[serde(skip)]
    pub notifications: crate::notifications::Preferences,
    #[serde(skip)]
    pub system: crate::system::Preferences,
    pub health: Health,
    pub last_sync: Option<u64>,
    pub save_failed: bool,
}

impl Board {
    pub fn from_tasks(tasks: &[Task], settings: &Settings) -> Self {
        // Choose a representative *before* sorting unread results. Otherwise
        // a previous unread completion hides the new running turn in this chat.
        let mut latest = HashMap::<&str, &Task>::new();
        let rank = |t: &Task| (t.at, t.phase == Phase::Running);
        for t in tasks {
            let last = latest.entry(&t.thread).or_insert(t);
            if (rank(t), &t.turn) > (rank(last), &last.turn) {
                *last = t;
            }
        }
        let mut rows: Vec<_> = tasks
            .iter()
            .filter_map(|task| {
                let id = task.id();
                let previous = latest[task.thread.as_str()].turn != task.turn;
                let kept_unread = task.phase != Phase::Running && settings.kept_unread(&id);
                if previous && !kept_unread {
                    return None;
                }
                let kind = if task.phase == Phase::Running {
                    Kind::Running
                } else if settings.is_read(&id, task.at) {
                    Kind::Read
                } else {
                    Kind::Unread
                };
                Some(DisplayTask {
                    id,
                    title: task.title.clone(),
                    kind,
                    kept_unread,
                    previous,
                    phase: task.phase,
                    at: task.at,
                    activity: task.activity,
                    duration_ms: task.duration_ms,
                })
            })
            .collect();
        rows.sort_unstable_by(|a, b| {
            a.kind
                .cmp(&b.kind)
                .then_with(|| b.at.cmp(&a.at))
                .then_with(|| a.id.cmp(&b.id))
        });

        // Manually kept results from earlier turns remain accessible in More,
        // but can never displace the current turn on the island.
        let mut unread = rows
            .iter()
            .filter(|t| !t.previous && t.kind == Kind::Unread);
        let first = unread.next();
        let running = rows.iter().filter(|t| t.kind == Kind::Running);
        let shortlist = first
            .into_iter()
            .chain(running)
            .chain(unread)
            .take(3)
            .map(|t| t.id.clone())
            .collect();

        Self {
            tasks: rows,
            shortlist,
            language: settings.language,
            locale: settings.language.resolve(),
            hide_tether: settings.hide_tether,
            mute_greeting: settings.mute_greeting,
            notifications: settings.notifications.clone(),
            system: settings.system,
            ..Self::default()
        }
    }

    /// Celebrate only an observed successful finish, never backfilled history,
    /// recovery from an outage, or a change to the user's read markers.
    pub fn completions_since(&self, previous: &Self) -> usize {
        if self.health != Health::Ready || previous.health != Health::Ready || self.mute_greeting {
            return 0;
        }
        let active: HashSet<_> = previous
            .tasks
            .iter()
            .filter(|t| t.phase == Phase::Running)
            .map(|t| &t.id)
            .collect();
        self.tasks
            .iter()
            .filter(|t| t.phase == Phase::Completed && !t.previous && active.contains(&t.id))
            .count()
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
            activity: None,
            duration_ms: None,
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
        assert_eq!(board.counts(), (4, 1));
        assert_eq!(board.shortlist, ["b/18", "a/23", "d/19"]);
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
