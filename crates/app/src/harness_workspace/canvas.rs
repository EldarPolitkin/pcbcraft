//! The wiring canvas: each plug is a box with its numbered cavities, each wire a curve in its
//! insulation colour between two cavities. Connectors stack on the left, terminals on the right,
//! splices are filled dots in the middle column, and an open end is a ring a short way out from its
//! cavity. A spare wire is dashed. A cable draws a jacket band over its members, a twisted pair a
//! twist glyph and a shield a dashed band; a plugged cavity shows a filled square. A plug mated
//! with a board header shows a `mates J1` badge. Cavities, plugs and wires are click targets;
//! cavities publish `harness.canvas.cavity.<plug>.<cavity>`, and a right click opens the cavity
//! menu with `harness.canvas.plug_cavity`. The Trace tool's wires draw in the selection outline
//! and its cavities get an accent fill. A drag from one cavity to another draws a wire; a Ctrl-drag
//! moves the first cavity's wires to the second, with dots running along them while the rest dims.
//! Dashes mean a spare wire only: a wire not yet routed on the layout stays solid and gets a
//! hollow diamond after its name (`harness.canvas.unrouted.<wire>`, the Unrouted view toggle).
//! A plug card drags by its title and a splice by its dot; the drop saves the place as one
//! `harness.set_item` (`position`). A shield with a termination draws its drain lead to it.
//! A double click on a wire adds a bend point; a
//! selected wire shows its bend points, which drag to move and double-click to remove.
//! Each connector card lists its cavities as number, signal and a round handle where a wire ends;
//! a signal that came over the net shows dim and slanted, a not-connected cavity a dim `n.c.`.
//! A card turns in 90 degree steps and takes its own width. Connectors wired to a connector of the
//! left column stand in the right column, wires toward the left. A striped wire shows its stripe
//! as dashes, its ident bands as boxes near each end. Diodes and resistors sit on their wire with
//! an ID box above; notes and pictures sit where they were put; frames box their plugs under a
//! header with collapse and lock buttons. Ctrl+V on a clicked cavity fills the signal column down
//! from it as one `harness.set_signals`.
mod connector_picture;
pub(super) use connector_picture::ConnectorPicture;

use super::{
    Action, face, menus,
    section::{Overlay, WARNING},
};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};
use pcbcraft_chrome::theme::harness::{CABLE, JACKET_WIDTH};
use pcbcraft_engine::harness::{
    Harness,
    config::{Drawing, PlugLoads},
    model::{End, Frame, GroupKind, InlineKind, Plug, PlugKind},
    wiring::{Signal, signals},
};
use serde_json::json;
use std::collections::BTreeMap;
use uuid::Uuid;

const BOX_WIDTH: f32 = 150.0;
const HEADER: f32 = 24.0;
const ROW: f32 = 20.0;
const GAP: f32 = 18.0;
const MARGIN: f32 = 20.0;
/// The pick distance to a wire curve, in points.
const WIRE_PICK: f32 = 6.0;
/// How far an open wire end sits out from its cavity, in points.
const OPEN_REACH: f32 = 70.0;
/// The radius of a splice dot, in points.
const SPLICE_DOT: f32 = 6.0;
/// How far in from a wire's end its end handle sits, in points: clear of the cavity row and the
/// splice dot there.
const END_HANDLE_INSET: f32 = 16.0;
/// The width of one cavity cell of a card turned 90 or 270 degrees, in points.
const CELL: f32 = 52.0;
/// The height of a frame's header bar, in points.
const FRAME_BAR: f32 = 22.0;
/// The widest a note's text runs before it wraps, in points.
const NOTE_WIDTH: f32 = 180.0;
/// The height of one part pill row under a card's cavities, in points.
const PILL: f32 = 18.0;
/// The width of the pinout card, in points.
const PINOUT_WIDTH: f32 = 200.0;
/// The most the face on the pinout card stands tall.
const PINOUT_HEIGHT: f32 = 240.0;
/// How many of a cable core's 24 steps it takes, from each plug, to join the cable's one line.
const FAN: usize = 6;

/// The painted colour of a wire colour code (DIN IEC 60757 two-letter codes, or a few names).
/// Unknown codes paint grey.
pub(crate) fn wire_color(code: &str) -> Color32 {
    let [r, g, b] = pcbcraft_engine::harness::wiring::wire_rgb(code);
    Color32::from_rgb(r, g, b)
}

/// A plug card as drawn: its rect, the way its wires leave (a unit step right, left, down or up)
/// and whether it is hidden inside a collapsed frame.
#[derive(Clone, Copy, Debug)]
struct Card {
    rect: Rect,
    out: Vec2,
    /// Space between the header and the cavity row of a downward-facing rotated plug.
    picture: f32,
}

impl Card {
    /// Whether the cavities run across the card (turned 90 or 270 degrees) instead of down it.
    fn across(&self) -> bool {
        self.out.y != 0.0
    }

    /// The header bar: on top, or at the bottom when the wires leave upward.
    fn header(&self) -> Rect {
        if self.out.y < 0.0 {
            Rect::from_min_max(Pos2::new(self.rect.left(), self.rect.bottom() - HEADER), self.rect.max)
        } else {
            Rect::from_min_size(self.rect.min, vec2(self.rect.width(), HEADER))
        }
    }

    /// The rect of cavity `index`: a row down the card, or a cell across it.
    fn row(&self, index: usize) -> Rect {
        if self.across() {
            let top = if self.out.y < 0.0 { self.rect.top() + 3.0 } else { self.rect.top() + HEADER + self.picture };
            Rect::from_min_size(Pos2::new(self.rect.left() + 6.0 + CELL * index as f32, top), vec2(CELL, 2.0 * ROW))
        } else {
            Rect::from_min_size(Pos2::new(self.rect.left(), self.rect.top() + HEADER + ROW * index as f32), vec2(self.rect.width(), ROW))
        }
    }

    /// The handle point of cavity row `row`, on the side the wires leave.
    fn pin(&self, row: Rect) -> Pos2 {
        match (self.out.x > 0.0, self.out.x < 0.0, self.out.y > 0.0) {
            (true, _, _) => row.right_center(),
            (_, true, _) => row.left_center(),
            (_, _, true) => row.center_bottom(),
            _ => row.center_top(),
        }
    }
}

