//! The wiring canvas: each plug is a box with its numbered cavities, each wire a curve in its
//! insulation colour between two cavities. Connectors stack on the left, terminals on the right,
//! splices are filled dots in the middle column, and an open end is a ring a short way out from its
//! cavity. A spare wire is dashed. A cable draws a jacket band over its members, a twisted pair a
//! twist glyph and a shield a dashed band; a plugged cavity shows a filled square. A plug mated
//! with a board header shows a `mates J1` badge. Cavities, plugs and wires are click targets;
//! cavities publish `harness.canvas.cavity.<plug>.<cavity>`, and a right click opens the cavity
//! menu with `harness.canvas.plug_cavity`. The Trace tool's wires draw in the selection outline
//! and its cavities get an accent fill.
use super::Action;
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
pub(super) fn wire_color(code: &str) -> Color32 {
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
    line.windows(2)
        .map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let ab = b - a;
            let t = if ab.length_sq() > 0.0 { ((point - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            (a + ab * t).distance(point)
        })
        .fold(f32::INFINITY, f32::min)
}

/// Paint the canvas of `harness` in `area` and return the click the person made, if any.
/// `selection` is drawn highlighted; `pending` is the first end of a wire being drawn; `traced`
/// holds the wire designators and `X1:6` cavities of a trace, drawn highlighted too.
pub(super) fn show(ui: &mut Ui, harness: &Harness, area: Rect, chosen: &[Uuid], pending: Option<&str>, traced: &[String]) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let background = ui.interact(area, ui.scope_id().with("harness_canvas"), Sense::click());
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
        let line = curve(a, b, a_out, b_out);
        let selected = chosen.contains(&wire.id) || traced.contains(&wire.designator);
        let width = if selected { 6.0 } else { 3.5 };
        let color = wire_color(&wire.color);
        if wire.spare {
            painter.extend(egui::Shape::dashed_line(&line, Stroke::new(width, color), 8.0, 5.0));
        } else {
            painter.add(egui::Shape::line(line.clone(), Stroke::new(width + 2.0, if selected { t.accent } else { t.text_dim })));
            painter.add(egui::Shape::line(line.clone(), Stroke::new(width, color)));
        }
        if let Some(point) = open {
            painter.circle(point, 4.0, t.canvas, Stroke::new(1.5, t.text_dim));
        }
        let label = line[line.len() / 4];
        painter.text(label + vec2(0.0, -8.0), egui::Align2::CENTER_BOTTOM, &wire.designator, egui::FontId::proportional(12.0), t.text);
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
        painter.text(top - vec2(0.0, 3.0), egui::Align2::CENTER_BOTTOM, &group.designator, egui::FontId::proportional(12.0), t.accent);
    }
    for splice in &harness.splices {
        let Some(&point) = splices.get(&splice.id) else { continue };
        painter.circle_filled(point, SPLICE_DOT, t.text);
        painter.text(point + vec2(0.0, -SPLICE_DOT - 2.0), egui::Align2::CENTER_BOTTOM, &splice.designator, egui::FontId::proportional(12.0), t.text);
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
        let title =
            if plug.item.description.is_empty() { plug.designator.clone() } else { format!("{}  {}", plug.designator, plug.item.description) };
        painter.with_clip_rect(header.shrink(2.0)).text(
            header.left_center() + vec2(8.0, 0.0),
            egui::Align2::LEFT_CENTER,
            title,
            egui::FontId::proportional(13.0),
            t.text,
        );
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
            let response = ui.interact(row, ui.scope_id().with(("harness_cavity", plug.id, index)), Sense::click());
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
            if response.clicked() {
                action = Some(Action::Cavity(endpoint));
            }
        }
    }
    if let Some(from) = pending.and_then(|text| {
        let (plug, cavity) = text.split_once(':')?;
        let plug = harness.plug(plug)?;
        end_point(&End::Cavity { plug: plug.id, cavity: cavity.to_owned() })
    }) && let Some(pointer) = ui.ctx().pointer_hover_pos()
    {
        painter.add(egui::Shape::dashed_line(&[from.0, pointer], Stroke::new(1.5, t.accent), 6.0, 4.0));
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
    }
}
