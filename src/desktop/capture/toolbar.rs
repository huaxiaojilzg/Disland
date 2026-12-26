//! Native BUTTONs retain translated accessible names, keyboard focus and
//! hit testing. Their icons and contextual property strip never enter exports.
mod icons;
use super::*;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{POINT, RECT},
    Graphics::Gdi::*,
    UI::{
        Controls::*,
        Input::KeyboardAndMouse::{EnableWindow, GetFocus, IsWindowEnabled, SetFocus},
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub(super) enum Tool {
    #[default]
    Select,
    Box,
    Arrow,
    Pen,
    Number,
    Text,
    Mosaic,
    Redact,
}

impl Tool {
    pub fn key(self) -> u8 {
        match self {
            Self::Select => b'V',
            Self::Box => b'R',
            Self::Arrow => b'A',
            Self::Pen => b'P',
            Self::Text => b'T',
            Self::Number => b'N',
            Self::Mosaic => b'M',
            Self::Redact => b'B',
        }
    }

    pub fn for_key(key: u16) -> Option<Self> {
        MAIN.iter().find_map(|a| match a {
            Action::Tool(t) if u16::from(t.key()) == key => Some(*t),
            _ => None,
        })
    }

    pub fn from_shape(shape: &Shape) -> Self {
        match shape {
            Shape::Rectangle => Self::Box,
            Shape::Arrow => Self::Arrow,
            Shape::Pen(_) => Self::Pen,
            Shape::Number(_) => Self::Number,
            Shape::Text(_) => Self::Text,
            Shape::Mosaic => Self::Mosaic,
            Shape::Redact => Self::Redact,
        }
    }

    pub fn adjustable(self) -> bool {
        !matches!(self, Self::Redact | Self::Select)
    }

    fn size_label(self, width: i32, l: Locale) -> String {
        let style = Style {
            width,
            ..Style::default()
        };
        let (label, n) = match self {
            Self::Text => (l.text("字号", "Font size"), style.font()),
            Self::Number => (l.text("编号直径", "Badge diameter"), style.radius() * 2),
            Self::Mosaic => (l.text("色块边长", "Block size"), style.mosaic_block()),
            _ => return format!("{width} px"),
        };
        format!("{label} {n} px")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Action {
    Tool(Tool),
    Color(u32),
    Width(i32),
    Undo,
    Redo,
    Remove,
    Retake,
    Cancel,
    Save,
    Pin,
    Copy,
    EditPin,
    Actual,
    Lock,
    Opacity,
    ClosePin,
}

const MAIN: &[Action] = &[
    Action::Tool(Tool::Select),
    Action::Tool(Tool::Box),
    Action::Tool(Tool::Arrow),
    Action::Tool(Tool::Pen),
    Action::Tool(Tool::Text),
    Action::Tool(Tool::Number),
    Action::Tool(Tool::Mosaic),
    Action::Tool(Tool::Redact),
    Action::Undo,
    Action::Redo,
    Action::Remove,
    Action::Retake,
    Action::Cancel,
    Action::Save,
    Action::Pin,
    Action::Copy,
];
const COLORS: &[(u32, &str, &str)] = &[
    (0xff535e, "珊瑚红", "Coral"),
    (0xff993d, "橙色", "Orange"),
    (0xffd34e, "亮黄", "Yellow"),
    (0x21bf87, "青绿", "Mint"),
    (0x3691ff, "蓝色", "Blue"),
    (0x9d6fff, "紫色", "Purple"),
    (0xffffff, "白色", "White"),
    (0x101218, "黑色", "Black"),
];
pub(super) const WIDTHS: [i32; 6] = [1, 2, 3, 5, 8, 12];

const PIN: &[Action] = &[
    Action::EditPin,
    Action::Copy,
    Action::Save,
    Action::Actual,
    Action::Opacity,
    Action::Lock,
    Action::ClosePin,
];

// The window procedure is deliberately stateless. Stable child IDs describe
// the glyph, while GWLP_USERDATA stores only appearance flags, never a pointer.
const PROPERTIES: usize = 100;
const PIN_START: usize = 200;

fn by_id(id: usize) -> Option<Action> {
    let n = id.checked_sub(1)?;
    if n >= PIN_START {
        PIN.get(n - PIN_START).copied()
    } else if n >= PROPERTIES {
        let i = n - PROPERTIES;
        if i < COLORS.len() {
            Some(Action::Color(COLORS[i].0))
        } else {
            WIDTHS.get(i - COLORS.len()).copied().map(Action::Width)
        }
    } else {
        MAIN.get(n).copied()
    }
}

impl Action {
    fn label(self, l: Locale, reopen: bool) -> String {
        match self {
            Self::Tool(Tool::Select) => l.text("选择", "Select"),
            Self::Tool(Tool::Box) => l.text("矩形", "Box"),
            Self::Tool(Tool::Arrow) => l.text("箭头", "Arrow"),
            Self::Tool(Tool::Pen) => l.text("画笔", "Pen"),
            Self::Tool(Tool::Number) => l.text("编号", "Number"),
            Self::Tool(Tool::Text) => l.text("文字", "Text"),
            Self::Tool(Tool::Mosaic) => l.text("马赛克", "Mosaic"),
            Self::Tool(Tool::Redact) => l.text("遮挡", "Redact"),
            Self::Remove => l.text("删除", "Delete"),
            Self::Color(rgb) => COLORS
                .iter()
                .find(|v| v.0 == rgb)
                .map_or("", |v| l.text(v.1, v.2)),
            Self::Width(width) => return format!("{width} px"),
            Self::Undo => l.text("撤销", "Undo"),
            Self::Redo => l.text("重做", "Redo"),
            Self::Retake => l.text("重截", "Retake"),
            Self::Cancel => l.text("取消", "Cancel"),
            Self::Save => l.text("保存", "Save"),
            Self::Pin if reopen => l.text("更新", "Apply"),
            Self::Pin => l.text("固定", "Pin"),
            Self::Copy => l.text("复制", "Copy"),
            Self::EditPin => l.text("继续标注", "Annotate again"),
            Self::Actual => l.text("原始尺寸", "Actual size"),
            Self::Opacity => l.text("切换不透明度", "Cycle opacity"),
            Self::Lock => l.text("锁定位置", "Lock position"),
            Self::ClosePin => l.text("关闭贴图", "Close pin"),
        }
        .to_owned()
    }

    fn tip(self, l: Locale, reopen: bool, pin: bool) -> String {
        let label = self.label(l, reopen);
        let key = match self {
            Self::Tool(Tool::Select) => {
                return format!(
                    "{}   V",
                    l.text("选择、移动或调整选区", "Select, move or resize")
                );
            }
            Self::Tool(Tool::Redact) => {
                return format!("{}   B", l.text("实色遮挡", "Solid redaction"));
            }
            Self::Tool(t) => return format!("{label}   {}", t.key() as char),
            Self::Remove => "Del",
            Self::Undo => "Ctrl + Z",
            Self::Redo => "Ctrl + Y",
            Self::Cancel => "Esc",
            Self::Pin => "Ctrl + T",
            Self::Save if !pin => "Ctrl + S",
            Self::Copy if !pin => "Ctrl + C",
            Self::Copy => return l.text("复制原图", "Copy at original size").into(),
            Self::Save => return l.text("另存为 PNG", "Save as PNG").into(),
            Self::Opacity => {
                return l
                    .text(
                        "切换不透明度 · Shift + 滚轮",
                        "Cycle opacity · Shift + wheel",
                    )
                    .into();
            }
            Self::Lock => return l.text("锁定或解锁位置", "Lock or unlock position").into(),
            _ => return label,
        };
        format!("{label}   {key}")
    }

    fn starts_group(self) -> bool {
        matches!(
            self,
            Self::Tool(Tool::Mosaic)
                | Self::Undo
                | Self::Retake
                | Self::Save
                | Self::Width(1)
                | Self::Actual
                | Self::ClosePin
        )
    }
}

pub(super) struct State {
    pub tool: Tool,
    pub properties: Tool,
    pub style: Style,
    pub undo: bool,
    pub redo: bool,
    pub selected: bool,
    pub region: Rect,
    pub display: Display,
    pub visible: bool,
}

const ACTIVE: u32 = 1;
const PRIMARY: u32 = 2;
const DISABLED: u32 = 4;
const APPLY: u32 = 8;
const FONT_SIZE: u32 = 128;
const BADGE_SIZE: u32 = 256;
const BLOCK_SIZE: u32 = 512;
pub(super) const BASE: u32 = 0x1c1f27;
const RIM: u32 = 0x454955;
const LINE: u32 = 0x3c414c;

struct Layout {
    outer: Rect,
    cells: Vec<Rect>,
    tip_size: i32,
}

// All positions are in the host display's physical pixels. Split at a group
// boundary instead of shrinking a complete desktop toolbar onto a narrow pane.
impl Layout {
    fn pack(first: usize, count: usize, d: Display, size: i32) -> Self {
        let area = d.full;
        let scale = d.ui_scale();
        let px = |n: i32| ((n as f32 * scale).round() as i32).max(1);
        let (pad, gap, section) = (px(6), px(2), px(10));
        let group = |i| {
            by_id(first + i)
                .is_some_and(|a| a.starts_group() && !(first > PIN_START && a == Action::Save))
        };
        let measure = |from, to, side| {
            let n = (to - from) as i32;
            n * side + (n - 1) * gap + section * (from + 1..to).filter(|i| group(*i)).count() as i32
        };
        let available = area.width() - 2 * pad;
        let mut side = px(size);
        // A few pixels of slack prevent a whole extra row at fractional
        // scaling. Split before hit targets would shrink by more than 10%.
        let split = if measure(0, count, side - side / 10) > available {
            count.div_ceil(2)
        } else {
            count
        };
        let rows = if split < count { 2 } else { 1 };
        let widest = |s| {
            measure(0, split, s).max(if rows == 1 {
                0
            } else {
                measure(split, count, s)
            })
        };
        while side > 1 && widest(side) > available {
            side -= 1;
        }
        let width = widest(side) + pad * 2;
        let height = rows * (side + gap) - gap + pad * 2;
        let mut cells = Vec::with_capacity(count);
        for row in 0..rows {
            let from = row as usize * split;
            let to = (from + split).min(count);
            let mut x = (width - measure(from, to, side)) / 2;
            for i in from..to {
                if i != from && group(i) {
                    x += section;
                }
                cells.push(Rect::at(
                    Point::new(x, pad + row * (side + gap)),
                    side,
                    side,
                ));
                x += side + gap;
            }
        }
        Self {
            outer: Rect::new(0, 0, width, height),
            cells,
            tip_size: px(13).max(10),
        }
    }

    fn editor(region: Rect, d: Display, settings: Option<&mut Self>) -> Self {
        let mut main = Self::pack(1, MAIN.len(), d, 36);
        let (w, h) = (main.outer.width(), main.outer.height());
        let gap = (main.cells[0].height() / 5).max(3);
        let area = d.full;
        let x = region.center().x - w / 2;
        let total = h
            + gap
            + Self::pack(PROPERTIES + 1, COLORS.len() + WIDTHS.len(), d, 30)
                .outer
                .height();
        let below = area.bottom - region.bottom - gap;
        let above = region.top - area.top - gap;
        let (y, down) = if below >= total || below >= h && above < total {
            (region.bottom + gap, true)
        } else if above >= h {
            (region.top - gap - h, false)
        } else {
            (region.bottom.min(area.bottom) - h - gap, false)
        };
        main.outer = Rect::at(Point::new(x, y), w, h).fit(area);
        // Leave room on at least one side even on a short remote desktop.
        // Reserve the same space for every tool so the buttons do not jump.
        let reserve = total - h;
        if main.outer.top - area.top < reserve && area.bottom - main.outer.bottom < reserve {
            let dy = if down {
                area.top + reserve - main.outer.top
            } else {
                area.bottom - reserve - main.outer.bottom
            };
            main.outer = main.outer.shifted(0, dy).fit(area);
        }
        if let Some(s) = settings {
            let r = main.outer;
            let h = s.outer.height();
            // First try the edge facing away from the selection. If the
            // controls cannot stay together, use the opposite free margin
            // before covering the image. Keep the main row stationary.
            let upper = r.top - gap - h;
            let lower = r.bottom + gap;
            let y = if down && lower + h <= area.bottom {
                lower
            } else if !down && upper >= area.top && r.bottom <= region.top {
                upper
            } else if down && above >= h {
                region.top - gap - h
            } else if !down && below >= h {
                region.bottom + gap
            } else if upper >= area.top {
                upper
            } else {
                lower
            };
            let center = r.left + (r.width() / 3).max(s.outer.width() / 2).min(r.width() / 2);
            s.outer = Rect::at(
                Point::new(center - s.outer.width() / 2, y),
                s.outer.width(),
                h,
            )
            .fit(area);
        }
        main
    }

    fn new(region: Rect, d: Display) -> Self {
        Self::editor(region, d, None)
    }
}

struct TipFont(HFONT, i32);
impl Drop for TipFont {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.0);
        }
    }
}

