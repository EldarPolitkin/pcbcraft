//! WireViz and from-to import, and plug accessories: the sanitized look-alike fixture, YAML
//! anchors and merges, warnings with their path, refusals with their line, and one undo step each.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_ACCESSORY, ADD_PLUG, CREATE, IMPORT_FROMTO, IMPORT_WIREVIZ},
        model::{End, Gauge, GroupKind, Harness, PlugKind, Qty},
    },
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");
const FROMTO: &str = include_str!("../../../tests/fixtures/harness/fromto-lookalike.csv");

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | "edit.redo") {
        params["expected_revision"] = json!(session.revision());
    }
    session.execute_without_inspection(command, &params)
}

/// A new empty project.
fn project() -> Session {
    let mut session = Session::default();
    apply(&mut session, "project.new", json!({})).unwrap();
    session
}

/// Import `yaml` as harness `Lead` into a new project.
fn import(yaml: &str) -> (Session, Result<Value, CommandError>) {
    let mut session = project();
    let reply = apply(&mut session, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":yaml}));
    (session, reply)
}

/// The project's one harness.
fn harness(session: &Session) -> Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

/// The `X1:6` text of both ends of wire `designator`.
fn ends(harness: &Harness, designator: &str) -> (String, String) {
    let wire = harness.wire(designator).unwrap();
    (harness.end_text(&wire.from), harness.end_text(&wire.to))
}

/// The refusal message, which starts with its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) -> String {
    let error = result.unwrap_err();
    match error {
        CommandError::InvalidParams(message) if message.starts_with(reason) => message,
        other => panic!("expected {reason}, got {other:?}"),
    }
}

#[test]
fn wireviz_lookalike_builds_three_plugs_two_wires() {
    let (session, reply) = import(LOOKALIKE);
    let reply = reply.unwrap();
    assert_eq!(reply["warnings"], json!([]), "the fixture imports with zero warnings");
    let stored = harness(&session);
    assert_eq!(reply["harness"], json!(stored.id));
    assert_eq!(stored.plugs.iter().map(|plug| plug.designator.as_str()).collect::<Vec<_>>(), ["T1", "T2", "X1"]);
    let x1 = stored.plug("X1").unwrap();
    assert_eq!((x1.kind, x1.cavities.len()), (PlugKind::Connector, 8));
    assert_eq!((x1.cavities[5].label.as_str(), x1.cavities[6].label.as_str()), ("SIG-", "SIG+"));
    assert_eq!((x1.item.description.as_str(), x1.item.mpn.as_str()), ("Generic 8-way receptacle", "EXC-8R-001"));
    for terminal in ["T1", "T2"] {
        let plug = stored.plug(terminal).unwrap();
        assert_eq!(plug.kind, PlugKind::Terminal);
        assert_eq!(plug.cavities.iter().map(|cavity| cavity.name.as_str()).collect::<Vec<_>>(), ["1"]);
    }
    let w1 = stored.wire("W1").unwrap();
    assert_eq!(ends(&stored, "W1"), ("X1:6".into(), "T1:1".into()));
    assert_eq!((w1.gauge, w1.color.as_str(), w1.length.unwrap().nominal_um), (Gauge::Awg(20), "BK", 1_200_000));
    assert_eq!((w1.spec.manufacturer.as_str(), w1.spec.mpn.as_str()), ("Example Wire", "EXW-TXL-20"));
    let w2 = stored.wire("W2").unwrap();
    assert_eq!(ends(&stored, "W2"), ("X1:7".into(), "T2:1".into()));
    assert_eq!((w2.color.as_str(), w2.length.unwrap().nominal_um), ("GN", 6_000_000));
    assert!(stored.groups.is_empty(), "single wires and bundles make no cable group");
}

#[test]
fn wireviz_alias_and_merge_keys_resolve() {
    let yaml = "connectors:\n  T1: &ring {style: simple, type: Ring, mpn: R-1}\n  T2: *ring\n  T3:\n    <<: *ring\n    mpn: R-2\n";
    let (session, reply) = import(yaml);
    reply.unwrap();
    let stored = harness(&session);
    for (designator, mpn) in [("T1", "R-1"), ("T2", "R-1"), ("T3", "R-2")] {
        let plug = stored.plug(designator).unwrap();
        assert_eq!((plug.kind, plug.item.description.as_str(), plug.item.mpn.as_str()), (PlugKind::Terminal, "Ring", mpn), "{designator}");
    }
}

