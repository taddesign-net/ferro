# TCVN sources for bundled family sizes

Every size a bundled family takes from a Vietnamese standard is listed here with its source
(director 2026-12-05; rule on the M7-7.12.12 and M7-14.17 leaves). Only the numbers are
recorded, because sizes are facts. No standard text is copied. A size with no public source,
or whose sources disagree, is listed as **open** and the family keeps a nominal value.

Read on 2026-12-05. The pages are public text copies, not the official STAMEQ editions. A
verifier checks each number against the cited clause; with the official PDF where possible.

| Ref | Standard | Public copy read |
|---|---|---|
| A | TCVN 4474:1987 *Thoát nước bên trong — Tiêu chuẩn thiết kế* (internal drainage) | https://caselaw.vn/van-ban-phap-luat/259898-tieu-chuan-viet-nam-tcvn-4474-1987-ve-thoat-nuoc-ben-trong-tieu-chuan-thiet-ke-nam-1987-tinh-trang-hieu-luc-khong-xac-dinh |
| B | TCVN 4513:1988 *Cấp nước bên trong — Tiêu chuẩn thiết kế* (internal water supply) | https://caselaw.vn/van-ban-phap-luat/259769-tieu-chuan-viet-nam-tcvn-4513-1988-ve-cap-nuoc-ben-trong-&ndash |
| C | TCVN 7336:2021 *Phòng cháy chữa cháy — Hệ thống sprinkler tự động — Yêu cầu thiết kế và lắp đặt* | https://qlda.gxd.vn/van-ban/pccc/tcvn-7336-2021.html |

No newer standard replacing A or B was found; Ministry of Construction drafts of 2022–2024
still cite both.

## Used by the library (M7-14.17, M7-14.17.1)

| Family | Size | Value | Source | Clause | Note |
|---|---|---|---|---|---|
| WC | waste (drain) diameter | 100 mm | A | Bảng 1 (branch from a WC) | §6.9 is about the stack (ống đứng: at least 75 mm, 100 mm when it takes WC waste), which agrees but is not the branch size. |
| Sink (kitchen, 1 bowl) | waste diameter | 50 mm | A | Bảng 1 | The public copy's table is a text dump; the size is matched to the fixture by row position. Verify against the original. |
| Floor Drain | outlet diameter | 50, 75, 100 mm (bathrooms at least 50) | A | §4.16, §4.18, §4.22 | The DN 75 type (M7-14.17.4) connects to a 75 mm pipe of the PVC-U drainage pipe type (M7-14.33, sizes below); the steel default rounds 75 to 80. |
| WC | seat height (nominal 400 + 20 mm seat) | 400–420 mm | A | §4.10 | Geometry only, not a parameter. |

## Open

| Item | Why open |
|---|---|
| Supply pipe diameter per fixture (sink, WC; 15 mm used) | B Bảng 2 (§3.5) lists 10–15, 15, 20–25 and 25–32 mm, but the public copy scrambles the columns, so the fixture each size belongs to cannot be read. |
| Fixture mounting heights as defaults | A §4.12–4.15 gives the wash basin as 780–800 mm and the kitchen sink as 750 mm. The bundled sink keeps 850 mm, the height of the bundled base cabinets, so it does not claim A for height. |
| WC outlet distance (305 mm), inlet thread, basin waste outlet | TCVN 6073:2005 has been replaced by TCVN 12647 to 12650:2020, which follow EN 997 / EN 35. Their full texts are not public, so 305 mm stays nominal. |
| Sprinkler connection DN, K-factor | C does not set them; K comes from the manufacturer (C §B.2.2). DN 15 and DN 20 are nominal. C §5.2.12–5.2.13 gives 80–300 mm from the heat-sensitive element to the ceiling, which is a placement rule, not a family size. |
| Sprinkler spacing per hazard group | C Bảng 1 (§5.1.3) is scrambled in the public copy. |
| Fan coil unit, air handling unit, panel light and panel board sizes (M7-14.17.1) | Not searched separately: no TCVN is known to set equipment or luminaire dimensions or connection sizes, which come from manufacturers. A verifier who finds one opens a leaf. All types are common nominal sizes, and no family names a standard. |
| Diffuser and grille sizes | No TCVN found that sets them (TCVN 5687:2010 was not read for this). Sizes are common nominal sizes. |

## PVC-U drainage pipe sizes (for bim-model M7-14.33)

