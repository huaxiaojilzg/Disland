//! Non-destructive edits in source pixels. History holds small deltas and
//! shares pen strokes and strings. It never snapshots a desktop or a bitmap.
use super::geometry::{Point, Rect};
use std::sync::Arc;

const HISTORY: usize = 100;
pub const MAX_MARKS: usize = 512;
pub const MAX_POINTS: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub color: u32,
    pub width: i32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: 0xff535e,
            width: 3,
        }
    }
}

impl Style {
    pub fn font(self) -> i32 {
        12 + 4 * self.width
    }
    pub fn radius(self) -> i32 {
        9 + 2 * self.width
    }
    pub fn mosaic_block(self) -> i32 {
        6 + 3 * self.width
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Rectangle,
    Arrow,
    Pen(Arc<[Point]>), // relative to start
    Number(u16),
    Text(Arc<str>),
    Mosaic,
    Redact,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub shape: Shape,
    pub start: Point,
    pub end: Point,
    pub style: Style,
}

impl Mark {
    pub fn bounds(&self) -> Rect {
        match &self.shape {
            Shape::Number(_) => Rect::at(self.start, 1, 1).expand(self.style.radius()),
            Shape::Pen(path) => path.iter().fold(Rect::at(self.start, 1, 1), |r, p| {
                r.union(Rect::at(self.start.shift(p.x, p.y), 1, 1))
            }),
            Shape::Text(text) => {
                let size = self.style.font();
                let w = text
                    .lines()
                    .map(|line| {
                        line.chars()
                            .map(|c| if c.is_ascii() { size * 2 / 3 } else { size })
                            .sum::<i32>()
                    })
                    .max()
                    .unwrap_or(1)
                    .max(size);
                Rect::at(
                    self.start,
                    w + size,
                    text.lines().count().max(1) as i32 * size * 3 / 2 + 4,
                )
            }
            _ => Rect::between(self.start, self.end),
        }
    }

    pub fn moved(&self, dx: i32, dy: i32, area: Rect) -> Self {
        let b = self.bounds();
        // Keep at least the visible part in the image even for clipped text.
        let dx = dx.clamp((area.left - b.left).min(0), (area.right - b.right).max(0));
        let dy = dy.clamp((area.top - b.top).min(0), (area.bottom - b.bottom).max(0));
        Self {
            start: self.start.shift(dx, dy),
            end: self.end.shift(dx, dy),
            ..self.clone()
        }
    }

    // Keep the end of a new or growing label inside the selection. Leave
    // the origin alone on a plain move, color change or crop.
    fn fit_label(&mut self, area: Rect) {
        if matches!(self.shape, Shape::Text(_)) {
            self.start = self.bounds().fit(area).start();
            self.end = self.start;
        }
    }