/// The mating-face pinout card of the chosen plug (or the plug a chosen wire ends on): its
/// picture from `harness.cavity_loads`, the outline to scale and a circle per cavity, ringed in the wire colour where a
/// wire ends and filled in it where the wire (or the whole plug) is chosen. It docks in the corner
/// of `area` that covers least of `taken`.
fn pinout(ui: &mut Ui, harness: &Harness, area: Rect, chosen: &[Uuid], overlay: &Overlay, taken: &[Rect]) -> Option<Action> {
    if overlay.view.photos && !overlay.view.pictures {
        return None;
    }
    let wires: Vec<&str> = harness.wires.iter().filter(|wire| chosen.contains(&wire.id)).map(|wire| wire.designator.as_str()).collect();
    // The chosen plug first; of the plugs a chosen wire ends on, one with its part's own drawing.
    let picked = |loads: &&PlugLoads| {
        chosen.contains(&loads.plug) || loads.cavities.iter().any(|cavity| cavity.wire.as_deref().is_some_and(|wire| wires.contains(&wire)))
    };
    let order = |loads: &&PlugLoads| (!chosen.contains(&loads.plug), loads.source != "part");
    let loads = overlay.loads.iter().filter(picked).min_by_key(order)?;
    let drawing = loads.drawing.as_ref()?;
    let t = pcbcraft_chrome::Tokens::get();
    // A tall face (a single-row header seen end on) is held to the card's most height; a dense
    // one widens the card until its numbers are readable.
    let fit = face::fit(drawing, face::label_side(ui.painter(), drawing), PINOUT_WIDTH - 24.0, PINOUT_HEIGHT);
    let size = vec2(PINOUT_WIDTH.max(fit.size.x + 24.0), fit.size.y + 44.0);
    // The low corners keep above the summary line and the view toggles, as the section card does.
    let low = area.bottom() - ROW - 12.0 - size.y;
    let (left, right) = (area.left() + 8.0, area.right() - 8.0 - size.x);
    let corners = [Pos2::new(right, low), Pos2::new(right, area.top() + 8.0), Pos2::new(left, low), Pos2::new(left, area.top() + 8.0)];
    let covered = |card: &Rect| taken.iter().map(|item| card.intersect(*item)).filter(|cut| cut.is_positive()).map(|cut| cut.area()).sum::<f32>();
    let rect = corners.map(|min| Rect::from_min_size(min, size)).into_iter().min_by(|a, b| covered(a).total_cmp(&covered(b))).unwrap_or(area);
    let card = ui.interact(rect, ui.scope_id().with("harness_pinout"), Sense::click());
    pcbcraft_chrome::automation::publish(ui, &card, "harness.pinout.card");
    let painter = ui.painter_at(rect);
    painter.rect(rect, 6.0, t.panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    painter.text(
        rect.left_top() + vec2(10.0, 8.0),
        egui::Align2::LEFT_TOP,
        format!("{} mating face", loads.designator),
        super::style::body(),
        t.text,
    );
    let whole = chosen.contains(&loads.plug);
    draw_pins(ui, &painter, rect.left_top() + vec2(12.0, 32.0), &fit, loads, drawing, &wires, whole, "harness.pinout")
}

/// Maximum height of the pictures on each capture card.
const PICTURE: f32 = 70.0;

/// Paint the mating face `drawing` of the plug of `loads`, fitted as `fit`, with its top-left
/// corner at `origin`: the outline and a numbered circle per cavity, ringed in the wire colour
/// where a wire ends and filled in it where that wire is one of `wires` or the `whole` plug is
/// chosen. Each cavity publishes `<handle>.<plug>.<cavity>`, the picture `<handle>_area.<plug>`.
#[allow(clippy::too_many_arguments)]
fn draw_pins(
    ui: &Ui,
    painter: &egui::Painter,
    origin: Pos2,
    fit: &face::Fit,
    loads: &PlugLoads,
    drawing: &Drawing,
    wires: &[&str],
    whole: bool,
    handle: &str,
) -> Option<Action> {
    let mut action = None;
    let t = pcbcraft_chrome::Tokens::get();
    let area = ui.interact(Rect::from_min_size(origin, fit.size), ui.scope_id().with((handle, loads.plug, "area")), Sense::hover());
    pcbcraft_chrome::automation::publish(ui, &area, format!("{handle}_area.{}", loads.designator));
    let pins = face::paint(painter, origin, fit, drawing, |face| {
        let cavity = loads.cavities.iter().find(|cavity| cavity.cavity == face.name);
        let color = cavity.and_then(|cavity| cavity.color.as_deref()).map(wire_color);
        let lit = cavity.and_then(|cavity| cavity.wire.as_deref()).is_some_and(|wire| whole || wires.contains(&wire));
        let fill = if lit { color.unwrap_or(t.accent) } else { t.canvas };
        (fill, Stroke::new(if color.is_some() { 2.0 } else { 1.0 }, color.unwrap_or(t.text_dim)))
    });
    for (face, rect) in drawing.cavities.iter().zip(pins) {
        let pin = ui
            .interact(rect, ui.scope_id().with((handle, loads.plug, &face.name)), Sense::click())
            .on_hover_text(format!("{}:{}", loads.designator, face.name));
        pcbcraft_chrome::automation::publish(ui, &pin, format!("{handle}.{}.{}", loads.designator, face.name));
        if pin.clicked() {
            action = Some(Action::Cavity(format!("{}:{}", loads.designator, face.name)));
        }
    }
    action
}

/// The box of a wire label of `size` on `line`: just above (then below) a point a quarter of the
/// way along, then further along and further off, at the first spot that meets no box in
/// `taken`; at worst the first spot. A cable `core` drawn with its jacket tries its two ends
/// first, where it runs alone, so its label stays off the jacket.
fn wire_label_spot(line: &[Pos2], size: Vec2, taken: &[Rect], core: bool) -> Rect {
    let spot = |fraction: f32, side: f32, push: f32| {
        let (at, _) = super::layout::point_on(line, fraction);
        Rect::from_center_size(at + vec2(0.0, side * (size.y / 2.0 + 4.0 + push)), size)
    };
    let ends: &[f32] = if core { &[0.05, 0.95, 0.09, 0.91] } else { &[] };
    let spots = (0..4).flat_map(|push| {
        ends.iter()
            .copied()
            .chain([0.25, 0.35, 0.15, 0.45, 0.55, 0.65])
            .flat_map(move |fraction| [-1.0, 1.0].map(|side| (fraction, side, push as f32 * 8.0)))
    });
    spots
        .map(|(fraction, side, push)| spot(fraction, side, push))
        .find(|rect| taken.iter().all(|other| !other.intersects(*rect)))
        .unwrap_or_else(|| spot(if core { 0.05 } else { 0.25 }, -1.0, 0.0))
}

/// The step `out` turned `degrees` clockwise on screen, in 90 degree steps.
fn turned(out: Vec2, degrees: u16) -> Vec2 {
    (0..(degrees / 90) % 4).fold(out, |step, _| vec2(-step.y, step.x))
}

/// The size of `plug`'s card: its own width (or the default), one row per cavity, or one cell
/// per cavity across when `across`.
/// Upright cards have part pill rows after their cavities. Pictures sit clear of all wire exits.
fn card_size(plug: &Plug, across: bool, pills: usize) -> Vec2 {
    let width = plug.card_width.map_or(BOX_WIDTH, |width| width as f32);
    let count = plug.cavities.len() as f32;
    if across {
        vec2(width.max(CELL * count + 12.0), HEADER + 2.0 * ROW + 6.0)
    } else {
        vec2(width, HEADER + ROW * count + 6.0 + PILL * pills as f32)
    }
}

/// A part pill: the item description, its MPN, whether a rule picked it, and the count it takes.
type Pill = (String, String, bool, u32);

/// The part pills of a plug's loads: one per item description and pick (automatic or by hand),
/// in load order, with the count it takes.
fn pill_groups(loads: &PlugLoads) -> Vec<Pill> {
    let mut groups: Vec<Pill> = Vec::new();
    for load in loads.accessories.iter().chain(loads.cavities.iter().flat_map(|cavity| cavity.loads.iter())) {
        match groups.iter_mut().find(|(text, _, auto, _)| *text == load.item.description && *auto == load.auto) {
            Some(group) => group.3 += load.qty,
            None => groups.push((load.item.description.clone(), load.item.mpn.clone(), load.auto, load.qty)),
        }
    }
    groups
}

/// Where each plug card sits: connectors in the left column with their wires leaving right,
/// terminals and connectors wired to the left column in the right column with their wires leaving
/// left, each turned by its own rotation, in designator order, wrapping to a new column pair when
/// a column is full.
///
/// A card dragged by hand stands where it was dropped (`Plug::position`, from the canvas corner);
/// its place in the column stays free, so the other cards do not jump. `moving` is the card being
/// dragged and how far, so its wires follow the pointer.
fn layout(
    harness: &Harness,
    area: Rect,
    pills: &BTreeMap<Uuid, Vec<Pill>>,
    pictures: &BTreeMap<Uuid, ConnectorPicture<'_>>,
    moving: Option<(Uuid, Vec2)>,
) -> BTreeMap<Uuid, Card> {
    let right = pcbcraft_engine::harness::wiring::right_connectors(harness);
    let mut cards = BTreeMap::new();
    // Room above the first card for a frame's header bar.
    let top = area.top() + MARGIN + if harness.frames.is_empty() { 0.0 } else { FRAME_BAR + 6.0 };
    for column in [0, 1] {
        let mut y = top;
        let mut shift = 0.0;
        // The widest card of the column being filled: the next column starts clear of it.
        let mut wide = BOX_WIDTH;
        let members = harness.plugs.iter().filter(|plug| (plug.kind == PlugKind::Terminal || right.contains(&plug.id)) == (column == 1));
        for plug in members {
            let out = turned(if column == 0 { vec2(1.0, 0.0) } else { vec2(-1.0, 0.0) }, plug.rotation);
            // shortcut: a card turned 90 or 270 degrees shows no pills (its wires leave past where they would sit); give it a side strip if wanted.
            let across = out.y != 0.0;
            let mut size = card_size(plug, across, if across { 0 } else { pills.get(&plug.id).map_or(0, Vec::len) });
            // A picture wider than the card (a dense face kept readable) widens the card.
            let face = pictures.get(&plug.id).map(|p| p.size(vec2(size.x - 16.0, PICTURE)));
            let picture = face.map_or(0.0, |face| face.y + 8.0);
            size = vec2(size.x.max(face.map_or(0.0, |face| face.x + 16.0)), size.y + picture);
            let x = if column == 0 { area.left() + MARGIN } else { (area.right() - MARGIN - size.x).max(area.left() + MARGIN + BOX_WIDTH + 120.0) };
            if y + size.y > area.bottom() - MARGIN && y > top {
                y = top;
                shift += if column == 0 { wide + GAP } else { -(wide + GAP) };
                wide = BOX_WIDTH;
            }
            wide = wide.max(size.x);
            let placed = plug.position.map_or(Pos2::new(x + shift, y), |um| from_um(area.min, um));
            let offset = moving.filter(|(item, _)| *item == plug.id).map_or(Vec2::ZERO, |(_, offset)| offset);
            cards.insert(plug.id, Card { rect: Rect::from_min_size(placed + offset, size), out, picture });
            y += size.y + GAP;
        }
    }
    cards
}

/// The rect of each frame: its plugs' cards boxed with a header bar above, or the header bar
/// alone at the first plug when collapsed.
fn frame_rects(harness: &Harness, cards: &BTreeMap<Uuid, Card>) -> BTreeMap<Uuid, Rect> {
    harness
        .frames
        .iter()
        .filter_map(|frame| {
            let mut inside = frame.members.iter().filter_map(|member| cards.get(member)).map(|card| card.rect);
            let first = inside.next()?;
            let rect = if frame.collapsed {
                Rect::from_min_size(first.min - vec2(10.0, FRAME_BAR + 6.0), vec2(first.width() + 20.0, FRAME_BAR + 12.0))
            } else {
                let all = inside.fold(first, |all, rect| all.union(rect));
                Rect::from_min_max(all.min - vec2(10.0, FRAME_BAR + 6.0), all.max + vec2(10.0, 10.0))
            };
            Some((frame.id, rect))
        })
        .collect()
}

/// Where each splice dot sits: a column in the middle of `area`, in designator order, or where it
/// was dropped by hand (`Splice::position`). `moving` is the splice being dragged and how far.
fn splice_points(harness: &Harness, area: Rect, moving: Option<(Uuid, Vec2)>) -> BTreeMap<Uuid, Pos2> {
    let step = (area.height() - 2.0 * MARGIN) / (harness.splices.len() as f32 + 1.0);
    harness
        .splices
        .iter()
        .enumerate()
        .map(|(index, splice)| {
            let column = Pos2::new(area.center().x, area.top() + MARGIN + step * (index as f32 + 1.0));
            let offset = moving.filter(|(item, _)| *item == splice.id).map_or(Vec2::ZERO, |(_, offset)| offset);
            (splice.id, splice.position.map_or(column, |um| from_um(area.min, um)) + offset)
        })
        .collect()
}

/// Follow a drag of movable item `item` (a plug card or a splice dot) on `response`: while it is
/// dragged the offset so far is kept under `key`, where the next paint reads it; true on the
/// frame the drag ends after the item moved.
fn drag_move(ui: &Ui, response: &egui::Response, key: egui::Id, item: Uuid) -> bool {
    if response.dragged() {
        let so_far = ui.data(|data| data.get_temp::<(Uuid, Vec2)>(key)).filter(|(moved, _)| *moved == item).map_or(Vec2::ZERO, |(_, offset)| offset);
        // Read the delta before the write: both lock the context.
        let offset = so_far + response.drag_delta();
        ui.data_mut(|data| data.insert_temp(key, (item, offset)));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    response.drag_stopped()
        && ui.data_mut(|data| data.remove_temp::<(Uuid, Vec2)>(key)).is_some_and(|(moved, offset)| moved == item && offset != Vec2::ZERO)
}

/// The pointwise middle of several curves sampled the same way: where a bundle of them runs.
fn middle_line(lines: &[&Vec<Pos2>]) -> Vec<Pos2> {
    let Some(first) = lines.first() else { return Vec::new() };
    (0..first.len())
        .map(|index| {
            let sum = lines.iter().filter_map(|line| line.get(index)).fold(vec2(0.0, 0.0), |sum, point| sum + point.to_vec2());
            (sum / lines.len() as f32).to_pos2()
        })
        .collect()
}

/// `line` as 25 points evenly spaced along its drawn length.
fn sampled(line: &[Pos2]) -> Vec<Pos2> {
    (0..=24).map(|step| super::layout::point_on(line, step as f32 / 24.0).0).collect()
}

/// The lines of one group sampled alike: 25 points each, all running the way the first one runs.
fn alike<'a>(lines: impl Iterator<Item = &'a [Pos2]>) -> Vec<Vec<Pos2>> {
    let mut all: Vec<Vec<Pos2>> = Vec::new();
    for line in lines {
        let mut points = sampled(line);
        if let Some(first) = all.first()
            && points[0].distance(first[0]) > points[24].distance(first[0])
        {
            points.reverse();
        }
        all.push(points);
    }
    all
}

/// A cable core drawn with its cable: on its own curve `core` at both plugs, on the cable's
/// middle line `trunk` between them, with a smooth step from one to the other over [`FAN`] steps.
fn fanned(core: &[Pos2], trunk: &[Pos2]) -> Vec<Pos2> {
    core.iter()
        .zip(trunk)
        .enumerate()
        .map(|(index, (own, joined))| {
            let from_end = index.min(core.len() - 1 - index) as f32;
            let x = ((from_end - 1.0) / (FAN as f32 - 2.0)).clamp(0.0, 1.0);
            *own + (*joined - *own) * (x * x * (3.0 - 2.0 * x))
        })
        .collect()
}

/// Sample a wire curve between two pins, leaving each along its own step `a_out` and `b_out`.
fn curve(a: Pos2, b: Pos2, a_out: Vec2, b_out: Vec2) -> Vec<Pos2> {
    let reach = (a.distance(b) * 0.5).max(40.0);
    let (c1, c2) = (a + a_out * reach, b + b_out * reach);
    (0..=24)
        .map(|step| {
            let t = step as f32 / 24.0;
            let u = 1.0 - t;
            let mix = |p: f32, q: f32, r: f32, s: f32| u * u * u * p + 3.0 * u * u * t * q + 3.0 * u * t * t * r + t * t * t * s;
            Pos2::new(mix(a.x, c1.x, c2.x, b.x), mix(a.y, c1.y, c2.y, b.y))
        })
        .collect()
}

/// The shortest distance from `point` to a polyline.
fn distance(point: Pos2, line: &[Pos2]) -> f32 {
    closest_piece(point, line).1
}

/// The piece of a polyline nearest to `point`, and the distance to it.
fn closest_piece(point: Pos2, line: &[Pos2]) -> (usize, f32) {
    line.windows(2)
        .enumerate()
        .map(|(index, pair)| {
            let (a, b) = (pair[0], pair[1]);
            let ab = b - a;
            let t = if ab.length_sq() > 0.0 { ((point - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            (index, (a + ab * t).distance(point))
        })
        .fold((0, f32::INFINITY), |best, next| if next.1 < best.1 { next } else { best })
}

/// A canvas point as stored in a wire's bend points: micrometres (1000 per point) from the
/// canvas corner `origin`.
pub(super) fn to_um(origin: Pos2, point: Pos2) -> [i64; 2] {
    let at = (point - origin) * 1000.0;
    [at.x.round() as i64, at.y.round() as i64]
}

/// The canvas point of stored bend point `um`, from the canvas corner `origin`.
fn from_um(origin: Pos2, um: [i64; 2]) -> Pos2 {
    origin + vec2(um[0] as f32, um[1] as f32) / 1000.0
}

/// Paint cavity `row` of `card`: the number at the outer side, the signal in the middle (dim and
/// slanted when it came over the net, a dim `n.c.` when not connected), and at the wire side a
/// round handle when a wire ends there (with `x2`, `x3` beside it when several do), or a filled
/// square when the cavity is plugged.
fn paint_cavity(
    painter: &egui::Painter,
    card: &Card,
    row: Rect,
    cavity: &pcbcraft_engine::harness::model::Cavity,
    signal: Option<&Signal>,
    wires: usize,
) {
    let t = pcbcraft_chrome::Tokens::get();
    let painter = painter.with_clip_rect(row.intersect(painter.clip_rect()));
    let font = super::style::mono();
    let (number, middle) = if card.across() {
        let (top, bottom) = (row.center_top() + vec2(0.0, 10.0), row.center_bottom() - vec2(0.0, 10.0));
        if card.out.y > 0.0 { (top, bottom) } else { (bottom, top) }
    } else if card.out.x < 0.0 {
        (row.right_center() - vec2(8.0, 0.0), row.center())
    } else {
        (row.left_center() + vec2(8.0, 0.0), row.center())
    };
    let align = match (card.across(), card.out.x < 0.0) {
        (true, _) => egui::Align2::CENTER_CENTER,
        (false, true) => egui::Align2::RIGHT_CENTER,
        (false, false) => egui::Align2::LEFT_CENTER,
    };
    painter.line_segment([row.left_top(), if card.across() { row.left_bottom() } else { row.right_top() }], Stroke::new(0.5, t.border));
    painter.text(number, align, &cavity.name, font.clone(), t.text_dim);
    let shown = match signal {
        _ if cavity.nc => Some(("n.c.".to_owned(), true, false)),
        Some(signal) => Some((signal.name.clone(), signal.propagated, signal.propagated)),
        None => None,
    };
    if let Some((text, dim, slanted)) = shown {
        let format = egui::TextFormat { font_id: font, color: if dim { t.text_dim } else { t.text }, italics: slanted, ..Default::default() };
        let galley = painter.layout_job(egui::text::LayoutJob::single_section(text, format));
        let at =
            if card.across() { middle - galley.size() / 2.0 } else { Pos2::new(middle.x - galley.size().x / 2.0, middle.y - galley.size().y / 2.0) };
        painter.galley(at, galley, t.text);
    }
    let pin = card.pin(row);
    if cavity.plugged {
        painter.rect_filled(Rect::from_center_size(pin, vec2(9.0, 9.0)), 1.0, t.text);
    } else if wires > 0 {
        painter.circle(pin, 3.5, t.canvas, Stroke::new(1.5, t.text));
        if wires > 1 {
            painter.text(count_spot(card, row), egui::Align2::CENTER_CENTER, format!("x{wires}"), super::style::small(), t.accent);
        }
    }
}

/// Where cavity `row` of `card` shows how many wires it holds: just inside the card from its pin.
fn count_spot(card: &Card, row: Rect) -> Pos2 {
    card.pin(row) - card.out * 15.0
}

/// The id of the status-bar hint of the gesture under the pointer, as the canvas last painted it.
pub(super) fn hint_id() -> egui::Id {
    egui::Id::unique("harness_gesture_hint")
}

/// Paint `frame` in `rect`: a box with a header bar holding its name, designator and kind, and
/// the collapse and lock buttons. Returns the button or bar the person clicked.
fn paint_frame(ui: &mut Ui, painter: &egui::Painter, frame: &Frame, rect: Rect, selected: bool) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let edge = Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { t.accent } else { t.text_dim });
    let device = frame.kind == pcbcraft_engine::harness::model::FrameKind::Device;
    painter.rect_filled(rect, 6.0, if device { t.accent_soft.gamma_multiply(0.35) } else { Color32::TRANSPARENT });
    if device {
        painter.rect_stroke(rect, 6.0, edge, egui::StrokeKind::Inside);
    } else {
        // A region is a place in the machine, not a part: a dashed outline.
        let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()];
        painter.extend(egui::Shape::dashed_line(&corners, edge, 6.0, 4.0));
    }
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), FRAME_BAR));
    painter.rect_filled(bar.shrink(1.0), 5.0, t.panel);
    let title = format!("{}  {}", frame.name, frame.designator);
    painter.with_clip_rect(bar.shrink(2.0)).text(bar.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, title, super::style::body(), t.text);
    let mut action = None;
    let picked = ui.interact(bar, ui.scope_id().with(("harness_frame", frame.id)), Sense::click());
    pcbcraft_chrome::automation::publish(ui, &picked, format!("harness.canvas.frame.{}", frame.designator));
    if picked.clicked() {
        action = Some(Action::Select(Some(frame.id)));
    }
    let buttons = [("collapse", json!({"collapsed":!frame.collapsed})), ("lock", json!({"locked":!frame.locked}))];
    for (index, (name, fields)) in buttons.into_iter().enumerate() {
        let button = Rect::from_center_size(bar.right_center() - vec2(14.0 + 22.0 * index as f32, 0.0), vec2(18.0, 16.0));
        let response = ui.interact(button, ui.scope_id().with(("harness_frame_button", frame.id, name)), Sense::click());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.canvas.frame.{}.{name}", frame.designator));
        let on = if index == 0 { frame.collapsed } else { frame.locked };
        let ink = if on || response.hovered() { t.accent } else { t.text_dim };
        if index == 0 {
            // A chevron: down when open, right when collapsed.
            let c = button.center();
            let points = if frame.collapsed {
                [c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
            } else {
                [c + vec2(-4.0, -2.0), c + vec2(0.0, 3.0), c + vec2(4.0, -2.0)]
            };
            painter.add(egui::Shape::line(points.to_vec(), Stroke::new(1.8, ink)));
        } else {
            // A padlock: a body and a shackle, the shackle open while unlocked.
            let body = Rect::from_center_size(button.center() + vec2(0.0, 2.5), vec2(10.0, 7.0));
            painter.rect_filled(body, 1.5, ink);
            let lift = if frame.locked { 0.0 } else { 2.5 };
            let shackle = [
                body.left_top() + vec2(2.0, -lift),
                body.left_top() + vec2(2.0, -5.0 - lift),
                body.right_top() + vec2(-2.0, -5.0 - lift),
                body.right_top() + vec2(-2.0, if frame.locked { 0.0 } else { -2.0 }),
            ];
            painter.add(egui::Shape::line(shackle.to_vec(), Stroke::new(1.5, ink)));
        }
        if response.clicked() {
            action = Some(Action::FrameFields(frame.designator.clone(), fields));
        }
    }
    action
}

