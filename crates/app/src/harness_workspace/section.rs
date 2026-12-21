//! The Harness pane overlays: the one-line selection summary at the bottom left, the segment
//! cross-section card (packed wire circles from `harness.cross_section`, pinned beside the bundle
//! on request) and the view toggle row at the bottom right. Card circles publish
//! `harness.section.wire.<wire>` (`harness.section.pinned.<segment>.wire.<wire>` on a pinned
//! card), the pin buttons `harness.section.pin` and `harness.section.unpin.<segment>`, and the
//! toggles `harness.view.<name>`.
use super::{Action, canvas::wire_color};
use crate::keymap::{
    HARNESS_VIEW_DASH, HARNESS_VIEW_FIT, HARNESS_VIEW_IDS, HARNESS_VIEW_INLINE, HARNESS_VIEW_NET, HARNESS_VIEW_PARTS, HARNESS_VIEW_SCALE,
    HARNESS_VIEW_WARNINGS,
};
use egui::{Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use pcbcraft_engine::harness::{Harness, check::cross_section_milli, model::End};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) use pcbcraft_chrome::theme::harness::FINDING as WARNING;
use pcbcraft_chrome::theme::harness::{AMBER, COPPER, GOOD};
/// The card width and the side of its drawing, in points.
const CARD_WIDTH: f32 = 280.0;
const DRAWING: f32 = 140.0;
/// The height of one text row of the card, in points.
const ROW: f32 = 18.0;
/// The height of one wire dimension beside the drawing, and of the bundle dimension under it.
const DIM_ROW: f32 = 13.0;
const DIM_BAND: f32 = 30.0;
/// The most wires that get a dimension of their own; the rest keep their hover text.
const MAX_DIMS: usize = 20;
/// How many characters of a verdict row fit one line of the card, in small print.
const ROW_CHARS: usize = 46;

/// A length in millimetres with at most one decimal and no trailing zero: `8`, `3.5`.
fn short_mm(um: f64) -> String {
    let text = format!("{:.1}", um / 1000.0);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// One row per covering and clip of `reply`: the name, the value, the limit and the verdict in
/// plain words, with whether it passes (`None` when the part states no limit).
pub(super) fn verdict_rows(reply: &Value) -> Vec<(String, Option<bool>)> {
    let bundle = short_mm(reply["bundle_um"].as_f64().unwrap_or(0.0));
    let mut rows = Vec::new();
    for covering in reply["coverings"].as_array().into_iter().flatten() {
        let kind = covering["kind"].as_str().unwrap_or("covering").replace('_', " ");
        let name = match covering["mpn"].as_str().filter(|mpn| !mpn.is_empty()) {
            Some(mpn) => format!("{mpn} {kind}"),
            None => kind[..1].to_uppercase() + &kind[1..],
        };
        let limits = |index: usize| covering["limits"][index].as_f64().unwrap_or(if index == 0 { 0.3 } else { 1.0 });
        let text = match covering["fill"].as_f64() {
            Some(fill) => {
                let verdict = if fill > limits(1) {
                    "too tight"
                } else if fill < limits(0) {
                    "too loose"
                } else {
                    "ok"
                };
                format!("{name}: fill {:.0} %, needs {:.0}-{:.0} % ({verdict})", fill * 100.0, limits(0) * 100.0, limits(1) * 100.0)
            }
            None => format!("{name}: no inner diameter, fill unknown"),
        };
        rows.push((text, covering["ok"].as_bool()));
    }
    for clip in reply["clips"].as_array().into_iter().flatten() {
        let name = clip["designator"].as_str().unwrap_or("K?");
        let range = |index: usize| clip["range_um"][index].as_f64().unwrap_or(0.0);
        let text = match clip["ok"].as_bool() {
            None => format!("Clip {name}: no bundle range, bundle {bundle} mm"),
            Some(ok) => {
                let verdict = if ok {
                    "ok"
                } else if reply["bundle_um"].as_f64().unwrap_or(0.0) < range(0) {
                    "too small"
                } else {
                    "too big"
                };
                format!("Clip {name}: holds {}-{} mm, bundle {bundle} mm ({verdict})", short_mm(range(0)), short_mm(range(1)))
            }
        };
        rows.push((text, clip["ok"].as_bool()));
    }
    rows
}

/// The height of the card's drawing for `wires` wires: the circles with a dimension row per wire
/// beside them and the bundle dimension under them.
fn drawing_height(wires: usize) -> f32 {
    DRAWING.max(wires.min(MAX_DIMS) as f32 * DIM_ROW) + DIM_BAND
}

/// The view toggles of a Harness pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Toggles {
    /// Light every wire on the selected wire's net or splice.
    pub(crate) net: bool,
    /// Draw unrouted wires dashed.
    pub(crate) dash: bool,
    /// Show part descriptions on plugs.
    pub(crate) parts: bool,
    /// Show designators and segment names.
    pub(crate) ids: bool,
    /// Mark items with check findings.
    pub(crate) warnings: bool,
    /// Show inline items: splices, clips and labels.
    pub(crate) inline: bool,
    /// Hatch the layout segments drawn off their length, each with a Fit button.
    pub(crate) scale: bool,
    /// Draw a cable on the wiring canvas as one jacket line, its cores fanning out at the plugs.
    pub(crate) cables: bool,
    /// Draw numbered connector faces in Capture and Layout.
    pub(crate) pictures: bool,
    /// Show attached connector photographs alongside any numbered faces.
    pub(crate) photos: bool,
}

