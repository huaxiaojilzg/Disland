mod capture;
mod client;
mod links;
mod notifications;
mod screen;
mod system;
mod tray;
mod window;

pub(crate) use notifications::packaged as has_identity;

use crate::{
    engine::{Command, Worker},
    language::{Language, Locale},
    model::{Board, Phase},
};
use screen::{Layout, Screen};
use serde::Deserialize;
use std::{
    cell::Cell,
    io,
    path::{Path, PathBuf},
    ptr::null_mut,
    sync::mpsc,
    time::{Duration, Instant},
};
use tray::{Choice, Tray};
use window::Window;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
use wry::{
    NewWindowResponse, PermissionResponse, WebContext, WebView, WebViewBuilder,
    WebViewBuilderExtWindows,
};

const WAKE: u32 = WM_APP + 1;
const TRAY_MESSAGE: u32 = WM_APP + 2;
const BLUR: u32 = WM_APP + 3;
const METRICS: u32 = WM_APP + 4;
const ACTIVATE: u32 = WM_APP + 5;
const RESTORE_TRAY: u32 = WM_APP + 6;
const RESUME: u32 = WM_APP + 7;
const DEVICES_CHANGED: u32 = WM_APP + 8;
const POWER_CHANGED: u32 = WM_APP + 9;
const SESSION: u32 = WM_APP + 10;
const SUSPEND: u32 = WM_APP + 11;
const TIMER: usize = 1;
const CHECK_FOCUS: usize = 2;
const SETTLE_REGION: usize = 3;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub enum Startup {
    Paths,
    Data,
    Display,
    WebView,
    Timeout,
}

