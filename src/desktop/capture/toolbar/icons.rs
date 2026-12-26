//! Original line icons on a 24-unit grid. Generate each state at 4x once,
//! then resample into the actual native button. No icon font or SVG runtime.
use super::*;
use render::Canvas;
use std::{cell::RefCell, collections::HashMap};

const U: i32 = 4;
const EXTENT: i32 = 36 * U;
const HOT: u32 = 16;
const FOCUS: u32 = 32;
const DOWN: u32 = 64;
const MINT: u32 = 0x7ef2c4;

struct Glyph<'a> {
    canvas: &'a Canvas,
    fg: u32,
    bg: u32,
    offset: i32,
}

impl Glyph<'_> {
    fn p(&self, x: i32, y: i32) -> Point {
        Point::new(U * (x + 6), U * (y + 6) + self.offset)
    }
    fn r(&self, x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect::at(self.p(x, y), w * U, h * U)
    }
    fn dot(&self, x: i32, y: i32, r: f32, rgb: u32) {
        self.canvas.circle(self.p(x, y), r * U as f32, rgb);
    }
    fn path(&self, coords: &[(i32, i32)]) {
        let width = 1.85 * U as f32;
        let mut pts = coords.iter().map(|&(x, y)| self.p(x, y));
        if let Some(mut prev) = pts.next() {
            self.canvas.circle(prev, width / 2., self.fg);
            for next in pts {
                self.canvas.line(prev, next, width, self.fg);
                self.canvas.circle(next, width / 2., self.fg);
                prev = next;
            }
        }
    }
    fn frame(&self, r: Rect, rounding: i32) {
        self.canvas.rounded(r, U * rounding, self.fg);
        self.canvas
            .rounded(r.expand(-2 * U), U * (rounding - 2).max(0), self.bg);
    }
    fn draw(&self, a: Action, style: u32) {
        let (c, fg, bg) = (self.canvas, self.fg, self.bg);
        match a {
            Action::Tool(Tool::Select) => {
                self.path(&[
                    (4, 3),
                    (21, 11),
                    (14, 13),
                    (18, 20),
                    (15, 22),
                    (11, 15),
                    (6, 20),
                    (4, 3),
                ]);
            }
            Action::Tool(Tool::Box) => self.frame(self.r(2, 4, 20, 16), 3),
            Action::Tool(Tool::Arrow) => {
                self.path(&[(4, 20), (20, 4), (9, 4)]);
                self.path(&[(20, 4), (20, 15)]);
            }
            Action::Tool(Tool::Pen) | Action::EditPin => {
                self.path(&[
                    (3, 21),
                    (4, 16),
                    (16, 4),
                    (18, 3),
                    (21, 6),
                    (20, 8),
                    (8, 20),
                    (3, 21),
                ]);
                self.path(&[(14, 6), (18, 10)]);
                if a == Action::EditPin {
                    self.path(&[(13, 21), (21, 21)]);
                }
            }
            Action::Tool(Tool::Text) => {
                self.path(&[(4, 8), (4, 5), (20, 5), (20, 8)]);
                self.path(&[(12, 6), (12, 20)]);
                self.path(&[(8, 20), (16, 20)]);
            }
            Action::Tool(Tool::Number) => {
                self.dot(12, 12, 10., fg);
                self.dot(12, 12, 8.2, bg);
                self.path(&[(10, 10), (13, 8), (13, 16)]);
                self.path(&[(10, 16), (16, 16)]);
            }
            Action::Tool(Tool::Mosaic) => {
                for y in 0..3 {
                    for x in 0..3 {
                        let cell = self.r(2 + x * 7, 2 + y * 7, 6, 6);
                        c.fill(cell, fg, if (x + y) % 2 == 0 { 1. } else { 0.38 });
                    }
                }
            }
            Action::Tool(Tool::Redact) => {
                self.path(&[
                    (12, 2),
                    (20, 5),
                    (20, 12),
                    (19, 15),
                    (17, 18),
                    (12, 22),
                    (7, 18),
                    (5, 15),
                    (4, 12),
                    (4, 5),
                    (12, 2),
                ]);
                c.rounded(self.r(7, 10, 10, 4), U, fg);
            }
            Action::Color(rgb) => {
                if style & ACTIVE != 0 {
                    self.dot(12, 12, 12., 0xf6fafc);
                    self.dot(12, 12, 10., BASE);
                } else if rgb == 0x101218 {
                    self.dot(12, 12, 9.6, 0x596172);
                }
                self.dot(12, 12, 8.5, rgb);
            }
            Action::Width(width) if style & (FONT_SIZE | BADGE_SIZE | BLOCK_SIZE) != 0 => {
                // Six increasing sizes. Match the mark (type, disc or pixels)
                // instead of offering the same line samples for every tool.
                let i = WIDTHS.iter().position(|&n| n == width).unwrap_or(0) as i32;
                let r = 4 + i;
                if style & FONT_SIZE != 0 {
                    self.path(&[(12 - r, 12 + r), (12, 12 - r), (12 + r, 12 + r)]);
                    self.path(&[
                        (12 - (r * 2 / 3), 12 + r / 4),
                        (12 + (r * 2 / 3), 12 + r / 4),
                    ]);
                } else if style & BADGE_SIZE != 0 {
                    self.dot(12, 12, r as f32, fg);
                } else {
                    for y in 0..2 {
                        for x in 0..2 {
                            c.fill(
                                self.r(12 - r + x * (r + 1), 12 - r + y * (r + 1), r, r),
                                fg,
                                if x == y { 1. } else { 0.45 },
                            );
                        }
                    }
                }
            }
            Action::Width(width) => {
                let h = (width * U).max(5);
                c.rounded(
                    Rect::at(self.p(2, 12).shift(0, -h / 2), 20 * U, h),
                    h / 2,
                    fg,
                );
            }
            Action::Undo | Action::Redo => {
                let mirror = |x| if a == Action::Undo { x } else { 24 - x };
                self.path(&[(mirror(9), 4), (mirror(3), 10), (mirror(9), 16)]);
                self.path(&[
                    (mirror(3), 10),
                    (mirror(13), 10),
                    (mirror(16), 11),
                    (mirror(19), 13),
                    (mirror(20), 16),
                    (mirror(20), 19),
                ]);
            }
            Action::Remove => {
                self.path(&[(3, 6), (21, 6)]);
                self.path(&[(9, 6), (9, 3), (15, 3), (15, 6)]);
                self.path(&[(5, 6), (6, 20), (7, 21), (17, 21), (18, 20), (19, 6)]);
                self.path(&[(10, 10), (10, 17)]);
                self.path(&[(14, 10), (14, 17)]);
            }
            Action::Retake => {
                self.path(&[(4, 4), (4, 10), (10, 10)]);
                self.path(&[
                    (4, 10),
                    (6, 6),
                    (9, 4),
                    (13, 3),
                    (17, 4),
                    (20, 7),
                    (21, 11),
                    (21, 14),
                    (19, 18),
                    (16, 20),
                    (12, 21),
                    (8, 20),
                    (5, 17),
                ]);
            }
            Action::Cancel | Action::ClosePin => {
                self.path(&[(5, 5), (19, 19)]);
                self.path(&[(19, 5), (5, 19)]);
            }
            Action::Save => {
                self.path(&[(12, 3), (12, 15)]);
                self.path(&[(7, 10), (12, 15), (17, 10)]);
                self.path(&[(3, 15), (3, 19), (4, 20), (20, 20), (21, 19), (21, 15)]);
            }
            Action::Pin if style & APPLY != 0 => self.path(&[(4, 12), (10, 18), (20, 6)]),
            Action::Pin => {
                self.path(&[(13, 3), (21, 11)]);
                self.path(&[
                    (14, 4),
                    (8, 9),
                    (5, 9),
                    (4, 10),
                    (14, 20),
                    (15, 19),
                    (15, 16),
                    (20, 10),
                ]);
                self.path(&[(9, 15), (3, 21)]);
            }
            Action::Copy => {
                self.frame(self.r(2, 2, 15, 15), 3);
                c.rounded(self.r(7, 7, 16, 16), 4 * U, bg);
                self.frame(self.r(8, 8, 14, 14), 3);
            }
            Action::Actual => {
                self.path(&[(9, 3), (3, 3), (3, 9)]);
                self.path(&[(15, 3), (21, 3), (21, 9)]);
                self.path(&[(3, 15), (3, 21), (9, 21)]);
                self.path(&[(21, 15), (21, 21), (15, 21)]);
                self.dot(12, 12, 2.3, fg);
            }
            Action::Lock => {
                self.frame(self.r(4, 10, 16, 12), 3);
                if style & ACTIVE == 0 {
                    self.path(&[(7, 10), (7, 7), (8, 4), (10, 3), (13, 3), (15, 4), (16, 6)]);
                } else {
                    self.path(&[
                        (7, 10),
                        (7, 7),
                        (8, 4),
                        (11, 3),
                        (13, 3),
                        (16, 4),
                        (17, 7),
                        (17, 10),
                    ]);
                }
                self.path(&[(12, 15), (12, 17)]);
            }
            Action::Opacity => {
                self.dot(12, 12, 10., fg);
                self.dot(12, 12, 8., bg);
                for dy in -8 * U..8 * U {
                    let w = (((8 * U).pow(2) - dy * dy) as f32).sqrt().round() as i32;
                    c.fill(Rect::at(self.p(12, 12).shift(0, dy), w, 1), fg, 1.);
                }
            }
        }
    }
}

