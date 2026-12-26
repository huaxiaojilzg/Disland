//! The isolated fixture never reads the desktop or writes to the user's
//! clipboard. Real desktop coverage has a separate, explicit opt-in.
mod interactive;
use super::*;
use std::{mem::size_of, ptr::null, sync::Arc};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::{
    Foundation::{GetLastError, HWND},
    System::{
        DataExchange::*,
        Memory::*,
        Ole::CF_DIBV5,
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        StationsAndDesktops::*,
        Threading::{
            GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetCurrentThreadId, GetGuiResources,
        },
    },
    UI::Input::KeyboardAndMouse::*,
};

fn isolated_station() -> bool {
    let name = format!("DislandFixture{}", std::process::id());
    unsafe {
        let rights = WINSTA_CREATEDESKTOP
            | WINSTA_ACCESSCLIPBOARD
            | WINSTA_READATTRIBUTES
            | WINSTA_ACCESSGLOBALATOMS;
        let sta =
            CreateWindowStationW(wide(&name).as_ptr(), CWF_CREATE_ONLY, rights as u32, null());
        if !sta.is_null() {
            assert_ne!(
                SetProcessWindowStation(sta),
                0,
                "attach station {}",
                GetLastError()
            );
        } else {
            println!(
                "Private station unavailable ({}). Skipping clipboard publication.",
                GetLastError()
            );
        }
        let desktop_name = if sta.is_null() { &name } else { "Default" };
        let desk = CreateDesktopW(
            wide(desktop_name).as_ptr(),
            null(),
            null(),
            0,
            DESKTOP_CREATEWINDOW | DESKTOP_READOBJECTS | DESKTOP_WRITEOBJECTS | DESKTOP_ENUMERATE,
            null(),
        );
        assert!(!desk.is_null(), "create desktop {}", GetLastError());
        assert_ne!(
            SetThreadDesktop(desk),
            0,
            "attach desktop {}",
            GetLastError()
        );
        assert_eq!(GetThreadDesktop(GetCurrentThreadId()), desk);
        if sta.is_null() {
            return false;
        }
        let actual = GetProcessWindowStation();
        let mut flags = USEROBJECTFLAGS::default();
        assert_ne!(
            GetUserObjectInformationW(
                actual,
                UOI_FLAGS,
                (&raw mut flags).cast(),
                size_of::<USEROBJECTFLAGS>() as u32,
                null_mut()
            ),
            0
        );
        assert_eq!(flags.dwFlags & WSF_VISIBLE as u32, 0);
        let mut buf = [0u16; 128];
        assert_ne!(
            GetUserObjectInformationW(actual, UOI_NAME, buf.as_mut_ptr().cast(), 256, null_mut()),
            0
        );
        assert_eq!(
            String::from_utf16_lossy(&buf[..buf.iter().position(|u| *u == 0).unwrap()]),
            name
        );
        // Station and desktop handles are intentionally process-scoped. The
        // child exits immediately after the test, also on assertion failure.
        true
    }
}

fn picture(r: Rect) -> Arc<Frame> {
    let mut im = Frame::blank(r).unwrap();
    for (i, p) in im.data.chunks_exact_mut(4).enumerate() {
        p.copy_from_slice(&[
            (i % 217) as u8,
            (i / r.width() as usize % 209) as u8,
            88,
            255,
        ]);
    }
    Arc::new(im)
}

fn clipboard(image: &Frame) {
    for private in [true, false] {
        output::copy(image, private, &Ticket::default()).unwrap();
        unsafe {
            let png = RegisterClipboardFormatW(wide("PNG").as_ptr());
            let exclude = RegisterClipboardFormatW(
                wide("ExcludeClipboardContentFromMonitorProcessing").as_ptr(),
            );
            assert_ne!(OpenClipboard(null_mut()), 0);
            assert_eq!(IsClipboardFormatAvailable(exclude) != 0, private);
            let dib = GetClipboardData(CF_DIBV5 as u32);
            assert!(!dib.is_null());
            let data = GlobalLock(dib).cast::<u8>();
            assert!(!data.is_null());
            assert_eq!(
                std::slice::from_raw_parts(data.add(124), image.data.len()),
                image.data
            );
            GlobalUnlock(dib);
            let encoded = GetClipboardData(png);
            assert!(!encoded.is_null());
            let data = GlobalLock(encoded).cast::<u8>();
            assert!(!data.is_null());
            assert_eq!(std::slice::from_raw_parts(data, 8), b"\x89PNG\r\n\x1a\n");
            GlobalUnlock(encoded);
            CloseClipboard();
        }
    }
}

