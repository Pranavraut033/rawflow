# S07 — Two-way sync

> Status: **accepted 2026-12-07** under the sign-off rule (blueprint §7). Written by the orchestrator; reviewer round 1:
> 12 findings (2 blockers), fixed; round 2: no blocker, 8 findings, fixed by the orchestrator and not re-reviewed.
> Implements `docs/v2/BLUEPRINT.md` §3.4 on top of S01. rclone is transport only; `rclone bisync` is not used.

## 1. Purpose

Let two or more of the user's devices edit the same photos, offline or not, and converge without losing an edit,
resurrecting a delete or needing a rawflow account. Fix the remote layout, the sidecar format, the merge rules and
the failure behaviour, so Phase 6 builds them once. Screens are S10; the sign-in apps are the owner's to create.

## 2. Behaviour

1. **Modes** (per library, one remote): `off` (default) · `backup` (upload only; nothing remote is ever applied
   locally, and a remote object is overwritten only while it still equals this device's base, §3.6.6) · `sync` (two-way). (`S07-A1`)
2. **What moves.** Sidecars (edit, rating, flag), user presets and UI settings always. Originals only for folders
   the user switches on ("Keep originals in the cloud", per folder, default off). (`S07-A2`)
3. **Originals are immutable and addressed by hash.** Merge is set union: a file missing on one side is copied; an
   existing remote original is never overwritten. Before upload the local file is re-hashed and must still equal
   its BLAKE3. It is uploaded under a temporary name, checked against the local file, and only then moved to its
   final name, so an object at a final name was verified by its uploader. (`S07-A3`, `S07-A4`)
4. **Mutable data merges per field group.** Groups: `edit`, `rating`, `flag` per photo; one group per user preset;
   one for UI settings; one per tombstone. Each carries `(rev, device)`; groups other than tombstones also carry a
   version vector `vv` (§3.2). The higher pair wins, `rev` first, then `device` as a string. No wall-clock time takes
   part. (`S07-A5`, `S07-A6`)
5. **Revisions (amends S01 §2.12).** A local change sets `rev = rev + 1` (for a kept preset `max(rev, tombstone
   rev) + 1`, item 11), `device` = this device and `vv[this device] = rev`, so `rev` is always the largest value in
   `vv`. Applying a merge result, whichever side won, sets the local `rev` and `device` to the winner's and `vv` to the
   entry-wise maximum of both, so the next local change is above it. (`S07-A7`)
6. **Conflict and the loser.** Local and remote `vv` are compared: the remote dominates (every entry ≥, one >):
   adopt it, no loser; the local dominates: keep it (it is uploaded); equal: nothing to merge; neither dominates:
   if the content is equal, the higher `(rev, device)` is taken with no loser; otherwise a conflict, `pick` decides
   the winner, and a non-winner that the winner's own `vv` already covers (`vv[its device] ≥ its rev`) is an earlier
   version of the winner, so no loser is kept. A missing entry counts as 0, so a group never changed (`vv` empty) is
   dominated by any changed one; a first sync of an untouched photo adopts the remote and a first sync of two edited
   copies is a conflict. An upload that blindly overwrote this device's version lacks this device's entry, so it is
   a conflict however many times its device uploaded since. Equal vectors with different content (only a copied
   library before item 16 detects it) are a conflict. A device id retired by item 16 stays in old vectors; that is
   harmless because item 16 re-stamps unsynced groups. For `edit`, the losing document is kept: as a pinned history entry `sync_loser` whose
   `label` is the device name (S05 §3.4 shows "From <device>") on every device, carried between them in the sidecar's `losers` list (the 10 with the
   highest `(rev, device)` per photo). For a user preset, the loser is installed as a separate preset named
   `<name> (from <device name>)` (name and device name cut as S06 §2 states, to stay within 60 characters) with id
   `<first 55 bytes of id>-<8 hex of the BLAKE3 of its canonical JSON>` and `rev` 1, only if no
   preset and no tombstone with that id exists, so every device derives the same one. Rating, flag and UI-setting losers are not kept (§7 Q4). (`S07-A8`–`S07-A10`)
7. **Adopting a remote edit** over an unchanged local document behaves like a commit (S01 §2.10): unpinned entries
   above the cursor are removed, and the document is appended with origin `sync`; its `label` is the winner's `device_name`; undo returns to the previous
   document. `sync` entries count towards the 200-entry bound. (`S07-A9`)