/// The Cables toggle's action; it has no key.
pub(crate) const VIEW_CABLES: &str = "harness.view.cables";
/// The Pictures toggle's action; it has no key.
pub(crate) const VIEW_PICTURES: &str = "harness.view.pictures";

/// The connector photograph toggle.
pub(crate) const VIEW_PHOTOS: &str = "harness.view.photos";

impl Default for Toggles {
    fn default() -> Self {
        Self {
            net: false,
            dash: true,
            parts: true,
            ids: true,
            warnings: true,
            inline: true,
            scale: false,
            cables: true,
            pictures: false,
            photos: false,
        }
    }
}

impl Toggles {
    /// The toggles for `app.inspect_editor`.
    pub(crate) fn inspect(&self) -> Value {
        json!({"net":self.net,"dash":self.dash,"parts":self.parts,"ids":self.ids,"warnings":self.warnings,"inline":self.inline,"scale":self.scale,"cables":self.cables,"pictures":self.pictures,"photos":self.photos})
    }

    /// Flip the toggle of key action `action`; false for an action that is not a toggle.
    pub(crate) fn flip(&mut self, action: &str) -> bool {
        let field = match action {
            HARNESS_VIEW_NET => &mut self.net,
            HARNESS_VIEW_DASH => &mut self.dash,
            HARNESS_VIEW_PARTS => &mut self.parts,
            HARNESS_VIEW_IDS => &mut self.ids,
            HARNESS_VIEW_WARNINGS => &mut self.warnings,
            HARNESS_VIEW_INLINE => &mut self.inline,
            HARNESS_VIEW_SCALE => &mut self.scale,
            VIEW_CABLES => &mut self.cables,
            VIEW_PICTURES => &mut self.pictures,
            VIEW_PHOTOS => &mut self.photos,
            _ => return false,
        };
        *field = !*field;
        true
    }
}

/// What the canvases draw over the harness: the toggles, the items with check findings, the
/// net-lit wires and the traced designators.
#[derive(Clone, Debug, Default)]
pub(crate) struct Overlay {
    pub(crate) view: Toggles,
    pub(crate) warned: Vec<Uuid>,
    pub(crate) lit: Vec<Uuid>,
    pub(crate) traced: Vec<String>,
    /// What each plug loads by its part configuration, with its part's drawing.
    pub(crate) loads: Vec<pcbcraft_engine::harness::config::PlugLoads>,
    /// The scope of the pane's right-click menu rows: `canvas_menu:<view>:harness`.
    pub(crate) menu: String,
    /// The Wire tool is on: a splice is a wire end to click or drag from, not an item to move.
    pub(crate) wiring: bool,
}

