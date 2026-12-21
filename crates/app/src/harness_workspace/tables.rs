//! The from-to table: one row per wire (designator, from, to, gauge, colour, length, net, and the cable,
//! pair or shield it is in), with separate wire and cable types. Cells share a left edge in each column. A row click selects the wire on
//! the canvas too, and a Ctrl or Shift click adds it to the selection. The colour cell shows a
//! swatch (two tones for a wire with a stripe) and the colour's full name; a click opens the
//! swatch picker, which sets the base colour or the stripe through `harness.set_item`. The Fit
//! table lists each segment's bundle diameter and each covering's fill.
use super::{Action, colors};
use egui::{RichText, Ui};
use pcbcraft_engine::{
    harness::{
        Harness,
        commands::SET_ITEM,
        model::{GroupKind, ItemPart, Wire},
    },
    library::{parts::Reference, sources::Catalog},
};
use serde_json::json;
use uuid::Uuid;

/// The side of a colour swatch in a cell, in points.
const SWATCH: f32 = 14.0;
/// How many swatches one row of the picker holds.
const PICKER_COLUMNS: usize = 7;

/// Show the pinned catalog name when available, otherwise use the saved description, part number
/// or library ID. A wire with no assigned type keeps an empty cell.
fn type_name<'a>(libraries: &'a Catalog, item: &'a ItemPart) -> &'a str {
    if let Some(part) = &item.part {
        let reference = Reference { library: part.library.clone(), id: part.id.clone(), revision: part.revision };
        if let Ok(resolved) = libraries.resolve_part(&reference) {
            return &resolved.definition.name;
        }
    }
    if !item.description.is_empty() {
        &item.description
    } else if !item.mpn.is_empty() {
        &item.mpn
    } else {
        item.part.as_ref().map_or("", |part| &part.id)
    }
}

/// The swatch picker of `wire`: a row of base colours and a row of stripe colours with None.
/// Swatches publish `harness.table.color.<wire>:base:<code>` and `...:stripe:<code>` (`none`).
fn picker(ui: &mut Ui, wire: &Wire) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let mut action = None;
    let set = |fields: serde_json::Value| Some(Action::Command(SET_ITEM, json!({"item":wire.id,"fields":fields})));
    for (kind, title, current) in [("base", "Base colour", wire.color.as_str()), ("stripe", "Stripe", wire.stripe.as_str())] {
        ui.label(pcbcraft_chrome::shell::dim(title));
        for row in colors::WIRE_COLORS.chunks(PICKER_COLUMNS) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (code, name) in row {
                    let label = format!("{} {kind} {name}", wire.designator);
                    let (rect, swatch) = ui.allocate_exact_size(egui::Vec2::splat(t.control_height), egui::Sense::click());
                    swatch.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &label));
                    pcbcraft_chrome::automation::publish(ui, &swatch, format!("harness.table.color.{}:{kind}:{code}", wire.designator));
                    let picked = current.eq_ignore_ascii_case(code);
                    if picked || swatch.hovered() {
                        ui.painter().rect_filled(rect, 4.0, if picked { t.accent_soft } else { t.hover });
                    }
                    colors::swatch(
                        ui.painter(),
                        rect.shrink(t.space_6),
                        (super::canvas::wire_color(code), None),
                        if picked { t.accent } else { t.border },
                    );
                    if swatch.on_hover_text(format!("{name} ({code})")).clicked() {
                        action = set(json!({ if kind == "base" { "color" } else { "stripe" }: code }));
                    }
                }
            });
        }
        if kind == "stripe" {
            let none = pcbcraft_chrome::controls::small_button(ui, "No stripe");
            pcbcraft_chrome::automation::publish(ui, &none, format!("harness.table.color.{}:stripe:none", wire.designator));
            if none.clicked() {
                action = set(json!({"stripe":""}));
            }
        }
    }
    action
}

