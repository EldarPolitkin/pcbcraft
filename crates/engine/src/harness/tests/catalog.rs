//! The connector catalog: connectors are native parts of the harness housing and contact
//! categories with manufacturer part records, `harness.catalog` lists and filters them,
//! `harness.add_plug` places one with its cavities and sourcing text, and a mating link on the
//! housing joins it to a board header by MPN. Test parts use an invented maker and numbers.
use crate::{
    CommandError, PLACE_FOOTPRINT, PLACE_SYMBOL, Session,
    harness::commands::{ADD_PLUG, ADD_WIRE, BOM, CATALOG, CHECK, CREATE, INSPECT, MATE, MATING_PARTS, PLUG_FROM_BOARD, SET_ITEM},
    library::sources::LOAD,
};
use serde_json::{Value, json};

/// A native part of the invented `acme` library in a harness-basics category of revision 2.
fn part(id: &str, name: &str, category: &str, fields: Value) -> (String, String) {
    let record = json!({
        "format":"pcbcraft-part/5","library":"acme","id":id,"revision":1,"name":name,"license":"MIT",
        "source":{"kind":"original","reference":"Acme test parts","locator":"tests"},
        "category":{"definition":{"library":"harness-basics","id":category,"revision":2}},
        "fixed_parameters":fields,"packages":{},"description":format!("{name}, invented")
    });
    (format!("parts/{id}.json"), record.to_string())
}

/// A manufacturer part record of `part` with no package; `ppn` is its internal part number.
fn option(id: &str, part: &str, mpn: &str, ppn: Option<&str>) -> (String, String) {
    let mut record = json!({
        "format":"pcbcraft-manufacturer-part/1","library":"acme","id":id,"revision":1,"name":format!("Acme {mpn}"),"license":"MIT",
        "source":{"kind":"original","reference":"Acme test parts","locator":"tests"},
        "manufacturer":"Acme","mpn":mpn,"part":{"library":"acme","id":part,"revision":1},
        "datasheet":"https://example.com/acme.pdf"
    });
    if let Some(ppn) = ppn {
        record["specifications"] = json!({"harness-basics:ppn":{"type":"text","value":ppn}});
    }
    (format!("manufacturer-parts/{id}.json"), record.to_string())
}

/// The `acme` library: a 4-cavity housing with a mating link and two orderable options, a sealed
/// 2x4 housing, an obsolete 2-cavity housing, a crimp contact and a part that is no connector.
fn acme() -> Value {
    let length = |metres: &str| json!({"type":"quantity","value":metres,"unit":"m"});
    let housing = |cavities: i64, rows: i64, sealing: &str, mates: Option<&str>| {
        let mut fields = json!({
            "harness-basics:cavity-count":{"type":"integer","value":cavities},
            "harness-basics:rows":{"type":"integer","value":rows},
            "pcbcraft:pitch":length("0.0025"),
            "harness-basics:gender":{"type":"choice","value":"socket"},
            "harness-basics:sealing":{"type":"choice","value":sealing},
            "harness-basics:family":{"type":"text","value":"Zip 2.5"}
        });
        if let Some(mates) = mates {
            fields["harness-basics:mates"] = json!({"type":"text","value":mates});
        }
        fields
    };
    let assertion = json!({
        "format":"pcbcraft-lifecycle-assertion/1","address":{"library":"acme","id":"zh-2-old-state","revision":1},
        "target":{"library":"acme","kind":"part","id":"zh-2-old","revision":1},
        "scheme":{"library":"pcbcraft","id":"lifecycle","revision":1},"state":"obsolete","reason":"Maker stopped it",
        "provenance":{"publisher":"Acme"}
    });
    let widget = json!({
        "format":"pcbcraft-part/5","library":"acme","id":"widget","revision":1,"name":"Widget","license":"MIT",
        "source":{"kind":"original","reference":"Acme test parts","locator":"tests"},"packages":{},"description":"No connector"
    });
    let documents: serde_json::Map<String, Value> = [
        ("library.json".to_owned(), json!({"format":"pcbcraft-library/1","id":"acme","name":"Acme","license":"MIT"}).to_string()),
        part("zh-4", "Zip housing 4", "housing", housing(4, 1, "unsealed", Some("ZH-4-A, ZH-4-B"))),
        part("zh-8s", "Zip sealed housing 2x4", "housing", housing(8, 2, "sealed", None)),
        part("zh-2-old", "Zip housing 2 old", "housing", housing(2, 1, "unsealed", None)),
        part("zc-1", "Zip crimp contact", "contact", json!({"harness-basics:family":{"type":"text","value":"Zip 2.5"}})),
        option("zh-4-nat", "zh-4", "ZH-4 R", Some("PPN-00042")),
        option("zh-4-blk", "zh-4", "ZH-4 K", None),
        option("zc-1-tin", "zc-1", "ZC-1T", None),
        ("parts/widget.json".to_owned(), widget.to_string()),
        ("lifecycle-assertions/zh-2-old-state.r1.json".to_owned(), assertion.to_string()),
    ]
    .into_iter()
    .map(|(path, text)| (path, json!(text)))
    .collect();
    Value::Object(documents)
}

