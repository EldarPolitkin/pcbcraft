//! Several wires on one cavity (a double crimp, a jumper, a daisy chain): a plug pin connects to
//! several plugs with no splice. Every command that ends a wire adds it to a cavity that holds
//! one, the nets merge there, the outputs list every wire, and the check warns past the terminal.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_PLUG, ADD_VARIANT, ADD_WIRE, CHECK, CREATE, EXPORT, INSPECT, MOVE_CONNECTIONS, SET_CAVITY, SET_ITEM, SET_VARIANT},
        library::component_documents,
    },
    library::sources::LOAD,
};
use serde_json::{Value, json};

/// Apply a command on harness `Lead` exactly as GUI and MCP callers do; edits are revision checked.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | LOAD | EXPORT | CHECK | INSPECT) {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, "project.new" | "edit.undo" | LOAD | CREATE) {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// Harness `Lead` with three 3-way connectors X1, X2 and X3 and no wire.
fn three_plugs() -> Session {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Lead"})).unwrap();
    for _ in 0..3 {
        apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":3})).unwrap();
    }
    s
}

/// Add a 20 AWG wire and return its designator.
fn wire(session: &mut Session, from: &str, to: &str) -> String {
    apply(session, ADD_WIRE, json!({"from":from,"to":to,"gauge":20})).unwrap()["wire"]["designator"].as_str().unwrap().to_owned()
}

/// The designators of the wires that end on `endpoint`, as `variant` (or the full harness) reads it.
fn on(session: &mut Session, endpoint: &str, variant: Option<&str>) -> Vec<String> {
    let harness = apply(session, INSPECT, json!({"variant":variant})).unwrap()["harness"].clone();
    let (plug, cavity) = endpoint.split_once(':').unwrap();
    let id = harness["plugs"].as_array().unwrap().iter().find(|item| item["designator"] == plug).unwrap()["id"].clone();
    let here = |end: &Value| end["cavity"]["plug"] == id && end["cavity"]["cavity"] == cavity;
    let wires = harness["wires"].as_array().unwrap().iter().filter(|wire| here(&wire["from"]) || here(&wire["to"]));
    wires.map(|wire| wire["designator"].as_str().unwrap().to_owned()).collect()
}

/// The text of one `harness.export` table.
fn export(session: &mut Session, kind: &str) -> String {
    apply(session, EXPORT, json!({"kind":kind,"format":"csv"})).unwrap()["file"]["contents"].as_str().unwrap().to_owned()
}

/// The `harness.check` findings of one rule, of `variant` when given.
fn of(session: &mut Session, code: &str, variant: Option<&str>) -> Vec<Value> {
    let findings = apply(session, CHECK, json!({"variant":variant})).unwrap()["findings"].as_array().cloned().unwrap_or_default();
    findings.into_iter().filter(|finding| finding["code"] == code).collect()
}

