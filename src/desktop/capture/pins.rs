use super::*;

use std::{ptr::null_mut, sync::Arc};
use windows_sys::Win32::{
    Foundation::{POINT, SIZE},
    Graphics::Gdi::{AC_SRC_OVER, BLENDFUNCTION},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const MAX_COUNT: usize = 24;
const DRAG: usize = 20;
const HOVER: usize = 21;
const MK_SHIFT: usize = 0x0004; // Low word of WM_MOUSEWHEEL
const OPACITY: [u8; 5] = [255, 217, 178, 128, 77];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::desktop) enum Manage {
    Locate(u64),
    Show,
    Hide,
    Recover,
    CloseAll,
}

pub(super) enum Event {
    Pass,
    Handled,
    Changed,
    Edit(u64),
    Copy(Arc<Frame>),
    Save(Arc<Frame>),
}

#[derive(Clone, Copy)]
struct Placement {
    rect: Rect,
    alpha: u8,
    locked: bool,
    pass: bool,
}

fn dimensions(image: Rect, zoom: f64) -> (i32, i32) {
    let scale = |n: i32| ((n as f64 * zoom).round() as i32).max(1);
    (scale(image.width()), scale(image.height()))
}

impl Placement {
    fn fit(image: Rect, work: Rect, p: Point) -> Self {
        let scale = (work.width() as f64 / image.width() as f64)
            .min(work.height() as f64 / image.height() as f64);
        let (w, h) = dimensions(image, if scale >= 1. { 1. } else { scale * 0.8 });
        Self {
            rect: Rect::at(p, w, h).fit(work),
            alpha: 255,
            locked: false,
            pass: false,
        }
    }

    fn zoom(&self, image: Rect, p: Point, factor: f64) -> Self {
        let r = self.rect;
        let current = r.width().max(r.height()) as f64;
        let source = image.width().max(image.height()) as f64;
        let requested = (current * factor).round();
        // Make one wheel notch effective even on a 1- or 2-pixel selection.
        let extent = if requested == current && factor != 1. {
            current + (factor - 1.).signum()
        } else {
            requested
        };
        let scale = (extent / source).clamp((current / source).min(0.025), 8.);
        let (w, h) = dimensions(image, scale);
        let pos = if self.locked {
            r.start()
        } else {
            Point::new(
                p.x - ((p.x - r.left) as f64 * w as f64 / r.width() as f64).round() as i32,
                p.y - ((p.y - r.top) as f64 * h as f64 / r.height() as f64).round() as i32,
            )
        };
        let rect = Rect::at(pos, w, h);
        if bytes(rect).is_some_and(|n| n <= PIN_BUDGET) {
            Self { rect, ..*self }
        } else {
            *self
        }
    }

    fn recover(&self, image: Rect, screens: &[Display], force: bool) -> Self {
        if !force
            && screens.iter().any(|s| {
                s.work.intersect(self.rect).is_some_and(|v| {
                    v.width() >= self.rect.width().min(32)
                        && v.height() >= self.rect.height().min(32)
                })
            })
        {
            return *self;
        }
        let area = nearest(screens, self.rect.center()).work;
        let mut rect = self.rect;
        if rect.width() > area.width() || rect.height() > area.height() {
            rect = Self::fit(image, area, rect.start()).rect;
        }
        Self {
            rect: rect.fit(area),
            ..*self
        }
    }
}

struct Pin {
    id: u64,
    window: window::Window,
    image: Arc<Frame>,
    placement: Placement,
    drag: Option<(Point, Rect)>,
    opacity_remainder: i32,
    hidden: bool,
    visible: bool,
}

