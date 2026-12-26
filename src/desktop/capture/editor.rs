use super::*;

mod model;
mod preview;
mod text;
use model::Model;
use std::ptr::{null, null_mut};
use toolbar::{Action, Tool, Toolbar};
use windows_sys::Win32::{
    Graphics::Gdi::InvalidateRect,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

struct Pane {
    canvas: render::Canvas,
    window: window::Window,
    display: Display,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Intent {
    Pass,
    Stay,
    Finish(Action),
}

pub(super) struct Editor {
    // Drop all child and owned windows before the owner.
    text: Option<text::Text>,
    pending_activation: Option<(HWND, Instant)>,
    bar: Toolbar,
    panes: Vec<Pane>,
    host: Display,
    locale: Locale,
    tiles: Tiles,
    model: Model,
    show_bar: bool,
    wheel_remainder: i32,
    trimmed: bool,
    pub reopen: Option<u64>,
    pub error: Option<Failure>,
    pub busy: bool,
}

impl Editor {
    pub fn open(
        snapshot: backend::Snapshot,
        screens: &[Display],
        locale: Locale,
        full: bool,
        reopen: Option<u64>,
        pointer: Point,
    ) -> Result<Self, Failure> {
        let previous = unsafe { GetForegroundWindow() };
        let host = nearest(screens, pointer);
        let image = snapshot.tiles.first().ok_or(Failure::Capture)?.rect;
        let view = if reopen.is_some() {
            let area = host
                .full
                .expand(-(host.full.width().min(host.full.height()) / 10));
            let scale = View::fit(image, area).scale.min(1.);
            let pos = area.center().shift(
                -(image.width() as f32 * scale / 2.) as i32,
                -(image.height() as f32 * scale / 2.) as i32,
            );
            View {
                image: image.start(),
                screen: pos,
                scale,
            }
        } else {
            View::desktop()
        };
        let region = if reopen.is_some() {
            Some(image)
        } else {
            full.then_some(host.full)
        };
        let mut model = Model::new(
            snapshot.tiles.iter().map(|t| t.rect).collect(),
            snapshot.windows,
            view,
            region,
            reopen.is_some(),
        );
        model.motion(pointer);
        let mut panes = Vec::new();
        for &display in screens {
            let window = window::Window::new(
                window::OVERLAY,
                null_mut(),
                display.full,
                locale.text("Disland · 截图编辑", "Disland · Capture editor"),
            )?;
            let mut canvas =
                render::Canvas::window(window.0, display.full).map_err(|_| Failure::Draw)?;
            canvas
                .cache(&snapshot.tiles, view)
                .map_err(|_| Failure::Draw)?;
            panes.push(Pane {
                window,
                canvas,
                display,
            });
        }
        let owner = panes
            .iter()
            .find(|p| p.display == host)
            .ok_or(Failure::Capture)?
            .window
            .0;
        let bar = Toolbar::new(owner, locale, reopen.is_some())?;
        let mut editor = Self {
            panes,
            bar,
            host,
            locale,
            tiles: snapshot.tiles,
            model,
            text: None,
            pending_activation: None,
            show_bar: true,
            wheel_remainder: 0,
            trimmed: reopen.is_some(),
            reopen,
            error: None,
            busy: false,
        };
        for pane in &editor.panes {
            pane.window.show(true);
            editor.draw(pane)?;
        }
        focus_overlay(owner);
        // Windows may deny foreground activation after input in another
        // app (for example during a countdown). Keep the first click usable
        // without repeatedly requesting focus or hiding a later app switch.
        let foreground = unsafe { GetForegroundWindow() };
        if !previous.is_null() && foreground == previous && !editor.owns(foreground) {
            editor.pending_activation = Some((previous, Instant::now()));
        }
        editor.refresh();
        Ok(editor)
    }

    pub fn waiting_for_click(&mut self, foreground: HWND) -> bool {
        let Some((previous, since)) = self.pending_activation else {
            return false;
        };
        if foreground == previous && since.elapsed() < Duration::from_secs(30) {
            return true;
        }
        self.pending_activation = None;
        self.invalidate();
        false
    }

    pub fn owns(&self, hwnd: HWND) -> bool {
        self.panes.iter().any(|p| p.window.0 == hwnd)
            || self.bar.owns(hwnd)
            || self.text.as_ref().is_some_and(|t| t.hwnd == hwnd)
    }

    pub fn owner(&self) -> HWND {
        self.panes
            .iter()
            .find(|p| p.display == self.host)
            .unwrap_or(&self.panes[0])
            .window
            .0
    }

    pub fn modified(&self) -> bool {
        self.model.doc.as_ref().is_some_and(Document::can_undo)
    }

    pub fn picture(&self) -> Option<worker::Picture> {
        Some(worker::Picture::Edits(
            self.tiles.clone(),
            self.model.doc.as_ref()?.scene.clone(),
        ))
    }

    pub fn region(&self) -> Option<Rect> {
        self.model.region()
    }

    pub fn trim(&mut self) -> Option<worker::Job> {
        if !self.model.locked || self.trimmed {
            return None;
        }
        let r = self.model.doc.as_ref()?.scene.rect;
        self.trimmed = true;
        Some(worker::Job::Trim(self.tiles.clone(), r))
    }

    pub fn trimmed(&mut self, tiles: Tiles) -> Result<(), Failure> {
        self.tiles = tiles;
        for pane in &mut self.panes {
            pane.canvas
                .cache(&self.tiles, self.model.view)
                .map_err(|_| Failure::Draw)?;
        }
        self.refresh();
        Ok(())
    }

    fn draw(&self, pane: &Pane) -> Result<(), Failure> {
        pane.canvas.start();
        let result = preview::paint(self, pane.display, &pane.canvas);
        let end = pane.canvas.end();
        result.and(end).map_err(|_| Failure::Draw)
    }

    fn invalidate(&self) {
        for p in &self.panes {
            unsafe {
                InvalidateRect(p.window.0, null(), 0);
            }
        }
    }

    // Exercise the exact preview path on a WIC target. Desktop readback is
    // unavailable on an inactive desktop and would invalidate test isolation.
    #[cfg(test)]
    pub(super) fn preview_image(&self, display: Display) -> Frame {
        let mut image = Frame::blank(display.full).unwrap();
        render::paint_image(&mut image, |canvas| {
            canvas.cache(&self.tiles, self.model.view)?;
            canvas.background();
            preview::paint(self, display, canvas)
        })
        .unwrap();
        image
    }

    pub fn refresh(&mut self) {
        if let Some(doc) = &self.model.doc {
            self.bar.update(toolbar::State {
                tool: self.model.tool,
                properties: self.model.properties(),
                style: self.model.style,
                undo: doc.can_undo(),
                redo: doc.can_redo(),
                selected: self.model.selected.is_some(),
                region: self.model.view.rect(doc.scene.rect),
                display: self.host,
                visible: self.show_bar
                    && self.text.is_none()
                    && !self.model.dragging()
                    && !self.busy,
            });
        } else {
            self.bar.hide();
        }
        self.invalidate();
    }

    fn finish_text(&mut self, accept: bool) -> Result<(), Failure> {
        if let Some(text) = self.text.take() {
            if accept && let Some(mark) = text.read() {
                if let Some(i) = text.index {
                    let doc = self.model.doc.as_mut().ok_or(Failure::Size)?;
                    self.model.style = mark.style;
                    doc.replace(i, Some(mark));
                    self.model.selected = Some(i);
                } else {
                    self.model.add(mark)?;
                }
            }
            drop(text);
            unsafe {
                SetFocus(self.owner());
            }
        }
        Ok(())
    }

    fn escape(&mut self) -> Result<Intent, Failure> {
        if self.text.is_some() {
            self.finish_text(false)?;
        } else if self.model.abandon() {
            unsafe {
                ReleaseCapture();
            }
        } else if self.model.selected.take().is_some() || self.model.tool != Tool::Select {
            self.model.tool = Tool::Select;
        } else {
            return Ok(Intent::Finish(Action::Cancel));
        }
        self.refresh();
        Ok(Intent::Stay)
    }

    fn action(&mut self, action: Action) -> Result<Intent, Failure> {
        if self.model.dragging() {
            return Ok(Intent::Stay);
        }
        self.finish_text(!matches!(action, Action::Cancel))?;
        self.error = None;
        match action {
            Action::Cancel => return Ok(Intent::Finish(action)),
            Action::Tool(_) => {
                self.wheel_remainder = 0;
                self.show_bar = true;
                self.model.change(action);
            }
            Action::Retake if self.reopen.is_some() => {}
            Action::Copy | Action::Save | Action::Pin | Action::Retake => {
                if self.model.doc.is_some() {
                    // A modal picker or confirmation may be cancelled. The
                    // inline editor has already committed and hidden itself.
                    self.refresh();
                    return Ok(Intent::Finish(action));
                }
            }
            _ => self.model.change(action),
        }
        self.refresh();
        Ok(Intent::Stay)
    }

    fn key(&mut self, msg: &MSG) -> Result<Intent, Failure> {
        let key = msg.wParam as VIRTUAL_KEY;
        let ctrl = window::down(VK_CONTROL);
        let shift = window::down(VK_SHIFT);
        if let Some(text) = &self.text
            && text.hwnd == msg.hwnd
        {
            if text.composing() {
                return Ok(Intent::Pass);
            }
            if key == VK_ESCAPE {
                return self.escape();
            }
            if key == VK_RETURN && !shift {
                self.finish_text(true)?;
                self.refresh();
                return Ok(Intent::Stay);
            }
            if ctrl && key == VK_A {
                text.select_all();
                return Ok(Intent::Stay);
            }
            if ctrl && matches!(key, VK_S | VK_T) {
                return self.action(if key == VK_S {
                    Action::Save
                } else {
                    Action::Pin
                });
            }
            return Ok(Intent::Pass);
        }
        if key == VK_ESCAPE {
            return self.escape();
        }
        if self.model.dragging() {
            return Ok(Intent::Stay);
        }
        if !ctrl
            && !shift
            && !window::down(VK_MENU)
            && self.model.doc.is_some()
            && let Some(tool) = Tool::for_key(key)
        {
            if self.bar.owns(unsafe { GetFocus() }) {
                unsafe {
                    SetFocus(self.owner());
                }
            }
            return self.action(Action::Tool(tool));
        }
        if key == VK_TAB {
            self.show_bar = true;
            self.refresh();
            self.bar.focus(shift);
            self.invalidate();
            return Ok(Intent::Stay);
        }
        if self.bar.owns(msg.hwnd) && matches!(key, VK_RETURN | VK_SPACE) {
            unsafe {
                SendMessageW(msg.hwnd, BM_CLICK, 0, 0);
            }
            return Ok(Intent::Stay);
        }
        if key == VK_SPACE && !ctrl {
            self.show_bar = !self.show_bar;
            self.refresh();
            return Ok(Intent::Stay);
        }
        let action = match (ctrl, key) {
            (true, VK_C) | (false, VK_RETURN) => Action::Copy,
            (true, VK_S) => Action::Save,
            (true, VK_T) => Action::Pin,
            (true, VK_Y) => Action::Redo,
            (true, VK_Z) if shift => Action::Redo,
            (true, VK_Z) => Action::Undo,
            (false, VK_DELETE) => Action::Remove,
            (false, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => {
                let d = if shift { 10 } else { 1 };
                let (x, y) = match key {
                    VK_LEFT => (-d, 0),
                    VK_RIGHT => (d, 0),
                    VK_UP => (0, -d),
                    _ => (0, d),
                };
                self.model.nudge(x, y);
                self.refresh();
                return Ok(Intent::Stay);
            }
            _ => return Ok(Intent::Pass),
        };
        self.action(action)
    }

    fn motion(&mut self, p: Point) {
        self.model.motion(p);
        if let Some(pane) = self.panes.iter().find(|pane| pane.display.full.contains(p)) {
            self.host = pane.display;
        }
    }

    fn cursor(&self, p: Point, dpi: u32) -> *const u16 {
        let Some(doc) = &self.model.doc else {
            return IDC_CROSS;
        };
        let region = self.model.view.rect(doc.scene.rect);
        if self.model.tool == Tool::Select
            && let Some(grip) = region.handle(p, (dpi * 6 / 96).max(4) as i32)
        {
            return match grip {
                Grip(0, _) => IDC_SIZENS,
                Grip(_, 0) => IDC_SIZEWE,
                Grip(x, y) if x == y => IDC_SIZENWSE,
                _ => IDC_SIZENESW,
            };
        }
        if region.contains(p) {
            match self.model.tool {
                Tool::Text => return IDC_IBEAM,
                Tool::Select
                    if !self.model.locked
                        || doc.scene.hit(self.model.view.unproject(p)).is_some() =>
                {
                    return IDC_SIZEALL;
                }
                _ => {}
            }
        }
        IDC_CROSS
    }

    fn set_cursor(&self, hwnd: HWND, p: Point) {
        let dpi = self
            .panes
            .iter()
            .find(|pane| pane.window.0 == hwnd)
            .map_or(self.host.dpi, |pane| pane.display.dpi);
        let cursor = self.cursor(p, dpi);
        // Store only a standard cursor resource ID in the class' extra slot.
        unsafe {
            if GetWindowLongPtrW(hwnd, 0) != cursor as isize {
                SetWindowLongPtrW(hwnd, 0, cursor as isize);
                SetCursor(LoadCursorW(null_mut(), cursor));
            }
        }
    }

    fn press(&mut self, msg: &MSG) -> Result<(), Failure> {
        self.finish_text(true)?;
        self.wheel_remainder = 0;
        self.error = None;
        self.motion(window::mouse(msg));
        focus_overlay(msg.hwnd);
        if self.model.press((self.host.dpi * 6 / 96).max(4) as i32) {
            let r = self.region().ok_or(Failure::Size)?;
            let p = r.clamp_point(self.model.view.unproject(self.model.pointer));
            self.text = Some(text::Text::new(msg.hwnd, self.host, p, &self.model)?);
        } else if self.model.dragging() {
            unsafe {
                SetCapture(msg.hwnd);
            }
        }
        self.refresh();
        Ok(())
    }

    pub fn handle(&mut self, msg: &MSG) -> Result<Intent, Failure> {
        let hwnd = msg.hwnd;
        if matches!(msg.message, WM_LBUTTONDOWN | WM_KEYDOWN | window::CLICK) {
            self.pending_activation = None;
        }
        if msg.message == window::REPAINT {
            if let Some(pane) = self.panes.iter().find(|p| p.window.0 == hwnd) {
                self.draw(pane)?;
            }
            return Ok(Intent::Stay);
        }
        if self.busy {
            if (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg.message)
                || (WM_KEYFIRST..=WM_KEYLAST).contains(&msg.message)
                || msg.message == window::CLOSE
            {
                return Ok(Intent::Stay);
            }
            return Ok(Intent::Pass);
        }
        match msg.message {
            window::TEXT_CHANGE => {
                if let Some(t) = &mut self.text
                    && t.hwnd == msg.lParam as HWND
                {
                    let old = t.bounds;
                    t.reflow();
                    if t.bounds != old {
                        self.invalidate();
                    }
                }
                return Ok(Intent::Stay);
            }
            window::CLOSE => return Ok(Intent::Finish(Action::Cancel)),
            WM_KEYDOWN => return self.key(msg),
            WM_MOUSEWHEEL
                if self.model.doc.is_some()
                    && self.text.is_none()
                    && !self.model.dragging()
                    && self.model.properties().adjustable() =>
            {
                let pointer = window::mouse(msg);
                if self.bar.contains(pointer)
                    || !self
                        .region()
                        .is_some_and(|r| self.model.view.rect(r).contains(pointer))
                {
                    self.wheel_remainder = 0;
                    return Ok(Intent::Stay);
                }
                self.wheel_remainder += (msg.wParam >> 16) as i16 as i32;
                let steps = self.wheel_remainder / WHEEL_DELTA as i32;
                self.wheel_remainder %= WHEEL_DELTA as i32;
                let widths = toolbar::WIDTHS;
                if steps != 0
                    && let Some(i) = widths.iter().position(|&n| n == self.model.style.width)
                {
                    let next = (i as i32 + steps).clamp(0, widths.len() as i32 - 1) as usize;
                    if i != next {
                        return self.action(Action::Width(widths[next]));
                    }
                }
                return Ok(Intent::Stay);
            }
            window::CLICK if self.bar.owns(hwnd) => {
                if let Some(action) = self.bar.click(hwnd, msg.wParam, msg.lParam as HWND) {
                    if !window::down(VK_SPACE) && !window::down(VK_RETURN) {
                        unsafe {
                            SetFocus(self.owner());
                        }
                    }
                    return self.action(action);
                }
            }
            WM_MOUSEMOVE => self.bar.hover(hwnd),
            _ => {}
        }
        if !self.panes.iter().any(|p| p.window.0 == hwnd) {
            return Ok(Intent::Pass);
        }
        match msg.message {
            WM_LBUTTONDOWN => self.press(msg)?,
            WM_MOUSEMOVE => {
                if !self.model.dragging() {
                    self.set_cursor(hwnd, window::mouse(msg));
                }
                if self.model.dragging() || self.model.doc.is_none() {
                    self.motion(window::mouse(msg));
                    self.invalidate();
                }
            }
            WM_LBUTTONUP if self.model.dragging() => {
                self.motion(window::mouse(msg));
                unsafe {
                    ReleaseCapture();
                }
                self.model.release()?;
                self.refresh();
            }
            WM_RBUTTONUP => return self.escape(),
            window::LOST_DRAG if unsafe { GetCapture() }.is_null() && self.model.abandon() => {
                self.refresh();
            }
            _ => return Ok(Intent::Pass),
        }
        Ok(Intent::Stay)
    }
}

fn focus_overlay(hwnd: HWND) {
    if !window::input_desktop() {
        return;
    }
    unsafe {
        if GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
        }
        if GetFocus() != hwnd {
            SetFocus(hwnd);
        }
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if self.owns(unsafe { GetCapture() }) {
            unsafe {
                ReleaseCapture();
            }
        }
    }
}
