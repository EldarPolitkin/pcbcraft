//! Dressing a harness layout: coverings over a segment range, clips at a point, labels on wires,
//! plugs and segments, the bundle diameter of each segment and each covering's fill, and the BOM
//! rows they add. Each `harness.dress` call is one undo step.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_NODE, ADD_SEGMENT, BOM, DELETE_ITEMS, DRESS, IMPORT_WIREVIZ, INSPECT, ROUTE_WIRE, SET_ITEM},
        model::LabelOn,
    },
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");

/// Apply a revision-checked command on harness `Lead` exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | INSPECT | BOM) {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, "project.new" | "edit.undo" | IMPORT_WIREVIZ) && params.get("harness").is_none() {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The refusal message, which starts with its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) {
    let error = result.unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with(reason)), "expected {reason}, got {error:?}");
}

/// The look-alike lead laid out as a Y: N1 at X1, branch N2, N3 at T1, N4 at T2; segments
/// N1-N2 300 mm, N2-N3 900 mm, N2-N4 5700 mm. Both wires are 1.5 mm over the insulation.
fn y_lead() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[0,0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[300_000,0]})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,-300_000],"at":"T1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,300_000],"at":"T2"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N3","length_um":900_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N4","length_um":5_700_000})).unwrap();
    for wire in ["W1", "W2"] {
        apply(&mut s, SET_ITEM, json!({"item":wire,"fields":{"od_um":1_500}})).unwrap();
    }
    s
}

/// The stored harness `Lead`.
fn stored(session: &Session) -> crate::harness::Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

/// The `harness.inspect` fit row of segment `name`.
fn fit(session: &mut Session, name: &str) -> Value {
    let reply = apply(session, INSPECT, json!({})).unwrap();
    reply["segments"].as_array().unwrap().iter().find(|row| row["segment"] == name).cloned().unwrap_or_else(|| panic!("no {name} in {reply}"))
}

/// The generic braided sleeve of the bundled harness-basics library.
fn sleeve() -> Value {
    json!({"library":"harness-basics","id":"sleeve-braid-10","revision":1})
}

#[test]
fn dress_covering_on_segment_range() {
    let mut s = y_lead();
    let reply = apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"part":sleeve(),"start_um":0,"end_um":5_700_000}})).unwrap();
    assert_eq!(reply["covering"]["designator"], "N2-N4");
    let harness = stored(&s);
    let segment = harness.segment("N2-N4").unwrap();
    let covering = &segment.coverings[0];
    assert_eq!((covering.start_um, covering.end_um), (0, 5_700_000));
    // The sleeve part gives the description, the inner diameter and the wall.
    assert_eq!((covering.item.description.as_str(), covering.inner_d_um, covering.wall_um), ("Braided sleeve, 10 mm", 10_000, 500));
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(stored(&s).segment("N2-N4").unwrap().coverings.is_empty(), "one covering is one undo step");
}

#[test]
fn dress_covering_refuses_range_outside_segment() {
    let mut s = y_lead();
    refused(
        apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"part":sleeve(),"start_um":0,"end_um":300_001}})),
        "harness.range_outside_segment",
    );
    refused(
        apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"part":sleeve(),"start_um":200_000,"end_um":100_000}})),
        "harness.range_outside_segment",
    );
    refused(apply(&mut s, DRESS, json!({"segment":"N1-N2","clip":{"at_um":400_000}})), "harness.range_outside_segment");
    // Exactly one of covering, clip or label per call.
    let both = json!({"segment":"N1-N2","clip":{"at_um":1},"label":{"text":"A"}});
    assert!(matches!(apply(&mut s, DRESS, both), Err(CommandError::InvalidParams(_))));
}

#[test]
fn dress_clip_at_position() {
    let mut s = y_lead();
    let part = json!({"library":"harness-basics","id":"clip-fir-tree-8-12","revision":1});
    let reply = apply(&mut s, DRESS, json!({"segment":"N2-N4","clip":{"part":part,"at_um":2_000_000}})).unwrap();
    assert_eq!(reply["clip"]["designator"], "K1");
    let harness = stored(&s);
    let clip = &harness.clips[0];
    assert_eq!((clip.designator.as_str(), clip.segment, clip.at_um), ("K1", harness.segment("N2-N4").unwrap().id, 2_000_000));
    assert_eq!(clip.bundle_range_um, [8_000, 12_000], "the clip part gives its bundle range");
    // Clips share the designator space and delete like any item.
    apply(&mut s, DELETE_ITEMS, json!({"items":["K1"]})).unwrap();
    assert!(stored(&s).clips.is_empty());
}

