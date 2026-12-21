//! Harness item specs read from native parts: a wire spec part states its gauge (or
//! cross-section) and outer diameter in `fixed_parameters`, so one part serves every colour.
use super::model::{Gauge, ItemPart, Um};
use crate::{
    library::{
        parts::{Reference, Value},
        sources::Catalog,
    },
    netlist::DefinitionRef,
};

/// The wire gauge field of the `harness-basics` wire category, in AWG.
pub const GAUGE_AWG: &str = "harness-basics:gauge-awg";
/// The cross-section field, in thousandths of a square millimetre.
pub const CROSS_SECTION: &str = "harness-basics:cross-section";
/// The outer diameter field, a length in metres.
pub const OUTER_DIAMETER: &str = "harness-basics:outer-diameter";

/// What a wire spec part gives a wire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireSpec {
    /// The sourcing record the wire keeps: the part and its description.
    pub item: ItemPart,
    pub gauge: Gauge,
    pub od_um: Option<Um>,
}

/// Read the wire spec of the native part `reference` from the catalog. The part must resolve
/// and state a gauge in AWG or a cross-section; the outer diameter is optional.
pub fn wire_spec(libraries: &Catalog, reference: &DefinitionRef) -> Result<WireSpec, String> {
    let key = Reference { library: reference.library.clone(), id: reference.id.clone(), revision: reference.revision };
    let part = &libraries.resolve_part(&key)?.definition;
    let integer = |field: &str| match part.fixed_parameters.get(field) {
        Some(Value::Integer { value }) => Some(*value),
        _ => None,
    };
    let gauge = match (integer(GAUGE_AWG), integer(CROSS_SECTION)) {
        (Some(awg), _) => Gauge::Awg(u8::try_from(awg).map_err(|_| format!("Wire spec {} has an invalid AWG {awg}.", part.name))?),
        (None, Some(milli)) => {
            Gauge::Mm2Milli(u32::try_from(milli).map_err(|_| format!("Wire spec {} has an invalid cross-section {milli}.", part.name))?)
        }
        (None, None) => return Err(format!("Part {} is not a wire spec: it states no {GAUGE_AWG} or {CROSS_SECTION}.", part.name)),
    };
    let od_um = match part.fixed_parameters.get(OUTER_DIAMETER) {
        Some(Value::Quantity { value, unit }) if unit == "m" => {
            Some(metres_to_um(value).ok_or_else(|| format!("Wire spec {} has an invalid outer diameter {value}.", part.name))?)
        }
        _ => None,
    };
    let description = part.description.clone().unwrap_or_else(|| part.name.clone());
    // A spec with one orderable option is bought by it, so the wire carries its maker and MPN.
    let options = libraries.manufacturers_for(&part.reference());
    let (manufacturer, mpn) = match options.as_slice() {
        [option] => (option.manufacturer.clone(), option.mpn.clone()),
        _ => Default::default(),
    };
    Ok(WireSpec { item: ItemPart { part: Some(reference.clone()), description, manufacturer, mpn, ..ItemPart::default() }, gauge, od_um })
}

/// The highest temperature a wire spec takes, in whole degrees Celsius.
pub const TEMPERATURE_MAX: &str = "harness-basics:temperature-max";
/// The colour codes a wire spec is made in, comma separated.
pub const COLORS: &str = "harness-basics:colors";
/// The price of one metre of a wire spec, a plain decimal number.
pub const PRICE_PER_METRE: &str = "harness-basics:price-per-metre";
/// The insulation materials of the wire category, revision 2.
pub const INSULATIONS: [&str; 9] = ["pvc", "xlpe", "ptfe", "silicone", "fep", "etfe", "pe", "tpe", "pur"];

