//! Screen preview and full-resolution export use the same mark renderer.
//! Only the editor adds chrome, magnification and handles on top of the scene.
use super::*;
use std::{cell::RefCell, collections::HashMap, ptr::null};
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::*,
    },
    core::{Result as WinResult, w},
};
use windows_numerics::Vector2;

pub(super) fn imaging() -> WinResult<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

fn color(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 255) as f32 / 255.,
        g: ((rgb >> 8) & 255) as f32 / 255.,
        b: (rgb & 255) as f32 / 255.,
        a: alpha,
    }
}

fn props() -> D2D1_RENDER_TARGET_PROPERTIES {
    D2D1_RENDER_TARGET_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.,
        dpiY: 96.,
        ..Default::default()
    }
}

pub(super) struct Canvas {
    target: ID2D1RenderTarget,
    ink: ID2D1SolidColorBrush,
    dw: IDWriteFactory,
    fonts: RefCell<HashMap<(i32, bool), IDWriteTextFormat>>,
    pub bounds: Rect,
    background: Vec<(Rect, ID2D1Bitmap)>,
}

impl Canvas {
    fn new(target: ID2D1RenderTarget, bounds: Rect) -> WinResult<Self> {
        unsafe {
            let dw = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = target.CreateSolidColorBrush(&color(0, 1.), None)?;
            Ok(Self {
                target,
                ink,
                dw,
                fonts: RefCell::default(),
                bounds,
                background: Vec::new(),
            })
        }
    }

