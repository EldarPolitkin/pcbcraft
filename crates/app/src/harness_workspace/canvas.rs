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
//! A wire not yet routed on the layout is dashed. A double click on a wire adds a bend point; a
//! selected wire shows its bend points, which drag to move and double-click to remove.
use super::{
    Action,
    section::{Overlay, WARNING},
};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, vec2};
use pcbcraft_engine::harness::{
    Harness,
    model::{End, GroupKind, Plug, PlugKind},
};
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

/// The painted colour of a wire colour code (DIN IEC 60757 two-letter codes, or a few names).
/// Unknown codes paint grey.
pub(crate) fn wire_color(code: &str) -> Color32 {
    let first = code.split(['/', '-', '+']).next().unwrap_or_default().trim().to_ascii_uppercase();
    match first.as_str() {
        "BK" | "BLACK" => Color32::from_rgb(40, 40, 40),
        "BN" | "BROWN" => Color32::from_rgb(130, 80, 40),
        "RD" | "RED" => Color32::from_rgb(220, 50, 47),
        "OG" | "ORANGE" => Color32::from_rgb(245, 140, 30),
        "YE" | "YELLOW" => Color32::from_rgb(240, 210, 40),
        "GN" | "GREEN" => Color32::from_rgb(40, 170, 70),
        "BU" | "BLUE" => Color32::from_rgb(40, 110, 220),
        "VT" | "VIOLET" => Color32::from_rgb(140, 70, 200),
        "GY" | "GREY" | "GRAY" => Color32::from_rgb(150, 150, 150),
        "WH" | "WHITE" => Color32::from_rgb(240, 240, 240),
        "PK" | "PINK" => Color32::from_rgb(240, 130, 180),
        "TQ" | "TURQUOISE" => Color32::from_rgb(40, 200, 200),
        _ => Color32::from_rgb(120, 120, 120),
    }
}

/// Where each plug box sits: connectors in the left column, terminals in the right, each in
/// designator order, wrapping to a new column pair when a column is full.
fn layout(harness: &Harness, area: Rect) -> BTreeMap<Uuid, Rect> {
    let mut boxes = BTreeMap::new();
    for (column, kind) in [(0, PlugKind::Connector), (1, PlugKind::Terminal)] {
        let x = if column == 0 { area.left() + MARGIN } else { (area.right() - MARGIN - BOX_WIDTH).max(area.left() + MARGIN + BOX_WIDTH + 120.0) };
        let mut y = area.top() + MARGIN;
        let mut shift = 0.0;
        for plug in harness.plugs.iter().filter(|plug| plug.kind == kind) {
            let height = HEADER + ROW * plug.cavities.len() as f32 + 6.0;
            if y + height > area.bottom() - MARGIN && y > area.top() + MARGIN {
                y = area.top() + MARGIN;
                shift += if column == 0 { BOX_WIDTH + GAP } else { -(BOX_WIDTH + GAP) };
            }
            boxes.insert(plug.id, Rect::from_min_size(Pos2::new(x + shift, y), vec2(BOX_WIDTH, height)));
            y += height + GAP;
        }
    }
    boxes
}

