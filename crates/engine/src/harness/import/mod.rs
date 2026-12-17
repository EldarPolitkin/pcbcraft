//! Harness import: WireViz YAML and from-to tables. The parsers are pure (no session), so the
//! web build runs them too; the edit commands wrap each import as one undo step.
pub mod fromto;
pub mod wireviz;

use crate::CommandError;
use serde::Serialize;

/// The largest import text a command reads, in bytes.
pub const MAX_TEXT_BYTES: usize = 1 << 20;

/// A part of the input the importer read but did not keep, such as a WireViz `image:`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Warning {
    /// Where it is, as dotted keys: `connectors.T1.notes`.
    pub path: String,
    /// The 1-based line it starts on.
    pub line: usize,
    pub message: String,
}

/// Why an import stops, with its stable harness reason and the 1-based line when known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportError {
    pub reason: &'static str,
    pub line: Option<usize>,
    pub message: String,
}

impl ImportError {
    /// An error at `line` with reason `reason`.
    pub(crate) fn at(reason: &'static str, line: usize, message: impl Into<String>) -> Self {
        Self { reason, line: Some(line), message: message.into() }
    }
}

impl From<ImportError> for CommandError {
    /// The refusal message starts with the reason, then the line: `harness.x: line 4: ...`.
    fn from(error: ImportError) -> Self {
        match error.line {
            Some(line) => CommandError::InvalidParams(format!("{}: line {line}: {}", error.reason, error.message)),
            None => CommandError::InvalidParams(format!("{}: {}", error.reason, error.message)),
        }
    }
}

/// A length such as `1.2` (in `default_places` decimals of a micrometre, so 6 = metres), `120 cm`
/// or `1200 mm`, in whole micrometres. Exact decimal arithmetic, so no float noise.
pub(crate) fn length_um(text: &str, default_places: u32) -> Option<i64> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (number, unit) = (text[..split].trim(), text[split..].trim());
    let places = match unit.to_ascii_lowercase().as_str() {
        "" => default_places,
        "m" => 6,
        "cm" => 4,
        "mm" => 3,
        _ => return None,
    };
    pcbcraft_units::quantity::parse_fixed_u64(number, places).and_then(|um| i64::try_from(um).ok()).filter(|um| *um > 0)
}

/// A gauge such as `20 AWG`, `0.5 mm2` or `0.5 mm²`. A bare number is AWG when `bare_awg`, else mm².
pub(crate) fn gauge(text: &str, bare_awg: bool) -> Option<super::model::Gauge> {
    use super::model::Gauge;
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (number, unit) = (text[..split].trim(), text[split..].trim().to_ascii_lowercase());
    let awg = |number: &str| number.parse::<u8>().ok().filter(|awg| *awg <= 50).map(Gauge::Awg);
    let mm2 = |number: &str| {
        pcbcraft_units::quantity::parse_fixed_u64(number, 3)
            .and_then(|milli| u32::try_from(milli).ok())
            .filter(|milli| (1..=1_000_000).contains(milli))
            .map(Gauge::Mm2Milli)
    };
    match unit.as_str() {
        "awg" => awg(number),
        "mm2" | "mm²" | "mm^2" => mm2(number),
        "" if bare_awg => awg(number),
        "" => mm2(number),
        _ => None,
    }
}