#[test]
fn wireviz_accessories_keep_qty_multiplier() {
    let (session, reply) = import(LOOKALIKE);
    reply.unwrap();
    let stored = harness(&session);
    let accessories = &stored.plug("X1").unwrap().accessories;
    assert_eq!(accessories.len(), 2);
    assert_eq!(
        (accessories[0].item.description.as_str(), accessories[0].qty, accessories[0].unit.as_str()),
        ("Crimp contact", Qty::PerPopulated, "pcs")
    );
    assert_eq!(
        (accessories[1].item.description.as_str(), accessories[1].qty, accessories[1].unit.as_str()),
        ("Heat shrink, adhesive, 12 mm", Qty::Fixed(1), "pcs")
    );
    assert_eq!(stored.plug("T2").unwrap().accessories[0].qty, Qty::Fixed(1));
}

#[test]
fn wireviz_import_is_one_undo_step() {
    let (mut session, reply) = import(LOOKALIKE);
    reply.unwrap();
    assert_eq!(session.snapshot().unwrap().harnesses().len(), 1);
    apply(&mut session, "edit.undo", json!({})).unwrap();
    assert_eq!(session.snapshot().unwrap().harnesses().len(), 0, "one undo removes the whole imported harness");
}

#[test]
fn wireviz_unknown_key_is_a_warning_not_an_error() {
    let yaml = "metadata:\n  title: Lead\nconnectors:\n  X1:\n    pincount: 2\n    image:\n      src: x1.png\n    notes: Mating side\n";
    let (session, reply) = import(yaml);
    let warnings = reply.unwrap()["warnings"].clone();
    let paths: Vec<_> =
        warnings.as_array().unwrap().iter().map(|warning| (warning["path"].as_str().unwrap(), warning["line"].as_u64().unwrap())).collect();
    assert_eq!(paths, [("metadata", 2), ("connectors.X1.image", 7), ("connectors.X1.notes", 8)]);
    assert_eq!(harness(&session).plug("X1").unwrap().cavities.len(), 2);
}

#[test]
fn wireviz_bad_connection_reports_line() {
    let yaml = LOOKALIKE.replace("  - [X1: [6], W1: [1], T1]", "  - [X9: [1], W1: [1], T1]");
    let (session, reply) = import(&yaml);
    let line = yaml.lines().position(|line| line.contains("X9")).unwrap() + 1;
    let message = refused(reply, "harness.import_unknown_designator");
    assert!(message.contains(&format!("line {line}:")), "{message}");
    assert_eq!(session.snapshot().unwrap().harnesses().len(), 0);
}

#[test]
fn wireviz_multicore_cable_makes_group() {
    let yaml = "connectors:\n  X1: {pincount: 2}\n  X2: {pincount: 2}\ncables:\n  W1: {gauge: 0.25 mm2, wirecount: 2, color_code: DIN, mpn: C-2}\nconnections:\n  - [X1: [1-2], W1: [1-2], X2: [1-2]]\n";
    let (session, reply) = import(yaml);
    assert_eq!(reply.unwrap()["warnings"], json!([]));
    let stored = harness(&session);
    assert_eq!(stored.groups.len(), 1);
    let group = &stored.groups[0];
    assert_eq!((group.designator.as_str(), &group.kind, group.item.mpn.as_str()), ("W1", &GroupKind::Cable { jacket_od_um: 0 }, "C-2"));
    let members: Vec<_> = group.members.iter().map(|id| stored.wires.iter().find(|wire| wire.id == *id).unwrap()).collect();
    assert_eq!(members.iter().map(|wire| (wire.designator.as_str(), wire.color.as_str())).collect::<Vec<_>>(), [("W1.1", "WH"), ("W1.2", "BN")]);
    assert!(members.iter().all(|wire| wire.group == Some(group.id) && wire.gauge == Gauge::Mm2Milli(250)));
    assert_eq!(ends(&stored, "W1.2"), ("X1:2".into(), "X2:2".into()));
}

#[test]
fn wireviz_length_units() {
    for length in ["1.2", "1.2 m", "120 cm", "1200 mm"] {
        let yaml = format!("cables:\n  W1: {{gauge: 20 AWG, length: {length}}}\n");
        let (session, reply) = import(&yaml);
        reply.unwrap();
        let wire = harness(&session).wire("W1").unwrap().clone();
        assert_eq!(wire.length.unwrap().nominal_um, 1_200_000, "{length}");
        assert_eq!((wire.from, wire.to), (End::Open, End::Open));
    }
}

/// A project with the empty harness `Lead`.
fn lead() -> Session {
    let mut session = project();
    apply(&mut session, CREATE, json!({"name":"Lead"})).unwrap();
    session
}