#[test]
fn two_and_three_wires_end_on_one_cavity_one_undo_step_each() {
    let mut s = three_plugs();
    assert_eq!(wire(&mut s, "X1:1", "X2:1"), "W1");
    let before = s.revision();
    // The second and the third wire on X1:1: no splice, one revision each.
    assert_eq!(wire(&mut s, "X1:1", "X3:1"), "W2");
    assert_eq!(s.revision(), before + 1);
    assert_eq!(on(&mut s, "X1:1", None), ["W1", "W2"]);
    assert_eq!(wire(&mut s, "X3:3", "X1:1"), "W3");
    assert_eq!(on(&mut s, "X1:1", None), ["W1", "W2", "W3"]);
    assert_eq!(wire(&mut s, "X2:1", "X3:2"), "W4");
    assert_eq!(apply(&mut s, INSPECT, json!({})).unwrap()["harness"]["splices"].as_array().map_or(0, Vec::len), 0, "no splice");
    // One undo step takes one wire back.
    apply(&mut s, "edit.undo", json!({})).unwrap();
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(on(&mut s, "X1:1", None), ["W1", "W2"]);
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(on(&mut s, "X1:1", None), ["W1"]);
    // A wire still needs two different ends, and a cavity plug still seals its cavity.
    assert!(apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X1:1","gauge":20})).unwrap_err().to_string().contains("harness.same_cavity"));
    apply(&mut s, SET_CAVITY, json!({"plug":"X3","cavity":"3","plugged":true})).unwrap();
    assert!(apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X3:3","gauge":20})).unwrap_err().to_string().contains("harness.cavity_in_use"));
}

#[test]
fn wires_on_one_cavity_are_one_net_in_every_output() {
    let mut s = three_plugs();
    for (from, to) in [("X1:1", "X2:1"), ("X1:1", "X3:1"), ("X2:1", "X3:2")] {
        wire(&mut s, from, to);
    }
    wire(&mut s, "X1:3", "X2:3");
    // One net holds the four cavities; the other wire keeps its own.
    let netlist = export(&mut s, "test_netlist");
    for endpoint in ["X1:1", "X2:1", "X3:1", "X3:2"] {
        assert!(netlist.contains(&format!("W1,{endpoint}")), "{endpoint} is on the net of W1:\n{netlist}");
    }
    assert!(netlist.contains("W4,X1:3") && netlist.contains("W4,X2:3"), "{netlist}");
    // The loading table has one row per wire of a cavity, and the wire and cut lists keep every wire.
    let loading = export(&mut s, "loading_tables");
    assert!(loading.contains("X1,1,,W1,") && loading.contains("X1,1,,W2,"), "{loading}");
    assert!(loading.contains("X2,1,,W1,") && loading.contains("X2,1,,W3,"), "{loading}");
    for kind in ["wire_list", "cut_list"] {
        let list = export(&mut s, kind);
        assert!(["W1", "W2", "W3", "W4"].iter().all(|name| list.contains(name)), "{kind}:\n{list}");
    }
    // `harness.inspect` says how many wires each shared cavity holds.
    let reply = apply(&mut s, INSPECT, json!({})).unwrap();
    let shared: Vec<(String, u64)> = reply["shared_cavities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["endpoint"].as_str().unwrap().to_owned(), item["wires"].as_array().unwrap().len() as u64))
        .collect();
    assert_eq!(shared, [("X1:1".to_owned(), 2), ("X2:1".to_owned(), 2)]);
}

#[test]
fn set_item_and_move_connections_add_to_a_cavity_that_holds_a_wire() {
    let mut s = three_plugs();
    for (from, to) in [("X1:1", "X2:1"), ("X1:2", "X3:1"), ("X1:3", "X3:3")] {
        wire(&mut s, from, to);
    }
    let before = s.revision();
    apply(&mut s, SET_ITEM, json!({"item":"W2","fields":{"from":"X1:1"}})).unwrap();
    assert_eq!((s.revision(), on(&mut s, "X1:1", None)), (before + 1, vec!["W1".to_owned(), "W2".to_owned()]));
    // Every wire end on X1:3 joins the two on X1:1.
    apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:3","to":"X1:1"})).unwrap();
    assert_eq!(on(&mut s, "X1:1", None), ["W1", "W2", "W3"]);
    // And every end on X1:1 moves on together.
    apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:1","to":"X1:2"})).unwrap();
    assert_eq!((on(&mut s, "X1:1", None).len(), on(&mut s, "X1:2", None).len()), (0, 3));
    for count in [3, 2, 1] {
        apply(&mut s, "edit.undo", json!({})).unwrap();
        assert_eq!(on(&mut s, "X1:1", None).len(), [1, 2, 3][count - 1], "one undo step each");
    }
}

#[test]
fn a_variant_omits_or_moves_one_wire_of_a_shared_cavity() {
    let mut s = three_plugs();
    for (from, to) in [("X1:1", "X2:1"), ("X1:1", "X3:1"), ("X1:2", "X3:2")] {
        wire(&mut s, from, to);
    }
    // A variant with no W2 has one wire on X1:1.
    apply(&mut s, ADD_VARIANT, json!({"name":"Short","omit":["W2"]})).unwrap();
    assert_eq!((on(&mut s, "X1:1", Some("Short")), on(&mut s, "X1:1", None)), (vec!["W1".to_owned()], vec!["W1".to_owned(), "W2".to_owned()]));
    // A wire end moved in the variant may join a cavity that holds a wire there; the full harness keeps its own.
    let before = s.revision();
    apply(&mut s, SET_ITEM, json!({"item":"W3","fields":{"from":"X1:1"},"variant":"Short"})).unwrap();
    assert_eq!(s.revision(), before + 1);
    assert_eq!(on(&mut s, "X1:1", Some("Short")), ["W1", "W3"]);
    assert_eq!(on(&mut s, "X1:1", None), ["W1", "W2"]);
    // Taking W2 back puts three wires on X1:1 in the variant: settle lets it, the check warns there only.
    apply(&mut s, SET_VARIANT, json!({"variant":"Short","omit":[]})).unwrap();
    assert_eq!(on(&mut s, "X1:1", Some("Short")), ["W1", "W2", "W3"]);
    assert_eq!((of(&mut s, "cavity_wires", Some("Short")).len(), of(&mut s, "cavity_wires", None).len()), (1, 0));
    // An edit of the full harness onto a cavity a variant uses is not refused either.
    wire(&mut s, "X1:1", "X2:3");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(on(&mut s, "X1:1", Some("Short")), ["W1", "W3"], "one undo step each");
    // A cavity plug still cannot seal a cavity a variant ends a wire on.
    apply(&mut s, SET_ITEM, json!({"item":"W3","fields":{"from":"X2:2"},"variant":"Short"})).unwrap();
    assert!(apply(&mut s, SET_CAVITY, json!({"plug":"X2","cavity":"2","plugged":true})).unwrap_err().to_string().contains("harness.cavity_in_use"));
}

#[test]
fn the_check_warns_past_what_the_terminal_takes() {
    let mut s = three_plugs();
    let mut documents: serde_json::Map<String, Value> = [("single", json!(1)), ("triple", json!(3)), ("plain", Value::Null)]
        .into_iter()
        .flat_map(|(id, max)| {
            let form = json!({"kind":"contact","name":id,"cross_section_min_milli":200,"cross_section_max_milli":1000,"max_wires":max});
            component_documents("mine", id, 1, &form).unwrap()
        })
        .map(|(path, text)| (path, json!(text)))
        .collect();
    documents.insert("library.json".into(), json!(json!({"format":"pcbcraft-library/1","id":"mine","name":"Mine","license":"MIT"}).to_string()));
    s.execute(LOAD, &json!({"source":"mine","documents":documents})).unwrap();
    let contact = |s: &mut Session, cavity: &str, id: &str| {
        let part = json!({"part":{"library":"mine","id":id,"revision":1}});
        apply(s, SET_CAVITY, json!({"plug":"X1","cavity":cavity,"contact":part})).unwrap();
    };
    // Two wires with no terminal known: quiet. A third: one warning that names the cavity and the wires.
    wire(&mut s, "X1:1", "X2:1");
    wire(&mut s, "X1:1", "X3:1");
    assert!(of(&mut s, "cavity_wires", None).is_empty());
    wire(&mut s, "X1:1", "X2:2");
    let found = of(&mut s, "cavity_wires", None);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0]["severity"].as_str(), found[0]["location"].as_str()), (Some("warning"), Some("X1:1")));
    assert_eq!(found[0]["designators"], json!(["W1", "W2", "W3", "X1"]));
    assert_eq!(found[0]["message"], "X1:1 holds 3 wires (W1, W2, W3); with no terminal limit known, more than 2 is unusual.");
    // A terminal that states its limit decides: three fit `triple`, and two are one too many for `single`.
    contact(&mut s, "1", "triple");
    assert!(of(&mut s, "cavity_wires", None).is_empty());
    wire(&mut s, "X1:2", "X2:3");
    wire(&mut s, "X1:2", "X3:2");
    contact(&mut s, "2", "single");
    let found = of(&mut s, "cavity_wires", None);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["message"], "X1:2 holds 2 wires (W4, W5); its terminal takes 1.");
    // The wires of one cavity are crimped together: 3 x 20 AWG (1.554 mm2) is over the 0.2-1 mm2 of the terminal.
    let range = of(&mut s, "contact_range", None);
    assert_eq!(range.len(), 2, "{range:?}");
    assert_eq!(range[0]["message"], "X1:1 holds W1, W2, W3: 1.554 mm² together; its contact takes 0.2 mm² to 1 mm². The contact is set by hand.");
    assert_eq!(range[1]["location"], "X1:2");
    // One wire alone is still checked as before.
    wire(&mut s, "X1:3", "X3:3");
    contact(&mut s, "3", "plain");
    assert_eq!(of(&mut s, "contact_range", None).len(), 2);
    apply(&mut s, SET_ITEM, json!({"item":"W6","fields":{"gauge":30}})).unwrap();
    assert_eq!(of(&mut s, "contact_range", None).len(), 3);
}
