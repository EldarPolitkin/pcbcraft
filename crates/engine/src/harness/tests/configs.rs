//! Part configurations: a housing part's named accessory lists load contacts, seals and cavity
//! plugs per cavity by ordered rules, the BOM counts them, a hand override wins and the check
//! finds one out of range, and `harness.cavity_loads` reads it all with the part's drawing.
use crate::{
    CommandError, Session,
    harness::commands::{ADD_PLUG, ADD_WIRE, BOM, CAVITY_LOADS, CHECK, CREATE, SET_CAVITY, SET_ITEM},
};
use serde_json::{Value, json};

/// Apply a command on harness `Lead`; edits carry the current revision.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, BOM | CHECK | CAVITY_LOADS | "edit.undo") {
        params["expected_revision"] = json!(session.revision());
    }
    if command != "edit.undo" && command != CREATE {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// A harness-basics part reference.
fn basics(id: &str) -> Value {
    json!({"library":"harness-basics","id":id,"revision":1})
}

/// X1: the sealed 4-cavity housing in its `Sealed` configuration; X1:1 carries a 20 AWG wire and
/// X1:2 a 24 AWG wire to a plain X2; X1:3 and X1:4 stay empty.
fn sealed() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Lead"})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","designator":"X1","cavities":4,"part":basics("housing-sealed-4")})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","designator":"X2","cavities":4})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:1","gauge":20,"color":"RD"})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:2","to":"X2:2","gauge":24,"color":"BU"})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"config":"Sealed"}})).unwrap();
    s
}

/// X1's cavities as `harness.cavity_loads` reads them.
fn x1(s: &mut Session) -> Value {
    let reply = apply(s, CAVITY_LOADS, json!({"plug":"X1"})).unwrap();
    reply["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "X1").unwrap().clone()
}

/// The loads of cavity `name` as `kind:part-or-description:auto|hand`.
fn loads(plug: &Value, name: &str) -> Vec<String> {
    let cavity = plug["cavities"].as_array().unwrap().iter().find(|cavity| cavity["cavity"] == name).unwrap();
    cavity["loads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|load| {
            let what = load["item"]["part"]["id"].as_str().or(load["item"]["description"].as_str()).unwrap_or_default();
            format!("{}:{}:{}", load["kind"].as_str().unwrap(), what, if load["auto"] == true { "auto" } else { "hand" })
        })
        .collect()
}

/// The BOM rows of `Lead`.
fn rows(s: &mut Session) -> Vec<Vec<String>> {
    serde_json::from_value(apply(s, BOM, json!({})).unwrap()["rows"].clone()).unwrap()
}

/// The quantity of the row whose description is `description`.
#[track_caller]
fn qty(rows: &[Vec<String>], description: &str) -> String {
    rows.iter().find(|row| row[1] == description).unwrap_or_else(|| panic!("no {description} row in {rows:?}"))[2].clone()
}

#[test]
fn configured_housing_loads_two_contacts_and_two_plugs() {
    let mut s = sealed();
    let plug = x1(&mut s);
    assert_eq!(plug["config"], "Sealed");
    assert_eq!(plug["configurations"], json!(["Sealed", "Sealed with boot"]));
    assert_eq!(loads(&plug, "1"), ["contact:contact-sealed-20:auto", "seal:Single-wire seal, wire 1.35-2 mm:auto"]);
    assert_eq!(loads(&plug, "2"), ["contact:contact-sealed-24:auto", "seal:Single-wire seal, wire 0.9-1.35 mm:auto"]);
    assert_eq!(loads(&plug, "3"), ["plug:Cavity plug, generic sealed:auto"]);
    assert_eq!(loads(&plug, "4"), ["plug:Cavity plug, generic sealed:auto"]);
    assert_eq!(plug["accessories"].as_array().unwrap().len(), 1, "the lock");
    let rows = rows(&mut s);
    assert_eq!(qty(&rows, "Generic crimp contact with a single-wire seal, 0.5-1 mm2, wire 1.2-1.6 mm"), "1");
    assert_eq!(qty(&rows, "Generic crimp contact with a single-wire seal, 0.12-0.35 mm2, wire 0.9-1.35 mm"), "1");
    assert_eq!(qty(&rows, "Cavity plug, generic sealed"), "2");
    assert_eq!(qty(&rows, "Secondary lock, generic sealed 4-way"), "1");
    assert_eq!(qty(&rows, "Single-wire seal, wire 1.35-2 mm"), "1");
    assert_eq!(qty(&rows, "Single-wire seal, wire 0.9-1.35 mm"), "1");
    assert!(apply(&mut s, CHECK, json!({})).unwrap()["findings"].as_array().unwrap().iter().all(|f| f["code"] != "contact_range"));
}

