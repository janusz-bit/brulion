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

`run-round.sh` re-executes itself in `nix develop`, builds Brulion as the repository says (Clang,
`build-clang`, 16 jobs; `--skip-build` to use what is there), takes every other tool from the
repository's nixpkgs (Node 22, Obsidian — unfree, so `NIXPKGS_ALLOW_UNFREE=1 --impure` —, Xvfb,
Playwright's Chrome headless shell, ImageMagick, git, Python) and the installed T3 Code (the newest
`/nix/store/*-t3code-<version>/bin/t3`, or `T3CODE_BIN`). Options: `--apps brulion,obsidian,t3code`,
`--only <scenario,…>`, `--variants primary|all`, `--out DIR` (default
`~/.cache/brulion-ux-bench/round-<N>`). The three apps run side by side, their scenarios one after
another; a full round (`--variants all`) takes about 15 minutes on the 16-core machine.

Output in the round's folder: `work/` (the content and every run's home), `runs/<app>/<variant>/
<scenario>/` (`NN-<step>.png` and `result.json`: the steps, their counts, the screenshots, timings,
notes, the status), `logs/`, `manifest.json` (Brulion's commit, Obsidian's, T3 Code's and Chrome's
versions, the content's hashes), `judging/packets/jNN/` (the judges' packets), `judging/key.json`
(which label is which app), `judging/votes/`, `results/`.

The drivers can run alone (each prints its usage in its header): `scripts/ux-bench/brulion.mjs`,
`obsidian.mjs`, `t3code.mjs`, then `pack.mjs` and `aggregate.mjs`.

## Isolation

Nothing of a run reaches the user's screen, settings, notes or accounts:

| | Brulion | Obsidian | T3 Code |
|---|---|---|---|
| Program | `build-clang/src/app/brulion` of the working tree | nixpkgs' `obsidian` (1.15.0 in round 1), core plugins only | the installed `t3` server (0.1.13 in round 1) and its web client |
| Display | `QT_QPA_PLATFORM=offscreen`, software rendering | its own Xvfb display (`xvfb-run -a`), X11, no GPU | Chrome's headless shell (Playwright's build from nixpkgs: no extensions — the machine's Chromium policy force-installs some) |
| Home | fresh `HOME`, `XDG_*` per scenario; a short private `XDG_RUNTIME_DIR` shared with `brulion-cli` (the control socket's path stays under 108 characters) | fresh `HOME`, `XDG_*`, `--user-data-dir` per scenario, one vault registered | fresh `HOME`, `--base-dir` per scenario; a minimal environment (`PATH` of git, Python, the shell and coreutils only, so it finds no installed agent and no credentials) |
| Driven by | its remote control: `brulion-cli app click / key / type / wait / screenshot` (docs/CLI.md "Remote control"), real input events | the DevTools protocol on a port read back from its own profile, real input events | the DevTools protocol, real input events |
| Network | none | a dead proxy | the loopback server; T3 Code's own provider probes (npm version checks) in the first-run scenario only |
| AI | the scripted agent (below) | — | the scripted agent, as an "ACP Registry" provider with a local command; Codex and Claude switched off |

The session's desktop variables (`WAYLAND_DISPLAY`, `DISPLAY`, the session bus, the keyring) are
removed from every child. Terminals inside the apps start `work/bench-shell` (bash without startup
files, prompt `\W $`), so a screenshot shows nothing of the machine.

## Content

The same content in the three apps (`scripts/ux-bench/prepare.sh`):

* **The notebook**: Brulion's English sample notebook (`src/app/shell/demovault.cpp`), seeded by the
  app itself at the round's clock (`--demo --sample-language en --now "2026-12-04 10:00"`), and the
  same files as plain Markdown for Obsidian (no `.brulion/`; daily notes in `journals/` as
  `YYYY-MM-DD`, the sample's journal template). Obsidian's clock is shifted to the same instant inside
  its page, so "today" is the same day in both.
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
| `desktop-dark-new` / `desktop-dark` (judged) | 1440×900 | dark, "New look" (Nocny 2) | dark base colour scheme | dark colour scheme |
| `phone-dark-new` / `phone-dark` (judged: the phone scenario) | 412×915, touch | `--touch` | its phone layout (`EmulateMobile`) | mobile viewport, touch |
| `desktop-light-new`, `phone-light-new` / `…-light` | as above | light | light | light (desktop) |
| `desktop-dark-old` | 1440×900 | the old look | — | — |

`lib/primary.mjs` names the judged variants; the others are shot for comparison (and for later
rounds: a gap in the light look or the old one shows there).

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

**Time to first paint** where it is measurable: Brulion's remote control answering (`controlMs`) and
the notebook ready (`firstReadyMs`) after the process starts; Obsidian's window (`windowMs`) and its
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

## Round 1

(written once the round is judged: below)
