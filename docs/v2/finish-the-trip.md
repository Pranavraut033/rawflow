# "Finish the trip" (parked)

> **Parked by the owner, 2026-12-27:** "let's drop this for now", because nothing shows that it works. Not part of the first launch. Don't build from this file.
> The idea: edit a few photos, the app brings the rest close, levels the clear ones, and shows which to check.
> Text moved unchanged from first-launch.md, with its old section numbers. References to other sections mean that file as it was in commit `4ee7315`.
> **To bring it back:** run test 1a below. Matching must clearly beat one edit on all with the light fitted. The first hint was weak: 0.645 EV off, against 0.685 with no change.

### 3.1 The flow

1. **Open** a folder or the sample trip.
2. **Edit these first:** the app shows 3 clearly different photos, each with how many others it stands for. Any pick can be
   swapped. The user edits each one, or marks it "fine as it is". On the first photo, "Which do you prefer?" can give a starting
   point (§3.9). S15 §4 starts this differently: question 10.
3. **Early result:** after 3, a preview shows a few other photos following. The user finishes now or gets more picks, up to
   about 10.
4. **Finish the trip:** one run over the remaining photos, with progress and Stop.
5. **Result:** two piles, **Ready** and **Please check**, with a before/after grid.
6. **Check round:** step through Please check, big photo beside the grid. Each photo comes with the right control selected and is fixed in place,
   without changing screens. One key accepts and goes on. The number left is always visible.
7. **Export**, or undo the run. If photos are still in Please check, the export screen says how many and lets the user leave them out.

### 3.2 Picking photos

- Input: the photos of one folder, trip or selection. Leave out rejects, photos already edited by hand, and files that cannot
  be opened.
- Group by scene, light and time, then take the best frame of the largest groups that are far apart from each other.
- "Best" uses the existing cull measurements quietly: never offer a blurred photo or closed eyes. No cull advice is shown.
- Without the scene model, group by light and time only, and offer the download once ("Better picks and matching, 89 MB").
- When a run finds many photos with no close edit, suggest one more pick from that group.

### 3.3 Matching and fitting

1. **Sources** are the picks the user edited or accepted in this set, plus photos in it that they edited by hand earlier.
   A photo with only crop, level, lens, retouch or mask changes is left alone but is never a source, unless the user marked it fine.
2. **Nearest source** by scene, light, white balance as shot, ISO and time. The weights come from Phase 1, not from this document.
3. **Copy** the paste groups `preset`, `light`, `wb`, `colour`, `detail` and `effects`, with these exceptions:

   | Field | Rule | Why |
   |---|---|---|
   | `temp`, `tint`, `wb_pick`, `wb_preset`, `auto_wb` | Copied all together or not at all; test 1a compares both | They work together, so copying some leaves half a colour fix |
   | `normalize.exposure_target_ev` | Copied from the source, or cleared if the source has none | Auto may have put part of the brightness here |
   | Noise reduction | Measured on the photo when the source's values equal what Auto noise gives for the source; otherwise copied | Depends on ISO, and Auto noise leaves no marker |
   | Subject light | Measured on the photo if the source used it, otherwise cleared | Depends on the person's shadow |
   | `geometry`, `optics`, `retouch`, `local` | Never copied | Belong to one frame |

4. **Fit the light:** aim at the brightness the user gave the source photo, not at a middle grey. Set the fields
   above first. Judge the finished render, not the size of the correction: if it is still much darker or brighter, the photo goes to Please check.
5. **No close source:** apply the nearest look anyway, but put the photo in Please check with "none of your edits is close".

### 3.5 Please check

Each reason names the control it opens:

| Reason shown | Opens |
|---|---|
| None of your edits is close | Look |
| Much darker or brighter than your edit | Exposure |
| Horizon unclear | Level |
| Levelling would cut someone off | Crop |
| Could not be opened or edited | A plain message, no control |

A photo with several reasons shows the first in this order. **Ready** means no reason applied, not "perfect".

### 3.6 Runs, undo and history

- A run is stored in the library: date, set, sources, and per photo the source, the reasons, the history step it wrote, and whether
  it was accepted. It survives quitting.
- A run writes one step per photo, with its own new origin that stores the reason. All edits and the run record are saved together at the
  end, so Stop or a crash changes nothing. Running again starts each unaccepted photo from how it was before the earlier run.
