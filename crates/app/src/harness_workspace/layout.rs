//! The layout canvas of the Layout tab: the harness as a tree of nodes joined by segments. A node
//! where a plug or a splice sits shows its designator; each segment shows its typed length and
//! tolerance. The selected wire's path is highlighted. Node positions are only where the drawing
//! puts them; the lengths are the true ones. A segment's stroke follows its bundle diameter;
//! coverings show as bands over their range, clips as bars across the segment and segment labels
//! as flags. A click on a segment reports the point clicked, and a drag along one the range
//! dragged, for the Dress tools. Nodes publish `harness.layout.node.<name>` and the background
//! `harness.layout.canvas`.
use super::Action;
use egui::{Pos2, Rect, Sense, Stroke, Ui, vec2};
use pcbcraft_engine::harness::{
    Harness,
    model::{Length, NodeAt},
};
use uuid::Uuid;

const MARGIN: f32 = 60.0;
/// The radius of a node dot, in points.
const NODE: f32 = 7.0;
/// The drawing scale when the nodes span no distance, in points per micrometre (0.5 per mm).
const DEFAULT_SCALE: f32 = 0.000_5;

/// The mapping between drawing micrometres and screen points: nodes fit `area`.
struct View {
    center: [f32; 2],
    scale: f32,
    origin: Pos2,
}

impl View {
    /// Fit the node positions of `harness` into `area`.
    fn fit(harness: &Harness, area: Rect) -> Self {
        let xs = harness.nodes.iter().map(|node| node.position[0] as f32);
        let ys = harness.nodes.iter().map(|node| node.position[1] as f32);
        let (min_x, max_x) = xs.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
        let (min_y, max_y) = ys.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), y| (a.min(y), b.max(y)));
        if !min_x.is_finite() {
            return Self { center: [0.0, 0.0], scale: DEFAULT_SCALE, origin: area.center() };
        }
        let (width, height) = (max_x - min_x, max_y - min_y);
        let fits = |span: f32, room: f32| if span > 0.0 { (room - 2.0 * MARGIN).max(1.0) / span } else { f32::INFINITY };
        let scale = fits(width, area.width()).min(fits(height, area.height()));
        let scale = if scale.is_finite() { scale } else { DEFAULT_SCALE };
        Self { center: [(min_x + max_x) / 2.0, (min_y + max_y) / 2.0], scale, origin: area.center() }
    }

    /// The screen point of a drawing position.
    fn screen(&self, position: [i64; 2]) -> Pos2 {
        self.origin + vec2((position[0] as f32 - self.center[0]) * self.scale, (position[1] as f32 - self.center[1]) * self.scale)
    }

    /// The drawing position of a screen point, rounded to the millimetre.
    fn drawing(&self, point: Pos2) -> [i64; 2] {
        let to_um = |offset: f32, center: f32| ((offset / self.scale + center) / 1000.0).round() as i64 * 1000;
        [to_um(point.x - self.origin.x, self.center[0]), to_um(point.y - self.origin.y, self.center[1])]
    }
}

/// A length in whole millimetres, such as `300 mm`.
pub(super) fn mm(um: i64) -> String {
    format!("{} mm", (um as f64 / 1000.0).round())
}

/// A length with its tolerance, such as `900 mm +5/-2 mm`; no tolerance part when both are zero.
pub(super) fn with_tolerance(length: &Length) -> String {
    if length.plus_um == 0 && length.minus_um == 0 {
        return mm(length.nominal_um);
    }
    let whole = |um: i64| (um as f64 / 1000.0).round();
    format!("{} +{}/-{} mm", mm(length.nominal_um), whole(length.plus_um), whole(length.minus_um))
}

/// How close to a segment, in points, a click or a drag start must be to act on it.
const REACH: f32 = 12.0;

/// The segment nearest to screen point `point` within [`REACH`]: its name and where along it the
/// point falls, as a fraction from its `from` node.
fn nearest(harness: &Harness, view: &View, point: Pos2) -> Option<(String, f32)> {
    let at = |id: Uuid| harness.nodes.iter().find(|node| node.id == id).map(|node| view.screen(node.position));
    harness
        .segments
        .iter()
        .filter_map(|segment| {
            let (a, b) = (at(segment.from)?, at(segment.to)?);
            let fraction = along(a, b, point);
            let distance = (a + (b - a) * fraction).distance(point);
            (distance <= REACH).then(|| (distance, harness.segment_name(segment), fraction))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, name, fraction)| (name, fraction))
}

