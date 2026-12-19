# Connectors library

Real wire-to-board and wire-to-wire connector families for the Harness workspace: housings, their
crimp contacts and the board headers each housing mates. Every record is a native part of a
`harness-basics` category (housing or contact, revision 2) with one manufacturer part record.
`configurations/` holds one harness sidecar per housing: its mating face and a `Standard`
configuration that loads the right contact for each connected cavity.

| Family | Housings | Contacts | Mating headers named |
|---|---|---|---|
| Molex Micro-Fit 3.0, 3.00 mm, dual row | 43025-0200 to -1200 | 43030-0001, 43030-0004 | 43045-xx12 |
| Molex Micro-Lock Plus, 1.25 mm | 5055650201 to 5055650801 | 5054311000 | 505567xx71, 505568xx71 |
| JST XH, 2.5 mm | XHP-2 to XHP-8 | SXH-001T-P0.6, SXH-002T-P0.6 | BnB-XH-A, SnB-XH-A |
| JST PH, 2.0 mm | PHR-2 to PHR-8 | SPH-002T-P0.5S, SPH-004T-P0.5S | BnB-PH-K-S, SnB-PH-K-S |
| TE DEUTSCH DT, sealed | DT06-2S, 3S, 4S, 6S, 08SA, 12SA | 0462-201-16141 | none (in-line DT04 receptacle) |

## What is read from a datasheet and what is assumed

Read from the maker's public datasheet or product page: part numbers, circuit counts, row counts,
pitch of Micro-Fit, Micro-Lock Plus, XH and PH, contact wire ranges, the DT wedgelock and sealing
plug numbers.

Assumed, and tagged with an `assumed ...` keyword on the part (`assumed face drawing`, `assumed pitch`,
`assumed cross-section range`):

- Every mating face is drawn from the pitch and the circuit count, not traced from the maker
  drawing. Cavity 1 is top left. DT faces number back along the second row.
- DT cavity pitch 4.44 mm comes from a distributor listing.
- The DT contact cross-section range is taken from its 16-20 AWG range.
- JST header numbers for circuit counts 3, 5, 6 and 7 follow the series naming rule.

No record carries a PPN. A team adds its own number in the manufacturer part record
(`harness-basics:ppn`) of its own library.
