use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy)]
pub(super) struct Screen {
    pub handle: HMONITOR,
    full: RECT,
    area: RECT,
    dpi: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    pub width: u32,
    pub height: u32,
    pub compact: bool,
}

pub(super) fn all() -> Vec<Screen> {
    unsafe extern "system" fn collect(handle: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        if let Some(screen) = Screen::read(handle) {
            // SAFETY: EnumDisplayMonitors calls back synchronously with the
            // Vec pointer supplied directly below; no other access during enumeration.
            unsafe { (&mut *(data as *mut Vec<Screen>)).push(screen) };
        }
        1
    }
    let mut screens = Vec::<Screen>::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect),
            (&mut screens as *mut _) as isize,
        );
    }
    screens
}

impl Screen {
    pub fn primary() -> Option<Self> {
        let handle = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        Self::read(handle)
    }

    pub fn read(handle: HMONITOR) -> Option<Self> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut x = 96;
        let mut y = 96;
        unsafe {
            if GetMonitorInfoW(handle, &mut info) == 0 {
                return None;
            }
            if GetDpiForMonitor(handle, MDT_EFFECTIVE_DPI, &mut x, &mut y) < 0 {
                x = 96;
            }
        }
        Some(Self {
            handle,
            full: info.rcMonitor,
            area: info.rcWork,
            dpi: x.max(1),
        })
    }

    pub fn logical_size(&self) -> (i32, i32) {
        let scale = |v: i32| v * 96 / self.dpi as i32;
        (
            scale(self.area.right - self.area.left),
            scale(self.area.bottom - self.area.top),
        )
    }

    fn pixels(&self, css: u32) -> i32 {
        (css * self.dpi).div_ceil(96) as i32
    }

    fn bounds(&self, layout: Layout) -> (i32, i32, i32, i32, i32) {
        let area = self.area;
        let width = self.pixels(layout.width).min(area.right - area.left);
        let height = self.pixels(layout.height).min(area.bottom - area.top);
        let x = area.left + (area.right - area.left - width) / 2;
        let y = (area.top + self.pixels(14)).min(area.bottom - height);
        let diameter = self
            .pixels(if layout.compact { 50 } else { 54 })
            .min(height);
        (x, y, width, height, diameter)
    }

    pub fn position(&self, window: HWND, layout: Layout, visible: bool) {
        let (x, y, width, height, diameter) = self.bounds(layout);
        // SetWindowRgn clips input as well as painting, even for the child
        // WebView. The system takes ownership of the region only on success.
        unsafe {
            let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, diameter, diameter);
            if !region.is_null() && SetWindowRgn(window, region, 0) == 0 {
                DeleteObject(region);
            }
            let flags = if visible {
                SWP_SHOWWINDOW
            } else {
                SWP_HIDEWINDOW
            };
            SetWindowPos(
                window,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | flags,
            );
        }
    }

    pub fn covered(&self, island: HWND) -> bool {
        unsafe {
            let foreground = GetForegroundWindow();
            if foreground.is_null()
                || foreground == island
                || foreground == GetShellWindow()
                || foreground == GetDesktopWindow()
                || IsIconic(foreground) != 0
            {
                return false;
            }
            let mut class = [0; 80];
            let length = GetClassNameW(foreground, class.as_mut_ptr(), class.len() as i32);
            let class = String::from_utf16_lossy(&class[..length as usize]);
            if matches!(
                class.as_str(),
                "WorkerW" | "Progman" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
            let mut bounds = RECT::default();
            if GetWindowRect(foreground, &mut bounds) == 0 {
                return false;
            }
            let style = GetWindowLongW(foreground, GWL_STYLE) as u32;
            let maximized = IsZoomed(foreground) != 0 && style & WS_CAPTION == WS_CAPTION;
            covers(self.full, bounds, maximized)
        }
    }
}

fn covers(monitor: RECT, window: RECT, maximized: bool) -> bool {
    !maximized
        && window.left <= monitor.left
        && window.right >= monitor.right
        && window.top <= monitor.top
        && window.bottom >= monitor.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_adjusts_width_and_respects_work_area_on_left_monitor() {
        let bounds = RECT {
            left: -1920,
            right: 0,
            top: 60,
            bottom: 1080,
        };
        let screen = Screen {
            handle: null_mut(),
            full: bounds,
            area: bounds,
            dpi: 144,
        };
        assert_eq!(screen.logical_size(), (1280, 680));
        let layout = Layout {
            width: 648,
            height: 44,
            compact: true,
        };
        assert_eq!(screen.bounds(layout), (-1446, 81, 972, 66, 66));
    }

    #[test]
    fn centers_and_rounds_outward_at_fractional_scales_on_a_second_display() {
        let area = RECT {
            left: 2010,
            top: -360,
            right: 4480,
            bottom: 1020,
        };
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288] {
            let screen = Screen {
                handle: null_mut(),
                full: area,
                area,
                dpi,
            };
            for (width, height) in [(332, 44), (648, 44), (762, 187), (526, 415), (414, 236)] {
                let layout = Layout {
                    width,
                    height,
                    compact: height == 44,
                };
                let (x, y, w, h, d) = screen.bounds(layout);
                assert!(((x - area.left) - (area.right - x - w)).abs() <= 1);
                assert_eq!(y, area.top + (14 * dpi).div_ceil(96) as i32);
                assert_eq!(w, (width * dpi).div_ceil(96) as i32);
                assert_eq!(h, (height * dpi).div_ceil(96) as i32);
                assert!(d <= h && y + h <= area.bottom && x >= area.left);
            }
        }
    }

    #[test]
    fn clamps_an_outdated_layout_during_a_monitor_change() {
        let area = RECT {
            left: -640,
            top: -400,
            right: 0,
            bottom: 0,
        };
        let screen = Screen {
            handle: null_mut(),
            full: area,
            area,
            dpi: 144,
        };
        let layout = Layout {
            width: 762,
            height: 415,
            compact: false,
        };
        assert_eq!(screen.bounds(layout), (-640, -400, 640, 400, 81));
    }

    #[test]
    fn only_fullscreen_covering_our_display_should_hide_the_island() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert!(covers(monitor, monitor, false));
        assert!(!covers(monitor, monitor, true));
        assert!(!covers(
            monitor,
            RECT {
                bottom: 1040,
                ..monitor
            },
            false
        ));
        assert!(!covers(
            monitor,
            RECT {
                left: 1920,
                right: 3840,
                ..monitor
            },
            false
        ));
    }
}
