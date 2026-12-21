//! The Harness Browser: the Schematic Browser's card and rows, listing the project's harnesses
//! and, under the shown one, its variants (while it has one), plugs and terminals, wires, inline
//! parts (the diodes and resistors on its wires, with their value), cables, splices and nets. A
//! row click selects the item; the selected item's row is lit. A variant's row shows that build,
//! as the ribbon's variant list does, and the row of the build shown is lit. A right click on an inline part opens its canvas menu. The search field keeps the rows that
//! match. Rows publish `browser:<view>:<kind>:<name>`, as the project Browser's rows do.
use egui::{Rect, Ui};
use pcbcraft_chrome::workspace::{self, ToolIcon, TreeIcon, TreeRow};
use pcbcraft_engine::harness::{
    Harness,
    model::{GroupKind, PlugKind},
};
use std::collections::BTreeSet;
use uuid::Uuid;

/// The Browser's own state in one pane: the folded card, the folded branches and the search text.
#[derive(Clone, Debug, Default)]
pub(super) struct State {
    pub(super) collapsed: bool,
    folded: BTreeSet<&'static str>,
    search: String,
}

/// What a row click asks for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Pick {
    /// Show this harness.
    Harness(Uuid),
    /// Show this variant of the shown harness, `None` for the full harness.
    Variant(Option<String>),
    /// Select these items, the first as the selection; `true` for a double click, which frames it.
    Items(Vec<Uuid>, bool),
    /// A row of a harness's right-click menu: rename it or show its Properties (true puts the
    /// keyboard in the name field), by its UUID.
    Edit(Uuid, bool),
    /// The Delete row of a harness's right-click menu, by its UUID.
    Delete(Uuid),
    /// A row of an item's right-click menu, which is the item's canvas menu.
    Menu(super::Action),
}

/// One branch of the shown harness: its key, title, icon and rows (handle key, label, accessible
/// name, hover text, the items a click selects).
struct Branch {
    key: &'static str,
    title: &'static str,
    icon: ToolIcon,
    rows: Vec<(String, String, String, String, Vec<Uuid>)>,
}

/// The word for a wire group's kind.
pub(super) fn kind_name(kind: &GroupKind) -> &'static str {
    match kind {
        GroupKind::Cable { .. } => "cable",
        GroupKind::Pair { .. } => "twisted pair",
        GroupKind::Shield { .. } => "shield",
    }
}