/// An acme part reference.
fn acme_part(id: &str) -> Value {
    json!({"library":"acme","id":id,"revision":1})
}

/// Apply a command; edits carry the current revision and every harness command names `Lead`.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    let read = matches!(command, BOM | CHECK | INSPECT | CATALOG | MATING_PARTS | "edit.undo" | "edit.redo" | LOAD | "project.new");
    if !read {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, "edit.undo" | "edit.redo" | CREATE | CATALOG | LOAD | PLACE_SYMBOL | PLACE_FOOTPRINT | "project.new")
        && params.get("harness").is_none()
        && !(command == MATING_PARTS && params.get("plug").is_none())
    {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// A project with the acme library loaded and an empty harness `Lead`; `board` adds a board with
/// a 6-pin header J1 whose value is the header MPN `ZH-4-A` and a 4-pin header J2 of another part.
fn session(board: bool) -> Session {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({"create_board":board})).unwrap();
    s.execute(LOAD, &json!({"source":"acme","documents":acme()})).unwrap();
    if board {
        for (definition, footprint, value, pins) in [("header-6", "header-1x06-254", "ZH-4-A", 6), ("header-4", "header-1x04-254", "OTHER-4", 4)] {
            let at = if pins == 6 { 0 } else { 20_000_000 };
            apply(&mut s, PLACE_SYMBOL, json!({"definition":definition,"x_nm":at,"y_nm":0,"value":value})).unwrap();
            let symbol = s.project().unwrap().symbols().last().unwrap().id();
            let mapping: serde_json::Map<String, Value> = (1..=pins).map(|pin| (pin.to_string(), json!(pin.to_string()))).collect();
            apply(&mut s, PLACE_FOOTPRINT, json!({"symbol":symbol,"definition":footprint,"mapping":mapping,"x_nm":at,"y_nm":0})).unwrap();
        }
    }
    apply(&mut s, CREATE, json!({"name":"Lead"})).unwrap();
    s
}

/// The harness `Lead` as `harness.inspect` shows it.
fn lead(s: &mut Session) -> Value {
    apply(s, INSPECT, json!({})).unwrap()["harness"].clone()
}

/// The catalog rows for `params`, as `id` strings in reply order.
fn ids(s: &mut Session, params: Value) -> Vec<String> {
    let reply = apply(s, CATALOG, params).unwrap();
    reply["rows"].as_array().unwrap().iter().map(|row| row["part"]["id"].as_str().unwrap().to_owned()).collect()
}

/// The refusal message, which starts with its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) {
    let error = result.unwrap_err();
    assert!(error.to_string().contains(reason), "expected {reason}, got {error:?}");
}

#[test]
fn catalog_lists_housings_with_their_fields() {
    let mut s = session(false);
    let reply = apply(&mut s, CATALOG, json!({"kind":"housing","filter":{"library":"acme"}})).unwrap();
    let row = reply["rows"].as_array().unwrap().iter().find(|row| row["part"]["id"] == "zh-4").unwrap().clone();
    assert_eq!(
        (&row["name"], &row["cavities"], &row["rows"], &row["pitch_um"], &row["gender"], &row["sealing"], &row["family"]),
        (&json!("Zip housing 4"), &json!(4), &json!(1), &json!(2500), &json!("socket"), &json!("unsealed"), &json!("Zip 2.5"))
    );
    let options: Vec<_> = row["options"].as_array().unwrap().iter().map(|option| (option["mpn"].clone(), option["ppn"].clone())).collect();
    assert!(options.contains(&(json!("ZH-4 R"), json!("PPN-00042"))) && options.contains(&(json!("ZH-4 K"), json!(""))), "{options:?}");
    assert_eq!(row["mates"], json!(["ZH-4-A", "ZH-4-B"]));
    // The contact is not a housing; kind contact lists it.
    assert_eq!(ids(&mut s, json!({"kind":"contact","filter":{"library":"acme"}})), ["zc-1"]);
}