impl Pin {
    fn display(hwnd: HWND, frame: &Frame, next: Placement) -> Result<(), Failure> {
        let r = next.rect;
        let surface = backend::Surface::scaled(frame, r)?;
        let dest = POINT {
            x: r.left,
            y: r.top,
        };
        let size = SIZE {
            cx: r.width(),
            cy: r.height(),
        };
        // Opaque screenshots only. Use global alpha so StretchDIBits' unused
        // high byte can never turn a scaled pin transparent.
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: next.alpha,
            AlphaFormat: 0,
        };
        if unsafe {
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &dest,
                &size,
                surface.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            )
        } == 0
        {
            return Err(Failure::Draw);
        }
        Ok(())
    }

    fn update(&mut self, next: Placement) -> Result<(), Failure> {
        let r = self.placement.rect;
        if r.width() != next.rect.width()
            || r.height() != next.rect.height()
            || next.alpha != self.placement.alpha
        {
            Self::display(self.window.0, &self.image, next)?;
        } else if r != next.rect {
            self.window.position(next.rect);
        }
        if self.placement.pass != next.pass {
            unsafe {
                let hwnd = self.window.0;
                let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                let style = if next.pass {
                    style | WS_EX_TRANSPARENT
                } else {
                    style & !WS_EX_TRANSPARENT
                };
                // A pin always has a nonzero previous style (LAYERED, TOOLWINDOW).
                if SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32) == 0 {
                    return Err(Failure::Draw);
                }
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
        self.placement = next;
        Ok(())
    }

    fn show(&mut self, show: bool) {
        if self.visible != show {
            if !show {
                self.stop_drag();
                self.window.show(false);
            } else {
                self.raise();
            }
            self.visible = show;
        }
    }

    fn raise(&self) {
        unsafe {
            SetWindowPos(
                self.window.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
    }

    fn stop_drag(&mut self) {
        if self.drag.take().is_some() {
            unsafe {
                KillTimer(self.window.0, DRAG);
            }
        }
    }

    fn motion(&mut self, p: Point) {
        if let Some((start, rect)) = self.drag {
            let next = rect.shifted(p.x - start.x, p.y - start.y);
            if self.placement.rect != next {
                self.window.position(next);
                self.placement.rect = next;
            }
        }
    }

    fn menu(&self, owner: HWND, l: Locale) -> usize {
        let menu = window::Menu::new();
        menu.item(1, l.text("复制原图", "Copy at original size"), false);
        menu.item(2, l.text("另存为 PNG…", "Save as PNG…"), false);
        menu.item(3, l.text("继续标注", "Annotate again"), false);
        menu.separator();
        menu.item(4, l.text("放大", "Zoom in"), false);
        menu.item(5, l.text("缩小", "Zoom out"), false);
        menu.item(6, l.text("原始尺寸", "Actual size"), false);
        menu.separator();
        for (i, (alpha, value)) in OPACITY.iter().zip([100, 85, 70, 50, 30]).enumerate() {
            menu.item(
                10 + i,
                &format!("{} {value}%", l.text("不透明度", "Opacity")),
                self.placement.alpha == *alpha,
            );
        }
        menu.separator();
        menu.item(
            7,
            l.text("锁定位置", "Lock position"),
            self.placement.locked,
        );
        menu.item(
            8,
            l.text(
                "鼠标穿透（从托盘恢复）",
                "Click through (restore from tray)",
            ),
            self.placement.pass,
        );
        menu.item(9, l.text("关闭贴图", "Close pin"), false);
        let previous = unsafe { GetForegroundWindow() };
        unsafe {
            SetForegroundWindow(owner);
        }
        let id = menu.choose(owner, window::cursor());
        unsafe {
            PostMessageW(owner, WM_NULL, 0, 0);
            if GetForegroundWindow() == owner && !previous.is_null() && previous != owner {
                SetForegroundWindow(previous);
            }
        }
        id
    }
}

// Only one pin can own the pointer. A short grace period lets it cross the
// small gap between the pin and its non-activating tool window.
struct Dock {
    bar: toolbar::PinBar,
    pin: HWND,
    display: Display,
    left: Option<Instant>,
}
impl Dock {
    fn open(pin: &Pin, l: Locale) -> Option<Self> {
        let screens = displays();
        if screens.is_empty() {
            return None;
        }
        let display = nearest(&screens, pin.placement.rect.center());
        let hwnd = pin.window.0;
        let bar = toolbar::PinBar::new(hwnd, l).ok()?;
        if unsafe { SetTimer(hwnd, HOVER, 80, None) } == 0 {
            return None;
        }
        let mut dock = Self {
            bar,
            pin: hwnd,
            display,
            left: None,
        };
        dock.refresh(pin.placement);
        Some(dock)
    }

    fn refresh(&mut self, state: Placement) {
        self.bar
            .show(state.rect, self.display, state.locked, state.alpha != 255);
    }

    fn expired(&mut self, r: Rect, point: Point, now: Instant) -> bool {
        if r.contains(point) || self.bar.bounds().is_some_and(|b| b.contains(point)) {
            self.left = None;
            false
        } else {
            now.duration_since(*self.left.get_or_insert(now)) >= Duration::from_millis(180)
        }
    }
}
impl Drop for Dock {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.pin, HOVER);
        }
    }
}

