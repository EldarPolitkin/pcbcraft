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
    Ok(WireSpec { item: ItemPart { part: Some(reference.clone()), description, ..ItemPart::default() }, gauge, od_um })
}

/// The insulation material field of a wire spec, a choice.
pub const INSULATION: &str = "harness-basics:insulation";

/// The wire columns of a `harness.catalog` row of the wire spec `part`: its gauge in AWG or its
/// cross-section in 0.001 mm2, its outer diameter and its insulation.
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
    let part = &libraries.resolve_part(&key)?.definition;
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
    Ok(DressSpec { item: ItemPart { part: Some(reference.clone()), description, ..ItemPart::default() }, lengths, kind })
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