#[test]
fn dress_label_on_wire_and_segment() {
    let mut s = y_lead();
    apply(&mut s, DRESS, json!({"label":{"text":"SIG+","on":"W1"}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","label":{"text":"ANT","at_um":150_000}})).unwrap();
    let harness = stored(&s);
    let (w1, n1n2) = (harness.wire("W1").unwrap().id, harness.segment("N1-N2").unwrap().id);
    let labels: Vec<_> = harness.labels.iter().map(|label| (label.designator.as_str(), label.text.as_str(), label.on)).collect();
    assert_eq!(labels, [("L1", "SIG+", LabelOn::Wire(w1)), ("L2", "ANT", LabelOn::Segment(n1n2, 150_000))]);
    refused(apply(&mut s, DRESS, json!({"label":{"text":"X","on":"W9"}})), "harness.unknown_item");
    // A label goes with the wire it is on.
    apply(&mut s, DELETE_ITEMS, json!({"items":["W1"]})).unwrap();
    assert_eq!(stored(&s).labels.iter().map(|label| label.designator.as_str()).collect::<Vec<_>>(), ["L2"]);
}

#[test]
fn bundle_diameter_two_wires() {
    // Hand calculation: D = 1.155 * sqrt(1.5^2 + 1.5^2) mm = 1.155 * 2.1213 mm = 2.4501 mm -> 2450 um.
    assert_eq!(crate::harness::geometry::bundle_diameter(&[1_500, 1_500]), 2_450);
    // One wire is its own diameter; none is zero.
    assert_eq!(crate::harness::geometry::bundle_diameter(&[1_500]), 1_500);
    assert_eq!(crate::harness::geometry::bundle_diameter(&[]), 0);
    let mut s = y_lead();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W2"})).unwrap();
    assert_eq!(fit(&mut s, "N1-N2")["bundle_um"], 2_450);
}

#[test]
fn bundle_diameter_counts_only_routed_wires() {
    let mut s = y_lead();
    assert_eq!(fit(&mut s, "N1-N2")["bundle_um"], 0, "no wire is routed yet");
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    assert_eq!((fit(&mut s, "N1-N2")["bundle_um"].as_i64(), fit(&mut s, "N1-N2")["wires"].as_u64()), (Some(1_500), Some(1)));
    assert_eq!(fit(&mut s, "N2-N4")["bundle_um"], 0, "W1 does not run on N2-N4");
}

#[test]
fn fill_ratio_reported_per_covering() {
    let mut s = y_lead();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W2"})).unwrap();
    apply(
        &mut s,
        DRESS,
        json!({"segment":"N1-N2","covering":{"description":"Tube 3 mm","inner_d_um":3_000,"wall_um":250,"start_um":0,"end_um":300_000}}),
    )
    .unwrap();
    let row = fit(&mut s, "N1-N2");
    // fill = (2.45 / 3.0)^2 = 0.66694 -> 0.667; dressed = 2450 + 2 * 250.
    assert_eq!(row["coverings"][0]["fill"], json!(0.667), "{row}");
    assert_eq!(row["dressed_um"], 2_950, "{row}");
}

#[test]
fn bom_lists_covering_meters_and_clip_count() {
    let mut s = y_lead();
    let clip = json!({"library":"harness-basics","id":"clip-fir-tree-8-12","revision":1});
    let label = json!({"library":"harness-basics","id":"label-sleeve-6","revision":1});
    apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"part":sleeve(),"start_um":0,"end_um":5_700_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"part":sleeve(),"start_um":0,"end_um":300_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N2-N4","clip":{"part":clip.clone(),"at_um":2_000_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N2-N4","clip":{"part":clip,"at_um":4_000_000}})).unwrap();
    apply(&mut s, DRESS, json!({"label":{"text":"SIG+","on":"W1","part":label.clone()}})).unwrap();
    apply(&mut s, DRESS, json!({"label":{"text":"SIG-","on":"W2","part":label}})).unwrap();
    let rows: Vec<Vec<String>> = serde_json::from_value(apply(&mut s, BOM, json!({})).unwrap()["rows"].clone()).unwrap();
    let row = |description: &str| rows.iter().find(|row| row[1] == description).cloned().unwrap_or_else(|| panic!("no {description} in {rows:?}"));
    assert_eq!(row("Braided sleeve, 10 mm")[2..5], ["6", "m", "N1-N2, N2-N4"]);
    assert_eq!(row("Fir-tree clip, bundle 8-12 mm")[2..5], ["2", "pcs", "K1, K2"]);
    assert_eq!(row("Label sleeve, 6 mm")[2..5], ["2", "pcs", "L1, L2"]);
}

#[test]
fn diameter_estimate_for_20_awg_within_5_percent() {
    use crate::harness::{geometry::estimate_od_um, model::Gauge};
    // Typical thin-wall outer diameters, in micrometres.
    for (gauge, typical) in [(Gauge::Awg(20), 1_600), (Gauge::Awg(22), 1_400), (Gauge::Awg(16), 2_300), (Gauge::Mm2Milli(500), 1_600)] {
        let estimate = estimate_od_um(gauge);
        assert!((estimate - typical).abs() * 20 <= typical, "{gauge}: {estimate} um is not within 5 % of {typical} um");
    }
}

