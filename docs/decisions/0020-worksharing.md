# 0020. Worksharing

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave build)
- **Date:** 2026-11-24
- **Amended:** 2026-12-03 (§12: undo / redo, `project_settings`)
- **Affects:** D-89 (this ADR), D-21, D-29, D-34 (amended), D-55, D-74, D-77, ADR 0006 (option
  layers), ADR 0008 (pins), ADR 0021 (View Control Bar),
  Foundation 03 §3.9 (worksets were reserved), 05 §5.1 / §5.5 / §5.6, 06 §6.1,
  §6.3, §6.4; TREE M7-15

## Context

The owner wants Revit's worksharing in Ferro: worksets, a central model,
element borrowing, *Synchronize with Central*, *Relinquish*, editing
requests, and the worksharing controls at the bottom of the view.

What Revit does:

- **Worksets.** Every element belongs to exactly one workset (`Element.WorksetId`,
  parameter *Workset*). Kinds: *user-created* (default "Workset1" and
  "Shared Levels and Grids"), *view* (one per view, holds its view-specific
  elements), *family* (one per loaded family, holds its types), *standards*
  (one per kind of project setting: types, materials, phases, line styles…).
  A workset is visible by default in all views or not; *Visibility / Graphics
  › Worksets* overrides it per view; a closed workset is not loaded at all.
- **Central and local.** The *central model* is one `.rvt` on a file share (or
  Revit Server / ACC). Each user works in a *local model*, a copy that
  remembers its central.
- **Ownership.** A user *borrows* an element by editing it; it is free to
  borrow only when nobody owns it and the local copy has its latest version.
  A whole workset can be made *editable* (owned). New elements are owned by
  their creator until synchronised.
- **Synchronize with Central (SWC).** Reload changes from the central, merge,
  write the local changes, optionally relinquish what was borrowed; a
  comment is stored. *Reload Latest* only pulls. *Relinquish All Mine* gives
  back ownership without writing. *Editing requests* ask an owner to give up
  an element; the owner grants or denies.
- **Worksharing display** colours a view by checkout status, owners, model
  updates or worksets (a View Control Bar button).
- Weak points: history is file-level only (no per-element blame); the
  central is a file-share database that corrupts when the share misbehaves;
  offline work on unowned elements is impossible; the same user name on two
  machines counts as one owner.

What Ferro already has:

- `.fro` is a **SQLite** database (D-21, `ferro-io` uses `rusqlite`), with a
  command journal (D-29: actor, time, prompt, skills) and snapshots.
- Every element and relationship row has a `Uid`; the **change format**
  (M5-26, `model::change`: `diff`, `apply`, `conflicts`,
  `partition_applicable`) gives uid-keyed, property-level `Change`s, already
  used by design-option layers (ADR 0006). Derived data is not part of it.
- D-34 sets the long-term target: real-time, Figma-style, server-ordered
  changes, conflicts per property, soft locks while editing geometry. D-55
  makes branches and element-level merges core. Q-I2 (A): an open,
  self-hostable server plus Ferro Cloud. D-74: no CAD layers; worksets are
  the collaboration part of visibility.
- Ferro Link (D-65) is the local protocol agents and external apps use.
- ADR 0008 (pins) left per-user ownership for this ADR.

Constraints: open source and local first (a team must be able to work
without a Ferro server and without the network for a while); `ferro-core`
stays pure (no IO, no clock, no user identity); SQLite must not be opened
by several machines over a network share (SQLite's own guidance: file
locking on SMB / NFS is unreliable).

## Decision

### 1. Phases of delivery

| Phase | Scope | Multi-user |
|---|---|---|
| **1. Worksets** | `Workset` elements, one workset per element, active workset, visibility per view, open / closed per user, worksharing display *Worksets*, IFC / Revit mapping | no |
| **2. File-share central** | central folder, local copies, change sets, element and workset ownership (strict, Revit), Synchronize with Central, Reload Latest, Relinquish, editing requests, history / blame, offline work | yes, serverless |
| **3. Ferro sync server** | the same change sets and ownership through an open, self-hostable server (and Ferro Cloud), server ordering, live push, soft ownership mode (D-34) | yes, real-time |