#[test]
#[ignore = "creates a private Win32 window station and desktop"]
fn native_capture_fixture() {
    const CHILD: &str = "DISLAND_CAPTURE_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "desktop::capture::tests::native_capture_fixture",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    let private = isolated_station();
    assert!(!window::input_desktop());
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    if private {
        clipboard(&picture(Rect::new(-12, 5, 256, 194)));
    }
    let r = Rect::new(0, 0, 960, 640);
    let d = Display {
        full: r,
        work: r,
        dpi: 96,
    };
    cycle_windows(false);
    if !cfg!(debug_assertions) {
        cycle_windows(true);
    }
    for (left, right) in [
        (144, 96),
        (96, 120),
        (120, 168),
        (192, 144),
        (240, 96),
        (96, 288),
    ] {
        cross_display(left, right);
    }
    let image = exercise_editor(d);
    exercise_pins(image, d);
    exercise_session();
    println!(
        "Native buttons, text, all marks, stable shade, frame disposal on close, zoom, hide, locate, replacement and teardown passed."
    );
    unsafe {
        CoUninitialize();
    }
}

fn resources() -> (u32, u32, usize, u32) {
    unsafe {
        let process = GetCurrentProcess();
        let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        assert_ne!(
            K32GetProcessMemoryInfo(process, (&raw mut mem).cast(), size),
            0
        );
        let mut handles = 0;
        assert_ne!(
            windows_sys::Win32::System::Threading::GetProcessHandleCount(process, &mut handles),
            0
        );
        (
            GetGuiResources(process, GR_GDIOBJECTS),
            GetGuiResources(process, GR_USEROBJECTS),
            mem.PrivateUsage / 1024,
            handles,
        )
    }
}

// The timings omit user input, focus activation, DWM sync and desktop reads.
// They cover the synthetic GDI blit through a painted editor. Keep the slower
// debug fixture short and use --release for a 100-cycle lifetime check.
fn cycle_windows(dual: bool) {
    let r = if dual {
        Rect::new(0, 0, 3840, 2160)
    } else {
        Rect::new(0, 0, 1920, 1080)
    };
    let d = Display {
        full: r,
        work: r,
        dpi: 96,
    };
    let mut displays = vec![d];
    if dual {
        let left = r.shifted(-r.width(), 0);
        displays.push(Display {
            full: left,
            work: left,
            dpi: 144,
        });
    }
    let mut src = backend::Surface::new(r).unwrap();
    src.pixels().unwrap().fill(95);
    let cycle = || {
        let start = Instant::now();
        let tiles: Tiles = displays
            .iter()
            .map(|display| {
                let mut image = backend::capture_tile(src.dc, r).unwrap();
                image.rect = display.full;
                Arc::new(image)
            })
            .collect();
        let refs: Vec<_> = tiles.iter().map(Arc::downgrade).collect();
        let image = tiles[0].clone();
        let snapshot = backend::Snapshot {
            tiles,
            windows: vec![r.into()],
        };
        let mut editor = editor::Editor::open(
            snapshot,
            &displays,
            Locale::Chinese,
            false,
            None,
            r.center(),
        )
        .unwrap();
        paint(&mut editor);
        let elapsed = start.elapsed().as_micros();
        // Count the live icon, font, tooltip and hover-window resources as
        // well as the initially hidden editor. Exclude gestures from timing.
        let owner = editor.owner();
        stroke(&mut editor, (100, 120), (1080, 740));
        send(&mut editor, owner, WM_KEYDOWN, VK_R as usize, 0);
        paint(&mut editor);
        let mut pins = pins::Pins::default();
        pins.insert(image, None, &[d]).unwrap();
        pins.sync(owner);
        let pin = unsafe {
            FindWindowW(
                wide("Disland.Capture").as_ptr(),
                wide("Disland · #1").as_ptr(),
            )
        };
        assert!(!pin.is_null());
        pins.handle(
            &MSG {
                hwnd: pin,
                message: WM_MOUSEMOVE,
                ..Default::default()
            },
            owner,
            Locale::Chinese,
        )
        .unwrap();
        let dock = unsafe {
            FindWindowW(
                wide("Disland.Capture").as_ptr(),
                wide("贴图工具栏").as_ptr(),
            )
        };
        assert!(!dock.is_null() && pins.owns(dock));
        drop(editor);
        drop(pins);
        assert_eq!(unsafe { IsWindow(dock) }, 0);
        assert!(
            refs.iter().all(|r| r.upgrade().is_none()),
            "image retained after closing"
        );
        elapsed
    };
    for _ in 0..3 {
        cycle();
    }
    let before = resources();
    let iterations = if cfg!(debug_assertions) { 5 } else { 100 };
    let mut times = Vec::new();
    for i in 0..iterations {
        let t = cycle();
        if i < 30 {
            times.push(t);
        }
        if i == 29 || i == 59 {
            println!("Cycle {} resource sample {:?}", i + 1, resources());
        }
    }
    let after = resources();
    times.sort_unstable();
    let percentile = |q: usize| times[(times.len() * q).div_ceil(100) - 1] as f64 / 1000.;
    println!(
        "Synthetic {} memory DC to editor ({} samples) P50 {:.2} ms, P95 {:.2} ms",
        if dual { "dual 4K" } else { "1080p" },
        times.len(),
        percentile(50),
        percentile(95)
    );
    println!(
        "{iterations} editor + pin cycles (GDI, USER, private KiB, handles): {before:?} -> {after:?}"
    );
    // Allow for a transient system-owned GUI object, never one per cycle.
    assert!(after.0 <= before.0 + 2 && after.1 <= before.1 + 2);
    assert!(after.3 <= before.3 + 12, "possible handle leak");
}

