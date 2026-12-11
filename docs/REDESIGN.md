# Redesign "Nocny 2": the UX specification and the rollout

The remake of Brulion's look and UX chosen on 2026-11-30. `DESIGN.md` (repo root) holds the
visual system — tokens, type, layout, components and their states — and is normative for every
value; `PRODUCT.md` holds who uses Brulion and why. This file says what each screen and each flow
does in the new design, and how the work reaches the app through the Atrament streams.

The evidence behind it stays on the branch `t3/design-remake` under `design/remake/`: the audit
(84 screenshots of the old UI, the critique scoring 26/40, the neighbours' conventions), the three
directions offered (A Nocny 2 — chosen; B Linie — its tram lines kept as an option; C Kartka) and
the detailed mockups of the key screens (`design/remake/detail/`).

## The setting and the order of work

* **"Nowy wygląd" / "New look" / "Neues Aussehen"** (Settings → Appearance, near the end, after Reduce motion — Theme and Text size lead: UX
  benchmark round 7, `settings`, the switch first was "internal jargon a user does not need first";
  `AppSettings.newLook`, key `ui/newLook`, this device's, off by default; `--new-look` for one run,
  as `--atrament-views`): on, `ThemePalette` gives the looks `nocny2` (dark) and `papier2` (light)
  and the backgrounds' rows hide, `Theme` the new roles, the editor's default font is serif, the
  shell and the views their new layout as each lands. Off, everything stays as it is. It becomes the default — and the old looks go — once every view in the
  default journey follows it on the desktop and the phone (the same rule as Atrament's
  `viewsAtrament`).
* **No second QML layer.** A view already drawn by Atrament gets the new look through its
  `viewLook` (the tokens) and its stream's changes; a view still in QML changes in place, behind
  the setting, with the smallest edit; a structural change to a view that an Atrament stream is
  about to move is made by that stream, in Atrament, not first in QML.
* **Order:** the foundation (tokens, the setting, the margin in the editor, "Linie", golden
  screenshots — "Stage 5" below) first; then each stream moves its views straight to the new
  design ("The streams" below).

## The shell

### Desktop (≥ 900 px, pointer)

* **Rail** (56 px, Layer 0): the notebook's mark (the notebook switcher) · Dziennik, Kalendarz,
  Zadania | Nawyki, Fiszki (the review count as a crimson badge) | Wszystkie strony, Tagi, Graf |
  Szukaj | **Agenci** (one destination for the AI chat and Code mode; a violet dot while an agent
  works, a violet count while one waits for you) · at the foot the sync state and Ustawienia. Names
  beside the icons on hover, as today's expanding rail; on keyboard focus the rail stays narrow and
  the focused view's name shows in its tooltip (round 5 of the UX benchmark: the rail widened by Tab
  and narrow on the next screen read as two sidebars).
* **Page tree** (248 px, Layer 1): the notebook's name and switcher, the page search field
  (Ctrl O), Favorites / Recent / Pages as today, **counters** beside folders (pages) and pages (open
  tasks, crimson when one is overdue), and at its foot **Agenci**: the running and waiting agent
  threads (spinner or state, title, project · state · files changed), a click opens the thread.
  In the Agenci destination the tree's place lists the conversations and projects instead.
* **Tabs** (36 px, Layer 1) over the **sheet**: the work area is a rounded sheet on Ground inset
  6 px from the panes (`radiusLg`); the active tab joins it. The top bar of today goes: back /
  forward sit at the tab strip's start, the sidebar and inspector toggles and More (⋯) at its end,
  search is the palette (Ctrl K) and the page switcher (Ctrl O) — one search entry, not two
  fields. One page menu (⋯ in the tab strip), not two.
