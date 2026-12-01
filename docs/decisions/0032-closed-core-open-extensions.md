# 0032. Closed core, open extensions

- **Status:** Accepted (2026-12-01, owner decision: Option B; D2–D4 open, D5 (a), D6
  freemium). **Execution is gated:** nothing changes on GitHub (no visibility change, no new
  repository, no push of the cut) until the owner approves the execution step separately
- **Date:** 2026-11-30, amended and accepted 2026-12-01
- **Supersedes:** §1 and the first alternative of "0010. Open core, paid
  services and the plugin marketplace" on `main` (accepted 2026-11-24: "keep the core
  open"). That file shares number 0010 with this branch's `0010-workspace-ui.md`; the
  merge renumbers it (TREE M8-1.7).
- **Affects:** D-101 (this ADR); `docs/legal/FREE-TIER.md` (new); `LICENSE`, `Cargo.toml` `license`, README §License,
  CONTRIBUTING, `docs/legal/CLA.md`, AGENTS.md ("open-source"), every team doc's owned
  paths; ADR 0005 (Python SDK), ADR 0009 (plugins), ADR 0007 (kernel), ADR 0026 (solver);
  CI (`.github/**`), packaging; `docs/legal/TRADEMARKS.md` (new), `brand/**`; IFC, BCF, IDS
  work (TREE M8-6)

## Context

Owner decision 2026-11-30: from now on the core architecture and the core algorithms
are **closed** (proprietary) and the extensions are **open**. Nothing changes on GitHub
until the owner approves this ADR.

Facts (checked 2026-11-30):

- `github.com/ktsdatpham/ferro` is public. `Cargo.toml` `[workspace.package] license =
  "MPL-2.0"`, every crate inherits it, `LICENSE` is the MPL-2.0 text.
- Every commit is by the owner (authors "TaD" and "datpham.rvt", 389 commits). Since
  2026-11-24 outside contributions need the CLA (`docs/legal/CLA.md`), which grants
  relicensing; it is a **draft v0.1 not yet reviewed by a lawyer** (it says so), so the owner
  confirms it per pull request until a lawyer approves it (D-28 note, TREE M8-7.0). The owner holds all copyright, so the owner can license **future**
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

Option D (source-available core) is under *Alternatives considered*.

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

### Option B: Closed product, open SDK (chosen)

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

## Decision: Option B, closed product, open SDK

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
8. **Timing (D5 a).** The cut happens after M7 closes on `main` and before any M8 site or
   analysis code is written, so the new algorithms are never published under MPL-2.0.
9. **Execution gate.** Accepting this ADR approves the design, not the execution. The
   private repository, the export, the public README change and every push that carries the
   cut wait for a separate owner approval of the execution step (TREE M8-1.9). Until then work
   may prepare scripts, drafts and docs on branches only.

## Free forever (the freemium promise)

Ferro is freemium (D6). The free tier is a promise, not a trial: SketchUp Make was free for
years, was then replaced by a web-only free version and later a subscription, and its users
lost the desktop app they relied on. Ferro writes its promise into the EULA and a public page
(`docs/legal/FREE-TIER.md`) so it cannot be withdrawn later.

