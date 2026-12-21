# Harness commands

Every harness edit is one engine command, one undo step and one MCP tool. Edits take
`expected_revision` and refuse a stale revision. The Harness workspace runs the same commands.
A refusal message starts with a stable reason, such as `harness.unknown_cavity:`.

| Command | Edits | Parameters (besides `expected_revision`) | Reply |
|---|---|---|---|
| `harness.create` | yes | `name` | `harness` (UUID) |
| `harness.rename` | yes | `harness`, `name` | `revision` |
| `harness.delete` | yes | `harness` | `revision` |
| `harness.list` | no | none | `harnesses` |
| `harness.inspect` | no | `harness`, `variant?` | `harness` (the stored document, or the variant's filtered harness) |
| `harness.add_plug` | yes | `harness`, `kind` (`connector` or `terminal`), `cavities?` (count or names), `designator?`, `labels?`, `part?`, `option?`, `config?`, `allow_obsolete?`, `position?`, `description?`, `manufacturer?`, `mpn?` | `plug` (`id`, `designator`) |
| `harness.add_wire` | yes | `harness`, `from`, `to`, `spec?`, `gauge?`, `color?`, `net?`, `designator?`, `spare?`, `description?`, `manufacturer?`, `mpn?`, `length_um?` | `wire` (`id`, `designator`) |
| `harness.set_item` | yes | `harness`, `item`, `fields`, `variant?` (only with `from` or `to` of a wire) | `revision` |
| `harness.delete_items` | yes | `harness`, `items` | `revision` |
| `harness.add_accessory` | yes | `harness`, `plug`, `description`, `manufacturer?`, `mpn?`, `qty`, `unit` | `revision` |
| `harness.import_wireviz` | yes | `name`, `yaml` (the file text) | `harness` (UUID), `warnings` |
| `harness.import_fromto` | yes | `harness`, `text`, `separator?` (`,` or a tab) | `revision` |
| `harness.plug_from_board` | yes | `harness`, `footprint`, `designator?`, `part?`, `option?`, `config?`, `allow_obsolete?` | `plug` (`id`, `designator`) |
| `harness.mate` | yes | `harness`, `plug`, `footprint`, `pin_map?` | `revision` |
| `harness.group` | yes | `harness`, `kind` (`cable`, `pair`, `shield`), `members`, `designator?`, `jacket_od_um?`, `twist_per_m?`, `take_up_permille?`, `drain?`, `termination?`, `part?`, `description?`, `manufacturer?`, `mpn?` | `group` (`id`, `designator`) |
| `harness.add_splice` | yes | `harness`, `wires`, `designator?`, `part?`, `description?`, `manufacturer?`, `mpn?` | `splice` (`id`, `designator`) |
| `harness.set_cavity` | yes | `harness`, `plug`, `cavity`, `plugged?`, `contact?`, `nc?` | `revision` |
| `harness.set_signals` | yes | `harness`, `plug`, one of `signals` (list) or `text` (one name per line), `start?` (first cavity) | `revision` |
| `harness.add_inline` | yes | `harness`, `wire`, `kind` (`diode` or `resistor`), `value?`, `designator?`, `part?`, `description?`, `manufacturer?`, `mpn?` | `inline` (`id`, `designator`) |
| `harness.add_note` | yes | `harness`, `text`, `position` (`[x, y]` µm), `picture?` (PNG or JPEG, base64, 512 KiB at most), `designator?` | `note` (`id`, `designator`) |
| `harness.frame` | yes | `harness`, `frame?` (update this one), `name?`, `kind?` (`device` or `region`), `members?` (plugs), `collapsed?`, `locked?`, `footprint?`, `part?`, `description?`, `manufacturer?`, `mpn?` | `frame` (`id`, `designator`) |
| `harness.add_node` | yes | `harness`, `position` (`[x, y]` µm), `at?` (plug or splice), `name?` | `node` (`id`, `designator`) |
| `harness.add_segment` | yes | `harness`, `from`, `to` (nodes), `length_um`, `plus_um?`, `minus_um?`, `route?` | `segment` (`id`, `designator` such as `N1-N2`) |
| `harness.split_segment` | yes | `harness`, `segment`, `at_um`, `position?`, `name?` | `node` (`id`, `designator`) |
| `harness.move_connections` | yes | `harness`, `from` (a cavity such as `X1:6`), `to` (a cavity or a splice such as `S1`), `variant?` | `revision` |
| `harness.set_waypoints` | yes | `harness`, `item` (wire or segment), `points` (`[[x, y], ...]` µm) | `revision` |
| `harness.fit_segment` | yes | `harness`, `segment` | `revision` |
| `harness.auto_layout` | yes | `harness` | `revision` |
| `harness.split_wire` | yes | `harness`, `wire`, `designator?` | `wire` (`id`, `designator` of the new half) |
| `harness.route_wire` | yes | `harness`, `wire`, `segments?` (absent: tree path; `[]`: unroute) | `revision` |
| `harness.dress` | yes | `harness`, `segment?`, one of `covering`, `clip`, `label` | `covering` (`id`, segment name), `clip` or `label` (`id`, `designator`) |
| `harness.bom` | no | `harness`, `variant?`, `grouped?` (default true; false lists one row per designator), `ppn?` (true adds the PPN column) | `columns`, `rows` |
| `harness.export` | no | `harness`, `kind` (`bom`, `loading_tables`, `formboard`, `test_netlist`, `cut_list`, `labels`, `wiring_pdf`, `layout_pdf`, `formboard_data`, `wire_list`), `format` (`csv`, `tsv`, `xlsx`, `html`, `pdf`), `variant?`, `grouped?` and `ppn?` (for `bom`) | `file` (`name`, `encoding`, `contents`), `pages` for a PDF |
| `harness.check` | no | `harness`, `variant?` | `rules`, `counts` (`error`, `warning`, `info`), `findings` |
| `harness.follow_signal` | no | `harness`, one of `net`, `endpoint` (`X1:6`, `S1`), `wire` | `hops` (`kind`, `designator`, `id`, `parent`) |
| `harness.review_boards` | no | `harness` | `changes` (`kind`, `plug`, `location`, `detail`, `pad`, `cavity?`, `from?`, `to?`, `net?`) |
| `harness.cross_section` | no | `harness`, `segment` (`N1-N2` or UUID), `variant?` | `segment`, `id`, `count`, `diameter_um`, `bundle_um`, `wires` (`id`, `designator`, `color`, `stripe`, `od_um`, `conductor_um`, `at_um`), `coverings` (`id`, `kind`, `description`, `mpn`, `inner_d_um`, `fill`, `limits`, `ok`), `clips` (`id`, `designator`, `range_um`, `ok`) |
| `harness.cavity_loads` | no | `harness`, `plug?` (designator or UUID), `variant?` | `revision`, `plugs` (`plug`, `designator`, `config`, `configurations`, `accessories`, `cavities` (`cavity`, `wire`, `color`, `loads`), `drawing`, `source`); each load has `kind`, `item`, `qty` and `auto` (false when set by hand) |
| `harness.catalog` | no | `query?`, `kind?` (`housing`, `contact`, `wire`, `covering`, `clip`, `label`, `accessory`), `filter?`, `part?`, `limit?`, `offset?` | `total`, `rows` (`part`, `kind`, `name`, `description`, `library`, `family`, `cavities`, `rows`, `pitch_um`, `gender`, `sealing`, `options`, `configurations`, `mates`, `lifecycle`; a `wire` row has `gauge_awg`, `cross_section_milli`, `od_um`, `insulation`, `temperature_c`, `colors`, `price_per_m` in place of the cavity columns; every row has `price`, a housing or contact row `contacts`, `stud_size` and its cross-section range, a covering row `covering_kind`, `inner_d_max_um`, `wall_um`, a clip or label row its bundle range, an accessory row `accessory_kind`); with `part`: `part` (the row, plus `face` for housings and contacts) |
| `harness.mating_parts` | no | one of `plug` (with `harness`), `footprint`, `part`, `mpn` | `mates` |
| `harness.sync_boards` | yes | `harness` | `revision` |
| `harness.add_variant` | yes | `harness`, `name`, `omit?` (items), `replace?` (item to part) | `revision` |
| `harness.set_variant` | yes | `harness`, `variant`, `name?`, `omit?`, `replace?`, `delete?` | `revision` |
| `harness.release` | yes | `harness`, `note?`, `date?` (`YYYY-MM-DD`, default today UTC) | `release` (`revision`, `date`, `digest`, `note`), `files`, `revision` |

## References

- `harness` is a harness UUID or its name.
- `item` and `items` take a plug or wire UUID or its designator (`X1`, `W1`); `delete_items`
  also takes groups and splices (`C1`, `S1`).
- A wire end is `<plug>:<cavity>`, such as `X1:6`. A one-cavity plug may be named alone (`T1`).
  A splice (`S1`) or `open` is also an end; at most one end of a wire is open.

## Designators

Connectors get `X1`, `X2`, ...; terminals `T1`, `T2`, ...; wires `W1`, `W2`, ...; cables `C1`,
pairs `P1`, shields `SH1` and splices `S1`. Plugs, wires, groups and splices share one designator
space. The next free number is used. A designator is 1-32 characters with no spaces or colons, unique in the harness.

## Wires

A cavity takes several wires: a double crimp, a jumper or a daisy chain, so one plug pin goes to
several plugs with no splice. A wire that starts or ends on a cavity that holds a wire is added
there, by `harness.add_wire`, `harness.set_item` (`from`, `to`) and `harness.move_connections`;
the wires of one cavity are one net. `harness.inspect` lists such cavities in `shared_cavities`
(`endpoint`, `wires`), the loading table has one row per wire of a cavity, and `harness.check`
warns with `cavity_wires` when a cavity holds more wires than its terminal's `max_wires` (more
than 2 when no terminal states it) and with `contact_range` when their cross-sections together
are outside the contact's range. Only a plugged cavity is refused (`harness.cavity_in_use`). In
the app, a drag from a cavity that holds a wire moves the wire ends there; Alt or Shift with the
drag, or the Wire tool, adds a wire; the cavity shows `x2` when it holds two. A wire needs a `spec` part or a `gauge`:

