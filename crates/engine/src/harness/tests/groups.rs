//! Multicore cables, twisted pairs, shields with a drain, splices, spare wires and cavity plugs:
//! each edit is one undo step, and the BOM lists a cable as one WireViz `Cable, N x gauge` row.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_PLUG, ADD_SPLICE, ADD_WIRE, BOM, CREATE, EXPORT, GROUP, IMPORT_WIREVIZ, INSPECT, SET_CAVITY, SET_ITEM},
        model::{End, GroupKind},
    },
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");
const GOLDEN: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.bom.tsv");

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | INSPECT | BOM | EXPORT) {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, "project.new" | "edit.undo" | CREATE | IMPORT_WIREVIZ) && params.get("harness").is_none() {
        params["harness"] = json!("Cable A");
    }
    session.execute(command, &params)
}

/// The refusal message, which starts with its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) {
    let error = result.unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with(reason)), "expected {reason}, got {error:?}");
}

/// Harness `Cable A`: X1 with 8 cavities, T1 and T2, and W1 X1:1-T1 BK, W2 X1:2-T2 RD, W3 X1:3 open.
fn cable() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":8})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"terminal"})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"terminal"})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"T1","gauge":20,"color":"BK"})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:2","to":"T2","gauge":20,"color":"RD"})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:3","to":"open","gauge":20,"color":"GN"})).unwrap();
    s
}

/// `Cable A` as `harness.inspect` reports it.
fn inspected(session: &mut Session) -> Value {
    apply(session, INSPECT, json!({})).unwrap()["harness"].clone()
}

/// The stored harness `Cable A`.
fn stored(session: &Session) -> crate::harness::Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

/// The BOM rows of `harness`.
fn bom_rows(session: &mut Session, harness: &str) -> Vec<Vec<String>> {
    serde_json::from_value(apply(session, BOM, json!({"harness":harness})).unwrap()["rows"].clone()).unwrap()
}

#[test]
fn group_cable_takes_wires_and_jacket() {
    let yaml = "connectors:\n  X1: {pincount: 2}\n  X2: {pincount: 2}\ncables:\n  W1: {gauge: 20 AWG, length: 1.2, colors: [BK]}\n  W2: {gauge: 20 AWG, length: 6, colors: [GN]}\nconnections:\n  - [X1: [1], W1: [1], X2: [1]]\n  - [X1: [2], W2: [1], X2: [2]]\n";
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":yaml})).unwrap();
    let reply = apply(
        &mut s,
        GROUP,
        json!({"harness":"Lead","kind":"cable","members":["W1","W2"],"jacket_od_um":5200,"description":"Generic 2-core","mpn":"GC-2"}),
    )
    .unwrap();
    assert_eq!(reply["group"]["designator"], "C1");
    let harness = s.snapshot().unwrap().harnesses().next().unwrap().clone();
    assert_eq!(harness.groups[0].kind, GroupKind::Cable { jacket_od_um: 5200 });
    assert!(harness.wires.iter().all(|wire| wire.group == Some(harness.groups[0].id)));
    let rows = bom_rows(&mut s, "Lead");
    let cable: Vec<_> = rows.iter().filter(|row| row[1].starts_with("Cable")).collect();
    assert_eq!(cable.len(), 1, "{rows:?}");
    assert_eq!(cable[0][1..], ["Cable, Generic 2-core, 2 x 20 AWG", "6", "m", "C1", "", "GC-2"], "length is the longest member");
    assert!(!rows.iter().any(|row| row[1].starts_with("Wire")), "members list no rows of their own: {rows:?}");
}

#[test]
fn wireviz_multicore_cable_lists_one_cable_row() {
    let yaml = "connectors:\n  X1: {pincount: 2}\n  X2: {pincount: 2}\ncables:\n  W1: {type: Generic, gauge: 0.25 mm2, length: 2, wirecount: 2, color_code: DIN, mpn: C-2}\nconnections:\n  - [X1: [1-2], W1: [1-2], X2: [1-2]]\n";
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":yaml})).unwrap();
    let rows = bom_rows(&mut s, "Lead");
    assert_eq!(rows[0][1..], ["Cable, Generic, 2 x 0.25 mm²", "2", "m", "W1", "", "C-2"], "{rows:?}");
    assert_eq!(rows.len(), 2, "{rows:?}");
}

#[test]
fn group_pair_requires_two_wires() {
    let mut s = cable();
    refused(apply(&mut s, GROUP, json!({"kind":"pair","members":["W1","W2","W3"]})), "harness.pair_needs_two");
    refused(apply(&mut s, GROUP, json!({"kind":"pair","members":["W1","X1"]})), "harness.unknown_item");
}

