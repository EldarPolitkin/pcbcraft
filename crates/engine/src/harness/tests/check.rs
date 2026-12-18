//! `harness.check`: every rule has a test that makes it fire, every error rule a test that stays
//! quiet on a sound harness, the look-alike lead has no errors, the check only reads, and its
//! report order is stable.
use crate::{
    CommandError, DELETE_FOOTPRINTS, PLACE_FOOTPRINT, PLACE_SYMBOL, Session,
    harness::commands::{
        ADD_NODE, ADD_PLUG, ADD_SEGMENT, ADD_WIRE, CHECK, CREATE, DRESS, GROUP, IMPORT_WIREVIZ, PLUG_FROM_BOARD, ROUTE_WIRE, SET_CAVITY, SET_ITEM,
    },
    schematic::label_pins::LABEL_PINS,
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");

/// Apply a revision-checked command on harness `Lead` exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | CHECK) {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, "project.new" | "edit.undo" | IMPORT_WIREVIZ | CREATE | PLACE_SYMBOL | PLACE_FOOTPRINT | LABEL_PINS | DELETE_FOOTPRINTS)
        && params.get("harness").is_none()
    {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The findings of `harness.check` on `Lead`.
fn findings(session: &mut Session) -> Vec<Value> {
    apply(session, CHECK, json!({})).unwrap()["findings"].as_array().cloned().unwrap_or_default()
}

/// The findings of one rule.
fn of(session: &mut Session, code: &str) -> Vec<Value> {
    findings(session).into_iter().filter(|finding| finding["code"] == code).collect()
}

/// The look-alike lead: X1 (8 cavities) to ring terminals T1 and T2 by W1 and W2.
fn lookalike() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    s
}

/// The look-alike laid out as a Y: N1 at X1, branch N2, N3 at T1, N4 at T2; segments N1-N2
/// 300 mm, N2-N3 900 mm, N2-N4 5700 mm; both wires 1.5 mm over the insulation and routed.
fn y_lead() -> Session {
    let mut s = lookalike();
    apply(&mut s, ADD_NODE, json!({"position":[0,0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[300_000,0]})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,-300_000],"at":"T1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,300_000],"at":"T2"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N3","length_um":900_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N4","length_um":5_700_000})).unwrap();
    for wire in ["W1", "W2"] {
        apply(&mut s, SET_ITEM, json!({"item":wire,"fields":{"od_um":1_500}})).unwrap();
        apply(&mut s, ROUTE_WIRE, json!({"wire":wire})).unwrap();
    }
    s
}

/// A board project with a 4-pin header J1 whose pads carry the nets A, B, GND and NC, and a
/// harness `Lead` with plugs X1 and X2 both made from J1 (so both are mated to it).
fn board() -> Session {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({"create_board":true})).unwrap();
    apply(&mut s, PLACE_SYMBOL, json!({"definition":"header-4","x_nm":0,"y_nm":0})).unwrap();
    let symbol = s.project().unwrap().symbols()[0].id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4"});
    apply(&mut s, PLACE_FOOTPRINT, json!({"symbol":symbol,"definition":"header-1x04-254","mapping":mapping,"x_nm":0,"y_nm":0})).unwrap();
    let pins: Vec<_> = ["A", "B", "GND", "NC"].iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    apply(&mut s, LABEL_PINS, json!({"symbol":symbol,"pins":pins,"style":"local"})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Lead"})).unwrap();
    apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":"J1"})).unwrap();
    apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":"J1"})).unwrap();
    s
}

/// Replace the stored harness `Lead` with `change(harness)`, as a damaged or hand-edited file would load.
fn tamper(session: &mut Session, change: impl FnOnce(&mut crate::harness::Harness)) {
    let project = session.snapshot().unwrap();
    let mut harness = project.harnesses().next().unwrap().clone();
    change(&mut harness);
    session.open_snapshot(std::sync::Arc::new(project.with_harness(harness)));
}

/// A harness-basics part reference.
fn basics(id: &str) -> Value {
    json!({"library":"harness-basics","id":id,"revision":1})
}

#[test]
fn check_open_end_fires() {
    let mut s = lookalike();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"open","gauge":20})).unwrap();
    let found = of(&mut s, "open_end");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0]["severity"].as_str(), found[0]["designators"][0].as_str()), (Some("error"), Some("W3")));
    assert_eq!(found[0]["location"], "X1:1");
    // A spare may end open.
    apply(&mut s, SET_ITEM, json!({"item":"W3","fields":{"spare":true}})).unwrap();
    assert!(of(&mut s, "open_end").is_empty());
}

#[test]
fn check_open_end_quiet_when_ok() {
    let mut s = lookalike();
    assert!(of(&mut s, "open_end").is_empty());
}