#[test]
fn catalog_filters_by_cavities_and_sealing() {
    let mut s = session(false);
    let acme = |filter: Value| {
        let mut filter = filter;
        filter["library"] = json!("acme");
        json!({"kind":"housing","filter":filter})
    };
    assert_eq!(ids(&mut s, acme(json!({"cavities_min":4}))), ["zh-4", "zh-8s"]);
    assert_eq!(ids(&mut s, acme(json!({"cavities_min":4,"sealing":"sealed"}))), ["zh-8s"]);
    assert_eq!(ids(&mut s, acme(json!({"cavities_max":4,"has_mate":true}))), ["zh-4"]);
    // An empty result is not an error.
    assert_eq!(ids(&mut s, acme(json!({"cavities_min":40}))), Vec::<String>::new());
}

#[test]
fn catalog_finds_a_part_by_exact_mpn() {
    let mut s = session(false);
    // Case, spaces and dashes do not matter.
    assert_eq!(ids(&mut s, json!({"query":"zh4r"})), ["zh-4"]);
    assert_eq!(ids(&mut s, json!({"query":"ZH-4 K"})), ["zh-4"]);
    assert_eq!(ids(&mut s, json!({"query":"PPN-00042"})), ["zh-4"]);
    // Words match name, family and description: "sealed 2x4" finds the sealed 2-row 8-cavity housing.
    assert_eq!(ids(&mut s, json!({"query":"zip 2x4"})), ["zh-8s"]);
}

#[test]
fn catalog_hides_obsolete_unless_asked() {
    let mut s = session(false);
    assert!(!ids(&mut s, json!({"filter":{"library":"acme"}})).contains(&"zh-2-old".to_owned()));
    let reply = apply(&mut s, CATALOG, json!({"filter":{"library":"acme","show_obsolete":true}})).unwrap();
    let old = reply["rows"].as_array().unwrap().iter().find(|row| row["part"]["id"] == "zh-2-old").unwrap();
    assert_eq!(old["lifecycle"], "obsolete");
}

#[test]
fn catalog_part_gives_drawing_or_generated_grid() {
    let mut s = session(false);
    // No drawing: a 2-row grid of 8 cavities at the 2.5 mm pitch, cavity 1 top left, 5 below it.
    let face = apply(&mut s, CATALOG, json!({"part":acme_part("zh-8s")})).unwrap()["part"]["face"].clone();
    assert_eq!(face["source"], "grid");
    let cavities = face["cavities"].as_array().unwrap();
    assert_eq!(cavities.len(), 8);
    let at = |name: &str| cavities.iter().find(|cavity| cavity["name"] == name).unwrap()["at_um"].clone();
    let (one, two, five) = (at("1"), at("2"), at("5"));
    assert_eq!((two[0].as_i64().unwrap() - one[0].as_i64().unwrap(), two[1] == one[1]), (2500, true));
    assert_eq!((five[0] == one[0], five[1].as_i64().unwrap() - one[1].as_i64().unwrap()), (true, 2500));
    // The bundled sealed housing has its own drawing.
    let sealed = json!({"library":"harness-basics","id":"housing-sealed-4","revision":1});
    assert_eq!(apply(&mut s, CATALOG, json!({"part":sealed})).unwrap()["part"]["face"]["source"], "part");
}

#[test]
fn add_plug_from_part_takes_cavity_names_from_the_part() {
    let mut s = session(false);
    let reply = apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-8s")})).unwrap();
    assert_eq!(reply["plug"]["designator"], "X1");
    let plug = lead(&mut s)["plugs"][0].clone();
    let names: Vec<_> = plug["cavities"].as_array().unwrap().iter().map(|cavity| cavity["name"].as_str().unwrap().to_owned()).collect();
    assert_eq!(names, ["1", "2", "3", "4", "5", "6", "7", "8"]);
    assert_eq!(plug["item"]["description"], "Zip sealed housing 2x4, invented");
}

