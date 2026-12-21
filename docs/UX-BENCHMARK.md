# UX benchmark: Brulion vs Obsidian vs T3 Code

A repeatable, task-based measurement of Brulion's user experience against the two apps it means to
beat: **Obsidian** for the notes (editor, linking, journals, search, navigation) and **T3 Code** for
AI agents' threads (Brulion's Code mode in **Agenci**, docs/CODE.md). The same tasks are played on
the three real apps with real input, each run in a private home that never touches the user's data,
and every step is screenshotted and counted; a panel of blind AI judges scores the screens against a
fixed rubric. Each round ends with a ranked list of Brulion's gaps and the fixes they call for, so the
next round (after the fixes) compares like with like.

It complements the older visual benchmark of single screens against Obsidian (docs/UI.md "UI
benchmark (Brulion vs Obsidian)", `tests/app/uibench/`: layout dumps and metrics of static screens):
this one measures **tasks** — what a user has to do, what they see while doing it, and how it feels.

## Running a round

```sh
scripts/ux-bench/run-round.sh --round 2 --variants all      # build, content, every run, the packets
# … the judges write judging/votes/jNN.json (below) …
scripts/ux-bench/run-round.sh --round 2 --aggregate         # results/results.md and results.json
```

`run-round.sh` re-executes itself in `nix develop`, builds Brulion as the repository says — the
Tauri v2 desktop app (`npm --prefix web run build`, then `src-tauri`'s
`cargo build --locked --bin brulion --features tauri/custom-protocol`) and `brulion-cli` (`cargo
build --locked -p brulion-cli`); `--release` for release builds, `--skip-build` to use what is
there, `BRULION_BIN` / `BRULION_CLI` for other binaries — takes every other tool from the
repository's nixpkgs (Node 22, Obsidian — unfree, so `NIXPKGS_ALLOW_UNFREE=1 --impure` —, Xvfb,
Playwright's Chrome headless shell, ImageMagick, git, Python) and the installed T3 Code (the newest
`/nix/store/*-t3code-<version>/bin/t3`, or `T3CODE_BIN`). Options: `--apps brulion,obsidian,t3code`,
`--only <scenario,…>`, `--variants primary|all|<variant>,…` (a list of Brulion's variants, e.g.
`phone-dark-new,phone-light-new` for a fix stream's phone shots; the other apps run the same forms and
themes), `--out DIR` (default
`~/.cache/brulion-ux-bench/round-<N>`). The three apps run side by side, their scenarios one after
another. Brulion's runs start the app twice each (the first start goes through the setup, the
second, measured, opens the sample notebook), about 10 s a scenario.

Output in the round's folder: `work/` (the content and every run's home), `runs/<app>/<variant>/
<scenario>/` (`NN-<step>.png` and `result.json`: the steps, their counts, the screenshots, timings,
notes, the status), `logs/`, `manifest.json` (Brulion's commit, Obsidian's, T3 Code's and Chrome's
versions, the content's hashes), `judging/packets/jNN/` (the judges' packets), `judging/key.json`
(which label is which app), `judging/votes/`, `results/`.

The drivers can run alone (each prints its usage in its header): `scripts/ux-bench/brulion.mjs`,
`obsidian.mjs`, `t3code.mjs`, then `pack.mjs` and `aggregate.mjs`. `tests/scripts/tst_ux_bench.sh`
checks the harness without an app (every script parses, the sample notebook is written whole, the
scripted agent answers a session, Brulion's driver plays the six agent scenarios without retired
selectors; GitHub Actions runs it in `ux-bench.yml`), and `tests/desktop/ux-bench-smoke.test.mjs`
runs `run-round.sh --round 0 --skip-build --apps brulion` against the built desktop app in
`desktop-e2e.yml`. A standalone smoke run of Brulion is
`run-round.sh --round 0 --out <dir> --apps brulion`.

## Isolation

Nothing of a run reaches the user's screen, settings, notes or accounts:

| | Brulion | Obsidian | T3 Code |
|---|---|---|---|
| Program | the Tauri v2 desktop app of the working tree (`src-tauri/target/{debug,release}/brulion`, with `web/dist`) | nixpkgs' `obsidian` (1.15.0 in round 1), core plugins only | the installed `t3` server (0.1.13 in round 1) and its web client |
| Display | its own Xvfb display and session bus (`scripts/app-control.sh`), X11, software rendering | its own Xvfb display (`xvfb-run -a`), X11, no GPU | Chrome's headless shell (Playwright's build from nixpkgs: no extensions — the machine's Chromium policy force-installs some) |
| Home | `scripts/app-control.sh`'s instance (`uxb-<form><theme>`, under the user's runtime folder): fresh `HOME`, `XDG_*` and `XDG_RUNTIME_DIR` per scenario, removed after it; `LANG` English, `TZ` Europe/Warsaw, no update check | fresh `HOME`, `XDG_*`, `--user-data-dir` per scenario, one vault registered | fresh `HOME`, `--base-dir` per scenario; a minimal environment (`PATH` of git, Python, the shell and coreutils only, so it finds no installed agent and no credentials) |
| Driven by | its remote control: `brulion-cli app click / key / type / wait / screenshot` with the instance's environment (docs/CLI.md "Remote control"), input played as the page's DOM events | the DevTools protocol on a port read back from its own profile, real input events | the DevTools protocol, real input events |
| Network | none (the update check off in the profile) | a dead proxy | the loopback server; T3 Code's own provider probes (npm version checks) in the first-run scenario only |
| AI | the scripted agent, as an AI agent of the profile with a local command (`acpAgents` in `shell-state.json`), run in the project's folder (`codeProjects`); the app also lists the agents installed on the machine (it looks in `PATH` and the system's folders), and the driver sends a prompt only once `"Bench Agent"` is selected in the composer's model picker (`agents-model-picker-btn`) | — | the scripted agent, as an "ACP Registry" provider with a local command; Codex and Claude switched off |

The session's desktop variables (`WAYLAND_DISPLAY`, `DISPLAY`, the session bus, the keyring) are
removed from every child. Terminals inside the apps start `work/bench-shell` (bash without startup
files, prompt `\W $`), so a screenshot shows nothing of the machine.

## Content

The same content in the three apps (`scripts/ux-bench/prepare.sh`):

* **The notebook**: Brulion's English sample notebook, written by `scripts/ux-bench/lib/
  sample-notebook.mjs` from the Rust core's texts (`rust/crates/brulion-app-settings/src/
  demovault_content.rs`, the paths and dates of `demo_vault_files()`) at the round's clock
  (`UXB_NOW`, default today at 10:00: the Tauri app runs on the real clock, so the notes' "today"
  is the day of the round), and the same files as plain Markdown for Obsidian (no `.brulion/`;
  daily notes in `journals/` as `YYYY-MM-DD`, the sample's journal template). Obsidian's clock is
  shifted to the same instant inside its page, so "today" is the same day in both.
* **The repository** `pantry` (`scripts/ux-bench/sample-repo/`): a small Python package (kitchen units,
  recipe scaling) with tests, one commit of a fixed author and date.
* **The agent** `scripts/ux-bench/fake-agent.mjs`: an Agent Client Protocol agent with no model that
  plays scripted turns, the same for Brulion and T3 Code. "Add tablespoons to the unit converter and
  run the tests" gives a thought, a plan of three steps, a read of `pantry/units.py`, an edit of it (the
  file really changes; the tool call carries the diff), the command `python3 -m unittest -q` behind a
  permission request (allow once / always / reject; the tests really run) and a streamed Markdown
  answer (a heading, a list, a table, code). "Explain the converter" gives a short answer without
  tools. `UXB_AGENT_DELAY_MS` (220) paces the streamed chunks, so a screenshot catches an answer being
  written.

## Variants

| Variant | Size | Brulion | Obsidian | T3 Code |
|---|---|---|---|---|
| `desktop-dark-new` / `desktop-dark` (judged) | 1440×900 | dark (Nocny 2) | dark base colour scheme | dark colour scheme |
| `phone-dark-new` / `phone-dark` (judged: the phone scenario) | 412×915, touch | the window at a phone's size (`--size 412x915`: the phone layout), taps | its phone layout (`EmulateMobile`) | mobile viewport, touch |
| `desktop-light-new`, `phone-light-new` / `…-light` | as above | light | light | light (desktop) |

The Tauri app has one look; Brulion's variants keep the `-new` of the earlier rounds' names (the
Qt app's `desktop-dark-old` is gone).

`lib/primary.mjs` names the judged variants; the others are shot for comparison (and for later
rounds: a gap in the light look shows there).

**Agent scenarios.** Rounds 1–8 drove the deleted Qt app's Code mode. In the React/Tauri app the six
agent scenarios are played in the unified Agents view (`brulion.mjs`, one session, on the desktop
and at the phone's size): project threads run live ACP sessions directly in the thread canvas (no
separate "ACP Agents" tab). The driver starts a new project thread under `pantry`
(`agents-new-project-thread-btn` on the desktop, `agents-mobile-new-thread-btn` on the phone),
sends the task from `chat-composer-input`, captures the live plan and tool calls, approves the
test command (`acp-approval-approve-btn`, "Allow once"), captures the streamed and completed
answer, reviews the diff in the header's "Changes" panel (`agents-toggle-diff` /
`agents-mobile-diff-btn`, auto-opened on desktop when a turn edits files), runs `git status` in the
header's "Terminal" dock (`agents-toggle-terminal` / `agents-mobile-terminal-btn`), and switches to
the project's other thread (made first with
`brulion-cli app chat start "Explain the converter" --project pantry --partner acp:bench --wait`)
and back through the sidebar (`agents-unified-sidebar`) or mobile threads sheet
(`agents-mobile-threads-sheet`). Choosing "Bench Agent" in `agents-model-picker-btn` among any
other agents installed on the machine is setup (not counted: with the scripted agent as the only
one installed it is chosen already).

## Scenarios

The same task in every app where it applies (`scripts/ux-bench/lib/scenarios.mjs`). Each records every
user action — a click or tap, a key or chord, a typed text (counted once, with its length) — and a
screenshot after each step that changes the screen. An app without the feature does what it offers
(a core-only Obsidian has no task view and no calendar; T3 Code has no notes) and the notes say so: a
missing feature is never a free win, the judges score what is there.

| Id | Task | Apps |
|---|---|---|
| `first-run` | From the first launch to typing the first note (T3 Code: the first thread) | all three |
| `open-edit` | Open "Home renovation" (folder Projects) from the sidebar, add a sentence to its first item | B, O |
| `outline` | In today's journal add a sub-item under "Dinner idea", move it above its sibling, collapse "Dinner idea" | B, O |
| `link-backlinks` | Link "Recipes" from today's journal through the link suggestions, follow the link, show the backlinks | B, O |
| `daily` | From another note open today's journal and write a line | B, O |
| `switcher` | Open "Spanish" with the quick switcher | B, O |
| `search` | Full-text search for "paint", open a result | B, O |
| `palette` | Open the command palette, create a note (T3 Code: a thread) through it | all three |
| `tasks` | See the open tasks with their dates, then this month's calendar | B, O |
| `settings` | Open the settings and make the text larger | all three |
| `theme` | Switch from dark to light (a user who finds no theme command under "theme" tries "dark", then the settings) | all three |
| `keyboard` | Keyboard only: a note "Groceries" with two items, linked from today's journal, the link followed; the focus ring on Tab. A keyboard dead end is noted and passed with the one click a user would need | B, O |
| `agent-start` | In project "pantry" start a new thread and send the task | B, T |
| `agent-stream` | The answer while it streams, the plan and tool calls, the finished answer | B, T |
| `agent-approve` | The agent asks to run the tests; approve once | B, T |
| `agent-diff` | Review the diff of the turn | B, T |
| `agent-terminal` | Open the project's terminal, run `git status` | B, T |
| `agent-switch` | Switch to the other thread and back | B, T |
| `phone` | Phone: the home screen, the navigation to a note, editing it, search | all three |

The six agent scenarios are one session per app (a second thread made first, not counted). Setup steps
that a scenario needs but that are not its task are not counted and are noted (T3 Code starts a thread
in "Full access": "Supervised" is chosen before sending, so its agent asks as Brulion's does by
default).

**Time to first paint** where it is measurable: Brulion's remote control answering with its window
(`controlMs`, `scripts/app-control.sh up` returning) and the notebook ready (`firstReadyMs`) after the
process starts; Obsidian's window (`windowMs`) and its
workspace laid out (`firstReadyMs`); T3 Code's server ready (`serverMs`) and the web client's first
contentful paint (`firstContentfulPaintMs`). They measure different things and are reported, not
scored.

## Rubric

The judges' instructions are `scripts/ux-bench/rubric.md`; in short, each app in each scenario gets
0–10 on each category, with anchored descriptions at 10, 7, 4 and 1 so different judges agree:

| Category | 10 | 7 | 4 | 1 |
|---|---|---|---|---|
| **hierarchy** (visual hierarchy & typography) | one glance tells what matters; clear type order | clear, a few competing elements | several compete; reading takes effort | no order |
| **consistency** | one system everywhere | a few odd ones out | mixed styles side by side | every screen another app |
| **clarity** (information density) | exactly what is needed, grouped, no raw markup | some noise or wasted room | cluttered or empty; raw markup | overwhelming or empty |
| **navigation** (wayfinding) | always know where you are and how back | minor gaps | location or way back often unclear | lost |
| **efficiency** (steps) | the fewest steps one could wish | a step or two more | detours, dialogs, a palette for a common action | a workaround or impossible |
| **feedback** (empty, loading, error, state) | every action answers visibly | one unclear moment | often unclear | silent or misleading |
| **accessibility** (keyboard, contrast, focus, targets) | WCAG AA contrast, visible focus, 24/44-px targets | one weak spot | several | hard to use |
| **aesthetics** (delight) | polished, coherent | a few rough edges | plain, glitches | broken-looking |
| **onboarding** (first-run only) | useful work in a few clear steps | one confusing step | external setup, jargon | stuck |
| **mobile** (phone only) | built for a thumb, one bottom bar | minor issues | a desktop squeezed | unusable |

## Judging

`pack.mjs` (run by `run-round.sh`) makes the packets: every scenario judged by **three** different
judges, each judge a packet of six or seven scenarios, the apps labelled A, B, C in an order drawn per
judge and scenario (seeded: `UXB_SEED`); per app an overview sheet (its screenshots tiled, each
captioned with the step it followed) and the full screenshots, the step lists with counts and the
notes with the apps' names taken out. The key stays apart (`judging/key.json`).

The judges are fresh AI agents (Claude Code's Agent tool, model Opus), one per packet, told only the
packet's folder, the rubric and where to write: no knowledge of which app is Brulion, of this
project or of the other judges. The brief each gets:

> You are a UX judge. Read `<packet>/packet.md` and `<packet>/rubric.md`, look at every overview sheet
> and open full screenshots where a detail matters. Judge each scenario as the rubric says and write
> the JSON array it describes to `<votes>/jNN.json`. Read nothing outside the packet's folder. Do not
> guess which product an app is; judge only what the screens and steps show.

`aggregate.mjs` maps the labels back, takes the judges' **median** per scenario, app and category,
then the mean over scenarios per app and category (all scenarios; the notes ones with the shared
ones; the agent ones with the shared ones), and keeps every judge's reasons and named problems.
The screenshots show the apps' own names here and there (a welcome screen, a title): the judges are
blind to which app is ours, not to the products, and are told to judge the screens only.

### Harness artefacts and judging again

A judge's reason is checked against the run before a score is believed: in round 1 three Brulion
"bugs" the judges named were the harness's, and were fixed, the runs made again and those scenarios
judged again by fresh judges. `pack.mjs --only <ids> --prefix <letter>` packs only those scenarios
into new packets (`rNN`, `sNN`), adds them to the key and marks the scenario's earlier packets
**superseded** for it (`key.json` `superseded`); `aggregate.mjs` then uses the new votes only. The
artefacts, kept here so later drivers avoid them:

* **The caret at a line's end.** A click 6 px inside a block's right edge landed on a final "." and
  put the caret before it, so Enter moved the period to the new line. Brulion's block text is as wide
  as the column: the end click is now 2 px inside, and the driver stops when the caret is not at the
  end (a click right of the text item starts no editing at all).
* **The pinned theme.** `--theme dark` pins the run's theme, so the palette's "Toggle dark mode"
  changed nothing. The variant's theme is now the user's setting (`ui/themeMode` in `Brulion.ini`).
* **Screenshots of a streamed answer.** `brulion-cli app screenshot` after `wait --idle` waits until
  nothing moves (up to 8 s), so the "while streaming" shot showed the finished answer. Moments that
  move are now shot without waiting (`shotNow`).
* Also fixed before judging: a fixed 6-s pause after start lost a palette's focus now and then
  (Brulion's real bug, gap 10 below): the driver now waits until the shell has built its views
  (`ShellRouteView._preloaded`, `viewsBuiltMs`). The outline's fold uses the hover arrow as in
  Obsidian (first judged run: the fold key, 2 more steps).
* **Steps the app made unnecessary (round 2).** After the fixes Ctrl+J puts the caret at the end of
  today's last item and the rail's Agents opens the last project's new thread with the field focused;
  the driver still clicked the line's end (`daily`) and the project's "+" (`agent-start`; on the phone
  the "Notes" chip and "pantry"), counting steps no user needs. The driver now looks first (the caret
  in the last item at its end; the project's breadcrumb and a new thread's empty state — its route is
  a bare `{view: "code"}`) and notes "Ctrl+J puts the caret…" / "Agents opens a new thread in pantry"
  instead; on any form a field without the keyboard still costs the counted tap. Fixed before judging.
* **Steps the app made unnecessary (round 3, stream C2).** The palette takes the name with the
  command: `palette` now types "new page Ideas" and presses Enter once (3 steps, was 5: Enter, the
  name, Enter again). The intro's last step opens the suggested folder itself ("Start writing" on
  the desktop): `first-run` clicks it instead of "Choose a notebook" and the start screen's "Open
  notebook" (no `start-screen` shot any more), waits for `journals` or `journal`, and starts writing
  with `startWriting` (the caret may be ready). Ctrl+N makes the page at once, its title selected:
  `keyboard`'s keys stay the same (Ctrl+N, the name, Enter), its `new-page` shot shows the page, not
  a dialog.
* **Steps the app made unnecessary (round 4, stream D1).** A turn that changed one file shows that
  file's diff in the Changes panel at once: `agent-diff` clicks `units.py` only when the panel still
  lists it (no `diff` shot then — `changes-panel` shows the diff; 0 steps, was 1) and notes "the
  turn changed one file: the panel shows its diff at once".
* **Steps the app made unnecessary (round 4, stream D2).** Settings open on Appearance (the section
  shown last; at first Appearance, not General): `settings` clicks "Appearance" only when "Text
  size" is not on screen, noting "Settings open on Appearance" otherwise (2 steps, was 3). The
  phone's Search takes the keyboard when it opens empty: `phone` skips the field's tap when the
  field has the focus — the check now takes the `BSearchField` itself as the field (it looked for a
  `BTextField` only and would have counted the tap anyway; 8 steps, was 9). The `keyboard` scenario's "Milk" and "Bread" now become
  bullets by themselves (the sample notebook's new pages are outlines): its keys stay the same.
* **Round 3: none found.** Every Brulion run (all variants) ended "ok" and every shot showed the
  state its step names; one judge's claim (a dim red line in the terminal) was measured against the
  shot and is not so (7.2:1). A judge's colour claim is worth measuring (`magick … -crop … histogram:info:-`)
  before it becomes a gap: the overview sheets are JPEGs scaled down.
* **Round 4: T3 Code's phone taps did nothing (rounds 1–3 too).** The DevTools protocol's
  `Input.synthesizeTapGesture` fires pointer and touch events in the headless shell but no click,
  so T3 Code's sidebar button (a click handler) never opened: its phone shots 01–03 were
  pixel-identical in rounds 3 and 4, and the judges marked "the sidebar tap does nothing". A tap is
  now a finger down and up (`Input.dispatchTouchEvent`, `lib/cdp.mjs`: the browser adds the
  compatibility click). The drawer opens; the tap on the thread already shown leaves the sheet
  open, so the driver closes it with its toggle (a counted step, noted), and the compact composer
  ("Ask anything…") takes a tap before typing: 5 steps (was 4). Obsidian's phone run drives with
  mouse events in its own mobile emulation and was not touched (its drawer opened; its bottom
  bar's magnifier is the quick switcher, which finds no file named "paint" — the app's, not the
  harness's). `phone` was run again for T3 Code and judged again by fresh judges (`r01`–`r03`).
* **Round 4: a shot twice.** With Settings opening on Appearance the driver skipped the click but
  still shot "appearance" — the same screen as "settings", captioned with the Ctrl+, step again.
  The shot now follows the click only (2 shots, was 3); `settings` was run again (every variant)
  and the packets packed again before judging (same seed, the key unchanged). Three judges' claims
  were measured and are not so: the intro's coral buttons carry dark text (`#1A0703` on `#FF8C7A`,
  8.6:1, not "white, 2.5:1"), the light theme's reminder label is `#8A5A01` on `#FBFCFD` (5.8:1),
  and the calendar's "Nothing planned" for today is right (no task is due on the 4th). The outline's
  collapsed shot cannot show whether the chevron stays without hover: the pointer that clicked it is
  still there.
