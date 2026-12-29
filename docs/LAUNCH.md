# Launch kit

> **On hold since 2026-12-27; don't post from this file.** The public name is undecided (`docs/SPEC.md` §5a #8), and the copy is older
> than the launch promise in `docs/v2/first-launch.md`. It still leads with backup and clearing the card, and says "Sony only" and "no masks",
> which the pro tools merge changed. Rewrite it once the name and the promise are settled.

Copy to paste, and the order to post it in. Facts and channel rules were checked on 2026-12-24; recheck a channel's
rules on the day. Publishing, posting and account creation are owner-only. `[Brackets]` need your own words or a link.

## 1. Before anything is posted

- [ ] Signing secrets set, so the app is signed and notarised ([RELEASING.md](RELEASING.md)).
- [ ] First release published. Download it on a Mac that never built rawflow, and take one card all the way through.
- [ ] Decide the version number. The workflow marks every `v0.*` tag as a pre-release, and GitHub's
      `releases/latest` link skips pre-releases. For `v0.*`, link to `/releases` or to the exact tag.
- [ ] rclone: the app needs it installed for cloud backups. Say so next to the download, or bundle it.
- [ ] `https://rawflow.pranavraut.dev` is live (no answer on 2026-12-24). Main button becomes Download; "Is it out yet?" goes.
- [ ] Send the one promised mail to the waitlist, on release day.
- [ ] Set the GitHub homepage field and add topics: `raw-photo-editor`, `photography`, `photo-culling`, `cli`.
- [ ] Media in section 5 is ready.

## 2. Positioning

**One line:** Free, open-source RAW editor for Mac: from a full SD card to finished JPEGs, then a safely freed card.

**Lead with what is different:**

1. The whole trip in one app: import, cull, back up, edit, export, free the card.
2. It checks before it deletes. It lists the files, hashes the card files and backups again, then asks.
3. An AI agent can edit too. The app and the `rawflow` command share one core, so an agent that runs commands can use it.

**Don't claim:**

- "Lightroom replacement" or "faster than X": neither has been measured.
- "Imports from any camera": card import reads Sony ARW only. Other RAW formats work from a folder.
- "Works offline" without the exception: cloud backup and optional model downloads use the network.
- "Never deletes an unverified photo" without "by default": the CLI has a `rejects_without_backup` option for rejects.
- Windows or Intel Mac support. The Linux build is the command line only.

## 3. Facts sheet

| Field | Value |
|---|---|
| Name | rawflow |
| Price | Free, no paid version |
| Licence | GPL-3.0-or-later |
| Platform | macOS 15 or later, Apple silicon. Command line: macOS arm64, Linux x86_64 |
| Card import | Sony ARW |
| From a folder | ARW, CR2, CR3, NEF, NRW, RAF, RW2, ORF, DNG, PEF, SRW, JPEG, PNG, TIFF |
| Export | JPEG, 16-bit TIFF, 16-bit PNG |
| Presets | 72 bundled; share as a file, text code or QR code |
| Built with | Rust core, SwiftUI app |
| Website | https://rawflow.pranavraut.dev |
| Source | https://github.com/Pranavraut033/rawflow |
| Video handle | @rawflowapp (YouTube) |
| Categories | Photography, Mac, Open Source |
| Alternatives | darktable, RawTherapee, Adobe Lightroom, Photo Mechanic |

## 4. Copy to paste

### Tagline (60 characters at most)

<!-- len:60 -->
> Free, open-source RAW editor for Mac, from card to JPEG

Spare:

<!-- len:60 -->
> Import, cull, edit and back up your RAW photos in one app

### Short description (160 at most)

<!-- len:160 -->
> A free, open-source RAW photo editor for Mac. Import a card, pick the keepers, back up, edit and export. Then free the card once every backup is checked.

### Product Hunt description (500 at most)

<!-- len:500 -->
> rawflow takes a shoot from the SD card to finished JPEGs in one Mac app. Import by trip, get suggestions for blurry and eyes-closed shots, back up with every file verified, then edit with 72 looks or your own settings. When you're done, it checks the backups again, shows what it would delete from the card and waits for your yes. Your RAW files are never edited. There's a command line too, so an AI agent can do the editing. Free and open source (GPL-3.0).

### Directory description (long, no links)

> rawflow is a free, open-source RAW photo editor for Macs with Apple silicon. It covers the whole job after a shoot: copying photos off the card, choosing the keepers, backing up, editing, exporting and clearing the card.
>
> It points out photos that look soft, blurry or have closed eyes, but never flags one for you. Backups go to a folder or any rclone remote, and every file is verified. Editing includes light, colour, tone curve, HSL, noise reduction, dehaze, crop, spot heal and red-eye, plus 72 bundled looks. Auto look suggests one for each photo and says why.
>
> RAW files are never modified. Before clearing a card, rawflow checks the backups again, lists what it would delete and asks first. Card import supports Sony ARW for now; Canon, Nikon, Fujifilm, Panasonic, Olympus, Pentax and DNG files open from a folder.

### Product Hunt maker comment

> Hi, I'm Pranav, and I make rawflow.
>
> I came home from three days in Salzburg and Hallstatt with 752 photos on a card. [One or two sentences: what you used before, and what annoyed you.]
>
> So rawflow does the whole trip in one app: import, pick the keepers, back up, edit, export and free the card. The last step got the most care. It hashes the card files and the backups again, shows you the list, and deletes only after you say yes.
>
> The app and the command line share one core, so an AI agent can edit as well. Claude edited some of the photos on the website by running commands.
>
> Two limits today: it needs an Apple silicon Mac on macOS 15 or later, and card import reads Sony RAW only. Other cameras' files open from a folder.
>
> It's free and GPL-licensed. Which camera should card import support next?