Each phase ships alone; phase 2 needs nothing from phase 3. The file format
and the change set (§5) are the same in phases 2 and 3, so a team can move
a central from a folder to a server without losing history.

### 2. Worksets (phase 1)

1. **Workset element.** A user workset is an element of a new category
   `Worksets` (stable string `worksets`) with body `Workset {order,
   visible_by_default}`; its name is the element's `name` (unique, trimmed,
   case-insensitive; `ferro.model.workset_name_taken`). Worksets get ids,
   uids, undo and saving like phases. Revit has no workset category
   (worksets are a table, `WorksetTable`); Ferro makes them elements for
   the same reasons it made `Phase`s elements (ADR 0006).
2. **`WorksetKind`.** `user`, `view`, `family`, `standards`. Only `user`
   worksets are elements. The other three are **derived** from the
   element and never stored:
   - `view`: an element with `AnnotationScope::view` (ADR 0016) or a `View`
     itself belongs to the view workset of its view ("View: <name>");
   - `family`: a `Family` and its `FamilyType`s belong to the family workset
     of that family ("Family: <name>");
   - `standards`: other types (`WallType`, `FloorType`…), materials,
     parameter definitions, phases, option sets and options, user worksets
     and project settings belong to "Project Standards".
   `model::workset::workset_of(doc, element) -> WorksetRef`
   (`User(ElementId) | View(ElementId) | Family(ElementId) | Standards`) is
   the one place this rule is written.
3. **Assignment.** `Element` gains `workset: Option<ElementId>`, set only
   for elements whose `workset_of` is `User`. A document **without**
   worksets has `None` everywhere (unworkshared documents carry no workset
   data, as unphased ones carry no phases). Once a workset exists, every
   such element has one (`ferro.model.invalid_workset` otherwise, checked
   at commit). Files store the workset's uid (rule 06 §6.1.1).
4. **Commands** (each an MCP tool and a Python SDK function):
   - `create_workset {name, visible_by_default = true}`. The **first**
     workset of a document becomes the default and every element that takes
     a user workset is assigned to it in the same transaction. The app's
     *Enable worksharing* (Revit *Worksets…* first open) is one transaction:
     `create_workset "Workset1"`, `create_workset "Shared Levels and
     Grids"`, `set_element_workset` of levels, grids and reference planes.
     Core seeds no names.
   - `set_workset {workset, name?, visible_by_default?, is_default?}`.
     Exactly one default workset (the core fallback of rule 5).
   - `delete_workset {workset, move_to}` moves its elements to `move_to`
     first (Revit asks the same); deleting the last workset is refused
     while elements are assigned (`ferro.model.workset_in_use`); the
     default cannot be deleted until another is made default.
   - `set_element_workset {elements, workset}`. Elements that take a
     derived workset are refused (`ferro.model.workset_not_user`). Hosted
     elements do **not** follow their host (Revit behaves the same).
   - Queries `list_worksets` (with element counts, kind, default, and in
     phase 2 owner and editable) and `get_element` gains `workset` and the
     derived `workset_ref`.
5. **Active workset.** The workset new elements go to is per user, app
   state, not document data (Revit status bar). Like the design-option target
   (ADR 0006, `with_default_design_option`), the session writes the active
   workset into every `create_*` / `place_*` / `copy_*` command before it
   runs (`ferro_tools::with_default_workset`, the one place), so the
   journal stays explicit and replay deterministic. Every creating command
   takes an optional `workset`; omitted in core = the default workset.
   Copies go to the active workset, not the source's (Revit).
6. **Visibility.** A `View` gains `workset_visibility: map<workset uid,
   shown | hidden>`; absent = the workset's `visible_by_default` (Revit
   *Use Global Setting*). Hidden worksets are filtered in `ferro-scene`
   like `hidden_categories` (ADR 0021 §3); *Reveal hidden elements* shows
   them (ADR 0021 §5). Derived worksets are always shown.