Pipe connectors match on the nominal diameter, so the drainage pipe type needs pairs: a
nominal drainage diameter (as TCVN 4474:1987 names fixture drains) and the PVC-U pipe that is
used for it. Read on 2026-12-05.

| Ref | Source | Page read |
|---|---|---|
| D | TCVN 8491-2:2011 (ISO 1452-2:2009, modified) *PVC-U pipes for water supply, drainage and sewerage under pressure, part 2: pipes*. Scope (§1) includes drainage | https://caselaw.vn/van-ban-phap-luat/252054-tieu-chuan-quoc-gia-tcvn-8491-2-2011-iso-1452-2-2009-co-sua-doi-ve-he-thong-ong-bang-chat-deo-dung-cho-he-thong-cap-nuoc-thoat-nuoc-va-cong-ranh-duoc-dat-ngam-va-noi-tren-mat-dat-trong-dieu-kien-co-ap-suat-poly-vinyl-clorua-khong-hoa-deo-pvc-u-phan-2-ong-nam-2011 |
| E | Bình Minh metric PVC-U catalogue (12/2023): names ISO 1452:2009 (TCVN 8491:2011) as its standard; its tables are scrambled, so used for the standard name only | https://binhminhplastic.com.vn/Data/Sites/1/media/catalogue/pvc-he-met-1452-2009-12-2023.pdf |

D Table 1 (§6.2), nominal outside diameters dn (mm): 12, 16, 20, 25, 32, 40, 50, 63, 75, 90,
110, 125, 140, 160, 180, 200, 225, 250, 280, 315, 355, 400, 450, 500, 560, 630, 710, 800, 900,
1000.

D Table 2 (§6.4), wall thickness (mm), PN 6 / 8 / 10 / 12.5 / 16 / 20 (/ 25). Rows dn 110 to 200
are clean in the public copy. Rows dn 20 to 90 have one value fewer than the series headings;
the columns are placed by checking wall ≈ dn / SDR, so PN 6 = S16 / SDR 33 and PN 10 = S10 /
SDR 21 there (medium confidence; a verifier checks against the original):

| dn | PN 6 | PN 8 | PN 10 | PN 12.5 | PN 16 | PN 20 | PN 25 |
|---|---|---|---|---|---|---|---|
| 75 | 2.3 | 2.9 | 3.6 | 4.5 | 5.6 | 6.8 | |
| 90 | 2.8 | 3.5 | 4.3 | 5.4 | 6.7 | 8.2 | |
| 110 | 2.7 | 3.4 | 4.2 | 5.3 | 6.6 | 8.1 | 10.0 |
| 160 | 4.0 | 4.9 | 6.2 | 7.7 | 9.5 | 11.8 | 14.6 |

Pairs, nominal drainage diameter → PVC-U pipe (dn × wall at PN 6, from D). **Every
correspondence is open**: no public page read states which dn serves which nominal size. The
right-hand columns are D's values for the candidate dn only.

| Nominal (TCVN 4474) | Candidate PVC-U dn × wall, PN 6 | Label | Correspondence |
|---|---|---|---|
| 50 | 50 × 1.6 | PVC-U PN 6 / SDR 33 (S16) | open |
| 75 | 75 × 2.3 (PN 10: 75 × 3.6) | PVC-U PN 6 / SDR 33 (S16) | open: 75, 76 or 90 not stated |
| 100 | 110 × 2.7 | PVC-U PN 6 / SDR 41 (S20) | open |
| 125 | 125 × 3.1 or 140 × 3.5 | PVC-U PN 6 / SDR 41 (S20) | open |
| 150 | 160 × 4.0 | PVC-U PN 6 / SDR 41 (S20) | open |

Also open:
- TCVN 6151 (ISO 4422), the older PVC-U water pipe standard, is replaced by TCVN 8491. The
  inch-based outside-diameter series sold in Vietnam (21, 27, 34, 42, 49, 60, 90, 114, 168) was
  seen only on a retailer page that names no standard, so its standard is open.
- TCVN 12119 (ISO 3633), PVC-U soil and waste pipes inside buildings (2018; one site lists a
  2021 edition): its size tables are not public.
- Whether "Ø76" on retail pages is the inch-series outside diameter for the 75 nominal.
- Closing the pairs needs a readable TCVN 4474:1987 Bảng 1 or the TCVN 12119 tables.

# TCVN sources for bundled family sizes

