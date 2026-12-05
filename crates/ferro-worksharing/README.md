# ferro-worksharing

Worksharing IO (ADR 0020 §4, §5, §7). Interop owns it. `ferro-core` stays
pure; everything that touches a central folder is here.

## Central folder, format 2

```
central.json            {format: "ferro-central", format_version: 2, project, ownership_mode: "strict", base_seq,
                         retain_compactions: n | null, removed_through: seq | null}
base/<seq>.fro          base snapshot; never replaced
changes/<seq>.claim     exclusive create: this seq is taken (kept)
changes/<seq>.json      the change set (format "ferro-change-set", version 1)
locks/<key>.json        one ownership record {key, owner {user, local_copy}, since}
requests/<uid>.json     editing request {uid, from, to, elements, message, since, expires, status}
sync.lock               {owner, token, since} while a sync runs
archive/base/<seq>.fro  bases before base_seq, moved by compact_central
archive/changes/<seq>.* change sets and claims up to base_seq, moved by compact_central
```

- Writes: a `.tmp-<uuid>` temp file in the same folder, `fsync`, rename.
  Readers skip `.tmp-` names.
- Exclusive create (`O_EXCL` / `CREATE_NEW`) claims a seq, an ownership
  key and `sync.lock`.
- A change set is published in two steps under `sync.lock`: claim
  `<seq>.claim`, then write `<seq>.json` with temp + rename. Readers stop at
  a claim with no change set, so they never skip a sync still writing.
  A claim older than `SYNC_LOCK_STALE` (600 s) with no change set came
  from a killed sync and is skipped.
  A sync with changes whose pull stops at a fresh claim writes nothing and
  fails with `central_busy` (writing past sets it has not read would skip
  merging them); a sync with nothing to write pulls up to the claim.
- `compact_central` (under `sync.lock`) moves bases before `base_seq` and
  change sets and claims up to it into `archive/`, and refuses with
  `central_busy` while a fresh claim has no change set. Every reader (pull,
  `read_base`, history, blame) falls back to `archive/`, so a copy synced
  before the base still pulls. A second call moves nothing.
- Retention (ADR 0020 §13): one archived base and the change sets up to the
  next base are a *generation*. After archiving, `compact_central` keeps the
  newest `retain_compactions` generations (`null`: all; `0`: none; a new
  central: 10; a version 1 `central.json` reads as `null` and is written as
  version 2 on its next write). It first writes `removed_through` (the newest
  deleted change set seq) to `central.json`, then deletes archived change
  sets and claims up to it and bases before it, and reports them in
  `removed`. A crash in between leaves marked files that nothing reads; the
  next `compact_central` deletes them. A sync's auto-compaction never
  deletes. `read_after` refuses a seq before `removed_through`.
- A copy last synced before `removed_through` cannot pull its sets: the
  sync builds theirs as `diff_results(sync base, central state)` and merges
  as usual, so its unsynced edits are kept and the same path is a conflict.
- An edit both copies made (the same element deleted twice) is not a
  conflict and is not applied a second time.
- `sync.lock` older than 600 s (by its `since`, or by file time when
  unreadable) is broken: renamed aside under a unique name, then removed.
  `since` is the writer's clock while claims are aged by the share's file
  time, so clock skew between machines or against the file server can make
  a live lock look stale. Breaking has a short window in which a lock taken
  just then is moved aside; the exclusive seq claim still keeps two syncs
  from publishing the same seq, and a guard that lost its lock is refused
  on write (`central_busy`).
- Claims are kept after publishing. Compaction writes a new base and
  keeps every older base, claim and change set in place; moving them to
  `archive/` is the explicit `compact_central`.
- Ownership key file stems write `/` as `+`: `workset/standards` is
  `locks/workset+standards.json`; an element or relationship row is
  `locks/<uid>.json`.
- Owners are `(user, local copy uid)`.
- A folder that a cloud drive syncs is refused with
  `ferro.worksharing.unsupported_share`. Such a folder is recognised by
  its folder name (Dropbox, OneDrive, Google Drive, iCloud, Box Sync,
  `CloudStorage`) or by a root marker (`.dropbox`, `.dropbox.cache`). A
  probe also checks that a second exclusive create fails.

## Synchronize and reload (ADR 0020 §4.4, §4.5, §4.8)

- `synchronize_central` takes `sync.lock`, applies the change sets after
  the copy's seq to its sync base (one `apply_changes` each, regenerated
  with the session's kernel), then merges: the others' changes go on top
  of the current model, so a pulled delete that breaks an option layer
  warns `ferro.model.option_layer_stale`. My changes are
  `diff_results(sync base, current)` (no derived data).
