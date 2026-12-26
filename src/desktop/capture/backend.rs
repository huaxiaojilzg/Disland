use super::*;
use std::{mem::size_of, ptr::null_mut, sync::Arc};
use windows_sys::Win32::{
    Graphics::{Dwm::*, Gdi::*},
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::*,
};

pub(super) struct Snapshot {
    pub tiles: Tiles,
    pub windows: Vec<SnapWindow>,
}

/// Keep the hit mask frozen with the pixels. Querying the live HWND while
/// hovering would see our own overlay and windows may have moved by then.
pub(super) struct SnapWindow {
    pub rect: Rect,
    parts: Vec<Rect>,
}

impl From<Rect> for SnapWindow {
    fn from(rect: Rect) -> Self {
        Self {
            rect,
            parts: Vec::new(),
        }
    }
}

impl SnapWindow {
    pub fn contains(&self, p: Point) -> bool {
        self.rect.contains(p)
            && (self.parts.is_empty() || self.parts.iter().any(|part| part.contains(p)))
    }

    fn read(hwnd: HWND, frame: Rect) -> Option<Self> {
        if !frame.valid() {
            return None;
        }
        let mut clip = RECT::default();
        let kind = unsafe { GetWindowRgnBox(hwnd, &mut clip) };
        if kind == NULLREGION {
            return None;
        }
        // No explicit region is the common case. Keep DWM's visible frame,
        // which already excludes the invisible resize border.
        let mut outer = RECT::default();
        if kind == ERROR || unsafe { GetWindowRect(hwnd, &mut outer) } == 0 {
            return Some(frame.into());
        }
        // Region coordinates are relative to the window, not its client
        // area or the DWM frame.
        let origin = Point::new(outer.left, outer.top);
        let rect = frame.intersect(Rect::from(clip).shifted(origin.x, origin.y))?;
        let parts = if kind == COMPLEXREGION {
            region_parts(hwnd, origin)
        } else {
            Vec::new()
        };
        Some(Self { rect, parts })
    }
}

fn region_parts(hwnd: HWND, origin: Point) -> Vec<Rect> {
    // RGNDATA has a variable-sized RECT array. Bound each snapshot entry
    // and fall back to the tight region box for unusually complex shapes.
    #[repr(C)]
    struct RegionData {
        header: RGNDATAHEADER,
        parts: [RECT; 512],
    }
    let mut data = RegionData {
        header: RGNDATAHEADER::default(),
        parts: [RECT::default(); 512],
    };
    let ok = unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_null() {
            return Vec::new();
        }
        let read = GetWindowRgn(hwnd, region) == COMPLEXREGION
            && GetRegionData(
                region,
                size_of::<RegionData>() as u32,
                (&raw mut data).cast(),
            ) != 0;
        DeleteObject(region);
        read
    };
    let count = data.header.nCount as usize;
    if !ok || data.header.iType != RDH_RECTANGLES || count > data.parts.len() {
        return Vec::new();
    }
    data.parts[..count]
        .iter()
        .map(|&r| Rect::from(r).shifted(origin.x, origin.y))
        .collect()
}

/// Each DIB owns its memory DC and restores the previous bitmap before deletion.
pub(super) struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

pub(super) fn header(rect: Rect) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: rect.width(),
            biHeight: -rect.height(),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    }
}

impl Surface {
    pub fn new(rect: Rect) -> Result<Self, Failure> {
        let len = bytes(rect).ok_or(Failure::Size)?;
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(Failure::Draw);
            }
            let mut bits = null_mut();
            let bitmap =
                CreateDIBSection(dc, &header(rect), DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut result = Self {
                dc,
                bitmap,
                old: null_mut(),
                bits: bits.cast(),
                len,
            };
            if bits.is_null() || bitmap.is_null() {
                return Err(Failure::Draw);
            }
            result.old = SelectObject(dc, bitmap);
            if result.old.is_null() {
                return Err(Failure::Draw);
            }
            Ok(result)
        }
    }

    pub fn pixels(&mut self) -> Result<&mut [u8], Failure> {
        // SAFETY: The selected top-down, 32-bit DIB has exactly len bytes.
        // Flush all queued GDI writes before accessing it through the CPU.
        unsafe {
            if GdiFlush() == 0 {
                return Err(Failure::Draw);
            }
            Ok(std::slice::from_raw_parts_mut(self.bits, self.len))
        }
    }

    pub fn scaled(image: &Frame, to: Rect) -> Result<Self, Failure> {
        let mut dst = Self::new(to)?;
        if to.width() == image.rect.width() && to.height() == image.rect.height() {
            dst.pixels()?.copy_from_slice(&image.data);
        } else {
            unsafe {
                SetStretchBltMode(dst.dc, HALFTONE);
                SetBrushOrgEx(dst.dc, 0, 0, null_mut());
                let n = StretchDIBits(
                    dst.dc,
                    0,
                    0,
                    to.width(),
                    to.height(),
                    0,
                    0,
                    image.rect.width(),
                    image.rect.height(),
                    image.data.as_ptr().cast(),
                    &header(image.rect),
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                if n == 0 || n == -1 {
                    return Err(Failure::Draw);
                }
            }
        }
        Ok(dst)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.old.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.dc);
        }
    }
}

