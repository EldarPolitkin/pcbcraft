//! The harness document: plugs, wires, groups, splices, the node and segment topology and their
//! dressing, stored as one pretty JSON document per harness. Every item has a stable UUID and,
//! where people name it, a designator. References between items use the UUID. Lengths are
//! integer micrometres, like board coordinates, so a save has no float noise. Every collection
//! is optional in the stored document, so an empty harness stays a few lines and documents
//! written before a feature existed still load.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// A length or a coordinate in integer micrometres.
pub type Um = i64;

/// The native document format of one harness.
pub const FORMAT: &str = "pcbcraft-harness/1";
/// The most harnesses one project keeps.
pub const MAX_HARNESSES: usize = 128;
/// The revision letter a new harness starts at.
pub const FIRST_REVISION: &str = "A";

/// Whether a vector is empty, for `skip_serializing_if`.
fn empty<T>(items: &[T]) -> bool {
    items.is_empty()
}

/// Whether a count is zero, for `skip_serializing_if`.
fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// Whether a turn is zero, for `skip_serializing_if`.
fn is_zero_u16(value: &u16) -> bool {
    *value == 0
}

/// The name of the shell cavity a plug gains for a screen or a drain; it counts as no pin.
pub const SHELL: &str = "shell";

/// One wire harness of the project.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Harness {
    /// Stable identity, also the document file name.
    pub id: Uuid,
    pub name: String,
    /// The drawing revision letter, `A` for a new harness.
    pub revision: String,
    #[serde(default, skip_serializing_if = "empty")]
    pub releases: Vec<Release>,
    #[serde(default, skip_serializing_if = "empty")]
    pub plugs: Vec<Plug>,
    #[serde(default, skip_serializing_if = "empty")]
    pub wires: Vec<Wire>,
    #[serde(default, skip_serializing_if = "empty")]
    pub groups: Vec<Group>,
    #[serde(default, skip_serializing_if = "empty")]
    pub splices: Vec<Splice>,
    #[serde(default, skip_serializing_if = "empty")]
    pub nodes: Vec<Node>,
    #[serde(default, skip_serializing_if = "empty")]
    pub segments: Vec<Segment>,
    #[serde(default, skip_serializing_if = "empty")]
    pub clips: Vec<Clip>,
    #[serde(default, skip_serializing_if = "empty")]
    pub labels: Vec<Label>,
    #[serde(default, skip_serializing_if = "empty")]
    pub variants: Vec<HarnessVariant>,
    /// Diodes and resistors inline on wires, Batch 18.
    #[serde(default, skip_serializing_if = "empty")]
    pub inlines: Vec<Inline>,
    /// Notes and pictures on the wiring canvas, Batch 18.
    #[serde(default, skip_serializing_if = "empty")]
    pub notes: Vec<Note>,
    /// Named frames around plugs: a device or a region, Batch 18.
    #[serde(default, skip_serializing_if = "empty")]
    pub frames: Vec<Frame>,
}

/// What a harness item is bought as: an optional native part plus inline description,
/// manufacturer and part number, so items without a footprint still list in the BOM.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemPart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<crate::netlist::DefinitionRef>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub manufacturer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mpn: String,
    /// The internal part number (PPN) copied from the picked manufacturer part; not written when empty.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ppn: String,
    /// The part configuration a plug's housing part loads its accessories from (empty: none).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub config: String,
}

/// A connector housing or a terminal at a wire end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plug {
    pub id: Uuid,
    /// Optional reference photograph, embedded in the document as a bounded static PNG.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "super::wiring::deserialize_plug_photo")]
    pub photo: Option<std::sync::Arc<str>>,
    pub designator: String,
    pub kind: PlugKind,
    #[serde(default)]
    pub item: ItemPart,
    #[serde(default, skip_serializing_if = "empty")]
    pub cavities: Vec<Cavity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mates: Option<Mate>,
    #[serde(default, skip_serializing_if = "empty")]
    pub accessories: Vec<Accessory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[Um; 2]>,
    /// How a terminal is drawn on the layout; `None` lets the drawing guess from the description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_kind: Option<TerminalKind>,
    /// The wiring card's turn in degrees: 0, 90, 180 or 270. 0 and 90 put the wires on the
    /// right, 180 and 270 on the left; 90 and 270 also reverse the cavity order.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub rotation: u16,
    /// The wiring card's width in canvas points; `None` is the default width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_width: Option<u32>,
}