/// The library documents (path and text) of one own wire spec, from the fields of the Components
/// form: `name`, `gauge_awg` and/or `cross_section_milli`, and optionally `od_um`, `insulation`,
/// `temperature_c`, `colors`, `price_per_m`, `description`, and `manufacturer` with `mpn`, `ppn`
/// and `datasheet` (an http or https link). The part is `parts/<id>.json` of the wire category; a
/// spec that names a maker also gets the manufacturer part record
/// `manufacturer-parts/<id>-option.json`, with no package, which carries the PPN.
pub fn wire_spec_documents(library: &str, id: &str, revision: u32, form: &serde_json::Value) -> Result<Vec<(String, String)>, String> {
    use serde_json::json;
    let text = |field: &str| form[field].as_str().unwrap_or_default().trim().to_owned();
    let name = text("name");
    if name.is_empty() || name.len() > 120 {
        return Err("Give the wire spec a name of at most 120 characters.".into());
    }
    let whole = |field: &str, what: &str, range: std::ops::RangeInclusive<i64>| match &form[field] {
        serde_json::Value::Null => Ok(None),
        value => value.as_i64().filter(|value| range.contains(value)).map(Some).ok_or_else(|| what.to_owned()),
    };
    let awg = whole("gauge_awg", "The gauge is an AWG number from 0 to 50.", 0..=50)?;
    let area = whole("cross_section_milli", "The cross-section is from 0.001 to 1000 mm2.", 1..=1_000_000)?;
    if awg.is_none() && area.is_none() {
        return Err("Give the wire spec a gauge: an AWG number or a cross-section.".into());
    }
    let od = whole("od_um", "The outer diameter is from 0.01 to 100 mm.", 10..=100_000)?;
    let temperature = whole("temperature_c", "The temperature is from -100 to 1000 degrees C.", -100..=1000)?;
    let insulation = text("insulation");
    if !insulation.is_empty() && !INSULATIONS.contains(&insulation.as_str()) {
        return Err(format!("Unknown insulation {insulation}; choose one of {}.", INSULATIONS.join(", ")));
    }
    let colors: Vec<&str> = form["colors"].as_array().into_iter().flatten().filter_map(serde_json::Value::as_str).collect();
    if colors.len() > 64
        || colors.iter().any(|code| code.is_empty() || code.len() > 8 || !code.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'/'))
    {
        return Err("A colour is a code of letters and digits, such as RD or GN/YE.".into());
    }
    let price = text("price_per_m");
    if !price.is_empty() && (price.len() > 16 || price.parse::<f64>().map_or(true, |value| !value.is_finite() || value < 0.0)) {
        return Err("The price per meter is a number, such as 0.42.".into());
    }
    let mut fields = serde_json::Map::new();
    if let Some(awg) = awg {
        fields.insert(GAUGE_AWG.into(), json!({"type":"integer","value":awg}));
    }
    if let Some(area) = area {
        fields.insert(CROSS_SECTION.into(), json!({"type":"integer","value":area}));
    }
    if let Some(od) = od {
        // Stored quantities are canonical decimals: no trailing zeros.
        let metres = format!("{}.{:06}", od / 1_000_000, od % 1_000_000);
        let metres = metres.trim_end_matches('0').trim_end_matches('.');
        fields.insert(OUTER_DIAMETER.into(), json!({"type":"quantity","value":metres,"unit":"m"}));
    }
    if !insulation.is_empty() {
        fields.insert(INSULATION.into(), json!({"type":"choice","value":insulation}));
    }
    if let Some(temperature) = temperature {
        fields.insert(TEMPERATURE_MAX.into(), json!({"type":"integer","value":temperature}));
    }
    if !colors.is_empty() {
        fields.insert(COLORS.into(), json!({"type":"text","value":colors.join(",")}));
    }
    if !price.is_empty() {
        fields.insert(PRICE_PER_METRE.into(), json!({"type":"text","value":price}));
    }
    let source = json!({"kind":"original","reference":"Wire specs","locator":"PCBCraft Harness, Libraries > Components"});
    let description = Some(text("description")).filter(|description| !description.is_empty()).unwrap_or_else(|| name.clone());
    let part = json!({
        "format":"pcbcraft-part/5","library":library,"id":id,"revision":revision,"name":name,"license":"MIT OR Apache-2.0","source":source,
        "category":{"definition":{"library":"harness-basics","id":"harness-wire","revision":3}},
        "fixed_parameters":fields,"packages":{},"description":description,"keywords":["wire","harness"]
    });
    let mut documents = vec![(format!("parts/{id}.json"), format!("{part:#}\n"))];
    documents.extend(option_document(library, id, revision, &source, form)?);
    Ok(documents)
}