* **Round 5: none found.** E1 and E2 (round 4's fix streams) needed no driver change: every
  objectName the driver uses survived (the labelled toggles keep `codeChangesToggle` and
  `codeTerminalToggle`), no step became unnecessary, every run of every app and variant ended "ok",
  and no two consecutive shots of any app are identical (`magick compare -metric AE`). Three judges'
  claims were measured: the coral Commit carries dark text (`#1A0703` on `#FF7A66`, 7.6:1, not
  "white text below 4.5:1"); the palette's secondary text and key hints are `#A9A9B1` on `#1C1C20`
  (7.3:1; 5.5:1 on the selected row) — their size, not their colour; the open Terminal toggle is
  marked, but faintly (a `#181818` pill on the black bar, 1.18:1, the label `#94949B` → `#EDEDF0`).
  One was right: a search hit's highlighted word is about `#A9A9B1` on `#5A4723`, 3.8:1.
* **Round 6: the resting pointer and a key a phone has not.** The pointer that clicked stays where
  it clicked, and the screenshots do not show it. (1) The fold arrow now names itself and its key in
  a tooltip ("Expand Ctrl+.") while the mouse rests on it: `outline`'s collapsed shot showed the
  tooltip over the line above. The driver now moves the pointer off (`park`, not counted) before
  that shot; run again before judging. (2) `link-backlinks`' first click (the end of "Quick notes…",
  about x 1212, y 310) rests where the Context panel opens: the last backlink showed its hover fill,
  which a judge read as "a grey highlight that looks like a selection" (the same in round 5). The
  pointer is moved off before the backlinks shot; run again and judged again (`r01`–`r03`). (3) The
  phone scenario pressed Escape to leave editing, a key a phone has not (a judge: "leaving editing
  needs Escape, which a phone keyboard lacks"); Obsidian's driver taps outside the text, counted.
  The bottom bar stays under the editing toolbar and one tap on Search ends the editing and opens
  Search: the driver taps Search at once (a second tap only when the first just ends editing): 7
  steps, was 8; run again and judged again (`s01`–`s03`). A partial `run-round.sh --apps brulion`
  wrote `null` versions of the other apps into the manifest; it now keeps them. Not an artefact,
  noted for later: the dark phone run's editing shot has no caret, and two shots 530 ms apart are
  identical (no blink), while the light phone run's has one — the caret is not drawn there, not
  caught in its off phase (to check on a device; two judges named it).
* **Round 7: a park that let the stream end.** H1 (round 6's agents fix) moved the approval card up
  under the plan, so the pointer that clicked "Allow once" rests over the answer, and its driver
  commit parked the pointer (a click on the status bar) right after that click, before the
  "answer-streaming" shot. Every remote-control gesture waits for a still window — no new frame for
  100 ms, at most 2 s — before it starts and before it answers, and a streaming answer never stops
  drawing: "Allow once" and the park took about 4 s each, the stream (about 6 s) had ended, and the
  shot was pixel-identical to "answer-done" in all three desktop variants (`magick compare` AE 0). The
  answer being written is the chat list's footer, which shows no time under the pointer, so the park
  now follows the streaming shot (`0db2669a1`); the six agent scenarios were run again on all five
  Brulion variants and every packet packed again (same seed) before any judging. The streaming shot
  now shows the answer half written (the list, an empty bullet where the next item starts — the
  app's, named by three judges: gap 1 below). Every other run of every app ended "ok" with round 6's
  step and shot counts, and no other two consecutive shots are identical.
* **Round 8: a step that said "(on hover)".** Brulion's outline step read `click: the fold arrow of
  "Dinner idea" (on hover)` — copied from the first runs, when the arrow showed under the pointer only.
  Since round 5 the arrow is drawn on every parent at rest (round 8 measured `#9A9AA1` on black, 7.6:1,
  a 2-px stroke), yet judges kept writing "the fold arrow appears only on hover" — one in rounds 5 and
  6, all three in rounds 7 and 8 (j03, j04, j08): the packet's own text told them so. The label is now `the fold arrow of
  "Dinner idea"` (`5210b2280`; Obsidian's keeps "(on hover)", which is true there). `outline` was run
  again on the three desktop Brulion variants (6 steps, 4 shots, as before), packed alone (`r01`–`r03`,
  same seed) and judged again by fresh judges: all three now write "the fold arrows show all the time".
  The "hover-only" fold arrow of rounds 5–7's gaps (round 7 gap 4) was partly this artefact.

## Round 1

**2026-12-04.** Brulion: the app of `main` at `e45fe4329` (this branch changes no app code), built
with Clang (`build-clang`, Debug), new look, dark; harness and results on branch
`t3/ux-benchmark-round-1`. Obsidian 1.15.0 (nixpkgs, core plugins only). T3 Code 0.1.13 (the installed
server and web client; Chrome for Testing 156 headless shell). 19 scenarios, 15 judges (Claude Opus,
packets `j01`–`j09`, then `r01`–`r03` for the 7 scenarios made again after the first two artefacts and
`s01`–`s03` for the 6 agent scenarios after the third): every scenario's score is the median of
three independent judges. Data: `tests/ux-bench/round-1/` (the judged runs as WebP with their
`result.json`, Brulion's old look for comparison, `results.md`/`results.json` with every judge's
reasons and named problems, `judging/key.json` and the votes; one judge's file, `j03`, lost the last
key of three score objects — `"mobile": null`, a scenario without a phone — and was repaired by adding
it back, its original kept as `j03.original-unparseable.txt`). Shots of the other variants (light,
the old look's other scenarios) stay in the round's folder on the machine
(`~/.cache/brulion-ux-bench/round-1/runs/`).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.00** | 5.88 | 6.50 | **7.67** | **7.80** | 6.40 | 7.20 |
| consistency | **7.88** | 6.50 | 5.83 | **7.67** | **7.80** | 7.00 | 7.40 |
| density & clarity | **7.75** | 5.00 | 6.33 | **7.67** | **6.60** | 5.80 | 6.20 |
| navigation & wayfinding | **8.38** | 6.50 | **7.50** | 7.33 | **8.00** | 6.40 | 6.60 |
| efficiency (steps) | **7.88** | 6.50 | **8.17** | 7.50 | **7.00** | 6.20 | 5.60 |
| feedback & state | **7.38** | 5.63 | 7.00 | **7.50** | **7.40** | 5.20 | 5.60 |
| keyboard & accessibility | **6.63** | 5.50 | 5.67 | 5.67 | **6.80** | 5.60 | 5.20 |
| aesthetics & delight | **7.75** | 5.63 | 4.83 | **8.17** | **7.80** | 6.20 | 7.60 |
| onboarding (first run) | | | | | **7** | 6 | 3 |
| mobile (phone) | | | | | **8** | 5 | 4 |
| **overall** | **7.71** | 5.89 | 6.48 | **7.40** | **7.42** | 5.98 | 5.84 |

Over every scenario each app did: Brulion 7.29 (19), Obsidian 5.88 (13), T3 Code 6.26 (11).
**Brulion beats Obsidian clearly on notes and both on the shared screens, and loses to T3 Code on the
agent threads by 0.92** — on every one of the six agent scenarios, by the most on aesthetics (4.83 vs
8.17), consistency and clarity, while it wins on efficiency and navigation. Obsidian is judged as it
ships (core plugins only): its `tasks` score (3.38) counts a missing task view and calendar.

| Scenario | Brulion | Obsidian | T3 Code | Steps B / O / T | Winner |
|---|---:|---:|---:|---|---|
| first-run | 7.44 | 6.33 | 5.00 | 7 / 9 (3 estimated) / 6 | Brulion |
| open-edit | 7.75 | 6.13 | – | 4 / 4 | Brulion |
| outline | 7.75 | 6.13 | – | 6 / 7 | Brulion |
| link-backlinks | 8.00 | 6.13 | – | 7 / 7 | Brulion |
| daily | 7.88 | 6.13 | – | 4 / 4 | Brulion |
| switcher | 8.13 | 6.75 | – | 3 / 3 | Brulion |
| search | 7.63 | 6.25 | – | 3 / 3 | Brulion |
| palette | 7.63 | 7.00 | 7.38 | 5 / 5 / 3 | Brulion |
| tasks | 8.25 | 3.38 | – | 2 / 3 (no calendar) | Brulion |
| settings | 8.13 | 6.13 | 6.75 | 3 / 3 / 4 | Brulion |
| theme | 6.13 | 6.25 | 7.38 | 5 / 5 / 6 | **T3 Code** |
| keyboard | 6.25 | 6.25 | – | 20 (2 mouse) / 19 | tie |
| agent-start | 6.63 | – | 7.38 | 4 / 3 (+2 setup) | **T3 Code** |
| agent-stream | 5.63 | – | 7.50 | 0 / 0 | **T3 Code** |
| agent-approve | 7.00 | – | 7.13 | 1 / 1 | **T3 Code** |
| agent-diff | 6.50 | – | 7.13 | 1 / 2 | **T3 Code** |
| agent-terminal | 6.38 | – | 7.50 | 4 / 4 | **T3 Code** |
| agent-switch | 6.75 | – | 7.75 | 2 / 2 | **T3 Code** |
| phone | 7.67 | 4.78 | 5.22 | 9 / 8 / 4 | Brulion |

Steps: Brulion's are as short as Obsidian's or shorter everywhere but the keyboard-only flow (two
mouse clicks where no key starts writing) and the phone (one more tap: Search opens without the
keyboard in its field); T3 Code's palette makes a thread in 3. **Time to first paint** (median over
the runs, with the three apps running side by side on the machine, so noisy): Brulion's remote
control answers 1.4 s after the process starts, the notebook idle 2.1 s, its background views built
5.6 s; Obsidian's window 5.3 s, its workspace laid out 6.3 s; T3 Code's server ready 10.6 s (its
first start migrates a database and probes providers), its web client's first contentful paint 0.15 s
after navigation.

**Old look vs new look** (`desktop-dark-old`, not judged): the same steps in every scenario; the new
look's agent thread is the one that overlaps (gap 1) — the old look's composer stays in its column.

### Brulion's gaps, ranked

Ranked by what they cost in the scores and how many judges named them; each with the screen, why it
loses and the fix (QML under `src/app/qml/` unless a path says otherwise). Gaps 1–7 are the agent
threads, where Brulion loses to T3 Code.

1. **The Changes panel overlaps the thread (new look).** Every agent scenario, named by every judge
   of them: the user's bubble runs under the panel's branch label, the composer's mic and send button
   go under the panel, the panel's footer (Commit…, Revert this turn…, Revert to before Turn N…) sits
   on the composer's send button and the "Local / branch" strip, "Publish…" covers the branch name.
   T3 Code's diff panel shrinks the chat column. Fix: in `code/CodeView.qml` lay the thread and the
   right panel out side by side (the thread's width ends at the panel's left edge); in
   `views/ChatView.qml` the T3-style column (`columnWidth: Theme.measureList`, line 83), the composer
   card and its `contextStrip` take `min(measure, available width)` and elide the branch;
   `gitpanel/GitChangesPanel.qml`'s action row stays inside the panel (wraps to two rows).
2. **No live plan or progress while the agent works.** The tool calls fold into one line under the
   streaming answer (moving above it when done), the plan is never shown, no elapsed time; T3 Code
   shows "Working for N s", the plan's "Tasks 2/3 · Run the tests", the running command, then folds
   them. Fix: `views/ChatView.qml`'s work-log line: while the turn runs, a header "Working for N s"
   with the ACP plan as a checklist and the current tool call expanded, above the answer, in the same
   place after it ends (collapsed); the plan entries are in the turn's state already (`chatLive`
   `plan`).
3. **"No changes in this turn" while the turn has edited a file.** While the agent works the Changes
   panel polls git every 2 s (`pollInterval`) and does not look when an edit tool call completes, so
   it shows its empty state while the work log already says "edited 1 file". Fix:
   `code/CodeView.qml` refreshes the panel (`gitpanel/GitChangesPanel.qml`, turn mode) on every
   completed edit tool call of the running turn, and the panel says "Turn in progress…" instead of
   the empty state until the turn ends.
4. **The approval card prints the tool call's input as raw JSON** (`{"command": …, "description":
   …}` under "Bench Agent asks: python3 -m unittest -q"). Fix: `src/core/acp/acp.cpp`
   `readPermission()` (lines 578–583): for an `execute` call give `description` as a sentence and
   `command` as one monospace line, for other kinds `key: value` lines, the raw JSON behind a
   "Details" disclosure in `views/ChatView.qml`'s question card (`chatQuestionDetails`). Keep the big
   "Allow once / Always allow / Reject" buttons the judges preferred over T3 Code's text links.
5. **Agenci opens a notes conversation, not the project.** The rail's Agenci lands on "Ask about your
   notes"; the way to a project thread is a 16-px "+" on the project's row. T3 Code opens on "What
   should we build in pantry?". Fix: `shell/ShellRail.qml` (`railAgents`) and `code/CodeView.qml`:
   open the last thread (or the last project's new thread) and put a labelled "New thread in <project>"
   in Agenci's empty state; `code/CodeProjectSection.qml` keeps the "+" but adds the label on hover
   and a 32-px target.
6. **Thread rows: names cut by times, the running thread listed twice.** "2026-12-04 Add tablespo…"
   under Working and "Add tablespoons t… Approve" under the project. Fix: `code/CodeThreadRow.qml`,
   `code/AgentsThreadRow.qml`, `code/CodeSidebar.qml`: one row per thread with its live state as a
   chip, the time on the second line (or relative and shorter), no date prefix in the title, the full
   title on hover.
7. **The terminal shows no cursor after Ctrl+J.** Nothing says where typing goes (T3 Code draws a
   block caret). Fix: `src/app/terminal/terminalview.cpp` draws the block cursor (hollow when
   unfocused), `TerminalPanel` gives the new terminal the focus and marks its tab.
8. **Keyboard dead ends: no key starts writing in a new page or in today's journal.** After Ctrl+N →
   title → Enter the page shows "Start writing" without a caret; Ctrl+J opens today without one
   (docs/REDESIGN.md flow 2 promises "the caret ready on the desktop"). Obsidian does both by keyboard.
   Fix: `shell/ShellNewPageDialog.qml` and `views/PageView.qml`: a page created from the dialog opens
   editing its first block; `views/JournalsView.qml` / `content/ContentJournalDay.qml`: Ctrl+J puts
   the caret in a new empty block at the end of today; Enter or Down on a focused page starts editing.
9. **The palette finds nothing for "theme" and preselects noise.** "theme" lists ten fuzzy matches
   with "Start or stop task timer" first; "Toggle dark mode" is found only by "dark". Fix:
   `src/app/shell/commandmodel.cpp` (line 451): keywords for commands (`theme.toggle`: theme,
   appearance, light, dark; Settings → Appearance as a palette row), titles that say the result
   ("Switch to light theme" / "Switch to dark theme"); `components/BCommandPalette.qml`: rank keyword
   hits first, do not preselect a weak fuzzy match, "No command matches" instead.
10. **A view built in the background takes the focus from an open palette or dialog.** For several
    seconds after the start (until the shell has built its views, 5–8 s), a palette opened stays open
    without the keyboard: typing goes nowhere, Escape does not close it. The shell's views are built
    ahead while hidden (`ShellRouteView.preload()`); a view that takes the focus while hidden makes
    `KeptLoader.hiddenFocused` → `focusShownView()` move it to the shown view, away from the popup.
    Fix: `shell/ShellRouteView.qml` (lines 141 and 611–619): leave the focus alone while a popup that
    takes it is shown (`DeviceInfo.focusPopupShown`), and keep preloaded views from asking for focus
    until shown; a test: open the palette 1 s after start and type.
11. **"New page" from the palette asks a second dialog.** Title, folder and a note mode named after
    other apps ("like Obsidian", "like Logseq"), its disabled Create in low-contrast coral. Obsidian
    and T3 Code create at once. Fix: the palette's `page.new` with typed text creates the page in the
    notebook's default mode and opens it editing (Shift+Enter: the dialog); in
    `shell/ShellNewPageDialog.qml` the modes described in plain words and the disabled button neutral.
12. **Search shows raw Markdown and one hit per note; opening a hit selects a whole block.** Snippets
    like `| Paint (gallon) | 45 | 6 | =[Price]*[Qty] |`, only the first of a note's four matches; the
    opened note selects the whole table in a heavy amber fill. Fix: `views/SearchView.qml` renders
    snippets as the note does (REDESIGN "Search": `BRichText`, cells as text) with "+3 more in this
    note"; the page highlights the matched word briefly instead of selecting the block (the flash of
    `line`/`blockId` routes in `views/PageView.qml`).
13. **Spell-check marks unedited text and other languages.** Red underlines under every Spanish word
    of a language note, under "Ctrl", "Brulion's", "Middlemarch" in the journal. Fix:
    `editor/BlockText.qml` / `editor/InlineEditor.qml`: spell-check only the block being edited,
    follow a note's `lang` property, skip words that are page titles.
14. **Appending to a block with a block id puts the text after the id.** The end click (and End)
    lands after the hidden ` ^budget1`; the sentence is appended after it and the id shows mid-text,
    breaking `((references))` (Obsidian does the same — no gap to it, but an easy win). Fix: the
    editor's caret mapping (`editor/BlockText.qml`, `PageController`): treat a trailing ` ^id` as
    atomic, the end position before it, text inserted there keeps the id at the end.
15. **Uppercase labels and unexplained marks against the design system.** The side panel's section
    labels (OUTLINE, BACKLINKS, LOCAL GRAPH: small grey caps), the phone journal's "TODAY · FRIDAY"
    eyebrows, an unexplained coral dot and a mono "tomorrow 17:30" in the margin. DESIGN.md's Sentence
    Case Rule forbids the caps; the judges read the marks as noise. Fix:
    `content/ContentPanelSection.qml:63` and `content/ContentJournalDay.qml:261` (and the other
    `Font.AllUppercase` labels: `editor/SuggestionPopup.qml`, `editor/QueryBlockView.qml`,
    `editor/DatabaseView.qml`, `planning/Calendar*.qml`) in sentence case at Label size with AA
    contrast; the margin's edited-block dot and ticks get their tooltip and accessible description
    (DESIGN.md "The margin": "a long press names them") and the label in Inter, only the time in mono.

Also named, smaller: the calendar's month cells cut titles to a few letters (REDESIGN "Calendar":
dots and counts in a cell, titles in the day panel — `planning/CalendarMonthGrid.qml`); the link
suggestions put "Create page "Rec"" above the matching page (`editor/SuggestionPopup.qml`); the
first run's empty-state text stays under the first note typed (`views/JournalsView.qml`); Settings →
Appearance's "New look" switch reads like a developer flag (`views/SettingsView.qml`); the status
bar's word count does not change while typing; on the phone, Search opens without the keyboard in its
field (`views/SearchView.qml`). Where Brulion already wins, the judges named: rendered tables and
calculations where Obsidian shows formulas, the context panel (backlinks, outline, local graph), the
task view and calendar, Settings → Appearance's text size, the phone's bottom bar, the onboarding.

### Re-running

```sh
scripts/ux-bench/run-round.sh --round 2 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 2 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-2 tests/ux-bench/round-2   # MAGICK=…
```

Compare round 2's tables with these; a fix of the harness (not of an app) is judged again with
`pack.mjs --only … --prefix …` and noted here.

### Not done in round 1

* Contrast and target sizes are judged from the screenshots, not measured: the older benchmark's
  metrics (`tests/app/uibench/`, `brulion-uimetrics`, `--dump-layout`) could add them to the task
  shots in a later round.
* Obsidian's first run is not fully driven: its vault location comes from the system's folder
  dialog (3 steps counted as estimated, the empty vault then opened as it would be).
* The judges see the apps' own names on some screens (a welcome screen, a title) and are blind to
  which app is ours, not to the products.
* T3 Code's agents are not the ones a user would sign in to (Claude, Codex): the scripted agent stands
  in for them in both apps, so model quality and speed are not compared — only the UI around them.
* Light and old-look variants are shot, not judged; Windows, Android and the browser are not covered.

## Round 2

**2026-12-04.** Brulion: the integration branch `t3/rust-rewrite-ui-benchmark` at `dfdf008e9` (the
round-1 fixes: A1 the agent's thread, A2 the Code mode frame, B keyboard/palette/theme/search, A3
syntax colours, ruled tables and the phone's agent scenarios), built with Clang (`build-clang`,
Debug), new look, dark; harness and results on branch `t3/ux-benchmark-round-2`. The competitors
again, the same versions as round 1: Obsidian 1.15.0 (nixpkgs, core plugins only), T3 Code 0.1.13
(Chrome for Testing 156 headless shell, build 1248). 19 scenarios, 9 judges (Claude Opus, packets
`j01`–`j09`, three judges per scenario, the same seed as round 1); no scenario was judged again: the
two harness artefacts found when looking at the runs (above, "Steps the app made unnecessary") were
fixed and Brulion's `daily` and six agent scenarios made again (every variant) before packing. Every
problem the judges named for Brulion was checked against its run: all are the app's (none a harness
artefact). One judge (`j03`) ran a short command on its own votes file to drop stray empty entries
and check it parses; it read nothing else and its votes are kept. Data: `tests/ux-bench/round-2/`
(as round 1: the judged runs as WebP with `result.json`, Brulion's old look, `results.md`/`results.json`,
`judging/key.json` and the votes); the light variants and the phone's agent scenarios stay in
`~/.cache/brulion-ux-bench/round-2/runs/`.

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.00** | 5.25 | **7.33** | 7.17 | **8.00** | 6.00 | 7.20 |
| consistency | **7.88** | 6.63 | **7.83** | 7.17 | **8.00** | 6.60 | 7.20 |
| density & clarity | **8.00** | 4.88 | **7.33** | 7.00 | **8.00** | 5.20 | 6.40 |
| navigation & wayfinding | **8.50** | 6.63 | **8.00** | 7.00 | **8.40** | 6.20 | 6.20 |
| efficiency (steps) | **8.75** | 6.50 | **8.80** | 8.00 | **8.20** | 6.00 | 5.60 |
| feedback & state | **8.00** | 5.38 | **8.00** | 6.67 | **8.60** | 5.20 | 5.20 |
| keyboard & accessibility | **6.75** | 5.38 | **7.33** | 5.17 | **7.00** | 5.60 | 5.40 |
| aesthetics & delight | **8.00** | 5.38 | 7.17 | **7.67** | **8.00** | 5.80 | 7.60 |
| onboarding (first run) | | | | | **8** | 5 | 3 |
| mobile (phone) | | | | | **8** | 6 | 5 |
| **overall** | **7.99** | 5.75 | **7.72** | 6.98 | **8.02** | 5.76 | 5.88 |

Over every scenario each app did: Brulion 7.93 (19), Obsidian 5.72 (13), T3 Code 6.14 (11).

**Brulion now beats both apps in every category but one: aesthetics on the agent threads, where T3
Code leads 7.67 to 7.17 (−0.50).** It wins 18 of the 19 scenarios and loses one, `agent-start`, by
0.62 (6.88 vs 7.50). Per scenario and category it is behind in eight cells, all on T3 Code's side:
`agent-start` hierarchy (6 vs 9), clarity (6 vs 8), consistency (7 vs 8) and aesthetics (6 vs 8);
aesthetics in `agent-diff`, `agent-terminal` and `agent-switch` (7 vs 8 each), hierarchy in
`agent-switch` (7 vs 8) and efficiency in `palette` (8 vs 9: T3 Code makes a thread in 3 steps,
Brulion a named page in 5).

**Change from round 1** (round 1 → round 2):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.00 → 8.00 | 5.88 → 5.25 | 6.50 → 7.33 (+0.83) | 7.67 → 7.17 | 7.80 → 8.00 | 6.40 → 6.00 | 7.20 → 7.20 |
| consistency | 7.88 → 7.88 | 6.50 → 6.63 | 5.83 → 7.83 (+2.00) | 7.67 → 7.17 | 7.80 → 8.00 | 7.00 → 6.60 | 7.40 → 7.20 |
| clarity | 7.75 → 8.00 | 5.00 → 4.88 | 6.33 → 7.33 (+1.00) | 7.67 → 7.00 | 6.60 → 8.00 (+1.40) | 5.80 → 5.20 | 6.20 → 6.40 |
| navigation | 8.38 → 8.50 | 6.50 → 6.63 | 7.50 → 8.00 | 7.33 → 7.00 | 8.00 → 8.40 | 6.40 → 6.20 | 6.60 → 6.20 |
| efficiency | 7.88 → 8.75 (+0.87) | 6.50 → 6.50 | 8.17 → 8.80 | 7.50 → 8.00 | 7.00 → 8.20 (+1.20) | 6.20 → 6.00 | 5.60 → 5.60 |
| feedback | 7.38 → 8.00 (+0.62) | 5.63 → 5.38 | 7.00 → 8.00 (+1.00) | 7.50 → 6.67 | 7.40 → 8.60 (+1.20) | 5.20 → 5.20 | 5.60 → 5.20 |
| accessibility | 6.63 → 6.75 | 5.50 → 5.38 | 5.67 → 7.33 (+1.66) | 5.67 → 5.17 | 6.80 → 7.00 | 5.60 → 5.60 | 5.20 → 5.40 |
| aesthetics | 7.75 → 8.00 | 5.63 → 5.38 | 4.83 → 7.17 (+2.34) | 8.17 → 7.67 | 7.80 → 8.00 | 6.20 → 5.80 | 7.60 → 7.60 |
| onboarding | | | | | 7 → 8 | 6 → 5 | 3 → 3 |
| mobile | | | | | 8 → 8 | 5 → 6 | 4 → 5 |
| **overall** | 7.71 → **7.99** | 5.89 → 5.75 | 6.48 → **7.72 (+1.24)** | 7.40 → 6.98 | 7.42 → **8.02** | 5.98 → 5.76 | 5.84 → 5.88 |

The competitors ran the same versions and the same steps, so their moves (T3 Code −0.42 on the agent
threads, Obsidian −0.14 on notes) are the judges' noise plus relative judging: the judges score the
apps side by side, and against Brulion's approval card T3 Code's inline "Approve / Decline" text links
were now named a weakness by every judge of `agent-approve` and `agent-stream` (7.13 → 6.25, 7.50 →
6.57). Brulion's own gains are larger than that drift everywhere they matter.

| Scenario | Brulion | Obsidian | T3 Code | Round 1 (B / O / T) | Steps B / O / T | Winner |
|---|---:|---:|---:|---|---|---|
| first-run | 7.67 | 5.78 | 5.33 | 7.44 / 6.33 / 5.00 | 7 / 9 (3 estimated) / 6 | Brulion |
| open-edit | 8.13 | 5.88 | – | 7.75 / 6.13 | 4 / 4 | Brulion |
| outline | 7.63 | 6.13 | – | 7.75 / 6.13 | 6 / 7 | Brulion |
| link-backlinks | 7.88 | 6.25 | – | 8.00 / 6.13 | 7 / 7 | Brulion |
| daily | 8.00 | 5.88 | – | 7.88 / 6.13 | **3** / 4 | Brulion |
| switcher | 8.38 | 6.75 | – | 8.13 / 6.75 | 3 / 3 | Brulion |
| search | 8.00 | 6.00 | – | 7.63 / 6.25 | 3 / 3 | Brulion |
| palette | 8.00 | 6.25 | 7.63 | 7.63 / 7.00 / 7.38 | 5 / 5 / 3 | Brulion |
| tasks | 8.13 | 3.13 | – | 8.25 / 3.38 | 2 / 3 (no calendar) | Brulion |
| settings | 8.25 | 6.38 | 6.38 | 8.13 / 6.13 / 6.75 | 3 / 3 / 4 | Brulion |
| theme | **8.38** | 5.88 | 6.50 | 6.13 / 6.25 / 7.38 | **3** / 5 / 6 | Brulion (was T3 Code) |
| keyboard | **7.75** | 6.00 | – | 6.25 / 6.25 | **16 (no mouse)** / 19 | Brulion (was a tie) |
| agent-start | 6.88 | – | **7.50** | 6.63 / 7.38 | **3** / 3 (+2 setup) | **T3 Code** |
| agent-stream | **8.14** | – | 6.57 | 5.63 / 7.50 | 0 / 0 | Brulion (was T3 Code) |
| agent-approve | **8.25** | – | 6.25 | 7.00 / 7.13 | 1 / 1 | Brulion (was T3 Code) |
| agent-diff | **7.75** | – | 6.88 | 6.50 / 7.13 | 1 / 2 | Brulion (was T3 Code) |
| agent-terminal | **7.63** | – | 7.25 | 6.38 / 7.50 | 4 / 4 | Brulion (was T3 Code) |
| agent-switch | **7.63** | – | 7.25 | 6.75 / 7.75 | 2 / 2 | Brulion (was T3 Code) |
| phone | 7.89 | 4.89 | 5.56 | 7.67 / 4.78 / 5.22 | 9 / 8 / 4 | Brulion |

Steps: the keyboard-only flow needs no mouse any more (16 keys: a new page and Ctrl+J both leave the
caret ready), the theme takes 3 (the palette's "theme" finds "Switch to light theme" first), the
daily note 3 (the caret waits at today's end) and a new agent thread 3 (Agents opens pantry's new
thread with the field focused). The phone still needs one tap more than Obsidian (Search opens without
the keyboard in its field) and the phone's new thread one more tap (its field takes no keyboard after
Agents; not judged). **Time to first paint** (medians, with the three apps and other sessions' builds
running on the machine — the load average was about 35, so noisier than round 1): Brulion's remote
control and the notebook ready 2.1 s after the process starts, idle 2.8 s, its background views built
11.4 s (5.6 s in round 1; the load); Obsidian's window 6.5 s, its workspace 7.5 s; T3 Code's server
7.0 s, its first contentful paint 0.12 s after navigation.

**What moved, and why** (the judges' words):

* **The agent threads (+1.24, 6 of 6 scenarios won, from 0 of 6).** The Changes panel sits beside the
  thread instead of over it (round 1's gap 1, named by every judge then; by none now); the live
  "Working for N s" block with "Plan: 2 of 3 done" and checkmarks ("the plan shows a checkmark per
  step", j06); the approval as "a framed card with a solid Allow once button, 1/2/3 key hints and a
  visible focus ring" (j04) where T3 Code has "tiny inline Approve/Decline text links" (j08) — the
  card won `agent-approve` and `agent-stream` with every judge; "one click shows the diff with Stage
  and Revert" where T3 Code needs a popover and an expand (`agent-diff`); the terminal "opens as a
  labelled bench-shell tab with add/split controls" where T3 Code's "has no header or label"; the turn
  summary "Worked for 18 s · Read 1 file · edited 1 file · ran 1 command" and "No changes in this turn"
  (`agent-switch`).
* **Theme (+2.25) and keyboard (+1.50).** "Typing theme puts Switch to light theme first, so it takes
  3 steps" (j03, j05, j07); the Tab focus ring "is a clear blue outline" and "Ctrl+J opens today's
  journal directly" with the caret, where Obsidian's ring is "barely visible" and its journal needs the
  palette (j01, j06, j09).
* **Shared screens (+0.60) and notes (+0.28).** Search's "rendered snippets grouped by note" with "+3
  more in this note" and the "1 of 4" find bar (gap 12), the palette's new page that opens at once with
  a "Renamed to Ideas" toast (gap 11), the caret before ` ^budget1` ("the typed sentence lands before
  the anchor", j02, j06, j07 — gap 14, where Obsidian now loses for putting it after), no more caps
  labels, Settings' text size in view.

### Brulion's gaps, ranked

Where Brulion is still not first (a scenario or a category of one), ranked by the score it costs and
how many judges named it; then the smaller problems the judges named where Brulion already wins. QML
under `src/app/qml/` unless a path says otherwise.

1. **A new thread shows an empty Changes panel and an orange "Publish…" beside an off-centre
   composer** (`agent-start`, lost 6.88 vs 7.50; hierarchy 6 vs 9, clarity 6 vs 8, aesthetics 6 vs 8;
   named by all three judges). "An empty Changes panel ('No changes') takes about 40% of the width,
   pushing the composer into a narrow column at the bottom" (j02); "a bright orange Publish button
   competes with the composer" (j05); "the composer and empty state sit low in the left half while an
   empty Changes panel and an orange Publish… button take the right half" (j07). T3 Code's new thread
   is "calm and centred: one big question naming the project, a composer under it". Fix:
   `code/CodeView.qml` (`rightPanel`, `changesOpen`, line ~1173): on a thread with no turn yet and a
   clean working tree keep the right panel closed (the header's Changes toggle stays, with a count
   badge once files change) and open it by itself on the first turn that edits a file; the new thread's
   empty state and composer centred vertically in the full width (T3's layout). In
   `gitpanel/GitChangesPanel.qml` "Publish…" (and "Commit…" while nothing is staged) as a quiet
   secondary button, the accent kept for the one primary action. Also named: the composer's meta
   ("Bench Agent · Bench Large", "Ask first", "Local", "main") and the empty state's paragraph are small
   grey text — 12–13 px at AA contrast (`views/ChatView.qml`'s composer foot).
2. **The thread's title twice: the top bar and the breadcrumb row under it** (every agent scenario;
   named by six judges in `agent-switch`, `agent-terminal`, `agent-approve`, `agent-stream`; costs
   hierarchy in `agent-switch`, 7 vs 8, and the row the terminal needs). "The thread title is repeated
   in the top bar and again in the breadcrumb row" (j01); T3 Code has "one title in the breadcrumb".
   Fix: in Agenci the top bar (`shell/ShellTopBar.qml`, `bar.title`) shows the breadcrumb `pantry /
   Add tablespoons…` itself and `code/CodeView.qml`'s header row (`codeHeader`) keeps only its tools
   (editor, scripts, terminal and Changes toggles), on the top bar's line where there is room — one
   row less over the thread.
3. **The diff has no syntax colours and a faint added line** (`agent-diff` aesthetics 7 vs 8; j01,
   j09). "The diff is monochrome; only a faint green row marks the added line"; T3 Code's is "a
   pleasant syntax-coloured diff". Fix: `gitpanel/GitDiffView.qml` / `components/BDiffView.qml`: the
   lines through the same highlighter as the chat's code blocks (A3), by the file's extension; a
   stronger added/removed tint with a 2-px gutter bar; "Revert…" styled as the destructive action and
   set apart from "Stage" (j05).
4. **The terminal's screen is busy and its dark red is dim** (`agent-terminal` aesthetics 7 vs 8;
   j03, j05, j09). "The chat and composer get squeezed upward a lot, and the red 'modified' line is dim
   on black"; "the title appears twice … and Commit/Revert buttons in orange compete with the
   terminal". Fix: `src/app/terminal/terminalview.cpp` `defaultAnsiColors(dark)`: the dark palette's
   red/green/blue at ≥ 4.5:1 on the terminal's background; gap 2's single title row; the Changes
   panel's footer buttons quiet (gap 1).
5. **The thread list spends room on empty groups and marks the selection faintly** (`agent-switch`
   hierarchy and aesthetics 7 vs 8; j01, j06, j07). "The sidebar spends room on empty groups ('Notes —
   No conversations yet', 'No project — No threads yet'); the thread name is truncated"; "the selected
   thread's highlight is subtle". Fix: `code/CodeSidebar.qml` / `code/CodeProjectSection.qml`: hide a
   group without threads (the "+" stays on the project's row and in "New thread in …"), and
   `code/CodeThreadRow.qml`: the selected row with the accent bar on its left edge and a stronger fill,
   the title's full text on hover.
6. **The palette's new page takes two more steps than T3 Code's thread** (`palette` efficiency 8 vs
   9; j01, j08). Ctrl+K, "new page", Enter, then the title and Enter again (5); T3 Code's palette
   makes a thread in 3. Also "the selected 'Untitled' title uses a dark red selection on black with a
   heavy outlined field, poor contrast" (j01). Fix: `src/app/shell/commandmodel.cpp` /
   `components/BCommandPalette.qml`: text after a command that takes a name ("new page Ideas") becomes
   its argument — Enter creates and opens "Ideas" in one step; `views/PageView.qml`'s new-page title:
   the selection in the accent's light tint at AA contrast, no boxed field.

Also named, where Brulion already wins: **search opens a hit with the whole table in a heavy amber
frame** and the matched word not marked inside it (j01, j04, j09 — `views/PageView.qml`'s flash of the
found block: mark the matched run, outline the block lightly); **the calendar's chips cut to a few
characters** in ~10-px text (j02, j04, j09 — `planning/CalendarMonthGrid.qml`, REDESIGN "Calendar":
dots and counts, titles in the day panel); **the margin's red dot by the edited block has no label**
(j04, j05, j08 — DESIGN.md "The margin": its tooltip and accessible description, a long press names
it); **a folded item is marked only by a faint ring** (j03, j04, j08 — `editor/` fold: a child count
or "…"); **"Create page "Rec"" still leads the link suggestions above the highlighted match** (j02,
j04, j08 — `editor/SuggestionPopup.qml`'s `defaultIndex` rule: put it last); **Ctrl+N's dialog asks
for a note mode every time** (j01, j06, j09 — `shell/ShellNewPageDialog.qml`: create in the
notebook's mode at once, the mode in the page; and in Document mode Enter-separated lines are
paragraphs, not a list); **the first run shows a second "Welcome to Brulion" after the four-step
intro, asks file-name formats before any writing, keeps "Your journal starts today" under the first
note and counts "Pages 0"** (j03, j06, j08 — `views/JournalsView.qml`, the intro's notebook step);
**small low-contrast secondary text** in the palette's key-hint footer, the status bar, the linked
references' context lines and, in light, the margin's amber "tomorrow 17:30" (j02, j03, j05, j07); the
Flashcards badge "10" overlaps the rail's icon (j05); Settings → Appearance's "New look" switch "a
redesign in progress, jargon" (j06). Where Brulion wins, the judges named: the approval card, the live
plan, the side-by-side Changes panel with Stage/Revert per hunk, the turn summary, the labelled
terminal tab, rendered tables and calculations, the context panel (backlinks, outline, local graph),
the task view and calendar, the palette's "theme", the clear focus ring, the phone's bottom bar,
drawer and edit toolbar.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 3 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 3 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-3 tests/ux-bench/round-3   # MAGICK=…
```

Before judging, look at Brulion's runs (step counts against what the screens show): a fix that makes a
step unnecessary leaves the driver doing it, as round 2's two artefacts did.

## Round 3

**2026-12-04.** Brulion: the integration branch `t3/rust-rewrite-ui-benchmark` at `807fe438f` (the
round-2 fixes: C1 the agents' threads — the Changes panel closed until something changes, a new
thread's question and composer centred, one title row, a syntax-coloured diff, Revert apart from
Stage, readable ANSI colours, empty thread groups hidden, the current thread with a coral bar; C2 the
notes and the shell — "new page Ideas" in the palette, Ctrl+N at once, a search hit's cell marked,
calendar titles on two lines, the margin dot labelled "editing", "Create page" last, one welcome, AA
secondary text), built with Clang (`build-clang`, Debug), new look, dark; harness and results on
branch `t3/ux-benchmark-round-3`. The competitors again in the same versions: Obsidian 1.15.0
(nixpkgs, core plugins only), T3 Code 0.1.13 (Chrome for Testing headless shell, build 1248). 19
scenarios, 9 judges (Claude Opus, packets `j01`–`j09`, three judges per scenario, the same seed as
rounds 1 and 2). The driver changes C2 made (above, "Steps the app made unnecessary (round 3)") were
already in; looking at every Brulion run (the 17 desktop scenarios, the phone scenario and the six
agent scenarios on the phone, light and old look too) found no failed step and no harness artefact,
so nothing was run or judged again. Every problem the judges named for Brulion was checked against
its run: all are the app's, except one judge's claim (`j09`) that the terminal's `modified:` line is
"dark red on black" — it is `#FF7B84` on `#16171B`, 7.2:1. Two judges touched their own votes file:
`j06` removed a stray key by hand, `j07` ran `sed` and `python3` on it to drop `"C": null` entries and
check it parses; neither read anything else, and their votes are kept. Data: `tests/ux-bench/round-3/`
(as rounds 1–2).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.50** | 5.38 | **8.17** | 6.83 | **8.00** | 6.00 | 7.00 |
| consistency | **8.00** | 6.38 | **8.00** | 6.50 | **8.20** | 6.60 | 7.40 |
| density & clarity | **8.38** | 4.75 | **8.00** | 6.67 | **8.00** | 5.20 | 6.40 |
| navigation & wayfinding | **8.63** | 6.63 | **8.00** | 7.00 | **8.60** | 6.20 | 6.20 |
| efficiency (steps) | **8.63** | 6.38 | **8.80** | 8.00 | **8.80** | 5.40 | 5.20 |
| feedback & state | **8.38** | 5.13 | **8.00** | 6.17 | **8.60** | 5.60 | 5.60 |
| keyboard & accessibility | **6.88** | 5.38 | **7.17** | 5.67 | **7.00** | 5.80 | 5.40 |
| aesthetics & delight | **8.50** | 5.50 | **8.00** | 7.00 | **8.00** | 5.80 | 7.20 |
| onboarding (first run) | | | | | **8** | 5 | 3 |
| mobile (phone) | | | | | **8** | 6 | 5 |
| **overall** | **8.24** | 5.69 | **8.02** | 6.73 | **8.12** | 5.76 | 5.84 |

Over every scenario each app did: Brulion 8.11 (19), Obsidian 5.69 (13), T3 Code 6.02 (11).

**Brulion now beats both apps in every category of every group and in all 19 scenarios** — for the
first time also aesthetics on the agent threads (8.00 vs 7.00) and `agent-start` (7.75 vs 6.75). The
closest category margins are +0.80 (agents' efficiency, the shared screens' consistency and
aesthetics); the closest scenarios are `agent-switch` (+0.62 over T3 Code) and `palette` (+0.63 over
T3 Code). Per scenario and category Brulion is behind in **no** cell (eight in round 2) and level in
16: `agent-switch` hierarchy, navigation, efficiency and accessibility; `palette` hierarchy,
consistency, clarity and aesthetics (vs T3 Code); aesthetics in `settings` and `theme` (vs T3 Code);
`agent-start` hierarchy, `agent-approve` navigation and `agent-terminal` efficiency (vs T3 Code);
`open-edit` navigation and efficiency and `switcher` efficiency (vs Obsidian). Its weakest category
is still accessibility (6.88 / 7.17 / 7.00; 6 in `outline` and `tasks`).

**Change from round 2** (round 2 → round 3):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.00 → 8.50 (+0.50) | 5.25 → 5.38 | 7.33 → 8.17 (+0.84) | 7.17 → 6.83 | 8.00 → 8.00 | 6.00 → 6.00 | 7.20 → 7.00 |
| consistency | 7.88 → 8.00 | 6.63 → 6.38 | 7.83 → 8.00 | 7.17 → 6.50 | 8.00 → 8.20 | 6.60 → 6.60 | 7.20 → 7.40 |
| clarity | 8.00 → 8.38 | 4.88 → 4.75 | 7.33 → 8.00 (+0.67) | 7.00 → 6.67 | 8.00 → 8.00 | 5.20 → 5.20 | 6.40 → 6.40 |
| navigation | 8.50 → 8.63 | 6.63 → 6.63 | 8.00 → 8.00 | 7.00 → 7.00 | 8.40 → 8.60 | 6.20 → 6.20 | 6.20 → 6.20 |
| efficiency | 8.75 → 8.63 | 6.50 → 6.38 | 8.80 → 8.80 | 8.00 → 8.00 | 8.20 → 8.80 (+0.60) | 6.00 → 5.40 | 5.60 → 5.20 |
| feedback | 8.00 → 8.38 | 5.38 → 5.13 | 8.00 → 8.00 | 6.67 → 6.17 | 8.60 → 8.60 | 5.20 → 5.60 | 5.20 → 5.60 |
| accessibility | 6.75 → 6.88 | 5.38 → 5.38 | 7.33 → 7.17 | 5.17 → 5.67 | 7.00 → 7.00 | 5.60 → 5.80 | 5.40 → 5.40 |
| aesthetics | 8.00 → 8.50 (+0.50) | 5.38 → 5.50 | 7.17 → 8.00 (+0.83) | 7.67 → 7.00 | 8.00 → 8.00 | 5.80 → 5.80 | 7.60 → 7.20 |
| onboarding | | | | | 8 → 8 | 5 → 5 | 3 → 3 |
| mobile | | | | | 8 → 8 | 6 → 6 | 5 → 5 |
| **overall** | 7.99 → **8.24** | 5.75 → 5.69 | 7.72 → **8.02** | 6.98 → 6.73 | 8.02 → **8.12** | 5.76 → 5.76 | 5.88 → 5.84 |

The competitors ran the same versions and steps again; their moves (T3 Code −0.25 on the agent
threads, Obsidian −0.06 on notes) are the judges' noise and relative judging, as in round 2. Brulion's
only fall is the agents' accessibility (−0.16: `agent-stream` 8 → 7, its small grey Thoughts line and
Changes-panel metadata).

| Scenario | Brulion | Obsidian | T3 Code | Round 2 (B / O / T) | Steps B / O / T | Winner, margin |
|---|---:|---:|---:|---|---|---|
| first-run | 7.78 | 5.67 | 5.11 | 7.67 / 5.78 / 5.33 | **5** / 9 (3 estimated) / 6 | Brulion +2.11 |
| open-edit | 8.38 | 5.88 | – | 8.13 / 5.88 | 4 / 4 | Brulion +2.50 |
| outline | 7.88 | 6.13 | – | 7.63 / 6.13 | 6 / 7 | Brulion +1.75 |
| link-backlinks | 8.38 | 6.25 | – | 7.88 / 6.25 | 7 / 7 | Brulion +2.13 |
| daily | 8.38 | 6.25 | – | 8.00 / 5.88 | 3 / 4 | Brulion +2.13 |
| switcher | 8.38 | 6.63 | – | 8.38 / 6.75 | 3 / 3 | Brulion +1.75 |
| search | 8.38 | 5.63 | – | 8.00 / 6.00 | 3 / 3 | Brulion +2.75 |
| palette | 8.38 | 6.25 | 7.75 | 8.00 / 6.25 / 7.63 | **3** / 5 / 3 | Brulion +0.63 |
| tasks | 8.00 | 2.88 | – | 8.13 / 3.13 | 2 / 3 (no calendar) | Brulion +5.12 |
| settings | 8.38 | 6.13 | 6.63 | 8.25 / 6.38 / 6.38 | 3 / 3 / 4 | Brulion +1.75 |
| theme | 8.38 | 5.88 | 6.63 | 8.38 / 5.88 / 6.50 | 3 / 5 / 6 | Brulion +1.75 |
| keyboard | 8.13 | 5.88 | – | 7.75 / 6.00 | 16 (no mouse) / 19 | Brulion +2.25 |
| agent-start | **7.75** | – | 6.75 | 6.88 / 7.50 | 3 / 3 (+2 setup) | Brulion +1.00 (was T3 Code) |
| agent-stream | 8.00 | – | 6.43 | 8.14 / 6.57 | 0 / 0 | Brulion +1.57 |
| agent-approve | 8.25 | – | 6.50 | 8.25 / 6.25 | 1 / 1 | Brulion +1.75 |
| agent-diff | 8.00 | – | 6.38 | 7.75 / 6.88 | 1 / 2 | Brulion +1.62 |
| agent-terminal | 8.00 | – | 6.75 | 7.63 / 7.25 | 4 / 4 | Brulion +1.25 |
| agent-switch | 8.00 | – | 7.38 | 7.63 / 7.25 | 2 / 2 | Brulion +0.62 |
| phone | 7.89 | 5.22 | 5.11 | 7.89 / 4.89 / 5.56 | 9 / 8 / 4 | Brulion +2.67 |

Steps: the first run takes 5 (the intro's "Start writing" opens today's journal with the caret, no
second welcome), the palette's named page 3 (as T3 Code's thread). The phone still takes one tap more
than Obsidian (Search opens without the keyboard in its field; phone efficiency 7), and the phone's
new thread one more tap (not judged). **Time to first paint** (medians of the dark runs; the machine
was quiet this time, load about 4, so faster than round 2 for all three): Brulion's remote control
and the notebook ready 0.5 s after the process starts, idle 1.4 s, its background views built 5.6 s;
Obsidian's window 3.7 s, its workspace 5.0 s; T3 Code's server 1.8 s, its first contentful paint
0.04 s after navigation.