7. **Open / closed.** Closing a workset (Revit *Close*) hides its elements in
   every view and skips them in display and picking; in phase 2 a closed
   workset is not pulled into memory beyond its rows. It is per user and
   per local copy, stored in the local copy's `worksharing` table (§4.3),
   never in the shared document.
8. **Worksharing display.** A `View` gains `worksharing_display`: `off`,
   `worksets` (phase 1), `checkout_status`, `owners`, `model_updates`
   (phase 2). It colours elements in `ferro-scene` (display data only).
   The control sits in the **View Control Bar** (ADR 0021 §1 control 12
   and §7; this ADR only names the modes and the view field), next to the
   active-workset picker (ADR 0021 picker 16).
9. **Worksets and other organisation.** A workset is not a layer: one per
   element, an ownership unit in phase 2, and a visibility group. User
   Tags (D-74) stay the many-per-element visibility labels; categories and
   filters stay as they are. Phases and design options are independent of
   worksets: an option layer lives in its `DesignOption` element (standards
   workset); an element an option layer adds carries its own `workset`.

### 3. Ownership (phase 2)

1. **Lock keys.** Ownership is held per **element uid** (borrowing), per
   **relationship row uid**, and per **workset** (`workset/<uid>`, or
   `workset/standards`, `workset/view/<uid>`, `workset/family/<uid>`;
   Revit *Editable*). Owning a workset owns every element in it.
