//! Part configurations and connector drawings. A housing part's harness sidecar
//! (`libraries/<library>/configurations/<part>.json`, format `pcbcraft-harness-part/1`) sits next
//! to the part in its library and gives it named configurations, each a list of typed accessories
//! (lock, dust cover, boot, backshell, mount, heat shrink, contact, plug, seal), plus an optional
//! to-scale outline and mating-face cavity layout drawn from our own geometry.
//!
//! A plug whose part names a configuration (`item.config`) loads per cavity, in list order, the
//! first contact, the first seal and the first cavity plug whose rule matches: connected or not,
//! the cavity size from the drawing, the wire's cross-section range and its outer diameter range.
//! A contact set by hand (`harness.set_cavity contact`) or a cavity plugged by hand wins over the
//! rule; it is marked `auto: false`. The other kinds load once per plug with their count.
use super::{
    geometry::estimate_od_um,
    model::{Harness, ItemPart, Plug, Um},
};
use crate::{library::sources::Catalog, netlist::DefinitionRef};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
use uuid::Uuid;

/// The format id of a harness part sidecar.
pub const FORMAT: &str = "pcbcraft-harness-part/1";

/// The bundled sidecars: every `configurations/*.json` of the bundled libraries, embedded by the
/// build script.
// shortcut: only bundled libraries carry sidecars; read them from user libraries when the part format gains a configurations block.
mod bundled_sidecars {
    include!(concat!(env!("OUT_DIR"), "/bundled_sidecars.rs"));
}
use bundled_sidecars::SIDECARS as BUNDLED;

/// What an accessory of a configuration is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessoryKind {
    Lock,
    DustCover,
    Boot,
    Backshell,
    Mount,
    HeatShrink,
    Contact,
    Plug,
    Seal,
}

impl AccessoryKind {
    /// Whether the kind loads per cavity by rule (contact, plug, seal) instead of once per plug.
    pub fn per_cavity(self) -> bool {
        matches!(self, Self::Contact | Self::Plug | Self::Seal)
    }
}

/// When a per-cavity accessory loads; every given condition must hold.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    /// A wire ends in the cavity (true) or none does (false).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connected: Option<bool>,
    /// The cavity size the drawing gives the cavity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// The wire's conductor cross-section range in 0.001 mm², inclusive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_section: Option<[i64; 2]>,
    /// The wire's outer diameter range in micrometres, inclusive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub od_um: Option<[Um; 2]>,
}

/// One typed accessory of a configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigItem {
    pub kind: AccessoryKind,
    pub item: ItemPart,
    /// How many a plug takes; per-cavity kinds load one per matching cavity.
    #[serde(default = "one")]
    pub qty: u32,
    #[serde(default)]
    pub when: When,
}

/// The default count of an accessory.
fn one() -> u32 {
    1
}

/// A named list of typed accessories.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub name: String,
    pub items: Vec<ConfigItem>,
}

/// One cavity of the mating face: its centre and diameter in micrometres from the outline's
/// top-left corner, and its size class.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FaceCavity {
    pub name: String,
    pub at_um: [Um; 2],
    pub d_um: Um,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub size: String,
}

/// A to-scale housing outline (a closed polygon in micrometres, y down) and its mating face.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Drawing {
    pub outline_um: Vec<[Um; 2]>,
    pub cavities: Vec<FaceCavity>,
}

/// A harness part sidecar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessPart {
    pub format: String,
    pub part: DefinitionRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing: Option<Drawing>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub configurations: Vec<Configuration>,
}

/// One loaded accessory: what it is, its item, how many, and whether a rule picked it (`auto`)
/// or a person set it by hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Load {
    pub kind: AccessoryKind,
    pub item: ItemPart,
    pub qty: u32,
    pub auto: bool,
}

/// What one cavity holds: its wire (designator and colour) and its loads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CavityLoad {
    pub cavity: String,
    #[serde(default)]
    pub wire: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    pub loads: Vec<Load>,
}

/// What one plug loads: its configuration (empty for none), the names it could take, its
/// once-per-plug accessories, each cavity's loads and its part's drawing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlugLoads {
    pub plug: Uuid,
    pub designator: String,
    pub config: String,
    pub configurations: Vec<String>,
    pub accessories: Vec<Load>,
    pub cavities: Vec<CavityLoad>,
    #[serde(default)]
    pub drawing: Option<Drawing>,
    /// Where the drawing comes from: `part`, `footprint` or `grid`; empty with no drawing.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

/// Every bundled sidecar that reads; one that does not is skipped (a test reads them all).
pub fn bundled() -> &'static [HarnessPart] {
    static PARTS: OnceLock<Vec<HarnessPart>> = OnceLock::new();
    PARTS.get_or_init(|| {
        BUNDLED.iter().filter_map(|text| serde_json::from_str::<HarnessPart>(text).ok()).filter(|part| part.format == FORMAT).collect()
    })
}

