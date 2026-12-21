//! `harness.check`: fourteen rules over one harness, like a DRC. Each finding names its rule
//! (`code`), its severity, a message, the items it is about (UUIDs, for selection) with their
//! designators, and a short location (`X1:6`, `W1`, `N2-N4`, `N2`) to zoom to. The report is
//! sorted by severity, then location, then code and message, so it is the same on every run.
use super::{
    bom::cavity_plug,
    edit::Header,
    geometry::{fill, segment_bundle_um},
    model::{End, GroupKind, Harness, Plug, PlugKind, Segment, Um, Wire, natural},
};
use crate::{
    Project,
    library::{
        parts::{Reference, Value as PartValue},
        sources::Catalog,
    },
    netlist::DefinitionRef,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

/// How many rules the check runs.
pub const RULES: usize = 18;
/// Contact part fields: the wire cross-section range in 0.001 mm² and the seal's wire OD range.
const CROSS_SECTION_MIN: &str = "harness-basics:cross-section-min";
const CROSS_SECTION_MAX: &str = "harness-basics:cross-section-max";
const SEAL_OD_MIN: &str = "harness-basics:seal-od-min";
const SEAL_OD_MAX: &str = "harness-basics:seal-od-max";
/// The most wires a cavity takes when its terminal states no limit: a double crimp.
const MAX_WIRES: i64 = 2;
/// Covering fill limits: over 1 does not fit, under 0.3 is too loose.
pub(crate) const FILL_MAX: f64 = 1.0;
pub(crate) const FILL_MIN: f64 = 0.3;

/// How bad a finding is; errors sort first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    /// `error`, `warning` or `info`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

/// One finding of one rule.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    pub items: Vec<Uuid>,
    pub designators: Vec<String>,
    pub location: String,
}

impl Finding {
    /// The finding as a report row.
    fn json(&self) -> Value {
        json!({"code":self.code,"severity":self.severity.name(),"message":self.message,"items":self.items,"designators":self.designators,"location":self.location})
    }
}

/// Collects findings.
struct Report(Vec<Finding>);

impl Report {
    /// Add a finding.
    fn add(&mut self, code: &'static str, severity: Severity, message: String, items: Vec<Uuid>, designators: Vec<String>, location: String) {
        self.0.push(Finding { code, severity, message, items, designators, location });
    }
}

/// The fixed fields of native part `part`, or none when it does not resolve.
pub(crate) fn fields(libraries: &Catalog, part: &DefinitionRef) -> Option<BTreeMap<String, PartValue>> {
    let key = Reference { library: part.library.clone(), id: part.id.clone(), revision: part.revision };
    libraries.resolve_part(&key).ok().map(|resolved| resolved.definition.fixed_parameters.clone())
}

/// An integer field.
fn integer(fields: &BTreeMap<String, PartValue>, name: &str) -> Option<i64> {
    match fields.get(name)? {
        PartValue::Integer { value } => Some(*value),
        _ => None,
    }
}

/// A length field in metres, as micrometres.
pub(crate) fn length(fields: &BTreeMap<String, PartValue>, name: &str) -> Option<Um> {
    match fields.get(name)? {
        PartValue::Quantity { value, unit } if unit == "m" => super::library::metres_to_um(value),
        _ => None,
    }
}

/// A conductor's cross-section in 0.001 mm²: given, or from the AWG diameter
/// `0.127 mm * 92^((36 - n) / 39)`.
pub fn cross_section_milli(gauge: super::model::Gauge) -> i64 {
    match gauge {
        super::model::Gauge::Mm2Milli(milli) => i64::from(milli),
        super::model::Gauge::Awg(awg) => {
            let diameter = 0.127 * 92f64.powf((36.0 - f64::from(awg)) / 39.0);
            (std::f64::consts::PI / 4.0 * diameter * diameter * 1000.0).round() as i64
        }
    }
}

/// A length in mm with up to two decimals: `1.5 mm`, `20 mm`.
fn mm(um: Um) -> String {
    let text = format!("{:.2}", um as f64 / 1000.0);
    format!("{} mm", text.trim_end_matches('0').trim_end_matches('.'))
}

/// mm² from 0.001 mm².
fn mm2(milli: i64) -> String {
    let text = format!("{:.3}", milli as f64 / 1000.0);
    format!("{} mm²", text.trim_end_matches('0').trim_end_matches('.'))
}

