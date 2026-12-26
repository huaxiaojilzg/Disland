use super::{
    TRAY_MESSAGE,
    screen::{self, Screen},
    wide,
};
use crate::model::{Board, Theme};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HINSTANCE, HWND, POINT},
    UI::{Shell::*, WindowsAndMessaging::*},
};

pub(super) enum Choice {
    Toggle,
    More,
    Refresh,
    Theme(Theme),
    Screen(Screen),
    Quit,
}

pub(super) struct Tray {
    data: NOTIFYICONDATAW,
}

impl Tray {
    pub fn new(window: HWND, icon: HICON) -> Self {
        let mut tray = Self {
            data: NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: window,
                uID: 1,
                uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
                hIcon: icon,
                uCallbackMessage: TRAY_MESSAGE,
                ..Default::default()
            },
        };
        tray.tip("Disland · Codex 任务");
        tray.add();
        tray
    }

    fn tip(&mut self, value: &str) {
        let mut text = [0u16; 128];
        for (dst, unit) in text[..127].iter_mut().zip(value.encode_utf16()) {
            *dst = unit;
        }
        self.data.szTip = text;
    }

    pub fn add(&self) {
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &self.data);
        }
    }

    pub fn update(&mut self, board: &Board) {
        let (active, unread) = board.counts();
        self.tip(&format!("Disland · 未读 {unread} · 进行中 {active}"));
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &self.data);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data);
        }
    }
}

/// Keep native menu IDs local to one invocation. Never interpret arbitrary
/// window messages as application commands.
pub(super) fn menu(window: HWND, theme: Theme, display: Screen, compact: bool) -> Option<Choice> {
    use Choice::*;
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    let mut actions = Vec::new();
    let mut push = |label: &str, choice: Choice, checked: bool| {
        let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
        actions.push(choice);
        unsafe {
            AppendMenuW(menu, flags, actions.len(), wide(label).as_ptr());
        }
    };
    let separator = || unsafe {
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
    };
    push(
        if compact {
            "展开速览"
        } else {
            "收起灵动岛"
        },
        Toggle,
        false,
    );
    push("更多任务", More, false);
    push("立即刷新", Refresh, false);
    separator();
    for (name, value) in [
        ("曜石", crate::model::Theme::Obsidian),
        ("云白", crate::model::Theme::Cloud),
        ("极光", crate::model::Theme::Aurora),
        ("暮霞", crate::model::Theme::Dusk),
    ] {
        push(name, Theme(value), theme == value);
    }
    let screens = screen::all();
    if screens.len() > 1 {
        separator();
        for (i, item) in screens.into_iter().enumerate() {
            let (width, height) = item.logical_size();
            push(
                &format!("显示器 {} · {} × {}", i + 1, width, height),
                Screen(item),
                item.handle == display.handle,
            );
        }
    }
    separator();
    push("退出 Disland", Quit, false);
    let selected = unsafe {
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(window);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            window,
            null(),
        );
        DestroyMenu(menu);
        PostMessageW(window, WM_NULL, 0, 0);
        id
    };
    if selected <= 0 {
        None
    } else {
        actions.into_iter().nth(selected as usize - 1)
    }
}

// Resource 1 is the same multi-resolution icon as the executable. LoadImage
// without LR_SHARED returns a private icon owned by Window.
pub(super) fn make_icon(instance: HINSTANCE) -> HICON {
    unsafe {
        let icon = LoadImageW(
            instance,
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            0,
        );
        if icon.is_null() {
            CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION))
        } else {
            icon
        }
    }
}
