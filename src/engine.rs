use crate::diagnostics::{Issue, Report};
use crate::language::Language;
use crate::model::{Board, Health, Kind, Phase, Task, now_ms};
use crate::settings::{Recovery, Settings};
use crate::source::Source;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

pub enum Command {
    Refresh,
    Retry,
    Viewed {
        id: String,
        at: u64,
    },
    Confirmed {
        id: String,
        at: u64,
        phase: Phase,
        recovery_seq: u32,
    },
    Mark {
        id: String,
        read: bool,
    },
    Titles(bool),
    Snooze {
        id: String,
        hidden: bool,
    },
    Demo(bool),
    Recover {
        restore: bool,
    },
    SetLanguage(Language),
    ToggleTether,
    ToggleGreeting,
    Notifications(crate::notifications::Preferences),
    System(crate::system::Preferences),
    Capture(crate::capture::Preferences),
    Stop,
}

struct Engine {
    source: Source,
    state_file: PathBuf,
    settings: Settings,
    dirty: bool,
    load_error: Option<Issue>,
    storage: Option<Issue>,
    backup: bool,
    recovery: Option<Recovery>,
    recovery_seq: u32,
    tasks: Vec<Task>,
    health: Health,
    report: Report,
    last_sync: Option<u64>,
    connected_at: Option<u64>,
    hidden: HashMap<String, u64>,
    demo: bool,
    clock: fn() -> u64,
}

impl Engine {
    fn new(root: PathBuf, state_file: PathBuf) -> Self {
        let settings = Settings::load(&state_file);
        let load_error = settings.as_ref().err().map(Issue::from);
        let mut settings = settings.unwrap_or_default();
        let dirty = settings.show_titles == Some(true);
        // If atomic replace failed (e.g. a read-only state file), the old
        // grant may still be on disk. A leftover temporary file revokes it.
        // Never parse the temporary file as settings.
        if dirty && Settings::unfinished_write(&state_file) {
            settings.show_titles = Some(false);
        }
        Self {
            source: Source::new(root),
            backup: Settings::has_backup(&state_file),
            state_file,
            dirty,
            settings,
            load_error,
            storage: load_error,
            recovery: None,
            recovery_seq: 0,
            tasks: Vec::new(),
            health: Health::Offline,
            report: Report::default(),
            last_sync: None,
            connected_at: None,
            hidden: HashMap::new(),
            demo: false,
            clock: now_ms,
        }
    }

    fn scan(&mut self, now: u64) {
        let baseline = self.settings.baseline.or(self.connected_at).unwrap_or(now);
        match self.source.scan(baseline) {
            Ok(scan) => {
                // The demo never supplies a task, timestamp or read marker.
                if self.demo && !scan.tasks.is_empty() {
                    let prior: HashMap<_, _> = self.tasks.iter().map(|t| (t.id(), t)).collect();
                    if self.health == Health::Offline
                        || scan.tasks.iter().any(|t| prior.get(&t.id()) != Some(&t))
                    {
                        self.demo = false;
                    }
                }
                // Remember an empty connection in memory. Persist a baseline
                // only when there is at least one real task to baseline.
                self.connected_at.get_or_insert(now);
                if !scan.tasks.is_empty() && self.settings.baseline.is_none() {
                    self.settings.baseline = Some(baseline);
                    self.dirty = true;
                }
                self.tasks = scan.tasks;
                self.health = scan.health;
                self.report = scan.report;
                if self.health == Health::Ready {
                    self.last_sync = Some(now);
                }
            }
            Err(error) => {
                self.health = Health::Offline;
                self.report.directory = Some(Issue::from(&error));
            }
        }
    }

    fn persist(&mut self) {
        if !self.dirty || self.load_error.is_some() {
            return;
        }
        // Arm privacy *before* any visible snapshot. During a session the disk
        // copy is conservative, so a failed hide/save or crash cannot reveal
        // old titles on the next launch. Commit opt-in only on clean shutdown.
        let visible = self.settings.show_titles == Some(true);
        if visible {
            self.settings.show_titles = Some(false);
        }
        // An external editor or a newer binary may have replaced the file
        // since launch. Recheck it before every destructive replacement.
        self.storage = self
            .settings
            .save_checked(&self.state_file)
            .err()
            .as_ref()
            .map(Issue::from);
        if matches!(self.storage, Some(Issue::Damaged | Issue::Unsupported)) {
            self.load_error = self.storage;
        }
        self.dirty = self.storage.is_some();
        if visible && !self.dirty {
            self.settings.show_titles = Some(true);
        }
    }

    fn finish(&mut self) {
        if self.settings.show_titles == Some(true) && !self.dirty && self.storage.is_none() {
            let _ = self.settings.save_checked(&self.state_file);
        }
    }

    fn reload(&mut self, settings: Settings) {
        self.dirty = settings.show_titles == Some(true);
        self.settings = settings;
        self.load_error = None;
        self.storage = None;
        self.hidden.clear();
        self.tasks.clear();
        self.last_sync = None;
        self.connected_at = None;
        self.source.invalidate();
    }

    fn snapshot(&self, now: u64) -> Board {
        let mut board = Board::from_tasks(&self.tasks, &self.settings, now, &self.hidden);
        board.health = self.health;
        if self.health == Health::Partial {
            for task in &mut board.tasks {
                if let Some((thread, _)) = task.id.split_once('/') {
                    task.unique_index_title = self.source.unique_index_title(thread, &task.title);
                }
            }
        }
        if self.health != Health::Ready {
            board.last_sync = self.last_sync;
        }
        board.report = self.report;
        board.storage = self.storage;
        board.backup = self.backup;
        board.recovery = self.recovery;
        board.recovery_seq = self.recovery_seq;
        board.demo = self.demo;
        board
    }