struct DesktopDc(HDC);
impl Drop for DesktopDc {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(null_mut(), self.0);
        }
    }
}

pub(super) fn capture_tile(dc: HDC, r: Rect) -> Result<Frame, Failure> {
    let mut dst = Surface::new(r)?;
    if unsafe {
        BitBlt(
            dst.dc,
            0,
            0,
            r.width(),
            r.height(),
            dc,
            r.left,
            r.top,
            SRCCOPY | CAPTUREBLT,
        )
    } == 0
    {
        return Err(Failure::ReadScreen);
    }
    let src = dst.pixels()?;
    let mut data = Vec::new();
    data.try_reserve_exact(src.len())
        .map_err(|_| Failure::Size)?;
    data.extend_from_slice(src);
    for a in data[3..].iter_mut().step_by(4) {
        *a = 255;
    }
    Ok(Frame { rect: r, data })
}

unsafe extern "system" fn collect(hwnd: HWND, state: isize) -> i32 {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == GetCurrentProcessId()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || hwnd == GetShellWindow()
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT != 0
        {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return 1;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut r).cast(),
            size_of::<RECT>() as u32,
        ) < 0
            && GetWindowRect(hwnd, &mut r) == 0
        {
            return 1;
        }
        // EnumWindows invokes this callback synchronously, in Z order.
        let list = &mut *(state as *mut Vec<SnapWindow>);
        if let Some(window) = SnapWindow::read(hwnd, r.into()) {
            list.push(window);
        }
        i32::from(list.len() < 2048)
    }
}

pub(super) fn snapshot(screens: &[Display]) -> Result<Snapshot, Failure> {
    let mut total = 0usize;
    for screen in screens {
        total = total
            .checked_add(bytes(screen.full).ok_or(Failure::Size)?)
            .ok_or(Failure::Size)?;
        if total > FRAME_BUDGET {
            return Err(Failure::Size);
        }
    }
    if total == 0 {
        return Err(Failure::Capture);
    }
    let mut windows = Vec::<SnapWindow>::new();
    unsafe {
        // Called only on explicit capture, after hiding the island and pins.
        if DwmFlush() < 0 {
            return Err(Failure::Capture);
        }
        EnumWindows(Some(collect), (&raw mut windows) as isize);
    }
    if !window::input_desktop() {
        return Err(Failure::ReadScreen);
    }
    let dc = DesktopDc(unsafe { GetDC(null_mut()) });
    if dc.0.is_null() {
        return Err(Failure::ReadScreen);
    }
    let mut tiles = Vec::new();
    for screen in screens {
        tiles.push(Arc::new(capture_tile(dc.0, screen.full)?));
    }
    Ok(Snapshot { tiles, windows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_skips_transparent_margins_and_holes_of_shaped_windows() {
        let w = window::Window::new(
            window::BAR,
            null_mut(),
            Rect::new(80, 40, 842, 760),
            "Snap region test",
        )
        .unwrap();
        let mut outer = RECT::default();
        assert_ne!(unsafe { GetWindowRect(w.0, &mut outer) }, 0);
        let frame = Rect::from(outer);
        let origin = frame.start();
        let inner = frame.expand(-2);
        assert_eq!(SnapWindow::read(w.0, inner).unwrap().rect, inner);
        unsafe {
            let band = CreateRectRgn(200, 0, 500, 44);
            let cord = CreateRectRgn(460, 44, 464, 100);
            assert_eq!(CombineRgn(band, band, cord, RGN_OR), COMPLEXREGION);
            DeleteObject(cord);
            assert_ne!(SetWindowRgn(w.0, band, 0), 0);
        }
        let hit = SnapWindow::read(w.0, inner).unwrap();
        assert_eq!(hit.rect, Rect::at(origin.shift(200, 2), 300, 98));
        // A snapshot must keep its original mask even if the window changes.
        assert_ne!(
            unsafe { SetWindowRgn(w.0, CreateRectRgn(0, 0, 0, 0), 0) },
            0
        );
        assert!(SnapWindow::read(w.0, frame).is_none());
        assert!(hit.contains(origin.shift(235, 22)));
        assert!(hit.contains(origin.shift(460, 70)));
        assert!(!hit.contains(origin.shift(235, 70)));
        assert!(!hit.contains(origin.shift(235, 500)));
    }

    #[test]
    fn memory_dc_bitblt_keeps_orientation_and_repairs_alpha() {
        let mut src = Surface::new(Rect::new(0, 0, 45, 23)).unwrap();
        for (i, p) in src.pixels().unwrap().chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(&[(i % 45) as u8, (i / 45) as u8, 77, 0]);
        }
        for _ in 0..100 {
            let copy = capture_tile(src.dc, Rect::new(12, 2, 26, 23)).unwrap();
            assert_eq!(copy.pixel(Point::new(12, 2)), [12, 2, 77, 255]);
            assert_eq!(copy.pixel(Point::new(25, 22)), [25, 22, 77, 255]);
            assert!(copy.data[3..].iter().step_by(4).all(|a| *a == 255));
        }
    }
}