fn send(
    editor: &mut editor::Editor,
    hwnd: HWND,
    message: u32,
    w_param: usize,
    l_param: isize,
) -> editor::Intent {
    editor
        .handle(&MSG {
            hwnd,
            message,
            wParam: w_param,
            lParam: l_param,
            ..Default::default()
        })
        .unwrap()
}

fn exercise_shortcuts(owner: HWND) {
    let peer =
        window::Window::new(window::BAR, null_mut(), Rect::new(0, 0, 15, 15), "Peer").unwrap();
    let mut original = hotkey::Binding::new(owner);
    let mut other = hotkey::Binding::new(peer.0);
    let first = Shortcut {
        ctrl: true,
        alt: true,
        shift: true,
        key: VK_F8 as u8,
    };
    let second = Shortcut {
        key: VK_F9 as u8,
        ..first
    };
    original.set(Some(first)).unwrap();
    other.set(Some(second)).unwrap();
    assert!(matches!(original.set(Some(second)), Err(Failure::Shortcut)));
    // A failed swap must have left the first key registered at the OS level.
    assert!(matches!(other.set(Some(first)), Err(Failure::Shortcut)));
    other.set(None).unwrap();
    original.set(Some(second)).unwrap();
    other.set(Some(first)).unwrap();
    drop(original);
    other.set(Some(second)).unwrap();
    println!("Native hotkey conflict, rollback, replacement and teardown passed.");
}

fn exercise_session() {
    let (tx, rx) = std::sync::mpsc::channel();
    let owner =
        window::Window::new(window::BAR, null_mut(), Rect::new(0, 0, 15, 15), "Test").unwrap();
    exercise_shortcuts(owner.0);
    let mut c = Controller::new(owner.0, move |completion| tx.send(completion).unwrap());
    c.locale(Locale::Chinese);
    c.warned = true; // No modal prompt in an unattended test.
    let d = displays()[0];
    let point = d.full.center();
    owner.show(true);
    c.request(Request::Delay { seconds: 5 }, false).unwrap();
    c.start(true, false, point, null_mut());
    assert!(c.suppressed() && c.waiting());
    assert_eq!(unsafe { IsWindowVisible(owner.0) }, 0);
    let stale = c.session.as_ref().unwrap().ticket.clone();
    c.start(false, false, point, null_mut());
    assert!(c.session.as_ref().unwrap().ticket.same(&stale));
    c.metrics(true);
    assert!(!c.active() && !stale.active());
    c.request(Request::Delay { seconds: 0 }, false).unwrap();
    c.start(true, false, point, null_mut());
    // Inject the worker completion before the first timer tick. No desktop
    // capture call and no global input or foreground switching are needed.
    let s = c.session.as_mut().unwrap();
    let ticket = s.ticket.clone();
    s.stage = Stage::Freezing(Instant::now(), null_mut());
    assert!(!c.complete(Completion {
        ticket: stale,
        outcome: Outcome::Frozen(Err(Failure::Capture))
    }));
    let mut frame = Frame::blank(d.full).unwrap();
    frame.fill(d.full, [18, 30, 47, 255]);
    assert!(!c.complete(Completion {
        ticket: ticket.clone(),
        outcome: Outcome::Frozen(Ok(backend::Snapshot {
            tiles: vec![Arc::new(frame)],
            windows: vec![]
        }))
    }));
    let e = c.session.as_mut().unwrap().editor().unwrap();
    assert_eq!(e.region(), Some(d.full));
    let h = e.owner();
    let bar = unsafe {
        FindWindowW(
            wide("Disland.Capture").as_ptr(),
            wide("截图工具栏").as_ptr(),
        )
    };
    button(e, bar, "遮挡");
    for (message, x, y) in [
        (WM_LBUTTONDOWN, 10, 10),
        (WM_MOUSEMOVE, 36, 24),
        (WM_LBUTTONUP, 36, 24),
    ] {
        assert!(c.handle(
            &MSG {
                hwnd: h,
                message,
                lParam: pack(x, y),
                ..Default::default()
            },
            false
        ));
    }
    let take = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(rx.try_recv().is_err(), "editing should not queue a crop");
    // A failed clipboard or save must retain the same document for retry.
    for failure in [Failure::Clipboard, Failure::Save, Failure::Pin] {
        assert!(!c.complete(Completion {
            ticket: ticket.clone(),
            outcome: Outcome::Exported(Err(failure))
        }));
        let editor = c.session.as_mut().unwrap().editor().unwrap();
        assert_eq!(editor.error, Some(failure));
        assert!(editor.modified() && !editor.busy);
    }
    c.finish(Action::Pin).unwrap();
    assert!(c.complete(take()));
    assert!(!c.active() && !ticket.active());
    let original = c.pins.image(1).unwrap().0;
    assert_eq!(original.pixel(d.full.start().shift(36, 24)), [0, 0, 0, 255]);
    assert_eq!(
        original.pixel(d.full.start().shift(37, 25)),
        [18, 30, 47, 255]
    );
    c.pin_action(pins::Event::Edit(1), false).unwrap();
    assert!(c.pins.all_hidden() && c.active());
    assert!(!c.session.as_mut().unwrap().editor().unwrap().modified());
    c.finish(Action::Cancel).unwrap();
    assert!(Arc::ptr_eq(&original, &c.pins.image(1).unwrap().0));
    c.start(false, false, point, null_mut());
    assert!(c.pins.all_hidden());
    c.session_change(true);
    c.power_change(true);
    c.power_change(false);
    assert!(c.suppressed() && !c.active() && c.pins.all_hidden());
    c.start(true, false, point, null_mut());
    assert!(!c.active());
    c.session_change(false);
    assert!(!c.suppressed() && !c.pins.all_hidden());
    c.manage(Manage::Hide);
    c.power_change(true);
    c.power_change(false);
    assert!(c.pins.all_hidden());
    println!(
        "Controller cancellation, stale work, retry, pin, re-edit, lock, resume and visibility passed."
    );
}