Every size a bundled family takes from a Vietnamese standard is listed here with its source
(director 2026-12-05; rule on the M7-7.12.12 and M7-14.17 leaves). Only the numbers are
recorded, because sizes are facts. No standard text is copied. A size with no public source,
or whose sources disagree, is listed as **open** and the family keeps a nominal value.

Read on 2026-12-05. The pages are public text copies, not the official STAMEQ editions. A
verifier checks each number against the cited clause; with the official PDF where possible.

| Ref | Standard | Public copy read |
|---|---|---|
| A | TCVN 4474:1987 *Thoát nước bên trong — Tiêu chuẩn thiết kế* (internal drainage) | https://caselaw.vn/van-ban-phap-luat/259898-tieu-chuan-viet-nam-tcvn-4474-1987-ve-thoat-nuoc-ben-trong-tieu-chuan-thiet-ke-nam-1987-tinh-trang-hieu-luc-khong-xac-dinh |
| B | TCVN 4513:1988 *Cấp nước bên trong — Tiêu chuẩn thiết kế* (internal water supply) | https://caselaw.vn/van-ban-phap-luat/259769-tieu-chuan-viet-nam-tcvn-4513-1988-ve-cap-nuoc-ben-trong-&ndash |
| C | TCVN 7336:2021 *Phòng cháy chữa cháy — Hệ thống sprinkler tự động — Yêu cầu thiết kế và lắp đặt* | https://qlda.gxd.vn/van-ban/pccc/tcvn-7336-2021.html |

No newer standard replacing A or B was found; Ministry of Construction drafts of 2022–2024
still cite both.

## Used by the library (M7-14.17, M7-14.17.1)

| Family | Size | Value | Source | Clause | Note |
|---|---|---|---|---|---|
| WC | waste (drain) diameter | 100 mm | A | Bảng 1 (branch from a WC) | §6.9 is about the stack (ống đứng: at least 75 mm, 100 mm when it takes WC waste), which agrees but is not the branch size. |
| Sink (kitchen, 1 bowl) | waste diameter | 50 mm | A | Bảng 1 | The public copy's table is a text dump; the size is matched to the fixture by row position. Verify against the original. |
| Floor Drain | outlet diameter | 50, 100 mm (bathrooms at least 50) | A | §4.16, §4.18, §4.22 | A also lists 75 mm. Ferro's pipe size list has no 75 (a 75 pipe rounds to 80 and cannot connect), so there is no DN 75 type yet; it waits for a bim-model drainage pipe type leaf. |
| WC | seat height (nominal 400 + 20 mm seat) | 400–420 mm | A | §4.10 | Geometry only, not a parameter. |

## Open

| Item | Why open |
|---|---|
| Supply pipe diameter per fixture (sink, WC; 15 mm used) | B Bảng 2 (§3.5) lists 10–15, 15, 20–25 and 25–32 mm, but the public copy scrambles the columns, so the fixture each size belongs to cannot be read. |
| Fixture mounting heights as defaults | A §4.12–4.15 gives the wash basin as 780–800 mm and the kitchen sink as 750 mm. The bundled sink keeps 850 mm, the height of the bundled base cabinets, so it does not claim A for height. |
| Floor drain DN 75 | In A, see above; it waits for a bim-model drainage pipe type with a 75 size. |
| WC outlet distance (305 mm), inlet thread, basin waste outlet | TCVN 6073:2005 has been replaced by TCVN 12647 to 12650:2020, which follow EN 997 / EN 35. Their full texts are not public, so 305 mm stays nominal. |
| Sprinkler connection DN, K-factor | C does not set them; K comes from the manufacturer (C §B.2.2). DN 15 and DN 20 are nominal. C §5.2.12–5.2.13 gives 80–300 mm from the heat-sensitive element to the ceiling, which is a placement rule, not a family size. |
| Sprinkler spacing per hazard group | C Bảng 1 (§5.1.3) is scrambled in the public copy. |
| Fan coil unit, air handling unit, panel light and panel board sizes (M7-14.17.1) | Not searched separately: no TCVN is known to set equipment or luminaire dimensions or connection sizes, which come from manufacturers. A verifier who finds one opens a leaf. All types are common nominal sizes, and no family names a standard. |
| Diffuser and grille sizes | No TCVN found that sets them (TCVN 5687:2010 was not read for this). Sizes are common nominal sizes. |

## PVC-U drainage pipe sizes (for bim-model M7-14.33)