- `spec` is a native part reference, such as
  `{"library":"harness-basics","id":"wire-txl-20","revision":1}`. Its `harness-basics:gauge-awg`
  (or `harness-basics:cross-section`) and `harness-basics:outer-diameter` fill the wire. A spec
  with one manufacturer part record also fills the wire's `manufacturer` and `mpn`.
- `gauge` is an AWG number (`20`), `{"awg":20}` or `{"mm2_milli":500}` for 0.5 mm².

The colour is a code such as `BK`, `GN` or `GN/YE`, kept on the wire, so one spec part serves
every colour.

`description`, `manufacturer`, `mpn` and a typed `length_um` set the rest of the wire in the same
undo step, with the checks of `harness.set_item`. So `add_plug`, `add_wire` and `add_accessory`
alone build a harness whose BOM equals its WireViz import.

## `harness.set_item` fields

| Item | Fields |
|---|---|
| Plug | `designator`, `description`, `manufacturer`, `mpn`, `photo` (base64 static PNG, up to 512 KiB encoded and 768 px per side, empty string clears), `part` (null clears), `labels`, `rotation` (0, 90, 180, 270), `card_width` (80-600 points, null clears), `shell` (adds or removes a `shell` cavity), `position` (`[x, y]` µm on the wiring canvas, null puts the card back in its column), `mates` (only null: it unmates the plug), `terminal_kind`, `config` (a configuration the part offers, null clears; else `harness.unknown_config`) |
| Wire | `designator`, `color`, `stripe`, `idents` (up to 8 band texts), `net` (null clears), `from`, `to` (an endpoint: `X1:6`, `S1` or `open`), `gauge`, `spec` (null clears), `spare`, `description`, `manufacturer`, `mpn`, `od_um` (outer diameter, null clears), `length_um`, `plus_um`, `minus_um`, `strip_um`, `slack_um` |
| Note | `designator`, `text`, `position`, `picture` |
| Cable, pair, shield | `designator`, `description`, `manufacturer`, `mpn`, `members`; a shield also `drain` (a wire, null clears) and `termination` (a cavity such as `X1:8`, a splice, `open` or null) |
| Splice | `designator`, `description`, `manufacturer`, `mpn`, `position` (`[x, y]` µm on the wiring canvas, null puts the dot back in its column) |
| Covering (UUID) | `start_um`, `end_um` on the parent segment, `part` from `harness.catalog` with `kind: covering`, optional manufacturer `option` (MPN) with the part, `description`, `manufacturer`, `mpn` |
| Clip | `designator`, `description`, `manufacturer`, `mpn`, `at_um` (along its segment) |
| Inline part (diode, resistor) | `designator`, `value`, `description`, `manufacturer`, `mpn` |
| Label | `designator`, `description`, `manufacturer`, `mpn`, `text`, `at_um` (a label on a segment) |
| Node | `name`, `position` (`[x, y]` µm on the layout) |

Any other field is refused with `harness.unknown_field`.

## Part configurations

A housing part can carry a harness sidecar (`libraries/<library>/configurations/<part>.json`,
format `pcbcraft-harness-part/1`): named configurations, each a list of typed accessories (`lock`,
`dust_cover`, `boot`, `backshell`, `mount`, `heat_shrink`, `contact`, `plug`, `seal`), and an
optional to-scale outline with the mating-face cavities. A plug whose `config` names one loads, per
cavity and in list order, the first contact, seal and cavity plug whose `when` rule matches
(`connected`, cavity `size`, wire `cross_section` range, wire `od_um` range). A contact set with
`harness.set_cavity` or a cavity plugged by hand wins and reads `auto: false`. The BOM counts the
loads, and `harness.check` reads the loaded contact for `contact_range`, saying when it is set by
hand. Only bundled libraries carry sidecars for now.

## Deleting

`harness.delete_items` refuses a plug or splice that a remaining wire ends on
(`harness.item_in_use`). List the wire in `items` too to delete both in one step. A group loses
deleted members and goes when it has none left, so a shield over a deleted cable goes too.

## Cables, pairs and shields

`harness.group` groups wires:

- `cable`: a multicore cable bought as one item, with `jacket_od_um`. A wire is in one cable at
  most (`harness.already_grouped`).
- `pair`: a twisted pair of exactly two wires (`harness.pair_needs_two`), with `twist_per_m`.
- `shield`: a shield over wires and groups (`members: ["C1"]`), with a `drain` wire and a
  `termination` end such as `X1:8` (default `open`).

A WireViz cable that is not a `bundle` imports as a cable group with members `W1.1`, `W1.2`, ...

## Splices, spare wires and cavity plugs

- `harness.add_splice` joins two or more wires (`harness.splice_needs_two`) at their open end, or
  at their `to` end when both ends are taken. `harness.add_wire` then takes `S1` as an end.
- A spare wire is `spare: true` (in `add_wire` or `set_item`), usually with one `open` end.
- `harness.set_cavity` with `plugged: true` seals an empty cavity; a cavity with a wire is refused
  (`harness.cavity_in_use`), and a plugged cavity takes no wire. `contact` sets the crimp contact
  of the cavity (`{}` clears it).

In the Harness workspace, **Capture > Harness > Cable / Twisted pair / Shield** group the wires
selected in the table (Ctrl or Shift click adds a row), **Connect > Splice** joins them,
**Modify > Spare** toggles the selected wire, and a right click on a cavity plugs or unplugs it.

