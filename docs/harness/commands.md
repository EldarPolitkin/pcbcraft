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