fn pack(x: i32, y: i32) -> isize {
    ((y as isize) << 16) | (x as isize & 0xffff)
}

fn stroke(editor: &mut editor::Editor, a: (i32, i32), b: (i32, i32)) {
    let h = editor.owner();
    send(editor, h, WM_LBUTTONDOWN, 1, pack(a.0, a.1));
    send(editor, h, WM_MOUSEMOVE, 1, pack(b.0, b.1));
    send(editor, h, WM_LBUTTONUP, 0, pack(b.0, b.1));
}

fn button(editor: &mut editor::Editor, bar: HWND, label: &str) -> editor::Intent {
    editor.handle(&click(bar, label)).unwrap()
}

fn click(bar: HWND, label: &str) -> MSG {
    unsafe {
        let child = FindWindowExW(
            bar,
            null_mut(),
            wide("BUTTON").as_ptr(),
            wide(label).as_ptr(),
        );
        assert!(!child.is_null() && IsWindowVisible(child) != 0, "{label}");
        assert_ne!(IsWindowEnabled(child), 0, "disabled {label}");
        SendMessageW(child, BM_CLICK, 0, 0);
        let mut msg = MSG::default();
        assert_ne!(
            PeekMessageW(&mut msg, bar, window::CLICK, window::CLICK, PM_REMOVE),
            0,
            "no click for {label}"
        );
        assert_eq!(msg.lParam, child as isize);
        msg
    }
}