2. **Owner.** An owner is `(user name, local copy uid)`. The user name is
   an app setting (default: the OS user). The local copy uid is made when
   the local copy is created, so the same person on two machines is two
   owners (fixes Revit's shared-name problem); `list_worksets` and
   ownership queries show the user name and the machine.
3. **Ownership is not document data.** Owners live in the central (§4),
   never in elements, never in the change format, never in undo. Changing
   an owner creates no `Transaction`.
4. **The seam in core.** `Transaction` commit takes an injected
   `OwnershipCheck` (a trait in `ferro_core::ops`, injected like `Kernel`
   and `IdSource`): given the uids the transaction adds, changes or
   removes (from the commit's diff; derived data excluded, so regenerated
   neighbours need no ownership), it answers `granted` or a `Failure`.
   Without one (single-user, phase 1, tests) everything is granted. Core
   does no IO; the implementation in the worksharing crate (§7) talks to
   the central.
5. **Rules at commit** (strict mode, Revit):
   - owned by me, or new in this local copy → granted;
   - owned by someone else (element, row or workset) → refused,
     `ferro.worksharing.owned_by_other` with the owner; the app offers an
     editing request;
   - free and my copy has the central's latest version of it → borrowed
     (lock written), granted;
   - free but my copy is older → refused, `ferro.worksharing.out_of_date`;
     the app offers *Reload Latest*;
   - a change on a relationship row (join, cut, host…) needs the row and
     every element it links, as Revit's joins need both walls;
   - a delete needs the element and the elements it hosts;
   - edits a command makes to other elements are stored changes and need
     ownership like any edit: MEP *follow* (ADR 0019 §7.6), fittings
     replaced or resized at a node (§7.5), wall ends a join moves. Only
     derived data is exempt.
   Pins (ADR 0008) are checked independently; owning an element does not
   unpin it.
6. **Offline.** When the central cannot be reached, edits on elements I own
   commit normally. Edits on free elements are allowed in **offline mode**
   (a visible state of the app, not the default): they commit locally,
   marked *unconfirmed*, and are borrowed at the next sync if still free
   and unchanged in the central; otherwise they go to the conflict step of
   SWC (§4.4). Revit has no offline borrowing; Ferro adds it because it is
   local first.
7. **Agents.** An agent in the app or over Ferro Link acts for the user and
   uses the user's ownership; the journal (D-29) still names the agent. An
   agent proposal (D-26) is checked at accept, not when proposed.
8. **Soft mode** (phase 3 only). A project setting `ownership_mode`:
   `strict` (default, §3.5) or `soft` (D-34: no borrowing; a soft lock is
   shown while someone edits an element's geometry; conflicts are resolved
   per property by the server order, later writer wins on the same
   property, and the loser is told). File-share centrals are always strict.

### 4. Central model and local copies (phase 2)

1. **Central folder.** A central is a folder `<project>.ferro-central/` on a
   file share, never a `.fro` opened by many machines:

   ```
   central.json            format, project uid, ownership_mode, base seq
   base/<seq>.fro          snapshot the change sets build on
   changes/<seq>.json      one change set per sync, append-only
   locks/<key>.json        one file per owned element, row or workset
   requests/<uid>.json     editing requests
   sync.lock               short exclusive lock held during a sync
   ```

   Every write is *write a temp file, then atomic rename*; claiming a
   sequence number, a lock or `sync.lock` is an exclusive create. These are
   the primitives that hold on SMB and NFS. Folders synced by cloud drives
   (Dropbox, OneDrive, Google Drive) do not give exclusive create across
   machines and are refused when detected
   (`ferro.worksharing.unsupported_share`), with the advice to use a
   server (phase 3).
2. **Create central.** *Save as central* (`create_central {path}`, verb
   `create`) writes `base/0.fro` from the open document, makes the open
   file the first local copy and enables worksharing if it was off.
3. **Local copy.** `create_local {central, path}` copies the latest base,
   applies the change sets after it and writes a normal `.fro` with a
   `worksharing` table: central location, local copy uid, user name,
   last synced seq, closed worksets, and a snapshot of the last synced
   state (the *sync base*). Local changes are always `diff(sync base,
   current)`; nothing else is tracked. A local copy opens and works
   without the central.
4. **Synchronize with Central** (`synchronize_central {comment?,
   relinquish}`):
   1. take `sync.lock` (wait up to a set time, then
      `ferro.worksharing.central_busy`);
   2. read change sets after my last seq and apply them to the sync base
      (`change::apply`), giving the new central state;
   3. rebase my local changes on it: `change::conflicts(theirs, mine)`; in
      strict mode only unconfirmed offline edits can conflict; property
      edits that do not touch the same path merge; the same path, or an
      edit on what they deleted, goes to a **conflict list** the user
      resolves per property (mine / theirs), as branch merges do (D-55).
      Nothing is merged silently;
   4. regenerate with the session's kernel and validate (invariants,
      pins, option layers: a shared change that breaks an option layer is
      `ferro.model.option_layer_stale`, as today);
   5. write my change set as `changes/<next seq>.json`;
   6. relinquish as asked (Revit's checkboxes: borrowed elements, user
      worksets, standards, view, family worksets; all on by default);
   7. release `sync.lock`; the new state becomes the sync base.
   *Note (director, 2026-12-05, decision book Q-I6 rule A; TREE M7-15.2.18):*
   a delete on one side and, on the other, a new element or relationship row
   that references the deleted element (hosted, joined, tagged) is a conflict
   of step 3, like an edit on what they deleted. The sync stops with
   `ferro.worksharing.sync_conflict` and lists the new reference's path;
   *mine* keeps the deleted element, *theirs* drops the new reference. Never
   a silent cascade delete or a silent restore. The new elements and rows that
   depend on the deleted element, directly or through one another (a door in
   the wall and that door's tag), are one conflict entry. *Mine* keeps them all;
   *theirs* drops them all, so no choice leaves a dangling reference
   (qa-release, M7-15.2.18 ✗, 2026-12-05).
   Steps 2–5 are all or nothing: a failure leaves the central and the
   local copy as they were. The local undo stack is cleared after a sync
   (Revit does the same); the journal keeps everything.
5. **Reload Latest** (`reload_central`): steps 2–4 without writing.
6. **Relinquish** (`relinquish_elements {elements? | all_mine}`): removes my
   locks. Elements with unsynchronised changes cannot be relinquished
   (`ferro.worksharing.unsynced_changes`); the user syncs or discards
   them first.
7. **Editing requests.** `request_elements {elements, message?}` writes a
   request naming the owner; the owner's app shows it (the folder is
   polled; the server pushes in phase 3) and answers with
   `set_editing_request {request, status: granted | denied}`; granting
   needs the owner to sync the elements first if they changed. Requests
   expire after a set time.
