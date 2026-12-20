//! The mating face of a connector on screen: one fit and one painter for the card picture, the
//! layout picture, the pinout card and the catalog preview. A face grows past its box until
//! every cavity number is readable inside its own cavity, so no number is cut or lost.
use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke, Vec2, vec2};
use pcbcraft_engine::harness::config::{Drawing, FaceCavity};

/// The smallest cavity number painted, in points: readable at default zoom.
pub(crate) const PIN_FONT: f32 = 8.0;

/// The side of the square a cavity needs to hold the longest cavity name of `drawing` at the
/// smallest size.
pub(crate) fn label_side(painter: &Painter, drawing: &Drawing) -> f32 {
    let widest =
        |cavity: &FaceCavity| painter.layout_no_wrap(cavity.name.clone(), FontId::monospace(PIN_FONT), Color32::PLACEHOLDER).size().max_elem();
    drawing.cavities.iter().map(widest).fold(PIN_FONT, f32::max) + 2.0
}

/// A face fitted to the screen. Every length it holds is linear in the scale, so a face fitted
/// again into its own size keeps that size.
pub(crate) struct Fit {
    /// Points per micrometre.
    scale: f32,
    /// The size of the whole picture: the outline and every cavity circle.
    pub(crate) size: Vec2,
    /// The top-left corner of the picture, in micrometres.
    low: [f32; 2],
    /// The room around a cavity centre, in micrometres: half the gap to its nearest neighbour.
    reach: f32,
    /// The least cavity diameter, in points.
    side: f32,
}

/// Fit `drawing` into a box `width` wide and `height` tall when its numbers stay readable there,
/// else at the smallest scale that keeps each number (`side` from [`label_side`]) in its cavity.
pub(crate) fn fit(drawing: &Drawing, side: f32, width: f32, height: f32) -> Fit {
    let centres: Vec<[f32; 2]> = drawing.cavities.iter().map(|cavity| cavity.at_um.map(|um| um as f32)).collect();
    let apart = |a: &[f32; 2], b: &[f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let gap = centres.iter().enumerate().flat_map(|(index, a)| centres[index + 1..].iter().map(move |b| apart(a, b))).fold(f32::MAX, f32::min);
    // One cavity (or cavities drawn on one spot) has no neighbour: its own size is its room.
    let widest = drawing.cavities.iter().map(|cavity| cavity.d_um).max().unwrap_or(0) as f32;
    let reach = if gap > 0.0 && gap < f32::MAX { gap / 2.0 } else { (widest / 2.0).max(1.0) };
    let bound = |axis: usize| {
        let outline = drawing.outline_um.iter().map(|point| point[axis] as f32);
        let around = centres.iter().flat_map(|centre| [centre[axis] - reach, centre[axis] + reach]);
        outline.chain(around).fold((f32::MAX, f32::MIN), |(low, high), value| (low.min(value), high.max(value)))
    };
    let ((left, right), (top, bottom)) = (bound(0), bound(1));
    let span = vec2((right - left).max(1.0), (bottom - top).max(1.0));
    let readable = if centres.is_empty() { 0.0 } else { (side / 2.0 + 1.0) / reach };
    let scale = (width / span.x).min(height / span.y).max(readable);
    Fit { scale, size: span * scale, low: [left, top], reach, side }
}

impl Fit {
    /// The screen point of `point` (micrometres) in a picture whose top-left corner is `origin`.
    fn at(&self, origin: Pos2, point: [i64; 2]) -> Pos2 {
        origin + vec2(point[0] as f32 - self.low[0], point[1] as f32 - self.low[1]) * self.scale
    }

    /// The radius of a cavity `d_um` across: to scale, never under its number, clear of its neighbour.
    fn radius(&self, d_um: i64) -> f32 {
        (d_um as f32 * self.scale / 2.0).min(self.reach * self.scale - 1.0).max(self.side / 2.0)
    }
}

/// Paint `drawing` with its top-left corner at `origin`: the outline, then a circle per cavity
/// with its name inside, in the fill and ring `style` gives it. Returns the square around each
/// cavity, in the order of the drawing.
pub(crate) fn paint(painter: &Painter, origin: Pos2, fit: &Fit, drawing: &Drawing, style: impl Fn(&FaceCavity) -> (Color32, Stroke)) -> Vec<Rect> {
    let t = pcbcraft_chrome::Tokens::get();
    let outline: Vec<Pos2> = drawing.outline_um.iter().map(|point| fit.at(origin, *point)).collect();
    painter.add(egui::Shape::closed_line(outline, Stroke::new(1.5, t.text_dim)));
    let cavity = |face: &FaceCavity| {
        let (center, radius) = (fit.at(origin, face.at_um), fit.radius(face.d_um));
        let (fill, ring) = style(face);
        painter.circle(center, radius, fill, ring);
        let ink = pcbcraft_chrome::theme::harness::pin_ink(fill);
        // The usual small size where the cavity has room for it, else as large as fits.
        let mut font = super::style::mono_small();
        let usual = painter.layout_no_wrap(face.name.clone(), font.clone(), ink).size();
        let room = radius * 2.0 - 2.0;
        font.size = (font.size * (room / usual.x).min(room / usual.y).min(1.0)).max(PIN_FONT);
        painter.text(center, egui::Align2::CENTER_CENTER, &face.name, font, ink);
        Rect::from_center_size(center, Vec2::splat(radius * 2.0))
    };
    drawing.cavities.iter().map(cavity).collect()
}
