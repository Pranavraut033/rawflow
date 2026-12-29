# S05 — Editing workflow

> Status: draft for owner signature (2026-12-07). Builds on S01 (`EditDoc`, `Library`, history, error codes), which is
> fixed: this sheet refers to it and does not restate or change it. Round 2: all earlier open questions are decided.

## 1. Purpose

Fix how an edit moves from a control to the library and back: when a gesture commits, undo and redo, reset, copy and
paste with a picker, apply to several photos, auto, before/after, and the history list. Pixel maths is S02; scanning,
selection and hashing are S04; merge and sidecars are S07; keyboard map and layout are S10. All logic is a core
function that the CLI and the app call; the UI holds view state only (engineering rules §3.1, §2.2).

## 2. Behaviour

1. **Preview versus commit.** While a control is dragged the app renders from an in-memory document and writes
   nothing. One gesture is one `Library::commit` (§3.1). A gesture that ends on the value it started from commits
   nothing (S01 §2.10: equal document → false). **Flush rule:** a pending nudge, a typed value not yet committed, or a
   drag in flight is committed to its own photo before any undo, redo, change of active photo, batch, or quit.
   (`S05-A1`–`S05-A5`, `S05-A46`)
2. **Undo and redo.** Cmd+Z and Shift+Cmd+Z call `Library::undo` and `redo` on the active photo (S01 §2.10). Rating and
   flag changes are not undone by them (S01 §2.2). At either end nothing is written and the help line says "Nothing
   to undo" or "Nothing to redo". (`S05-A6`, `S05-A7`)
3. **Reset a field.** Double-click on a control sets that field to its S01 default (an absent field) in one commit,
   origin `edit`. On a field already at default nothing is written. (`S05-A8`)
4. **Reset a group.** "Reset" on a header calls `edit::reset_group(&EditDoc, Group) -> EditDoc` (pure) and commits the
   result in one commit, origin `edit`; other fields stay. Light resets `light` and `normalize.subject_lift`, which is a
   Light control but is pasted with `normalize` (§3.2); Colour resets `wb` and `colour`; Detail, Effects, Geometry, Optics
   reset their own group. `preset` and the rest of `normalize` are reset only by "Reset all".
   In a panel where White balance has a section of its own (the Mac app, S10 §2.2) the header calls `edit::reset_section`
   instead: the same, but Colour keeps `wb`, which its own header resets, and that one keeps `normalize.auto_wb`: Auto set
   it, and no control there could bring it back. (`S05-A9`, `S05-A37`)
5. **Reset all** calls `Library::reset` (S01 §3.5). (`S05-A10`)
6. **Copy** (Cmd+C) stores a copy of the active photo's `EditDoc` in the app clipboard: memory only, not the system
   clipboard, lost on quit. Later edits to the source do not change it. Copy from a photo whose document is newer or
   unreadable is refused (`E_DOC_NEWER` / `E_DOC_PARSE`); the clipboard is unchanged. Copy reads the document through
   the existing `library_state` / `EditDoc::parse` path, and the UI shows the error that path returns. Paste with nothing
   copied is a UI state: no core call, help line "Nothing copied yet". (`S05-A16`, `S05-A17`, `S05-A38`)
7. **Paste** (Cmd+V) pastes the groups last chosen; the first time, the groups marked "yes" in §3.2. Shift+Cmd+V opens
   the picker: one checkbox per group, defaults from §3.2. With no group ticked the Paste button is disabled. The
   choice is the UI setting `paste_groups` (list of group ids), stored in the UI settings object `settings/ui.json`
   that S07 syncs. (`S05-A13`, `S05-A15`)
8. **Paste function.** `workflow::paste(target, source, groups)` (§3.3) replaces, for each chosen group, every field of the group
   in the target by the source's value; an absent source field makes the target field absent. Fields of other groups
   are untouched. (`S05-A11`, `S05-A12`, `S05-A14`)
9. **Paste to the active photo** is one `commit`, origin `paste`. **Paste to several selected photos** and **Apply to
   selected** (the active photo's document pasted to the rest of the selection, through the same picker) call
   `workflow::paste_batch(source, groups, targets, progress, cancel)`, which resolves keys, reads the targets and calls
   `commit_batch`. Paste to several photos passes the clipboard document as `source`; Apply to selected passes the
   active photo's current document.
   A single photo that cannot be committed returns its error: paste onto a newer document gives `E_DOC_NEWER`; a
   pending file that cannot be hashed gives `E_FILE_UNREADABLE` (S04). (`S05-A18`, `S05-A19`, `S05-A50`, `S05-A56`,
   `S05-A57`)
10. **Batch.** (An item whose document equals the current one is `unchanged`; with origin `auto` or `preset` its look source and reason are still stored, and `undo_batch` has nothing to undo for it. A single-photo paste reads its target inside the writing transaction.) Entry points take item keys (S04: `ItemKey`, `Hash(hex)` or `Pending(path)`). `workflow::resolve_keys`
    removes duplicates (keeps the first) and calls `Library::ensure_hashed` (S04) for pending ones before the
    transaction; a file that cannot be hashed is skipped with `E_FILE_UNREADABLE` (S04). `commit_batch` is one
    transaction. A photo whose stored document is newer (`E_DOC_NEWER`) or unreadable (`E_DOC_PARSE`) is skipped and
    reported; the rest are committed. An item whose photo's cursor differs from `expect_cursor` is skipped with
    `E_BATCH_STALE`. A photo whose new document equals its current one is `unchanged`. Each changed photo raises
    `rev_edit` by 1 (S01 §2.12). A hash twice, 0 items or over 5,000 items: `E_ARG`; any item whose document fails
    `validate`: the whole batch fails with that error; nothing written in either case. The user sees "Pasted to 37
    photos. 2 skipped — show details." with an "Undo" action. (`S05-A19`–`S05-A22`, `S05-A39`, `S05-A40`,
    `S05-A47`–`S05-A49`)