/// The manufacturer part record of an own wire spec or component,
/// `manufacturer-parts/<id>-option.json`, from the form's `manufacturer` with `mpn`, and
/// optionally `ppn` and `datasheet` (an http or https link); `None` when the form names no maker.
/// A maker with no MPN, or a PPN or a link with no maker, is refused.
fn option_document(
    library: &str,
    id: &str,
    revision: u32,
    source: &serde_json::Value,
    form: &serde_json::Value,
) -> Result<Option<(String, String)>, String> {
    use serde_json::json;
    let text = |field: &str| form[field].as_str().unwrap_or_default().trim().to_owned();
    let (manufacturer, mpn, ppn, datasheet) = (text("manufacturer"), text("mpn"), text("ppn"), text("datasheet"));
    if manufacturer.is_empty() != mpn.is_empty() {
        return Err("Give both the manufacturer and the MPN, or neither.".into());
    }
    if mpn.is_empty() && (!ppn.is_empty() || !datasheet.is_empty()) {
        return Err("A PPN or a datasheet link needs the manufacturer and the MPN.".into());
    }
    if ppn.len() > 128 || manufacturer.len() > 128 || mpn.len() > 128 {
        return Err("The manufacturer, the MPN and the PPN take at most 128 characters each.".into());
    }
    if !datasheet.is_empty() && !(datasheet.starts_with("https://") || datasheet.starts_with("http://")) {
        return Err("The datasheet link starts with http:// or https://. Attach a local file with Choose file.".into());
    }
    if mpn.is_empty() {
        return Ok(None);
    }
    let mut option = json!({
        "format":"pcbcraft-manufacturer-part/1","library":library,"id":format!("{id}-option"),"revision":revision,
        "name":format!("{manufacturer} {mpn}"),"license":"MIT OR Apache-2.0","source":source,
        "manufacturer":manufacturer,"mpn":mpn,"part":{"library":library,"id":id,"revision":revision}
    });
    if !datasheet.is_empty() {
        option["datasheet"] = json!(datasheet);
    }
    if !ppn.is_empty() {
        option["specifications"] = json!({super::catalog::PPN: {"type":"text","value":ppn}});
    }
    Ok(Some((format!("manufacturer-parts/{id}-option.json"), format!("{option:#}\n"))))
}

