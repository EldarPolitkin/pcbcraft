//! The cross section of a segment: its wires packed as circles inside the smallest round
//! bundle, with the covering fill and the clip range from the dress checks. `harness.cross_section`
//! only reads.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_NODE, ADD_SEGMENT, ADD_WIRE, CROSS_SECTION, DRESS, IMPORT_WIREVIZ, ROUTE_WIRE, SET_ITEM},
        geometry::pack_circles,
    },
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");

/// Apply a command on harness `Lead`; edits carry the current revision.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if command != CROSS_SECTION {
        params["expected_revision"] = json!(session.revision());
    }
    if command != IMPORT_WIREVIZ {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The look-alike lead as a Y (N1 at X1, branch N2, N3 at T1, N4 at T2) with five more wires from
/// X1:1-5 to open ends, all seven 1.5 mm over the insulation and routed on N1-N2.
fn seven_on_n1_n2() -> Session {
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
    for cavity in 1..=5 {
        apply(&mut s, ADD_WIRE, json!({"from":format!("X1:{cavity}"),"to":"open","gauge":20,"color":"RD","stripe":"WH"})).unwrap();
    }
    for wire in 1..=7 {
        let designator = format!("W{wire}");
        apply(&mut s, SET_ITEM, json!({"item":designator,"fields":{"od_um":1_500}})).unwrap();
        let route = if wire <= 2 { json!({"wire":designator}) } else { json!({"wire":designator,"segments":["N1-N2"]}) };
        apply(&mut s, ROUTE_WIRE, route).unwrap();
    }
    s
}

#[test]
fn seven_equal_circles_pack_as_a_hexagon_three_diameters_across() {
    let (centres, diameter) = pack_circles(&[1_000; 7]);
    assert_eq!(centres.len(), 7);
    assert!((diameter as f64 / 1_000.0 - 3.0).abs() < 0.001, "hexagon ratio 3.0, got {diameter}");
    // One in the middle, six around it, none overlapping.
    assert!(centres.iter().any(|c| c[0].abs() <= 1 && c[1].abs() <= 1), "{centres:?}");
    for (i, a) in centres.iter().enumerate() {
        for b in &centres[i + 1..] {
            let gap = ((a[0] - b[0]) as f64).hypot((a[1] - b[1]) as f64);
            assert!(gap >= 999.0, "{a:?} {b:?} overlap");
        }
    }
    assert_eq!(pack_circles(&[]), (vec![], 0));
    assert_eq!(pack_circles(&[1_500]).1, 1_500);
    assert_eq!(pack_circles(&[1_000, 1_000]).1, 2_000);
}

#[test]
fn cross_section_of_seven_wires_reads_three_diameters_and_changes_nothing() {
    let mut s = seven_on_n1_n2();
    let revision = s.revision();
    let reply = apply(&mut s, CROSS_SECTION, json!({"segment":"N1-N2"})).unwrap();
    assert_eq!((reply["segment"].as_str(), reply["count"].as_u64()), (Some("N1-N2"), Some(7)), "{reply}");
    assert_eq!(reply["diameter_um"], 4_500, "7 x 1.5 mm pack 4.5 mm across");
    let wires = reply["wires"].as_array().unwrap();
    assert_eq!(wires.len(), 7);
    let w3 = wires.iter().find(|wire| wire["designator"] == "W3").unwrap();
    assert_eq!((w3["color"].as_str(), w3["stripe"].as_str(), w3["od_um"].as_i64()), (Some("RD"), Some("WH"), Some(1_500)), "{w3}");
    // 20 AWG: 0.519 mm² of copper, 0.81 mm across.
    assert!((w3["conductor_um"].as_i64().unwrap() - 813).abs() <= 2, "{w3}");
    assert_eq!(w3["at_um"].as_array().map(Vec::len), Some(2));
    // By UUID too, as the Harness pane asks for its card.
    let harness = s.execute("harness.list", &json!({})).unwrap()["harnesses"][0]["id"].clone();
    let by_id = s.execute(CROSS_SECTION, &json!({"harness":harness,"segment":reply["id"],"variant":null})).unwrap();
    assert_eq!(by_id["diameter_um"], 4_500, "{by_id}");
    assert_eq!(s.revision(), revision, "a read publishes nothing");
    assert!(crate::session_scope::is_read_command(CROSS_SECTION));
    // Only W1 runs on N2-N3; nothing on a missing segment.
    assert_eq!(apply(&mut s, CROSS_SECTION, json!({"segment":"N2-N3"})).unwrap()["diameter_um"], 1_500);
    let refused = apply(&mut s, CROSS_SECTION, json!({"segment":"N1-N4"})).unwrap_err();
    assert!(matches!(refused, CommandError::InvalidParams(ref message) if message.starts_with("harness.unknown_item")), "{refused:?}");
}

#[test]
fn cross_section_marks_covering_fill_and_clip_range() {
    let mut s = seven_on_n1_n2();
    // The bundle estimate is 1.155 * sqrt(7) * 1.5 mm = 4.58 mm.
    apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"description":"Sleeve 5","start_um":0,"end_um":100_000,"inner_d_um":5_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"description":"Sleeve 10","start_um":100_000,"end_um":300_000,"inner_d_um":10_000}}))
        .unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","clip":{"at_um":50_000,"bundle_min_um":4_000,"bundle_max_um":6_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","clip":{"at_um":150_000,"bundle_min_um":8_000,"bundle_max_um":12_000}})).unwrap();
    let reply = apply(&mut s, CROSS_SECTION, json!({"segment":"N1-N2"})).unwrap();
    let fits: Vec<_> = reply["coverings"].as_array().unwrap().iter().map(|row| (row["description"].clone(), row["ok"].clone())).collect();
    assert_eq!(fits, [(json!("Sleeve 5"), json!(true)), (json!("Sleeve 10"), json!(false))], "{reply}");
    let clips: Vec<_> = reply["clips"].as_array().unwrap().iter().map(|row| (row["designator"].clone(), row["ok"].clone())).collect();
    assert_eq!(clips, [(json!("K1"), json!(true)), (json!("K2"), json!(false))], "{reply}");
    assert_eq!(reply["bundle_um"], 4_584);
}