8. **Compaction.** When a central has more than a set number of change
   sets after its base, the next sync also writes `base/<seq>.fro` (under
   `sync.lock`). Old bases and change sets are kept in `archive/` until an
   explicit `compact_central`; history (§6) reads them.
   *Note (Brain, 2026-12-05, option B for M7-15.2.16; reversible, no format
   change):* auto-compaction during a sync writes `base/<seq>.fro`;
   `compact_central` moves the change sets and older bases up to the latest
   base's seq (`base_seq`) into `archive/` and never deletes anything. A local
   copy synced before it still pulls from `archive/`, and history and blame
   (§6) read `archive/` unchanged.
   *Amended 2026-12-05 by §13 (accepted, director, Q-I7):* the archive is no
   longer kept forever. After archiving, `compact_central` deletes the oldest
   archive generations beyond the central's `retain_compactions` (`null`
   keeps everything, so a central created before §13 still never deletes),
   writing `removed_through` first; auto-compaction during a sync still never
   deletes. A local copy synced before `removed_through` syncs from its own
   sync base, and history and blame end with an `archived_and_removed` row
   (§13.4, §13.5).
9. **Detach.** Opening a local copy *detached* (Revit *Detach from
   Central*) drops the `worksharing` table and keeps the worksets.

### 5. Change set

A change set is the unit written to a central (phase 2) and sent to a
server (phase 3):

```json
{ "format": "ferro-change-set", "format_version": 1,
  "seq": 42, "uid": "…", "base_seq": 41,
  "author": { "user": "…", "local_copy": "…", "agent": null },
  "time": "2026-11-24T09:30:00Z", "comment": "…",
  "changes": [ { "op": "set", "path": "/elements/<uid>/params/…", "value": … } ] }
```

- `changes` uses the M5-26 change format unchanged, the same as option
  layers: uid-keyed paths, derived data left out, results not command
  replays (D-34).
- Worksets travel as elements; ownership never travels in a change set.
- The journal entries of the transactions in the set (D-29: actor, prompt,
  skills) are carried in an optional `journal` array so another user can
  see why a change was made; they are never replayed.

### 6. History and blame

- `get_element_history {element}` (query): the change sets that touched the
  element's uid, newest first, with author, time, comment and the paths
  changed.
- `get_blame {element}` (query): for each path of the element, the change
  set that last set it.
- Both read the local copy's pulled change sets and the central's archive.
  Revit has neither; this is Ferro's addition (D-55).
- *Note (Brain, 2026-12-05, M7-15.2.6):* until the local copy caches pulled
  change sets, both read the central's `changes/` and its archive only, so they
  need the central reachable. The local cache needs a format step and an
  amendment of this ADR first (TREE M7-15.2.11).
- Restoring an old state is a normal edit built with `diff` / `apply_changes`
  and needs ownership like any other edit.

### 7. Code layout

- `ferro-core` (bim-model): `Worksets` category, `Workset` body,
  `WorksetKind`, `WorksetRef`, `workset_of`, the `workset` field, view
  fields, the commands of §2.4, the `OwnershipCheck` trait and its use in
  commit. Pure.
- New crate `ferro-worksharing` (interop): central folder IO, change sets,
  locks, requests, sync, history; the `OwnershipCheck` implementation;
  phase 3's server client. Depends on `ferro-core` and `ferro-io`.
- Phase 3 server: its own crate and binary (`ferro-sync-server`), speaking
  Ferro Link's transport (D-65, WebSocket + JSON) with change sets,
  lock messages and pushes. Its own ADR before code (auth, roles Q-I4,
  hosting).
