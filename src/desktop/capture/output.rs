//! Output receives only opaque, flattened pixels. No titles or image metadata.
use super::super::wide;
use super::*;
use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::HGLOBAL as Global,
        Graphics::Imaging::*,
        System::Com::{StructuredStorage::CreateStreamOnHGlobal, *},
    },
    core::Result as WinResult,
};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL},
    Graphics::Gdi::*,
    System::{DataExchange::*, Memory::*, Ole::CF_DIBV5},
    UI::{Controls::Dialogs::*, WindowsAndMessaging::*},
};

pub(super) fn dialog(owner: HWND, l: Locale) -> Result<Option<PathBuf>, Failure> {
    let mut buffer = vec![0u16; 32768];
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let name = wide(&format!("Disland-{now}.png"));
    buffer[..name.len()].copy_from_slice(&name);
    let filter = wide("PNG (*.png)\0*.png\0");
    let title = wide(l.text("另存为 PNG", "Save as PNG"));
    let ext = wide("png");
    let mut opts = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: title.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        Flags: OFN_PATHMUSTEXIST
            | OFN_OVERWRITEPROMPT
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    if unsafe { GetSaveFileNameW(&mut opts) } == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 {
            Ok(None)
        } else {
            Err(Failure::Save)
        };
    }
    let len = buffer.iter().position(|v| *v == 0).ok_or(Failure::Save)?;
    let path = PathBuf::from(OsString::from_wide(&buffer[..len]));
    // Do not silently change the path after the user's overwrite confirmation.
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err(Failure::Save);
    }
    Ok(Some(path))
}

fn stream(image: &Frame) -> WinResult<IStream> {
    let (w, h) = (image.rect.width() as u32, image.rect.height() as u32);
    unsafe {
        let stream = CreateStreamOnHGlobal(Global::default(), true)?;
        {
            let encoder = render::imaging()?.CreateEncoder(&GUID_ContainerFormatPng, null())?;
            encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            encoder.CreateNewFrame(&mut frame, null_mut())?;
            let frame = frame.ok_or_else(windows::core::Error::empty)?;
            frame.Initialize(None)?;
            frame.SetSize(w, h)?;
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut fmt)?;
            if fmt != GUID_WICPixelFormat32bppBGRA {
                return Err(windows::core::Error::empty());
            }
            frame.WritePixels(h, w * 4, &image.data)?;
            frame.Commit()?;
            encoder.Commit()?;
        }
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        Ok(stream)
    }
}

fn png(image: &Frame) -> Result<Vec<u8>, Failure> {
    let stream = stream(image).map_err(|_| Failure::Draw)?;
    let mut stats = STATSTG::default();
    unsafe { stream.Stat(&mut stats, STATFLAG_NONAME) }.map_err(|_| Failure::Draw)?;
    let len = u32::try_from(stats.cbSize).map_err(|_| Failure::Size)?;
    let mut data = Vec::<u8>::new();
    data.try_reserve_exact(len as usize)
        .map_err(|_| Failure::Size)?;
    data.resize(len as usize, 0);
    let mut n = 0;
    unsafe { stream.Read(data.as_mut_ptr().cast(), len, Some(&mut n)) }
        .ok()
        .map_err(|_| Failure::Draw)?;
    if n != len || len == 0 {
        return Err(Failure::Draw);
    }
    Ok(data)
}

fn atomic_write(path: &Path, data: &[u8], ticket: &Ticket) -> io::Result<()> {
    if !ticket.active() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = path.with_file_name(format!(".disland-{}-{stamp}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = file.write_all(data).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| {
        if ticket.active() {
            fs::rename(&tmp, path)
        } else {
            Err(io::ErrorKind::Interrupted.into())
        }
    }) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub(super) fn save(image: &Frame, path: &Path, ticket: &Ticket) -> Result<(), Failure> {
    atomic_write(path, &png(image)?, ticket).map_err(|_| Failure::Save)
}

fn dib_header(image: &Frame) -> BITMAPV5HEADER {
    BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: image.rect.width(),
        bV5Height: -image.rect.height(),
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5SizeImage: image.data.len() as u32,
        bV5RedMask: 0x00ff0000,
        bV5GreenMask: 0x0000ff00,
        bV5BlueMask: 0x000000ff,
        bV5AlphaMask: 0xff000000,
        bV5CSType: u32::from_be_bytes(*b"sRGB"),
        bV5Intent: LCS_GM_IMAGES as u32,
        ..Default::default()
    }
}

struct Block(HGLOBAL);