/// The library documents (path and text) of one own harness component, from the fields of the
/// Libraries window: `kind` (`housing`, `contact`, `covering`, `clip`, `label` or `accessory`),
/// `name`, and optionally `description`, `price`, `manufacturer` with `mpn`, `ppn` and
/// `datasheet` (an http or https link). By kind: a housing takes `cavities`, `rows`, `pitch_um`,
/// `family`, `gender`, `sealing`, `mates` and `contacts` (comma separated MPNs); a contact
/// `family`, `stud_size`, `cross_section_min_milli`, `cross_section_max_milli` and `max_wires`; a covering
/// `covering_kind`, `inner_d_max_um` and `wall_um`; a clip `bundle_min_um` and `bundle_max_um`;
/// a label `max_characters` and `bundle_max_um`; an accessory `accessory_kind` (a seal is one).
/// The part is `parts/<id>.json` of the kind's category; with a maker it also gets the
/// manufacturer part record `manufacturer-parts/<id>-option.json`, which carries the PPN.
pub fn component_documents(library: &str, id: &str, revision: u32, form: &serde_json::Value) -> Result<Vec<(String, String)>, String> {
    use super::catalog::{self, PartKind};
    use serde_json::json;
    let text = |field: &str| form[field].as_str().unwrap_or_default().trim().to_owned();
    let kind = PartKind::parse(&text("kind"))
        .filter(|kind| *kind != PartKind::Wire)
        .ok_or("Choose what the component is: a connector, a terminal, a seal, a covering, a clip or a label.")?;
    let name = text("name");
    if name.is_empty() || name.len() > 120 {
        return Err("Give the component a name of at most 120 characters.".into());
    }
    let whole = |field: &str, what: &str, range: std::ops::RangeInclusive<i64>| match &form[field] {
        serde_json::Value::Null => Ok(None),
        value => value.as_i64().filter(|value| range.contains(value)).map(Some).ok_or_else(|| what.to_owned()),
    };
    let mut fields = serde_json::Map::new();
    let mut short = |field: &str, key: &str, what: &str| -> Result<(), String> {
        let value = text(field);
        if value.len() > 128 {
            return Err(format!("{what} takes at most 128 characters."));
        }
        if !value.is_empty() {
            fields.insert(key.into(), json!({"type":"text","value":value}));
        }
        Ok(())
    };
    let price = text("price");
    if !price.is_empty() && (price.len() > 16 || price.parse::<f64>().map_or(true, |value| !value.is_finite() || value < 0.0)) {
        return Err("The price is a number, such as 0.42.".into());
    }
    short("price", catalog::PRICE, "The price")?;
    // Stored quantities are canonical decimals: no trailing zeros.
    let metres = |um: i64| {
        let metres = format!("{}.{:06}", um / 1_000_000, um % 1_000_000);
        json!({"type":"quantity","value":metres.trim_end_matches('0').trim_end_matches('.'),"unit":"m"})
    };
    let length = |field: &str, what: &str| whole(field, what, 1..=10_000_000).map(|um| um.map(metres));
    let choice = |field: &str, choices: &[&str], what: &str| -> Result<Option<serde_json::Value>, String> {
        let value = text(field);
        if value.is_empty() {
            return Ok(None);
        }
        if !choices.contains(&value.as_str()) {
            return Err(format!("{what} is one of {}.", choices.join(", ")));
        }
        Ok(Some(json!({"type":"choice","value":value})))
    };
    let mut typed: Vec<(&str, Option<serde_json::Value>)> = Vec::new();
    let integer = |value: Option<i64>| value.map(|value| json!({"type":"integer","value":value}));
    let keywords: &[&str] = match kind {
        PartKind::Housing => {
            short("family", catalog::FAMILY, "The family")?;
            short("mates", catalog::MATES, "The mating part list")?;
            short("contacts", catalog::CONTACTS, "The terminal list")?;
            typed.push((catalog::CAVITY_COUNT, integer(whole("cavities", "A connector has 1 to 256 cavities.", 1..=256)?)));
            typed.push((catalog::ROWS, integer(whole("rows", "A connector has 1 to 16 rows.", 1..=16)?)));
            typed.push((catalog::PITCH, length("pitch_um", "The pitch is from 0.001 to 10000 mm.")?));
            typed.push((catalog::GENDER, choice("gender", &["pin", "socket"], "The gender")?));
            typed.push((catalog::SEALING, choice("sealing", &["unsealed", "sealed"], "The sealing")?));
            &["housing", "harness", "connector"]
        }
        PartKind::Contact => {
            short("family", catalog::FAMILY, "The family")?;
            short("stud_size", catalog::STUD_SIZE, "The stud size")?;
            let range = "The wire cross-section is from 0.001 to 100 mm2.";
            typed.push((catalog::CROSS_SECTION_MIN, integer(whole("cross_section_min_milli", range, 1..=100_000)?)));
            typed.push((catalog::CROSS_SECTION_MAX, integer(whole("cross_section_max_milli", range, 1..=100_000)?)));
            typed.push((catalog::MAX_WIRES, integer(whole("max_wires", "A contact takes 1 to 20 wires.", 1..=20)?)));
            &["contact", "terminal", "harness"]
        }
        PartKind::Covering => {
            let kinds = ["heat-shrink", "tape", "corrugated", "spiral", "tubing", "braid", "other"];
            typed.push((COVERING_KIND, choice("covering_kind", &kinds, "The covering kind")?));
            typed.push((INNER_DIAMETER_MAX, length("inner_d_max_um", "The inner diameter is from 0.001 to 10000 mm.")?));
            typed.push((WALL, length("wall_um", "The wall is from 0.001 to 10000 mm.")?));
            &["covering", "harness"]
        }
        PartKind::Clip => {
            typed.push((BUNDLE_MIN, length("bundle_min_um", "The smallest bundle is from 0.001 to 10000 mm.")?));
            typed.push((BUNDLE_MAX, length("bundle_max_um", "The largest bundle is from 0.001 to 10000 mm.")?));
            &["clip", "harness"]
        }
        PartKind::Label => {
            typed.push((catalog::MAX_CHARACTERS, integer(whole("max_characters", "A label takes 1 to 128 characters.", 1..=128)?)));
            typed.push((BUNDLE_MAX, length("bundle_max_um", "The largest bundle is from 0.001 to 10000 mm.")?));
            &["label", "harness"]
        }
        PartKind::Accessory | PartKind::Wire => {
            let kinds = ["backshell", "seal", "boot", "strain-relief", "other"];
            typed.push((
                catalog::ACCESSORY_KIND,
                choice("accessory_kind", &kinds, "The accessory kind")?.or(Some(json!({"type":"choice","value":"seal"}))),
            ));
            &["seal", "accessory", "harness"]
        }
    };
    for (key, value) in typed {
        if let Some(value) = value {
            fields.insert(key.into(), value);
        }
    }
    // The newest category revision: the one with the price field (a contact: with the wire count).
    let category_revision = match kind {
        PartKind::Contact => 4,
        PartKind::Housing => 3,
        _ => 2,
    };
    let source = json!({"kind":"original","reference":"Component library","locator":"PCBCraft Harness, Libraries > Components"});
    let description = Some(text("description")).filter(|description| !description.is_empty()).unwrap_or_else(|| name.clone());
    let part = json!({
        "format":"pcbcraft-part/5","library":library,"id":id,"revision":revision,"name":name,"license":"MIT OR Apache-2.0","source":source,
        "category":{"definition":{"library":"harness-basics","id":kind.category(),"revision":category_revision}},
        "fixed_parameters":fields,"packages":{},"description":description,"keywords":keywords
    });
    let mut documents = vec![(format!("parts/{id}.json"), format!("{part:#}\n"))];
    documents.extend(option_document(library, id, revision, &source, form)?);
    Ok(documents)
}

