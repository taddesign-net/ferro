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