#[derive(Default)]
pub(super) struct Pins {
    dock: Option<Dock>,
    list: Vec<Pin>,
    sequence: u64,
}

fn fits(count: usize, used: usize, extra: usize) -> bool {
    count < MAX_COUNT && used.checked_add(extra).is_some_and(|n| n <= PIN_BUDGET)
}

impl Pins {
    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn menu(&self, l: Locale) -> Vec<(String, Manage)> {
        let mut items = Vec::new();
        if self.list.is_empty() {
            return items;
        }
        if self.list.iter().any(|p| p.hidden) {
            items.push((l.text("显示全部贴图", "Show all pins").into(), Manage::Show));
        }
        if self.list.iter().any(|p| !p.hidden) {
            items.push((l.text("隐藏全部贴图", "Hide all pins").into(), Manage::Hide));
        }
        items.push((
            l.text("取消全部穿透", "Disable all click-through").into(),
            Manage::Recover,
        ));
        for pin in &self.list {
            let r = pin.image.rect;
            items.push((
                format!(
                    "{} #{}   ·   {} × {}",
                    l.text("定位", "Locate"),
                    pin.id,
                    r.width(),
                    r.height()
                ),
                Manage::Locate(pin.id),
            ));
        }
        items.push((
            l.text("关闭全部贴图…", "Close all pins…").into(),
            Manage::CloseAll,
        ));
        items
    }

    pub fn image(&self, id: u64) -> Option<(Arc<Frame>, Point)> {
        self.list
            .iter()
            .find(|p| p.id == id)
            .map(|p| (p.image.clone(), p.placement.rect.center()))
    }

    pub fn check(&self, region: Rect, reopen: Option<u64>) -> Result<(), Failure> {
        let extra = bytes(region).ok_or(Failure::Size)?;
        let mut count = 0;
        let mut used = 0;
        for p in &self.list {
            if reopen != Some(p.id) {
                count += 1;
                used += p.image.data.len();
            }
        }
        if fits(count, used, extra) {
            Ok(())
        } else {
            Err(Failure::Pin)
        }
    }