/// The insulation material field of a wire spec, a choice.
pub const INSULATION: &str = "harness-basics:insulation";

/// The wire columns of a `harness.catalog` row of the wire spec `part`: its gauge in AWG or its
/// cross-section in 0.001 mm2, its outer diameter, insulation, highest temperature, colours and
/// price per metre.
pub(crate) fn wire_fields(part: &crate::library::sources::ResolvedPart) -> Vec<(&'static str, serde_json::Value)> {
    use serde_json::json;
    let integer = |field: &str| match part.definition.fixed_parameters.get(field) {
        Some(Value::Integer { value }) => Some(*value),
        _ => None,
    };
    vec![
        ("gauge_awg", json!(integer(GAUGE_AWG))),
        ("cross_section_milli", json!(integer(CROSS_SECTION))),
        ("od_um", json!(super::catalog::length_um(part, OUTER_DIAMETER))),
        ("insulation", json!(super::catalog::text(part, INSULATION))),
        ("temperature_c", json!(integer(TEMPERATURE_MAX))),
        ("colors", json!(super::catalog::text(part, COLORS).split(',').filter(|code| !code.is_empty()).collect::<Vec<_>>())),
        ("price_per_m", json!(super::catalog::text(part, PRICE_PER_METRE))),
    ]
}