1. **Free forever, in the desktop app, offline, with no account and no time limit:**
   - every modelling and drawing tool, every element category, Forms and freeform editing,
     families and the packaged library, the family editor;
   - every view type, sheets, annotations, schedules, printing and PDF / image export when
     they exist, with no watermark and no model-size limit;
   - opening and saving `.fro` (every released version), IFC import / export, BCF, IDS,
     glTF / OBJ export, the Revit add-in and Ferro Link;
   - the AI Console with local AI (ADR 0031) and bring-your-own agents through MCP; the
     Python SDK and installing plugins from anywhere (ADR 0009);
   - analysis that runs on the user's machine (sun, wind, point cloud) when it ships;
   - commercial use (unlike SketchUp's free versions, which were non-commercial).
2. **Paid** (main's ADR 0010 §2): what costs Ferro money to run or support: account-based
   cloud sync and collaboration, hosted AI agents and credits, heavy cloud compute (render,
   energy, large point clouds), enterprise features (SSO, admin, audit), priority support,
   and the marketplace commission on paid plugins.
3. **Rules that keep the promise:**
   - a feature on the free list never moves to paid; the list only grows;
   - a new feature is classified free or paid in its ADR, by the rule above (local and
     single-user is free; what needs Ferro's servers or staff may be paid);
   - the free tier never needs an internet connection or an account to open, edit or save
     local files;
   - if the free tier ever ends, the last free version keeps working under a perpetual
     licence, and the open `ferro-format` reader keeps every file readable.

## OpenBIM commitment

Closing or restricting the core never closes the user's data or the standards. Ferro
commits to:

1. **IFC 4.3** (ISO 16739-1:2024) import and export, with **buildingSMART software
   certification** as a goal for the exchange views buildingSMART certifies at the time
   (today Ferro exports IFC4 only and imports no IFC; TREE M8-6).
2. **BCF** (BIM Collaboration Format 3.0, file exchange first, the BCF API later): issues
   with viewpoints and element GUIDs, read and written.
3. **IDS** (Information Delivery Specification 1.0): check a model against an `.ids` file in
   the app and in `ferro-cli check`, with a report per requirement.
4. **Open `.fro`**: the file format and change format specification published, and the open
   reader / writer crate `ferro-format` (owner D2 = open); every released format version
   stays readable.
5. The IFC mapping tables, the Revit add-in and its wire format (owner D3 = open) and the MCP
   tool schemas (owner D4 = open) are public under MPL-2.0.

Each item gets its own leaf, and IFC import and IDS checking each need their own ADR
before code (concept mapping, failure codes).

## Trademark

The licence protects code; the name protects the product. Neither MPL-2.0 nor the EULA grants
trademark rights (MPL-2.0 §2.3 says so explicitly), so a fork may use the code its licence
allows but not the name.

1. **Register** the word mark **"Ferro"** and the logo (`brand/**`): first at the IP
   Office of Vietnam (Cục Sở hữu trí tuệ), then the Madrid Protocol (WIPO) for the main
   markets, in Nice classes 9 (downloadable software) and 42 (software as a service). A
   clearance search comes first: "Ferro" is a common word and existing marks hold it in
   other classes (for example Ferro Corporation, materials). The owner files through an IP
   attorney; the coordinator prepares the brief.
2. **Trademark policy** (`docs/legal/TRADEMARKS.md`, public): forks and redistributions must
   use another name and remove the logo; nominative use is allowed ("plugin for Ferro",
   "compatible with Ferro", "exports `.fro`"); marketplace plugins follow the same rule;
   *Ferro* in a product or company name needs written permission.
3. The README, the app's About box and the installers carry "Ferro and the Ferro logo are
   trademarks of <owner>".
## Owner decisions (all decided 2026-12-01)

- **D1: Option B.** Closed product, open SDK.
- **D2: open.** `ferro-format` (`.fro` reader / writer).
- **D3: open.** The Revit add-in.
- **D4: open.** `ferro-mcp` as a Ferro Link client.
- **D5: (a).** The cut after M7 closes, before M8 code.
- **D6: freemium**, with the free-forever promise above.

## Alternatives considered

- **Rewrite history to remove the core from the public repo.** Rejected: forks and clones
  already have it, and MPL-2.0 grants cannot be withdrawn; it only breaks links.
- **AGPL for the core plus a commercial licence.** Not what the owner asked (closed, not
  copyleft); stays possible via the CLA.

### Option D: source-available core (FSL-1.1 or BUSL-1.1), rejected

**Rejected by the owner (2026-12-01):** competitors could read the core algorithms and the
architecture at once and reimplement them legally; the licence only delays commercial use.
Kept for the record:

The whole repository stays public and readable; the licence of **new** versions of the
core changes from MPL-2.0 to a source-available licence that forbids competing commercial
use and turns each release into an open-source licence after a delay. The extension
surface of Option B stays MPL-2.0.

- **FSL-1.1** (Functional Source License, Fair Source): any use is allowed except a
  *Competing Use* (offering the software, or a substantially similar product or service,
  commercially in competition with it); internal use, research, education and
  professional services are allowed. Each release converts to **Apache-2.0** (variant
  `FSL-1.1-ALv2`) or MIT (`FSL-1.1-MIT`) **two years** after it is published; the delay
  and the competing-use text are fixed by the licence (no custom terms, which is why it
  reads clearly). Conversion to MPL-2.0 is not a published variant: it would need a
  modified licence text, so D would have used `FSL-1.1-ALv2`.
- **BUSL-1.1** (Business Source License): use is limited to what an *Additional Use
  Grant* written by the licensor allows (for Ferro: "any use except offering a BIM
  authoring product or hosted service that competes with Ferro"); each version converts
  on its *Change Date* (at most four years, chosen per release, e.g. two) to a *Change
  License* compatible with GPL-2.0-or-later, so **MPL-2.0 is allowed**. Custom grant text
  is flexible but less predictable for users and lawyers.
- Neither is an OSI open-source licence: Ferro could no longer call the core "open
  source" (it would say "source available"); some Linux distributions and public bodies
  exclude such code.

**Option B compared with Option D**

| | B: closed product, open SDK | D: source-available core (FSL / BUSL) |
|---|---|---|
| Clones selling a competing app | Stopped: no code after the cut | Stopped by licence for 2 years (FSL) / the Change Date (BUSL); needs enforcement |
| Big tech reading the architecture and algorithms | Not possible after the cut (trade secret) | Possible at once; reimplementation (clean room) is legal; each release becomes Apache-2.0 / MPL-2.0 after the delay |
| Lead time protected | Indefinite | Two years per release (a rolling lead) |
| OpenBIM ethos, trust, audits | Through the open SDK, open `.fro` reader and open standards (below) | Strongest: every line is readable; regulators and universities can audit |
| Outside agents and contributors | Work through MCP, Python, docs; no core pull requests | Read and patch the core (CLA kept); useful bug reports with code |
| "Open source" label | Open SDK only | Not OSI open source anywhere in the core |
| Mechanics | Private repo, export script and guard, `ferro-format` split, public CI on binaries | One repo; licence files, headers and `Cargo.toml` fields change; no export, no split needed (`ferro-format` still useful) |
| Fork of the last MPL commit | Possible either way (tag `last-mpl-core`) | Possible either way; the HashiCorp → OpenTofu fork (2023) shows it happens when a popular MPL project relicenses |
| Change later | B → D is easy (publish more) | D → B is hard for what was already published |

A hybrid (core under D, new algorithms closed) was rejected with D.

## Consequences

- One-time migration work (TREE M8-1): private repo, export script and its guard, licence
  headers and `Cargo.toml` fields, `ferro-format` split out of `ferro-core::model`, `ferro-mcp`
  reduced to a Ferro Link client, public CI against binary releases, docs rewritten.
- Agents lose nothing in the private repo; outside agents work through MCP, Python and
  the docs of the open surface.
- Every new crate states closed or open in its ADR from now on.
- OpenBIM work (TREE M8-6) and the trademark filing (M8-1.8) do not depend on the cut.
- Every new feature ADR states free or paid (§Free forever 3).