impl Block {
    fn new(data: &[u8], header: Option<BITMAPV5HEADER>) -> Result<Self, Failure> {
        let n = if header.is_some() {
            size_of::<BITMAPV5HEADER>()
        } else {
            0
        };
        unsafe {
            let block = Self(GlobalAlloc(GMEM_MOVEABLE, n + data.len()));
            if block.0.is_null() {
                return Err(Failure::Clipboard);
            }
            let dst = GlobalLock(block.0).cast::<u8>();
            if dst.is_null() {
                return Err(Failure::Clipboard);
            }
            if let Some(h) = header {
                dst.cast::<BITMAPV5HEADER>().write_unaligned(h);
            }
            dst.add(n)
                .copy_from_nonoverlapping(data.as_ptr(), data.len());
            GlobalUnlock(block.0);
            Ok(block)
        }
    }

    fn publish(mut self, format: u32) -> Result<(), Failure> {
        if unsafe { SetClipboardData(format, self.0) }.is_null() {
            return Err(Failure::Clipboard);
        }
        self.0 = null_mut(); // ownership transferred to Windows
        Ok(())
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}

struct Clipboard(HWND);
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
            DestroyWindow(self.0);
        }
    }
}

impl Clipboard {
    fn open(ticket: &Ticket) -> Result<Self, Failure> {
        // Own the clipboard on this worker, with a non-null HWND. CF_DIBV5
        // and PNG are rendered eagerly, so no message pump or delayed data.
        unsafe {
            let window = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if window.is_null() {
                return Err(Failure::Clipboard);
            }
            if retry_open(ticket, || OpenClipboard(window) != 0, std::thread::sleep) {
                return Ok(Self(window));
            }
            DestroyWindow(window);
            Err(Failure::Clipboard)
        }
    }
}

fn retry_open(
    ticket: &Ticket,
    mut open: impl FnMut() -> bool,
    mut wait: impl FnMut(Duration),
) -> bool {
    for ms in [0, 12, 24, 48, 96] {
        if ms != 0 {
            wait(Duration::from_millis(ms));
        }
        if !ticket.active() {
            break;
        }
        if open() {
            return true;
        }
    }
    false
}

fn register(name: &str) -> Result<u32, Failure> {
    let format = unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) };
    if format == 0 {
        Err(Failure::Clipboard)
    } else {
        Ok(format)
    }
}

fn publish<T>(
    exclusion: Option<(u32, T)>,
    dib: T,
    png: (u32, T),
    mut set: impl FnMut(T, u32) -> Result<(), Failure>,
) -> Result<(), Failure> {
    // Fail closed. No pixels are published if Windows rejects the requested
    // exclusion from clipboard history and cloud processing.
    if let Some((id, value)) = exclusion {
        set(value, id)?;
    }
    set(dib, CF_DIBV5 as u32)?;
    set(png.1, png.0)
}