/// The shape of a terminal at a wire end, for the layout drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalKind {
    Ring,
    Spade,
    Ferrule,
    QuickConnect,
    Loose,
}

impl TerminalKind {
    /// The kind a snake_case name gives, such as `quick_connect`.
    pub fn parse(name: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(name.to_owned())).ok()
    }
}

/// Whether a plug is a multi-cavity connector or a single terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlugKind {
    Connector,
    Terminal,
}

/// One cavity of a plug, by its pin name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cavity {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contact: Option<ItemPart>,
    /// A cavity plug seals an empty cavity.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plugged: bool,
    /// Marked not connected: no wire should end here (`nc_cavity_wired` flags one that does).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nc: bool,
}

/// An item bought with a plug, such as a backshell or a seal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Accessory {
    pub item: ItemPart,
    pub qty: Qty,
    pub unit: String,
}

/// How many of an accessory a plug needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Qty {
    Fixed(u32),
    PerPopulated,
    PerCavity,
    PerEmpty,
}

/// The board header a plug mates with, and which pad each cavity meets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mate {
    pub board: crate::board::view::BoardTarget,
    /// The board placement ID `footprint-N`, which survives a reference rename.
    pub footprint: String,
    /// The footprint's reference when the mate was last written; reads report the current one.
    pub reference: String,
    #[serde(default)]
    pub pin_map: BTreeMap<String, String>,
}

/// Where a wire end lands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum End {
    Cavity { plug: Uuid, cavity: String },
    Splice { splice: Uuid },
    Open,
}

/// One conductor between two ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wire {
    pub id: Uuid,
    pub designator: String,
    #[serde(default)]
    pub spec: ItemPart,
    pub gauge: Gauge,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// The stripe colour code over the base colour, empty for a plain wire.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stripe: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<String>,
    /// Outer diameter over the insulation, from the wire spec part when it states one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub od_um: Option<Um>,
    pub from: End,
    pub to: End,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<Length>,
    #[serde(default, skip_serializing_if = "empty")]
    pub path: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Uuid>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub spare: bool,
    #[serde(default)]
    pub strip_um: [Um; 2],
    #[serde(default)]
    pub slack_um: [Um; 2],
    /// Bend points of the wire on the wiring canvas, in canvas micrometres (1 mm per point).
    #[serde(default, skip_serializing_if = "empty")]
    pub waypoints: Vec<[Um; 2]>,
    /// Ident band texts printed on the wire, such as its designator at both ends.
    #[serde(default, skip_serializing_if = "empty")]
    pub idents: Vec<String>,
}

/// A conductor size: AWG, or a cross-section in thousandths of a square millimetre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gauge {
    Awg(u8),
    Mm2Milli(u32),
}

/// A nominal length with its tolerance and where the nominal comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Length {
    pub nominal_um: Um,
    #[serde(default)]
    pub plus_um: Um,
    #[serde(default)]
    pub minus_um: Um,
    pub source: LengthSource,
}

/// A length typed by a person, or summed from the wire's segment path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LengthSource {
    Typed,
    Path,
}

/// Wires bought or handled together: a multicore cable, a twisted pair or a shield.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: Uuid,
    pub designator: String,
    pub kind: GroupKind,
    #[serde(default)]
    pub members: Vec<Uuid>,
    #[serde(default)]
    pub item: ItemPart,
}

/// The kind of a wire group and its own fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum GroupKind {
    Cable {
        jacket_od_um: Um,
    },
    Pair {
        twist_per_m: u32,
        /// Extra length the twist takes, in thousandths of the pair's length (30 = 3 %).
        #[serde(default, skip_serializing_if = "is_zero")]
        take_up_permille: u32,
    },
    Shield {
        drain: Option<Uuid>,
        termination: End,
    },
}

/// A joint of several wires.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Splice {
    pub id: Uuid,
    pub designator: String,
    #[serde(default)]
    pub item: ItemPart,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<Uuid>,
    /// Where the splice stands on the wiring canvas, in canvas micrometres; `None` leaves it to
    /// the canvas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[Um; 2]>,
}