fn paint(editor: &mut editor::Editor) {
    let mut msg = MSG::default();
    for _ in 0..200 {
        if unsafe { PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) } == 0 {
            return;
        }
        if !editor.owns(msg.hwnd) || editor.handle(&msg).unwrap() == editor::Intent::Pass {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    panic!("capture pump did not settle");
}

fn assert_shade(image: &Frame, p: Point) {
    // The chart uses BGRA #e6ecf4 here. A 45% black overlay leaves 55%.
    let pixel = image.pixel(p);
    assert!(
        pixel
            .into_iter()
            .zip([134, 130, 126, 255])
            .all(|(a, b)| a.abs_diff(b) <= 1),
        "unexpected shade {pixel:?}"
    );
}

fn exercise_editor(d: Display) -> Arc<Frame> {
    let r = d.full;
    let image = sample_window(r);
    let weak = Arc::downgrade(&image);
    let snapshot = backend::Snapshot {
        tiles: vec![image],
        windows: vec![r.expand(-40).into()],
    };
    let mut editor =
        editor::Editor::open(snapshot, &[d], Locale::Chinese, false, None, r.center()).unwrap();
    let h = editor.owner();
    let e = &mut editor;
    paint(e);
    // Simulate a keyboard user on the isolated desktop for the focus check.
    unsafe {
        SetFocus(h);
    }
    assert_eq!(unsafe { GetFocus() }, h);
    let bar = unsafe {
        FindWindowW(
            wide("Disland.Capture").as_ptr(),
            wide("截图工具栏").as_ptr(),
        )
    };
    assert!(!h.is_null() && !bar.is_null());
    assert_eq!(unsafe { IsWindowVisible(bar) }, 0);
    stroke(e, (812, 460), (140, 100));
    paint(e);
    let region = Rect::new(140, 100, 812, 460);
    assert_eq!(e.region(), Some(region));
    send(e, h, WM_KEYDOWN, VK_TAB as usize, 0);
    assert_ne!(unsafe { IsChild(bar, GetFocus()) }, 0);
    // A Chinese IME must not intercept V/R/A/... on the canvas or buttons.
    for hwnd in [h, bar, unsafe { GetFocus() }] {
        assert!(unsafe { windows_sys::Win32::UI::Input::Ime::ImmGetContext(hwnd) }.is_null());
    }
    button(e, bar, "矩形");
    let props =
        unsafe { FindWindowW(wide("Disland.Capture").as_ptr(), wide("标注样式").as_ptr()) };
    assert!(!props.is_null());
    button(e, props, "蓝色");
    button(e, props, "8 px");
    button(e, props, "珊瑚红");
    button(e, props, "3 px");
    let outside = Point::new(74, 325);
    let initial = e.preview_image(d);
    assert_shade(&initial, outside);
    let before = initial.pixel(outside);
    stroke(e, (192, 166), (460, 221));
    let width = |e: &editor::Editor| {
        let Some(worker::Picture::Edits(_, scene)) = e.picture() else {
            panic!("mark missing")
        };
        scene.marks[0].style.width
    };
    send(e, h, WM_MOUSEWHEEL, 120 << 16, pack(10, 10));
    assert_eq!(width(e), 3, "outside the selection");
    send(e, h, WM_MOUSEWHEEL, 60 << 16, pack(280, 180));
    assert_eq!(width(e), 3, "partial wheel step");
    send(e, h, WM_MOUSEWHEEL, 60 << 16, pack(280, 180));
    assert_eq!(width(e), 5);
    send(
        e,
        h,
        WM_MOUSEWHEEL,
        (-120i16 as u16 as usize) << 16,
        pack(280, 180),
    );
    assert_eq!(width(e), 3);
    assert_eq!(
        e.preview_image(d).pixel(outside),
        before,
        "background changed on the first annotation"
    );
    assert!(weak.upgrade().is_some());
    button(e, bar, "箭头");
    stroke(e, (590, 242), (470, 198));
    button(e, bar, "画笔");
    stroke(e, (190, 396), (332, 382));
    button(e, bar, "编号");
    stroke(e, (165, 192), (165, 192));
    button(e, bar, "马赛克");
    let red = unsafe {
        FindWindowExW(
            props,
            null_mut(),
            wide("BUTTON").as_ptr(),
            wide("珊瑚红").as_ptr(),
        )
    };
    assert!(!red.is_null() && unsafe { IsWindowVisible(red) } == 0);
    stroke(e, (450, 294), (581, 324));
    button(e, bar, "遮挡");
    stroke(e, (281, 307), (399, 340));
    button(e, bar, "文字");
    stroke(e, (510, 145), (510, 145));
    let input = unsafe { FindWindowExW(h, null_mut(), wide("EDIT").as_ptr(), null()) };
    assert!(!input.is_null());
    assert_eq!(unsafe { GetFocus() }, input);
    assert_eq!(unsafe { IsWindowVisible(bar) }, 0);
    let bounds = |hwnd| unsafe {
        let mut rect = RECT::default();
        assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
        Rect::from(rect)
    };
    let one_line = bounds(input);
    unsafe {
        // WM_SETTEXT skips EN_CHANGE for a multi-line edit. Replace the
        // selection as the user would, so this exercises actual reflow.
        SendMessageW(
            input,
            windows_sys::Win32::UI::Controls::EM_REPLACESEL,
            1,
            wide("修复建议\r\nCheck timeout").as_ptr() as isize,
        );
    }
    paint(e);
    let two_lines = bounds(input);
    assert!(
        two_lines.height() > one_line.height() && two_lines.width() > one_line.width(),
        "{one_line:?} -> {two_lines:?}"
    );
    assert_eq!(two_lines.intersect(d.full), Some(two_lines));
    assert_eq!(
        send(e, input, WM_KEYDOWN, VK_B as usize, 0),
        editor::Intent::Pass
    );
    assert_eq!(
        send(e, input, WM_KEYDOWN, VK_RETURN as usize, 0),
        editor::Intent::Stay
    );
    assert_eq!(unsafe { IsWindow(input) }, 0);
    let original = e.picture().unwrap();
    let value = |picture: worker::Picture| {
        let worker::Picture::Edits(_, scene) = picture else {
            panic!("missing scene")
        };
        assert_eq!(scene.marks.len(), 7);
        let Shape::Text(text) = &scene.marks[6].shape else {
            panic!("missing text")
        };
        text.clone()
    };
    let original = value(original);
    for key in [VK_ESCAPE, VK_RETURN] {
        stroke(e, (536, 155), (536, 155));
        let edit = unsafe { GetFocus() };
        assert_eq!(edit, unsafe {
            FindWindowExW(h, null_mut(), wide("EDIT").as_ptr(), null())
        });
        unsafe {
            SetWindowTextW(edit, wide("改字").as_ptr());
        }
        send(e, edit, WM_KEYDOWN, key as usize, 0);
        if key == VK_RETURN {
            assert_eq!(value(e.picture().unwrap()).as_ref(), "改字");
            button(e, bar, "撤销");
        }
        assert_eq!(value(e.picture().unwrap()), original);
    }
    stroke(e, (810, 458), (810, 458));
    let edge = unsafe { GetFocus() };
    assert_eq!(unsafe { IsWindowVisible(bar) }, 0);
    assert_eq!(bounds(edge).intersect(d.full), Some(bounds(edge)));
    send(e, edge, WM_KEYDOWN, VK_ESCAPE as usize, 0);
    send(e, h, WM_KEYDOWN, VK_B as usize, 0);
    assert_eq!(unsafe { IsWindowVisible(props) }, 0);
    button(e, bar, "撤销");
    button(e, bar, "重做");
    send(e, h, WM_KEYDOWN, VK_A as usize, 0);
    paint(e);
    assert_ne!(unsafe { IsWindowVisible(red) }, 0);
    let controls = with_controls(e.preview_image(d), &[bar, props]);
    fixture_file("editor-style.png", &controls);
    button(e, bar, "选择");
    assert_eq!(unsafe { IsWindowVisible(props) }, 0);
    paint(e);
    let combined = with_controls(e.preview_image(d), &[bar]);
    fixture_file("editor.png", &combined);
    // Resize by the border, away from any handle. Part of the mosaic now
    // lies in the shade, and the entire solid redaction is outside the crop.
    stroke(e, (140, 190), (500, 190));
    assert_eq!(e.region(), Some(Rect::new(500, 100, 812, 460)));
    send(e, h, WM_KEYDOWN, VK_SPACE as usize, 0);
    let partial = Arc::new(e.preview_image(d));
    assert_eq!(partial.pixel(Point::new(300, 315)), [0, 0, 0, 255]);
    for y in 295..324 {
        for x in 451..498 {
            let p = Point::new(x, y);
            let expected = combined.pixel(p);
            let actual = partial.pixel(p);
            for channel in 0..3 {
                let dim = (expected[channel] as f32 * 0.55).round() as u8;
                assert!(
                    dim.abs_diff(actual[channel]) <= 1,
                    "mosaic exposed at {p:?}"
                );
            }
        }
    }
    let Some(worker::Picture::Edits(tiles, scene)) = e.picture() else {
        panic!("missing resized output")
    };
    let clipped = render::flatten(&tiles, &scene).unwrap();
    assert!(clipped.data == crop(&[partial], scene.rect).unwrap().data);
    drop(tiles);
    send(e, h, WM_KEYDOWN, VK_SPACE as usize, 0);
    button(e, bar, "撤销");
    assert_eq!(e.region(), Some(region));
    assert_eq!(button(e, bar, "固定"), editor::Intent::Finish(Action::Pin));
    assert_eq!(button(e, bar, "保存"), editor::Intent::Finish(Action::Save));
    assert_eq!(button(e, bar, "复制"), editor::Intent::Finish(Action::Copy));
    let Some(worker::Picture::Edits(tiles, scene)) = e.picture() else {
        panic!("no output")
    };
    assert_eq!(scene.marks.len(), 7);
    let output = Arc::new(render::flatten(&tiles, &scene).unwrap());
    drop(tiles);
    fixture_file("export.png", &output);
    assert_eq!(output.rect, region);
    send(e, h, WM_KEYDOWN, VK_SPACE as usize, 0);
    assert_eq!(unsafe { IsWindowVisible(bar) }, 0);
    let clean = crop(&[Arc::new(e.preview_image(d))], region).unwrap();
    assert!(
        output.data == clean.data,
        "unobstructed preview differs from full export"
    );
    for y in region.top + 8..region.bottom - 8 {
        for x in region.left + 8..region.right - 8 {
            let p = Point::new(x, y);
            assert_eq!(
                output.pixel(p),
                combined.pixel(p),
                "preview mismatch at {p:?}"
            );
        }
    }
    assert_eq!(output.pixel(Point::new(300, 315)), [0, 0, 0, 255]);
    drop(editor);
    assert!(
        weak.upgrade().is_none(),
        "frozen desktop still retained after closing"
    );
    assert_eq!(unsafe { IsWindow(h) }, 0);
    assert_eq!(unsafe { IsWindow(bar) }, 0);
    assert_eq!(unsafe { IsWindow(props) }, 0);
    output
}

fn exercise_pins(image: Arc<Frame>, d: Display) {
    let mut pins = pins::Pins::default();
    let owner = window::Window::new(
        window::BAR,
        null_mut(),
        Rect::new(0, 0, 10, 10),
        "Test owner",
    )
    .unwrap();
    let l = Locale::Chinese;
    pins.insert(image.clone(), None, &[d]).unwrap();
    pins.insert(image.clone(), None, &[d]).unwrap();
    assert_eq!(pins.len(), 2);
    pins.sync(owner.0);
    let h = unsafe {
        FindWindowW(
            wide("Disland.Capture").as_ptr(),
            wide("Disland · #1").as_ptr(),
        )
    };
    assert!(!h.is_null());
    let ex = unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32;
    assert_eq!(
        ex & (WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED),
        WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED
    );
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(h, &mut r);
    }
    let original = Rect::from(r);
    let msg = MSG {
        hwnd: h,
        message: WM_MOUSEWHEEL,
        wParam: 120usize << 16,
        lParam: pack(324, 174),
        ..Default::default()
    };
    pins.handle(&msg, owner.0, l).unwrap();
    unsafe {
        GetWindowRect(h, &mut r);
    }
    assert!(Rect::from(r).width() > original.width());
    assert!(Arc::ptr_eq(&pins.image(1).unwrap().0, &image));
    pins::verify_interaction(&mut pins, h, owner.0);
    let hover = MSG {
        hwnd: h,
        message: WM_MOUSEMOVE,
        ..Default::default()
    };
    let dock = |pins: &mut pins::Pins| {
        pins.handle(&hover, owner.0, l).unwrap();
        let bar = unsafe {
            FindWindowW(
                wide("Disland.Capture").as_ptr(),
                wide("贴图工具栏").as_ptr(),
            )
        };
        assert!(!bar.is_null() && pins.owns(bar));
        assert_ne!(
            unsafe { GetWindowLongW(bar, GWL_EXSTYLE) } as u32 & WS_EX_NOACTIVATE,
            0
        );
        bar
    };
    let prev = unsafe { GetForegroundWindow() };
    let tools = dock(&mut pins);
    for label in ["原始尺寸", "锁定位置"] {
        assert!(matches!(
            pins.handle(&click(tools, label), owner.0, l).unwrap(),
            pins::Event::Handled
        ));
    }
    assert_eq!(prev, unsafe { GetForegroundWindow() });
    assert_ne!(unsafe { GetWindowRect(h, &mut r) }, 0);
    let restored = Rect::from(r);
    assert_eq!(restored.width(), original.width());
    assert_eq!(restored.height(), original.height());
    let mut base = Frame::blank(d.full).unwrap();
    base.fill(d.full, [0x2e, 0x26, 0x1f, 0xff]);
    let posted = Frame {
        rect: restored,
        data: image.data.clone(),
    };
    unsafe {
        SetFocus(owner.0);
    }
    let background = crop(&[Arc::new(base), Arc::new(posted)], d.full).unwrap();
    let preview = with_controls(background, &[tools]);
    fixture_file("pin.png", &preview);
    assert!(matches!(
        pins.handle(&click(tools, "切换不透明度"), owner.0, l)
            .unwrap(),
        pins::Event::Handled
    ));
    let act = |pins: &mut pins::Pins, label: &str| {
        let tools = dock(pins);
        let event = pins.handle(&click(tools, label), owner.0, l).unwrap();
        assert_eq!(unsafe { IsWindow(tools) }, 0);
        event
    };
    assert!(matches!(act(&mut pins,"复制"),pins::Event::Copy(ref im) if Arc::ptr_eq(im,&image)));
    assert!(matches!(act(&mut pins,"保存"),pins::Event::Save(ref im) if Arc::ptr_eq(im,&image)));
    assert!(matches!(act(&mut pins, "继续标注"), pins::Event::Edit(1)));
    let tools = dock(&mut pins);
    pins.manage(Manage::Hide, owner.0, l).unwrap();
    assert_eq!(unsafe { IsWindow(tools) }, 0);
    assert_eq!(unsafe { IsWindowVisible(h) }, 0);
    pins.manage(Manage::Locate(1), owner.0, l).unwrap();
    assert_ne!(unsafe { IsWindowVisible(h) }, 0);
    pins.manage(Manage::Show, owner.0, l).unwrap();
    pins.manage(Manage::Recover, owner.0, l).unwrap();
    let secondary = picture(Rect::new(40, 40, 250, 200));
    pins.insert(secondary.clone(), Some(1), &[d]).unwrap();
    assert!(Arc::ptr_eq(&pins.image(1).unwrap().0, &secondary));
    assert!(Arc::ptr_eq(&pins.image(2).unwrap().0, &image));
    assert!(matches!(act(&mut pins, "关闭贴图"), pins::Event::Changed));
    assert_eq!(pins.len(), 1);
    assert_eq!(unsafe { IsWindow(h) }, 0);
}