pub(super) fn copy(image: &Frame, private: bool, ticket: &Ticket) -> Result<(), Failure> {
    // Prepare everything before opening or clearing the user's clipboard.
    let png_id = register("PNG")?;
    let encoded = Block::new(&png(image)?, None)?;
    let dib = Block::new(&image.data, Some(dib_header(image)))?;
    let exclusion = if private {
        Some((
            register("ExcludeClipboardContentFromMonitorProcessing")?,
            Block::new(&[0; 4], None)?,
        ))
    } else {
        None
    };
    let _clipboard = Clipboard::open(ticket)?;
    if !ticket.active() || unsafe { EmptyClipboard() } == 0 {
        return Err(Failure::Clipboard);
    }
    publish(exclusion, dib, (png_id, encoded), Block::publish)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use windows_sys::Win32::System::Memory::GlobalSize;

    #[test]
    fn wic_and_clipboard_payloads_match_the_redacted_source() {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        {
            let r = Rect::new(-20, -10, 240, 110);
            let mut frame = Frame::blank(r).unwrap();
            frame.fill(r, [19, 54, 71, 255]);
            let tiles = vec![Arc::new(frame)];
            let scene = Scene {
                rect: r.expand(-3),
                marks: vec![
                    Mark {
                        shape: Shape::Text("截图\nDisland".into()),
                        start: Point::new(-12, -4),
                        end: r.end(),
                        style: Style::default(),
                    },
                    Mark {
                        shape: Shape::Redact,
                        start: Point::new(80, 20),
                        end: Point::new(108, 70),
                        style: Style::default(),
                    },
                    Mark {
                        shape: Shape::Arrow,
                        start: Point::new(60, 40),
                        end: Point::new(145, 40),
                        style: Style::default(),
                    },
                    Mark {
                        shape: Shape::Rectangle,
                        start: Point::new(68, 30),
                        end: Point::new(130, 66),
                        style: Style::default(),
                    },
                    Mark {
                        shape: Shape::Number(1),
                        start: Point::new(180, 20),
                        end: r.end(),
                        style: Style::default(),
                    },
                    Mark {
                        shape: Shape::Mosaic,
                        start: Point::new(89, 30),
                        end: Point::new(122, 70),
                        style: Style::default(),
                    },
                    Mark {
                        shape: Shape::Pen(Arc::from([Point::new(40, 20)])),
                        start: Point::new(144, 75),
                        end: r.end(),
                        style: Style::default(),
                    },
                ],
            };
            let image = render::flatten(&tiles, &scene).unwrap();
            assert_eq!(image.rect, scene.rect);
            assert_ne!(image.pixel(Point::new(185, 23)), [19, 54, 71, 255]);
            assert!(
                (-12..46)
                    .any(|x| (0..49).any(|y| image.pixel(Point::new(x, y)) != [19, 54, 71, 255]))
            );
            for y in 20..70 {
                for x in 80..108 {
                    assert_eq!(image.pixel(Point::new(x, y)), [0, 0, 0, 255]);
                }
            }
            assert!(image.data[3..].iter().step_by(4).all(|a| *a == 255));
            // Exercise real global allocations but never open the system clipboard.
            let header = dib_header(&image);
            let dib = Block::new(&image.data, Some(header)).unwrap();
            unsafe {
                let len = size_of::<BITMAPV5HEADER>();
                assert_eq!(len, 124);
                assert!(GlobalSize(dib.0) >= len + image.data.len());
                let data = GlobalLock(dib.0).cast::<u8>();
                assert!(!data.is_null());
                assert_eq!(
                    data.cast::<BITMAPV5HEADER>().read_unaligned().bV5Height,
                    -scene.rect.height()
                );
                assert_eq!(
                    std::slice::from_raw_parts(data.add(len), image.data.len()),
                    image.data
                );
                GlobalUnlock(dib.0);
                let stream = stream(&image).unwrap();
                let decoder = render::imaging()
                    .unwrap()
                    .CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnLoad)
                    .unwrap();
                let frame = decoder.GetFrame(0).unwrap();
                let src = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame).unwrap();
                let mut actual = vec![0; image.data.len()];
                src.CopyPixels(null(), scene.rect.width() as u32 * 4, &mut actual)
                    .unwrap();
                assert_eq!(actual, image.data);
            }
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("示例.png");
            fs::write(&path, b"old").unwrap();
            save(&image, &path, &Ticket::default()).unwrap();
            assert!(fs::read(&path).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        unsafe {
            CoUninitialize();
        }
    }

    #[test]
    fn failed_privacy_marker_blocks_pixels_and_open_retries_are_bounded() {
        let mut calls = Vec::new();
        let result = publish(
            Some((500, "private")),
            "pixels",
            (501, "png"),
            |value, id| {
                calls.push((id, value));
                Err(Failure::Clipboard)
            },
        );
        assert_eq!(result, Err(Failure::Clipboard));
        assert_eq!(calls, [(500, "private")]);
        let mut order = Vec::new();
        publish(None, (), (501, ()), |(), id| {
            order.push(id);
            Ok(())
        })
        .unwrap();
        assert_eq!(order, [CF_DIBV5 as u32, 501]);
        let ticket = Ticket::default();
        let mut attempts = 0;
        let mut delays = Vec::new();
        assert!(!retry_open(
            &ticket,
            || {
                attempts += 1;
                false
            },
            |d| delays.push(d.as_millis())
        ));
        assert_eq!(attempts, 5);
        assert_eq!(delays, [12, 24, 48, 96]);
        assert!(retry_open(
            &ticket,
            || {
                attempts += 1;
                attempts == 7
            },
            |_| {}
        ));
        assert!(!retry_open(
            &ticket,
            || {
                attempts += 1;
                false
            },
            |_| ticket.cancel()
        ));
        assert_eq!(attempts, 8);
    }

    #[test]
    fn failed_replace_removes_partial_file_and_preserves_destination() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("already.png");
        fs::create_dir(&dest).unwrap();
        assert!(atomic_write(&dest, b"test", &Ticket::default()).is_err());
        let stale = Ticket::default();
        stale.cancel();
        assert!(atomic_write(&dir.path().join("late.png"), b"test", &stale).is_err());
        assert!(dest.is_dir());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