    pub fn window(hwnd: HWND, bounds: Rect) -> WinResult<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let desc = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: windows::Win32::Foundation::HWND(hwnd),
                pixelSize: D2D_SIZE_U {
                    width: bounds.width() as u32,
                    height: bounds.height() as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            };
            // Keep short-lived overlays on the same software rendering path
            // as WIC export. No per-capture GPU device or swap chain is needed.
            let target = factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    ..props()
                },
                &desc,
            )?;
            Self::new(target.into(), bounds)
        }
    }

    pub fn cache(&mut self, tiles: &Tiles, view: View) -> WinResult<()> {
        self.background.clear();
        for tile in tiles {
            let dest = view.rect(tile.rect);
            if dest.intersect(self.bounds).is_none() {
                continue;
            }
            let size = D2D_SIZE_U {
                width: tile.rect.width() as u32,
                height: tile.rect.height() as u32,
            };
            let desc = D2D1_BITMAP_PROPERTIES {
                pixelFormat: props().pixelFormat,
                dpiX: 96.,
                dpiY: 96.,
            };
            let bitmap = unsafe {
                self.target.CreateBitmap(
                    size,
                    Some(tile.data.as_ptr().cast()),
                    size.width * 4,
                    &desc,
                )?
            };
            self.background.push((dest, bitmap));
        }
        Ok(())
    }

    pub fn start(&self) {
        unsafe {
            self.target.BeginDraw();
        }
        self.background();
    }

    pub fn background(&self) {
        unsafe {
            self.target.Clear(Some(&color(0x141720, 1.)));
            for (r, bitmap) in &self.background {
                self.target.DrawBitmap(
                    bitmap,
                    Some(&self.rect(*r)),
                    1.,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
        }
    }

    pub fn end(&self) -> WinResult<()> {
        unsafe { self.target.EndDraw(None, None) }
    }

    fn rect(&self, r: Rect) -> D2D_RECT_F {
        D2D_RECT_F {
            left: (r.left - self.bounds.left) as f32,
            top: (r.top - self.bounds.top) as f32,
            right: (r.right - self.bounds.left) as f32,
            bottom: (r.bottom - self.bounds.top) as f32,
        }
    }

    fn point(&self, p: Point) -> Vector2 {
        Vector2 {
            X: (p.x - self.bounds.left) as f32,
            Y: (p.y - self.bounds.top) as f32,
        }
    }

    fn brush(&self, rgb: u32, alpha: f32) -> &ID2D1SolidColorBrush {
        unsafe {
            self.ink.SetColor(&color(rgb, alpha));
        }
        &self.ink
    }

    pub fn fill(&self, r: Rect, rgb: u32, alpha: f32) {
        if r.valid() {
            unsafe {
                self.target
                    .FillRectangle(&self.rect(r), self.brush(rgb, alpha));
            }
        }
    }

    pub fn rounded(&self, r: Rect, radius: i32, rgb: u32) {
        let shape = D2D1_ROUNDED_RECT {
            rect: self.rect(r),
            radiusX: radius as f32,
            radiusY: radius as f32,
        };
        unsafe {
            self.target
                .FillRoundedRectangle(&shape, self.brush(rgb, 1.));
        }
    }

    pub fn outline(&self, r: Rect, width: f32, rgb: u32) {
        unsafe {
            self.target
                .DrawRectangle(&self.rect(r), self.brush(rgb, 1.), width, None);
        }
    }

    pub fn circle(&self, p: Point, radius: f32, rgb: u32) {
        let shape = D2D1_ELLIPSE {
            point: self.point(p),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target.FillEllipse(&shape, self.brush(rgb, 1.));
        }
    }

    pub fn line(&self, a: Point, b: Point, width: f32, rgb: u32) {
        unsafe {
            self.target.DrawLine(
                self.point(a),
                self.point(b),
                self.brush(rgb, 1.),
                width,
                None,
            );
        }
    }

    pub fn text(&self, text: &str, r: Rect, size: i32, rgb: u32, center: bool) -> WinResult<()> {
        let key = (size.max(1), center);
        let mut fonts = self.fonts.borrow_mut();
        unsafe {
            if let std::collections::hash_map::Entry::Vacant(entry) = fonts.entry(key) {
                let font = self.dw.CreateTextFormat(
                    w!("Microsoft YaHei UI"),
                    None,
                    if center {
                        DWRITE_FONT_WEIGHT_SEMI_BOLD
                    } else {
                        DWRITE_FONT_WEIGHT_NORMAL
                    },
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    key.0 as f32,
                    w!("zh-CN"),
                )?;
                font.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                if center {
                    font.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    font.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                }
                entry.insert(font);
            }
            self.target.DrawText(
                &text.encode_utf16().collect::<Vec<_>>(),
                &fonts[&key],
                &self.rect(r),
                self.brush(rgb, 1.),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        Ok(())
    }

    fn arrow(&self, a: Point, b: Point, w: f32, rgb: u32) {
        self.line(a, b, w, rgb);
        let (dx, dy) = ((a.x - b.x) as f32, (a.y - b.y) as f32);
        let size = (4. * w + 4.).min(dx.hypot(dy) * 0.6);
        for turn in [-0.52, 0.52] {
            let theta = dy.atan2(dx) + turn;
            let tip = b.shift(
                (theta.cos() * size).round() as i32,
                (theta.sin() * size).round() as i32,
            );
            self.line(tip, b, w, rgb);
        }
    }

    fn mosaic(&self, m: &Mark, rect: Rect, masks: &[Rect], tiles: &Tiles, view: View) {
        let Some(r) = m.bounds().intersect(rect) else {
            return;
        };
        let step = m.style.mosaic_block();
        for y in (r.top..r.bottom).step_by(step as usize) {
            for x in (r.left..r.right).step_by(step as usize) {
                let block = Rect::new(x, y, (x + step).min(r.right), (y + step).min(r.bottom));
                let screen = view.rect(block);
                if screen.intersect(self.bounds).is_none() {
                    continue;
                }
                let p = block.center();
                // Never sample a hidden pixel and propagate it beyond a mask.
                let rgb = if masks.iter().any(|mask| mask.contains(p)) {
                    0
                } else {
                    sample(tiles, p)
                };
                self.fill(screen, rgb, 1.);
            }
        }
    }

    pub fn scene(&self, scene: &Scene, tiles: &Tiles, view: View) -> WinResult<()> {
        let clip = view.rect(scene.rect);
        if clip.intersect(self.bounds).is_none() {
            return Ok(());
        }
        unsafe {
            self.target
                .PushAxisAlignedClip(&self.rect(clip), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        let result = self.paint(scene, tiles, view);
        unsafe {
            self.target.PopAxisAlignedClip();
        }
        result
    }

    fn paint(&self, scene: &Scene, tiles: &Tiles, v: View) -> WinResult<()> {
        let masks: Vec<_> = scene
            .marks
            .iter()
            .filter(|m| m.shape == Shape::Redact)
            .map(Mark::bounds)
            .collect();
        for m in &scene.marks {
            let rgb = m.style.color;
            let width = (m.style.width as f32 * v.scale).max(1.);
            let a = v.project(m.start);
            match &m.shape {
                Shape::Rectangle => self.outline(v.rect(m.bounds()), width, rgb),
                Shape::Arrow => self.arrow(a, v.project(m.end), width, rgb),
                Shape::Pen(points) => {
                    let mut prev = a;
                    self.circle(a, width / 2., rgb);
                    for p in points.iter() {
                        let next = v.project(m.start.shift(p.x, p.y));
                        self.line(prev, next, width, rgb);
                        self.circle(next, width / 2., rgb);
                        prev = next;
                    }
                }
                Shape::Number(n) => {
                    let r = m.style.radius() as f32 * v.scale;
                    self.circle(a, r, rgb);
                    let contrast = if rgb == 0xffffff || rgb == 0xffd34e {
                        0x171921
                    } else {
                        0xffffff
                    };
                    let size = if *n > 99 { r * 0.76 } else { r * 1.08 };
                    self.text(
                        &n.to_string(),
                        v.rect(m.bounds()),
                        size.round() as i32,
                        contrast,
                        true,
                    )?;
                }
                Shape::Text(s) => {
                    let font = (m.style.font() as f32 * v.scale).round() as i32;
                    // The only constraint is the actual image, independent of display seams.
                    let r = Rect::between(a, v.project(scene.rect.end()));
                    if a.x < r.right && a.y < r.bottom {
                        self.text(s, r, font, rgb, false)?;
                    }
                }
                Shape::Mosaic => self.mosaic(m, scene.rect, &masks, tiles, v),
                Shape::Redact => {}
            }
        }
        for mask in masks {
            self.fill(v.rect(mask), 0, 1.);
        }
        Ok(())
    }
}

pub(super) fn sample(tiles: &Tiles, p: Point) -> u32 {
    let Some(tile) = tiles.iter().find(|f| f.rect.contains(p)) else {
        return 0;
    };
    let [b, g, r, _] = tile.pixel(p);
    u32::from_be_bytes([0, r, g, b])
}

pub(super) fn paint_image(
    image: &mut Frame,
    paint: impl FnOnce(&mut Canvas) -> WinResult<()>,
) -> WinResult<()> {
    let (w, h) = (image.rect.width() as u32, image.rect.height() as u32);
    unsafe {
        let bitmap = imaging()?.CreateBitmapFromMemory(
            w,
            h,
            &GUID_WICPixelFormat32bppPBGRA,
            w * 4,
            &image.data,
        )?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = factory.CreateWicBitmapRenderTarget(
            &bitmap,
            &D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                ..props()
            },
        )?;
        let mut canvas = Canvas::new(target, image.rect)?;
        canvas.target.BeginDraw();
        let painted = paint(&mut canvas);
        canvas.end()?;
        painted?;
        drop(canvas);
        bitmap.CopyPixels(null(), w * 4, &mut image.data)?;
    }
    Ok(())
}

pub(super) fn flatten(tiles: &Tiles, scene: &Scene) -> Result<Frame, Failure> {
    let mut image = crop(tiles, scene.rect).ok_or(Failure::Size)?;
    if !scene.marks.is_empty() {
        paint_image(&mut image, |canvas| {
            canvas.scene(scene, tiles, View::desktop())
        })
        .map_err(|_| Failure::Draw)?;
        // Last operation on actual exported bytes. No antialiasing, translucency,
        // metadata, earlier layers or edit history may undo a solid redaction.
        for m in &scene.marks {
            if m.shape == Shape::Redact {
                image.fill(m.bounds(), [0, 0, 0, 255]);
            }
        }
    }
    Ok(image)
}