/// The wires that share a non-empty net, a splice or a cavity with a chosen wire, directly or
/// through other wires, the chosen ones included: wires that end on one cavity are one net.
pub(super) fn net_lit(harness: &Harness, chosen: &[Uuid]) -> Vec<Uuid> {
    let joined = |wire: &pcbcraft_engine::harness::model::Wire, other: &pcbcraft_engine::harness::model::Wire| {
        wire.net.as_ref().is_some_and(|net| !net.is_empty() && other.net.as_ref() == Some(net))
            || [&wire.from, &wire.to].into_iter().any(|end| *end != End::Open && (*end == other.from || *end == other.to))
    };
    let mut lit: Vec<Uuid> = harness.wires.iter().filter(|wire| chosen.contains(&wire.id)).map(|wire| wire.id).collect();
    loop {
        let picked: Vec<_> = harness.wires.iter().filter(|wire| lit.contains(&wire.id)).collect();
        let more: Vec<Uuid> = harness
            .wires
            .iter()
            .filter(|wire| !lit.contains(&wire.id) && picked.iter().any(|other| joined(wire, other)))
            .map(|wire| wire.id)
            .collect();
        if more.is_empty() {
            break;
        }
        lit.extend(more);
    }
    harness.wires.iter().filter(|wire| lit.contains(&wire.id)).map(|wire| wire.id).collect()
}

/// The one-line summary of the selection, `None` when nothing is selected.
pub(super) fn summary(harness: &Harness, chosen: &[Uuid]) -> Option<String> {
    let area = |milli: i64| format!("{:.2} mm²", milli as f64 / 1000.0);
    let count = |n: usize| if n == 1 { "1 wire".to_owned() } else { format!("{n} wires") };
    match chosen {
        [] => None,
        [item] => {
            if let Some(segment) = harness.segments.iter().find(|segment| segment.id == *item) {
                let wires: Vec<_> = harness.wires.iter().filter(|wire| wire.path.contains(&segment.id)).collect();
                let milli: i64 = wires.iter().map(|wire| cross_section_milli(wire.gauge)).sum();
                let length = super::layout::mm(segment.length.nominal_um);
                return Some(if wires.is_empty() {
                    format!("{} · 0 wires · {length}", harness.segment_name(segment))
                } else {
                    format!("{} · {} · {} · {length}", harness.segment_name(segment), count(wires.len()), area(milli))
                });
            }
            if let Some(wire) = harness.wires.iter().find(|wire| wire.id == *item) {
                let color = if wire.stripe.is_empty() { wire.color.clone() } else { format!("{}/{}", wire.color, wire.stripe) };
                let mut line = format!("{} · {} · {}", wire.designator, wire.gauge, area(cross_section_milli(wire.gauge)));
                for part in [color, wire.net.clone().unwrap_or_default()].into_iter().filter(|part| !part.is_empty()) {
                    line += &format!(" · {part}");
                }
                return Some(line);
            }
            let plug = harness.plugs.iter().find(|plug| plug.id == *item)?;
            let mut line = plug.designator.clone();
            if !plug.item.description.is_empty() {
                line += &format!(" · {}", plug.item.description);
            }
            Some(format!("{line} · {} cavities", plug.cavities.len()))
        }
        many => {
            let milli: i64 = harness.wires.iter().filter(|wire| many.contains(&wire.id)).map(|wire| cross_section_milli(wire.gauge)).sum();
            Some(format!("{} items · {}", many.len(), area(milli)))
        }
    }
}

/// The row of the summary line, at the bottom left of `area`.
pub(super) fn summary_row(area: Rect) -> Rect {
    Rect::from_min_max(pos2(area.left() + 8.0, area.bottom() - ROW - 6.0), pos2(area.right(), area.bottom() - 6.0))
}

/// Paint the summary line in `row`.
pub(super) fn show_summary(ui: &mut Ui, row: Rect, text: &str) {
    ui.put(row, egui::Label::new(pcbcraft_chrome::shell::dim(text)).truncate());
}

/// The height of the card for `reply`, in points.
fn card_height(reply: &Value) -> f32 {
    let count = reply["count"].as_u64().unwrap_or(0) as usize;
    let drawing = if count > 0 { drawing_height(count) + ROW } else { ROW };
    // A long verdict row wraps: count the lines it takes.
    let lines: usize = verdict_rows(reply).iter().map(|(text, _)| text.chars().count().div_ceil(ROW_CHARS).max(1)).sum();
    // Title row with the pin button, drawing and size row, dress rows, frame margins.
    28.0 + drawing + lines as f32 * ROW + 20.0
}

