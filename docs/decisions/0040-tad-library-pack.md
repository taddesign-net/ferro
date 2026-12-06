# 0040. TaD library pack and the TaD Library Management list

- **Status:** Accepted (the director, 2026-12-05, in chat)
- **Date:** 2026-12-05
- **Affects:** D-109 (this ADR); D-66, D-67, ADR 0013 §12 (licence, layout), ADR 0039 §5 and its Q1 (answered here), `docs/families/README.md`

## Context

The director wants a spoon-fed library with as many items as Enscape's asset
library, and as good-looking. The list of items is the *TaD Library
Management* workbook: 10 tabs, about 2,255 rows, grouped in subcategories
with sizes taken from public product-dimension pages.

| Tab | Rows | State on 2026-12-05 |
|---|---|---|
| Storage Furniture | 398 | about 100 modelled in Revit by a contractor for Ta.D |
| Chairs & Seating | 99 | about 100 modelled in Revit by a contractor for Ta.D |
| Tables & Desks | 624 | not started |
| Kitchen Objects | 461 | not started |
| Living Room Objects | 410 | not started |
| Beds & Sleepers | 105 | not started |
| Dining Objects | 101 | not started |
| Bathroom, Support & Utility, Bedroom Objects | 57 | not started |

Two sources are at hand:

- 201 `.rfa` families that Ta.D commissioned and owns (the first two tabs);
- about 53,000 third-party `.rfa` files in the director's Revit library
  (Autodesk, manufacturers, download sites).

D-66 and ADR 0013 §12 forbid shipping content derived from Revit or
manufacturer files. That rule was written for third-party content: Ferro
cannot relicense it. It did not consider content that Ta.D owns.

Most rows name a branded product (a furniture retailer's wardrobe, a
designer vase). Shipping branded names or close copies of protected designs
in an open library is a trademark and design-right risk.

## Decision

1. **Two routes, chosen by the director (A + B).**
   - **A: rebuild.** Every row not owned by Ta.D is rebuilt as a
     parametric family written by a generator script, as
     `scripts/gen_furniture.py` does. Third-party `.rfa` files and the
     product pages are only a reference for kinds, proportions and sizes.
     No geometry, texture or text is copied from them. These families go
     into `library/standard/` under CC0-1.0, as today.
   - **B: convert Ta.D's own families.** The 201 Ta.D-owned families are
     converted on the director's machine by the ADR 0039 converter, with
     `provenance.licence` `LicenseRef-TaD-Library` and
     `redistributable: true`. They ship in a new pack, `library/tad/`; the
     ADR 0039 §5 library gate allows that pack's licence. This answers
     ADR 0039 Q1: everything else the converter produces stays private.
2. **Ta.D pack.** `library/tad/pack.json` has `id` `tad`, `name`
   `Ta.D Library`, and `licence` `LicenseRef-TaD-Library`. The licence
   text lives in `library/tad/LICENSE.md`: free to use in any project made
   with Ferro or any other tool, and not to be resold or redistributed as a
   library. Only content that Ta.D owns may go into this pack.
   `library/tad/PROVENANCE.md` lists each family id and the Ta.D
   commission it comes from. No `.ffa` key is added for this.
3. **D-66 amended.** Ferro still never redistributes converted third-party
   content. Content converted from `.rfa` files that Ta.D owns may ship, but
   only in the Ta.D pack.
4. **Generic names.** Families and types are named by kind and size
   (`Wardrobe 2 Door`, type `800 × 550 × 1800`), never by brand, product or
   designer, in both packs. Converted Ta.D families are renamed this way on
   conversion, and a converted family whose shape copies a protected design
   too closely is rebuilt by route A instead.
5. **One family per shape, one type per row.** A subcategory is covered by
   a few parametric families, one per distinct shape (a bookcase with open
   shelves, a ladder bookcase, a cube unit). Each workbook row that differs
   only in size becomes a `FamilyType` of that family, so the count of
   placeable items follows the workbook without one file per row. Small
   round objects (glasses, bowls, vases, pots) are `revolve` families.
6. **Categories.** No new category. Furniture rows use `furniture`; kitchen
   and bathroom fixtures use the existing categories (`casework`,
   `plumbing_fixtures`); decor and tableware use `furniture` with a `face`
   host, so they sit on a table top, a shelf or a wall.
7. **Order.** Large furniture first: Tables & Desks, Beds & Sleepers, the
   rest of Storage Furniture and Chairs & Seating, then Bathroom and
   Support & Utility, then decor (Living Room, Kitchen, Dining, Bedroom).
   The 201 Ta.D families convert in parallel, once the converter exists.
8. **Look.** Every family has a fine detail level with the small parts
   (handles, legs, cushions, rims), PBR materials from the bundled material
   set by part (wood, metal, fabric, glass, ceramic), and a preview. Full
   textures and coloured render previews are a later step, owned by
   viewport-render, and need their own leaf.

## Alternatives considered

- **Convert the third-party library (53,000 files).** Rejected: Ferro
  cannot relicense it (D-66).
- **Put Ta.D's families in the CC0 pack.** Rejected by the director:
  anyone, competitors included, could take and resell them.
- **Keep product names.** Rejected by the director: trademark risk in a
  public, open-source library.
- **One family per workbook row.** Rejected: 2,255 files, mostly the same
  shape at another size, many times the work, and a slower library.

## Consequences

- `library/` holds two packs. `scripts/library_index.py` and the library
  scan already read any pack with a `pack.json`, so no code change is needed
  for the layout. Packaging copies `library/tad/` with the rest.
- The converter is ADR 0039 (M7-7.12.32 provenance and format step,
  M7-7.12.33 converter). A first implementation was written for this ADR
  before ADR 0039 existed (`m7/interop-rfa-export`, M7-7.12.51); it is
  the starting point of M7-7.12.33.
- The workbook stays outside the repository. The plan in
  `docs/families/README.md` keeps only subcategories, generic shapes and
  counts.
- Each generator follows the families team's rules: flex every type at every
  detail level, a joint between parts, previews checked by eye, and the
  corpus re-blessed after any change to bundled geometry.