- **Undo run** takes back every photo not changed since, newest run first. The message says how many were kept because the user changed them.
- **"Edited by hand" protects by default.** A photo is protected if any step since its last reset, up to the current one, is an edit,
  preset, paste or restore. A later Auto step does not clear that. If history cannot tell (version, migrate, sync, or trimmed history),
  protect it. Picks marked fine and accepted results are protected too.
  If photos are skipped as protected, the result says how many and why. Test: straighten, Auto noise, run; the photo is unchanged.
- This is a new check. Do not reuse `by_hand` in `library/runs.rs` on the branch: it serves the trip status, looks only at the current edit,
  and counts migrated edits as not by hand. That file is about backup runs, so give finish runs another name.
- History shows old and new value, the time, and the reason for a run's step: "Matched to DSC01234, exposure +0.4, levelled 1.8°".
  Masks and other tools say what changed too ("Sky mask: exposure 0 to −0.5"); RapidRAW shows only "Masks", nine times in a row.
  Layout and behaviour are approved in competitor-study.md §3.

### Phase 1: Proof, before any screen

**Needs the owner's go-ahead before any code.** Throwaway code in `spikes/`, on a **copy** of the owner's library, a second trip of theirs, and
borrowed trips. Results go into `docs/spikes.md` as measured.

| Test | Method | Pass *(proposed)* |
|---|---|---|
| 1a Matching, by numbers | Set the weights only on the old-library photos whose look was changed after the last paste or Auto (about 200), then fix them. Judge once on a second trip the owner has not edited or reviewed in rawflow: after the look is frozen, they edit about 40 photos from scratch *(proposed)*, without paste or Auto: the app's picks plus random ones that stay hidden until scoring. Compare the rendered results, geometry left out | Median colour difference at least 15 % lower than the best of: no change, Auto, one edit on all, one edit on all with the light fitted, nearest in time |
| 1b Matching, by eye | 3 to 5 people, their own trips, different cameras, on the owner's Mac. The owner approves the colour of each borrowed camera first. Unlabelled, all with the same crop and level: Auto, one edit on all, one edit on all with the light fitted, matched | A stop signal, not proof: stop if most people prefer a rival |
| 1c Levelling | Compare with the 413 angles set by hand, plus about 50 unstraightened photos the owner marks level, crooked or can't tell *(proposed)*. Report wrong levelling as a count | Clearly better than always answering the same angle. Of the photos it levels, 95 % within 1° of the hand angle and at most 1 % more than 2° off; it levels at least 40 % of the crooked ones |

- **1a and 1b use the app's own picking rule**, with 3 and with 10 picks. For each result the person says "keep" or "I would change this".
  Report how many Ready photos they would change. The owner sets the limit before the run.
- **Why a second trip:** of the 762 edited photos in the old library, 338 are exactly the last paste and 194 exactly what Auto left. Judging
  there would reward copying pastes and Auto.
- **Also score a second way of matching:** start from Auto on each photo and add the difference between the user's edits and Auto on the
  picks. RedLnx's notes say this beats copying the nearest edit. Test the idea; do not use its code (AGPL).
- **Build matching only if it beats one edit on all with the light fitted.** That version is the smaller promise.
- **If 1a or 1b fails:** build the smaller promise: pick one look, and rawflow fits the light and levels the clear ones.
- **If 1c fails:** angles are suggested in the check round and never applied.
- **Done when:** the three results are written down and the owner has chosen the promise.

### Phase 2: Thin slice

One folder, 3 picks, one run (look, light, and level as test 1c decided), two piles, undo, export. Core and CLI first, then the plainest result screen from an approved wireframe.

- **Done when:** the owner finishes one real trip in the app, quits, reopens, undoes the run, and photos edited by hand are byte-for-byte
  unchanged in the library. Time and peak memory for 300 photos are recorded.
- **Then the timed test.** The owner times two similar halves of one trip: one edit on all plus quick fixes, against matched plus Please check.
  Mistakes found later in Ready count against matched. If matched is not quicker, stop before Phase 3 and choose the smaller promise.

### Phase 3: The full flow

Picks with swap and more, the scene model offer, the check round, history that says what changed, next photo ready.

"Which do you prefer?" too. The S15 sheet says exactly which values each pair changes.

- **Done when:** every reason in §3.5 has a test and opens its control, Stop leaves no half-written photo, and the wait for the next photo is measured
  before and after.