    fn hit(&self, point: Point) -> bool {
        let tolerance = 4 + self.style.width / 2;
        let r = self.bounds();
        if !r.expand(tolerance).contains(point) {
            return false;
        }
        match &self.shape {
            Shape::Rectangle => !r.expand(-tolerance).contains(point),
            Shape::Arrow => near(self.start, self.end, point, tolerance + self.style.width),
            Shape::Pen(path) => {
                let mut prev = self.start;
                path.iter().any(|p| {
                    let next = self.start.shift(p.x, p.y);
                    let found = near(prev, next, point, tolerance);
                    prev = next;
                    found
                })
            }
            _ => true,
        }
    }
}

fn near(a: Point, b: Point, p: Point, t: i32) -> bool {
    let (x, y) = ((p.x - a.x) as f32, (p.y - a.y) as f32);
    let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
    let k = ((x * dx + y * dy) / (dx * dx + dy * dy).max(1.)).clamp(0., 1.);
    (x - dx * k).hypot(y - dy * k) <= t as f32
}

#[derive(Clone)]
pub struct Scene {
    pub rect: Rect,
    pub marks: Vec<Mark>,
}

impl Scene {
    pub fn new(rect: Rect) -> Self {
        Self {
            rect,
            marks: Vec::new(),
        }
    }
    pub fn hit(&self, p: Point) -> Option<usize> {
        self.rect
            .contains(p)
            .then(|| self.marks.iter().rposition(|m| m.hit(p)))
            .flatten()
    }
    pub fn next_number(&self) -> u16 {
        self.marks
            .iter()
            .filter_map(|m| match m.shape {
                Shape::Number(n) => Some(n),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }
}

enum Change {
    Mark(usize, Option<Mark>, Option<Mark>),
    Selection(Rect, Rect),
}

pub struct Document {
    pub scene: Scene,
    undo: Vec<Change>,
    redo: Vec<Change>,
}

impl Document {
    pub fn new(rect: Rect) -> Self {
        Self {
            scene: Scene::new(rect),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Only the output rectangle changes. Marks stay in source coordinates,
    /// including those temporarily outside the selection.
    pub fn select(&mut self, r: Rect) {
        let from = self.scene.rect;
        if from != r && r.valid() {
            self.commit(Change::Selection(from, r));
        }
    }

    pub fn add(&mut self, mut m: Mark) -> Option<usize> {
        let i = self.scene.marks.len();
        if i >= MAX_MARKS {
            return None;
        }
        m.fit_label(self.scene.rect);
        self.commit(Change::Mark(i, None, Some(m)));
        Some(i)
    }

    pub fn replace(&mut self, i: usize, mut m: Option<Mark>) {
        if let Some(old) = self.scene.marks.get(i)
            && Some(old) != m.as_ref()
        {
            if let Some(next) = &mut m
                && matches!(next.shape, Shape::Text(_))
                && (next.shape != old.shape || next.style.font() > old.style.font())
            {
                next.fit_label(self.scene.rect);
            }
            self.commit(Change::Mark(i, Some(old.clone()), m));
        }
    }

    fn commit(&mut self, change: Change) {
        self.apply(&change, true);
        if self.undo.len() >= HISTORY {
            self.undo.remove(0);
        }
        self.undo.push(change);
        self.redo.clear();
    }

    fn apply(&mut self, c: &Change, forward: bool) {
        match c {
            Change::Selection(from, to) => self.scene.rect = if forward { *to } else { *from },
            Change::Mark(i, from, to) => {
                let (a, b) = if forward { (from, to) } else { (to, from) };
                if a.is_some() {
                    self.scene.marks.remove(*i);
                }
                if let Some(m) = b {
                    self.scene.marks.insert(*i, m.clone());
                }
            }
        }
    }

    pub fn undo(&mut self) {
        if let Some(change) = self.undo.pop() {
            self.apply(&change, false);
            self.redo.push(change);
        }
    }
    pub fn redo(&mut self) {
        if let Some(change) = self.redo.pop() {
            self.apply(&change, true);
            self.undo.push(change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(shape: Shape) -> Mark {
        Mark {
            shape,
            start: Point::new(-30, 0),
            end: Point::new(30, 60),
            style: Style::default(),
        }
    }

    #[test]
    fn history_preserves_order_across_selection_changes() {
        let r = Rect::new(-40, -10, 50, 90);
        let mut d = Document::new(r);
        let a = mark(Shape::Rectangle);
        d.add(a.clone());
        d.add(mark(Shape::Number(d.scene.next_number())));
        assert_eq!(d.scene.next_number(), 2);
        d.replace(0, Some(a.moved(200, 100, r)));
        assert_eq!(d.scene.marks[0].end, r.end());
        d.replace(0, None);
        d.select(Rect::at(r.start(), 0, 1));
        d.select(r.expand(1));
        assert_eq!(d.scene.rect, r.expand(1));
        d.undo();
        assert_eq!(d.scene.rect, r);
        d.select(r.expand(-3));
        for _ in 0..3 {
            d.undo();
        }
        assert_eq!(d.scene.rect, r);
        assert_eq!(d.scene.marks[0], a);
        for _ in 0..3 {
            d.redo();
        }
        assert_eq!(d.scene.rect, r.expand(-3));
        assert_eq!(d.scene.marks.len(), 1);
        d.undo();
        d.add(mark(Shape::Redact));
        assert!(!d.can_redo());
        assert_eq!(d.scene.hit(Point::new(-25, 5)), Some(1));
    }

    #[test]
    fn editing_and_enlarging_edge_text_repositions_it_in_one_undo_step() {
        let r = Rect::new(-540, -100, -20, 200);
        let mut doc = Document::new(r);
        let p = r.end().shift(-3, -1);
        doc.add(Mark {
            start: p,
            end: p,
            ..mark(Shape::Text("字".into()))
        });
        let short = doc.scene.marks[0].clone();
        assert_eq!(short.bounds().end(), r.end());
        let mut longer = short.clone();
        longer.shape = Shape::Text("编辑回归\n第二行".into());
        doc.replace(0, Some(longer));
        let edited = doc.scene.marks[0].clone();
        assert_eq!(edited.bounds().end(), r.end());
        let mut big = edited.clone();
        big.style.width = 8;
        doc.replace(0, Some(big));
        assert_eq!(doc.scene.marks[0].bounds().end(), r.end());
        doc.undo();
        assert_eq!(doc.scene.marks[0], edited);
        doc.undo();
        assert_eq!(doc.scene.marks[0], short);
    }

    #[test]
    fn hit_testing_follows_lines_and_translated_strokes() {
        let c = Point::new(0, 30);
        assert!(!mark(Shape::Rectangle).hit(c));
        assert!(mark(Shape::Arrow).hit(c));
        assert!(!mark(Shape::Arrow).hit(Point::new(0, 60)));
        let pen = mark(Shape::Pen(Arc::from([Point::new(60, 60)])));
        let next = pen.moved(20, 0, Rect::new(-50, -20, 100, 100));
        assert!(pen.hit(c) && !next.hit(c));
        assert!(next.hit(c.shift(20, 0)));
        assert!(mark(Shape::Text("截图\nTest".into())).hit(c));
    }

    #[test]
    fn history_and_annotation_counts_are_bounded() {
        let mut d = Document::new(Rect::new(-100, -100, 100, 100));
        for i in 0..MAX_MARKS {
            assert_eq!(d.add(mark(Shape::Mosaic)), Some(i));
        }
        assert_eq!(d.add(mark(Shape::Arrow)), None);
        for _ in 0..=HISTORY {
            d.undo();
        }
        assert_eq!(d.scene.marks.len(), MAX_MARKS - HISTORY);
        assert!(!d.can_undo());
    }
}
