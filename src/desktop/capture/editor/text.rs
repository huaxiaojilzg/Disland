use super::*;
use windows_sys::Win32::{
    Foundation::SIZE,
    Graphics::Gdi::*,
    UI::{
        Controls::{EM_SCROLLCARET, EM_SETLIMITTEXT, EM_SETRECTNP, EM_SETSEL},
        Input::Ime::*,
    },
};

pub(super) struct Text {
    pub hwnd: HWND,
    pub index: Option<usize>,
    pub bounds: Rect,
    font: HFONT,
    size: i32,
    display: Display,
    view: View,
    origin: Point,
    region: Rect,
    style: Style,
}

impl Text {
    pub fn new(
        owner: HWND,
        display: Display,
        origin: Point,
        model: &Model,
    ) -> Result<Self, Failure> {
        let scene = &model.doc.as_ref().ok_or(Failure::Size)?.scene;
        let index = scene
            .hit(origin)
            .filter(|&i| matches!(scene.marks[i].shape, Shape::Text(_)));
        let existing = index.map(|i| &scene.marks[i]);
        let style = existing.map_or(model.style, |m| m.style);
        let start = existing.map_or(origin, |m| m.start);
        let content = if let Some(Mark {
            shape: Shape::Text(text),
            ..
        }) = existing
        {
            wide(&text.replace('\n', "\r\n"))
        } else {
            wide("")
        };
        let size = (style.font() as f32 * model.view.scale)
            .round()
            .clamp(12., 96.) as i32;
        unsafe {
            let hwnd = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                content.as_ptr(),
                WS_CHILD | (ES_AUTOHSCROLL | ES_AUTOVSCROLL | ES_MULTILINE | ES_WANTRETURN) as u32,
                0,
                0,
                1,
                1,
                owner,
                null_mut(),
                null_mut(),
                null(),
            );
            if hwnd.is_null() {
                return Err(Failure::Draw);
            }
            // This EDIT keeps its own IME association. The drawing surface
            // underneath it handles letter shortcuts independently.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, style.color as isize);
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            );
            if !font.is_null() {
                SendMessageW(hwnd, WM_SETFONT, font as usize, 0);
            }
            SendMessageW(hwnd, EM_SETLIMITTEXT, 2048, 0);
            let mut input = Self {
                hwnd,
                index,
                bounds: Rect::new(0, 0, 0, 0),
                font,
                size,
                display,
                view: model.view,
                origin: start,
                region: scene.rect,
                style,
            };
            input.reflow();
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetFocus(hwnd);
            if existing.is_some() {
                input.select_all();
            }
            Ok(input)
        }
    }

    fn value(&self) -> String {
        let mut buf = [0u16; 2049];
        let n = unsafe { GetWindowTextW(self.hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize]).replace("\r\n", "\n")
    }

    // Measure the real edit font, including a final empty line. Leave
    // horizontal room for composition and scroll only on longer passages.
    pub fn reflow(&mut self) {
        let pad = (self.display.dpi * 6 / 96).max(4) as i32;
        let text = self.value();
        let mut w = self.size * 5;
        let mut line = self.size + 3;
        let mut lines = 0;
        unsafe {
            let dc = GetDC(self.hwnd);
            if dc.is_null() {
                return;
            }
            let prev = SelectObject(dc, self.font);
            let mut tm = TEXTMETRICW::default();
            if GetTextMetricsW(dc, &mut tm) != 0 {
                line = tm.tmHeight;
            }
            for s in text.split('\n') {
                lines += 1;
                let chars = wide(s);
                let mut extent = SIZE::default();
                if GetTextExtentPoint32W(dc, chars.as_ptr(), chars.len() as i32 - 1, &mut extent)
                    != 0
                {
                    w = w.max(extent.cx + self.size);
                }
            }
            SelectObject(dc, prev);
            ReleaseDC(self.hwnd, dc);
        }
        let full = self.display.full;
        let pane = self
            .view
            .rect(self.region)
            .intersect(full)
            .filter(|r| r.width() >= self.size * 4 && r.height() >= line)
            .unwrap_or(full);
        let r = Rect::at(
            self.view.project(self.origin),
            w.min(full.width() * 3 / 4),
            line * lines.clamp(1, 6) + 2,
        )
        .fit(pane)
        .expand(pad)
        .fit(full);
        if r == self.bounds {
            return;
        }
        self.bounds = r;
        let format = RECT {
            left: pad,
            top: pad,
            right: r.width() - pad,
            bottom: r.height() - pad,
        };
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOP,
                r.left - full.left,
                r.top - full.top,
                r.width(),
                r.height(),
                SWP_NOACTIVATE,
            );
            let region = CreateRoundRectRgn(0, 0, r.width() + 1, r.height() + 1, pad * 2, pad * 2);
            if !region.is_null() && SetWindowRgn(self.hwnd, region, 0) == 0 {
                DeleteObject(region);
            }
            SendMessageW(self.hwnd, EM_SETRECTNP, 0, (&raw const format) as isize);
            SendMessageW(self.hwnd, EM_SCROLLCARET, 0, 0);
            InvalidateRect(self.hwnd, null(), 1);
        }
    }

    pub fn composing(&self) -> bool {
        unsafe {
            let context = ImmGetContext(self.hwnd);
            if context.is_null() {
                return false;
            }
            let len = ImmGetCompositionStringW(context, GCS_COMPSTR, null_mut(), 0);
            ImmReleaseContext(self.hwnd, context);
            len > 0
        }
    }

    pub fn select_all(&self) {
        unsafe {
            SendMessageW(self.hwnd, EM_SETSEL, 0, -1);
        }
    }

    pub fn read(&self) -> Option<Mark> {
        let value = self.value();
        if value.trim().is_empty() {
            return None;
        }
        Some(Mark {
            shape: Shape::Text(value.into()),
            start: self.origin,
            end: self.origin,
            style: self.style,
        })
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
        }
    }
}