#[test]
fn check_missing_mate_fires() {
    let mut s = board();
    let footprint = s.project().unwrap().board.footprints()[0].id;
    apply(&mut s, DELETE_FOOTPRINTS, json!({"footprints":[format!("footprint-{footprint}")]})).unwrap();
    let found = of(&mut s, "missing_mate");
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0]["designators"], json!(["X1"]));
    assert!(found[0]["message"].as_str().unwrap().contains("J1"), "{}", found[0]);
}

#[test]
fn check_missing_mate_quiet_when_ok() {
    let mut s = board();
    assert!(of(&mut s, "missing_mate").is_empty());
}

#[test]
fn check_pin_map_fires() {
    let mut s = board();
    tamper(&mut s, |harness| {
        if let Some(mate) = harness.plugs[0].mates.as_mut() {
            mate.pin_map.insert("4".into(), "9".into());
        }
    });
    let found = of(&mut s, "pin_map");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["location"], "X1:4");
    assert!(found[0]["message"].as_str().unwrap().contains("pad 9"), "{}", found[0]);
}

#[test]
fn check_pin_map_quiet_when_ok() {
    let mut s = board();
    assert!(of(&mut s, "pin_map").is_empty());
}

#[test]
fn check_duplicate_id_fires() {
    let mut s = lookalike();
    tamper(&mut s, |harness| harness.plugs[1].designator = "X1".into());
    let found = of(&mut s, "duplicate_id");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["items"].as_array().map(Vec::len), Some(2));
    assert_eq!(found[0]["designators"], json!(["X1"]));
}

#[test]
fn check_duplicate_id_quiet_when_ok() {
    let mut s = y_lead();
    assert!(of(&mut s, "duplicate_id").is_empty());
}

#[test]
fn check_net_mismatch_fires() {
    let mut s = board();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:2","gauge":20})).unwrap();
    let found = of(&mut s, "net_mismatch");
    assert_eq!(found.len(), 1, "{found:?}");
    let message = found[0]["message"].as_str().unwrap();
    assert!(message.contains("net A") && message.contains("net B"), "{message}");
}

#[test]
fn check_net_mismatch_quiet_when_ok() {
    let mut s = board();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:1","gauge":20})).unwrap();
    assert!(of(&mut s, "net_mismatch").is_empty());
}

#[test]
fn check_contact_range_fires() {
    let mut s = lookalike();
    // The ring terminal contact takes 0.5-1 mm²; a 22 AWG wire is 0.326 mm².
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"6","contact":{"part":basics("ring-terminal-m4")}})).unwrap();
    assert!(of(&mut s, "contact_range").is_empty(), "20 AWG (0.519 mm²) fits");
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"gauge":22}})).unwrap();
    let found = of(&mut s, "contact_range");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0]["severity"].as_str(), found[0]["location"].as_str()), (Some("warning"), Some("X1:6")));
}

#[test]
fn check_seal_range_fires() {
    let mut s = lookalike();
    // The sealed contact's seal takes wire 1.2-1.6 mm over the insulation.
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"6","contact":{"part":basics("contact-sealed-20")}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"od_um":1_400}})).unwrap();
    assert!(of(&mut s, "seal_range").is_empty());
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"od_um":2_000}})).unwrap();
    let found = of(&mut s, "seal_range");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["location"], "X1:6");
}

#[test]
fn check_covering_fill_fires() {
    let mut s = y_lead();
    // Two 1.5 mm wires make a 2.45 mm bundle: (2.45 / 10)^2 = 0.060 in the 10 mm sleeve, too loose;
    // (2.45 / 2)^2 = 1.501 in a 2 mm tube, does not fit.
    apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"part":basics("sleeve-braid-10"),"start_um":0,"end_um":300_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"description":"Tube 2 mm","inner_d_um":2_000,"start_um":0,"end_um":100_000}})).unwrap();
    let found = of(&mut s, "covering_fill");
    assert_eq!(found.len(), 2, "{found:?}");
    let messages: Vec<&str> = found.iter().filter_map(|finding| finding["message"].as_str()).collect();
    assert!(messages.iter().any(|message| message.contains("1.501")), "{messages:?}");
    assert!(messages.iter().any(|message| message.contains("0.060")), "{messages:?}");
    assert!(found.iter().all(|finding| finding["location"] == "N1-N2"));
}