**What moved, and why** (the judges' words):

* **`agent-start` (+0.87, now won by 1.00).** "One click on Agents opens a new thread already in
  pantry, with a clear breadcrumb, suggestion chips and a safe 'Ask first' default" (j02, j05, j07) —
  the empty Changes panel and the orange Publish beside an off-centre composer (round 2's gap 1) are
  gone; T3 Code's "floating project/git card stays over the top right" and "every thread starts with
  Full access" now count against it.
* **`agent-diff`, `agent-terminal`, `agent-switch` (+0.25 to +0.37; `agent-stream` −0.14 and
  `agent-approve` ±0, both won by more than 1.5).** One title row; "the terminal has a named tab and a
  highlighted toggle in the header" (j03, j05, j09); "one click on the file shows the inline diff with
  Stage and Revert" with old and new line numbers (j01, j05, j09); in `agent-switch` "the Changes panel
  stays in place and explains itself" where T3 Code's "right side changes form between threads"
  (j01, j06, j07).
* **Notes (+0.25).** `search` (+0.38): "the opened note highlights the matching table cell with a
  '1 of 4' find bar" (j01, j04, j09); `palette` (+0.38): "'new page Ideas' becomes the single action
  'New page "Ideas" — Create it and start writing'" (j01, j04, j08); `link-backlinks` and `daily`
  (+0.38 to +0.50): higher hierarchy and aesthetics, the margin's "editing" read as a state;
  `keyboard` (+0.38): Ctrl+N's page at once; `tasks` (−0.13) is still marked down for the calendar's
  cut chips (gap 5).

### Brulion's gaps, ranked

Brulion is first everywhere, so this list is what keeps a margin thin (a scenario won by less than
1, a cell level with a competitor) or what the judges still name as a concrete problem, ranked by the
score it costs and how many judges named it. QML under `src/app/qml/` unless a path says otherwise.

1. **The thread list and its panels in `agent-switch`** (won by 0.62; level with T3 Code on
   hierarchy, navigation, efficiency and accessibility). "Thread titles are cut short ('Add
   tablespoons to th…') even though there is room, and two sidebars add chrome" (j01); "the selected
   thread is marked mostly by a thin coral bar" and "two navigation columns (icon rail and thread
   list) plus a dense toolbar crowd the screen" (j06); "the Changes panel lists units.py +1 but you need
   another click to see what changed" (j07). Fix: `code/CodeThreadRow.qml` — the title takes the row's
   width, the time ("now") on hover or a second line, the full title as a tooltip, the selected row a
   stronger accent-tinted fill with the bar; `code/CodeView.qml` / `shell/ShellRail.qml` — in Agenci
   on the desktop fold the rail into the thread sidebar's header (one navigation column);
   `gitpanel/GitChangesPanel.qml` — a turn that changed one file opens its diff directly.
2. **The palette's chrome** (`palette`, won by 0.63 over T3 Code; level on hierarchy, consistency,
   clarity and aesthetics). "The footer hints are tiny" (j04), "small, dim hint text in the palette
   footer and the status bar" (j08), "the opening list is long" (j01). Fix:
   `components/BCommandPalette.qml` — the key-hint footer at `textSm`; the empty palette shows recent
   commands and a few grouped suggestions under headers, not the whole journal list.
3. **Small state labels and controls — accessibility is Brulion's lowest category** (6.88 notes, 7.17
   agents, 7.00 shared; −0.16 on the agents). Named: the margin's "editing" and reminder labels "tiny
   and dim" (j02, j05, j07) — the contrast is fine (`#93939B` on black, 6.9:1), the size is not
   (`editor/BlockPartMargin.qml:123`, `Theme.textXs`); the Changes panel's "no remote" and date
   (j02); the "small italic grey" Thoughts line (j06); the terminal's tab icons "small with
   low-contrast grey glyphs" (j05); the approval card's 1/2/3 badges "read like counters" (j08); the
   find bar's "Aa", "ąa", "Word" "unlabelled text toggles with no visible on/off state" (j04). Fix:
   labels that carry state at `textSm` (12 px) in `fgMuted`; `editor/FindBar.qml` toggles as icon
   buttons with a pressed state and tooltips (Match case, Match diacritics, Whole word); the
   terminal's tab tools (`src/app/terminal/`, `TerminalPanel`) ≥ 28-px targets with tooltips;
   `views/ChatView.qml` Thoughts in regular `fgMuted`, the key inside each option's button as a key cap.
4. **A collapsed block is marked only by a faint ring** (`outline` accessibility 6; j03, j04, j08:
   "nothing says that children are hidden or how many"). Fix: `editor/BlockPartFoldArrow.qml` and
   the bullet in `editor/BlockDelegate.qml` — the chevron stays shown on a collapsed block and a muted
   child count ("· 2") follows its text.
5. **The calendar's chips are still cut to a few characters** (`tasks` accessibility 6; j02, j04, j09:
   "truncated to a few characters in very small text", "wrap to two lines inconsistently"). Fix:
   `planning/CalendarMonthGrid.qml` — one line per item at `textSm` with a consistent ellipsis and
   "+N more", the full title on hover and focus (REDESIGN "Calendar": counts in the cell, titles in the
   day panel when a day overflows).
6. **A new thread is not in the thread list; the rail's Agents has no label** (`agent-start` feedback
   7, level on hierarchy; j02, j05, j07). "The new thread does not appear or highlight in the sidebar
   yet", "the rail icons have no labels, so 'Agents' is a guess", "the composer's grey meta text
   (Local, main, Ask first) is small" (j02). Fix: `code/CodeSidebar.qml` — a selected "New thread" row
   under the project while its draft is open; `shell/ShellRail.qml` — the tooltip with its shortcut at
   once (and the rail's labels when expanded); `views/ChatView.qml`'s composer foot at `textSm`.
7. **"Reject" on the approval card is plain text** (j04, j09: "the three options look unequal and the
   destructive choice is hard to spot"). Fix: `views/ChatView.qml` (`chatQuestion`, ~line 2871) —
   Reject as an outlined button like "Always allow", a danger tint on hover and focus.
8. **A new page's lines are paragraphs, not a list** (`keyboard`; j06, j09: "Milk and Bread show as
   plain lines without bullets"; also round 2). The intro's default for new pages is Document
   (`views/IntroView.qml:789`) while the journal is Outline. Fix: the new-page default follows the
   journal's choice, or Document mode turns consecutive Enter-separated short lines into a list (a
   "- " the user sees). Also j01: Tab into the rail expands it over an empty column where the pages
   sidebar was (`shell/ShellRail.qml`: the expanded rail overlays the sidebar instead of hiding it).
9. **The intro's last step asks too much and its folder card is cut** (`first-run` clarity 7; j03,
   j06, j08: "packs many options into one screen", "refers to other apps by name", "the folder card is
   clipped by the footer" — confirmed in the shot). Fix: `views/IntroView.qml` — only the journal's
   style and the folder on the first run (the rest in Settings → Notebook), the modes described
   without other apps' names, the scroll area ending above the footer, the folder path elided with
   `~`.
10. **Cramped agent panes** (j03, j05, j09): with the terminal open "the chat column shrinks to a
    narrow strip"; "the diff panel is narrow while half its height is blank". Fix: `code/CodeView.qml`
    — the terminal spans under the thread and the Changes panel; a diff open in the panel widens it
    (or opens in the main area), the code at 13 px.
11. **The phone's Search opens without the keyboard** (`phone` efficiency 7, one tap more than
    Obsidian; since round 1). Fix: `views/SearchView.qml` — on touch focus the field and show the
    input method when the view opens from the bottom bar.