/// Paint `note` at its position from the canvas corner `origin`: its text in a box with a folded
/// corner, and its picture under the text. A drag moves it. Returns the click or the move.
fn paint_note(ui: &mut Ui, painter: &egui::Painter, note: &pcbcraft_engine::harness::model::Note, origin: Pos2, selected: bool) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let at = from_um(origin, note.position);
    let galley = painter.layout(note.text.clone(), super::style::body(), t.text, NOTE_WIDTH);
    let picture = note_picture(ui.ctx(), note);
    let picture_size = picture.as_ref().map_or(Vec2::ZERO, |texture| {
        let size = texture.size_vec2();
        size * (NOTE_WIDTH / size.x.max(1.0)).min(1.0)
    });
    let width = galley.size().x.max(picture_size.x) + 16.0;
    let rect = Rect::from_min_size(at, vec2(width, galley.size().y + picture_size.y + if picture.is_some() { 22.0 } else { 14.0 }));
    let response = ui.interact(rect, ui.scope_id().with(("harness_note", note.id)), Sense::click_and_drag());
    pcbcraft_chrome::automation::publish(ui, &response, format!("harness.canvas.note.{}", note.designator));
    let shown = if response.dragged() {
        rect.translate(response.drag_delta() + ui.data(|data| data.get_temp::<Vec2>(response.id)).unwrap_or_default())
    } else {
        rect
    };
    if response.dragged() {
        let moved = ui.data(|data| data.get_temp::<Vec2>(response.id)).unwrap_or_default() + response.drag_delta();
        ui.data_mut(|data| data.insert_temp(response.id, moved));
    }
    let fold = 10.0;
    let outline =
        vec![shown.left_top(), shown.right_top() - vec2(fold, 0.0), shown.right_top() + vec2(0.0, fold), shown.right_bottom(), shown.left_bottom()];
    painter.add(egui::Shape::convex_polygon(
        outline,
        t.panel,
        Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { t.accent } else { t.text_dim }),
    ));
    painter.add(egui::Shape::line(
        vec![shown.right_top() - vec2(fold, 0.0), shown.right_top() + vec2(-fold, fold), shown.right_top() + vec2(0.0, fold)],
        Stroke::new(1.0, t.text_dim),
    ));
    let text_at = shown.min + vec2(8.0, 7.0);
    let below = text_at.y + galley.size().y + 8.0;
    painter.galley(text_at, galley, t.text);
    if let Some(texture) = picture {
        painter.image(
            texture.id(),
            Rect::from_min_size(Pos2::new(shown.left() + 8.0, below), picture_size),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            pcbcraft_chrome::theme::harness::PICTURE,
        );
    }
    if response.drag_stopped() {
        let moved = ui.data(|data| data.get_temp::<Vec2>(response.id)).unwrap_or_default();
        ui.data_mut(|data| data.remove::<Vec2>(response.id));
        return Some(Action::Moved(note.id, to_um(origin, at + moved)));
    }
    response.clicked().then_some(Action::Select(Some(note.id)))
}

