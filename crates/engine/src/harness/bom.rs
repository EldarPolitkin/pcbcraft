//! The harness BOM, WireViz compatible: one row per group of equal items, keyed and ordered by
//! description, unit, manufacturer and MPN, as WireViz groups and sorts its own BOM. Plugs list
//! one each; accessories list their count, a per-cavity multiplier counted on the plug; wires
//! list the sum of their lengths in metres. Quantities print with up to three decimals and no
//! trailing zeros, and designators join in natural order.
use super::model::{Harness, ItemPart, Plug, PlugKind, Qty, Wire, natural};
use crate::board::assembly::Grid;
use std::collections::BTreeMap;

/// The BOM columns, in WireViz order.
pub const COLUMNS: [&str; 7] = ["Id", "Description", "Qty", "Unit", "Designators", "Manufacturer", "MPN"];

/// A BOM row's grouping key (description, unit, manufacturer, MPN) and its total quantity in
/// thousandths with the designators that add to it.
type Groups = BTreeMap<(String, String, String, String), (i64, Vec<String>)>;

/// The text of `parts` joined by `", "`, skipping blanks.
fn joined(parts: &[&str]) -> String {
    parts.iter().filter(|part| !part.is_empty()).copied().collect::<Vec<_>>().join(", ")
}

/// `Connector, <type>, <n> pins`; a terminal (WireViz `style: simple`) has no pin count.
fn plug_description(plug: &Plug) -> String {
    let pins = format!("{} pins", plug.cavities.len());
    let pins = if plug.kind == PlugKind::Terminal { "" } else { pins.as_str() };
    joined(&["Connector", &plug.item.description, pins])
}

/// `Wire, <type>, <gauge>, <color>`, as WireViz lists one conductor of a bundle.
fn wire_description(wire: &Wire) -> String {
    joined(&["Wire", &wire.spec.description, &wire.gauge.to_string(), &wire.color])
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

/// The BOM table of `harness`. `variant` has no effect until harness variants exist.
pub(crate) fn grid(harness: &Harness) -> Grid {
    let mut groups = Groups::new();
    let mut add = |description: String, unit: &str, item: &ItemPart, milli: i64, designator: &str| {
        let (total, designators) = groups.entry((description, unit.to_owned(), item.manufacturer.clone(), item.mpn.clone())).or_default();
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
    }
    for wire in &harness.wires {
        // Micrometres to whole millimetres, which are thousandths of the metre the row counts.
        let millimetres = wire.length.map_or(0, |length| (length.nominal_um + 500).div_euclid(1000));
        add(wire_description(wire), "m", &wire.spec, millimetres, &wire.designator);
    }
    let rows = groups
        .into_iter()
        .enumerate()
        .map(|(index, ((description, unit, manufacturer, mpn), (total, mut designators)))| {
            designators.sort_by(|a, b| natural(a, b));
            vec![(index + 1).to_string(), description, quantity(total), unit, designators.join(", "), manufacturer, mpn]
        })
        .collect();
    Grid { header: COLUMNS.iter().map(|&column| column.to_owned()).collect(), rows }
}

#[cfg(test)]
mod tests {
    use super::quantity;

    #[test]
    fn quantity_has_no_trailing_zeros() {
        assert_eq!([quantity(1200), quantity(6000), quantity(5), quantity(2400), quantity(0)], ["1.2", "6", "0.005", "2.4", "0"]);
    }
}