#[test]
fn pair_reports_twist_rate() {
    let mut s = cable();
    let reply = apply(&mut s, GROUP, json!({"kind":"pair","members":["W1","W2"],"twist_per_m":33})).unwrap();
    assert_eq!(reply["group"]["designator"], "P1");
    let group = &inspected(&mut s)["groups"][0];
    assert_eq!(group["kind"], json!({"pair":{"twist_per_m":33}}));
    assert_eq!(group["members"].as_array().unwrap().len(), 2);
}

#[test]
fn shield_with_drain_wire_terminates_on_cavity() {
    let mut s = cable();
    apply(&mut s, GROUP, json!({"kind":"cable","members":["W1","W2"]})).unwrap();
    let reply = apply(&mut s, GROUP, json!({"kind":"shield","members":["C1"],"drain":"W3","termination":"X1:8"})).unwrap();
    assert_eq!(reply["group"]["designator"], "SH1");
    let harness = stored(&s);
    let (cable, shield) = (&harness.groups[0], &harness.groups[1]);
    let w3 = harness.wire("W3").unwrap().id;
    let x1 = harness.plug("X1").unwrap().id;
    assert_eq!(shield.members, [cable.id]);
    assert_eq!(shield.kind, GroupKind::Shield { drain: Some(w3), termination: End::Cavity { plug: x1, cavity: "8".into() } });
    let group = &inspected(&mut s)["groups"][1];
    assert_eq!(group["kind"]["shield"]["termination"], json!({"cavity":{"plug":x1,"cavity":"8"}}));
    let rows = bom_rows(&mut s, "Cable A");
    assert!(rows.iter().any(|row| row[1] == "Cable, 2 x 20 AWG shielded"), "{rows:?}");
}

#[test]
fn wire_in_two_cables_refuses() {
    let mut s = cable();
    apply(&mut s, GROUP, json!({"kind":"cable","members":["W1","W2"]})).unwrap();
    refused(apply(&mut s, GROUP, json!({"kind":"cable","members":["W2","W3"]})), "harness.already_grouped");
    apply(&mut s, GROUP, json!({"kind":"pair","members":["W1","W2"]})).unwrap();
    refused(apply(&mut s, GROUP, json!({"kind":"pair","members":["W1","W3"]})), "harness.already_grouped");
}

#[test]
fn add_splice_joins_wires() {
    let mut s = cable();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:4","to":"open","gauge":20,"color":"BU"})).unwrap();
    let reply = apply(&mut s, ADD_SPLICE, json!({"wires":["W3","W4"]})).unwrap();
    assert_eq!(reply["splice"]["designator"], "S1");
    let harness = stored(&s);
    let splice = harness.splices[0].id;
    for name in ["W3", "W4"] {
        assert_eq!(harness.wire(name).unwrap().to, End::Splice { splice }, "{name} joins at its open end");
    }
    apply(&mut s, ADD_WIRE, json!({"from":"S1","to":"X1:5","gauge":20})).unwrap();
    assert_eq!(stored(&s).wire("W5").unwrap().from, End::Splice { splice });
}

#[test]
fn splice_needs_two_wires() {
    let mut s = cable();
    refused(apply(&mut s, ADD_SPLICE, json!({"wires":["W3"]})), "harness.splice_needs_two");
    refused(apply(&mut s, ADD_SPLICE, json!({"wires":["W3","W3"]})), "harness.splice_needs_two");
}

#[test]
fn spare_wire_has_open_end() {
    let mut s = cable();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:5","to":"open","gauge":20,"spare":true})).unwrap();
    let wire = stored(&s).wire("W4").unwrap().clone();
    assert!(wire.spare);
    assert_eq!(wire.to, End::Open);
}

#[test]
fn set_cavity_plugged_marks_empty_cavity() {
    let mut s = cable();
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"6","plugged":true})).unwrap();
    assert!(stored(&s).plug("X1").unwrap().cavity(Some("6")).unwrap().plugged);
    let rows = bom_rows(&mut s, "Cable A");
    assert!(!rows.iter().any(|row| row[1].contains("Cavity plug")), "a housing with no cavity plug part lists none: {rows:?}");
    let housing = json!({"library":"harness-basics","id":"housing-sealed-4","revision":1});
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":4,"part":housing})).unwrap();
    apply(&mut s, SET_CAVITY, json!({"plug":"X2","cavity":"3","plugged":true})).unwrap();
    apply(&mut s, SET_CAVITY, json!({"plug":"X2","cavity":"4","plugged":true})).unwrap();
    let rows = bom_rows(&mut s, "Cable A");
    let row = rows.iter().find(|row| row[1] == "Cavity plug, generic sealed").unwrap_or_else(|| panic!("{rows:?}"));
    assert_eq!(row[2..5], ["2", "pcs", "X2"]);
    apply(&mut s, SET_CAVITY, json!({"plug":"X2","cavity":"4","plugged":false})).unwrap();
    assert_eq!(bom_rows(&mut s, "Cable A").iter().find(|row| row[1] == "Cavity plug, generic sealed").unwrap()[2], "1");
}