/// The fields of the contact in `plug`'s cavity `cavity` and whether a person set it by hand: the
/// cavity's contact part, else the one the plug's part configuration loads, else the plug's own
/// part for a terminal (a ring terminal is its own contact).
fn contact_fields(harness: &Harness, libraries: &Catalog, plug: &Plug, cavity: &str) -> Option<(BTreeMap<String, PartValue>, bool)> {
    let hand = plug.cavity(Some(cavity))?.contact.as_ref().and_then(|item| item.part.clone());
    let auto = || {
        let loads = super::config::plug_loads(harness, libraries, plug);
        let cavity = loads.cavities.into_iter().find(|load| load.cavity == cavity)?;
        cavity.loads.into_iter().find(|load| load.kind == super::config::AccessoryKind::Contact).and_then(|load| load.item.part)
    };
    let set_by_hand = hand.is_some();
    let part = hand.or_else(auto).or(if plug.kind == PlugKind::Terminal { plug.item.part.clone() } else { None })?;
    fields(libraries, &part).map(|fields| (fields, set_by_hand))
}

/// Run every rule on `harness` in `project`, sorted.
pub fn run(project: &Project, harness: &Harness, libraries: &Catalog) -> Vec<Finding> {
    let mut report = Report(Vec::new());
    open_ends(harness, &mut report);
    mates(project, harness, &mut report);
    duplicates(harness, &mut report);
    contacts(harness, libraries, &mut report);
    dress(harness, libraries, &mut report);
    empty_cavities(harness, libraries, &mut report);
    pairs(harness, &mut report);
    nc_cavities(harness, &mut report);
    cavity_wires(harness, libraries, &mut report);
    colors(harness, &mut report);
    catalog_parts(project, harness, libraries, &mut report);
    let mut findings = report.0;
    findings.sort_by(|a, b| {
        a.severity.cmp(&b.severity).then_with(|| natural(&a.location, &b.location)).then(a.code.cmp(b.code)).then_with(|| a.message.cmp(&b.message))
    });
    findings
}

/// The `harness.check` reply body: the rule count, the counts by severity and the findings.
pub fn reply(findings: &[Finding]) -> Value {
    let count = |severity: Severity| findings.iter().filter(|finding| finding.severity == severity).count();
    json!({
        "rules": RULES,
        "counts": {"error":count(Severity::Error),"warning":count(Severity::Warning),"info":count(Severity::Info)},
        "findings": findings.iter().map(Finding::json).collect::<Vec<_>>(),
    })
}

/// The catalog rules of a plug's part. `unresolved_part`: the part is not in the loaded
/// libraries. `obsolete_part`: its lifecycle state is obsolete (an error) or deprecated (a
/// warning). `not_a_mate`: the plug is mated with a board header that its housing, which names
/// its mating headers, does not name.
fn catalog_parts(project: &Project, harness: &Harness, libraries: &Catalog, report: &mut Report) {
    use crate::library::sources::lifecycle::Disposition;
    for plug in &harness.plugs {
        let Some(part) = &plug.item.part else { continue };
        let mut add = |code: &'static str, severity: Severity, message: String| {
            report.add(code, severity, message, vec![plug.id], vec![plug.designator.clone()], plug.designator.clone());
        };
        let Ok(resolved) = libraries.resolve_part(&super::edit::part_key(part)) else {
            let message = format!(
                "{}'s part {}/{} r{} is not in the loaded libraries; the plug keeps its cavities and BOM text.",
                plug.designator, part.library, part.id, part.revision
            );
            add("unresolved_part", Severity::Warning, message);
            continue;
        };
        let name = &resolved.definition.name;
        match super::catalog::lifecycle(libraries, resolved) {
            Some(Disposition::Obsolete) => add("obsolete_part", Severity::Error, format!("{} uses {name}, which is obsolete.", plug.designator)),
            Some(Disposition::Deprecated) => {
                add("obsolete_part", Severity::Warning, format!("{} uses {name}, which is deprecated: not for new designs.", plug.designator));
            }
            _ => {}
        }
        if let Some(mate) = &plug.mates
            && !super::catalog::mates(resolved).is_empty()
            && let Some(mpn) = super::catalog::header_mpn(project, &mate.footprint)
            && !super::catalog::names_mate(resolved, &mpn)
        {
            let message =
                format!("{} ({name}) is mated with {} ({mpn}), which the housing does not name as a mating header.", plug.designator, mate.reference);
            add("not_a_mate", Severity::Warning, message);
        }
    }
}