pub fn show_error(locale: Locale, error: Startup) {
    let message = wide(match error {
        Startup::Paths => {
            locale.text("无法启动 Disland。请将 CODEX_HOME 和 DISLAND_DATA_DIR 设为有效的绝对路径，或清除自定义设置后重试。", "Disland could not start. Set CODEX_HOME and DISLAND_DATA_DIR to absolute paths, or clear those overrides and try again.")
        }
        Startup::Data => {
            locale.text("无法创建 Disland 本地数据目录。请检查 DISLAND_DATA_DIR 的写入权限和剩余磁盘空间，然后重试。", "Disland could not create its data folder. Check write access to DISLAND_DATA_DIR and available disk space.")
        }
        Startup::Display => {
            locale.text("无法创建 Disland 窗口。请确认当前会话有可用的 Windows 桌面和显示器，然后重试。", "Disland could not create a window. Check that your Windows session has an active desktop and display.")
        }
        Startup::WebView => {
            locale.text("无法加载 Disland 界面。请检查 Microsoft Edge WebView2 运行时、本地应用数据目录写入权限和剩余空间。", "Disland could not load its interface. Check the Microsoft Edge WebView2 Runtime, write access to the app data folder and available disk space.")
        }
        Startup::Timeout => {
            locale.text("Disland 界面启动超时。请退出后重试。若问题持续，请检查 WebView2 运行时并运行 disland.exe --check。", "Disland timed out while loading. Restart the app. If the problem persists, check WebView2 and run disland.exe --check.")
        }
    });
    unsafe {
        // Dropping a partially initialized host posts WM_QUIT from WM_DESTROY.
        // This is the final UI on the owning thread. Don't let a stale quit
        // immediately dismiss MessageBox's nested message loop.
        let mut stale = MSG::default();
        PeekMessageW(&mut stale, null_mut(), WM_QUIT, WM_QUIT, PM_REMOVE);
        MessageBoxW(
            null_mut(),
            message.as_ptr(),
            wide("Disland").as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn html() -> String {
    include_str!("../../ui/index.html")
        .replace("__VERSION__", env!("CARGO_PKG_VERSION"))
        .replace("/* support.js */", include_str!("../../ui/support.js"))
        .replace("/* island.css */", include_str!("../../ui/island.css"))
        .replace("/* strings.js */", include_str!("../../ui/strings.js"))
        .replace("/* companion.js */", include_str!("../../ui/companion.js"))
        .replace("/* alerts.js */", include_str!("../../ui/alerts.js"))
        .replace("/* system.js */", include_str!("../../ui/system.js"))
        .replace("/* capture.js */", include_str!("../../ui/capture.js"))
        .replace("/* island.js */", include_str!("../../ui/island.js"))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum PageEvent {
    Ready {
        outline: screen::Outline,
    },
    Layout {
        width: u32,
        height: u32,
        tail: u32,
        compact: bool,
    },
    Mark {
        id: String,
        read: bool,
    },
    Open {
        id: String,
        #[serde(rename = "unreadAt")]
        unread_at: Option<u64>,
    },
    Viewed {
        id: String,
        at: u64,
    },
    Titles {
        visible: bool,
    },
    Reveal {
        active: bool,
    },
    Snooze {
        id: String,
        hidden: bool,
    },
    Demo {
        active: bool,
    },
    Recover {
        restore: bool,
        confirmed: bool,
    },
    ToggleTether {},
    ToggleGreeting {},
    SetLanguage {
        language: Language,
    },
    System {
        setting: crate::system::Setting,
        on: bool,
    },
    Notification {
        command: notifications::Action,
    },
    Capture {
        command: capture::Request,
    },
    Menu,
    Refresh,
}

enum Update {
    Page(PageEvent),
    Tasks(Board),
    Opened(links::Outcome),
    Notifications(notifications::Event),
    System(system::Sample),
    Capture(capture::Completion),
}

struct PendingOpen {
    id: String,
    read: Option<(u64, Phase)>,
    recovery_seq: u32,
}

impl PendingOpen {
    fn capture(board: &Board, id: String, unread_at: Option<u64>) -> Self {
        let read = unread_at.and_then(|at| board.ordinary_unread(&id, at).map(|phase| (at, phase)));
        Self {
            id,
            read,
            recovery_seq: board.recovery_seq,
        }
    }

    fn confirmed(self, board: &Board, outcome: links::Outcome) -> Option<Command> {
        let (at, phase) = self.read?;
        (outcome == links::Outcome::Accepted
            && !board.demo
            && board.recovery_seq == self.recovery_seq
            && board.ordinary_unread(&self.id, at) == Some(phase))
        .then_some(Command::Confirmed {
            id: self.id,
            at,
            phase,
            recovery_seq: self.recovery_seq,
        })
    }
}

struct App<'a> {
    hwnd: HWND,
    webview: WebView,
    tray: Tray,
    screen: Screen,
    worker: &'a Worker,
    center: notifications::Center,
    system: system::Panel,
    capture: capture::Controller,
    capture_status: Option<capture::Status>,
    suppressed: bool,
    ignore_blur_until: Instant,
    opener: links::Opener,
    opening: Option<PendingOpen>,
    force_hide: bool,
    reveal: bool,
    board: Option<Board>,
    layout: Option<Layout>,
    outline: screen::Outline,
    ready: bool,
    hidden: bool,
}

impl App<'_> {
    fn capture_blocked(&self) -> bool {
        self.opening.is_some() || self.center.status == notifications::Status::Requesting
    }

    fn sync_capture(&mut self) {
        let suppressed = self.capture.suppressed();
        if self.suppressed != suppressed {
            self.suppressed = suppressed;
            unsafe {
                KillTimer(self.hwnd, CHECK_FOCUS);
            }
            self.ignore_blur_until = Instant::now() + Duration::from_millis(180);
            if suppressed {
                self.hidden = true;
                // While capturing, page commands (including conceal) are ignored.
                self.center.conceal();
                if self.reveal {
                    self.reveal = false;
                    self.send_tasks(0);
                }
                if self.ready {
                    let _ = self
                        .webview
                        .evaluate_script("window.disland.cancelPull(); window.disland.silence()");
                }
                unsafe {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
            } else {
                self.place();
                self.send_tasks(0);
                self.send_notifications(&[]);
                self.send_system(&[]);
            }
        }
        let status = self.capture.status();
        if self.ready
            && self.capture_status != Some(status)
            && let Ok(json) = serde_json::to_string(&status)
        {
            self.capture_status = Some(status);
            let _ = self
                .webview
                .evaluate_script(&format!("window.disland.capture({json})"));
        }
    }

    fn can_alert(&self) -> bool {
        self.ready && !self.hidden && !self.capture.suppressed() && self.compact()
    }

    fn send_system(&self, changes: &[crate::system::Change]) {
        if !self.ready {
            return;
        }
        let changes = if !changes.is_empty()
            && self.can_alert()
            && self.system.may_alert()
            && notifications::shell_allows_alerts()
            && !self.screen.covered(self.hwnd)
        {
            changes
        } else {
            &[]
        };
        let payload = (&self.system.prefs, &self.system.tracker.last, changes);
        if let Ok(json) = serde_json::to_string(&payload) {
            let _ = self
                .webview
                .evaluate_script(&format!("window.disland.system(...{json})"));
        }
    }

    fn send_notifications(&self, arrivals: &[String]) {
        if !self.ready {
            return;
        }
        let arrivals = if !arrivals.is_empty()
            && self.can_alert()
            && self.center.may_alert()
            && !self.screen.covered(self.hwnd)
        {
            arrivals
        } else {
            &[]
        };
        if let Ok(json) = serde_json::to_string(&(&self.center, arrivals)) {
            let _ = self
                .webview
                .evaluate_script(&format!("window.disland.notifications(...{json})"));
        }
    }

    fn notification_update(&mut self, update: Update) {
        let old = self.center.prefs.clone();
        let arrivals = match update {
            Update::Page(PageEvent::Notification { command }) => {
                if matches!(
                    command,
                    notifications::Action::Inspect { .. } | notifications::Action::Dismiss { .. }
                ) && (self.hidden || self.compact())
                {
                    return;
                }
                self.center.action(command);
                Vec::new()
            }
            Update::Notifications(event) => {
                let inspect = matches!(event, notifications::Event::Inspected(..));
                let Some(arrivals) = self.center.event(event) else {
                    return;
                };
                if inspect {
                    // Only the detail that requested this item may receive its text.
                    if self.hidden || self.compact() {
                        self.center.conceal();
                    } else if let Some(one) = self.center.inspection()
                        && let Ok(json) = serde_json::to_string(one)
                    {
                        let _ = self
                            .webview
                            .evaluate_script(&format!("window.disland.inspected({json})"));
                    }
                    return;
                }
                arrivals
            }
            _ => unreachable!(),
        };
        if old != self.center.prefs {
            let _ = self
                .worker
                .sender
                .send(Command::Notifications(self.center.prefs.clone()));
        }
        self.send_notifications(&arrivals);
    }

    fn open_result(&self, outcome: links::Outcome) {
        if let Ok(json) = serde_json::to_string(&outcome) {
            let _ = self
                .webview
                .evaluate_script(&format!("window.disland.opened({json})"));
        }
    }

    fn send_area(&self) {
        let (w, h) = self.screen.logical_size();
        let h = h.min(screen::MAX_HEIGHT as i32);
        let _ = self
            .webview
            .evaluate_script(&format!("window.disland.setArea({w},{h})"));
    }

    fn send_tasks(&self, completions: usize) {
        let reveal =
            self.reveal && !self.compact() && !self.force_hide && !self.capture.suppressed();
        if self.ready
            && let Some(board) = &self.board
            && let Ok(json) = board.page_json(self.force_hide, reveal)
        {
            // ExecuteScript receives a JSON value, never an interpolated title.
            let _ = self.webview.evaluate_script(&format!(
                "window.disland.receive({json},{completions},{reveal})"
            ));
        }
    }

    fn titles(&mut self, visible: bool) {
        self.reveal = false;
        self.force_hide = !visible;
        if !visible {
            // Discard a pending visible snapshot even if the scanner is busy.
            self.send_tasks(0);
        }
        let _ = self.worker.sender.send(Command::Titles(visible));
    }

    fn root_view(&self, view: &str) {
        if self.ready {
            let _ = self
                .webview
                .evaluate_script(&format!("window.disland.rootView('{view}')"));
        }
    }

    fn compact(&self) -> bool {
        self.layout.is_none_or(|s| s.compact)
    }

    fn place(&mut self) {
        if self.capture.suppressed() {
            return;
        }
        if let Some(layout) = self.layout {
            self.hidden = self.screen.covered(self.hwnd);
            if self.hidden && self.ready {
                self.center.conceal();
                let _ = self.webview.evaluate_script("window.disland.silence()");
            }
            if self.screen.clip(self.hwnd, layout, &self.outline, false) {
                self.screen.position(self.hwnd, !self.hidden);
            }
        }
    }

    fn new_screen(&mut self, screen: Screen) {
        self.screen = screen;
        if self.ready {
            self.send_area();
        }
        self.place();
    }

    fn menu(&mut self) {
        if self.capture.suppressed() {
            if self.capture.waiting() {
                self.capture.cancel();
            }
            return;
        }
        let point = self.capture.trigger_point();
        let previous = unsafe { GetForegroundWindow() };
        let initial = Board::default();
        let board = self.board.as_ref().unwrap_or(&initial);
        let Some(choice) = tray::menu(self.hwnd, board, self.screen, self.compact(), &self.capture)
        else {
            return;
        };
        match choice {
            Choice::Quit => unsafe {
                PostQuitMessage(0);
            },
            Choice::Toggle => self.root_view(if self.compact() {
                "overview"
            } else {
                "compact"
            }),
            Choice::More => self.root_view("list"),
            Choice::Settings => self.root_view("settings"),
            Choice::CaptureSettings => self.root_view("captureSettings"),
            Choice::Capture(full) => {
                self.capture
                    .start(full, self.capture_blocked(), point, previous)
            }
            Choice::Manage(action) => self.capture.manage(action),
            Choice::HideTitles => self.titles(false),
            Choice::Refresh => {
                self.center.refresh(false);
                self.system.refresh(system::Signal::Refresh);
                let _ = self.worker.sender.send(Command::Retry);
            }
            Choice::Tether => {
                let _ = self.worker.sender.send(Command::ToggleTether);
            }
            Choice::Greeting => {
                let _ = self.worker.sender.send(Command::ToggleGreeting);
            }
            Choice::SetLanguage(language) => {
                let _ = self.worker.sender.send(Command::SetLanguage(language));
            }
            Choice::Screen(screen) => self.new_screen(screen),
        }
    }

    fn update(&mut self, update: Update) {
        if self.capture.suppressed()
            && let Update::Page(page) = &update
            && !matches!(page, PageEvent::Ready { .. } | PageEvent::Layout { .. })
        {
            return;
        }
        match update {
            Update::Capture(completion) => {
                if self.capture.complete(completion) {
                    self.root_view("compact");
                }
            }
            Update::Page(PageEvent::Capture { command }) => {
                if self.ready && self.board.is_some() {
                    if let Some(prefs) = self.capture.request(command, self.capture_blocked()) {
                        let _ = self.worker.sender.send(Command::Capture(prefs));
                    }
                    self.capture_status = None;
                }
            }
            Update::Notifications(_) | Update::Page(PageEvent::Notification { .. }) => {
                self.notification_update(update)
            }
            Update::System(sample) => {
                if let Some(changes) = self.system.accept(sample) {
                    self.send_system(&changes);
                }
            }
            Update::Page(PageEvent::System { setting, on }) => {
                let mut prefs = self.system.prefs;
                prefs.set(setting, on);
                if self.system.prefs != prefs {
                    self.system.configure(prefs);
                    let _ = self.worker.sender.send(Command::System(prefs));
                }
                self.send_system(&[]);
            }
            Update::Tasks(board) => {
                self.capture.locale(board.locale);
                if self.board.is_none() {
                    self.capture.restore(board.capture);
                    self.center.restore(board.notifications.clone());
                    self.system.configure(board.system);
                    self.send_system(&[]);
                    self.send_notifications(&[]);
                }
                let completions = self
                    .board
                    .as_ref()
                    .filter(|_| self.can_alert())
                    .map_or(0, |previous| board.completions_since(previous));
                if board.storage.is_some() || board.demo {
                    self.reveal = false;
                }
                if self.board.as_ref().is_none_or(|b| b.locale != board.locale) {
                    let title = wide(
                        board
                            .locale
                            .text("Disland · Codex 任务", "Disland · Codex tasks"),
                    );
                    unsafe { SetWindowTextW(self.hwnd, title.as_ptr()) };
                }
                self.tray.update(&board);
                self.board = Some(board);
                self.send_tasks(completions);
            }
            Update::Page(PageEvent::Ready { outline }) => {
                if self.ready
                    || !(16..=96).contains(&outline.len())
                    || outline.iter().flatten().any(|p| *p > 44)
                {
                    return;
                }
                self.outline = outline;
                self.ready = true;
                self.send_area();
                self.send_tasks(0);
                self.send_system(&[]);
                self.send_notifications(&[]);
            }
            Update::Page(PageEvent::Layout {
                width,
                height,
                tail,
                compact,
            }) => {
                if !self.ready
                    || !(1..=screen::MAX_WIDTH).contains(&width)
                    || !(1..=screen::MAX_HEIGHT).contains(&height)
                    || !matches!(tail, 0 | screen::REST | screen::TRAVEL)
                {
                    return;
                }
                let layout = Layout {
                    width,
                    height,
                    tail,
                    compact,
                };
                let previous = self.layout.replace(layout);
                if compact {
                    self.center.conceal();
                }
                if compact && self.reveal {
                    self.reveal = false;
                    self.send_tasks(0);
                }
                if previous.is_none() {
                    self.place();
                } else if previous != Some(layout) {
                    // A view change swaps masks without resizing the HWND.
                    let settling = unsafe { SetTimer(self.hwnd, SETTLE_REGION, 64, None) } != 0;
                    self.screen.clip(self.hwnd, layout, &self.outline, settling);
                }
            }
            Update::Page(PageEvent::Mark { id, read }) => {
                let _ = self.worker.sender.send(Command::Mark { id, read });
            }
            Update::Page(PageEvent::Viewed { id, at }) => {
                let _ = self.worker.sender.send(Command::Viewed { id, at });
            }
            Update::Page(PageEvent::Open { id, unread_at }) => {
                if self.opening.is_some() {
                    return;
                }
                let Some(board) = self.board.as_ref().filter(|b| {
                    !b.demo && !self.force_hide && (b.show_titles == Some(true) || self.reveal)
                }) else {
                    self.open_result(links::Outcome::Invalid);
                    return;
                };
                let Some(request) = links::Request::for_task(board, &id) else {
                    self.open_result(links::Outcome::Invalid);
                    return;
                };
                if self.opener.submit(request, self.hwnd as isize) {
                    self.opening = Some(PendingOpen::capture(board, id, unread_at));
                } else {
                    self.open_result(links::Outcome::Failed);
                }
            }
            Update::Opened(outcome) => {
                let Some(pending) = self.opening.take() else {
                    return;
                };
                if let Some(board) = &self.board
                    && let Some(command) = pending.confirmed(board, outcome)
                {
                    let _ = self.worker.sender.send(command);
                }
                self.open_result(outcome);
            }
            Update::Page(PageEvent::Titles { visible }) => self.titles(visible),
            Update::Page(PageEvent::Reveal { active }) => {
                self.reveal = active
                    && !self.compact()
                    && self.board.as_ref().is_some_and(|b| {
                        !b.demo && b.show_titles == Some(false) && b.storage.is_none()
                    });
                if self.reveal {
                    self.force_hide = false;
                }
                self.send_tasks(0);
            }
            Update::Page(PageEvent::Snooze { id, hidden }) => {
                let _ = self.worker.sender.send(Command::Snooze { id, hidden });
            }
            Update::Page(PageEvent::Demo { active }) => {
                self.reveal = false;
                let _ = self.worker.sender.send(Command::Demo(active));
            }
            Update::Page(PageEvent::Recover { restore, confirmed }) => {
                if confirmed && !self.compact() {
                    self.reveal = false;
                    let _ = self.worker.sender.send(Command::Recover { restore });
                }
            }
            Update::Page(PageEvent::Refresh) => {
                self.center.refresh(false);
                self.system.refresh(system::Signal::Refresh);
                let _ = self.worker.sender.send(Command::Retry);
            }
            Update::Page(PageEvent::ToggleTether {}) => {
                let _ = self.worker.sender.send(Command::ToggleTether);
            }
            Update::Page(PageEvent::ToggleGreeting {}) => {
                let _ = self.worker.sender.send(Command::ToggleGreeting);
            }
            Update::Page(PageEvent::SetLanguage { language }) => {
                let _ = self.worker.sender.send(Command::SetLanguage(language));
            }
            Update::Page(PageEvent::Menu) => self.menu(),
        }
    }

    fn run(&mut self, receiver: mpsc::Receiver<Update>) -> io::Result<()> {
        let started = Instant::now();
        let mut msg = MSG::default();
        loop {
            self.sync_capture();
            // IPC callbacks on this thread and snapshots from the data thread
            // use the same queue. Drain even if a nested native loop consumed WAKE.
            while let Ok(update) = receiver.try_recv() {
                self.update(update);
                self.sync_capture();
            }
            let result = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
            if result == -1 {
                return Err(io::Error::last_os_error());
            }
            if result == 0 {
                return Ok(());
            }
            if self.capture.handle(&msg, self.capture_blocked()) {
                continue;
            }
            if msg.hwnd == self.hwnd {
                match msg.message {
                    WAKE => continue,
                    SESSION => {
                        self.capture.session_change(msg.wParam != 0);
                        continue;
                    }
                    SUSPEND => {
                        self.capture.power_change(true);
                        continue;
                    }
                    DEVICES_CHANGED => {
                        self.system.refresh(system::Signal::Devices);
                        continue;
                    }
                    POWER_CHANGED => {
                        self.system.refresh(system::Signal::Power);
                        continue;
                    }
                    RESUME => {
                        self.capture.power_change(false);
                        self.center.refresh(true);
                        self.system.configure(self.system.prefs);
                        self.send_system(&[]);
                        if self.ready {
                            let _ = self.webview.evaluate_script("window.disland.silence()");
                        }
                        continue;
                    }
                    RESTORE_TRAY => {
                        self.tray.add();
                        continue;
                    }
                    WM_TIMER if msg.wParam == TIMER => {
                        if !self.ready && started.elapsed() > Duration::from_secs(30) {
                            return Err(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "WebView2 did not load",
                            ));
                        }
                        self.capture.refresh();
                        if !self.capture.suppressed()
                            && self.layout.is_some()
                            && self.hidden != self.screen.covered(self.hwnd)
                        {
                            self.place();
                        }
                        continue;
                    }
                    METRICS => {
                        self.capture.metrics(msg.wParam != 0);
                        if let Some(screen) =
                            Screen::read(self.screen.handle).or_else(Screen::primary)
                        {
                            self.new_screen(screen);
                        }
                        let _ = self.worker.sender.send(Command::Refresh);
                        continue;
                    }
                    TRAY_MESSAGE => {
                        if self.capture.suppressed() {
                            if self.capture.waiting()
                                && matches!(
                                    msg.lParam as u32,
                                    WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU
                                )
                            {
                                self.capture.cancel();
                            }
                            continue;
                        }
                        match msg.lParam as u32 {
                            WM_RBUTTONUP | WM_CONTEXTMENU => self.menu(),
                            WM_LBUTTONUP => {
                                unsafe {
                                    SetForegroundWindow(self.hwnd);
                                }
                                self.root_view(if self.compact() {
                                    "overview"
                                } else {
                                    "compact"
                                });
                            }
                            _ => {}
                        }
                        continue;
                    }
                    ACTIVATE => {
                        if !self.capture.suppressed() {
                            self.root_view("overview");
                        }
                        continue;
                    }
                    BLUR => {
                        if self.capture.suppressed() || Instant::now() < self.ignore_blur_until {
                            continue;
                        }
                        // UIA/WebView focus transfers can briefly deactivate
                        // the host. Recheck once the new owner has settled.
                        unsafe {
                            SetTimer(self.hwnd, CHECK_FOCUS, 145, None);
                        }
                        continue;
                    }
                    WM_TIMER if msg.wParam == CHECK_FOCUS => {
                        unsafe {
                            KillTimer(self.hwnd, CHECK_FOCUS);
                        }
                        if !self.capture.suppressed()
                            && unsafe { GetForegroundWindow() } != self.hwnd
                            && self.ready
                        {
                            let _ = self.webview.evaluate_script("window.disland.cancelPull()");
                            if self.reveal {
                                self.reveal = false;
                                self.send_tasks(0);
                            }
                            if self.opening.is_none()
                                && !self.compact()
                                && self.center.status != notifications::Status::Requesting
                            {
                                self.root_view("compact");
                            }
                        }
                        continue;
                    }
                    WM_TIMER if msg.wParam == SETTLE_REGION => {
                        unsafe {
                            KillTimer(self.hwnd, SETTLE_REGION);
                        }
                        if let Some(layout) = self.layout {
                            self.screen.clip(self.hwnd, layout, &self.outline, false);
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

pub fn run(root: PathBuf, data: &Path) -> Result<(), Startup> {
    let _apartment =
        notifications::Apartment::enter(windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED).ok();
    let Some(window) = Window::create(data).map_err(|_| Startup::Display)? else {
        return Ok(());
    };
    let screen = Screen::primary().ok_or(Startup::Display)?;
    let web_data = data.join("WebView2");
    std::fs::create_dir_all(&web_data).map_err(|_| Startup::Data)?;
    let hwnd = window.hwnd;
    let (sender, receiver) = mpsc::channel();
    // Only post a wake-up to this handle. The worker is joined before the
    // owning window is destroyed. No pointers cross the message boundary.
    let address = hwnd as isize;
    let notify = move |update| {
        if sender.send(update).is_ok() {
            unsafe {
                PostMessageW(address as HWND, WAKE, 0, 0);
            }
        }
    };
    let forward = notify.clone();
    let worker = Worker::start(root, data.join("state.json"), move |board| {
        forward(Update::Tasks(board))
    });
    let forward = notify.clone();
    let opener = links::Opener::start(move |result| forward(Update::Opened(result)));
    let forward = notify.clone();
    let center = notifications::Center::new(move |event| forward(Update::Notifications(event)));
    let forward = notify.clone();
    let system = system::Panel::new(move |sample| forward(Update::System(sample)));
    let forward = notify.clone();
    let capture = capture::Controller::new(hwnd, move |c| forward(Update::Capture(c)));
    let mut context = WebContext::new(Some(web_data));
    // WebView2 reports NavigateToString as a data URI at navigation start,
    // then exposes about:blank as the document URL. Never allow a second page.
    let initial_page = Cell::new(true);
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(html())
        .with_transparent(true)
        .with_focused(false)
        .with_devtools(false)
        .with_general_autofill_enabled(false)
        .with_hotkeys_zoom(false)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_navigation_handler(move |url| {
            (url == "about:blank" || url.starts_with("data:text/html"))
                && initial_page.replace(false)
        })
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_drag_drop_handler(|_| true)
        .with_ipc_handler(move |msg| {
            if msg.body().len() <= 1024
                && let Ok(event) = serde_json::from_str(msg.body())
            {
                notify(Update::Page(event));
            }
        })
        .build(&window)
        .map_err(|_| Startup::WebView)?;
    let mut app = App {
        hwnd,
        webview,
        tray: Tray::new(hwnd, window.icon),
        screen,
        worker: &worker,
        center,
        system,
        capture,
        capture_status: None,
        suppressed: false,
        ignore_blur_until: Instant::now(),
        opener,
        opening: None,
        force_hide: false,
        reveal: false,
        board: None,
        layout: None,
        outline: Vec::new(),
        ready: false,
        hidden: false,
    };
    app.run(receiver).map_err(|e| {
        if e.kind() == io::ErrorKind::TimedOut {
            Startup::Timeout
        } else {
            Startup::Display
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_buttons_accept_only_known_local_preferences() {
        for language in ["system", "zh-CN", "en"] {
            let event = format!(r#"{{"type":"setLanguage","language":"{language}"}}"#);
            assert!(matches!(
                serde_json::from_str::<PageEvent>(&event),
                Ok(PageEvent::SetLanguage { .. })
            ));
        }
        assert!(matches!(
            serde_json::from_str::<PageEvent>(r#"{"type":"toggleTether"}"#),
            Ok(PageEvent::ToggleTether {})
        ));
        assert!(matches!(
            serde_json::from_str::<PageEvent>(r#"{"type":"toggleGreeting"}"#),
            Ok(PageEvent::ToggleGreeting {})
        ));
        for invalid in [
            r#"{"type":"setLanguage","language":"fr"}"#,
            r#"{"type":"setLanguage","language":null}"#,
            r#"{"type":"setLanguage","language":"en","path":"other"}"#,
            r#"{"type":"notification","command":{"kind":"enable","silent":true}}"#,
            r#"{"type":"notification","command":{"kind":"dismiss","id":1}}"#,
            r#"{"type":"notification","command":{"kind":"clearAll"}}"#,
            r#"{"type":"system","setting":"volume","on":true,"level":95}"#,
            r#"{"type":"system","setting":"microphone","on":"true"}"#,
            r#"{"type":"system","setting":"record","on":true}"#,
            r#"{"type":"notification","command":{"kind":"app","key":"a","on":"true"}}"#,
            r#"{"type":"toggleTether","path":"other"}"#,
            r#"{"type":"toggleGreeting","id":"job/one"}"#,
            r#"{"type":"theme","name":"cloud"}"#,
        ] {
            assert!(serde_json::from_str::<PageEvent>(invalid).is_err());
        }
    }

    #[test]
    fn only_accepts_the_documented_page_commands() {
        for invalid in [
            r#"{"type":"open","path":"file"}"#,
            r#"{"type":"mark","id":"job/one","read":true,"other":1}"#,
            r#"{"type":"mark","id":"job/one","read":"true"}"#,
            r#"{"type":"layout","width":-1,"height":44,"compact":true}"#,
        ] {
            assert!(serde_json::from_str::<PageEvent>(invalid).is_err());
        }
        let json = r#"{"type":"mark","id":"job/one","read":true}"#;
        assert!(matches!(
            serde_json::from_str::<PageEvent>(json),
            Ok(PageEvent::Mark { read: true, .. })
        ));
    }

    #[test]
    fn capture_ipc_cannot_inject_an_image_path_or_native_handle() {
        for command in [
            r#"{"kind":"region"}"#,
            r#"{"kind":"screen"}"#,
            r#"{"kind":"shortcut","shortcut":{"ctrl":true,"alt":false,"shift":true,"key":75}}"#,
            r#"{"kind":"delay","seconds":5}"#,
            r#"{"kind":"excludeHistory","on":true}"#,
        ] {
            let json = format!(r#"{{"type":"capture","command":{command}}}"#);
            assert!(matches!(
                serde_json::from_str::<PageEvent>(&json),
                Ok(PageEvent::Capture { .. })
            ));
        }
        for command in [
            r#"{"kind":"region","path":"test.png"}"#,
            r#"{"kind":"screen","hwnd":42}"#,
            r#"{"kind":"copy","pixels":[1,2]}"#,
            r#"{"kind":"pin","data":"data:image/png"}"#,
            r#"{"kind":"save","path":"a.png"}"#,
            r#"{"kind":"showButton","on":"false"}"#,
            r#"{"kind":"shortcut","shortcut":{"ctrl":true,"alt":false,"shift":true,"key":75,"win":true}}"#,
        ] {
            let json = format!(r#"{{"type":"capture","command":{command}}}"#);
            assert!(serde_json::from_str::<PageEvent>(&json).is_err());
        }
        let page = html();
        assert!(page.contains("function capture(next)"));
        assert!(!page.contains("/* capture.js */"));
    }

    #[test]
    fn only_confirmed_original_unread_clears_a_jump() {
        use crate::model::{DisplayTask, Kind};
        use links::Outcome::*;
        let mut board = Board::default();
        board.tasks.push(DisplayTask {
            id: "chat/job".into(),
            title: "sample".into(),
            unique_index_title: false,
            kind: Kind::Unread,
            phase: Phase::Failed,
            at: 2000,
            last_event: 2000,
            activity: None,
            duration_ms: None,
            kept_unread: false,
            previous: false,
            snoozed: false,
        });
        let start = |b: &Board| PendingOpen::capture(b, "chat/job".into(), Some(2000));
        for outcome in [Invalid, Unavailable, Failed, Unconfirmed] {
            assert!(start(&board).confirmed(&board, outcome).is_none());
        }
        assert!(matches!(
            start(&board).confirmed(&board, Accepted),
            Some(Command::Confirmed {
                at: 2000,
                phase: Phase::Failed,
                ..
            })
        ));
        let running_click = PendingOpen::capture(&board, "chat/job".into(), None);
        assert!(running_click.confirmed(&board, Accepted).is_none());
        for change in 0..7 {
            let mut later = board.clone();
            let t = &mut later.tasks[0];
            match change {
                0 => t.id = "chat/new".into(),
                1 => t.kept_unread = true,
                2 => t.at += 1,
                3 => t.kind = Kind::Read,
                4 => t.previous = true,
                5 => later.recovery_seq += 1,
                _ => t.phase = Phase::Completed,
            }
            assert!(start(&board).confirmed(&later, Accepted).is_none());
            assert!(start(&later).confirmed(&board, Accepted).is_none());
        }
    }
}