/// The card's rect in the corner of `area` that covers the least of `items` (the drawn nodes,
/// plugs and captions): bottom left first, above the summary line, then bottom right above the
/// toggles, then the top corners. The flag is true when that corner covers none of them.
pub(super) fn docked(area: Rect, reply: &Value, items: &[Rect]) -> (Rect, bool) {
    let size = vec2(CARD_WIDTH, card_height(reply));
    let (low, high) = (area.bottom() - ROW - 12.0 - size.y, area.top() + 8.0);
    let (left, right) = (area.left() + 8.0, area.right() - 8.0 - size.x);
    let corners = [pos2(left, low), pos2(right, low), pos2(left, high), pos2(right, high)].map(|min| Rect::from_min_size(min, size));
    let covered = |card: &Rect| items.iter().map(|item| card.intersect(*item)).filter(|cut| cut.is_positive()).map(|cut| cut.area()).sum::<f32>();
    // The first corner with the least cover wins, so an empty drawing keeps the bottom left.
    let (rect, cover) =
        corners.into_iter().fold((corners[0], f32::INFINITY), |best, card| if covered(&card) < best.1 { (card, covered(&card)) } else { best });
    (rect, cover <= 0.0)
}

/// The width the layout gives up on its left for a docked card no corner can hold clear.
pub(super) const DOCK_STRIP: f32 = CARD_WIDTH + 16.0;

/// The card's rect beside the bundle at `at`, `across` pointing away from it, kept inside `area`.
pub(super) fn beside(area: Rect, reply: &Value, at: Pos2, across: Vec2) -> Rect {
    let size = vec2(CARD_WIDTH, card_height(reply));
    let center = at + across * (size.length() / 2.0 + 16.0);
    let rect = Rect::from_center_size(center, size);
    rect.translate(vec2(
        (area.left() - rect.left()).max(0.0) + (area.right() - rect.right()).min(0.0),
        (area.top() - rect.top()).max(0.0) + (area.bottom() - rect.bottom()).min(0.0),
    ))
}

/// Resolve a dragged card in the coordinates of its layer. A floating card stores its place
/// relative to the pane; a pinned one stores its offset from the bundle. Recompute the default
/// until the first drag and keep the title reachable when the pane shrinks.
pub(super) fn placement(ctx: &egui::Context, drag: egui::Id, natural: Rect, origin: Pos2, bounds: Rect) -> Rect {
    let key = drag.with("placement");
    let saved = ctx.data(|data| data.get_temp::<Vec2>(key));
    let delta = ctx.read_response(drag).map_or(Vec2::ZERO, |title| title.drag_delta());
    let last = saved.map_or(natural.min, |offset| origin + offset);
    let limit = (bounds.max - natural.size()).max(bounds.min);
    let min = last.clamp(bounds.min, limit);
    let min = (min + delta).clamp(bounds.min, limit);
    if delta != Vec2::ZERO {
        ctx.data_mut(|data| data.insert_temp(key, min - origin));
    }
    Rect::from_min_size(min, natural.size())
}