// Print only our synthetic controls, and honor their actual Windows regions.
// The desktop and any unrelated windows are never read by the fixture.
fn with_controls(mut frame: Frame, controls: &[HWND]) -> Frame {
    use windows_sys::Win32::Graphics::Gdi::{
        CreateRectRgn, DeleteObject, GetWindowRgn, PtInRegion,
    };
    for &hwnd in controls {
        let mut area = RECT::default();
        assert_ne!(unsafe { GetWindowRect(hwnd, &mut area) }, 0);
        let rect = Rect::from(area);
        let mut dib = backend::Surface::new(rect).unwrap();
        assert_ne!(
            unsafe { windows_sys::Win32::Storage::Xps::PrintWindow(hwnd, dib.dc, 2) },
            0
        );
        let region = unsafe { CreateRectRgn(0, 0, 1, 1) };
        assert_ne!(unsafe { GetWindowRgn(hwnd, region) }, 0);
        for (i, pixel) in dib.pixels().unwrap().chunks_exact(4).enumerate() {
            let x = i as i32 % rect.width();
            let y = i as i32 / rect.width();
            let p = rect.start().shift(x, y);
            if frame.rect.contains(p) && unsafe { PtInRegion(region, x, y) } != 0 {
                let j = ((p.y - frame.rect.top) * frame.rect.width() + p.x - frame.rect.left)
                    as usize
                    * 4;
                frame.data[j..j + 3].copy_from_slice(&pixel[..3]);
            }
        }
        unsafe {
            DeleteObject(region);
        }
    }
    frame
}

