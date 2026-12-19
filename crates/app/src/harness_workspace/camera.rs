//! The Harness canvas camera: zoom and pan over the wiring and the layout canvas, as the
//! Schematic canvas has them. The canvas is drawn at Fit on its own layer and the camera moves
//! that layer, so every canvas control keeps its place under the pointer at any zoom.
// shortcut: the layer is scaled after text is rasterised, so text softens above 100 % zoom; draw the canvases at the camera scale if that shows.
use egui::{Pos2, Rect, Ui, Vec2, emath::TSTransform};
use uuid::Uuid;

/// The zoom range, as a factor of Fit.
pub(super) const RANGE: std::ops::RangeInclusive<f32> = 0.25..=4.0;

/// Where one canvas looks: `zoom` times Fit about the middle of its view, moved by `pan` points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Camera {
    pub(super) zoom: f32,
    pub(super) pan: Vec2,
}

impl Default for Camera {
    fn default() -> Self {
        Self { zoom: 1.0, pan: Vec2::ZERO }
    }
}

/// A camera move asked for by a command, a key or the Browser, applied on the next paint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Navigate {
    /// Show the whole drawing.
    Fit,
    /// Zoom to this factor of Fit about the middle of the view.
    Zoom(f32),
    /// Fill the view with the selected item.
    Selection,
    /// Bring this item to the middle of a zoomed or panned view.
    Reveal(Uuid),
}

/// The part of the canvas the drawing is framed in: what the cards left clear when the drawing
/// was last fitted. The cards float over the canvas, as on the Schematic canvas, so a card that
/// opens, moves, docks or folds leaves the drawing where it is. Fit, a new canvas size and a
/// Wires card the pane itself moves frame the drawing again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frame {
    canvas: Rect,
    /// The top of the Wires card while the pane places it.
    wires_top: Option<f32>,
    pub(super) clear: Rect,
    /// Whether the cards were still finding their size when the frame was taken.
    pub(super) settling: bool,
}

impl Frame {
    /// The frame to draw in: `held` while it is of this `canvas` and this pane-placed Wires card
    /// (`wires_top`, None once the user moved the card), else `clear`, the canvas the cards
    /// leave clear now. A new frame follows `clear` until it is the same in two paints.
    pub(super) fn of(held: Option<Self>, canvas: Rect, wires_top: Option<f32>, clear: Rect) -> Self {
        match held {
            Some(frame) if frame.canvas == canvas && (wires_top.is_none() || frame.wires_top == wires_top) => {
                if frame.settling {
                    Self { clear, settling: frame.clear != clear, ..frame }
                } else {
                    frame
                }
            }
            _ => Self { canvas, wires_top, clear, settling: true },
        }
    }
}

impl Camera {
    /// The map from canvas points to window points for the canvas shown in `view`.
    pub(super) fn to_global(self, view: Rect) -> TSTransform {
        TSTransform::new(view.center().to_vec2() * (1.0 - self.zoom) + self.pan, self.zoom)
    }

    /// Whether the camera shows the drawing as laid out, with no zoom and no pan.
    pub(super) fn fits(self) -> bool {
        self == Self::default()
    }

    /// Zoom to `zoom` times Fit, keeping the middle of the view in place.
    pub(super) fn set_zoom(&mut self, zoom: f32) {
        let zoom = snapped(zoom);
        self.pan *= zoom / self.zoom;
        self.zoom = zoom;
    }

    /// Zoom to `zoom` times Fit, keeping the canvas point under the window point `anchor` in place.
    pub(super) fn zoom_about(&mut self, view: Rect, anchor: Pos2, zoom: f32) {
        let held = self.to_global(view).inverse() * anchor;
        self.zoom = snapped(zoom);
        self.pan += anchor - self.to_global(view) * held;
    }

    /// Bring the canvas point `at` to the middle of `view`.
    pub(super) fn center_on(&mut self, view: Rect, at: Pos2) {
        self.pan = Vec2::ZERO;
        self.pan = view.center() - self.to_global(view) * at;
    }

    /// Fill `view` with the canvas rect `item`, with room around it.
    pub(super) fn frame(&mut self, view: Rect, item: Rect) {
        let room = item.size() + Vec2::splat(96.0);
        self.zoom = snapped((view.width() / room.x).min(view.height() / room.y));
        self.center_on(view, item.center());
    }