/// The branches of `harness`, each with the rows that contain `search` (any case).
fn branches(harness: &Harness, search: &str) -> Vec<Branch> {
    let search = search.trim().to_lowercase();
    let keep = |label: &str| search.is_empty() || label.to_lowercase().contains(&search);
    let named = |designator: &str, text: &str| if text.is_empty() { designator.to_owned() } else { format!("{designator}  {text}") };
    let wire_count = |count: usize| if count == 1 { "1 wire".to_owned() } else { format!("{count} wires") };
    let plugs = harness
        .plugs
        .iter()
        .map(|plug| {
            let kind = if plug.kind == PlugKind::Terminal { "Terminal" } else { "Plug" };
            (
                format!("plug:{}", plug.designator),
                named(&plug.designator, &plug.item.description),
                format!("{kind} {}", plug.designator),
                format!("{kind}, {} cavities", plug.cavities.len()),
                vec![plug.id],
            )
        })
        .collect();
    let wires = harness
        .wires
        .iter()
        .map(|wire| {
            let ends = format!("{} - {}", harness.end_text(&wire.from), harness.end_text(&wire.to));
            (
                format!("wire:{}", wire.designator),
                named(&wire.designator, &ends),
                format!("Wire {}", wire.designator),
                format!("{} {}", wire.gauge, wire.color),
                vec![wire.id],
            )
        })
        .collect();
    let inlines = harness
        .inlines
        .iter()
        .map(|inline| {
            let wire = harness.wires.iter().find(|wire| wire.id == inline.wire).map_or("", |wire| wire.designator.as_str());
            let value = if inline.value.is_empty() { String::new() } else { format!("{}, ", inline.value) };
            (
                format!("inline:{}", inline.designator),
                named(&inline.designator, format!("{}  on {wire}", inline.value).trim()),
                format!("{} {}, {value}on {wire}", super::menus::inline_kind(inline.kind), inline.designator),
                String::new(),
                vec![inline.id],
            )
        })
        .collect();
    let cables = harness
        .groups
        .iter()
        .map(|group| {
            let kind = kind_name(&group.kind);
            (
                format!("cable:{}", group.designator),
                named(&group.designator, &format!("{kind}, {}", wire_count(group.members.len()))),
                format!("Cable {}", group.designator),
                group.item.description.clone(),
                vec![group.id],
            )
        })
        .collect();
    let coverings = harness
        .segments
        .iter()
        .flat_map(|segment| {
            let name = harness.segment_name(segment);
            segment.coverings.iter().map(move |covering| {
                let description = if covering.item.description.is_empty() { "Covering" } else { covering.item.description.as_str() };
                let label = format!("{name}  {description}  {}–{} mm", covering.start_um as f64 / 1000.0, covering.end_um as f64 / 1000.0);
                (format!("covering:{}", covering.id), label.clone(), label, covering.item.mpn.clone(), vec![covering.id])
            })
        })
        .collect();
    let splices = harness
        .splices
        .iter()
        .map(|splice| {
            (
                format!("splice:{}", splice.designator),
                named(&splice.designator, &splice.item.description),
                format!("Splice {}", splice.designator),
                String::new(),
                vec![splice.id],
            )
        })
        .collect();
    let names: BTreeSet<&str> = harness.wires.iter().filter_map(|wire| wire.net.as_deref()).collect();
    let nets = names
        .into_iter()
        .map(|net| {
            // With the wires joined to them at a splice or on a shared cavity: they are the same net.
            let by_name: Vec<Uuid> = harness.wires.iter().filter(|wire| wire.net.as_deref() == Some(net)).map(|wire| wire.id).collect();
            let on_net = super::section::net_lit(harness, &by_name);
            (format!("net:{net}"), named(net, &wire_count(on_net.len())), format!("Net {net}"), String::new(), on_net)
        })
        .collect();
    // The builds, while the harness has a variant: the full harness, then each variant.
    let full = ("variant-full".to_owned(), "Full harness".to_owned(), "Full harness variant".to_owned(), String::new(), Vec::new());
    let variants = harness
        .variants
        .iter()
        .map(|variant| (format!("variant:{}", variant.name), variant.name.clone(), format!("Variant {}", variant.name), String::new(), Vec::new()));
    let variants = std::iter::once(full).chain(variants).filter(|_| !harness.variants.is_empty()).collect();
    let mut found = vec![
        Branch { key: "variants", title: "Variants", icon: ToolIcon::Harness("variant"), rows: variants },
        Branch { key: "plugs", title: "Plugs and terminals", icon: ToolIcon::Harness("plug"), rows: plugs },
        Branch { key: "wires", title: "Wires", icon: ToolIcon::Harness("wire"), rows: wires },
        Branch { key: "inlines", title: "Inline parts", icon: ToolIcon::Harness("resistor"), rows: inlines },
        Branch { key: "cables", title: "Cables", icon: ToolIcon::Harness("cable"), rows: cables },
        Branch { key: "coverings", title: "Coverings", icon: ToolIcon::Harness("covering"), rows: coverings },
        Branch { key: "splices", title: "Splices", icon: ToolIcon::Harness("splice"), rows: splices },
        Branch { key: "nets", title: "Nets", icon: ToolIcon::Nets, rows: nets },
    ];
    for branch in &mut found {
        branch.rows.retain(|(_, label, ..)| keep(label));
    }
    found.retain(|branch| !branch.rows.is_empty());
    found
}

