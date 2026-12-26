//! All rectangles use signed physical pixels, right and bottom exclusive.
//! DPI affects controls and hit targets, never screenshot dimensions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn shift(self, dx: i32, dy: i32) -> Self {
        Self::new(self.x + dx, self.y + dy)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn at(p: Point, w: i32, h: i32) -> Self {
        Self::new(p.x, p.y, p.x + w, p.y + h)
    }

    pub fn between(a: Point, b: Point) -> Self {
        Self::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
    }

    pub fn width(self) -> i32 {
        self.right.saturating_sub(self.left)
    }
    pub fn height(self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }
    pub fn start(self) -> Point {
        Point::new(self.left, self.top)
    }
    pub fn end(self) -> Point {
        Point::new(self.right, self.bottom)
    }
    pub fn center(self) -> Point {
        self.start().shift(self.width() / 2, self.height() / 2)
    }

    pub fn contains(self, p: Point) -> bool {
        (self.left..self.right).contains(&p.x) && (self.top..self.bottom).contains(&p.y)
    }

    pub fn valid(self) -> bool {
        self.left < self.right && self.top < self.bottom
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let r = Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        );
        r.valid().then_some(r)
    }

    pub fn union(self, other: Self) -> Self {
        Self::new(
            self.left.min(other.left),
            self.top.min(other.top),
            self.right.max(other.right),
            self.bottom.max(other.bottom),
        )
    }

    pub fn shifted(self, dx: i32, dy: i32) -> Self {
        Self::at(self.start().shift(dx, dy), self.width(), self.height())
    }

    pub fn expand(self, d: i32) -> Self {
        Self::new(self.left - d, self.top - d, self.right + d, self.bottom + d)
    }

    pub fn fit(self, bounds: Self) -> Self {
        let w = self.width().min(bounds.width());
        let h = self.height().min(bounds.height());
        let left = self.left.clamp(bounds.left, bounds.right - w);
        let top = self.top.clamp(bounds.top, bounds.bottom - h);
        Self::at(Point::new(left, top), w, h)
    }

    pub fn clamp_point(self, p: Point) -> Point {
        Point::new(
            p.x.clamp(self.left, self.right - 1),
            p.y.clamp(self.top, self.bottom - 1),
        )
    }

    pub fn grips(self) -> [(Point, Grip); 8] {
        let c = self.center();
        [
            (self.start(), Grip(-1, -1)),
            (Point::new(c.x, self.top), Grip(0, -1)),
            (Point::new(self.right, self.top), Grip(1, -1)),
            (Point::new(self.right, c.y), Grip(1, 0)),
            (self.end(), Grip(1, 1)),
            (Point::new(c.x, self.bottom), Grip(0, 1)),
            (Point::new(self.left, self.bottom), Grip(-1, 1)),
            (Point::new(self.left, c.y), Grip(-1, 0)),
        ]
    }

    pub fn handle(self, p: Point, radius: i32) -> Option<Grip> {
        self.grips()
            .into_iter()
            .filter_map(|(q, grip)| {
                let d = (q.x - p.x).abs().max((q.y - p.y).abs());
                (d <= radius).then_some((d, grip))
            })
            .min_by_key(|(d, _)| *d)
            .map(|(_, g)| g)
            .or_else(|| {
                // The whole border can be dragged. Keep the larger hit
                // targets above for corners and side handles.
                let edge = (radius / 2).max(1);
                if p.x < self.left - edge
                    || p.x > self.right + edge
                    || p.y < self.top - edge
                    || p.y > self.bottom + edge
                {
                    return None;
                }
                let axis = |v: i32, a: i32, b: i32| {
                    if (v - a).abs() <= edge {
                        -1
                    } else if (v - b).abs() <= edge {
                        1
                    } else {
                        0
                    }
                };
                let grip = Grip(
                    axis(p.x, self.left, self.right),
                    axis(p.y, self.top, self.bottom),
                );
                (grip != Grip(0, 0)).then_some(grip)
            })
    }
}

/// Zero means keep this axis. (0,0) moves the whole selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grip(pub i32, pub i32);

