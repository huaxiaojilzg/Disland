//! User-initiated native capture. WebView IPC has no access to image data.
mod backend;
mod editor;
mod hotkey;
mod output;
mod pins;
mod render;
mod toolbar;
mod window;
mod worker;

#[cfg(test)]
mod tests;

use super::wide;
use crate::capture::{Preferences, Shortcut};
use crate::capture::{document::*, geometry::*, pixels::*};
use crate::language::Locale;
pub(super) use pins::Manage;
use serde::{Deserialize, Serialize};
use std::{
    ptr::null_mut,
    time::{Duration, Instant},
};
use toolbar::Action;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::{
    System::RemoteDesktop::*,
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE},
        WindowsAndMessaging::*,
    },
};
pub(super) use worker::Completion;
use worker::{Job, Outcome, Target, Ticket};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Display {
    full: Rect,
    work: Rect,
    dpi: u32,
}

impl Display {
    // Constrain the floating controls together on short or narrow desktops.
    // Source coordinates, annotations and exported pixels stay unscaled.
    fn ui_scale(self) -> f32 {
        (self.dpi as f32 / 96.)
            .clamp(0.75, 4.)
            .min(self.full.width() as f32 / 310.)
            .min(self.full.height() as f32 / 220.)
    }
}

impl From<RECT> for Rect {
    fn from(r: RECT) -> Self {
        Self::new(r.left, r.top, r.right, r.bottom)
    }
}

fn displays() -> Vec<Display> {
    super::screen::all()
        .into_iter()
        .map(|s| Display {
            full: s.full.into(),
            work: s.area.into(),
            dpi: s.dpi,
        })
        .collect()
}

fn nearest(screens: &[Display], p: Point) -> Display {
    *screens
        .iter()
        .min_by_key(|s| {
            let q = s.full.clamp_point(p);
            i64::from(p.x - q.x).pow(2) + i64::from(p.y - q.y).pow(2)
        })
        .expect("capture requires a display")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Capture,
    Hide,
    ReadScreen,
    Size,
    Draw,
    Clipboard,
    Save,
    Pin,
    Busy,
    Shortcut,
    Limit,
    Interrupted,
}

impl Failure {
    fn message(self, l: Locale) -> &'static str {
        match self {
            Self::Capture => l.text(
                "无法获取屏幕，请解锁桌面或稍后重试。",
                "Cannot capture this desktop. Unlock the session or try again.",
            ),
            Self::Hide => l.text(
                "未能隐藏灵动岛或贴图，已取消截图。请稍后重试。",
                "Could not hide the island or pins. Capture cancelled. Try again.",
            ),
            Self::ReadScreen => l.text(
                "Windows 未能读取屏幕画面，请返回可用的桌面后重试。",
                "Windows could not read the screen. Return to an available desktop and retry.",
            ),
            Self::Size => l.text(
                "图像过大或选区无效，请缩小范围。",
                "Image too large or invalid selection. Try a smaller area.",
            ),
            Self::Draw => l.text(
                "无法绘制图像，请重试。",
                "Unable to render the image. Try again.",
            ),
            Self::Clipboard => l.text(
                "写入剪贴板失败，请重试或另存为 PNG。",
                "Could not copy. Retry or save as PNG.",
            ),
            Self::Save => l.text(
                "未能保存 PNG，请检查文件名、权限和可用空间。",
                "PNG not saved. Check the name, permissions and available space.",
            ),
            Self::Pin => l.text(
                "贴图空间不足，请先关闭部分贴图或缩小选区。",
                "Pin limit reached. Close some pins or reduce the selection.",
            ),
            Self::Busy => l.text(
                "正在处理其他操作，请稍后重试。",
                "Another action is in progress. Try again shortly.",
            ),
            Self::Shortcut => l.text(
                "快捷键不可用，原设置未改变。",
                "Shortcut unavailable. Previous binding kept.",
            ),
            Self::Limit => l.text(
                "标注已达到上限，请先删除部分标注。",
                "Annotation limit reached. Remove a mark to continue.",
            ),
            Self::Interrupted => l.text(
                "显示器或会话发生变化，截图已取消。",
                "Display or session changed. Capture cancelled.",
            ),
        }
    }
}