fn fixture_file(name: &str, image: &Frame) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("capture-fixture");
    std::fs::create_dir_all(&folder).unwrap();
    output::save(image, &folder.join(name), &Ticket::default()).unwrap();
}

fn sample_window(r: Rect) -> Arc<Frame> {
    let mut image = Frame::blank(r).unwrap();
    render::paint_image(&mut image, |c| {
        c.fill(r, 0xe6ecf4, 1.);
        c.rounded(Rect::new(110, 80, 850, 480), 23, 0xffffff);
        c.fill(Rect::new(140, 100, 812, 146), 0xf5f7fc, 1.);
        c.text(
            "Build summary   /   Demo project",
            Rect::new(178, 112, 656, 146),
            16,
            0x535e76,
            false,
        )?;
        c.circle(Point::new(160, 123), 5., 0x716bdb);
        c.text(
            "Request timed out",
            Rect::new(210, 169, 460, 215),
            23,
            0x292941,
            false,
        )?;
        c.text(
            "502     Try again in 30 seconds.",
            Rect::new(193, 242, 693, 280),
            17,
            0x687288,
            false,
        )?;
        c.fill(Rect::new(190, 286, 768, 287), 0xe4e8ee, 1.);
        c.text(
            "Account      SAMPLE-0001          Example service",
            Rect::new(192, 307, 782, 346),
            16,
            0x39485e,
            false,
        )?;
        c.text(
            "View build log",
            Rect::new(193, 355, 764, 386),
            17,
            0x5247c3,
            false,
        )?;
        c.rounded(Rect::new(611, 365, 753, 409), 12, 0x5349c8);
        c.text("Retry", Rect::new(611, 365, 753, 409), 16, 0xffffff, true)?;
        Ok(())
    })
    .unwrap();
    Arc::new(image)
}

