//! The layout canvas of the Layout tab: the harness drawn as built. Each segment is a bundle as
//! wide as its estimated diameter; a bare one shows its wires side by side in their insulation
//! colours, a covered range the texture of its covering kind, and a segment no wire runs through
//! is dashed. A branch node is one joined shape, a plug a housing or a terminal by its kind. Each
//! segment carries its name along its path and its typed length and tolerance. A selected plug
//! lights its wires through the tree and a selected wire runs alone along the bundle centres;
//! everything else dims. Node positions are only where the drawing puts them; the lengths are the
//! true ones. Clips show as bars across the segment and segment labels as flags. A click on a
//! segment reports the point clicked, and a drag along one the range dragged, for the Dress tools.
//! Nodes publish `harness.layout.node.<name>` and the background `harness.layout.canvas`.
use super::{Action, canvas::wire_color};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, vec2};
use pcbcraft_engine::harness::{
    Harness,
    geometry::{drawn_width_pt, estimate_od_um, segment_bundle_um},
    model::{CoveringKind, GroupKind, Length, NodeAt, Plug, PlugKind, Segment, TerminalKind},
};
use std::collections::BTreeMap;
use uuid::Uuid;

/// The dashes of a segment no wire runs through.
pub(crate) const EMPTY: Color32 = Color32::from_rgb(128, 128, 128);
/// How much an item outside the lit selection keeps of its colour.
pub(crate) const DIM: f32 = 0.25;
/// A branch point with no covering at it.
const JUNCTION: Color32 = Color32::from_rgb(96, 97, 104);
/// A connector housing or a terminal's insulated barrel.
const PART: Color32 = Color32::from_rgb(78, 80, 88);
/// Tinned metal of a terminal.
const METAL: Color32 = Color32::from_rgb(176, 178, 186);
/// Bare copper of a loose wire end.
const COPPER: Color32 = Color32::from_rgb(196, 120, 60);
/// The thin outline that keeps a black or white wire visible on both themes.
const OUTLINE: Color32 = Color32::from_rgb(118, 118, 124);
/// A multicore cable's jacket band.
const JACKET: Color32 = Color32::from_rgb(58, 60, 66);

/// The base colour of a covering of `kind`: quiet greys, told apart by their texture.
pub(crate) fn covering_color(kind: CoveringKind) -> Color32 {
    match kind {
        CoveringKind::HeatShrink => Color32::from_rgb(52, 52, 58),
        CoveringKind::Tape => Color32::from_rgb(66, 66, 72),
        CoveringKind::Corrugated => Color32::from_rgb(62, 64, 70),
        CoveringKind::Spiral => Color32::from_rgba_unmultiplied(120, 122, 130, 90),
        CoveringKind::Tubing => Color32::from_rgb(104, 106, 114),
        CoveringKind::Braid => Color32::from_rgb(74, 80, 94),
        CoveringKind::Other => Color32::from_rgb(92, 92, 98),
    }
}

/// The order coverings stack in, innermost first, so the outermost one paints last.
fn stack_order(kind: CoveringKind) -> u8 {
    match kind {
        CoveringKind::HeatShrink => 0,
        CoveringKind::Tape => 1,
        CoveringKind::Spiral => 2,
        CoveringKind::Braid => 3,
        CoveringKind::Tubing => 4,
        CoveringKind::Corrugated => 5,
        CoveringKind::Other => 6,
    }
}

const MARGIN: f32 = 90.0;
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

/// One band of a bare bundle: a wire, or a jacketed cable's wires as one band.
struct Band {
    color: Color32,
    stripe: Option<Color32>,
    /// Whether the band needs the thin outline of a black or white insulation.
    outline: bool,
    od_um: i64,
}

/// Whether colour code `code` is black or white, which needs an outline on one of the themes.
fn black_or_white(code: &str) -> bool {
    matches!(code.split(['/', '-', '+']).next().unwrap_or_default().trim().to_ascii_uppercase().as_str(), "BK" | "BLACK" | "WH" | "WHITE")
}

