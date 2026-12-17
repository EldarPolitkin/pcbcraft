# Harness storage

A wire harness is project data. Each harness is one JSON document,
`harnesses/<harness-uuid>.json`, beside `project.json`.

## Entry point

`project.json` uses `pcbcraft-project/79` while the project has at least one
harness. Format 79 accepts every `pcbcraft-project/78` record, each of them
optional, `page_references` included. It requires `harnesses`: the harness
UUIDs in ascending order, 1 to 128 of them.

```json
"harnesses": ["0b9c2a5e-7f1d-4c1e-9a43-2f6d0c8b1e57"],
```

A project without a harness keeps its earlier format and its bytes. Deleting
the last harness returns the project to that format, and the save removes the
harness file.

## Harness document

| Field | Contents |
|---|---|
| `format` | `pcbcraft-harness/1` |
| `harness.id` | The harness UUID. It must match the file name and the registry. |
| `harness.name` | 1 to 200 characters, unique in the project without regard to case. |
| `harness.revision` | The harness revision. A new harness starts at `A`. |

The later harness records (plugs, wires, groups, splices, nodes, segments,
clips, labels, variants and releases) are optional and are omitted while
empty. An unknown field is refused.

## Open rules

- A registered UUID without its document is refused.
- A UUID-named document in `harnesses/` that the registry does not list is
  refused as an unexpected project document.
- Other files directly in `harnesses/` belong to the user and are left alone.
- A first save that would claim a `harnesses/` folder that already holds
  UUID-named documents is refused.
- Earlier project formats never own the `harnesses/` folder.

## Commands

| Command | Edits | Result |
|---|---|---|
| `harness.create` | Yes | Adds an empty harness at revision A. Returns its UUID in `harness`. |
| `harness.rename` | Yes | Renames a harness. A rename to the same name changes nothing. |
| `harness.delete` | Yes | Deletes a harness and everything in it. |
| `harness.list` | No | ID, name, revision, plug count and wire count of each harness. |
| `harness.inspect` | No | One harness in full, as stored. |

Each edit takes `expected_revision` and is one undo step. The `harness`
parameter accepts the UUID or the name. The GUI Harness workspace and MCP run
the same commands.