fn cross_display(left: u32, right: u32) {
    let a = Rect::new(-640, -120, 0, 360);
    let b = Rect::new(0, 0, 800, 600);
    let screens = [
        Display {
            full: a,
            work: a,
            dpi: left,
        },
        Display {
            full: b,
            work: b,
            dpi: right,
        },
    ];
    let tiles = vec![picture(a), picture(b)];
    let snapshot = backend::Snapshot {
        tiles: tiles.clone(),
        windows: Vec::new(),
    };
    let mut e =
        editor::Editor::open(snapshot, &screens, Locale::Chinese, false, None, b.center()).unwrap();
    stroke(&mut e, (130, 200), (-120, 30));
    assert_eq!(e.region(), Some(Rect::new(-120, 30, 130, 200)));
    let bar = unsafe {
        FindWindowW(
            wide("Disland.Capture").as_ptr(),
            wide("截图工具栏").as_ptr(),
        )
    };
    button(&mut e, bar, "遮挡");
    // Client coordinates on the left display cross the seam at x=640.
    stroke(&mut e, (632, 160), (648, 188));
    button(&mut e, bar, "选择");
    stroke(&mut e, (130, 200), (200, 240));
    let r = Rect::new(-120, 30, 200, 240);
    assert_eq!(e.region(), Some(r));
    let h = e.owner();
    send(&mut e, h, WM_KEYDOWN, VK_SPACE as usize, 0);
    let previews = screens.map(|display| Arc::new(e.preview_image(display)));
    let Some(worker::Picture::Edits(source, scene)) = e.picture() else {
        panic!("no scene")
    };
    let output = render::flatten(&source, &scene).unwrap();
    let mut expected = crop(&tiles, r).unwrap();
    expected.fill(Rect::new(-8, 40, 9, 69), [0, 0, 0, 255]);
    assert_eq!(output.rect, r);
    assert!(output.data == expected.data, "cross-display export");
    assert!(
        crop(&previews, r).unwrap().data == output.data,
        "cross-display preview"
    );
    println!(
        "Two panes at {left}/{right} DPI: 320 x 210 seam, reverse drag, redaction and resize passed."
    );
}
