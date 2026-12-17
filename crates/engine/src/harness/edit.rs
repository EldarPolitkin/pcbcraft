//! Harness edits and reads through the shared session: one revision check, one undo step.
use super::{
    commands::{CREATE, DELETE, INSPECT, RENAME},
    model::{Harness, MAX_HARNESSES},
};
use crate::{CommandError, Project, Session};
use serde_json::{Value, json};
use uuid::Uuid;

/// Find the harness a `harness` parameter names: its UUID, or its name without regard to case.
fn resolve(project: &Project, params: &Value) -> Result<Uuid, CommandError> {
    let reference = params["harness"].as_str().ok_or_else(|| CommandError::InvalidParams("`harness` must be a harness UUID or name.".into()))?;
    if let Ok(id) = Uuid::parse_str(reference)
        && project.harness(id).is_some()
    {
        return Ok(id);
    }
    let name = reference.to_lowercase();
    project
        .harnesses()
        .find(|harness| harness.name.to_lowercase() == name)
        .map(|harness| harness.id)
        .ok_or_else(|| CommandError::InvalidParams(format!("Unknown harness {reference}.")))
}

/// Read and check the `name` parameter: a valid name that no other harness uses, without regard to case.
fn new_name(project: &Project, params: &Value, renamed: Option<Uuid>) -> Result<String, CommandError> {
    let name = params["name"].as_str().ok_or_else(|| CommandError::InvalidParams("Missing harness name.".into()))?.to_owned();
    crate::named_catalog::validate_name("harness", &name).map_err(CommandError::InvalidParams)?;
    let key = name.to_lowercase();
    if let Some(other) = project.harnesses().find(|harness| Some(harness.id) != renamed && harness.name.to_lowercase() == key) {
        return Err(CommandError::InvalidParams(format!("A harness named {} already exists.", other.name)));
    }
    Ok(name)
}

impl Session {
    /// Run `harness.create`, `harness.rename` or `harness.delete` as one undo step. A rename to
    /// the current name publishes nothing. The project adopts the folder layout on its first harness.
    pub(crate) fn edit_harness(&mut self, command: &str, params: &Value) -> Result<(), CommandError> {
        self.check_revision(params)?;
        let original = self.open_project()?;
        let next = match command {
            CREATE => {
                if original.harnesses().len() >= MAX_HARNESSES {
                    return Err(CommandError::CapExceeded(format!("A project keeps at most {MAX_HARNESSES} harnesses.")));
                }
                let name = new_name(original, params, None)?;
                original.group_candidate()?.with_harness(Harness::new(crate::fresh_id()?, name))
            }
            RENAME => {
                let id = resolve(original, params)?;
                let name = new_name(original, params, Some(id))?;
                let Some(previous) = original.harness(id) else { return Err(CommandError::InvalidParams("Unknown harness.".into())) };
                if previous.name == name {
                    return Ok(());
                }
                original.with_harness(Harness { name, ..previous.clone() })
            }
            DELETE => original.without_harness(resolve(original, params)?),
            _ => return Err(CommandError::Unavailable(format!("{command} is not a harness edit."))),
        };
        super::model::validate(next.harnesses()).map_err(CommandError::InvalidParams)?;
        self.change(next)
    }

    /// Answer `harness.list` (ID, name, revision and item counts per harness) or `harness.inspect`
    /// (one harness in full), with the session revision.
    pub(crate) fn harness_query(&self, command: &str, params: &Value) -> Result<Value, CommandError> {
        let project = self.open_project()?;
        if command == INSPECT {
            let id = resolve(project, params)?;
            return Ok(json!({"revision":self.revision(),"harness":project.harness(id)}));
        }
        let harnesses: Vec<_> = project
            .harnesses()
            .map(|harness| {
                json!({"id":harness.id,"name":harness.name,"revision":harness.revision,"plugs":harness.plugs.len(),"wires":harness.wires.len()})
            })
            .collect();
        Ok(json!({"revision":self.revision(),"harnesses":harnesses}))
    }

    /// The ID of the one harness in this project that `before` lacks, for the `harness.create` reply.
    pub(crate) fn created_harness(&self, before: &[Uuid]) -> Option<Uuid> {
        self.project.as_ref()?.harnesses().map(|harness| harness.id).find(|id| !before.contains(id))
    }

    /// The IDs of the open project's harnesses, empty when no project is open.
    pub(crate) fn harness_ids(&self) -> Vec<Uuid> {
        self.project.as_ref().map(|project| project.harnesses().map(|harness| harness.id).collect()).unwrap_or_default()
    }
}
