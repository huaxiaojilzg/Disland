use super::*;
use render::Canvas;
use windows::core::Result as WinResult;

const MINT: u32 = 0x75f2bf;
const BLACK: u32 = 0x11141b;
const WHITE: u32 = 0xf4f7ff;
const SHADE: f32 = 0.45;

fn shade(c: &Canvas, r: Rect) {
    let b = c.bounds;
    if let Some(i) = b.intersect(r) {
        for part in [
            Rect::new(b.left, b.top, b.right, i.top),
            Rect::new(b.left, i.bottom, b.right, b.bottom),
            Rect::new(b.left, i.top, i.left, i.bottom),
            Rect::new(i.right, i.top, b.right, i.bottom),
        ] {
            c.fill(part, 0, SHADE);
        }
    } else {
        c.fill(b, 0, SHADE);
    }
}

fn lens(c: &Canvas, p: Point, scale: f32, tiles: &Tiles) -> WinResult<()> {
    let cell = (11. * scale).round() as i32;
    let edge = cell * 11;
    let gap = cell * 2;
    let mut pos = p.shift(gap, gap);
    if pos.x + edge + gap > c.bounds.right {
        pos.x = p.x - edge - gap;
    }
    if pos.y + edge + gap * 3 > c.bounds.bottom {
        pos.y = p.y - edge - 3 * gap;
    }
    let r = Rect::at(pos, edge + cell, edge + cell * 4).fit(c.bounds);
    c.rounded(r, cell, BLACK);
    let start = r.start().shift(cell / 2, cell / 2);
    for y in 0..11 {
        for x in 0..11 {
            let rgb = render::sample(tiles, p.shift(x - 5, y - 5));
            c.fill(
                Rect::at(start.shift(x * cell, y * cell), cell, cell),
                rgb,
                1.,
            );
        }
    }
    let focus = Rect::at(start.shift(5 * cell, 5 * cell), cell, cell);
    c.outline(focus.expand(1), 3., BLACK);
    c.outline(focus, 2., MINT);
    let text = format!("#{:06X}", render::sample(tiles, p));
    c.text(
        &text,
        Rect::new(r.left, start.y + edge, r.right, r.bottom),
        (13. * scale) as i32,
        WHITE,
        true,
    )
}

fn hint(editor: &Editor) -> &'static str {
    let l = editor.locale;
    if editor.busy {
        return l.text("正在处理图像…", "Processing image…");
    }
    if let Some(err) = editor.error {
        return err.message(l);
    }
    if editor.pending_activation.is_some() {
        return l.text(
            "单击或拖动以激活截图   ·   右键取消",
            "Click or drag to activate capture   ·   Right-click to cancel",
        );
    }
    if editor.text.is_some() {
        return l.text(
            "Enter 确认文字  ·  Shift + Enter 换行  ·  Esc 放弃",
            "Enter applies text   ·   Shift + Enter adds a line   ·   Esc discards",
        );
    }
    let model = &editor.model;
    if model.doc.is_none() {
        return l.text(
            "拖动框选   ·   单击截取可见窗口   ·   Esc 取消",
            "Drag an area   ·   Click a visible window   ·   Esc cancels",
        );
    }
    match model.properties() {
        Tool::Mosaic => l.text(
            "敏感信息请用实色遮挡（B）",
            "For private data, use solid redaction (B).",
        ),
        Tool::Text if model.tool == Tool::Text => l.text(
            "单击添加文字   ·   点已有文字修改",
            "Click to add text   ·   Click a label to edit",
        ),
        _ if editor.reopen.is_some() => l.text(
            "继续标注   ·   Ctrl + T 更新   ·   Esc 保留原图",
            "Annotate pin   ·   Ctrl + T applies   ·   Esc keeps the original",
        ),
        _ => "",
    }
}

// Native controls sit above the canvas. If a toolbar occupies the natural
// label position, try the other edge and then the free edges of the controls.
fn label_position(
    area: Rect,
    preferred: Rect,
    alternate: Rect,
    avoid: [Option<Rect>; 3],
    gap: i32,
) -> Option<Rect> {
    let blocks = avoid.into_iter().flatten();
    let edges = blocks.clone().flat_map(|r| {
        [
            preferred.shifted(0, r.top - gap - preferred.bottom),
            preferred.shifted(0, r.bottom + gap - preferred.top),
        ]
    });
    [preferred, alternate]
        .into_iter()
        .chain(edges)
        .map(|r| r.fit(area))
        .find(|r| {
            blocks
                .clone()
                .all(|b| b.expand(gap).intersect(*r).is_none())
        })
}

