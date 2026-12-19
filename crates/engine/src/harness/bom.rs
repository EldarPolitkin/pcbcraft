//! The harness BOM, WireViz compatible: one row per group of equal items, keyed and ordered by
//! description, unit, manufacturer and MPN, as WireViz groups and sorts its own BOM. Plugs list
//! one each; accessories list their count, a per-cavity multiplier counted on the plug; wires
//! list the sum of their lengths in metres. A multicore cable lists as one `Cable, N x gauge` row
//! of its longest member's length, and its members list no rows of their own. A shield over
//! wires or pairs lists as one `Shield, <type>` row of its longest wire's length; a shield over a
//! cable is part of the cable. A wire with no length takes the layout path between its ends. Cavity contacts,
//! seals and cavity plugs list one per cavity, as the plug's part configuration loads them (a
//! hand-set contact or plug wins), and the configuration's other accessories their count. Coverings list their length in metres under the segment's
//! name; clips and labels list one each, as do diodes, resistors and device frames with a part.
//! A shell cavity counts as no pin. Quantities print with up to three decimals and no
//! trailing zeros, and designators join in natural order.
use super::model::{FrameKind, Group, GroupKind, Harness, ItemPart, Plug, PlugKind, Qty, Wire, natural};
use crate::{
    board::assembly::Grid,
    library::{parts::Value, sources::Catalog},
};
use std::collections::{BTreeMap, BTreeSet};

/// The housing field that names the cavity plug an empty cavity takes.
pub const CAVITY_PLUG: &str = "harness-basics:cavity-plug";

/// The BOM columns, in WireViz order.
pub const COLUMNS: [&str; 7] = ["Id", "Description", "Qty", "Unit", "Designators", "Manufacturer", "MPN"];

/// A BOM row's grouping key (description, unit, manufacturer, MPN) and its total quantity in
/// thousandths with the designators that add to it.
type Groups = BTreeMap<Key, Row>;
/// A row's grouping key: description, unit, manufacturer and MPN.
type Key = (String, String, String, String);
/// A row's total quantity in thousandths and the designators that add to it.
type Row = (i64, Vec<String>);

/// The text of `parts` joined by `", "`, skipping blanks.
fn joined(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(", ")
}

/// `Connector, <type>, <n> pins`; a terminal (WireViz `style: simple`) has no pin count.
fn plug_description(plug: &Plug) -> String {
    let pins = format!("{} pins", plug.pins().count());
    let pins = if plug.kind == PlugKind::Terminal { "" } else { pins.as_str() };
    joined(&["Connector", &plug.item.description, pins])
}

/// `Wire, <type>, <gauge>, <color>`, as WireViz lists one conductor of a bundle.
fn wire_description(wire: &Wire) -> String {
    joined(&["Wire", &wire.spec.description, &wire.gauge.to_string(), &wire.color])
}

/// `Cable, <type>, <n> x <gauge>` (or `<n> wires` for mixed gauges), with ` shielded` when a
/// shield covers it, as WireViz lists a cable that is not a bundle.
fn cable_description(harness: &Harness, cable: &Group) -> String {
    let members: Vec<&Wire> = harness.wires.iter().filter(|wire| cable.members.contains(&wire.id)).collect();
    let mut size = match members.first() {
        Some(first) if members.iter().all(|wire| wire.gauge == first.gauge) => format!("{} x {}", members.len(), first.gauge),
        _ => format!("{} wires", members.len()),
    };
    if harness.groups.iter().any(|group| matches!(group.kind, GroupKind::Shield { .. }) && group.members.contains(&cable.id)) {
        size.push_str(" shielded");
    }
    joined(&["Cable", &cable.item.description, &size])
}

/// A covering, clip or label row's description: its part's or its own, else `fallback`.
fn dress_description(item: &ItemPart, fallback: &str) -> String {
    if item.description.is_empty() { fallback.to_owned() } else { item.description.clone() }
}