/// `unknown_color`: a wire colour or stripe that is not a colour code or name.
fn colors(harness: &Harness, report: &mut Report) {
    for wire in &harness.wires {
        for (what, code) in [("colour", &wire.color), ("stripe", &wire.stripe)] {
            if let Some(part) = super::wiring::unknown_color(code) {
                let message = format!("{} has the {what} {part}, which is not a colour code (BK, RD, GN/YE) or name.", wire.designator);
                report.add("unknown_color", Severity::Warning, message, vec![wire.id], vec![wire.designator.clone()], wire.designator.clone());
            }
        }
    }
}

/// `open_end`: a wire that is not a spare and has an end on nothing.
fn open_ends(harness: &Harness, report: &mut Report) {
    for wire in harness.wires.iter().filter(|wire| !wire.spare) {
        let open = [&wire.from, &wire.to].into_iter().filter(|end| **end == End::Open).count();
        if open == 0 {
            continue;
        }
        let other = if wire.from == End::Open { &wire.to } else { &wire.from };
        let (message, location) = if open == 2 {
            (format!("{} has no end on a plug or splice.", wire.designator), wire.designator.clone())
        } else {
            (format!("{} starts at {} and ends nowhere.", wire.designator, harness.end_text(other)), harness.end_text(other))
        };
        report.add("open_end", Severity::Error, message, vec![wire.id], vec![wire.designator.clone()], location);
    }
}

/// `missing_mate` (a mate whose footprint left the board), `pin_map` (a mapped pad or cavity
/// that does not exist) and `net_mismatch` (a wire between two mated cavities on different nets).
fn mates(project: &Project, harness: &Harness, report: &mut Report) {
    let mut nets: BTreeMap<(Uuid, String), String> = BTreeMap::new();
    for plug in &harness.plugs {
        let Some(mate) = &plug.mates else { continue };
        let Some(view) = project.board_view(mate.board).and_then(|board| board.footprint(&mate.footprint)) else {
            report.add(
                "missing_mate",
                Severity::Error,
                format!("{} mates {}, which is no longer on the board.", plug.designator, mate.reference),
                vec![plug.id],
                vec![plug.designator.clone()],
                plug.designator.clone(),
            );
            continue;
        };
        let header = Header::of(view);
        for (cavity, pad) in &mate.pin_map {
            let net = header.pads.iter().find(|(number, _)| number == pad).map(|(_, net)| net);
            let problem = match (plug.cavity(Some(cavity)), net) {
                (None, _) => Some(format!("{} maps cavity {cavity}, which the plug does not have.", plug.designator)),
                (_, None) => Some(format!("{}:{cavity} maps to pad {pad}, which {} does not have.", plug.designator, header.reference)),
                (Some(_), Some(net)) => {
                    if !net.is_empty() {
                        nets.insert((plug.id, cavity.clone()), net.clone());
                    }
                    None
                }
            };
            if let Some(message) = problem {
                let location = format!("{}:{cavity}", plug.designator);
                report.add("pin_map", Severity::Error, message, vec![plug.id], vec![plug.designator.clone()], location);
            }
        }
    }
    let net_of = |end: &End| match end {
        End::Cavity { plug, cavity } => nets.get(&(*plug, cavity.clone())),
        _ => None,
    };
    // A diode or a resistor inline joins two nets on purpose.
    for wire in harness.wires.iter().filter(|wire| !harness.inlines.iter().any(|inline| inline.wire == wire.id)) {
        let (Some(a), Some(b)) = (net_of(&wire.from), net_of(&wire.to)) else { continue };
        if a != b {
            let (from, to) = (harness.end_text(&wire.from), harness.end_text(&wire.to));
            report.add(
                "net_mismatch",
                Severity::Error,
                format!("{} joins {from} (net {a}) and {to} (net {b}).", wire.designator),
                vec![wire.id],
                vec![wire.designator.clone()],
                wire.designator.clone(),
            );
        }
    }
}