/// The bands of segment `segment` across its width, in wire order: each routed wire by its outer
/// diameter (estimated from the gauge when unknown), a jacketed cable once.
fn bands(harness: &Harness, segment: Uuid) -> Vec<Band> {
    let mut out: Vec<Band> = Vec::new();
    let mut cables = std::collections::BTreeSet::new();
    for wire in harness.wires.iter().filter(|wire| wire.path.contains(&segment)) {
        let jacket = harness.groups.iter().find_map(|group| match group.kind {
            GroupKind::Cable { jacket_od_um } if jacket_od_um > 0 && group.members.contains(&wire.id) => Some((group.id, jacket_od_um)),
            _ => None,
        });
        match jacket {
            Some((cable, od_um)) => {
                if cables.insert(cable) {
                    out.push(Band { color: JACKET, stripe: None, outline: false, od_um });
                }
            }
            None => out.push(Band {
                color: wire_color(&wire.color),
                stripe: (!wire.stripe.is_empty()).then(|| wire_color(&wire.stripe)),
                outline: black_or_white(&wire.color),
                od_um: wire.od_um.unwrap_or_else(|| estimate_od_um(wire.gauge)),
            }),
        }
    }
    out
}

/// The terminal shape of `plug`: its `terminal_kind`, else a guess from its description, else a
/// loose wire end.
fn terminal_kind(plug: &Plug) -> TerminalKind {
    if let Some(kind) = plug.terminal_kind {
        return kind;
    }
    let text = plug.item.description.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["ring", "eyelet"]) {
        TerminalKind::Ring
    } else if has(&["spade", "fork"]) {
        TerminalKind::Spade
    } else if has(&["ferrule"]) {
        TerminalKind::Ferrule
    } else if has(&["quick", "faston", "tab"]) {
        TerminalKind::QuickConnect
    } else {
        TerminalKind::Loose
    }
}

/// A rectangle from `base` running `length` along unit `out` and `width` across it, as a filled
/// shape with an outline.
fn oriented_box(base: Pos2, out: Vec2, length: f32, width: f32, fill: Color32, stroke: Stroke) -> Shape {
    let across = out.rot90() * (width / 2.0);
    let points = vec![base + across, base + out * length + across, base + out * length - across, base - across];
    Shape::convex_polygon(points, fill, stroke)
}

/// Paint plug `plug` at node point `at`, its wire exit toward the bundle and its body along `out`
/// (from the bundle outward). `dim` fades the colours; `wire` is the colour of its first wire,
/// for a loose end.
fn paint_plug(painter: &egui::Painter, plug: &Plug, at: Pos2, out: Vec2, dim: &dyn Fn(Color32) -> Color32, wire: Color32) {
    let (part, metal, edge) = (dim(PART), dim(METAL), Stroke::new(1.0, dim(OUTLINE)));
    if plug.kind == PlugKind::Connector {
        let across = (8.0 + 4.0 * plug.cavities.len() as f32).clamp(18.0, 48.0);
        painter.add(oriented_box(at, out, 24.0, across, part, edge));
        // The cavity row at the wire exit face.
        let count = plug.cavities.len().clamp(1, 12);
        for index in 0..count {
            let offset = (index as f32 + 0.5) / count as f32 - 0.5;
            let mark = at + out * 3.0 + out.rot90() * (offset * (across - 6.0));
            painter.circle_filled(mark, 1.4, metal);
        }
        return;
    }
    let barrel = |length: f32, width: f32| painter.add(oriented_box(at, out, length, width, part, edge));
    match terminal_kind(plug) {
        TerminalKind::Ring => {
            barrel(9.0, 7.0);
            let center = at + out * 16.0;
            painter.circle_stroke(center, 5.5, Stroke::new(3.0, metal));
        }
        TerminalKind::Spade => {
            barrel(9.0, 7.0);
            for side in [-1.0, 1.0] {
                let base = at + out * 9.0 + out.rot90() * (side * 3.0);
                painter.line_segment([base, base + out * 11.0], Stroke::new(2.5, metal));
            }
        }
        TerminalKind::Ferrule => {
            barrel(7.0, 7.0);
            painter.add(oriented_box(at + out * 7.0, out, 12.0, 3.5, metal, Stroke::NONE));
        }
        TerminalKind::QuickConnect => {
            barrel(9.0, 7.0);
            painter.add(oriented_box(at + out * 9.0, out, 13.0, 8.0, metal, Stroke::NONE));
            painter.circle_filled(at + out * 16.0, 1.5, dim(PART));
        }
        TerminalKind::Loose => {
            // Insulation in the wire colour, then the bare conductor at half its width.
            painter.add(oriented_box(at, out, 10.0, 5.0, dim(wire), Stroke::NONE));
            painter.add(oriented_box(at + out * 10.0, out, 6.0, 2.5, dim(COPPER), Stroke::NONE));
        }
    }
}