- App (app-ui): Worksets dialog (Revit), active workset combo, *Enable
  worksharing*, SWC dialog (comment, relinquish checkboxes), editing
  request notices, conflict list, history panel on an element.
- MCP / Python (ai-agents): every command and query of this ADR.

### 8. Commands, queries and verbs

- Commands (mutate the `Document` through a `Transaction`):
  `create_workset`, `set_workset`, `delete_workset`, `set_element_workset`.
- Worksharing tools (no `Document` mutation of their own; incoming changes
  are applied by the sync as one `apply_changes` transaction whose actor
  is the central): `create_central`, `create_local`, `synchronize_central`,
  `reload_central`, `relinquish_elements`, `request_elements`,
  `set_editing_request`, `compact_central`.
- Queries: `list_worksets`, `get_element_ownership`, `list_editing_requests`,
  `get_element_history`, `get_blame`.
- New verbs (glossary §5.5): `synchronize`, `reload`, `relinquish`,
  `request`, `compact`.

### 9. Failure codes

`ferro.model.invalid_workset`, `ferro.model.workset_name_taken`,
`ferro.model.workset_in_use`, `ferro.model.workset_not_user`;
new area `ferro.worksharing.*`: `owned_by_other`, `out_of_date`,
`central_unreachable`, `central_busy`, `unsupported_share`,
`unsynced_changes`, `sync_conflict` (a sync stopped with an unresolved
conflict list), `request_expired`, `invalid_central` (unknown format or
broken change set).

### 10. Interop

- **`.fro`.** Format bump (interop assigns the number in merge order,
  D-82): `Worksets` category, `workset` field, view fields
  `workset_visibility` and `worksharing_display`, and the `worksharing`
  table of a local copy. An older reader refuses the file
  (`ferro.io.version`). `.fro.json` carries worksets and assignments,
  never the `worksharing` table.
- **Revit.**
  - Export to a workshared Revit document: user worksets are created by
    name if missing (`Workset.Create`) and each element's workset is set
    (`ELEM_PARTITION_PARAM`). To a non-workshared document: worksets are
    not sent, one `ferro.revit.worksets_not_sent` warning.
  - Import from a workshared Revit document: user worksets become
    `Workset`s by name with *Visible in all views*; element assignment
    follows; view / family / standards worksets are derived and not
    imported. Revit ownership is never imported.
- **IFC.** Each user workset is exported as an `IfcGroup` with
  `ObjectType` `"Workset"` and an `IfcRelAssignsToGroup` of its elements;
  derived worksets and ownership are not exported. IFC import reads such
  groups back as worksets.
- **BCF** (later, Q-I5) may name the workset of a topic's elements.

### 11. Implementation notes (wave 3, M7-15.1.1–.1.3, .1.5, .1.6 part)

- **Default workset in the body.** `Workset` is `{order,
  visible_by_default, is_default}`: `set_workset {is_default}` needs the
  default stored; the commands keep exactly one default (the first workset
  until another is made default).
- **Assignment at commit.** `Transaction::finish` fills `Element.workset`
  with the default workset for every element that takes a user workset and
  has none (new elements, elements an `apply_changes` brings in), clears it
  on derived ones and refuses dangling references
  (`ferro.model.invalid_workset`). Commands therefore never need to name a
  workset to stay valid.
- **Active workset without a field on every command.** Rule §2.5 is kept
  in effect but not by adding `workset` to ~60 command structs: the app
  runs creating commands with `Session::execute_in_workset`, which records
  the command followed by the `set_element_workset {elements, workset}` it
  implies in one journal entry and undo step (explicit and replayable).
  Agents and scripts pass `workset` on creating tools; the tool layer
  strips it and calls `execute_in_workset`
  (`ferro_tools::with_default_workset` adds the app's active workset when a
  call names none). Inside a design option `workset` is ignored (the
  layer's new elements take the default; editing them later is a normal
  `set_element_workset`).