### X, Mastodon or Bluesky (280 at most)

<!-- len:280 -->
> rawflow is out: a free, open-source RAW editor for Mac.
>
> Plug in the card, pick the keepers, back up, edit, export. Then it checks every backup again before it offers to free the card.
>
> 72 looks included. Sony cards for now, other RAWs from a folder.
>
> [link]

### Reddit

Rules for each subreddit could not be read automatically. Open them first; some limit or ban self-promotion.

**Title:** I made a free, open-source RAW editor for Mac that goes from SD card to finished JPEGs

> I'm the developer. rawflow imports a card, helps you cull, backs up with every file verified, edits, exports, and then offers to free the card once the backups check out.
>
> It's free and GPL-3.0, with no account. It needs an Apple silicon Mac on macOS 15 or later. Card import is Sony ARW only for now; other RAW formats open from a folder.
>
> I'd most like to hear where the culling and backup steps don't fit the way you work.
>
> [link] · [source]

### GitHub release and waitlist mail

> rawflow is ready to download. Plug in a card, pick the keepers, back up, edit and export, and it will help you clear the card safely afterwards.
>
> You need a Mac with an Apple chip and macOS 15 or later: [download link]
>
> Found a problem? Tell me here: https://github.com/Pranavraut033/rawflow/issues

### Hacker News and pixls.us: write these yourself

Hacker News asks for no generated or AI-edited text in posts or comments. pixls.us asks for no chatbot answers and says it
would rather stay away from generative LLMs. So these are facts to write from, not text to paste.

Hacker News title must start with `Show HN:`. Link to something people can run, not to a waitlist. Useful facts:

- Why you built it, and what surprised you.
- One Rust core behind three front ends: SwiftUI app, command line, Tauri app.
- The app talks to `rawflow serve` over JSON lines, with frames in shared memory.
- Freeing a card has two steps, and no `--force` exists. The reason is in `docs/SPEC.md` §3c.
- `rclone check` on a crypt remote can report "could not be checked" and still exit 0 (seen with 1.73.1), so rawflow fails the batch.
- Known limits: Sony cards only, Apple silicon only, no masks.

pixls.us: one topic in the Software category, and don't cross-post. People there know darktable and RawTherapee well, so talk
about the pipeline: scene-linear adjustments, sigmoid tone curve, `rawler` for decoding, and what came from darktable.

Expect "was this written with AI?" in both places. The commits carry Claude co-author lines, so answer plainly.

## 5. Media

| Asset | Size | Content |
|---|---|---|
| Icon | 240×240, under 2 MB | App icon |
| Gallery 1 | 1270×760 | Before and after, with the one-liner |
| Gallery 2 | 1270×760 | Culling, with a suggestion and its reason |
| Gallery 3 | 1270×760 | Edit view with looks |
| Gallery 4 | 1270×760 | Free the card: the list and the question |
| Gallery 5 | 1270×760 | An agent's command next to its result |
| Film | 30–60 s | One real card: plug in, cull, back up, edit, export, free |
| Share image | 1200×630 | Already made for the website; check that it still fits |

Use real screenshots from the released build, and photos you have the right to show. Ask the person first for any portrait.

## 6. Order

R is release day. Release only when section 1 is done.

| When | Do |
|---|---|
| R | Publish the release, switch the site to Download, send the waitlist mail |
| R to R+7 | Fix what the first users hit. Post nothing big yet |
| R+1 | Join the free queues: Uneed, PeerPush, TinyLaunch. Suggest the app on AlternativeTo |
| R+7 | pixls.us topic |
| R+10 | Show HN, on a day you can answer for hours |
| R+14 | One subreddit whose rules allow it. Others later, each with its own text |
| R+21 | Product Hunt, 12:01 am Pacific (09:01 in Germany, apart from a few weeks around clock changes) |
| After | First YouTube video; Homebrew tap |

Never ask anyone for upvotes: Hacker News and Product Hunt both penalise it. Ask for feedback instead.

### Channel notes

| Channel | Note |
|---|---|
| Uneed | Free wait is 50 days or more (Veylit's was about 8 months). A score under 10 goes back to your dashboard, with no second free try |
| PeerPush | Free wait was about 123 days |
| TinyLaunch | Free queue; you pick a launch week |
| Startup Fame, Twelve Tools | Free listing needs their badge on your site. Optional: a small "Listed on" line is enough. Skip a badge wall |
| StartupBase, FoundrList, Launch Llama | Low value. Skip unless you have a spare hour |
| AlternativeTo | Free queue can take very long. No links in the description |
| Homebrew, main repo | Self-submitted apps need 225 stars, 90 forks or 90 watchers, and a repo over 30 days old. Use your own tap until then |

Don't pay for a listing.

## 7. Did it work?

Note these at R, R+7, R+30, and the day after each post: downloads per release file, stars, issues opened by strangers.

```bash
gh api repos/Pranavraut033/rawflow/releases --jq '.[]|.tag_name as $t|.assets[]|"\($t) \(.name) \(.download_count)"'
```

GitHub also shows referring sites for the last 14 days under Insights → Traffic, so look at least every two weeks.

For scale: Veylit, a free Mac app with 8 directory badges and a Product Hunt launch, had 29 downloads of the version that was
current in those 11 days. Issues from strangers tell you more than badges do.
