//! Native windows share a stateless procedure. Modal Win32 calls may dispatch
//! messages re-entrantly; application mutations only happen in the outer pump.
use super::*;
use std::{
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub(super) const REPAINT: u32 = WM_APP + 40;
pub(super) const CLOSE: u32 = WM_APP + 41;
pub(super) const CLICK: u32 = WM_APP + 42;
pub(super) const LOST_DRAG: u32 = WM_APP + 43;
pub(super) const TEXT_CHANGE: u32 = WM_APP + 44;

/// Leave the thread's default IME intact for text fields and the island.
/// Only drawing surfaces and their buttons receive raw letter shortcuts.
pub(super) fn shortcut_target(hwnd: HWND) {
    unsafe {
        windows_sys::Win32::UI::Input::Ime::ImmAssociateContext(hwnd, null_mut());
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_CLOSE => {
                PostMessageW(hwnd, CLOSE, 0, 0);
                return 0;
            }
            WM_CAPTURECHANGED => {
                PostMessageW(hwnd, LOST_DRAG, 0, 0);
            }
            WM_COMMAND if wp >> 16 == BN_CLICKED as usize && lp != 0 => {
                PostMessageW(hwnd, CLICK, wp & 0xffff, lp);
                return 0;
            }
            WM_COMMAND if wp >> 16 == EN_CHANGE as usize && lp != 0 => {
                PostMessageW(hwnd, TEXT_CHANGE, 0, lp);
                return 0;
            }
            WM_CTLCOLOREDIT if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == OVERLAY && lp != 0 => {
                let dc = wp as HDC;
                let fg = GetWindowLongPtrW(lp as HWND, GWLP_USERDATA) as u32;
                let bg = if fg == 0x101218 {
                    0xf5f7fc
                } else {
                    toolbar::BASE
                };
                SetBkColor(dc, toolbar::bgr(bg));
                SetTextColor(dc, toolbar::bgr(fg));
                SetDCBrushColor(dc, toolbar::bgr(bg));
                return GetStockObject(DC_BRUSH) as isize;
            }
            WM_ERASEBKGND => {
                return 1;
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                match GetWindowLongPtrW(hwnd, GWLP_USERDATA) {
                    OVERLAY => {
                        PostMessageW(hwnd, REPAINT, 0, 0);
                    }
                    BAR => toolbar::background(hwnd, dc),
                    _ => {}
                }
                EndPaint(hwnd, &ps);
                return 0;
            }
            WM_DRAWITEM if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == BAR && lp != 0 => {
                // WM_DRAWITEM supplies a DRAWITEMSTRUCT valid for this callback.
                toolbar::draw(&*(lp as *const windows_sys::Win32::UI::Controls::DRAWITEMSTRUCT));
                return 1;
            }
            WM_SETCURSOR
                if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == OVERLAY
                    && wp == hwnd as usize
                    && (lp & 0xffff) == HTCLIENT as isize =>
            {
                let id = GetWindowLongPtrW(hwnd, 0) as *const u16;
                SetCursor(LoadCursorW(
                    null_mut(),
                    if id.is_null() { IDC_CROSS } else { id },
                ));
                return 1;
            }
            WM_SETCURSOR
                if GetWindowLongPtrW(hwnd, GWLP_USERDATA) == BAR
                    && wp != hwnd as usize
                    && (lp & 0xffff) == HTCLIENT as isize
                    && IsWindowEnabled(wp as HWND) != 0 =>
            {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return 1;
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

pub(super) const OVERLAY: isize = 1;
pub(super) const BAR: isize = 2;
pub(super) const PIN: isize = 3;
pub(super) const COUNTDOWN: isize = 4;

pub(super) struct Window(pub HWND);
impl Window {
    pub fn new(kind: isize, owner: HWND, r: Rect, title: &str) -> Result<Self, Failure> {
        static CLASS: OnceLock<bool> = OnceLock::new();
        let name = wide("Disland.Capture");
        unsafe {
            let module = GetModuleHandleW(null());
            if !*CLASS.get_or_init(|| {
                let class = WNDCLASSW {
                    cbWndExtra: size_of::<isize>() as i32,
                    hInstance: module,
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    lpszClassName: name.as_ptr(),
                    lpfnWndProc: Some(procedure),
                    ..Default::default()
                };
                RegisterClassW(&class) != 0
            }) {
                return Err(Failure::Draw);
            }
            let extra = match kind {
                PIN => WS_EX_LAYERED | WS_EX_NOACTIVATE,
                BAR => WS_EX_NOACTIVATE,
                COUNTDOWN => WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                _ => 0,
            };
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | extra,
                name.as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                r.left,
                r.top,
                r.width(),
                r.height(),
                owner,
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                return Err(Failure::Draw);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, kind);
            if matches!(kind, OVERLAY | BAR) {
                shortcut_target(hwnd);
            }
            Ok(Self(hwnd))
        }
    }

    pub fn show(&self, visible: bool) {
        unsafe {
            ShowWindow(self.0, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
    pub fn position(&self, r: Rect) {
        unsafe {
            SetWindowPos(
                self.0,
                HWND_TOPMOST,
                r.left,
                r.top,
                r.width(),
                r.height(),
                SWP_NOACTIVATE,
            );
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

/// A desktop may stop receiving input before the session notification is
/// dispatched. Check the calling thread's own desktop, never open or switch
/// another one. The returned desktop handle is borrowed from Windows.
pub(super) fn input_desktop() -> bool {
    use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
    let mut active = 0i32;
    unsafe {
        let desktop = GetThreadDesktop(GetCurrentThreadId());
        !desktop.is_null()
            && GetUserObjectInformationW(
                desktop,
                UOI_IO,
                (&raw mut active).cast(),
                size_of::<i32>() as u32,
                null_mut(),
            ) != 0
            && active != 0
    }
}

pub(super) fn cursor() -> Point {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    Point::new(p.x, p.y)
}

pub(super) fn mouse(msg: &MSG) -> Point {
    let mut p = POINT {
        x: msg.lParam as i16 as i32,
        y: (msg.lParam >> 16) as i16 as i32,
    };
    if msg.message != WM_MOUSEWHEEL {
        unsafe {
            ClientToScreen(msg.hwnd, &mut p);
        }
    }
    Point::new(p.x, p.y)
}

pub(super) fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}

pub(super) fn confirm(owner: HWND, text: &str) -> bool {
    unsafe {
        MessageBoxW(
            owner,
            wide(text).as_ptr(),
            wide("Disland").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_TOPMOST,
        ) == IDYES
    }
}

pub(super) fn warn(owner: HWND, l: Locale, err: Failure) {
    unsafe {
        MessageBoxW(
            owner,
            wide(err.message(l)).as_ptr(),
            wide("Disland").as_ptr(),
            MB_OK | MB_ICONWARNING | MB_TOPMOST,
        );
    }
}

pub(super) struct Menu(HMENU);
impl Menu {
    pub fn new() -> Self {
        Self(unsafe { CreatePopupMenu() })
    }
    pub fn item(&self, id: usize, label: &str, checked: bool) {
        let state = if checked { MF_CHECKED } else { MF_UNCHECKED };
        unsafe {
            AppendMenuW(self.0, MF_STRING | state, id, wide(label).as_ptr());
        }
    }
    pub fn separator(&self) {
        unsafe {
            AppendMenuW(self.0, MF_SEPARATOR, 0, null());
        }
    }
    pub fn choose(&self, owner: HWND, p: Point) -> usize {
        unsafe {
            TrackPopupMenu(
                self.0,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                owner,
                null(),
            ) as usize
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}
