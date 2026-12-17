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
| `harness.inspect` | no | `harness` | `harness` (the stored document) |
| `harness.add_plug` | yes | `harness`, `kind` (`connector` or `terminal`), `cavities?` (count or names), `designator?`, `labels?`, `part?`, `description?`, `manufacturer?`, `mpn?` | `plug` (`id`, `designator`) |
| `harness.add_wire` | yes | `harness`, `from`, `to`, `spec?`, `gauge?`, `color?`, `net?`, `designator?`, `spare?` | `wire` (`id`, `designator`) |
| `harness.set_item` | yes | `harness`, `item`, `fields` | `revision` |
| `harness.delete_items` | yes | `harness`, `items` | `revision` |
| `harness.add_accessory` | yes | `harness`, `plug`, `description`, `manufacturer?`, `mpn?`, `qty`, `unit` | `revision` |
| `harness.import_wireviz` | yes | `name`, `yaml` (the file text) | `harness` (UUID), `warnings` |
| `harness.import_fromto` | yes | `harness`, `text`, `separator?` (`,` or a tab) | `revision` |
| `harness.bom` | no | `harness`, `variant?` | `columns`, `rows` |
| `harness.export` | no | `harness`, `kind` (`bom`), `format` (`csv`, `tsv`, `xlsx`, `html`), `variant?` | `file` (`name`, `encoding`, `contents`) |

## References

- `harness` is a harness UUID or its name.
- `item` and `items` take a plug or wire UUID or its designator (`X1`, `W1`).
- A wire end is `<plug>:<cavity>`, such as `X1:6`. A one-cavity plug may be named alone (`T1`).

## Designators

Connectors get `X1`, `X2`, ...; terminals `T1`, `T2`, ...; wires `W1`, `W2`, ... The next free
number is used. A designator is 1-32 characters with no spaces or colons, unique in the harness.

## Wires

A cavity holds one wire: a second wire on it is refused with `harness.cavity_in_use` (join two
wires with a splice). A wire needs a `spec` part or a `gauge`:

- `spec` is a native part reference, such as
  `{"library":"harness-basics","id":"wire-txl-20","revision":1}`. Its `harness-basics:gauge-awg`
  (or `harness-basics:cross-section`) and `harness-basics:outer-diameter` fill the wire.
- `gauge` is an AWG number (`20`), `{"awg":20}` or `{"mm2_milli":500}` for 0.5 mm².

The colour is a code such as `BK`, `GN` or `GN/YE`, kept on the wire, so one spec part serves
every colour.

## `harness.set_item` fields

| Item | Fields |
|---|---|
| Plug | `designator`, `description`, `manufacturer`, `mpn`, `part` (null clears), `labels` |
| Wire | `designator`, `color`, `net` (null clears), `gauge`, `spec` (null clears), `spare`, `description`, `manufacturer`, `mpn` |

Any other field is refused with `harness.unknown_field`.

## Deleting

`harness.delete_items` refuses a plug that a remaining wire ends on (`harness.item_in_use`).
List the wire in `items` too to delete both in one step.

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

## BOM

`harness.bom` lists the harness BOM and `harness.export` with `kind: "bom"` returns it as a `csv`,
`tsv`, `xlsx` or `html` file named `<harness>-bom.<format>`. Both only read. The table follows
WireViz, so a WireViz project's `.bom.tsv` compares line for line:

- Columns: `Id`, `Description`, `Qty`, `Unit`, `Designators`, `Manufacturer`, `MPN`.
- Equal items share a row, ordered by description, unit, manufacturer and MPN.
- A plug counts one: `Connector, <type>, <n> pins`; a terminal has no pin count.
- An accessory counts its quantity, or one per populated, any or empty cavity of its plug.
- A wire row is `Wire, <gauge>, <color>` with the sum of the wire lengths in `m`.
- Quantities have up to three decimals and no trailing zeros; designators join in natural order.

The TSV has CRLF line ends. In the Harness workspace, **Outputs > Data > BOM** shows the table with
a format choice and **Export...**.

## The harness-basics library

The bundled `harness-basics` library holds the wire category and generic wire specs
(`wire-txl-20`, `wire-txl-22`, `wire-gxl-18`), a housing (`housing-generic-8`) and a ring
terminal (`ring-terminal-m4`), plus the housing, contact, covering, clip, label and accessory
categories. Edit or add specs in the Library workspace.

## Example

```json
{"command":"harness.add_plug","params":{"harness":"Cable A","kind":"connector","cavities":8,"expected_revision":3}}
{"command":"harness.add_plug","params":{"harness":"Cable A","kind":"terminal","expected_revision":4}}
{"command":"harness.add_wire","params":{"harness":"Cable A","from":"X1:6","to":"T1:1","gauge":20,"color":"BK","expected_revision":5}}
```
