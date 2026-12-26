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
    model::Board,
};
use screen::{Layout, Screen};
use serde::Deserialize;
use std::{
    cell::Cell,
    error::Error,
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
const TIMER: usize = 1;
const CHECK_FOCUS: usize = 2;
const SETTLE_REGION: usize = 3;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub fn show_error(locale: Locale) {
    let message = wide(locale.text(
        "无法启动 Disland。请确认 WebView2 运行时可用，并且本地应用数据目录可写。",
        "Disland could not start. Check that WebView2 is installed and you can write to the app data folder.",
    ));
    unsafe {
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
        .replace("/* island.css */", include_str!("../../ui/island.css"))
        .replace("/* strings.js */", include_str!("../../ui/strings.js"))
        .replace("/* companion.js */", include_str!("../../ui/companion.js"))
        .replace("/* alerts.js */", include_str!("../../ui/alerts.js"))
        .replace("/* system.js */", include_str!("../../ui/system.js"))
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
    },
    Viewed {
        id: String,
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
    Menu,
    Refresh,
}

enum Update {
    Page(PageEvent),
    Tasks(Board),
    Opened(links::Outcome),
    Notifications(notifications::Event),
    System(system::Sample),
}

struct App<'a> {
    hwnd: HWND,
    webview: WebView,
    tray: Tray,
    screen: Screen,
    worker: &'a Worker,
    center: notifications::Center,
    system: system::Panel,
    opener: links::Opener,
    opening: bool,
    board: Option<Board>,
    layout: Option<Layout>,
    outline: screen::Outline,
    ready: bool,
    hidden: bool,
}

impl App<'_> {
    fn send_system(&self, changes: &[crate::system::Change]) {
        if !self.ready {
            return;
        }
        let changes = if !changes.is_empty()
            && !self.hidden
            && self.compact()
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
            && !self.hidden
            && self.compact()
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
                self.center.action(command);
                Vec::new()
            }
            Update::Notifications(event) => {
                let Some(arrivals) = self.center.event(event) else {
                    return;
                };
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
        if self.ready
            && let Some(board) = &self.board
            && let Ok(json) = serde_json::to_string(board)
        {
            // ExecuteScript receives a JSON value, never an interpolated title.
            let _ = self
                .webview
                .evaluate_script(&format!("window.disland.receive({json},{completions})"));
        }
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
        if let Some(layout) = self.layout {
            self.hidden = self.screen.covered(self.hwnd);
            if self.hidden && self.ready {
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
        let initial = Board::default();
        let board = self.board.as_ref().unwrap_or(&initial);
        let Some(choice) = tray::menu(self.hwnd, board, self.screen, self.compact()) else {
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
            Choice::Refresh => {
                self.center.refresh(false);
                self.system.refresh(system::Signal::Refresh);
                let _ = self.worker.sender.send(Command::Refresh);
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
        match update {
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
                if self.board.is_none() {
                    self.center.restore(board.notifications.clone());
                    self.system.configure(board.system);
                    self.send_system(&[]);
                    self.send_notifications(&[]);
                }
                let completions = self
                    .board
                    .as_ref()
                    .filter(|_| self.ready && !self.hidden && self.compact())
                    .map_or(0, |previous| board.completions_since(previous));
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
            Update::Page(PageEvent::Viewed { id }) => {
                let _ = self.worker.sender.send(Command::Viewed { id });
            }
            Update::Page(PageEvent::Open { id }) => {
                if self.opening {
                    return;
                }
                // Reading is about the user's click, not Shell acknowledgement.
                // Never let a delayed opener clear a newly completed turn.
                if self.board.as_ref().is_some_and(|b| {
                    b.tasks
                        .iter()
                        .any(|t| t.id == id && t.kind == crate::model::Kind::Unread)
                }) {
                    let _ = self.worker.sender.send(Command::Viewed { id: id.clone() });
                }
                let Some(request) = self
                    .board
                    .as_ref()
                    .and_then(|b| links::Request::for_task(b, &id))
                else {
                    self.open_result(links::Outcome::Invalid);
                    return;
                };
                self.opening = self.opener.submit(request);
                if !self.opening {
                    self.open_result(links::Outcome::Failed);
                }
            }
            Update::Opened(outcome) => {
                self.opening = false;
                self.open_result(outcome);
            }
            Update::Page(PageEvent::Refresh) => {
                self.center.refresh(false);
                self.system.refresh(system::Signal::Refresh);
                let _ = self.worker.sender.send(Command::Refresh);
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
            // IPC callbacks on this thread and snapshots from the data thread
            // use the same queue. Drain even if a nested native loop consumed WAKE.
            while let Ok(update) = receiver.try_recv() {
                self.update(update);
            }
            let result = unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) };
            if result == -1 {
                return Err(io::Error::last_os_error());
            }
            if result == 0 {
                return Ok(());
            }
            if msg.hwnd == self.hwnd {
                match msg.message {
                    WAKE => continue,
                    DEVICES_CHANGED => {
                        self.system.refresh(system::Signal::Devices);
                        continue;
                    }
                    POWER_CHANGED => {
                        self.system.refresh(system::Signal::Power);
                        continue;
                    }
                    RESUME => {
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
                        if self.layout.is_some() && self.hidden != self.screen.covered(self.hwnd) {
                            self.place();
                        }
                        continue;
                    }
                    METRICS => {
                        if let Some(screen) =
                            Screen::read(self.screen.handle).or_else(Screen::primary)
                        {
                            self.new_screen(screen);
                        }
                        let _ = self.worker.sender.send(Command::Refresh);
                        continue;
                    }
                    TRAY_MESSAGE => {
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
                        self.root_view("overview");
                        continue;
                    }
                    BLUR => {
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
                        if unsafe { GetForegroundWindow() } != self.hwnd && self.ready {
                            let _ = self.webview.evaluate_script("window.disland.cancelPull()");
                            if !self.opening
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

pub fn run(root: PathBuf, data: &Path) -> Result<(), Box<dyn Error>> {
    let _apartment =
        notifications::Apartment::enter(windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED).ok();
    let Some(window) = Window::create(data)? else {
        return Ok(());
    };
    let screen = Screen::primary().ok_or_else(|| io::Error::other("Missing display"))?;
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
    let mut context = WebContext::new(Some(data.join("WebView2")));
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
        .build(&window)?;
    let mut app = App {
        hwnd,
        webview,
        tray: Tray::new(hwnd, window.icon),
        screen,
        worker: &worker,
        center,
        system,
        opener,
        opening: false,
        board: None,
        layout: None,
        outline: Vec::new(),
        ready: false,
        hidden: false,
    };
    app.run(receiver)?;
    Ok(())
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
}
