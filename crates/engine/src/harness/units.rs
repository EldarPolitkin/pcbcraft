//! Typed lengths: a length field reads a sum of terms such as `40 + 30 + 40`, each term one or
//! more numbers with units such as `1m 20cm` or `5' 3"`. A number with no unit is millimetres.
use super::model::Um;

/// Micrometres per unit, for the units a length field reads.
fn unit_um(unit: &str) -> Option<f64> {
    Some(match unit {
        "" | "mm" => 1_000.0,
        "um" | "µm" => 1.0,
        "cm" => 10_000.0,
        "m" => 1_000_000.0,
        "in" | "\"" => 25_400.0,
        "ft" | "'" => 304_800.0,
        _ => return None,
    })
}

/// Read a typed length in micrometres: terms joined by `+`, each one or more numbers each with an
/// optional unit (`mm`, `cm`, `m`, `um`, `in` or `"`, `ft` or `'`), such as `40 + 30 + 40`,
/// `1m 20cm` or `5' 3"`. A bare number is millimetres. The sum is rounded to the micrometre and
/// must be 0 to 1 km; an empty text, an unknown unit or a negative number is refused with a message.
pub fn parse_length_um(text: &str) -> Result<Um, String> {
    let mut total = 0.0_f64;
    for term in text.split('+') {
        let term = term.trim();
        if term.is_empty() {
            return Err(format!("Type a length such as 40 + 30, 1m 20cm or 5' 3\" (read \"{text}\")."));
        }
        let mut rest = term;
        while !rest.is_empty() {
            let number_end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
            let number: f64 = rest[..number_end].parse().map_err(|_| format!("\"{term}\" does not start with a number."))?;
            rest = rest[number_end..].trim_start();
            let unit_end = rest.find(|c: char| c.is_ascii_digit() || c == '.' || c.is_whitespace()).unwrap_or(rest.len());
            let unit = &rest[..unit_end];
            let scale = unit_um(&unit.to_lowercase()).ok_or_else(|| format!("Unknown unit \"{unit}\"; use mm, cm, m, in or ft."))?;
            rest = rest[unit_end..].trim_start();
            total += number * scale;
        }
    }
    let um = total.round();
    if !um.is_finite() || um > super::commands::MAX_UM as f64 {
        return Err("A length must be 0 to 1 km.".into());
    }
    Ok(um as Um)
}

#[cfg(test)]
mod tests {
    use super::parse_length_um;

    #[test]
    fn sums_of_millimetres() {
        assert_eq!(parse_length_um("40 + 30 + 40"), Ok(110_000));
        assert_eq!(parse_length_um("300"), Ok(300_000));
        assert_eq!(parse_length_um(" 12.5 "), Ok(12_500));
    }

    #[test]
    fn metric_units_mix() {
        assert_eq!(parse_length_um("1m 20cm"), Ok(1_200_000));
        assert_eq!(parse_length_um("1m20cm"), Ok(1_200_000));
        assert_eq!(parse_length_um("1.2 m + 5 mm"), Ok(1_205_000));
        assert_eq!(parse_length_um("250 um"), Ok(250));
    }

    #[test]
    fn feet_and_inches() {
        assert_eq!(parse_length_um("5' 3\""), Ok(1_600_200));
        assert_eq!(parse_length_um("2 ft + 1 in"), Ok(635_000));
    }

    #[test]
    fn bad_texts_are_refused() {
        for text in ["", "abc", "5 parsecs", "1 + ", "-3", "1..2"] {
            assert!(parse_length_um(text).is_err(), "{text} should be refused");
        }
        assert!(parse_length_um("2000 m").is_err(), "over 1 km");
    }
}
