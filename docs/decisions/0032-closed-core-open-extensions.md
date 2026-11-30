# 0032. Closed core, open extensions

- **Status:** Proposed (owner request 2026-11-30 C; options below, owner picks)
- **Date:** 2026-11-30
- **Supersedes (on acceptance):** §1 and the first alternative of "0010. Open core, paid
  services and the plugin marketplace" on `main` (accepted 2026-11-24: "keep the core
  open"). That file shares number 0010 with this branch's `0010-workspace-ui.md`; the
  merge renumbers it (TREE M8-1.7).
- **Affects:** D-101 (this ADR); `LICENSE`, `Cargo.toml` `license`, README §License,
  CONTRIBUTING, `docs/legal/CLA.md`, AGENTS.md ("open-source"), every team doc's owned
  paths; ADR 0005 (Python SDK), ADR 0009 (plugins), ADR 0007 (kernel), ADR 0026 (solver);
  CI (`.github/**`), packaging

## Context

Owner decision 2026-11-30: from now on the core architecture and the core algorithms
are **closed** (proprietary) and the extensions are **open**. Nothing changes on GitHub
until the owner approves this ADR.

Facts (checked 2026-11-30):

- `github.com/ktsdatpham/ferro` is public. `Cargo.toml` `[workspace.package] license =
  "MPL-2.0"`, every crate inherits it, `LICENSE` is the MPL-2.0 text.
- Every commit is by the owner (authors "TaD" and "datpham.rvt", 389 commits). Since
  2026-11-24 outside contributions need the CLA (`docs/legal/CLA.md`), which grants
  relicensing. The owner holds all copyright, so the owner can license **future**
  versions under any terms.
- What was already published stays MPL-2.0 for whoever received it, forever: anyone can
  fork the last public commit and keep developing it under MPL-2.0. Closing protects only
  work done after the cut.
- MPL-2.0 binds licensees, not the copyright holder. The owner may take his own files
  private. Third-party code inside the tree keeps its own licence: curvo (MIT), i_overlay
  (Apache-2.0), ezpz (MIT) and egui / wgpu (MIT / Apache) allow closed use with notices;
  `solidcore` (git dependency of `ferro-kernel`, ADR 0007) must be checked before it ships
  in a closed binary (TREE M8-1.2).
- Today's extension surface (ADR 0005, 0009): MCP tools (`ferro-mcp`, `ferro-tools`),
  the Python SDK (`python/`), plugin folders with a manifest, Ferro Link, the `.fro` file
  format and change format, the Revit add-in (`revit-addin/`, `ferro-revit`). There is no
  native Rust plugin ABI.
- Layers depend downward: `math → geom → topo → algo → model → ops`, all inside
  `ferro-core`; the app, IO, MCP and Revit crates depend on `ferro-core` directly. A boundary
  inside `ferro-core` cuts through its most-used types.

## Options

### Option A: Closed engine, open everything around it

- **Closed:** `ferro-core::{geom, topo, algo}` (math stays open as plain types), `ferro-kernel`,
  the constraint solver integration, `ferro-snap`'s inference engine, and the new site /
  sun / wind / point-cloud algorithms. Packaged as one crate `ferro-engine` behind a
  **stable C ABI** (`extern "C"`, versioned, opaque handles, flat structs).
- **Open:** `model`, `ops` (commands), the app, IO, MCP, Python, Revit add-in, families,
  file format, and an **open reference engine** (simple, slow, enough to pass the open tests).
- Trade-offs: the community keeps building the whole app; but the C ABI over geometry is a
  large, slow-to-design surface (bodies, lineage, curves cross it every command), the open
  reference engine must be maintained, and the model / command design (much of Ferro's
  value) stays public.

### Option B: Closed product, open SDK (recommended)

- **Closed** (private repository): `ferro-core` (all layers), `ferro-kernel`, `ferro-snap`,
  `ferro-scene`, `ferro-app`, `ferro-cli`, `ferro-io` internals, `ferro-services` client,
  the new site / analysis crates, the solver, packaging and the release pipeline.
- **Open** (this public repository, MPL-2.0):
  - `ferro-tools` schemas and `ferro-mcp` as a thin open client of Ferro Link (the protocol
    is documented, the server side lives in the app);
  - the Python SDK and `gen_python` output; plugin manifest format and examples
    (`docs/plugins/`);
  - the file format and change format **specification** plus an open reader / writer crate
    `ferro-format` (serde types of `.fro` only, no algorithms), so files are never locked in;
  - the Revit add-in (`revit-addin/`) and its wire format; IFC mapping tables;
  - the families library (`library/`) and its format;
  - docs for extension authors; the foundation glossary (terms and units, not
    architecture).
