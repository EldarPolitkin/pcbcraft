//! Outputs > Drawings: the chosen drawing shows one page at a time, whole and fitted to the preview
//! area, painted from the strokes of the exported pages.
use super::{
    assembly_export::{command, live_click},
    harness_workspace::{handles, harness_edit, lookalike_layout, rect_of},
    *,
};

/// How many strokes are painted for `rect`: the lines and filled paths of a drawing clipped to it.
/// A large page reaches past the window, so its strokes count by where they are clipped.
fn strokes_in(h: &Harness<'_, PcbApp>, rect: egui::Rect) -> usize {
    h.output()
        .shapes
        .iter()
        .filter(|clipped| matches!(clipped.shape, egui::Shape::Path(_)) && rect.expand(2.0).contains_rect(clipped.clip_rect))
        .count()
}

/// The shown page of drawing `kind` is page `number` alone, whole inside the preview area: aspect
/// kept, one side filling the area within 2 points, centred, with no scroll bar and no other page.
fn fitted(h: &mut Harness<'_, PcbApp>, kind: &str, number: u64) -> egui::Rect {
    let area = rect_of(h, &format!("harness.{kind}.preview.area"));
    assert_eq!(handles(h, &format!("harness.{kind}.preview.page.")), [format!("harness.{kind}.preview.page.{number}")], "{kind}: one page shows");
    let page = rect_of(h, &format!("harness.{kind}.preview.page.{number}"));
    let window = h.ctx.content_rect();
    assert!(window.contains_rect(area), "{kind}: the preview area {area:?} is inside the window {window:?}");
    assert!(area.expand(0.5).contains_rect(page), "{kind}: the page {page:?} is inside the preview area {area:?}");
    let fills = (area.width() - page.width()).abs() <= 2.0 || (area.height() - page.height()).abs() <= 2.0;
    assert!(fills, "{kind}: one side of the page {page:?} fills the preview area {area:?}");
    assert!((page.center() - area.center()).length() <= 1.0, "{kind}: the page {page:?} is centred in {area:?}");
    let bars = h.query_all_by_role(egui::accesskit::Role::ScrollBar).filter(|bar| bar.rect().intersects(area)).count();
    assert_eq!(bars, 0, "{kind}: the preview has no scroll bar");
    page
}

#[test]
fn a_drawing_preview_shows_one_whole_page_fitted_to_the_preview_area() {
    let mut h = lookalike_layout();
    harness_edit(&mut h, "harness.dress", json!({"segment":"N1-N2","label":{"text":"ANT","at_um":150_000}}));
    h.run();
    live_click(&mut h, "tab:Outputs");
    h.run();
    assert!(handles(&mut h, "harness.outputs.thumb.").is_empty(), "the Outputs tab has no small previews");
    assert!(!handles(&mut h, "harness.layout.node.").is_empty(), "the canvas shows until a drawing is chosen");
    for (kind, button) in [("wiring_pdf", "Wiring"), ("layout_pdf", "Layout"), ("formboard", "Formboard"), ("labels", "Labels")] {
        live_click(&mut h, &format!("toolbar:Drawings:{button}"));
        h.run();
        let shown = crate::window_commands::inspect_editor(h.state()).to_string();
        assert!(shown.contains(&format!(r#""output":"{kind}""#)), "{shown}");
        // The page fits again when the window changes size.
        let mut sizes = Vec::new();
        for size in [egui::vec2(900.0, 640.0), egui::vec2(1400.0, 1000.0)] {
            h.set_size(size);
            h.run();
            let page = fitted(&mut h, kind, 0);
            sizes.push(page.size());
        }
        // The label sheet is upright and the others lie on their side: each keeps its own paper.
        let (small, large) = (sizes[0], sizes[1]);
        assert!((small.x / small.y - large.x / large.y).abs() < 0.01, "{kind}: the page keeps the proportions of its paper, {sizes:?}");
        assert!(large.x > small.x + 50.0, "{kind}: a larger window shows a larger page, {sizes:?}");
        let page = fitted(&mut h, kind, 0);
        // One label is a sparse sheet: a few strokes still make its picture.
        assert!(strokes_in(&h, page) >= 4, "{kind}: the page is a picture of the drawing");
        assert!(handles(&mut h, "harness.outputs.thumb.").is_empty(), "{kind}: no small preview beside the large one");
        // The page buttons reach every exported page, one at a time.
        let pages = command(&mut h, "harness.export", json!({"harness":"Cable A","kind":kind,"format":"pdf"})).unwrap()["pages"].as_u64().unwrap();
        let enabled = |h: &mut Harness<'_, PcbApp>, name: &str| {
            let found = command(h, "ui.handles", json!({"window":0,"prefix":name})).unwrap();
            found["handles"].as_array().unwrap().iter().any(|item| item["name"] == name && item["enabled"] == true)
        };
        let (previous, next) = (format!("harness.{kind}.preview.previous"), format!("harness.{kind}.preview.next"));
        assert!(!enabled(&mut h, &previous), "{kind}: the first page has no previous page");
        for number in 1..pages {
            live_click(&mut h, &next);
            h.run();
            fitted(&mut h, kind, number);
            assert!(h.query_by_label_contains(&format!(" page {}", number + 1)).is_some(), "{kind}: page {} of {pages}", number + 1);
        }
        assert!(!enabled(&mut h, &next), "{kind}: page {pages} is the last");
        if pages > 1 {
            live_click(&mut h, &previous);
            h.run();
            fitted(&mut h, kind, pages - 2);
        }
        // The ribbon button closes the drawing; the next one opens on its first page.
        live_click(&mut h, &format!("toolbar:Drawings:{button}"));
        h.run();
    }
}

#[test]
fn a_drawing_preview_follows_an_edit() {
    let mut h = lookalike_layout();
    live_click(&mut h, "tab:Outputs");
    live_click(&mut h, "toolbar:Drawings:Labels");
    h.run();
    let page = rect_of(&mut h, "harness.labels.preview.page.0").intersect(h.ctx.content_rect());
    let before = strokes_in(&h, page);
    harness_edit(&mut h, "harness.dress", json!({"segment":"N1-N2","label":{"text":"ANT","at_um":150_000}}));
    h.run();
    let page = rect_of(&mut h, "harness.labels.preview.page.0").intersect(h.ctx.content_rect());
    assert!(strokes_in(&h, page) > before, "the new label is on the sheet");
}