- **`workset_visibility` is a list.** Stored as `[{workset, shown}]`
  sorted by workset, so the workset references are walked like other
  element references (uids in files and changes) without map keys.
- **Revit category.** `Category::Worksets` has no `OST_` value
  (`revit_builtin` returns `WorksetTable`); no Revit operation is built for
  workset elements.
- **Not in this step:** open / closed worksets (§2.7, needs the local
  copy table), the Worksets dialog and Properties › Workset combo, IFC /
  Revit mapping (§10), worksharing display colours in the viewport.

### 12. Amendment 1 (2026-12-03, HQ decision): undo / redo and project settings

Two points bim-model raised while building the §3.4 seam (M7-15.2.1):

1. **Undo and redo do not ask the ownership check.** Every uid an undo or
   redo touches was granted when its transaction first committed, and a
   sync or a reload clears the local undo stack (§4.4), so a granted edit
   never outlives its grant. `Transaction` commit asks `OwnershipCheck`
   for new commits only.
2. **Project settings are asked under one fixed lock key,
   `project_settings`** (Revit *Project Standards*). A transaction that
   changes a document-level setting (project units, project information,
   the phases table, the worksets table) asks the check for that key besides
   its element uids; owned by someone else gives
   `ferro.worksharing.owned_by_other` with the owner, as in §3.5. The key is
   a stable string (05 §5.6), its own key beside the element, row and
   workset keys of §3.1. Delivered as a bim-model
   follow-up of M7-15.2.1.

### 13. Amendment 2 (ACCEPTED 2026-12-05, director, Q-I7): central retention

Status: **accepted** 2026-12-05. The director took every *recommended*
choice (decision book Q-I7): the unit is compactions kept, the default is
10, a local copy synced before `removed_through` still syncs against its
own sync base (point 4), and the count is asked in *Save as Central*
(point 6). The other options below are rejected and kept only as record.
§4.8's note is amended to match: a `compact_central` deletes only beyond
`retain_compactions`, and a central with `null` never deletes (M7-15.2.20).

The director wants a central to be able to delete old data to save space,
with a count chosen per project when the central is created.

