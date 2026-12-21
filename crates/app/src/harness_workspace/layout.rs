//! The layout canvas of the Layout tab: the harness drawn as built. Each segment is a bundle as
//! wide as its estimated diameter; a bare one shows its wires side by side in their insulation
//! colours, a covered range the texture of its covering kind, and a segment no wire runs through
//! is dashed. A branch node is one joined shape, a plug a housing or a terminal by its kind. Each
//! segment carries its name along its path and its typed length and tolerance. A selected plug
//! lights its wires through the tree and a selected wire runs alone along the bundle centres;
//! everything else dims. Node positions are only where the drawing puts them; the lengths are the
//! true ones. Clips show as bars across the segment and segment labels as flags. A click on a
//! segment reports the point clicked, and a drag along one the range dragged, for the Dress tools.
//! Direct drawing: a drag from one node to another joins them with a segment and a drag to an
//! empty place moves the node there; a clip drags along its segment by its name; a label's flag
//! picks it and drags it along its segment (`harness.layout.label.<designator>`); a right click on a
//! segment splits it with a node, a double click adds a bend point, and a selected segment shows
//! its bend points as handles to drag (move) or double-click (remove). Nodes publish
//! `harness.layout.node.<name>` and the background `harness.layout.canvas`.
use super::{
    Action,
    canvas::wire_color,
    section::{Overlay, WARNING},
};
use egui::{Color32, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, vec2};
use pcbcraft_engine::harness::{
    Harness,
    geometry::{drawn_width_pt, estimate_od_um, segment_bundle_um},
    model::{CoveringKind, GroupKind, Length, NodeAt, Plug, PlugKind, Segment, TerminalKind},
};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::menus;
use pcbcraft_chrome::theme::harness::{self as palette, COPPER, JACKET, JUNCTION, METAL, OUTLINE, PART};
pub(crate) use pcbcraft_chrome::theme::harness::{DIM, EMPTY, OFF_SCALE};

/// Bounds for connector pictures in layout drawing coordinates, shared by placed and unplaced plugs.
const CONNECTOR_PICTURE: Vec2 = Vec2::new(144.0, 88.0);

/// Place a picture beside its connector, clear of the routing handle and its caption. Prefer
/// a spot inside the drawing with little overlap with the other parts, labels and pictures.
fn picture_spot(item: Rect, size: Vec2, area: Rect, occupied: &[Rect]) -> Rect {
    let distance = (item.size() + size) / 2.0 + Vec2::splat(4.0);
    let center = item.center();
    let options = [vec2(0.0, -distance.y), vec2(0.0, distance.y), vec2(-distance.x, 0.0), vec2(distance.x, 0.0)];
    let cost = |rect: Rect| {
        let visible = rect.intersect(area);
        let outside = rect.area() - if visible.is_positive() { visible.area() } else { 0.0 };
        outside
            + occupied
                .iter()
                .map(|other| {
                    let overlap = rect.intersect(*other);
                    if overlap.is_positive() { overlap.area() } else { 0.0 }
                })
                .sum::<f32>()
    };
    let mut spots = options.map(|delta| Rect::from_center_size(center + delta, size));
    spots.sort_by(|a, b| cost(*a).total_cmp(&cost(*b)));
    spots[0]
}