## Wiring view: signals, inline parts, notes and frames

- **Signals.** A cavity label is its signal. `harness.set_signals` fills a plug's labels down from
  `start` in one undo step: a pasted column of 8 lines fills 8 cavities (a tab ends the name, so a
  spreadsheet column pastes as it is). More names than cavities left is refused
  (`harness.invalid_cavities`). A cavity with no label takes the signal of its net, and
  `harness.inspect` lists every cavity's signal in `signals` with `propagated: true` for those.
- **Inline parts.** `harness.add_inline` puts a diode (`D1`) or a resistor (`R1`) on a wire. It
  breaks the net there: the signal stops at it, and `net_mismatch` skips that wire. The BOM lists
  it as `Diode, <value>` or `Resistor, <value>`.
- **Not connected.** `harness.set_cavity` `nc: true` marks a cavity not connected; a wire on it is
  a `nc_cavity_wired` warning.
- **Notes.** `harness.add_note` puts a note (`NT1`) with an optional picture on the wiring canvas.
- **Frames.** `harness.frame` boxes plugs in a named frame (`F1`): a `device` (a box with a part,
  one BOM row `Device, <description>`) or a `region` (a place in the machine, no BOM row). A plug
  is in one frame at most (`harness.already_framed`). A collapsed frame shows its header bar only;
  a locked frame refuses edits of its plugs (`harness.frame_locked`). With `footprint` (`J1`) a
  frame is bound to a board footprint: `harness.review_boards` lists a footprint rename as
  `frame_renamed`, and `harness.sync_boards` renames the frame with it.

On the wiring canvas a connector is a card: cavity number, signal (dim and slanted when it came
over the net, `n.c.` when not connected) and a round handle where a wire ends. A right click on a
card header turns it, makes it wider or narrower or adds a shell; a right click on a cavity marks
it not connected. Ctrl+V after a cavity click pastes a signal column. **Capture > Inline > Diode /
Resistor** then a wire click adds the part, **Note** then a canvas click adds a note, and
**Frame** boxes the selected plugs. A frame's header has collapse and lock buttons.

## Layout: nodes, segments and lengths

The layout is a tree. A node is a breakout point, or the place a plug or a splice sits
(`harness.add_node` with `at`, one node each, else `harness.node_in_use`). Nodes get `N1`, `N2`,
...; a segment is named by its nodes, such as `N1-N2`, in either order. The node position is only
where the drawing shows it; the segment lengths are the true lengths.

- `harness.add_segment` joins two nodes with a nominal `length_um` and `plus_um` / `minus_um`
  tolerances. A segment from a node to itself, or between nodes already joined, is refused with
  `harness.topology_cycle`. With `route: true` the same undo step routes every unrouted wire
  whose tree path now runs over the new segment.
- `harness.split_segment` adds a branch node `at_um` along a segment. The first part keeps the
  segment ID; the tolerances split in proportion; coverings, clips, labels and routed wires follow.
- `harness.delete_items` takes nodes and segments too. A node with exactly two segments merges
  them into one (summed length and tolerances, the node becomes a bend point); a splice with two
  wires merges them into one wire (summed typed length).
- `harness.move_connections` moves every wire end on one cavity to another free cavity or to a splice.
- `harness.set_item` on a wire takes `from` and `to`: one end moves to a cavity (`X1:6`), a splice (`S1`) or `open`. The Wire tool, a drag from a cavity and the end handle of a selected wire all end on a splice dot too.
- `harness.set_waypoints` sets the bend points of a segment (drawing µm) or of a wire on the
  wiring canvas (canvas µm). Bend points change only the drawing, never a length.
- `harness.fit_segment` makes a segment drawn at its set length: the nodes on its far side move
  along its last drawn piece, with the bend points of the segments among them. A segment is off
  scale when its drawn length strays more than 10 % (or its tolerance, when wider) from its set
  length; the Layout view's 1:1 mode hatches those and offers **Fit**.
- `harness.auto_layout` builds the layout from the wiring: a node for every plug and splice
  that has none, a segment for every pair of them that a wire joins, and every unrouted wire
  routed on its tree path. A segment is as long as the longest wire of its pair, or 300 mm when
  none has a length. A pair that would close a loop gets no segment. What is already laid out
  stays. The Layout view runs it once when it first opens on a harness with plugs and no nodes;
  **Layout > Topology > Auto layout** runs it again.
- `harness.split_wire` puts a new splice on a wire: the wire keeps its from end, a new wire of
  the same spec runs from the splice to the old to end, and each half takes half the length.
  Deleting the splice joins them again.
- `harness.set_item` on a cable, pair or shield takes `members`: the full list of its wires.
- A length field in the app reads sums and units: `40 + 30 + 40`, `1m 20cm`, `5' 3"` (a bare
  number is mm).
- `harness.route_wire` puts a wire on segments. With no `segments` it takes the one tree path
  between the nodes at the wire's ends. A given path may run from either end; segments that do not
  join end to end are refused with `harness.path_gap`, a path that misses a wire end (or an end
  with no node) with `harness.path_ends`. `segments: []` unroutes the wire.
- A routed wire's length is the sum of its segments, tolerances included, with `source: path`;
  `harness.set_item` on a segment (`length_um`, `plus_um`, `minus_um`) changes every wire on it in
  the same undo step. A wire with no path keeps its typed length (`source: typed`), such as the
  `length` of a WireViz cable, and `set_item` edits it with `length_um`, `plus_um`, `minus_um`; on a
  routed wire these are refused with `harness.length_from_path`.
- `strip_um` and `slack_um` are `[from end, to end]` in µm. The cut length is the nominal length
  plus the slack at both ends plus the take-up of each twisted pair the wire is in
  (`take_up_permille` on `harness.group`, 30 = 3 %). `harness.inspect` lists it in `lengths`
  (`wire`, `nominal_um`, `plus_um`, `minus_um`, `source`, `cut_um`).
- The BOM wire quantity is the nominal length, so a routed wire counts its path length.

In the Harness workspace, **Layout > Topology** has **Node** (click the layout to add a node),
**Segment** and **Route**. Select **Segment** to enter the length and tolerances and click the
two end nodes. Dragging between nodes with **Select** uses the drawn distance. Select **Label**
to enter label text. Each tool hides its fields when you leave it. **Route** routes the selected
wire on its tree path. The wire's **Properties > Length (mm)** shows its length, tolerance,
source and cut length. Press **M** with the wire selected to open Properties.

## Dressing: coverings, clips, labels and bundle diameter

`harness.dress` adds one item per call, one undo step each:

- `covering`: `{start_um, end_um, part?, description?, manufacturer?, mpn?, inner_d_um?, wall_um?}`
  on `segment`, measured from the segment's first node. A range past the segment's nominal length,
  or one that does not end after it starts, is refused with `harness.range_outside_segment`.
- `clip`: `{at_um, part?, description?, manufacturer?, mpn?, designator?, bundle_min_um?,
  bundle_max_um?}` on `segment`; clips are `K1`, `K2`, ...
- `label`: `{text, on?, at_um?, part?, description?, manufacturer?, mpn?, designator?}`: on a wire
  or a plug (`on`), else at `at_um` on `segment`; labels are `L1`, `L2`, ... A label goes with the
  wire or plug it is on.

A `harness-basics` covering, clip or label part (`sleeve-braid-10`, `heat-shrink-12`,
`clip-fir-tree-8-12`, `label-sleeve-6`) gives the description, a covering's inner diameter
(`inner-diameter-max`) and `wall`, and a clip's bundle range; fields given in the call win.
`harness.delete_items` deletes clips and labels by designator and coverings by UUID.