/// Paint the cross-section card of `reply` in `rect`: the packed wire circles (insulation,
/// stripe ring, copper core) inside the dashed outer circle, the bundle diameter as a dimension
/// with arrows under it (`harness.section.dim.bundle`) and each wire's outer diameter as a
/// dimension with a leader beside it (`harness.section.dim.<wire>`), the wire count, then one
/// row per covering and clip ([`verdict_rows`]) green inside the check limits and amber outside. `pinned`
/// gives the pinned card its handles and an Unpin button. The title owns the drag; the active
/// pinned card shows a focus border. Returns the clicked wire, pin or unpin.
pub(super) fn show_card(ui: &mut Ui, rect: Rect, reply: &Value, pinned: bool, drag: egui::Id, focused: bool) -> Option<Action> {
    let name = reply["segment"].as_str().unwrap_or_default().to_owned();
    let segment = reply["id"].as_str().and_then(|id| Uuid::parse_str(id).ok())?;
    let tokens = pcbcraft_chrome::Tokens::get();
    // The card takes the clicks that miss its widgets, so they do not reach the canvas under it.
    let card = ui.interact(rect, ui.scope_id().with(("harness_section_card", segment, pinned)), Sense::click());
    let prefix = if pinned { format!("harness.section.pinned.{name}") } else { "harness.section".to_owned() };
    pcbcraft_chrome::automation::publish(ui, &card, format!("{prefix}.card"));
    let border = if focused { Stroke::new(2.0, tokens.accent) } else { Stroke::new(1.0, tokens.border) };
    ui.painter().rect(rect, 6.0, tokens.panel, border, egui::StrokeKind::Inside);
    let mut action = None;
    ui.scope_builder(egui::UiBuilder::new().id_salt(("harness_section", segment, pinned)).max_rect(rect.shrink(8.0)), |ui| {
        ui.horizontal(|ui| {
            let title = ui.label(egui::RichText::new(format!("Cross section {name}")).strong());
            let grip = ui.interact(title.rect, drag, Sense::drag()).on_hover_cursor(egui::CursorIcon::Grab);
            pcbcraft_chrome::automation::publish(ui, &grip, format!("{prefix}.drag"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (text, handle) =
                    if pinned { ("Unpin", format!("harness.section.unpin.{name}")) } else { ("Pin", "harness.section.pin".to_owned()) };
                let button = pcbcraft_chrome::controls::small_button(ui, text).on_hover_text(if pinned {
                    "Remove this card"
                } else {
                    "Keep this card beside the bundle"
                });
                pcbcraft_chrome::automation::publish(ui, &button, handle);
                if button.clicked() {
                    action = Some(if pinned { Action::Unpin(segment) } else { Action::Pin(segment) });
                }
            });
        });
        let wires = reply["wires"].as_array().cloned().unwrap_or_default();
        if wires.is_empty() {
            ui.label("No wires pass through this segment.");
        } else {
            let (drawing, _) = ui.allocate_exact_size(vec2(ui.available_width(), drawing_height(wires.len())), Sense::hover());
            let diameter = reply["diameter_um"].as_f64().unwrap_or(1.0).max(1.0) as f32;
            let scale = (DRAWING - 12.0) / diameter;
            // The circles keep the left of the drawing; the wire dimensions take the column beside them.
            let center = pos2(drawing.left() + DRAWING / 2.0, drawing.top() + (drawing.height() - DIM_BAND) / 2.0);
            let radius = diameter * scale / 2.0 + 3.0;
            let painter = ui.painter().with_clip_rect(drawing);
            let outline: Vec<Pos2> = (0..=64).map(|step| center + Vec2::angled(step as f32 / 64.0 * std::f32::consts::TAU) * radius).collect();
            painter.extend(Shape::dashed_line(&outline, Stroke::new(1.0, tokens.text), 4.0, 3.0));
            let small = super::style::small();
            // A dimension text: painted, named for the accessibility tree and published.
            let dimension = |ui: &mut Ui, at: Pos2, anchor: egui::Align2, text: String, handle: String| {
                let rect = ui.painter().text(at, anchor, &text, small.clone(), tokens.text);
                let response = ui.interact(rect, ui.scope_id().with(("harness_section_dim", &handle)), Sense::hover());
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &text));
                pcbcraft_chrome::automation::publish(ui, &response, handle);
            };
            // The bundle diameter: extension lines down from the dashed circle, arrows between them.
            let line = Stroke::new(1.0, tokens.text_dim);
            let (left, right, low) = (center.x - radius, center.x + radius, center.y + radius + 9.0);
            for x in [left, right] {
                painter.line_segment([pos2(x, center.y), pos2(x, low + 3.0)], line);
            }
            painter.line_segment([pos2(left, low), pos2(right, low)], line);
            for (tip, back) in [(left, 5.0), (right, -5.0)] {
                painter.add(Shape::convex_polygon(
                    vec![pos2(tip, low), pos2(tip + back, low - 2.5), pos2(tip + back, low + 2.5)],
                    tokens.text_dim,
                    Stroke::NONE,
                ));
            }
            dimension(
                ui,
                pos2(center.x, low + 3.0),
                egui::Align2::CENTER_TOP,
                format!("Ø {:.1}", reply["bundle_um"].as_f64().unwrap_or(f64::from(diameter)) / 1000.0),
                format!("{prefix}.dim.bundle"),
            );
            // One dimension per wire, in the order the circles stand from the top, each with a leader.
            let spot_of = |wire: &Value| {
                let at = |index: usize| wire["at_um"][index].as_f64().unwrap_or(0.0) as f32 * scale;
                center + vec2(at(0), -at(1))
            };
            let mut ordered: Vec<&Value> = wires.iter().collect();
            ordered.sort_by(|a, b| spot_of(a).y.total_cmp(&spot_of(b).y).then(spot_of(a).x.total_cmp(&spot_of(b).x)));
            let shown = ordered.len().min(MAX_DIMS);
            let pitch = ((drawing.height() - DIM_BAND) / shown.max(1) as f32).min(2.0 * DIM_ROW);
            let first = center.y - pitch * (shown as f32 - 1.0) / 2.0;
            let column = drawing.left() + DRAWING + 10.0;
            for (index, wire) in ordered.into_iter().take(MAX_DIMS).enumerate() {
                let (spot, y) = (spot_of(wire), first + index as f32 * pitch);
                let designator = wire["designator"].as_str().unwrap_or_default();
                painter.line_segment([spot, pos2(column - 3.0, y)], line);
                dimension(
                    ui,
                    pos2(column, y),
                    egui::Align2::LEFT_CENTER,
                    format!("{designator} Ø {:.1}", wire["od_um"].as_f64().unwrap_or(0.0) / 1000.0),
                    format!("{prefix}.dim.{designator}"),
                );
            }
            for wire in &wires {
                let spot = spot_of(wire);
                let radius = wire["od_um"].as_f64().unwrap_or(0.0) as f32 * scale / 2.0;
                let core = wire["conductor_um"].as_f64().unwrap_or(0.0) as f32 * scale / 2.0;
                let color = wire_color(wire["color"].as_str().unwrap_or_default());
                painter.circle(spot, radius, color, Stroke::new(1.0, tokens.border));
                if let Some(stripe) = wire["stripe"].as_str().filter(|stripe| !stripe.is_empty()) {
                    // The stripe shows as a ring between the core and the insulation edge.
                    let band = (radius - core) * 0.4;
                    painter.circle_stroke(spot, core + (radius - core) * 0.5, Stroke::new(band, wire_color(stripe)));
                }
                painter.circle_filled(spot, core, COPPER);
                let designator = wire["designator"].as_str().unwrap_or_default();
                let hit = Rect::from_center_size(spot, Vec2::splat(2.0 * radius.max(4.0)));
                let response =
                    ui.interact(hit, ui.scope_id().with(("harness_section_wire", designator)), Sense::click()).on_hover_text(designator.to_owned());
                let handle = format!("{prefix}.wire.{designator}");
                pcbcraft_chrome::automation::publish(ui, &response, handle);
                if response.clicked() {
                    action = wire["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()).map(|id| Action::Select(Some(id)));
                }
            }
            // The bundle diameter the checks use, as on the dimension and in the rows.
            ui.label(format!(
                "Ø {:.1} mm · {}",
                reply["bundle_um"].as_f64().unwrap_or(f64::from(diameter)) / 1000.0,
                if wires.len() == 1 { "1 wire".to_owned() } else { format!("{} wires", wires.len()) }
            ));
        }
        // Green passes, amber fails and says why; a part with no limit keeps the text colour.
        for (number, (text, ok)) in verdict_rows(reply).into_iter().enumerate() {
            let color = match ok {
                Some(true) => GOOD,
                Some(false) => AMBER,
                None => tokens.text,
            };
            let row = ui.add(egui::Label::new(egui::RichText::new(text).font(super::style::small()).color(color)).wrap());
            pcbcraft_chrome::automation::publish(ui, &row, format!("{prefix}.row.{number}"));
        }
    });
    action
}