// Fonts and strings must outlive the common control, including synchronous
// repaint and teardown callbacks from DestroyWindow.
struct Strip {
    tooltip: window::Window,
    window: window::Window,
    font: Option<TipFont>,
    tips: Vec<Vec<u16>>,
    buttons: Vec<HWND>,
    first: usize,
    bounds: Option<Rect>,
    hover: HWND,
}

impl Strip {
    fn size_tips(&mut self, px: i32) {
        if self.font.as_ref().is_some_and(|f| f.1 == px) {
            return;
        }
        unsafe {
            let tip = self.tooltip.0;
            let font = CreateFontW(
                -px,
                0,
                0,
                0,
                FW_MEDIUM as i32,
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
                SendMessageW(tip, WM_SETFONT, font as usize, 0);
                self.font = Some(TipFont(font, px));
            }
            let margin = RECT {
                left: px / 2,
                right: px / 2,
                top: px / 4,
                bottom: px / 4,
            };
            SendMessageW(tip, TTM_SETMARGIN, 0, (&raw const margin) as isize);
        }
    }

    fn tool_info(parent: HWND, child: HWND, text: &mut [u16]) -> TTTOOLINFOW {
        TTTOOLINFOW {
            // V2 ends at lParam. The default non-themed Comctl32
            // rejects the larger V3 record including lpReserved.
            cbSize: std::mem::offset_of!(TTTOOLINFOW, lpReserved) as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS | TTF_CENTERTIP | TTF_TRANSPARENT,
            hwnd: parent,
            uId: child as usize,
            lpszText: text.as_mut_ptr(),
            ..Default::default()
        }
    }