/// A point of the harness topology.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub position: [Um; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<NodeAt>,
}

/// What sits at a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeAt {
    Plug(Uuid),
    Splice(Uuid),
    Clip(Uuid),
}

/// A bundle section between two nodes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Segment {
    pub id: Uuid,
    pub from: Uuid,
    pub to: Uuid,
    pub length: Length,
    #[serde(default, skip_serializing_if = "empty")]
    pub coverings: Vec<Covering>,
    /// Bend points of the drawn bundle between its nodes, in drawing micrometres.
    #[serde(default, skip_serializing_if = "empty")]
    pub waypoints: Vec<[Um; 2]>,
}

/// A sleeve, tape or tube over part of a segment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Covering {
    pub id: Uuid,
    #[serde(default)]
    pub item: ItemPart,
    /// What the covering is, which sets its default wall and its texture on the layout.
    #[serde(default, skip_serializing_if = "CoveringKind::is_other")]
    pub kind: CoveringKind,
    /// The inner diameter the bundle fills, zero when unknown.
    #[serde(default)]
    pub inner_d_um: Um,
    /// The wall thickness, which adds twice to the dressed bundle diameter.
    #[serde(default)]
    pub wall_um: Um,
    /// Where the covering starts and ends, measured from the segment's `from` node.
    pub start_um: Um,
    pub end_um: Um,
}

/// The type of a covering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoveringKind {
    HeatShrink,
    Tape,
    Corrugated,
    Spiral,
    Tubing,
    Braid,
    #[default]
    Other,
}

impl CoveringKind {
    /// Whether this is the default kind, for `skip_serializing_if`.
    fn is_other(&self) -> bool {
        *self == Self::Other
    }

    /// The kind a name gives: snake_case (`heat_shrink`) or a library choice (`heat-shrink`).
    pub fn parse(name: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(name.replace('-', "_"))).ok()
    }

    /// A typical wall thickness of this kind, in micrometres, for a covering with no stated wall.
    pub fn default_wall_um(self) -> Um {
        match self {
            Self::HeatShrink | Self::Braid => 500,
            Self::Tape => 300,
            Self::Corrugated => 1_000,
            Self::Spiral | Self::Tubing => 800,
            Self::Other => 0,
        }
    }
}

/// A clip or fixing on a segment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: Uuid,
    pub designator: String,
    #[serde(default)]
    pub item: ItemPart,
    pub segment: Uuid,
    pub at_um: Um,
    pub bundle_range_um: [Um; 2],
}

/// A printed marker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub id: Uuid,
    pub designator: String,
    pub text: String,
    pub on: LabelOn,
    #[serde(default)]
    pub item: ItemPart,
}

/// What a label is fixed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelOn {
    Wire(Uuid),
    Segment(Uuid, Um),
    Plug(Uuid),
}

/// A part inline on a wire. It breaks the wire's net: a signal does not pass it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inline {
    pub id: Uuid,
    pub designator: String,
    pub kind: InlineKind,
    pub wire: Uuid,
    /// The value printed beside it, such as `1N4148` or `120R`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    #[serde(default)]
    pub item: ItemPart,
}

/// What an inline part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InlineKind {
    Diode,
    Resistor,
}

impl InlineKind {
    /// `diode` or `resistor`.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "diode" => Some(Self::Diode),
            "resistor" => Some(Self::Resistor),
            _ => None,
        }
    }

    /// The designator prefix and the BOM word: `D` Diode, `R` Resistor.
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Diode => ("D", "Diode"),
            Self::Resistor => ("R", "Resistor"),
        }
    }
}

/// A note on the wiring canvas, with an optional picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub id: Uuid,
    pub designator: String,
    pub text: String,
    /// Where its top-left corner sits, in canvas micrometres (1000 per point).
    pub position: [Um; 2],
    /// A PNG or JPEG picture, base64.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub picture: String,
}

/// A named frame around plugs on the wiring canvas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub id: Uuid,
    pub designator: String,
    pub name: String,
    pub kind: FrameKind,
    /// The plugs inside, by ID.
    #[serde(default)]
    pub members: Vec<Uuid>,
    /// Drawn as its header bar only, its plugs hidden.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub collapsed: bool,
    /// A locked frame refuses edits of its plugs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// A device frame with a part lists one device in the BOM.
    #[serde(default)]
    pub item: ItemPart,
    /// The board footprint a frame stands for, kept in step by the board change review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mates: Option<FrameMate>,
}