#[test]
fn set_cavity_contact_lists_in_bom() {
    let mut s = cable();
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"1","contact":{"description":"Socket contact","mpn":"SC-1"}})).unwrap();
    let rows = bom_rows(&mut s, "Cable A");
    assert!(rows.iter().any(|row| row[1..] == ["Socket contact", "1", "pcs", "X1", "", "SC-1"]), "{rows:?}");
    refused(apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"99","plugged":true})), "harness.unknown_cavity");
}

#[test]
fn plugged_cavity_with_wire_refuses() {
    let mut s = cable();
    refused(apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"1","plugged":true})), "harness.cavity_in_use");
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"7","plugged":true})).unwrap();
    refused(apply(&mut s, ADD_WIRE, json!({"from":"X1:7","to":"open","gauge":20})), "harness.cavity_in_use");
}

#[test]
fn delete_items_removes_groups_and_splices() {
    let mut s = cable();
    apply(&mut s, GROUP, json!({"kind":"cable","members":["W1","W2"]})).unwrap();
    apply(&mut s, GROUP, json!({"kind":"shield","members":["C1"],"drain":"W3"})).unwrap();
    apply(&mut s, "harness.delete_items", json!({"items":["C1"]})).unwrap();
    let harness = stored(&s);
    assert!(harness.groups.is_empty(), "the shield over a deleted cable goes too: {:?}", harness.groups);
    assert!(harness.wires.iter().all(|wire| wire.group.is_none()));
    // A splice of three wires keeps them apart (a splice of two merges them, see drawing.rs).
    apply(&mut s, ADD_SPLICE, json!({"wires":["W1","W2","W3"]})).unwrap();
    refused(apply(&mut s, "harness.delete_items", json!({"items":["S1"]})), "harness.item_in_use");
    apply(&mut s, "harness.delete_items", json!({"items":["S1","W1","W2","W3"]})).unwrap();
    assert!(stored(&s).splices.is_empty());
}

#[test]
fn every_group_edit_is_one_undo_step() {
    let mut s = cable();
    let edits = [
        (GROUP, json!({"kind":"cable","members":["W1","W2"]})),
        (ADD_SPLICE, json!({"wires":["W2","W3"]})),
        (SET_CAVITY, json!({"plug":"X1","cavity":"8","plugged":true})),
        (ADD_WIRE, json!({"from":"X1:5","to":"open","gauge":20,"spare":true})),
        (SET_ITEM, json!({"item":"W1","fields":{"spare":true}})),
    ];
    for (command, params) in edits {
        let before = stored(&s);
        apply(&mut s, command, params).unwrap();
        assert_ne!(stored(&s), before, "{command} changed the harness");
        apply(&mut s, "edit.undo", json!({})).unwrap();
        assert_eq!(stored(&s), before, "{command} undoes in one step");
    }
}

#[test]
fn lookalike_bom_golden_unchanged() {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    let reply = apply(&mut s, EXPORT, json!({"harness":"Lead","kind":"bom","format":"tsv"})).unwrap();
    assert_eq!(reply["file"]["contents"], GOLDEN);
}

#[test]
fn set_item_edits_a_cable_and_a_splice_in_one_undo_step() {
    let mut s = cable();
    apply(&mut s, GROUP, json!({"kind":"cable","members":["W1","W2"]})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:4","to":"open","gauge":20,"color":"BU"})).unwrap();
    apply(&mut s, ADD_SPLICE, json!({"wires":["W3","W4"]})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"C1","fields":{"designator":"C7","description":"Sensor cable","manufacturer":"Acme","mpn":"SC-2"}}))
        .unwrap();
    let harness = stored(&s);
    let group = harness.group("C7").unwrap();
    assert_eq!((group.item.description.as_str(), group.item.manufacturer.as_str(), group.item.mpn.as_str()), ("Sensor cable", "Acme", "SC-2"));
    assert_eq!(group.members.len(), 2, "the members stay");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(stored(&s).group("C1").is_some_and(|group| group.item.description.is_empty()), "one undo step");
    apply(&mut s, SET_ITEM, json!({"item":"S1","fields":{"designator":"S9","description":"Crimp splice"}})).unwrap();
    assert_eq!(stored(&s).splice("S9").unwrap().item.description, "Crimp splice");
    refused(apply(&mut s, SET_ITEM, json!({"item":"S9","fields":{"color":"BK"}})), "harness.unknown_field");
    refused(apply(&mut s, SET_ITEM, json!({"item":"C1","fields":{"designator":"X1"}})), "harness.designator_in_use");
}