/// Paint the texture of a covering of `kind` from `a` to `b` (unit `dir`), `width` points across.
fn paint_texture(painter: &egui::Painter, kind: CoveringKind, a: Pos2, b: Pos2, width: f32, dim: &dyn Fn(Color32) -> Color32) {
    let span = (b - a).length();
    let dir = (b - a) / span.max(f32::EPSILON);
    let across = dir.rot90() * (width / 2.0);
    let base = covering_color(kind);
    let ink = dim(Color32::from_rgb(base.r().saturating_add(56), base.g().saturating_add(56), base.b().saturating_add(56)));
    let at = |along: f32| a + dir * along.clamp(0.0, span);
    // Lines across, each leaning `lean` points along the bundle from one edge to the other.
    let hatch = |step: f32, lean: f32, stroke: f32| {
        let mut along = 0.0;
        while along <= span {
            painter.line_segment([at(along) - across, at(along + lean) + across], Stroke::new(stroke, ink));
            along += step;
        }
    };
    match kind {
        CoveringKind::Corrugated => hatch(4.0, 0.0, 1.5),
        CoveringKind::Spiral => hatch(8.0, width * 0.8, 2.0),
        CoveringKind::Tape => hatch(5.0, width * 0.5, 3.0),
        CoveringKind::Braid => {
            hatch(5.0, width * 0.6, 1.0);
            hatch(5.0, -width * 0.6, 1.0);
        }
        CoveringKind::HeatShrink | CoveringKind::Tubing | CoveringKind::Other => {
            for side in [-1.0, 1.0] {
                painter.line_segment([a + across * side * 0.8, b + across * side * 0.8], Stroke::new(1.0, ink));
            }
        }
    }
}

/// Paint `text` centred on `center`, turned to run along `dir` and kept upright.
fn along_text(painter: &egui::Painter, text: String, center: Pos2, dir: Vec2, color: Color32) {
    let mut angle = dir.y.atan2(dir.x);
    if angle > std::f32::consts::FRAC_PI_2 {
        angle -= std::f32::consts::PI;
    } else if angle <= -std::f32::consts::FRAC_PI_2 {
        angle += std::f32::consts::PI;
    }
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(10.5), color);
    let half = galley.size() / 2.0;
    let pos = center - egui::emath::Rot2::from_angle(angle) * half;
    painter.add(egui::epaint::TextShape::new(pos, galley, color).with_angle(angle));
}

/// The kind of a covering on `segment` that reaches its end at node `node`, if one does.
fn touching(segment: &Segment, node: Uuid) -> Option<CoveringKind> {
    let at_end = |covering: &&pcbcraft_engine::harness::model::Covering| {
        (segment.from == node && covering.start_um <= 0) || (segment.to == node && covering.end_um >= segment.length.nominal_um)
    };
    segment.coverings.iter().filter(at_end).max_by_key(|covering| stack_order(covering.kind)).map(|covering| covering.kind)
}

