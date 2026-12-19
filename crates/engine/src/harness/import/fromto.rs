//! A from-to table to wires of an existing harness. Columns are found by their header, without
//! regard to case: `From` and `To` (`X1:6`, or `T1` for a one-cavity plug) and `Gauge` are
//! required; `Wire`, `Color` and `Length_mm` are optional. A plug the table names that the harness
//! lacks is added: a bare designator makes a one-cavity terminal, `X1:6` a connector with the
//! cavities the table uses.
use super::{ImportError, MAX_TEXT_BYTES, gauge, length_um};
use crate::{
    authoring::pin_table::parse_records,
    harness::{
        commands::MAX_TEXT,
        model::{
            Cavity, End, Harness, ItemPart, Length, LengthSource, MAX_CAVITIES, MAX_ITEMS, Plug, PlugKind, Wire, next_designator, split_endpoint,
        },
    },
};
use std::collections::BTreeSet;
use uuid::Uuid;

/// The most data rows a table holds.
const MAX_ROWS: usize = 10_000;

/// A fresh item ID.
fn fresh() -> Result<Uuid, ImportError> {
    crate::fresh_id().map_err(|error| ImportError { reason: "harness.import_failed", line: None, message: format!("{error:?}") })
}

/// The cavity end an endpoint names, adding the plug or cavity when this import created the plug.
fn end(harness: &mut Harness, created: &BTreeSet<Uuid>, text: &str, line: usize) -> Result<End, ImportError> {
    let (designator, cavity) = split_endpoint(text.trim());
    if !crate::harness::model::valid_designator(designator) || cavity.is_some_and(|name| !crate::harness::model::valid_designator(name)) {
        return Err(ImportError::at("harness.invalid_designator", line, format!("{text:?} is not an end such as X1:6 or T1.")));
    }
    let index = match harness.plugs.iter().position(|plug| plug.designator.eq_ignore_ascii_case(designator)) {
        Some(index) => index,
        None => {
            if harness.plugs.len() >= MAX_ITEMS {
                return Err(ImportError::at("harness.import_too_large", line, format!("A harness keeps at most {MAX_ITEMS} plugs.")));
            }
            if harness.wires.iter().any(|wire| wire.designator.eq_ignore_ascii_case(designator)) {
                return Err(ImportError::at("harness.duplicate_designator", line, format!("{designator} is a wire, not a plug.")));
            }
            let kind = if cavity.is_none() { PlugKind::Terminal } else { PlugKind::Connector };
            harness.plugs.push(Plug {
                id: fresh()?,
                photo: None,
                designator: designator.to_owned(),
                kind,
                item: ItemPart::default(),
                cavities: Vec::new(),
                mates: None,
                accessories: Vec::new(),
                position: None,
                terminal_kind: None,
                rotation: 0,
                card_width: None,
            });
            harness.plugs.len() - 1
        }
    };
    let new = created.contains(&harness.plugs[index].id) || harness.plugs[index].cavities.is_empty();
    let plug = &mut harness.plugs[index];
    let name = cavity.map(str::to_owned).or_else(|| (plug.cavities.len() == 1).then(|| plug.cavities[0].name.clone()));
    let name = match name {
        Some(name) => name,
        None if new => "1".to_owned(),
        None => {
            return Err(ImportError::at(
                "harness.unknown_cavity",
                line,
                format!("Name the cavity of {}, such as {}:1.", plug.designator, plug.designator),
            ));
        }
    };
    if !plug.cavities.iter().any(|item| item.name == name) {
        if !new || plug.cavities.len() >= MAX_CAVITIES {
            return Err(ImportError::at("harness.unknown_cavity", line, format!("Plug {} has no cavity {name}.", plug.designator)));
        }
        plug.cavities.push(Cavity { name: name.clone(), label: String::new(), contact: None, plugged: false, nc: false });
    }
    Ok(End::Cavity { plug: plug.id, cavity: name })
}