8. **Convergence.** `pick` is commutative, associative and idempotent, and `losers` is a capped set union keyed by
   `(rev, device, doc hash)`, so any order, repetition or interruption of syncs ends in the same state. (`S07-A11`)
9. **Local edits during a run are never overwritten.** The library change that applies a merge names the local
   revisions it was computed from and does nothing if they have moved; the key is merged again. One run per
   library at a time, across processes (an OS file lock on `<data_dir>/library/sync.lock`). (`S07-A26`)
10. **Absence is never a delete.** A file, sidecar or preset missing on one side is copied or left alone. Only a
    tombstone removes anything. No sync operation deletes or overwrites a local original. (`S07-A12`)
11. **Tombstones** are small registers `{deleted: bool}` with `(rev, device)`, written only by an explicit action.
    Deleting a user preset is **proposed** on other devices that have it installed ("Preset X was deleted on <device>. Delete it here
    too?" Delete / Keep); Keep rewrites the preset above the tombstone's `rev`. "Remove from cloud" for an original
    is plan → confirm → apply on the acting device: the tombstone is written first, then the remote file is moved
    to the remote trash; any device that later sees `deleted = true` with the file still present finishes the move.
    Other devices stop uploading that hash; their local files are untouched, so they are not asked (§7 Q5).
    "Keep in the cloud" again writes `deleted = false` with a higher `rev` and moves the object back from trash if it
    is still there. (`S07-A13`–`S07-A15`)
12. **Remote trash** is emptied only by "Empty cloud trash": plan → confirm → apply. Apply deletes exactly the
    planned paths that still have the planned size and hash, one by one; an original that was moved there by "Remove from cloud" is deleted only if another copy with its BLAKE3 (the hash
    in its name) exists: a local file re-hashed now, or an object at its final name under `originals/`. Objects set
    aside as damaged, `.part-` leftovers and duplicates are deleted without that check. There is no force option. (`S07-A16`)
13. **A photo known only from the cloud** appears as an offline photo (S01 §2.11); "Download original" fetches it
    to a temporary file, verifies BLAKE3, then moves it into the download folder without ever overwriting. (`S07-A17`)
14. **No lock on the remote.** Two devices may upload the same sidecar at once. A device records a base only after
    proving the remote object byte-equal to what it wrote or read, so an overwritten upload is seen as changed at
    the next run and merged again. Duplicate remote names (Google Drive allows them) are merged into one and the
    extras moved to trash. (`S07-A18`)
15. **Runs** are idempotent and resumable: each item is committed on its own, so a kill loses at most the item in
    flight, and replaying an item writes nothing twice. A run starts on the Sync button, every 5 minutes while the
    app is open, 30 s after the last commit, and by `rawflow sync run`; it reports done/total and failures and can
    be cancelled. (`S07-A19`, `S07-A20`)
16. **A copied or restored library** is detected by a run counter kept both locally and in the remote
    `devices/<device_id>.json`: every run first compares them; if the remote counter is ahead, this library takes a new
    `device_id`; in the same library change every group that differs from its `sync_base.content` (or has no base)
    gets `device` = the new id, `vv[old id]` = that id's value in the base `vv` (removed with no base) and `vv[new id] =
    rev`, so `vv[device] = rev` still holds and changes made
    under the old id after the copy compare as concurrent with the other library's, not as dominating them; then it
    writes `max(remote, local) + 1` to both. Which of two copies keeps the id depends on which syncs first. (`S07-A27`)
17. **Version rule (as S01 §2.7).** `format.json`, sidecars, wrappers and tombstones carry a version. A newer remote
    format makes the remote read-only (`E_SYNC_NEWER`). A newer sidecar is skipped and never overwritten. The `doc`
    inside a sidecar is passed through untouched whatever its `v` (S01 `Loaded::Newer`). (`S07-A21`, `S07-A22`)
18. **Sign-in.** Either "Sign in with Google / Microsoft" (rawflow's own client IDs; Google scope `drive.file`) or a
    remote the user already has in rclone. The setup screen states two limits: under `drive.file` each route sees
    only files created with its own client ID, so the two routes cannot see each other's files; and a remote on
    rclone's built-in Google ID stops working when that ID is retired. rawflow keeps its own
    `<data_dir>/rclone.conf` and never writes the user's rclone config. (`S07-A23`)

## 3. Data and API contract

### 3.1 Remote layout (under the folder `rawflow/` of the chosen remote)

| Path | Content |
|---|---|
| `format.json` | `{"format":1}` |
| `devices/<device_id>.json` | `{"device":1, "device_id", "device_name", "runs": integer}`; `device_name` as §3.2 |
| `originals/<hh>/<hash>.<ext>` | the original; `<hh>` = first 2 hex; `<ext>` lower case. Uploads in flight: `.<hash>.<ext>.part-<device8>` beside it; a `.part-` object older than 7 days is moved to trash |
| `sidecars/<hh>/<hash>.json` | sidecar (§3.2) |
| `presets/<id>.json` (+ `presets/<id>.zip` when it has a LUT) | preset wrapper (§3.3) |
| `settings/ui.json` | UI settings wrapper (§3.3) |
| `tombstones/<kind>-<key>.json` | tombstone (§3.3) |
| `trash/<yyyy-mm-dd>/<reason>-<key>-<8 random hex>.<ext>` | objects moved out; `<reason>` = `removed` \| `damaged` \| `part` \| `duplicate`; names never collide |

### 3.2 Sidecar v1 (JSON, strict except `doc`; at most 1 MiB)

| Field | Type | Range | Default |
|---|---|---|---|
| `sidecar` | integer | 1 (required) | — |
| `hash` | string | 64 hex; equals the file name | required |
| `name`, `folder` | string | 1–255 bytes (`folder` may be empty); no `/`, `\`, NUL or control characters; not `.` or `..`; no leading `.` | `name` required; `folder` `""` |
| `size` | integer | bytes of the original, ≥ 0 | required |
| `edit` | `{rev, device, device_name, vv, doc, look_source, reason}`; `device_name` as `losers`; `vv` = object device id → integer, the version vector (§2 items 5–6); the same field is in `rating`, `flag`, and the wrappers of §3.3; `doc` = JSON object ≤ 64 KiB, or null (implicit document) | `rev` ≥ 0; `device` 32 hex; `vv`: at most 64 entries, keys 32 hex, values ≥ 1; `rev` = the largest value (0 when empty) and `vv[device]` = `rev` when not empty; else `E_SYNC_SIDECAR_INVALID`; a writer never produces more than 64 (§3.5) | `rev` 0, `doc` null, `vv` `{}` |
| `rating` | `{rev, device, vv, value}` | `value` 0..5; `vv` as `edit` | `rev` 0, `value` 0, `vv` `{}` |
| `flag` | `{rev, device, vv, value}` | `value` `""` \| `pick` \| `reject`; `vv` as `edit` | `rev` 0, `value` `""`, `vv` `{}` |
| `losers` | list of `{rev, device, device_name, doc}`, at most 10 | as `edit`; `device_name` as below | `[]` |

`device_name` (here, in `devices/*.json`, the preset wrapper, tombstones and `sync_remote`): 1–60 characters, no control or
bidirectional characters (S06 rules); a longer host name is cut to 60 at setup; an out-of-range remote value is
`E_SYNC_SIDECAR_INVALID`.

### 3.3 Small objects

| Object | Fields |
|---|---|
| Preset wrapper | `{"wrap":1, "id", "rev", "device", "vv", "device_name", "preset": <S06 preset object>}`, ≤ 1 MiB |
| UI settings | `{"wrap":1, "rev", "device", "vv", "value": <object ≤ 64 KiB>}` |
| Tombstone | `{"tombstone":1, "kind": "preset" \| "original", "key": <preset id \| hash>, "deleted": bool, "rev", "device", "device_name"}`. First `rev` for an original is 1; for a preset, the preset's `rev` (`preset_revs`, §3.4) + 1 |

`vv` as §3.2 `edit`, default `{}`. Tombstones carry no `vv`; they are compared by `register_wins`.

### 3.4 Local state (additive to S01 §3.4, which now lists the `state.dev_*`, `state.vv_*` and `history.rev` columns)

| Table | Columns (type, default) |
|---|---|
| `sync_remote` | `id` INTEGER PK (always 1), `rclone_name` TEXT, `kind` `drive` \| `onedrive` \| `other`, `route` `own_client` \| `user_remote`, `mode` `off` \| `backup` \| `sync` (`off`), `download_dir` TEXT (`~/Pictures/rawflow`), `device_name` TEXT (host name; range as §3.2), `runs` INTEGER (0) |
| `sync_folders` | `folder_id` INTEGER PK → `folders` (S04), `originals` INTEGER 0/1 (0) |
| `sync_base` | `kind` TEXT (`sidecar` \| `preset` \| `settings` \| `tombstone` \| `original`), `key` TEXT, `content` TEXT (the object's JSON as last proved equal on both sides; NULL for originals), `etag` TEXT (remote hash as rclone lists it, else `size:modtime`), `verified` INTEGER 0/1 (originals); PK (`kind`, `key`) |
| `proposals` | `kind`, `key`, `device_name`, `rev`, `created_at`; PK (`kind`, `key`): preset deletions waiting for an answer |
| `plans` | `id` TEXT PK, `kind` `remove` \| `trash`, `items` TEXT (JSON list of `{path, size, etag, reason}`; `etag` as rclone lists it), `created_at`; a plan is used once |
| `preset_revs` | `id` TEXT PK, `rev` INTEGER (0), `device` TEXT, `vv` TEXT (JSON, `{}`); raised by 1 (and `device` and `vv` set as §2 item 5) by a local `preset::install`, `preset::update` or `preset::delete` of a user preset; for a delete, this one raise gives the tombstone its rev (§3.3 "rev + 1" is the value before the raise plus 1, not a second raise); after every merge of the group, whichever side won, `rev` and `device` set to the winner's and `vv` to the merged `vv` |
| `tombstones` | `kind`, `key`, `deleted` 0/1, `rev`, `device`, `device_name`; PK (`kind`, `key`); written by `preset::delete` and `remove_from_cloud_apply` whatever `sync_remote.mode` is, uploaded by §3.6 step 4; adopting a preset whose `(rev, device)` beats a local `deleted` tombstone sets that row's `deleted` to 0 in the same step |
| `remote_photos` | `hash` TEXT PK → `photos`, `name` TEXT, `folder` TEXT, `size` INTEGER; written by `apply_remote` from the sidecar; row deleted when a local path for the hash appears |

`remove_folder` (S04 item 9) deletes the folder's `sync_folders` row in its transaction; a merge (S04 item 4) gives
the parent `originals` = the maximum of the merged rows and deletes theirs.

A `sync_loser` history entry is unique on (`hash`, `rev`, `device`, BLAKE3 of its document): inserting one that exists
does nothing. The local sidecar's `losers` are rebuilt from those entries by the rule of `merge` (§3.5): an entry equal to the current document is dropped, then `top10`; history entries outside that list stay in History but do not travel.

### 3.5 Merge (pure functions in `sync.rs`; property-tested)

| Function | Rule |
|---|---|
| `pick(a, b) -> Group` | the higher `(rev, device)`; equal pairs with different content: the one whose canonical JSON has the higher BLAKE3 |
| `merge(local, remote) -> Merged` | per group: remote `vv` dominates → remote; local dominates → local; equal content (whatever the `vv`) → that content with the pair of `pick(local, remote)`, no loser; otherwise `conflict`, `winner = pick(local, remote)`, and on an `edit` conflict the non-winner joins `losers` unless the winner's own `vv` covers it (`winner.vv[non-winner.device] ≥ non-winner.rev`); a covered non-winner is not counted in `conflicts_kept`. The result's `vv` = entry-wise maximum. Before any `vv` is stored or uploaded (after a merge or a local change), while it has more than 64 entries the entry with the smallest value is removed (ties: the smaller device id), never the `device` entry (the largest value); this can turn a dominance into a conflict. `losers = top10(local.losers ∪ remote.losers ∪ new)` by `(rev, device, doc hash)`; an entry equal to the winner's document is dropped. A missing local or remote group = `rev` 0, `vv` `{}`, default content |
| `register_wins(t, obj) -> bool` | a tombstone with `deleted = true` beats an object when `(t.rev, t.device) > (obj.rev, obj.device)` |

### 3.6 Run order (`sync::run`, holding the file lock)

1. `format.json` (created on an empty remote); `devices/<id>.json` run counter (§2.16).
2. List `sidecars`, `presets`, `settings`, `tombstones` with `rclone lsjson -R --hash`.
3. A key needs work when its remote `etag` differs from `sync_base.etag`, or the local object differs from
   `sync_base.content`. For each: download the remote object if its etag changed; `merge`; apply with
   `Library::apply_remote(hash, &Merged, expected_local_revs)` (one transaction; `Stale` → merge again, at most 3
   times, then leave the key for the next run); upload the merged object if it differs from the remote one; then
   list that object again and write `sync_base` **only if** the listed hash equals the hash of the bytes this device
   just uploaded or downloaded (where the backend lists no content hash: download and compare bytes).
4. Tombstones: finish pending moves of `original` ones; turn `preset` ones into `proposals`.
5. Originals of switched-on folders that the remote lacks and no tombstone forbids: re-hash locally, upload to the
   `.part-` name, `rclone check` it against the local file (with `--download` where no common hash exists: the
   file is read back once, which doubles the transfer for that backend), move to the final name, set `verified`.
6. `backup` mode: steps 3–4 never call `apply_remote` and upload a key only when the remote object is absent or
   still equals `sync_base.content`; any other remote object is left alone and counted as "newer in the cloud".

### 3.7 Core API (names fixed)

| Function | Result |
|---|---|
| `sync::setup(SetupRequest, cancel: &AtomicBool) -> Result<(), SyncError>` | creates or selects the rclone remote, writes `sync_remote`; the own-client route runs rclone's OAuth loopback flow; when `cancel` is set while waiting, the rclone process is killed, nothing is written and it returns Ok with no remote set |
| `SetupRequest` | `{ kind: drive \| onedrive \| other, route: own_client \| user_remote, rclone_name: Option<String> (required for user_remote), mode: backup \| sync, device_name: Option<String> (default host name), download_dir: Option<PathBuf> }` |
| `sync::set_folder_originals(FolderId, bool) -> Result<(), SyncError>` | writes `sync_folders.originals` |
| `sync::set_mode(Mode) -> Result<(), SyncError>` | writes `sync_remote.mode`; `off` stops scheduling runs |
| `sync::plan() -> Result<SyncPlan, SyncError>` | counts per kind: to upload, to download, conflicts, proposals, bytes; `items: Vec<{kind, key, action}>`; writes nothing |
| `sync::list(kind: Proposals \| CloudOnly \| Trash \| Conflicts) -> Result<Vec<SyncListItem>, SyncError>` | reads `proposals`, `remote_photos` rows (hashes with no local path) whose original exists under `originals/` in the remote listing, the `trash/` listing, or recent `sync_loser` history entries; writes nothing |
| `SyncListItem` | `Proposal { kind, key, name, device_name, rev }` \| `CloudOnly { hash, folder, name, size }` \| `Trash { path, size, original_hash: Option<Hash> }` \| `Conflict { hash, name, seq, device_name, at }` (from the `sync_loser` history entry) |
| `sync::run(progress, cancel) -> Result<SyncReport, SyncError>` | §3.6; `SyncReport { uploaded, downloaded, conflicts_kept, proposals, newer_in_cloud, failed: Vec<(key, code)>, cancelled: bool }` |
| `sync::status() -> SyncStatus` | `off` \| `up_to_date` \| `syncing {done, total}` \| `offline` \| `needs_sign_in` \| `problem {count}` |
| `sync::answer(kind, key, Answer) -> Result<(), SyncError>` | `Delete` removes the local user preset; `Keep` rewrites it with `rev = max(preset_revs.rev, tombstone.rev) + 1`, `device` = this device, `vv[this device] = rev` |
| `sync::remove_from_cloud_plan(hashes) -> Result<PlanId, SyncError>`, `remove_from_cloud_apply(PlanId) -> Result<ApplyReport, SyncError>` | apply re-hashes each local file first and skips any hash without one (`E_SYNC_LAST_COPY`); tombstone, then move to `trash/`; resumable |
| `sync::keep_in_cloud(hashes) -> Result<(), SyncError>` | writes `deleted = false` above the tombstone's `rev` |
| `sync::empty_trash_plan() -> Result<PlanId, SyncError>`, `empty_trash_apply(PlanId) -> Result<ApplyReport, SyncError>` | §2.12; `rclone deletefile` per planned path, never `purge` |
| `ApplyReport` | `{ done: Vec<String> (hash for remove, trash path for empty), skipped: Vec<(String, code)> }`; `skipped` holds `E_SYNC_LAST_COPY` and the other per-item codes |
| `sync::download_original(hash) -> Result<PathBuf, SyncError>` | temp file in `<download_dir>/.rawflow-tmp/`, BLAKE3 check, then `<download_dir>/<folder>/<name>`; then, in one transaction, inserts a `paths` row for the hash (already verified, so no re-hash) with `size` and `mtime_ns` from a `stat` of the written file, `present` = 1, `seen_at` = now, and `folder_id` = the library folder containing it, adding `<download_dir>` as a library folder if none does, inserts-or-ignores its `photo_meta` row read as S04 item 13 does, and deletes the hash's `remote_photos` row; an existing file with other content is kept and the new one is named `<stem>-<hash8>.<ext>` |
| `Library::sidecar(hash) -> Result<Sidecar, EditError>` | addition to S01 §3.5 |
| `Library::apply_remote(hash, &Merged, expected: LocalRevs) -> Result<Applied, EditError>` | addition to S01 §3.5. `Applied::Done` \| `Stale`. Writes state, `rev_*`, `dev_*`, `vv_*`, history (`sync`, `sync_loser`) in one transaction; creates `photos`/`state` rows for an unknown hash, and a `remote_photos` row |

CLI: `rawflow sync setup|plan|run|status`, `sync remove --plan` / `--apply <id>`, `sync trash --plan` / `--apply <id>`.

## 4. Failure modes

`SyncError` is one enum with these stable codes, plus `Library(EditError)`, which keeps the inner code (`E_LIBRARY_IO`,
`E_LIBRARY_BUSY`, `E_PHOTO_UNKNOWN`, `E_ARG` for an unknown folder, plan item or answer key): a whole call fails with
it; inside a run it is recorded per key in `failed`. A failed item never stops the other items of a run.

| Code | When | The user sees | State left |
|---|---|---|---|
| `E_SYNC_OFFLINE` | remote unreachable | status "Offline — will retry"; editing is unaffected | nothing changed |
| `E_SYNC_AUTH` | token expired or revoked | "Sign in to <provider> again to keep syncing." with a button | nothing changed; local edits keep their revisions |
| `E_SYNC_QUOTA` | remote is full | "Your <provider> storage is full. Edits still sync; originals are waiting." | sidecars continue; originals stay queued |
| `E_SYNC_RCLONE` (cause) | rclone missing, too old or crashed | "Sync could not start: `<cause>`." | nothing changed |
| `E_SYNC_NEWER` (format) | `format.json` above 1 | "This cloud folder was written by a newer rawflow. Update rawflow to sync." | remote untouched; behaves as `off` |
| `E_SYNC_SIDECAR_INVALID` (key, why) | a sidecar, wrapper or tombstone fails strict parsing, is over size, or is a newer version | listed under "Could not sync (n)" with the reason | remote object untouched, never overwritten; local state untouched |
| `E_SYNC_VERIFY` (hash) | the check of an uploaded `.part-` object fails, or the local file no longer matches its hash | listed under "Could not sync"; retried next run | the `.part-` object is moved to `trash/`; nothing reaches a final name |
| `E_SYNC_ORIGINAL_MISMATCH` (hash) | a downloaded original's BLAKE3 differs from its name | "The cloud copy of `<name>` is damaged. It was set aside." | remote object moved to `trash/`; any device holding the file uploads it again |
| `E_SYNC_DOWNLOAD` (hash) | the transfer breaks | "Download failed. Try again." | temp file removed; nothing in the download folder changed |
| `E_SYNC_LAST_COPY` (hash) | remove or trash-delete of an original with no other verified copy | "This is the only copy. Download it first." | nothing moved or deleted |
| `E_SYNC_PLAN` (id) | apply with an unknown, used or outdated plan id | "The list changed. Review it again." | nothing moved or deleted |
| `E_SYNC_BUSY` | another run holds the lock | the button shows the running sync | none |

## 5. Acceptance cases

| Id | Case |
|---|---|
| S07-A1 | In `backup` mode a remote sidecar this device has not seen is neither applied nor overwritten, whether its `rev` is 9 over a local 3 or 8 under a local 9 (`newer_in_cloud` = 1); a local change over a remote object equal to the base is uploaded. In `sync` mode the remote `rev` 9 is applied. In `off` no rclone process starts. |
| S07-A2 | With `originals` 0 for a folder, a run uploads its sidecars and no original; set to 1, the next run uploads them. |
| S07-A3 | A remote original already at its final name is not uploaded again and its modtime is unchanged. A local file changed on disk since hashing is not uploaded (`E_SYNC_VERIFY`). |
| S07-A4 | A corrupted `.part-` upload never appears at a final name; it is in `trash/` and the run reports `E_SYNC_VERIFY`. A `.part-` object left by a killed run is replaced by the next run. |
| S07-A5 | `pick` of `(3, "aa")` and `(3, "bb")` returns the `bb` group in either argument order; `(4, "aa")` beats `(3, "ff")`. |
| S07-A6 | Device clocks set a year apart, in both directions, give the same merge result. |
| S07-A7 | After adopting a remote `edit` at `rev` 7, a local commit has `rev_edit` 8 and `dev_edit` = this device. |
| S07-A8 | A and B edit one photo offline from the same base; after each has synced twice both show the same winner, and both hold the other document as one pinned `sync_loser` entry labelled with the losing device's name. A device syncing for the first time with an edited copy of a photo the remote also has edited gets the same result. |
| S07-A9 | A remote edit over an unchanged local document appends one unpinned `sync` entry and removes the redo tail; `undo` returns the previous document; no `sync_loser` is written. A first sync of an untouched photo writes no loser. |
| S07-A10 | An eleventh conflict on one photo keeps the 10 losers with the highest `(rev, device)`. A rating conflict keeps the higher pair and writes no loser. Two devices each creating preset `my-look` end with the winner as `my-look` and the other installed once, under the same derived id, on both; repeating the sync, or deleting that copy, does not create it again. A and B each installing the same shared preset (same id and content) end with one preset, no `(from …)` copy, and `conflicts_kept` 0. |
| S07-A11 | Property: for random edits on 3 devices and any order, repetition and interruption of syncs, once every device has synced after the last edit all hold equal groups and equal `losers`; `merge(m, m) = m`; `merge(x, y)` and `merge(y, x)` have equal winners, losers and `vv`; every merged `vv` is the entry-wise maximum of its inputs. No kept loser's `(rev, device)` is covered by its winner's own `vv`; no stored or uploaded `vv` has more than 64 entries. |
| S07-A12 | Deleting a sidecar, preset file or original by hand on the remote, or a file on local disk, makes the next run copy it back or leave it; nothing is removed on the other side. |
| S07-A13 | Deleting a user preset on A creates a tombstone; B shows a proposal and keeps the preset until answered; `Delete` removes it on B; `Keep` rewrites it with `rev` = max(local `rev`, tombstone `rev`) + 1 and A gets it back. |
| S07-A14 | After "Remove from cloud" on A, B does not upload that hash again and B's local file and edits are unchanged; after `keep_in_cloud` on either, the object is moved back from trash, or uploaded again by a device that has the file. A device without the deleted preset installed shows no proposal. |
| S07-A15 | `remove_from_cloud_apply` killed after the tombstone and before the move: the next run of any device moves the file to `trash/`. A hash with no local file is skipped with `E_SYNC_LAST_COPY`. A used or unknown plan id returns `E_SYNC_PLAN`. |
| S07-A16 | `empty_trash_apply` deletes only planned paths under `trash/`; an object added to trash after the plan stays; a planned path whose size changed stays; a `removed-` original whose hash exists nowhere else stays (`E_SYNC_LAST_COPY`); a `damaged-` or `part-` object is deleted without a copy check. |
| S07-A17 | A sidecar for a hash unknown locally creates an offline photo with its name; `download_original` writes `<download_dir>/<folder>/<name>`; with a different file already at that path it writes `<stem>-<hash8>.<ext>` and the existing file is byte-identical afterwards; afterwards `query` returns the photo online at that path and `sync::list(CloudOnly)` no longer contains it. A sidecar with `folder` `../../x` or `name` `..` is `E_SYNC_SIDECAR_INVALID`. |
| S07-A18 | A uploads a sidecar and B overwrites it before A lists again: A writes no base, and after one more run of each both hold the same merged state. A uploads `rev` 5 and records its base; B, which never saw it, uploads `rev` 6 with a `vv` that lacks A's entry 5, then `rev` 7: at A's next run this is a conflict and A's `rev` 5 document is a pinned `sync_loser` on both devices after they sync. Two remote objects with one name are merged and one is moved to `trash/`. A then uploads the merged `(7, B)` `{A:5, B:7}`; B, before syncing, commits `(8, B)` `{A:4, B:8}`; at B's next run `(8, B)` wins, no `sync_loser` is written for B's `rev` 7, and `conflicts_kept` is 0. |
| S07-A19 | A run killed after 40 of 100 sidecars resumes with the remaining 60; a run killed after `apply_remote` and before the upload, replayed three times, leaves exactly one `sync_loser` entry; two runs with no change transfer nothing. |
| S07-A20 | Cancel stops after the item in flight; `status` then reports what is left. |
| S07-A21 | With `{"format":2}` on the remote, `run` returns `E_SYNC_NEWER` and writes nothing remote or local. |
| S07-A22 | A sidecar with `"sidecar":2`, or over 1 MiB, is `E_SYNC_SIDECAR_INVALID` and byte-identical on the remote afterwards. A sidecar whose `doc` has `"v":3` syncs and the photo shows S01's "newer rawflow" badge. |
| S07-A23 | Setup writes only `<data_dir>/rclone.conf`; the user's own rclone config has the same hash before and after. The setup screen shows both limit texts. |
| S07-A24 | Each of `E_SYNC_OFFLINE`, `E_SYNC_AUTH`, `E_SYNC_QUOTA`, `E_SYNC_RCLONE`, `E_SYNC_ORIGINAL_MISMATCH`, `E_SYNC_DOWNLOAD`, produced with a fake rclone, leaves the library unchanged and shows its text. |
| S07-A25 | UI settings changed on A appear on B after a sync; changed on both, the higher `(rev, device)` wins whole. |
| S07-A26 | A commit made between `merge` and `apply_remote` makes `apply_remote` return `Stale` and write nothing; after the run the user's commit is the current document or a kept loser, never gone. A second process starting `run` gets `E_SYNC_BUSY`. |
| S07-A27 | A `library.db` copied to a second machine ends with a `device_id` different from the original's: whichever of the two syncs second takes a new id at that run. A library restored from an older backup takes a new `device_id` at its first run. The remote `runs` value never decreases. A copy taken at `{D:5}`: the original edits once and syncs, the copy edits twice before its first run; both edits survive and one is a pinned `sync_loser` on both devices; the copy's re-stamped `edit` group has `device` = the new id and `vv[device] = rev`. |
| S07-A28 | Setting `cancel` while `sync::setup` waits for OAuth returns Ok; no rclone process remains and `sync_remote` is not written. |
| S07-A29 | A holds `(5, A)` with `vv` `{A:5}`, unchanged. B adopts it, uploads `(6, B)` `{A:5, B:6}`, then `(7, B)` `{A:5, B:7}`; A then syncs once: A adopts `(7, B)` with one unpinned `sync` entry, writes no `sync_loser`, its `SyncReport.conflicts_kept` is 0 and its Conflicts list stays empty. A sidecar whose `vv` has 65 entries, or whose `rev` is not its largest `vv` value, is `E_SYNC_SIDECAR_INVALID`. A merge of two 64-entry vectors with 40 different ids stores and uploads exactly 64 entries, keeps the winner's `device` entry at `rev`, and both devices read the result. |

## 6. Non-goals

- OneDrive Business and SharePoint, other providers' sign-in, more than one remote per library, sharing with
  other people, server-side merge, encryption by rawflow (an rclone `crypt` remote chosen by the user works).
- Deleting local originals through sync; syncing thumbnails, the v1 card-workflow tables, or history beyond
  `losers`; browsable folders on the remote. Screens beyond the texts above (S10); the preset format (S06).

## 7. Open questions

| # | Question | Owner | Applied by default |
|---|---|---|---|
| Q1 | Blueprint §3.4 says the sidecar carries a "history tail". | Owner may overturn | Only the `losers` list (up to 10) travels; full history stays per device |
| Q2 | Remote originals are stored by hash, so the cloud folder is not browsable by hand. | Owner may overturn | By hash: set union and renames become trivial |
| Q3 | Edits and presets always sync; originals opt-in per folder (blueprint question 4). | Owner may overturn | As §2.2 |
| Q4 | Blueprint: "no edit is ever lost". Kept for edits and presets; a rating, flag or UI-settings conflict keeps only the winner, and more than 10 edit losers per photo drop the oldest. | Owner may overturn | As §2.6 |
| Q5 | Blueprint: a delete on one device is proposed on the others. Applied to preset deletes; "Remove from cloud" deletes nothing local, so other devices are not asked. | Owner may overturn | As §2.11 |
| Q6 | `rclone check` verifies local ↔ OneDrive by QuickXorHash (assumed). | Spike K4, Phase 1 | Fallback `check --download` (§3.6.5), at the cost of reading each upload back once |
| Q7 | Own Google and Microsoft client IDs work without the 100-user cap or publisher verification (assumed). | Spike K5; the owner creates the apps | The user-remote route works without them |
| Q8 | Which rclone version is bundled, and the minimum accepted. | Orchestrator, Phase 6 | Pinned when Phase 6 starts; an older one gives `E_SYNC_RCLONE` |