In Layout, use **Select** to pick a covering on the segment or select its Browser row.
Drag the sleeve along the segment to keep its cut length, or edit its two end stations in Properties.
Choose a covering in the **Type** field to use its component data. An orderable option supplies the
manufacturer and MPN for the BOM. For a generic covering, enter the MPN in Properties if known.

A covering has a `kind`: `heat_shrink`, `tape`, `corrugated`, `spiral`, `tubing`, `braid` or `other`
(from the call, else the part's `covering-kind`, else `other`). With no wall from the call or the
part it takes its kind's typical wall: heat shrink and braid 0.5 mm, tape 0.3 mm, corrugated 1 mm,
spiral and tubing 0.8 mm.

Bundle diameter of a segment: the routed wires on it, each by its outer diameter `od_um` (from its
wire spec, or `harness.set_item` `od_um`; with neither, an estimate from the gauge: a stranded
conductor 1.2 x the solid diameter plus a thin wall, 1.57 mm for 20 AWG); the members of a multicore cable with a jacket count once,
as the jacket. One item is its own diameter; two or more give

    D = 1.155 * sqrt(sum(d_i^2))

in whole micrometres. Two 1.5 mm wires give 1.155 * sqrt(2 * 1.5^2) mm = 2.450 mm. The dressed
diameter adds `2 * wall` for every covering on the segment. A covering's fill is the bundle area
over its inner area, `(D / inner_d)^2`, to three decimals. `harness.inspect` lists them in
`segments` (`segment`, `id`, `wires`, `bundle_um`, `dressed_um`, `bare_pt` and `drawn_pt` (the
widths the layout draws them at: 4 points per mm, clamped to 3-30), `coverings[]` with `kind` and
`fill`).

The BOM lists coverings in metres (designators: the segment names), clips and labels one piece
each.

In the Harness workspace, **Layout > Dress** has **Covering** (drag along a segment), **Clip**
and **Label** (click a segment; the label text comes from the field above the layout). **Analyze >
Fit** shows the Fit table beside the layout.

The layout draws the harness as built. A segment is as wide as `drawn_pt`. A bare segment shows its
wires side by side, each band in its insulation colour (`harness.set_item` `stripe` adds a stripe)
and as wide as its share of the diameters; a jacketed cable is one band. A covering shows over its
range at the dressed width with a texture of its kind: ribs (corrugated), a helix (spiral),
overlapping wraps (tape), a weave (braid), a plain sleeve (heat shrink, tubing, other). A segment no
wire runs through is dashed. A branch node is one joined shape with an arm per segment. A connector
is a housing with its wire exit toward the bundle; a terminal is drawn by `terminal_kind` (ring,
spade, ferrule, quick connect, loose end), else by its description. Each segment carries its name
along its path. Clicking a plug's node selects the plug: the wires on it light up beside the
bundles through the tree and everything else dims; a selected wire is drawn alone along the bundle
centres.

## Accessories

`harness.add_accessory` adds an item bought with a plug. `qty` is a count, or `populated`,
`cavities` or `empty` for one per populated cavity, per cavity or per empty cavity.

## WireViz import

`harness.import_wireviz` reads a WireViz YAML document into a new harness:

| WireViz | Harness |
|---|---|
| `connectors.X1` with `type`, `manufacturer`, `mpn` | Plug `X1` and its part fields |
| `pincount`, `pins`, `pinlabels` | Cavities and their labels |
| `style: simple` | A terminal with one cavity `1` |
| `additional_components` (`type`, `manufacturer`, `mpn`, `qty`, `qty_multiplier`, `unit`) | Plug accessories (`populated` and `pincount` multipliers map to per populated cavity and per cavity) |
| `cables.W1` with `gauge` (`20 AWG`, `0.5 mm2`), `length` (`1.2` in m, `120 cm`, `1200 mm`), `colors`, `color_code` (DIN, IEC), `wirecount` | Wires `W1`, or `W1.1`, `W1.2`, ... for several |
| A cable of several wires that is not `category: bundle` | Also a cable group `W1` that holds the part fields |
| `connections` such as `[X1: [6], W1: [1], T1]` or `X1: 6` items, with ranges `1-4` | The wire ends |

Anchors, aliases and `<<` merge keys resolve. Any other key, such as `metadata`, `image` or
`notes`, is listed in `warnings` with its path and line (`connectors.T1.notes`, line 12); the
import still runs. An error stops the import and names its line, for example
`harness.import_unknown_designator: line 14: No connector or cable X9 in this file.` A pin
reference may be the pin name or a unique pin label.

## From-to import

`harness.import_fromto` adds wires from a table with a header row. Columns are found by name,
without regard to case: `From`, `To` and `Gauge` are required; `Wire`, `Color` and `Length_mm`
are optional. A gauge is `20 AWG`, `20` (AWG) or `0.5 mm2`. A plug the harness lacks is added: a
bare designator (`T1`) makes a one-cavity terminal, `X1:6` a connector with the cavities the table
names. A repeated wire designator is refused with `harness.duplicate_designator` and its line.
Excel files are not read: save the sheet as CSV or TSV.

## Connector catalog

A connector is a native part of the `harness-basics` housing or contact category with one or more
manufacturer part records. It is made and edited in the Library workspace like any other part.
`harness.catalog` lists them and needs no open project.

- `query` words match the name, family, library, description, the row and column form (`2x4`) and
  each option's manufacturer, MPN and PPN. Case, spaces and dashes in an MPN do not matter.
- `filter` keys: `cavities_min`, `cavities_max`, `pitch_um`, `gender`, `sealing`, `family`,
  `manufacturer`, `library`, `has_mate`, `has_options`, `show_obsolete`. An obsolete part is hidden
  unless `show_obsolete` is true.
- With `part`, the reply has the one record and its mating `face` (`outline_um`, `cavities`,
  `source`): the part's own drawing, else a grid made from the cavity count, rows and pitch.

`harness.add_plug` with `part` and no `cavities` takes the cavity names from the part and copies the
description, manufacturer, MPN and PPN of the manufacturer part named by `option` (an MPN). A part
with one manufacturer part takes it unasked. `config` names the part configuration. `cavities`
with `part` is refused only when the count differs.

The housing field `harness-basics:mates` names the MPNs of the board headers it mates, comma
separated. Only a named link mates: family, count and pitch are never a guess. A board footprint is
known by its value, with a bracketed suffix such as `(LF)(SN)` left out. `harness.mating_parts`
reads the link both ways. `harness.plug_from_board` with `part` makes the mated plug of that
housing: cavity n meets pad n and other pads are skipped. `harness.mate` with no `pin_map` uses the
same map for a linked pair.

`harness.set_item` on a plug takes `part` with `option`, `adopt_cavities` and `allow_obsolete`.
With `adopt_cavities` the plug gets the new part's cavities; a wired cavity the new part does not
have is refused.

The optional PPN is the manufacturer part specification `harness-basics:ppn`. It shows in
`harness.bom` only with `ppn: true`, and a harness with no PPN saves the same bytes as before.

Refusals: `harness.unknown_part`, `harness.not_a_connector`, `harness.unknown_option`,
`harness.unknown_config`, `harness.obsolete_part`, `harness.conflicting_params`,
`harness.not_a_mate`, `harness.cavity_in_use`.

The bundled `connectors` library holds Molex Micro-Fit 3.0 and Micro-Lock Plus, JST XH and PH and
TE DEUTSCH DT housings with their contacts; its README lists what is assumed.

## Wire specs

A wire spec is a native part of the `harness-basics` wire category: gauge in AWG, cross-section,
outer diameter, insulation, highest temperature, allowed colours and price per meter. A spec that
names a maker has a manufacturer part record with the manufacturer, MPN, PPN and datasheet link. `harness.catalog` with
`kind: "wire"` lists every spec of the loaded libraries: the bundled ones and your own.

A wire spec is one kind of component: the **Wires** tab of **Libraries > Components** (see
[Components](#components)) lists every spec; **Add**, **Duplicate** and **Delete** work on it and the form changes the chosen spec. A
bundled spec only reads: **Duplicate** makes your own copy. Own specs live in the library
`harness-parts`, a folder in the user data folder (`libraries/harness-parts`) that the first save
makes and registers.

| Window | Handle | Runs |
|---|---|---|
| Spec row | `dialog:harness_wire_specs:row:<library>/<id>` | none |
| Add, Duplicate | `dialog:harness_wire_specs:add`, `:duplicate` | none (they fill the form) |
| Wires tab | `dialog:harness_wire_specs:kind:wire` | none |
| Save | `dialog:harness_wire_specs:save` | `app.component_save` with `kind: "wire"` |
| Delete (press twice) | `dialog:harness_wire_specs:delete` | `app.component_delete` |
| Colour swatch | `dialog:harness_wire_specs:color:<code>` | none |
| Close | `dialog:harness_wire_specs:close` | none |

`app.wire_spec_save` takes `name` and `gauge_awg`, `cross_section_milli` or both, and optionally
`od_um`, `insulation`, `temperature_c`, `colors` (codes, comma separated), `price_per_m`,
`manufacturer` with `mpn`, `ppn`, `datasheet` (an http or https link), `datasheet_file`,
`photo_file` and `description`. It is `app.component_save` with `kind: "wire"`. Without `id` it adds a spec; with `id` it publishes
the next revision of that own spec and keeps the older one as `<id>.r<N>.json`, so a wire that
took it before still resolves it. `app.wire_spec_delete` takes `id` and removes every revision. A
bundled spec is refused. Both commands write library files, not project data, so they are no undo
step.

The **Type** row of a wire's Properties lists every spec. A pick runs `harness.set_item` with
`spec` in one undo step: the wire takes the spec's gauge, outer diameter, description,
manufacturer and MPN. So the BOM lists the spec and Fit uses its diameter.

## Components

**Libraries > Components**, the one button of the Libraries group, opens the Components window on
your connectors. A tab per kind (`dialog:harness_wire_specs:kind:<kind>`) changes the list:
Connectors (`housing`), Terminals (`contact`), Seals (`accessory`), Coverings (`covering`), Clips
(`clip`), Labels (`label`) and Wires (`wire`). Every kind has the name, manufacturer, MPN, PPN,
description, price, datasheet link, datasheet file and photo fields. **Add**, **Duplicate**, **Delete**, **Save** and **Close** keep
their handles; the form fields are `dialog:harness_wire_specs:<parameter>`. A bundled part only
reads: **Duplicate** makes your own copy in `harness-parts`.

`app.component_save` takes `kind`, `name` and optionally `manufacturer` with `mpn`, `ppn`,
`description`, `price`, `datasheet` (an http or https link), `datasheet_file` and `photo_file`
(absolute paths). By kind it also takes:

| Kind | Fields |
|---|---|
| `housing` | `family`, `cavities`, `rows`, `pitch_um`, `gender`, `sealing`, `mates`, `contacts` (terminal MPNs) |
| `contact` | `family`, `stud_size`, `cross_section_min_milli`, `cross_section_max_milli`, `max_wires` |
| `accessory` | `accessory_kind` (default `seal`) |
| `covering` | `covering_kind`, `inner_d_max_um`, `wall_um` |
| `clip` | `bundle_min_um`, `bundle_max_um` |
| `label` | `max_characters`, `bundle_max_um` |
| `wire` | `gauge_awg`, `cross_section_milli`, `od_um`, `insulation`, `temperature_c`, `colors`, `price_per_m` (in place of `price`) |

`harness.catalog` lists each kind with these fields. Without `id` the command adds a component;
with `id` it publishes the next revision and keeps the older one, as a wire spec does. The photo
is kept as `media/<id>.png` and the datasheet file as `datasheets/<id>.<type>` in the library
folder; the window shows both. `app.component_delete` takes `id` and removes every revision and
both files; a wire spec is a component too. A bundled part is refused. Neither command is an undo step.

## Board headers

`harness.plug_from_board` adds a connector copied from a board footprint, named by its reference
(`J1`) or placement ID (`footprint-3`). It gets one cavity per pad, named by the pad number and
labelled by the pad net, and is mated with the footprint pad to pad. `harness.mate` mates an
existing plug. Without a `pin_map`, cavity n meets pad n and the counts must match; a `pin_map`
such as `{"5":"1"}` names the pad of each mapped cavity.

- The mate keeps the placement ID, so a reference rename on the board shows in `harness.inspect`
  with no harness edit.
- `harness.inspect` gives a wire with no net of its own the net of the mated pad it ends on.
- Refusals: `harness.no_board`, `harness.unknown_footprint`, `harness.pin_map_mismatch`,
  `harness.unknown_cavity`, `harness.unknown_pad`.

In the Harness workspace, **Capture > Place > Plug from board** lists the board's connectors; a pick
runs `harness.plug_from_board`.

A right click on a plug gives **Mate with header...**, **Edit pin map** and **Unmate**:

- **Mate with header...** lists the board's connectors in the **Tool** section of Properties
  (`harness.mate.header.<reference>`). A pick runs `harness.mate` with the 1:1 map, one undo step.
- When the cavity and pad counts differ, the status bar says so in plain words, and the plug's
  Properties card shows the pin map to fill: one row per cavity (`harness.properties.pin.<cavity>`),
  1:1 by position, each with the pad it meets and that pad's net. **Mate**
  (`harness.properties.mate_apply`) sends it as one `harness.mate`.
- The Properties card of a mated plug shows its header (`harness.properties.mate`) and the same
  rows; a pad pick is one `harness.mate`, one undo step.
- **Unmate** (and Header: None) runs `harness.set_item` with `mates: null`.

## Trace

`harness.follow_signal` follows one signal and only reads. It starts at a board `net`, a cavity or
splice `endpoint`, or a `wire`, and walks net -> mated pad -> cavity -> wires and splices -> far
cavity -> its pad and net, then on to the other mated pads of that net. The walk is depth first
and lists each stop once, so a straight path reads in order.

- Each hop has `kind` (`net`, `pad`, `cavity`, `wire`, `splice`), `designator` (`A`, `J1:1`,
  `X1:1`, `W1`, `S1`), `id` (a UUID, `footprint-N:pad` for a pad, null for a net) and `parent`
  (the index of the hop it came from, null for the first). Both branches of a splice name the
  splice as their parent.
- A net that no mated pad carries gives empty `hops`, not an error.
- Refusals: `harness.trace_start` (none or more than one start, or an open end),
  `harness.unknown_cavity`, `harness.unknown_item`.

A project has one board, so a trace crosses boards only through two headers on that board.
In the Harness workspace, **Analyze > Check > Trace** traces the clicked cavity or wire, on the
Capture page and on the Layout page. On the Layout page a click on a bundle traces the selected
wire in it, else every wire in it, and a click on a node traces the wires that end there. The
canvas highlights the traced wires and cavities. A visible Board pane lights only the pads the
trace passes and the net of the first one, as a click on those pads does, and a Schematic pane
shows their pins and that net. With no Board pane open, a Schematic pane shows the pins.

A ribbon tab does not change the page: only the Capture and Layout tabs, a layout tool and
**Analyze > Fit** do. `app.inspect_editor` reports it as `page` (`capture` or `layout`).

## Board change review

`harness.review_boards` compares each mated plug with its board header as it is now, and only
reads. Each change has a `kind`:

| Kind | When | `location` | `detail` |
| --- | --- | --- | --- |
| `net_renamed` | a cavity label differs from its pad's net | `X1:2` | `B->B2` |
| `pad_added` | the header has a pad the pin map lacks | `X1` | `J1:5 P5` |
| `pad_removed` | a mapped pad is gone and no wire ends on its cavity | `X1:7` | `J1:7` |
| `pad_removed_wired` | a mapped pad is gone and a wire ends on its cavity | `X1:7` | `J1:7` |

`harness.sync_boards` applies the changes in one undo step: it relabels renamed cavities, adds a
cavity named by the pad number for each added pad (skipped when that name is taken), and removes
the empty cavity of each removed pad. It never deletes a wired cavity, so `harness.check` keeps
reporting its `pin_map`. A sync with nothing to change publishes nothing. In the Harness
workspace, **Analyze > Check > Board changes** lists the changes; **Apply** runs
`harness.sync_boards`.

## BOM

In the app, Outputs > Data > BOM opens the BOM window the Schematic uses (same table, sort,
Rows: Per part or Grouped, Format and Export file); a row click selects the row's items on the
Harness pane.

`harness.bom` lists the harness BOM and `harness.export` with `kind: "bom"` returns it as a `csv`,
`tsv`, `xlsx` or `html` file named `<harness>-bom.<format>`. Both only read. The table follows
WireViz, so a WireViz project's `.bom.tsv` compares line for line:

- Columns: `Id`, `Description`, `Qty`, `Unit`, `Designators`, `Manufacturer`, `MPN`.
- Equal items share a row, ordered by description, unit, manufacturer and MPN.
- A plug counts one: `Connector, <type>, <n> pins`; a terminal has no pin count.
- An accessory counts its quantity, or one per populated, any or empty cavity of its plug.
- A wire row is `Wire, <gauge>, <color>` with the sum of the wire lengths in `m`.
  A wire's length is its set or routed length; with neither, the length of its path over the
  layout segments between its two ends (as `harness.auto_layout` routes it); else 0.
- A shield over wires is one row `Shield, <description>` with the length of its longest wire in
  `m`; a shield over a cable shows in the cable's row instead.
- A cable is one row `Cable, <type>, <n> x <gauge>` (`shielded` when a shield covers it) with the
  length of its longest member; its members list no rows of their own.
- A cavity contact counts one; a plugged cavity counts one cavity plug only when the plug's
  housing part names one in `harness-basics:cavity-plug` (such as `housing-sealed-4`).
- Quantities have up to three decimals and no trailing zeros; designators join in natural order.

The TSV has CRLF line ends. In the Harness workspace, **Outputs > Data > BOM** shows the table with
a format choice and **Export...**.

## Production outputs

`harness.export` writes every output from one harness snapshot, named `<harness>-<kind>.<format>`
(`_` in the kind becomes `-`; `wiring_pdf` and `layout_pdf` drop `_pdf`). It only reads, and the same harness gives the same bytes (no time
stamp). A format the kind does not take is refused with `harness.unsupported_format`, an unknown
kind with `harness.unknown_output`. Text files are UTF-8 with CRLF line ends; XLSX and PDF come back
base64, and a PDF reply adds `pages`.

| Kind | Formats | Contents |
|---|---|---|
| `bom` | csv, tsv, xlsx, html | The BOM below. |
| `loading_tables` | pdf, csv, tsv, xlsx, html | One row per plug cavity: `Plug`, `Cavity`, `Label`, `Wire`, `Gauge`, `Color`, `Contact`, `Seal`, `To`. The PDF has one A4 page per plug. |
| `formboard` | pdf | The harness at 1:1 on A3 landscape panels; only panels with harness content print. |
| `formboard_data` | csv | `kind,name,x1_mm,y1_mm,x2_mm,y2_mm,length_mm,bend_radius_mm,note` rows for the board, each printed panel, segments, nodes, plugs, cutlines, clips and labels, in mm from the lower left of the panel grid. |
| `wiring_pdf` | pdf | The Wiring view on an A3 sheet, then the per-plug connection tables. |
| `layout_pdf` | pdf | The Layout view on an A3 sheet, each segment named with its set length. |
| `test_netlist` | csv | `Net, Endpoint` rows, a blank line, then `From, To` continuity pairs. |
| `cut_list` | csv, tsv, xlsx, html | `Wire`, `Spec`, `Gauge`, `Color`, `Cut_mm`, `Strip_A_mm`, `Strip_B_mm`, `Contact_A`, `Contact_B`, `Qty`. |
| `labels` | pdf | One 60 x 20 mm label per label item, on A4. |

- **Contact** at a wire end: the cavity's own contact, else the terminal itself, else the plug's
  per-populated-cavity accessory (the WireViz crimp). Part number first, else the description.
- **Seal**: the housing's cavity plug on a plugged cavity.
- **Formboard**: each segment lies straight at its nominal length, in the direction of its two
  node positions; separate trees stack downward. Wires with a length and no route lie straight
  below, one per row, so a WireViz import without topology still has a formboard. Coverings,
  clips and labels sit where they are. At a plug end a dashed cutline reads `CUT X1` and the plug
  sits beyond it. Each segment label gives `R min`: the largest of its coverings' part bend radius
  and 10 bundle diameters. The drawing is turned (5° steps) and shifted (quarter panels) so the
  fewest panels hold it, and only those print. A panel is named by row letter and column number
  (`B3`). Every page has crop marks, join marks naming the printed panel that continues on each
  edge, a key map of the printed panels, a 100 mm scale bar and a title block (name, revision,
  `released <date>` or `draft`, page n of m, panel, and the SHA-256 digest when released). Print at
  100 % and check the bar measures 100 mm.
- **Wiring and Layout sheets**: A3 landscape with the default sheet frame: zone border (columns
  1-8, rows A-F) and a title block with the revision, `Status` (`released` or `draft`), the release
  date and, when released, `SHA-256 <digest>`. The Wiring sheet draws the plug cards, splices,
  wires in their colours (dashed when spare), inline parts,
  frames and notes; the connection tables follow on their own sheets. The Layout sheet draws the
  segments as bundles, with `(drawn N mm, not to scale)` after the length of an off-scale segment.
- **Test netlist**: wires joined at splices form one net, named by the first wire with a net, else
  the first cavity label, else the first wire. Each net's first endpoint pairs with every other.
- **Cut list**: cut length = nominal + both slacks + pair take-up, strip lengths from `strip_um`,
  each rounded up to the whole mm; rows sorted by spec, colour, then cut length.

## Check

`harness.check` runs 17 rules and only reads. Each finding has `code`, `severity`, `message`,
`items` (UUIDs), `designators` and `location` (such as `X1:6`, `N1-N2` or a node). Findings are
sorted by severity, then location, so the report is the same each run.

| Severity | Rules |
| --- | --- |
| error | `obsolete_part` (a plug's catalog part is obsolete), `open_end` (a non-spare wire end is open), `missing_mate` (the mated footprint is gone), `pin_map` (a cavity maps to a pad the footprint lacks), `duplicate_id` (two items share a designator), `net_mismatch` (a wire joins two different board nets) |
| warning | `unresolved_part` (a plug's part is in no loaded library), `not_a_mate` (a housing that names its mates is mated with another header), `obsolete_part` (a deprecated part), `contact_range` (wire cross-section outside its contact's range; the wires of one cavity add up), `cavity_wires` (a cavity holds more wires than its terminal's `max_wires`, or more than 2 when none is stated), `seal_range` (wire OD outside its contact's seal range), `covering_fill` (fill above 1.0 or below 0.3), `clip_size` (bundle outside the clip range), `empty_cavity` (an empty, unplugged cavity on a sealed housing), `nc_cavity_wired` (a wire ends on a cavity marked not connected), `unknown_color` (a wire colour or stripe that is not a colour code such as `BK` or `GN/YE`, or a colour name) |
| info | `pair_split` (a pair's wires take different segments), `bend_radius` (a node turn is tighter than the covering's minimum bend radius) |

A contact set with `harness.set_cavity` `contact.part` (such as `contact-sealed-20`) gives the
wire and seal ranges. In the Harness workspace, **Analyze > Check > Run check** lists the
findings under the canvas; a row click selects the item and zooms the canvas to it.

## Variants

A variant is a named build of the harness. `omit` drops plugs, wires, groups, splices, clips,
labels and coverings; a wire end on an omitted plug or splice becomes open. `replace` maps an
item to another part (`{"X1":{"library":"harness-basics","id":"housing-sealed-4","revision":1}}`).
`harness.bom`, `harness.export`, `harness.check` and `harness.inspect` take `variant` (UUID or
name) and work on the filtered harness; export file names carry the variant (`Lead-Short-bom.tsv`).
An unknown item is refused with `harness.unknown_item`, an unknown variant with
`harness.unknown_variant`, a used name with `harness.duplicate_variant`. Deleting an item drops
it from every variant. A variant may also end a wire elsewhere than the full harness does:
`harness.set_item` with `variant` and only `from` or `to` in `fields`, or `harness.move_connections`
with `variant`, moves the wire end in that variant only. The cavity must not be plugged. The variant stores the moved ends in
`ends` (wire UUID to `from` and `to`); an end moved back to where the full harness has it is
dropped. The full harness and the other variants keep their ends. Two wires on one cavity of a
variant are allowed, as in the full harness; the check of that variant warns past the terminal.
Bend points and positions are the one drawing of the harness, the same in every variant.
In the Harness workspace a wire end dragged while a variant is shown is that variant's move. The status bar then
says so (`W3 moved in Variant 1 only. The full harness keeps it on X3:1 - X2:2.`), the Wires card
shows that end in the accent colour with a dot (`harness.table.own.<wire>.<from|to>`), and the
Properties card writes **Only in Variant 1** under it. In the Harness workspace, **View > Variant > New variant** adds a variant
that omits the selected items, and the **Variant** list beside it in the ribbon (`harness.variant`) picks the build shown. The Browser lists the same builds in its **Variants** branch (`browser:<view>:variant-full`, `browser:<view>:variant:<name>`): a row click shows that build and the row of the build shown is lit.

## Release

`harness.release` freezes the current revision. It is refused with `harness.release_blocked`
while `harness.check` finds an error on the full harness or on any variant. The release record
keeps the revision, the date, the note and `digest`: the SHA-256 of the canonical harness
document without its release list. The harness then moves to the next revision (`A` to `B`, `Z`
to `AA`). The reply `files` hold the full output set stamped with the released revision:
`Lead-rev-A-bom.tsv`, `-loading-tables.pdf`, `-formboard.pdf`, `-test-netlist.csv`,
`-cut-list.csv`, `-labels.pdf`, `-wiring.pdf` and `-layout.pdf`; the formboard title block reads
`Rev A - released <date>` and every drawing carries the digest.
In the Harness workspace, **Outputs > Release > Release revision** shows the check errors,
takes a note and saves the output set as one ZIP (`Lead-rev-A.zip`).

## Ribbon, keys and MCP

Every Harness ribbon button runs a `harness.*` command, a window command, or a Harness key action
(`harness.tool.*`) that runs the same command as its button. The table
`crates/app/src/harness_workspace/tools.rs` (`RIBBON`) lists each button, and the app test
`every_harness_ribbon_button_maps_to_a_command_or_tool` fails on a button that maps to nothing.
The keys work in the Harness workspace only, unless a text field has the keyboard. They are listed
under **Harness** in Preferences > Shortcuts and can be changed there.

| Key | Action | Runs |
|---|---|---|
| `Esc` | Select tool (fixed key) | none |
| `P` | Add a 4-cavity plug | `harness.add_plug` |
| `T` | Add a terminal | `harness.add_plug` |
| `W` | Wire tool | `harness.add_wire` per cavity pair |
| `C` | Group the selected wires into a cable | `harness.group` |
| `Shift+P` | Twist the two selected wires into a pair | `harness.group` |
| `S` | Splice the selected wires | `harness.add_splice` |
| `O` | Node tool (`N` changes the grid) | `harness.add_node` |
| `G` | Segment tool | `harness.add_segment` |
| `R` | Route the selected wire | `harness.route_wire` |
| `V` | Covering tool | `harness.dress` |
| `K` | Clip tool | `harness.dress` |
| `L` | Label tool | `harness.dress` |
| `M` | Show the selected wire’s measurements in Properties | `harness.inspect` |
| `Shift+T` | Trace tool | `harness.follow_signal` |
| `F5` | Run check (Analyze tab) | `harness.check` |
| `Shift+S` | Scale view: hatch layout segments drawn off their length, each with a Fit button | `harness.fit_segment` (Fit) |

## Pane layout, Browser, Properties, camera and grid

The Harness pane is laid out as the Schematic pane is. The canvas fills the pane. The from-to table
(the Fit table on **Analyze > Fit**, with the check results beside it) is a strip under the canvas.

| Part | What it does | Handles |
|---|---|---|
| Browser (left card) | Lists the harnesses and, under the shown one, its variants (while it has one), plugs and terminals, wires, inline parts (each diode and resistor with its value and its wire, `browser:<view>:inline:<designator>`; a right click opens its canvas menu), cables, splices and nets. A row click selects the item and, on a zoomed canvas, brings it to the middle; a double click fills the view with it. The selected item's row is lit. The search field keeps the rows that match. | `browser:<view>:harness:<name>`, `:plugs`, `:plug:<X1>`, `:wires`, `:wire:<W1>`, `:cables`, `:cable:<C1>`, `:splices`, `:splice:<S1>`, `:nets`, `:net:<name>`, `:collapse`, `field:Search harness` |
| Properties (right card) | Shows the selected item's fields. A field commits when it loses focus, as one `harness.set_item` with that field: one undo step. A refusal shows in the status bar. | `harness.properties.<field>` |
| Navigation bar (bottom of the canvas) | The Schematic bar: zoom out, zoom in, Fit, zoom to selection. | `canvas_navigation:<view>:zoom_out`, `:zoom_in`, `:fit`, `:zoom_selection` |
| Status bar (right end) | The grid spacing and snap menu, the zoom in percent of Fit, and the pointer position, in millimetres. | |
| Tool section (top of Properties) | The fields of the active tool: the Segment tool's length, plus and minus, the Label tool's text, and the connector list of Plug from board and Mate. A tool that asks for input opens Properties. Nothing is drawn over the canvas. | `harness.properties.tool`, `harness.layout.segment_length`, `harness.layout.segment_plus`, `harness.layout.segment_minus`, `harness.layout.label_text`, `harness.board_pick.<reference>`, `harness.mate.header.<reference>` |

Properties fields by item: plug, cable, pair, shield and splice have `designator`, `description`,
`manufacturer` and `mpn`; a wire adds `color`, `gauge` (an AWG number, or `0.5 mm2`), `net` and
`length`, `plus`, `minus` in mm (a routed wire shows its path length, read only); a segment has
`length`, `plus` and `minus`; a node has `name`.

The camera zooms from 25 % to 400 % of Fit. The wheel zooms about the pointer and the middle button
pans, with the Navigation preferences of the other canvases. `F` and the Fit button show the whole
harness. MCP callers use the window commands on the Harness view: `view.fit`, `view.zoom`
(`zoom_percent`), `view.zoom_to_selection` and `view.set_grid` (`spacing_nm`, `snap`). The camera is
in `app.inspect_editor` as `camera` (`zoom`, `pan`).

The grid is drawn as dots or lines, or hidden: **View > Display > Grid**, with **Dot grid**,
**Line grid** and **Snap to grid** in its menu, and the grid menu of the status bar for the spacing
(25, 10, 5, 2.5 or 1 mm) and the snap. The settings are preferences, as the Schematic grid is:
`harness_grid_visible`, `harness_grid_style` (`dots`, `lines`), `harness_grid_snap` in
`app.set_preferences`, and the spacing in `view.set_grid`. With snap on, a new node and a new or
moved note land on the grid. One wiring canvas point is one millimetre.

The **Import** tab holds **WireViz** and **From-to sheet** (`toolbar:Import:WireViz`,
`toolbar:Import:From-to sheet`); **Capture** keeps the drawing tools. Each Harness tool has its own
icon, an SVG master in `crates/chrome/assets/harness`.

## Context menus, cables, auto layout and the table strip

A right click opens the Schematic context menu (the same component: icons, text size and group
order). Every row runs a `harness.*` command as one undo step, or opens the Properties field it
names. Rows are published as `canvas_menu:<view>:harness:<kind>:<item>:<row>`.

| On | Rows |
|---|---|
| Wire (its line or label) | Properties, Edit spec (Gauge, Color, Type), Rename, Set length/tolerance, Twist with..., Add to cable, Add shield, Split with splice, Reroute, Highlight net, Select connected, Copy, Delete |
| Plug header | Properties, Rename, Rotate, Wider, Narrower, Add or Remove shell, the configurations, Delete |
| Cavity | Not connected, Plug cavity or Unplug cavity |
| Splice | Properties, Rename, Select connected, Delete |
| Cable, pair, shield | Properties, Rename, Select wires, Ungroup |
| Layout node | Properties, Rename, Delete |
| Layout segment | Properties, Set length/tolerance, Split here, Add bend point, Tidy, Fit to length, Delete |
| Clip | Select, Delete |

**Split with splice** is `harness.split_wire`; **Twist with...**, **Add to cable** and **Add
shield** are `harness.add_group`, or `harness.set_item` with `members` when the group is there.

A twisted pair's glyph, a cable's band and a shield's band lie along their wires at any angle.
With **Cables** on in the top bar (`harness.view.cables`, on by default) a cable is one jacket
line: its cores fan out only near the plugs, each with its label there, and a pair inside the
cable shows its twist where its cores fan out. With it off every core keeps its own curve under a
band. A click on a jacket, a twist or a group name selects the group
(`harness.canvas.group.<designator>`).

### Connector picture

Every plug has a mating face: the housing outline and its cavities by name. `harness.cavity_loads`
returns it in `drawing` and says where it comes from in `source`:

| `source` | The face is |
|---|---|
| `part` | the drawing kept with the plug's catalog part |
| `footprint` | made from the mated board header: each mapped pad is a cavity (at its drill size), the courtyard is the outline (the pads' box when there is none), and x is mirrored, because the plug is seen from its mating side |
| `grid` | made from the plug's cavities, with the rows and pitch of its part when it has one |

**Pin faces** and **Photos** are independent display controls in Capture and Layout. Use the bottom
canvas buttons or **View > Connector images**. Enable both to compare the photograph with its
numbered drawing side by side. A photograph has no pin targets; select pins on the generated face.
A connector without an attached photo displays **No photo** when Photos is on.

Select a plug and open **Properties > Photo > Add photo**. The desktop editor imports a PNG or JPEG,
applies camera orientation, and stores a thumbnail in the project. **Replace photo** and **Remove
photo** change that plug only. Each change supports undo. A photo stays attached when the project
is reopened on another computer.

The existing `harness.view.pictures` target switches pin faces. `harness.view.photos` switches
photographs. Capture pin targets use `harness.canvas.face.<plug>.<cavity>`. Layout uses
`harness.layout.face.<plug>.<cavity>`. The selected plug also has its detail pinout card in Capture.

The Layout view of a harness with no nodes lays itself out once from the wiring
(`harness.auto_layout`: one undo step). **Layout > Topology > Auto layout** runs it again for
plugs and splices added since. A plug or splice with no node shows as a chip at the top left of the
Layout view (`harness.layout.unplaced.<designator>`); with the **Node** tool, a click on the chip
puts a node on it.

The Color cell of the from-to table has a red outline when its color code is not known; the check
lists it as `unknown_color`.

## Wires card, view toggles, moving items and multi-select

The from-to table is the **Wires** card. It floats at the bottom of the canvas, and docks left or
right or bottom by a drag of its title or its position menu (`panel:Wires:drag`, `panel:Wires:position`,
`panel:Wires:collapse`), as the Properties card does. The columns align on the left. **Wire type** shows the conductor spec.
**Cable type** shows its multicore cable type and stays empty for a standalone wire. The Color cell
(`harness.table.color.<wire>`) shows a swatch and the full colour name (`White / Blue`); a wire with
a stripe has a two-tone swatch. A click opens the swatch picker: `...:base:<code>` sets `color` and
`...:stripe:<code>` (or `...:stripe:none`) sets `stripe`, each as one `harness.set_item`.
On Analyze, a strip under the canvas holds the Fit table and the check results.

The view toggles are icon buttons in the bottom bar, beside the zoom buttons
(`harness.view.<name>`); the tooltip names the view, its state and its key. Dashes mean a spare
wire only. With **Unrouted** on, a wire not yet routed on the layout keeps its solid line and gets
a hollow diamond after its name (`harness.canvas.unrouted.<wire>`).

A wire moves in three ways, each one undo step. A drag of the cavity it ends on, dropped on a free
cavity or a splice, moves that end there (`harness.move_connections`; a cavity with no wire starts a
new wire instead, and Ctrl moves in both cases). A drag of the blue handle of a selected wire does
the same for one end (`harness.set_item`). The **From** and **To** rows of the Properties card
(`harness.properties.from`, `harness.properties.to`) list the free cavities and the splices of the
build shown. A drag of the wire's body adds a bend point where it was grabbed and drops it where
the drag ends (`harness.set_waypoints`); a double click adds one in place. On the layout a drag
along a segment marks a range, so a segment bends by a double click or by its menu.

A plug card drags by its title and a splice by its dot; the drop is one `harness.set_item`
(`position`). **Auto place** in the plug menu clears it. On the layout, a node dragged to an empty
place moves there (dropped on a node, it joins the two with a segment), and a clip drags along its
segment by its name (`at_um`). The **Label** tool puts a label on the segment clicked; with no text
typed it reads `Label`, and the Properties card edits it (`harness.layout.label.<designator>`).

Ctrl or Shift with a click adds an item to the selection, or takes it out, on both canvases and in
the Wires card. The selection is the same in all three.

A right click on a harness in the Browser (`browser_menu:<view>:harness:<name>`) gives **Rename**,
**Properties** and **Delete** (`harness.rename`, `harness.delete`; one undo step each). The
Properties card with nothing selected shows the harness and its name field.

The Properties card groups its fields under section titles. A field with a known set of values is a
dropdown: a wire's color, stripe, gauge and type, a terminal's kind, a plug's rotation, and a
shield's drain wire and what it connects to. A shield with a termination draws its drain lead to
that cavity or splice. **Remove shield** in the shield's or the wire's menu deletes the shield and
keeps its wires.

## The harness-basics library

The bundled `harness-basics` library holds the wire category and generic wire specs
(`wire-txl-20`, `wire-txl-22`, `wire-gxl-18`), housings (`housing-generic-8`, and
`housing-sealed-4`, which names a cavity plug) and a ring
terminal (`ring-terminal-m4`), plus the housing, contact, covering, clip, label and accessory
categories. Edit or add specs in the Library workspace.

## Example

```json
{"command":"harness.add_plug","params":{"harness":"Cable A","kind":"connector","cavities":8,"expected_revision":3}}
{"command":"harness.add_plug","params":{"harness":"Cable A","kind":"terminal","expected_revision":4}}
{"command":"harness.add_wire","params":{"harness":"Cable A","from":"X1:6","to":"T1:1","gauge":20,"color":"BK","expected_revision":5}}
```
