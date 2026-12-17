//! The wiring canvas: each plug is a box with its numbered cavities, each wire a curve in its
//! insulation colour between two cavities. Connectors stack on the left, terminals on the right.
//! A plug mated with a board header shows a `mates J1` badge. Cavities, plugs and wires are click
//! targets; cavities publish `harness.canvas.cavity.<plug>.<cavity>`.
use super::Action;
use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, vec2};
use pcbcraft_engine::harness::{
    Harness,
    model::{End, Plug, PlugKind},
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
/// `selection` is drawn highlighted; `pending` is the first end of a wire being drawn.
pub(super) fn show(ui: &mut Ui, harness: &Harness, area: Rect, selection: Option<Uuid>, pending: Option<&str>) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let background = ui.interact(area, ui.scope_id().with("harness_canvas"), Sense::click());
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 4.0, t.canvas);
    if harness.plugs.is_empty() {
        painter.text(area.center(), egui::Align2::CENTER_CENTER, "Add a plug from Capture > Place", egui::FontId::proportional(14.0), t.text_dim);
    }
    let boxes = layout(harness, area);
    let plugs: BTreeMap<Uuid, &Plug> = harness.plugs.iter().map(|plug| (plug.id, plug)).collect();
    let end_point = |end: &End| -> Option<(Pos2, f32)> {
        let End::Cavity { plug, cavity } = end else { return None };
        let item = plugs.get(plug)?;
        let index = item.cavities.iter().position(|row| &row.name == cavity)?;
        let side = if item.kind == PlugKind::Connector { 1.0 } else { -1.0 };
        Some((pin(item.kind, cavity_rect(*boxes.get(plug)?, index)), side))
    };
    let mut action = None;
    // Wires first, so plug boxes paint over their ends.
    let mut curves = Vec::new();
    for wire in &harness.wires {
        let (Some((a, a_out)), Some((b, b_out))) = (end_point(&wire.from), end_point(&wire.to)) else { continue };
        let line = curve(a, b, a_out, b_out);
        let selected = selection == Some(wire.id);
        let width = if selected { 6.0 } else { 3.5 };
        painter.add(egui::Shape::line(line.clone(), Stroke::new(width + 2.0, if selected { t.accent } else { t.text_dim })));
        painter.add(egui::Shape::line(line.clone(), Stroke::new(width, wire_color(&wire.color))));
        let middle = line[line.len() / 2];
        painter.text(middle + vec2(0.0, -10.0), egui::Align2::CENTER_BOTTOM, &wire.designator, egui::FontId::proportional(12.0), t.text);
        curves.push((wire.id, line));
    }
    for plug in &harness.plugs {
        let Some(&plug_box) = boxes.get(&plug.id) else { continue };
        let selected = selection == Some(plug.id);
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
            if response.hovered() || pending == Some(endpoint.as_str()) {
                painter.rect_filled(row.shrink(1.0), 2.0, t.hover);
            }
            painter.line_segment([row.left_top(), row.right_top()], Stroke::new(0.5, t.border));
            let text = if cavity.label.is_empty() { cavity.name.clone() } else { format!("{}  {}", cavity.name, cavity.label) };
            let anchor = if plug.kind == PlugKind::Connector {
                (row.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER)
            } else {
                (row.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER)
            };
            painter.text(anchor.0, anchor.1, text, egui::FontId::monospace(12.0), t.text);
            painter.circle_filled(pin(plug.kind, row), 3.0, t.text_dim);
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
