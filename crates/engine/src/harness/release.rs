//! Harness release: freeze the current revision with the SHA-256 digest of its document, move
//! to the next revision letter, and build the full output set stamped with the released revision.
use super::{
    check::{self, Severity},
    edit::refuse,
    model::{Harness, Release},
    outputs::{self, Output},
};
use crate::{CommandError, Project, board::assembly::bom::BomFile, library::sources::Catalog};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// The outputs a release writes, as `harness.export` kind and format, in order.
pub const RELEASE_OUTPUTS: [(&str, &str); 8] = [
    ("bom", "tsv"),
    ("loading_tables", "pdf"),
    ("formboard", "pdf"),
    ("test_netlist", "csv"),
    ("cut_list", "csv"),
    ("labels", "pdf"),
    ("wiring_pdf", "pdf"),
    ("layout_pdf", "pdf"),
];

/// The revision after `revision`: A..Z, then AA, AB, ..., ZZ, AAA. Anything but capital letters restarts at A.
pub fn next_revision(revision: &str) -> String {
    if revision.is_empty() || !revision.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return super::model::FIRST_REVISION.into();
    }
    let mut letters = revision.as_bytes().to_vec();
    for letter in letters.iter_mut().rev() {
        if *letter < b'Z' {
            *letter += 1;
            return String::from_utf8_lossy(&letters).into_owned();
        }
        *letter = b'A';
    }
    format!("A{}", String::from_utf8_lossy(&letters))
}

/// Whether `date` is a calendar date `YYYY-MM-DD` with a month 1-12 and a day 1-31.
pub(crate) fn valid_date(date: &str) -> bool {
    let parts: Vec<&str> = date.split('-').collect();
    let number =
        |text: &str, len: usize| (text.len() == len && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse::<u32>().ok()).flatten();
    matches!(parts.as_slice(), [year, month, day]
        if number(year, 4).is_some() && number(month, 2).is_some_and(|month| (1..=12).contains(&month)) && number(day, 2).is_some_and(|day| (1..=31).contains(&day)))
}

/// Today's date `YYYY-MM-DD` in UTC, from the system clock.
fn today() -> String {
    let seconds = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The SHA-256 of the stored document of `harness` without its releases, as lowercase hex.
fn digest(harness: &Harness) -> Result<String, CommandError> {
    let bytes = Harness { releases: Vec::new(), ..harness.clone() }.encode().map_err(CommandError::Unavailable)?;
    Ok(Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The harness after `harness.release`: the current revision appended to the releases with its
/// digest, date and note, and the revision moved on. Refused with `harness.release_blocked`, naming
/// the error codes, while the check finds an error on the full harness or on any variant.
pub(crate) fn run(project: &Project, harness: &Harness, libraries: &Catalog, params: &Value) -> Result<Harness, CommandError> {
    let builds = std::iter::once((None, harness.clone()))
        .chain(harness.variants.iter().filter_map(|variant| Some((Some(&variant.name), harness.for_variant(&variant.name)?))));
    let mut blocked = Vec::new();
    for (variant, build) in builds {
        let codes: BTreeSet<&str> =
            check::run(project, &build, libraries).iter().filter(|finding| finding.severity == Severity::Error).map(|finding| finding.code).collect();
        if !codes.is_empty() {
            let codes = codes.into_iter().collect::<Vec<_>>().join(", ");
            blocked.push(variant.map_or(codes.clone(), |variant| format!("variant {variant}: {codes}")));
        }
    }
    if !blocked.is_empty() {
        return Err(refuse(
            "harness.release_blocked",
            format!("Harness {} has check errors ({}); fix them, then release.", harness.name, blocked.join("; ")),
        ));
    }
    let date = params["date"].as_str().map_or_else(today, str::to_owned);
    let note = params["note"].as_str().map(str::trim).unwrap_or_default().to_owned();
    let mut next = harness.clone();
    next.releases.push(Release { revision: harness.revision.clone(), digest: digest(harness)?, date, note });
    next.revision = next_revision(&harness.revision);
    // Build the output set now, so a release whose outputs cannot be written is refused, not half done.
    reply(&super::edit::refreshed(project, &next), libraries)?;
    Ok(next)
}

/// The harness as its last release left it: the released revision letter, so its outputs read
/// `Rev <revision> - released <date>`. `None` before the first release.
pub fn as_released(harness: &Harness) -> Option<Harness> {
    let release = harness.releases.last()?;
    Some(Harness { revision: release.revision.clone(), ..harness.clone() })
}

/// The full output set of the last release of `harness`, named `<harness>-rev-<revision>-<kind>.<format>`;
/// empty before the first release.
fn files(harness: &Harness, libraries: &Catalog) -> Result<Vec<BomFile>, CommandError> {
    let Some(released) = as_released(harness) else { return Ok(Vec::new()) };
    let tag = format!("rev-{}", released.revision);
    RELEASE_OUTPUTS
        .iter()
        .map(|(kind, format)| {
            outputs::export_tagged(&released, libraries, kind, &json!({"format":format}), Some(&tag)).map(|Output { file, .. }| file)
        })
        .collect()
}

/// The `harness.release` reply fields of the last release of `harness`: `release` and `files`.
pub(crate) fn reply(harness: &Harness, libraries: &Catalog) -> Result<Value, CommandError> {
    let files: Vec<Value> = files(harness, libraries)?.iter().map(BomFile::reply).collect();
    Ok(json!({"release":harness.releases.last(),"files":files}))
}

/// The output set of the last release of `harness` as one ZIP named `<harness>-rev-<revision>.zip`,
/// with fixed timestamps so the same release gives the same bytes. `None` before the first release.
pub(crate) fn archive(harness: &Harness, libraries: &Catalog) -> Result<Option<BomFile>, CommandError> {
    use std::io::Write as _;
    use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};
    let Some(released) = as_released(harness) else { return Ok(None) };
    let options = SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    let fail = |error: &dyn std::fmt::Display| CommandError::Unavailable(error.to_string());
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for file in files(harness, libraries)? {
        writer.start_file(&file.name, options).map_err(|error| fail(&error))?;
        writer.write_all(&file.bytes).map_err(|error| fail(&error))?;
    }
    let bytes = writer.finish().map_err(|error| fail(&error))?.into_inner();
    let name = format!("{}.zip", crate::board::assembly::stem(&released.name, Some(&format!("rev-{}", released.revision))));
    Ok(Some(BomFile { name, bytes }))
}