/// A wire's nominal length in whole millimetres, which are thousandths of the metre a row counts:
/// its set or routed length, else the length of the layout path between its ends (a wire drawn
/// after the layout, not routed yet), else zero.
fn millimetres(harness: &Harness, wire: &Wire) -> i64 {
    let um = wire.length.map(|length| length.nominal_um).or_else(|| {
        let path = super::geometry::auto_route(harness, wire).ok()?;
        Some(harness.segments.iter().filter(|segment| path.contains(&segment.id)).map(|segment| segment.length.nominal_um).sum())
    });
    um.map_or(0, |um| (um + 500).div_euclid(1000))
}

/// `Shield, <type>`: a shield over wires or pairs, bought by the metre.
fn shield_description(shield: &Group) -> String {
    joined(&["Shield", &shield.item.description])
}

/// The cavity plug the housing part of `plug` names, if it resolves and names one.
pub(crate) fn cavity_plug(libraries: &Catalog, plug: &Plug) -> Option<String> {
    let part = plug.item.part.as_ref()?;
    let key = crate::library::parts::Reference { library: part.library.clone(), id: part.id.clone(), revision: part.revision };
    match libraries.resolve_part(&key).ok()?.definition.fixed_parameters.get(CAVITY_PLUG)? {
        Value::Text { value } if !value.is_empty() => Some(value.clone()),
        _ => None,
    }
}