pub(super) fn paint(editor: &Editor, display: Display, c: &Canvas) -> WinResult<()> {
    let model = &editor.model;
    let scale = display.ui_scale();
    let px = |n: f32| (n * scale).round() as i32;
    let region = model
        .region()
        .map(|r| model.view.rect(r))
        .unwrap_or_else(|| model.snap());
    let mut active = region;
    let clean = model.doc.is_some() && !editor.show_bar && editor.error.is_none() && !editor.busy;
    if let Some(mut scene) = model.preview() {
        // Hide only the working copy. Esc must leave the original text intact.
        if let Some(i) = editor.text.as_ref().and_then(|t| t.index) {
            scene.marks.remove(i);
        }
        // Keep covered content protected in the dimmed area while reframing.
        // Include all solid masks so a mosaic never samples a redacted pixel.
        // The normal pass below still clips and samples exactly like export.
        let masks = scene
            .marks
            .iter()
            .filter(|m| matches!(m.shape, Shape::Redact | Shape::Mosaic));
        if masks
            .clone()
            .any(|m| m.bounds().intersect(scene.rect) != Some(m.bounds()))
        {
            let background = Scene {
                rect: model.bounds,
                marks: masks.cloned().collect(),
            };
            c.scene(&background, &editor.tiles, model.view)?;
        }
        c.scene(&scene, &editor.tiles, model.view)?;
        if !clean
            && editor.text.is_none()
            && let Some(i) = model.selected
            && let Some(m) = scene.marks.get(i)
        {
            let b = model.view.rect(m.bounds()).expand(px(6.));
            if model.tool == Tool::Select {
                c.outline(b, 1.2 * scale, 0x497d76);
            }
            for (p, grip) in b.grips() {
                if grip.0 != 0 && grip.1 != 0 {
                    c.circle(p, 3.1 * scale, 0x21423c);
                    c.circle(p, 2.1 * scale, MINT);
                }
            }
        }
        active = model.view.rect(scene.rect);
    }
    shade(c, active);
    if clean {
        return Ok(());
    }
    c.outline(active.expand(1), 2. * scale, BLACK);
    c.outline(active, 1.6 * scale, MINT);
    if let Some(input) = &editor.text {
        c.rounded(input.bounds.expand(px(2.)), px(8.), MINT);
    }
    if model.doc.is_some() && editor.text.is_none() && !model.dragging() && !editor.busy {
        let handles = if model.tool == Tool::Select {
            active
        } else {
            active.expand(px(3.))
        };
        for (p, _) in handles.grips() {
            c.circle(p, 4.5 * scale, BLACK);
            c.circle(p, 3.5 * scale, MINT);
        }
    }
    if display == editor.host {
        let [main, props] = editor.bar.bounds();
        let input = editor.text.as_ref().map(|t| t.bounds);
        let mut help = None;
        let focused = (!editor.busy && editor.error.is_none() && editor.text.is_none())
            .then(|| editor.bar.focused_tip())
            .flatten();
        let text = focused.as_deref().unwrap_or_else(|| hint(editor));
        if (!model.dragging() || editor.error.is_some()) && !text.is_empty() {
            let width = (text
                .chars()
                .map(|ch| if ch.is_ascii() { 7.7 } else { 14. })
                .sum::<f32>()
                + 40.)
                * scale;
            let w = (width.ceil() as i32).min(c.bounds.width() - px(12.)).max(1);
            let height = px(36.);
            let top = Rect::at(
                Point::new(c.bounds.center().x - w / 2, c.bounds.top + px(18.)),
                w,
                height,
            );
            let bottom = top.shifted(0, c.bounds.bottom - px(18.) - top.bottom);
            let (first, other) = if active.top < c.bounds.top + px(65.)
                && active.bottom < c.bounds.bottom - px(170.)
            {
                (bottom, top)
            } else {
                (top, bottom)
            };
            let badge = label_position(c.bounds, first, other, [main, props, input], px(6.))
                .unwrap_or(first);
            help = Some(badge);
            c.rounded(badge, px(12.), BLACK);
            let font = px(13.)
                .min((13. * scale * w as f32 / width).floor() as i32)
                .max(px(9.));
            c.text(
                text,
                badge,
                font,
                if editor.error.is_some() {
                    0xffb296
                } else {
                    WHITE
                },
                true,
            )?;
        }
        if input.is_none() {
            let r = model.region().unwrap_or(active);
            let dimensions = format!("{} × {} px", r.width(), r.height());
            let chip = 18. + 7. * dimensions.len() as f32;
            let above = Rect::at(active.start().shift(0, -px(32.)), px(chip), px(24.));
            let below = above.shifted(0, active.bottom + px(8.) - above.top);
            if let Some(label) = label_position(
                c.bounds.expand(-px(6.)),
                above,
                below,
                [main, props, help],
                px(5.),
            ) {
                c.rounded(label, px(7.), BLACK);
                c.text(&dimensions, label, px(12.), WHITE, true)?;
            }
        }
    }
    if c.bounds.contains(model.pointer) && model.doc.is_none() {
        lens(c, model.pointer, scale, &editor.tiles)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions_clear_both_toolbars_and_the_keyboard_hint() {
        let area = Rect::new(-960, -140, 0, 500);
        let above = Rect::new(-720, 154, -600, 178);
        let below = Rect::new(-720, 494, -600, 518);
        let main = Rect::new(-790, 122, -140, 180);
        let props = Rect::new(-790, 68, -280, 114);
        let hint = Rect::new(-740, 460, -220, 496);
        let blocks = [Some(main), Some(props), Some(hint)];
        assert_eq!(
            label_position(area, above, below, [None; 3], 5),
            Some(above)
        );
        let label = label_position(area, above, below, blocks, 5).unwrap();
        assert_eq!(label.intersect(area), Some(label));
        for r in blocks.into_iter().flatten() {
            assert!(r.expand(5).intersect(label).is_none());
        }
    }
}
