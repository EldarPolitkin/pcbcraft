//! Outputs > Drawings: every drawing output shows as a picture, a thumbnail in the strip and the
//! pages of the chosen drawing at full width, painted from the strokes of the exported pages.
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

#[test]
fn every_drawing_output_shows_a_thumbnail_and_a_large_preview_picture() {
    let mut h = lookalike_layout();
    harness_edit(&mut h, "harness.dress", json!({"segment":"N1-N2","label":{"text":"ANT","at_um":150_000}}));
    h.run();
    assert!(handles(&mut h, "harness.outputs.thumb.").is_empty(), "the thumbnails belong to the Outputs tab");
    live_click(&mut h, "tab:Outputs");
    h.run();
    let drawings = ["wiring_pdf", "layout_pdf", "formboard", "labels"];
    let thumbs: Vec<String> = drawings.iter().map(|kind| format!("harness.outputs.thumb.{kind}")).collect();
    let mut listed = handles(&mut h, "harness.outputs.thumb.");
    listed.sort();
    let mut wanted = thumbs.clone();
    wanted.sort();
    assert_eq!(listed, wanted, "one thumbnail per drawing");
    // With no drawing chosen the canvas stays, under the strip.
    assert!(!handles(&mut h, "harness.layout.node.").is_empty(), "the canvas shows until a drawing is chosen");
    for (kind, thumb) in drawings.into_iter().zip(&thumbs) {
        let small = rect_of(&mut h, thumb);
        let in_thumb = strokes_in(&h, small);
        // One label is a sparse sheet: a few strokes still make its picture.
        assert!(in_thumb >= 4, "{kind}: the thumbnail is a picture of the drawing, {in_thumb} strokes in {small:?}");
        // A click on the thumbnail shows the drawing large, as its ribbon button does.
        live_click(&mut h, thumb);
        h.run();
        let shown = crate::window_commands::inspect_editor(h.state()).to_string();
        assert!(shown.contains(&format!(r#""output":"{kind}""#)), "{shown}");
        let page = rect_of(&mut h, &format!("harness.{kind}.preview.page.0"));
        assert!(page.width() > 3.0 * small.width(), "{kind}: the preview {page:?} is larger than the thumbnail {small:?}");
        let in_page = strokes_in(&h, page);
        assert!(in_page > in_thumb, "{kind}: the large preview draws the fine strokes too ({in_page} against {in_thumb})");
        assert_eq!(handles(&mut h, "harness.outputs.thumb.").len(), 4, "the strip stays beside the preview");
        // The pages are the exported ones.
        let pages = command(&mut h, "harness.export", json!({"harness":"Cable A","kind":kind,"format":"pdf"})).unwrap()["pages"].as_u64().unwrap();
        // A picture per exported page: the pages below the fold are in the tree, named by number.
        assert!(h.query_by_label_contains(&format!(" page {pages}")).is_some(), "{kind}: page {pages} of {pages}");
        assert!(h.query_by_label_contains(&format!(" page {}", pages + 1)).is_none(), "{kind}: no page past {pages}");
        live_click(&mut h, thumb);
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