    fn update_sizes(&mut self, tool: Tool, l: Locale) {
        unsafe {
            SendMessageW(self.tooltip.0, TTM_POP, 0, 0);
        }
        for (i, width) in WIDTHS.into_iter().enumerate() {
            let index = COLORS.len() + i;
            let child = self.buttons[index];
            let mut text = wide(&tool.size_label(width, l));
            let info = Self::tool_info(self.window.0, child, &mut text);
            unsafe {
                SetWindowTextW(child, text.as_ptr());
                SendMessageW(
                    self.tooltip.0,
                    TTM_UPDATETIPTEXTW,
                    0,
                    (&raw const info) as isize,
                );
            }
            self.tips[index] = text;
        }
    }

    fn new(
        owner: HWND,
        l: Locale,
        reopen: bool,
        title: &str,
        first: usize,
        count: usize,
    ) -> Result<Self, Failure> {
        let window = window::Window::new(window::BAR, owner, Rect::new(0, 0, 1, 1), title)?;
        let mut buttons = Vec::with_capacity(count);
        let mut tips = Vec::with_capacity(count);
        let tip = unsafe {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_BAR_CLASSES,
            });
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                TOOLTIPS_CLASSW,
                null(),
                WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX | TTS_NOANIMATE | TTS_NOFADE,
                0,
                0,
                0,
                0,
                window.0,
                null_mut(),
                null_mut(),
                null(),
            )
        };
        if tip.is_null() {
            return Err(Failure::Draw);
        }
        let tooltip = window::Window(tip);
        unsafe {
            SendMessageW(tip, TTM_SETDELAYTIME, TTDT_INITIAL as usize, 320);
            SendMessageW(tip, TTM_SETTIPBKCOLOR, bgr(0x292e38) as usize, 0);
            SendMessageW(tip, TTM_SETTIPTEXTCOLOR, bgr(0xf5f7ff) as usize, 0);
        }
        for id in first..first + count {
            let action = by_id(id).ok_or(Failure::Draw)?;
            let label = action.label(l, reopen);
            let mut text = wide(&action.tip(l, reopen, first > PIN_START));
            unsafe {
                let child = CreateWindowExW(
                    0,
                    wide("BUTTON").as_ptr(),
                    wide(&label).as_ptr(),
                    WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
                    0,
                    0,
                    1,
                    1,
                    window.0,
                    id as HMENU,
                    null_mut(),
                    null(),
                );
                if child.is_null() {
                    return Err(Failure::Draw);
                }
                window::shortcut_target(child);
                let tool = Self::tool_info(window.0, child, &mut text);
                SendMessageW(tip, TTM_ADDTOOLW, 0, (&raw const tool) as isize);
                buttons.push(child);
                tips.push(text);
            }
        }
        #[cfg(test)]
        assert_eq!(
            unsafe { SendMessageW(tip, TTM_GETTOOLCOUNT, 0, 0) } as usize,
            count,
            "all tooltips registered"
        );
        Ok(Self {
            tooltip,
            window,
            font: None,
            buttons,
            first,
            tips,
            bounds: None,
            hover: null_mut(),
        })
    }

    fn owns(&self, h: HWND) -> bool {
        h == self.window.0 || self.buttons.contains(&h)
    }

    fn click(&self, parent: HWND, id: usize, h: HWND) -> Option<Action> {
        let idx = id.checked_sub(self.first)?;
        if parent == self.window.0
            && self.buttons.get(idx) == Some(&h)
            && unsafe { IsWindowEnabled(h) != 0 && IsWindowVisible(h) != 0 }
        {
            by_id(id)
        } else {
            None
        }
    }

    fn hover(&mut self, hwnd: HWND) {
        let hit = if self.buttons.contains(&hwnd) {
            hwnd
        } else {
            null_mut()
        };
        if hit == self.hover {
            return;
        }
        for h in [self.hover, hit] {
            if !h.is_null() {
                unsafe {
                    InvalidateRect(h, null(), 0);
                }
            }
        }
        self.hover = hit;
    }

    fn hide(&mut self) {
        if self.bounds.take().is_some() {
            unsafe {
                SendMessageW(self.tooltip.0, TTM_POP, 0, 0);
            }
            self.window.show(false);
            self.hover = null_mut();
        }
    }

    fn place(&mut self, layout: &Layout, skip: usize, state: impl Fn(Action) -> u32) {
        self.size_tips(layout.tip_size);
        let r = layout.outer;
        let changed = self.bounds != Some(r);
        let resize = self
            .bounds
            .is_none_or(|b| b.width() != r.width() || b.height() != r.height());
        if changed {
            self.window.position(r);
            self.bounds = Some(r);
        }
        unsafe {
            if resize {
                let radius = layout.cells[0].height() * 2 / 3;
                let region =
                    CreateRoundRectRgn(0, 0, r.width() + 1, r.height() + 1, radius, radius);
                if !region.is_null() && SetWindowRgn(self.window.0, region, 1) == 0 {
                    DeleteObject(region);
                }
            }
            for (i, &hwnd) in self.buttons.iter().enumerate() {
                if i < skip {
                    if resize {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    continue;
                }
                let cell = layout.cells[i - skip];
                if resize {
                    SetWindowPos(
                        hwnd,
                        null_mut(),
                        cell.left,
                        cell.top,
                        cell.width(),
                        cell.height(),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
                let style = state(by_id(self.first + i).unwrap());
                if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != style as isize {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, style as isize);
                    EnableWindow(hwnd, i32::from(style & DISABLED == 0));
                    InvalidateRect(hwnd, null(), 0);
                }
            }
            if resize {
                InvalidateRect(self.window.0, null(), 0);
            }
        }
        if changed {
            self.window.show(true);
        }
    }
}

pub(super) struct Toolbar {
    main: Strip,
    props: Strip,
    sizes: Tool,
    reopen: bool,
    locale: Locale,
}

impl Toolbar {
    pub fn new(owner: HWND, l: Locale, reopen: bool) -> Result<Self, Failure> {
        let main = Strip::new(
            owner,
            l,
            reopen,
            l.text("截图工具栏", "Capture toolbar"),
            1,
            MAIN.len(),
        )?;
        let props = Strip::new(
            owner,
            l,
            reopen,
            l.text("标注样式", "Annotation style"),
            PROPERTIES + 1,
            COLORS.len() + WIDTHS.len(),
        )?;
        Ok(Self {
            main,
            props,
            sizes: Tool::Select,
            reopen,
            locale: l,
        })
    }
    pub fn owns(&self, h: HWND) -> bool {
        self.main.owns(h) || self.props.owns(h)
    }
    pub fn bounds(&self) -> [Option<Rect>; 2] {
        [self.main.bounds, self.props.bounds]
    }
    pub fn contains(&self, p: Point) -> bool {
        self.bounds().into_iter().flatten().any(|r| r.contains(p))
    }
    pub fn click(&self, parent: HWND, id: usize, h: HWND) -> Option<Action> {
        self.main
            .click(parent, id, h)
            .or_else(|| self.props.click(parent, id, h))
    }
    pub fn hover(&mut self, h: HWND) {
        self.main.hover(h);
        self.props.hover(h);
    }
    pub fn focus(&self, back: bool) {
        let focused = unsafe { GetFocus() };
        let available: Vec<_> = self
            .main
            .buttons
            .iter()
            .chain(&self.props.buttons)
            .copied()
            .filter(|&h| unsafe { IsWindowEnabled(h) != 0 && IsWindowVisible(h) != 0 })
            .collect();
        let n = available.len();
        if n == 0 {
            return;
        }
        let current = available
            .iter()
            .position(|&h| h == focused)
            .unwrap_or(if back { 0 } else { n - 1 });
        let next = if back {
            (current + n - 1) % n
        } else {
            (current + 1) % n
        };
        unsafe {
            SetFocus(available[next]);
        }
    }

    pub fn focused_tip(&self) -> Option<String> {
        let h = unsafe { GetFocus() };
        if !self.owns(h) || unsafe { IsWindowVisible(h) } == 0 {
            return None;
        }
        let id = unsafe { GetDlgCtrlID(h) };
        by_id(id as usize).map(|a| match a {
            Action::Width(w) => self.sizes.size_label(w, self.locale),
            _ => a.tip(self.locale, self.reopen, false),
        })
    }

    pub fn hide(&mut self) {
        self.main.hide();
        self.props.hide();
    }

    pub fn update(&mut self, s: State) {
        if !s.visible {
            self.hide();
            return;
        }
        let skip = if s.properties == Tool::Mosaic {
            COLORS.len()
        } else {
            0
        };
        let mut settings = s.properties.adjustable().then(|| {
            Layout::pack(
                PROPERTIES + 1 + skip,
                COLORS.len() + WIDTHS.len() - skip,
                s.display,
                30,
            )
        });
        let layout = if let Some(styles) = &mut settings {
            Layout::editor(s.region, s.display, Some(styles))
        } else {
            Layout::new(s.region, s.display)
        };
        self.main.place(&layout, 0, |a| match a {
            Action::Tool(t) if t == s.tool => ACTIVE,
            Action::Undo if !s.undo => DISABLED,
            Action::Redo if !s.redo => DISABLED,
            Action::Remove if !s.selected => DISABLED,
            Action::Retake if self.reopen => DISABLED,
            Action::Pin if self.reopen => PRIMARY | APPLY,
            Action::Copy if !self.reopen => PRIMARY,
            _ => 0,
        });
        if let Some(props) = settings {
            if self.sizes != s.properties {
                self.props.update_sizes(s.properties, self.locale);
                self.sizes = s.properties;
            }
            let glyph = match s.properties {
                Tool::Text => FONT_SIZE,
                Tool::Number => BADGE_SIZE,
                Tool::Mosaic => BLOCK_SIZE,
                _ => 0,
            };
            self.props.place(&props, skip, |a| match a {
                Action::Color(c) if c == s.style.color => ACTIVE,
                Action::Width(w) => glyph | if w == s.style.width { ACTIVE } else { 0 },
                _ => 0,
            });
        } else {
            self.props.hide();
        }
    }
}

pub(super) struct PinBar(Strip);
impl PinBar {
    pub fn new(owner: HWND, l: Locale) -> Result<Self, Failure> {
        Strip::new(
            owner,
            l,
            false,
            l.text("贴图工具栏", "Pin toolbar"),
            PIN_START + 1,
            PIN.len(),
        )
        .map(Self)
    }
    pub fn owns(&self, h: HWND) -> bool {
        self.0.owns(h)
    }
    pub fn click(&self, msg: &MSG) -> Option<Action> {
        if msg.message != window::CLICK {
            return None;
        }
        self.0.click(msg.hwnd, msg.wParam, msg.lParam as HWND)
    }
    pub fn hover(&mut self, hwnd: HWND) {
        self.0.hover(hwnd);
    }
    pub fn bounds(&self) -> Option<Rect> {
        self.0.bounds
    }
    pub fn show(&mut self, r: Rect, d: Display, locked: bool, translucent: bool) {
        let mut layout = Layout::pack(PIN_START + 1, PIN.len(), d, 32);
        let w = layout.outer.width();
        let h = layout.outer.height();
        let gap = (h / 10).max(2);
        let y = if r.top - h - gap >= d.work.top {
            r.top - h - gap
        } else if r.bottom + h + gap <= d.work.bottom {
            r.bottom + gap
        } else {
            r.top + gap
        };
        layout.outer = Rect::at(Point::new(r.right - w, y), w, h).fit(d.work);
        self.0.place(&layout, 0, |a| match a {
            Action::Lock if locked => ACTIVE,
            Action::Opacity if translucent => ACTIVE,
            _ => 0,
        });
    }
}

pub(super) fn bgr(rgb: u32) -> u32 {
    (rgb & 0xff00) | ((rgb & 255) << 16) | ((rgb >> 16) & 255)
}

pub(super) fn background(hwnd: HWND, dc: HDC) {
    unsafe {
        let mut area = RECT::default();
        GetClientRect(hwnd, &mut area);
        let fill = |r: &RECT, v| {
            SetDCBrushColor(dc, bgr(v));
            FillRect(dc, r, GetStockObject(DC_BRUSH) as HBRUSH);
        };
        fill(&area, BASE);
        let mut button = GetWindow(hwnd, GW_CHILD);
        let mut prev: Option<RECT> = None;
        let mut h = 0;
        while !button.is_null() {
            if IsWindowVisible(button) != 0 {
                let mut r = RECT::default();
                GetWindowRect(button, &mut r);
                MapWindowPoints(null_mut(), hwnd, (&raw mut r).cast(), 2);
                h = r.bottom - r.top;
                if let Some(a) = prev
                    && r.top == a.top
                    && r.left - a.right > h / 5
                {
                    let x = (r.left + a.right) / 2;
                    fill(
                        &RECT {
                            left: x,
                            right: x + (h / 32).max(1),
                            top: r.top + h / 5,
                            bottom: r.bottom - h / 5,
                        },
                        LINE,
                    );
                }
                prev = Some(r);
            }
            button = GetWindow(button, GW_HWNDNEXT);
        }
        let saved = SaveDC(dc);
        if saved != 0 {
            SelectObject(dc, GetStockObject(DC_PEN));
            SelectObject(dc, GetStockObject(NULL_BRUSH));
            SetDCPenColor(dc, bgr(RIM));
            let diameter = h * 2 / 3;
            RoundRect(dc, 0, 0, area.right, area.bottom, diameter, diameter);
            RestoreDC(dc, saved);
        }
    }
}

pub(super) fn draw(item: &DRAWITEMSTRUCT) {
    let Some(action) = by_id(item.CtlID as usize) else {
        return;
    };
    let (dc, hwnd) = (item.hDC, item.hwndItem);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        ScreenToClient(hwnd, &mut p);
        let hot = PtInRect(&item.rcItem, p) != 0;
        if !icons::paint(item, action, style, hot) {
            // Preserve accessible commands even on a failed graphics device.
            let mut r = item.rcItem;
            let mut text = [0u16; 64];
            let len = GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32);
            SetDCBrushColor(dc, bgr(BASE));
            FillRect(dc, &r, GetStockObject(DC_BRUSH) as HBRUSH);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, bgr(0xf4f7ff));
            DrawTextW(
                dc,
                text.as_mut_ptr(),
                len,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_tool_shortcuts_are_unique_and_property_values_are_physical_pixels() {
        for item in MAIN {
            if let Action::Tool(t) = *item {
                assert_eq!(Tool::for_key(t.key().into()), Some(t));
            }
        }
        assert_eq!(Tool::for_key(b'Q'.into()), None);
        assert_eq!(Tool::Text.size_label(3, Locale::Chinese), "字号 24 px");
        assert_eq!(
            Tool::Number.size_label(3, Locale::Chinese),
            "编号直径 30 px"
        );
        assert_eq!(
            Tool::Mosaic.size_label(3, Locale::Chinese),
            "色块边长 15 px"
        );
    }

    #[test]
    fn avoid_the_selection_on_a_short_display_at_150_percent() {
        let full = Rect::new(800, 376, 1760, 1016);
        let d = Display {
            full,
            work: full,
            dpi: 144,
        };
        let crop = Rect::new(944, 496, 1616, 856);
        let mut props = Layout::pack(PROPERTIES + 1, COLORS.len() + WIDTHS.len(), d, 30);
        let bar = Layout::editor(crop, d, Some(&mut props));
        assert!(bar.cells[0].height() >= 49);
        assert!(bar.outer.intersect(crop).is_none());
        assert!(props.outer.intersect(crop).is_none());
        assert!(props.outer.intersect(bar.outer).is_none());
    }

    #[test]
    fn property_panels_never_overlap_or_push_buttons_off_screen() {
        for (w, h) in [
            (320, 220),
            (420, 280),
            (620, 400),
            (960, 640),
            (1280, 720),
            (1080, 1920),
            (2560, 1440),
            (3840, 2160),
        ] {
            let full = Rect::new(-w, -140, 0, h - 140);
            for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 336, 384] {
                let d = Display {
                    full,
                    work: full,
                    dpi,
                };
                for f in 0..=12 {
                    let crop = Rect::at(full.start().shift(w / 4, (h - 16) * f / 12), w / 2, 16);
                    let main = Layout::new(crop, d);
                    for skip in [0, COLORS.len()] {
                        let mut panel = Layout::pack(
                            PROPERTIES + 1 + skip,
                            COLORS.len() + WIDTHS.len() - skip,
                            d,
                            30,
                        );
                        let bar = Layout::editor(crop, d, Some(&mut panel));
                        assert_eq!(bar.outer, main.outer);
                        assert_eq!(panel.outer.intersect(full), Some(panel.outer));
                        assert!(
                            panel.outer.intersect(bar.outer).is_none(),
                            "{w}x{h} @{dpi} {crop:?} {:?} {:?}",
                            bar.outer,
                            panel.outer
                        );
                        for (i, c) in panel.cells.iter().enumerate() {
                            let screen = c.shifted(panel.outer.left, panel.outer.top);
                            assert_eq!(screen.intersect(panel.outer), Some(screen));
                            assert!(
                                panel.cells[i + 1..]
                                    .iter()
                                    .all(|other| other.intersect(*c).is_none())
                            );
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn toolbar_reflows_and_stays_visible_at_edges() {
        for (w, h, dpi) in [
            (1920, 1080, 96),
            (1200, 800, 144),
            (1080, 1920, 192),
            (650, 480, 192),
            (3840, 2160, 240),
        ] {
            let full = Rect::new(-w, -160, 0, h - 160);
            let display = Display {
                full,
                work: full,
                dpi,
            };
            for p in [full.start(), full.center(), full.end().shift(-10, -10)] {
                let l = Layout::new(Rect::at(p, 10, 10), display);
                assert_eq!(l.outer.intersect(full), Some(l.outer));
                for (i, c) in l.cells.iter().enumerate() {
                    let screen = c.shifted(l.outer.left, l.outer.top);
                    assert_eq!(screen.intersect(l.outer), Some(screen));
                    assert!(
                        l.cells[i + 1..]
                            .iter()
                            .all(|other| other.intersect(*c).is_none())
                    );
                }
            }
        }
    }
}
