use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::diagnostics::{Issue, Report};
use crate::language::{Language, Locale};
use crate::settings::Settings;

pub const STALE_MS: u64 = 30 * 60 * 1000;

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
    Unknown,
}

impl Phase {
    pub fn unresolved(self) -> bool {
        matches!(self, Self::Running | Self::Unknown)
    }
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
    pub last_event: u64,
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
    Pending,
    Read,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayTask {
    pub id: String,
    pub title: String,
    // Native link verification only. Never expose title matches to the page.
    #[serde(skip)]
    pub unique_index_title: bool,
    pub kind: Kind,
    pub kept_unread: bool,
    pub previous: bool,
    pub snoozed: bool,
    pub phase: Phase,
    pub at: u64,
    pub last_event: u64,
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
    #[serde(skip)]
    pub capture: crate::capture::Preferences,
    pub health: Health,
    pub last_sync: Option<u64>,
    pub report: Report,
    pub storage: Option<Issue>,
    pub backup: bool,
    pub recovery: Option<crate::settings::Recovery>,
    pub recovery_seq: u32,
    pub show_titles: Option<bool>,
    pub title_change_pending: bool,
    pub demo: bool,
}

impl Board {
    pub fn from_tasks(
        tasks: &[Task],
        settings: &Settings,
        now: u64,
        hidden: &HashMap<String, u64>,
    ) -> Self {
        // Choose a representative *before* sorting unread results. Otherwise
        // a previous unread completion hides the new running turn in this chat.
        let mut latest = HashMap::<&str, &Task>::new();
        let rank = |t: &Task| (t.at, t.phase.unresolved());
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
                let kept_unread = !task.phase.unresolved() && settings.kept_unread(&id);
                if previous && !kept_unread {
                    return None;
                }
                let kind = if task.phase == Phase::Unknown
                    || (task.phase == Phase::Running
                        && now.saturating_sub(task.last_event) >= STALE_MS)
                {
                    Kind::Pending
                } else if task.phase == Phase::Running {
                    Kind::Running
                } else if settings.is_read(&id, task.at) {
                    Kind::Read
                } else {
                    Kind::Unread
                };
                Some(DisplayTask {
                    snoozed: kind == Kind::Pending && hidden.get(&id) == Some(&task.last_event),
                    id,
                    title: task.title.clone(),
                    unique_index_title: false,
                    kind,
                    kept_unread,
                    previous,
                    phase: task.phase,
                    at: task.at,
                    last_event: task.last_event,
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
            .chain(
                rows.iter()
                    .filter(|t| t.kind == Kind::Pending && !t.snoozed),
            )
            .take(3)
            .map(|t| t.id.clone())
            .collect();

        Self {
            tasks: rows,
            show_titles: settings.show_titles,
            shortlist,
            language: settings.language,
            locale: settings.language.resolve(),
            hide_tether: settings.hide_tether,
            mute_greeting: settings.mute_greeting,
            notifications: settings.notifications.clone(),
            system: settings.system,
            capture: settings.capture,
            ..Self::default()
        }
    }

    pub fn ordinary_unread(&self, id: &str, at: u64) -> Option<Phase> {
        self.tasks
            .iter()
            .find(|t| {
                t.id == id
                    && t.at == at
                    && t.kind == Kind::Unread
                    && !t.kept_unread
                    && !t.previous
                    && !t.phase.unresolved()
            })
            .map(|t| t.phase)
    }

    /// The native side keeps original names solely for matching Codex. Mask
    /// before WebView receives anything, including queued and demo snapshots.
    pub fn page_json(&self, hide: bool, reveal: bool) -> serde_json::Result<String> {
        let allowed = self.show_titles == Some(true) || (self.show_titles == Some(false) && reveal);
        if !hide && !self.demo && self.storage.is_none() && allowed {
            return serde_json::to_string(self);
        }
        let mut copy = self.clone();
        if hide {
            // The tray may revoke visibility before the writer has saved the
            // new choice. Do not offer a temporary reveal until it confirms.
            copy.title_change_pending = self.show_titles != Some(false);
            copy.show_titles = Some(false);
        } else if self.storage.is_some() && self.show_titles == Some(true) {
            copy.show_titles = Some(false);
        }
        if self.demo {
            copy.tasks.clear();
            copy.shortlist.clear();
        } else {
            for task in &mut copy.tasks {
                task.title.clear();
            }
        }
        serde_json::to_string(&copy)
    }

    /// Celebrate only an observed successful finish, never backfilled history,
    /// recovery from an outage, or a change to the user's read markers.
    pub fn completions_since(&self, previous: &Self) -> usize {
        if self.health != Health::Ready
            || previous.health != Health::Ready
            || self.mute_greeting
            || self.demo
            || previous.demo
        {
            return 0;
        }
        let active: HashSet<_> = previous
            .tasks
            .iter()
            .filter(|t| t.kind == Kind::Running)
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
            last_event: at,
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
        let board = Board::from_tasks(&tasks, &settings, 0, &HashMap::new());
        assert_eq!(board.counts(), (4, 1));
        assert_eq!(board.shortlist, ["b/18", "a/23", "d/19"]);
        settings.mark("a/22", 22, true);
        assert_eq!(
            Board::from_tasks(&tasks, &settings, 0, &HashMap::new()).shortlist,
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
        assert!(
            Board::from_tasks(&data, &settings, 0, &HashMap::new())
                .shortlist
                .is_empty()
        );
        data.push(task("a", Phase::Completed, 11));
        data.push(task("b", Phase::Interrupted, 12));
        assert_eq!(
            Board::from_tasks(&data, &settings, 0, &HashMap::new()).shortlist,
            ["b/12", "a/11"]
        );
        data.push(task("c", Phase::Running, 7));
        let board = Board::from_tasks(&data, &settings, 0, &HashMap::new());
        assert_eq!(board.shortlist, ["b/12", "c/7", "a/11"]);
        assert_eq!(board.tasks.last().unwrap().kind, Kind::Read);
    }
}
