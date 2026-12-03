# ferro-worksharing

Worksharing IO (ADR 0020 §4, §5, §7). Interop owns it. `ferro-core` stays
pure; everything that touches a central folder is here.

## Central folder, format 1

```
central.json            {format: "ferro-central", format_version: 1, project, ownership_mode: "strict", base_seq}
base/<seq>.fro          base snapshot; never replaced
changes/<seq>.claim     exclusive create: this seq is taken (kept)
changes/<seq>.json      the change set (format "ferro-change-set", version 1)
locks/<key>.json        one ownership record {key, owner {user, local_copy}, since}
requests/               editing requests (M7-15.2.5)
sync.lock               {owner, token, since} while a sync runs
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
- `sync.lock` older than 600 s (by its `since`, or by file time when
  unreadable) is broken: renamed aside under a unique name, then removed.
  `since` is the writer's clock while claims are aged by the share's file
  time, so clock skew between machines or against the file server can make
  a live lock look stale. Breaking has a short window in which a lock taken
  just then is moved aside; the exclusive seq claim still keeps two syncs
  from publishing the same seq, and a guard that lost its lock is refused
  on write (`central_busy`).
- Claims are kept after publishing; compaction (M7-15.2.4) clears the
  claims of archived seqs.
- Ownership key file stems write `/` as `+`: `workset/standards` is
  `locks/workset+standards.json`; an element or relationship row is
  `locks/<uid>.json`.
- Owners are `(user, local copy uid)`.
- A folder that a cloud drive syncs is refused with
  `ferro.worksharing.unsupported_share`. Such a folder is recognised by
  its folder name (Dropbox, OneDrive, Google Drive, iCloud, Box Sync,
  `CloudStorage`) or by a root marker (`.dropbox`, `.dropbox.cache`). A
  probe also checks that a second exclusive create fails.

## Failure codes

`ferro.worksharing.central_unreachable`, `central_busy`,
`unsupported_share`, `invalid_central`, `owned_by_other` (ADR 0020 §9).