11. **Undo the batch.** `Library::undo_batch(&[(Hash, u64)])` takes the `changed` pairs (hash, the `seq` the batch
    wrote). In one transaction it undoes each photo whose cursor is still that `seq`; any other is skipped with
    `E_BATCH_STALE`, or with `E_DOC_NEWER` / `E_DOC_PARSE` when the document became newer or unreadable. Each undone
    photo's `rev_edit` rises by 1. A redo tail removed by the batch's commit is not brought back. The pairs of the last
    batch are view state, kept for the session; the app clears them after an undo, so the action cannot be used
    twice. (`S05-A23`, `S05-A53`–`S05-A55`)
12. **Apply a preset to several photos.** `workflow::apply_preset_batch(preset_id, targets, progress, cancel)` first checks that the
    preset is installed (else `E_PRESET_MISSING`, nothing written to any photo), then sets `preset` to the chosen
    `id@version` and `strength` to 1.0 on each photo, leaves ops untouched, origin `preset`, reason "<preset name> —
    chosen by you", through `commit_batch`. Paste and apply-preset read the targets inside the transaction that
    writes them. The user sees "Applied <preset name> to N photos. K skipped — show details." (`S05-A24`)
13. **Auto.** On the active photo the Auto button runs the existing core auto-look and commits with origin `auto` and
    the reason string the core returns; the reason is shown in the help line. On a selection,
    `workflow::auto_batch(targets, progress, cancel)` runs the auto-look per photo outside the transaction (it decodes
    pixels), sets `preset`, `strength` and `normalize`, leaves the photo's ops untouched, and builds each `BatchItem`
    with its own reason and `expect_cursor` (the cursor when it was computed), then calls `commit_batch`. A photo that
    cannot be decoded (S02: `E_DECODE_UNSUPPORTED`, `E_DECODE_CORRUPT`, `E_RENDER_IO`) is `skipped` with that code. A cancel
    before the commit writes nothing. The user sees "Auto applied to N photos. K skipped — show details."
    (`S05-A25`, `S05-A41`, `S05-A51`, `S05-A52`)
