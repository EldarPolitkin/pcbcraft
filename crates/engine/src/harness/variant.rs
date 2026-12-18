//! Harness variants: builds of one harness that omit items or swap their parts. A variant is
//! stored as the item UUIDs it omits and the parts it replaces; a read with `variant` applies it
//! to a copy, so the BOM, the outputs and the check of a variant need no variant logic of their own.
use super::{
    edit::{item_id, item_part, prune, refuse},
    model::{End, Harness, HarnessVariant, ItemPart},
};
use crate::CommandError;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// The most variants one harness keeps.
pub const MAX_VARIANTS: usize = 64;

impl Harness {
    /// The variant a reference names: its UUID or its name, without regard to case.
    pub fn variant(&self, reference: &str) -> Option<&HarnessVariant> {
        let id = Uuid::parse_str(reference).ok();
        self.variants.iter().find(|variant| Some(variant.id) == id || variant.name.to_lowercase() == reference.to_lowercase())
    }

    /// This harness as variant `reference` builds it, or `None` when it has no such variant.
    /// Omitted items leave, a wire end on an omitted plug or splice becomes open, groups lose
    /// omitted members (an empty group goes), and a replaced item takes the variant's part.
    pub fn for_variant(&self, reference: &str) -> Option<Harness> {
        let variant = self.variant(reference)?;
        let (omit, replace) = (&variant.omit, &variant.replace);
        let mut next = self.clone();
        next.plugs.retain(|plug| !omit.contains(&plug.id));
        next.wires.retain(|wire| !omit.contains(&wire.id));
        next.groups.retain(|group| !omit.contains(&group.id));
        next.splices.retain(|splice| !omit.contains(&splice.id));
        next.clips.retain(|clip| !omit.contains(&clip.id));
        next.labels.retain(|label| !omit.contains(&label.id));
        next.inlines.retain(|inline| !omit.contains(&inline.id));
        next.frames.retain(|frame| !omit.contains(&frame.id));
        for segment in &mut next.segments {
            segment.coverings.retain(|covering| !omit.contains(&covering.id));
        }
        for wire in &mut next.wires {
            for end in [&mut wire.from, &mut wire.to] {
                let gone = match end {
                    End::Cavity { plug, .. } => omit.contains(plug),
                    End::Splice { splice } => omit.contains(splice),
                    End::Open => false,
                };
                if gone {
                    *end = End::Open;
                }
            }
        }
        prune(&mut next);
        let swap = |id: &Uuid, item: &mut ItemPart| {
            if let Some(part) = replace.get(id) {
                *item = part.clone();
            }
        };
        next.plugs.iter_mut().for_each(|plug| swap(&plug.id, &mut plug.item));
        next.wires.iter_mut().for_each(|wire| swap(&wire.id, &mut wire.spec));
        next.groups.iter_mut().for_each(|group| swap(&group.id, &mut group.item));
        next.splices.iter_mut().for_each(|splice| swap(&splice.id, &mut splice.item));
        next.clips.iter_mut().for_each(|clip| swap(&clip.id, &mut clip.item));
        next.labels.iter_mut().for_each(|label| swap(&label.id, &mut label.item));
        next.inlines.iter_mut().for_each(|inline| swap(&inline.id, &mut inline.item));
        next.frames.iter_mut().for_each(|frame| swap(&frame.id, &mut frame.item));
        for covering in next.segments.iter_mut().flat_map(|segment| segment.coverings.iter_mut()) {
            swap(&covering.id, &mut covering.item);
        }
        Some(next)
    }

    /// The IDs of every plug, wire, group, splice, clip, label and covering, which variants name.
    pub(crate) fn variant_items(&self) -> BTreeSet<Uuid> {
        let coverings = self.segments.iter().flat_map(|segment| segment.coverings.iter().map(|covering| covering.id));
        self.designated().map(|(id, _)| id).chain(coverings).collect()
    }
}

/// The harness a read sees: `harness` itself, or the variant `params["variant"]` names, refused
/// with `harness.unknown_variant` when it has none of that name.
pub(crate) fn chosen(harness: Harness, params: &Value) -> Result<Harness, CommandError> {
    match params["variant"].as_str() {
        None => Ok(harness),
        Some(name) => {
            harness.for_variant(name).ok_or_else(|| refuse("harness.unknown_variant", format!("Harness {} has no variant {name}.", harness.name)))
        }
    }
}

/// Read and check a variant name: non-blank and unused by another variant without regard to case.
fn name(harness: &Harness, value: &Value, except: Option<Uuid>) -> Result<String, CommandError> {
    let name = value.as_str().map(str::trim).unwrap_or_default();
    if name.is_empty() {
        return Err(CommandError::InvalidParams("A variant needs a name.".into()));
    }
    if harness.variants.iter().any(|variant| Some(variant.id) != except && variant.name.to_lowercase() == name.to_lowercase()) {
        return Err(refuse("harness.duplicate_variant", format!("Harness {} already has a variant {name}.", harness.name)));
    }
    Ok(name.to_owned())
}

/// Set the variant's omit list and replace map from `params`, where given; each replaces the whole set.
fn fill(harness: &Harness, variant: &mut HarnessVariant, params: &Value) -> Result<(), CommandError> {
    if let Some(items) = params["omit"].as_array() {
        variant.omit = items.iter().filter_map(Value::as_str).map(|reference| item_id(harness, reference)).collect::<Result<_, _>>()?;
    }
    if let Some(parts) = params["replace"].as_object() {
        variant.replace = parts
            .iter()
            .map(|(reference, part)| Ok((item_id(harness, reference)?, item_part(part)?)))
            .collect::<Result<BTreeMap<_, _>, CommandError>>()?;
    }
    Ok(())
}

/// The harness after `harness.add_variant`.
pub(super) fn add(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    if harness.variants.len() >= MAX_VARIANTS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_VARIANTS} variants.")));
    }
    let mut variant =
        HarnessVariant { id: crate::fresh_id()?, name: name(harness, &params["name"], None)?, omit: BTreeSet::new(), replace: BTreeMap::new() };
    fill(harness, &mut variant, params)?;
    let mut next = harness.clone();
    next.variants.push(variant);
    Ok(next)
}

/// The harness after `harness.set_variant`: the variant renamed, its sets replaced, or deleted.
pub(super) fn set(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["variant"].as_str().unwrap_or_default();
    let Some(index) = harness.variant(reference).and_then(|found| harness.variants.iter().position(|variant| variant.id == found.id)) else {
        return Err(refuse("harness.unknown_variant", format!("Harness {} has no variant {reference}.", harness.name)));
    };
    let mut next = harness.clone();
    if params["delete"].as_bool() == Some(true) {
        next.variants.remove(index);
        return Ok(next);
    }
    let mut variant = harness.variants[index].clone();
    if !params["name"].is_null() {
        variant.name = name(harness, &params["name"], Some(variant.id))?;
    }
    fill(harness, &mut variant, params)?;
    next.variants[index] = variant;
    Ok(next)
}

/// Drop items the harness no longer has from every variant's omit list and replace map.
pub(super) fn prune_variants(harness: &mut Harness) {
    let items = harness.variant_items();
    for variant in &mut harness.variants {
        variant.omit.retain(|id| items.contains(id));
        variant.replace.retain(|id, _| items.contains(id));
    }
}
