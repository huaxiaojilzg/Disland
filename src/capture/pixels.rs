use super::geometry::{Point, Rect};
use std::sync::Arc;

pub const PIN_BUDGET: usize = 128 * 1024 * 1024;
pub const FRAME_BUDGET: usize = 192 * 1024 * 1024;

pub fn bytes(rect: Rect) -> Option<usize> {
    let w = usize::try_from(rect.width()).ok()?;
    let h = usize::try_from(rect.height()).ok()?;
    let len = w.checked_mul(h)?.checked_mul(4)?;
    (len > 0 && len <= FRAME_BUDGET && w <= 32768 && h <= 32768).then_some(len)
}

/// Owned, top-down, tightly packed opaque BGRA pixels. No serialization or
/// debug output: only user-confirmed destinations receive a flattened image.
pub struct Frame {
    pub rect: Rect,
    pub data: Vec<u8>,
}

impl Frame {
    pub fn blank(rect: Rect) -> Option<Self> {
        let n = bytes(rect)?;
        let mut data = Vec::new();
        data.try_reserve_exact(n).ok()?;
        data.resize(n, 0);
        for byte in data[3..].iter_mut().step_by(4) {
            *byte = 255;
        }
        Some(Self { rect, data })
    }

    fn offset(&self, p: Point) -> usize {
        ((p.y - self.rect.top) as usize * self.rect.width() as usize
            + (p.x - self.rect.left) as usize)
            * 4
    }

    pub fn pixel(&self, p: Point) -> [u8; 4] {
        if !self.rect.contains(p) {
            return [0, 0, 0, 255];
        }
        let i = self.offset(p);
        [self.data[i], self.data[i + 1], self.data[i + 2], 255]
    }

    pub fn fill(&mut self, rect: Rect, color: [u8; 4]) {
        if let Some(r) = rect.intersect(self.rect) {
            for y in r.top..r.bottom {
                let start = self.offset(Point::new(r.left, y));
                for dest in self.data[start..start + r.width() as usize * 4].chunks_exact_mut(4) {
                    dest.copy_from_slice(&color);
                }
            }
        }
    }
}

pub type Tiles = Vec<Arc<Frame>>;

/// Drop every pixel outside the first selection. Keep the display boundaries
/// so each preview pane only needs to upload its own part to Direct2D.
pub fn trim(tiles: Tiles, selection: Rect) -> Option<Tiles> {
    let mut kept = Vec::new();
    for frame in tiles {
        let Some(part) = frame.rect.intersect(selection) else {
            continue;
        };
        if part == frame.rect {
            kept.push(frame);
        } else {
            kept.push(Arc::new(crop(&[frame], part)?));
        }
    }
    (!kept.is_empty()).then_some(kept)
}

/// Never allocate the virtual desktop bounding box. Only stitch the final
/// selection. Gaps in a non-rectangular monitor layout remain opaque black.
pub fn crop(tiles: &[Arc<Frame>], rect: Rect) -> Option<Frame> {
    if !tiles.iter().any(|f| f.rect.intersect(rect).is_some()) {
        return None;
    }
    let mut image = Frame::blank(rect)?;
    for tile in tiles {
        if let Some(r) = tile.rect.intersect(rect) {
            let len = r.width() as usize * 4;
            for y in r.top..r.bottom {
                let p = Point::new(r.left, y);
                let (source, dest) = (tile.offset(p), image.offset(p));
                image.data[dest..dest + len].copy_from_slice(&tile.data[source..source + len]);
            }
        }
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_displays_with_a_gap_keep_the_correct_source_rows() {
        let mut left = Frame::blank(Rect::new(-192, -16, 0, 112)).unwrap();
        let mut right = Frame::blank(Rect::new(0, 0, 192, 128)).unwrap();
        for (id, tile) in [&mut left, &mut right].iter_mut().enumerate() {
            for (i, p) in tile.data.chunks_exact_mut(4).enumerate() {
                p.copy_from_slice(&[(i % 192) as u8, (i / 192) as u8, 10 + id as u8, 255]);
            }
        }
        let tiles = [Arc::new(left), Arc::new(right)];
        let r = Rect::new(-100, -8, 140, 88);
        let out = crop(&tiles, r).unwrap();
        let kept = trim(tiles.to_vec(), r).unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].rect, Rect::new(-100, -8, 0, 88));
        assert_eq!(kept[1].rect, Rect::new(0, 0, 140, 88));
        assert_eq!(crop(&kept, r).unwrap().data, out.data);
        assert!(trim(tiles.to_vec(), Rect::new(8, -6, 90, 0)).is_none());
        for y in r.top..r.bottom {
            for x in r.left..r.right {
                let p = Point::new(x, y);
                let expect = if x < 0 {
                    [(x + 192) as u8, (y + 16) as u8, 10, 255]
                } else if y < 0 {
                    [0, 0, 0, 255]
                } else {
                    [x as u8, y as u8, 11, 255]
                };
                assert_eq!(out.pixel(p), expect);
            }
        }
        assert!(crop(&tiles, Rect::new(2, -8, 12, 0)).is_none());
        let one = crop(&tiles, Rect::new(-1, 0, 0, 1)).unwrap();
        assert_eq!(one.data, [191, 16, 10, 255]);
    }

    #[test]
    fn refuses_degenerate_or_over_budget_images_before_allocating() {
        for rect in [
            Rect::new(2, 0, 1, 1),
            Rect::new(0, 0, 3, 0),
            Rect::new(i32::MIN, 0, i32::MAX, i32::MAX),
            Rect::new(0, 0, 32769, 1),
            Rect::new(0, 0, 8192, 8192),
        ] {
            assert!(Frame::blank(rect).is_none());
        }
        assert_eq!(bytes(Rect::new(0, 0, 7680, 2160)), Some(66_355_200));
    }
}