- Conflicts are `change::conflicts(mine, theirs)` paths. Each needs a
  resolution, `Side::Mine` or `Side::Theirs`; otherwise the sync stops with
  `ferro.worksharing.sync_conflict` and the list, and nothing is written.
  Theirs on an element I deleted brings the element back first.
- A delete on one side against a change on the other to the deleted element
  or to anything that refers to it, directly or through one another (a door
  in the wall, the door's tag, a relationship row), is one conflict entry
  (rule A, director 2026-12-05). It is listed at the other side's
  reference path (inside the body for a tag) and any of its paths takes a
  resolution: one side wins for the whole group, so no choice leaves a
  dangling reference. Two sides given within one entry are refused.
- My change set is `diff_results(central now, merged)`: one exclusive
  write, the commit point. Then compaction when due
  (`compact_after`, default 100 sets after the base), relinquishing, and one
  atomic save of the local copy (new sync base = merged model).
- A sync stopped before the change set is written changes nothing. One
  stopped after it is recovered by the next sync: a pulled change set by
  this local copy is already in the model and is applied to the base only.
- `reload_central` pulls and merges without writing to the central; my
  changes stay unsynchronised.
- The caller replaces its session with the returned model: undo is
  cleared, the journal is kept.

## Ownership (ADR 0020 §3, §4.6, §4.7)

- `CentralOwnership` is the local copy's `OwnershipCheck`, made from its
  `LocalCopy` and made again after every sync or reload (the sync base and
  seq change). Attach it with `Session::with_ownership`.
- Per touched uid, at commit: added, or not in the sync base (new in this
  copy) → granted, no record. Otherwise the key is the uid (element or
  relationship row) or `project_settings`. Changed in the central by
  another copy after my seq → `out_of_date`; my own record → granted;
  another's → `owned_by_other` naming the owner; no record but my workset
  → granted; another's workset → `owned_by_other` "through workset/…";
  else borrowed (exclusive create). A refused commit releases what it
  borrowed.
- Up to date is asked of my own records too: they can only be stale after
  a granted request or a workset claim, and then the user reloads.
- `claim_workset` (Revit *Editable*) needs no other owner on the workset or
  on an element in it, and no element in it changed in the central since
  my seq.
- `relinquish_elements` (given uids, or all mine) refuses the whole call
  with `unsynced_changes` when a key has changes since the sync base: the
  uid, the workset of a changed element, `project_settings` for `/project`
  or a phase or workset element. Asked-for elements I hold only through a
  workset are kept and listed in `through_workset` (relinquish the workset
  for them).
- `request_elements` writes one pending request per owner (element record,
  else its workset's); free or own elements are skipped. Default expiry
  `REQUEST_EXPIRES_AFTER` (24 h). `set_editing_request` is answered only by
  the owner asked; granting needs those elements synchronised and moves
  them to the requester (my element record is rewritten, an element I hold
  through a workset gets its own record). All or nothing: a failed write
  moves the keys already moved back and leaves the request pending.
  Answered or expired requests are `request_expired`.
- `claim_workset` on a key that is not a workset is
  `ferro.model.invalid_workset`.
- Sync relinquish: `project_settings` goes with the standards checkbox.
- Offline mode (§3.6, unconfirmed edits) is not here yet: an unreachable
  central refuses the commit with `central_unreachable`.

## History and blame (ADR 0020 §6)

- `get_element_history` lists the change sets whose changes touch
  `/elements/<uid>` or a path under it, newest first, with author, time,
  comment and those paths. Relationship rows linking the element (join,
  cut, host) are not in its history.
- `get_blame` replays the sets in order: a set at a path replaces every
  line at or under it, and a former leaf line above it; a whole value (an element added or brought back,
  an object field) gives one line per leaf (objects walked, arrays and
  scalars are leaves, as the change format replaces arrays whole); a
  removal leaves one `removed` line. Paths only base 0 holds have none.
- Both read the central's `changes/`. Compaction keeps old sets in place,
  so they hold the whole history; `archive/` is read once
  `compact_central` moves sets there. The local copy keeps no pulled sets
  (that would be a `.fro` format step), so history needs the central.
- After a removal, `element_history` ends with `{"archived_and_removed":
  {"through_seq": n}}` when the element is in base `removed_through` (it
  existed before the removal), and `element_blame` gives each of its leaf
  paths in that base that no kept set touched as `{"path", "archived_and_removed":
  {"through_seq": n}}`. `to_rows` gives the tool result arrays (blame by
  path, the history marker last).

## Failure codes

`ferro.worksharing.central_unreachable`, `central_busy`,
`unsupported_share`, `invalid_central`, `owned_by_other`, `out_of_date`,
`unsynced_changes`, `request_expired`, `sync_conflict` (ADR 0020 §9).