#[test]
fn check_clip_size_fires() {
    let mut s = y_lead();
    // The fir-tree clip holds 8-12 mm; the N1-N2 bundle is 2.45 mm.
    apply(&mut s, DRESS, json!({"segment":"N1-N2","clip":{"part":basics("clip-fir-tree-8-12"),"at_um":150_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","clip":{"at_um":200_000,"bundle_min_um":2_000,"bundle_max_um":3_000}})).unwrap();
    let found = of(&mut s, "clip_size");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["designators"], json!(["K1", "N1-N2"]));
}

#[test]
fn check_empty_cavity_fires() {
    let mut s = lookalike();
    assert!(of(&mut s, "empty_cavity").is_empty(), "the look-alike housing is not sealed");
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":4,"part":basics("housing-sealed-4")})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X2:1","to":"X1:1","gauge":20})).unwrap();
    apply(&mut s, SET_CAVITY, json!({"plug":"X2","cavity":"2","plugged":true})).unwrap();
    let found = of(&mut s, "empty_cavity");
    let locations: Vec<&str> = found.iter().filter_map(|finding| finding["location"].as_str()).collect();
    assert_eq!(locations, ["X2:3", "X2:4"]);
}

#[test]
fn check_pair_split_fires() {
    let mut s = y_lead();
    apply(&mut s, GROUP, json!({"kind":"pair","members":["W1","W2"]})).unwrap();
    let found = of(&mut s, "pair_split");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["severity"], "info");
    assert_eq!(found[0]["designators"][0], "P1");
}

#[test]
fn check_bend_radius_fires() {
    let mut s = y_lead();
    // The sleeve bends no tighter than 30 mm. At N2 the N2-N4 and N2-N3 directions turn by
    // 126.9°; a 40 mm N2-N3 leaves room for a 40 / tan(63.4°) = 20 mm radius only.
    apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"part":basics("sleeve-braid-10"),"start_um":0,"end_um":1_000_000}})).unwrap();
    assert!(of(&mut s, "bend_radius").is_empty(), "900 mm leaves room for a 450 mm radius");
    apply(&mut s, SET_ITEM, json!({"item":"N2-N3","fields":{"length_um":40_000}})).unwrap();
    let found = of(&mut s, "bend_radius");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["location"], "N2");
    assert!(found[0]["message"].as_str().unwrap().contains("20 mm"), "{}", found[0]);
}

#[test]
fn check_unknown_color_fires() {
    let mut s = lookalike();
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"color":"BLE"}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"W2","fields":{"color":"GN","stripe":"YEL"}})).unwrap();
    let found = of(&mut s, "unknown_color");
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!((found[0]["severity"].as_str(), found[0]["location"].as_str()), (Some("warning"), Some("W1")));
    assert!(found[0]["message"].as_str().unwrap().contains("BLE"), "{}", found[0]);
    assert!(found[1]["message"].as_str().unwrap().contains("YEL"), "{}", found[1]);
}

#[test]
fn check_unknown_color_quiet_when_ok() {
    let mut s = lookalike();
    // Codes and names in any case, a two-colour code and no colour at all are fine.
    for (wire, color) in [("W1", "gn/ye"), ("W2", "Blue")] {
        apply(&mut s, SET_ITEM, json!({"item":wire,"fields":{"color":color}})).unwrap();
    }
    assert!(of(&mut s, "unknown_color").is_empty());
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"color":""}})).unwrap();
    assert!(of(&mut s, "unknown_color").is_empty());
}

#[test]
fn check_lookalike_has_no_errors() {
    for mut s in [lookalike(), y_lead()] {
        let reply = apply(&mut s, CHECK, json!({})).unwrap();
        assert_eq!(reply["counts"]["error"], 0, "{reply}");
        assert_eq!(reply["rules"], 14);
    }
}

#[test]
fn check_is_read_only() {
    let mut s = lookalike();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"open","gauge":20})).unwrap();
    let (revision, before) = (s.revision(), s.snapshot().unwrap().harnesses().next().cloned());
    let reply = apply(&mut s, CHECK, json!({})).unwrap();
    assert_eq!(reply["revision"], json!(revision));
    assert_eq!(s.revision(), revision);
    assert_eq!(s.snapshot().unwrap().harnesses().next().cloned(), before);
    assert!(crate::session_scope::is_read_command(CHECK));
}

#[test]
fn check_report_order_is_stable() {
    let mut s = y_lead();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"open","gauge":20})).unwrap();
    apply(&mut s, GROUP, json!({"kind":"pair","members":["W1","W2"]})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"part":basics("sleeve-braid-10"),"start_um":0,"end_um":300_000}})).unwrap();
    let first = findings(&mut s);
    let severities: Vec<&str> = first.iter().filter_map(|finding| finding["severity"].as_str()).collect();
    assert_eq!(severities, ["error", "warning", "info"], "{first:?}");
    assert_eq!(first, findings(&mut s));
}

#[test]
fn mcp_doc_names_the_rule_count() {
    let doc = include_str!("../../../../../docs/mcp.md");
    let rules = crate::harness::check::RULES;
    assert!(doc.contains(&format!("`harness.check` runs the {rules} harness rules")), "docs/mcp.md must name the {rules} rules harness.check runs");
}
