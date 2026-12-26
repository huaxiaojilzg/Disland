mod screen;
mod tray;
mod window;

use crate::{
    engine::{Command, Worker},
    model::{Board, Theme},
};
use screen::{Layout, Screen};
use serde::Deserialize;
use std::{
    cell::Cell,
    error::Error,
    io,
    path::PathBuf,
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
const TIMER: usize = 1;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub fn show_error() {
    let message = wide("无法启动 Disland。请确认 WebView2 运行时可用，并且本地应用数据目录可写。");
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
        .replace("/* island.js */", include_str!("../../ui/island.js"))
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum PageEvent {
    Ready,
    Layout {
        width: u32,
        height: u32,
        compact: bool,
    },
    Mark {
        id: String,
        read: bool,
    },
    Menu,
    Refresh,
}

enum Update {
    Page(PageEvent),
    Tasks(Board),
}

struct App<'a> {
    hwnd: HWND,
    webview: WebView,
    tray: Tray,
    screen: Screen,
    worker: &'a Worker,
    board: Option<Board>,
    layout: Option<Layout>,
    ready: bool,
    hidden: bool,
}

impl App<'_> {
    fn send_area(&self) {
        let (w, h) = self.screen.logical_size();
        let _ = self
            .webview
            .evaluate_script(&format!("window.disland.setArea({w},{h})"));
    }

    fn send_tasks(&self) {
        if self.ready
            && let Some(board) = &self.board
            && let Ok(json) = serde_json::to_string(board)
        {
            // ExecuteScript receives a JSON value, never an interpolated title.
            let _ = self
                .webview
                .evaluate_script(&format!("window.disland.receive({json})"));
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
            self.screen.position(self.hwnd, layout, !self.hidden);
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
        let theme = self
            .board
            .as_ref()
            .map(|b| b.theme)
            .unwrap_or(Theme::Obsidian);
        let Some(choice) = tray::menu(self.hwnd, theme, self.screen, self.compact()) else {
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
            Choice::Refresh => {
                let _ = self.worker.sender.send(Command::Refresh);
            }
            Choice::Theme(theme) => {
                let _ = self.worker.sender.send(Command::Theme(theme));
            }
            Choice::Screen(screen) => self.new_screen(screen),
        }
    }

    fn update(&mut self, update: Update) {
        match update {
            Update::Tasks(board) => {
                self.tray.update(&board);
                self.board = Some(board);
                self.send_tasks();
            }
            Update::Page(PageEvent::Ready) => {
                self.ready = true;
                self.send_area();
                self.send_tasks();
            }
            Update::Page(PageEvent::Layout {
                width,
                height,
                compact,
            }) => {
                if !(1..=1024).contains(&width) || !(1..=4096).contains(&height) {
                    return;
                }
                let layout = Layout {
                    width,
                    height,
                    compact,
                };
                if self.layout != Some(layout) {
                    self.layout = Some(layout);
                    self.place();
                }
            }
            Update::Page(PageEvent::Mark { id, read }) => {
                let _ = self.worker.sender.send(Command::Mark { id, read });
            }
            Update::Page(PageEvent::Refresh) => {
                let _ = self.worker.sender.send(Command::Refresh);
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
                        if !self.compact() && unsafe { GetForegroundWindow() } != self.hwnd {
                            self.root_view("compact");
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

pub fn run(root: PathBuf, data: PathBuf) -> Result<(), Box<dyn Error>> {
    let Some(window) = Window::create(&data)? else {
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
    let mut context = WebContext::new(Some(data.join("WebView2")));
    // WebView2 reports NavigateToString as a data URI at navigation start,
    // then exposes about:blank as the document URL. Never allow a second page.
    let initial_page = Cell::new(true);
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_html(html())
        .with_background_color((36, 38, 45, 255))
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
        board: None,
        layout: None,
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
