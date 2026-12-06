# Decisions

Directions the user has settled, newest first in each part. Read this before proposing anything
that touches them, and reopen one only when the user does. The details live in the linked
documents; this file is the index. When the user decides something new about the direction of the
project, add a line here in the same commit.

## Dropped

* **2026-11-27 — Training our own model for the assistant.** The user gave the idea up. Do not
  propose fine-tuning or training again. `docs/FINETUNE.md` and the published
  `janusz-bit/brulion-assistant-1.7b` stay as a record.
* **2026-11-27 — PR #55, faster compilation under Nix** (new compiler flags for the package and
  CI's Nix check). Closed unmerged: the user will not adopt it.

## Paused

* **2026-12-03 — Atrament in C++.** "Not needed in my project, and a large expense; maybe later."
  The app draws with Qt again (`AppSettings::atramentPaused()`), the switches are hidden. Its Rust
  port goes on as part of the move to Rust (below). docs/ATRAMENT.md.

## Chosen

* **2026-12-06 — The move to Rust is the only "Now".** AI, Atrament, the new look and every
  other item wait in TODO.md's Later until the user asks for them.
* **2026-12-04 — The whole project moves to Rust**, incrementally, its interface ending on
  atrament-rs (docs/RUST.md). Asked before on 2026-11-05 and 2026-11-19. Runs together with the UX
  loop against Obsidian and T3 Code (docs/UX-BENCHMARK.md).
* **2026-12-04 — One "Agents" window.** No separate assistant and agent views; each conversation
  chooses whether it may use the notes.
* **2026-12-04 — The extension API is the global `brulion`** (not `b`). docs/EXTENSIONS.md.
* **2026-11-30 — The new look "Nocny 2".** DESIGN.md, docs/REDESIGN.md. The user's taste: chat
  apps (Discord, FluffyChat, Instagram — the floating pill bar), flat menu lists with line icons and
  thin dividers, not dense IDE-like screens.
* **2026-11-25 — Brulion replaces T3 Code for the user:** Code mode (docs/CODE.md) and
  notifications from AI agents.
* **2026-11-19 — Clang for local and shipped Linux builds; Nix for all tooling** (no apt, Docker
  or Podman; Ubuntu-only steps are checked in CI).
* **2026-11-12 — Fonts:** Inter for the interface, JetBrains Mono for code.
* **2026-11-11 — Luau for extensions**, chosen over an own language with Typst-like or Nix-like
  syntax and over V.
* **2026-11-05 — English first** (code, docs, store texts, the default UI), Polish second.
* **2026-11-05 — Distribution:** an own F-Droid repository on the project's site; the web version
  also as a single HTML file; the `brulion-web` zip stays in releases.