Also named, smaller: after following a link "nothing says where the user came from" (j02 —
`views/PageView.qml`: flash the backlink one came from); the Context panel's section headers "small
grey text with counts far right" and backlinks under the outline (j04, j08 —
`content/ContentPanelSection.qml`); Settings opens on General with two rows (j06 —
`views/SettingsView.qml`: open on Appearance or the last page); the Changes panel's "Revert to before
Turn 1…" read as cut off (j02; it is the whole label, its "…" means a dialog). Where Brulion wins, the
judges named: the approval card, the live plan, the turn summary, the steady Changes panel with its
empty state, the labelled terminal tab, the one-click diff with line numbers, Agents opening a new
thread in the last project with "Ask first", the palette's named page, rendered tables and
calculations, the search's marked cell and find bar, the Context panel, the task view and calendar,
the clear focus ring, Ctrl+J's caret, the four-step intro, the phone's bottom bar and drawer.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 4 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 4 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-4 tests/ux-bench/round-4   # MAGICK=…
```

The loop goes on until Brulion is first everywhere by a clear margin: after fixes for gaps 1–2 the
scenarios to watch are `agent-switch` and `palette`, and the 16 level cells above.

## Round 4

**2026-12-05.** Brulion: the integration branch `t3/rust-rewrite-ui-benchmark` at `c6daeb8b0` (899/899
ctest), after the round-3 fix streams — D1, the agents' threads: one navigation column in Agenci (the
rail folded into the thread list's "Agents ▾" header; Ctrl+B brings it back), thread titles on two
lines and the current thread's coral fill and bar, a one-file turn opening its diff, the State Label
Rule (≥ `textSm`, `fgMuted`, no italics), 34-px terminal tab tools, key caps inside the approval
card's buttons and "Reject" outlined, a "New thread" row for the open draft, Ctrl+Shift+L, the
terminal under the thread and the Changes panel, an open diff widening the panel (45 %, code at
13 px); D2, the notes and the shell: the empty palette in groups (Recent, Go to, Create, Appearance)
with key hints at `textSm`, margin labels at Label size, the find bar's icon toggles, a collapsed
block's chevron and "· N", calendar pills on one line with "+N more", new pages following the
journal's mode, Tab into the rail overlaying the page column, the intro's last step with one choice
and the folder, the phone's Search focused at once, "From …" after following a link, the Context
panel's headers with counts, Settings opening on Appearance. Built with Clang (`build-clang`,
Debug), new look, dark; harness and results on branch `t3/ux-benchmark-round-4` (the manifest's
`dirty: true` is this branch's driver fixes, no app code). The competitors again in the same
versions: Obsidian 1.15.0 (nixpkgs, core plugins only), T3 Code 0.1.13 (Chrome for Testing headless
shell, build 1248). 19 scenarios, 12 judges (Claude Opus, packets `j01`–`j09` with the same seed as
rounds 1–3, then `r01`–`r03` for `phone` after a competitor's harness fix): every scenario's score is
the median of three independent judges. The driver changes D1 and D2 made ("Steps the app made
unnecessary (round 4)") were in; every Brulion run (all five variants: 17 desktop scenarios, the
phone scenario, the six agent scenarios on the phone) ended "ok". Two harness artefacts were found
and fixed before the scores below ("Harness artefacts", round 4): a duplicated Settings shot (Brulion;
fixed before judging) and **T3 Code's phone taps, which never fired a click in rounds 1–3** (its
drawer never opened; fixed, `phone` run again and judged again by fresh judges — T3 Code's phone
5.11 in round 3 was partly the harness's). Every problem the judges named for Brulion was checked
against its run: all are the app's, except three claims measured as false (a coral button's "white
text at 2.5:1" is dark text at 8.6:1; the light theme's reminder label is 5.8:1; "today has a task"
in the calendar — none is due that day). Two judges hand-fixed their own votes file before saving
(`j01` dropped a stray `"C": null`, `j06` two slips in its draft); both files parse, neither read
anything outside its packet, the votes are kept. Data: `tests/ux-bench/round-4/` (as rounds 1–3).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.38** | 5.50 | **7.83** | 7.00 | **8.00** | 5.60 | 7.00 |
| consistency | **8.00** | 6.50 | **8.00** | 6.67 | **8.40** | 6.40 | 6.60 |
| density & clarity | **8.25** | 5.00 | **8.17** | 6.50 | **8.60** | 5.20 | 6.40 |
| navigation & wayfinding | **8.63** | 6.50 | **8.17** | 6.67 | **8.40** | 6.00 | 6.40 |
| efficiency (steps) | **9.00** | 6.38 | **9.40** | 7.60 | **9.00** | 5.80 | 5.20 |
| feedback & state | **8.50** | 4.75 | **8.33** | 6.17 | **8.60** | 5.20 | 5.80 |
| keyboard & accessibility | **7.00** | 5.38 | **7.17** | 5.50 | **6.80** | 5.80 | 5.20 |
| aesthetics & delight | **8.38** | 5.50 | **7.67** | 7.50 | **8.00** | 5.40 | 7.40 |
| onboarding (first run) | | | | | **9** | 5 | 3 |
| mobile (phone) | | | | | **8** | 6 | 4 |
| **overall** | **8.27** | 5.69 | **8.09** | 6.70 | **8.28** | 5.64 | 5.70 |

Over every scenario each app did (round 3 → round 4):

| Category | Brulion (19) | Obsidian (13) | T3 Code (11) |
|---|---|---|---|
| hierarchy | 8.26 → 8.11 | 5.62 → 5.54 | 6.91 → 7.00 |
| consistency | 8.05 → 8.11 | 6.46 → 6.46 | 6.91 → 6.64 |
| clarity | 8.16 → 8.32 | 4.92 → 5.08 | 6.55 → 6.45 |
| navigation | 8.42 → 8.42 | 6.46 → 6.31 | 6.64 → 6.55 |
| efficiency | 8.72 → 9.11 | 6.00 → 6.15 | 6.60 → 6.40 |
| feedback | 8.32 → 8.47 | 5.31 → 4.92 | 5.91 → 6.00 |
| accessibility | 7.00 → 7.00 | 5.54 → 5.54 | 5.55 → 5.36 |
| aesthetics | 8.21 → 8.05 | 5.62 → 5.46 | 7.09 → 7.45 |
| onboarding | 8 → 9 | 5 → 5 | 3 → 3 |
| mobile | 8 → 8 | 6 → 6 | 5 → 4 |
| **overall** | **8.11 → 8.26** | 5.69 → 5.65 | 6.02 → 5.89 |

**Brulion is first in all 19 scenarios and in every category of every group**, overall 8.26 (+0.15).
But per scenario and category it is **behind in 4 cells** (none in round 3), all against T3 Code:
`agent-switch` hierarchy (7 vs 8) and aesthetics (7 vs 8), `agent-stream` aesthetics (7 vs 8) and
`theme` aesthetics (8 vs 9). It is **level in 10** (16 in round 3): `open-edit` efficiency (8) and
`switcher` efficiency (10) vs Obsidian; `palette` consistency (8), `settings` aesthetics (8),
`theme` hierarchy (8), `agent-start` hierarchy and aesthetics (8), `agent-stream` hierarchy (7),
`agent-terminal` efficiency (9) and `agent-switch` efficiency (9) vs T3 Code. Four of the level cells
are efficiency with the same step count as the competitor (4/4, 3/3, 4/4, 2/2): no fewer steps are
possible there. The thinnest margins: the agent threads' aesthetics (+0.17 over T3 Code) and
`agent-switch` (+0.50). Accessibility is still Brulion's lowest category (7.00; 6 in `tasks` and
`phone`).

**Change from round 3** (round 3 → round 4; ±0.5 or more marked):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.50 → 8.38 | 5.38 → 5.50 | 8.17 → 7.83 | 6.83 → 7.00 | 8.00 → 8.00 | 6.00 → 5.60 | 7.00 → 7.00 |
| consistency | 8.00 → 8.00 | 6.38 → 6.50 | 8.00 → 8.00 | 6.50 → 6.67 | 8.20 → 8.40 | 6.60 → 6.40 | 7.40 → 6.60 (−0.80) |
| clarity | 8.38 → 8.25 | 4.75 → 5.00 | 8.00 → 8.17 | 6.67 → 6.50 | 8.00 → 8.60 (+0.60) | 5.20 → 5.20 | 6.40 → 6.40 |
| navigation | 8.63 → 8.63 | 6.63 → 6.50 | 8.00 → 8.17 | 7.00 → 6.67 | 8.60 → 8.40 | 6.20 → 6.00 | 6.20 → 6.40 |
| efficiency | 8.63 → 9.00 | 6.38 → 6.38 | 8.80 → 9.40 (+0.60) | 8.00 → 7.60 | 8.80 → 9.00 | 5.40 → 5.80 | 5.20 → 5.20 |
| feedback | 8.38 → 8.50 | 5.13 → 4.75 | 8.00 → 8.33 | 6.17 → 6.17 | 8.60 → 8.60 | 5.60 → 5.20 | 5.60 → 5.80 |
| accessibility | 6.88 → 7.00 | 5.38 → 5.38 | 7.17 → 7.17 | 5.67 → 5.50 | 7.00 → 6.80 | 5.80 → 5.80 | 5.40 → 5.20 |
| aesthetics | 8.50 → 8.38 | 5.50 → 5.50 | 8.00 → 7.67 | 7.00 → 7.50 (+0.50) | 8.00 → 8.00 | 5.80 → 5.40 | 7.20 → 7.40 |
| onboarding | | | | | 8 → 9 (+1) | 5 → 5 | 3 → 3 |
| mobile | | | | | 8 → 8 | 6 → 6 | 5 → 4 (−1) |
| **overall** | 8.24 → **8.27** | 5.69 → 5.69 | 8.02 → **8.09** | 6.73 → 6.70 | 8.12 → **8.28** | 5.76 → 5.64 | 5.84 → 5.70 |

The competitors ran the same versions and steps (T3 Code's phone now with working taps, one step
more); their moves are mostly the judges' noise as in rounds 2–3. Brulion's falls are on the agent
threads' hierarchy (−0.34) and aesthetics (−0.33), while T3 Code's agent aesthetics rose (+0.50):
the judges now set Brulion's denser agent chrome against T3 Code's calm type (below).

| Scenario | Brulion | Obsidian | T3 Code | Round 3 (B / O / T) | Steps B / O / T | Winner, margin |
|---|---:|---:|---:|---|---|---|
| first-run | 8.00 | 5.78 | 5.00 | 7.78 / 5.67 / 5.11 | **5** / 9 (3 estimated) / 6 | Brulion +2.22 |
| open-edit | 8.38 | 5.75 | – | 8.38 / 5.88 | 4 / 4 | Brulion +2.63 |
| outline | 8.00 | 6.00 | – | 7.88 / 6.13 | 6 / 7 | Brulion +2.00 |
| link-backlinks | 8.00 | 6.13 | – | 8.38 / 6.25 | 7 / 7 | Brulion +1.87 |
| daily | 8.63 | 6.13 | – | 8.38 / 6.25 | 3 / 4 | Brulion +2.50 |
| switcher | 8.75 | 6.75 | – | 8.38 / 6.63 | 3 / 3 | Brulion +2.00 |
| search | 8.25 | 5.75 | – | 8.38 / 5.63 | 3 / 3 | Brulion +2.50 |
| palette | 8.50 | 5.88 | 7.00 | 8.38 / 6.25 / 7.75 | **3** / 5 / 3 | Brulion +1.50 |
| tasks | 8.00 | 3.25 | – | 8.00 / 2.88 | 2 / 3 (no calendar) | Brulion +4.75 |
| settings | 8.50 | 6.38 | 6.25 | 8.38 / 6.13 / 6.63 | **2** / 3 / 4 | Brulion +2.12 |
| theme | 8.50 | 5.88 | 7.00 | 8.38 / 5.88 / 6.63 | 3 / 5 / 6 | Brulion +1.50 |
| keyboard | 8.13 | 5.75 | – | 8.13 / 5.88 | 16 (no mouse) / 19 | Brulion +2.38 |
| agent-start | 8.13 | – | 6.63 | 7.75 / 6.75 | 3 / 3 (+2 setup) | Brulion +1.50 |
| agent-stream | 7.71 | – | 6.71 | 8.00 / 6.43 | 0 / 0 | Brulion +1.00 |
| agent-approve | 8.38 | – | 6.13 | 8.25 / 6.50 | 1 / 1 | Brulion +2.25 |
| agent-diff | 8.38 | – | 6.38 | 8.00 / 6.38 | **0** / 2 | Brulion +2.00 |
| agent-terminal | 8.00 | – | 7.00 | 8.00 / 6.75 | 4 / 4 | Brulion +1.00 |
| agent-switch | 7.75 | – | 7.25 | 8.00 / 7.38 | 2 / 2 | Brulion +0.50 |
| phone | 7.78 | 4.56 | 5.56 | 7.89 / 5.22 / 5.11 | 8 / 8 / 5 | Brulion +2.22 |

Steps: `settings` 2 (Settings open on Appearance), `agent-diff` 0 (the one-file turn's diff shows at
once), the phone 8 (Search takes the keyboard at once; level with Obsidian); T3 Code's phone 5 (its
drawer now opens; closing it after picking the thread shown is a tap). **Time to first paint**
(medians of the dark runs; the machine quiet, load about 2): Brulion's remote control and the
notebook ready 0.56 s after the process starts, idle 1.5 s, its background views built 6.1 s;
Obsidian's window 3.6 s, its workspace 5.1 s; T3 Code's server 2.0 s, its first contentful paint
0.05 s after navigation.

**What moved, and why** (the judges' words):

* **The shared screens (+0.16).** `first-run` (+0.22, onboarding 8 → 9): "four short, labelled steps
  with a progress indicator … a suggested folder means no system dialog" (j03, j06, j08) — the
  intro's last step with one choice. `settings` (+0.12, 2 steps): "opens straight on Appearance, one
  click on a labelled Small/Normal/Large/Larger control" (j01, j06, j08). `palette` (+0.12, margin
  0.63 → 1.50): "opens grouped (Go to, Create, Appearance) with shortcuts" (j01, j04, j08); T3 Code
  fell to 7.00 for "the sidebar still says 'No threads yet'" after creating one. `phone` (−0.11,
  fresh judges): "strongest wayfinding … breadcrumb, a labelled bottom bar, computed totals, search
  with filter tabs and a count" (r01–r03); marked down for the dense drawer, small bottom-bar labels
  and the raw `^budget1` while editing.
* **The agent threads (+0.07; hierarchy −0.34, aesthetics −0.33).** `agent-diff` (+0.38): "the diff
  of the only changed file is already open beside the turn" with old and new line numbers and
  Stage/Revert (j01, j05, j09). `agent-start` (+0.38): the new thread "selected and highlighted in
  the sidebar as 'New thread' under the project" (j02, j05, j07). But `agent-stream` (−0.29) and
  `agent-switch` (−0.25): "the chat column is narrow between the sidebar and the diff, plan and tool
  rows small grey text" (j02, j06), "the thinking line is cut at its start" (j09), "the header holds
  many small unlabelled icons next to the breadcrumb" (j02, j06, j07), "a primary orange Commit…
  under a 'No changes in this turn' empty state sends mixed signals" (j01, j07). The one navigation
  column itself was liked ("the selected thread is unmistakable", j01); T3 Code's "calm, readable
  type and spacing" now wins those screens' aesthetics.
* **Notes (+0.03).** `switcher` (+0.37) and `daily` (+0.25) on hierarchy and aesthetics; `outline`
  (+0.12): the collapsed block's "· 2" is seen by all three judges (still "small"); `link-backlinks`
  (−0.38): the "From Friday, December 4, 2026" way back is liked (j02, j04, j08), the Context panel
  "packs backlinks, outline and graph into a narrow column with small secondary text" (j02, j04,
  j08); `tasks` (±0): the calendar's chips are still "cut after 8 to 12 characters" (j02, j04, j09).

### Brulion's gaps, ranked

Brulion is first everywhere, but four cells are lost and ten level; this list is what costs them,
what keeps a margin under 1, and what the judges still name as concrete problems — ranked by the
score it costs and how many judges named it. QML under `src/app/qml/` unless a path says otherwise.

1. **The agent thread's top bar and the Changes panel's footer** (`agent-switch`: hierarchy and
   aesthetics lost, won by 0.50; agents' aesthetics +0.17 only; `agent-start` hierarchy and
   aesthetics level). "The header row has about eight small icon-only controls (code, chevron,
   terminal, diff, bell, panel, more) with no labels, which compete with the breadcrumb" (j02, j06,
   j07); "with no changes in the turn, the orange Commit button is still the most prominent control"
   (j01, j07); "Revert to before Turn 1…" read as truncated (j01; it is the whole label). Fix:
   `code/CodeView.qml` (the thread's tools in the top bar) — the breadcrumb plus two or three
   labelled toggles (Changes with its count, Terminal), the rest under "⋯"; `gitpanel/GitChangesPanel.qml`
   — Commit secondary (with "1 uncommitted file") when the shown turn has no changes, the restore
   action a shorter label ("Restore turn 1…") with a tooltip.
2. **The streaming thread is cramped and its secondary text small** (`agent-stream`: aesthetics lost,
   hierarchy level, −0.29; j02, j06, j08, j09). The auto-shown diff (D1: a one-file turn opens it, the
   panel 45 %) narrows the chat while the answer streams; "plan rows and the 'Thoughts' line are small
   grey text"; "the thinking summary is cut at its start ('…eps its units')"; "the stop control is a
   small grey square"; the waiting step's coral ring "looks failed rather than pending" (j08). Fix:
   `code/CodeView.qml` — a diff the turn opened by itself keeps the panel's narrow width (45 % only
   when the user opens or focuses it), the chat ≥ 55 % while streaming; `views/ChatView.qml` — the
   thought elided at its end, plan rows at `textBase` in `fg`, the stop button filled with a tooltip
   and its key, a neutral "waiting" marker for a step behind an approval.
3. **Appearance as preview cards** (`theme` aesthetics lost 8 vs 9, hierarchy level; `settings`
   aesthetics level). Not a Brulion fault named: T3 Code's Appearance page "looks excellent: large
   previews for System, Light and Dark, the chosen one outlined" (j03, j05, j07). Fix:
   `views/SettingsView.qml` — Theme as three preview cards (a miniature of the page in each), the
   palette's "Switch to light theme" with the same miniature as its icon.
4. **The draft row beside "New thread in pantry"** (`agent-start` level on hierarchy and aesthetics;
   j05: "an action and the draft sit next to each other with the same pencil icon"; j02, j07: "the
   composer's model/mode chips are small, low-contrast"; "the coral send button blends with the
   selected sidebar row"). Fix: `code/CodeSidebar.qml` — no "New thread in <project>" action row while
   that project's draft is open (or the draft with its own icon); `views/ChatView.qml` — the composer
   foot's chips in `fg` at `textSm` with a visible focus outline.
5. **Accessibility is still the lowest category** (7.00; `tasks` 6, `phone` 6). The calendar's chips
   "cut after 8 to 12 characters" and "the Today button looks disabled" (j02, j04, j09 —
   `planning/CalendarMonthGrid.qml`: two lines per chip where the cell is tall enough, the full title
   in the day panel for the selected day; Today in normal contrast with a selected state); the
   collapsed "· 2" and the margin labels "small" (j03, j04, j05, j08; contrast measured 9:1 — size, not
   colour: `editor/BlockPartFoldArrow.qml`, `editor/BlockPartMargin.qml` at `textSm` with a pill for
   the count); search snippets and folder labels "very dim", "+3 more in this note" not expandable
   (j01, j04, j09 — `views/SearchView.qml`); the phone's bottom-bar labels "10–11 px, low contrast"
   (r01–r03 — `shell/ShellBottomNav.qml`).
6. **The Context panel is dense** (`link-backlinks` −0.38; j02, j04, j08: "packs backlinks, outline and
   graph into a narrow column", "graph labels very small"). Fix: `content/ContentPanelSection.qml` —
   opened with Ctrl+\ from a followed link, Backlinks open and Outline and Local graph folded; panel
   text ≥ 13 px, the graph's labels at `textSm`.
7. **The terminal leaves the Changes panel half empty** (`agent-terminal` won by 1.00, efficiency
   level; j03, j05, j09: "a large empty area above its action bar", "the Commit/Revert row sits in the
   middle of the screen"). Fix: `gitpanel/GitChangesPanel.qml` — the actions follow the content (or
   fold while the terminal has the focus); the terminal's height remembered, a maximize toggle.
8. **Two "Approve" labels and the card's place** (j03, j04): the sidebar's orange "Approve" looks like
   a button beside the card's; the card sits mid-column under the plan. Fix: `code/CodeThreadRow.qml`
   — a status chip ("Needs approval"); `views/ChatView.qml` — the pending card just above the composer.

Also named, smaller: the composer's placeholder "Ask, or ask to do something…" reads as a typo (j09 —
`views/ChatView.qml:3829`); a new page's selected "Untitled" in saturated coral "looks like an error
state" (j06 — the text selection colour); the phone shows the raw `^budget1` while editing and its
drawer is dense (r01–r03). Seen in the runs, not named: the thread list re-orders while a turn runs
("Explain the converter" moves above the running thread, then back on switching). Where Brulion
wins, the judges named: the intro's four steps into today's journal, Settings on Appearance, the
grouped palette and its named page, the diff open at once, the new thread selected in the list, the
approval card with key caps, the live plan, the "From …" way back, rendered tables and calculations,
the task view, Ctrl+J's caret, the focus ring, the phone's breadcrumb, bottom bar and search.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 5 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 5 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-5 tests/ux-bench/round-5   # MAGICK=…
```

The four lost cells (gaps 1–3) come first: `agent-switch`, `agent-stream` and `theme` against T3 Code;
then the level cells of gaps 3–4 and the accessibility of gap 5.

## Round 5

**2026-12-05.** Brulion: the integration branch `t3/rust-rewrite-ui-benchmark` at `da43e2012` (899/899
ctest), after the round-4 fix streams — E1, the agents' threads: the thread bar keeps the breadcrumbs
and two labelled toggles ("Changes" with the uncommitted count, "Terminal"; "Open in…" under "⋯"),
Commit secondary when the shown turn changed nothing, "Restore before Turn N…", a diff the turn opened
by itself no longer widening the panel (420 px; 45 % only when the user opens it), the Thoughts line
elided at its end, plan steps at `textBase`/`fg`, a filled Stop with its Esc tooltip, a neutral
hourglass and "waiting for you" for a step behind an approval, no "New thread in <project>" row
while its draft is shown, the composer's foot in `fg`/`textSm` with a focus ring, an outlined empty
Send, the Changes footer under a short diff, the terminal keeping its height with a maximize toggle,
a "Needs approval"/"Plan ready" status chip in the thread row, the approval card right above the
composer, the placeholder "Ask anything, or describe a task…", a steady thread order during a turn;
E2, the notes and the shell: Appearance's theme as three preview cards (and the same miniature as the
palette's theme commands' icon), calendar pills on two lines where a day's pills fit and "Today"
never disabled, a folded block's "2 hidden" pill, margin labels at 13/14 px, the search's folder label
and "+N more in this note" unfolding, the phone's bottom-bar labels at `textSm`, the Context panel
opened after a followed link with Backlinks unfolded, a Focus Blue selected "Untitled", status-bar
counters in Inter. Built with Clang (`build-clang`, Debug), new look, dark; harness and results on
branch `t3/ux-benchmark-round-5` (the manifest's `dirty: false`: no driver change was needed). The
competitors again in the same versions: Obsidian 1.15.0 (nixpkgs, core plugins only), T3 Code 0.1.13
(Chrome for Testing headless shell, build 1248). 19 scenarios, 9 judges (Claude Opus, packets
`j01`–`j09`, the same seed as rounds 1–4): every scenario's score is the median of three independent
judges. Every run of every app and variant (Brulion's five: 17 desktop scenarios, the phone scenario,
the six agent scenarios on the phone) ended "ok"; no harness artefact was found ("Harness artefacts",
round 5), so nothing was judged again. Every problem the judges named for Brulion was checked against
its run: all are the app's, except two claims measured as false (a "white" Commit label is dark
text at 7.6:1; the palette's "low-contrast" secondary text is 7.3:1 — small, not dim) and one half
true (the open Terminal toggle is marked, faintly). `j03` cleaned its own votes file with a short
Python step after writing it (it dropped `null` entries for a third app in two-app scenarios; it read
nothing outside its packet); the file parses and the votes are kept. Data: `tests/ux-bench/round-5/`
(as rounds 1–4).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.25** | 5.63 | **8.00** | 6.50 | **8.40** | 5.80 | 7.00 |
| consistency | **8.00** | 6.38 | **8.00** | 6.50 | **8.20** | 6.20 | 7.00 |
| density & clarity | **8.50** | 4.88 | **8.17** | 6.33 | **8.60** | 4.80 | 6.40 |
| navigation & wayfinding | **8.75** | 6.63 | **8.00** | 6.17 | **8.40** | 6.00 | 6.60 |
| efficiency (steps) | **9.00** | 6.38 | **9.00** | 7.40 | **9.00** | 5.60 | 5.40 |
| feedback & state | **8.63** | 4.88 | **8.67** | 6.17 | **8.80** | 5.00 | 6.20 |
| keyboard & accessibility | **7.13** | 5.38 | **7.17** | 5.33 | **7.20** | 5.60 | 5.20 |
| aesthetics & delight | **8.25** | 5.38 | **7.83** | 7.00 | **8.20** | 5.60 | 7.40 |
| onboarding (first run) | | | | | **9** | 5 | 3 |
| mobile (phone) | | | | | **9** | 6 | 5 |
| **overall** | **8.31** | 5.69 | **8.11** | 6.43 | **8.48** | 5.56 | 5.92 |

Over every scenario each app did (round 4 → round 5):

| Category | Brulion (19) | Obsidian (13) | T3 Code (11) |
|---|---|---|---|
| hierarchy | 8.11 → 8.21 | 5.54 → 5.69 | 7.00 → 6.73 |
| consistency | 8.11 → 8.05 | 6.46 → 6.31 | 6.64 → 6.73 |
| clarity | 8.32 → 8.42 | 5.08 → 4.85 | 6.45 → 6.36 |
| navigation | 8.42 → 8.42 | 6.31 → 6.38 | 6.55 → 6.36 |
| efficiency | 9.11 → 9.00 | 6.15 → 6.08 | 6.40 → 6.40 |
| feedback | 8.47 → 8.68 | 4.92 → 4.92 | 6.00 → 6.18 |
| accessibility | 7.00 → 7.16 | 5.54 → 5.46 | 5.36 → 5.27 |
| aesthetics | 8.05 → 8.11 | 5.46 → 5.46 | 7.45 → 7.18 |
| onboarding | 9 → 9 | 5 → 5 | 3 → 3 |
| mobile | 8 → 9 | 6 → 6 | 4 → 5 |
| **overall** | **8.26 → 8.40** | 5.65 → 5.62 | 5.89 → 5.92 |

**Brulion is first in all 19 scenarios and in every category of every group**, overall 8.40 (+0.14),
its best round. Per scenario and category it is **behind in 1 cell** (4 in round 4): `agent-stream`
aesthetics, 7 vs T3 Code's 8. It is **level in 12** (10 in round 4): `open-edit` navigation (8) and
efficiency (8) and `switcher` efficiency (10) vs Obsidian; `palette` hierarchy, consistency and
aesthetics (8), `theme` aesthetics (8), `agent-stream` hierarchy (8), `agent-terminal` efficiency
(9), `agent-switch` hierarchy, efficiency and aesthetics (8, 9, 8) vs T3 Code. Of round 4's four lost
cells, three became level (`agent-switch` hierarchy and aesthetics, `theme` aesthetics) and one stays
lost (`agent-stream` aesthetics; its hierarchy is level as in round 4, now 8 vs 8). Four level cells are efficiency with the same step count as the competitor (4/4,
3/3, 4/4, 2/2): no fewer steps are possible there. No scenario is won by less than 0.5; the thinnest
margins are `palette` and `agent-switch` (+0.88 each). Accessibility is still Brulion's lowest
category (7.16), now 7 or 8 in every scenario (6 in `tasks` and `phone` in round 4).

**Change from round 4** (round 4 → round 5; ±0.5 or more marked):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.38 → 8.25 | 5.50 → 5.63 | 7.83 → 8.00 | 7.00 → 6.50 (−0.50) | 8.00 → 8.40 | 5.60 → 5.80 | 7.00 → 7.00 |
| consistency | 8.00 → 8.00 | 6.50 → 6.38 | 8.00 → 8.00 | 6.67 → 6.50 | 8.40 → 8.20 | 6.40 → 6.20 | 6.60 → 7.00 |
| clarity | 8.25 → 8.50 | 5.00 → 4.88 | 8.17 → 8.17 | 6.50 → 6.33 | 8.60 → 8.60 | 5.20 → 4.80 | 6.40 → 6.40 |
| navigation | 8.63 → 8.75 | 6.50 → 6.63 | 8.17 → 8.00 | 6.67 → 6.17 (−0.50) | 8.40 → 8.40 | 6.00 → 6.00 | 6.40 → 6.60 |
| efficiency | 9.00 → 9.00 | 6.38 → 6.38 | 9.40 → 9.00 | 7.60 → 7.40 | 9.00 → 9.00 | 5.80 → 5.60 | 5.20 → 5.40 |
| feedback | 8.50 → 8.63 | 4.75 → 4.88 | 8.33 → 8.67 | 6.17 → 6.17 | 8.60 → 8.80 | 5.20 → 5.00 | 5.80 → 6.20 |
| accessibility | 7.00 → 7.13 | 5.38 → 5.38 | 7.17 → 7.17 | 5.50 → 5.33 | 6.80 → 7.20 | 5.80 → 5.60 | 5.20 → 5.20 |
| aesthetics | 8.38 → 8.25 | 5.50 → 5.38 | 7.67 → 7.83 | 7.50 → 7.00 (−0.50) | 8.00 → 8.20 | 5.40 → 5.60 | 7.40 → 7.40 |
| onboarding | | | | | 9 → 9 | 5 → 5 | 3 → 3 |
| mobile | | | | | 8 → 9 (+1) | 6 → 6 | 4 → 5 (+1) |
| **overall** | 8.27 → **8.31** | 5.69 → 5.69 | 8.09 → **8.11** | 6.70 → 6.43 | 8.28 → **8.48** | 5.64 → 5.56 | 5.70 → 5.92 |

The competitors ran the same versions and steps; their moves are the judges' noise as in rounds
2–4 (T3 Code's agent hierarchy, navigation and aesthetics fell by 0.50 with identical runs: "the
running thread jumps to a separate 'Working' section", "a project popover stays open over the
conversation", "the plan stays folded as 'Tasks 0/3'"). Brulion's agent threads gained on hierarchy
(+0.17), aesthetics (+0.16) and feedback (+0.34); their efficiency fell 0.40 (`agent-start` 9 → 8 and
`agent-approve` 10 → 9 with the same steps — noise).

| Scenario | Brulion | Obsidian | T3 Code | Round 4 (B / O / T) | Steps B / O / T | Winner, margin |
|---|---:|---:|---:|---|---|---|
| first-run | 8.22 | 5.67 | 5.00 | 8.00 / 5.78 / 5.00 | **5** / 9 (3 estimated) / 6 | Brulion +2.55 |
| open-edit | 8.38 | 5.75 | – | 8.38 / 5.75 | 4 / 4 | Brulion +2.63 |
| outline | 8.13 | 6.00 | – | 8.00 / 6.00 | 6 / 7 | Brulion +2.13 |
| link-backlinks | 8.13 | 5.75 | – | 8.00 / 6.13 | 7 / 7 | Brulion +2.38 |
| daily | 8.38 | 6.38 | – | 8.63 / 6.13 | 3 / 4 | Brulion +2.00 |
| switcher | 8.38 | 6.75 | – | 8.75 / 6.75 | 3 / 3 | Brulion +1.63 |
| search | 8.63 | 6.00 | – | 8.25 / 5.75 | 3 / 3 | Brulion +2.63 |
| palette | 8.38 | 5.75 | 7.50 | 8.50 / 5.88 / 7.00 | **3** / 5 / 3 | Brulion +0.88 |
| tasks | 8.25 | 3.25 | – | 8.00 / 3.25 | 2 / 3 (no calendar) | Brulion +5.00 |
| settings | 8.75 | 6.00 | 6.50 | 8.50 / 6.38 / 6.25 | **2** / 3 / 5 | Brulion +2.25 |
| theme | 8.38 | 5.63 | 6.50 | 8.50 / 5.88 / 7.00 | **3** / 5 / 6 | Brulion +1.88 |
| keyboard | 8.25 | 5.63 | – | 8.13 / 5.75 | 16 (no mouse) / 19 | Brulion +2.62 |
| agent-start | 7.88 | – | 6.00 | 8.13 / 6.63 | 3 / 3 (+2 setup) | Brulion +1.88 |
| agent-stream | 7.86 | – | 6.71 | 7.71 / 6.71 | 0 / 0 | Brulion +1.15 |
| agent-approve | 8.25 | – | 5.63 | 8.38 / 6.13 | 1 / 1 | Brulion +2.62 |
| agent-diff | 8.38 | – | 6.13 | 8.38 / 6.38 | **0** / 2 | Brulion +2.25 |
| agent-terminal | 8.00 | – | 6.75 | 8.00 / 7.00 | 4 / 4 | Brulion +1.25 |
| agent-switch | 8.13 | – | 7.25 | 7.75 / 7.25 | 2 / 2 | Brulion +0.88 |
| phone | 8.22 | 4.89 | 6.11 | 7.78 / 4.56 / 5.56 | 8 / 8 / 5 | Brulion +2.11 |

Steps as in round 4 for every app (T3 Code's `settings` is 5 with its scroll, as its round-4 run;
round 4's table said 4). **Time to first
paint** (medians of the dark runs; the machine quiet, load about 1): Brulion's remote control and the
notebook ready 0.57 s after the process starts, idle 1.5 s, its background views built 6.1 s;
Obsidian's window 3.6 s, its workspace 5.1 s; T3 Code's server 2.0 s, its first contentful paint
0.05 s after navigation.

**What moved, and why** (the judges' words):

* **The agent threads (+0.02; three of four lost cells now level).** `agent-switch` (+0.38;
  hierarchy and aesthetics 7 → 8): "both threads keep the same layout; the Changes panel stays in
  place and says 'No changes in this turn'" (j06), "the right panel follows each thread" (j01, j07),
  while T3 Code's "right side changes form between threads: a floating summary popover, then a docked
  diff panel" (j01, j06, j07). j01 still scores it 7/7 for "the top bar is busy (breadcrumb, Changes,
  Terminal, search, icons) and the long thread title wraps and is cut". `agent-stream` (+0.15,
  hierarchy 7 → 8): "the plan is spelled out with check marks, an hourglass 'Run the tests — waiting
  for you'" (j09), "the sidebar row says 'Needs approval'" (j02, j06, j09); aesthetics stays 7 vs 8:
  "a large empty gap separates the plan from the approval card, and the answer's table is cramped"
  (j02), "the screen is dense with the diff panel open beside the stream" (j06, j09) against T3 Code's
  "calm and tidy" stream. `agent-start` (−0.25) and `agent-approve` (−0.13) by one point of
  efficiency each with the same steps; the judges liked "the default 'Ask first' is safe" and "the
  sidebar highlights 'New thread' under the project" (j02, j05, j07) and still find "the empty-state
  copy and composer chips small and grey" (j02, j05, j07).
* **The shared screens (+0.20).** `phone` (+0.44; mobile 8 → 9, accessibility 6 → 7): "a labelled
  bottom tab bar, a breadcrumb with a back arrow, rendered tables, an editing toolbar above the
  keyboard, search with filter tabs, a count and highlighted matches" (j03, j04, j07); the drawer's
  rail "dense, with small labels" (j03, j07). `settings` (+0.25; aesthetics 8 → 9): "theme cards with
  previews" (j08), "Text size a labelled segmented control visible without scrolling" (j01, j06, j08).
  `first-run` (+0.22). `theme` (−0.12) is now level on aesthetics only because T3 Code fell (9 → 8);
  the palette's "Switch to light theme" first under "theme" is still the shortest path (3 steps vs
  6), its secondary text "small and faint" (j07; measured 7.3:1 — size). `palette` (−0.12) is level
  on three cells with T3 Code, whose palette rose (+0.50) on "grouped actions with shortcuts and a
  direct match" (j01, j04, j08).
* **Notes (+0.04).** `search` (+0.38): "results rendered and grouped by note, the opened note keeps
  a '1 of 4' find bar with the match highlighted" (j01, j04, j09); `tasks` (+0.25, accessibility
  6 → 7) though the calendar chips are "truncated to a few characters" (j02, j04, j09); `outline`
  (+0.13): the folded block's "'2 hidden' chip says exactly what was folded" (j03, j04, j08);
  `link-backlinks` (+0.13): Backlinks open in the Context panel, "rendered as links grouped by page"
  (j02, j04, j08). `switcher` (−0.37) and `daily` (−0.25) by one point of hierarchy and aesthetics
  with the same screens (noise; no Brulion problem named in `switcher`, "spell-check underlines under
  'Ctrl' and 'Brulion's'" in `daily`, j02).

### Brulion's gaps, ranked

Brulion is first everywhere; one cell is lost and twelve are level. This list is what costs them,
what keeps a margin under 1 (`palette`, `agent-switch`), and what the judges still name as concrete
problems — ranked by the score it costs and how many judges named it. QML under `src/app/qml/`
unless a path says otherwise.

1. **The streaming thread is busy, with a gap above the approval card** (`agent-stream`: aesthetics
   lost 7 vs 8, hierarchy level; j02, j06, j09). "A large empty gap separates the plan from the
   approval card" (j02: E1 put the card right above the composer while a short thread's messages stay
   at the top); "three columns of small text while streaming" (j06); "with the diff panel always open
   the streaming answer gets a narrow column and the screen feels busy" (j09); "the answer's table is
   cramped" (j02). Fix: `views/ChatView.qml` — a short thread's messages sit at the bottom of the
   list, next to the card and the composer (or the waiting plan step and the card join); the answer's
   table at the body size with room between columns; `code/CodeView.qml` — a diff the turn opened by
   itself appears when the turn ends (while it streams the Changes toggle shows its count), so the
   stream has the width.
2. **The thread's top bar and the cut title** (`agent-switch`: hierarchy and aesthetics level, won by
   0.88; j01 7/7, j04). "The top bar packs breadcrumbs, Changes/Terminal tabs, a command search, bell
   and panel toggles; the thread title is cut ('Add tablespoons to the unit converter …')" (j04, j01);
   "small grey metadata ('3 unchanged lines', 'no remote', the 'Worked for…' summary)" (j06, j09).
   Fix: `code/CodeView.qml` — in Agenci the global search as an icon (Ctrl+O stays), the breadcrumb's
   title gets the room, its full text in a tooltip; `gitpanel/GitChangesPanel.qml` — the branch line
   and the fold labels at `textSm` in `fgMuted` (≥ 4.5:1).