* **Inspector** (300 px, Layer 2; `Ctrl+\` as today's side panel): a segmented control
  **Konspekt · Linki · Dzień · Graf** replacing the side panel's stacked sections; the choice is
  kept per view kind (the journal opens on Dzień, a page on Konspekt). Dzień: the week strip, Zaległe, Dziś, Jutro and later days,
  the next alarm, the actions "Przypomnienie" and "Zadanie". (As built, an accordion of sections:
  a page reached by following a link opens it on Backlinks, Outline and Local graph folded — UX
  benchmark round 4, `link-backlinks`: the three open "pack a narrow column"; the graph's names at
  Label size.)
* **Status bar** (26 px, Layer 0, meta type): the sync dot and words · the next alarm and its
  countdown (amber) · the running agent (violet) — each a button to its place — · right: the view's
  position and counts, the palette's key caps.
* **Focus mode** (F8): only the sheet (the margin hides too, as DESIGN.md says).

### Tablet (600–900 px, touch)

The rail with names (76 px), the sheet, no status bar; the inspector a sheet from the right edge;
below 720 px wide the phone's pill replaces the rail.

### Phone (< 600 px, touch)

* **App bar** (56 px, Layer 1): the view's title (the journal: the day, a tap opens the day picker),
  one or two actions, ⋮. No search field: search is a destination.
* **Pill** (floating, 12 px above the gesture inset): four destinations with icons **and** names —
  Dziennik, Zadania, Szukaj, Agenci by default (each slot chosen in Settings → Appearance → Layout
  from Dziennik, Kalendarz, Zadania, Szukaj, Agenci, Nawyki, Strony, Tagi, Graf). No capture
  button at its end (the author dropped it on 2026-12-04, with the top bar's +). The current destination a Layer 4 capsule. An agent
  waiting puts a violet dot on Agenci.
* **One bar at the bottom:** the pill, or — with the keyboard up — the editing toolbar docked on the
  keyboard, or a sheet's own row of actions; never two of them, never under the gesture bar. A
  view's composer (chat, Code mode) takes the pill's place while its thread is open.
* **Drawers:** from the left the views and the page tree (the menu-sheet style: plain rows with a
  line icon, counters, the sync state and Ustawienia at the foot); from the right edge the
  inspector, with its visible handle. **Decided after round 5 of the UX benchmark** (j03, j07: "the
  drawer puts a dense icon rail beside the page list", "dense, with small labels"; the author's
  taste: flat menu-sheet lists, not rails) and built (stream G1, 2026-12-05): the left drawer is
  **one column, one scroll** — the notebook's row (mark, name, switcher chevron; New page at its
  end), then the places the pill does not hold as 44-px rows (a 22-px line icon in ink muted, the
  name at Body, the flashcards' count as a trailing crimson count), the groups parted by thin inset
  dividers, then "Strony" with the tree as today, and at the foot, outside the scroll, one row of
  three labelled line icons: the sync state, Motyw, Ustawienia (DESIGN.md "Drawer (phone)"). The
  76-px labelled rail beside the tree is gone; the places keep their objectNames
  (`sidebarNav_<view>`, `railAgents`, `drawerImportNotes`) and routes. Decisions taken while
  building it: both looks share the drawer, so the old look gets it too (its bottom bar's five views
  are the ones left out, Code mode a row of its own, `modeSwitch`); the places are the head of the
  tree's list (ShellSidebar `inDrawer` → ShellDrawerPlaces), so the page tree's reveal and its
  scrolling stay as they were; Agenci's drawer (Code mode) keeps the rail beside its threads until
  CodeSidebar can list the places itself (its header's views menu, `railFolded`, does not close the
  drawer yet).

## Screens

Each: what it is for, what it shows, what changed against the critique (`design/remake/audit/
critique.md`, its P-tags).

### Journal (home)

The stream laid out as in v0.38 (the user's choice, 2026-12-11):

* The stream of days on Ground, today first. Above it "5 dni z notatkami" (faint) and
  "Przejdź do dnia…" (the day picker); the missed-reminders banner above them when some were
  missed.
* **A day's head:** its date (DESIGN.md "Day heading"), lined up with the blocks' text; on the
  right a "Dziś" badge (coral, filled) or "Wczoraj" (neutral) and "Otwórz jako stronę". A click on
  the date opens the day as a page too. Then the day's blocks — nothing between the date and them:
  no capture field, no week/month cards, no state line, plan or task sections. Today's plan and
  tasks are in the inspector's Dzień tab, the next alarm in the status bar, the weekly and monthly
  notes and the quick capture in the palette.
* A thin line (`border-subtle`) between days, from the text's edge to the column's end, 32 px
  (phone 20 px) above and below it.
* **The margin** beside every day: its ticks for that day's blocks (DESIGN.md "The margin").
* Phone: "Dziś · piątek" (or "Wczoraj · czwartek", or the weekday alone) above the date, an icon
  to open the day as a page; the same meta row at the top.

### Page

* Title (Literata 30), the properties as one row of chips under it (folded to "+3" beyond a line),
  the icon and cover as today, the outline or the document, the margin. The inspector opens on
  Konspekt; Linki shows linked references with their quoted blocks and unlinked mentions.
* The page menu once, in the tab strip's ⋯ (P1 two menus); the mode toggle (outline / document) in
  it and as its key.
* **Linie** (option): DESIGN.md "Outline style".

### Tasks

* The quick-add field; the filters as **one row** of chips scrolling sideways with a fading edge,
  or folded into "Filtry (2)" on the phone (P2 wrapping); sections **Zaległe** (crimson, first),
  Dziś, Jutro, W tym tygodniu, Później, each with its count and fold.
* A row: the box (17 px drawn, 44 px target), the text in the editor's font (Literata by default:
  what the user wrote, DESIGN.md's Three Voices) with links and tags, the chips (due, priority —
  **not red, not amber**: an arrow icon and "Wysoki" in ink, amber being the reminders' —,
  reminder, recurrence), where it is written in meta. An overdue chip keeps its word ("wt 13 paź,
  zaległe"), so colour is never the only cue. The chips never cut a word: the text wraps, the chips
  move to the next line as a whole. A section's date range names the month at both ends ("pt 16
  paź – nd 18 paź").
* Phone: a swipe left reveals "Jutro" and "Usuń" (crimson only for Usuń); a long press the status
  menu. Desktop: the selected task's details in the inspector (its page's block, the dates, the
  history), so the list keeps its width.

### Calendar

* Month, week, agenda, day as today. Narrow month cells (the phone, under 96 px on touch, 72 px
  with a mouse) show an icon per kind of open entry, never truncated titles ("Wybrać k…", P2);
  the titles live in the day's panel (the inspector's place on the desktop, a sheet on the phone).
  Wide cells list the entries as pills, one line of 12-px text each with the same ellipsis and
  "+N more" for a full day; under 150 px the title alone, its time in the tooltip and the day's
  panel; a cut title shows in full on hover and in the day's panel (the selected day's: the
  keyboard's way). Decided in round 3 of the UX benchmark: round 2's fix (a second line while the
  cell had room) read as inconsistent beside one-line pills ("wrap to two lines inconsistently"),
  and "10:00 Buy fre…" as a title cut to a few characters — the time gave way, the title kept its
  room. Rounds 4 and 5 turned it back for whole days: one-line titles were still "cut after 8 to 12
  characters", so a long title takes two lines whenever the cell holds the day's pills so — all of
  them, or two and "+N more" (fewer pills that read, the rest counted and in the day's panel;
  DESIGN.md "Calendar pills"); a day's pills share one rule, so no day mixes the two. Today coral, the
  selected day Layer 4, week numbers in meta.
* The week grid places events at their true length; reminders amber, alarms with the bell; an
  event's title wraps over the lines its height holds, a cut one shows in full on hover.

### Search and the palette

* **Search** (a destination): one field, the results as rows rendered like the note (`BRichText`:
  chips and tags drawn, not raw `📅 2026-10-16`, P3), the kind's icon, the matched words
  highlighted, the folder in meta; "Szukaj w znaczeniu" as a toggle in the field; replace in the
  ⋯ with its name (P2 unnamed icons). A table row reads as its cells, never pipes and formulas;
  "+3 more in this note" under a note with more lines found, a button that unfolds those lines
  under it, each opening the note there (round 4: it was dim and led nowhere); a result opens at
  its line with the words marked by the find bar, not the block selected (UX benchmark round 1,
  gap 12).
* **Palette** (Ctrl K) and **switcher** (Ctrl O): floating over a deeper scrim (the page
  falls below 1.5:1), results grouped Strony · Bloki · Polecenia with key caps, the footer with
  the keys. Phone: full-screen, the field at the bottom above the keyboard. Commands are found by
  their other words too (keywords: "theme" finds the light/dark switch), strong matches first, a
  weak guess never preselected; commands are titled by what they give ("Switch to light theme");
  "New page" makes the page at once with its title ready to type, Shift+Enter the dialog (UX
  benchmark round 1, gaps 9 and 11). A command typed with its argument runs with it: "new page
  Ideas" (or "nowa strona …", "neue Seite …") lists "New page “Ideas”" first, preselected, and
  Enter makes "Ideas" and opens it with the caret in its body — three steps, Ctrl K, the words,
  Enter (round 2: T3 Code's palette made a thread in 3, Brulion a named page in 5). The title of
  a page just made ("Untitled") is edited in place, no boxed field (a 2-px focus underline), its
  text selected in solid coral with on-coral ink (round 2: the translucent selection read as dark
  red on black). Opened empty, the palette is a short start, not the whole list: "Recent" (the
  commands run from it last), then a few likely ones under "Go to", "Create" and "Appearance", each
  group's title above its rows at Label size; its footer, at Label size too, says "Type to search
  every command" (round 3: "the opening list is long", "the footer hints are tiny" — the palette won
  by only +0.63 over T3 Code's grouped one).
* **Where a link led from.** A note opened by following a link says so above its header: "← From
  Friday, December 4" (a quiet ghost button; a click goes back). Round 3 (`link-backlinks`):
  "nothing shows that the user arrived by following a link" — the backlinks that would say it are
  in the Context panel or far down the page, out of sight.
* **Keyboard sheet** (Ctrl /): every shortcut at a glance, filtered by typing — the keyboard-only
  flow had no map of its keys (UX benchmark round 1).

### All pages, Tags, Graph

* All pages: the tree's folders and pages as rows with counts and the last change in meta, the
  system folders named in the UI's language ("Dziennik", "Szablony", not "journals", P3); filters
  in one row.
* Tags: tag rows with counts and their sub-tags; a tag's page as today.
* Graph: the nodes as Ground dots, links as lines in ink faint, today coral, the selected node
  and its neighbours lit; labels never cut at the edge (P2): they move inside the view. With Linie on,
  the local graph in the inspector draws pages as stations.

### Agents (the AI chat and Code mode, one place)

(Built, 2026-12-04: the AI chat's conversations are Agenci's "Notes", a new conversation's "Where"
chooses Notes — a helper with the notebook — or a project — an agent without it; docs/UI.md "Code
mode" → "Notes in Agenci".)

* **One destination, one thread layout** (P1 "AI has no place"): the list (the tree's place on the
  desktop, the Agenci screen on the phone) — "Czeka na Ciebie" first (approvals, questions), then
  "Pracują" (running, on this device or steered on another), then the conversations and the
  projects' threads by day; one primary "Nowa rozmowa" with the partner as a chip. (Changed
  2026-12-04, the UX benchmark's round 1: this device's threads are listed once, in their project or
  Notes, their state — working, asks, failed, unread — a mark on their own row, never again under
  "Pracują" with a dated title; those two groups list the other devices' threads. The primary action
  names where it starts: "Nowy wątek w pantry", "Nowa rozmowa" in Notes.)
* **Your devices** (`Workspace.deviceThreads`, `activeThreads`): a thread on another device sits in
  "Czeka na Ciebie" / "Pracują" — what needs you first —, its device named in its meta line ("laptop · sklep · pracuje", in the UI's font: words are
  Inter, only a time or a count is mono). Below "Pracują" a section
  **Urządzenia**: one row per device (an icon by kind, its name, the connection — online, asleep,
  offline, the app closed — in words and a dot, its running and waiting counts), opening to its
  threads; a device not paired yet shows "Sparuj" as its one action. Settings stay in Settings
  (Settings → AI → Devices, docs/CODE.md: what each device may see, steer and start, unpairing);
  the section's header links there ("Zarządzaj urządzeniami").
* **The thread:** the transcript at the reading measure on Ground; the user's turns in Layer 3
  bubbles, the partner's as reading text with a small header (partner, model, time); tool use as one
  collapsed **work-log line** ("Przeczytano 2 strony · zmieniono 1", expandable to the steps); the
  plan as steps with their states; **approval cards** (what, why, "Zezwól raz" primary, "Zawsze",
  "Odrzuć"); **change cards** ("Zmieniono: …", the old line struck, the new one, "Pokaż zmiany",
  "Cofnij"). Every message is selectable (touch: handles and the copy bar; the author's bug).
* **The composer:** a Layer 2 field above the gesture inset (`GestureInsets`, the author's bug),
  attach and voice, the coral send; **one row of chips** above it scrolling sideways — partner,
  model (its full name, a chevron; the author's bug), mode (Plan / Buduj for code agents), the page
  or the branch — never wrapping (the author's bug).
* **The model chooser:** a sheet (phone) or a menu as wide as its longest name (desktop): models by
  provider, full names, one line of what each is for, the current checked, a search field.
* **A Code thread as T3 Code shows one** (the author's request, 2026-12-03; built: docs/UI.md "Code
  mode" → "A thread in Agenci"): the header the breadcrumb "project / thread" with its actions and
  a "⋯", the transcript and the composer in one centred column, the composer a card whose foot holds
  who answers and its model (the model chooser: agents on the left, models by provider with a search
  — OpenCode's many), the approvals and options, attach, mic and send; under it Local / worktree and
  the branch.
* **The agent's thread after UX round 1** (2026-12-04, docs/UX-BENCHMARK.md gaps 2 and 4; the judges
  scored T3 Code's thread higher on aesthetics, consistency, hierarchy and density): while a turn
  runs, a **progress block** above the answer being written — "Working for 12 s", the plan as a live
  checklist ("Plan: 1 of 3 done", the step in progress bold with a coral ring), the finished calls
  folded into the summary line and the running call open with its output's last lines — which stays
  in the same place as the quiet "Worked for 17 s · …" line once it answered, so nothing jumps; the
  **approval card** says what the agent wants in a sentence ("Bench Agent wants to run a command"),
  its reason, the command on one monospace line, other values as name–value rows, the raw JSON
  behind "Details", the big "Allow once" (filled) / "Always allow" / "Reject" kept (the judges
  preferred them to T3 Code's text links) with their keys (1…, Enter; Alt+1… from the field); the
  answer in **Inter**, not Literata (the judges read the serif answer beside the sans UI as two
  voices in one place: an agent's transcript is work, not what the user wrote), headings a step
  larger, lists with hanging markers, tables without a box (ruled, below), code blocks on Layer 2 with their
  language and Copy, file paths in code spans as links to the files; turns 20 px apart, times
  on hover; Esc stops the answer.
* **Code in the agent's answers** (2026-12-04, UX stream A3): code blocks in the **syntax colours**
  of their fence's language (DESIGN.md "Syntax": the file viewer's lexers, the fence's info string
  with its aliases — `py`, `ts`, `sh`, `console`, `diff` …), a block being written coloured as it
  grows — it is the code block from its opening fence on, not preformatted text that turns into one
  at its end —, a diff's added and removed lines tinted across the block as the Changes panel
  tints them. Long lines **never wrap**, on the phone too: wrapped code loses its indentation (which
  is Python's syntax) and a diff its +/− column, and the block's Copy gives the whole text; the block
  scrolls sideways under a finger (vertical drags still scroll the thread) and a fade at its right
  edge says a line goes on. Tables are ruled as T3 Code's — a quiet line under the header and
  between the rows, no box, no tint —, the columns apart by their padding, the first flush with the
  text.
* **The agent's thread on the phone** (2026-12-04, UX stream A3, shot for the first time — the
  benchmark's driver reached Agents only through the desktop's rail): the pill's Agents opens a new
  conversation; the chip at its top ("Notes ▾") is where it goes — a project's name picks the
  project, and its field then takes the keyboard (a closing menu gave the focus back to the chip:
  one more tap); the threads are in the drawer under the notebook's mark (Agents' tree, as on the
  desktop); the header's terminal and Changes toggles put the terminal under the thread and the
  Changes panel in the thread's place (the toggle goes back). The thread itself keeps the desktop's
  column at the phone's width: the progress block, the approval card (its three buttons in one row
  at 412 px), code blocks scrolling sideways, file links. The composer's foot scrolls sideways and
  fades at its right edge where a chip is cut (a cut chip read as a stray mark), and the busy
  field's hint names no Ctrl+Enter on a touch screen.
* **The agent's thread after UX round 2** (2026-12-04, docs/UX-BENCHMARK.md "Round 2" gaps 1–5,
  stream C1; `agent-start` was the one scenario lost, aesthetics on the agent threads the one category):
  a **new thread** is calm and centred — its question, the suggestions and the composer one group in
  the middle of the pane, the empty state one sentence, no panel beside it; the **Changes panel waits
  for a change** and opens by itself with the first one (the agent's edit as the turn runs), Ctrl+D
  shows it anyway, its toggle counts the changed files while closed, and once shown it stays while
  threads are switched (the judges liked that the layout stays); coral in its footer only for work
  waiting (Publish… and Initialize git secondary). **One title row**: the breadcrumb "pantry / Add
  tablespoons…" and the thread's tools are the top bar's title on a wide window (the bar's title and
  the breadcrumb under it repeated the thread's name). The **diff** in its file's syntax colours with
  a bar at each added or removed line, Stage secondary and Revert… crimson words. The **terminal**'s
  ANSI colours at ≥ 4.5:1 on its background, any program's text lifted there. The **thread list**
  without empty Notes / "No project" groups, the current thread with a coral bar at its edge.
* **The agent's thread after UX round 3** (2026-12-04, docs/UX-BENCHMARK.md "Round 3" gaps 1, 3, 6,
  7 and 10, stream D1; `agent-switch` was won by only 0.62 and level with T3 Code on hierarchy,
  navigation, efficiency and accessibility): **one navigation column** — on the desktop, while
  Agenci's thread list shows, the rail folds into the list's header: the header's name is the views
  button ("Agents ▾") whose menu lists every place of the rail (each view with its icon, name and
  shortcut, the extensions' entries, Sync, the theme, Settings, another notebook), reached by Tab and
  Enter as by a click; hiding the list brings the rail back (a column of places is always there),
  and so does any view of the notebook. (Changed from 2026-11-30's "the rail stays in Code mode": the
  judges read the rail beside the thread list as two sidebars of chrome, T3 Code has one.) The
  **thread list**: a title takes a second line before it is cut, the current thread a coral-tinted
  fill with its bar, a new thread on screen a selected "New thread" row under its project (the
  judges did not see the new thread in the list). The **Changes panel**: a turn that changed one
  file shows that file's diff at once; a diff widens the panel (its code at 13 px) instead of a
  narrow, half-blank column; its state labels ("no remote", the turn's date) in `fgMuted` at 12 px.
  The **terminal** spans under the thread and the panel. The **approval card**: three equal
  buttons with their key caps inside, "Reject" outlined with a crimson tint on hover and focus. The
  model's **thoughts** upright in `fgMuted`; the composer's foot (the approvals, the options) at
  12 px; the terminal's tab tools 34-px buttons with tooltips and their keys; the rail's Agents with
  its key (Ctrl+Shift+L) in its tooltip.
* **The agent's thread after UX round 5** (2026-12-05, docs/UX-BENCHMARK.md "Round 5" gaps 1, 2, 4
  (Agenci), 5 and 6, stream F1; `agent-stream` aesthetics was the one cell lost to T3 Code, "busy,
  with a large empty gap above the approval card"): a **short thread sits at the foot** of its list,
  next to the composer and the approval card on it (a chat's way — Discord's, FluffyChat's; at the
  top the plan's waiting step and the card that answers it were a screen apart); the list **stays at
  its end** when it gets shorter (the terminal opened under it, a card on the composer). A change
  made **while a turn runs no longer opens the Changes panel** beside the stream — it opens when the
  turn ends, the toggle counting the files meanwhile; a panel already shown stays (changed from
  round 2's "opens by itself with the first change": the judges read the stream, its plan and the
  diff as "three columns of small text"). An answer's **table spans the column** (T3 Code's; "the
  answer's table is cramped") with taller rows, and the plan's step behind
  an approval ends in a violet "Waiting for you" chip (both from the user's design-taste mock of
  this screen). The **thread bar**: the top bar's search field is an icon there (the
  same key, Ctrl+O), so the thread's name takes the room — no 420-px cap, the whole name in its
  tooltip when cut; the toggles' on state the selected thread's marks (the accent's tint and a coral
  edge, ≥ 3:1 — the open Terminal was a 1.18:1 pill). **Sizes**: the composer's foot (model,
  approvals) at the controls' size (14 px), the turn's meta ("Working for…", the plan's count,
  "Worked for…", "waiting for you"), the Changes panel's "no remote", the turn's date and the diff's
  "N unchanged lines" a step over Label size (`textMargin`, 13 px) — at 12 px the judges still found
  them "small grey". The busy field's placeholder short ("Your next message…") with the key that
  sends it now as a key cap at the line's end ("Ctrl+Enter sends it now").
* **The agent's thread after UX round 6** (2026-12-05, docs/UX-BENCHMARK.md "Round 6" gaps 1–3,
  stream H1; six judges named round 5's foot-anchored short thread — "a large empty area above it",
  "the streaming table is cut by the composer"): a **short thread starts at the top** again, as T3
  Code's, and the **approval card follows its last message** (under the plan's waiting step, no gap
  between them — round 5's reason for the foot), never lower than just above the composer; a long
  thread keeps it there with its end above it. The list's top edge **fades** while rows go on above
  it ("the answer's heading cut under the top bar" once the terminal opened), and on a **short
  window the terminal folds the Changes panel** to its toggle (the toggle shows it beside the
  terminal anyway). The **thread's menu** is a speech bubble with dots, no second "⋯" beside the top
  bar's More; the Changes toggle names its count ("1 uncommitted file") in its tooltip and accessible
  name, and a turn that changed nothing says so with the working tree's files named under it and a
  ghost "Show uncommitted".
* **Code mode** is a project's threads inside Agenci: the notes stay, the rail folds into the thread
  list's header while the list shows (above; P1 Code mode swapping the rail). A Code thread adds the branch / worktree chip, the **Changes** panel in the
  inspector's place (files with +/−, the diff, "Zatwierdź" the one primary button — coral, never
  red, never cut), the terminal docked under the thread. Phone: changes behind a "2 pliki" button in
  the header, opening a full screen with the actions at its foot.

### Settings

* Two columns on the desktop (the sections | the section), one on the phone (sections as rows →
  the section). No third column (P1 chrome).
* The flat menu-sheet style: plain rows (a muted line icon, the title, its description in ink
  muted, the control or a chevron), thin lines between groups, no cards, no coloured tiles.
* Wygląd starts with "Nowy wygląd", then Motyw, Kolor akcentu, Styl konspektu (Kropki | Linie, with
  a preview), Czcionka notatek, Rozmiar tekstu, Gęstość, Ogranicz ruch.

### Start and first run

* **First start: one welcome, then the work.** The intro (language, look, permissions, notes) is
  the only welcome on the desktop: its last step names the notebook folder ("Your notebook folder",
  the suggested one, with "Choose another…" for the start screen) and its primary button "Start
  writing" opens that folder as the notebook, straight into today's journal with the caret ready
  (UX benchmark round 2: the judges read the start screen after the intro as a second "Welcome
  to Brulion"). Android (its folders and permissions) and the browser keep "Choose a notebook",
  the start screen after the intro.
* **The intro's notes step asks one thing** (UX benchmark round 3: "packs many options into one
  screen", "refers to other apps by name", the folder card cut by the footer): the style of notes,
  Outline or Document, described by what it does (no other app named), and on the desktop the
  folder, its path shown from "~". Journal file names, the first day of the week and the default
  reminder time keep their defaults — Settings → Notebook has them.
* **New pages follow the journal's style.** The style chosen is the new notebook's journal mode and
  its new pages' mode alike (`journalMode` and `pageMode` in its config, the defaults' Outline when
  nothing was chosen; the sample notebook, an outline journal, makes new pages as outlines too).
  Decided in round 3 of the UX benchmark (`keyboard`: "Milk and Bread show as plain lines without
  bullets" — a new page was a Document while the journal, where the user had just been writing,
  was an Outline): a notebook writes one way unless the user says otherwise, and lists that
  appear by themselves in a document (the other option) would rewrite what the user typed.
  Notebooks that exist keep their saved page mode; Settings → Notebook → New pages still changes it.
* One screen: the notebook mark, "Utwórz nowy brulion" (primary), "Otwórz folder…",
  "Przykładowy brulion", the recent notebooks as rows (name, path in meta, sync state). Two
  sentences at most (P2 walls of text). The intro's pages keep their content in the new type.

### Sync

* The sync center as today's content in the new layout: the state at the top (dot, words, the last
  run), the conflicts as rows with "Scal" / "Zachowaj moje", the history; the tabs scroll sideways
  with a fading edge instead of cutting "Kalenda" (P2). The margin's blue tick marks a block with a
  conflict.

### Quick capture (phone)

* Quick capture (the palette, the launcher's "Quick note" shortcut or tile) opens a **bottom sheet** with the keyboard: the field (multi-line), and on
  the keyboard's edge **one row**: "Kiedy?" (Dziś, Jutro, Wybierz…), "Przypomnij", "#", the target
  page as a chip, and "Zapisz" (coral) at its right in thumb reach (P1). Natural dates still work in
  the text; the chips write the syntax so nobody has to learn it.

### Reminder sheet

* Quick choices (Za godzinę, Dziś 18:00, Jutro 9:00, W sobotę), the time, the Alarm switch (rings in
  silent mode), Powtarzaj, the preview sentence ("Przypomnę jutro, czw 15 paź, o 9:00"), "Ustaw" —
  in amber's world: its icon and preview amber, the primary button coral. 44-px targets for every
  chip (the audit found 28–32 px).

## Flows

Each flow names its taps; the target is fewer than today, with no dead end.

1. **Quick note from the phone**: the launcher's "Quick note" shortcut or Quick Settings tile
   → type → "Zapisz". With a time: capture → type → "Jutro" chip → "Zapisz". The note
   lands in today's journal; a toast offers "Otwórz" and "Cofnij".
2. **Writing the journal:** the journal opens on today with the caret ready on the desktop (Ctrl+J
   puts it at the end of today's last block; a new page opens with the caret in it — no click before typing, UX benchmark round 1 gap 8), the margin's coral dot follows the edited block; on the phone a tap on the
   page's empty end starts a new block; the keyboard's toolbar is the only bar.
3. **A task with a reminder:** in a block, "/" → "Zadanie" or the toolbar's box; the toolbar's alarm
   icon (first, never scrolled away) → the reminder sheet → a quick choice → "Ustaw". The amber tick
   lands in the margin, the status bar shows the next alarm. Desktop: the same sheet as a dialog,
   from the block's menu or the palette's "Przypomnienie…".
4. **Searching:** desktop Ctrl K / Ctrl O from anywhere, results as rows drawn like the note, Enter
   opens at the block with it selected; phone: the pill's Szukaj → the field focused at the bottom →
   results; recent searches when empty.
5. **A conversation with AI:** desktop: the rail's Agenci → "Nowa rozmowa" (or the top bar's ✨ on a
   page: about this page, its chip set) → type → send; the work log line and change cards show what
   happened, "Cofnij" undoes it. Phone: the pill's Agenci → "Nowa rozmowa" → the composer above the
   gesture bar → send; the model chip changes the model in one sheet.
6. **A Code mode thread:** Agenci → a project's "+" → the composer with the agent, model, mode and
   branch chips → send; while it works the rail's Agenci dot and the status bar show it; an approval
   puts the thread under "Czeka na Ciebie" with a notification; the approval card's "Zezwól raz";
   then Changes → review the diff → "Zatwierdź" → "Otwórz PR". The notes stay one click away all
   along.
7. **A new page (Ctrl N):** Ctrl+N, the top bar's and the sidebar's pencils make the page at once:
   "Untitled" in the folder of the page shown (else the notebook's folder for new pages), in the
   note mode chosen last (the new-page dialog's last choice, else the notebook's default for new
   pages, Settings → Notebook), opened with its title selected to type over; Enter goes on into
   the body. The mode is changed in the page (the palette's "Switch to outline / document", the
   page's menu). The dialog that asks for the folder and the mode is there when wanted: the
   palette's "New page in a folder…" (a key can be given to it in Settings → Shortcuts; Ctrl+Alt+N
   would be AltGr+N, "ń" on a Polish keyboard) and "New page" with Shift+Enter (UX benchmark round
   2: the judges of the keyboard scenario named the mode asked on every new page).
8. **A sync conflict:** the status bar's (phone: the drawer's) sync state turns crimson with "1
   konflikt" → the sync center → the conflict → "Scal" (the preview) → done; the margin's blue tick
   goes.

## Accessibility thresholds

* Text ≥ 4.5:1, large text ≥ 3:1, marks and icons ≥ 3:1 on every layer, both looks, every accent
  (`tst_ui_themepalette` extended to `nocny2` / `papier2` and the job colours).
* Never colour alone: the margin's ticks carry labels (desktop) and accessible descriptions, the
  overdue chip its icon and word, destructive buttons their word and icon.
* Touch targets ≥ 44 px, list rows 48 px on phones, the task box's target 44 px.
* The focus ring (Focus Blue, 2 px) on every control, visible in both looks.
* Reduce motion (the setting and the system's) → no motion; the tick's landing becomes an instant
  change.
* Android's font scale respected up to 1.3× without cut text (the audit could not show it today:
  a golden at 1.3×).
* The accessibility tree: the roles of today's QML and Atrament elements kept; the margin's ticks
  and the inspector's segments added with their roles.

## Stage 5: the foundation (the remake's own work)

1. **Tokens:** `ThemePalette` gets the looks `nocny2` / `papier2` and the new roles (`bgPane`,
   `marginRule`, `marginTick*`, `agent`, `agentBg`, the crimson `danger*`, Focus Blue); `Theme.qml`
   exposes them and switches `fontEditor` to Literata as the new look's default; the Atrament looks
   (`src/app/views/atrament/lookmap.h` and each view's `*Look::fromMap`) read the new fields —
   **additions only**, agreed with the Atrament lead, who owns `lookmap`.
2. **The setting** "Nowy wygląd" with `--new-look`, Settings → Appearance's first row, i18n en/pl/de.
3. **The margin** in the editor (QML `BlockEditor` and the Atrament `PageView` both, as the editor
   is the one view in both today): the rule, the ticks from the block's state (reminder, overdue,
   agent-changed, conflict), the edited dot, labels on the desktop, clicks, the accessibility
   descriptions. Built (docs/UI.md "The margin and Linie": `BlockListModel`'s `marginTicks`); the
   agent and conflict ticks wait for their sources (the Agenci and sync streams).
4. **Linie** as Settings → Appearance → "Styl konspektu" (`AppSettings.outlineStyle`, key
   `ui/outlineStyle`, `dots` | `lines`, `--outline-style`; `Theme.outlineLines`, only in the new
   look): bullets as rings, guide lines, capsule stations, in both editors. Built.
5. **Tests:** golden screenshots of the journal, a page (also in Linie) and Settings → Appearance
   in both looks on the desktop and the phone, and of views drawn by Atrament
   (`tests/app/shell/tst_newlook_goldens.cpp`, goldens in `tests/data/goldens/newlook`, shrunk to an
   eighth and compared within a tolerance), `tst_ui_themepalette` for the looks' contrast,
   `tst_editor_margin` and the editors' margin self-tests (`tst_editor_qml_margin*`). Built.
6. **Docs:** `docs/UI.md` "Look & feel" (the new look beside the old until it is the default), the
   guide notebooks' "Wygląd" pages (pl, en, de), this file kept current.

## The streams

Each stream, when it moves a view to Atrament, builds it in the new design (behind both
`viewsAtrament` and "Nowy wygląd" until each becomes the default) from DESIGN.md, this file and the
detailed mockups in `design/remake/detail/`, and adds the view's goldens in both looks.

| Stream | Views | The remake's part |
|---|---|---|
| Editor and journal (M2) | page, journal stream | the margin and Linie (Stage 5), today's head with its state line, the day headings' type, older days quieter |
| Tasks · Search · Calendar (M3 first part) | Tasks, Search, Calendar | Zaległe first, chips that never cut, priority not red, swipe actions; results drawn like the note; month cells with dots and counts, the day panel in the inspector's place |
| Code mode files and diff | file viewer, diff, terminal | the paper and night code palettes, the diff's green and crimson, the terminal docked under the thread |
| The chat | AI chat, Code threads' transcript and composer | one thread layout for both, the work-log line, approval and change cards, selectable messages, the composer above the gesture inset with one row of chips, the model chooser |
| Settings | Settings | two columns, the menu-sheet rows, Wygląd's new rows |
| The shell | rail, page tree, tabs, inspector, status bar, pill, drawers, palette, toasts | Agenci as a destination, counters and the Agenci section in the tree, the inspector's segments, the status bar's items, the phone's pill with names, one bar at the bottom |
| Stream 7 views | All pages, Tags, Graph, media, Bases, canvas, drawings, file viewers | the system folders' names, one-row filters, the graph's labels inside the view |
| Extension views (stream 8) | `brulion.view` / `brulion.ui` pages | the elements in the new tokens (they read the same looks), the gym, flashcards and habits as their pages move |

The shell is Atrament's last stream; until it lands, the shell's structural changes that the
phone needs most (the pill with names, one bar at the bottom, Agenci as a
destination) change the QML shell in place behind "Nowy wygląd", the smallest edits that give the
behaviour, and move with the shell stream later.

## Decided with the author (2026-11-30, the detailed mockups' approval)

* **Agenci is one destination** for the AI chat and Code mode, on the desktop's rail as on the
  phone's pill: Code mode no longer swaps the rail.
* **The pill's default four:** Dziennik, Zadania, Szukaj, Agenci;
  Kalendarz leaves the default set (reached from the journal's day heading and the drawer); the
  slots stay configurable.
* **Swiping a task row** (Jutro / Usuń) is new; the Tasks view keeps its "Add a task" field on
  the phone too (the pill's "+", which was to replace it, was dropped on 2026-12-04).
* **No capture "+" at all** (2026-12-04): neither the top bar's nor the pill's; on the Agenci tab
  "Nowa rozmowa" is the sidebar's.
* **"Linie" is an option** (Styl konspektu: Kropki | Linie); dots stay the default.

## Open questions

* Agenci replaces the Code mode switch (`ui/mode=code`): the projects keep their settings; does a
  dedicated "code workspace" window still make sense on the desktop (the terminal and the diff
  wide), or is the thread with the Changes panel enough?
* Light look as the phone's default by day? Today the first start is dark; the night palette is the
  identity, the paper twin must be as finished.
