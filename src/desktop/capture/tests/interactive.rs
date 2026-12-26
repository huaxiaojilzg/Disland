//! Opt-in interactive test. Never send global input. The child shows a known
//! pattern and the parent drives its own controller and native controls. Only
//! a crop verified against the pattern is eligible for export.
use super::*;
use std::{
    io::Read,
    process::{Child, Command, Stdio},
    thread,
};
use windows_sys::Win32::{Graphics::Gdi::*, UI::HiDpi::*};

const CHART: &str = "DISLAND_LIVE_CHART";
const TEST: &str = "desktop::capture::tests::interactive::live_desktop_capture";

struct Chart(Child);

impl Drop for Chart {
    fn drop(&mut self) {
        self.0.stdin.take();
        let _ = self.0.wait();
    }
}

fn show_sample(r: Rect, pattern: &Frame) {
    let chart = window::Window::new(window::OVERLAY, null_mut(), r, "Disland test chart").unwrap();
    let src = backend::Surface::scaled(pattern, r).unwrap();
    // A second window paints exactly the same chart through a T-shaped
    // region. A rectangular Z-order hit test would swallow the click in
    // the gap between the bar and the stem, despite matching pixels.
    let outer = Rect::at(r.start().shift(124, 0), 720, 530);
    let floater =
        window::Window::new(window::OVERLAY, null_mut(), outer, "Disland test shape").unwrap();
    unsafe {
        let bar = CreateRectRgn(0, 0, 600, 40);
        let stem = CreateRectRgn(546, 40, 550, 320);
        assert_eq!(CombineRgn(bar, bar, stem, RGN_OR), COMPLEXREGION);
        DeleteObject(stem);
        assert_ne!(SetWindowRgn(floater.0, bar, 0), 0);
    }
    chart.show(true);
    floater.show(true);
    floater.position(outer);
    let done = thread::spawn(|| std::io::stdin().read(&mut [0u8]));
    let start = Instant::now();
    while !done.is_finished() && start.elapsed() < Duration::from_secs(30) {
        let mut msg = MSG::default();
        unsafe {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == window::CLOSE {
                    return;
                }
                DispatchMessageW(&msg);
            }
            for (hwnd, bounds) in [(chart.0, r), (floater.0, outer)] {
                let dc = GetDC(hwnd);
                assert!(!dc.is_null());
                let ok = BitBlt(
                    dc,
                    0,
                    0,
                    bounds.width(),
                    bounds.height(),
                    src.dc,
                    bounds.left - r.left,
                    0,
                    SRCCOPY,
                );
                ReleaseDC(hwnd, dc);
                assert_ne!(ok, 0);
            }
            GdiFlush();
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn capture_rect(rect: Rect) -> Frame {
    let d = Display {
        full: rect,
        work: rect,
        dpi: 96,
    };
    let shot = backend::snapshot(&[d]).expect("active Windows desktop required");
    Arc::into_inner(shot.tiles.into_iter().next().unwrap()).unwrap()
}

fn edit(c: &mut Controller) -> &mut editor::Editor {
    c.session.as_mut().unwrap().editor().unwrap()
}

fn source_matches(tiles: &Tiles, rect: Rect, sample: &Frame) -> bool {
    let actual = crop(tiles, rect).unwrap();
    if actual.data == sample.data {
        return true;
    }
    // Log only relative bounds and counts, never pixels from an obstruction.
    let mut bounds = Rect::new(rect.width(), rect.height(), 0, 0);
    let mut count = 0;
    for (i, (a, b)) in actual
        .data
        .chunks_exact(4)
        .zip(sample.data.chunks_exact(4))
        .enumerate()
    {
        if a != b {
            let (x, y) = (i as i32 % rect.width(), i as i32 / rect.width());
            bounds = Rect::new(
                bounds.left.min(x),
                bounds.top.min(y),
                bounds.right.max(x + 1),
                bounds.bottom.max(y + 1),
            );
            count += 1;
        }
    }
    eprintln!("Sample mismatches {count} in {bounds:?}");
    false
}

fn toolbar(e: &editor::Editor) -> HWND {
    let mut bar = null_mut();
    loop {
        bar = unsafe {
            FindWindowExW(
                null_mut(),
                bar,
                wide("Disland.Capture").as_ptr(),
                wide("截图工具栏").as_ptr(),
            )
        };
        assert!(!bar.is_null());
        if e.owns(bar) {
            return bar;
        }
    }
}

fn visible_snapshot(rect: Rect, expected: &Frame) {
    for _ in 0..12 {
        if capture_rect(rect).data == expected.data {
            return;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("visible pixels differ from reference at {rect:?}");
}

#[test]
#[ignore = "DISLAND_LIVE_CAPTURE=1 required. Reads the interactive desktop."]
fn live_desktop_capture() {
    if std::env::var("DISLAND_LIVE_CAPTURE").as_deref() != Ok("1") {
        println!("Set DISLAND_LIVE_CAPTURE=1 on a clean, interactive desktop to run.");
        return;
    }
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
    }
    assert!(window::input_desktop());
    let screens = displays();
    let d = nearest(&screens, Point::new(0, 0));
    assert!(d.work.width() >= 960 && d.work.height() >= 640);
    let r = Rect::at(d.work.center().shift(-480, -320), 960, 640);
    let sample = sample_window(Rect::new(0, 0, 960, 640));
    if std::env::var_os(CHART).is_some() {
        show_sample(r, &sample);
    } else {
        println!("Detected displays {screens:?}");
        run(d, r, &sample);
    }
    unsafe {
        CoUninitialize();
    }
}

fn run(d: Display, r: Rect, sample: &Frame) {
    let clipboard_sequence = unsafe { GetClipboardSequenceNumber() };
    let _chart = Chart(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--ignored", "--nocapture"])
            .env(CHART, "1")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while capture_rect(r).data != sample.data {
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "test chart missing or occluded"
        );
        thread::sleep(Duration::from_millis(30));
    }
    let owner = window::Window::new(window::BAR, null_mut(), r.expand(-150), "Test owner").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut c = Controller::new(owner.0, move |m| {
        let _ = tx.send(m);
    });
    c.locale(Locale::Chinese);
    c.warned = true;
    let next = || rx.recv_timeout(Duration::from_secs(8)).unwrap();
    let p = r.center();
    let a = r.left - d.full.left;
    let b = r.top - d.full.top;
    for full in [true, false] {
        owner.show(true);
        let t = Instant::now();
        c.start(full, false, p, null_mut());
        assert!(c.waiting() && unsafe { IsWindowVisible(owner.0) } == 0);
        // Exercise the registered trigger. Calling tick synchronously here
        // skipped the client's message loop between hiding and capture.
        while c.waiting() {
            assert!(
                t.elapsed() < Duration::from_secs(2),
                "capture timer missing"
            );
            let mut msg = MSG::default();
            if unsafe { PeekMessageW(&mut msg, owner.0, WM_TIMER, WM_TIMER, PM_REMOVE) } != 0 {
                assert!(c.handle(&msg, false));
            } else {
                thread::sleep(Duration::from_millis(2));
            }
        }
        let trigger = t.elapsed();
        let frozen = next();
        let received = t.elapsed();
        let Outcome::Frozen(Ok(ref snapshot)) = frozen.outcome else {
            panic!("screen read failed")
        };
        assert!(
            source_matches(&snapshot.tiles, r, sample),
            "test area is occluded"
        );
        let chart = snapshot
            .windows
            .iter()
            .position(|w| w.rect == r)
            .expect("chart bounds");
        let shape = snapshot.windows[..chart]
            .iter()
            .find(|w| w.rect == Rect::at(r.start().shift(124, 0), 600, 320))
            .expect("floating region above chart");
        assert!(shape.contains(r.start().shift(672, 200)));
        assert!(!shape.contains(r.start().shift(230, 200)));
        let checked = t.elapsed();
        assert!(!c.complete(frozen));
        let opened = t.elapsed();
        let e = edit(&mut c);
        let h = e.owner();
        paint(e);
        println!(
            "Full={full} timer {trigger:?}, snapshot {:?}, editor {:?}, paint queue {:?}, foreground={}",
            received - trigger,
            opened - checked,
            t.elapsed() - opened,
            e.owns(unsafe { GetForegroundWindow() })
        );
        // A capture triggered while another app has the last input can be
        // denied foreground activation. It must still accept the first drag.
        c.tick();
        thread::sleep(Duration::from_millis(265));
        c.tick();
        assert!(c.active(), "capture cancelled before the first click");
        let e = edit(&mut c);
        if full {
            assert_eq!(e.region(), Some(d.full));
            assert_eq!(
                send(e, h, WM_KEYDOWN, VK_ESCAPE as usize, 0),
                editor::Intent::Finish(Action::Cancel)
            );
            c.finish(Action::Cancel).unwrap();
            visible_snapshot(r, sample);
        } else {
            stroke(e, (a + 230, b + 200), (a + 230, b + 200));
            assert_eq!(e.region(), Some(r));
            // First press outside the chart selects an independent region.
            stroke(e, (a - 8, b - 8), (a + 120, b + 60));
            stroke(e, (a + 760, b + 430), (a + 140, b + 100));
        }
    }
    let area = |x, y, u, v| Rect::new(x, y, u, v).shifted(r.left, r.top);
    let initial = area(140, 100, 760, 430);
    let selected = area(140, 100, 812, 460);
    let e = edit(&mut c);
    assert_eq!(e.region(), Some(initial));
    let bar = toolbar(e);
    let h = e.owner();
    paint(e);
    // Read back a patch that spans two colors on the test chart. Compare
    // the visible desktop, not just the off-screen reference, at each step.
    let outside = area(40, 220, 130, 370);
    let dimmed = crop(&[Arc::new(e.preview_image(d))], outside).unwrap();
    assert_shade(&dimmed, r.start().shift(74, 325));
    visible_snapshot(outside, &dimmed);
    button(e, bar, "矩形");
    stroke(e, (a + 192, b + 166), (a + 460, b + 221));
    paint(e);
    visible_snapshot(outside, &dimmed);
    // Drag the outside corner without leaving the rectangle tool.
    send(e, h, WM_LBUTTONDOWN, 1, pack(a + 763, b + 433));
    send(e, h, WM_MOUSEMOVE, 1, pack(a + 815, b + 463));
    // SetCapture queues a mouse move at the user's real cursor. Repaint
    // directly while the synthetic drag is active, without consuming it.
    send(e, h, window::REPAINT, 0, 0);
    assert_eq!(e.region(), Some(selected));
    visible_snapshot(outside, &dimmed);
    let chart = [Arc::new(Frame {
        rect: r,
        data: sample.data.clone(),
    })];
    let added = area(775, 155, 799, 235);
    let bright = crop(&chart, added).unwrap();
    visible_snapshot(added, &bright);
    send(e, h, WM_LBUTTONUP, 0, pack(a + 815, b + 463));
    button(e, bar, "撤销");
    assert_eq!(e.region(), Some(initial));
    button(e, bar, "重做");
    assert_eq!(e.region(), Some(selected));
    paint(e);
    visible_snapshot(added, &bright);
    println!("45% shade stayed stable during the first annotation, live resize and undo/redo.");
    for (label, x, y, u, v) in [
        ("箭头", 590, 242, 470, 198),
        ("画笔", 190, 396, 332, 382),
        ("编号", 165, 192, 165, 192),
        ("马赛克", 450, 294, 581, 324),
        ("遮挡", 281, 307, 399, 340),
        ("文字", 510, 145, 510, 145),
    ] {
        button(e, bar, label);
        stroke(e, (a + x, b + y), (a + u, b + v));
    }
    let input = unsafe { FindWindowExW(h, null_mut(), wide("EDIT").as_ptr(), null()) };
    assert!(!input.is_null());
    assert_eq!(unsafe { GetFocus() }, input);
    unsafe {
        SetWindowTextW(input, wide("修复建议\r\nCheck timeout").as_ptr());
    }
    send(e, input, WM_KEYDOWN, VK_RETURN as usize, 0);
    button(e, bar, "撤销");
    button(e, bar, "重做");
    button(e, bar, "选择");
    stroke(e, (a + 705, b + 245), (a + 715, b + 245));
    assert_eq!(e.region(), Some(selected.shifted(10, 0)));
    button(e, bar, "撤销");
    stroke(e, (a + 140, b + 280), (a + 410, b + 280));
    assert_eq!(e.region(), Some(area(410, 100, 812, 460)));
    paint(e);
    let protected = area(290, 310, 390, 336);
    visible_snapshot(protected, &Frame::blank(protected).unwrap());
    visible_snapshot(outside, &dimmed);
    button(e, bar, "撤销");
    assert_eq!(e.region(), Some(selected));
    println!("Moving and shrinking the selection kept the original redaction covered.");
    send(e, h, WM_KEYDOWN, VK_SPACE as usize, 0);
    paint(e);
    let Some(worker::Picture::Edits(tiles, scene)) = e.picture() else {
        panic!("no picture")
    };
    assert_eq!(scene.rect, selected);
    assert_eq!(scene.marks.len(), 7);
    let expected = crop(&chart, selected).unwrap();
    assert!(source_matches(&tiles, r, sample));
    assert!(source_matches(&tiles, selected, &expected));
    let image = render::flatten(&tiles, &scene).unwrap();
    assert_eq!(image.pixel(r.start().shift(300, 315)), [0, 0, 0, 255]);
    visible_snapshot(selected, &image);
    println!(
        "Window snap through a shaped overlay, reverse selection, seven marks, undo/redo and desktop preview match."
    );
    send(e, h, WM_KEYDOWN, VK_SPACE as usize, 0);
    paint(e);
    assert_eq!(button(e, bar, "固定"), editor::Intent::Finish(Action::Pin));
    c.finish(Action::Pin).unwrap();
    assert!(c.complete(next()));
    let (pin, center) = c.pins.image(1).unwrap();
    assert!(pin.data == image.data);
    assert_eq!(center, selected.center());
    assert!(!c.pins.all_hidden());
    visible_snapshot(selected, &pin);
    c.manage(Manage::Hide);
    visible_snapshot(selected, &expected);
    // A different topmost window can be raised while all pins are hidden.
    // When capture ends, the pin must be visible without stealing focus.
    let cover = window::Window::new(window::BAR, null_mut(), selected, "Test cover").unwrap();
    cover.show(true);
    cover.position(selected);
    let before = unsafe { GetForegroundWindow() };
    c.manage(Manage::Show);
    visible_snapshot(selected, &pin);
    assert_eq!(before, unsafe { GetForegroundWindow() });
    drop(cover);
    c.pin_action(pins::Event::Edit(1), false).unwrap();
    assert!(c.pins.all_hidden());
    c.finish(Action::Cancel).unwrap();
    assert!(Arc::ptr_eq(&pin, &c.pins.image(1).unwrap().0));
    visible_snapshot(selected, &pin);
    println!("Native pin pixels, hide, show, and re-edit cancellation match.");

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("capture-fixture");
    std::fs::create_dir_all(&dir).unwrap();
    let dest = dir.join("desktop-标注.png");
    let ticket = Ticket::default();
    c.worker
        .submit(
            &ticket,
            Job::Export(
                worker::Picture::Edits(tiles, scene),
                Target::Save(dest.clone()),
            ),
        )
        .unwrap();
    assert!(matches!(next().outcome, Outcome::Exported(Ok(None))));
    assert!(
        std::fs::read(&dest)
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
    println!("Saved verified 672 x 360 PNG with Unicode path.");
    if std::env::var("DISLAND_LIVE_COPY").as_deref() == Ok("replace") {
        assert_eq!(
            unsafe { GetClipboardSequenceNumber() },
            clipboard_sequence,
            "clipboard changed during the test"
        );
        c.pin_action(pins::Event::Copy(pin), false).unwrap();
        let complete = next();
        assert!(matches!(complete.outcome, Outcome::Exported(Ok(None))));
        c.complete(complete);
        println!("Copied pin to the real Windows clipboard.");
    }
}