/// `duplicate_id`: items (plugs, wires, groups, splices, clips, labels, nodes) that share one
/// designator, without regard to case.
fn duplicates(harness: &Harness, report: &mut Report) {
    let nodes = harness.nodes.iter().filter(|node| !node.name.is_empty()).map(|node| (node.id, node.name.as_str()));
    let mut by_name: BTreeMap<String, Vec<(Uuid, &str)>> = BTreeMap::new();
    for (id, designator) in harness.designated().chain(nodes) {
        by_name.entry(designator.to_lowercase()).or_default().push((id, designator));
    }
    for items in by_name.values().filter(|items| items.len() > 1) {
        let designator = items[0].1.to_owned();
        report.add(
            "duplicate_id",
            Severity::Error,
            format!("{} items share the designator {designator}.", items.len()),
            items.iter().map(|(id, _)| *id).collect(),
            vec![designator.clone()],
            designator,
        );
    }
}

/// `contact_range` (the wire's cross-section outside its contact's range) and `seal_range` (its
/// outer diameter outside the seal's range), at every wire end on a cavity whose contact part
/// states them. The wires of one cavity are crimped together, so their cross-sections add up
/// and the cavity gets one `contact_range` finding.
fn contacts(harness: &Harness, libraries: &Catalog, report: &mut Report) {
    for wire in &harness.wires {
        for end in [&wire.from, &wire.to] {
            let End::Cavity { plug, cavity } = end else { continue };
            let Some(item) = harness.plugs.iter().find(|item| item.id == *plug) else { continue };
            let Some((fields, set_by_hand)) = contact_fields(harness, libraries, item, cavity) else { continue };
            let by_hand = if set_by_hand { " The contact is set by hand." } else { "" };
            let location = harness.end_text(end);
            let items = vec![wire.id, item.id];
            let designators = vec![wire.designator.clone(), item.designator.clone()];
            let together: Vec<&Wire> = harness.wires_on(*plug, cavity).collect();
            let area: i64 = together.iter().map(|wire| cross_section_milli(wire.gauge)).sum();
            if let (Some(low), Some(high)) = (integer(&fields, CROSS_SECTION_MIN), integer(&fields, CROSS_SECTION_MAX))
                && !(low..=high).contains(&area)
            {
                if together.len() == 1 {
                    let message = format!(
                        "{} is {} ({}); the {location} contact takes {} to {}.{by_hand}",
                        wire.designator,
                        wire.gauge,
                        mm2(area),
                        mm2(low),
                        mm2(high)
                    );
                    report.add("contact_range", Severity::Warning, message, items.clone(), designators.clone(), location.clone());
                } else if together[0].id == wire.id {
                    let names: Vec<String> = together.iter().map(|wire| wire.designator.clone()).collect();
                    let message = format!(
                        "{location} holds {}: {} together; its contact takes {} to {}.{by_hand}",
                        names.join(", "),
                        mm2(area),
                        mm2(low),
                        mm2(high)
                    );
                    let ids = together.iter().map(|wire| wire.id).chain([item.id]).collect();
                    let all = names.into_iter().chain([item.designator.clone()]).collect();
                    report.add("contact_range", Severity::Warning, message, ids, all, location.clone());
                }
            }
            if let (Some(od), Some(low), Some(high)) = (wire.od_um, length(&fields, SEAL_OD_MIN), length(&fields, SEAL_OD_MAX))
                && !(low..=high).contains(&od)
            {
                let message =
                    format!("{} is {} over the insulation; the {location} seal takes {} to {}.", wire.designator, mm(od), mm(low), mm(high));
                report.add("seal_range", Severity::Warning, message, items, designators, location);
            }
        }
    }
}

/// `cavity_wires`: a cavity holds more wires than its terminal takes (the `max-wires` field of
/// its contact part), or more than two when no terminal states a limit.
fn cavity_wires(harness: &Harness, libraries: &Catalog, report: &mut Report) {
    for plug in &harness.plugs {
        for cavity in &plug.cavities {
            let wires: Vec<&Wire> = harness.wires_on(plug.id, &cavity.name).collect();
            if wires.len() < 2 {
                continue;
            }
            let stated = contact_fields(harness, libraries, plug, &cavity.name).and_then(|(fields, _)| integer(&fields, super::catalog::MAX_WIRES));
            if wires.len() as i64 <= stated.unwrap_or(MAX_WIRES) {
                continue;
            }
            let location = format!("{}:{}", plug.designator, cavity.name);
            let names: Vec<String> = wires.iter().map(|wire| wire.designator.clone()).collect();
            let limit = match stated {
                Some(most) => format!("its terminal takes {most}."),
                None => format!("with no terminal limit known, more than {MAX_WIRES} is unusual."),
            };
            let message = format!("{location} holds {} wires ({}); {limit}", wires.len(), names.join(", "));
            let ids = wires.iter().map(|wire| wire.id).chain([plug.id]).collect();
            report.add("cavity_wires", Severity::Warning, message, ids, names.into_iter().chain([plug.designator.clone()]).collect(), location);
        }
    }
}