/// How many of `qty` the plug needs: the count, or one per populated, any or empty cavity.
fn accessory_count(harness: &Harness, plug: &Plug, qty: Qty) -> i64 {
    let populated = plug.cavities.iter().filter(|cavity| harness.wire_on(plug.id, &cavity.name, None).is_some()).count();
    let count = match qty {
        Qty::Fixed(count) => count as usize,
        Qty::PerPopulated => populated,
        Qty::PerCavity => plug.cavities.len(),
        Qty::PerEmpty => plug.cavities.len() - populated,
    };
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// A quantity in thousandths as text: `1.2`, `6`, `0.005`.
fn quantity(milli: i64) -> String {
    let (whole, fraction) = (milli / 1000, milli % 1000);
    if fraction == 0 { whole.to_string() } else { format!("{whole}.{fraction:03}").trim_end_matches('0').to_owned() }
}

/// The BOM table of `harness`, reading housing parts from `libraries`: one row per group of equal
/// items when `grouped`, else one row per designator.
/// With `ppn`, one more column after MPN holds each row's internal part number.
pub(crate) fn grid(harness: &Harness, libraries: &Catalog, grouped: bool, ppn: bool) -> Grid {
    let mut groups = Groups::new();
    // Per part: one entry per group key and designator, in first-seen order until sorted.
    let mut parts: Vec<(Key, Row)> = Vec::new();
    // The internal part number of each row key: the first one an item of the row states.
    let mut numbers: BTreeMap<Key, String> = BTreeMap::new();
    let mut add = |description: String, unit: &str, item: &ItemPart, milli: i64, designator: &str| {
        let key = (description, unit.to_owned(), item.manufacturer.clone(), item.mpn.clone());
        if !item.ppn.is_empty() {
            numbers.entry(key.clone()).or_insert_with(|| item.ppn.clone());
        }
        let (total, designators) = if grouped {
            groups.entry(key).or_default()
        } else {
            let found = parts.iter().position(|(known, (_, of))| *known == key && of[0] == designator);
            let index = found.unwrap_or_else(|| {
                parts.push((key, (0, vec![designator.to_owned()])));
                parts.len() - 1
            });
            &mut parts[index].1
        };
        *total = total.saturating_add(milli);
        if !designators.iter().any(|known| known == designator) {
            designators.push(designator.to_owned());
        }
    };
    for plug in &harness.plugs {
        add(plug_description(plug), "", &plug.item, 1000, &plug.designator);
        for accessory in &plug.accessories {
            let count = accessory_count(harness, plug, accessory.qty);
            add(accessory.item.description.clone(), &accessory.unit, &accessory.item, count.saturating_mul(1000), &plug.designator);
        }
        // The configuration's accessories, then each cavity's contact, seal and cavity plug.
        let loads = super::config::plug_loads(harness, libraries, plug);
        for load in loads.accessories.iter().chain(loads.cavities.iter().flat_map(|cavity| cavity.loads.iter())) {
            add(load.item.description.clone(), "pcs", &load.item, i64::from(load.qty).saturating_mul(1000), &plug.designator);
        }
    }
    let mut in_cable = BTreeSet::new();
    for cable in harness.groups.iter().filter(|group| matches!(group.kind, GroupKind::Cable { .. })) {
        let longest = harness.wires.iter().filter(|wire| cable.members.contains(&wire.id)).map(|wire| millimetres(harness, wire)).max().unwrap_or(0);
        add(cable_description(harness, cable), "m", &cable.item, longest, &cable.designator);
        in_cable.extend(cable.members.iter().copied());
    }
    for wire in harness.wires.iter().filter(|wire| !in_cable.contains(&wire.id)) {
        add(wire_description(wire), "m", &wire.spec, millimetres(harness, wire), &wire.designator);
    }
    // A shield over wires or pairs is as long as the longest wire under it. One over a cable is
    // part of that cable, whose row says shielded.
    let cables: BTreeSet<_> = harness.groups.iter().filter(|group| matches!(group.kind, GroupKind::Cable { .. })).map(|group| group.id).collect();
    for shield in harness.groups.iter().filter(|group| matches!(group.kind, GroupKind::Shield { .. })) {
        if shield.members.iter().any(|member| cables.contains(member)) {
            continue;
        }
        let under = |wire: &&Wire| {
            shield.members.contains(&wire.id)
                || harness.groups.iter().any(|group| shield.members.contains(&group.id) && group.members.contains(&wire.id))
        };
        let longest = harness.wires.iter().filter(under).map(|wire| millimetres(harness, wire)).max().unwrap_or(0);
        add(shield_description(shield), "m", &shield.item, longest, &shield.designator);
    }
    for segment in &harness.segments {
        let name = harness.segment_name(segment);
        for covering in &segment.coverings {
            let millimetres = (covering.end_um - covering.start_um + 500).div_euclid(1000);
            add(dress_description(&covering.item, "Covering"), "m", &covering.item, millimetres, &name);
        }
    }
    for clip in &harness.clips {
        add(dress_description(&clip.item, "Clip"), "pcs", &clip.item, 1000, &clip.designator);
    }
    for label in &harness.labels {
        add(dress_description(&label.item, "Label"), "pcs", &label.item, 1000, &label.designator);
    }
    for inline in &harness.inlines {
        let word = inline.kind.names().1;
        let description = if inline.item.description.is_empty() { joined(&[word, &inline.value]) } else { joined(&[word, &inline.item.description]) };
        add(description, "pcs", &inline.item, 1000, &inline.designator);
    }
    // A device frame with a part is one device; a region is a place, not a part.
    for frame in harness.frames.iter().filter(|frame| frame.kind == FrameKind::Device) {
        if frame.item.description.is_empty() && frame.item.mpn.is_empty() && frame.item.part.is_none() {
            continue;
        }
        add(joined(&["Device", &frame.item.description]), "pcs", &frame.item, 1000, &frame.designator);
    }
    parts.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| natural(&a.1.1[0], &b.1.1[0])));
    let rows = groups
        .into_iter()
        .chain(parts)
        .enumerate()
        .map(|(index, ((description, unit, manufacturer, mpn), (total, mut designators)))| {
            designators.sort_by(|a, b| natural(a, b));
            let number = numbers.get(&(description.clone(), unit.clone(), manufacturer.clone(), mpn.clone())).cloned().unwrap_or_default();
            let mut row = vec![(index + 1).to_string(), description, quantity(total), unit, designators.join(", "), manufacturer, mpn];
            if ppn {
                row.push(number);
            }
            row
        })
        .collect();
    let header = COLUMNS.iter().copied().chain(ppn.then_some("PPN")).map(str::to_owned).collect();
    Grid { header, rows }
}

#[cfg(test)]
mod tests {
    use super::quantity;

    #[test]
    fn quantity_has_no_trailing_zeros() {
        assert_eq!([quantity(1200), quantity(6000), quantity(5), quantity(2400), quantity(0)], ["1.2", "6", "0.005", "2.4", "0"]);
    }
}