/// What a frame stands for: a device (a box with a part) or a region (a place in the machine).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameKind {
    Device,
    Region,
}

/// The board footprint a frame is bound to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameMate {
    pub board: crate::board::view::BoardTarget,
    /// The board placement ID `footprint-N`, which survives a reference rename.
    pub footprint: String,
    /// The footprint's reference when the frame was last in step with the board.
    pub reference: String,
}

/// A build of the harness that omits or replaces items.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessVariant {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub omit: BTreeSet<Uuid>,
    #[serde(default)]
    pub replace: BTreeMap<Uuid, ItemPart>,
    /// Wire ID to the ends this build gives that wire where it differs from the full harness.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub ends: BTreeMap<Uuid, VariantEnds>,
}

/// The ends of one wire in a variant; `None` is the end the full harness gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantEnds {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<End>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<End>,
}

/// A frozen revision: its letter, the SHA-256 of the harness document without its releases,
/// the release date `YYYY-MM-DD` and a note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub revision: String,
    pub digest: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
}

/// The most plugs, wires or cavities on one plug a harness keeps.
pub const MAX_ITEMS: usize = 4096;
/// The most cavities one plug has.
pub const MAX_CAVITIES: usize = 256;
/// The longest designator or cavity name.
pub const MAX_DESIGNATOR: usize = 32;

/// Check a designator or cavity name: 1-32 characters, no whitespace, control character or `:`.
pub(crate) fn valid_designator(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= MAX_DESIGNATOR && !text.chars().any(|c| c == ':' || c.is_whitespace() || c.is_control())
}

/// The first `<prefix>N` (N from 1) that `taken` does not hold, compared without regard to case.
pub(crate) fn next_designator<'a>(prefix: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: BTreeSet<String> = taken.map(str::to_lowercase).collect();
    (1..).map(|n| format!("{prefix}{n}")).find(|name| !taken.contains(&name.to_lowercase())).unwrap_or_default()
}

/// Split an endpoint `"X1:6"` into its plug reference and cavity name. A bare reference
/// (`"T1"`) names the plug's only cavity, so the cavity part is `None`.
pub(crate) fn split_endpoint(text: &str) -> (&str, Option<&str>) {
    match text.rsplit_once(':') {
        Some((plug, cavity)) => (plug, Some(cavity)),
        None => (text, None),
    }
}

