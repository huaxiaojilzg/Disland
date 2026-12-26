//! Own the Win32 top-level window and keep it alive longer than its WebView.
use super::{ACTIVATE, BLUR, METRICS, RESTORE_TRAY, TIMER, tray, wide};
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io,
    num::NonZeroIsize,
    path::Path,
    ptr::{null, null_mut},
    sync::atomic::{AtomicU32, Ordering},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // No Rust application state is borrowed during a native callback. WebView2
    // and TrackPopupMenu can run nested loops; marshal work to the outer pump.
    unsafe {
        match msg {
            WM_ACTIVATE if (wp & 0xffff) == WA_INACTIVE as usize => {
                PostMessageW(hwnd, BLUR, 0, 0);
            }
            WM_DEVICECHANGE => {
                PostMessageW(hwnd, super::DEVICES_CHANGED, 0, 0);
            }
            WM_WTSSESSION_CHANGE if matches!(wp as u32, WTS_SESSION_LOCK | WTS_SESSION_UNLOCK) => {
                PostMessageW(
                    hwnd,
                    super::SESSION,
                    usize::from(wp as u32 == WTS_SESSION_LOCK),
                    0,
                );
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_POWERBROADCAST => {
                if msg == WM_POWERBROADCAST && wp as u32 == PBT_APMSUSPEND {
                    PostMessageW(hwnd, super::SUSPEND, 0, 0);
                }
                if msg == WM_POWERBROADCAST
                    && matches!(
                        wp as u32,
                        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL
                    )
                {
                    PostMessageW(hwnd, super::RESUME, 0, 0);
                }
                if msg == WM_POWERBROADCAST && wp as u32 == PBT_APMPOWERSTATUSCHANGE {
                    PostMessageW(hwnd, super::POWER_CHANGED, 0, 0);
                }
                PostMessageW(
                    hwnd,
                    METRICS,
                    usize::from(matches!(msg, WM_DISPLAYCHANGE | WM_DPICHANGED)),
                    0,
                );
            }
            WM_CLOSE | WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            other if other != 0 && other == TASKBAR_CREATED.load(Ordering::Relaxed) => {
                PostMessageW(hwnd, RESTORE_TRAY, 0, 0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

pub struct Window {
    pub hwnd: HWND,
    pub icon: HICON,
    instance: HINSTANCE,
    class_name: Vec<u16>,
    mutex: HANDLE,
}

impl Window {
    pub fn create(data_dir: &Path) -> io::Result<Option<Self>> {
        let mut hash = DefaultHasher::new();
        data_dir.to_string_lossy().to_lowercase().hash(&mut hash);
        let class_name = wide(&format!("Disland.CodexIsland.{:x}", hash.finish()));
        let mutex_name = wide(&format!("Local\\Disland.CodexIsland.{:x}", hash.finish()));
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
            if mutex.is_null() {
                return Err(io::Error::last_os_error());
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let existing = FindWindowW(class_name.as_ptr(), null());
                if !existing.is_null() {
                    PostMessageW(existing, ACTIVATE, 0, 0);
                }
                CloseHandle(mutex);
                return Ok(None);
            }
            let instance = GetModuleHandleW(null());
            let mut owner = Window {
                hwnd: null_mut(),
                icon: tray::make_icon(instance),
                instance,
                class_name,
                mutex,
            };
            let class = WNDCLASSW {
                hInstance: instance,
                hIcon: owner.icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: owner.class_name.as_ptr(),
                lpfnWndProc: Some(procedure),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(io::Error::last_os_error());
            }
            TASKBAR_CREATED.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
            owner.hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP,
                owner.class_name.as_ptr(),
                w!("Disland"),
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                648,
                44,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if owner.hwnd.is_null() || SetTimer(owner.hwnd, TIMER, 500, None) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Some(owner))
        }
    }
}

impl HasWindowHandle for Window {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let handle = NonZeroIsize::new(self.hwnd as isize).ok_or(HandleError::Unavailable)?;
        // SAFETY: hwnd belongs to this Window until its destructor and is
        // accessed on its creating thread. WebView is dropped first.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(handle)))
        })
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() {
                KillTimer(self.hwnd, TIMER);
                KillTimer(self.hwnd, super::CHECK_FOCUS);
                KillTimer(self.hwnd, super::SETTLE_REGION);
                DestroyWindow(self.hwnd);
            }
            UnregisterClassW(self.class_name.as_ptr(), self.instance);
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
            CloseHandle(self.mutex);
        }
    }
}