    /// The zoom and pan, for `app.inspect_editor`.
    pub(super) fn inspect(self) -> serde_json::Value {
        let rounded = |value: f32, digits: f64| (f64::from(value) * digits).round() / digits + 0.0;
        serde_json::json!({"zoom": rounded(self.zoom, 1e4), "pan": [rounded(self.pan.x, 1e2), rounded(self.pan.y, 1e2)]})
    }
}

/// `zoom` inside [`RANGE`], and exactly Fit when it is within a rounding step of it.
fn snapped(zoom: f32) -> f32 {
    let zoom = if zoom.is_finite() { zoom.clamp(*RANGE.start(), *RANGE.end()) } else { 1.0 };
    if (zoom - 1.0).abs() < 1e-3 { 1.0 } else { zoom }
}

/// A window point as a point of `ui`'s layer: the canvas layer is zoomed and panned.
pub(super) fn local(ui: &Ui, at: Option<Pos2>) -> Option<Pos2> {
    let at = at?;
    Some(ui.ctx().layer_transform_from_global(ui.layer_id()).map_or(at, |from_global| from_global * at))
}

/// The key of the item boxes the canvas on `ui`'s layer drew last.
fn drawn_key(layer: egui::LayerId) -> egui::Id {
    layer.id.with("harness_drawn_items")
}

/// Keep the canvas box of each item (plug, wire, cable, splice, node, segment) this frame drew
/// on `ui`'s layer, for Zoom to selection and the Browser.
pub(super) fn remember(ui: &Ui, drawn: Vec<(Uuid, Rect)>) {
    ui.data_mut(|data| data.insert_temp(drawn_key(ui.layer_id()), drawn));
}

/// The canvas box of `item` as last drawn on `layer`.
pub(super) fn drawn(ctx: &egui::Context, layer: egui::LayerId, item: Uuid) -> Option<Rect> {
    ctx.data(|data| data.get_temp::<Vec<(Uuid, Rect)>>(drawn_key(layer)))?.into_iter().find(|(id, _)| *id == item).map(|(_, rect)| rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn zoom_keeps_the_anchor_and_fit_is_the_identity() {
        let view = Rect::from_min_size(pos2(100.0, 50.0), vec2(400.0, 300.0));
        let mut camera = Camera::default();
        assert_eq!(camera.to_global(view) * pos2(7.0, 9.0), pos2(7.0, 9.0));
        let anchor = pos2(180.0, 120.0);
        camera.zoom_about(view, anchor, 2.0);
        assert_eq!(camera.zoom, 2.0);
        assert!((camera.to_global(view) * anchor - anchor).length() < 1e-3, "the point under the pointer stays");
        camera.set_zoom(1.0);
        camera.set_zoom(1.25);
        camera.set_zoom(1.25 * 1.25);
        camera.center_on(view, pos2(400.0, 60.0));
        assert!((camera.to_global(view) * pos2(400.0, 60.0) - view.center()).length() < 1e-3);
        camera.set_zoom(100.0);
        assert_eq!(camera.zoom, *RANGE.end());
        camera.frame(view, Rect::from_min_size(pos2(0.0, 0.0), vec2(104.0, 54.0)));
        assert_eq!(camera.zoom, 2.0, "the item and its margin fill the view");
        assert!(!camera.fits() && Camera::default().fits());
    }

    #[test]
    fn frame_follows_the_canvas_and_not_the_cards() {
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0));
        let clear = Rect::from_min_size(pos2(260.0, 0.0), vec2(740.0, 600.0));
        let first = Frame::of(None, canvas, Some(600.0), clear);
        assert!(first.settling && first.clear == clear);
        let settled = Frame::of(Some(first), canvas, Some(600.0), clear);
        assert!(!settled.settling);
        // A card that moves changes what is clear: the frame stays, also once the Wires card is the user's.
        let moved = Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 800.0));
        assert_eq!(Frame::of(Some(settled), canvas, Some(600.0), moved), settled);
        assert_eq!(Frame::of(Some(settled), canvas, None, moved), settled);
        // A new canvas size or a Wires card the pane moved frames the drawing again.
        let wider = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        assert_eq!(Frame::of(Some(settled), wider, Some(600.0), moved).clear, moved);
        assert_eq!(Frame::of(Some(settled), canvas, Some(520.0), moved).clear, moved);
    }
}
