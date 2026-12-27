# rawflow: directions and decisions

Brainstorm of 2026-12-26. No direction is chosen yet, and demand is untested.
"Branch" below means `feat/pro-tools`, merged into `main` since (`da7734f`).

## Directions

| # | Direction | In one line | Why it could spread | Main weakness |
|---|---|---|---|---|
| 1 | **Your look** | Edit about 10 photos; it brings the other 300 close | A whole shoot changing at once is an easy demo | Fails if the results aren't good |
| 2 | **Looks you pass on** | Share your look as a card or QR code; a friend tries it on their own photos | Every share can bring the next user | Needs enough people sharing |
| 3 | **Built for AI agents** | "Tell Claude to edit my trip" | Agent users try new tools and post about them | LightCraft is already strong here |
| 4 | **Learn by editing** | The app explains your own photos in plain English | Suits beginners and the YouTube channel | Slower growth; people may outgrow it |
| 5 | **Empty card, safe photos** | Everything backed up, card cleared | Builds trust | Rarely something people show off |

**Suggested mix (Claude's, before direction 1 was parked on 2026-12-27):** 1 leads. 2 and 3 already exist in part and follow once their gaps are closed.
5 is a useful extra. 4 is the fallback if 1 isn't good enough.

## Decided by the owner

- rawflow is for other people, not only for me.
- Copying rivals' features is not enough; they can copy ours and keep their users.
- The CLI for agents is a main feature.
- "80% of photos need no manual edit" is unrealistic. People want a personal look.
- Take what rivals do better, and improve on it.
- *Your look* is a good idea. The app picks distinct photos from the trip for you to edit, then does the rest.
  Straightening and other geometry are missing from it and must be covered.
- Sharing looks already exists as presets, and agents already have the CLI. The work is to fill the gaps, not to add them.
- Backup is good to have, but it is mostly made for my own setup, which most people won't have. It doesn't lead.
- The first launch must be a polished product people can just start using. Someone who dislikes it and uninstalls
  won't come back. People must come, try it and stay.
- rawflow should also have the tools in RapidRAW's menu, and a blog of our own based on past sessions.
- A native interface, instead of Tauri, is an advantage over RapidRAW. (Speed and memory are not measured; see below.)
- History: the layout is approved, and a click moves to a step instead of adding a "Restored" row
  ([spec](v2/competitor-study.md#3-worked-example-history)). Not built.

Added 2026-12-27:

- In one line: a beginner-friendly photo editor to get started, and powerful enough to stay.
- Editing by hand comes first. Applying edits to the rest is an option: predictable, and without an agent.
- Fewer features that always work beat more features.
- Checking copies before clearing the card is good to have, not exciting. It doesn't lead.
- "Which do you prefer?" is in the first version.
- Screens: [S15](v2/specs/S15-first-trip.md), a draft. The public name is still open.

- "Finish the trip" is dropped for now: nothing shows that it works. Auto, and copying and pasting edits, cover many photos.
- Auto replaces values set by hand. A small badge and a tooltip on the button warn first.
- Import scrolls sideways, with photos large enough to recognise.
- Only what the owner typed is decided. One question at a time.

## "Finish the trip" (parked 2026-12-27)

The current plan is [first-launch.md](v2/first-launch.md). What follows is the parked idea, except the "Ready before strangers get it" list, which mostly still holds.

> Edit a few photos. rawflow brings the rest close, levels the clear ones, and shows you which to check.

Never promise "learns your style" or a percentage of finished photos.

**Come:** one short clip of a few edits changing a whole trip. No account. We ask for one trip, not a switch from their editor.

**Stay:** the check pile saves reopening every photo, and undo makes it safe to try. The second trip must be easier;
"start from your last look" comes only after a test shows that looks carry over.

**Different how:** levelling only catches up with RapidRAW and LightCraft, and paid tools reportedly sell "edit some, finish the rest".
Ours would be free, on your own Mac, from a few edits on one trip, with reasons and a check list. Don't call it unique.

**Try: what a stranger does**

1. Opens a folder, or a sample trip that comes with the app, so no RAW photos are needed.
2. Edits 3 clearly different photos that the app picked. Each says how many others it stands for.
3. Sees others follow straight away, then stops or goes on to about 10.
4. Gets two piles: **Ready**, and **Please check** with a reason on each photo. One undo for everything not touched since.

**Geometry**

| Part | Who decides |
|---|---|
| Level angle | Measured on each photo, never copied; left alone when unsure |
| Whether to level at all, preferred crop shape | Your taste, set once |
| Final crop, leaning buildings, tilt you meant | Always you; suggestions at most, later |

**Proof before building.** The first hint is weak. Exposure error in the owner's library: 0.645 EV copying the edit nearest in time,
0.685 with no change, 0.718 copying one edit to all. That used time only, random picks and one trip.
Repeat it on the branch, which changes automatic exposure on some photos.

The three tests, and the timed one after the first working slice, are in [finish-the-trip.md](v2/finish-the-trip.md).

If matching doesn't clearly win, promise less: pick one look, and rawflow fits the light and levels the clear ones.
If levelling fails too, it only suggests angles.

**Ready before strangers get it**

| Needed | Today |
|---|---|
| Signed download that opens without a warning, with an icon | Partly |
| Look approved and frozen, so later updates don't change finished photos | Waiting for the owner |
| First photo looks right on popular cameras; honest list of tested cameras; big folders stay fast | Partly; 46 of 51 test files open, colour not judged yet |
| Next photo ready at once, and the last one kept | No |
| History shows what changed and why | No |
| Sample trip of real RAW photos | No |
| App picks distinct photos, matches the rest, fits the light | No |
| Scene model offered in the app | Yes, on the branch |
| Automatic levelling | No |
| Result screen: before/after, two piles, lasting undo, photos edited by hand left alone | Partly |
| "Report a problem" and a new-version notice, with no tracking | No |
| No unfinished screens (check Masks, just added on the branch); strangers watched using it without help | No |

**Hide at launch:** backup and clearing the card (one setting), cloud accounts, suggested rejects, menu items that do nothing.

**Gaps in what exists**

- *Presets:* Share sends the original preset without your changes, saved looks lose warmth, and the QR has no link or picture.
  Fix these together, or hide sharing until then.
- *Agents:* no way to connect without a terminal, no view of the whole trip, no proposal before saving, no batch undo in the CLI.
  To be better than rivals: ask in chat, judge in the app, on the same two piles. Second launch, not the first.

**Order:** proof → owner on a clean Mac → 3 strangers, watched → small rounds by camera brand → public release with the waitlist mail → agents.
Sign that people stay: testers start a second trip without being asked.

## RapidRAW's tools and blog: what to take (proposed)

| Tool | rawflow today | Suggestion |
|---|---|---|
| Auto Adjust, Denoise | Yes | Clearer names, nothing new |
| Black & White | Switch on `main`, full mix on the branch | Done once merged |
| Auto Straighten | No | Before launch: a whole trip at once, unsure photos left alone and listed |
| Lens Correction | Sony automatic; manual slider on the branch | Before launch: Lensfun for other makers' lenses (owner's pick), applied only on a sure match; honest camera list |
| Auto Cull | Partly; 26% of suggestions right on one shoot | Later: similar shots side by side, with the reason |
| RapidRes 2x, AI Denoise | No | Later: offered only on photos that need it |
| Shake Reduction, Convert Negative | No | Only if users ask |

From the blog, also take: the next photo loaded in advance, and Speed Edit's quick rhythm for the **Please check** pile
(the right control already selected, one key to accept and go on).
Skip video, Relight, Motion Blur, tethering and Lightroom catalogue import.

Speed Edit already owns "300 photos, fast", but you still open every photo. Ours should save you from opening most of them.

**What photographers told RedLnx** ([pixls.us thread](https://discuss.pixls.us/t/63295), 33 posts, read 2026-12-27)

- Porting darktable's algorithms, credited, was thanked, not criticised. rawflow may do the same (both GPL-3.0). Look there first for weak spots
  such as blown highlights, instead of inventing formulas.
- An early question was "what does it do differently from RapidRAW?" We need a one-sentence answer before launch.
- Problems reported: slow previews, opening each photo before editing, colour fringing, crashes on Linux. One tester compares every
  new editor on the same saved photos.

**Native claim.** Safe today: "A native Mac app, no web view." Not safe: lighter, faster, more responsive.
RapidRAW also draws its photo straight from the graphics card, most memory goes to photos, and nobody has compared the two apps.

**Our blog.** Two or three posts ready for launch, then only when a session teaches something useful. Written from the devlog and
test notes, on the rawflow site. No agent counts as the headline, no attacks on rivals. Working titles:

1. We fixed the halo and flattened every face
2. The computer said it was snowing at the kite festival
3. Why your RAW looks more fisheye than the camera's JPEG
4. I edited 10 photos and let the app match the other 300 (only once it's true)
5. Is a native photo editor really lighter? We measured (only once measured)

## Still open

- Whether the later tools in the table can wait until after launch.
- Whether the new look on the branch is approved; the merge and the proof test wait for it.
- Whether agents can wait for a second launch, although the CLI is a main feature.
- Whether preset sharing is fixed or hidden for launch.
- Which photos the sample trip can use, and who can lend trips from other cameras.

## Limits on popularity today

- No release to download.
- Apple silicon Macs on macOS 15 or later only.
- Card import reads Sony only on `main`; the branch reads every supported camera, not yet tried with a real card.
