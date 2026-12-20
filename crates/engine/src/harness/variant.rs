//! Harness variants: builds of one harness that omit items or swap their parts. A variant is
//! stored as the item UUIDs it omits and the parts it replaces; a read with `variant` applies it
//! to a copy, so the BOM, the outputs and the check of a variant need no variant logic of their own.
//!
//! A variant may also give a wire ends of its own (`ends`): a wire end moved while a variant is
//! edited belongs to that variant, so the full harness and the other variants keep theirs. Bend
//! points and positions are the one drawing of the harness, the same in every variant.
use super::{
    edit::{item_id, item_part, prune, refuse},
    model::{End, Harness, HarnessVariant, ItemPart, VariantEnds},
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
            if let Some(ends) = variant.ends.get(&wire.id) {
                wire.from = ends.from.clone().unwrap_or_else(|| wire.from.clone());
                wire.to = ends.to.clone().unwrap_or_else(|| wire.to.clone());
            }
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
        // A wire this variant ends elsewhere leaves a route that no longer joins its ends.
        let moved = |wire: &super::model::Wire| variant.ends.contains_key(&wire.id) && !wire.path.is_empty();
        let unfit: Vec<Uuid> =
            next.wires.iter().filter(|wire| moved(wire) && super::geometry::route(&next, wire, &wire.path).is_err()).map(|wire| wire.id).collect();
        next.wires.iter_mut().filter(|wire| unfit.contains(&wire.id)).for_each(super::drawing::unroute);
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

/// The harness after a wire-end edit made in variant `reference`: `edit` runs on the harness as
/// the variant builds it, so a cavity is free when that build has no wire on it, and the ends it
/// moves are stored in the variant. An end moved back to where the full harness has it is
/// dropped from the variant. Nothing else of the harness changes.
pub(super) fn reconnect(
    harness: &Harness,
    reference: &str,
    edit: impl FnOnce(&Harness) -> Result<Harness, CommandError>,
) -> Result<Harness, CommandError> {
    let unknown = || refuse("harness.unknown_variant", format!("Harness {} has no variant {reference}.", harness.name));
    let found = harness.variant(reference).ok_or_else(unknown)?.id;
    let view = harness.for_variant(reference).ok_or_else(unknown)?;
    let edited = edit(&view)?;
    let mut next = harness.clone();
    let Some(variant) = next.variants.iter_mut().find(|variant| variant.id == found) else { return Err(unknown()) };
    for now in &edited.wires {
        let (Some(was), Some(stored)) = (view.wires.iter().find(|wire| wire.id == now.id), harness.wires.iter().find(|wire| wire.id == now.id))
        else {
            continue;
        };
        let mut own = variant.ends.remove(&now.id).unwrap_or_default();
        if now.from != was.from {
            own.from = (now.from != stored.from).then(|| now.from.clone());
        }
        if now.to != was.to {
            own.to = (now.to != stored.to).then(|| now.to.clone());
        }
        if own != VariantEnds::default() {
            variant.ends.insert(now.id, own);
        }
    }
    Ok(next)
}

/// Refuse `harness.set_item` with `variant` unless it only moves the ends of one wire: nothing
/// else of an item differs between variants this way.
pub(super) fn only_ends(harness: &Harness, params: &Value) -> Result<(), CommandError> {
    let fields = params["fields"].as_object();
    let ends = fields.is_some_and(|fields| !fields.is_empty() && fields.keys().all(|name| name == "from" || name == "to"));
    if ends && harness.wire(params["item"].as_str().unwrap_or_default()).is_some() {
        return Ok(());
    }
    Err(CommandError::InvalidParams("With `variant`, harness.set_item moves only the from and to of a wire; change other fields without it.".into()))
}

/// Drop what a variant holds for items the harness no longer has, then refuse the edit when a
/// wire end a variant moved now lands on a cavity that is gone, sealed or holds another wire in
/// that build. So an edit of the full harness never breaks a variant.
pub(super) fn settle(harness: &mut Harness) -> Result<(), CommandError> {
    prune_variants(harness);
    for variant in harness.variants.iter().filter(|variant| !variant.ends.is_empty()) {
        let Some(view) = harness.for_variant(&variant.id.to_string()) else { continue };
        for wire in view.wires.iter().filter(|wire| variant.ends.contains_key(&wire.id)) {
            for end in [&wire.from, &wire.to] {
                let End::Cavity { plug, cavity } = end else { continue };
                let (name, at) = (&variant.name, view.end_text(end));
                if let Some(other) = view.wire_on(*plug, cavity, Some(wire.id)) {
                    let message = format!(
                        "In variant {name}, {at} would hold wire {} and wire {}; move one of them in that variant first.",
                        wire.designator, other.designator
                    );
                    return Err(refuse("harness.cavity_in_use", message));
                }
                match view.plugs.iter().find(|item| item.id == *plug).and_then(|item| item.cavity(Some(cavity))) {
                    None => {
                        let message =
                            format!("Variant {name} ends wire {} on {at}, which would be gone; move that end in the variant first.", wire.designator);
                        return Err(refuse("harness.unknown_cavity", message));
                    }
                    Some(found) if found.plugged => {
                        let message = format!("Variant {name} ends wire {} on {at}; a cavity plug cannot seal it.", wire.designator);
                        return Err(refuse("harness.cavity_in_use", message));
                    }
                    Some(_) => {}
                }
            }
        }
    }
    Ok(())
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
    let mut variant = HarnessVariant {
        id: crate::fresh_id()?,
        name: name(harness, &params["name"], None)?,
        omit: BTreeSet::new(),
        replace: BTreeMap::new(),
        ends: BTreeMap::new(),
    };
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

/// Drop items the harness no longer has from every variant's omit list and replace map, and the
/// ends a variant gives a deleted wire or puts on a deleted plug or splice.
pub(super) fn prune_variants(harness: &mut Harness) {
    let items = harness.variant_items();
    let wires: BTreeSet<Uuid> = harness.wires.iter().map(|wire| wire.id).collect();
    let gone = |end: &mut End| match end {
        End::Cavity { plug, .. } => !items.contains(plug),
        End::Splice { splice } => !items.contains(splice),
        End::Open => false,
    };
    for variant in &mut harness.variants {
        variant.omit.retain(|id| items.contains(id));
        variant.replace.retain(|id, _| items.contains(id));
        variant.ends.retain(|id, ends| {
            ends.from.take_if(gone);
            ends.to.take_if(gone);
            wires.contains(id) && *ends != VariantEnds::default()
        });
    }
}