impl Harness {
    /// The ID and designator of every plug, wire, group, splice, clip, label, inline part, note and
    /// frame, which share one designator space.
    pub fn designated(&self) -> impl Iterator<Item = (Uuid, &str)> + '_ {
        let plugs = self.plugs.iter().map(|plug| (plug.id, plug.designator.as_str()));
        let wires = self.wires.iter().map(|wire| (wire.id, wire.designator.as_str()));
        let groups = self.groups.iter().map(|group| (group.id, group.designator.as_str()));
        let splices = self.splices.iter().map(|splice| (splice.id, splice.designator.as_str()));
        let clips = self.clips.iter().map(|clip| (clip.id, clip.designator.as_str()));
        let labels = self.labels.iter().map(|label| (label.id, label.designator.as_str()));
        let inlines = self.inlines.iter().map(|inline| (inline.id, inline.designator.as_str()));
        let notes = self.notes.iter().map(|note| (note.id, note.designator.as_str()));
        let frames = self.frames.iter().map(|frame| (frame.id, frame.designator.as_str()));
        plugs.chain(wires).chain(groups).chain(splices).chain(clips).chain(labels).chain(inlines).chain(notes).chain(frames)
    }

    /// The designators of every plug, wire, group, splice, clip and label, for designator allocation.
    pub(crate) fn designators(&self) -> impl Iterator<Item = &str> + '_ {
        self.designated().map(|(_, designator)| designator)
    }

    /// The group a reference names: its UUID or its designator, without regard to case.
    pub fn group(&self, reference: &str) -> Option<&Group> {
        let id = Uuid::parse_str(reference).ok();
        self.groups.iter().find(|group| Some(group.id) == id || group.designator.eq_ignore_ascii_case(reference))
    }

    /// The splice a reference names: its UUID or its designator, without regard to case.
    pub fn splice(&self, reference: &str) -> Option<&Splice> {
        let id = Uuid::parse_str(reference).ok();
        self.splices.iter().find(|splice| Some(splice.id) == id || splice.designator.eq_ignore_ascii_case(reference))
    }

    /// The plug a reference names: its UUID or its designator, without regard to case.
    pub fn plug(&self, reference: &str) -> Option<&Plug> {
        let id = Uuid::parse_str(reference).ok();
        self.plugs.iter().find(|plug| Some(plug.id) == id || plug.designator.eq_ignore_ascii_case(reference))
    }

    /// The wire a reference names: its UUID or its designator, without regard to case.
    pub fn wire(&self, reference: &str) -> Option<&Wire> {
        let id = Uuid::parse_str(reference).ok();
        self.wires.iter().find(|wire| Some(wire.id) == id || wire.designator.eq_ignore_ascii_case(reference))
    }

    /// The node a reference names: its UUID or its name, without regard to case.
    pub fn node(&self, reference: &str) -> Option<&Node> {
        let id = Uuid::parse_str(reference).ok();
        self.nodes.iter().find(|node| Some(node.id) == id || node.name.eq_ignore_ascii_case(reference))
    }

    /// The segment a reference names: its UUID, or `N1-N2` by its node names in either order.
    pub fn segment(&self, reference: &str) -> Option<&Segment> {
        if let Ok(id) = Uuid::parse_str(reference) {
            return self.segments.iter().find(|segment| segment.id == id);
        }
        // Node names may hold `-` themselves, so try every split.
        reference.match_indices('-').find_map(|(at, _)| {
            let (a, b) = (self.node(&reference[..at])?.id, self.node(&reference[at + 1..])?.id);
            self.segments.iter().find(|segment| (segment.from, segment.to) == (a, b) || (segment.from, segment.to) == (b, a))
        })
    }

    /// The first wire that ends on `plug`'s cavity `cavity`, other than `except`.
    pub fn wire_on(&self, plug: Uuid, cavity: &str, except: Option<Uuid>) -> Option<&Wire> {
        let on = |end: &End| matches!(end, End::Cavity { plug: p, cavity: c } if *p == plug && c == cavity);
        self.wires.iter().find(|wire| Some(wire.id) != except && (on(&wire.from) || on(&wire.to)))
    }

    /// Every wire that ends on `plug`'s cavity `cavity`, in stored order: a cavity may hold
    /// several (a double crimp, a jumper, a daisy chain).
    pub fn wires_on<'a>(&'a self, plug: Uuid, cavity: &'a str) -> impl Iterator<Item = &'a Wire> + 'a {
        let on = move |end: &End| matches!(end, End::Cavity { plug: p, cavity: c } if *p == plug && c == cavity);
        self.wires.iter().filter(move |wire| on(&wire.from) || on(&wire.to))
    }

    /// The cavities that hold more than one wire, in plug and cavity order: the `X1:1` text and
    /// the designators of the wires there.
    pub fn shared_cavities(&self) -> Vec<(String, Vec<String>)> {
        let cavities = self.plugs.iter().flat_map(|plug| plug.cavities.iter().map(move |cavity| (plug, cavity)));
        cavities
            .filter_map(|(plug, cavity)| {
                let wires: Vec<String> = self.wires_on(plug.id, &cavity.name).map(|wire| wire.designator.clone()).collect();
                (wires.len() > 1).then(|| (format!("{}:{}", plug.designator, cavity.name), wires))
            })
            .collect()
    }

    /// The `N1-N2` name of a segment, from its two node names.
    pub fn segment_name(&self, segment: &Segment) -> String {
        let name = |id: Uuid| self.nodes.iter().find(|node| node.id == id).map_or("?", |node| node.name.as_str());
        format!("{}-{}", name(segment.from), name(segment.to))
    }

    /// The `X1:6` text of a wire end, for messages and tables.
    pub fn end_text(&self, end: &End) -> String {
        match end {
            End::Cavity { plug, cavity } => {
                let designator = self.plugs.iter().find(|item| item.id == *plug).map_or("?", |item| item.designator.as_str());
                format!("{designator}:{cavity}")
            }
            End::Splice { splice } => {
                self.splices.iter().find(|item| item.id == *splice).map_or_else(|| "splice".into(), |item| item.designator.clone())
            }
            End::Open => "open".into(),
        }
    }

    /// Sort plugs, wires, groups, splices, clips, labels, nodes and variants by designator or name then UUID, and segments by their
    /// node order, so the stored document is stable.
    pub(crate) fn sort(&mut self) {
        self.plugs.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.wires.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.groups.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.splices.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.clips.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.labels.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.inlines.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.notes.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.frames.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.id.cmp(&b.id)));
        self.nodes.sort_by(|a, b| natural(&a.name, &b.name).then(a.id.cmp(&b.id)));
        self.variants.sort_by(|a, b| natural(&a.name, &b.name).then(a.id.cmp(&b.id)));
        let order: BTreeMap<Uuid, usize> = self.nodes.iter().enumerate().map(|(index, node)| (node.id, index)).collect();
        let key = |segment: &Segment| (order.get(&segment.from).copied(), order.get(&segment.to).copied(), segment.id);
        self.segments.sort_by_key(key);
    }
}