/// Where `point` projects onto the line from `a` to `b`, as a fraction clamped to 0-1.
fn along(a: Pos2, b: Pos2, point: Pos2) -> f32 {
    let span = b - a;
    let length = span.length_sq();
    if length <= f32::EPSILON { 0.0 } else { ((point - a).dot(span) / length).clamp(0.0, 1.0) }
}

/// The stroke width of a segment with bundle diameter `bundle_um`: 4 points bare, growing with
/// the bundle up to 16.
fn stroke_width(bundle_um: i64) -> f32 {
    if bundle_um <= 0 { 4.0 } else { (3.0 + bundle_um as f32 / 1000.0 * 2.0).clamp(4.0, 16.0) }
}

/// Paint the layout of `harness` in `area` and return the person's click, if any. `chosen` is the
/// selection (a selected wire's path is highlighted); `pending` is the first node of a segment.
pub(super) fn show(ui: &mut Ui, harness: &Harness, area: Rect, chosen: &[Uuid], pending: Option<&str>) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let background = ui.interact(area, ui.scope_id().with("harness_layout"), Sense::click_and_drag());
    pcbcraft_chrome::automation::publish(ui, &background, "harness.layout.canvas");
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 4.0, t.canvas);
    if harness.nodes.is_empty() {
        painter.text(
            area.center() + vec2(0.0, 24.0),
            egui::Align2::CENTER_CENTER,
            "Add nodes with Layout > Topology > Node, then join them with Segment",
            egui::FontId::proportional(14.0),
            t.text_dim,
        );
    }
    let view = View::fit(harness, area);
    let at = |id: Uuid| harness.nodes.iter().find(|node| node.id == id).map(|node| view.screen(node.position));
    let path: Vec<Uuid> = harness.wires.iter().filter(|wire| chosen.contains(&wire.id)).flat_map(|wire| wire.path.iter().copied()).collect();
    let covering = egui::Color32::from_rgba_unmultiplied(t.accent.r(), t.accent.g(), t.accent.b(), 110);
    for segment in &harness.segments {
        let (Some(a), Some(b)) = (at(segment.from), at(segment.to)) else { continue };
        let on_path = path.contains(&segment.id);
        let width = stroke_width(pcbcraft_engine::harness::geometry::segment_bundle_um(harness, segment.id));
        painter.line_segment([a, b], Stroke::new(if on_path { width + 3.0 } else { width }, if on_path { t.accent } else { t.text_dim }));
        let point = |um: i64| a + (b - a) * (um as f32 / segment.length.nominal_um.max(1) as f32).clamp(0.0, 1.0);
        for band in &segment.coverings {
            painter.line_segment([point(band.start_um), point(band.end_um)], Stroke::new(width + 8.0, covering));
        }
        // The length tag goes under the dress marks, so a clip or label at mid-segment stays readable.
        let label = with_tolerance(&segment.length);
        let galley = painter.layout_no_wrap(label, egui::FontId::proportional(12.0), t.text);
        let middle = a + (b - a) / 2.0;
        let rect = Rect::from_center_size(middle - vec2(0.0, galley.size().y / 2.0 + 6.0), galley.size() + vec2(8.0, 4.0));
        painter.rect_filled(rect, 3.0, t.panel);
        painter.galley(rect.min + vec2(4.0, 2.0), galley, t.text);
        let across = (b - a).normalized().rot90();
        for clip in harness.clips.iter().filter(|clip| clip.segment == segment.id) {
            let at = point(clip.at_um);
            painter.line_segment([at - across * (width + 7.0), at + across * (width + 7.0)], Stroke::new(3.0, t.text));
            // The length tag sits above the segment, so the clip name goes on the lower side.
            let below = if across.y < 0.0 { -across } else { across };
            let galley = painter.layout_no_wrap(clip.designator.clone(), egui::FontId::proportional(11.0), t.text);
            let name = Rect::from_center_size(at + below * (width + 16.0), galley.size() + vec2(6.0, 2.0));
            painter.rect_filled(name, 2.0, t.panel);
            painter.galley(name.min + vec2(3.0, 1.0), galley, t.text);
        }
        for label in &harness.labels {
            let pcbcraft_engine::harness::model::LabelOn::Segment(on, um) = label.on else { continue };
            if on != segment.id {
                continue;
            }
            let at = point(um);
            let tip = at - across * (width + 16.0);
            painter.line_segment([at, tip], Stroke::new(1.0, t.text));
            let galley = painter.layout_no_wrap(format!("{} {}", label.designator, label.text), egui::FontId::proportional(11.0), t.text);
            let flag = Rect::from_min_size(tip - vec2(0.0, galley.size().y + 4.0), galley.size() + vec2(8.0, 4.0));
            painter.rect_filled(flag, 2.0, t.accent_soft);
            painter.galley(flag.min + vec2(4.0, 2.0), galley, t.text);
        }
    }
    let mut action = None;
    for node in &harness.nodes {
        let point = view.screen(node.position);
        let what = match node.at {
            Some(NodeAt::Plug(id)) => harness.plugs.iter().find(|plug| plug.id == id).map(|plug| plug.designator.as_str()),
            Some(NodeAt::Splice(id)) => harness.splices.iter().find(|splice| splice.id == id).map(|splice| splice.designator.as_str()),
            _ => None,
        };
        let marked = pending == Some(node.name.as_str());
        let hit = Rect::from_center_size(point, vec2(NODE * 3.0, NODE * 3.0));
        let response = ui.interact(hit, ui.scope_id().with(("harness_node", node.id)), Sense::click());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.layout.node.{}", node.name));
        let ring = if marked || response.hovered() { t.accent } else { t.text_dim };
        if what.is_some() {
            painter.rect_filled(Rect::from_center_size(point, vec2(NODE * 2.0, NODE * 2.0)), 2.0, t.text);
        } else {
            painter.circle_filled(point, NODE, t.panel);
        }
        painter.circle_stroke(point, NODE + 2.0, Stroke::new(if marked { 2.5 } else { 1.5 }, ring));
        let caption = match what {
            Some(designator) => format!("{}  {designator}", node.name),
            None => node.name.clone(),
        };
        painter.text(point + vec2(0.0, NODE + 5.0), egui::Align2::CENTER_TOP, caption, egui::FontId::proportional(12.0), t.text);
        if response.clicked() {
            action = Some(Action::Node(node.name.clone()));
        }
    }
    if action.is_none()
        && background.clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        action = Some(match nearest(harness, &view, pointer) {
            Some((segment, fraction)) => Action::Segment(segment, fraction, view.drawing(pointer)),
            None => Action::Layout(view.drawing(pointer)),
        });
    }
    // The press origin is gone on the release frame, so keep where the drag started.
    let key = background.id.with("drag_start");
    if background.drag_started()
        && let Some(origin) = ui.input(|input| input.pointer.press_origin())
    {
        ui.data_mut(|data| data.insert_temp(key, origin));
    }
    let start = ui.data(|data| data.get_temp::<Pos2>(key));
    if background.dragged()
        && let (Some(start), Some(now)) = (start, background.interact_pointer_pos())
        && let Some((name, _)) = nearest(harness, &view, start)
        && let Some(segment) = harness.segment(&name)
        && let (Some(a), Some(b)) = (at(segment.from), at(segment.to))
    {
        // Preview the range a drag along a segment covers.
        painter.line_segment([a + (b - a) * along(a, b, start), a + (b - a) * along(a, b, now)], Stroke::new(10.0, covering));
    }
    if background.drag_stopped()
        && let (Some(start), Some(end)) = (start, ui.input(|input| input.pointer.latest_pos()))
        && let Some((name, _)) = nearest(harness, &view, start)
        && let Some(segment) = harness.segment(&name)
        && let (Some(a), Some(b)) = (at(segment.from), at(segment.to))
    {
        action = Some(Action::Range(name, along(a, b, start), along(a, b, end)));
    }
    if background.drag_stopped() {
        ui.data_mut(|data| data.remove::<Pos2>(key));
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_in_millimetres() {
        let length = Length { nominal_um: 900_000, plus_um: 5_000, minus_um: 2_000, source: pcbcraft_engine::harness::model::LengthSource::Path };
        assert_eq!(with_tolerance(&length), "900 mm +5/-2 mm");
        assert_eq!(with_tolerance(&Length { plus_um: 0, minus_um: 0, ..length }), "900 mm");
    }

    #[test]
    fn stroke_follows_bundle_and_points_project_on_segments() {
        assert_eq!((stroke_width(0), stroke_width(2_500), stroke_width(50_000)), (4.0, 8.0, 16.0));
        let (a, b) = (Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0));
        assert_eq!((along(a, b, Pos2::new(25.0, 9.0)), along(a, b, Pos2::new(-5.0, 0.0)), along(a, a, b)), (0.25, 0.0, 0.0));
    }

    #[test]
    fn view_maps_both_ways() {
        let view = View { center: [500_000.0, 0.0], scale: 0.001, origin: Pos2::new(400.0, 300.0) };
        assert!(view.screen([0, 0]).distance(Pos2::new(-100.0, 300.0)) < 0.01);
        assert_eq!(view.drawing(Pos2::new(500.0, 300.0)), [600_000, 0]);
    }
}
