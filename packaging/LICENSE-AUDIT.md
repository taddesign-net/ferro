# Third-party licence audit (M8-1.2)

Audit of every dependency for closed distribution of the Ferro app, `ferro-mcp`
and `ferro-cli` (ADR 0032). Base: `m7/integrate-1203` db715ad, `Cargo.lock` as
committed. Source: `cargo metadata --locked` (446 third-party packages, 16
Ferro workspace crates under `MPL-2.0`).

The gate is [`deny.toml`](../deny.toml): `cargo deny check licenses sources`.
Every third-party licence expression in `Cargo.lock` passes it (checked by an
SPDX evaluation of each package against `allow` and `exceptions`; `cargo-deny`
itself runs in CI from M8-1.6).

## Summary

| Licence class | Packages | Decision |
|---|---|---|
| MIT, Apache-2.0, BSD-2/3-Clause, 0BSD, MIT-0 (alone or as one OR option) | 408 | Allowed. Attribution: licence texts in the third-party notices (M8-1.6) |
| Other permissive (table below) | 33 | Allowed. Attribution as above |
| Copyleft with a permissive OR option | 3 | Allowed under the permissive option (table below) |
| Weak copyleft (MPL-2.0) | 2 | Allowed, with the obligations below |
| Strong copyleft (GPL, LGPL, AGPL) as the only option | 0 | None |
| Unknown or missing licence | 0 | None |

Sources: crates.io and one git dependency, `tangency-labs/solidcore` at rev
`3d86b62` (pinned; `deny.toml` allows only that repository).

## Every licence that is not MIT / Apache / BSD

"Ships in" names the Ferro crates whose normal (non-build, non-dev)
dependency graph contains the package on some target.

| Licence | Crates | Ships in | Decision |
|---|---|---|---|
| MPL-2.0 (`MPL-2.0+`) | `imbl` 7.0.2, `imbl-sized-chunks` 0.2.0 | every crate, through `ferro-core` | Allowed. MPL is file-level copyleft: a closed binary may link it. Obligations: (1) tell recipients where the source of these two crates is (crates.io links in the notices file), (2) any change to their files is published under MPL-2.0. We use them unmodified from crates.io; keep it so (no vendoring with edits) |
| OFL-1.1 AND Ubuntu-font-1.0 (with MIT OR Apache-2.0) | `epaint_default_fonts` 0.37.0 | `ferro-app` | Allowed (exception in `deny.toml`). egui's default fonts are embedded unmodified; ship the OFL and Ubuntu Font Licence texts. OFL forbids selling the fonts alone, not bundling them |
| CDLA-Permissive-2.0 | `webpki-roots` 1.0.12 | `ferro-app`, `ferro-services` (TLS) | Allowed (exception in `deny.toml`). Data only (Mozilla's CA list); ship the licence text |
| Unicode-3.0 | `icu_*` (7), `litemap`, `potential_utf`, `tinystr`, `writeable`, `yoke`, `yoke-derive`, `zerofrom`, `zerofrom-derive`, `zerotrie`, `zerovec`, `zerovec-derive`; `unicode-ident`, `unicode-properties` (AND MIT OR Apache-2.0) | `unicode-ident` everywhere; the `icu` family only through optional features | Allowed. Permissive; ship the licence text |
| ISC | `earcutr` 0.5.0, `libloading` 0.8.9, `rustls-webpki` 0.103.17, `untrusted` 0.9.0, `ring` 0.17.14 (Apache-2.0 AND ISC) | `earcutr` everywhere; the rest `ferro-app` / `ferro-services` | Allowed. Permissive; ship the licence text |
| Zlib | `slotmap` 1.1.1, `foldhash` 0.1.5 / 0.2.0, `zlib-rs` 0.6.8 | `slotmap` in `ferro-app`; the others build-only or optional | Allowed. Permissive; no attribution required in binaries, given anyway |
| BSL-1.0 (Boost) | `clipboard-win` 5.4.3, `error-code` 3.4.0 | `ferro-app` (Windows) | Allowed. Boost needs no attribution in binary form; given anyway |
| Apache-2.0 OR GPL-2.0-only | `self_cell` 1.3.0 | `ferro-app` | Allowed under Apache-2.0 |
| MIT OR Apache-2.0 OR LGPL-2.1-or-later | `r-efi` 5.3.0 / 6.0.0 | build-only (UEFI targets) | Allowed under MIT |
| MIT OR Apache-2.0 OR BSD-1-Clause | `fiat-crypto` 0.2.9 | `ferro-app`, `ferro-services` | Allowed under MIT |

## Apache-2.0 NOTICE files

Apache-2.0 §4(d) requires redistributing a dependency's NOTICE file. Two
packages have one:

- `solidcore` (git, Apache-2.0): its `NOTICE` (a Rust port of NVIDIA USD BRep
  SMLib / SM_API; NVIDIA copyright line) **must ship** with every binary.
  [`packaging/NOTICE`](NOTICE) reproduces it.
- `cfg_aliases` (`NOTICES.md`, MIT text of `tectonic_cfg_support`): build
  dependency only, not in any binary. No obligation.

## Gaps for M8-1.6

- 61 packages publish no licence file in their crate (egui, objc2, ndk and
  others; all MIT / Apache / Zlib). The notices file takes their standard
  licence text by SPDX id with the copyright line from the upstream repository.
- `cargo deny check licenses sources` runs in CI with this `deny.toml`
  (`EmbarkStudios/cargo-deny-action`); it was not installed locally.
- When the closed crates get `license = "LicenseRef-Ferro-EULA"` and
  `publish = false`, drop `MPL-2.0` from `allow` if no third-party crate still
  needs it (`imbl` does today) and keep `[licenses.private] ignore = true`.