14. **Before / after.** "Before" is `edit::before_doc(&EditDoc) -> EditDoc` (pure): the implicit document (S01 §2.4)
    with the current document's `geometry` and `optics` ops kept, so both frames line up. For a newer or unreadable
    document it is the implicit document with no geometry kept (`S05-A42`). Hold `\` to show before; a toggle shows a vertical split with a draggable
    divider. Before/after never commits. (`S05-A26`, `S05-A27`)
15. **History list.** (Changed by S15 §3.7 for the Mac app: `library_history_rows` gives the finished rows and a click is
    `library_history_go`, which adds no entry. The rest of this item is the Tauri app until it catches up.) Entries of the active photo, newest first (by `seq`): label from `edit::origin_label` (§3.4),
    time in the system locale's short date and time, a marker on the cursor entry. Clicking an entry calls
    `Library::restore(hash, seq)` (S01 §3.5, which also states that a document equal to the current one writes
    nothing, and that an `unreadable` entry gives `E_DOC_PARSE`). The UI also disables the button of an `unreadable`
    entry, with the tooltip "This edit could not be read, so it cannot be restored." The list is
    `Library::history(hash)` (§3.3). (`S05-A28`–`S05-A30`, `S05-A43`–`S05-A45`)
16. **Photos that cannot be edited** (`S05-A31`–`S05-A35`):

| State | What works | What the user sees |
|---|---|---|
| Newer document (`E_DOC_NEWER`) | rating, flag | controls disabled; S01's badge text |
| Unreadable (`E_DOC_PARSE`) | rating, flag, "Reset" | controls disabled until "Reset"; S01 §4 text |
| Preset missing (`E_PRESET_MISSING`) | all controls | S01's banner; export refused (S01) |
| Offline (S01 §2.11) | controls, undo, history | document edits work; preview shows the last thumbnail with an "Offline" badge |
| Pending (not yet hashed, S04) | controls | the first commit hashes the photo first, then commits |

17. **CLI** (thin wrappers, JSON out, one core call each): `edit paste --from <id> --groups a,b <ids…>`, `edit undo <id>`,
    `edit redo <id>`, `edit history <id>`, `edit restore <id> <seq>`. `edit set`, `edit reset`, `look set`, `look auto`
    keep their arguments. A group name outside §3.2 gives `E_ARG`. (`S05-A36`)
18. **Versions** (owner-approved wireframe, 2026-12-23). A photo holds up to 5 named versions of its edit. Exactly one is
    open: it is the photo's edit as in S01 (`state.doc_json`), the one the thumbnail, export, copy, paste, batch, auto,
    reset and sync use. The others are stored beside it in `versions` (S01 §3.4), in slot order, which is the tab order.
    A photo that was never versioned has no rows and lists one implicit open "Version 1".
    - `version_add` copies the open edit into a new version and opens it; `version_duplicate` does the same with any
      version's edit. `version_switch` opens another one. Each is one history step (origin `version`, label = the
      version's name), written also when the two edits are equal. `version_copy_from` replaces the open edit with another
      version's in one step, origin `paste`. `version_rename` writes no history.
    - **Undo rule.** Every unpinned history entry carries the slot that was open when it was written. Undo, redo and
      `undo_batch` open the slot of the entry they land on. They change only the version they stop in: a version that is
      not open always holds its newest step, also when undo went back through it.
      A new step after an undo removes the open version's undone steps only. When edits of other versions are among the
      undone steps, those stay in the history, followed by a `version` entry that opens the current version again, then
      the new step; so no version loses work, and undoing the new step gives the document it was made on. (`S05-A70`)
      Undoing an add or a duplicate leaves the new version in place. `restore` copies an old edit into the **open** version,
      as any edit does, and never opens another one, so undoing it is exact.
    - `version_delete` also removes the version's unpinned history entries, so undo never lands on the edit of a version
      that is gone: **a delete cannot be undone**. Pinned entries stay. Deleting the open version first opens the next tab
      (the previous one when it was the last). The last version is refused.
    - Names are trimmed, 1 to 40 characters without control characters, unique per photo ignoring case; the default is
      "Version N" with the lowest free N.
    - `look_source` and `reason` (S01) stay per photo, not per version. `preset_usage` counts the open edit only.
    - **Versions other than the open one are local**: they are not synced (S07) in this build.
    (`S05-A60`–`S05-A70`; export of every version: S08 item 21)
19. **Masks** (the `local` op, S01 §3.2.1). Every change is one `LocalOp` through `edit::local_edit`, which is pure: it
    returns the new document, the mask and shape to select, and how many masks, shapes, strokes and points still fit; or
    an error, and the document stays as it was. Front ends never write the op themselves.
    - **A new mask** comes from `Engine::local_new` (S03 §2.28): People, Sky, Linear or Radial, with every slider at 0. No
      build has a sky model yet, so Sky adds the Linear mask with a brightness range. A brush mask starts with its
      first stroke. Removing a mask selects the one in its place, else the last one, else none.
    - **Strokes.** The core thins a stroke to the points that keep its line within an eighth of the brush radius. Erasing
      means the area as it is shown, whatever the mask is made of. A mask that is one brush keeps painted and erased
      strokes in it. Any other mask gets at its end one brush that adds and one that cuts out: erasing paints on the
      second, and painting also erases there, so going back and forth never needs more shapes. With `invert` on, paint
      and erase swap. `undo_stroke` takes back the newest of these steps; a mask with nothing left goes too.
    - **Lasso** (S15 §3.6). `add_loop` keeps the drawn line to within 0.0005 of the width and closes it. Adding and cutting mean the area
      as it is shown. A mask that is one lasso keeps every loop in it; on any other mask a loop joins the lasso at the end that does the same,
      else it is a new shape. `undo_stroke` does not take loops back: the history does. A line that goes round nothing is `E_ARG`. (`S15-E20`)
    - **Shapes.** `set_shape` keeps a dragged gradient or ellipse within what S01 can store. The only shape of a mask,
      and one that the next shape is cut out of, cannot be removed alone.
    - A front end commits once per stroke or drag, not per pointer move. Masks are not pasted by default; the picker
      names the group "Masks". (`S05-A71`–`S05-A76`)

## 3. Data and API contract

### 3.1 When a gesture commits

| Gesture | Commit happens | Origin |
|---|---|---|
| Drag of a slider, curve point, crop handle | on pointer release | `edit` |
| Arrow-key nudge | 600 ms after the last key press (each press restarts the 600 ms) | `edit` |
| Typed value | on Enter or on blur, whichever comes first | `edit` |
| Toggle, crop confirm | at once | `edit` |
| Preset click on one photo | at once | `preset` |
| Double-click reset, group reset | at once | `edit` |
| Paste, apply to selected, apply preset | at once | `paste`, `paste`, `preset` |
| Auto | at once | `auto` |

### 3.2 Groups (ids are fixed; field names are S01 §3.1–3.2)

| Group id | Fields | Pasted by default |
|---|---|---|
| `preset` | `preset`, `strength` | yes |
| `light` | `basic.exposure_ev`, `contrast`, `skew`, `highlights`, `shadows`, `whites`, `blacks`; all of `curve` | yes |
| `wb` | `basic.temp`, `tint`, `wb_preset`, `wb_pick`; `normalize.auto_wb` | yes |
| `colour` | `basic.saturation`, `vibrance`, `hsl`, `split_tone`, `monochrome` | yes |
| `detail` | all of `detail` | yes |
| `effects` | all of `effects` | yes |
| `geometry` | all of `geometry` | no |
| `optics` | all of `optics` | no |
| `retouch` | all of `retouch` | no |
| `local` | all of `local` (S01 §3.2.1) | no |
| `normalize` | `normalize.exposure_target_ev`, `normalize.subject_lift` | no |

`Group` is an enum of these eleven ids. Every field of S01 §3.1–3.2 is in exactly one group.

### 3.3 Functions

| Function | Result |
|---|---|
| `workflow::paste(target: &EditDoc, source: &EditDoc, groups: &[Group]) -> EditDoc` | pure; no I/O; the result passes `EditDoc::validate` when both inputs do; `groups` empty → `target` unchanged |
| `Library::commit_batch(items: &[BatchItem], origin) -> Result<BatchReport, EditError>` | one transaction; 1..5000 items, each hash once; `origin` and each item's `reason` act as in `Library::commit` (S01 §3.5) |
| `Library::versions(hash) -> Result<PhotoVersions, EditError>` | `PhotoVersions { open: u32, versions: Vec<PhotoVersion { slot: u32, name: String }> }`, in tab order |
| `Library::version_add(hash, name: Option<&str>)`, `version_duplicate(hash, slot)`, `version_rename(hash, slot, name)` `-> Result<(), EditError>` | item 18; one transaction each |
| `Library::version_switch(hash, slot)`, `version_copy_from(hash, slot)`, `version_delete(hash, slot)` `-> Result<bool, EditError>` | item 18; `true` = a history step was written, so the photo's edit must be read again |
| `Library::undo_batch(done: &[(Hash, u64)]) -> Result<BatchReport, EditError>` | one transaction; 1..5000 pairs; `changed` = (hash, the `seq` now at the cursor); `unchanged` always empty; `skipped` codes `E_BATCH_STALE`, `E_DOC_NEWER`, `E_DOC_PARSE` |
| `workflow::paste_batch(source: &EditDoc, groups: &[Group], targets: &[ItemKey], progress, cancel)`, `workflow::apply_preset_batch(preset_id: &str, targets: &[ItemKey], progress, cancel)`, `workflow::auto_batch(targets: &[ItemKey], progress, cancel)` | each `-> Result<BatchReport, EditError>`; resolve keys, read targets, build items, call `commit_batch`; cancel is checked only until `commit_batch` starts; a cancel before it returns with no photo changed; §2.9, §2.12, §2.13 |
| `workflow::resolve_keys(&[ItemKey], progress, cancel) -> (Vec<Hash>, Vec<(ItemKey, code)>)` | removes duplicates (keeps the first; a `Pending` key that hashes to a hash already in the list collapses onto it); hashes pending keys through `Library::ensure_hashed` (S04) before the transaction, reporting one step per pending key hashed; the second list holds `E_FILE_UNREADABLE` skips; any other hashing error ends the batch |
| `Library::history(hash) -> Result<Vec<HistoryEntry>, EditError>` | newest first |
| `edit::reset_group(&EditDoc, Group) -> EditDoc`, `edit::reset_section(&EditDoc, Group) -> EditDoc`, `edit::before_doc(&EditDoc) -> EditDoc` | pure; the result passes `validate`; `reset_group` leaves `Preset` and `Normalize` as they are (only "Reset all" resets them); `reset_section` differs for Colour and White balance only (§2.4) |
| `edit::local_edit(&EditDoc, LocalOp) -> Result<LocalEdit, EditError>` | pure; item 19. `LocalOp` (tag `kind`): `read`, `add_mask`, `remove_mask`, `duplicate_mask`, `add_part`, `remove_part`, `set_shape`, `add_stroke`, `undo_stroke`, `set_slider`, `reset_sliders`, `set_range`, `set_amount`, `set_invert`, `set_off`, `clear`. `LocalEdit { doc, mask: Option<usize>, part: Option<usize>, room: LocalRoom { masks, parts, strokes, points } }`; `parts` is of the selected mask, 0 with none |
| `edit::edited_sections(&EditDoc) -> Vec<String>` | pure; the panel section ids whose `reset_section` would change the canonical document |
| `workflow::auto_one(&Library, hash) -> Result<AutoDoc, AutoError>` | the auto look for one photo, not saved (command `workflow_auto`, S09); `AutoError` is `EditError` or S02 `RenderError`, the codes `auto_batch` skips with |
| `edit::origin_label(origin, label: Option<&str>, preset_name: Option<&str>, device_name: Option<&str>) -> String` | pure; §3.4 |
| `Library::restore`, `undo`, `redo`, `reset`, `commit` | S01 §3.5, unchanged |

| Type | Field | Type | Range | Default |
|---|---|---|---|---|
| `BatchItem` | `hash` | `Hash` | a hash | required |
| | `doc` | `EditDoc` | valid | required |
| | `reason` | `Option<String>` | as `Library::commit` | `None` |
| | `expect_cursor` | `Option<u64>` | the `seq` current when `doc` was computed (`Some(0)` = the photo has no history yet); `None` = not checked | `None` |
| `HistoryEntry` | `seq` | u64 | ≥ 1 | required |
| | `origin`, `device`, `created_at` | S01 §3.4 values; `String`; UTC ISO 8601 | as S01 | required |
| | `label` | `Option<String>` | 1–80 chars | `None` |
| | `rev` | `Option<u64>` | ≥ 0 | `None` |
| | `pinned`, `is_cursor`, `readable` | bool | `readable` false only for `unreadable` | false, false, true |
| `BatchReport` | `changed` | `Vec<(Hash, u64)>` | hash, the history `seq` the batch wrote; each hash once | empty |
| | `unchanged` | `Vec<Hash>` | each hash once | empty |
| | `skipped` | `Vec<(ItemKey, code)>` | a hashed photo as `Hash(hex)`; `code` is a stable code (S01 §4 or §4 below) | empty |
| | `cancelled` | bool | true when the cancel flag stopped the batch before its commit | false |
| View state | `divider` | f64 | 0..1 | 0.5 |
| View state | `last_batch` | `Vec<(Hash, u64)>` | session only | empty |
| App clipboard | `doc` | `Option<EditDoc>` | memory only | `None` |
| `ClipboardEntry` (local clipboard history) | `source` | `Option<String>` | BLAKE3 hash of the photo the edit was copied from, ≤ 128 chars; the picker shows that photo's thumbnail beside the entry. Copying the same document from another photo replaces it | `None` (entries stored before the field existed) |
| UI setting | `paste_groups` | `Vec<Group>` | any subset of `Group` | the six "yes" groups |

Every hash in `items`, and every key in the targets of a `workflow` batch, appears in exactly one of `changed`, `unchanged`, `skipped`. An unknown hash is `skipped` with
`E_PHOTO_UNKNOWN`.

### 3.4 History labels (`edit::origin_label`; `<name>` is `preset_name` or the shoot name in `label`; `<device>` is the device name in `label` for both `sync` and `sync_loser`, else `device_name`)

| Origin | Label | Origin | Label |
|---|---|---|---|
| `initial` | "Original" | `migrate` | "Imported from v1" |
| `edit` | "Edit" | `migrate_other` | "From shoot <name>" |
| `preset` | "Preset: <name>" | `snapshot` | its label; with no label "Snapshot" |
| `paste` | "Paste"; "Pasted from <photo>" when `label` has it | `sync` | "Synced from <device>" |
| | | `sync_loser` | "From <device>" |
| `auto` | "Auto" | `unreadable` | "Unreadable edit" |
| `reset` | "Reset" | `restore` | "Restored" |
| `version` | "Version: <name>" (the name at that time, in `label`) | | |

## 4. Failure modes

Codes are S01 §4 unless marked new or S04. "Help line" is the one-line status area of the app.

| Code | When | The user sees | State left |
|---|---|---|---|
| Paste with nothing copied (UI, not a code) | paste with nothing copied | help line "Nothing copied yet" | nothing written; no core call |
| `E_DOC_NEWER` | commit, undo, redo, reset, restore on, or copy from, a newer photo; in a batch | S01's badge text; copy: help line "This photo's edit cannot be copied."; batch: "K skipped — show details" | document bytes kept; clipboard unchanged; others in the batch committed |
| `E_DOC_PARSE` | commit, undo, redo, copy on an unreadable photo; `restore` of an `unreadable` entry; in a batch | S01 §4 text; copy: as above; restore: the tooltip of §2.15 | stored bytes untouched until "Reset"; clipboard unchanged; others committed |
| `E_BATCH_STALE` (new) | `undo_batch`: the photo's cursor is no longer the `seq` the batch wrote; `commit_batch`: cursor differs from `expect_cursor` | "Changed since; not undone." (in "show details") | that photo untouched; others processed |
| `E_VERSION_LIMIT` (new) | `version_add` or `version_duplicate` on a photo with 5 versions | "A photo can have 5 versions. Delete one to add another." | nothing written |
| `E_MASK_LIMIT` (new) | a `LocalOp` would pass a limit of S01 §3.2.1 | "A photo can have 8 masks. Delete one to add another."; "A mask can have 6 shapes. Remove one to add another."; "This photo has no room for more brush strokes and lasso lines. Undo some or delete a mask." | nothing changed |
| `E_VERSION_LAST` (new) | `version_delete` of a photo's only version | "This is the photo's only version; it cannot be deleted." | nothing written |
| `E_ARG` (`slot`, `name`) | a slot the photo does not have; an empty, too long or taken version name | "`<name>`: `<why>`." | nothing written |
| `E_FILE_UNREADABLE` (S04) | a pending file cannot be hashed: in a batch; on a single commit or paste | in a batch "show details"; single: S04's text | batch: item skipped, others committed; single: nothing written |
| `E_DECODE_UNSUPPORTED`, `E_DECODE_CORRUPT`, `E_RENDER_IO` (S02) | `auto_batch` cannot decode a photo for its auto-look | in "show details" with S02's text | that photo `skipped` with the code; others committed |
| `E_DOC_INVALID`, `E_DOC_RANGE` | an item of `commit_batch` fails `validate` | S01 §4 text | whole batch fails; nothing written |
| `E_PRESET_MISSING` | apply preset with a preset that is not installed | S01's text for the ref | nothing written to any photo |
| `E_ARG` | batch of 0 or over 5,000 items; a hash twice in `commit_batch`; unknown group name (CLI) | "`<name>`: `<why>`." | nothing written |
| `E_PHOTO_UNKNOWN` | a hash in a batch is not in `photos` | in "show details" | that hash `skipped`; others committed |
| `E_HISTORY_UNKNOWN` | restore of a `seq` removed since the list was drawn | "That history entry no longer exists." | nothing written; list is re-read |
| `E_LIBRARY_BUSY`, `E_LIBRARY_IO` | S01 §4 | S01 §4 text | no partial write; a killed batch changes no photo |
| undo/redo at an end (not an error) | `undo` or `redo` returns false | help line "Nothing to undo" / "Nothing to redo" | nothing written |

## 5. Acceptance cases

| Id | Case |
|---|---|
| S05-A1 | A drag of `basic.contrast` from 0 to 30 through 40 move events and a release: no row is written before the release; after it exactly one history entry (origin `edit`) is added and `rev_edit` rose by 1. |
| S05-A2 | A drag of `basic.contrast` from 10 to 40 and back to 10 before release: `commit` returns false, no history entry, `rev_edit` unchanged. |
| S05-A3 | Three arrow presses on `basic.exposure_ev` 200 ms apart, then 600 ms of quiet: one commit; a second press 500 ms after the first one is not a separate commit. |
| S05-A4 | A typed `0.5` in `basic.exposure_ev` commits once on Enter; the blur that follows commits nothing. A typed value equal to the current one commits nothing. |
| S05-A5 | A toggle of `basic.monochrome`, a preset click and a crop confirm each add one entry at once; each cancelled crop adds none. |
| S05-A6 | Three commits, `set_rating(4)`, two undos, one redo: the document is the second commit, the rating is still 4, `rev_rating` did not move on undo. |
| S05-A7 | `undo` on a photo with no history and `redo` at the newest entry return false, write nothing, and show "Nothing to undo" / "Nothing to redo". |
| S05-A8 | Double-click on `basic.contrast` (25): the field is absent after one commit, origin `edit`; a second double-click commits nothing. |
| S05-A9 | Photo with `exposure_ev` 1, `contrast` 20, a 3-point `curve.luma`, `normalize.subject_lift` 0.4 and `detail.clarity` 10: "Reset" on Light leaves only `detail.clarity`, in one history entry. Pasting `light` alone onto that photo keeps its `subject_lift`. |
| S05-A10 | "Reset all" on an edited photo gives the implicit document, origin `reset`; on an unedited photo it returns false and writes nothing. |
| S05-A11 | For each of the eleven groups: source has every field of the group at a non-default value, target has other values; `paste(target, source, [g])` gives the target all of the source's values for `g`. |
| S05-A12 | For each of the eleven groups: `paste(target, source, [every other group])` leaves every field of that group exactly as in the target. |
| S05-A13 | The first Cmd+V pastes `preset, light, wb, colour, detail, effects`; target `geometry`, `optics`, `normalize.exposure_target_ev` and `normalize.subject_lift` are unchanged; `normalize.auto_wb` takes the source's value (`wb` group). |
| S05-A14 | Source has no `basic.contrast`, target has 30: `paste(target, source, [light])` removes `basic.contrast` from the target; a source with no `geometry` and groups `[geometry]` removes the target's crop. |
| S05-A15 | The picker with only `light` ticked, then Cmd+V on another photo pastes `light` only; after the app restarts Cmd+V still pastes `light` only. |
| S05-A16 | Cmd+V with nothing copied makes no core call, shows "Nothing copied yet" and writes nothing. |
| S05-A17 | Copy a photo, then set its `basic.contrast` to 50: pasting gives the target the contrast the source had at copy time. Copy, edit the source, then paste to 2 selected photos: both get the copy-time value. |
| S05-A18 | Paste onto the active photo adds one entry with origin `paste`; pasting a document equal to its own adds none. |
| S05-A19 | `commit_batch` of 3 photos, one already equal: `changed` has 2 `(hash, seq)` pairs, `unchanged` 1, `skipped` none, origin `paste`; `rev_edit` rose by 1 on the 2 changed only. |
| S05-A20 | A batch of 5 photos where one holds `{"v":4,"ops":[{"future":{}}]}` and one holds `not json`: 3 changed, `skipped` has `E_DOC_NEWER` and `E_DOC_PARSE` for those two, their stored bytes are unchanged, the user sees "Pasted to 3 photos. 2 skipped — show details." |
| S05-A21 | `commit_batch` of 5,000 items succeeds; of 5,001 returns `E_ARG` and no photo changes. |
| S05-A22 | A `commit_batch` of 50 photos killed at failpoint `commit_batch.mid` (mechanism: S11) leaves every photo's document, cursor and revision as before. |
| S05-A23 | Batch to 4 photos, then photo 3 edited again, then `undo_batch` of the 4 `changed` pairs: photos 1, 2, 4 return to their previous documents; photo 3 is in `skipped` with `E_BATCH_STALE` ("Changed since; not undone.") and keeps its newer edit. |
| S05-A24 | `apply_preset_batch("moody@1.0.0", 3 photos with ops set)`: each has `preset` `moody@1.0.0`, `strength` 1.0, ops unchanged, origin `preset`, `look_source` `manual`, reason "Moody — chosen by you"; with `ghost@1.0.0` (not installed) it returns `E_PRESET_MISSING` and changes none. |
| S05-A25 | Auto on one photo commits origin `auto`, `look_source` `auto`, stores the reason the core returns, and that text is in the help line. |
| S05-A26 | Document with `geometry.crop` [0.1,0.1,0.5,0.5], `geometry.rotate` 90, `optics.distortion` false and `basic.exposure_ev` 1: the before document has that crop, rotate and distortion, no `basic` op, and renders at the same size; no history entry, `rev_edit` unchanged. |
| S05-A27 | The divider starts at 0.5, is limited to 0..1 (drag to 1.4 gives 1.0), and moving it writes nothing. |
| S05-A28 | A photo with entries `initial`, `edit`, `preset` (moody), `paste`, `auto`, `reset` lists, newest first: "Reset", "Auto", "Paste", "Preset: Moody", "Edit", "Original", with `is_cursor` true on the cursor entry only, `readable` true on all; a pinned `unreadable` entry has `readable` false and label "Unreadable edit". |
| S05-A29 | Click on the entry with seq 2 (three entries exist): a new entry with origin `restore` is appended, equals seq 2's document, the cursor is on it, the list shows "Restored" first. |
| S05-A30 | An `unreadable` entry has its restore button disabled with the tooltip "This edit could not be read, so it cannot be restored."; a `restore` of a seq removed meanwhile returns `E_HISTORY_UNKNOWN` and the list is re-read. |
| S05-A31 | A photo with a newer document: controls disabled, `commit` and `undo` return `E_DOC_NEWER`, `set_rating` works. |
| S05-A32 | A photo with `not json`: controls disabled, `commit` returns `E_DOC_PARSE`; after "Reset" controls work and a pinned `unreadable` entry exists. |
| S05-A33 | A photo whose preset is not installed: a `basic.contrast` commit succeeds and the banner shows. |
| S05-A34 | An offline photo (every path deleted): a commit succeeds, no row is deleted, the preview shows the last thumbnail with the "Offline" badge. |
| S05-A35 | A pending photo: its first commit hashes it, then writes one history entry under that hash. |
| S05-A36 | `edit paste --from a --groups light,wb b c` gives the JSON of the same `BatchReport` as the core call; `--groups lite` gives `E_ARG` and writes nothing; `edit undo`, `redo`, `history`, `restore` return the core results as JSON. |
| S05-A37 | "Reset" on Colour with `temp` 10, `saturation` 20, `exposure_ev` 1 and `preset` `moody@1.0.0` and `normalize.auto_wb` `full` removes `temp`, `saturation` and `auto_wb` only, in one entry; "Reset" on Light leaves `temp`; `preset` stays until "Reset all". With `reset_section` (White balance in its own section) Colour removes `saturation` only, and White balance `temp` only: `auto_wb` stays. |
| S05-A38 | Copy from a photo with a newer document returns `E_DOC_NEWER`, from one holding `not json` returns `E_DOC_PARSE`; both show "This photo's edit cannot be copied." and the clipboard keeps its earlier document. |
| S05-A39 | `commit_batch` with 0 items returns `E_ARG` and writes nothing; the picker's Paste button is disabled while no group is ticked. |
| S05-A40 | A selection of 2 hashed photos and 1 pending file: `resolve_keys` hashes the pending one first and the batch changes all 3; a pending file that cannot be read is `skipped` with `E_FILE_UNREADABLE` and the other two are committed. |
| S05-A41 | Auto on a selection of 3 photos: each photo stores its own reason, `look_source` `auto`; the user sees "Auto applied to 3 photos. 0 skipped — show details." |
| S05-A42 | `before_doc` of a newer or unreadable document is the implicit document with no `geometry` kept; of a valid document it keeps its `geometry` and `optics` ops only (A26). |
| S05-A43 | `restore` of the entry the cursor is on writes nothing and adds no entry (S01). |
| S05-A44 | `restore` of the seq of a pinned `unreadable` entry returns `E_DOC_PARSE` and writes nothing (S01). |
| S05-A45 | With locale `en_GB`, an entry created at 2026-12-07 14:05 local time shows "07/12/2026, 14:05". |
| S05-A46 | Typed `0.5` in `basic.exposure_ev` of photo P, not yet committed, then click on photo Q: P holds 0.5 with one entry, Q is unchanged. A nudge pending at Cmd+Z is committed first, then undone: P is back to its earlier document. |
| S05-A47 | `commit_batch` with the same hash in two items returns `E_ARG`, no photo changes; `resolve_keys` of `[Hash(a), Pending(p), Hash(a)]` returns `a` once. |
| S05-A48 | `commit_batch` of 3 items where the second has `basic.contrast` 150 returns `E_DOC_RANGE`, no photo changes. |
| S05-A49 | `commit_batch` of 3 items, the second with `expect_cursor` Some(5) while that photo's cursor is 6: it is `skipped` with `E_BATCH_STALE`, the other two are changed; `expect_cursor` None skips no check. |
| S05-A50 | `paste_batch(a's document, [light], [b, c, d])`: each target equals `paste(target, a's document, [light])`, origin `paste`; with `a` also in the targets, `a` is `unchanged`. |
| S05-A51 | `auto_batch` on 3 photos with ops set: each has `preset`, `strength`, `normalize` from the auto-look, its ops unchanged, origin `auto`, its own reason; a photo edited by another commit while the others are computed is `skipped` with `E_BATCH_STALE`. |
| S05-A52 | `auto_batch` cancelled before the commit returns with no photo changed. |
| S05-A53 | After a batch to 3 photos, `undo_batch` returns `changed` as (hash, seq now at the cursor) for 3 photos, `unchanged` empty, and `rev_edit` of each rose by 1; the app's last-batch list is then empty. |
| S05-A54 | `undo_batch` where one photo's document is replaced by `{"v":4,"ops":[]}` and another's by `not json` after the batch: skipped with `E_DOC_NEWER` and `E_DOC_PARSE`; a third photo is undone. |
| S05-A55 | A photo with commits c1, c2, one undo (cursor c1, redo tail c2), then a batch, then `undo_batch`: the cursor is on c1, `redo` moves to the batch entry, a second `redo` returns false (c2 is gone). |
| S05-A56 | A single commit on a pending file that cannot be hashed returns `E_FILE_UNREADABLE`; no `photos` or history row is written. |
| S05-A57 | Paste (one target) onto a photo whose document is `{"v":4,"ops":[]}` returns `E_DOC_NEWER`; its bytes are unchanged. |
| S05-A58 | `origin_label(sync, None, None, Some("Studio Mac"))` is "Synced from Studio Mac"; `origin_label(snapshot, None, None, None)` is "Snapshot"; `snapshot` with label "Pre-crop" is "Pre-crop". |
| S05-A59 | An `undo_batch` of 50 photos killed at failpoint `undo_batch.mid` (S11) leaves every photo's cursor and `rev_edit` as before. |
| S05-A60 | A never-versioned photo lists one open "Version 1", its `Item.versions` is absent and no `versions` row exists, also after a switch to slot 1 (false) or to slot 2 (`E_ARG`). |
| S05-A61 | `version_add("  B&W ")` on contrast 10 opens slot 2 "B&W" with contrast 10; after contrast 20, switching to 1 gives 10 in one history entry "Version: Version 1", switching to 2 gives 20. |
| S05-A62 | Edits and switches across two versions: every undo and redo gives the document **and** the open slot of its entry, on a photo without earlier history too; an edit after undoing a switch belongs to the version undo opened; `restore` changes the open version only; `undo_batch` of an `add` entry moves the marker. |
| S05-A63 | Empty, 41-character, multi-line and taken names (any case) give `E_ARG`; a version may keep its own name in another case; the default is the lowest free number. |
| S05-A64 | A sixth version gives `E_VERSION_LIMIT`; deleting the last gives `E_VERSION_LAST` and writes nothing; deleting the open one opens its neighbour; after deletes, undo and redo stay in versions that exist. |
| S05-A65 | `version_copy_from` writes one entry, origin `paste`, undo returns the old edit; from an equal version or itself it returns false. |
| S05-A66 | A library written before `versions`, `history.slot` and `exports.slot` opens with its history and exports, takes a version, and opens again. |
| S05-A67 | `remove_folder` keeps the versions, as it keeps the edit (S04-A18). |
| S05-A68 | The `library_version_*` commands answer the new list, and the photo's state only when its edit changed or another version opened; each sends `library_changed`. |
| S05-A69 | `rawflow versions list\|add\|switch\|rename\|duplicate\|copy-from\|delete` print the list; `export --every-version --plan` has an item per version. |
| S05-A70 | v1 at 10 then 11, v2 added and edited to 20 and 21, back on v1, undo to v1's 10. Then an edit of v1, or a switch at once: v2 opens with 21, undo gives v1 as it was, and further undos walk v2's 21 and 20. |
| S05-A71 | `local_edit`: each op of the mask list gives the document, selection and room of item 19; removing the last mask gives back the document from before it, `v` 2; a mask, shape or slider that is not there is `E_ARG`, a value out of range `E_DOC_INVALID`. |
| S05-A72 | A dragged ellipse at x 9, radius 0 and 190° is stored at 2, 0.001 and −170°. Another kind of shape is `E_ARG`, a gradient with equal ends `E_DOC_INVALID`; the gradient an ellipse is cut out of cannot be removed, the ellipse can. |
| S05-A73 | Paint, erase, paint, erase, paint on a people mask, plain and inverted, uses two brushes; each undo gives exactly the document before that step. A brush alone keeps its strokes in one shape, and undoing its first stroke removes the mask. With the shape under the brushes gone every undo is still valid. |
| S05-A74 | A drawn circle of 2,001 points is stored with 10 to 40, none of the drawn ones farther from the line than an eighth of the radius plus one grid step; a held click is one point; places off the photo go to its edge. |
| S05-A75 | Every way past a limit (new, copied, painted, a seventh shape) gives `E_MASK_LIMIT` with the sentence of §4. |
| S05-A76 | `rawflow edit local` with each of its commands stores what the core gives; a list of values with one bad key stores none; adding without the file is `E_FILE_UNREADABLE`. |

## 6. Non-goals

- Named-snapshot UI (`Library::snapshot` exists in S01; v2 specifies no UI for it), match exposure or white balance to a
  reference, match look: tier N.
- Drawing masks (S01 §3.2.1 holds the format); a global multi-photo undo stack that survives restart; system-clipboard interchange.
- Keyboard map and layout: S10. Selection model and hashing of pending photos: S04. Export: S08.

## 7. Open questions

None. Q1–Q10 of the first draft were decided by the orchestrator and are written into §2–§5.
