# Harness basics library

Generic parts for the Harness workspace: wire specs, connector housings (one sealed, naming a
cavity plug for empty cavities) and a ring terminal,
with the categories their fields come from. Two sealed crimp contacts cover 20 and 24 AWG.
`configurations/` holds harness sidecars (`pcbcraft-harness-part/1`): the sealed 4-way housing's
named accessory lists (`Sealed`, `Sealed with boot`) with their per-cavity contact, seal and cavity
plug rules, and its own to-scale outline and mating face. A sealed crimp contact states its wire and seal ranges and the braided sleeve its minimum bend radius, for `harness.check`. The parts have no symbol and no package; a harness
item refers to them for its gauge, outer diameter and description.

- **Wire** (`harness-wire`): gauge in AWG or a cross-section in thousandths of a square
  millimetre, outer diameter, insulation material and rated current. Revision 2 of the category
  adds the highest temperature, the allowed colours and the price per meter, for a person's own
  specs (Harness > Libraries > Wire specs). The wire colour is set on each harness wire, so one
  wire spec serves every colour.
- **Housing**, **contact**, **covering**, **clip**, **label** and **accessory** categories hold the
  fields later harness checks read.

Pick a wire spec with `harness.add_wire` (`spec`) or `harness.set_item` (`fields.spec`).
In covering Properties, choose the Raychem RNF-100 6.4 mm part to carry its TE Connectivity MPN into the BOM. The manufacturer lists RNF-100-1/4-0-SP as active, with a 6.4 mm minimum expanded ID, 3.2 mm maximum recovered ID and 0.65 mm nominal recovered wall. [TE product specifications](https://www.te.com/en/product-5053094080.html)

Revision 2 of the housing category adds family, rows, gender, sealing, the mating header MPNs and
an optional PPN; revision 2 of the contact category adds family and PPN. Revision 1 parts stay valid.
Revision 4 of the contact category adds `max-wires`, the most wires one crimp takes, for the
`cavity_wires` rule of `harness.check`; a contact that does not state it is checked against two.