    pub fn insert(
        &mut self,
        image: Arc<Frame>,
        reopen: Option<u64>,
        screens: &[Display],
    ) -> Result<(), Failure> {
        let r = image.rect;
        self.check(r, reopen)?;
        if let Some(id) = reopen {
            let p = self
                .list
                .iter_mut()
                .find(|p| p.id == id)
                .ok_or(Failure::Pin)?;
            let previous = p.placement.rect;
            let scale = previous.width().max(previous.height()) as f64
                / p.image.rect.width().max(p.image.rect.height()) as f64;
            let (w, h) = dimensions(r, scale);
            let rect = Rect::at(p.placement.rect.start(), w, h);
            let placement = Placement {
                rect,
                ..p.placement
            }
            .recover(r, screens, false);
            Pin::display(p.window.0, &image, placement)?;
            p.placement = placement;
            p.image = image;
        } else {
            let screen = nearest(screens, r.center());
            let placement = Placement::fit(r, screen.work, r.start());
            let id = self.sequence + 1;
            let window = window::Window::new(
                window::PIN,
                null_mut(),
                placement.rect,
                &format!("Disland · #{id}"),
            )?;
            Pin::display(window.0, &image, placement)?;
            self.list.push(Pin {
                id,
                window,
                image,
                placement,
                drag: None,
                opacity_remainder: 0,
                hidden: false,
                visible: false,
            });
            self.sequence = id;
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        self.dock = None;
        for p in &mut self.list {
            p.show(false);
        }
    }

    pub fn all_hidden(&self) -> bool {
        self.list
            .iter()
            .all(|p| unsafe { IsWindowVisible(p.window.0) == 0 })
    }

    pub fn raise_visible(&self) {
        for pin in self.list.iter().filter(|p| p.visible) {
            pin.raise();
        }
    }

    pub fn sync(&mut self, owner: HWND) {
        if self.list.is_empty() {
            return;
        }
        let screens = super::super::screen::all();
        let covered: Vec<Rect> = screens
            .iter()
            .filter(|s| s.covered(owner))
            .map(|s| s.full.into())
            .collect();
        for p in &mut self.list {
            let blocked = covered
                .iter()
                .any(|r| r.intersect(p.placement.rect).is_some());
            p.show(!p.hidden && !blocked);
            if !p.visible && self.dock.as_ref().is_some_and(|d| d.pin == p.window.0) {
                self.dock = None;
            }
        }
    }

    pub fn relocate(&mut self, screens: &[Display]) {
        self.dock = None;
        if screens.is_empty() {
            return;
        }
        for p in &mut self.list {
            p.stop_drag();
            let _ = p.update(p.placement.recover(p.image.rect, screens, false));
        }
    }

    pub fn manage(&mut self, action: Manage, owner: HWND, l: Locale) -> Result<(), Failure> {
        self.dock = None;
        if action == Manage::CloseAll
            && window::confirm(
                owner,
                l.text(
                    "关闭全部贴图？未保存的图像会丢失。",
                    "Close all pins? Unsaved images will be discarded.",
                ),
            )
        {
            self.list.clear();
        }
        let screens = displays();
        for p in &mut self.list {
            match action {
                Manage::Show => p.hidden = false,
                Manage::Hide => p.hidden = true,
                Manage::Recover => p.update(Placement {
                    pass: false,
                    ..p.placement
                })?,
                Manage::Locate(id) if p.id == id && !screens.is_empty() => {
                    p.hidden = false;
                    let area = nearest(&screens, window::cursor()).work;
                    let mut placement = p.placement.recover(p.image.rect, &screens, true);
                    let r = placement.rect;
                    placement.rect = Rect::at(
                        area.center().shift(-r.width() / 2, -r.height() / 2),
                        r.width(),
                        r.height(),
                    );
                    placement.pass = false;
                    p.update(placement.recover(p.image.rect, &screens, true))?;
                    p.window.position(p.placement.rect);
                }
                _ => {}
            }
        }
        self.sync(owner);
        Ok(())
    }

    pub fn owns(&self, hwnd: HWND) -> bool {
        self.list.iter().any(|p| p.window.0 == hwnd)
            || self.dock.as_ref().is_some_and(|d| d.bar.owns(hwnd))
    }

    // Both the hover controls and the context menu operate on the original
    // flattened image. Zoom and opacity only affect the displayed window.
    fn command(&mut self, i: usize, action: Action) -> Result<Event, Failure> {
        let p = &mut self.list[i];
        let mut state = p.placement;
        if !matches!(action, Action::Lock | Action::Opacity | Action::Actual) {
            self.dock = None;
        }
        match action {
            Action::EditPin => return Ok(Event::Edit(p.id)),
            Action::Copy => return Ok(Event::Copy(p.image.clone())),
            Action::Save => return Ok(Event::Save(p.image.clone())),
            Action::Actual => {
                let r = p.image.rect;
                state = state.zoom(
                    r,
                    state.rect.center(),
                    r.width().max(r.height()) as f64
                        / state.rect.width().max(state.rect.height()) as f64,
                );
            }
            Action::Opacity => {
                p.opacity_remainder = 0;
                state.alpha = OPACITY
                    .into_iter()
                    .find(|&a| a < state.alpha)
                    .unwrap_or(255)
            }
            Action::Lock => state.locked = !state.locked,
            Action::ClosePin => {
                self.list.remove(i);
                return Ok(Event::Changed);
            }
            _ => return Ok(Event::Pass),
        }
        p.update(state)?;
        if let Some(dock) = &mut self.dock {
            dock.refresh(state);
        }
        Ok(Event::Handled)
    }

    pub fn handle(&mut self, msg: &MSG, owner: HWND, l: Locale) -> Result<Event, Failure> {
        if let Some(dock) = &mut self.dock
            && dock.bar.owns(msg.hwnd)
        {
            if msg.message == WM_MOUSEMOVE {
                dock.bar.hover(msg.hwnd);
            }
            if let Some(a) = dock.bar.click(msg)
                && let Some(i) = self.list.iter().position(|p| p.window.0 == dock.pin)
            {
                return self.command(i, a);
            }
            return Ok(Event::Pass);
        }
        let Some(i) = self.list.iter().position(|p| p.window.0 == msg.hwnd) else {
            return Ok(Event::Pass);
        };
        let p = &mut self.list[i];
        let mut state = p.placement;
        match msg.message {
            window::CLOSE => return self.command(i, Action::ClosePin),
            WM_MOUSEMOVE if p.visible && p.drag.is_none() && !state.pass => {
                if let Some(d) = &mut self.dock
                    && d.pin == msg.hwnd
                {
                    d.left = None;
                    d.bar.hover(msg.hwnd);
                } else {
                    self.dock = Dock::open(p, l);
                }
            }
            WM_TIMER if msg.wParam == HOVER => {
                if let Some(d) = &mut self.dock
                    && d.pin == msg.hwnd
                    && d.expired(state.rect, window::cursor(), Instant::now())
                {
                    self.dock = None;
                }
            }
            WM_LBUTTONDOWN if !state.locked && !state.pass => {
                self.dock = None;
                // A NOACTIVATE window cannot retain foreground mouse capture
                // outside its client area. Poll only for the duration of a drag.
                if unsafe { SetTimer(msg.hwnd, DRAG, 16, None) } != 0 {
                    p.drag = Some((window::mouse(msg), state.rect));
                    p.window.position(state.rect);
                }
            }
            WM_TIMER if msg.wParam == DRAG && p.drag.is_some() => {
                if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0 {
                    p.motion(window::cursor());
                } else {
                    p.stop_drag();
                    self.relocate(&displays());
                }
            }
            WM_LBUTTONUP if p.drag.is_some() => {
                p.motion(window::mouse(msg));
                p.stop_drag();
                self.relocate(&displays());
            }
            WM_MOUSEWHEEL => {
                let delta = (msg.wParam >> 16) as i16;
                // The non-activating pin may not have keyboard focus. Use the
                // modifier from this event and preserve fractional wheel input.
                if msg.wParam & MK_SHIFT != 0 {
                    p.opacity_remainder += i32::from(delta) * 16;
                    let change = p.opacity_remainder / WHEEL_DELTA as i32;
                    p.opacity_remainder %= WHEEL_DELTA as i32;
                    state.alpha = (i32::from(state.alpha) + change).clamp(50, 255) as u8;
                } else {
                    p.opacity_remainder = 0;
                    state = state.zoom(
                        p.image.rect,
                        window::mouse(msg),
                        1.12f64.powf(delta as f64 / WHEEL_DELTA as f64),
                    );
                }
                p.update(state)?;
                if let Some(d) = &mut self.dock
                    && d.pin == msg.hwnd
                {
                    d.refresh(state);
                }
            }
            WM_RBUTTONUP if !state.pass => {
                self.dock = None;
                p.opacity_remainder = 0;
                p.stop_drag();
                let center = state.rect.center();
                match p.menu(owner, l) {
                    1 => return self.command(i, Action::Copy),
                    2 => return self.command(i, Action::Save),
                    3 => return self.command(i, Action::EditPin),
                    4 => state = state.zoom(p.image.rect, center, 1.25),
                    5 => state = state.zoom(p.image.rect, center, 0.8),
                    6 => return self.command(i, Action::Actual),
                    7 => return self.command(i, Action::Lock),
                    8 => state.pass = true,
                    9 => return self.command(i, Action::ClosePin),
                    id @ 10..=14 => state.alpha = OPACITY[id - 10],
                    _ => return Ok(Event::Handled),
                }
                p.update(state)?;
            }
            _ => return Ok(Event::Pass),
        }
        Ok(Event::Handled)
    }
}

#[cfg(test)]
pub(super) fn verify_interaction(pins: &mut Pins, hwnd: HWND, owner: HWND) {
    let l = Locale::Chinese;
    let initial = pins.list[0].placement;
    for (delta, alpha) in [(-60i16, 247), (-60, 239), (-240, 207), (360, 255)] {
        let wheel = MSG {
            hwnd,
            message: WM_MOUSEWHEEL,
            wParam: MK_SHIFT | ((delta as u16 as usize) << 16),
            ..Default::default()
        };
        pins.handle(&wheel, owner, l).unwrap();
        assert_eq!(pins.list[0].placement.alpha, alpha);
        assert_eq!(pins.list[0].placement.rect, initial.rect);
    }
    let press = MSG {
        hwnd,
        message: WM_LBUTTONDOWN,
        lParam: (10 << 16) | 10,
        ..Default::default()
    };
    let release = MSG {
        hwnd,
        message: WM_LBUTTONUP,
        lParam: (25 << 16) | 35,
        ..Default::default()
    };
    pins.handle(&press, owner, l).unwrap();
    pins.handle(&release, owner, l).unwrap();
    let pos = pins.list[0].placement;
    assert_eq!(pos.rect, initial.rect.shifted(25, 15));
    assert!(pins.list[0].drag.is_none());
    pins.list[0]
        .update(Placement {
            locked: true,
            alpha: 128,
            ..pos
        })
        .unwrap();
    pins.handle(&press, owner, l).unwrap();
    assert!(pins.list[0].drag.is_none());
    pins.list[0]
        .update(Placement { pass: true, ..pos })
        .unwrap();
    let style = || unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 };
    assert_ne!(style() & WS_EX_TRANSPARENT, 0);
    pins.manage(Manage::Recover, owner, l).unwrap();
    assert_eq!(style() & WS_EX_TRANSPARENT, 0);
    assert!(!pins.list[0].placement.pass);
    assert_ne!(style() & WS_EX_NOACTIVATE, 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_preserves_actual_size_and_tiny_images_can_zoom() {
        let work = Rect::new(-100, 0, 700, 600);
        let image = work.expand(-2);
        let p = Placement::fit(image, work, image.start());
        assert_eq!(p.rect, image);
        let tiny = Rect::new(0, 5, 1, 6);
        let p = Placement::fit(tiny, work, tiny.start());
        let bigger = p.zoom(tiny, tiny.start(), 1.12);
        assert_eq!(bigger.rect.width(), 2);
        assert_eq!(bigger.zoom(tiny, tiny.start(), 0.89).rect, tiny);
    }

    #[test]
    fn zoom_is_anchored_and_lock_only_fixes_position() {
        let r = Rect::new(-800, -200, -400, 100);
        let initial = Placement::fit(r, r.expand(200), r.start());
        let p = r.start().shift(80, 100);
        let next = initial.zoom(r, p, 2.);
        assert_eq!(next.rect.start(), p.shift(-160, -200));
        assert_eq!(next.rect.width(), 800);
        let locked = Placement {
            locked: true,
            ..initial
        }
        .zoom(r, p, 2.);
        assert_eq!(locked.rect.start(), initial.rect.start());
        assert_eq!(locked.rect.width(), 800);
        assert_eq!(next.zoom(r, p, 0.5).rect, r);
    }

    #[test]
    fn unplugged_screen_moves_pin_to_remaining_work_area() {
        let r = Rect::new(-950, 50, -500, 300);
        let p = Placement::fit(r, r.expand(200), r.start());
        let work = Rect::new(0, 0, 380, 420);
        let moved = p.recover(
            r,
            &[Display {
                full: work.expand(10),
                work,
                dpi: 144,
            }],
            false,
        );
        assert_eq!(moved.rect.intersect(work), Some(moved.rect));
        assert!(moved.rect.width() < r.width());
    }

    #[test]
    fn limits_do_not_evict_existing_pins_or_overflow() {
        assert!(fits(MAX_COUNT - 1, PIN_BUDGET - 4, 4));
        assert!(!fits(MAX_COUNT, 0, 4));
        assert!(!fits(0, PIN_BUDGET - 3, 4));
        assert!(!fits(1, usize::MAX, 4));
    }
}