#[test]
fn add_plug_from_part_copies_manufacturer_mpn_and_ppn() {
    let mut s = session(false);
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4"),"option":"zh4r"})).unwrap();
    let item = lead(&mut s)["plugs"][0]["item"].clone();
    assert_eq!((&item["manufacturer"], &item["mpn"], &item["ppn"]), (&json!("Acme"), &json!("ZH-4 R"), &json!("PPN-00042")));
    // An unknown option is refused; a part with one option takes it without being asked.
    refused(apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4"),"option":"NOPE"})), "harness.unknown_option");
    apply(&mut s, ADD_PLUG, json!({"kind":"terminal","part":acme_part("zc-1")})).unwrap();
    let terminal = lead(&mut s)["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "T1").unwrap().clone();
    assert_eq!((&terminal["item"]["mpn"], terminal["cavities"].as_array().unwrap().len()), (&json!("ZC-1T"), 1));
}

#[test]
fn add_plug_from_part_is_one_undo_step() {
    let mut s = session(false);
    let before = s.revision();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4"),"option":"ZH-4 R"})).unwrap();
    assert_eq!(s.revision(), before + 1);
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(lead(&mut s)["plugs"].as_array().map_or(0, Vec::len), 0);
}

#[test]
fn add_plug_with_config_loads_contacts_for_each_cavity() {
    let mut s = session(false);
    let sealed = json!({"library":"harness-basics","id":"housing-sealed-4","revision":1});
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":sealed,"config":"Sealed"})).unwrap();
    let plug = lead(&mut s)["plugs"][0].clone();
    assert_eq!((plug["cavities"].as_array().unwrap().len(), &plug["item"]["config"]), (4, &json!("Sealed")));
    refused(apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":sealed,"config":"Nope"})), "harness.unknown_config");
}

#[test]
fn add_plug_refuses_unknown_part_and_non_connector() {
    let mut s = session(false);
    refused(apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("missing")})), "harness.unknown_part");
    refused(apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("widget")})), "harness.not_a_connector");
}

