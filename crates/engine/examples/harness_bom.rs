//! Print the harness BOM of a WireViz YAML file as TSV: `harness_bom <file.yml>`. It imports the
//! file into a new headless project with `harness.import_wireviz` and writes the bytes of
//! `harness.export {kind: bom, format: tsv}` to stdout. Errors go to stderr with exit code 1.
use pcbcraft_engine::{
    Session,
    harness::commands::{EXPORT, IMPORT_WIREVIZ},
};
use serde_json::json;
use std::io::Write;

/// Import the file named by the first argument and print its BOM.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("usage: harness_bom <file.yml>")?;
    let yaml = std::fs::read_to_string(&path)?;
    let mut session = Session::default();
    session.apply("project.new", &json!({}))?;
    session.apply(IMPORT_WIREVIZ, &json!({"name": "harness", "yaml": yaml, "expected_revision": session.revision()}))?;
    let reply = session.execute(EXPORT, &json!({"harness": "harness", "kind": "bom", "format": "tsv"}))?;
    let contents = reply["file"]["contents"].as_str().ok_or("the export returned no text")?;
    std::io::stdout().write_all(contents.as_bytes())?;
    Ok(())
}