3. **The palette's small secondary text** (`palette`: hierarchy, consistency, aesthetics level, won by
   0.88; `theme` aesthetics level; j01, j07 ×3). "The result descriptions and the footer key hints are
   tiny and low-contrast against the dim overlay" (j07 in `theme` and `switcher`), "the dimmed
   backdrop and small hint text" (j01). Measured 7.3:1: size, not colour. Fix:
   `components/BCommandPalette.qml` — descriptions at `textSm` (not smaller), the footer's hints at
   `textSm` with key caps of the body's height; the darker scrim stays (`tst_ui_themepalette`).
4. **Accessibility is still the lowest category** (7.16; 7 in 16 scenarios). The search hit's
   highlighted word `#A9A9B1` on `#5A4723`, 3.8:1 (j01; measured — `views/SearchView.qml`
   `matchColor`: the hit word in `fg`); the find bar's Aa/áa/ab toggles "tiny unlabelled glyphs" with
   no visible on state (j04, j09 — `editor/FindBar.qml`: tooltips, a filled on state, 24-px targets);
   the calendar's chips "truncated to a few characters" when a day has three or four (j02, j04, j09 —
   `planning/CalendarMonthGrid.qml`: two lines whenever the cell's height allows, fewer chips plus
   "+N more"); the fold arrow "only appears on hover" (j04 — `editor/BlockPartFoldArrow.qml`: shown
   faintly on every parent); the open Terminal toggle marked only by a 1.18:1 pill (j03 — measured;
   `code/CodeView.qml`: the toggles' checked state as the breadcrumb's selected fill); the terminal's
   tab tools "tiny unlabelled icons" (j05 — tooltips with their keys).
5. **The terminal pushes the answer out of view** (`agent-terminal` won by 1.25, efficiency level at
   4/4 steps; j09: "the chat column gets squeezed so the answer scrolls up out of view"). Fix:
   `views/ChatView.qml` — keep the list anchored at its end when the view's height shrinks.
6. **Small grey empty states and composer chips** (`agent-start` −0.25; j02, j05, j07: "the empty-state
   copy and composer chips are small and grey"; j03: the placeholder under the approval card "long and
   low-contrast"). Fix: `views/ChatView.qml` — the empty state's line at `textBase`, the queued-message
   placeholder shorter ("Your next message…" with the Ctrl+Enter hint as a key cap).

Also named, smaller: spell-check underlines under "Ctrl" and "Brulion's" in today's last item where
Ctrl+J puts the caret (j02 — the speller should skip shortcuts and the app's name); after Tab into
the rail the next screen's sidebar "changes from a labelled list to an icon rail" (j06 — the
overlaid rail of round 4's D2); Settings show the page tree beside the settings' own column (j06);
the Context panel narrows the page and its snippets wrap (j02); the link suggestions' "New page" hint
small (j04); the phone's raw `^budget1` while editing and its dense drawer (j03, j07; seen, not
fixed by E2). Where Brulion wins, the judges named: the intro's four steps into today's journal, the
theme preview cards and Settings on Appearance, the palette's grouped commands and named page, the
plan as a checklist with "waiting for you", the "Needs approval" chip, the approval card with key
caps, the diff open at once, the Changes panel following each thread, the "2 hidden" chip, the "From
…" way back and rendered backlinks, the "1 of 4" find bar, the task view and calendar, the focus ring,
the phone's labelled bottom bar, breadcrumb and search.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 6 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 6 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-6 tests/ux-bench/round-6   # MAGICK=…
```

The lost cell first (gap 1: `agent-stream`'s aesthetics), then the level cells of gaps 2–3
(`agent-switch`, `palette`, `theme` against T3 Code) and the accessibility of gap 4.

## Round 6

**2026-12-05.** Brulion: the integration branch `t3/rust-rewrite-ui-benchmark` at `bea8c16d8` (898/899
ctest on its merge parent, the one failure fixed in `bea8c16d8`), after the round-5 fix streams — F1, the
agents' threads: a short thread sits at the foot of the list next to the approval card and the
composer; a diff the turn opens by itself appears when the turn ends (the Changes toggle shows the
count meanwhile), so the stream keeps the width; the answer's tables span the column with taller rows;
the plan's waiting step ends in a "Waiting for you" chip and the progress header says "Writing the
answer…"; "Commit…" secondary while a turn runs; in Agenci the top bar's search an icon (Ctrl+O) and
the breadcrumb's title given the room (full text in a tooltip); the toggles' on state an accent tint
with a coral border; metadata at 13 px `fgMuted`; the chat list kept at its end when the terminal
opens; during a turn the placeholder "Your next message…" with a Ctrl+Enter key cap. F2, the notes and
the shell: the palette's descriptions 13 px, footer words 14 px, key caps 20 px; search hits in `fg` on
the amber tint; the find bar's toggles as labelled chips ("Match case", "Match diacritics", "Whole
word"); calendar pills on two lines with fewer pills and "+N more"; fold arrows shown at rest on every
parent (24-px target, a tooltip with the key); the speller skipping key names and "Brulion"; no page
tree in Settings. G1, the phone drawer: one flat column — the notebook's row, the places the bottom
pill does not hold as 44-px rows with line icons and thin dividers, Pages, a foot row (sync state,
Theme, Settings). Built with Clang (`build-clang`, Debug), new look, dark; harness and results on
branch `t3/ux-benchmark-round-6`. The competitors again in the same versions: Obsidian 1.15.0
(nixpkgs, core plugins only), T3 Code 0.1.13 (Chrome for Testing headless shell, build 1248). 19
scenarios, 9 judges (Claude Opus, packets `j01`–`j09`, the same seed as rounds 1–5) plus 6 fresh
judges for the two scenarios run again (`r01`–`r03`: `link-backlinks`; `s01`–`s03`: `phone`): every
scenario's score is the median of three independent judges. F1's search icon, F2's find-bar chips and
G1's drawer changed no objectName the driver uses (G1 keeps `sidebarNav_<view>`; the find bar is
not clicked), and no step became unnecessary through them; every run of every app and variant
(Brulion's five) ended "ok", the step counts were round 5's, and no two consecutive shots of any app
are identical. Three harness artefacts were found and fixed ("Harness artefacts", round 6): the fold
arrow's tooltip in `outline` (fixed before judging), the resting pointer's hover in `link-backlinks`
and the phone's Escape (both judged again, the first packets' votes for them superseded). Every
problem the judges named for Brulion was checked against its run: the rest are the app's, except
measured claims that are not so — "Allow once" has dark text (`#1A0703` on `#FF7A66`, 7.6:1, not
"white below 4.5:1", j08); the search's secondary text (`#92929A`–`#A9A9B1`, 6.8–9:1), the gutter's
"editing" label (8.9:1), the composer's "Local"/"main" and the empty state's helper line (9:1), the
diff's fold rows and hunk header (7.6–7.9:1) and the light theme's status bar (6.5:1) are small, not
dim; the fold arrow is not "only on hover" (`#65656A` on black at rest, 3.6:1 as a non-text element,
j03) — it is faint. `j03` again cleaned its own votes file with a short Python step and `j02` fixed a
stray comma in its own file by hand (both read nothing outside their packets); every file parses and
the votes are kept. Data: `tests/ux-bench/round-6/` (as rounds 1–5; `manifest.json` names the driver
commits of the runs made again).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.50** | 5.63 | **8.17** | 6.83 | **8.20** | 5.60 | 7.00 |
| consistency | **8.00** | 6.38 | **8.00** | 6.50 | **8.40** | 6.40 | 7.00 |
| density & clarity | **8.38** | 4.88 | **8.17** | 6.33 | **8.60** | 5.20 | 6.00 |
| navigation & wayfinding | **8.88** | 6.50 | **8.33** | 6.67 | **8.40** | 6.20 | 6.80 |
| efficiency (steps) | **8.75** | 6.25 | **9.00** | 7.83 | **9.20** | 5.60 | 5.20 |
| feedback & state | **8.75** | 4.75 | **8.33** | 6.17 | **8.60** | 5.40 | 6.00 |
| keyboard & accessibility | **6.88** | 5.63 | **7.17** | 5.67 | **7.20** | 5.60 | 5.20 |
| aesthetics & delight | **8.13** | 5.50 | **8.00** | 6.83 | **8.20** | 5.60 | 7.60 |
| onboarding (first run) | | | | | **9** | 5 | 3 |
| mobile (phone) | | | | | **9** | 6 | 4 |
| **overall** | **8.28** | 5.69 | **8.15** | 6.60 | **8.48** | 5.66 | 5.78 |

Over every scenario each app did (round 5 → round 6):

| Category | Brulion (19) | Obsidian (13) | T3 Code (11) |
|---|---|---|---|
| hierarchy | 8.21 → 8.32 | 5.69 → 5.62 | 6.73 → 6.91 |
| consistency | 8.05 → 8.11 | 6.31 → 6.38 | 6.73 → 6.73 |
| clarity | 8.42 → 8.37 | 4.85 → 5.00 | 6.36 → 6.18 |
| navigation | 8.42 → 8.58 | 6.38 → 6.38 | 6.36 → 6.73 |
| efficiency | 9.00 → 8.95 | 6.08 → 6.00 | 6.40 → 6.64 |
| feedback | 8.68 → 8.58 | 4.92 → 5.00 | 6.18 → 6.09 |
| accessibility | 7.16 → 7.05 | 5.46 → 5.62 | 5.27 → 5.45 |
| aesthetics | 8.11 → 8.11 | 5.46 → 5.54 | 7.18 → 7.18 |
| onboarding | 9 → 9 | 5 → 5 | 3 → 3 |
| mobile | 9 → 9 | 6 → 6 | 5 → 4 |
| **overall** | **8.40 → 8.41** | 5.62 → 5.65 | 5.92 → 5.89 |

**Brulion is first in all 19 scenarios and in every category of every group**, overall 8.41
(+0.01). Per scenario and category it is **behind in no cell** (1 in round 5: `agent-stream`
aesthetics, now 8 vs 7). It is **level in 9** (12 in round 5): `switcher` efficiency (9, 3/3 steps)
vs Obsidian; `palette` hierarchy, consistency and aesthetics (8), `theme` navigation and aesthetics
(8), `agent-start` hierarchy (8), `agent-terminal` efficiency (9, 4/4 steps) and `agent-switch`
efficiency (9, 2/2 steps) vs T3 Code. Of round 5's twelve level cells, five are now won
(`open-edit` navigation 9 vs 8 and efficiency 8 vs 7, `agent-stream` hierarchy, `agent-switch`
hierarchy and aesthetics, 8 vs 7), seven stay level (`switcher` efficiency with both apps 10 → 9),
and two new level cells come from T3 Code rising with identical runs (`theme` navigation 7 → 8, `agent-start` hierarchy
7 → 8). Three level cells are efficiency with the competitor's step count: no fewer steps are
possible there. No scenario is won by less than 0.5; the thinnest margins are `agent-switch`
(+1.00), `agent-terminal` (+1.12) and `palette` (+1.25). Accessibility is still Brulion's lowest
category (7.05): 7 in 16 scenarios, 8 in `settings` and `agent-approve`, 6 in `outline`.

**Change from round 5** (round 5 → round 6; ±0.5 or more marked):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.25 → 8.50 | 5.63 → 5.63 | 8.00 → 8.17 | 6.50 → 6.83 | 8.40 → 8.20 | 5.80 → 5.60 | 7.00 → 7.00 |
| consistency | 8.00 → 8.00 | 6.38 → 6.38 | 8.00 → 8.00 | 6.50 → 6.50 | 8.20 → 8.40 | 6.20 → 6.40 | 7.00 → 7.00 |
| clarity | 8.50 → 8.38 | 4.88 → 4.88 | 8.17 → 8.17 | 6.33 → 6.33 | 8.60 → 8.60 | 4.80 → 5.20 | 6.40 → 6.00 |
| navigation | 8.75 → 8.88 | 6.63 → 6.50 | 8.00 → 8.33 | 6.17 → 6.67 (+0.50) | 8.40 → 8.40 | 6.00 → 6.20 | 6.60 → 6.80 |
| efficiency | 9.00 → 8.75 | 6.38 → 6.25 | 9.00 → 9.00 | 7.40 → 7.83 | 9.00 → 9.20 | 5.60 → 5.60 | 5.40 → 5.20 |
| feedback | 8.63 → 8.75 | 4.88 → 4.75 | 8.67 → 8.33 | 6.17 → 6.17 | 8.80 → 8.60 | 5.00 → 5.40 | 6.20 → 6.00 |
| accessibility | 7.13 → 6.88 | 5.38 → 5.63 | 7.17 → 7.17 | 5.33 → 5.67 | 7.20 → 7.20 | 5.60 → 5.60 | 5.20 → 5.20 |
| aesthetics | 8.25 → 8.13 | 5.38 → 5.50 | 7.83 → 8.00 | 7.00 → 6.83 | 8.20 → 8.20 | 5.60 → 5.60 | 7.40 → 7.60 |
| onboarding | | | | | 9 → 9 | 5 → 5 | 3 → 3 |
| mobile | | | | | 9 → 9 | 6 → 6 | 5 → 4 (−1) |
| **overall** | 8.31 → **8.28** | 5.69 → 5.69 | 8.11 → **8.15** | 6.43 → 6.60 | 8.48 → **8.48** | 5.56 → 5.66 | 5.92 → 5.78 |

The competitors ran the same versions and steps; their moves are the judges' noise as in rounds
2–5 (T3 Code's agent navigation +0.50 with identical runs: "the right side changes shape between
threads" is still named, but `agent-diff` gained a point in five categories and `agent-start` in four).
Brulion's agent threads gained on hierarchy (+0.17), navigation (+0.33) and aesthetics (+0.17) and
lost feedback (−0.34: `agent-approve` 9 → 8 and `agent-switch` 9 → 8 with the same screens);
its notes lost efficiency (−0.25: `switcher` and `tasks` 10 → 9 with the same steps) and accessibility
(−0.25: `outline` 7 → 6, `keyboard` 8 → 7, both on things the judges name below).

| Scenario | Brulion | Obsidian | T3 Code | Round 5 (B / O / T) | Steps B / O / T | Winner, margin |
|---|---:|---:|---:|---|---|---|
| first-run | 8.11 | 5.67 | 5.22 | 8.22 / 5.67 / 5.00 | **5** / 9 (3 estimated) / 6 | Brulion +2.44 |
| open-edit | 8.38 | 5.75 | – | 8.38 / 5.75 | 4 / 4 | Brulion +2.63 |
| outline | 8.00 | 5.88 | – | 8.13 / 6.00 | **6** / 7 | Brulion +2.12 |
| link-backlinks | 8.00 | 6.38 | – | 8.13 / 5.75 | 7 / 7 | Brulion +1.62 |
| daily | 8.50 | 6.25 | – | 8.38 / 6.38 | **3** / 4 | Brulion +2.25 |
| switcher | 8.63 | 6.50 | – | 8.38 / 6.75 | 3 / 3 | Brulion +2.13 |
| search | 8.50 | 5.75 | – | 8.63 / 6.00 | 3 / 3 | Brulion +2.75 |
| palette | 8.50 | 6.13 | 7.25 | 8.38 / 5.75 / 7.50 | **3** / 5 / 3 | Brulion +1.25 |
| tasks | 8.13 | 3.13 | – | 8.25 / 3.25 | **2** / 3 (no calendar) | Brulion +5.00 |
| settings | 8.88 | 6.25 | 6.25 | 8.75 / 6.00 / 6.50 | **2** / 3 / 5 | Brulion +2.63 |
| theme | 8.38 | 5.75 | 6.88 | 8.38 / 5.63 / 6.50 | **3** / 5 / 6 | Brulion +1.50 |
| keyboard | 8.13 | 5.88 | – | 8.25 / 5.63 | **16** (no mouse) / 19 | Brulion +2.25 |
| agent-start | 8.13 | – | 6.50 | 7.88 / 6.00 | 3 / 3 (+2 setup) | Brulion +1.63 |
| agent-stream | 8.00 | – | 6.38 | 7.86 / 6.71 | 0 / 0 | Brulion +1.62 |
| agent-approve | 8.25 | – | 6.00 | 8.25 / 5.63 | 1 / 1 | Brulion +2.25 |
| agent-diff | 8.38 | – | 6.75 | 8.38 / 6.13 | **0** / 2 | Brulion +1.63 |
| agent-terminal | 8.00 | – | 6.88 | 8.00 / 6.75 | 4 / 4 | Brulion +1.12 |
| agent-switch | 8.13 | – | 7.13 | 8.13 / 7.25 | 2 / 2 | Brulion +1.00 |
| phone | 8.11 | 4.78 | 5.67 | 8.22 / 4.89 / 6.11 | **7** / 8 / 5 | Brulion +2.44 |

Steps as in round 5 for every app, except Brulion's phone: 7 (was 8, the driver's Escape; T3 Code's
phone task is its own, a thread). **Time to first paint** (medians of the dark runs; the machine
quiet, load about 1–4): Brulion's remote control and the notebook ready 0.58 s after the process
starts, idle 1.5 s, its background views built 6.1 s; Obsidian's window 3.6 s, its workspace 5.1 s;
T3 Code's server 2.0 s, its first contentful paint 0.05 s after navigation.

**What moved, and why** (the judges' words):

* **The agent threads (+0.04; the lost cell won, three of six level cells won).** `agent-stream`
  (+0.14; aesthetics 7 → 8, now ahead of T3 Code's 7): "the plan shows every step with its status, an
  hourglass marked 'Waiting for you', approval is a clear card the sidebar also flags, and 'Writing
  the answer…' shows while it streams" (j02, j06, j09), "the diff opens beside the answer at the end"
  (j02, j06) — while T3 Code "folds the plan into one line ('Tasks 0/3')". F1's foot-anchored short
  thread is the new complaint: "the conversation sits low with a large empty top, and the streaming
  table is cut by the composer" (j09; the shot shows it in both themes — gap 1). `agent-start`
  (+0.25; navigation and efficiency 8 → 9): "one click opens a new thread that is immediately listed
  and highlighted under the project, with suggestion chips; 'Ask first' is the default" (j02, j05,
  j07); "two identical '…' overflow buttons in the top bar" (j02). `agent-switch` (=; hierarchy and
  aesthetics now ahead, 8 vs 7): "the right panel stays the same in both threads, 'No changes in this
  turn' explains the empty state" (j01, j06, j07), against T3 Code's "floating git popover and docked
  diff panel swapping places"; but "the short reply sits at the bottom under a large empty area" (j01,
  j06, j07) and "'Changes 1' next to 'No changes in this turn' is contradictory" (j01).
  `agent-terminal` (=): "a full-width terminal with a named tab, and the header's Terminal button
  lights up" (j03, j05, j09) — F1's on-state tint was seen; "the top of the agent's reply is cut under
  the header" (j03, j05, j09).
* **The shared screens (=).** `settings` (+0.13) and `palette` (+0.12): "typing 'new page Ideas'
  creates the named page in three steps from a grouped palette with hints" (j01, j04, j08); the
  palette stays level with T3 Code on three cells, its "dimmed page behind very dark" (j03, j05, also
  said of T3 Code). `theme` (=): "'Switch to light theme' first under 'theme', the shortest path
  possible" (j03, j05, j07); level on navigation because T3 Code rose (7 → 8) with the same run;
  "rail icons faint", "the light sidebar and status text small" (j05, j07; the status bar measured
  6.5:1). `phone` (−0.11; mobile 9, efficiency 7 → 8 with the driver's 7 steps): "a phone-native
  layout: one bottom bar with labelled tabs, a breadcrumb with a back arrow, a rendered table, search
  with filter tabs, a count and highlighted matches including the just-typed sentence" (s01–s03);
  G1's drawer "a long dense list with small row icons" (s02) — and "the active block marked only by a
  small red dot, no caret" (s01, s03: the dark run draws no caret, "Harness artefacts", round 6).
  `first-run` (−0.11, navigation 9 → 8).
* **Notes (−0.03).** `switcher` (+0.25; hierarchy, feedback and aesthetics 8 → 9): "one right match
  with its folder, 'Create page' and 'Search the notes' fallbacks, the tree expanded to the opened
  note" (j01, j05, j07). `daily` (+0.12, hierarchy 8 → 9). `search` (−0.13):
  "results rendered and grouped by note, the opened note keeps a '1 of 4' find bar, every hit
  highlighted" (j01, j04, j09) — the hit word measured 9.9:1 now (3.8:1 in round 5); "the '1 of 4'
  counter squeezed against the field" (j01). `outline` (−0.13; accessibility 7 → 6): "the gutter's
  'editing' label and time hints tiny" (j04; 8.9:1 and 11.3:1 — size), the fold arrow "only on hover"
  (j03; it shows at rest, faint). `link-backlinks` (−0.13, judged again): "backlinks rendered as real
  links grouped by page with counts, a 'From Friday…' way back, all on the keyboard" (r01–r03);
  "the suggestion popup covers the divider above the next day's heading" (r01, r03). `keyboard`
  (−0.12; accessibility 8 → 7): "the rail's 'Calendar' focus tooltip covers the sidebar's 'Learning'
  row" (j01, j06, j09). `tasks` (−0.12): "calendar entries cut to two short lines, '+3 more' hides
  items" (j02, j04, j09).

### Brulion's gaps, ranked

Brulion is first everywhere; no cell is lost and nine are level (three of them efficiency at the
competitor's step count). This list is what costs the level cells, what keeps the thinnest margins
(`agent-switch` +1.00, `agent-terminal` +1.12, `palette` +1.25) and what the judges still name as
concrete problems — ranked by the score it costs and how many judges named it. QML under
`src/app/qml/` unless a path says otherwise.

1. **The foot-anchored short thread** (`agent-switch`, `agent-approve`, `agent-stream`; j01, j03,
   j04, j06, j07, j09 — six judges, the most named problem of the round). F1 put a short thread's
   messages at the foot of the list next to the card and the composer; the judges read the top as
   empty: "in the short thread the answer sits at the bottom, leaving a large empty area above it"
   (j06, j07, j01), "about a third of the thread's height above 'Today' is empty" (j04, j03), and
   while an answer streams the anchoring does not follow the growing content: "the streaming
   answer's table is clipped behind the composer while a large blank area remains at the top" (j09;
   the `answer-streaming` shot shows it in the dark and the light runs, the table's last row under
   the composer and 150 px empty above "Today"). Fix: `views/ChatView.qml` — keep the messages at the
   top and move the approval card up to follow the last message (no gap without the foot anchoring),
   or, if the foot stays, re-position to the end on every `contentHeight` change while the list is
   at its end, so a streaming answer never runs under the composer.
2. **The terminal cuts the answer mid-block** (`agent-terminal`: efficiency level at 4/4, won by
   1.12; j03, j05, j09). F1 keeps the list at its end when the terminal opens; the judges see the
   answer's heading "clipped under the top bar" and "the chat column squeezed". Fix:
   `views/ChatView.qml` — on the view's shrink keep the end but snap the top to a block boundary (or
   fade the cut edge), and `code/CodeView.qml` — fold the Changes panel to its toggle while the
   terminal is open on a short window, so the chat keeps its width.
3. **The thread bar's two "⋯" and the Changes count** (`agent-start` hierarchy level, `agent-switch`
   won by 1.00; j02, j01). "Two identical '…' overflow buttons in the top bar (one after Terminal, one
   at the far right)" (j02); "the header shows 'Changes 1' while the panel says 'No changes in this
   turn'" (j01: the toggle counts the uncommitted files, the panel shows the turn). Fix:
   `code/CodeView.qml` — the thread's "Open in…" menu as one labelled item inside the right "⋯" (or
   a distinct icon), the Changes toggle's tooltip and accessible name "1 uncommitted file", and the
   panel's empty state naming it ("No changes in this turn · 1 uncommitted file" under the title, as
   its footer already says).