#[test]
fn add_plug_refuses_obsolete_part_without_override() {
    let mut s = session(false);
    refused(apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-2-old")})), "harness.obsolete_part");
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-2-old"),"allow_obsolete":true})).unwrap();
    assert_eq!(lead(&mut s)["plugs"][0]["cavities"].as_array().unwrap().len(), 2);
}

#[test]
fn add_plug_refuses_part_with_other_cavity_count() {
    let mut s = session(false);
    refused(apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4"),"cavities":6})), "harness.conflicting_params");
    // The part's own count is no conflict, so callers that name both keep working.
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4"),"cavities":4})).unwrap();
}

#[test]
fn add_plug_without_part_stays_generic() {
    let mut s = session(false);
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":3,"description":"Sketch"})).unwrap();
    let plug = lead(&mut s)["plugs"][0].clone();
    assert_eq!(plug["item"], json!({"description":"Sketch"}));
    assert_eq!(plug["cavities"].as_array().unwrap().len(), 3);
}

#[test]
fn mating_parts_of_a_housing_lists_its_header() {
    let mut s = session(true);
    let reply = apply(&mut s, MATING_PARTS, json!({"part":acme_part("zh-4")})).unwrap();
    let mates = reply["mates"].as_array().unwrap();
    assert_eq!(mates.iter().map(|mate| mate["mpn"].clone()).collect::<Vec<_>>(), [json!("ZH-4-A"), json!("ZH-4-B")]);
    // J1 on the board is the header ZH-4-A; nothing on the board is ZH-4-B.
    assert_eq!(mates[0]["footprints"].as_array().unwrap().iter().map(|at| at["reference"].clone()).collect::<Vec<_>>(), [json!("J1")]);
    assert_eq!(mates[1]["footprints"], json!([]));
    // The same from a placed plug of that housing.
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4")})).unwrap();
    let from_plug = apply(&mut s, MATING_PARTS, json!({"harness":"Lead","plug":"X1"})).unwrap();
    assert_eq!(from_plug["mates"], reply["mates"]);
}

#[test]
fn mating_parts_of_a_footprint_lists_housings_by_mpn() {
    let mut s = session(true);
    let reply = apply(&mut s, MATING_PARTS, json!({"footprint":"J1"})).unwrap();
    let housings: Vec<_> = reply["mates"].as_array().unwrap().iter().map(|mate| mate["part"]["id"].clone()).collect();
    assert_eq!(housings, [json!("zh-4")]);
    // The MPN alone gives the same housings, whatever its case and dashes.
    assert_eq!(apply(&mut s, MATING_PARTS, json!({"mpn":"zh4a"})).unwrap()["mates"], reply["mates"]);
}

#[test]
fn mating_parts_with_no_link_is_empty() {
    let mut s = session(true);
    // J2 has 4 pads at the same pitch as zh-4, but no link names it: no guess.
    assert_eq!(apply(&mut s, MATING_PARTS, json!({"footprint":"J2"})).unwrap()["mates"], json!([]));
    assert_eq!(apply(&mut s, MATING_PARTS, json!({"part":acme_part("zh-8s")})).unwrap()["mates"], json!([]));
}

#[test]
fn plug_from_board_with_part_skips_mechanical_pads() {
    let mut s = session(true);
    let before = s.revision();
    apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":"J1","part":acme_part("zh-4"),"option":"ZH-4 R"})).unwrap();
    assert_eq!(s.revision(), before + 1);
    let plug = lead(&mut s)["plugs"][0].clone();
    // The 4-cavity housing on the 6-pad header: 4 cavities, cavity N on pad N, pads 5 and 6 left out.
    assert_eq!(plug["cavities"].as_array().unwrap().len(), 4);
    assert_eq!(plug["mates"]["pin_map"], json!({"1":"1","2":"2","3":"3","4":"4"}));
    assert_eq!((&plug["item"]["mpn"], &plug["item"]["ppn"]), (&json!("ZH-4 R"), &json!("PPN-00042")));
}

#[test]
fn plug_from_board_refuses_part_that_is_not_a_mate() {
    let mut s = session(true);
    refused(apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":"J2","part":acme_part("zh-4")})), "harness.not_a_mate");
    refused(apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":"J1","part":acme_part("zh-8s")})), "harness.not_a_mate");
}

#[test]
fn mate_takes_the_pin_map_from_the_link() {
    let mut s = session(true);
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4")})).unwrap();
    // 4 cavities and 6 pads: refused for a plain plug, mapped by name for a linked pair.
    apply(&mut s, MATE, json!({"plug":"X1","footprint":"J1"})).unwrap();
    assert_eq!(lead(&mut s)["plugs"][0]["mates"]["pin_map"], json!({"1":"1","2":"2","3":"3","4":"4"}));
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":4})).unwrap();
    refused(apply(&mut s, MATE, json!({"plug":"X2","footprint":"J1"})), "harness.pin_map_mismatch");
}

#[test]
fn set_item_part_keeps_wired_cavities_or_refuses() {
    let mut s = session(false);
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":6})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":6})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:2","to":"X2:2","gauge":22})).unwrap();
    // X1 becomes the 4-cavity housing: cavity 2 keeps its wire, cavities 5 and 6 go.
    let fields = json!({"part":acme_part("zh-4"),"option":"ZH-4 K","adopt_cavities":true});
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":fields})).unwrap();
    let harness = lead(&mut s);
    let x1 = harness["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "X1").unwrap();
    assert_eq!((x1["cavities"].as_array().unwrap().len(), &x1["item"]["mpn"]), (4, &json!("ZH-4 K")));
    assert_eq!(harness["wires"].as_array().unwrap().len(), 1);
    // A wire on cavity 6 has no cavity 6 in the new part: refused, nothing changes.
    apply(&mut s, ADD_WIRE, json!({"from":"X2:6","to":"X1:1","gauge":22})).unwrap();
    let before = s.revision();
    refused(apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"part":acme_part("zh-4"),"adopt_cavities":true}})), "harness.cavity_in_use");
    assert_eq!(s.revision(), before);
}