/// `harness` with the wires of the delimited `text` added, separated by `separator`.
pub fn apply(harness: &Harness, text: &str, separator: u8) -> Result<Harness, ImportError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(ImportError {
            reason: "harness.import_too_large",
            line: None,
            message: format!("A from-to table is at most {MAX_TEXT_BYTES} bytes."),
        });
    }
    let table = parse_records(text.strip_prefix('\u{feff}').unwrap_or(text), separator, MAX_ROWS);
    if let Some(line) = table.unclosed_quote_line.or(table.data_after_quote_line) {
        return Err(ImportError::at("harness.import_invalid_table", line, "A quoted field is not closed, or text follows its closing quote."));
    }
    if table.truncated {
        return Err(ImportError { reason: "harness.import_too_large", line: None, message: format!("A from-to table has at most {MAX_ROWS} rows.") });
    }
    let mut records = table.records.into_iter();
    let header =
        records.next().ok_or_else(|| ImportError { reason: "harness.import_invalid_table", line: None, message: "The table is empty.".into() })?;
    let column = |name: &str| header.fields.iter().position(|field| field.trim().eq_ignore_ascii_case(name));
    let (from, to, size) = match (column("from"), column("to"), column("gauge")) {
        (Some(from), Some(to), Some(size)) => (from, to, size),
        _ => return Err(ImportError::at("harness.import_invalid_table", header.line_number, "The header needs From, To and Gauge columns.")),
    };
    let (designator, color, length) = (column("wire"), column("color"), column("length_mm"));
    let mut next = harness.clone();
    let mut created = BTreeSet::new();
    for record in records {
        let line = record.line_number;
        let cell = |index: Option<usize>| index.and_then(|index| record.fields.get(index)).map_or("", |text| text.trim());
        if [from, to, size].iter().all(|index| cell(Some(*index)).is_empty()) {
            continue;
        }
        if next.wires.len() >= MAX_ITEMS {
            return Err(ImportError::at("harness.import_too_large", line, format!("A harness keeps at most {MAX_ITEMS} wires.")));
        }
        let before: BTreeSet<Uuid> = next.plugs.iter().map(|plug| plug.id).collect();
        let first = end(&mut next, &created, cell(Some(from)), line)?;
        created.extend(next.plugs.iter().map(|plug| plug.id).filter(|id| !before.contains(id)));
        let second = end(&mut next, &created, cell(Some(to)), line)?;
        created.extend(next.plugs.iter().map(|plug| plug.id).filter(|id| !before.contains(id)));
        if first == second {
            return Err(ImportError::at("harness.same_cavity", line, "A wire needs two different ends."));
        }
        for end in [&first, &second] {
            if let End::Cavity { plug, cavity } = end
                && let Some(wire) = next.wire_on(*plug, cavity, None)
            {
                return Err(ImportError::at(
                    "harness.cavity_in_use",
                    line,
                    format!("{} already holds wire {}.", next.end_text(end), wire.designator),
                ));
            }
        }
        let gauge = gauge(cell(Some(size)), true).ok_or_else(|| {
            ImportError::at("harness.import_invalid_value", line, format!("Gauge {:?} is not such as 20 AWG or 0.5 mm2.", cell(Some(size))))
        })?;
        let name = match cell(designator) {
            "" => next_designator("W", next.designators()),
            name => name.to_owned(),
        };
        if !crate::harness::model::valid_designator(&name) {
            return Err(ImportError::at(
                "harness.invalid_designator",
                line,
                format!("Designator {name:?} must be 1-32 characters with no spaces or colons."),
            ));
        }
        if next.designators().any(|taken| taken.eq_ignore_ascii_case(&name)) {
            return Err(ImportError::at("harness.duplicate_designator", line, format!("Designator {name} is already used.")));
        }
        let length = match cell(length) {
            "" => None,
            typed => Some(
                length_um(typed, 3)
                    .ok_or_else(|| ImportError::at("harness.import_invalid_value", line, format!("Length_mm {typed:?} is not a length in mm.")))?,
            ),
        };
        let color = cell(color);
        if color.chars().count() > MAX_TEXT {
            return Err(ImportError::at("harness.import_invalid_value", line, format!("Color is longer than {MAX_TEXT} characters.")));
        }
        next.wires.push(Wire {
            id: fresh()?,
            designator: name,
            spec: ItemPart::default(),
            gauge,
            color: color.to_owned(),
            stripe: String::new(),
            net: None,
            od_um: None,
            from: first,
            to: second,
            length: length.map(|nominal_um| Length { nominal_um, plus_um: 0, minus_um: 0, source: LengthSource::Typed }),
            path: Vec::new(),
            group: None,
            spare: false,
            strip_um: [0; 2],
            slack_um: [0; 2],
            waypoints: Vec::new(),
            idents: Vec::new(),
        });
    }
    for plug in &mut next.plugs {
        if created.contains(&plug.id) {
            plug.cavities.sort_by(|a, b| crate::harness::model::natural(&a.name, &b.name));
        }
    }
    next.sort();
    Ok(next)
}