4. **Accessibility, still the lowest category** (7.05; `outline` 6). The rail's focus tooltip covers
   the sidebar (`keyboard`, j01, j06, j09 — three judges: "the 'Calendar' tooltip overlaps the
   sidebar's 'Learning' row") — `shell/ShellRail.qml`: the focus tooltip placed clear of the sidebar's rows (above
   the list's layer with a solid fill, or after a delay during Tab traversal);
   small gutter and metadata text (j04, j05, j07 — measured 8.9–9:1: size; the "editing" label and
   the time hints at `textSm`); the fold arrow at rest is 3.6:1 and read as missing (j03 —
   `editor/BlockPartFoldArrow.qml`: `fgMuted` at rest, ≥ 4.5:1); the search's "1 of 4" counter
   squeezed against the find field (j01 — `editor/FindBar.qml`: its own padded slot).
5. **The calendar's truncated entries** (`tasks` −0.12; j02, j04, j09 — named in rounds 4–6). F2's two
   lines and "+N more" did not satisfy: "entries cut to two short lines, so most items read as
   fragments ('Pay the crew's mon…')", "the side panel says 'Nothing planned' while items hide behind
   '+3 more'" (the selected day is today, with no item: right, but unhelpful). Fix:
   `planning/CalendarMonthGrid.qml` — a click on "+N more" or on a day lists its items in the side
   panel; the day panel names the next items when the selected day has none.
6. **The palette and theme level cells** (`palette` hierarchy, consistency, aesthetics; `theme`
   navigation, aesthetics: 8 = 8 vs T3 Code). No Brulion problem named beyond "the dimmed page behind
   the palette very dark" (j03, j05 — also said of T3 Code) and "rail icons faint" (j05): T3 Code's
   palette is as good to the judges. Fix direction: a lighter scrim (the round-5 choice was the darker
   one; `tst_ui_themepalette`), the rail's idle icons at `fgMuted`; the "Switch to light theme" row's
   miniature preview larger.
7. **The phone's editing state** (`phone`, s01, s03; s02: "the drawer a long dense list with small
   row icons"). The dark run's editing shot shows no caret (the light run's does): only "a small red
   dot" marks the edited block. To check on a device first (the editing caret with the touch UI and the
   dark theme); the drawer's row icons a step larger — `shell/ShellDrawerPlaces.qml`.

Also named, smaller: the link suggestions' popup covers the divider above the next day's heading
(r01, r03 — `editor/SuggestionPopup.qml`: flip above the line near a section edge); the dim `^budget1`
next to the caret while editing (j07 — the block id shown only on hover outside the touch UI); a
search result's folder label far right of its title (j09). Where Brulion wins, the judges named: the
intro's four steps into today's journal with the caret ready, "Text size" visible on Appearance, the
palette's grouped commands and named page, "Switch to light theme" first, the plan as a checklist with
"Waiting for you" and "Writing the answer…", the "Needs approval" chip, the approval card with key
caps, the diff open at once with Stage/Revert/Commit, the Changes panel staying in place across
threads, the named terminal tab and its lit toggle, the "2 hidden" chip, the "From …" way back and
rendered backlinks, the "1 of 4" find bar with every hit highlighted, the task view and calendar, the
focus ring, the phone's labelled bottom bar, breadcrumb and search.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 7 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 7 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-7 tests/ux-bench/round-7   # MAGICK=…
```

Gap 1 first (six judges, three agent scenarios), then the level cells of gaps 3 and 6 and the
accessibility of gap 4.

## Round 7

**2026-12-05.** Brulion: the integration branch `t3/rust-rewrite-ui-benchmark` at `fc7b3baaf` (899/899
ctest), after the round-6 fix streams — H1, the agents' threads: a short thread starts at the top again;
the approval card sits right under the last message (the waiting plan step), never lower than just above
the composer, and the list follows a growing answer so nothing runs under the composer; the chat list's
top edge fades (32 px) when rows are above it; on a short window an open terminal folds the Changes
panel to its toggle; the thread's "Open in…" menu its own icon (a speech bubble with dots) instead of a
second "⋯"; the Changes toggle's tooltip and accessible name "1 uncommitted file"; the panel's empty
state "No changes in this turn — … · 1 uncommitted file from before it" with "Show uncommitted"; the
"Local / main" bar 13 px. H2, the notes and the shell: the rail's keyboard-focus tooltip below the icon
inside the rail's column; fold arrows at rest `fgMuted`; the find bar's "1 of 4" in its own padded pill;
margin labels at `textBase`; the calendar's side panel "Coming up" (the next open items by day) under
"Nothing planned"; the palette's scrim lighter (dark 60 %, light 54 %); a theme command in the palette
shows two 168×105 previews (now → target); the "Switch to light theme" row's miniature larger; the
phone's caret a 2-px accent bar that pulses but never disappears; drawer icons 22 px `fgMuted`; link
suggestions flip above the caret near the day editor's end; a search result's folder right after its
title. Built with Clang (`build-clang`, Debug), new look, dark; harness and results on branch
`t3/ux-benchmark-round-7`. The competitors again in the same versions: Obsidian 1.15.0 (nixpkgs, core
plugins only), T3 Code 0.1.13 (Chrome for Testing headless shell, build 1248). 19 scenarios, 9 judges
(Claude Opus, packets `j01`–`j09`, the same seed as rounds 1–6): every scenario's score is the median of
three independent judges, no scenario judged again. H1 and H2 changed no objectName the driver uses and
made no step unnecessary (step and shot counts are round 6's for every app and variant); one harness
artefact was found before judging and fixed — H1's driver commit parked the pointer before the
"answer-streaming" shot, which then showed the finished answer ("Harness artefacts", round 7): the six
agent scenarios were run again on all five Brulion variants and everything packed again before any judge
saw it. Every run of every app and variant ended "ok" and no two consecutive shots are identical. Every
problem the judges named for Brulion was checked against its run: the rest are the app's, except
measured claims that are not so — "Allow once" has dark text (`#1A0703` on `#FF7A66`, 7.6:1, not "a
white label under 4.5:1", j04); the fold arrow is drawn at rest, not "only on hover" (j03, j04, j08: a
1-px stroke peaking at `#838389` on black, 5.4:1 — too thin to be seen, gap 4); the note's properties
line is `#A8A8B0`/`#93939B` on black (9:1, 6.7:1: small, not "low-contrast", j06). `j07` again ran a short
Python step on its own votes file (to drop an empty entry; it read nothing outside its packet); every
file parses and the votes are kept. Data: `tests/ux-bench/round-7/` (as rounds 1–6; `manifest.json` names
the driver commit of the runs made again).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.25** | 5.75 | **8.17** | 6.33 | **8.20** | 5.80 | 6.80 |
| consistency | **8.00** | 6.50 | **8.17** | 6.67 | **8.20** | 6.40 | 6.80 |
| density & clarity | **8.38** | 5.00 | **8.50** | 6.17 | **8.60** | 5.20 | 5.60 |
| navigation & wayfinding | **8.75** | 6.38 | **8.33** | 6.33 | **8.60** | 6.20 | 6.60 |
| efficiency (steps) | **8.88** | 6.38 | **9.00** | 7.67 | **9.20** | 5.20 | 5.00 |
| feedback & state | **8.63** | 5.00 | **8.50** | 6.17 | **8.80** | 5.20 | 6.00 |
| keyboard & accessibility | **7.13** | 5.25 | **7.17** | 5.33 | **7.20** | 5.80 | 5.00 |
| aesthetics & delight | **8.25** | 5.63 | **8.00** | 6.83 | **8.20** | 5.80 | 6.80 |
| onboarding (first run) | | | | | **9** | 5 | 2 |
| mobile (phone) | | | | | **8** | 6 | 4 |
| **overall** | **8.28** | 5.74 | **8.23** | 6.44 | **8.40** | 5.66 | 5.46 |

Over every scenario each app did (round 6 → round 7):

| Category | Brulion (19) | Obsidian (13) | T3 Code (11) |
|---|---|---|---|
| hierarchy | 8.32 → 8.21 | 5.62 → 5.77 | 6.91 → 6.55 |
| consistency | 8.11 → 8.11 | 6.38 → 6.46 | 6.73 → 6.73 |
| clarity | 8.37 → 8.47 | 5.00 → 5.08 | 6.18 → 5.91 |
| navigation | 8.58 → 8.58 | 6.38 → 6.31 | 6.73 → 6.45 |
| efficiency | 8.95 → 9.00 | 6.00 → 5.92 | 6.64 → 6.45 |
| feedback | 8.58 → 8.63 | 5.00 → 5.08 | 6.09 → 6.09 |
| accessibility | 7.05 → 7.16 | 5.62 → 5.46 | 5.45 → 5.18 |
| aesthetics | 8.11 → 8.16 | 5.54 → 5.69 | 7.18 → 6.82 |
| onboarding | 9 → 9 | 5 → 5 | 3 → 2 |
| mobile | 9 → 8 | 6 → 6 | 4 → 4 |
| **overall** | **8.41 → 8.33** | 5.65 → 5.68 | 5.89 → 5.62 |

**Brulion is first in all 19 scenarios and in every category of every group**, overall 8.33
(−0.08: the phone's mobile 9 → 8 and `settings` −0.25; agents +0.08). Per scenario and category it is
**behind in no cell** (none in round 6 either). It is **level in 8** (9 in round 6): `open-edit`
navigation (8) and efficiency (8, 4/4 steps) and `switcher` efficiency (9, 3/3 steps) vs Obsidian;
`palette` consistency and navigation (8), `agent-terminal` efficiency (9, 4/4 steps), `agent-switch`
efficiency (9, 2/2 steps) and aesthetics (8) vs T3 Code. Of round 6's nine level cells, five are now won
(`palette` hierarchy 8 vs 7 and aesthetics 8 vs 7, `theme` navigation 8 vs 7 and aesthetics 9 vs 8,
`agent-start` hierarchy 8 vs 7), four stay level (`switcher`, `agent-terminal` and `agent-switch`
efficiency, `palette` consistency), and four are new: `open-edit` navigation (Brulion 9 → 8) and
efficiency (Obsidian 7 → 8 with the same four steps), `palette` navigation (Brulion 9 → 8, T3 Code 7 →
8) and `agent-switch` aesthetics (T3 Code 7 → 8 with the same run). Four level cells are efficiency at
the competitor's step count: no fewer steps are possible there. No scenario is won by less than 0.5; the
thinnest margins are `agent-switch` (+1.12), `palette` (+1.13) and `agent-terminal` (+1.37).
Accessibility is still Brulion's lowest category (7.16, +0.11): 7 in 16 scenarios, 8 in `theme`,
`keyboard` and `agent-approve`; `outline` is back to 7 (was 6).

**Change from round 6** (round 6 → round 7; ±0.5 or more marked):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.50 → 8.25 | 5.63 → 5.75 | 8.17 → 8.17 | 6.83 → 6.33 (−0.50) | 8.20 → 8.20 | 5.60 → 5.80 | 7.00 → 6.80 |
| consistency | 8.00 → 8.00 | 6.38 → 6.50 | 8.00 → 8.17 | 6.50 → 6.67 | 8.40 → 8.20 | 6.40 → 6.40 | 7.00 → 6.80 |
| clarity | 8.38 → 8.38 | 4.88 → 5.00 | 8.17 → 8.50 | 6.33 → 6.17 | 8.60 → 8.60 | 5.20 → 5.20 | 6.00 → 5.60 |
| navigation | 8.88 → 8.75 | 6.50 → 6.38 | 8.33 → 8.33 | 6.67 → 6.33 | 8.40 → 8.60 | 6.20 → 6.20 | 6.80 → 6.60 |
| efficiency | 8.75 → 8.88 | 6.25 → 6.38 | 9.00 → 9.00 | 7.83 → 7.67 | 9.20 → 9.20 | 5.60 → 5.20 | 5.20 → 5.00 |
| feedback | 8.75 → 8.63 | 4.75 → 5.00 | 8.33 → 8.50 | 6.17 → 6.17 | 8.60 → 8.80 | 5.40 → 5.20 | 6.00 → 6.00 |
| accessibility | 6.88 → 7.13 | 5.63 → 5.25 | 7.17 → 7.17 | 5.67 → 5.33 | 7.20 → 7.20 | 5.60 → 5.80 | 5.20 → 5.00 |
| aesthetics | 8.13 → 8.25 | 5.50 → 5.63 | 8.00 → 8.00 | 6.83 → 6.83 | 8.20 → 8.20 | 5.60 → 5.80 | 7.60 → 6.80 (−0.80) |
| onboarding | | | | | 9 → 9 | 5 → 5 | 3 → 2 (−1) |
| mobile | | | | | 9 → 8 (−1) | 6 → 6 | 4 → 4 |
| **overall** | 8.28 → **8.28** | 5.69 → 5.74 | 8.15 → **8.23** | 6.60 → 6.44 | 8.48 → **8.40** | 5.66 → 5.66 | 5.78 → 5.46 |

The competitors ran the same versions and steps; their moves are the judges' noise as in rounds 2–6
(T3 Code's shared aesthetics −0.80 — one point each in `first-run`, `palette`, `settings` and `phone` —
and agent hierarchy −0.50 with identical runs; named: "the palette text tiny on a heavily dimmed
backdrop", "the sidebar says 'No threads yet' while the new thread is open"; `agent-diff` −0.62). Brulion's agent threads gained on
clarity (+0.33), consistency and feedback (+0.17); its notes traded hierarchy (−0.25: `open-edit` and
`search` 9 → 8) for accessibility (+0.25: `outline` 6 → 7, `keyboard` 7 → 8); its shared screens lost
the phone's mobile point (9 → 8) and `settings`' hierarchy, accessibility and aesthetics (9/8/9 → 8/7/8).

| Scenario | Brulion | Obsidian | T3 Code | Round 6 (B / O / T) | Steps B / O / T | Winner, margin |
|---|---:|---:|---:|---|---|---|
| first-run | 8.11 | 5.56 | 4.78 | 8.11 / 5.67 / 5.22 | **5** / 9 (3 estimated) / 6 | Brulion +2.55 |
| open-edit | 8.13 | 6.13 | – | 8.38 / 5.75 | 4 / 4 | Brulion +2.00 |
| outline | 8.13 | 6.00 | – | 8.00 / 5.88 | **6** / 7 | Brulion +2.13 |
| link-backlinks | 8.00 | 6.25 | – | 8.00 / 6.38 | 7 / 7 | Brulion +1.75 |
| daily | 8.63 | 6.13 | – | 8.50 / 6.25 | **3** / 4 | Brulion +2.50 |
| switcher | 8.50 | 6.50 | – | 8.63 / 6.50 | 3 / 3 | Brulion +2.00 |
| search | 8.38 | 5.88 | – | 8.50 / 5.75 | 3 / 3 | Brulion +2.50 |
| palette | 8.38 | 6.13 | 7.25 | 8.50 / 6.13 / 7.25 | **3** / 5 / 3 | Brulion +1.13 |
| tasks | 8.25 | 3.25 | – | 8.13 / 3.13 | **2** / 3 (no calendar) | Brulion +5.00 |
| settings | 8.63 | 6.00 | 5.88 | 8.88 / 6.25 / 6.25 | **2** / 3 / 4 | Brulion +2.63 |
| theme | 8.75 | 5.88 | 6.50 | 8.38 / 5.75 / 6.88 | **3** / 5 / 6 | Brulion +2.25 |
| keyboard | 8.25 | 5.75 | – | 8.13 / 5.88 | **16** (no mouse) / 19 | Brulion +2.50 |
| agent-start | 8.13 | – | 6.38 | 8.13 / 6.50 | 3 / 3 (+2 setup) | Brulion +1.75 |
| agent-stream | 8.13 | – | 6.38 | 8.00 / 6.38 | 0 / 0 | Brulion +1.75 |
| agent-approve | 8.50 | – | 6.00 | 8.25 / 6.00 | 1 / 1 | Brulion +2.50 |
| agent-diff | 8.38 | – | 6.13 | 8.38 / 6.75 | **0** / 2 | Brulion +2.25 |
| agent-terminal | 8.00 | – | 6.63 | 8.00 / 6.88 | 4 / 4 | Brulion +1.37 |
| agent-switch | 8.25 | – | 7.13 | 8.13 / 7.13 | 2 / 2 | Brulion +1.12 |
| phone | 8.11 | 5.00 | 5.44 | 8.11 / 4.78 / 5.67 | **7** / 8 / 5 | Brulion +2.67 |

Steps as in round 6 for every app (T3 Code's `settings` is 4 in both rounds' data; round 6's table said
5). **Time to first paint** (medians of the dark runs; the machine quiet, load about 1): Brulion's
remote control and the notebook ready 0.56 s after the process starts, idle 1.5 s, its background views
built 6.2 s; Obsidian's window 3.6 s, its workspace 5.1 s; T3 Code's server 2.0 s, its first contentful
paint 0.05 s after navigation — all as in round 6.

**What moved, and why** (the judges' words):

* **The agent threads (+0.08; the cells H1 aimed at won, two new level cells from T3 Code's noise).**
  `agent-approve` (+0.25; clarity and feedback 8 → 9): "a prominent card with a plain reason, the
  command, and Allow once / Always allow / Reject buttons with number keys" (j03, j04, j08) — no judge
  names round 6's empty top or a card far from its step; "the 'Waiting for you' chip sits far right of
  the step it belongs to" (j03) and "'Always allow' next to 'Allow once' with the same size" (j08).
  `agent-stream` (+0.13; clarity 8 → 9), judged on a shot of the answer really half written for the
  first time since round 6's park: "the plan shows each step checked off, 'Writing the answer…' during
  streaming, the diff when done" (j02, j06, j09) — and all three name "a stray empty bullet mid-stream"
  (gap 1). `agent-switch` (+0.12; consistency 8 → 9): "the layout stays the same in both threads, the
  panel explains 'No changes in this turn' with 'Show uncommitted'" (j01, j06, j07) — H1's empty state;
  round 6's "the short reply sits at the bottom under a large empty area" (j01, j06, j07 then) is gone;
  now "the red-outlined Changes pill reads like an error, and the panel takes a third of the width on a
  question-only thread" (j07), "many small header icons" (j06); aesthetics level because T3 Code rose
  7 → 8. `agent-terminal` (=): "a full-width terminal with a named tab and the header's Terminal button
  lit" (j03, j05, j09) — round 6's "top of the reply cut under the header" is named by no judge (H1's
  fade and the folded Changes panel); "the tab strip's split/layout icons small and unlabelled" (j03,
  j09). `agent-start` (=, hierarchy now ahead 8 vs 7): "one click opens a new thread listed and selected
  under pantry, 'Ask first' the default" (j02, j05, j07) — round 6's "two identical '…'" is gone; "the
  explanatory line and the Local/main footer small grey" (j07). `agent-diff` (=): "the diff in view with no
  clicks, Stage/Revert/Commit under it" (j01, j05, j09); "diff text small and dense" (j09).
* **The shared screens (−0.08).** `theme` (+0.37; hierarchy, accessibility, aesthetics up, both round-6
  level cells won): "'Switch to light theme' first with a Dark now → Light preview, Enter applies it in
  three steps" (j03, j05, j07) — H2's previews. `palette` (−0.12; navigation 9 → 8): "grouped, 'new page
  Ideas' named in one Enter" (j01, j04, j08); "the 'Switch to light theme' row shows a plain white
  rectangle as its icon, off the icon column" (j08 — H2's larger miniature). `settings` (−0.25): "the
  'New look… redesign in progress' row at the top is internal jargon" (j08), "description lines small"
  (j01, j06). `phone` (=; feedback 8 → 9, mobile 9 → 8): the caret is drawn now (H2), "an 'editing' dot
  and a formatting toolbar above the bar" (j04); "a dense drawer" (j03), "the drawer opens over content
  that still peeks through, the bottom bar stays while editing" (j04), "the block ID shows raw while
  editing" (j07, the `^budget1` of round 6). `first-run` (=).
* **Notes (=).** `outline` (+0.13; accessibility 6 → 7): "Alt+Up moves the item, an 'editing' marker,
  a '2 hidden' badge" (j03, j04, j08) — yet all three still say the fold arrow "appears only on hover"
  (it is drawn at rest, too thin: gap 4). `keyboard` (+0.12; accessibility 7 → 8): "Tab lands on a
  clearly ringed rail button with a 'Calendar' tooltip" (j01, j06, j09) — H2's tooltip below the icon;
  "the tooltip overlaps the sidebar edge" (j06), "the raw [[Groceries]] while the caret is in the block"
  (j09). `tasks` (+0.12; efficiency 9 → 10): "a month calendar with a 'Coming up' panel" (j02, j04, j09
  — H2), still "entries truncated ('Meeting with the renovatio…'), '+3 more'". `daily` (+0.13,
  aesthetics 8 → 9). `link-backlinks` (=): "a 'From Friday…' way back, backlinks rendered and grouped"
  (j02, j04, j08) — and all three name "the suggestion popup opens above the line and covers the text of
  the items above it" (H2's flip; gap 2). `open-edit` (−0.25; hierarchy and navigation 9 → 8): "computed
  totals, the sentence before the block id, an 'editing' marker and 'Block 3 of 18'" (j02, j06, j07);
  "the 10-badge on the rail overlaps its icon" (j02, also in `daily`), "small grey body and properties
  text" (j06, measured 9:1 and 6.7:1: size). `search` (−0.12; hierarchy 9 → 8): "rendered snippets, the
  '1 of 4' find bar, every hit highlighted" (j01, j04, j09); "the match in the table cell is a thin
  outline plus a low-contrast blue tint, easy to miss" (j09: gap 6). `switcher` (−0.13, feedback 9 → 8).

### Brulion's gaps, ranked

Brulion is first everywhere; no cell is lost and eight are level (four of them efficiency at the
competitor's step count). This list is what costs the other level cells, what keeps the thinnest
margins (`agent-switch` +1.12, `palette` +1.13, `agent-terminal` +1.37) and what the judges still name
as concrete problems — ranked by how many judges named it and the score it costs. QML under
`src/app/qml/` unless a path says otherwise.

1. **The streaming answer's empty bullet** (`agent-stream`; j02, j06, j09 — every judge of the
   scenario). While the answer is written, a list item whose marker has arrived but not its text is drawn
   as an empty "•" under the list ("a dangling empty bullet appears while streaming", "render list items
   only once they have text, or show a typing caret in it"). Fix: `views/ChatView.qml` — the footer's
   `turn.partial`, rendered as Markdown: hold back an unfinished last line (a bare list marker, an open
   table row, an unclosed fence) until its first characters arrive, or draw a caret in it.
2. **The link suggestions cover the lines above** (`link-backlinks`; j02, j04, j08 — every judge of the
   scenario; round 6's r01/r03 named the divider only). H2 flips the popup above the caret near the day
   editor's end; in the shot it hides "Dinner idea: pan…", "or tomato sou…" and "Quick notes (Ctrl…" —
   three lines the user is reading. Fix: `editor/SuggestionPopup.qml` — flip only when the window (not
   the day editor) has no room below, so a journal day's end keeps the popup under the caret over the
   next day's heading; or, flipped, keep it narrow and offset right of the caret's line start.
3. **The level cells** (`open-edit` navigation, `palette` consistency and navigation, `agent-switch`
   aesthetics). Named: the rail's count badge "overlaps the icon it belongs to" (j02, `open-edit`,
   `daily`) — `shell/ShellRail.qml`: the badge on the icon's top-right corner with a ring of the rail's
   colour; the palette's theme row "a plain white rectangle as its icon, off the icon column" (j08) —
   `components/BPalette.qml`: a line icon in the icon column (the two previews under the list already
   show the themes); the Changes toggle's on state "outlined in red like an error state" and the panel
   "a third of the width to say 'No changes in this turn' on a question-only thread" (j07) —
   `code/CodeView.qml`: the on state an accent tint without the coral border (or a neutral one), and
   the panel folded to its toggle when the turn changed nothing and nothing is uncommitted elsewhere.
4. **Accessibility, still the lowest category** (7.16). The fold arrow is read as hover-only by three
   judges (j03, j04, j08) although it is drawn at rest — a 1-px stroke peaking at `#838389` on black:
   `editor/BlockPartFoldArrow.qml` a heavier stroke (1.5–2 px) or a larger glyph at rest. The terminal's
   tab-strip icons (split, layout, maximise, search) "small and unlabelled" (j03, j09) —
   `terminal/TerminalPanel.qml`: tooltips with keys, 24-px targets. The "Thoughts" line and the turn's
   summary "small grey" (j02, j06), the diff's line numbers small and dim (j01, j09).
5. **The calendar's truncated entries** (`tasks`; j02, j04, j09 — named in rounds 4–7). H2's "Coming up"
   was seen and praised; the grid's pills still cut titles ("Pay the crew's mon…") and hide items behind
   "+3 more". Fix: `planning/CalendarMonthGrid.qml` — the full title in a tooltip and on focus; a click on
   "+N more" lists that day in the side panel.
6. **The opened note's find hits in selection blue** (`search`; j09). The results list marks "paint" in
   amber; in the opened note the hit in the table cell is the selection colour (`#4F668B` on the cell's
   `#3A475E`, 1.4:1 between them; the text 5:1) with a thin outline. Fix: `editor/TableBlockView.qml`
   and `editor/BlockText.qml` — find hits in the same amber hit tint as the results, the current one
   stronger.
7. **"New look" first in Appearance** (`settings` −0.25; j08: "internal jargon a user does not need
   first"). Fix: `views/SettingsView.qml` — Theme and Text size first, the New look switch lower (it goes
   when every view follows the redesign, docs/REDESIGN.md).
8. **The phone's drawer and editing chrome** (`phone` mobile 9 → 8; j03, j04, j07). "A dense drawer",
   "the drawer opens over content that still peeks through", "the bottom bar stays while editing", "the
   block ID shows raw while editing" (`^budget1` beside the caret, as in round 6). Fix:
   `shell/ShellDrawerPlaces.qml` and the drawer's scrim (a stronger dim, as the palette's); the block id
   shown only on demand in the touch UI.

Also named, smaller: the rail's focus tooltip still meets the sidebar's edge (j06); the raw
`[[Groceries]]` while the caret is in its block (j09 — by design, the edited block shows its source);
"at 5 pm" not offered as a reminder in the journal (j07); the intro's English card shorter than Polski's
(j08). Where Brulion wins, the judges named: the intro's four steps into today's journal with the caret
ready, Settings open on Appearance with Text size, the palette's grouped commands and named page,
"Switch to light theme" first with its Dark now → Light preview, Alt+Up and the "2 hidden" chip, the "From
…" way back and rendered backlinks, the "1 of 4" find bar, the task view with the calendar's "Coming up",
the clear focus ring with its tooltip and Ctrl+J's caret, the plan as a checklist with "Waiting for you"
and "Writing the answer…", the approval card with key caps under its step, "Needs approval" in the
sidebar, the diff open at once with Stage/Revert/Commit, the Changes panel that keeps its place with "No
changes in this turn" and "Show uncommitted", the named terminal tab and its lit toggle, the phone's
labelled bottom bar, breadcrumb, editing toolbar and search.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 8 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 8 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-8 tests/ux-bench/round-8   # MAGICK=…
```

Gaps 1 and 2 first (every judge of their scenarios), then the level cells of gap 3 and the fold arrow
of gap 4. Before judging, check that no shot of a moment that moves (`answer-streaming`) equals the next
one: a gesture during a stream costs up to 4 s.

## Round 8

**2026-12-05.** Brulion: the integration branch `t3/rust-rewrite-ui-benchmark` at `18d27de82` (main's
"Release v0.38.0" `edd8b47c8` plus the round-7 fix streams; 957/957 ctest; since Phase 0 the build also
builds and tests the Rust half). I1, the agents' threads: a streaming answer holds back an unfinished last
line (a bare list or task marker, a lone `#`, an opening fence, a table row), so no empty bullet; the
Changes toggle's on state an accent tint with a coral icon, no border; a thread whose last turn changed
nothing folds the Changes panel to its toggle; the terminal's tools labelled ("New", "Split right",
"Split down", "Maximize", "Find") on a wide panel, 28 px, with tooltips and keys; "Thoughts" 13 px; the
diff's line numbers at the code's size; a new thread's question 24 px. I2, the notes and the shell: link
suggestions flip above the caret only when the window has no room below; the rail's count badge on the
icon's top-right corner with a ring; the palette's theme rows with line icons; a heavier fold arrow (16 px,
2-px stroke); the calendar's busy weeks grow (every entry of the sample's December shows), full titles in a
tooltip for the keyboard-selected day; find hits in the opened note in amber; Appearance's order Theme,
Text size, … with New look second to last; the phone's drawer over a deeper scrim with 52-px rows. Built
with Clang (`build-clang`, Debug), new look, dark; harness and results on branch `t3/ux-benchmark-round-8`.
The competitors again in the same versions: Obsidian 1.15.0 (nixpkgs, core plugins only), T3 Code 0.1.13
(Chrome for Testing headless shell, build 1248). 19 scenarios, 12 judges (Claude Opus, packets
`j01`–`j09` with the seed of rounds 1–7, then `r01`–`r03` for `outline` after the harness fix below):
every scenario's score is the median of three independent judges. I1 and I2 changed no objectName the
driver uses and made no step unnecessary: every run of every app and variant ended "ok" with round 7's
step and shot counts, and no two consecutive shots are identical (`magick compare` AE > 0 everywhere; the
streaming shot shows the answer half written, three list items and no empty bullet). One harness artefact
was found in the judges' reasons and fixed: Brulion's fold-arrow step said "(on hover)" ("Harness
artefacts", round 8); `outline` was run again and judged again. Every problem the judges named for Brulion
was checked against its run: the rest are the app's, except measured claims that are not so — "Allow
once" has dark text (`#1A0703` on `#FF7A66`, 7.6:1, not "white text below 4.5:1", j04); the diff's
"3 unchanged lines" is `#A5A5AD` on `#141417` (about 7.9:1) and "Thoughts" `#A9A9B1` on black (9:1):
small, not "low-contrast" (j05, j09); the link suggestions do not cover the next day's heading (j08) —
the popup ends 3 px above it, over the day divider. Every votes file parses. Data:
`tests/ux-bench/round-8/` (as rounds 1–7; `manifest.json` names the driver commit of the run made again).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **8.00** | 5.63 | **8.17** | 6.17 | **8.40** | 6.20 | 7.00 |
| consistency | **8.00** | 6.63 | **8.00** | 6.50 | **8.20** | 6.80 | 6.80 |
| density & clarity | **8.13** | 4.88 | **8.33** | 6.17 | **8.60** | 5.20 | 6.20 |
| navigation & wayfinding | **8.63** | 6.75 | **8.00** | 6.50 | **8.20** | 6.20 | 6.40 |
| efficiency (steps) | **8.88** | 6.25 | **9.40** | 7.60 | **9.40** | 5.20 | 5.20 |
| feedback & state | **8.50** | 5.13 | **8.50** | 6.33 | **8.80** | 5.00 | 6.00 |
| keyboard & accessibility | **7.13** | 5.50 | **7.17** | 5.33 | **7.20** | 5.60 | 4.80 |
| aesthetics & delight | **8.00** | 5.38 | **8.00** | 6.67 | **8.40** | 6.00 | 7.20 |
| onboarding (first run) | | | | | **9** | 5 | 3 |
| mobile (phone) | | | | | **8** | 5 | 4 |
| **overall** | **8.16** | 5.77 | **8.20** | 6.41 | **8.42** | 5.62 | 5.66 |

(The agents' efficiency is over five scenarios this round: two of `agent-stream`'s three judges left
efficiency `null` — the scenario has no steps — so its median is `null`; round 7 counted an 8 there. On the
same five scenarios round 7's was 9.20.)

Over every scenario each app did (round 7 → round 8):

| Category | Brulion (19) | Obsidian (13) | T3 Code (11) |
|---|---|---|---|
| hierarchy | 8.21 → 8.16 | 5.77 → 5.85 | 6.55 → 6.55 |
| consistency | 8.11 → 8.05 | 6.46 → 6.69 | 6.73 → 6.64 |
| clarity | 8.47 → 8.32 | 5.08 → 5.00 | 5.91 → 6.18 |
| navigation | 8.58 → 8.32 | 6.31 → 6.54 | 6.45 → 6.45 |
| efficiency | 9.00 → 9.17 | 5.92 → 5.85 | 6.45 → 6.40 |
| feedback | 8.63 → 8.58 | 5.08 → 5.08 | 6.09 → 6.18 |
| accessibility | 7.16 → 7.16 | 5.46 → 5.54 | 5.18 → 5.09 |
| aesthetics | 8.16 → 8.11 | 5.69 → 5.62 | 6.82 → 6.91 |
| onboarding | 9 → 9 | 5 → 5 | 2 → 3 |
| mobile | 8 → 8 | 6 → 5 | 4 → 4 |
| **overall** | **8.33 → 8.29** | 5.68 → 5.62 | 5.62 → 5.74 |

**Brulion is first in all 19 scenarios and in every category of every group**, overall 8.29 (−0.04:
navigation −0.26 and clarity −0.15, one point each in several notes scenarios, against efficiency +0.17).
Per scenario and category it is **behind in no cell** (none in rounds 6 and 7 either). It is **level in 8**
(8 in round 7): `open-edit` navigation (8), `outline` clarity (7) and `switcher` efficiency (9, 3/3 steps)
vs Obsidian; `palette` hierarchy, consistency and aesthetics (8), `agent-terminal` efficiency (9, 4/4
steps) and `agent-switch` efficiency (9, 2/2 steps) vs T3 Code. Of round 7's eight level cells, three are
now won (`open-edit` efficiency 8 vs 7, `palette` navigation 8 vs 7, `agent-switch` aesthetics 8 vs 7 —
each the competitor's point lost with an identical run), five stay level, and three are new: `palette`
hierarchy and aesthetics (T3 Code 7 → 8 with the same run) and `outline` clarity (Brulion 8 → 7 in the
judging again: "the journal stream is dense, the gutter labels compete"). Three level cells are efficiency
at the competitor's step count: no fewer steps are possible there. No scenario is won by less than 0.5; the
thinnest margins are `palette` (+0.88 over T3 Code, was +1.13), `agent-switch` (+1.00) and
`agent-terminal` (+1.50). Accessibility stays Brulion's lowest category (7.16): 7 in 16 scenarios, 8 in
`settings`, `keyboard` and `agent-approve`.

**Change from round 7** (round 7 → round 8; ±0.5 or more marked):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.25 → 8.00 | 5.75 → 5.63 | 8.17 → 8.17 | 6.33 → 6.17 | 8.20 → 8.40 | 5.80 → 6.20 | 6.80 → 7.00 |
| consistency | 8.00 → 8.00 | 6.50 → 6.63 | 8.17 → 8.00 | 6.67 → 6.50 | 8.20 → 8.20 | 6.40 → 6.80 | 6.80 → 6.80 |
| clarity | 8.38 → 8.13 | 5.00 → 4.88 | 8.50 → 8.33 | 6.17 → 6.17 | 8.60 → 8.60 | 5.20 → 5.20 | 5.60 → 6.20 (+0.60) |
| navigation | 8.75 → 8.63 | 6.38 → 6.75 | 8.33 → 8.00 | 6.33 → 6.50 | 8.60 → 8.20 | 6.20 → 6.20 | 6.60 → 6.40 |
| efficiency | 8.88 → 8.88 | 6.38 → 6.25 | 9.00 → 9.40 (see above) | 7.67 → 7.60 | 9.20 → 9.40 | 5.20 → 5.20 | 5.00 → 5.20 |
| feedback | 8.63 → 8.50 | 5.00 → 5.13 | 8.50 → 8.50 | 6.17 → 6.33 | 8.80 → 8.80 | 5.20 → 5.00 | 6.00 → 6.00 |
| accessibility | 7.13 → 7.13 | 5.25 → 5.50 | 7.17 → 7.17 | 5.33 → 5.33 | 7.20 → 7.20 | 5.80 → 5.60 | 5.00 → 4.80 |
| aesthetics | 8.25 → 8.00 | 5.63 → 5.38 | 8.00 → 8.00 | 6.83 → 6.67 | 8.20 → 8.40 | 5.80 → 6.00 | 6.80 → 7.20 |
| onboarding | | | | | 9 → 9 | 5 → 5 | 2 → 3 (+1) |
| mobile | | | | | 8 → 8 | 6 → 5 (−1) | 4 → 4 |
| **overall** | 8.28 → **8.16** | 5.74 → 5.77 | 8.23 → **8.20** | 6.44 → 6.41 | 8.40 → **8.42** | 5.66 → 5.62 | 5.46 → 5.66 |

The competitors ran the same versions and steps; their moves are the judges' noise as in rounds 2–7
(T3 Code's shared +0.20 — `first-run` onboarding 2 → 3, `palette` +0.25 with hierarchy, clarity and
aesthetics 7 → 8, `settings` +0.37 — and `agent-diff` +0.62 with five categories up one; Obsidian's
`open-edit` −0.50 and the phone's mobile 6 → 5). Brulion's notes lost a point here and there (hierarchy and
aesthetics −0.25: `daily` and `switcher` 9 → 8), its agents held (−0.03), its shared screens rose
(`settings` +0.37).

| Scenario | Brulion | Obsidian | T3 Code | Round 7 (B / O / T) | Steps B / O / T | Winner, margin |
|---|---:|---:|---:|---|---|---|
| first-run | 8.11 | 5.89 | 5.00 | 8.11 / 5.56 / 4.78 | **5** / 9 (3 estimated) / 6 | Brulion +2.22 |
| open-edit | 8.00 | 5.63 | – | 8.13 / 6.13 | 4 / 4 | Brulion +2.37 |
| outline | 8.00 | 6.00 | – | 8.13 / 6.00 | **6** / 7 | Brulion +2.00 |
| link-backlinks | 8.13 | 6.38 | – | 8.00 / 6.25 | 7 / 7 | Brulion +1.75 |
| daily | 8.38 | 6.50 | – | 8.63 / 6.13 | **3** / 4 | Brulion +1.88 |
| switcher | 8.13 | 6.50 | – | 8.50 / 6.50 | 3 / 3 | Brulion +1.63 |
| search | 8.13 | 6.00 | – | 8.38 / 5.88 | 3 / 3 | Brulion +2.13 |
| palette | 8.38 | 6.13 | 7.50 | 8.38 / 6.13 / 7.25 | **3** / 5 / 3 | Brulion +0.88 |
| tasks | 8.25 | 3.50 | – | 8.25 / 3.25 | **2** / 3 (no calendar) | Brulion +4.75 |
| settings | 9.00 | 5.88 | 6.25 | 8.63 / 6.00 / 5.88 | **2** / 3 / 4 | Brulion +2.75 |
| theme | 8.63 | 6.00 | 6.38 | 8.75 / 5.88 / 6.50 | **3** / 5 / 6 | Brulion +2.25 |
| keyboard | 8.25 | 5.63 | – | 8.25 / 5.75 | **16** (no mouse) / 19 | Brulion +2.62 |
| agent-start | 8.00 | – | 6.13 | 8.13 / 6.38 | 3 / 3 (+2 setup) | Brulion +1.87 |
| agent-stream | 8.00 | – | 6.14 | 8.13 / 6.38 | 0 / 0 | Brulion +1.86 |
| agent-approve | 8.63 | – | 5.75 | 8.50 / 6.00 | 1 / 1 | Brulion +2.88 |
| agent-diff | 8.38 | – | 6.75 | 8.38 / 6.13 | **0** / 2 | Brulion +1.63 |
| agent-terminal | 8.00 | – | 6.50 | 8.00 / 6.63 | 4 / 4 | Brulion +1.50 |
| agent-switch | 8.00 | – | 7.00 | 8.25 / 7.13 | 2 / 2 | Brulion +1.00 |
| phone | 8.00 | 4.89 | 5.44 | 8.11 / 5.00 / 5.44 | **7** / 8 / 5 | Brulion +2.56 |

Steps as in round 7 for every app. **Time to first paint** (medians of the dark runs; the machine quiet,
load about 1): Brulion's remote control and the notebook ready 0.56 s after the process starts, idle 1.5 s,
its background views built 6.2 s; Obsidian's window 3.6 s, its workspace 5.1 s; T3 Code's server 2.0 s, its
first contentful paint 0.05 s after navigation — all as in round 7.

**What moved, and why** (the judges' words):

* **The agent threads (−0.03; I1's targets met, no new level cell).** `agent-stream` (−0.13; clarity 9 →
  8): no judge names an empty bullet any more (round 7's gap 1, every judge then) — "the plan step by step
  with check marks, 'Writing the answer…' during streaming, a one-line summary with the diff beside it when
  done" (j02, j06, j09); named now: "the approval card's light-blue border clashes with the coral accent"
  (j06 — the card's keyboard focus ring, `#9FC3E6`, 2 px), "the plan card stays at the top while the answer
  streams" (j06), "'Thoughts' and the work summary small grey" (j09; 9:1, size). `agent-switch` (−0.25;
  consistency and navigation 9 → 8, aesthetics now won 8 vs 7): "the Changes panel with the diff and
  Stage/Commit is back on return, the header and composer identical across threads" (j01, j06, j07) — I1's
  fold of a quiet turn read as intended, and round 7's "red-outlined Changes pill reads like an error" is
  gone; named: "the accent-filled selected row is loud and lowers the title's contrast" (j01, j06), "thread
  titles truncate to two lines" (j06, j07). `agent-terminal` (=): "a full-width terminal with a named tab and
  labelled New, Split right, Split down, Maximize and Find, the header's Terminal button lit" (j03, j05, j09)
  — round 7's "small unlabelled tab-strip icons" is gone; "several header icons (comments, search, bell,
  panel) small and unlabelled" (j03). `agent-approve` (+0.13; efficiency 9 → 10): "a dedicated card, the
  command and purpose, Allow once with keys 1/2/3, 'Waiting for you' on its step, 'Needs approval' in the
  sidebar" (j03, j04, j08); "Details collapsed: the working directory not shown" (j03). `agent-start`
  (−0.13; navigation 9 → 8): "one click opens a new thread listed and selected under pantry, 'Ask first' the
  default" (j02, j05, j07); "the empty state sits low in a very large black canvas" (j07), "the Local/main
  footer and the header icons small and unlabelled" (j02, j05). `agent-diff` (=): "the diff in view with no
  clicks" (j01, j05, j09); "the 'unchanged lines' rows small" (j05, j09).
* **The shared screens (+0.02).** `settings` (+0.37; hierarchy, accessibility and aesthetics up): "Settings
  open straight on Appearance with Text size the second row; one click enlarges the whole interface" (j01,
  j06, j08) — I2's order; round 7's "'New look' at the top is internal jargon" is named by no judge.
  `palette` (=; navigation now won, hierarchy and aesthetics level because T3 Code rose 7 → 8): "grouped,
  'new page Ideas' becomes one action, the page opens with the caret ready" (j01, j04, j08); "the 'editing'
  label with a red dot beside the block is unexplained" (j08). No judge names round 7's "plain white
  rectangle" theme icon (I2's line icons). `theme` (−0.12; accessibility 8 → 7): "'Switch to light theme'
  first with a Dark now → Light preview, three steps" (j03, j05, j07); "the dimmed backdrop and small grey
  footer hints" (j07). `phone` (−0.11; navigation 9 → 8): "one bottom bar, a breadcrumb with a back arrow,
  search with filters and highlights" (j03, j04, j07); "the editing toolbar stacks a second bar over the tab
  bar" (j03, j07), "the drawer is long and mixes app sections with pages" (j04), "small grey type in the
  drawer" (j03) — I2's deeper scrim is named by no judge (round 7: "content still peeks through").
  `first-run` (=): "the selected English card shorter than Polski" (j06, as in round 7).
* **Notes (−0.12).** `link-backlinks` (+0.13; clarity 8 → 9): round 7's "the suggestions cover the lines
  above" (every judge then) is gone — the popup sits under the caret; "it slightly overlaps the next day's
  heading" (j08: it ends 3 px above it, over the divider), "the Context panel opens only with Ctrl+\" (j02).
  `outline` (−0.13; clarity 8 → 7, judged again): "Alt+Up, a caret and an 'editing' marker, fold arrows that
  show all the time, a '2 hidden' chip" (r01, r02, r03); "the journal stream is dense, the gutter labels
  ('tomorrow 17:30', 'editing') compete with the content" (r01, r02), "the red dot beside 'editing' looks
  like an error or unsaved state" (r03). `daily` (−0.25; hierarchy and aesthetics 9 → 8): "Ctrl+J with the
  caret at the end of the last item" (j02, j05, j07); "the orange 'tomorrow 17:30' gutter label and the
  'editing' marker compete with the content" (j02, j07), "the 'editing' label small and far left, easy to
  miss" (j05). `switcher` (−0.37; hierarchy, clarity, aesthetics 9 → 8): "the note's folder, 'Create page'
  and 'Search the notes' fallbacks, a clean note" (j01, j05, j07); "the flashcard lines show their '::'
  markers" (j05, j07), "the heavily dimmed backdrop" (j01). `search` (−0.25; clarity and navigation 9 → 8):
  "grouped rendered snippets, '+3 more in this note', the hit outlined with '1 of 4'" (j01, j04, j09) — I2's
  amber hits named by no one as a problem (round 7's "low-contrast blue tint" is gone); "snippet text small
  and dim" (j01), "'4 results' while the first note alone holds four hits" (j09). `open-edit` (−0.13;
  feedback 9 → 8): "computed totals, an 'editing' marker, 'Block 3 of 18'" (j02, j06, j07); "the '^budget1'
  block id still shows next to the edited item" (j07), "small grey metadata" (j06). No judge names round 7's
  rail badge over its icon (I2's corner badge). `tasks` (=): "a grouped Tasks view, a month calendar with a
  day panel" (j02, j04, j09); "calendar chips truncate titles" (j02, j04) and "Wed 9 seems to repeat 'Pick up
  the baseboards'" (j09) — it does (gap 2). `keyboard` (=): "a clear focus ring with a tooltip, Ctrl+J with
  the caret, a rename toast, a 'From …' way back" (j01, j06, j09); "[[Groceries]] raw while its block is
  edited" (j01, j06, j09 — by design).

### Brulion's gaps, ranked

Brulion is first everywhere; no cell is lost and eight are level (three of them efficiency at the
competitor's step count). This list is what costs the other level cells, what keeps the thinnest margins
(`palette` +0.88, `agent-switch` +1.00, `agent-terminal` +1.50) and what the judges still name as concrete
problems — ranked by how many judges named it and the score it costs. QML under `src/app/qml/` unless a
path says otherwise.

1. **The margin's labels compete with the text** (`daily` hierarchy and aesthetics 9 → 8, the new `outline`
   clarity level cell, `palette`; j02, j05, j07, j08, r01, r02, r03 — seven judges in four scenarios). The
   "editing" marker with its red dot reads as "an error or unsaved state" and as "unexplained", and a
   reminder's orange "tomorrow 17:30" in the gutter repeats the chip on its line. Fix:
   `editor/BlockPartMargin.qml` — the editing marker without the coral dot (a `fgMuted` label, or only the
   caret's block tint the judges suggest: "a subtle background or a left bar"); a reminder's margin time
   only when its chip is not on screen on that line, else in `fgMuted`.
2. **The calendar shows a task twice and still cuts titles** (`tasks`; j02, j04, j09 — truncation named in
   rounds 4–8). "Pick up the baseboards from the store 📅 Dec 9 ⏰ Dec 9 16:00" is one task with a date and a
   reminder on the same day and appears as two chips on Wed 9 (an amber reminder and a plain task) — the
   app's bug, in the sample notebook. Fix: `src/app/planning/calendarmodel.cpp` — one entry per item and
   day, the reminder's time and bell on the task's chip; `planning/CalendarMonthGrid.qml` — the full title
   in a tooltip on hover too (I2 gave it to the keyboard-selected day only), the chips' text a step larger.
3. **The palette's level cells** (hierarchy, consistency, aesthetics vs T3 Code; the thinnest margin,
   +0.88). T3 Code rose with an identical run; for Brulion the judges name the result page's "editing"
   marker (gap 1), and in the palette's other scenes "the heavily dimmed backdrop" (`switcher` j01) and
   "small grey footer hints" (`theme` j07 — `#A9A9B1` on `#1C1C20`, 7.3:1 in round 5: size). Fix:
   `components/BPalette.qml` — the key-hint footer at `textBase` instead of the small size, `Theme.scrimModal`
   a little lighter again in the dark theme (60 % → 50 %), after gap 1.
4. **Raw markup in rendered notes** (`switcher` hierarchy, clarity, aesthetics 9 → 8; `open-edit`; j05, j07
   twice). The flashcard lines of "Spanish" show `el perro::dog` with their `::`; the edited block shows
   `^budget1` beside the caret (named in rounds 6–8, on the phone too). Fix:
   `src/core/markdown/inlinerenderer.cpp` — a card line rendered as question → answer with a small card mark
   (the source only while that block is edited); `editor/InlineEditor.qml` — the block id dimmed to a hover
   affordance (a "#" that shows the id), not drawn as text beside the caret.
5. **The agents' chrome** (`agent-switch` +1.00, consistency and navigation 9 → 8; j01, j03, j05, j06, j07).
   The selected thread row's accent fill "loud", lowering its title's contrast, and titles cut to two lines
   by the time — `code/CodeThreadRow.qml`: the selected row a neutral fill with the accent bar only, the time
   under the title or on hover; the approval card's light-blue focus ring (`#9FC3E6`) against the coral
   accent while it has the focus it takes for its 1/2/3 keys — `views/ChatView.qml:3247`: the accent border
   unless the focus came from Tab; the header's comments, search, bell and panel icons unlabelled — labels on
   a wide header, as I1 did for the terminal's tools; a new thread's empty state "low in a very large black
   canvas" (j07).
6. **Accessibility, still the lowest category** (7.16). The secondary texts the judges call "small grey"
   measure 7–9:1 (the diff's "unchanged lines", "Thoughts", the search snippets' folder, the composer's
   Local/main): size, not colour. Fix: those from `textSm` (12 px) to 13 px (`textMargin`), the composer footer's
   selectors 28-px targets (`gitpanel/GitDiffView.qml`, `views/ChatView.qml`, `views/SearchView.qml`).
7. **The phone's editing chrome and drawer** (`phone` navigation 9 → 8; j03, j04, j07). The editing toolbar
   stacks over the bottom bar; the drawer is long and mixes the app's places with the pages. Fix: in the
   touch UI the bottom bar slides away while the editing toolbar is up (a tap outside or Done ends editing;
   the phone scenario then taps Done, counted); `shell/ShellDrawerPlaces.qml` — the pages under their own
   collapsible header, the places first.

Also named, smaller: the Context panel (backlinks) opens only with Ctrl+\ (j02: "a backlinks count under the
title that opens it"); "4 results" counts notes, not hits (j09: "4 notes · 7 matches",
`views/SearchView.qml:441`); the intro's English card shorter than Polski's (j06, rounds 7–8); the plan card
stays above a streaming answer (j06). Where Brulion wins, the judges named: the intro's four steps into
today's journal with the caret ready, Settings open on Appearance with Text size second, the palette's one
action that names the page, "Switch to light theme" first with its preview, Alt+Up and the "2 hidden" chip
with fold arrows always shown, the link suggestions with "Create page", the "From …" way back and rendered
backlinks, the "1 of 4" find bar on the outlined hit, the task view and the month calendar with its day
panel, the clear focus ring with its tooltip and Ctrl+J's caret, the plan as a checklist with "Waiting for
you", the approval card with key caps and "Needs approval" in the sidebar, the diff open at once with
Stage/Revert/Commit, the Changes panel that comes back with the thread, the full-width terminal with labelled
tools, the phone's bottom bar, breadcrumb and search.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 9 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 9 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-9 tests/ux-bench/round-9   # MAGICK=…
```

Gaps 1 and 2 first (seven judges; a real duplicate), then the palette's level cells (gap 3) and the raw
markup of gap 4. Before packing, read every step label of the packets against the shots too: a label that
describes the app (round 8's "(on hover)") is read by the judges as a fact.

## Round 9

**2026-12-21.** First measurement of the **pure-Rust + Tauri v2 + React 19** app (replacing the removed
C++/Qt app measured in rounds 1–8). Brulion: `origin/main` at `4f9643164` (`7cfabd29d` on branch
`docs/ux-benchmark-round-9` with the two harness fixes below; no product code changed between those two
commits), built as a debug binary (`web/dist`, `src-tauri/target/debug/brulion` with `tauri/custom-protocol`,
and `rust/target/debug/brulion-cli-rs`), Nocny 2 (dark) and Papier 2 (light). Competitors: Obsidian 1.15.0
(nixpkgs, core plugins only), T3 Code 0.1.14 (updated from 0.1.13 in round 8; Chrome for Testing headless
shell, build 1248). 19 scenarios, 9 blind judges (Claude Opus 5.5, packets `j01`–`j09` with the same seed
as rounds 1–8): every scenario's score is the median of three independent judges. All 52 Brulion runs
(`desktop-dark-new` 18, `desktop-light-new` 18, `phone-dark-new` 8, `phone-light-new` 8), all 26 Obsidian
runs and all 21 T3 Code runs (99 in total) finished with `status: "ok"`. Across all 213 consecutive
screenshot pairs in `~/.cache/brulion-ux-bench/round-9/runs` (95 pairs in the exported judged variants under
`tests/ux-bench/round-9/`), `magick compare -metric AE` found 0 identical pairs (`AE > 0` everywhere;
`answer-streaming` captures the mid-stream state distinct from `working` and `answer-done`). Two harness
issues were fixed before judging: `scripts/ux-bench/lib/cdp.mjs` strips `ELECTRON_RUN_AS_NODE`,
`CHROME_DEVEL_SANDBOX`, `T3_ACP_MCP_NODE` and `BROWSER` in `isolatedEnv()` so Obsidian's Electron binary
does not launch in Node mode when run from an Electron host (`tests/scripts/tst_ux_bench.sh` guards this),
and `scripts/ux-bench/brulion.mjs` waits for the new-thread hero (`agents-draft-hero`) and filters
`agents-model-search` for `"Bench Agent"` in `ensureBenchAgent()` so host ACP agents listed above it on
`412×915` phone width do not push it behind the picker footer. Every problem the judges named for Brulion was checked against its
screenshots and is real product behaviour (no harness artefacts required re-judging). Every votes file
(`j01.json`–`j09.json`) parses cleanly. Data: `tests/ux-bench/round-9/` (`manifest.json`, `results.json`,
`results.md`, `judging/key.json`, `judging/votes/` and WebP exports of the judged variants).

### Scores (0–10: the judges' median per scenario, then the mean over scenarios)

| Category | Notes head-to-head (8 scenarios) | | Agent threads head-to-head (6) | | Shared by all three (5) | | |
|---|---:|---:|---:|---:|---:|---:|---:|
| | **Brulion** | **Obsidian** | **Brulion** | **T3 Code** | **Brulion** | **Obsidian** | **T3 Code** |
| hierarchy & typography | **7.50** | 5.88 | 6.50 | **7.83** | **8.00** | 6.20 | 7.40 |
| consistency | **7.63** | 7.00 | 6.67 | **8.00** | **7.80** | 6.80 | 7.60 |
| clarity & density | **6.88** | 5.38 | 6.00 | **7.83** | **7.80** | 5.40 | 6.60 |
| navigation & wayfinding | **8.00** | 6.88 | **7.33** | 7.17 | **8.00** | 6.60 | 6.80 |
| efficiency (steps) | **8.00** | 6.63 | 7.40 | **8.60** | **8.20** | 5.80 | 5.80 |
| feedback & state | **8.00** | 5.50 | **7.17** | 6.83 | **8.00** | 5.60 | 6.80 |
| keyboard & accessibility | **6.00** | 5.63 | **6.17** | 5.83 | **6.60** | 5.40 | 5.40 |
| aesthetics & delight | **7.63** | 5.75 | 6.50 | **8.00** | **7.80** | 5.80 | 7.60 |
| onboarding (first run) | | | | | **8** | 5 | 3 |
| mobile (phone) | | | | | **7** | 5 | 6 |
| **overall** | **7.46** | 6.08 | 6.72 | **7.51** | **7.72** | 5.76 | 6.30 |

(As in round 8, agent efficiency is over five scenarios: `agent-stream` has no user steps and its efficiency
median is `null` for both apps.)

Over every scenario each app did (round 8 Qt → round 9 React):

| Category | Brulion (19) | Obsidian (13) | T3 Code (11) |
|---|---|---|---|
| hierarchy | 8.16 → 7.32 (−0.84) | 5.85 → 6.00 | 6.55 → 7.64 (+1.09) |
| consistency | 8.05 → 7.37 (−0.68) | 6.69 → 6.92 | 6.64 → 7.82 (+1.18) |
| clarity | 8.32 → 6.84 (−1.48) | 5.00 → 5.38 | 6.18 → 7.27 (+1.09) |
| navigation | 8.32 → 7.79 (−0.53) | 6.54 → 6.77 | 6.45 → 7.00 (+0.55) |
| efficiency | 9.17 → 7.89 (−1.28) | 5.85 → 6.31 | 6.40 → 7.20 (+0.80) |
| feedback | 8.58 → 7.74 (−0.84) | 5.08 → 5.54 | 6.18 → 6.82 (+0.64) |
| accessibility | 7.16 → 6.21 (−0.95) | 5.54 → 5.54 | 5.09 → 5.64 (+0.55) |
| aesthetics | 8.11 → 7.32 (−0.79) | 5.62 → 5.77 | 6.91 → 7.82 (+0.91) |
| onboarding | 9 → 8 (−1) | 5 → 5 | 3 → 3 |
| mobile | 8 → 7 (−1) | 5 → 5 | 4 → 6 (+2) |
| **overall** | **8.29 → 7.35 (−0.94)** | 5.62 → 5.82 (+0.20) | 5.74 → 6.62 (+0.88) |

**Brulion stays first overall (7.35 vs T3 Code 6.62 and Obsidian 5.82), first in every category of Notes
(7.46 vs 6.08) and Shared (7.72 vs 6.30 / 5.76), and wins 13 of 19 scenarios with 2 ties (`keyboard`,
`agent-stream`), but falls behind T3 Code 0.1.14 in Agent threads (6.72 vs 7.51, −0.79; losing 4 of 6
agent scenarios).** Moving from the tuned round-8 Qt UI to the React/Tauri v2 app cost Brulion **−0.94**
overall (−0.70 in notes, −0.70 in shared, **−1.48** in agents), while T3 Code 0.1.14 simultaneously gained
**+0.88** overall (+1.10 in agents, +0.64 in shared; mobile 4 → 6). Per scenario and category, Brulion is
now **behind in 39 cells** (0 in rounds 6–8): 31 across the six agent scenarios vs T3 Code (all eight
categories in `agent-approve`, six in `agent-terminal`, five each in `agent-start` and `agent-switch`, four
in `agent-diff`, three in `agent-stream`), three in `keyboard` vs Obsidian (consistency 7 vs 8, clarity 6
vs 7, efficiency 5 vs 9), plus one each in `open-edit` (accessibility 6 vs 7), `search` (consistency 7 vs
8), `settings` (feedback 7 vs 8), `theme` (aesthetics 8 vs 9) and `phone` (efficiency 6 vs 7). Another **36
cells are level** (counting each scenario × category once against the best competitor, as in round 8).
Accessibility remains Brulion's lowest category (**6.21**, down from 7.16: 6 in thirteen scenarios, 7 in
`settings`, `theme`, `agent-diff`, `agent-terminal` and `phone`, and 5 in `agent-approve`).

**Change from round 8** (round 8 Qt → round 9 React; ±0.5 or more marked):

| Category | Brulion notes | Obsidian notes | Brulion agents | T3 Code agents | Brulion shared | Obsidian shared | T3 Code shared |
|---|---|---|---|---|---|---|---|
| hierarchy | 8.00 → 7.50 (−0.50) | 5.63 → 5.88 | 8.17 → 6.50 (−1.67) | 6.17 → 7.83 (+1.66) | 8.40 → 8.00 | 6.20 → 6.20 | 7.00 → 7.40 |
| consistency | 8.00 → 7.63 | 6.63 → 7.00 | 8.00 → 6.67 (−1.33) | 6.50 → 8.00 (+1.50) | 8.20 → 7.80 | 6.80 → 6.80 | 6.80 → 7.60 (+0.80) |
| clarity | 8.13 → 6.88 (−1.25) | 4.88 → 5.38 (+0.50) | 8.33 → 6.00 (−2.33) | 6.17 → 7.83 (+1.66) | 8.60 → 7.80 (−0.80) | 5.20 → 5.40 | 6.20 → 6.60 |
| navigation | 8.63 → 8.00 (−0.63) | 6.75 → 6.88 | 8.00 → 7.33 (−0.67) | 6.50 → 7.17 (+0.67) | 8.20 → 8.00 | 6.20 → 6.60 | 6.40 → 6.80 |
| efficiency | 8.88 → 8.00 (−0.88) | 6.25 → 6.63 | 9.40 → 7.40 (−2.00) | 7.60 → 8.60 (+1.00) | 9.40 → 8.20 (−1.20) | 5.20 → 5.80 (+0.60) | 5.20 → 5.80 (+0.60) |
| feedback | 8.50 → 8.00 (−0.50) | 5.13 → 5.50 | 8.50 → 7.17 (−1.33) | 6.33 → 6.83 (+0.50) | 8.80 → 8.00 (−0.80) | 5.00 → 5.60 (+0.60) | 6.00 → 6.80 (+0.80) |
| accessibility | 7.13 → 6.00 (−1.13) | 5.50 → 5.63 | 7.17 → 6.17 (−1.00) | 5.33 → 5.83 (+0.50) | 7.20 → 6.60 (−0.60) | 5.60 → 5.40 | 4.80 → 5.40 (+0.60) |
| aesthetics | 8.00 → 7.63 | 5.38 → 5.75 | 8.00 → 6.50 (−1.50) | 6.67 → 8.00 (+1.33) | 8.40 → 7.80 (−0.60) | 6.00 → 5.80 | 7.20 → 7.60 |
| onboarding | | | | | 9 → 8 (−1) | 5 → 5 | 3 → 3 |
| mobile | | | | | 8 → 7 (−1) | 5 → 5 | 4 → 6 (+2) |
| **overall** | 8.16 → **7.46** (−0.70) | 5.77 → 6.08 | 8.20 → **6.72** (−1.48) | 6.41 → **7.51** (+1.10) | 8.42 → **7.72** (−0.70) | 5.62 → 5.76 | 5.66 → 6.30 (+0.64) |

| Scenario | Brulion | Obsidian | T3 Code | Round 8 (B / O / T) | Steps B / O / T | Winner, margin |
|---|---:|---:|---:|---|---|---|
| first-run | 7.56 | 6.11 | 5.44 | 8.11 / 5.89 / 5.00 | 7 / 9 (3 estimated) / **6** | Brulion +1.45 |
| open-edit | 7.50 | 6.25 | – | 8.00 / 5.63 | **3** / 4 | Brulion +1.25 |
| outline | 7.88 | 5.88 | – | 8.00 / 6.00 | **6** / 7 | Brulion +2.00 |
| link-backlinks | 7.38 | 6.38 | – | 8.13 / 6.38 | 7 / 7 | Brulion +1.00 |
| daily | 7.63 | 6.50 | – | 8.38 / 6.50 | 4 / 4 | Brulion +1.13 |
| switcher | 7.50 | 6.75 | – | 8.13 / 6.50 | 3 / 3 | Brulion +0.75 |
| search | 7.00 | 6.63 | – | 8.13 / 6.00 | 3 / 3 | Brulion +0.37 |
| palette | 8.00 | 6.38 | 7.63 | 8.38 / 6.13 / 7.50 | **3** / 5 / 3 | Brulion +0.37 |
| tasks | 7.88 | 3.38 | – | 8.25 / 3.50 | **2** / 3 (no calendar) | Brulion +4.50 |
| settings | 7.88 | 6.13 | 6.75 | 9.00 / 5.88 / 6.25 | **2** / 3 / 4 | Brulion +1.13 |
| theme | 8.25 | 6.00 | 7.13 | 8.63 / 6.00 / 6.38 | **3** / 5 / 6 | Brulion +1.12 |
| keyboard | 6.88 | 6.88 | – | 8.25 / 5.63 | **18** (2 clicks) / 19 (no mouse) | Tied 0.00 |
| agent-start | 6.38 | – | 7.38 | 8.00 / 6.13 | 5 / **3** (+2 setup) | T3 Code +1.00 |
| agent-stream | 7.14 | – | 7.14 | 8.00 / 6.14 | 0 / 0 | Tied 0.00 |
| agent-approve | 6.50 | – | 8.13 | 8.63 / 5.75 | 1 / 1 | T3 Code +1.63 |
| agent-diff | 7.13 | – | 7.00 | 8.38 / 6.75 | **1** / 2 | Brulion +0.13 |
| agent-terminal | 6.50 | – | 7.50 | 8.00 / 6.50 | 4 / 4 | T3 Code +1.00 |
| agent-switch | 6.63 | – | 7.75 | 8.00 / 7.00 | 2 / 2 | T3 Code +1.12 |
| phone | 7.22 | 5.00 | 6.44 | 8.00 / 4.89 / 5.44 | 8 / 8 / **5** | Brulion +0.78 |

**Steps that grew on React:** `first-run` 5 → 7 (four wizard steps + a click because no key starts writing in
today's journal), `daily` 3 → 4 (Ctrl+J opens the journal without focusing today's entry), `keyboard` 16 (no
mouse) → 18 (two mouse clicks: journal focus + follow link), `agent-start` 3 → 5 (switch to Agents + click
into composer because `+ New project thread` does not focus it), `agent-diff` 0 → 1 (the auto-opened Changes
panel waits for a click on the sole changed file), `phone` 7 → 8 (`MobileKeyboardBar` covers `mobile-pill`,
forcing a "hide keyboard" tap before searching). One scenario got shorter: `open-edit` 4 → 3 (the folder is
already expanded in the sidebar tree).

**Time to first paint** (medians of the dark desktop runs): Brulion's remote control ready 4.27 s after
process start (`firstReadyMs`: 4.32 s, `idleMs`: 7.01 s — debug Tauri + WebKitGTK build vs round 8's 0.56 s
native Qt start); Obsidian's window 3.61 s (3614.5 ms median; `firstReadyMs`: 3.84 s, `readyMs`: 5.09 s;
`vaultReadyMs` in `first-run`: 5.06 s); T3 Code's server 2.01 s (`firstContentfulPaintMs`: 44 ms after
navigation, `settledMs`: 1.89 s).

**What moved, and why** (the judges' words):

* **Agent threads (−1.48; behind T3 Code 6.72 vs 7.51).** Every judge praised Brulion's live plan checklist,
  progress bar, explicit work log, unified diff with `+` markers / old+new line numbers / Stage & Revert
  hunk, and labelled terminal controls — and every judge docked Brulion for layout overlap, clutter and
  unfinished thread metadata that the React Agents view has not yet brought to round 8's polish:
  * `agent-approve` (8.63 → 6.50, −2.13; T3 Code 8.13): all three judges (j03, j04, j08) report that the
    floating composer covers the bottom of the pending approval card so `Allow once` / `Deny` are below the
    fold until scrolled; the sidebar marks the thread only with a thin bar and the generic `"New thread"`
    instead of an explicit `"Needs approval"` badge (j08), while work log, thinking, raw JSON and status
    chips compete with the decision (j04).
  * `agent-stream` (8.00 → 7.14, −0.86; tied with T3 Code 7.14): judges liked the explicit numbered plan
    with percentage and tool-call work log (feedback 9 vs T3 Code 6; j02, j06, j09), but the streaming
    answer slides behind the floating composer with no bottom scroll padding (all three judges), the work log
    repeats `"3 completed tool calls"` with identical `"5.2 s"` durations and a still-spinning spinner at
    100% (j02, j09), and the Changes panel opens on its own at turn end to an empty `"Select a file on the
    left"` state that halves the transcript (j02, j06, j09).
  * `agent-switch` (8.00 → 6.63, −1.37; T3 Code 7.75): the thread that finished coding stays titled `"New
    thread"` in both sidebar and breadcrumb (j06, j07), the floating composer clips the bottom of the final
    code block (j06), the Changes panel with commit box and two toolbar rows stays open even on an
    explanation-only thread (j01, j07), empty `Devices` and `Notes` sidebar sections waste space (j01), and
    the saturated red tint/border on the active thread and unstaged file reads as an error (j01, j07).
  * `agent-start` (8.00 → 6.38, −1.62; T3 Code 7.38): `+ New project thread` does not focus the composer
    (5 steps vs 3; j02, j05, j07), and all three judges caught a live consistency bug — the new thread's
    sidebar chip says `"Antigravity"` while the composer's picker says `"Bench Agent"` (and the model picker
    disappears after creating the thread, j05).
  * `agent-terminal` (8.00 → 6.50, −1.50; T3 Code 7.50): opening the labelled Terminal panel alongside the
    open Changes panel squeezes the chat and cuts off the bottom of `git status` and the returning prompt
    (j03, j05, j09); the long working-directory path appears twice (header + `Working directory:` row; j05,
    j09), and `"and/or"` in terminal output is underlined like a link (j05).
  * `agent-diff` (8.38 → 7.13, −1.25; Brulion +0.13 over T3 Code 7.00): still Brulion's one agent win
    thanks to auto-open, `+` markers, dual line numbers and per-hunk Stage/Revert (j01, j05, j09), but the
    single changed file is not pre-selected (1 click instead of 0), the empty state says `"Select a file on
    the left"` when the file list sits *above* it (j01, j05, j09), two toolbar rows + filter + commit box
    push the diff into the lower half (j01, j05, j09), and the selected file's red border reads like an
    error (j01, j09).
* **Notes (−0.70; still ahead of Obsidian 7.46 vs 6.08 in every category).** Brulion's core note features
  — computed tables (`open-edit`, `search`), caret before `^budget1` (`open-edit`), Alt+Up and `"2 hidden"`
  fold badges (`outline`), `"From: …"` back-trail and counted Links panel (`link-backlinks`), human date
  with `"Today"` badge (`daily`), and the dedicated Tasks view + month calendar (`tasks`, +4.50 over
  Obsidian) — remain decisive wins. What cost points on React:
  * `keyboard` (8.25 → 6.88, −1.37; tied with Obsidian 6.88, efficiency 5 vs 9): all three judges (j01,
    j06, j09) praised the bright focus ring with tooltip, but Brulion hits two keyboard dead ends — `Ctrl+J`
    does not place the caret in today's journal, and no key follows `[[link]]` under the caret (`Escape` +
    click).
  * `search` (8.13 → 7.00, −1.13; +0.37 over Obsidian): results group well with `"4 notes · 6 matches"` and
    scroll to the computed cost table, but nine operator chips, saved-search controls and a `"Semantic index
    has not been built yet"` banner crowd the top third (j01, j04, j09), snippets render raw `[[…]]` and
    table pipes (j01, j04, j09), and the opened note does not highlight `"paint"` (j01, j09).
  * `switcher` (8.13 → 7.50, −0.63): the switcher itself beat Obsidian (j01, j05, j07), but in Document
    mode four flashcard lines under `Animals` (and three under `Numbers`) merge into a single garbled card
    (`el perro → dog el gato::cat la tortuga:::turtle…`) with raw `::`/`:::` left in, and every Spanish word
    carries red spell-check squiggles (j01, j07); the switcher does not bold matched characters and shows a
    lone unlabelled `"1"` in its footer (j05).
  * `link-backlinks` (8.13 → 7.38, −0.75) and `open-edit` (8.00 → 7.50, −0.50): backlinks and context cards
    display raw `[[Recipes#Pancakes|pancakes]]` and `**outline**` Markdown (j02, j04, j06, j07, j08), and
    three columns + status bar feel dense on desktop (`outline`, `daily`, `open-edit`).
  * `daily` (8.38 → 7.63, −0.75): the block `⋯` menu sits in the middle of a wrapped line (j05), and
    `"Today 0"` beside a day full of journal blocks confuses (j05).
  * `tasks` (8.25 → 7.88, −0.37): round 8's calendar truncation (`Meeting wi…`, `Return the …`) and faint
    `+1 more` / adjacent-month labels persist (j02, j04, j09).
* **Shared screens (−0.70; Brulion wins all 5, 7.72 vs T3 Code 6.30 and Obsidian 5.76).**
  * `theme` (8.63 → 8.25, highest Brulion scenario): 3-step `Ctrl+K → theme → Switch to light theme (Papier
    2)` still wins cleanly (j03, j05, j07); light-mode sidebar meta text is pale (j03, j07).
  * `palette` (8.38 → 8.00, +0.37 over T3 Code): 3-step `"new page Ideas"` stays fastest, but the tab stays
    labelled `"Journal"` after `"Ideas"` opens (j01) and the new page shows `"Click here to write…"` with no
    visible caret (j01, j08).
  * `settings` (9.00 → 7.88, +1.13 over T3 Code): still opens straight on Appearance in 2 steps, but
    `Interface scale` sits at the bottom fold with `Density` cut off and 5% steps feel subtle (j01, j06,
    j08).
  * `first-run` (8.11 → 7.56, +1.45 over Obsidian): guided 4-step wizard with live preview beats both
    competitors, but opens in Polish before English is selected (the Rust backend hardcodes `UiLanguage::Pl`
    on a fresh profile, overriding `detectInitialLanguage()`, and this host also had `LANG=pl_PL.UTF-8`;
    j03, j06, j08), step 4 prints a raw `/run/user/…` path (j06), and landing in today's journal needs a
    mouse click on `"Add a block…"` (j03, j06, j08).
  * `phone` (8.00 → 7.22, +0.78 over T3 Code): labelled bottom pill, breadcrumb with back arrow and full-text
    search beat Obsidian and T3 Code, but the cost table clips its `Total` column (`1,`, `4,`, `6,`) without
    a horizontal-scroll cue (j03, j04, j07), `MobileKeyboardBar` replaces `mobile-pill` so searching requires
    an extra `"hide keyboard"` tap (8 steps vs 5; j03, j04, j07), and the drawer needs a scroll to reach
    pages (j03, j04, j07).

### Brulion's gaps, ranked

Ranked by score lost, number of judges citing the defect, and whether the issue is a broken interaction or
visual obstruction. React paths under `web/src/` unless noted.

1. **Floating Agents composer obscures pending approval buttons, streaming output and code blocks**
   (`agent-approve` −1.63, `agent-stream` tied, `agent-switch` −1.12; j02, j03, j04, j06, j08, j09 — six
   judges in three scenarios, 16 lost cells). Pending tool-approval `Allow once` / `Deny` buttons sit below
   the fold behind the composer, the live streaming answer slides under it, and the bottom of the final code
   block is clipped; the sidebar also lacks a `"Needs approval"` badge, and the work log duplicates
   `"3 completed tool calls"` with identical `"5.2 s"` durations and a spinning indicator at 100%.
   * Fix: `web/src/views/AgentsView.tsx`, `web/src/styles/views/AgentsView.css` — reserve scroll padding
     above the floating composer (or dock the composer in flex flow below the scroll container), auto-scroll
     and pin pending approval actions visibly above the composer, show a `"Needs approval"` badge on
     waiting sidebar threads, and collapse duplicate work-log / tool-call summary rows with per-call
     durations that stop spinning when complete.
2. **Agent threads stay `"New thread"`, sidebar shows stale `"Antigravity"` tag, and new threads do not
   focus the composer** (`agent-start` −1.00, `agent-switch` −1.12, `agent-approve`, `agent-stream`,
   `agent-diff`; j02, j05, j06, j07, j08 — five judges in five scenarios). Clicking `+ New project thread`
   leaves `chat-composer-input` unfocused (+1 step), labels the new sidebar row `"Antigravity"` while the
   composer selects `"Bench Agent"`, drops the model picker on the created thread, and keeps the title
   `"New thread"` in sidebar and breadcrumb even after a turn completes.
   * Fix: `web/src/views/AgentsView.tsx`, `web/src/store/appStore.ts` — focus `chat-composer-input` when a
     new thread opens, derive the sidebar agent badge from the thread's actual selected agent/model, keep
     the model picker visible on fresh threads, and auto-title threads from the first user prompt as soon as
     it is sent.
3. **Agent terminal clips output at the bottom, repeats the working directory path, and crowds the 3-pane
   layout** (`agent-terminal` −1.00; j03, j05, j09 — all three judges, 6 lost cells). When Terminal opens
   with Changes still open, `git status` and the returning shell prompt are cut off at the bottom edge, the
   working-directory path is shown twice (header and `Working directory:` row), and Changes diff collapses
   to a sliver.
   * Fix: `web/src/views/m10a/code/CodeTerminalPanel.tsx`, `web/src/views/AgentsView.tsx`,
     `web/src/styles/views/AgentsView.css` — size the terminal viewport cleanly to its container with a
     usable default height, auto-scroll to the bottom prompt after output, show a single shortened working
     directory path, and shrink/collapse Changes (or dock Terminal under the chat column only) when opened.
4. **Agent Changes panel auto-opens empty with wrong copy, crowded header, and red selection styling**
   (`agent-diff` +0.13, `agent-stream`, `agent-switch`; j01, j02, j05, j06, j07, j09 — six judges in three
   scenarios). After a turn edits one file, the Changes panel opens on its own with `"Select a file on the
   left to inspect its unified diff."` even though the file list is *above*, requiring a click where round 8
   needed 0; it also stays open on explanation-only threads, puts two rows of toolbars + filter + commit box
   above the diff, and styles the selected file and selected thread with red/coral borders and tints that
   read as errors (plus empty `Devices` / `Notes` sidebar sections in code tasks).
   * Fix: `web/src/views/CodeView.tsx`, `web/src/views/AgentsView.tsx`, `web/src/styles/views/AgentsView.css`,
     `web/src/i18n/{en,pl,de}.ts` — auto-select the first/sole changed file when Changes opens (and keep
     Changes collapsed on turns that changed no files), fix the empty-state copy (`Select a file above…`),
     tuck secondary repo actions into an overflow menu and collapse the commit box until something is staged,
     and replace red selection borders/fills with neutral surface + accent indicator.
5. **Keyboard dead ends in today's journal, wiki links, and newly created pages** (`keyboard` tied 6.88,
   efficiency 5 vs 9; `first-run`, `daily`, `link-backlinks`, `palette`; j01, j02, j03, j04, j06, j08, j09 —
   seven judges in five scenarios). `Ctrl+J`, onboarding completion, and palette `"new page Ideas"` leave the
   editor unfocused (`Add a block…` / `Click here to write…` require a click); no keyboard shortcut follows a
   `[[link]]` under the caret (`Escape` + click); and palette `"new page Ideas"` leaves the active tab
   titled `"Journal"`.
   * Fix: `web/src/views/JournalView.tsx`, `web/src/shell/BlockOutliner.tsx`, `web/src/shell/CommandPalette.tsx`,
     `web/src/views/PageView.tsx` — focus the end of today's entry on `Ctrl+J` and onboarding finish, focus
     the first block of a newly created page and update the active tab label immediately, and add a
     follow-link chord (`Alt+Enter` / `Ctrl+Enter`) when the caret sits inside a `[[wikilink]]`.
6. **Multi-line flashcards collapse into one garbled card in Document mode (+ spell-check noise)**
   (`switcher`; j01, j07). In `Learning/Spanish.md`, four consecutive `::`/`:::` lines under `Animals` (and
   three under `Numbers`) merge into a single flashcard (`el perro → dog el gato::cat la tortuga:::turtle…`)
   leaving raw `::`/`:::` inline, while red spell-check squiggles underline every Spanish word; the quick
   switcher also omits match-letter highlighting and prints an unlabelled `"1"` in its footer (j05).
   * Fix: `web/src/shell/InlineMarkdown.tsx` (`parseFlashcardLine`), `web/src/shell/BlockItem.tsx`,
     `web/src/shell/CommandPalette.tsx`, `rust/crates/brulion-app-shell/src/spell_writing.rs` — parse and
     render each soft-broken `::`/`:::` line as its own card row, respect note language / deck tags for
     spell-check, highlight matched query substrings in the switcher, and label the footer count (`1 result`).
7. **Raw Markdown in backlinks and search snippets, crowded Search header, and missing match flash**
   (`search` +0.37, `link-backlinks`, `open-edit`; j01, j02, j04, j06, j07, j08, j09 — seven judges in three
   scenarios). Backlink reference cards and search snippets render raw `[[Recipes#Pancakes|pancakes]]`,
   `**outline**` and table pipes; Search puts nine operator chips, saved-search controls and a `"Semantic
   index has not been built yet"` banner above results even outside Semantic/Hybrid mode; opening a search
   hit scrolls near the block without highlighting the matched term.
   * Fix: `web/src/views/SearchView.tsx`, `web/src/shell/Inspector.tsx`, `web/src/views/PageView.tsx` —
     render search and backlink snippets as clean inline text with highlighted matches, tuck operator chips
     behind the Filter toggle, show the semantic-index banner only in Semantic/Hybrid mode, and flash the
     matched term when jumping from Search into a note.
8. **Phone wide table clipping and editing toolbar hiding bottom navigation** (`phone` +0.78; j03, j04,
   j07 — all three judges). Wide cost tables clip the `Total` column (`1,`, `4,`, `6,`) on `412×915` with no
   horizontal-scroll cue; `MobileKeyboardBar` replaces `mobile-pill` while editing so opening Search costs an
   extra `"hide keyboard"` tap (8 steps vs T3 Code's 5); and the mobile drawer requires scrolling past
   navigation sections to reach pages.
   * Fix: `web/src/shell/InteractiveTableBlock.tsx`, `web/src/shell/MobileKeyboardBar.tsx`,
     `web/src/styles/android-mobile.css` — wrap wide tables in a horizontally scrollable container with a
     right-edge fade cue, offer a quick Done/Search exit or keep navigation reachable without a separate
     hide-keyboard step, and group drawer sections compactly so pages sit above the fold.
9. **Accessibility, light-theme secondary contrast, and desktop density (6.21, lowest category)** (`tasks`,
   `theme`, `daily`, `outline`, `settings`, `first-run`; j01–j09). Light-theme sidebar meta text and
   calendar `+1 more` / adjacent-month labels read faint (j02, j03, j07); calendar month chips truncate to
   8–10 characters (j02, j04, j09); `Settings → Appearance` pushes `Interface scale` to the bottom fold with
   small 5% steps (j01, j06, j08); `first-run` opens in Polish (backend hardcodes `UiLanguage::Pl` for fresh
   profiles in `src-tauri/src/backend.rs:480-483` and `rust/crates/brulion-app-shell/src/shell.rs:285`,
   overriding `web/src/i18n/index.ts`'s `detectInitialLanguage()`) and shows a raw `/run/user/…` folder path
   on step 4 (j03, j06, j08); and the block `⋯` menu overlaps wrapped lines in `daily` (j05).
   * Fix: `web/src/styles/tokens.css`, `web/src/views/CalendarView.tsx`, `web/src/views/SettingsAppearanceLook.tsx`,
     `web/src/views/IntroView.tsx`, `src-tauri/src/backend.rs`, `web/src/shell/BlockItem.tsx` — raise
     light-theme muted-text contrast to AA, widen/wrap calendar chips with full hover titles, move
     `Interface scale` higher with 10% steps, detect system locale in the backend when no saved language
     exists (so it does not override `detectInitialLanguage()` with `Pl`) with a friendly folder label, and
     anchor the `⋯` block menu in the outer gutter.

Where Brulion wins cleanly on React (named by judges across all 19 scenarios): the 4-step guided onboarding
with live preview, Settings opening straight on Appearance with one-click live scaling, 3-step `Ctrl+K →
theme` with a faithful Papier 2 light theme, 3-step `"new page Ideas"` palette creation, computed cost tables
and caret placement before `^budget1`, `Alt+Up` with always-visible fold arrows and `"2 hidden"` chips,
link suggestions with folder labels and `"Create page"` plus `"From: …"` back-trail and counted Links panel,
dedicated Tasks view + month calendar, bright keyboard focus ring with tooltip, live numbered Agent plan
checklist with progress bar and per-hunk diff review, and the labelled mobile pill + full-text phone search.

### Next round

```sh
scripts/ux-bench/run-round.sh --round 10 --variants all
# judges: one fresh Agent (model opus) per packet with scripts/ux-bench/judge-brief.md
scripts/ux-bench/run-round.sh --round 10 --aggregate
scripts/ux-bench/export-shots.sh ~/.cache/brulion-ux-bench/round-10 tests/ux-bench/round-10   # MAGICK=…
```

Gaps 1–4 first (Agent threads account for 31 of 39 lost cells and all 4 lost scenarios against T3 Code
0.1.14), then gap 5 (keyboard dead ends in `keyboard`, `daily`, `first-run`, `link-backlinks`, `palette`),
gap 6 (multi-line flashcard collapse in Document mode), gap 7 (rendered snippets and Search header), and
gap 8 (phone table scroll cue and editing navigation).