impl Grip {
    pub fn adjust(self, r: Rect, bounds: Rect, dx: i32, dy: i32) -> Rect {
        if self == Self(0, 0) {
            return r.shifted(dx, dy).fit(bounds);
        }
        let mut next = r;
        if self.0 < 0 {
            next.left = (r.left + dx).clamp(bounds.left, r.right - 1);
        }
        if self.0 > 0 {
            next.right = (r.right + dx).clamp(r.left + 1, bounds.right);
        }
        if self.1 < 0 {
            next.top = (r.top + dy).clamp(bounds.top, r.bottom - 1);
        }
        if self.1 > 0 {
            next.bottom = (r.bottom + dy).clamp(r.top + 1, bounds.bottom);
        }
        next
    }
}

/// Project an image (including a re-opened pin) into the editor. In a fresh
/// capture the two origins coincide and scale is exactly 1 on every monitor.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub image: Point,
    pub screen: Point,
    pub scale: f32,
}

impl View {
    pub fn desktop() -> Self {
        Self {
            image: Point::default(),
            screen: Point::default(),
            scale: 1.0,
        }
    }

    pub fn fit(image: Rect, screen: Rect) -> Self {
        let scale = (screen.width() as f32 / image.width() as f32)
            .min(screen.height() as f32 / image.height() as f32);
        Self {
            image: image.start(),
            screen: screen.start(),
            scale,
        }
    }

    pub fn project(self, p: Point) -> Point {
        self.screen.shift(
            ((p.x - self.image.x) as f32 * self.scale).round() as i32,
            ((p.y - self.image.y) as f32 * self.scale).round() as i32,
        )
    }

    pub fn rect(self, r: Rect) -> Rect {
        Rect::between(self.project(r.start()), self.project(r.end()))
    }

    pub fn unproject(self, p: Point) -> Point {
        self.image.shift(
            ((p.x - self.screen.x) as f32 / self.scale).round() as i32,
            ((p.y - self.screen.y) as f32 / self.scale).round() as i32,
        )
    }

    /// Include every source pixel touched by either endpoint, even when
    /// editing a scaled-down pin. Never round a redaction inwards.
    pub fn covered(self, a: Point, b: Point, bounds: Rect) -> Option<Rect> {
        let r = Rect::between(a, b);
        let lo = |v: i32| (v as f64 / self.scale as f64).floor() as i32;
        let hi = |v: i32| ((v + 1) as f64 / self.scale as f64).ceil() as i32;
        Rect::new(
            self.image.x + lo(r.left - self.screen.x),
            self.image.y + lo(r.top - self.screen.y),
            self.image.x + hi(r.right - self.screen.x),
            self.image.y + hi(r.bottom - self.screen.y),
        )
        .intersect(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn virtual_pixels_are_independent_of_direction_and_dpi() {
        let r = Rect::between(Point::new(200, 14), Point::new(-120, -5));
        assert_eq!((r.width(), r.height()), (320, 19));
        assert!(r.contains(r.start()) && !r.contains(r.end()));
        let screen = Rect::new(-1920, -200, 0, 880);
        assert_eq!(r.intersect(screen).unwrap().width(), 120);
        assert_eq!(r.fit(screen), Rect::new(-320, -5, 0, 14));
        let view = View::fit(r, Rect::new(25, 50, 185, 85));
        assert_eq!(view.unproject(Point::new(85, 55)), Point::new(0, 5));
        assert_eq!(view.rect(r).width(), 160);
        assert_eq!(View::desktop().rect(r), r);
    }

    #[test]
    fn grip_and_move_cannot_invert_or_leave_bounds() {
        let bounds = Rect::new(-80, -100, 70, 240);
        let r = Rect::new(-10, -10, 50, 50);
        for (p, g) in r.grips() {
            assert_eq!(r.handle(p, 6), Some(g));
            for d in [-1000, 0, 1000] {
                let next = g.adjust(r, bounds, d, -d);
                assert!(next.valid());
                assert_eq!(bounds.intersect(next), Some(next));
            }
        }
        assert_eq!(
            Grip(0, 0).adjust(r, bounds, 200, 300),
            Rect::new(10, 180, 70, 240)
        );
        assert_eq!(Grip(-1, 0).adjust(r, bounds, 200, 0).width(), 1);
    }
}