/// Order designators so `X2` comes before `X10`: by letters, then by the trailing number.
pub(crate) fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let split = |text: &str| {
        let digits = text.len() - text.bytes().rev().take_while(u8::is_ascii_digit).count();
        (text[..digits].to_lowercase(), text[digits..].parse::<u64>().unwrap_or(0))
    };
    split(a).cmp(&split(b)).then_with(|| a.cmp(b))
}

impl Plug {
    /// The cavities that are pins: all but the shell.
    pub fn pins(&self) -> impl Iterator<Item = &Cavity> + '_ {
        self.cavities.iter().filter(|cavity| cavity.name != SHELL)
    }

    /// The cavity a name refers to; a bare plug reference names the only cavity of a one-cavity plug.
    pub fn cavity(&self, name: Option<&str>) -> Option<&Cavity> {
        match name {
            Some(name) => self.cavities.iter().find(|cavity| cavity.name == name),
            None if self.cavities.len() == 1 => self.cavities.first(),
            None => None,
        }
    }
}

impl std::fmt::Display for Gauge {
    /// `20 AWG` or `0.5 mm²`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Awg(awg) => write!(f, "{awg} AWG"),
            Self::Mm2Milli(milli) => write!(f, "{} mm²", *milli as f64 / 1000.0),
        }
    }
}

/// The stored document: its format tag and the harness.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    format: String,
    harness: Harness,
}

impl Harness {
    /// A new empty harness at revision A.
    pub fn new(id: Uuid, name: String) -> Self {
        Self { id, name, revision: FIRST_REVISION.into(), ..Self::default() }
    }

    /// The pretty JSON document, ending in a newline, so an unchanged harness saves the same bytes.
    pub(crate) fn encode(&self) -> Result<Vec<u8>, String> {
        let mut bytes = serde_json::to_vec_pretty(&Stored { format: FORMAT.into(), harness: self.clone() }).map_err(|error| error.to_string())?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Read a stored document. A different format tag, an unknown field or an invalid name is refused.
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let stored: Stored = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
        if stored.format != FORMAT {
            return Err(format!("unsupported harness format {}", stored.format));
        }
        crate::named_catalog::validate_name("harness", &stored.harness.name)?;
        Ok(stored.harness)
    }
}

/// Check a project's harness set: bounded, non-nil IDs, and names unique without regard to case.
pub(crate) fn validate<'a>(harnesses: impl ExactSizeIterator<Item = &'a Harness>) -> Result<(), String> {
    if harnesses.len() > MAX_HARNESSES {
        return Err(format!("A project keeps at most {MAX_HARNESSES} harnesses."));
    }
    let mut names = BTreeSet::new();
    for harness in harnesses {
        if harness.id.is_nil() {
            return Err("A harness needs a non-nil ID.".into());
        }
        if !names.insert(harness.name.to_lowercase()) {
            return Err(format!("Two harnesses are named {}.", harness.name));
        }
    }
    Ok(())
}