/// `covering_fill` (a covering the bundle does not fit or rattles in), `clip_size` (a bundle
/// outside a clip's range) and `bend_radius` (a covering that cannot bend as tight as a node
/// turns). Segments with no routed wire have no bundle and are skipped.
fn dress(harness: &Harness, libraries: &Catalog, report: &mut Report) {
    for segment in &harness.segments {
        let name = harness.segment_name(segment);
        let bundle = segment_bundle_um(harness, segment.id);
        for covering in &segment.coverings {
            let label = if covering.item.description.is_empty() { "covering" } else { covering.item.description.as_str() };
            if let Some(ratio) = fill(bundle, covering.inner_d_um).filter(|_| bundle > 0) {
                let verdict = if ratio > FILL_MAX {
                    Some("does not fit")
                } else if ratio < FILL_MIN {
                    Some("is too loose")
                } else {
                    None
                };
                if let Some(verdict) = verdict {
                    let message =
                        format!("On {name} the {} bundle in {label} ({} inner) {verdict}: fill {ratio:.3}.", mm(bundle), mm(covering.inner_d_um));
                    report.add("covering_fill", Severity::Warning, message, vec![covering.id, segment.id], vec![name.clone()], name.clone());
                }
            }
            let radius = covering
                .item
                .part
                .as_ref()
                .and_then(|part| fields(libraries, part))
                .and_then(|fields| length(&fields, super::library::BEND_RADIUS_MIN));
            if let Some(radius) = radius {
                bends(harness, segment, covering, radius, label, report);
            }
        }
    }
    for clip in &harness.clips {
        let [low, high] = clip.bundle_range_um;
        let Some(segment) = harness.segments.iter().find(|segment| segment.id == clip.segment) else { continue };
        let bundle = segment_bundle_um(harness, segment.id);
        if (low == 0 && high == 0) || bundle == 0 || (low..=high).contains(&bundle) {
            continue;
        }
        let name = harness.segment_name(segment);
        let message = format!("{} holds {} to {}; the bundle on {name} is {}.", clip.designator, mm(low), mm(high), mm(bundle));
        report.add(
            "clip_size",
            Severity::Warning,
            message,
            vec![clip.id, segment.id],
            vec![clip.designator.clone(), name.clone()],
            clip.designator.clone(),
        );
    }
}

/// `bend_radius` for one covering of bend radius `radius` on `segment`: at each end node the
/// covering reaches, the turn into every other segment there must leave room for the radius.
/// A turn of angle θ between two segments, the shorter of length L, fits a bend of radius up to
/// `L / tan(θ / 2)`. Directions come from the drawing positions; lengths are the true ones.
fn bends(harness: &Harness, segment: &Segment, covering: &super::model::Covering, radius: Um, label: &str, report: &mut Report) {
    let position = |id: Uuid| harness.nodes.iter().find(|node| node.id == id).map(|node| node.position);
    let reaches = [(segment.from, segment.to, covering.start_um <= 0), (segment.to, segment.from, covering.end_um >= segment.length.nominal_um)];
    for (node, far, reached) in reaches {
        let (Some(at), Some(far)) = (position(node), position(far)) else { continue };
        if !reached {
            continue;
        }
        for other in harness.segments.iter().filter(|other| other.id != segment.id && (other.from == node || other.to == node)) {
            let Some(beyond) = position(if other.from == node { other.to } else { other.from }) else { continue };
            let (u, v) = ([far[0] - at[0], far[1] - at[1]], [beyond[0] - at[0], beyond[1] - at[1]]);
            let (lu, lv) = ((u[0] as f64).hypot(u[1] as f64), (v[0] as f64).hypot(v[1] as f64));
            if lu == 0.0 || lv == 0.0 {
                continue;
            }
            let inner = ((u[0] as f64 * v[0] as f64 + u[1] as f64 * v[1] as f64) / (lu * lv)).clamp(-1.0, 1.0).acos();
            let turn = std::f64::consts::PI - inner;
            let tangent = (turn / 2.0).tan();
            if tangent <= 1e-9 {
                continue;
            }
            let room = segment.length.nominal_um.min(other.length.nominal_um) as f64;
            let allowed = (room / tangent).round() as Um;
            if radius > allowed {
                let node_name = harness.nodes.iter().find(|item| item.id == node).map_or_else(String::new, |item| item.name.clone());
                let message = format!(
                    "{label} on {} bends no tighter than {}; the {:.0}° turn into {} at {node_name} leaves room for {}.",
                    harness.segment_name(segment),
                    mm(radius),
                    turn.to_degrees(),
                    harness.segment_name(other),
                    mm(allowed)
                );
                report.add(
                    "bend_radius",
                    Severity::Info,
                    message,
                    vec![covering.id, segment.id, other.id],
                    vec![harness.segment_name(segment)],
                    node_name,
                );
            }
        }
    }
}