/// Float the Browser card at the top left of `area` and return its rect and the row clicked.
/// `harnesses` are the project's harnesses by name, `shown` the one the pane shows, `variant` the
/// build of it shown (`None` for the full harness), and `chosen` the selected items, whose rows
/// are lit.
#[allow(clippy::too_many_arguments)]
pub(super) fn show(
    ui: &Ui,
    view: crate::ViewId,
    area: Rect,
    state: &mut State,
    harnesses: &[(Uuid, String)],
    shown: Option<&Harness>,
    variant: Option<&str>,
    chosen: &[Uuid],
) -> (Rect, Option<Pick>) {
    let mut pick = None;
    let handle = |key: &str| format!("browser:{}:{key}", view.0);
    let (rect, toggle) =
        workspace::browser_card(ui, egui::Id::unique(("harness_browser", view.0)), area, state.collapsed, &handle("collapse"), |ui| {
            pcbcraft_chrome::controls::search(
                ui,
                ui.make_persistent_id("harness_browser_search"),
                &mut state.search,
                "Search harness",
                "Search harness",
            );
            for (id, name) in harnesses {
                let open = shown.is_some_and(|harness| harness.id == *id);
                let key = handle(&format!("harness:{name}"));
                let access = format!("Harness {name}");
                let row = TreeRow {
                    depth: 0,
                    fold: None,
                    icon: Some(TreeIcon::Tool(ToolIcon::Harness("new-harness"))),
                    label: name,
                    accessibility_label: Some(&access),
                    tip: "",
                    selected: open && chosen.is_empty(),
                };
                let shown_row = workspace::browser_row(ui, ui.make_persistent_id(&key), &row, Some(key.clone()));
                if shown_row.clicked {
                    pick = Some(if open { Pick::Items(Vec::new(), false) } else { Pick::Harness(*id) });
                }
                // A right click on a harness: rename it, open its Properties, or delete it (one undo step).
                pcbcraft_chrome::menu::named_context(&shown_row.response, format!("browser_menu:{}:harness:{name}", view.0), |ui| {
                    use pcbcraft_chrome::menu::MenuItem;
                    if MenuItem::new("Rename").tool_icon(ToolIcon::Text).show(ui) {
                        pick = Some(Pick::Edit(*id, true));
                    }
                    if MenuItem::new("Properties").tool_icon(ToolIcon::Settings).show(ui) {
                        pick = Some(Pick::Edit(*id, false));
                    }
                    pcbcraft_chrome::menu::separator(ui);
                    if MenuItem::new("Delete").tool_icon(ToolIcon::Delete).danger().show(ui) {
                        pick = Some(Pick::Delete(*id));
                    }
                });
                let Some(harness) = shown.filter(|_| open) else { continue };
                for branch in branches(harness, &state.search) {
                    let folded = state.search.trim().is_empty() && state.folded.contains(branch.key);
                    let key = handle(branch.key);
                    // The full harness is no variant: it is not in the Variants count.
                    let count = branch.rows.iter().filter(|row| row.0 != "variant-full").count();
                    let title = format!("{} ({count})", branch.title);
                    let row = TreeRow {
                        depth: 1,
                        fold: Some(!folded),
                        icon: Some(TreeIcon::Folder),
                        label: &title,
                        accessibility_label: None,
                        tip: "",
                        selected: false,
                    };
                    let response = workspace::browser_row(ui, ui.make_persistent_id(&key), &row, Some(key.clone()));
                    if (response.clicked || response.fold) && !state.folded.remove(branch.key) {
                        state.folded.insert(branch.key);
                    }
                    if folded {
                        continue;
                    }
                    for (key, label, access, tip, items) in &branch.rows {
                        if branch.key == "variants" {
                            // A build's row: lit while it is the build shown, and a click shows it.
                            let build = key.strip_prefix("variant:");
                            let key = handle(key);
                            let icon = Some(TreeIcon::Tool(branch.icon));
                            let row =
                                TreeRow { depth: 2, fold: None, icon, label, accessibility_label: Some(access), tip, selected: build == variant };
                            if workspace::browser_row(ui, ui.make_persistent_id(&key), &row, Some(key.clone())).clicked && build != variant {
                                pick = Some(Pick::Variant(build.map(str::to_owned)));
                            }
                            continue;
                        }
                        let key = handle(key);
                        let row = TreeRow {
                            depth: 2,
                            fold: None,
                            icon: Some(TreeIcon::Tool(branch.icon)),
                            label,
                            accessibility_label: Some(access),
                            tip,
                            selected: !items.is_empty()
                                && items.iter().all(|item| chosen.contains(item))
                                && (branch.key != "nets" || chosen.len() == items.len()),
                        };
                        let response = workspace::browser_row(ui, ui.make_persistent_id(&key), &row, Some(key.clone()));
                        if response.clicked {
                            pick = Some(Pick::Items(items.clone(), response.response.double_clicked()));
                        }
                        // An inline part's row opens the menu its symbol opens on the canvas.
                        if let Some(inline) = harness.inlines.iter().find(|inline| branch.key == "inlines" && items.contains(&inline.id)) {
                            let name = format!("canvas_menu:{}:harness:inline:{}", view.0, inline.designator);
                            let rows = pcbcraft_chrome::menu::named_context(&response.response, name, |ui| super::menus::inline(ui, inline));
                            if let Some(action) = rows.and_then(|shown| shown.inner) {
                                pick = Some(Pick::Menu(action));
                            }
                        }
                    }
                }
            }
        });
    if toggle {
        state.collapsed = !state.collapsed;
    }
    (rect, pick)
}