    fn apply(&mut self, command: Command) -> Board {
        let now = (self.clock)();
        // Explicit tray preferences remain usable while the sample is on
        // screen. Sample interactions never synthesize read markers.
        let preference = matches!(
            command,
            Command::SetLanguage(_)
                | Command::ToggleTether
                | Command::ToggleGreeting
                | Command::Notifications(_)
                | Command::Capture(_)
                | Command::System(_)
                | Command::Titles(false)
        );
        match command {
            Command::Refresh => self.scan(now),
            Command::Retry => {
                self.recovery = None;
                if self.load_error.is_some() {
                    match Settings::load(&self.state_file) {
                        Ok(mut settings) => {
                            settings.show_titles = Some(false);
                            // A repaired task profile must not register an old global key.
                            settings.capture = self.settings.capture;
                            self.reload(settings);
                            self.dirty = true;
                        }
                        Err(e) => {
                            self.load_error = Some(Issue::from(&e));
                            self.storage = self.load_error;
                        }
                    }
                }
                self.backup = Settings::has_backup(&self.state_file);
                self.source.invalidate();
                self.scan(now);
            }
            Command::Demo(active) => self.demo = active,
            Command::Titles(visible) => {
                self.settings.show_titles =
                    Some(visible && !self.demo && self.load_error.is_none());
                self.dirty = true;
            }
            Command::Notifications(options) => {
                self.settings.notifications = options;
                self.dirty = true;
            }
            Command::SetLanguage(language) => {
                self.dirty |= self.settings.language != language;
                self.settings.language = language;
            }
            Command::ToggleTether => {
                self.settings.hide_tether = !self.settings.hide_tether;
                self.dirty = true;
            }
            Command::ToggleGreeting => {
                self.settings.mute_greeting = !self.settings.mute_greeting;
                self.dirty = true;
            }
            Command::Capture(options) => {
                if options.valid() && self.settings.capture != options {
                    self.settings.capture = options;
                    self.dirty = true;
                }
            }
            Command::System(options) => {
                self.settings.system = options;
                self.dirty = true;
            }
            _ if self.demo => return self.snapshot(now),
            Command::Recover { restore } => {
                // Acknowledge each attempt, including repeated failures. Any jump
                // started before this action belongs to the old read state.
                self.recovery_seq = self.recovery_seq.wrapping_add(1);
                match self.settings.recover(&self.state_file, restore) {
                    Ok(settings) => {
                        self.reload(settings);
                        self.recovery = Some(if restore {
                            Recovery::Restored
                        } else {
                            Recovery::Reset
                        });
                        self.scan(now);
                    }
                    Err(e) => self.recovery = Some(Recovery::Failed(Issue::from(&e))),
                }
                self.backup = Settings::has_backup(&self.state_file);
            }
            Command::Viewed { id, at } => {
                if !self.settings.kept_unread(&id)
                    && self
                        .tasks
                        .iter()
                        .any(|t| t.id() == id && t.at == at && !t.phase.unresolved())
                    && !self.settings.is_read(&id, at)
                {
                    self.settings.mark(&id, at, true);
                    self.dirty = true;
                }
            }
            Command::Confirmed {
                id,
                at,
                phase,
                recovery_seq,
            } => {
                // The scanner may be ahead of the UI when a delayed result arrives.
                if self.recovery_seq == recovery_seq
                    && self.snapshot(now).ordinary_unread(&id, at) == Some(phase)
                {
                    self.settings.mark(&id, at, true);
                    self.dirty = true;
                }
            }
            Command::Mark { id, read } => {
                if let Some(task) = self.tasks.iter().find(|t| t.id() == id)
                    && !task.phase.unresolved()
                    && self.settings.is_read(&id, task.at) != read
                {
                    self.settings.mark(&id, task.at, read);
                    self.dirty = true;
                }
            }
            Command::Snooze { id, hidden } => {
                if hidden
                    && let Some(task) = self
                        .snapshot(now)
                        .tasks
                        .iter()
                        .find(|t| t.id == id && t.kind == Kind::Pending)
                {
                    self.hidden.insert(id, task.last_event);
                } else {
                    self.hidden.remove(&id);
                }
            }
            Command::Stop => unreachable!("handled by the worker"),
        }
        if !self.demo || preference {
            self.persist();
        }
        let board = self.snapshot(now);
        self.hidden
            .retain(|id, _| board.tasks.iter().any(|t| &t.id == id && t.snoozed));
        board
    }
}

/// The UI never opens session files or waits for a scan. Both periodic reads
/// and explicit user updates share a single writer for the read markers.
pub struct Worker {
    pub sender: Sender<Command>,
    handle: Option<JoinHandle<()>>,
}

impl Worker {
    pub fn start(
        root: PathBuf,
        state_file: PathBuf,
        publish: impl Fn(Board) + Send + 'static,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let handle = thread::spawn(move || {
            let mut engine = Engine::new(root, state_file);
            let mut last = None;
            let mut next = Instant::now();
            loop {
                let command =
                    match receiver.recv_timeout(next.saturating_duration_since(Instant::now())) {
                        Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => Command::Refresh,
                        Ok(command) => command,
                    };
                let refresh = matches!(command, Command::Refresh | Command::Retry);
                let acknowledge = matches!(
                    command,
                    Command::Retry | Command::Recover { .. } | Command::Titles(_)
                );
                let board = engine.apply(command);
                if refresh {
                    next = Instant::now() + Duration::from_secs(2);
                }
                if acknowledge || last.as_ref() != Some(&board) {
                    publish(board.clone());
                    last = Some(board);
                }
            }
            engine.finish();
        });
        Self {
            sender,
            handle: Some(handle),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.sender.send(Command::Stop);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