type Tiles = HashMap<(Action, u32), Frame>;
thread_local! {
    static CACHE: RefCell<Tiles> = RefCell::new(HashMap::new());
}

fn raster(action: Action, flags: u32) -> Option<Frame> {
    let r = Rect::new(0, 0, EXTENT, EXTENT);
    let mut frame = Frame::blank(r)?;
    let hot = flags & (HOT | DOWN) != 0;
    let (fg, bg) = if flags & DISABLED != 0 {
        (0x646a77, BASE)
    } else if flags & PRIMARY != 0 {
        (0x0d352d, if hot { 0xa6ffdc } else { MINT })
    } else if flags & ACTIVE != 0 {
        (MINT, if hot { 0x2c554e } else { 0x23443f })
    } else if hot && matches!(action, Action::Cancel | Action::ClosePin | Action::Remove) {
        (0xff9b9f, 0x542f3b)
    } else if hot {
        (0xffffff, 0x363c49)
    } else {
        (0xe5e9f1, BASE)
    };
    render::paint_image(&mut frame, |c| {
        c.fill(r, BASE, 1.);
        if flags & FOCUS != 0 {
            c.rounded(r, 9 * U, 0xc3e3ff);
            c.rounded(r.expand(-2 * U), 7 * U, bg);
        } else if bg != BASE {
            c.rounded(r, 9 * U, bg);
        }
        Glyph {
            canvas: c,
            fg,
            bg,
            offset: if flags & DOWN != 0 { U } else { 0 },
        }
        .draw(action, flags);
        Ok(())
    })
    .ok()?;
    Some(frame)
}

pub(super) fn paint(item: &DRAWITEMSTRUCT, a: Action, mut flags: u32, hot: bool) -> bool {
    if flags & DISABLED == 0 {
        if hot {
            flags |= HOT;
        }
        if item.itemState & ODS_SELECTED != 0 {
            flags |= DOWN;
        }
        if item.itemState & ODS_FOCUS != 0 {
            flags |= FOCUS;
        }
    }
    CACHE.with(|cache| {
        let Ok(mut tiles) = cache.try_borrow_mut() else {
            return false;
        };
        let key = (a, flags);
        if !tiles.contains_key(&key) {
            let Some(frame) = raster(a, flags) else {
                return false;
            };
            if tiles.len() >= 96 {
                tiles.clear();
            }
            tiles.insert(key, frame);
        }
        let frame = &tiles[&key];
        let r = item.rcItem;
        let dc = item.hDC;
        unsafe {
            let state = SaveDC(dc);
            if state == 0 {
                return false;
            }
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, null_mut());
            let n = StretchDIBits(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                0,
                0,
                EXTENT,
                EXTENT,
                frame.data.as_ptr().cast(),
                &backend::header(frame.rect),
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            RestoreDC(dc, state);
            n != 0 && n != -1
        }
    })
}