/// The view toggles, in order: the key action, the name, what it does and the ribbon icon.
const TOGGLES: [(&str, &str, &str, &str); 11] = [
    (HARNESS_VIEW_FIT, "Fit", "Fit the whole harness in view", "fit"),
    (HARNESS_VIEW_NET, "Net", "Light every wire on the selected wire's net", "view-net"),
    (HARNESS_VIEW_DASH, "Unrouted", "Mark the wires not yet routed on the layout", "view-unrouted"),
    (HARNESS_VIEW_PARTS, "Parts", "Show part descriptions", "view-parts"),
    (HARNESS_VIEW_IDS, "IDs", "Show designators and segment names", "view-ids"),
    (HARNESS_VIEW_WARNINGS, "Warnings", "Mark items with check findings", "view-warnings"),
    (HARNESS_VIEW_INLINE, "Inline", "Show splices, clips and labels", "view-inline"),
    (HARNESS_VIEW_SCALE, "Scale", "Hatch segments drawn off their length, with a Fit button on each", "view-scale"),
    (VIEW_CABLES, "Cables", "Draw a cable as one jacket line, its cores fanning out at the plugs", "view-cables"),
    (VIEW_PICTURES, "Pin faces", "Show numbered connector pins in Capture and Layout", "view-pictures"),
    (VIEW_PHOTOS, "Photos", "Show connector photographs attached in Properties", "view-photos"),
];