/// The sidecar of native part `part`, if it has one.
pub fn harness_part(part: &DefinitionRef) -> Option<&'static HarnessPart> {
    bundled().iter().find(|sidecar| sidecar.part == *part)
}

/// The configuration names the part of `plug` offers.
pub fn configurations(plug: &Plug) -> Vec<String> {
    let sidecar = plug.item.part.as_ref().and_then(harness_part);
    sidecar.map(|sidecar| sidecar.configurations.iter().map(|config| config.name.clone()).collect()).unwrap_or_default()
}

/// `item` with its description filled from its native part when it has none.
fn described(libraries: &Catalog, item: &ItemPart) -> ItemPart {
    let mut item = item.clone();
    if item.description.is_empty()
        && let Some(part) = &item.part
    {
        let key = crate::library::parts::Reference { library: part.library.clone(), id: part.id.clone(), revision: part.revision };
        if let Ok(resolved) = libraries.resolve_part(&key) {
            item.description = resolved.definition.description.clone().unwrap_or_else(|| resolved.definition.name.clone());
        }
    }
    // A part with one orderable option is ordered by it, so the row carries its MPN and PPN.
    if item.mpn.is_empty()
        && let Some(part) = &item.part
        && let Ok(resolved) = libraries.resolve_part(&super::edit::part_key(part))
        && let [option] = super::catalog::options(libraries, resolved).as_slice()
    {
        item.manufacturer = option.manufacturer.clone();
        item.mpn = option.mpn.clone();
        item.ppn = super::catalog::ppn(option);
    }
    item
}

/// What `plug` in `harness` loads, reading part descriptions and the housing's cavity plug from
/// `libraries`.
pub fn plug_loads(harness: &Harness, libraries: &Catalog, plug: &Plug) -> PlugLoads {
    let sidecar = plug.item.part.as_ref().and_then(harness_part);
    let config = sidecar.and_then(|sidecar| sidecar.configurations.iter().find(|config| config.name == plug.item.config));
    let items: &[ConfigItem] = config.map_or(&[], |config| config.items.as_slice());
    let accessories = items
        .iter()
        .filter(|entry| !entry.kind.per_cavity())
        .map(|entry| Load { kind: entry.kind, item: described(libraries, &entry.item), qty: entry.qty, auto: true })
        .collect();
    let cavities = plug
        .cavities
        .iter()
        .map(|cavity| {
            let wire = harness.wire_on(plug.id, &cavity.name, None);
            let size = sidecar
                .and_then(|sidecar| sidecar.drawing.as_ref())
                .and_then(|drawing| drawing.cavities.iter().find(|face| face.name == cavity.name))
                .map(|face| face.size.as_str());
            let fits = |when: &When| {
                // The wires of one cavity share its contact: their cross-sections add up.
                let area =
                    wire.map(|_| harness.wires_on(plug.id, &cavity.name).map(|wire| super::check::cross_section_milli(wire.gauge)).sum::<i64>());
                let od = wire.map(|wire| wire.od_um.unwrap_or_else(|| estimate_od_um(wire.gauge)));
                when.connected.is_none_or(|connected| connected == wire.is_some())
                    && when.size.as_deref().is_none_or(|wanted| Some(wanted) == size)
                    && when.cross_section.is_none_or(|[low, high]| area.is_some_and(|area| (low..=high).contains(&area)))
                    && when.od_um.is_none_or(|[low, high]| od.is_some_and(|od| (low..=high).contains(&od)))
            };
            let rule = |kind: AccessoryKind| items.iter().find(|entry| entry.kind == kind && fits(&entry.when));
            let auto = |kind: AccessoryKind| rule(kind).map(|entry| Load { kind, item: described(libraries, &entry.item), qty: 1, auto: true });
            let mut loads = Vec::new();
            match &cavity.contact {
                Some(item) => loads.push(Load { kind: AccessoryKind::Contact, item: described(libraries, item), qty: 1, auto: false }),
                None => loads.extend(auto(AccessoryKind::Contact)),
            }
            loads.extend(auto(AccessoryKind::Seal));
            let plugged = auto(AccessoryKind::Plug)
                .or_else(|| {
                    super::bom::cavity_plug(libraries, plug).filter(|_| cavity.plugged).map(|description| Load {
                        kind: AccessoryKind::Plug,
                        item: ItemPart { description, ..ItemPart::default() },
                        qty: 1,
                        auto: false,
                    })
                })
                .map(|load| if cavity.plugged { Load { auto: false, ..load } } else { load });
            loads.extend(plugged);
            CavityLoad {
                cavity: cavity.name.clone(),
                wire: wire.map(|wire| wire.designator.clone()),
                color: wire.map(|wire| wire.color.clone()),
                loads,
            }
        })
        .collect();
    PlugLoads {
        plug: plug.id,
        designator: plug.designator.clone(),
        config: plug.item.config.clone(),
        configurations: configurations(plug),
        accessories,
        cavities,
        drawing: sidecar.and_then(|sidecar| sidecar.drawing.clone()),
        source: String::new(),
    }
}