Pipe connectors match on the nominal diameter, so the drainage pipe type needs pairs: a
nominal drainage diameter (as TCVN 4474:1987 names fixture drains) and the PVC-U pipe that is
used for it. Read on 2026-12-05.

| Ref | Source | Page read |
|---|---|---|
| D | TCVN 8491-2:2011 (ISO 1452-2:2009, modified) *PVC-U pipes for water supply, drainage and sewerage under pressure, part 2: pipes*. Scope (§1) includes drainage | https://caselaw.vn/van-ban-phap-luat/252054-tieu-chuan-quoc-gia-tcvn-8491-2-2011-iso-1452-2-2009-co-sua-doi-ve-he-thong-ong-bang-chat-deo-dung-cho-he-thong-cap-nuoc-thoat-nuoc-va-cong-ranh-duoc-dat-ngam-va-noi-tren-mat-dat-trong-dieu-kien-co-ap-suat-poly-vinyl-clorua-khong-hoa-deo-pvc-u-phan-2-ong-nam-2011 |
| E | Bình Minh metric PVC-U catalogue (12/2023): names ISO 1452:2009 (TCVN 8491:2011) as its standard; its tables are scrambled, so used for the standard name only | https://binhminhplastic.com.vn/Data/Sites/1/media/catalogue/pvc-he-met-1452-2009-12-2023.pdf |

D Table 1 (§6.2), nominal outside diameters dn (mm): 12, 16, 20, 25, 32, 40, 50, 63, 75, 90,
110, 125, 140, 160, 180, 200, 225, 250, 280, 315, 355, 400, 450, 500, 560, 630, 710, 800, 900,
1000.

D Table 2 (§6.4), wall thickness (mm), PN 6 / 8 / 10 / 12.5 / 16 / 20 (/ 25). Rows dn 110 to 200
are clean in the public copy. Rows dn 20 to 90 have one value fewer than the series headings;
the columns are placed by checking wall ≈ dn / SDR, so PN 6 = S16 / SDR 33 and PN 10 = S10 /
SDR 21 there (medium confidence; a verifier checks against the original):

| dn | PN 6 | PN 8 | PN 10 | PN 12.5 | PN 16 | PN 20 | PN 25 |
|---|---|---|---|---|---|---|---|
| 75 | 2.3 | 2.9 | 3.6 | 4.5 | 5.6 | 6.8 | |
| 90 | 2.8 | 3.5 | 4.3 | 5.4 | 6.7 | 8.2 | |
| 110 | 2.7 | 3.4 | 4.2 | 5.3 | 6.6 | 8.1 | 10.0 |
| 160 | 4.0 | 4.9 | 6.2 | 7.7 | 9.5 | 11.8 | 14.6 |

Pairs, nominal drainage diameter → PVC-U pipe (dn × wall at PN 6, from D). **Every
correspondence is open**: no public page read states which dn serves which nominal size. The
right-hand columns are D's values for the candidate dn only.

| Nominal (TCVN 4474) | Candidate PVC-U dn × wall, PN 6 | Label | Correspondence |
|---|---|---|---|
| 50 | 50 × 1.6 | PVC-U PN 6 / SDR 33 (S16) | open |
| 75 | 75 × 2.3 (PN 10: 75 × 3.6) | PVC-U PN 6 / SDR 33 (S16) | open: 75, 76 or 90 not stated |
| 100 | 110 × 2.7 | PVC-U PN 6 / SDR 41 (S20) | open |
| 125 | 125 × 3.1 or 140 × 3.5 | PVC-U PN 6 / SDR 41 (S20) | open |
| 150 | 160 × 4.0 | PVC-U PN 6 / SDR 41 (S20) | open |

Also open:
- TCVN 6151 (ISO 4422), the older PVC-U water pipe standard, is replaced by TCVN 8491. The
  inch-based outside-diameter series sold in Vietnam (21, 27, 34, 42, 49, 60, 90, 114, 168) was
  seen only on a retailer page that names no standard, so its standard is open.
- TCVN 12119 (ISO 3633), PVC-U soil and waste pipes inside buildings (2018; one site lists a
  2021 edition): its size tables are not public.
- Whether "Ø76" on retail pages is the inch-series outside diameter for the 75 nominal.
- Closing the pairs needs a readable TCVN 4474:1987 Bảng 1 or the TCVN 12119 tables.

## Doors and windows: Vietnam pack (M7-7.12.12)