- Trade-offs: simplest mechanics (one private monorepo, one exported subset), strongest
  protection of architecture and algorithms, extensions use the same surface agents already
  use (MCP, Python, Ferro Link). Costs: outside agents no longer read the core to send pull
  requests; the public repo shrinks to an SDK; the README story changes.

### Option C: Keep today's core open, close only new value

- **Closed:** new algorithms only, as closed crates loaded by the app: site / geodata, sun,
  wind (LBM), point cloud, auto-fold and advanced kernel ops (ADR 0030 §8), later
  extensions.
- **Open:** everything that exists today, unchanged (main's ADR 0010).
- Trade-offs: least disruption, no history question; but the core architecture and existing
  algorithms stay open, which is the opposite of the owner's request, and closed crates
  still need a boundary inside the app.

## Decision (proposed: Option B)

1. **Repositories.** A private repository `ktsdatpham/ferro-core-private` (name for the owner)
   holds the whole workspace as today and becomes the place where work happens. The public
   `ferro` repository is generated from it: a script exports the open paths of Option B
   (`scripts/export_open.py`, an allow-list), with a CI job that fails if a closed path or a
   secret would be exported. Public history is kept as it is (no rewrite); after the cut the
   public repo receives export commits only.
2. **Licences.** The open part stays **MPL-2.0** (per-file copyleft: changes to open files
   stay open, larger works may be closed, which is how an SDK should behave). The closed
   part ships under a **Ferro EULA** (`docs/legal/EULA.md`, in the private repo; free tier
   and paid tiers decided with main's ADR 0010 services). `Cargo.toml` of closed crates gets
   `license = "LicenseRef-Ferro-EULA"`, `publish = false`.
3. **Stable extension surface.** The open surface is versioned with semver and a compatibility
   promise: Ferro Link protocol version, MCP tool names and schemas (already stable strings),
   Python SDK API, plugin manifest version, `.fro` format version (readers for every released
   version). No native Rust plugin ABI in this ADR; native extensions, if ever needed, get a C
   ABI in a later ADR.
4. **Building the open repo without the closed parts.** `ferro-format`, `ferro-tools`,
   `ferro-mcp` (as a Ferro Link client) and the Python SDK build and test alone on public CI.
   Integration tests run against a **binary Ferro** downloaded from releases (macOS, Windows,
   Linux) in a headless mode (`ferro-cli` binary, closed, redistributable under the EULA).
5. **CI and release.** Private CI runs the full `scripts/ferro-check`, corpus and UI scripts.
   Releases are built and signed only from the private repo; the public repo publishes the
   SDK crates and Python package. The CLA stays for public contributions.
6. **Agents and teams.** Team agents work in the private repo; AGENTS.md, README, the team
   docs and the tool briefs drop "open-source" for "closed core, open extensions" and mark
   which paths are exported. ADRs and the decision book stay private; the public repo gets
   an `ARCHITECTURE-PUBLIC.md` describing only the extension surface.
7. **Already-published code.** The last public commit before the cut is tagged
   `last-mpl-core` and stays available; the README says so plainly.

## Owner decisions

- **D1.** Option A, B (recommended) or C.
- **D2.** Is the `.fro` reader / writer open (`ferro-format`, recommended: users and
  regulators trust a format they can read) or closed (spec only)?
- **D3.** Is the Revit add-in open (recommended: it is an extension and helps adoption) or
  closed?
- **D4.** Is `ferro-mcp` open as a Ferro Link client (recommended) or closed?
- **D5.** Timing of the cut: (a, recommended) after M7 closes on `main` and before the site /
  analysis work (M8) starts, so the new algorithms are never public; or (b) at once.
- **D6.** Free tier: is the closed app free to use (freemium with paid services) or paid?
  This sets the EULA (with main's ADR 0010).

## Alternatives considered

- **Rewrite history to remove the core from the public repo.** Rejected: forks and clones
  already have it, and MPL-2.0 grants cannot be withdrawn; it only breaks links.
- **AGPL for the core plus a commercial licence.** Not what the owner asked (closed, not
  copyleft); stays possible via the CLA.
- **Source-available core (BUSL-style).** Keeps code readable for agents but not usable
  commercially; rejected for now as it still exposes the architecture; can be revisited.

## Consequences

- One-time migration work (TREE M8-1): private repo, export script and its guard, licence
  headers and `Cargo.toml` fields, `ferro-format` split out of `ferro-core::model`, `ferro-mcp`
  reduced to a Ferro Link client, public CI against binary releases, docs rewritten.
- Agents lose nothing in the private repo; outside agents work through MCP, Python and
  the docs of the open surface.
- Every new crate states closed or open in its ADR from now on.
