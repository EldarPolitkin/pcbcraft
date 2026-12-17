//! The `harness.*` command descriptors. GUI and MCP run the same commands through the
//! ordinary engine catalog; edits take `expected_revision` and are one undo step each.
use crate::{Command, EXPECTED_REVISION, Param, ParamKind};
use serde_json::{Value, json};

/// Create an empty harness.
pub const CREATE: &str = "harness.create";
/// Rename a harness.
pub const RENAME: &str = "harness.rename";
/// Delete a harness and everything in it.
pub const DELETE: &str = "harness.delete";
/// List the project's harnesses.
pub const LIST: &str = "harness.list";
/// Read one harness in full.
pub const INSPECT: &str = "harness.inspect";

/// The longest harness reference a parameter accepts: a UUID or a name.
const MAX_REFERENCE: usize = 200;

/// Harness command parameters with their own bounds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Parameter {
    /// A harness UUID or its name.
    Harness,
}

impl Parameter {
    /// The parameter's JSON schema.
    pub(crate) fn schema(self) -> Value {
        match self {
            Self::Harness => json!({"type":"string","minLength":1,"maxLength":MAX_REFERENCE}),
        }
    }

    /// Check a raw value against the schema's bounds before the command reads it.
    pub(crate) fn validate(self, value: &Value) -> Result<(), &'static str> {
        match self {
            Self::Harness if value.as_str().is_some_and(|text| !text.is_empty() && text.chars().count() <= MAX_REFERENCE) => Ok(()),
            Self::Harness => Err("must be a harness UUID or name"),
        }
    }
}

const HARNESS: Param =
    Param { name: "harness", required: true, summary: "Harness UUID from harness.list, or its name", kind: ParamKind::Harness(Parameter::Harness) };

/// Whether `id` is a harness command that only reads.
pub(crate) fn is_read(id: &str) -> bool {
    matches!(id, LIST | INSPECT)
}

/// Commands are discoverable by GUI and MCP through the ordinary engine catalog.
pub(crate) const COMMANDS: [Command; 5] = [
    Command {
        id: CREATE,
        title: "Create Harness",
        summary: "Create an empty wire harness in the project, at revision A, in one undo step. Names are 1-200 characters and unique in the project without regard to case. Returns the new harness ID in `harness`.",
        params: &[EXPECTED_REVISION, Param { name: "name", required: true, summary: "Harness name", kind: ParamKind::Text }],
    },
    Command {
        id: RENAME,
        title: "Rename Harness",
        summary: "Rename a harness in one undo step. Its ID and contents are unchanged.",
        params: &[EXPECTED_REVISION, HARNESS, Param { name: "name", required: true, summary: "New harness name", kind: ParamKind::Text }],
    },
    Command {
        id: DELETE,
        title: "Delete Harness",
        summary: "Delete a harness and everything in it, in one undo step.",
        params: &[EXPECTED_REVISION, HARNESS],
    },
    Command {
        id: LIST,
        title: "List Harnesses",
        summary: "List the project's harnesses with their ID, name, revision and item counts. Edits nothing.",
        params: &[],
    },
    Command { id: INSPECT, title: "Inspect Harness", summary: "Read one harness in full, as stored. Edits nothing.", params: &[HARNESS] },
];