/// The room the toggle bar takes before its first paint, for [`show_toggles`]: one icon button
/// per toggle but Fit.
pub(super) fn toggles_size() -> egui::Vec2 {
    let t = pcbcraft_chrome::Tokens::get();
    let count = (TOGGLES.len() - 1) as f32;
    vec2(count * t.control_height + (count - 1.0) * t.space_2 + 2.0 * t.space_4, t.control_height + 2.0 * t.space_4)
}

/// Paint the view toggles as a bar of icon buttons in `ui` (beside the zoom buttons at the bottom
/// of the canvas); returns the key action clicked and the width the bar took. A button is lit
/// while its view is on, and its tooltip names the view, what it does and its key. Fit is on the
/// canvas navigation bar.
pub(super) fn show_toggles(ui: &mut Ui, view: &Toggles, keys: &crate::keymap::Keymap) -> (Option<&'static str>, f32) {
    let on = |action: &str| match action {
        HARNESS_VIEW_NET => view.net,
        HARNESS_VIEW_DASH => view.dash,
        HARNESS_VIEW_PARTS => view.parts,
        HARNESS_VIEW_IDS => view.ids,
        HARNESS_VIEW_WARNINGS => view.warnings,
        HARNESS_VIEW_INLINE => view.inline,
        HARNESS_VIEW_SCALE => view.scale,
        VIEW_CABLES => view.cables,
        VIEW_PICTURES => view.pictures,
        VIEW_PHOTOS => view.photos,
        _ => false,
    };
    let t = pcbcraft_chrome::Tokens::get();
    let mut clicked = None;
    let bar = egui::Frame::new().fill(t.panel).stroke(egui::Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(t.space_4).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = t.space_2;
            for &(action, label, what, icon) in TOGGLES.iter().filter(|(action, ..)| *action != HARNESS_VIEW_FIT) {
                let state = if on(action) { "on" } else { "off" };
                let hint = keys.display_for(action).map_or(format!("{label} ({state}): {what}"), |key| format!("{label} ({state}): {what} ({key})"));
                let icon = pcbcraft_chrome::workspace::ToolIcon::Harness(icon);
                if pcbcraft_chrome::workspace::icon_toggle(ui, icon, label, &hint, on(action), action).clicked() {
                    clicked = Some(action);
                }
            }
        });
    });
    (clicked, bar.response.rect.width())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_toggle_but_fit_flips() {
        let mut view = Toggles::default();
        for (action, ..) in TOGGLES {
            assert_eq!(view.flip(action), action != HARNESS_VIEW_FIT, "{action}");
        }
        assert_eq!(
            view.inspect(),
            json!({"net":true,"dash":false,"parts":false,"ids":false,"warnings":false,"inline":false,"scale":true,"cables":false,"pictures":true,"photos":true})
        );
    }
}
