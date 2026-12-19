//! Wire harnesses as project data. Each harness is one document, `harnesses/<uuid>.json`,
//! registered in the project entry point. The `harness.*` commands edit and read them through
//! the shared session, so the GUI and MCP share one revision check and one undo history.
pub(crate) mod bom;
pub mod catalog;
pub mod check;
pub mod commands;
pub mod config;
pub mod drawing;
pub(crate) mod edit;
pub mod face;
pub mod geometry;
pub mod import;
pub mod library;
pub mod model;
pub(crate) mod outputs;
pub mod release;
pub(crate) mod sync;
#[cfg(test)]
mod tests;
pub(crate) mod trace;
pub mod units;
pub mod variant;
pub mod wiring;

use crate::Project;
pub use model::Harness;
use std::sync::Arc;
use uuid::Uuid;

impl Project {
    /// The project's harnesses in ID order.
    pub fn harnesses(&self) -> impl ExactSizeIterator<Item = &Harness> + '_ {
        self.harnesses.values().map(Arc::as_ref)
    }

    /// The harness with this ID, if the project has it.
    pub fn harness(&self, id: Uuid) -> Option<&Harness> {
        self.harnesses.get(&id).map(Arc::as_ref)
    }

    /// The harness `id` as `harness.inspect` shows it: board mates report the footprint's current
    /// reference and a wire with no net of its own takes the net of the mated pad it ends on.
    pub fn inspected_harness(&self, id: Uuid) -> Option<Harness> {
        self.harness(id).map(|harness| edit::refreshed(self, harness))
    }

    /// The project with `harness` added or replaced. Other harnesses stay shared with this snapshot.
    pub(crate) fn with_harness(&self, harness: Harness) -> Project {
        let mut next = self.clone();
        Arc::make_mut(&mut next.harnesses).insert(harness.id, Arc::new(harness));
        next
    }

    /// The project without the harness `id`.
    pub(crate) fn without_harness(&self, id: Uuid) -> Project {
        let mut next = self.clone();
        Arc::make_mut(&mut next.harnesses).remove(&id);
        next
    }
}