/// The base colour of a covering of `kind`: quiet greys, told apart by their texture.
pub(crate) fn covering_color(kind: CoveringKind) -> Color32 {
    match kind {
        CoveringKind::HeatShrink => palette::HEAT_SHRINK,
        CoveringKind::Tape => palette::TAPE,
        CoveringKind::Corrugated => palette::CORRUGATED,
        CoveringKind::Spiral => palette::spiral(),
        CoveringKind::Tubing => palette::TUBING,
        CoveringKind::Braid => palette::BRAID,
        CoveringKind::Other => palette::OTHER_COVERING,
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

/// The view a drop was made in, kept so the drawing does not refit under the pointer after a move.
#[derive(Clone, Copy)]
struct Held {
    harness: Uuid,
    area: Rect,
    /// The canvas that showed at the drop: the held view lasts while every point is inside it.
    visible: Rect,
    center: [f32; 2],
    scale: f32,
}

/// The memory key of the held view.
const HELD: &str = "harness_layout_held";

/// Forget the held view, so the next paint fits the drawing again (the Fit button and the F key).
pub(super) fn refit(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Held>(egui::Id::unique(HELD)));
}

impl View {
    /// The view of `harness` in `area`: the one held since the last drop while the area is the
    /// same and every point is still on the canvas that showed then, else the fit.
    fn of(ctx: &egui::Context, harness: &Harness, area: Rect) -> Self {
        if let Some(held) = ctx.data(|data| data.get_temp::<Held>(egui::Id::unique(HELD)))
            && held.harness == harness.id
            && held.area == area
        {
            let view = Self { center: held.center, scale: held.scale, origin: area.center() };
            let mut points =
                harness.nodes.iter().map(|node| node.position).chain(harness.segments.iter().flat_map(|segment| segment.waypoints.iter().copied()));
            if points.all(|point| held.visible.contains(view.screen(point))) {
                return view;
            }
        }
        Self::fit(harness, area)
    }

    /// Keep this view of `harness` in `area` for the next paints, while its points stay in `visible`.
    fn hold(&self, ctx: &egui::Context, harness: &Harness, area: Rect, visible: Rect) {
        let held = Held { harness: harness.id, area, visible, center: self.center, scale: self.scale };
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique(HELD), held));
    }

    /// The drawing position of a screen point to the micrometre, for an item that follows the pointer.
    fn exact(&self, point: Pos2) -> [i64; 2] {
        let to_um = |offset: f32, center: f32| (offset / self.scale + center).round() as i64;
        [to_um(point.x - self.origin.x, self.center[0]), to_um(point.y - self.origin.y, self.center[1])]
    }

    /// Fit the node positions and segment bend points of `harness` into `area`.
    fn fit(harness: &Harness, area: Rect) -> Self {
        let points: Vec<[i64; 2]> = harness
            .nodes
            .iter()
            .map(|node| node.position)
            .chain(harness.segments.iter().flat_map(|segment| segment.waypoints.iter().copied()))
            .collect();
        let xs = points.iter().map(|point| point[0] as f32);
        let ys = points.iter().map(|point| point[1] as f32);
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
pub(crate) fn with_tolerance(length: &Length) -> String {
    if length.plus_um == 0 && length.minus_um == 0 {
        return mm(length.nominal_um);
    }
    let whole = |um: i64| (um as f64 / 1000.0).round();
    format!("{} +{}/-{} mm", mm(length.nominal_um), whole(length.plus_um), whole(length.minus_um))
}

/// How close to a segment, in points, a click or a drag start must be to act on it.
const REACH: f32 = 12.0;

/// The screen polyline of `segment`: its first node, its bend points, its last node. `None` when
/// a node is missing.
fn line_of(harness: &Harness, view: &View, segment: &Segment) -> Option<Vec<Pos2>> {
    let at = |id: Uuid| harness.nodes.iter().find(|node| node.id == id).map(|node| view.screen(node.position));
    let mut line = vec![at(segment.from)?];
    line.extend(segment.waypoints.iter().map(|point| view.screen(*point)));
    line.push(at(segment.to)?);
    Some(line)
}

/// The screen point halfway along segment `segment` when `harness` is laid out in `area`, and
/// the unit vector across it toward the lower side, for a card pinned beside the bundle.
pub(super) fn anchor(ctx: &egui::Context, harness: &Harness, area: Rect, segment: Uuid) -> Option<(Pos2, Vec2)> {
    let view = View::of(ctx, harness, area);
    let line = line_of(harness, &view, harness.segments.iter().find(|item| item.id == segment)?)?;
    let (at, dir) = point_on(&line, 0.5);
    let across = dir.rot90();
    Some((at, if across.y < 0.0 { -across } else { across }))
}

/// The drawn length of a polyline, in points.
fn line_length(line: &[Pos2]) -> f32 {
    line.windows(2).map(|pair| pair[0].distance(pair[1])).sum()
}

/// The point `fraction` (0-1) of the way along a polyline by drawn length, and the unit direction
/// of the piece it falls on.
pub(super) fn point_on(line: &[Pos2], fraction: f32) -> (Pos2, Vec2) {
    let mut left = fraction.clamp(0.0, 1.0) * line_length(line);
    let count = line.len().saturating_sub(1);
    for (index, pair) in line.windows(2).enumerate() {
        let span = pair[0].distance(pair[1]);
        if left <= span || index + 1 == count {
            let dir = if span > f32::EPSILON { (pair[1] - pair[0]) / span } else { vec2(1.0, 0.0) };
            return (pair[0] + dir * left.min(span), dir);
        }
        left -= span;
    }
    (line.first().copied().unwrap_or(Pos2::ZERO), vec2(1.0, 0.0))
}

/// The part of a polyline between fractions `from` and `to` of its drawn length.
fn part(line: &[Pos2], from: f32, to: f32) -> Vec<Pos2> {
    let total = line_length(line);
    let (start, end) = (from.clamp(0.0, 1.0) * total, to.clamp(0.0, 1.0) * total);
    let mut out = vec![point_on(line, from).0];
    let mut walked = 0.0;
    for pair in line.windows(2).take(line.len().saturating_sub(2)) {
        walked += pair[0].distance(pair[1]);
        if walked > start && walked < end {
            out.push(pair[1]);
        }
    }
    out.push(point_on(line, to).0);
    out
}

/// Where `point` projects on a polyline: the fraction of its drawn length, the distance to it and
/// the index of the piece it falls on.
fn project(line: &[Pos2], point: Pos2) -> (f32, f32, usize) {
    let total = line_length(line).max(f32::EPSILON);
    let mut best = (0.0, f32::INFINITY, 0);
    let mut walked = 0.0;
    for (index, pair) in line.windows(2).enumerate() {
        let t = along(pair[0], pair[1], point);
        let span = pair[0].distance(pair[1]);
        let distance = (pair[0] + (pair[1] - pair[0]) * t).distance(point);
        if distance < best.1 {
            best = ((walked + span * t) / total, distance, index);
        }
        walked += span;
    }
    best
}

/// The outermost covering at a station, using the same stacking order as the painted textures.
/// Where along `line` an item first at `from` (a fraction) is after the pointer moved from
/// `pressed` to `pointer`: it keeps the place it was taken at, not jumping to the pointer.
fn slid(line: &[Pos2], from: f32, pressed: Pos2, pointer: Pos2) -> f32 {
    project(line, point_on(line, from).0 + (pointer - pressed)).0
}

/// Where the held drag started, in pane coordinates; it outlives the release frame, when egui
/// has already forgotten its press origin.
fn pressed_at(ui: &Ui) -> Option<Pos2> {
    let key = ui.scope_id().with("harness_label_press");
    match super::camera::local(ui, ui.input(|input| input.pointer.press_origin())) {
        Some(pressed) => {
            ui.data_mut(|data| data.insert_temp(key, pressed));
            Some(pressed)
        }
        None => ui.data(|data| data.get_temp(key)),
    }
}

fn covering_at(segment: &Segment, fraction: f32) -> Option<&pcbcraft_engine::harness::model::Covering> {
    let station = (fraction * segment.length.nominal_um as f32).round() as i64;
    segment.coverings.iter().filter(|c| (c.start_um..=c.end_um).contains(&station)).max_by_key(|c| stack_order(c.kind))
}

/// Move an existing sleeve as one piece. Stop at the end stations and preserve its exact length.
fn translated_range(segment: &Segment, from: f32, to: f32) -> Option<(Uuid, i64, i64)> {
    let covering = covering_at(segment, from)?;
    let width = covering.end_um - covering.start_um;
    if width <= 0 || width > segment.length.nominal_um {
        return None;
    }
    let delta = ((to - from) * segment.length.nominal_um as f32 / 1000.0).round() as i64 * 1000;
    let start = (covering.start_um + delta).clamp(0, segment.length.nominal_um - width);
    Some((covering.id, start, start + width))
}

/// The segment nearest to screen point `point` within [`REACH`]: its name, where along it the
/// point falls (as a fraction of its drawn length from its `from` node), and the bend-point piece.
fn nearest(harness: &Harness, view: &View, point: Pos2) -> Option<(String, f32, usize)> {
    harness
        .segments
        .iter()
        .filter_map(|segment| {
            let (fraction, distance, piece) = project(&line_of(harness, view, segment)?, point);
            (distance <= REACH).then(|| (distance, harness.segment_name(segment), fraction, piece))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|(_, name, fraction, piece)| (name, fraction, piece))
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
    /// Whether the band is a lit wire (or holds one), drawn in full colour while the rest dims.
    lit: bool,
}

/// Whether colour code `code` is black or white, which needs an outline on one of the themes.
fn black_or_white(code: &str) -> bool {
    matches!(code.split(['/', '-', '+']).next().unwrap_or_default().trim().to_ascii_uppercase().as_str(), "BK" | "BLACK" | "WH" | "WHITE")
}

/// The bands of segment `segment` across its width, in wire order: each routed wire by its outer
/// diameter (estimated from the gauge when unknown), a jacketed cable once.
fn bands(harness: &Harness, segment: Uuid, lit: &dyn Fn(Uuid) -> bool) -> Vec<Band> {
    let mut out: Vec<Band> = Vec::new();
    let mut cables: BTreeMap<Uuid, usize> = BTreeMap::new();
    for wire in harness.wires.iter().filter(|wire| wire.path.contains(&segment)) {
        let jacket = harness.groups.iter().find_map(|group| match group.kind {
            GroupKind::Cable { jacket_od_um } if jacket_od_um > 0 && group.members.contains(&wire.id) => Some((group.id, jacket_od_um)),
            _ => None,
        });
        match jacket {
            Some((cable, od_um)) => match cables.get(&cable) {
                Some(&index) => out[index].lit |= lit(wire.id),
                None => {
                    cables.insert(cable, out.len());
                    out.push(Band { color: JACKET, stripe: None, outline: false, od_um, lit: lit(wire.id) });
                }
            },
            None => out.push(Band {
                color: wire_color(&wire.color),
                stripe: (!wire.stripe.is_empty()).then(|| wire_color(&wire.stripe)),
                outline: black_or_white(&wire.color),
                od_um: wire.od_um.unwrap_or_else(|| estimate_od_um(wire.gauge)),
                lit: lit(wire.id),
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
    let ink = dim(palette::texture(base));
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
    let galley = painter.layout_no_wrap(text, super::style::small(), color);
    let half = galley.size() / 2.0;
    let pos = center - egui::emath::Rot2::from_angle(angle) * half;
    painter.add(egui::epaint::TextShape::new(pos, galley, color).with_angle(angle));
}

/// The screen box around text of `size` centred on `center` and turned to run along `dir`.
fn turned_box(center: Pos2, dir: Vec2, size: Vec2) -> Rect {
    let (cos, sin) = (dir.x.abs(), dir.y.abs());
    Rect::from_center_size(center, vec2(cos * size.x + sin * size.y, sin * size.x + cos * size.y))
}

/// Where a segment's name (text of `name` size, along the segment) and its length tag (a box of
/// `tag` size) go on `line`, whose bundle is `outer` points wide: the name on the lower side and
/// the tag on the other, at the first spot (the middle, then out toward both ends, then further
/// off the bundle) where neither box meets one in `avoid`, nor, at worst, one in `labels`.
/// Returns the name centre, its direction, the name box and the tag box.
fn label_spot(line: &[Pos2], outer: f32, name: Vec2, tag: Vec2, labels: &[Rect], avoid: &[Rect]) -> (Pos2, Vec2, Rect, Rect) {
    let spot = |fraction: f32, push: f32| {
        let (at, dir) = point_on(line, fraction);
        let across = dir.rot90();
        let below = if across.y < 0.0 { -across } else { across };
        let center = at + below * (outer / 2.0 + 9.0 + push);
        let tag_box = Rect::from_center_size(at - below * (outer / 2.0 + tag.y / 2.0 + 6.0 + push), tag);
        (center, dir, turned_box(center, dir, name), tag_box)
    };
    let free = |boxes: &[Rect], spot: &(Pos2, Vec2, Rect, Rect)| {
        !spot.2.intersects(spot.3) && boxes.iter().all(|taken| !taken.intersects(spot.2) && !taken.intersects(spot.3))
    };
    let spots: Vec<_> = (0..8)
        .flat_map(|push| [0.5, 0.35, 0.65, 0.2, 0.8].map(move |fraction| (fraction, push as f32 * 10.0)))
        .map(|(fraction, push)| spot(fraction, push))
        .collect();
    spots.iter().find(|spot| free(avoid, spot)).or_else(|| spots.iter().find(|spot| free(labels, spot))).copied().unwrap_or_else(|| spot(0.5, 0.0))
}

/// The leader (bundle point, tip) and flag box of a label `um` along `segment`, drawn on `line`
/// with a bundle `outer` points wide, for label text of `size`: the flag stands above the bundle.
fn label_flag(line: &[Pos2], outer: f32, segment: &Segment, um: i64, size: Vec2) -> ((Pos2, Pos2), Rect) {
    let (_, dir) = point_on(line, 0.5);
    let across = dir.rot90();
    let below = if across.y < 0.0 { -across } else { across };
    let (at, _) = point_on(line, (um as f32 / segment.length.nominal_um.max(1) as f32).clamp(0.0, 1.0));
    let tip = at - below * (outer / 2.0 + 14.0);
    ((at, tip), Rect::from_min_size(tip - vec2(0.0, size.y + 4.0), size + vec2(8.0, 4.0)))
}

/// The kind of a covering on `segment` that reaches its end at node `node`, if one does.
fn touching(segment: &Segment, node: Uuid) -> Option<CoveringKind> {
    let at_end = |covering: &&pcbcraft_engine::harness::model::Covering| {
        (segment.from == node && covering.start_um <= 0) || (segment.to == node && covering.end_um >= segment.length.nominal_um)
    };
    segment.coverings.iter().filter(at_end).max_by_key(|covering| stack_order(covering.kind)).map(|covering| covering.kind)
}

/// Paint `bands` of a bare segment along `line`, side by side across `width`, each as wide as
/// its share of the diameters. A lit band keeps its colour and the rest take `dim`; with
/// `only_lit` just the lit bands paint, over a covering, still in their place inside the bundle.
fn paint_bands(painter: &egui::Painter, bands: &[Band], line: &[Pos2], width: f32, dim: &dyn Fn(Color32) -> Color32, only_lit: bool) {
    let total: i64 = bands.iter().map(|band| band.od_um.max(1)).sum();
    for pair in line.windows(2) {
        let across = (pair[1] - pair[0]).normalized().rot90();
        let mut offset = -width / 2.0;
        for band in bands {
            let share = width * band.od_um.max(1) as f32 / total.max(1) as f32;
            let shift = across * (offset + share / 2.0);
            offset += share;
            if only_lit && !band.lit {
                continue;
            }
            let paint = |color: Color32| if band.lit { color } else { dim(color) };
            let piece = [pair[0] + shift, pair[1] + shift];
            if band.outline {
                painter.line_segment(piece, Stroke::new(share + 1.0, paint(OUTLINE)));
            }
            painter.line_segment(piece, Stroke::new(share, paint(band.color)));
            if let Some(stripe) = band.stripe {
                painter.line_segment(piece, Stroke::new((share / 3.0).max(1.0), paint(stripe)));
            }
        }
    }
}

/// Paint `line` piece by piece with `stroke`.
fn polyline(painter: &egui::Painter, line: &[Pos2], stroke: Stroke) {
    for pair in line.windows(2) {
        painter.line_segment([pair[0], pair[1]], stroke);
    }
}

/// The canvas point of the drawing origin when `harness` is laid out in `area`, and the points
/// one drawing millimetre takes there: where the grid is drawn.
pub(super) fn grid(ctx: &egui::Context, harness: &Harness, area: Rect) -> (Pos2, f32) {
    let view = View::of(ctx, harness, area);
    (view.screen([0, 0]), view.scale * 1000.0)
}

/// The drawing position in micrometres of the canvas point `at` when `harness` is laid out in `area`.
pub(super) fn drawing_at(ctx: &egui::Context, harness: &Harness, area: Rect, at: Pos2) -> [i64; 2] {
    View::of(ctx, harness, area).drawing(at)
}

/// The memory key of the item boxes the last layout frame drew.
const ITEMS: &str = "harness_layout_items";

/// The boxes of the nodes, plugs and captions the last layout frame drew, for overlays to keep
/// clear of.
pub(super) fn items(ui: &Ui) -> Vec<Rect> {
    ui.data(|data| data.get_temp::<Vec<Rect>>(egui::Id::unique(ITEMS))).unwrap_or_default()
}

/// Paint the layout of `harness` in `area` and return the person's click, drag or right click,
/// if any. `chosen` is the selection (a selected plug lights its wires inside the bundles, a
/// selected wire runs alone along the centres, a selected segment shows its bend points);
/// `pending` is the first node of a segment.
pub(super) fn show(
    ui: &mut Ui,
    harness: &Harness,
    area: Rect,
    chosen: &[Uuid],
    pending: Option<&str>,
    overlay: &Overlay,
    selecting: bool,
) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    // The whole visible canvas takes the background clicks and drags, at any zoom and pan.
    let background = ui.interact(ui.clip_rect(), ui.scope_id().with("harness_layout"), Sense::click_and_drag());
    pcbcraft_chrome::automation::publish(ui, &background, "harness.layout.canvas");
    let painter = ui.painter().clone();
    if harness.nodes.is_empty() {
        painter.text(
            area.center() + vec2(0.0, 24.0),
            egui::Align2::CENTER_CENTER,
            "Layout > Topology > Auto layout places every plug; or pick Node and click a plug, then drag from one node to another",
            super::style::heading(),
            t.text_dim,
        );
    }
    let view = View::of(ui.ctx(), harness, area);
    // The node or clip being dragged follows the pointer: this paint draws a copy of the harness
    // with it there. The harness itself changes once, at the drop. The view stays as it is.
    let saved = harness;
    let (held, dropped) = (ui.ctx().dragged_id(), ui.ctx().drag_stopped_id());
    let grabbed = |id: egui::Id| held == Some(id) || dropped == Some(id);
    let pointer = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos()));
    let grab_key = ui.scope_id().with("harness_grab");
    let mut following = None;
    if let Some(pointer) = pointer {
        if let Some(node) = saved.nodes.iter().find(|node| grabbed(ui.scope_id().with(("harness_node", node.id)))) {
            let home = view.screen(node.position);
            // Where on the node it was taken, so it does not jump to the pointer.
            let grab =
                ui.data(|data| data.get_temp::<(Uuid, Vec2)>(grab_key)).filter(|(of, _)| *of == node.id).map(|(_, grab)| grab).unwrap_or_else(|| {
                    let pressed = super::camera::local(ui, ui.input(|input| input.pointer.press_origin())).unwrap_or(pointer);
                    home - pressed
                });
            ui.data_mut(|data| data.insert_temp(grab_key, (node.id, grab)));
            let at = pointer + grab;
            // Over another node the drop joins the two, so the node waits at its place.
            let joins = saved.nodes.iter().any(|other| other.id != node.id && view.screen(other.position).distance(pointer) <= NODE * 2.0);
            if !joins {
                let mut copy = saved.clone();
                if let Some(slot) = copy.nodes.iter_mut().find(|slot| slot.id == node.id) {
                    slot.position = view.exact(at);
                }
                following = Some((copy, node.id, at));
            }
        } else if let Some(clip) = saved.clips.iter().find(|clip| grabbed(ui.scope_id().with(("harness_clip", clip.id))))
            && let Some(segment) = saved.segments.iter().find(|segment| segment.id == clip.segment)
            && let Some(line) = line_of(saved, &view, segment)
        {
            let mut copy = saved.clone();
            if let Some(slot) = copy.clips.iter_mut().find(|slot| slot.id == clip.id) {
                slot.at_um = (segment.length.nominal_um as f64 * f64::from(project(&line, pointer).0)).round() as i64;
            }
            following = Some((copy, clip.id, pointer));
        } else if let Some(label) = saved.labels.iter().find(|label| grabbed(ui.scope_id().with(("harness_label", label.id))))
            && let pcbcraft_engine::harness::model::LabelOn::Segment(on, from_um) = label.on
            && let Some(segment) = saved.segments.iter().find(|segment| segment.id == on)
            && let Some(line) = line_of(saved, &view, segment)
            && let Some(pressed) = pressed_at(ui)
        {
            let mut copy = saved.clone();
            if let Some(slot) = copy.labels.iter_mut().find(|slot| slot.id == label.id) {
                let length = segment.length.nominal_um.max(1);
                let at = slid(&line, from_um as f32 / length as f32, pressed, pointer);
                let at_um = (length as f64 * f64::from(at)).round() as i64;
                slot.on = pcbcraft_engine::harness::model::LabelOn::Segment(on, at_um);
            }
            following = Some((copy, label.id, pointer));
        }
    }
    if held.is_none() && dropped.is_none() {
        ui.data_mut(|data| data.remove::<(Uuid, Vec2)>(grab_key));
    }
    let harness = following.as_ref().map_or(saved, |(copy, ..)| copy);
    let follows = |item: Uuid| following.as_ref().is_some_and(|(_, moved, _)| *moved == item);
    // A selected plug lights the wires that end on it; a selected wire lights itself. Either dims the rest.
    let on_plug = |wire: &pcbcraft_engine::harness::model::Wire, plug: Uuid| {
        [&wire.from, &wire.to].into_iter().any(|end| matches!(end, pcbcraft_engine::harness::model::End::Cavity { plug: p, .. } if *p == plug))
    };
    let plugs: Vec<Uuid> = harness.plugs.iter().filter(|plug| chosen.contains(&plug.id)).map(|plug| plug.id).collect();
    // A traced wire is lit in its bundles and drawn alone, as a selected wire is.
    let traced = |wire: &pcbcraft_engine::harness::model::Wire| overlay.traced.contains(&wire.designator);
    let lit: Vec<Uuid> = harness
        .wires
        .iter()
        .filter(|wire| !wire.path.is_empty() && (traced(wire) || plugs.iter().any(|plug| on_plug(wire, *plug))))
        .map(|wire| wire.id)
        .collect();
    let is_lit = |wire: Uuid| lit.contains(&wire);
    let alone: Vec<&pcbcraft_engine::harness::model::Wire> =
        harness.wires.iter().filter(|wire| chosen.contains(&wire.id) || overlay.lit.contains(&wire.id) || traced(wire)).collect();
    let focus = !plugs.is_empty() || !alone.is_empty();
    let dim = |color: Color32| if focus { color.gamma_multiply(DIM) } else { color };
    let mut widths: BTreeMap<Uuid, f32> = BTreeMap::new();
    let mut lines: BTreeMap<Uuid, Vec<Pos2>> = BTreeMap::new();
    for segment in &harness.segments {
        let Some(line) = line_of(harness, &view, segment) else { continue };
        let bundle_um = segment_bundle_um(harness, segment.id);
        let width = drawn_width_pt(bundle_um);
        widths.insert(segment.id, width);
        let fraction = |um: i64| (um as f32 / segment.length.nominal_um.max(1) as f32).clamp(0.0, 1.0);
        if chosen.contains(&segment.id) {
            polyline(&painter, &line, Stroke::new(width + 6.0, t.accent.gamma_multiply(0.6)));
        }
        if bundle_um <= 0 {
            painter.extend(Shape::dashed_line(&line, Stroke::new(2.0, dim(EMPTY)), 6.0, 5.0));
        } else {
            paint_bands(&painter, &bands(harness, segment.id, &is_lit), &line, width, &dim, false);
        }
        let mut coverings: Vec<_> = segment.coverings.iter().collect();
        coverings.sort_by_key(|covering| stack_order(covering.kind));
        let mut walls = 0;
        for covering in coverings {
            walls += covering.wall_um.saturating_mul(2);
            let dressed = drawn_width_pt(bundle_um.saturating_add(walls));
            let piece = part(&line, fraction(covering.start_um), fraction(covering.end_um));
            let middle = point_on(&line, (fraction(covering.start_um) + fraction(covering.end_um)) / 2.0).0;
            let response =
                ui.interact(Rect::from_center_size(middle, Vec2::splat(6.0)), ui.scope_id().with(("harness_covering", covering.id)), Sense::hover());
            pcbcraft_chrome::automation::publish(ui, &response, format!("harness.layout.covering.{}", covering.id));
            if chosen.contains(&covering.id) {
                polyline(&painter, &piece, Stroke::new(dressed + 4.0, t.accent));
            }
            for pair in piece.windows(2) {
                painter.line_segment([pair[0], pair[1]], Stroke::new(dressed, dim(covering_color(covering.kind))));
                paint_texture(&painter, covering.kind, pair[0], pair[1], dressed, &dim);
            }
            widths.insert(segment.id, dressed);
        }
        // Lit wires stay visible through the dress, in their own place inside the bundle.
        if !segment.coverings.is_empty() && harness.wires.iter().any(|wire| is_lit(wire.id) && wire.path.contains(&segment.id)) {
            paint_bands(&painter, &bands(harness, segment.id, &is_lit), &line, width, &dim, true);
        }
        lines.insert(segment.id, line);
    }
    // A second pass for the names, length tags and dress marks, so no bundle paints over them.
    // Names and tags keep clear of each other, and of the node marks where there is room.
    let mut labels: Vec<Rect> = Vec::new();
    // The length tag of each segment drawn off its length, where the scale view puts its Fit button.
    let mut off_scale: Vec<(&Segment, Rect)> = Vec::new();
    let mut clips: Vec<(&pcbcraft_engine::harness::model::Clip, Rect)> = Vec::new();
    let mut flags: Vec<(&pcbcraft_engine::harness::model::Label, Rect)> = Vec::new();
    let mut avoid: Vec<Rect> =
        harness.nodes.iter().map(|node| Rect::from_center_size(view.screen(node.position), vec2(NODE * 4.0, NODE * 4.0))).collect();
    // The clip marks and their names, so no bundle name or length tag lands on them.
    let clip_boxes: Vec<Rect> = harness
        .clips
        .iter()
        .filter(|_| overlay.view.inline)
        .filter_map(|clip| {
            let segment = harness.segments.iter().find(|segment| segment.id == clip.segment)?;
            let line = lines.get(&segment.id)?;
            let outer = widths.get(&segment.id).copied().unwrap_or(4.0);
            let (at, dir) = point_on(line, (clip.at_um as f32 / segment.length.nominal_um.max(1) as f32).clamp(0.0, 1.0));
            let across = dir.rot90();
            let below = if across.y < 0.0 { -across } else { across };
            let size = painter.layout_no_wrap(clip.designator.clone(), super::style::small(), t.text).size();
            let name = Rect::from_center_size(at + below * (outer / 2.0 + 22.0), size + vec2(6.0, 2.0));
            Some(name.union(Rect::from_center_size(at, Vec2::splat(outer + 10.0))))
        })
        .collect();
    avoid.extend(clip_boxes);
    // The label flags too: a label sits where it is fixed on the bundle, so the tags move instead.
    for label in harness.labels.iter().filter(|_| overlay.view.inline) {
        let pcbcraft_engine::harness::model::LabelOn::Segment(on, um) = label.on else { continue };
        let Some((segment, line)) = harness.segments.iter().find(|segment| segment.id == on).zip(lines.get(&on)) else { continue };
        let text = format!("{} {}", label.designator, label.text);
        let size = painter.layout_no_wrap(text, super::style::small(), t.text).size();
        avoid.push(label_flag(line, widths.get(&on).copied().unwrap_or(4.0), segment, um, size).1);
    }
    for segment in &harness.segments {
        let Some(line) = lines.get(&segment.id) else { continue };
        let fraction = |um: i64| (um as f32 / segment.length.nominal_um.max(1) as f32).clamp(0.0, 1.0);
        let (_, dir) = point_on(line, 0.5);
        let across = dir.rot90();
        let below = if across.y < 0.0 { -across } else { across };
        let outer = widths.get(&segment.id).copied().unwrap_or(4.0);
        let name = harness.segment_name(segment);
        let name_size = painter.layout_no_wrap(name.clone(), super::style::small(), t.text_dim).size();
        // The length tag goes under the dress marks, so a clip or label at mid-segment stays readable.
        let galley = painter.layout_no_wrap(with_tolerance(&segment.length), super::style::small(), t.text);
        let shown_name = if overlay.view.ids { name_size } else { Vec2::ZERO };
        let (center, dir, name_box, rect) = label_spot(line, outer, shown_name, galley.size() + vec2(8.0, 4.0), &labels, &avoid);
        if overlay.view.ids {
            // The bundle name runs along the segment on the side away from the length tag.
            along_text(&painter, name, center, dir, dim(t.text_dim));
            labels.push(name_box);
        }
        labels.push(rect);
        avoid.extend([name_box, rect]);
        painter.rect_filled(rect, 3.0, t.panel);
        painter.galley(rect.min + vec2(4.0, 2.0), galley, t.text);
        if overlay.view.scale && pcbcraft_engine::harness::drawing::off_scale(harness, segment) {
            // An amber hatch across the bundle: the drawing is not to scale here.
            for pair in line.windows(2) {
                let (along, length) = ((pair[1] - pair[0]).normalized(), (pair[1] - pair[0]).length());
                let reach = along.rot90() * (outer / 2.0 + 3.0);
                for step in (0..).map(|step| 4.0 + step as f32 * 9.0).take_while(|step| *step < length) {
                    let at = pair[0] + along * step;
                    painter.line_segment([at - reach - along * 3.0, at + reach + along * 3.0], Stroke::new(1.5, OFF_SCALE));
                }
            }
            off_scale.push((segment, rect));
        }
        if overlay.view.warnings && overlay.warned.contains(&segment.id) {
            painter.circle_filled(rect.right_top(), 4.0, WARNING);
        }
        if !overlay.view.inline {
            continue;
        }
        for clip in harness.clips.iter().filter(|clip| clip.segment == segment.id) {
            let (at, dir) = point_on(line, fraction(clip.at_um));
            let across = dir.rot90();
            let mark = if chosen.contains(&clip.id) { t.accent } else { dim(t.text) };
            painter.line_segment([at - across * (outer / 2.0 + 5.0), at + across * (outer / 2.0 + 5.0)], Stroke::new(3.0, mark));
            // The length tag sits above the segment, so the clip name goes on the lower side.
            let galley = painter.layout_no_wrap(clip.designator.clone(), super::style::small(), t.text);
            let name = Rect::from_center_size(at + below * (outer / 2.0 + 22.0), galley.size() + vec2(6.0, 2.0));
            painter.rect_filled(name, 2.0, t.panel);
            painter.galley(name.min + vec2(3.0, 1.0), galley, t.text);
            clips.push((clip, name));
        }
        for label in &harness.labels {
            let pcbcraft_engine::harness::model::LabelOn::Segment(on, um) = label.on else { continue };
            if on != segment.id {
                continue;
            }
            let galley = painter.layout_no_wrap(format!("{} {}", label.designator, label.text), super::style::small(), t.text);
            let ((at, tip), flag) = label_flag(line, outer, segment, um, galley.size());
            painter.line_segment([at, tip], Stroke::new(1.0, t.text));
            painter.rect_filled(flag, 2.0, t.accent_soft);
            if chosen.contains(&label.id) {
                painter.rect_stroke(flag, 2.0, Stroke::new(2.0, t.accent), egui::StrokeKind::Outside);
            }
            painter.galley(flag.min + vec2(4.0, 2.0), galley, t.text);
            flags.push((label, flag));
        }
    }
    // A selected wire runs alone along the bundle centres.
    for wire in alone.iter().filter(|wire| plugs.is_empty() && !wire.path.is_empty()) {
        for line in wire.path.iter().filter_map(|id| lines.get(id)) {
            if black_or_white(&wire.color) {
                polyline(&painter, line, Stroke::new(4.5, OUTLINE));
            }
            polyline(&painter, line, Stroke::new(3.0, wire_color(&wire.color)));
        }
    }
    let mut action = None;
    // A label's flag picks it, for the Properties card and Delete; a drag moves it along its segment.
    for (label, flag) in flags {
        let response = ui.interact(flag, ui.scope_id().with(("harness_label", label.id)), Sense::click_and_drag());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.layout.label.{}", label.designator));
        if response.clicked() {
            action = Some(Action::Select(Some(label.id)));
        }
        let pcbcraft_engine::harness::model::LabelOn::Segment(on, from_um) = label.on else { continue };
        let Some((segment, line)) = harness.segments.iter().find(|segment| segment.id == on).and_then(|segment| Some((segment, lines.get(&on)?)))
        else {
            continue;
        };
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if response.drag_stopped()
            && let Some(end) = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos()))
            && let Some(pressed) = pressed_at(ui)
        {
            // From the saved place: the label drawn this frame already follows the pointer.
            let from_um = match saved.labels.iter().find(|item| item.id == label.id).map(|item| item.on) {
                Some(pcbcraft_engine::harness::model::LabelOn::Segment(_, at_um)) => at_um,
                _ => from_um,
            };
            // Whole millimetres, as a dropped clip.
            let length = segment.length.nominal_um.max(1);
            let at = slid(line, from_um as f32 / length as f32, pressed, end);
            let at_um = ((length as f64 * f64::from(at)) / 1000.0).round() as i64 * 1000;
            let at_um = at_um.clamp(0, segment.length.nominal_um);
            let before = saved.labels.iter().find(|item| item.id == label.id).map(|item| item.on);
            if before != Some(pcbcraft_engine::harness::model::LabelOn::Segment(on, at_um)) {
                view.hold(ui.ctx(), saved, area, ui.clip_rect());
                action = Some(Action::Command(
                    pcbcraft_engine::harness::commands::SET_ITEM,
                    serde_json::json!({"item":label.id,"fields":{"at_um":at_um}}),
                ));
            }
        }
    }
    // A clip's name picks it, a drag moves it along its segment, a right click opens its menu.
    for (clip, name) in clips {
        let response = ui.interact(name, ui.scope_id().with(("harness_clip", clip.id)), Sense::click_and_drag());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.layout.clip.{}", clip.designator));
        if response.clicked() {
            action = Some(Action::Select(Some(clip.id)));
        }
        let run = harness.segments.iter().find(|segment| segment.id == clip.segment).and_then(|segment| Some((segment, lines.get(&segment.id)?)));
        if let Some((segment, line)) = run {
            let dropped = |end: Pos2| ((segment.length.nominal_um as f64 * f64::from(project(line, end).0)) / 1000.0).round() as i64 * 1000;
            if response.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            if response.drag_stopped()
                && let Some(end) = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos()))
            {
                let at_um = dropped(end).clamp(0, segment.length.nominal_um);
                let before = saved.clips.iter().find(|item| item.id == clip.id).map_or(clip.at_um, |item| item.at_um);
                if at_um != before {
                    view.hold(ui.ctx(), saved, area, ui.clip_rect());
                    action = Some(Action::Command(
                        pcbcraft_engine::harness::commands::SET_ITEM,
                        serde_json::json!({"item":clip.id,"fields":{"at_um":at_um}}),
                    ));
                }
            }
        }
        if let Some(picked) = menus::on(&response, overlay, "clip", &clip.designator, |ui| menus::clip(ui, clip)) {
            action = Some(picked);
        }
    }
    for (segment, tag) in off_scale {
        let beside = Rect::from_min_size(tag.right_top() + vec2(4.0, 0.0), vec2(44.0, tag.height()));
        let fit = ui.scope_builder(egui::UiBuilder::new().max_rect(beside), |ui| pcbcraft_chrome::controls::small_button(ui, "Fit")).inner;
        pcbcraft_chrome::automation::publish(ui, &fit, format!("harness.layout.fit.{}", harness.segment_name(segment)));
        if fit.on_hover_text("Move the far end so the drawn length matches the nominal length").clicked() {
            action = Some(Action::FitSegment(segment.id));
        }
    }
    // The node a node drag started on, kept across frames.
    let join_key = ui.scope_id().with("harness_join");
    let joining = ui.data(|data| data.get_temp::<Uuid>(join_key));
    let mut items: Vec<Rect> = Vec::new();
    let mut connector_bounds = BTreeMap::new();
    let picture_for = |ui: &Ui, id: Uuid| {
        if !overlay.view.pictures && !overlay.view.photos {
            return None;
        }
        let plug = harness.plugs.iter().find(|p| p.id == id)?;
        let loads = overlay.loads.iter().find(|loaded| loaded.plug == id)?;
        super::canvas::ConnectorPicture::new(ui, plug, loads, overlay)
    };
    let selected_wires: Vec<_> = alone.iter().map(|wire| wire.designator.as_str()).collect();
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
        let response = ui.interact(hit, ui.scope_id().with(("harness_node", node.id)), Sense::click_and_drag());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.layout.node.{}", node.name));
        // Each segment at the node, as the direction toward it and its drawn width.
        let arms: Vec<(Vec2, f32, Option<CoveringKind>)> = harness
            .segments
            .iter()
            .filter(|segment| segment.from == node.id || segment.to == node.id)
            .filter_map(|segment| {
                let line = lines.get(&segment.id)?;
                let next = if segment.from == node.id { *line.get(1)? } else { *line.get(line.len().checked_sub(2)?)? };
                Some(((next - point).normalized(), widths.get(&segment.id).copied().unwrap_or(4.0), touching(segment, node.id)))
            })
            .collect();
        let chosen_here = plug.is_some_and(|plug| chosen.contains(&plug.id)) || chosen.contains(&node.id);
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
        if overlay.view.warnings && plug.is_some_and(|plug| overlay.warned.contains(&plug.id)) {
            painter.circle_filled(point + vec2(NODE + 4.0, -NODE - 4.0), 4.0, WARNING);
        }
        if marked || response.hovered() || joining.is_some_and(|from| from != node.id && response.contains_pointer()) {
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
        let caption = painter.text(point + away * reach, anchor, caption, super::style::small(), t.text);
        // The item box: the node mark, the plug body out past it and the caption.
        let body = if plug.is_some() { Rect::from_center_size(point, vec2(64.0, 64.0)) } else { hit };
        let mut item = body.union(caption);
        if let Some(plug) = plug
            && let Some(picture) = picture_for(ui, plug.id)
        {
            let rect = picture_spot(item, picture.size(CONNECTOR_PICTURE), area, &avoid);
            let picked = picture.paint(ui, rect, &selected_wires, chosen_here, "harness.layout.face");
            action = picked.or(action);
            avoid.push(rect);
            item = item.union(rect);
            connector_bounds.insert(node.id, item);
        }
        items.push(item);
        let boxed = ui.interact(item, ui.scope_id().with(("harness_node_item", node.id)), Sense::hover());
        pcbcraft_chrome::automation::publish(ui, &boxed, format!("harness.layout.item.{}", node.name));
        if response.clicked() {
            action = Some(Action::Node(node.name.clone()));
        }
        if let Some(picked) = menus::on(&response, overlay, "node", &node.name, |ui| menus::node(ui, node)) {
            action = Some(picked);
        }
        // A drag from this node to another joins them with a segment.
        if response.drag_started() {
            ui.data_mut(|data| data.insert_temp(join_key, node.id));
        }
        if response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            // Over another node the node waits at its place and a dashed line shows the join.
            if !follows(node.id)
                && let Some(pointer) = response.interact_pointer_pos()
            {
                painter.add(Shape::dashed_line(&[point, pointer], Stroke::new(2.0, t.accent), 6.0, 4.0));
            }
        }
        if response.drag_stopped() {
            ui.data_mut(|data| data.remove::<Uuid>(join_key));
            let end = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos()));
            // Where the node stood before the drag, and where it was taken.
            let home = saved.nodes.iter().find(|item| item.id == node.id).map_or(point, |item| view.screen(item.position));
            let grab = ui.data(|data| data.get_temp::<(Uuid, Vec2)>(grab_key)).filter(|(of, _)| *of == node.id).map_or(Vec2::ZERO, |(_, grab)| grab);
            let target = end.and_then(|end| {
                saved
                    .nodes
                    .iter()
                    .filter(|other| other.id != node.id)
                    .map(|other| (other, view.screen(other.position).distance(end)))
                    .filter(|(_, distance)| *distance <= NODE * 2.0)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
            });
            if let Some((other, _)) = target {
                let from = saved.nodes.iter().find(|item| item.id == node.id).map_or(node.position, |item| item.position);
                let drawn = ((other.position[0] - from[0]) as f64).hypot((other.position[1] - from[1]) as f64).round() as i64;
                action = Some(Action::Join(node.name.clone(), other.name.clone(), drawn));
            } else if let Some(end) = end.map(|end| end + grab).filter(|end| end.distance(home) > 1.0) {
                // Dropped on no node: the node moves there, and the view stays as it is.
                view.hold(ui.ctx(), saved, area, ui.clip_rect());
                action = Some(Action::Moved(node.id, view.drawing(end)));
            }
        }
    }
    // Plugs and splices with no node yet show as dashed chips in the columns of the wiring
    // canvas, so a layout can be built by hand: the Node tool drops a node on the one clicked.
    let right = pcbcraft_engine::harness::wiring::right_connectors(harness);
    let plugs_here = harness.plugs.iter().map(|plug| {
        let column = if plug.kind == PlugKind::Terminal || right.contains(&plug.id) { 2 } else { 0 };
        (NodeAt::Plug(plug.id), plug.id, plug.designator.as_str(), column)
    });
    let splices_here = harness.splices.iter().map(|splice| (NodeAt::Splice(splice.id), splice.id, splice.designator.as_str(), 1));
    let mut rows = [0.0_f32; 3];
    for (at, id, designator, column) in plugs_here.chain(splices_here) {
        if harness.nodes.iter().any(|node| node.at == Some(at)) {
            continue;
        }
        let galley = painter.layout_no_wrap(designator.to_owned(), super::style::small(), t.text);
        let title = galley.size() + vec2(14.0, 8.0);
        let picture = picture_for(ui, id);
        let size = picture.as_ref().map_or(title, |picture| {
            let body = picture.size(CONNECTOR_PICTURE) + Vec2::splat(8.0);
            vec2(title.x.max(body.x), title.y + body.y)
        });
        let x = [area.left() + 10.0, area.center().x - size.x / 2.0, area.right() - 10.0 - size.x][column];
        let chip = Rect::from_min_size(Pos2::new(x, area.top() + 10.0 + rows[column]), size);
        rows[column] += size.y + 6.0;
        let heading = Rect::from_min_size(chip.min, vec2(chip.width(), title.y));
        let response = ui.interact(heading, ui.scope_id().with(("harness_unplaced", id)), Sense::click());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.layout.unplaced.{designator}"));
        painter.rect_filled(chip, 4.0, if response.hovered() { t.hover } else { t.panel });
        let corners = [chip.left_top(), chip.right_top(), chip.right_bottom(), chip.left_bottom(), chip.left_top()];
        painter.extend(Shape::dashed_line(&corners, Stroke::new(1.0, if chosen.contains(&id) { t.accent } else { t.text_dim }), 4.0, 3.0));
        painter.galley(chip.min + vec2(7.0, 4.0), galley, t.text);
        if let Some(picture) = picture {
            let rect = Rect::from_min_size(chip.min + vec2(4.0, title.y + 4.0), picture.size(CONNECTOR_PICTURE));
            let picked = picture.paint(ui, rect, &selected_wires, chosen.contains(&id), "harness.layout.face");
            action = picked.or(action);
        }
        items.push(chip);
        if response.clicked() {
            action = Some(Action::Unplaced(designator.to_owned(), id, view.drawing(heading.center())));
        }
        response.on_hover_text(format!("{designator} has no node. Pick Layout > Topology > Node and click it, or use Auto layout."));
    }
    // The bend points of a selected segment: drag one to move it, double-click it to remove it.
    for segment in harness.segments.iter().filter(|segment| chosen.contains(&segment.id)) {
        for (index, bend) in segment.waypoints.iter().enumerate() {
            let point = view.screen(*bend);
            let handle = ui.interact(
                Rect::from_center_size(point, vec2(10.0, 10.0)),
                ui.scope_id().with(("harness_bend", segment.id, index)),
                Sense::click_and_drag(),
            );
            pcbcraft_chrome::automation::publish(ui, &handle, format!("harness.layout.bend.{}.{index}", harness.segment_name(segment)));
            let shown = if handle.dragged() { handle.interact_pointer_pos().unwrap_or(point) } else { point };
            painter.rect_filled(Rect::from_center_size(shown, vec2(8.0, 8.0)), 1.0, t.accent);
            if handle.double_clicked() {
                let mut points = segment.waypoints.clone();
                points.remove(index);
                action = Some(Action::Waypoints(segment.id, points));
            } else if handle.drag_stopped()
                && let Some(end) = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos()))
            {
                let mut points = segment.waypoints.clone();
                points[index] = view.drawing(end);
                action = Some(Action::Waypoints(segment.id, points));
            }
        }
    }
    let pointer = background.interact_pointer_pos();
    // A double click on a segment adds a bend point there; a right click splits it with a node.
    // The first click of a double click selects the segment, and its cross-section card moves the
    // drawing: the second click then lands beside the segment. So the bend goes where the first hit.
    let first_key = background.id.with("first_click");
    let now = ui.input(|input| input.time);
    let first = ui.data(|data| data.get_temp::<(String, usize, [i64; 2], f64)>(first_key)).filter(|(.., at)| now - at < 0.5);
    let hit = |pointer: Pos2| nearest(harness, &view, pointer).map(|(name, _, piece)| (name, piece, view.drawing(pointer), now));
    // That second click can also land on the card itself, so with a first hit any double click counts.
    let twice = background.double_clicked() || first.is_some() && ui.input(|input| input.pointer.button_double_clicked(egui::PointerButton::Primary));
    if action.is_none()
        && twice
        && let Some((name, piece, at, _)) = first.clone().or_else(|| pointer.and_then(hit))
        && let Some(segment) = harness.segment(&name)
    {
        let mut points = segment.waypoints.clone();
        points.insert(piece.min(points.len()), at);
        action = Some(Action::Waypoints(segment.id, points));
    }
    if twice {
        ui.data_mut(|data| data.remove::<(String, usize, [i64; 2], f64)>(first_key));
    } else if background.clicked() {
        match pointer.and_then(hit) {
            Some(found) => _ = ui.data_mut(|data| data.insert_temp(first_key, found)),
            None => ui.data_mut(|data| data.remove::<(String, usize, [i64; 2], f64)>(first_key)),
        }
    }
    // A right click on a segment opens its menu: split it there, add a bend point, fit, delete.
    let on_segment = |pointer: Pos2| {
        let (name, fraction, piece) = nearest(harness, &view, pointer)?;
        let line = harness.segment(&name).and_then(|segment| lines.get(&segment.id))?;
        Some(menus::OnSegment { name, fraction, piece, pointer: view.drawing(pointer), on_line: view.drawing(point_on(line, fraction).0) })
    };
    let rows = |ui: &mut Ui, at: &menus::OnSegment| harness.segment(&at.name).and_then(|segment| menus::segment(ui, harness, segment, at));
    if let Some(picked) = menus::at_pointer(ui, &background, overlay, on_segment, |at| format!("segment:{}", at.name), rows)
        && action.is_none()
    {
        action = Some(picked);
    }
    if action.is_none()
        && background.clicked()
        && let Some(pointer) = pointer
    {
        action = Some(match nearest(harness, &view, pointer) {
            Some((segment, fraction, _)) => {
                let covering = harness.segment(&segment).filter(|_| selecting).and_then(|s| covering_at(s, fraction));
                covering.map_or_else(|| Action::Segment(segment, fraction, view.drawing(pointer)), |c| Action::Select(Some(c.id)))
            }
            None => Action::Layout(view.drawing(pointer)),
        });
    }
    // The press origin is gone on the release frame, so keep where the drag started.
    let key = background.id.with("drag_start");
    if background.drag_started()
        && let Some(origin) = super::camera::local(ui, ui.input(|input| input.pointer.press_origin()))
    {
        ui.data_mut(|data| data.insert_temp(key, origin));
    }
    let start = ui.data(|data| data.get_temp::<Pos2>(key));
    let range = |start: Pos2, end: Pos2| {
        let (name, from, _) = nearest(harness, &view, start)?;
        let line = harness.segment(&name).and_then(|segment| lines.get(&segment.id))?;
        Some((name, from, project(line, end).0, line))
    };
    if background.dragged()
        && let (Some(start), Some(now)) = (start, background.interact_pointer_pos())
        && let Some((name, from, to, line)) = range(start, now)
    {
        // Preview the range a drag along a segment covers.
        let covering = palette::range(t.accent);
        let mut range = (from.min(to), from.max(to));
        if selecting
            && let Some(s) = harness.segment(&name)
            && let Some((_, start, end)) = translated_range(s, from, to)
        {
            range = (start as f32 / s.length.nominal_um as f32, end as f32 / s.length.nominal_um as f32);
        }
        polyline(&painter, &part(line, range.0, range.1), Stroke::new(10.0, covering));
    }
    if background.drag_stopped()
        && let (Some(start), Some(end)) = (start, super::camera::local(ui, ui.input(|input| input.pointer.latest_pos())))
        && let Some((name, from, to, _)) = range(start, end)
    {
        action = Some(if selecting && let Some((id, start, end)) = harness.segment(&name).and_then(|s| translated_range(s, from, to)) {
            Action::MoveCovering(id, start, end)
        } else {
            Action::Range(name, from, to)
        });
    }
    if background.drag_stopped() {
        ui.data_mut(|data| data.remove::<Pos2>(key));
    }
    ui.data_mut(|data| data.insert_temp(egui::Id::unique(ITEMS), items));
    // Where each item is drawn, for Zoom to selection and the Browser: a node, the plug or splice
    // at it, a segment, and a routed wire as the segments it runs on.
    let mut drawn: Vec<(Uuid, Rect)> = lines.iter().map(|(id, line)| (*id, Rect::from_points(line))).collect();
    for segment in &harness.segments {
        if let Some(line) = lines.get(&segment.id) {
            let len = segment.length.nominal_um.max(1) as f32;
            for c in &segment.coverings {
                drawn.push((c.id, Rect::from_points(&part(line, c.start_um as f32 / len, c.end_um as f32 / len)).expand(4.0)));
            }
        }
    }
    for node in &harness.nodes {
        let spot =
            connector_bounds.get(&node.id).copied().unwrap_or_else(|| Rect::from_center_size(view.screen(node.position), Vec2::splat(6.0 * NODE)));
        drawn.push((node.id, spot));
        if let Some(pcbcraft_engine::harness::model::NodeAt::Plug(id) | pcbcraft_engine::harness::model::NodeAt::Splice(id)) = node.at {
            drawn.push((id, spot));
        }
    }
    for wire in &harness.wires {
        let path = wire.path.iter().filter_map(|segment| lines.get(segment)).fold(Rect::NOTHING, |all, line| all.union(Rect::from_points(line)));
        if path.is_positive() {
            drawn.push((wire.id, path));
        }
    }
    super::camera::remember(ui, drawn);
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
