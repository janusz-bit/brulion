# Product

<!-- impeccable:product-schema 1 -->

## Platform

adaptive

One product and one design language across the desktop (Linux and NixOS, Windows, macOS), Android
(F-Droid and Google Play) and the browser (WebAssembly). The active shipped shell runs the pure-Rust
core (`rust/crates/`, behind `brulion-app-shell`'s typed RPC) under the React 19 interface
(`web/`): in a Tauri v2 WebView on desktop and Android (`src-tauri/`, `docs/TAURI.md`), and in the
browser over WebAssembly (`src-wasm/`, `docs/WASM.md`). Side-by-side platform-native UI shells
(GTK4/Libadwaita, SwiftUI, WinUI 3, Android Jetpack Compose over `blood/` + audited Rust FFI;
`docs/NATIVE-UI.md`) follow the same Nocny 2 / Papier 2 tokens (`DESIGN.md`). "Adaptive" here means
the layout and input adapt (pointer and keyboard; touch, the on-screen keyboard, the system's
gesture bar and back gesture) while keeping one cohesive Brulion visual language.

## Users

- **The author, first.** One person writes Brulion and lives in it every day: Polish notes, a
  daily journal, tasks and reminders that must ring, projects, recipes, gym and habits; AI agents
  and Code mode as the replacement for T3 Code. Uses a desktop for long sessions and a Pixel phone
  (GrapheneOS) on the move. Their bug reports from the phone are the strongest evidence of where
  the UX hurts.
- **People who keep their notes as files.** Users coming from Obsidian and Logseq who want both
  models (documents and outlines) on plain Markdown, offline, synced by Syncthing or Nextcloud
  without an account. Polish, English and German interfaces. *(Inferred from the README, the
  store texts and the guide notebooks; no user research exists.)*

## Product Purpose

A notebook that is yours: plain `.md` files in a folder, readable without the app, with the daily
journal and the block outliner of Logseq, the pages and folders of Obsidian, and what neither has
built in — real alarms on Android, a calendar of everything dated, calculations and tables with
formulas, end-to-end encrypted sync, an AI assistant and agents that work over the whole notebook
(writes confirmed), Code mode for coding agents' threads, and sandboxed WebAssembly plugins (Blood
and Rust, ABI v2). Success: the author reaches for Brulion first for every note, task and agent
thread, on both devices, and never loses a word to sync.

## Positioning

The only notes app that is at once a Logseq-style journal-and-outliner and an Obsidian-style
file notebook over the same Markdown (every note switchable between outline and document), with
alarms that ring, calculations, and AI agents and coding threads living next to the notes — one
app, offline, on Linux, Windows, macOS, Android and the web, with no account and no server of its own.

## Operating Context

- **Phone in motion:** a quick note or task with a reminder in seconds, one hand, the on-screen
  keyboard up, the gesture bar at the bottom; reading the day's plan; answering an alarm; steering
  an agent the desktop runs (`docs/UI.md`, phone-steers-desktop work).
- **Desktop for deep work:** long writing and outlining, projects with folders and links, the side
  panel (outline, backlinks, the day's plan, the local graph), several tabs and split view, the
  keyboard first (command palette, quick switcher, Vim mode).
- **AI agents at work:** the chat over the notebook, ACP agents, Code mode threads with git,
  checkpoints, the Changes panel and a terminal; agents may also drive the app (`brulion-cli`,
  MCP) and theme it live.
- **Rituals:** the morning journal page, the task review, the calendar's week, sync between
  devices, the weekly cleanup.

## Capabilities and Constraints

- Markdown dialect in `docs/SYNTAX.md` is the single source of truth; files stay byte-for-byte
  where untouched; notes come from anywhere and are rendered with escaping.
- Views: Journal, page (outline or document), Tasks, Calendar (month, week, agenda, day), Search
  (text and by meaning), All pages, Tags, Graph, Habits, Gym, Flashcards, AI chat, Code mode,
  Settings, sync center, onboarding; drawings, canvases, PDFs, media, extension pages.
- UI text in English with Polish and German translations, all three kept in step; the in-app
  guide notebooks in the three languages.
- One interface for every platform: the React frontend (`web/`) stays a thin layer over the Rust
  core; domain, vault, parser and sync logic live in Rust (`rust/crates/`), never in the
  frontend. A look reaches every view through the design system's tokens (the `--brulion-*` CSS
  variables of "Nocny 2", `DESIGN.md`, computed by `brulion-app-ui`), not through per-view styles.
- Theme pages and extensions (`brulion.app.theme`) may override tokens: the token set is a public
  surface of the product.
- Performance budgets: smooth scrolling of long journals on a phone, a cold start measured in
  `docs/PERFORMANCE.md` and docs/TAURI.md "The cold start"; the browser build has only its bundled
  fonts.

## Brand Commitments

- Name **Brulion** (Polish for "rough notebook") and the logo `assets/logo.svg` with its colours:
  ink `#1f2430`, paper `#fbf7ee`, margin red `#e2574c`, amber `#f2b33d`, grid blue `#9fc3e6`.
- Reminders and alarms are amber, destructive actions red, whatever the accent.
- Bundled, freely licensed fonts on every platform (today Inter, Literata, JetBrains Mono).
- Voice: plain, short, friendly, never marketing; the same tone in English, Polish and German.

## Evidence on Hand

- The English sample notebook (`scripts/ux-bench/lib/sample-notebook-en.json`) and the guide
  notebooks (`docs/guide/{en,pl,de}/`) — real content for every mock.
- Screenshots of the running app (`scripts/app-control.sh`, the before/after pictures of every UI
  pull request) and the UX benchmark's rounds against Obsidian and T3 Code (`docs/UX-BENCHMARK.md`).
- The author's UX bug reports from the phone: the gesture bar over the message field, the model
  menu cutting names, chips wrapping to three rows, no text selection in the chat.
- No user research, analytics, testimonials or usage numbers exist: never invent them.

## Product Principles

1. **The note is the product.** Text, outlines and the day's page lead every screen; chrome
   recedes until it is needed.
2. **Capture beats organisation.** On the phone the shortest path is to write something down
   (and give it a time); filing can wait.
3. **Plain files, no lock-in.** Nothing the UI does may need data outside the Markdown and the
   notebook's own folder.
4. **One app, two postures.** The same model on the desktop (keyboard, panes, density) and the
   phone (thumb, sheets, the keyboard's room), never two products.
5. **Agents are colleagues, not a mode.** AI threads, their state and their changes are visible
   and reversible next to the notes.

## Accessibility & Inclusion

- Text contrast at least WCAG AA on every surface and in every accent (`brulion-app-ui`'s
  palette tests, `rust/crates/brulion-app-ui/tests/palette.rs`).
- Touch targets at least 44 px; reduced motion respected (`prefers-reduced-motion`); interface
  size scaling on the desktop.
- Screen readers through the WebView's accessibility tree: semantic HTML elements and ARIA roles
  and labels in the React components (the same roles the remote control's `find --type` reads).