#[test]
fn check_reports_obsolete_and_unresolved_parts() {
    let mut s = session(true);
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-2-old"),"allow_obsolete":true})).unwrap();
    // X2 is the linked housing mated with J2, which no link names.
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4")})).unwrap();
    apply(&mut s, MATE, json!({"plug":"X2","footprint":"J2"})).unwrap();
    let rules = |s: &mut Session| -> Vec<(String, String, String)> {
        apply(s, CHECK, json!({})).unwrap()["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|finding| {
                (
                    finding["code"].as_str().unwrap_or_default().to_owned(),
                    finding["severity"].as_str().unwrap_or_default().to_owned(),
                    finding["message"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    };
    let found = rules(&mut s);
    assert!(found.iter().any(|(rule, severity, message)| rule == "obsolete_part" && severity == "error" && message.contains("X1")), "{found:?}");
    assert!(found.iter().any(|(rule, severity, message)| rule == "not_a_mate" && severity == "warning" && message.contains("X2")), "{found:?}");
    assert!(!found.iter().any(|(rule, ..)| rule == "unresolved_part"), "{found:?}");
    // The library goes away: a warning for each plug whose part no longer resolves, no crash.
    s.execute("library.remove_source", &json!({"source":"acme"})).unwrap();
    let found = rules(&mut s);
    assert!(found.iter().any(|(rule, severity, _)| rule == "unresolved_part" && severity == "warning"), "{found:?}");
}

#[test]
fn bom_adds_the_ppn_column_only_when_asked() {
    let mut s = session(false);
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4"),"option":"ZH-4 R"})).unwrap();
    let plain = apply(&mut s, BOM, json!({})).unwrap();
    assert_eq!(plain["columns"], json!(["Id", "Description", "Qty", "Unit", "Designators", "Manufacturer", "MPN"]));
    let with = apply(&mut s, BOM, json!({"ppn":true})).unwrap();
    assert_eq!(with["columns"], json!(["Id", "Description", "Qty", "Unit", "Designators", "Manufacturer", "MPN", "PPN"]));
    let row = with["rows"].as_array().unwrap().iter().find(|row| row[6] == "ZH-4 R").unwrap().clone();
    assert_eq!((&row[5], &row[7]), (&json!("Acme"), &json!("PPN-00042")));
    // Without the column the rows are the same cells as before.
    let trimmed: Vec<Value> = with["rows"].as_array().unwrap().iter().map(|row| json!(row.as_array().unwrap()[..7])).collect();
    assert_eq!(json!(trimmed), plain["rows"]);
}

#[test]
fn harness_without_ppn_saves_with_zero_diff() {
    let mut s = session(false);
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","part":acme_part("zh-4"),"option":"ZH-4 K"})).unwrap();
    // ZH-4 K has no PPN: the stored item has no `ppn` key at all.
    let harness = s.project().unwrap().harnesses().next().unwrap().clone();
    let stored = serde_json::to_value(&harness).unwrap();
    assert!(stored["plugs"][0]["item"].get("ppn").is_none(), "{}", stored["plugs"][0]["item"]);
    assert_eq!(serde_json::from_value::<crate::harness::Harness>(stored).unwrap(), harness);
}

#[test]
fn catalog_and_mating_parts_are_read_commands() {
    let mut s = session(true);
    let before = s.revision();
    apply(&mut s, CATALOG, json!({})).unwrap();
    apply(&mut s, MATING_PARTS, json!({"footprint":"J1"})).unwrap();
    assert_eq!(s.revision(), before);
    // Without a project the catalog still reads the libraries.
    let mut bare = Session::default();
    assert!(!bare.execute(CATALOG, &json!({"kind":"housing"})).unwrap()["rows"].as_array().unwrap().is_empty());
}

#[test]
fn manufacturer_part_binds_to_part_without_package() {
    let s = session(false);
    let libraries = s.libraries();
    let reference = crate::library::parts::Reference { library: "acme".into(), id: "zh-4".into(), revision: 1 };
    let options = libraries.manufacturers_for(&reference);
    assert_eq!(options.len(), 2, "{:?}", libraries.inspect());
    assert!(options.iter().all(|option| option.package.is_empty()));
    // A part with packages still needs one named.
    let mut bad = (*options[0]).clone();
    bad.part = crate::library::parts::Reference { library: "basic-components".into(), id: "resistor".into(), revision: 1 };
    if let Ok(resistor) = libraries.resolve_part(&bad.part) {
        assert!(!resistor.definition.packages.is_empty());
        assert!(bad.validate_part(resistor).is_err());
    }
}

#[test]
fn housing_category_r2_keeps_r1_parts_valid() {
    let s = Session::default();
    let libraries = s.libraries();
    for id in ["housing-generic-8", "housing-sealed-4"] {
        let reference = crate::library::parts::Reference { library: "harness-basics".into(), id: id.into(), revision: 1 };
        assert_eq!(libraries.resolve_part(&reference).unwrap().category.as_ref().unwrap().revision, 1);
    }
    for (id, field) in [("housing", "harness-basics:mates"), ("contact", "harness-basics:ppn")] {
        let reference = crate::library::parts::Reference { library: "harness-basics".into(), id: id.into(), revision: 2 };
        assert!(libraries.category(&reference).unwrap().fields.contains_key(field), "{id} r2 lacks {field}");
    }
}

#[test]
fn bundled_connectors_load_and_resolve() {
    let mut s = Session::default();
    let reply = s.execute(CATALOG, &json!({"kind":"housing","filter":{"library":"connectors"},"limit":500})).unwrap();
    let rows = reply["rows"].as_array().unwrap();
    assert!(rows.len() >= 20, "only {} bundled housings", rows.len());
    for row in rows {
        let name = row["name"].as_str().unwrap();
        assert!(row["cavities"].as_u64().is_some_and(|count| count >= 1), "{name} has no cavity count");
        assert!(!row["options"].as_array().unwrap().is_empty(), "{name} has no manufacturer part");
        assert!(row["options"].as_array().unwrap().iter().all(|option| option["mpn"].as_str().is_some_and(|mpn| !mpn.is_empty())), "{name}");
        assert_ne!(row["lifecycle"], "obsolete", "{name}");
        let face = s.execute(CATALOG, &json!({"part":row["part"]})).unwrap()["part"]["face"].clone();
        assert_eq!(face["cavities"].as_array().unwrap().len() as u64, row["cavities"].as_u64().unwrap(), "{name}");
    }
    // The human test: "Micro-Fit 2x4" finds the 8-circuit dual-row receptacle housing.
    let found = s.execute(CATALOG, &json!({"query":"Micro-Fit 2x4"})).unwrap();
    let first = &found["rows"][0];
    assert_eq!((&first["cavities"], &first["rows"], &first["pitch_um"]), (&json!(8), &json!(2), &json!(3000)), "{first}");
    // No bundled sidecar, part or manufacturer record fails to load.
    assert_eq!(
        s.libraries().inspect().as_array().unwrap().iter().filter(|source| source["problems"].as_array().is_some_and(|p| !p.is_empty())).count(),
        0
    );
}

#[test]
fn covering_catalog_option_reaches_bom_and_survives_a_move() {
    use crate::harness::commands::{ADD_NODE, ADD_SEGMENT, DRESS};
    let mut docs = acme();
    let mut cover: Value =
        serde_json::from_str(&part("tube", "Test tube", "covering", json!({"harness-basics:covering-kind":{"type":"choice","value":"tubing"}})).1)
            .unwrap();
    cover["category"]["definition"]["revision"] = json!(1);
    docs["parts/tube.json"] = json!(cover.to_string());
    for (id, mpn) in [("tube-a", "TUBE-A"), ("tube-b", "TUBE-B")] {
        let (path, document) = option(id, "tube", mpn, None);
        docs[path] = json!(document);
    }
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({})).unwrap();
    s.execute(LOAD, &json!({"source":"acme","documents":docs})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Lead"})).unwrap();
    for x in [0, 300_000] {
        apply(&mut s, ADD_NODE, json!({"position":[x,0]})).unwrap();
    }
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000})).unwrap();
    let id = apply(&mut s, DRESS, json!({"segment":"N1-N2","covering":{"start_um":0,"end_um":160_000}})).unwrap()["covering"]["id"].clone();
    let reply = apply(&mut s, CATALOG, json!({"kind":"covering","query":"TUBE-B"})).unwrap();
    let row = &reply["rows"][0];
    assert_eq!(row["part"], acme_part("tube"));
    let selected = &row["options"].as_array().unwrap().iter().find(|o| o["mpn"] == "TUBE-B").unwrap()["mpn"];
    apply(&mut s, SET_ITEM, json!({"item":id,"fields":{"part":row["part"],"option":selected}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":id,"fields":{"start_um":90_000,"end_um":250_000}})).unwrap();
    let bom = apply(&mut s, BOM, json!({})).unwrap();
    let found = bom["rows"].as_array().unwrap().iter().find(|r| r.to_string().contains("TUBE-B")).unwrap();
    assert!(found.to_string().contains("Acme"), "{found}");
    assert!(!bom.to_string().contains("TUBE-A"));
}
