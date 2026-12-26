use super::{
    TRAY_MESSAGE, capture,
    screen::{self, Screen},
    wide,
};
use crate::{language::Language, model::Board};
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
    Settings,
    Refresh,
    HideTitles,
    Tether,
    Greeting,
    SetLanguage(Language),
    Screen(Screen),
    Capture(bool),
    Manage(capture::Manage),
    CaptureSettings,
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
        tray.tip("Disland");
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
        let pending = board
            .tasks
            .iter()
            .filter(|t| t.kind == crate::model::Kind::Pending)
            .count();
        self.tip(board.locale.text(
            &format!("Disland · 黑猫值班 · 未读 {unread} · 进行中 {active} · 待确认 {pending}"),
            &format!(
                "Disland · Cat on duty · {unread} unread · {active} running · {pending} pending"
            ),
        ));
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
pub(super) fn menu(
    window: HWND,
    board: &Board,
    display: Screen,
    compact: bool,
    capture: &capture::Controller,
) -> Option<Choice> {
    use Choice::*;
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    let mut actions = Vec::new();
    let text = |zh, en| board.locale.text(zh, en);
    let mut push = |target, label: &str, choice: Choice, checked: bool| {
        let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
        actions.push(choice);
        unsafe {
            AppendMenuW(target, flags, actions.len(), wide(label).as_ptr());
        }
    };
    let separator = || unsafe {
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
    };
    push(
        menu,
        if compact {
            text("展开速览", "Show overview")
        } else {
            text("收起灵动岛", "Collapse island")
        },
        Toggle,
        false,
    );
    push(
        menu,
        text("立即隐藏任务标题", "Hide task titles now"),
        HideTitles,
        false,
    );
    push(menu, text("更多任务", "More tasks"), More, false);
    push(menu, text("立即刷新", "Refresh now"), Refresh, false);
    separator();
    let submenu = unsafe { CreatePopupMenu() };
    if !submenu.is_null() {
        push(
            submenu,
            text("区域或窗口截图", "Capture region or window"),
            Capture(false),
            false,
        );
        push(
            submenu,
            text("截取当前屏幕", "Capture current display"),
            Capture(true),
            false,
        );
        push(
            submenu,
            text("截图设置", "Capture settings"),
            CaptureSettings,
            false,
        );
        let pins = capture.menu();
        if !pins.is_empty() {
            unsafe {
                AppendMenuW(submenu, MF_SEPARATOR, 0, null());
            }
            for (label, what) in pins {
                push(submenu, &label, Manage(what), false);
            }
        }
        let label = wide(text("截图与贴图", "Capture and pins"));
        unsafe {
            if AppendMenuW(menu, MF_POPUP, submenu as usize, label.as_ptr()) == 0 {
                DestroyMenu(submenu);
            }
        }
    }
    push(menu, text("灵动岛设置", "Island settings"), Settings, false);
    let languages = unsafe { CreatePopupMenu() };
    if !languages.is_null() {
        for (choice, label) in [
            (Language::System, text("跟随系统", "System")),
            (Language::Chinese, "简体中文"),
            (Language::English, "English"),
        ] {
            push(
                languages,
                label,
                SetLanguage(choice),
                board.language == choice,
            );
        }
        // DestroyMenu(menu) takes care of child menus once attached.
        let label = wide(text("语言", "Language"));
        unsafe {
            if AppendMenuW(menu, MF_POPUP, languages as usize, label.as_ptr()) == 0 {
                DestroyMenu(languages);
            }
        }
    }
    push(
        menu,
        text("显示拉绳小猫", "Show hanging cat"),
        Tether,
        !board.hide_tether,
    );
    push(
        menu,
        text("完成时小猫问候", "Greet on completion"),
        Greeting,
        !board.mute_greeting,
    );
    let screens = screen::all();
    if screens.len() > 1 {
        separator();
        for (i, item) in screens.into_iter().enumerate() {
            let (width, height) = item.logical_size();
            push(
                menu,
                &format!(
                    "{} {} · {} × {}",
                    text("显示器", "Display"),
                    i + 1,
                    width,
                    height
                ),
                Screen(item),
                item.handle == display.handle,
            );
        }
    }
    separator();
    push(menu, text("退出 Disland", "Quit Disland"), Quit, false);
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