/// `empty_cavity`: on a sealed housing (its part names a cavity plug), a cavity with no wire and
/// no cavity plug lets water in.
fn empty_cavities(harness: &Harness, libraries: &Catalog, report: &mut Report) {
    for plug in harness.plugs.iter().filter(|plug| cavity_plug(libraries, plug).is_some()) {
        for cavity in plug.cavities.iter().filter(|cavity| !cavity.plugged && harness.wire_on(plug.id, &cavity.name, None).is_none()) {
            let location = format!("{}:{}", plug.designator, cavity.name);
            let message = format!("{location} is empty on a sealed housing; wire it or plug it.");
            report.add("empty_cavity", Severity::Warning, message, vec![plug.id], vec![plug.designator.clone()], location);
        }
    }
}

/// `pair_split`: the two routed wires of a twisted pair do not run on the same segments.
fn pairs(harness: &Harness, report: &mut Report) {
    for group in harness.groups.iter().filter(|group| matches!(group.kind, GroupKind::Pair { .. })) {
        let wires: Vec<&Wire> = harness.wires.iter().filter(|wire| group.members.contains(&wire.id)).collect();
        let [a, b] = wires[..] else { continue };
        if a.path.is_empty() || b.path.is_empty() {
            continue;
        }
        let apart: Vec<Uuid> =
            a.path.iter().filter(|id| !b.path.contains(id)).chain(b.path.iter().filter(|id| !a.path.contains(id))).copied().collect();
        if apart.is_empty() {
            continue;
        }
        let names: Vec<String> = apart
            .iter()
            .filter_map(|id| harness.segments.iter().find(|segment| segment.id == *id))
            .map(|segment| harness.segment_name(segment))
            .collect();
        let message = format!("{}: {} and {} run apart on {}.", group.designator, a.designator, b.designator, names.join(", "));
        let mut items = vec![group.id, a.id, b.id];
        items.extend(apart);
        report.add(
            "pair_split",
            Severity::Info,
            message,
            items,
            vec![group.designator.clone(), a.designator.clone(), b.designator.clone()],
            group.designator.clone(),
        );
    }
}

/// `nc_cavity_wired`: a wire ends on a cavity marked not connected.
fn nc_cavities(harness: &Harness, report: &mut Report) {
    for plug in &harness.plugs {
        for cavity in plug.cavities.iter().filter(|cavity| cavity.nc) {
            let wires: Vec<&Wire> = harness.wires_on(plug.id, &cavity.name).collect();
            if wires.is_empty() {
                continue;
            }
            let names: Vec<String> = wires.iter().map(|wire| wire.designator.clone()).collect();
            let location = format!("{}:{}", plug.designator, cavity.name);
            let message = format!("{location} is marked not connected but holds wire {}.", names.join(", "));
            report.add(
                "nc_cavity_wired",
                Severity::Warning,
                message,
                std::iter::once(plug.id).chain(wires.iter().map(|wire| wire.id)).collect(),
                std::iter::once(plug.designator.clone()).chain(names).collect(),
                location,
            );
        }
    }
}