#[test]
fn fromto_csv_creates_wires() {
    let mut session = lead();
    apply(&mut session, IMPORT_FROMTO, json!({"harness":"Lead","text":FROMTO,"separator":","})).unwrap();
    let stored = harness(&session);
    assert_eq!(
        stored.plugs.iter().map(|plug| (plug.designator.as_str(), plug.kind)).collect::<Vec<_>>(),
        [("T1", PlugKind::Terminal), ("T2", PlugKind::Terminal), ("X1", PlugKind::Connector)]
    );
    assert_eq!(stored.plug("X1").unwrap().cavities.iter().map(|cavity| cavity.name.as_str()).collect::<Vec<_>>(), ["6", "7"]);
    assert_eq!(ends(&stored, "W1"), ("X1:6".into(), "T1:1".into()));
    assert_eq!(ends(&stored, "W2"), ("X1:7".into(), "T2:1".into()));
    let w2 = stored.wire("W2").unwrap();
    assert_eq!((w2.gauge, w2.color.as_str(), w2.length.unwrap().nominal_um), (Gauge::Awg(20), "GN", 6_000_000));
    apply(&mut session, "edit.undo", json!({})).unwrap();
    assert!(harness(&session).wires.is_empty(), "one import is one undo step");
}

#[test]
fn fromto_tsv_adds_to_existing_plugs() {
    let mut session = lead();
    apply(&mut session, ADD_PLUG, json!({"harness":"Lead","kind":"connector","cavities":8})).unwrap();
    let text = FROMTO.replace(',', "\t");
    apply(&mut session, IMPORT_FROMTO, json!({"harness":"Lead","text":text,"separator":"\t"})).unwrap();
    assert_eq!(harness(&session).plug("X1").unwrap().cavities.len(), 8, "an existing plug keeps its cavities");
    let revision = session.revision();
    let bad = "From,To,Gauge\nX1:9,T3,20\n";
    let message = refused(apply(&mut session, IMPORT_FROMTO, json!({"harness":"Lead","text":bad})), "harness.unknown_cavity");
    assert!(message.contains("line 2:"), "{message}");
    assert_eq!(session.revision(), revision);
}

#[test]
fn fromto_duplicate_wire_designator_refuses() {
    let mut session = lead();
    let text = "Wire,From,To,Gauge\nW1,X1:1,X2:1,20\nW1,X1:2,X2:2,20\n";
    let message = refused(apply(&mut session, IMPORT_FROMTO, json!({"harness":"Lead","text":text})), "harness.duplicate_designator");
    assert!(message.contains("line 3:"), "{message}");
    assert!(harness(&session).wires.is_empty());
}

#[test]
fn add_accessory_adds_to_plug() {
    let mut session = lead();
    apply(&mut session, ADD_PLUG, json!({"harness":"Lead","kind":"connector","cavities":8})).unwrap();
    let params = json!({"harness":"Lead","plug":"X1","description":"Crimp contact","mpn":"EXC-CT-22","qty":"populated","unit":"pcs"});
    apply(&mut session, ADD_ACCESSORY, params).unwrap();
    apply(&mut session, ADD_ACCESSORY, json!({"harness":"Lead","plug":"X1","description":"Backshell","qty":1,"unit":"pcs"})).unwrap();
    let accessories = harness(&session).plug("X1").unwrap().accessories.clone();
    assert_eq!(
        accessories.iter().map(|item| (item.item.description.as_str(), item.qty)).collect::<Vec<_>>(),
        [("Crimp contact", Qty::PerPopulated), ("Backshell", Qty::Fixed(1))]
    );
    assert_eq!(accessories[0].item.mpn, "EXC-CT-22");
    apply(&mut session, "edit.undo", json!({})).unwrap();
    assert_eq!(harness(&session).plug("X1").unwrap().accessories.len(), 1, "one accessory is one undo step");
    refused(
        apply(&mut session, ADD_ACCESSORY, json!({"harness":"Lead","plug":"X9","description":"Seal","qty":1,"unit":"pcs"})),
        "harness.unknown_item",
    );
    assert!(apply(&mut session, ADD_ACCESSORY, json!({"harness":"Lead","plug":"X1","description":"Seal","qty":0,"unit":"pcs"})).is_err());
}

#[test]
fn wireviz_import_round_trips_through_storage() {
    let (session, reply) = import(LOOKALIKE);
    reply.unwrap();
    let stored = harness(&session);
    let bytes = stored.encode().unwrap();
    assert_eq!(Harness::decode(&bytes).unwrap(), stored);
}