/// The texture of `note`'s PNG picture, decoded once per picture and kept in egui memory. A
/// picture that does not decode (or a JPEG, which this build does not read) shows no image.
fn note_picture(ctx: &egui::Context, note: &pcbcraft_engine::harness::model::Note) -> Option<egui::TextureHandle> {
    use base64::Engine as _;
    if note.picture.is_empty() {
        return None;
    }
    let key = egui::Id::unique(("harness_note_picture", note.id, note.picture.len(), note.picture.get(..64).unwrap_or_default().to_owned()));
    if let Some(texture) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(key)) {
        return Some(texture);
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(note.picture.trim()).ok()?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok()?.to_rgba8();
    let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw());
    let texture = ctx.load_texture(format!("harness-note-{}", note.id), pixels, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
    Some(texture)
}

/// Paint the canvas of `harness` in `area` and return the click the person made, if any.
/// `selection` is drawn highlighted; `pending` is the first end of a wire being drawn; `overlay`
/// holds the view toggles, the trace (wire designators and `X1:6` cavities, drawn highlighted
/// too), the net-highlight wires and the items with check findings. With `tidy` the selected
/// wire's bend points are squared into one `harness.set_waypoints`.
pub(super) fn show(
    ui: &mut Ui,
    harness: &Harness,
    area: Rect,
    chosen: &[Uuid],
    pending: Option<&str>,
    overlay: &Overlay,
    tidy: bool,
) -> Option<Action> {
    let traced = &overlay.traced;
    let view = overlay.view;
    let t = pcbcraft_chrome::Tokens::get();
    // The whole visible canvas takes the background clicks, at any zoom and pan.
    let background = ui.interact(ui.clip_rect(), ui.scope_id().with("harness_canvas"), Sense::click_and_drag());
    pcbcraft_chrome::automation::publish(ui, &background, "harness.canvas.background");
    // The cavity a drag started on (`X1:6`), kept across frames. A cavity that holds a wire is
    // the grip of the wire ends there: its drag moves them. So does Ctrl with any cavity. Alt or
    // Shift with the drag, or the Wire tool, adds a wire instead: a cavity takes several.
    let drag_key = ui.scope_id().with("harness_cavity_drag");
    let dragging = ui.data(|data| data.get_temp::<String>(drag_key));
    let (ctrl, adding) = ui.input(|input| (input.modifiers.command || input.modifiers.ctrl, input.modifiers.alt || input.modifiers.shift));
    let adding = adding || overlay.wiring;
    let mut hint: Option<String> = None;
    let moving = dragging.as_ref().and_then(|source| {
        let (plug, cavity) = source.split_once(':')?;
        let end = End::Cavity { plug: harness.plug(plug)?.id, cavity: cavity.to_owned() };
        let held = harness.wires.iter().any(|wire| wire.from == end || wire.to == end);
        match end {
            End::Cavity { plug, cavity } if !adding && (ctrl || held) => Some((plug, cavity)),
            _ => None,
        }
    });
    let time = ui.input(|input| input.time) as f32;
    let painter = ui.painter().clone();
    if harness.plugs.is_empty() {
        painter.text(area.center(), egui::Align2::CENTER_CENTER, "Add a plug from Capture > Place", super::style::heading(), t.text_dim);
    }
    let pills: BTreeMap<Uuid, Vec<Pill>> =
        overlay.loads.iter().filter(|_| view.parts).map(|loads| (loads.plug, pill_groups(loads))).filter(|(_, groups)| !groups.is_empty()).collect();
    // The plug card or splice dot being dragged, and how far: it and its wires follow the pointer.
    let move_key = ui.scope_id().with("harness_item_move");
    let moved_item = ui.data(|data| data.get_temp::<(Uuid, Vec2)>(move_key));
    let plugs: BTreeMap<Uuid, &Plug> = harness.plugs.iter().map(|plug| (plug.id, plug)).collect();
    let picture_loads = if view.pictures || view.photos { overlay.loads.as_slice() } else { &[] };
    let pictures: BTreeMap<_, _> = picture_loads
        .iter()
        .filter_map(|loads| {
            let plug = plugs.get(&loads.plug)?;
            Some((plug.id, ConnectorPicture::new(ui, plug, loads, overlay)?))
        })
        .collect();
    let boxes = layout(harness, area, &pills, &pictures, moved_item);
    let frames = frame_rects(harness, &boxes);
    // The plugs of a collapsed frame are hidden; their wires end on the frame's bar.
    let hidden: BTreeMap<Uuid, &Frame> =
        harness.frames.iter().filter(|frame| frame.collapsed).flat_map(|frame| frame.members.iter().map(move |member| (*member, frame))).collect();
    let splices = splice_points(harness, area, moved_item);
    let signals = signals(harness);
    let end_point = |end: &End| -> Option<(Pos2, Vec2)> {
        match end {
            End::Cavity { plug, cavity } => {
                let card = boxes.get(plug)?;
                if let Some(frame) = hidden.get(plug) {
                    let bar = frames.get(&frame.id)?;
                    return Some((if card.out.x < 0.0 { bar.left_center() } else { bar.right_center() }, card.out));
                }
                let index = plugs.get(plug)?.cavities.iter().position(|row| &row.name == cavity)?;
                Some((card.pin(card.row(index)), card.out))
            }
            End::Splice { splice } => splices.get(splice).map(|point| (*point, Vec2::ZERO)),
            End::Open => None,
        }
    };
    // The cavity (`X1:6`) or splice (`S1`) at a canvas point, where a dragged wire or wire end lands.
    let endpoint_at = |at: Pos2| -> Option<String> {
        let cavity = harness.plugs.iter().filter(|other| !hidden.contains_key(&other.id)).find_map(|other| {
            let other_card = boxes.get(&other.id)?;
            let index = (0..other.cavities.len()).find(|index| other_card.row(*index).contains(at))?;
            Some(format!("{}:{}", other.designator, other.cavities[index].name))
        });
        let near = |splice: &&pcbcraft_engine::harness::model::Splice| {
            splices.get(&splice.id).is_some_and(|point| point.distance(at) <= 2.0 * SPLICE_DOT + 2.0)
        };
        cavity.or_else(|| harness.splices.iter().filter(|_| view.inline).find(near).map(|splice| splice.designator.clone()))
    };
    // The cavity a click picked last, where Ctrl+V pastes a signal column.
    let paste_key = ui.scope_id().with("harness_paste_at");
    let mut action = None;
    // Wires first, so plug boxes paint over their ends.
    let mut curves: BTreeMap<Uuid, Vec<Pos2>> = BTreeMap::new();
    // Boxes a wire label keeps clear of: the cards, ident bands, inline parts and earlier labels.
    let mut taken: Vec<Rect> = boxes.values().map(|card| card.rect.expand(2.0)).collect();
    // Where each wire runs: between its two ends, through its bend points.
    let mut runs: Vec<(&pcbcraft_engine::harness::model::Wire, Vec<Pos2>, Option<Pos2>)> = Vec::new();
    for wire in &harness.wires {
        let ((a, a_out), (b, b_out), open) = match (end_point(&wire.from), end_point(&wire.to)) {
            (Some(a), Some(b)) => (a, b, None),
            (Some((a, side)), None) if wire.to == End::Open => {
                let side = if side == Vec2::ZERO { vec2(1.0, 0.0) } else { side };
                let b = a + side * OPEN_REACH;
                ((a, side), (b, -side), Some(b))
            }
            (None, Some((b, side))) if wire.from == End::Open => {
                let side = if side == Vec2::ZERO { vec2(1.0, 0.0) } else { side };
                let a = b + side * OPEN_REACH;
                ((a, -side), (b, side), Some(a))
            }
            _ => continue,
        };
        let line = if wire.waypoints.is_empty() {
            curve(a, b, a_out, b_out)
        } else {
            let mut line = vec![a];
            line.extend(wire.waypoints.iter().map(|um| from_um(area.min, *um)));
            line.push(b);
            line
        };
        runs.push((wire, line, open));
    }
    // A cable is one line: its cores leave their cavities, join the cable's middle line and part
    // again at the far plug. With Cables off every core keeps its own curve.
    if view.cables {
        for group in harness.groups.iter().filter(|group| matches!(group.kind, GroupKind::Cable { .. })) {
            let cores = alike(runs.iter().filter(|(wire, ..)| group.members.contains(&wire.id)).map(|(_, line, _)| line.as_slice()));
            let trunk = middle_line(&cores.iter().collect::<Vec<_>>());
            for ((_, line, _), core) in runs.iter_mut().filter(|(wire, ..)| group.members.contains(&wire.id)).zip(&cores) {
                *line = fanned(core, &trunk);
            }
        }
    }
    for (wire, line, open) in runs {
        let selected = chosen.contains(&wire.id) || traced.contains(&wire.designator) || overlay.lit.contains(&wire.id);
        let width = if selected { 6.0 } else { 3.5 };
        // While a drag moves a cavity's wires, those run with dots and the rest dim.
        let moved = moving.as_ref().map(|(plug, cavity)| {
            [&wire.from, &wire.to].into_iter().any(|end| matches!(end, End::Cavity { plug: p, cavity: c } if p == plug && c == cavity))
        });
        let color = if moved == Some(false) { wire_color(&wire.color).gamma_multiply(super::layout::DIM) } else { wire_color(&wire.color) };
        // Dashes mean a spare wire, and nothing else.
        if wire.spare {
            painter.extend(egui::Shape::dashed_line(&line, Stroke::new(width, color), 8.0, 5.0));
        } else {
            painter.add(egui::Shape::line(line.clone(), Stroke::new(width + 2.0, if selected { t.accent } else { t.text_dim })));
            painter.add(egui::Shape::line(line.clone(), Stroke::new(width, color)));
        }
        // A striped wire shows its stripe as dashes down the middle of the insulation colour.
        if !wire.stripe.is_empty() {
            painter.extend(egui::Shape::dashed_line(&line, Stroke::new(width * 0.5, wire_color(&wire.stripe)), 6.0, 6.0));
        }
        // Ident bands: a small box with the printed text near each end.
        for (text, at) in wire.idents.iter().zip([line.len() / 8, line.len() - 1 - line.len() / 8]) {
            let galley = painter.layout_no_wrap(text.clone(), super::style::mono_small(), t.text);
            let band = Rect::from_center_size(line[at], galley.size() + vec2(6.0, 2.0));
            taken.push(band);
            painter.rect(band, 2.0, t.panel, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Inside);
            painter.galley(band.min + vec2(3.0, 1.0), galley, t.text);
        }
        if let Some(point) = open {
            painter.circle(point, 4.0, t.canvas, Stroke::new(1.5, t.text_dim));
        }
        if moved == Some(true) {
            for step in 0..6 {
                let index = ((time * 8.0) as usize + step * 4) % line.len();
                painter.circle_filled(line[index], 3.5, t.accent);
            }
            ui.ctx().request_repaint();
        }
        curves.insert(wire.id, line);
    }
    // Groups over their members: a cable as one jacket line (with Cables off, a band over its
    // cores), a twist glyph for a pair and a dashed band for a shield. Each lies along its wires:
    // it follows the middle line of its members and reaches across them, at any angle.
    let wires_of = |id: Uuid| -> Vec<Uuid> {
        match harness.groups.iter().find(|group| group.id == id) {
            Some(group) => group.members.clone(),
            None => vec![id],
        }
    };
    // Whether a wire is a core of a cable.
    let jacketed = |wire: Uuid| harness.groups.iter().any(|group| matches!(group.kind, GroupKind::Cable { .. }) && group.members.contains(&wire));
    // Pairs first, then cables, then shields: a later name steps along its bundle, clear of the
    // marks already there.
    let mut groups: Vec<_> = harness.groups.iter().collect();
    groups.sort_by_key(|group| match group.kind {
        GroupKind::Pair { .. } => 0,
        GroupKind::Cable { .. } => 1,
        GroupKind::Shield { .. } => 2,
    });
    let mut marks: Vec<Rect> = Vec::new();
    for group in groups {
        let members: Vec<Uuid> = group.members.iter().flat_map(|member| wires_of(*member)).collect();
        let lines = alike(members.iter().filter_map(|member| curves.get(member)).map(Vec::as_slice));
        if lines.is_empty() {
            continue;
        }
        let middle = middle_line(&lines.iter().collect::<Vec<_>>());
        let pad = if matches!(group.kind, GroupKind::Shield { .. }) { 9.0 } else { 5.0 };
        // Across the bundle at a sample, toward the top of the screen.
        let across = |index: usize| {
            let along = middle[(index + 1).min(24)] - middle[index.saturating_sub(1)];
            let across = if along.length_sq() > 0.0 { along.normalized().rot90() } else { vec2(0.0, -1.0) };
            if across.y > 0.0 { -across } else { across }
        };
        // How far the members reach to either side of the middle line there, padded.
        let half = |index: usize| lines.iter().map(|line| (line[index] - middle[index]).dot(across(index)).abs()).fold(0.0, f32::max) + pad;
        let upper: Vec<Pos2> = (8..=16).map(|index| middle[index] + across(index) * half(index)).collect();
        let lower: Vec<Pos2> = (8..=16).map(|index| middle[index] - across(index) * half(index)).collect();
        let jacket = view.cables && matches!(group.kind, GroupKind::Cable { .. });
        // The mark sits in the middle. The twist of a pair inside a jacketed cable sits where its
        // cores fan out of the jacket: on the jacket the two run as one line.
        let fan = view.cables && matches!(group.kind, GroupKind::Pair { .. }) && group.members.iter().all(|member| jacketed(*member));
        let station = if fan { FAN / 2 } else { 12 };
        let (center, up, reach) = (middle[station], across(station), half(station));
        match group.kind {
            GroupKind::Cable { .. } if jacket => {
                // One jacket line; the cores fan out of its ends to their cavities.
                let run = middle[FAN..=24 - FAN].to_vec();
                if chosen.contains(&group.id) {
                    painter.add(egui::Shape::line(run.clone(), Stroke::new(JACKET_WIDTH + 4.0, t.accent)));
                }
                painter.add(egui::Shape::line(run, Stroke::new(JACKET_WIDTH, CABLE)));
            }
            GroupKind::Cable { .. } => {
                let fill = pcbcraft_chrome::theme::harness::cable_band();
                for index in 0..upper.len() - 1 {
                    let quad = vec![upper[index], upper[index + 1], lower[index + 1], lower[index]];
                    painter.add(egui::Shape::convex_polygon(quad, fill, Stroke::NONE));
                }
                let edge = Stroke::new(1.5, t.text_dim);
                painter.add(egui::Shape::line(upper.clone(), edge));
                painter.add(egui::Shape::line(lower.clone(), edge));
                painter.line_segment([upper[0], lower[0]], edge);
                painter.line_segment([upper[upper.len() - 1], lower[lower.len() - 1]], edge);
            }
            GroupKind::Pair { .. } => {
                // Two waves that cross between the two wires, along them: a twist. They make two
                // loops, each longer than it is wide, so the way the pair runs shows at any angle.
                let (along, amp) = (up.rot90(), (reach - 4.0).max(5.0));
                for sign in [1.0, -1.0] {
                    let wave: Vec<Pos2> = (0..=48)
                        .map(|step| {
                            let s = step as f32 / 48.0;
                            center + along * (amp * 2.4 * (2.0 * s - 1.0)) + up * (sign * amp * (s * std::f32::consts::TAU).sin())
                        })
                        .collect();
                    painter.add(egui::Shape::line(wave, Stroke::new(2.0, t.accent)));
                }
            }
            GroupKind::Shield { ref termination, .. } => {
                for edge in [&upper, &lower] {
                    painter.extend(egui::Shape::dashed_line(edge, Stroke::new(1.5, t.accent), 4.0, 3.0));
                }
                painter.extend(egui::Shape::dashed_line(&[upper[0], lower[0]], Stroke::new(1.5, t.accent), 4.0, 3.0));
                // The drain lead: from the end of the band nearest to the cavity or splice the shield ends on.
                if let Some((to, _)) = end_point(termination) {
                    let ends = [lower[0], lower[lower.len() - 1]];
                    let from = if ends[0].distance(to) <= ends[1].distance(to) { ends[0] } else { ends[1] };
                    painter.line_segment([from, to], Stroke::new(1.5, t.accent));
                    painter.circle_filled(to, 3.0, t.accent);
                }
            }
        }
        // The name sits above a cable or a pair and below a shield, so a shield over them keeps its own spot.
        let shield = matches!(group.kind, GroupKind::Shield { .. });
        let galley = painter.layout_no_wrap(group.designator.clone(), super::style::body(), t.accent);
        let edge = if jacket { JACKET_WIDTH / 2.0 } else { reach };
        let spot = |steps: f32| {
            let off = if shield { -up } else { up } * (edge + 3.0 + galley.size().y / 2.0);
            Rect::from_center_size(center + off + up.rot90() * (steps * (galley.size().x + 8.0)), galley.size())
        };
        let name = [0.0, 1.0, -1.0, 2.0, -2.0]
            .into_iter()
            .map(spot)
            .find(|rect| marks.iter().all(|mark| !mark.intersects(*rect)))
            .unwrap_or_else(|| spot(0.0));
        if view.ids {
            painter.galley(name.min, galley, t.accent);
        }
        // The handle is the name and, for a jacket or a twist, its mark: a click picks the group,
        // a right click opens its menu. Wire labels keep clear of it. A band (a shield, or a
        // cable with Cables off) leaves its inside to the wires.
        let band = shield || matches!(group.kind, GroupKind::Cable { .. }) && !jacket;
        let hit = if band { name } else { name.union(Rect::from_center_size(center, Vec2::splat(24.0))) };
        marks.push(hit);
        taken.push(hit);
        let handle = ui.interact(hit, ui.scope_id().with(("harness_group", group.id)), Sense::click());
        pcbcraft_chrome::automation::publish(ui, &handle, format!("harness.canvas.group.{}", group.designator));
        if handle.clicked() {
            action = Some(Action::Select(Some(group.id)));
        }
        if let Some(picked) = menus::on(&handle, overlay, "group", &group.designator, |ui| menus::group(ui, group)) {
            action = Some(picked);
        }
    }
    // Diodes and resistors sit 70 % along their wire, past the crossing in the middle where the
    // curves bunch, with an ID box above.
    for inline in harness.inlines.iter().filter(|_| view.inline) {
        let Some(line) = curves.get(&inline.wire) else { continue };
        let middle = line.len() * 7 / 10;
        let (at, next) = (line[middle], line[(middle + 1).min(line.len() - 1)]);
        let along = if next == at { vec2(1.0, 0.0) } else { (next - at).normalized() };
        let across = along.rot90();
        let selected = chosen.contains(&inline.id);
        let edge = Stroke::new(if selected { 2.5 } else { 1.5 }, if selected { t.accent } else { t.text });
        let body = Rect::from_center_size(at, vec2(26.0, 26.0));
        painter.circle_filled(at, 12.0, t.canvas);
        match inline.kind {
            InlineKind::Diode => {
                // A triangle pointing along the wire, with the bar at its tip.
                let (base, tip) = (at - along * 7.0, at + along * 7.0);
                painter.add(egui::Shape::convex_polygon(vec![base + across * 7.0, base - across * 7.0, tip], t.panel, edge));
                painter.line_segment([tip + across * 7.0, tip - across * 7.0], edge);
            }
            InlineKind::Resistor => {
                let corners = [(-10.0, -4.5), (10.0, -4.5), (10.0, 4.5), (-10.0, 4.5)];
                let points = corners.iter().map(|&(x, y)| at + along * x + across * y).collect();
                painter.add(egui::Shape::convex_polygon(points, t.panel, edge));
            }
        }
        let text = if view.parts && !inline.value.is_empty() { format!("{} {}", inline.designator, inline.value) } else { inline.designator.clone() };
        let galley = painter.layout_no_wrap(text, super::style::small(), t.text);
        let id_box = Rect::from_center_size(at - vec2(0.0, 22.0), galley.size() + vec2(8.0, 4.0));
        painter.rect(id_box, 2.0, t.panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
        painter.galley(id_box.min + vec2(4.0, 2.0), galley, t.text);
        taken.push(body.union(id_box));
        let response = ui.interact(body.union(id_box), ui.scope_id().with(("harness_inline", inline.id)), Sense::click());
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.canvas.inline.{}", inline.designator));
        if response.clicked() {
            action = Some(Action::Select(Some(inline.id)));
        }
        if let Some(picked) = menus::on(&response, overlay, "inline", &inline.designator, |ui| menus::inline(ui, inline)) {
            action = Some(picked);
        }
    }
    // Wire labels after the parts, each at the first free spot along its wire (as the layout
    // places segment names); the label box is the handle where a click picks the wire.
    for wire in &harness.wires {
        let Some(line) = curves.get(&wire.id) else { continue };
        let galley = painter.layout_no_wrap(wire.designator.clone(), super::style::body(), t.text);
        let label = wire_label_spot(line, galley.size() + vec2(4.0, 2.0), &taken, view.cables && jacketed(wire.id));
        taken.push(label);
        if view.ids {
            painter.galley(label.min + vec2(2.0, 1.0), galley, t.text);
        }
        if view.warnings && overlay.warned.contains(&wire.id) {
            painter.circle_filled(label.right_top() + vec2(2.0, 0.0), 4.0, WARNING);
        }
        // Not yet routed on a layout that has segments: a hollow diamond after the name. The
        // wire itself stays solid; dashes mean spare.
        if view.dash && wire.path.is_empty() && !wire.spare && !harness.segments.is_empty() {
            let at = label.right_center() + vec2(9.0, 0.0);
            let mark = Rect::from_center_size(at, Vec2::splat(12.0));
            let corners = vec![at - vec2(0.0, 5.0), at + vec2(5.0, 0.0), at + vec2(0.0, 5.0), at - vec2(5.0, 0.0)];
            painter.add(egui::Shape::convex_polygon(corners, t.canvas, Stroke::new(1.5, WARNING)));
            taken.push(mark);
            let marker = ui.interact(mark, ui.scope_id().with(("harness_unrouted", wire.id)), Sense::hover());
            pcbcraft_chrome::automation::publish(ui, &marker, format!("harness.canvas.unrouted.{}", wire.designator));
            marker.on_hover_text(format!("{} is not routed on the layout yet. Right-click it and pick Reroute.", wire.designator));
        }
        let handle = ui.interact(label, ui.scope_id().with(("harness_wire", wire.id)), Sense::click());
        pcbcraft_chrome::automation::publish(ui, &handle, format!("harness.canvas.wire.{}", wire.designator));
        if handle.clicked() {
            action = Some(Action::Select(Some(wire.id)));
        }
        if let Some(picked) = menus::on(&handle, overlay, "wire", &wire.designator, |ui| menus::wire(ui, harness, wire)) {
            action = Some(picked);
        }
    }
    for splice in harness.splices.iter().filter(|_| view.inline) {
        let Some(&point) = splices.get(&splice.id) else { continue };
        painter.circle_filled(point, SPLICE_DOT, t.text);
        if chosen.contains(&splice.id) {
            painter.circle_stroke(point, SPLICE_DOT + 3.0, Stroke::new(2.0, t.accent));
        }
        let dot = ui.interact(
            Rect::from_center_size(point, Vec2::splat(3.0 * SPLICE_DOT)),
            ui.scope_id().with(("harness_splice", splice.id)),
            Sense::click_and_drag(),
        );
        pcbcraft_chrome::automation::publish(ui, &dot, format!("harness.canvas.splice.{}", splice.designator));
        if pending == Some(splice.designator.as_str())
            || (overlay.wiring && dot.hovered())
            || dragging.as_ref().is_some_and(|_| dot.contains_pointer())
        {
            painter.circle_stroke(point, SPLICE_DOT + 3.0, Stroke::new(1.5, t.accent));
        }
        if dot.clicked() {
            // With the Wire tool a splice is a wire end, as a cavity is.
            action = Some(if overlay.wiring { Action::Cavity(splice.designator.clone()) } else { Action::Select(Some(splice.id)) });
        }
        if overlay.wiring {
            // The Wire tool draws a wire from the splice to the cavity or splice under the drop.
            if dot.dragged()
                && let Some(pointer) = dot.interact_pointer_pos()
            {
                painter.add(egui::Shape::dashed_line(&[point, pointer], Stroke::new(1.5, t.accent), 6.0, 4.0));
            }
            if dot.drag_stopped()
                && let Some(target) = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos())).and_then(&endpoint_at)
                && target != splice.designator
            {
                action = Some(Action::Connect(splice.designator.clone(), target));
            }
        } else if drag_move(ui, &dot, move_key, splice.id) {
            // A drag moves the splice; the drop saves where it stands, as one undo step.
            action = Some(Action::Moved(splice.id, to_um(area.min, point)));
        }
        if let Some(picked) = menus::on(&dot, overlay, "splice", &splice.designator, |ui| menus::splice(ui, harness, splice)) {
            action = Some(picked);
        }
        if view.ids {
            painter.text(point + vec2(0.0, -SPLICE_DOT - 2.0), egui::Align2::CENTER_BOTTOM, &splice.designator, super::style::body(), t.text);
        }
    }
    for frame in &harness.frames {
        let Some(&rect) = frames.get(&frame.id) else { continue };
        if let Some(clicked) = paint_frame(ui, &painter, frame, rect, chosen.contains(&frame.id)) {
            action = Some(clicked);
        }
    }
    for plug in harness.plugs.iter().filter(|plug| !hidden.contains_key(&plug.id)) {
        let Some(&card) = boxes.get(&plug.id) else { continue };
        let plug_box = card.rect;
        let selected = chosen.contains(&plug.id);
        painter.rect_filled(plug_box, 4.0, t.panel);
        painter.rect_stroke(
            plug_box,
            4.0,
            Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { t.accent } else { t.border }),
            egui::StrokeKind::Inside,
        );
        let header = card.header();
        // IDs and parts each show their half of the title; the designator stays when both are off.
        let title = match (view.ids, view.parts && !plug.item.description.is_empty()) {
            (true, true) => format!("{}  {}", plug.designator, plug.item.description),
            (false, true) => plug.item.description.clone(),
            _ => plug.designator.clone(),
        };
        painter.with_clip_rect(header.shrink(2.0)).text(
            header.left_center() + vec2(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            title,
            super::style::title(),
            t.text,
        );
        if view.warnings && overlay.warned.contains(&plug.id) {
            painter.circle_filled(header.right_top() + vec2(-5.0, 5.0), 4.0, WARNING);
        }
        if let Some(mate) = &plug.mates {
            // The mated board header, as a badge on the right of the title row.
            let badge = format!("mates {}", mate.reference);
            let galley = painter.layout_no_wrap(badge, super::style::small(), t.accent);
            let rect = Rect::from_min_size(
                header.right_center() - vec2(galley.size().x + 14.0, galley.size().y / 2.0 + 2.0),
                galley.size() + vec2(8.0, 4.0),
            );
            painter.rect_filled(rect, 3.0, t.canvas);
            painter.rect_stroke(rect, 3.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
            painter.galley(rect.min + vec2(4.0, 2.0), galley, t.accent);
        }
        let title = ui.interact(header, ui.scope_id().with(("harness_plug", plug.id)), Sense::click_and_drag());
        pcbcraft_chrome::automation::publish(ui, &title, format!("harness.canvas.card.{}", plug.designator));
        if title.clicked() {
            action = Some(Action::Select(Some(plug.id)));
        }
        // A drag by the title moves the card; the drop saves where it stands, as one undo step.
        if drag_move(ui, &title, move_key, plug.id) {
            action = Some(Action::Moved(plug.id, to_um(area.min, plug_box.min)));
        }
        if let Some(picked) = menus::on(&title, overlay, "plug", &plug.designator, |ui| menus::plug(ui, plug, BOX_WIDTH as u32)) {
            action = Some(picked);
        }
        // The wires each cavity holds: a cavity takes several.
        let mut wired: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for wire in &harness.wires {
            for end in [&wire.from, &wire.to] {
                if let End::Cavity { plug: on, cavity } = end
                    && *on == plug.id
                {
                    wired.entry(cavity.as_str()).or_default().push(wire.designator.as_str());
                }
            }
        }
        for (index, cavity) in plug.cavities.iter().enumerate() {
            let row = card.row(index);
            let endpoint = format!("{}:{}", plug.designator, cavity.name);
            let response = ui.interact(row, ui.scope_id().with(("harness_cavity", plug.id, index)), Sense::click_and_drag());
            pcbcraft_chrome::automation::publish(ui, &response, format!("harness.canvas.cavity.{}.{}", plug.designator, cavity.name));
            if traced.contains(&endpoint) {
                painter.rect_filled(row.shrink(1.0), 2.0, t.accent.gamma_multiply(0.35));
            } else if response.hovered() || pending == Some(endpoint.as_str()) {
                painter.rect_filled(row.shrink(1.0), 2.0, t.hover);
            }
            let on_cavity: &[&str] = wired.get(cavity.name.as_str()).map_or(&[], Vec::as_slice);
            paint_cavity(&painter, &card, row, cavity, signals.get(&(plug.id, cavity.name.clone())), on_cavity.len());
            let named = format!("{}.{}", plug.designator, cavity.name);
            if on_cavity.len() > 1 {
                let spot = Rect::from_center_size(count_spot(&card, row), vec2(16.0, 12.0));
                let count = ui.interact(spot, ui.scope_id().with(("harness_cavity_count", plug.id, index)), Sense::hover());
                pcbcraft_chrome::automation::publish(ui, &count, format!("harness.canvas.count.{named}"));
            }
            // The status bar says what a drag from this cavity does.
            if !on_cavity.is_empty() && (response.hovered() || response.dragged()) {
                let held = on_cavity.join(", ");
                hint = Some(if response.dragged() && adding {
                    format!("Adding a wire from {endpoint} (holds {held}).")
                } else if response.dragged() {
                    format!("Moving {held} off {endpoint}. Hold Alt or Shift to add a wire here instead.")
                } else if overlay.wiring {
                    format!("{endpoint} holds {held}. The Wire tool adds another wire here, with no splice.")
                } else {
                    format!("{endpoint} holds {held}. Drag moves the wire end; Alt or Shift + drag, or the Wire tool, adds another wire here.")
                });
            }
            if let Some(picked) = menus::on(&response, overlay, "cavity", &named, |ui| menus::cavity(ui, cavity, &endpoint)) {
                action = Some(picked);
            }
            if response.drag_started() {
                ui.data_mut(|data| data.insert_temp(drag_key, endpoint.clone()));
            }
            if response.dragged()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                painter.add(egui::Shape::dashed_line(&[card.pin(row), pointer], Stroke::new(1.5, t.accent), 6.0, 4.0));
            }
            if response.drag_stopped() {
                ui.data_mut(|data| data.remove::<String>(drag_key));
                let end = ui.input(|input| input.pointer.latest_pos());
                // The drop lands on a cavity or on a splice.
                let target = super::camera::local(ui, end).and_then(&endpoint_at);
                if let Some(target) = target.filter(|target| *target != endpoint) {
                    ui.data_mut(|data| data.remove::<String>(paste_key));
                    // A drag from a wired cavity moves the wire ends there; Alt, Shift or the Wire tool adds a wire.
                    let held = !on_cavity.is_empty();
                    action = Some(if !adding && (ctrl || held) {
                        Action::MoveConnections(endpoint.clone(), target)
                    } else {
                        Action::Connect(endpoint.clone(), target)
                    });
                }
            }
            if response.clicked() {
                ui.data_mut(|data| data.insert_temp(paste_key, endpoint.clone()));
                action = Some(Action::Cavity(endpoint));
            }
        }
    }
    // Turned cards place the pictures between header and cavities, clear of their wire exits.
    let picked_wires: Vec<&str> = harness.wires.iter().filter(|wire| chosen.contains(&wire.id)).map(|wire| wire.designator.as_str()).collect();
    for (id, picture) in pictures.iter().filter(|(id, _)| !hidden.contains_key(id)) {
        let Some(card) = boxes.get(id) else { continue };
        let size = picture.size(vec2(card.rect.width() - 16.0, PICTURE));
        let top = if card.out.y > 0.0 {
            card.header().bottom() + 4.0
        } else if card.out.y < 0.0 {
            card.header().top() - size.y - 4.0
        } else {
            card.rect.bottom() - size.y - 4.0
        };
        let rect = Rect::from_min_size(Pos2::new(card.rect.center().x - size.x * 0.5, top), size);
        action = picture.paint(ui, rect, &picked_wires, chosen.contains(id), "harness.canvas.face").or(action);
    }
    // Part pills under each card's cavities: dashed when a rule picked the part, solid by hand.
    for plug in harness.plugs.iter().filter(|plug| !hidden.contains_key(&plug.id)) {
        let (Some(card), Some(groups)) = (boxes.get(&plug.id), pills.get(&plug.id)) else { continue };
        if card.across() {
            continue;
        }
        let top = card.rect.top() + HEADER + ROW * plug.cavities.len() as f32 + 2.0;
        for (index, (text, mpn, auto, count)) in groups.iter().enumerate() {
            let pill = Rect::from_min_size(Pos2::new(card.rect.left() + 6.0, top + PILL * index as f32), vec2(card.rect.width() - 12.0, PILL - 3.0));
            let edge = Stroke::new(1.0, t.text_dim);
            if *auto {
                let corners = [pill.left_top(), pill.right_top(), pill.right_bottom(), pill.left_bottom(), pill.left_top()];
                painter.extend(egui::Shape::dashed_line(&corners, edge, 4.0, 3.0));
            } else {
                painter.rect_stroke(pill, 7.0, edge, egui::StrokeKind::Inside);
            }
            // The short form (the MPN, or the description) on one row, cut with an ellipsis where the pill ends.
            let short = format!("{count} x {}", if mpn.is_empty() { text } else { mpn });
            let mut job = egui::text::LayoutJob::simple_singleline(short, super::style::small(), t.text_dim);
            job.wrap =
                egui::text::TextWrapping { max_width: pill.width() - 12.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            let galley = painter.layout_job(job);
            painter.galley(pill.left_center() + vec2(6.0, -galley.size().y / 2.0), galley, t.text_dim);
            let response = ui.interact(pill, ui.scope_id().with(("harness_pill", plug.id, index)), Sense::hover());
            let pick = if *auto { "auto" } else { "hand" };
            pcbcraft_chrome::automation::publish(ui, &response, format!("harness.canvas.pill.{}.{pick}.{text}", plug.designator));
            let full = if mpn.is_empty() { format!("{count} x {text}") } else { format!("{count} x {text} ({mpn})") };
            response.on_hover_text(format!("{full}\n{}", if *auto { "Picked by the part configuration" } else { "Set by hand" }));
        }
    }
    for note in &harness.notes {
        if let Some(clicked) = paint_note(ui, &painter, note, area.min, chosen.contains(&note.id)) {
            action = Some(clicked);
        }
    }
    // Ctrl+V after a cavity click fills the signal column down from that cavity.
    if !ui.ctx().egui_wants_keyboard_input()
        && let Some(text) =
            ui.input(|input| input.events.iter().find_map(|event| if let egui::Event::Paste(text) = event { Some(text.clone()) } else { None }))
        && let Some(at) = ui.data(|data| data.get_temp::<String>(paste_key))
    {
        action = Some(Action::Paste(at, text));
    }
    // The bend points of a selected wire: drag one to move it, double-click it to remove it.
    for wire in harness.wires.iter().filter(|wire| chosen.contains(&wire.id)) {
        for (index, bend) in wire.waypoints.iter().enumerate() {
            let point = from_um(area.min, *bend);
            let handle = ui.interact(
                Rect::from_center_size(point, vec2(10.0, 10.0)),
                ui.scope_id().with(("harness_wire_bend", wire.id, index)),
                Sense::click_and_drag(),
            );
            pcbcraft_chrome::automation::publish(ui, &handle, format!("harness.canvas.bend.{}.{index}", wire.designator));
            let shown = if handle.dragged() { handle.interact_pointer_pos().unwrap_or(point) } else { point };
            painter.rect_filled(Rect::from_center_size(shown, vec2(8.0, 8.0)), 1.0, t.accent);
            if handle.double_clicked() {
                let mut points = wire.waypoints.clone();
                points.remove(index);
                action = Some(Action::Waypoints(wire.id, points));
            } else if handle.drag_stopped()
                && let Some(end) = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos()))
            {
                let mut points = wire.waypoints.clone();
                points[index] = to_um(area.min, end);
                action = Some(Action::Waypoints(wire.id, points));
            }
        }
    }
    // The two ends of a selected wire: drag one onto a cavity or a splice to connect it there.
    for wire in harness.wires.iter().filter(|wire| chosen.contains(&wire.id)) {
        let Some(line) = curves.get(&wire.id).filter(|line| line.len() >= 2) else { continue };
        for (side, now) in [("from", &wire.from), ("to", &wire.to)] {
            // A little way in from the end, clear of the cavity row and the splice dot there.
            let mut inward: Vec<Pos2> = line.clone();
            if side == "to" {
                inward.reverse();
            }
            let mut left = END_HANDLE_INSET;
            let mut point = inward[0];
            for pair in inward.windows(2) {
                let span = pair[0].distance(pair[1]);
                if span >= left {
                    point = pair[0] + (pair[1] - pair[0]) * (left / span.max(f32::EPSILON));
                    break;
                }
                left -= span;
                point = pair[1];
            }
            let handle =
                ui.interact(Rect::from_center_size(point, vec2(10.0, 10.0)), ui.scope_id().with(("harness_wire_end", wire.id, side)), Sense::drag());
            pcbcraft_chrome::automation::publish(ui, &handle, format!("harness.canvas.end.{}.{side}", wire.designator));
            let shown = if handle.dragged() { handle.interact_pointer_pos().unwrap_or(point) } else { point };
            if handle.dragged() {
                painter.add(egui::Shape::dashed_line(&[point, shown], Stroke::new(1.5, t.accent), 6.0, 4.0));
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            painter.circle_filled(shown, 4.5, t.accent);
            painter.circle_stroke(shown, 4.5, Stroke::new(1.0, t.canvas));
            let handle = handle.on_hover_text("Drag this end onto a cavity or a splice to connect it there");
            if handle.drag_stopped()
                && let Some(target) = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos())).and_then(&endpoint_at)
                && target != harness.end_text(now)
            {
                action =
                    Some(Action::Command(pcbcraft_engine::harness::commands::SET_ITEM, serde_json::json!({"item":wire.id,"fields":{side:target}})));
            }
        }
    }
    // Tidy squares the selected wire between its two drawn ends.
    if tidy
        && let Some(wire) = harness.wires.iter().find(|wire| chosen.contains(&wire.id))
        && let Some(line) = curves.get(&wire.id)
        && let (Some(first), Some(last)) = (line.first(), line.last())
    {
        let points = pcbcraft_engine::harness::geometry::orthogonal(to_um(area.min, *first), to_um(area.min, *last), &wire.waypoints);
        action = Some(Action::Waypoints(wire.id, points));
    }
    if let Some(from) = pending.and_then(|text| {
        let (plug, cavity) = text.split_once(':')?;
        let plug = harness.plug(plug)?;
        end_point(&End::Cavity { plug: plug.id, cavity: cavity.to_owned() })
    }) && let Some(pointer) = super::camera::local(ui, ui.ctx().pointer_hover_pos())
    {
        painter.add(egui::Shape::dashed_line(&[from.0, pointer], Stroke::new(1.5, t.accent), 6.0, 4.0));
    }
    action = pinout(ui, harness, area, chosen, overlay, &taken).or(action);
    // Where each item is drawn, for Zoom to selection and the Browser: a cable boxes its wires.
    let mut drawn: Vec<(Uuid, Rect)> = boxes.iter().map(|(id, card)| (*id, card.rect)).collect();
    drawn.extend(curves.iter().map(|(id, line)| (*id, Rect::from_points(line))));
    drawn.extend(splices.iter().map(|(id, point)| (*id, Rect::from_center_size(*point, Vec2::splat(4.0 * SPLICE_DOT)))));
    for group in &harness.groups {
        let wires = group.members.iter().filter_map(|member| curves.get(member)).fold(Rect::NOTHING, |all, line| all.union(Rect::from_points(line)));
        if wires.is_positive() {
            drawn.push((group.id, wires));
        }
    }
    super::camera::remember(ui, drawn);
    // A right click on a wire's curve opens the wire's menu, as one on its name does.
    let wire_at = |pointer: Pos2| {
        let (id, _) =
            curves.iter().map(|(id, line)| (*id, distance(pointer, line))).filter(|(_, d)| *d <= WIRE_PICK).min_by(|a, b| a.1.total_cmp(&b.1))?;
        harness.wires.iter().find(|wire| wire.id == id).map(|wire| (id, wire.designator.clone()))
    };
    let rows =
        |ui: &mut Ui, (id, _): &(Uuid, String)| harness.wires.iter().find(|wire| wire.id == *id).and_then(|wire| menus::wire(ui, harness, wire));
    if let Some(picked) = menus::at_pointer(ui, &background, overlay, wire_at, |(_, designator)| format!("wire:{designator}"), rows) {
        action = Some(picked);
    }
    // A double click on a wire adds a bend point on the piece it hits.
    if action.is_none()
        && background.double_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
        && let Some((id, piece)) = curves
            .iter()
            .map(|(id, line)| (*id, closest_piece(pointer, line)))
            .filter(|(_, (_, d))| *d <= WIRE_PICK)
            .min_by(|a, b| a.1.1.total_cmp(&b.1.1))
            .map(|(id, (piece, _))| (id, piece))
        && let Some(wire) = harness.wires.iter().find(|wire| wire.id == id)
    {
        let mut points = wire.waypoints.clone();
        points.insert(if points.is_empty() { 0 } else { piece.min(points.len()) }, to_um(area.min, pointer));
        action = Some(Action::Waypoints(wire.id, points));
    }
    // A wire dragged by its body gets a bend point where it was grabbed, dropped where the drag ends.
    let body_key = ui.scope_id().with("harness_wire_body_drag");
    if background.drag_started()
        && let Some(press) = super::camera::local(ui, ui.input(|input| input.pointer.press_origin()))
        && let Some((id, piece)) = curves
            .iter()
            .map(|(id, line)| (*id, closest_piece(press, line)))
            .filter(|(_, (_, d))| *d <= WIRE_PICK)
            .min_by(|a, b| a.1.1.total_cmp(&b.1.1))
            .map(|(id, (piece, _))| (id, piece))
    {
        ui.data_mut(|data| data.insert_temp(body_key, (id, piece, press)));
    }
    if let Some((id, piece, press)) = ui.data(|data| data.get_temp::<(Uuid, usize, Pos2)>(body_key)) {
        if background.dragged()
            && let Some(pointer) = background.interact_pointer_pos()
        {
            painter.add(egui::Shape::dashed_line(&[press, pointer], Stroke::new(1.5, t.accent), 6.0, 4.0));
            painter.rect_filled(Rect::from_center_size(pointer, vec2(8.0, 8.0)), 1.0, t.accent);
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        if background.drag_stopped() {
            ui.data_mut(|data| data.remove::<(Uuid, usize, Pos2)>(body_key));
            if action.is_none()
                && let Some(end) = super::camera::local(ui, ui.input(|input| input.pointer.latest_pos()))
                && let Some(wire) = harness.wires.iter().find(|wire| wire.id == id)
            {
                let mut points = wire.waypoints.clone();
                points.insert(if points.is_empty() { 0 } else { piece.min(points.len()) }, to_um(area.min, end));
                action = Some(Action::Waypoints(wire.id, points));
            }
        }
    }
    if action.is_none()
        && background.clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        let nearest =
            curves.iter().map(|(id, line)| (*id, distance(pointer, line))).filter(|(_, d)| *d <= WIRE_PICK).min_by(|a, b| a.1.total_cmp(&b.1));
        action = Some(match nearest {
            Some((id, _)) => Action::Select(Some(id)),
            None => Action::Canvas(to_um(area.min, pointer)),
        });
    }
    ui.data_mut(|data| match hint {
        Some(hint) => {
            data.insert_temp(hint_id(), hint);
        }
        None => data.remove::<String>(hint_id()),
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_colors_read_codes_and_names() {
        assert_eq!(wire_color("BK"), wire_color("black"));
        assert_eq!(wire_color("gn/ye"), wire_color("GN"));
        assert_ne!(wire_color("RD"), wire_color("BU"));
        assert_eq!(wire_color("zz"), pcbcraft_chrome::theme::harness::NO_COLOR);
    }

    #[test]
    fn distance_to_a_polyline() {
        let line = [Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0)];
        assert_eq!(distance(Pos2::new(5.0, 3.0), &line), 3.0);
        assert_eq!(distance(Pos2::new(13.0, 4.0), &line), 5.0);
        let bent = [Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0), Pos2::new(10.0, 10.0)];
        assert_eq!(closest_piece(Pos2::new(12.0, 6.0), &bent), (1, 2.0));
    }

    #[test]
    fn a_card_turns_its_wire_side_in_quarter_steps() {
        let right = vec2(1.0, 0.0);
        assert_eq!(turned(right, 0), right);
        assert_eq!(turned(right, 90), vec2(0.0, 1.0));
        assert_eq!(turned(right, 180), vec2(-1.0, 0.0));
        assert_eq!(turned(right, 270), vec2(0.0, -1.0));
        let card = Card { rect: Rect::from_min_size(Pos2::ZERO, vec2(200.0, 70.0)), out: vec2(0.0, -1.0), picture: 0.0 };
        assert!(card.across());
        assert_eq!(card.header().bottom(), 70.0, "wires leaving up put the header at the bottom");
        assert_eq!(card.pin(card.row(1)), Pos2::new(6.0 + CELL * 1.5, 3.0));
    }

    #[test]
    fn bend_points_round_trip_in_micrometres() {
        let origin = Pos2::new(5.0, 7.0);
        assert_eq!(to_um(origin, Pos2::new(6.5, 9.0)), [1_500, 2_000]);
        assert_eq!(from_um(origin, [1_500, 2_000]), Pos2::new(6.5, 9.0));
    }
}