No public page read gives a TCVN table of nominal door or window sizes, so the pack's types
are common sizes. Every type, each family's Width × Height default and the four corners of its
Width and Height bounds are checked against the limits below (test
`vn_pack_types_defaults_and_bounds_meet_the_standards_their_family_names`). Read on 2026-12-05.
F's §3.2.9 and §3.2.13 d) were read in full in the page's text (the page as a whole is long;
those clauses are complete).

| Ref | Source | Page read |
|---|---|---|
| F | QCVN 06:2022/BXD *Quy chuẩn kỹ thuật quốc gia về an toàn cháy cho nhà và công trình* | https://luatvietnam.vn/xay-dung/quy-chuan-viet-nam-qcvn-06-2022-bxd-237271-d3.html |
| G | QCVN 10:2024/BXD *Xây dựng công trình đảm bảo tiếp cận sử dụng* | https://caselaw.vn/van-ban-phap-luat/462990-quy-chuan-ky-thuat-quoc-gia-qcvn-10-2024-bxd-ve-xay-dung-cong-trinh-dam-bao-tiep-can-su-dung-nam-2024 |
| H | TCVN 9366-2:2012 *Cửa đi, cửa sổ — Phần 2: Cửa kim loại* | https://caselaw.vn/van-ban-phap-luat/251233-tieu-chuan-quoc-gia-tcvn-9366-2-2012-ve-cua-di-cua-so-phan-2-cua-kim-loai-nam-2012 |
| I | TCVN 4451:2012 *Nhà ở — Nguyên tắc cơ bản để thiết kế* | https://cdn.thuvienphapluat.vn/uploads/tintuc/2024/09/18/TCVN4451_2012_908347.doc |

| Limit | Value | Source | Clause | Used by |
|---|---|---|---|---|
| Escape door clear width | ≥ 0.8 m (≥ 1.2 m for an exit from F1.1 rooms of more than 15 people or other groups of more than 50, not F1.3); a double-leaf door counts only the passage on the opening leaf's side, never a closed or fixed leaf | F | §3.2.9 | VN Single, Double Swing, Aluminium Sliding Door (the 0.8 m case, one leaf of the double door) |
| Escape door clear height | ≥ 1.9 m | F | §3.2.9 | the same doors |
| Accessible room door clear width | ≥ 800 mm (entrance door ≥ 900 mm; toilet door ≥ 800 mm, §2.5.5.5) | G | §2.3.1 | VN Single Door (every type ≥ 800, one type ≥ 900), VN Double Swing Door |
| Metal door, largest opening | width ≤ 2000 mm, height ≤ 2400 mm | H | §5.1.1 | VN Aluminium Sliding Door |
| Metal window, largest opening | width ≤ 1600 mm, height ≤ 1800 mm, perimeter ≤ 8800 mm | H | §5.1.1 | VN Aluminium Fixed, Casement and Sliding Window |
| Housing escape door clear width | ≥ 0.80 m | I | §8.7, Bảng 4 | agrees with F; not named by a family |

Clear width, as the test computes it from the family's own formulas (frame `min(50mm, Width / 4,
Height / 4)`, leaf thickness 40 mm): single swing door Width − 2 × frame − leaf (the leaf
open at 90° takes its thickness); double swing door, one leaf: Width / 2 − frame − leaf; sliding door
(Width − 2 × frame) / 2 − lap (`min(25mm, Width / 20)`). Clear height: Height − frame.

Open:

| Item | Why open |
|---|---|
| Nominal (modular) door and window sizes | TCVN 9366-1:2012 Bảng 1 (timber; from TCXD 192:1996) is behind a paywall on every public page tried; TCVN 7451:2004 (U-PVC) likewise. TCVN 3905:1984 / 4319:1986 module tables were seen only in search snippets. |
| Window sill height | No public standard read sets one; the bundled 900 mm is nominal. |
| QCVN 06 Amendment 1:2023 (Thông tư 09/2023/TT-BXD) | No readable public copy found, so whether it changes §3.2.9 or §3.2.13 is open; the values above are the 2022 text. |
| TCVN 4451 Bảng 4 note 3 "not less than 2.0 m" | The dimension it means is not stated (probably height); it conflicts with F's 1.9 m, and the regulation F prevails. |
| Emergency window ≥ 0.75 × 1.5 m (F §3.2.13 d) | Not used yet: the windows' clear opening is not computed. |