const CAPTURE_TIMER: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Request {
    Region {},
    Screen {},
    Delay { seconds: u8 },
    ExcludeHistory { on: bool },
    ShowButton { on: bool },
    Shortcut { shortcut: Option<Shortcut> },
    Hide {},
    Show {},
    Recover {},
    CloseAll {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Status {
    prefs: Preferences,
    pins: usize,
    conflict: bool,
    registered: bool,
    active: bool,
}

struct Countdown {
    canvas: render::Canvas,
    window: window::Window,
    seconds: u8,
    locale: Locale,
}

impl Countdown {
    fn new(display: Display, locale: Locale) -> Result<Self, Failure> {
        let unit = (display.dpi as f32 / 96.).clamp(0.75, 4.);
        let w = (246. * unit) as i32;
        let h = (42. * unit) as i32;
        let r = Rect::at(
            Point::new(display.work.center().x - w / 2, display.work.top + h / 2),
            w,
            h,
        )
        .fit(display.work);
        let window = window::Window::new(window::COUNTDOWN, null_mut(), r, "Disland")?;
        let canvas = render::Canvas::window(window.0, r).map_err(|_| Failure::Draw)?;
        Ok(Self {
            canvas,
            window,
            seconds: 0,
            locale,
        })
    }

    fn show(&mut self, remaining: Duration) {
        let seconds = remaining.as_millis().div_ceil(1000) as u8;
        if seconds == self.seconds {
            return;
        }
        self.seconds = seconds;
        self.window.show(true);
        let label = self.locale.text(
            "秒后截图    ·    Esc 取消",
            "s to capture    ·    Esc cancels",
        );
        let c = &self.canvas;
        c.start();
        let _ = c.text(
            &format!("{seconds} {label}"),
            c.bounds,
            c.bounds.height() / 3,
            0x86ffd2,
            true,
        );
        let _ = c.end();
    }
}

enum Stage {
    Waiting(Instant, Option<Box<Countdown>>),
    Freezing(Instant, HWND),
    Editing(Box<editor::Editor>),
}

struct Session {
    ticket: Ticket,
    screens: Vec<Display>,
    full: bool,
    pointer: Point,
    stage: Stage,
    last_input: Instant,
    lost_focus: Option<Instant>,
    previous: HWND,
}

impl Session {
    fn resume_input(&mut self) {
        // Native dialogs run their own message loop. Time in that loop must
        // not count as user inactivity or as focus lost to another app.
        self.lost_focus = None;
        self.last_input = Instant::now();
    }

    fn editor(&mut self) -> Option<&mut editor::Editor> {
        if let Stage::Editing(e) = &mut self.stage {
            Some(e)
        } else {
            None
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.ticket.cancel();
    }
}

pub(super) struct Controller {
    owner: HWND,
    locale: Locale,
    prefs: Preferences,
    conflict: bool,
    binding: hotkey::Binding,
    session: Option<Session>,
    pending_pin: Option<Ticket>,
    restore_order: Option<HWND>,
    pins: pins::Pins,
    warned: bool,
    locked: bool,
    suspended: bool,
    worker: worker::Worker,
}

impl Controller {
    pub fn new(owner: HWND, forward: impl Fn(Completion) + Send + Sync + 'static) -> Self {
        unsafe {
            WTSRegisterSessionNotification(owner, NOTIFY_FOR_THIS_SESSION);
        }
        Self {
            owner,
            locale: Locale::default(),
            prefs: Preferences::default(),
            binding: hotkey::Binding::new(owner),
            conflict: false,
            session: None,
            pending_pin: None,
            restore_order: None,
            pins: pins::Pins::default(),
            warned: false,
            locked: false,
            suspended: false,
            worker: worker::Worker::new(forward),
        }
    }

    pub fn status(&self) -> Status {
        Status {
            prefs: self.prefs,
            pins: self.pins.len(),
            conflict: self.conflict,
            registered: self.binding.enabled(),
            active: self.active(),
        }
    }

    pub fn active(&self) -> bool {
        self.session.is_some()
    }
    pub fn suppressed(&self) -> bool {
        self.active() || self.unavailable()
    }
    fn unavailable(&self) -> bool {
        self.locked || self.suspended
    }
    pub fn trigger_point(&self) -> Point {
        window::cursor()
    }
    pub fn waiting(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| matches!(s.stage, Stage::Waiting(..)))
    }

    pub fn menu(&self) -> Vec<(String, Manage)> {
        self.pins.menu(self.locale)
    }
    pub fn locale(&mut self, l: Locale) {
        self.locale = l;
    }

    pub fn restore(&mut self, prefs: Preferences) {
        if prefs.valid() {
            self.prefs = prefs;
            self.conflict = self.binding.set(prefs.shortcut).is_err();
        }
    }

    pub fn hotkey(&self, msg: &MSG) -> bool {
        msg.hwnd == self.owner
            && msg.message == WM_HOTKEY
            && self.binding.matches(msg.wParam, msg.lParam)
    }

    pub fn request(&mut self, request: Request, blocked: bool) -> Option<Preferences> {
        let mut prefs = self.prefs;
        match request {
            Request::Region {} | Request::Screen {} => {
                self.start(
                    matches!(request, Request::Screen {}),
                    blocked,
                    window::cursor(),
                    unsafe { GetForegroundWindow() },
                );
            }
            Request::Shortcut { shortcut } => {
                self.conflict = self.binding.set(shortcut).is_err();
                if !self.conflict {
                    prefs.shortcut = shortcut;
                }
            }
            Request::Delay { seconds } => prefs.delay = seconds,
            Request::ExcludeHistory { on } => prefs.exclude_history = on,
            Request::ShowButton { on } => prefs.show_button = on,
            Request::Hide {} => self.manage(Manage::Hide),
            Request::Show {} => self.manage(Manage::Show),
            Request::Recover {} => self.manage(Manage::Recover),
            Request::CloseAll {} => self.manage(Manage::CloseAll),
        }
        if prefs.valid() && prefs != self.prefs {
            self.prefs = prefs;
            return Some(prefs);
        }
        None
    }

    pub fn manage(&mut self, action: Manage) {
        if !self.suppressed()
            && let Err(err) = self.pins.manage(action, self.owner, self.locale)
        {
            window::warn(self.owner, self.locale, err);
        }
    }

    pub fn start(&mut self, full: bool, blocked: bool, pointer: Point, previous: HWND) {
        if self.suppressed() {
            return;
        }
        if blocked || self.pending_pin.is_some() {
            window::warn(self.owner, self.locale, Failure::Busy);
            return;
        }
        let mut screens = displays();
        if screens.is_empty() {
            window::warn(self.owner, self.locale, Failure::Capture);
            return;
        }
        let display = nearest(&screens, pointer);
        if full {
            screens = vec![display];
        }
        let countdown = if self.prefs.delay != 0 {
            Countdown::new(display, self.locale).ok().map(Box::new)
        } else {
            None
        };
        let now = Instant::now();
        let until = now + Duration::from_secs(self.prefs.delay as u64);
        self.begin(Session {
            ticket: Ticket::default(),
            screens,
            full,
            pointer,
            stage: Stage::Waiting(until, countdown),
            last_input: now,
            lost_focus: None,
            previous,
        });
    }

    fn begin(&mut self, session: Session) {
        if unsafe { SetTimer(self.owner, CAPTURE_TIMER, 48, None) } == 0 {
            window::warn(self.owner, self.locale, Failure::Busy);
            return;
        }
        unsafe {
            ShowWindow(self.owner, SW_HIDE);
        }
        self.restore_order = None;
        self.pins.hide();
        self.session = Some(session);
    }

    pub fn cancel(&mut self) {
        if let Some(s) = self.session.take() {
            unsafe {
                KillTimer(self.owner, CAPTURE_TIMER);
            }
            let foreground = unsafe { GetForegroundWindow() };
            let restore = matches!(&s.stage, Stage::Editing(e) if e.owns(foreground));
            let previous = s.previous;
            if restore
                && !self.unavailable()
                && !previous.is_null()
                && previous != self.owner
                && unsafe { IsWindowVisible(previous) != 0 && IsIconic(previous) == 0 }
            {
                unsafe {
                    // Another thread activates asynchronously. If it restores
                    // a topmost window after our pins appear, reassert their
                    // order once on the next normal refresh, without focus.
                    if SetForegroundWindow(previous) != 0
                        && self.pins.len() > 0
                        && GetWindowLongW(previous, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
                    {
                        self.restore_order = Some(previous);
                    }
                }
            }
            drop(s);
            if !self.unavailable() {
                self.pins.sync(self.owner);
            }
        }
    }

    fn fail(&mut self, err: Failure) {
        self.cancel();
        if !self.unavailable() {
            window::warn(self.owner, self.locale, err);
        }
    }

    fn feedback(&mut self, err: Failure) {
        if let Some(e) = self.session.as_mut().and_then(Session::editor) {
            e.error = Some(err);
            e.busy = false;
            e.refresh();
        } else {
            self.fail(err);
        }
    }

    pub fn session_change(&mut self, locked: bool) {
        self.locked = locked;
        self.sync_session();
    }

    pub fn power_change(&mut self, suspended: bool) {
        self.suspended = suspended;
        self.sync_session();
    }

    fn sync_session(&mut self) {
        // A resume message is not an unlock. Neither event can independently
        // reveal pins while the other reason for suppression is still active.
        if self.unavailable() {
            self.restore_order = None;
            if let Some(ticket) = self.pending_pin.take() {
                ticket.cancel();
            }
            self.cancel();
            self.pins.hide();
        } else if !self.active() {
            self.pins.sync(self.owner);
        }
    }

    pub fn metrics(&mut self, force: bool) {
        if !self.active() && self.pins.len() == 0 {
            return;
        }
        let screens = displays();
        if let Some(s) = &self.session
            && (force || !s.screens.iter().all(|d| screens.contains(d)))
        {
            self.cancel();
        }
        self.pins.relocate(&screens);
    }

    pub fn refresh(&mut self) {
        if !self.suppressed() {
            self.pins.sync(self.owner);
            if self.restore_order.take() == Some(unsafe { GetForegroundWindow() }) {
                self.pins.raise_visible();
            }
        }
    }

    fn tick(&mut self) {
        let Some(s) = &mut self.session else {
            return;
        };
        let now = Instant::now();
        if s.last_input.elapsed() > TIMEOUT {
            self.cancel();
            return;
        }
        match &mut s.stage {
            Stage::Waiting(until, countdown) => {
                if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } < 0 {
                    self.cancel();
                    return;
                }
                if now < *until {
                    if let Some(badge) = countdown {
                        badge.show(*until - now);
                    }
                    return;
                }
                let foreground = unsafe { GetForegroundWindow() };
                if !s.full && self.prefs.delay != 0 {
                    s.pointer = window::cursor();
                }
                if !foreground.is_null()
                    && foreground != self.owner
                    && (self.prefs.delay != 0 || s.previous.is_null() || s.previous == self.owner)
                {
                    s.previous = foreground;
                }
                s.stage = Stage::Freezing(now, foreground); // destroys countdown before DwmFlush
                if unsafe { IsWindowVisible(self.owner) } != 0 || !self.pins.all_hidden() {
                    self.fail(Failure::Hide);
                    return;
                }
                if let Err(err) = self
                    .worker
                    .submit(&s.ticket, Job::Capture(s.screens.clone()))
                {
                    self.fail(err);
                }
            }
            Stage::Freezing(since, _) => {
                if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } < 0 {
                    self.cancel();
                } else if since.elapsed() > Duration::from_secs(8) {
                    self.fail(Failure::Capture);
                }
            }
            Stage::Editing(editor) => {
                let foreground = unsafe { GetForegroundWindow() };
                if editor.waiting_for_click(foreground) {
                    if unsafe { GetAsyncKeyState(VK_ESCAPE as i32) } < 0 {
                        self.cancel();
                    }
                } else if editor.owns(foreground) {
                    s.lost_focus = None;
                } else if !editor.busy
                    && s.lost_focus.get_or_insert(now).elapsed() > Duration::from_millis(175)
                {
                    self.cancel();
                }
            }
        }
    }

    /// Returns true only when the editor successfully handed the image to
    /// its requested destination. Cancellation keeps the previous island view.
    pub fn complete(&mut self, c: Completion) -> bool {
        if self.pending_pin.as_ref().is_some_and(|t| t.same(&c.ticket)) {
            self.pending_pin = None;
            if let Outcome::Exported(Err(err)) = c.outcome
                && !self.unavailable()
            {
                window::warn(self.owner, self.locale, err);
            }
            return false;
        }
        let Some(s) = &mut self.session else {
            return false;
        };
        if !s.ticket.same(&c.ticket) {
            return false;
        }
        match c.outcome {
            Outcome::Frozen(result) => {
                let Stage::Freezing(_, foreground) = s.stage else {
                    return false;
                };
                let screens = displays();
                if (!foreground.is_null() && foreground != unsafe { GetForegroundWindow() })
                    || !s.screens.iter().all(|d| screens.contains(d))
                {
                    self.cancel();
                    return false;
                }
                match result.and_then(|snapshot| {
                    editor::Editor::open(snapshot, &s.screens, self.locale, s.full, None, s.pointer)
                }) {
                    Ok(editor) => {
                        s.stage = Stage::Editing(Box::new(editor));
                    }
                    Err(err) => self.fail(err),
                }
            }
            Outcome::Trimmed(result) => {
                if let Some(e) = s.editor()
                    && let Err(err) = result.and_then(|im| e.trimmed(im))
                {
                    // Never continue editing with the discarded desktop still resident.
                    self.fail(err);
                }
            }
            Outcome::Exported(result) => {
                let reopen = s.editor().and_then(|e| e.reopen);
                let result = result.and_then(|image| {
                    if let Some(image) = image {
                        self.pins.insert(image, reopen, &s.screens)?;
                    }
                    Ok(())
                });
                match result {
                    Ok(()) => {
                        self.cancel();
                        return true;
                    }
                    Err(e) => self.feedback(e),
                }
            }
        }
        false
    }

    fn finish(&mut self, action: Action) -> Result<(), Failure> {
        let Some(s) = &mut self.session else {
            return Ok(());
        };
        let ticket = s.ticket.clone();
        let Some(e) = s.editor() else {
            return Ok(());
        };
        let owner = e.owner();
        let target = match action {
            Action::Cancel => {
                self.cancel();
                return Ok(());
            }
            Action::Retake => {
                if !e.modified()
                    || window::confirm(
                        owner,
                        self.locale.text(
                            "重截会丢弃当前修改，继续吗？",
                            "Retake and discard the current edits?",
                        ),
                    )
                {
                    let (full, previous) = (s.full, s.previous);
                    let p = window::cursor();
                    self.cancel();
                    self.start(full, false, p, previous);
                }
                return Ok(());
            }
            Action::Copy => Target::Copy {
                private: self.prefs.exclude_history,
            },
            Action::Save => {
                let Some(path) = output::dialog(owner, self.locale)? else {
                    return Ok(());
                };
                Target::Save(path)
            }
            Action::Pin => {
                self.pins
                    .check(e.region().ok_or(Failure::Size)?, e.reopen)?;
                if !self.warned {
                    let text = self.locale.text(
                        "贴图仅保留在本次运行中，退出后会丢失。右键贴图可以另存 PNG。要固定到桌面吗？",
                        "Pins disappear when Disland exits. Right-click a pin to save a PNG. Pin this image to the desktop?",
                    );
                    if !window::confirm(owner, text) {
                        return Ok(());
                    }
                    self.warned = true;
                }
                Target::Pin
            }
            _ => return Ok(()),
        };
        let picture = e.picture().ok_or(Failure::Size)?;
        self.worker.submit(&ticket, Job::Export(picture, target))?;
        e.error = None;
        e.busy = true;
        e.refresh();
        Ok(())
    }

    fn pin_action(&mut self, event: pins::Event, blocked: bool) -> Result<(), Failure> {
        if self.pending_pin.is_some() || blocked {
            return Err(Failure::Busy);
        }
        let (image, target) = match event {
            pins::Event::Edit(id) => {
                let (image, center) = self.pins.image(id).ok_or(Failure::Pin)?;
                let screens = displays();
                if screens.is_empty() {
                    return Err(Failure::Capture);
                }
                let screen = nearest(&screens, center);
                let previous = unsafe { GetForegroundWindow() };
                let snapshot = backend::Snapshot {
                    tiles: vec![image],
                    windows: Vec::new(),
                };
                let editor = editor::Editor::open(
                    snapshot,
                    &[screen],
                    self.locale,
                    false,
                    Some(id),
                    center,
                )?;
                self.begin(Session {
                    ticket: Ticket::default(),
                    screens: vec![screen],
                    full: false,
                    pointer: center,
                    stage: Stage::Editing(Box::new(editor)),
                    last_input: Instant::now(),
                    lost_focus: None,
                    previous,
                });
                return Ok(());
            }
            pins::Event::Copy(image) => (
                image,
                Target::Copy {
                    private: self.prefs.exclude_history,
                },
            ),
            pins::Event::Save(image) => {
                let Some(path) = output::dialog(self.owner, self.locale)? else {
                    return Ok(());
                };
                (image, Target::Save(path))
            }
            _ => return Ok(()),
        };
        let ticket = Ticket::default();
        self.worker
            .submit(&ticket, Job::Export(worker::Picture::Image(image), target))?;
        self.pending_pin = Some(ticket);
        Ok(())
    }

    /// Called by the outer Win32 pump before TranslateMessage. Always let
    /// native controls receive unrelated messages and IME composition events.
    pub fn handle(&mut self, msg: &MSG, blocked: bool) -> bool {
        if msg.hwnd == self.owner {
            if msg.message == WM_TIMER && msg.wParam == CAPTURE_TIMER {
                self.tick();
                return true;
            }
            if self.hotkey(msg) {
                if self.waiting() {
                    self.cancel();
                } else {
                    self.start(false, blocked, window::cursor(), unsafe {
                        GetForegroundWindow()
                    });
                }
                return true;
            }
            return false;
        }
        if !self.suppressed() && self.pins.owns(msg.hwnd) {
            match self.pins.handle(msg, self.owner, self.locale) {
                Ok(pins::Event::Pass) => return false,
                Ok(pins::Event::Handled | pins::Event::Changed) => {}
                Ok(event) => {
                    if let Err(err) = self.pin_action(event, blocked) {
                        window::warn(self.owner, self.locale, err);
                    }
                }
                Err(err) => window::warn(self.owner, self.locale, err),
            }
            return true;
        }
        let Some(s) = &mut self.session else {
            return false;
        };
        let Stage::Editing(e) = &mut s.stage else {
            return false;
        };
        if !e.owns(msg.hwnd) {
            return false;
        }
        if matches!(
            msg.message,
            WM_KEYDOWN | WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_RBUTTONUP | window::CLICK
        ) {
            s.last_input = Instant::now();
        }
        let intent = e.handle(msg);
        if let Some(job) = e.trim()
            && let Err(err) = self.worker.submit(&s.ticket, job)
        {
            self.fail(err);
            return true;
        }
        match intent {
            Ok(editor::Intent::Pass) => return false,
            Ok(editor::Intent::Stay) => {
                if msg.message == window::CLICK {
                    s.resume_input();
                }
            }
            Ok(editor::Intent::Finish(action)) => {
                if let Err(err) = self.finish(action) {
                    self.feedback(err);
                }
                if let Some(s) = &mut self.session {
                    s.resume_input();
                }
            }
            Err(Failure::Draw) => self.fail(Failure::Draw),
            Err(err) => self.feedback(err),
        }
        true
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.locked = true;
        self.sync_session();
        unsafe {
            WTSUnRegisterSessionNotification(self.owner);
        }
    }
}