#[test]
fn another_configuration_adds_its_accessories_and_undo_restores() {
    let mut s = sealed();
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"config":"Sealed with boot"}})).unwrap();
    assert_eq!(qty(&rows(&mut s), "Rear boot, generic 4-way"), "1");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(rows(&mut s).iter().all(|row| row[1] != "Rear boot, generic 4-way"), "one undo step");
    // No configuration: no loads, no accessories.
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"config":null}})).unwrap();
    let plug = x1(&mut s);
    assert!(loads(&plug, "1").is_empty() && loads(&plug, "3").is_empty(), "{plug}");
}

#[test]
fn unknown_configuration_is_refused() {
    let mut s = sealed();
    match apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"config":"Gold"}})) {
        Err(CommandError::InvalidParams(message)) => assert!(message.starts_with("harness.unknown_config"), "{message}"),
        other => panic!("expected harness.unknown_config, got {other:?}"),
    }
    // A plug whose part has no configurations takes none.
    match apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"config":"Sealed"}})) {
        Err(CommandError::InvalidParams(message)) => assert!(message.starts_with("harness.unknown_config"), "{message}"),
        other => panic!("expected harness.unknown_config, got {other:?}"),
    }
}

#[test]
fn hand_override_wins_and_check_finds_it_out_of_range() {
    let mut s = sealed();
    let revision = s.revision();
    apply(&mut s, CAVITY_LOADS, json!({})).unwrap();
    assert_eq!(s.revision(), revision, "cavity_loads only reads");
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"2","contact":{"part":basics("contact-sealed-20")}})).unwrap();
    assert_eq!(loads(&x1(&mut s), "2")[0], "contact:contact-sealed-20:hand");
    let rows = rows(&mut s);
    assert_eq!(qty(&rows, "Generic crimp contact with a single-wire seal, 0.5-1 mm2, wire 1.2-1.6 mm"), "2");
    assert!(rows.iter().all(|row| !row[1].contains("0.12-0.35")), "the override replaces the automatic contact");
    let found: Vec<Value> =
        apply(&mut s, CHECK, json!({})).unwrap()["findings"].as_array().unwrap().iter().filter(|f| f["code"] == "contact_range").cloned().collect();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["location"], "X1:2");
    assert!(found[0]["message"].as_str().unwrap().contains("set by hand"), "{}", found[0]["message"]);
}

#[test]
fn cavity_loads_carries_the_part_drawing() {
    let mut s = sealed();
    let plug = x1(&mut s);
    let drawing = &plug["drawing"];
    assert_eq!(drawing["cavities"].as_array().unwrap().len(), 4, "{drawing}");
    assert!(drawing["outline_um"].as_array().unwrap().len() >= 4, "{drawing}");
    // A wired cavity names its wire and colour, for the pinout.
    let first = &plug["cavities"][0];
    assert_eq!((first["wire"].as_str(), first["color"].as_str()), (Some("W1"), Some("RD")));
    assert_eq!(plug["source"], "part");
    // X2 has no part: its face is a grid of its own cavities.
    let reply = apply(&mut s, CAVITY_LOADS, json!({})).unwrap();
    let x2 = reply["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "X2").unwrap().clone();
    assert_eq!(x2["source"], "grid", "{x2}");
}

#[test]
fn every_bundled_harness_part_sidecar_reads() {
    let parts = crate::harness::config::bundled();
    assert!(!parts.is_empty());
    for part in parts {
        assert!(!part.configurations.is_empty() || part.drawing.is_some(), "{part:?}");
    }
}
