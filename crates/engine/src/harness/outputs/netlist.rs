//! The test netlist for a continuity tester: wires joined at splices form one net, which lists
//! every plug cavity and splice it reaches (`Net, Endpoint`), then the continuity pairs to test
//! (`From, To`): the net's first cavity to each other one. Nets and endpoints are in natural order.
use super::super::model::{End, Harness, natural};
use crate::board::assembly::Grid;
use std::collections::BTreeMap;

/// The root of `index` in the union-find `parent`, compressing the path.
fn root(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

/// The nets of `harness`: each net's name and its cavity endpoints, in natural order. A net is
/// named by the first of its wires (by designator) with a net, else by its first cavity label,
/// else by its first wire's designator.
pub(crate) fn nets(harness: &Harness) -> Vec<(String, Vec<String>)> {
    let mut points: BTreeMap<String, usize> = BTreeMap::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut index = |text: String, parent: &mut Vec<usize>| {
        *points.entry(text).or_insert_with(|| {
            parent.push(parent.len());
            parent.len() - 1
        })
    };
    let mut ends = Vec::new();
    for wire in &harness.wires {
        let [a, b] = [&wire.from, &wire.to].map(|end| (!matches!(end, End::Open)).then(|| harness.end_text(end)));
        let [a, b] = [a.map(|text| index(text, &mut parent)), b.map(|text| index(text, &mut parent))];
        if let (Some(a), Some(b)) = (a, b) {
            let (a, b) = (root(&mut parent, a), root(&mut parent, b));
            parent[a] = b;
        }
        ends.push((wire, a.or(b)));
    }
    let mut groups: BTreeMap<usize, (Vec<&str>, Vec<String>)> = BTreeMap::new();
    for (wire, point) in ends {
        let Some(point) = point else { continue };
        groups.entry(root(&mut parent, point)).or_default().0.push(&wire.designator);
    }
    let cavity_text: BTreeMap<String, &str> = harness
        .plugs
        .iter()
        .flat_map(|plug| plug.cavities.iter().map(move |cavity| (format!("{}:{}", plug.designator, cavity.name), cavity.label.as_str())))
        .collect();
    // A splice is an end of its net too; a wire end reads as its designator (`S1`).
    let splices: Vec<&str> = harness.splices.iter().map(|splice| splice.designator.as_str()).collect();
    for (text, &point) in &points {
        if cavity_text.contains_key(text) || splices.contains(&text.as_str()) {
            groups.entry(root(&mut parent, point)).or_default().1.push(text.clone());
        }
    }
    let mut nets: Vec<(String, Vec<String>)> = groups
        .into_values()
        .filter(|(_, endpoints)| !endpoints.is_empty())
        .map(|(mut wires, mut endpoints)| {
            wires.sort_by(|a, b| natural(a, b));
            endpoints.sort_by(|a, b| natural(a, b));
            let wired_net = wires.iter().find_map(|designator| harness.wire(designator)?.net.clone().filter(|net| !net.is_empty()));
            let label = endpoints.iter().map(|endpoint| cavity_text.get(endpoint).copied().unwrap_or_default()).find(|label| !label.is_empty());
            let name = wired_net.or(label.map(str::to_owned)).unwrap_or_else(|| wires.first().copied().unwrap_or_default().to_owned());
            (name, endpoints)
        })
        .collect();
    nets.sort_by(|a, b| natural(&a.0, &b.0).then_with(|| natural(&a.1[0], &b.1[0])));
    nets
}

/// The test netlist CSV: the `Net, Endpoint` table, a blank line, then the `From, To` table.
pub(crate) fn csv(harness: &Harness) -> String {
    let nets = nets(harness);
    let header = |names: [&str; 2]| names.iter().map(|&name| name.to_owned()).collect::<Vec<_>>();
    let endpoints = Grid {
        header: header(["Net", "Endpoint"]),
        rows: nets.iter().flat_map(|(net, endpoints)| endpoints.iter().map(move |endpoint| vec![net.clone(), endpoint.clone()])).collect(),
    };
    let pairs = Grid {
        header: header(["From", "To"]),
        rows: nets
            .iter()
            .flat_map(|(_, endpoints)| {
                // A tester probes cavities: a splice is in the net and in no pair.
                let probed: Vec<&String> = endpoints.iter().filter(|endpoint| harness.splice(endpoint).is_none()).collect();
                probed.iter().skip(1).map(|to| vec![probed[0].clone(), (*to).clone()]).collect::<Vec<_>>()
            })
            .collect(),
    };
    format!("{}\r\n{}", endpoints.csv(), pairs.csv())
}