/// The colour cell of `wire`: its swatch and full colour name as one button that opens the
/// picker. A code that is no colour (such as BLE) gets the error outline; the check lists it too.
fn color_cell(ui: &mut Ui, wire: &Wire) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let name = colors::full_name(&wire.color, &wire.stripe);
    let galley = ui.painter().layout_no_wrap(if name.is_empty() { "None".to_owned() } else { name.clone() }, super::style::body(), t.text);
    let size = egui::vec2(SWATCH + 6.0 + galley.size().x + 8.0, galley.size().y.max(SWATCH) + 4.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, format!("{} color {name}", wire.designator)));
    pcbcraft_chrome::automation::publish(ui, &response, format!("harness.table.color.{}", wire.designator));
    if response.hovered() {
        ui.painter().rect_filled(rect, 3.0, t.hover);
    }
    let swatch = egui::Rect::from_min_size(egui::pos2(rect.left() + 3.0, rect.center().y - SWATCH / 2.0), egui::Vec2::splat(SWATCH));
    colors::swatch(ui.painter(), swatch, colors::tones(&wire.color, &wire.stripe), t.border);
    ui.painter().galley(egui::pos2(swatch.right() + 6.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
    let unknown = [wire.color.as_str(), wire.stripe.as_str()].into_iter().find_map(pcbcraft_engine::harness::wiring::unknown_color);
    if unknown.is_some() {
        ui.painter().rect_stroke(rect, 2.0, egui::Stroke::new(1.5, t.error), egui::StrokeKind::Outside);
    }
    let hint = match unknown {
        Some(part) => format!("{part} is not a colour code (BK, RD, GN/YE) or a colour name. Click to pick a colour."),
        None => "Click to pick the base colour and the stripe".to_owned(),
    };
    egui::Popup::menu(&response.clone().on_hover_text(hint))
        .frame(pcbcraft_chrome::menu::frame())
        .show(|ui| picker(ui, wire))
        .and_then(|shown| shown.inner)
}

/// Paint the from-to table of `harness` and return the person's action, if any.
pub(super) fn show(ui: &mut Ui, harness: &Harness, variant: Option<&str>, libraries: &Catalog, chosen: &[Uuid]) -> Option<Action> {
    // The wire ends that are the shown variant's own: marked, so a move made in a variant reads as such.
    let own = variant.and_then(|name| harness.variant(name)).map(|found| (&found.name, &found.ends));
    let mut action = None;
    // The Wires card scrolls the rows; a narrow card scrolls the columns here.
    egui::ScrollArea::horizontal().id_salt("harness_from_to").auto_shrink([false, true]).show(ui, |ui| {
        // Keep each value on one line. The grid left-aligns each widget and centers it vertically.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let headings = ["Wire", "From", "To", "Gauge", "Color", "Wire type", "Cable type", "Length", "Net", "Group"];
        egui::Grid::new("harness_from_to_grid").striped(true).num_columns(headings.len()).spacing([14.0, 4.0]).show(ui, |ui| {
            for heading in headings {
                ui.label(RichText::new(heading).strong());
            }
            ui.end_row();
            for wire in &harness.wires {
                let selected = chosen.contains(&wire.id);
                let name = if wire.spare { format!("{} (spare)", wire.designator) } else { wire.designator.clone() };
                let row = ui.selectable_label(selected, name);
                pcbcraft_chrome::automation::publish(ui, &row, format!("harness.table.row.{}", wire.designator));
                if row.clicked() {
                    let adding = ui.input(|input| input.modifiers.command || input.modifiers.ctrl || input.modifiers.shift);
                    action = Some(if adding { Action::Toggle(wire.id) } else { Action::Select(Some(wire.id)) });
                }
                let ends = own.and_then(|(name, ends)| Some((name, ends.get(&wire.id)?)));
                for (side, end, mine) in
                    [("from", &wire.from, ends.map(|(_, e)| e.from.is_some())), ("to", &wire.to, ends.map(|(_, e)| e.to.is_some()))]
                {
                    match ends.filter(|_| mine == Some(true)) {
                        Some((name, _)) => {
                            let color = pcbcraft_chrome::Tokens::get().accent;
                            let cell = ui.label(RichText::new(format!("{} •", harness.end_text(end))).color(color));
                            pcbcraft_chrome::automation::publish(ui, &cell, format!("harness.table.own.{}.{side}", wire.designator));
                            cell.on_hover_text(format!("Only in {name}. The full harness and the other variants end this wire elsewhere."));
                        }
                        None => _ = ui.label(harness.end_text(end)),
                    }
                }
                ui.label(wire.gauge.to_string());
                if let Some(picked) = color_cell(ui, wire) {
                    action = Some(picked);
                }
                let groups = harness.groups.iter().filter(|group| group.members.contains(&wire.id));
                let cable = groups.clone().find(|group| matches!(group.kind, GroupKind::Cable { .. }));
                ui.label(type_name(libraries, &wire.spec));
                ui.label(cable.map_or("", |group| type_name(libraries, &group.item)));
                ui.label(wire.length.as_ref().map(super::layout::with_tolerance).unwrap_or_default());
                ui.label(wire.net.as_deref().unwrap_or(""));
                ui.label(groups.map(|group| group.designator.as_str()).collect::<Vec<_>>().join(", "));
                ui.end_row();
            }
        });
    });
    action
}

/// Paint the Fit table of `harness`: one row per segment with its wire count, bare and dressed
/// bundle diameter in mm, and each covering's fill. Rows publish `harness.fit.row.<N1-N2>`.
pub(super) fn fit(ui: &mut Ui, harness: &Harness) {
    let rows = pcbcraft_engine::harness::geometry::fit(harness);
    let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    let mm = |um: &serde_json::Value| format!("{:.2} mm", um.as_i64().unwrap_or(0) as f64 / 1000.0);
    egui::ScrollArea::vertical().id_salt("harness_fit").show(ui, |ui| {
        egui::Grid::new("harness_fit_grid").striped(true).num_columns(5).spacing([12.0, 4.0]).show(ui, |ui| {
            for heading in ["Segment", "Wires", "Bundle", "Dressed", "Covering fill"] {
                ui.label(RichText::new(heading).strong());
            }
            ui.end_row();
            for row in rows {
                let name = row["segment"].as_str().unwrap_or_default();
                let response = ui.label(name);
                pcbcraft_chrome::automation::publish(ui, &response, format!("harness.fit.row.{name}"));
                ui.label(row["wires"].to_string());
                ui.label(mm(&row["bundle_um"]));
                ui.label(mm(&row["dressed_um"]));
                let fills: Vec<String> = row["coverings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|covering| match covering["fill"].as_f64() {
                        Some(fill) => format!("{} {fill:.3}", covering["description"].as_str().unwrap_or("covering")),
                        None => format!("{} (no inner diameter)", covering["description"].as_str().unwrap_or("covering")),
                    })
                    .collect();
                ui.label(fills.join("; "));
                ui.end_row();
            }
        });
    });
}