/// Where each splice dot sits: a column in the middle of `area`, in designator order.
fn splice_points(harness: &Harness, area: Rect) -> BTreeMap<Uuid, Pos2> {
    let step = (area.height() - 2.0 * MARGIN) / (harness.splices.len() as f32 + 1.0);
    harness
        .splices
        .iter()
        .enumerate()
        .map(|(index, splice)| (splice.id, Pos2::new(area.center().x, area.top() + MARGIN + step * (index as f32 + 1.0))))
        .collect()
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

/// The rectangle of cavity row `index` inside a plug box.
fn cavity_rect(plug_box: Rect, index: usize) -> Rect {
    Rect::from_min_size(Pos2::new(plug_box.left(), plug_box.top() + HEADER + ROW * index as f32), vec2(plug_box.width(), ROW))
}

/// The point where a wire meets cavity row `rect`: the right edge for connectors, the left for terminals.
fn pin(kind: PlugKind, rect: Rect) -> Pos2 {
    match kind {
        PlugKind::Connector => rect.right_center(),
        PlugKind::Terminal => rect.left_center(),
    }
}

/// Sample a wire curve between two pins, leaving each pin horizontally.
fn curve(a: Pos2, b: Pos2, a_out: f32, b_out: f32) -> Vec<Pos2> {
    let reach = ((b.x - a.x).abs() * 0.5).max(40.0);
    let c1 = Pos2::new(a.x + a_out * reach, a.y);
    let c2 = Pos2::new(b.x + b_out * reach, b.y);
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
fn to_um(origin: Pos2, point: Pos2) -> [i64; 2] {
    let at = (point - origin) * 1000.0;
    [at.x.round() as i64, at.y.round() as i64]
}

/// The canvas point of stored bend point `um`, from the canvas corner `origin`.
fn from_um(origin: Pos2, um: [i64; 2]) -> Pos2 {
    origin + vec2(um[0] as f32, um[1] as f32) / 1000.0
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
    let background = ui.interact(area, ui.scope_id().with("harness_canvas"), Sense::click());
    // The cavity a drag started on (`X1:6`), kept across frames; Ctrl moves its wires instead.
    let drag_key = ui.scope_id().with("harness_cavity_drag");
    let dragging = ui.data(|data| data.get_temp::<String>(drag_key));
    let moving = dragging.as_ref().filter(|_| ui.input(|input| input.modifiers.command || input.modifiers.ctrl)).and_then(|source| {
        let (plug, cavity) = source.split_once(':')?;
        Some((harness.plug(plug)?.id, cavity.to_owned()))
    });
    let time = ui.input(|input| input.time) as f32;
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 4.0, t.canvas);
    if harness.plugs.is_empty() {
        painter.text(area.center(), egui::Align2::CENTER_CENTER, "Add a plug from Capture > Place", egui::FontId::proportional(14.0), t.text_dim);
    }
    let boxes = layout(harness, area);
    let splices = splice_points(harness, area);
    let plugs: BTreeMap<Uuid, &Plug> = harness.plugs.iter().map(|plug| (plug.id, plug)).collect();
    let end_point = |end: &End| -> Option<(Pos2, f32)> {
        match end {
            End::Cavity { plug, cavity } => {
                let item = plugs.get(plug)?;
                let index = item.cavities.iter().position(|row| &row.name == cavity)?;
                let side = if item.kind == PlugKind::Connector { 1.0 } else { -1.0 };
                Some((pin(item.kind, cavity_rect(*boxes.get(plug)?, index)), side))
            }
            End::Splice { splice } => splices.get(splice).map(|point| (*point, 0.0)),
            End::Open => None,
        }
    };
    let mut action = None;
    // Wires first, so plug boxes paint over their ends.
    let mut curves: BTreeMap<Uuid, Vec<Pos2>> = BTreeMap::new();
    for wire in &harness.wires {
        let ((a, a_out), (b, b_out), open) = match (end_point(&wire.from), end_point(&wire.to)) {
            (Some(a), Some(b)) => (a, b, None),
            (Some((a, side)), None) if wire.to == End::Open => {
                let b = a + vec2(if side == 0.0 { 1.0 } else { side } * OPEN_REACH, 0.0);
                ((a, side), (b, -side), Some(b))
            }
            (None, Some((b, side))) if wire.from == End::Open => {
                let a = b + vec2(if side == 0.0 { 1.0 } else { side } * OPEN_REACH, 0.0);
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
        let selected = chosen.contains(&wire.id) || traced.contains(&wire.designator) || overlay.lit.contains(&wire.id);
        let width = if selected { 6.0 } else { 3.5 };
        // While a Ctrl-drag moves a cavity's wires, those run with dots and the rest dim.
        let moved = moving.as_ref().map(|(plug, cavity)| {
            [&wire.from, &wire.to].into_iter().any(|end| matches!(end, End::Cavity { plug: p, cavity: c } if p == plug && c == cavity))
        });
        let color = if moved == Some(false) { wire_color(&wire.color).gamma_multiply(super::layout::DIM) } else { wire_color(&wire.color) };
        // Not yet routed on a layout that has segments: dashed until it is.
        let unrouted = view.dash && wire.path.is_empty() && !harness.segments.is_empty();
        if wire.spare || unrouted {
            painter.extend(egui::Shape::dashed_line(&line, Stroke::new(width, color), 8.0, 5.0));
        } else {
            painter.add(egui::Shape::line(line.clone(), Stroke::new(width + 2.0, if selected { t.accent } else { t.text_dim })));
            painter.add(egui::Shape::line(line.clone(), Stroke::new(width, color)));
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
        let label = line[line.len() / 4];
        if view.ids {
            painter.text(label + vec2(0.0, -8.0), egui::Align2::CENTER_BOTTOM, &wire.designator, egui::FontId::proportional(12.0), t.text);
        }
        if view.warnings && overlay.warned.contains(&wire.id) {
            painter.circle_filled(label + vec2(10.0, -14.0), 4.0, WARNING);
        }
        curves.insert(wire.id, line);
    }
    // Groups over their members: a jacket band for a cable, a twist glyph for a pair, a dashed band for a shield.
    let wires_of = |id: Uuid| -> Vec<Uuid> {
        match harness.groups.iter().find(|group| group.id == id) {
            Some(group) => group.members.clone(),
            None => vec![id],
        }
    };
    for group in &harness.groups {
        let members: Vec<Uuid> = group.members.iter().flat_map(|member| wires_of(*member)).collect();
        let lines: Vec<&Vec<Pos2>> = members.iter().filter_map(|member| curves.get(member)).collect();
        if lines.is_empty() || lines.iter().any(|line| line.len() < 19) {
            continue;
        }
        // The sleeve: at each sample, from the highest member point to the lowest, padded.
        let pad = if matches!(group.kind, GroupKind::Shield { .. }) { 9.0 } else { 5.0 };
        let reach = |index: usize, pick: fn(f32, f32) -> f32| lines.iter().map(|line| line[index].y).fold(lines[0][index].y, pick);
        let middle = middle_line(&lines);
        let upper: Vec<Pos2> = (8..=16).map(|index| Pos2::new(middle[index].x, reach(index, f32::min) - pad)).collect();
        let lower: Vec<Pos2> = (8..=16).map(|index| Pos2::new(middle[index].x, reach(index, f32::max) + pad)).collect();
        let (top, bottom) = (upper[4], lower[4]);
        match group.kind {
            GroupKind::Cable { .. } => {
                let fill = Color32::from_rgba_unmultiplied(150, 150, 165, 70);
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
                // Two waves that cross between the two wires: a twist.
                let (mid, amp) = (top.y + (bottom.y - top.y) / 2.0, ((bottom.y - top.y) / 2.0 - 2.0).max(5.0));
                for sign in [1.0, -1.0] {
                    let wave: Vec<Pos2> = (0..=24)
                        .map(|step| {
                            let s = step as f32 / 24.0;
                            Pos2::new(top.x - 16.0 + 32.0 * s, mid + sign * amp * (s * std::f32::consts::TAU).cos())
                        })
                        .collect();
                    painter.add(egui::Shape::line(wave, Stroke::new(2.0, t.accent)));
                }
            }
            GroupKind::Shield { .. } => {
                for edge in [&upper, &lower] {
                    painter.extend(egui::Shape::dashed_line(edge, Stroke::new(1.5, t.accent), 4.0, 3.0));
                }
                painter.extend(egui::Shape::dashed_line(&[upper[0], lower[0]], Stroke::new(1.5, t.accent), 4.0, 3.0));
            }
        }
        if view.ids {
            painter.text(top - vec2(0.0, 3.0), egui::Align2::CENTER_BOTTOM, &group.designator, egui::FontId::proportional(12.0), t.accent);
        }
    }
    for splice in harness.splices.iter().filter(|_| view.inline) {
        let Some(&point) = splices.get(&splice.id) else { continue };
        painter.circle_filled(point, SPLICE_DOT, t.text);
        if view.ids {
            painter.text(
                point + vec2(0.0, -SPLICE_DOT - 2.0),
                egui::Align2::CENTER_BOTTOM,
                &splice.designator,
                egui::FontId::proportional(12.0),
                t.text,
            );
        }
    }
    for plug in &harness.plugs {
        let Some(&plug_box) = boxes.get(&plug.id) else { continue };
        let selected = chosen.contains(&plug.id);
        painter.rect_filled(plug_box, 4.0, t.panel);
        painter.rect_stroke(
            plug_box,
            4.0,
            Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { t.accent } else { t.border }),
            egui::StrokeKind::Inside,
        );
        let header = Rect::from_min_size(plug_box.min, vec2(plug_box.width(), HEADER));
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
            egui::FontId::proportional(13.0),
            t.text,
        );
        if view.warnings && overlay.warned.contains(&plug.id) {
            painter.circle_filled(header.right_top() + vec2(-5.0, 5.0), 4.0, WARNING);
        }
        if let Some(mate) = &plug.mates {
            // The mated board header, as a badge on the right of the title row.
            let badge = format!("mates {}", mate.reference);
            let galley = painter.layout_no_wrap(badge, egui::FontId::proportional(11.0), t.accent);
            let rect = Rect::from_min_size(
                header.right_center() - vec2(galley.size().x + 14.0, galley.size().y / 2.0 + 2.0),
                galley.size() + vec2(8.0, 4.0),
            );
            painter.rect_filled(rect, 3.0, t.canvas);
            painter.rect_stroke(rect, 3.0, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
            painter.galley(rect.min + vec2(4.0, 2.0), galley, t.accent);
        }
        if ui.interact(header, ui.scope_id().with(("harness_plug", plug.id)), Sense::click()).clicked() {
            action = Some(Action::Select(Some(plug.id)));
        }
        for (index, cavity) in plug.cavities.iter().enumerate() {
            let row = cavity_rect(plug_box, index);
            let endpoint = format!("{}:{}", plug.designator, cavity.name);
            let response = ui.interact(row, ui.scope_id().with(("harness_cavity", plug.id, index)), Sense::click_and_drag());
            pcbcraft_chrome::automation::publish(ui, &response, format!("harness.canvas.cavity.{}.{}", plug.designator, cavity.name));
            if traced.contains(&endpoint) {
                painter.rect_filled(row.shrink(1.0), 2.0, t.accent.gamma_multiply(0.35));
            } else if response.hovered() || pending == Some(endpoint.as_str()) {
                painter.rect_filled(row.shrink(1.0), 2.0, t.hover);
            }
            painter.line_segment([row.left_top(), row.right_top()], Stroke::new(0.5, t.border));
            let mut text = if cavity.label.is_empty() { cavity.name.clone() } else { format!("{}  {}", cavity.name, cavity.label) };
            if cavity.plugged {
                text.push_str("  plugged");
            }
            let anchor = if plug.kind == PlugKind::Connector {
                (row.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER)
            } else {
                (row.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER)
            };
            painter.text(anchor.0, anchor.1, text, egui::FontId::monospace(12.0), t.text);
            if cavity.plugged {
                painter.rect_filled(Rect::from_center_size(pin(plug.kind, row), vec2(9.0, 9.0)), 1.0, t.text);
            } else {
                painter.circle_filled(pin(plug.kind, row), 3.0, t.text_dim);
            }
            response.context_menu(|ui| {
                let button = ui.button(if cavity.plugged { "Unplug cavity" } else { "Plug cavity" });
                pcbcraft_chrome::automation::publish(ui, &button, "harness.canvas.plug_cavity");
                if button.clicked() {
                    action = Some(Action::PlugCavity(endpoint.clone(), !cavity.plugged));
                    ui.close();
                }
            });
            if response.drag_started() {
                ui.data_mut(|data| data.insert_temp(drag_key, endpoint.clone()));
            }
            if response.dragged()
                && let Some(pointer) = response.interact_pointer_pos()
            {
                painter.add(egui::Shape::dashed_line(&[pin(plug.kind, row), pointer], Stroke::new(1.5, t.accent), 6.0, 4.0));
            }
            if response.drag_stopped() {
                ui.data_mut(|data| data.remove::<String>(drag_key));
                let (end, ctrl) = ui.input(|input| (input.pointer.latest_pos(), input.modifiers.command || input.modifiers.ctrl));
                let target = end.and_then(|end| {
                    harness.plugs.iter().find_map(|other| {
                        let other_box = boxes.get(&other.id)?;
                        let index = (0..other.cavities.len()).find(|index| cavity_rect(*other_box, *index).contains(end))?;
                        Some(format!("{}:{}", other.designator, other.cavities[index].name))
                    })
                });
                if let Some(target) = target.filter(|target| *target != endpoint) {
                    action = Some(if ctrl { Action::MoveConnections(endpoint.clone(), target) } else { Action::Connect(endpoint.clone(), target) });
                }
            }
            if response.clicked() {
                action = Some(Action::Cavity(endpoint));
            }
        }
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
                && let Some(end) = ui.input(|input| input.pointer.latest_pos())
            {
                let mut points = wire.waypoints.clone();
                points[index] = to_um(area.min, end);
                action = Some(Action::Waypoints(wire.id, points));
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
    }) && let Some(pointer) = ui.ctx().pointer_hover_pos()
    {
        painter.add(egui::Shape::dashed_line(&[from.0, pointer], Stroke::new(1.5, t.accent), 6.0, 4.0));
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
    if action.is_none()
        && background.clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        let nearest =
            curves.iter().map(|(id, line)| (*id, distance(pointer, line))).filter(|(_, d)| *d <= WIRE_PICK).min_by(|a, b| a.1.total_cmp(&b.1));
        action = Some(Action::Select(nearest.map(|(id, _)| id)));
    }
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
        assert_eq!(wire_color("zz"), Color32::from_rgb(120, 120, 120));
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
    fn bend_points_round_trip_in_micrometres() {
        let origin = Pos2::new(5.0, 7.0);
        assert_eq!(to_um(origin, Pos2::new(6.5, 9.0)), [1_500, 2_000]);
        assert_eq!(from_um(origin, [1_500, 2_000]), Pos2::new(6.5, 9.0));
    }
}