1. **Setting.** `retain_compactions` in `central.json`, a stable string
   (05 §5.6): the number of past compactions whose archived data is kept.
   - One compaction's archive is one *generation*: the base it archived and
     the change sets between that base and the next one.
   - Values:
     - `null`: keep everything (today's behaviour);
     - `0`: keep no archive (only the live base and the change sets after it);
     - `n`: keep the newest `n` generations.
   - Unit: *recommended*, compactions (generations). The other option,
     a count of change sets, would cut a generation in two and leave an
     archived base with half its sets.
   - Default for a new central: *recommended* `10`. With the auto-compaction
     every 100 change sets (`COMPACT_AFTER`), that keeps about the last
     1,000 syncs of history.
   - A central created before this amendment reads as `null`.
2. **Where it is stored.** `create_central {path, central,
   retain_compactions?}` writes it to `central.json`.
   - `central.json` also gains `removed_through` (a seq, or `null`): the
     newest change set seq whose file was deleted.
   - `CENTRAL_FORMAT_VERSION` goes from 1 to 2. A version 1 central opens,
     and the next write of `central.json` adds both keys as `null`. A
     reader that only knows version 1 refuses a version 2 central with
     `ferro.worksharing.invalid_central`, so an old app can never drop the
     setting when it rewrites `base_seq`.
   - Changing the setting after creation is not part of this amendment.
3. **When data is deleted.** Only in an explicit `compact_central`, never
   in a sync's auto-compaction.
   - It runs under `sync.lock`, after archiving. It deletes the oldest
     generations of `archive/` beyond `retain_compactions`.
   - Order: write `removed_through` to `central.json` first (atomic
     rename), then delete the files. A crash then leaves files that are
     already marked removed and nothing that is still referenced; the next
     `compact_central` finishes the deletion.
   - `compact_central` reports `removed: {change_sets, bases}` beside what
     it archived.
4. **A local copy last synced before `removed_through`.** Its change sets
   to pull are gone.
   - *Recommended:* the sync builds *theirs* from the copy's own sync base:
     `diff(sync base, current central state)`, where the central state is
     the live base plus its change sets. It then runs step 3 as usual; the
     conflict list shows the author as "archived and removed". No local
     work is lost, and no new failure code is needed.
   - Other option (rejected 2026-12-05): refuse with a new code
     `ferro.worksharing.archive_removed`, so the user makes a new local
     copy and loses unsynced edits unless they export them first.
5. **History and blame (§6).** When an element's history reaches back past
   `removed_through`:
   - `get_element_history` ends with one row
     `{"archived_and_removed": {"through_seq": n}}` in place of the
     deleted change sets;
   - `get_blame` gives a path whose last setter was deleted as
     `{"path": …, "archived_and_removed": {"through_seq": n}}`.
   - The app shows both as "Archived and removed (through change set n)".
   - `archived_and_removed` and `through_seq` are stable strings.
6. **App.** The dialog that creates the central (*Save as Central*,
   M7-15.2.8) asks for the count. It offers "Keep all" or a number,
   with 10 preset.
   - Rejected 2026-12-05 (the director chose *Save as Central*): the File >
     New Project dialog, where the value would have to live in the
     document until a central exists. That would be a new
     project-settings key in `.fro`, which can join the unreleased format
     13, and `create_central` would copy it. That is the other option for
     this point.
7. **Owners.**
   - interop: `ferro-worksharing` (central.json v2, the deletion, the
     old-copy sync, the history and blame rows).
   - ai-agents: the `create_central` parameter, the `compact_central`
     result and description, `gen_python`.
   - app-ui: the dialog field and the history panel row.
   - TREE M7-15.2.20–.22.

## Alternatives considered

- **Central as a shared `.fro` (SQLite) opened by every user.** Simplest,
  but SQLite on network shares corrupts or deadlocks when locks are not
  honoured; Revit's own file-share central has the same failure class.
  Rejected for the append-only folder.
- **Server only (D-34 as written).** Leaves small offices without a
  server with no collaboration; contradicts local first. Kept as phase 3.
- **CRDT without locks.** Rejected in Q-I1 (D): B-rep geometry does not
  merge meaningfully.
- **Worksets as user Tags.** Tags are many per element and carry no
  ownership; Revit users expect one workset per element.
- **Ownership stored in elements.** Every borrow would be a document change,
  an undo step and a merge conflict. Ownership is central state.
- **Revit's same-name ownership.** Simple, but two machines of one user
  overwrite each other; owner includes the local copy uid.
- **Storing view / family / standards worksets as elements.** Revit shows
  them, but they follow from category and scope; storing them could
  disagree with the element.

## Consequences

- **D-34 amended:** the real-time server stays the target (phase 3, soft
  mode); a serverless strict-ownership central (phase 2) is added before it.
- New category `Worksets` (no Revit `OST_` category; Revit `WorksetTable`).
- `Element` gains `workset`; `View` gains `workset_visibility` and
  `worksharing_display`; Foundation 03 §3.9 drops worksets from the
  reserved list and a new §3.14 *Worksets* lands with M7-15.1.2.
- Every creating command takes an optional `workset`; ai-agents adds
  `with_default_workset` next to `with_default_design_option`.
- `Transaction` commit gets an `OwnershipCheck` seam; single-user paths
  are unchanged.
- A new crate `ferro-worksharing` (interop) with IO; core stays pure.
- The change format becomes a wire format: its paths are stable strings
  from phase 2 on (never renamed, 05 §5.6).
- QA needs multi-client tests on a temporary folder (two local copies,
  concurrent syncs, a killed sync, a planted broken change set).
- ADR 0021 (View Control Bar) owns the placement of the worksharing display
  and active-workset controls; this ADR owns their meaning.
