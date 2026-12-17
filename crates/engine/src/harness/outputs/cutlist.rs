//! The cut-and-strip job for a wire processing machine: one row per wire with its cut length
//! (nominal plus both slacks plus pair take-up), its strip lengths and the contact at each end,
//! in machine order (spec, colour, then cut length), so one reel is cut in one run.
use super::{
    super::{
        geometry::cut_um,
        model::{Harness, Um, natural},
    },
    tables::{contact, part_name},
};
use crate::board::assembly::Grid;

/// The cut list columns.
pub(crate) const COLUMNS: [&str; 10] = ["Wire", "Spec", "Gauge", "Color", "Cut_mm", "Strip_A_mm", "Strip_B_mm", "Contact_A", "Contact_B", "Qty"];

/// A length in whole millimetres, rounded up so a cut is never short.
fn millimetres_up(um: Um) -> String {
    (um.max(0) + 999).div_euclid(1000).to_string()
}

/// The cut list of `harness`. A wire with no length has an empty cut length and sorts last
/// among its spec and colour.
pub(crate) fn grid(harness: &Harness) -> Grid {
    let mut wires: Vec<_> = harness.wires.iter().map(|wire| (wire, cut_um(harness, wire))).collect();
    wires.sort_by(|(a, a_cut), (b, b_cut)| {
        (part_name(&a.spec), &a.color)
            .cmp(&(part_name(&b.spec), &b.color))
            .then_with(|| a_cut.unwrap_or(Um::MAX).cmp(&b_cut.unwrap_or(Um::MAX)))
            .then_with(|| natural(&a.designator, &b.designator))
    });
    let rows = wires
        .into_iter()
        .map(|(wire, cut)| {
            vec![
                wire.designator.clone(),
                part_name(&wire.spec).to_owned(),
                wire.gauge.to_string(),
                wire.color.clone(),
                cut.map(millimetres_up).unwrap_or_default(),
                millimetres_up(wire.strip_um[0]),
                millimetres_up(wire.strip_um[1]),
                contact(harness, &wire.from),
                contact(harness, &wire.to),
                "1".into(),
            ]
        })
        .collect();
    Grid { header: COLUMNS.iter().map(|&column| column.to_owned()).collect(), rows }
}