/// The inner diameter a covering part covers up to, a length in metres.
pub const INNER_DIAMETER_MAX: &str = "harness-basics:inner-diameter-max";
/// A covering part's wall thickness, a length in metres.
pub const WALL: &str = "harness-basics:wall";
/// What a covering part is, a choice such as `braid` or `heat-shrink`.
pub const COVERING_KIND: &str = "harness-basics:covering-kind";
/// The tightest bend radius a covering part takes, a length in metres.
pub const BEND_RADIUS_MIN: &str = "harness-basics:bend-radius-min";
/// The smallest bundle a clip holds, a length in metres.
pub const BUNDLE_MIN: &str = "harness-basics:bundle-min";
/// The largest bundle a clip or label fits, a length in metres.
pub const BUNDLE_MAX: &str = "harness-basics:bundle-max";

/// What a covering, clip or label part gives its harness item: the sourcing record and its
/// stated lengths by field, in micrometres.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DressSpec {
    pub item: ItemPart,
    pub lengths: std::collections::BTreeMap<&'static str, Um>,
    /// The [`COVERING_KIND`] choice a covering part states.
    pub kind: Option<String>,
}

/// Read the covering, clip or label part `reference` from the catalog: its description and the
/// lengths it states of [`INNER_DIAMETER_MAX`], [`WALL`], [`BUNDLE_MIN`] and [`BUNDLE_MAX`], and
/// a covering's [`COVERING_KIND`].
pub fn dress_spec(libraries: &Catalog, reference: &DefinitionRef) -> Result<DressSpec, String> {
    let key = Reference { library: reference.library.clone(), id: reference.id.clone(), revision: reference.revision };
    let resolved = libraries.resolve_part(&key)?;
    let part = &resolved.definition;
    let mut lengths = std::collections::BTreeMap::new();
    for field in [INNER_DIAMETER_MAX, WALL, BUNDLE_MIN, BUNDLE_MAX] {
        if let Some(Value::Quantity { value, unit }) = part.fixed_parameters.get(field)
            && unit == "m"
        {
            lengths.insert(field, metres_to_um(value).ok_or_else(|| format!("Part {} has an invalid {field} {value}.", part.name))?);
        }
    }
    let kind = match part.fixed_parameters.get(COVERING_KIND) {
        Some(Value::Choice { value }) => Some(value.clone()),
        _ => None,
    };
    let description = part.description.clone().unwrap_or_else(|| part.name.clone());
    let mut item = ItemPart { part: Some(reference.clone()), description, ..ItemPart::default() };
    if let [option] = super::catalog::options(libraries, resolved).as_slice() {
        item.manufacturer = option.manufacturer.clone();
        item.mpn = option.mpn.clone();
        item.ppn = super::catalog::ppn(option);
    }
    Ok(DressSpec { item, lengths, kind })
}

/// A plain decimal length in metres (`"0.00133"`) as whole micrometres, rounded half away from
/// zero. `None` for a value that is not a plain decimal or does not fit.
pub(crate) fn metres_to_um(value: &str) -> Option<Um> {
    let (negative, digits) = value.strip_prefix('-').map_or((false, value), |rest| (true, rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() && fraction.is_empty() || !whole.bytes().chain(fraction.bytes()).all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let mut um: Um = if whole.is_empty() { 0 } else { whole.parse::<Um>().ok()?.checked_mul(1_000_000)? };
    let mut scale = 100_000;
    for (index, byte) in fraction.bytes().enumerate() {
        let digit = Um::from(byte - b'0');
        if index < 6 {
            um = um.checked_add(digit * scale)?;
            scale /= 10;
        } else {
            um = um.checked_add(Um::from(digit >= 5))?;
            break;
        }
    }
    Some(if negative { -um } else { um })
}

#[cfg(test)]
mod tests {
    use super::metres_to_um;

    #[test]
    fn metres_convert_to_whole_micrometres() {
        assert_eq!(metres_to_um("0.00133"), Some(1330));
        assert_eq!(metres_to_um("1.2"), Some(1_200_000));
        assert_eq!(metres_to_um("0.0000005"), Some(1));
        assert_eq!(metres_to_um("-0.001"), Some(-1000));
        assert_eq!(metres_to_um("abc"), None);
        assert_eq!(metres_to_um("."), None);
    }
}