/// Paint the bands of a bare segment from `ends[0]` to `ends[1]`, side by side across `width`,
/// each as wide as its share of the diameters.
fn paint_bands(painter: &egui::Painter, harness: &Harness, segment: Uuid, ends: [Pos2; 2], width: f32, dim: &dyn Fn(Color32) -> Color32) {
    let bands = bands(harness, segment);
    let total: i64 = bands.iter().map(|band| band.od_um.max(1)).sum();
    let across = (ends[1] - ends[0]).normalized().rot90();
    let mut offset = -width / 2.0;
    for band in &bands {
        let share = width * band.od_um.max(1) as f32 / total.max(1) as f32;
        let shift = across * (offset + share / 2.0);
        let line = [ends[0] + shift, ends[1] + shift];
        if band.outline {
            painter.line_segment(line, Stroke::new(share + 1.0, dim(OUTLINE)));
        }
        painter.line_segment(line, Stroke::new(share, dim(band.color)));
        if let Some(stripe) = band.stripe {
            painter.line_segment(line, Stroke::new((share / 3.0).max(1.0), dim(stripe)));
        }
        offset += share;
    }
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
    // A selected plug lights the wires that end on it; a selected wire lights itself. Either dims the rest.
    let on_plug = |wire: &pcbcraft_engine::harness::model::Wire, plug: Uuid| {
        [&wire.from, &wire.to].into_iter().any(|end| matches!(end, pcbcraft_engine::harness::model::End::Cavity { plug: p, .. } if *p == plug))
    };
    let plugs: Vec<Uuid> = harness.plugs.iter().filter(|plug| chosen.contains(&plug.id)).map(|plug| plug.id).collect();
    let lit: Vec<&pcbcraft_engine::harness::model::Wire> =
        harness.wires.iter().filter(|wire| !wire.path.is_empty() && plugs.iter().any(|plug| on_plug(wire, *plug))).collect();
    let alone: Vec<&pcbcraft_engine::harness::model::Wire> = harness.wires.iter().filter(|wire| chosen.contains(&wire.id)).collect();
    let focus = !plugs.is_empty() || !alone.is_empty();
    let dim = |color: Color32| if focus { color.gamma_multiply(DIM) } else { color };
    let mut widths: BTreeMap<Uuid, f32> = BTreeMap::new();
    for segment in &harness.segments {
        let (Some(a), Some(b)) = (at(segment.from), at(segment.to)) else { continue };
        let bundle_um = segment_bundle_um(harness, segment.id);
        let width = drawn_width_pt(bundle_um);
        widths.insert(segment.id, width);
        let dir = (b - a).normalized();
        let across = dir.rot90();
        let point = |um: i64| a + (b - a) * (um as f32 / segment.length.nominal_um.max(1) as f32).clamp(0.0, 1.0);
        if bundle_um <= 0 {
            painter.extend(Shape::dashed_line(&[a, b], Stroke::new(2.0, dim(EMPTY)), 6.0, 5.0));
        } else {
            paint_bands(&painter, harness, segment.id, [a, b], width, &dim);
        }
        let mut coverings: Vec<_> = segment.coverings.iter().collect();
        coverings.sort_by_key(|covering| stack_order(covering.kind));
        let mut walls = 0;
        for covering in coverings {
            walls += covering.wall_um.saturating_mul(2);
            let dressed = drawn_width_pt(bundle_um.saturating_add(walls));
            let (start, end) = (point(covering.start_um), point(covering.end_um));
            painter.line_segment([start, end], Stroke::new(dressed, dim(covering_color(covering.kind))));
            paint_texture(&painter, covering.kind, start, end, dressed, &dim);
            widths.insert(segment.id, dressed);
        }
        // The bundle name runs along the segment on the side away from the length tag.
        let below = if across.y < 0.0 { -across } else { across };
        let middle = a + (b - a) / 2.0;
        let outer = widths.get(&segment.id).copied().unwrap_or(width);
        let lit_here = lit.iter().filter(|wire| wire.path.contains(&segment.id)).count() as f32 * 4.0;
        along_text(&painter, harness.segment_name(segment), middle + below * (outer / 2.0 + 9.0 + lit_here), dir, dim(t.text_dim));
        // The length tag goes under the dress marks, so a clip or label at mid-segment stays readable.
        let label = with_tolerance(&segment.length);
        let galley = painter.layout_no_wrap(label, egui::FontId::proportional(11.0), t.text);
        let rect = Rect::from_center_size(middle - below * (outer / 2.0 + galley.size().y / 2.0 + 6.0), galley.size() + vec2(8.0, 4.0));
        painter.rect_filled(rect, 3.0, t.panel);
        painter.galley(rect.min + vec2(4.0, 2.0), galley, t.text);
        for clip in harness.clips.iter().filter(|clip| clip.segment == segment.id) {
            let at = point(clip.at_um);
            painter.line_segment([at - across * (outer / 2.0 + 5.0), at + across * (outer / 2.0 + 5.0)], Stroke::new(3.0, dim(t.text)));
            // The length tag sits above the segment, so the clip name goes on the lower side.
            let galley = painter.layout_no_wrap(clip.designator.clone(), egui::FontId::proportional(11.0), t.text);
            let name = Rect::from_center_size(at + below * (outer / 2.0 + 22.0), galley.size() + vec2(6.0, 2.0));
            painter.rect_filled(name, 2.0, t.panel);
            painter.galley(name.min + vec2(3.0, 1.0), galley, t.text);
        }
        for label in &harness.labels {
            let pcbcraft_engine::harness::model::LabelOn::Segment(on, um) = label.on else { continue };
            if on != segment.id {
                continue;
            }
            let at = point(um);
            let tip = at - below * (outer / 2.0 + 14.0);
            painter.line_segment([at, tip], Stroke::new(1.0, t.text));
            let galley = painter.layout_no_wrap(format!("{} {}", label.designator, label.text), egui::FontId::proportional(11.0), t.text);
            let flag = Rect::from_min_size(tip - vec2(0.0, galley.size().y + 4.0), galley.size() + vec2(8.0, 4.0));
            painter.rect_filled(flag, 2.0, t.accent_soft);
            painter.galley(flag.min + vec2(4.0, 2.0), galley, t.text);
        }
    }
    // Lit wires: a selected plug's wires beside the bundles, a selected wire alone along the centres.
    for (index, wire) in lit.iter().enumerate() {
        let color = wire_color(&wire.color);
        for segment in wire.path.iter().filter_map(|id| harness.segments.iter().find(|segment| segment.id == *id)) {
            let (Some(a), Some(b)) = (at(segment.from), at(segment.to)) else { continue };
            // On the side of the bundle name, away from the length tag.
            let across = (b - a).normalized().rot90();
            let below = if across.y < 0.0 { -across } else { across };
            let side = below * (widths.get(&segment.id).copied().unwrap_or(4.0) / 2.0 + 3.0 + index as f32 * 4.0);
            if black_or_white(&wire.color) {
                painter.line_segment([a + side, b + side], Stroke::new(4.0, OUTLINE));
            }
            painter.line_segment([a + side, b + side], Stroke::new(2.5, color));
        }
    }
    for wire in alone.iter().filter(|wire| plugs.is_empty() && !wire.path.is_empty()) {
        for segment in wire.path.iter().filter_map(|id| harness.segments.iter().find(|segment| segment.id == *id)) {
            let (Some(a), Some(b)) = (at(segment.from), at(segment.to)) else { continue };
            if black_or_white(&wire.color) {
                painter.line_segment([a, b], Stroke::new(4.5, OUTLINE));
            }
            painter.line_segment([a, b], Stroke::new(3.0, wire_color(&wire.color)));
        }
    }
    let mut action = None;
    for node in &harness.nodes {
        let point = view.screen(node.position);
        let plug = match node.at {
            Some(NodeAt::Plug(id)) => harness.plugs.iter().find(|plug| plug.id == id),
            _ => None,
        };
        let what = match node.at {
            Some(NodeAt::Plug(_)) => plug.map(|plug| plug.designator.as_str()),
            Some(NodeAt::Splice(id)) => harness.splices.iter().find(|splice| splice.id == id).map(|splice| splice.designator.as_str()),
            _ => None,
        };
        let marked = pending == Some(node.name.as_str());
        let hit = Rect::from_center_size(point, vec2(NODE * 3.0, NODE * 3.0));
        let response = ui.interact(hit, ui.scope_id().with(("harness_node", node.id)), Sense::click());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.layout.node.{}", node.name));
        // Each segment at the node, as the direction toward it and its drawn width.
        let arms: Vec<(Vec2, f32, Option<CoveringKind>)> = harness
            .segments
            .iter()
            .filter(|segment| segment.from == node.id || segment.to == node.id)
            .filter_map(|segment| {
                let other = at(if segment.from == node.id { segment.to } else { segment.from })?;
                Some(((other - point).normalized(), widths.get(&segment.id).copied().unwrap_or(4.0), touching(segment, node.id)))
            })
            .collect();
        let chosen_here = plug.is_some_and(|plug| chosen.contains(&plug.id));
        match plug {
            Some(plug) => {
                let out = arms.first().map_or(vec2(-1.0, 0.0), |(toward, ..)| -*toward);
                let first = harness.wires.iter().find(|wire| on_plug(wire, plug.id)).map_or(OUTLINE, |wire| wire_color(&wire.color));
                let keep = |color: Color32| if chosen_here { color } else { dim(color) };
                paint_plug(&painter, plug, point, out, &keep, first);
            }
            None if node.at.is_some() => {
                painter.circle_filled(point, NODE * 0.8, dim(t.text));
            }
            None => {
                // One joined shape: an arm per segment as wide as its bundle, a centre that fits them.
                let color = arms.iter().find_map(|(.., kind)| kind.map(covering_color)).unwrap_or(JUNCTION);
                let widest = arms.iter().map(|(_, width, _)| *width).fold(4.0, f32::max);
                for (toward, width, _) in &arms {
                    painter.line_segment([point, point + *toward * (widest / 2.0 + 7.0)], Stroke::new(*width + 2.0, dim(color)));
                }
                painter.circle_filled(point, widest / 2.0 + 2.0, dim(color));
            }
        }
        if chosen_here {
            painter.circle_stroke(point, NODE + 6.0, Stroke::new(2.0, t.text.gamma_multiply(0.6)));
        }
        if marked || response.hovered() {
            painter.circle_stroke(point, NODE + 2.0, Stroke::new(if marked { 2.5 } else { 1.5 }, t.accent));
        }
        let caption = match what {
            Some(designator) => format!("{}  {designator}", node.name),
            None => node.name.clone(),
        };
        // The caption sits on the side away from the bundles, past a plug's body.
        let away = arms.iter().fold(Vec2::ZERO, |sum, (toward, ..)| sum - *toward);
        let away = if away.length() > 0.1 { away.normalized() } else { vec2(0.0, 1.0) };
        let reach = if plug.is_some() { 32.0 } else { NODE + 8.0 };
        let anchor = match (away.x.abs() > away.y.abs(), away.x < 0.0, away.y < 0.0) {
            (true, true, _) => egui::Align2::RIGHT_CENTER,
            (true, false, _) => egui::Align2::LEFT_CENTER,
            (false, _, true) => egui::Align2::CENTER_BOTTOM,
            (false, _, false) => egui::Align2::CENTER_TOP,
        };
        painter.text(point + away * reach, anchor, caption, egui::FontId::proportional(11.0), t.text);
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
        let covering = Color32::from_rgba_unmultiplied(t.accent.r(), t.accent.g(), t.accent.b(), 110);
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
    fn points_project_on_segments() {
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
