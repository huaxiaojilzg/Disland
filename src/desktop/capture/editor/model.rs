//! Gestures are previews only. A mouse-up commits at most one history item.
use super::*;
use crate::capture::geometry::Grip;
use std::sync::Arc;

enum Drag {
    Region {
        start: Point,
        snap: Rect,
    },
    Resize {
        start: Point,
        grip: Grip,
        original: Rect,
    },
    Move {
        start: Point,
        index: usize,
    },
    Draw {
        start: Point,
        screen_start: Point,
        points: Vec<Point>,
    },
}

pub(super) struct Model {
    pub doc: Option<Document>,
    pub view: View,
    pub tool: Tool,
    pub style: Style,
    pub selected: Option<usize>,
    pub pointer: Point,
    pin: bool,
    pub(super) bounds: Rect,
    windows: Vec<backend::SnapWindow>,
    drag: Option<Drag>,
    areas: Vec<Rect>,
}

impl Model {
    pub fn new(
        areas: Vec<Rect>,
        windows: Vec<backend::SnapWindow>,
        view: View,
        region: Option<Rect>,
        reopen: bool,
    ) -> Self {
        let bounds = areas
            .iter()
            .copied()
            .reduce(Rect::union)
            .expect("one or more displays");
        Self {
            doc: region.map(Document::new),
            view,
            tool: Tool::Select,
            style: Style::default(),
            selected: None,
            pointer: bounds.center(),
            pin: reopen,
            bounds,
            windows,
            drag: None,
            areas,
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn snap(&self) -> Rect {
        let p = self.pointer;
        self.windows
            .iter()
            .find(|r| r.contains(p))
            .and_then(|r| r.rect.intersect(self.bounds))
            .or_else(|| self.areas.iter().copied().find(|r| r.contains(p)))
            .unwrap_or(self.bounds)
    }

    fn on_screen(&self, p: Point) -> bool {
        self.areas.iter().any(|r| r.contains(p))
    }

    // With half-open rectangles the far edge is normally the pointer
    // coordinate. A display can end in the middle of the virtual desktop.
    // Include its last pixel only where the pointer cannot go one pixel
    // further. At a shared seam selection stays continuous.
    fn far_edge(&self, p: Point) -> Point {
        if !self.on_screen(p) {
            return p;
        }
        p.shift(
            i32::from(!self.on_screen(p.shift(1, 0))),
            i32::from(!self.on_screen(p.shift(0, 1))),
        )
    }

    pub fn region(&self) -> Option<Rect> {
        match self.drag {
            Some(Drag::Region { start, snap }) => {
                if self.pointer == start {
                    return Some(snap);
                }
                let mut r = Rect::between(start, self.pointer);
                let first = self.far_edge(start);
                let last = self.far_edge(self.pointer);
                r.right = first.x.max(last.x);
                r.bottom = first.y.max(last.y);
                // Keep the existing preview (especially privacy masks) when
                // a drag briefly crosses its starting row or column.
                r.intersect(self.bounds)
                    .or_else(|| self.doc.as_ref().map(|d| d.scene.rect))
            }
            Some(Drag::Resize {
                start,
                grip,
                original,
            }) => {
                let p = self.point();
                let mut next = grip.adjust(original, self.bounds, p.x - start.x, p.y - start.y);
                // A handle grabbed a few pixels outside the crop still
                // reaches each exposed physical edge, including the first row.
                if !self.pin && self.on_screen(p) {
                    let edge = self.far_edge(p);
                    if grip.0 < 0 && p.x < start.x && !self.on_screen(p.shift(-1, 0)) {
                        next.left = p.x.min(original.right - 1);
                    }
                    if grip.1 < 0 && p.y < start.y && !self.on_screen(p.shift(0, -1)) {
                        next.top = p.y.min(original.bottom - 1);
                    }
                    if grip.0 > 0 && p.x > start.x && edge.x > p.x {
                        next.right = edge.x;
                    }
                    if grip.1 > 0 && p.y > start.y && edge.y > p.y {
                        next.bottom = edge.y;
                    }
                }
                Some(next)
            }
            _ => self.doc.as_ref().map(|d| d.scene.rect),
        }
    }

    fn point(&self) -> Point {
        self.view.unproject(self.pointer)
    }

    // A drawing tool must still be able to mark every pixel, right up to
    // the edge. Its handles are on the shaded side of the outline.
    pub fn grip(&self, p: Point, radius: i32) -> Option<Grip> {
        let screen = self.view.rect(self.doc.as_ref()?.scene.rect);
        if self.tool != Tool::Select && screen.contains(p) {
            return None;
        }
        screen.handle(p, radius)
    }

    pub fn motion(&mut self, p: Point) {
        self.pointer = p;
        let q = self.point();
        if let Some(Drag::Draw { start, points, .. }) = &mut self.drag
            && self.tool == Tool::Pen
            && let Some(doc) = &self.doc
        {
            let next = doc.scene.rect.clamp_point(q).shift(-start.x, -start.y);
            if points.len() < MAX_POINTS && points.last() != Some(&next) {
                points.push(next);
            }
        }
    }

    pub fn press(&mut self, radius: i32) -> bool {
        let p = self.point();
        let Some(doc) = &self.doc else {
            self.drag = Some(Drag::Region {
                start: self.pointer,
                snap: self.snap(),
            });
            return false;
        };
        let r = doc.scene.rect;
        let screen = self.view.rect(r);
        if let Some(grip) = self.grip(self.pointer, radius) {
            self.drag = Some(Drag::Resize {
                start: p,
                grip,
                original: r,
            });
            self.selected = None;
            return false;
        }
        if !screen.contains(self.pointer) {
            self.selected = None;
            if !self.pin && self.tool == Tool::Select {
                self.drag = Some(Drag::Region {
                    start: self.pointer,
                    // A stray click should never replace an edited crop with
                    // a whole window. An intentional drag can still reframe it.
                    snap: if doc.can_undo() || doc.can_redo() {
                        r
                    } else {
                        self.snap()
                    },
                });
            }
            return false;
        }
        let p = r.clamp_point(p);
        match self.tool {
            Tool::Select => {
                self.selected = doc.scene.hit(p);
                if let Some(index) = self.selected {
                    self.style = doc.scene.marks[index].style;
                    self.drag = Some(Drag::Move { start: p, index });
                } else {
                    self.drag = Some(Drag::Resize {
                        start: p,
                        grip: Grip(0, 0),
                        original: r,
                    });
                }
            }
            Tool::Text => return true,
            _ => {
                self.drag = Some(Drag::Draw {
                    start: p,
                    screen_start: self.pointer,
                    points: vec![Point::default()],
                });
            }
        }
        false
    }

    fn drawing(&self, start: Point, screen_start: Point, points: &[Point]) -> Option<Mark> {
        let scene = &self.doc.as_ref()?.scene;
        let r = scene.rect;
        let p = self.point();
        let end = Point::new(p.x.clamp(r.left, r.right), p.y.clamp(r.top, r.bottom));
        let area = Rect::between(start, end);
        let shape = match self.tool {
            Tool::Box if area.valid() => Shape::Rectangle,
            Tool::Arrow if start != end => Shape::Arrow,
            Tool::Pen => Shape::Pen(Arc::from(points)),
            Tool::Number => Shape::Number(scene.next_number()),
            Tool::Mosaic => Shape::Mosaic,
            Tool::Redact => Shape::Redact,
            _ => return None,
        };
        let (start, end) = if matches!(shape, Shape::Mosaic | Shape::Redact) {
            let mask = self.view.covered(screen_start, self.pointer, r)?;
            (mask.start(), mask.end())
        } else {
            (start, end)
        };
        Some(Mark {
            shape,
            start,
            end,
            style: self.style,
        })
    }

    fn moved(&self, start: Point, index: usize) -> Option<Mark> {
        let scene = &self.doc.as_ref()?.scene;
        let p = self.point();
        Some(
            scene
                .marks
                .get(index)?
                .moved(p.x - start.x, p.y - start.y, scene.rect),
        )
    }

    pub fn preview(&self) -> Option<Scene> {
        let mut scene = self.doc.as_ref()?.scene.clone();
        scene.rect = self.region()?;
        match &self.drag {
            Some(Drag::Draw {
                start,
                screen_start,
                points,
            }) => {
                if let Some(m) = self.drawing(*start, *screen_start, points) {
                    scene.marks.push(m);
                }
            }
            Some(Drag::Move { start, index }) => {
                if let Some(m) = self.moved(*start, *index) {
                    scene.marks[*index] = m;
                }
            }
            _ => {}
        }
        Some(scene)
    }

    pub fn abandon(&mut self) -> bool {
        self.drag.take().is_some()
    }

    fn select(&mut self, r: Rect) -> Result<(), Failure> {
        if bytes(r).is_none()
            || self.bounds.intersect(r) != Some(r)
            || !self.areas.iter().any(|a| a.intersect(r).is_some())
        {
            return Err(Failure::Size);
        }
        match &mut self.doc {
            Some(doc) if self.pin || doc.can_undo() || doc.can_redo() => doc.select(r),
            // Before the first edit, adjusting a fresh capture doesn't
            // create undo steps or require a discard confirmation.
            _ => self.doc = Some(Document::new(r)),
        }
        Ok(())
    }

    pub fn release(&mut self) -> Result<(), Failure> {
        let region = self.region();
        match self.drag.take() {
            Some(Drag::Region { .. }) | Some(Drag::Resize { .. }) => {
                if let Some(r) = region {
                    self.select(r)?;
                }
                self.selected = None;
            }
            Some(Drag::Draw {
                start,
                screen_start,
                points,
            }) => {
                if let Some(m) = self.drawing(start, screen_start, &points) {
                    self.add(m)?;
                }
            }
            Some(Drag::Move { start, index }) => {
                if let Some(m) = self.moved(start, index)
                    && let Some(d) = &mut self.doc
                {
                    d.replace(index, Some(m));
                }
            }
            None => {}
        }
        Ok(())
    }

    pub fn add(&mut self, m: Mark) -> Result<(), Failure> {
        let d = self.doc.as_mut().ok_or(Failure::Size)?;
        let index = d.add(m).ok_or(Failure::Limit)?;
        self.selected = Some(index);
        self.windows.clear();
        Ok(())
    }

    pub fn nudge(&mut self, dx: i32, dy: i32) {
        if let Some(d) = &mut self.doc {
            let rect = d.scene.rect;
            if let Some(i) = self.selected {
                d.replace(i, Some(d.scene.marks[i].moved(dx, dy, rect)));
            } else {
                let next = rect.shifted(dx, dy).fit(self.bounds);
                // Ignore a nudge into a gap between displays.
                let _ = self.select(next);
            }
        }
    }

    pub fn properties(&self) -> Tool {
        self.selected
            .and_then(|i| self.doc.as_ref()?.scene.marks.get(i))
            .map_or(self.tool, |m| Tool::from_shape(&m.shape))
    }

    pub fn change(&mut self, action: Action) {
        if let Some(d) = &mut self.doc {
            match action {
                Action::Tool(tool) => {
                    self.tool = tool;
                    self.selected = None;
                }
                Action::Undo => {
                    d.undo();
                    self.selected = None;
                }
                Action::Redo => {
                    d.redo();
                    self.selected = None;
                }
                Action::Remove => {
                    if let Some(i) = self.selected.take() {
                        d.replace(i, None);
                    }
                }
                Action::Color(_) | Action::Width(_) => {
                    match action {
                        Action::Color(c) => self.style.color = c,
                        Action::Width(w) => self.style.width = w,
                        _ => unreachable!(),
                    }
                    if let Some(i) = self.selected {
                        let mut next = d.scene.marks[i].clone();
                        next.style = self.style;
                        d.replace(i, Some(next));
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_selects_top_visible_frame_but_drag_uses_pixels_across_monitors() {
        let a = Rect::new(-400, 0, 0, 300);
        let b = Rect::new(0, -100, 400, 300);
        let top = Rect::new(-80, 10, 160, 120);
        let mut m = Model::new(
            vec![a, b],
            vec![top.into(), a.into()],
            View::desktop(),
            None,
            false,
        );
        m.motion(Point::new(-20, 55));
        m.press(5);
        m.release().unwrap();
        assert_eq!(m.region(), Some(top));
        m.motion(Point::new(230, 100));
        m.press(5);
        m.motion(Point::new(-170, 35));
        m.release().unwrap();
        let r = Rect::new(-170, 35, 230, 100);
        assert_eq!(m.region(), Some(r));
        m.nudge(-10, 0);
        assert_eq!(m.region(), Some(r.shifted(-10, 0)));
        m.motion(Point::new(310, 110));
        m.press(5);
        m.motion(Point::new(311, 111));
        m.release().unwrap();
        assert_eq!(m.region().unwrap().width(), 1);
    }

    #[test]
    fn exposed_edges_on_staggered_displays_include_the_last_pixel() {
        let a = Rect::new(-800, -200, 0, 400);
        let b = Rect::new(0, 0, 1280, 900);
        let drag = |m: &mut Model, from, to| {
            m.motion(from);
            m.press(5);
            m.motion(to);
            m.release().unwrap();
        };
        for (start, end, expected) in [
            (
                a.start(),
                Point::new(-100, 399),
                Rect::new(-800, -200, -100, 400),
            ),
            (
                a.start(),
                Point::new(-1, -20),
                Rect::new(-800, -200, 0, -20),
            ),
            (
                a.start(),
                Point::new(-1, 150),
                Rect::new(-800, -200, -1, 150),
            ),
            (a.start(), Point::new(30, 45), Rect::new(-800, -200, 30, 45)),
        ] {
            for (x, y) in [(start, end), (end, start)] {
                let mut m = Model::new(vec![a, b], vec![], View::desktop(), None, false);
                drag(&mut m, x, y);
                assert_eq!(m.region(), Some(expected));
            }
        }
    }

    #[test]
    fn resizing_to_a_monitor_edge_can_reach_full_size() {
        let r = Rect::new(-640, -200, 0, 440);
        let initial = r.expand(-80);
        let mut m = Model::new(vec![r], vec![], View::desktop(), Some(initial), false);
        m.motion(initial.end());
        m.press(5);
        m.motion(r.end().shift(-1, -1));
        m.release().unwrap();
        assert_eq!(m.region(), Some(Rect::between(initial.start(), r.end())));
    }

    #[test]
    fn reverse_drag_and_masks_include_the_physical_edge() {
        let r = Rect::new(-300, -100, 0, 100);
        let mut m = Model::new(vec![r], vec![], View::desktop(), None, false);
        m.motion(r.end().shift(-1, -1));
        m.press(4);
        m.motion(r.start());
        m.release().unwrap();
        assert_eq!(m.region(), Some(r));
        for (start, end) in [
            (r.start(), r.end().shift(-1, -1)),
            (r.end().shift(-1, -1), r.start()),
        ] {
            m.change(Action::Tool(Tool::Redact));
            m.motion(start);
            m.press(4);
            m.motion(end);
            assert_eq!(m.preview().unwrap().marks.last().unwrap().bounds(), r);
            m.release().unwrap();
            assert_eq!(
                m.doc.as_ref().unwrap().scene.marks.last().unwrap().bounds(),
                r
            );
        }
        let display = Rect::new(20, 30, 170, 130);
        let view = View::fit(r, display);
        let last = display.end().shift(-1, -1);
        assert_eq!(view.covered(last, last, r), Some(Rect::new(-2, 98, 0, 100)));
        assert_eq!(view.covered(last, display.start(), r), Some(r));
    }

    #[test]
    fn drawing_keeps_selection_adjustable_and_one_drag_creates_one_undo_item() {
        let r = Rect::new(10, 10, 110, 110);
        let mut m = Model::new(vec![r.expand(200)], vec![], View::desktop(), Some(r), false);
        m.change(Action::Tool(Tool::Pen));
        m.motion(Point::new(15, 20));
        m.press(5);
        for x in 16..82 {
            m.motion(Point::new(x, 50));
        }
        assert_eq!(m.preview().unwrap().marks.len(), 1);
        assert!(!m.doc.as_ref().unwrap().can_undo());
        m.release().unwrap();
        let original = m.doc.as_ref().unwrap().scene.marks.clone();
        m.change(Action::Undo);
        assert!(!m.doc.as_ref().unwrap().can_undo());
        m.change(Action::Redo);
        m.change(Action::Tool(Tool::Select));
        m.motion(r.start());
        m.press(5);
        m.motion(Point::new(-50, 22));
        let adjusted = Rect::new(-50, 22, 110, 110);
        assert_eq!(m.region(), Some(adjusted));
        m.release().unwrap();
        assert_eq!(m.region(), Some(adjusted));
        assert_eq!(m.doc.as_ref().unwrap().scene.marks, original);
        m.change(Action::Undo);
        assert_eq!(m.region(), Some(r));
        m.change(Action::Redo);
        assert_eq!(m.region(), Some(adjusted));
        m.nudge(10, 0);
        assert_eq!(m.region(), Some(adjusted.shifted(10, 0)));
        m.change(Action::Undo);
        assert_eq!(m.region(), Some(adjusted));
        assert_eq!(m.doc.as_ref().unwrap().scene.marks, original);
    }

    #[test]
    fn outer_handles_and_border_reach_every_edge_without_stealing_ink() {
        let bounds = Rect::new(-640, -200, 0, 440);
        let r = bounds.expand(-80);
        for (p, grip) in r.expand(3).grips() {
            let mut m = Model::new(vec![bounds], vec![], View::desktop(), Some(r), false);
            m.change(Action::Tool(Tool::Redact));
            assert_eq!(m.grip(p, 6), Some(grip));
            assert_eq!(m.grip(r.start(), 6), None);
            assert_eq!(m.grip(r.end().shift(-1, -1), 6), None);
            m.motion(p);
            m.press(6);
            m.motion(bounds.clamp_point(p.shift(grip.0 * 90, grip.1 * 90)));
            m.release().unwrap();
            assert_eq!(
                m.region(),
                Some(grip.adjust(r, bounds, grip.0 * 80, grip.1 * 80))
            );
            assert!(m.doc.as_ref().unwrap().scene.marks.is_empty());
        }
        let m = Model::new(vec![bounds], vec![], View::desktop(), Some(r), false);
        for (p, grip) in [
            (r.start().shift(32, 0), Grip(0, -1)),
            (r.start().shift(0, 34), Grip(-1, 0)),
            (r.end().shift(-28, 0), Grip(0, 1)),
            (r.end().shift(0, -36), Grip(1, 0)),
        ] {
            assert_eq!(m.grip(p, 6), Some(grip));
        }
    }

    #[test]
    fn reframing_preserves_marks_and_cancelled_or_invalid_drags_do_not_commit() {
        let bounds = Rect::new(0, 0, 600, 400);
        let r = Rect::new(100, 50, 400, 240);
        let mut m = Model::new(vec![bounds], vec![], View::desktop(), Some(r), false);
        m.change(Action::Tool(Tool::Redact));
        m.motion(Point::new(120, 90));
        m.press(6);
        m.motion(Point::new(170, 140));
        m.release().unwrap();
        let marks = m.preview().unwrap().marks;
        m.change(Action::Tool(Tool::Select));
        let start = Point::new(500, 310);
        m.motion(start);
        m.press(6);
        assert_eq!(m.region(), Some(r));
        m.motion(start.shift(-160, 0));
        assert_eq!(m.preview().unwrap().marks, marks);
        m.release().unwrap();
        assert_eq!(m.region(), Some(r));
        let next = Rect::new(330, 200, 500, 310);
        for cancel in [true, false] {
            m.motion(start);
            m.press(6);
            m.motion(next.start());
            assert_eq!(m.region(), Some(next));
            if cancel {
                assert!(m.abandon());
                assert_eq!(m.region(), Some(r));
            } else {
                m.release().unwrap();
                assert_eq!(m.region(), Some(next));
                assert_eq!(m.preview().unwrap().marks, marks);
            }
        }
        m.change(Action::Undo);
        assert_eq!(m.region(), Some(r));
        assert_eq!(m.preview().unwrap().marks, marks);
        m.change(Action::Undo);
        assert!(m.preview().unwrap().marks.is_empty());
    }

    #[test]
    fn pin_recrop_maps_screen_coordinates_back_to_original_pixels() {
        let r = Rect::new(-800, -50, 200, 550);
        let screen = Rect::new(100, 200, 600, 500);
        let mut m = Model::new(vec![r], vec![], View::fit(r, screen), Some(r), true);
        m.motion(screen.end());
        m.press(5);
        m.motion(screen.end().shift(-60, -10));
        m.release().unwrap();
        let smaller = Rect::new(-800, -50, 80, 530);
        assert_eq!(m.region(), Some(smaller));
        m.motion(m.view.rect(smaller).end());
        m.press(5);
        m.motion(screen.end().shift(200, 200));
        m.release().unwrap();
        assert_eq!(m.region(), Some(r));
        m.change(Action::Undo);
        assert_eq!(m.region(), Some(smaller));
        m.change(Action::Undo);
        assert_eq!(m.region(), Some(r));
    }
}
