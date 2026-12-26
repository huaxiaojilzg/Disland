use crate::language::Language;
use crate::model::{Board, Health, Phase, Task, now_ms};
use crate::settings::Settings;
use crate::source::Source;
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

pub enum Command {
    Refresh,
    Viewed { id: String },
    Mark { id: String, read: bool },
    SetLanguage(Language),
    ToggleTether,
    ToggleGreeting,
    Notifications(crate::notifications::Preferences),
    System(crate::system::Preferences),
    Stop,
}

struct Engine {
    source: Source,
    state_file: PathBuf,
    settings: Settings,
    dirty: bool,
    damaged: bool,
    tasks: Vec<Task>,
    health: Health,
    last_sync: Option<u64>,
}

impl Engine {
    fn new(root: PathBuf, state_file: PathBuf) -> Self {
        let settings = Settings::load(&state_file);
        Self {
            source: Source::new(root),
            state_file,
            damaged: settings.is_err(),
            settings: settings.unwrap_or_default(),
            dirty: false,
            tasks: Vec::new(),
            health: Health::Offline,
            last_sync: None,
        }
    }

    fn apply(&mut self, command: Command) -> Board {
        match command {
            Command::Refresh => {
                let now = now_ms();
                let baseline = self.settings.baseline.unwrap_or(now);
                match self.source.scan(baseline) {
                    Ok(scan) => {
                        if self.settings.baseline.is_none() {
                            self.settings.baseline = Some(baseline);
                            self.dirty = true;
                        }
                        self.tasks = scan.tasks;
                        self.health = scan.health;
                        if self.health == Health::Ready {
                            self.last_sync = Some(now);
                        }
                    }
                    Err(_) => self.health = Health::Offline,
                }
            }
            Command::Viewed { id } => {
                if !self.settings.kept_unread(&id)
                    && let Some(task) = self.tasks.iter().find(|t| t.id() == id)
                    && task.phase != Phase::Running
                    && !self.settings.is_read(&id, task.at)
                {
                    self.settings.mark(&id, task.at, true);
                    self.dirty = true;
                }
            }
            Command::Mark { id, read } => {
                if let Some(task) = self.tasks.iter().find(|t| t.id() == id)
                    && task.phase != Phase::Running
                    && self.settings.is_read(&id, task.at) != read
                {
                    self.settings.mark(&id, task.at, read);
                    self.dirty = true;
                }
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
            Command::System(options) => {
                self.settings.system = options;
                self.dirty = true;
            }
            Command::Notifications(options) => {
                self.settings.notifications = options;
                self.dirty = true;
            }
            Command::Stop => unreachable!("handled by the worker"),
        }

        if self.dirty && !self.damaged && self.settings.save(&self.state_file).is_ok() {
            self.dirty = false;
        }
        let mut board = Board::from_tasks(&self.tasks, &self.settings);
        board.health = self.health;
        if self.health != Health::Ready {
            board.last_sync = self.last_sync;
        }
        board.save_failed = self.dirty || self.damaged;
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
                let refresh = matches!(command, Command::Refresh);
                let board = engine.apply(command);
                if refresh {
                    next = Instant::now() + Duration::from_secs(2);
                }
                if last.as_ref() != Some(&board) {
                    publish(board.clone());
                    last = Some(board);
                }
            }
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