#[test]
fn bundle_uses_gauge_estimate_when_od_is_empty() {
    let mut s = y_lead();
    for wire in ["W1", "W2"] {
        apply(&mut s, SET_ITEM, json!({"item":wire,"fields":{"od_um":null}})).unwrap();
        apply(&mut s, ROUTE_WIRE, json!({"wire":wire})).unwrap();
    }
    let each = crate::harness::geometry::estimate_od_um(crate::harness::model::Gauge::Awg(20));
    assert_eq!(fit(&mut s, "N1-N2")["bundle_um"], crate::harness::geometry::bundle_diameter(&[each, each]));
}

#[test]
fn covering_kind_from_part_or_param_sets_default_wall() {
    let mut s = y_lead();
    apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"part":sleeve(),"start_um":0,"end_um":100_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"kind":"corrugated","start_um":200_000,"end_um":300_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"kind":"tape","wall_um":150,"start_um":400_000,"end_um":500_000}})).unwrap();
    let harness = stored(&s);
    let kinds: Vec<_> = harness.segment("N2-N4").unwrap().coverings.iter().map(|covering| (covering.kind, covering.wall_um)).collect();
    use crate::harness::model::CoveringKind;
    // The sleeve part states braid and its own wall; a bare kind takes that kind's default wall.
    assert_eq!(
        kinds,
        [(CoveringKind::Braid, 500), (CoveringKind::Corrugated, CoveringKind::Corrugated.default_wall_um()), (CoveringKind::Tape, 150)]
    );
    refused(apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"kind":"lace","start_um":0,"end_um":1_000}})), "harness.unknown_kind");
}

#[test]
fn set_item_stripe_and_terminal_kind() {
    let mut s = y_lead();
    apply(&mut s, SET_ITEM, json!({"item":"W2","fields":{"stripe":"YE"}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"T1","fields":{"terminal_kind":"ring"}})).unwrap();
    let harness = stored(&s);
    assert_eq!(harness.wire("W2").unwrap().stripe, "YE");
    assert_eq!(harness.plug("T1").unwrap().terminal_kind, Some(crate::harness::model::TerminalKind::Ring));
    refused(apply(&mut s, SET_ITEM, json!({"item":"T1","fields":{"terminal_kind":"hook"}})), "harness.unknown_kind");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(stored(&s).plug("T1").unwrap().terminal_kind, None, "one field change is one undo step");
}

#[test]
fn inspect_reports_drawn_widths_braid_wider_by_two_walls() {
    let mut s = y_lead();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W2"})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"part":sleeve(),"start_um":0,"end_um":300_000}})).unwrap();
    let row = fit(&mut s, "N1-N2");
    let (bare, drawn) = (row["bare_pt"].as_f64().unwrap(), row["drawn_pt"].as_f64().unwrap());
    // Two 0.5 mm braid walls at the drawing scale.
    let walls = f64::from(crate::harness::geometry::drawn_width_pt(2_450 + 1_000) - crate::harness::geometry::drawn_width_pt(2_450));
    assert!(walls > 0.0 && (drawn - bare - walls).abs() < 1e-3, "{row}");
    assert_eq!(fit(&mut s, "N2-N3")["drawn_pt"], fit(&mut s, "N2-N3")["bare_pt"], "no covering on N2-N3");
}

#[test]
fn covering_repositions_and_changes_catalog_part_in_place() {
    let mut s = y_lead();
    let id =
        apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"part":sleeve(),"start_um":90_000,"end_um":250_000}})).unwrap()["covering"]["id"]
            .clone();
    let new_part = json!({"library":"harness-basics","id":"heat-shrink-12","revision":1});
    let initial = stored(&s);
    apply(&mut s, SET_ITEM, json!({"item":id,"fields":{"part":new_part,"mpn":"TEST-MPN","start_um":40_000,"end_um":200_000}})).unwrap();
    let changed = stored(&s);
    let cov = &changed.segment("N1-N2").unwrap().coverings[0];
    assert_eq!(json!(cov.id), id);
    assert_eq!(cov.kind, crate::harness::model::CoveringKind::HeatShrink);
    assert_eq!((cov.start_um, cov.end_um, cov.item.mpn.as_str()), (40_000, 200_000, "TEST-MPN"));
    assert!(apply(&mut s, BOM, json!({})).unwrap().to_string().contains("TEST-MPN"));
    refused(apply(&mut s, SET_ITEM, json!({"item":id,"fields":{"end_um":300_001}})), "harness.range_outside_segment");
    assert_eq!(stored(&s), changed);
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(stored(&s), initial);
}
