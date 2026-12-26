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
    pub(super) full: RECT,
    pub(super) area: RECT,
    pub(super) dpi: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Layout {
    pub width: u32,
    /// Body height, excluding the optional cord and the 44px kitten.
    pub height: u32,
    /// Height of the grip's input region (hidden, at rest or in motion).
    pub tail: u32,
    pub compact: bool,
}

pub(super) const REST: u32 = 62;
pub(super) const TRAVEL: u32 = REST + 72;
// Use one surface for all views. The longest details scroll inside it.
pub(super) const MAX_WIDTH: u32 = 762;
pub(super) const MAX_HEIGHT: u32 = 720;

// The permanent SVG path is sampled once in the WebView. Only these points
// and the cord should receive input below the panel, never its bounding box.
pub(super) type Outline = Vec<[u8; 2]>;

fn combine(region: HRGN, part: HRGN, mode: RGN_COMBINE_MODE) -> bool {
    if part.is_null() {
        return false;
    }
    unsafe {
        let ok = CombineRgn(region, region, part, mode) != ERROR;
        DeleteObject(part);
        ok
    }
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

    fn surface(&self) -> (i32, i32, i32, i32) {
        let area = self.area;
        let width = self.pixels(MAX_WIDTH).min(area.right - area.left);
        let height = self.pixels(MAX_HEIGHT).min(area.bottom - area.top);
        (
            area.left + (area.right - area.left - width) / 2,
            area.top,
            width,
            height,
        )
    }

    fn bounds(&self, layout: Layout) -> (i32, i32, i32, i32, i32) {
        let (left, y, surface_width, surface_height) = self.surface();
        let width = self.pixels(layout.width).min(surface_width);
        let height = self.pixels(layout.height).min(surface_height);
        let x = left + (surface_width - width + 1) / 2;
        let diameter = self
            .pixels(if layout.compact { 38 } else { 48 })
            .min(height);
        (x, y, width, height, diameter)
    }

    fn region(&self, layout: Layout, outline: &[[u8; 2]]) -> Option<HRGN> {
        let (x, _, width, height, diameter) = self.bounds(layout);
        // The binary GDI ellipse drops the first translucent pixels near
        // both tangents even when the radius is reduced. Pad the curves by
        // one physical pixel, then trim the straight sides for hit testing.
        let diameter = (diameter - 8).max(1);
        let region =
            unsafe { CreateRoundRectRgn(-1, -diameter, width + 2, height + 2, diameter, diameter) };
        if region.is_null() {
            return None;
        }
        unsafe {
            if !combine(region, CreateRectRgn(0, 0, width, height), RGN_AND) {
                DeleteObject(region);
                return None;
            }
        }
        if layout.tail != 0 && layout.width >= 60 && !outline.is_empty() {
            let left = layout.width - 60;
            let top = layout.height + REST - 44;
            // Use one stationary strip throughout capture and spring-back.
            // The cord and the kitten move together in a single WebView frame.
            let active = layout.tail == TRAVEL;
            unsafe {
                let strip = CreateRectRgn(
                    self.pixels(left + if active { 0 } else { 20 }) - 1,
                    height - 1,
                    self.pixels(left + if active { 44 } else { 24 }) + 1,
                    self.pixels(if active {
                        layout.height + TRAVEL
                    } else {
                        top + 12
                    }),
                );
                if !combine(region, strip, RGN_OR) {
                    DeleteObject(region);
                    return None;
                }
            }
            if !active {
                // Include the SVG stroke, fractional DPI rounding and the
                // anti-aliased edge without intercepting the whole 44px box.
                let pad = self.pixels(2);
                for (dx, dy) in [(-pad, -pad), (pad, -pad), (-pad, pad), (pad, pad)] {
                    let points: Vec<_> = outline
                        .iter()
                        .map(|&[x, y]| POINT {
                            x: self.pixels(left + x as u32) + dx,
                            y: self.pixels(top + y as u32) + dy,
                        })
                        .collect();
                    unsafe {
                        let cat = CreatePolygonRgn(points.as_ptr(), points.len() as i32, WINDING);
                        if !combine(region, cat, RGN_OR) {
                            DeleteObject(region);
                            return None;
                        }
                    }
                }
            }
        }
        if unsafe { OffsetRgn(region, x - self.surface().0, 0) } == ERROR {
            unsafe { DeleteObject(region) };
            return None;
        }
        Some(region)
    }

    pub fn clip(
        &self,
        window: HWND,
        layout: Layout,
        outline: &[[u8; 2]],
        keep_previous: bool,
    ) -> bool {
        let Some(region) = self.region(layout, outline) else {
            return false;
        };
        unsafe {
            // Chromium and the window manager can present on different frames.
            // Keep both silhouettes briefly so neither gets cut in half.
            if keep_previous {
                let old = CreateRectRgn(0, 0, 0, 0);
                if !old.is_null() {
                    if GetWindowRgn(window, old) != ERROR {
                        CombineRgn(region, region, old, RGN_OR);
                    }
                    DeleteObject(old);
                }
            }
            // Windows takes ownership of the region only on success.
            if SetWindowRgn(window, region, 0) == 0 {
                DeleteObject(region);
                return false;
            }
        }
        true
    }

    pub fn position(&self, window: HWND, visible: bool) {
        let (x, y, width, height) = self.surface();
        unsafe {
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
            tail: 62,
            compact: true,
        };
        assert_eq!(screen.bounds(layout), (-1446, 60, 972, 66, 57));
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
                    tail: 0,
                    compact: height == 44,
                };
                let (x, y, w, h, d) = screen.bounds(layout);
                assert!(((x - area.left) - (area.right - x - w)).abs() <= 1);
                assert_eq!(y, area.top);
                assert_eq!(w, (width * dpi).div_ceil(96) as i32);
                assert_eq!(h, (height * dpi).div_ceil(96) as i32);
                assert!(d <= h && y + h <= area.bottom && x >= area.left);
            }
        }
    }

    #[test]
    fn native_mask_keeps_the_first_translucent_pixel_on_both_arcs() {
        let area = RECT {
            left: 0,
            top: 0,
            right: 7680,
            bottom: 4320,
        };
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288, 336, 384] {
            let screen = Screen {
                handle: null_mut(),
                full: area,
                area,
                dpi,
            };
            for (width, height, radius) in [
                (332, 44, 23),
                (490, 44, 23),
                (648, 44, 23),
                (648, 95, 23), // greeting
                (526, 414, 29),
                (762, 184, 29),
                (414, 276, 29),
                (414, 239, 29), // settings
            ] {
                let layout = Layout {
                    width,
                    height,
                    tail: 0,
                    compact: radius == 23,
                };
                let (left, _, w, h, _) = screen.bounds(layout);
                let offset = left - screen.surface().0;
                let region = screen.region(layout, &[]).unwrap();
                let r = (radius * dpi + 48) / 96;
                // First covered pixel in each scanline of the WebView's
                // continuous corner, including subpixel coverage at tangency.
                for row in 0..r {
                    let t = row as f64 / r as f64;
                    let edge = (r as f64 * (1.0 - (1.0 - t.powf(2.5)).powf(0.4))).floor() as i32;
                    let y = h - r as i32 + row as i32;
                    for x in [edge, w - 1 - edge] {
                        assert_ne!(
                            unsafe { PtInRegion(region, offset + x, y) },
                            0,
                            "clip at {dpi} dpi, {width} wide, ({x}, {y})"
                        );
                    }
                }
                assert_eq!(unsafe { PtInRegion(region, offset + 1, h - 1) }, 0);
                assert_eq!(unsafe { PtInRegion(region, offset + w - 2, h - 1) }, 0);
                for (x, y) in [(-1, 0), (w, 0), (w / 2, h)] {
                    assert_eq!(unsafe { PtInRegion(region, offset + x, y) }, 0);
                }
                unsafe { DeleteObject(region) };
            }
        }
    }

    #[test]
    fn pull_only_opens_the_travel_strip_and_keeps_the_surface_stationary() {
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        };
        let outline = [[2, 17], [9, 2], [36, 2], [42, 17], [37, 40], [11, 40]];
        for dpi in [96, 120, 144, 168, 192, 216, 240, 288] {
            let screen = Screen {
                handle: null_mut(),
                full: bounds,
                area: bounds,
                dpi,
            };
            let rest = Layout {
                width: 648,
                height: 44,
                tail: REST,
                compact: true,
            };
            let pulling = Layout {
                tail: TRAVEL,
                ..rest
            };
            assert_eq!(screen.bounds(rest), screen.bounds(pulling));
            let offset = screen.bounds(rest).0 - screen.surface().0;
            for layout in [rest, pulling, Layout { tail: 0, ..rest }] {
                let region = screen.region(layout, &outline).unwrap();
                let inside = |x, y| unsafe {
                    PtInRegion(region, offset + screen.pixels(x), screen.pixels(y)) != 0
                };
                assert!(inside(1, 1));
                assert!(!inside(1, 43));
                assert_eq!(inside(610, 52), layout.tail != 0);
                assert_eq!(inside(610, 84), layout.tail != 0);
                assert!(!inside(570, 70) && !inside(636, 150));
                for (x, y) in [(592, 46), (610, 125), (629, 160)] {
                    assert_eq!(inside(x, y), layout.tail == TRAVEL);
                }
                unsafe { DeleteObject(region) };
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
            tail: 62,
            compact: false,
        };
        assert_eq!(screen.bounds(layout), (-640, -400, 640, 400, 72));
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
