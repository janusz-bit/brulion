---
tags: [documentation]
aliases: [Changes, Version history, Release notes]
brulion: document
---
# Changelog

Here you'll find what changed in every version of Brulion, newest first. Full release notes with downloads are on GitHub: https://github.com/janusz-bit/brulion/releases

## 0.61.0 — January 2, 2027

**Blood v0.0.30, AI agent skills & reliability fixes**
- **Blood `v0.0.30`, zero deferred RPCs & ABI v2 SDK** — Upgraded the pinned Blood toolchain and packages to `v0.0.30`, implemented all 13 remaining deferred RPCs in pure Blood (`231` native Blood + `12` audited Rust crypto/TLS + `0` deferred, including folder CRUD, `flashcards.undo`, and Plugin Kernel inspection/docs/profiles/presets), added the Blood Plugin Kernel ABI v2 SDK and 5-cardinality UI slot resolver (`brulion_plugin_sdk`), ported Wave B embeds, OpenGraph/oEmbed link previews, and offline web archiving to pure Blood, and expanded desktop Blood routing to 12 methods (`editor.headings`).
- **AI agent skills & documentation sync** — Shipped upgraded `brulion` and new `brulion-extensions` skills with complete CLI/MCP and Plugin Kernel ABI v2 references (installed under `share/brulion/agent-skills/` in `brulion-cli`), added the `plugin-dev` repository skill, synchronized technical docs and the English, Polish, and German in-app guides with Pure-WASM Plugin Kernel and Blood `v0.0.30`, updated CLI/MCP help text for Blood Scratch and WASM plugins, and aligned `brulion-cli plugin new --lang rust` with the current workspace SDK version.
- **Code mode & Agents reliability fixes** — Fixed Windows verbatim (`\\?\`) path handling and terminal error banner recovery in Code mode, and deduplicated repeated **New thread** clicks in **Agents** so empty draft threads are reused cleanly.

## 0.60.0 — January 1, 2027

**Pure-WASM Plugin Kernel (ABI v2), Luau retirement & scroll smoothness**
- **Pure-WASM Plugin Kernel (ABI v2) & Luau retirement** — Unified all built-in and user plugins on pure-Rust `wasmi` ABI v2 with reversible `(plugin_id, gen_id)` effect graphs and atomic rollback, full `brulion.app.*` parity, `runtime.inspect`, and `plugin.docs.{list,read}`; completely retired Luau (`mlua` / `luau0-src`) and restored `#![forbid(unsafe_code)]` in `src-tauri/src/main.rs`.
- **Typed UI slots, agent seams & self-extension** — Added 5 UI slot cardinalities (`single`, `list`, `keyed`, `chain`, `wrap`), declarative `builtinSlot` `<BuiltIn />` decorators (`MAX_WRAP_DEPTH = 4`, cycle guard, trap fallback), CSP-safe `data-slot`/`data-plugin` CSS boundaries, and 7 new Page/Agents slots; added 5 capability seams, bounded `waterfall` middleware (fail-closed `tools/pre-execute`), 4-scope `switchedTools`, `Agent Presets`, and 4-layer declarative profiles; added `brulion-cli plugin new|check|test|apply|export`, pure-Rust Section-2 zero-WASI relinking, non-bypassable UI approval for privileged ephemeral WASM plugins, and optional desktop Blood Scratch / REPL.
- **Offline archiving & WebKitGTK scroll performance** — Added opt-in offline link and post archiving, eliminated Linux/WebKitGTK `RenderLayer` scroll lag in Journal and outliner with zero-layout-read virtual scrolling (`useVirtualList`) and memoized day sections, and upgraded `zbus` for `RUSTSEC-2026-0752`.

## 0.59.0 — December 31, 2026

**Desktop Files, rich embeds, WASM plugins & smoothness**
- **Desktop Files, navigation & rich embeds** — Added Rail Files toggle, upgraded PageTree with folder CRUD (rename/move/delete), clickable breadcrumbs, Agents sidebar Files tab, show-all-file-types toggle, drag-and-drop, vault-jailed reveal/open actions, lock-safe tray quick access, persistent desktop navigation rail in Agents/Code mode, document-footer word count (eliminating the toolbar jump), Wave B rich embeds (Vimeo, Spotify, SoundCloud, Loom, Bluesky, Reddit, CodePen, Figma), opt-in auto-load for X/YouTube embeds, and optional SSRF-guarded OpenGraph link preview cards.
- **UI smoothness, built-in WASM plugins & extensions** — Virtualized outliner and journal lists, lifted the Linux WebKitGTK 60 FPS cap, added viewport spell-check caching, batched spell-checking (`spell.checkBatch`), and coalesced editor refreshes; delegated Habits (`nawyki.wasm`), Gym (`silownia.wasm`), Flashcards (`fiszki.wasm`, including `flashcards.undo`), and the built-in AI Assistant (`asystent.wasm`) to WebAssembly plugins while retiring legacy embedded `.luau` built-ins; wired all 11 extension UI contribution slots, macros, view blocks, Inspector panels, and template variables.
- **Reliability, security & cross-platform hardening** — Added macOS Dock Quit/logout/shutdown unsaved-work protection, fixed Windows/desktop Discard-to-quit and split-pane/encrypted-note lock races, upgraded `zbus`/`zvariant` for recent RUSTSEC advisories, upgraded the Blood toolchain to `v0.0.28` with interactive Wave 1–3 parity across all four side-by-side native shells (while keeping Tauri v2 as the shipped desktop and Android default), introduced typed Tauri IPC (`invokeTyped`), and modularized `appStore.ts` and `shell.rs`.

## 0.58.0 — December 28, 2026

**Platform-native UI release (Linux, macOS, Windows & Android)**
- **Four platform-native shells shipped alongside Tauri v2** — Added native release packaging and live artifacts for **GTK4 / Libadwaita** on Linux (`brulion-native-0.58.0-linux-x86_64.{deb,tar.gz}`), **SwiftUI** on macOS arm64 (`Brulion-Native-0.58.0-macos-aarch64.dmg`, `.tar.gz`), unpackaged self-contained **WinUI 3** on Windows x86_64 (`brulion-native-0.58.0-windows-x86_64.zip`), and **Kotlin / Jetpack Compose** on Android arm64-v8a (`brulion-native-0.58.0-android-arm64-v8a.apk`, zero forbidden permissions).
- **Pure-Blood engine + full audited Rust `HostEffect` runtimes** — Wired `brulion_session_host_effect` across all four native shells with live Luau + `wasmi` (all 4 built-in plugins), SSRF-safe `rustls` HTTPS, read-only `git`, OS keychain, vault jail, interactive PTY shells, Anthropic/OpenAI LLM adapters, Whisper STT integration, PDF text/annotations/rendering, and OS capability hooks.
- **Cross-platform hardening & OS integrations** — Fixed Windows backslash root confinement in `brulion_vault`, eliminated phone-width `Adwaita-WARNING` messages in GTK4, added Android alarm receiver, home-screen widget provider, and document-picker OS hooks, and preserved full browser WASM, `brulion-cli`, Web Clipper, and F-Droid compatibility.

## 0.57.0 — December 27, 2026

**Phase 1 native desktop and mobile GUIs**
- **Unified native Desktop GUI in Blood `pkg/ui`** — Added the Phase 1 desktop interface (`blood/packages/brulion_desktop_ui/`) wired directly to `brulion_shell` (217 native Blood RPCs), `brulion_ui_state` and audited Rust E2EE/TLS FFI (`blood/ffi-bridge/`). Implements Nocny 2 and Papier 2 with verified WCAG AA (`>= 4.5:1`) contrast, EN/PL/DE localization with exact Polish CLDR pluralization, Focus Mode (`F8`), dirty-draft leave guards, responsive tablet (`820 pt`) and phone-width (`412 pt`) layouts, and 15 headless GPU PNG verification checks.
- **Native Mobile GUI in Kotlin / Jetpack Compose Multiplatform** — Added the Phase 1 mobile and tablet shell (`mobile/`) backed by live `libbrulion_blood` and audited Rust `libbrulion_platform_ffi` over C11 JNI. Implements Nocny 2 and Papier 2 WCAG AA palettes, EN/PL/DE localization, Android hardware `BackHandler` with unsaved-draft protection, landscape phone layout preservation (`915×412 dp`), narrow `360 dp` drawer capping, `imePadding()`, `1.3×` font-scale title wrapping, Compose `testTag` semantics, and 22 headless Skiko PNG verification checks.
- **Production releases unchanged** — Default desktop, Android, browser WASM and `brulion-cli` releases continue shipping the existing Rust + Tauri v2 + `web/` stack untouched while both native GUIs progress toward full parity.

## 0.56.0 — December 27, 2026

**Engine and native UI foundations**
- **Opt-in Blood engine inside the desktop app** — The desktop shell can now link or dynamically load `libbrulion_blood` (built with `--features blood-engine`, or via `BRULION_BLOOD_LIB` on Linux) and route 11 verified pure-domain operations — natural-language date parsing (`dates.parse`), writing assistant diff/presets/requests (`writing.*`), single-chunk QR codes (`qr.encode`, `page.qr`), HTML paste (`editor.pasteHtml`), input rules (`editor.inputRule`), import/export format listing (`io.formats`) and tag listing (`tags.list`) — in `Active`, `Shadow` or `Off` mode. All encrypted notes (`.mdenc`), app lock controls and TLS stay unconditionally in audited Rust.
- **Pure-Blood backend workspace and WASM plugins** — Added the 36-package Blood (`v0.0.24`) workspace covering all 229 canonical RPC methods (217 native Blood, 12 delegated to audited Rust), 37 machine-checked formal theorems, the standalone `brulion-blood` CLI (50 commands), native C11 ABI (`libbrulion_blood`), freestanding browser WASM build, and pure-Blood builds of all four built-in WASM plugins (`nawyki`, `silownia`, `fiszki`, `asystent`) verified live inside `wasmi`. Default desktop, Android, browser and CLI releases continue using the existing Rust and Tauri v2 stack unchanged.
- **Native UI host layer and contracts** — Extracted Tauri-independent host services into `brulion-app-host`, added the `brulion-platform-ffi` C11 ABI library (`contracts/brulion_ffi.h`), and generated language-neutral RPC JSON Schema, Nocny 2 / Papier 2 design-token and EN/PL/DE translation contracts under `contracts/` to prepare for upcoming dedicated desktop and mobile native interfaces.

## 0.55.0 — December 26, 2026

**Your text and data are not lost**
- **Messages to agents and new tasks** — what you had typed was gone once you opened another view, and text written in one thread stood in the field of the next. Now each thread, the field for a new thread in each project and the quick add field in **Tasks** keep their own text while Brulion runs, and a message that could not be sent comes back into its field. On your computer, Brulion asks before it quits and names each such text; the dialog that `/delegate` opens asks before it drops a task.
- **Typing in blocks** — when Brulion could not keep up with your typing, as in a long note, some keys were lost: letters right after a Backspace that joined two blocks, a Tab or a Backspace right after Enter, or the text after Enter when you clicked another block at once. Now the keys wait their turn and do what they do when you type slowly. In a note that begins with a heading repeating its title, the cursor always vanished after Enter and what you typed next was lost; now you go on typing in the new block. When saving a block failed, its text could land in a new block below, with a message that the block had changed in the file; now it stays in its own block.
- **Code in a list item** — editing an item could take indentation out of its code: a Makefile could lose its tabs, Python code its first level. Now the code keeps its shape, though Brulion may move all of it under the item's text. Code you leave open in an item no longer swallows the sub-items below it: Brulion writes the closing line into the note.
- **A canvas saves itself** — a card you had added was gone once you opened another view, canvas or notebook, or quit, unless you had pressed **Save board**. Now every change is saved a moment after you make it, and at once when you leave. If the file is damaged or only partly synced, Brulion leaves it as it is, says so, keeps your changes and tries again by itself; on your computer it asks before you quit.
- **A canvas changed elsewhere** — saving deleted the cards that a sync or Obsidian had added to the file while you had the canvas open. Now both versions are merged card by card, also while you write on a card, and **Undo** takes back only your own changes. If the text of one card was changed in both places, yours stays. The list of canvases follows the files too: a new one appears in it, and when the open one is renamed or deleted, the first of the list opens.
- **Unsaved work when you quit** — an unsaved drawing, comment, table or note on a PDF was gone without a word when you quit Brulion on a computer or closed a note's own window. Now Brulion names each of them, also those of another notebook, and asks: **Keep editing** or **Discard**. Logging out or shutting down the computer can still end the app without asking, and so can Quit in the Dock on macOS; on Android such work is still lost when the system ends the app in the background.
- **Quick capture** — a recording was lost when **Today's journal** or **Task** was chosen, although Brulion said it was saved; the note got only a link to a file that is not there. Now it is saved, and if that fails, Brulion gives the reason and keeps your text and the recording. All notebooks also shared one draft, so a text begun in one came up in another and could be saved there; now each notebook has its own. A draft for an encrypted day is no longer written to the disk, so it lasts only while Brulion runs, and locking the page by hand discards it.

**Encrypted notes and app lock**
- **An encrypted day of the journal** — when today's page was encrypted, the journal showed an empty day, and text typed there, quick captures, tasks, workouts, widget entries and things shared from other apps went into a second, unencrypted page. Now the journal says that the note is encrypted, **Open as page** leads to it, and while it is unlocked, all of this goes into it, encrypted. Files are the exception: a shared picture or a recording is an ordinary attachment and is not encrypted; only the link to it is. While the page is locked, Brulion says so and keeps what you typed in quick capture or **Tasks**; a widget entry goes in by itself once you unlock the page, but something shared from another app has to be shared again. What you add to the encrypted page is not listed in **Tasks**, and a reminder there does not ring. In **Gym** a workout on that page is neither under **Today** nor in the statistics: tick its sets off on the page itself.
- **A second page of an encrypted day** — an earlier version may have made one, and you make one yourself when you give a page in the journal's folder that date as its name. Brulion leaves both files as they are; the journal then shows the unencrypted page, and what you add goes there. To have one page again, open both from the page tree, move the text into the one you want to keep and delete the other, also from the **Trash**. The version history on this device and the backups (**Settings → Backups**) may still have earlier versions of the deleted page.
- **Scans and recordings on an encrypted page** — the link to a scan was written after the encrypted text in the page's file, and the page did not open any more; a recording made there was lost with an error. Now both links go into the text of the page and are encrypted with it. If the page got locked meanwhile, Brulion says so. It keeps the recording only until you quit or record something else on that page, and it does not ask about it when you quit: unlock the page, open **Record audio** there again and press **Save**. It keeps the scan while the scanner is open: untick **Insert a link into the current note** to save it without the link. If a page no longer opens since such a scan, open its `.mdenc` file in a text editor and delete the link to the scan, which is its last line. The PDF and the audio file are ordinary attachments and are not encrypted.
- **Nothing stays over the lock screen** — a presentation, an enlarged picture or a video in full screen could be seen while Brulion was locked. Now the lock screen covers all of them, the full screen ends, and you can type your PIN at once.
- **Switching to a notebook with a PIN** — after the PIN an open **Canvas** view stayed empty, and pictures in notes, your own macros and the notebook's extensions could be missing until you opened the notebook again. The sidebar kept showing the bookmarks of the previous notebook, and one you added was saved together with those in place of the bookmarks of the notebook you had opened. Now everything is there once you unlock, also the notebook's own shortcuts and CSS snippets, and you can type the PIN without clicking the field first.
- **Import, `brulion-cli` and extensions** — they have no key to an encrypted day, and when they try to add something to it, they no longer make an unencrypted page beside it. An import skips such a day and names it in a warning; `brulion-cli`, the Web Clipper, extensions, schedules, webhooks and vault rules get an error and write nothing. `brulion-cli app capture` and `brulion://` links go through the running app, so they add to the day while the page is unlocked there.

**Agents**
- **Agents on a paired computer** — when a thread on your phone or computer used an agent of a paired computer, your messages never arrived there, and the thread waited forever. Now a message arrives once, or it comes back into its field and Brulion tells you why, for example that it could not reach the computer for a minute or that the computer no longer accepts this device. When Brulion cannot tell whether a message arrived, it does not send it again, and the thread says so. Update Brulion on both devices.
- **Writing while an agent starts** — as soon as an agent accepted your message, **Agents** jumped to its thread, also while you were writing in another one, so your text could go to the wrong agent. Now a thread opens by itself only if you have not opened another one or written in it meanwhile; what you go on typing in the field for a new thread goes along into that thread.
- **The chat beside a page** — closing it threw away the message you were writing, and the first message you sent there started a new thread even when the chat showed another one. Now the text stays while Brulion runs, and the message goes to the thread that the chat shows and names at the top. For a new thread, press **+** (**New chat**); **Open in Agents** opens the thread you see.
- **Share this computer** — paired devices were offered the agents you had added yourself, but could not use them in their own threads. Now they work like the built-in ones. Sharing also went on after you quit Brulion, and could not be turned on again after the next start; now it ends with the app, so turn it on again after each start. If sharing was on in the older version, restart the computer once after the update: until then the old sharing goes on and keeps the port.

**Drawings, scans and attachments**
- **Sketches in the Canvas view** — a sketch was gone once you opened another view, a saved one came out almost invisible, and one with a highlighter line could not be saved at all. Now a sketch is saved with the opacity you see, highlighter lines too, and one you have not saved is there again when you come back, as long as Brulion runs; on your computer Brulion asks before you quit. Sketches saved earlier stay pale: open one on the drawing board, select all of it and raise **Opacity**.
- **Strokes where you draw them** — on the drawing board and in a sketch a stroke could land beside the pointer, handwriting on a phone was saved squashed, and what you drew in the dark theme was hard to see in the note. Now the stroke is under the pointer at every zoom, and its color and thickness are the same while you draw and in the note, where new pen strokes are thinner than before. Older drawings are not changed, but the drawing board now shows them as the note does: pen strokes thicker, and those from the dark theme hard to see until you select them and pick their color again.
- **Pictures and diamonds** — the drawing board left out the pictures and diamonds of a drawing made in Excalidraw, and drew bent lines straight. Now it shows them. A picture it cannot show (for example one missing from the notebook, a web address, an SVG with some kinds of animation or one that would take too long to draw) has a frame with “This picture cannot be shown” and stays in the file.
- **Selection bar and stylus** — the bar with **Group**, **Duplicate** and **Delete** was cut off at the top of the board, and on a phone **Delete** was out of sight. Now the whole bar stands by the selection, and the tap that selects a shape no longer presses a button on it. While the stylus draws, your palm no longer adds to the stroke or ends it.
- **Saving on a phone** — with several saved drawings in the notebook you had to scroll the drawing board down to **Save drawing**. Now **Close** and **Save drawing** stay at its lower edge, and on a small screen there is more room to draw.
- **The whole photo in the scanner** — in **Scan with camera**, the lower part of a photo lay outside its frame, so its lower corners could not be dragged, and the corners were marked in the wrong places. Now you see the whole photo with the corners on it, also on a phone held sideways. Brulion looks for the paper on every photo, also in the browser and when you import several at once. Once you choose **Keep page**, the thumbnail shows the straightened page.
- **The PDF is what the thumbnail shows** — a sheet photographed at an angle went into the PDF crooked, with the desk around it, and on Linux and macOS without the look you had chosen. Now each page is straightened and has its look, brightness and contrast, just as on its thumbnail. **Gray** and **B&W** now even out shadows and whiten the paper, which washes pictures out too: for a page with a photo, such as an ID card, choose **Color** or **Original**. The longer side of a page has at most 3508 pixels (300 dpi on A4), so scans of large photos have fewer pixels than before.
- **All pages of a scan** — photos imported together became pages in the order they finished loading, and the page you were working on was gone when you clicked a thumbnail or imported another photo. The browser edition saved only the first page, as a picture. Now the photos keep their order, no page disappears that way, and the browser downloads one PDF with all of them; it does not go into the notebook, so no note gets a link. Pages you have not saved are still lost, without a question, when you quit Brulion or when Android closes it while the camera is open.
- **Cleanup keeps what is used** — it offered pictures and notes that only a base, a drawing, a conflict copy or encrypted text names, or that only a canvas it could not read shows, for example one half synced or with conflict markers. Now these uses count: **Cleanup** names a file it cannot read and does not offer what its text mentions, and right before the move it looks again, so a file that got a link meanwhile stays. If a file cannot be read in full or encrypted text is locked, it warns that files on the list may be used there and asks before it moves them. It still offers pages that only a bookmark leads to, or that a base or a query merely lists, so read the list before you move anything.
- **Cleanup from the command line** — `brulion-cli cleanup list` shows what can go to the trash and which files could not be read, and `brulion-cli cleanup trash <path> --allow-destructive` moves one file from that list to the trash. Encrypted notes always count as locked there, so the list can also have files that only such a note uses. AI agents get both as tools of the MCP server, the second only when it was started with `--allow-destructive`.
- **Canvas page** — this guide described menus, keys and gestures that the canvas does not have. Now it says what there is.

**Extensions**
- **Extensions react to events** — what an extension registered with `brulion.on` never ran. In the desktop and Android apps it now runs when a note is saved or changed, a task changes its status, a day's note is made, you open the notebook or another view, a new day begins or the extension's timer ends; an extension you have switched on may thus start writing to your notes by itself. The reactions wait while Brulion is locked and do not run in **Restricted mode** or in the browser. If they write too much or ask the AI model too often within an hour, Brulion switches them off on this device and tells you; to let them run again, switch the extension off and back on in **Extensions**.
- **Extensions do not write over newer text** — while an extension waited for your answer or for the AI model, you or a sync could change a page, and `brulion.write` then put the extension's older text in its place. Now nothing is written: the extension gets an error with `stale:` and has to read the page again. A page deleted, renamed or encrypted meanwhile no longer comes back with its old text either.

**Habits**
- **Where a habit starts** — a habit without `start::` counted from the first day you ticked or skipped, and taking that back moved the start. Now it counts from the first day with any entry, also an open `[ ]` from your journal template or a number below the target, and taking a tick back in the **Habits** view no longer moves the start. Your numbers may change because of this: the completion rate then usually goes down, and a habit such as “every 2 days” can fall on other days. To count from another day, write its date under the habit's `habit::` line, for example `start:: 2026-12-01`; for a page with `habit:` in its properties, write `start: 2026-12-01` there, with one colon.
- **Pages as habits** — a page with `habit: every day` in its properties was missing from the **Habits** view, although this guide calls it a habit. Now it is there and works like any other habit. When you rename the page in the app, the habit takes the new name and keeps its days; if you have not ticked or changed anything in the **Habits** view since it appeared there, only the ticks in your notes that link to the page, such as `[[Running]]`, come along. A rename with `brulion-cli` or another program brings a new habit. If the view already has a habit of that name, no second one is added: the one that is there keeps its days and, if you have already ticked or changed anything in the view, its schedule too.
- **A habit deleted and added again** — it got a second entry in your notes, and what you later changed in the note did not reach the **Habits** view. Now **Add habit** changes the old lines to the schedule you choose and takes out their `start::`, and the habit follows the note again. Where that cannot be done, for example because of a comment there, the note stays as it is and the habit keeps your choice. A habit you added again in an older version stays as it is and does not follow the note.
- **Names of habits** — the **Habits** view shows a name without its tags and link brackets: “Running” instead of `Running #health`. The tags stay where only they tell two habits apart, and in your notes nothing changes.

**Writing and lists**
- **The Enter key** — in a code block Enter did nothing, and in the code of a list item or right after a typed `` ```js `` it started a new block. Now it starts a new line of the code (in a code block outside a list, Enter before the opening line or after the closing one still does nothing), and after an opening line Brulion also adds the closing one; outside a list it does so even if you go on in another block without Enter. In the row **Add a block…** Enter still adds a block, and Shift+Enter gives you a new line; outside a list Brulion adds no closing line there, so type it yourself. When you press Enter at the very start of a block, the cursor now stays with the text, below the new empty block.
- **Tasks you have just typed** — in a task typed as `TODO buy milk` or `[ ] buy milk`, Enter in the middle of the text split it a few letters after the cursor, and a pasted list landed there too; now both happen at the cursor. Ticking such a task outside a list only put a `[ ]` in front of it; now it is ticked and becomes a list item. An empty `- [ ]` without a space at its end, as some programs save it, became plain text when you typed into it; now it stays a task.
- **Lists in other programs** — when `9.` became `10.`, the sub-items, further paragraphs and code of that item could stay one space too far left, and other Markdown programs no longer saw them as part of it. Now they move with the number. A sub-item made with Tab in a list that is itself indented now also stands where those programs see a sub-item. For that Brulion may write the indentation of these lines anew; lists you do not edit stay as they are.

**Memory**
- **Memory on Linux** — Brulion could hold on to memory it no longer needed, even with its window hidden in the tray. Now it gives that memory back to the system, on NixOS too: after it has read the notebook at the start, when you open another one, and when the window goes to the tray; in that last case it also empties the caches of the web engine. On Linux, Windows and macOS alike it lets go of the spelling dictionaries at the same moments, and the next check loads them again. How much this saves in the whole app has not been measured yet.

## 0.54.0 — December 24, 2026

**Your text and data are not lost**
- **Flashcard schedules, favorites and saved queries** — they reached the disk only when the notebook was closed properly, so a restart could lose them. Every change is now written at once, also on Android.
- **Damaged files** — a file of habits, macros or extension approvals that was cut off or could not be read was taken for an empty one, and the next change wrote over it. Now Brulion says so and leaves the file as it is.
- **Changes from a sync or another program** — a block, a table cell, a property, a title or the Source view that was open could write its old text back over such a change. Now a field you typed nothing in writes nothing, and when you did type, neither text is dropped without a word.
- **Source mode** — when a note could not be saved, nothing said so, and the text was lost once you left the note. Now Brulion tells you, keeps the text in the editor, tries again by itself, and asks before you leave the note or quit. On macOS, Quit in the Dock and logging out still end the app without asking.
- **A note in its own window** — after you opened another notebook, that window could write into the note of the same name there. Now it saves what you typed and closes with its own notebook. If the text cannot be saved, the window stays, names its notebook, and saves the text once you open that notebook again; only unsaved text of an encrypted note is lost, and Brulion says so.
- **Vim keys and pasted lists** — text typed after `o`, `O` or `i` could disappear, and `dd` only emptied the block. Both work now, and a list pasted as plain text keeps its shape.
- **The first letters** — what you type right after opening the command palette is no longer erased, and Enter there runs the row you chose, not the one under a resting pointer. Ctrl+J puts the cursor into today's journal, so you can start typing.
- **A question before work is thrown away** — the drawing board, a new calendar event, the report of an AI answer and the writing assistant ask before they close with unsaved work. Comments and PDF notes keep their drafts while Brulion runs.
- **Children of a block** — in a note that mixes tabs and spaces, outdenting or moving a block could change which blocks are its children. The outline in the file is now the one you see; Brulion may write the indentation of the blocks involved anew for that.
- **Conflicts** — **Keep both** put the properties of the other version into the middle of the text; now the note has one set of properties and both texts. A new conflict copy is announced as it appears.
- **Replace all** — asks first, can be undone, and skips pages changed since the preview.

**Encrypted notes and app lock**
- **A PIN no longer locks you out** — after a restart, an app with a PIN showed an error instead of the lock screen. In the browser, loading the page again opened the notebook without the PIN; both are fixed.
- **One lock for all windows** — a note's own window and quick capture did not follow the lock. Now it holds in every window, and one unlock opens them all. What you were typing is saved after the unlock; only text in an encrypted note that was not saved yet is lost with the lock. While Brulion is locked, a script that controls the app gets no names or texts of your notes.
- **Damaged lock file** — when the file of the app lock is damaged, Brulion opens without a PIN, as before, but now it tells you, so that you can set a new PIN.
- **Android widgets** — they no longer show tasks and titles while Brulion is locked.
- **Encrypted notes lock on time** — an open encrypted note could stay on the screen after its time was over. Now it is saved and hidden after 5 minutes without use, or after the time you chose, also when the computer slept meanwhile. A time you set earlier stays; 1 minute can now be chosen too.

**Drawings, PDFs and attachments**
- **Damaged drawings** — a drawing file that could not be read opened as an empty page, and saving replaced it. Now Brulion names the file and the reason, leaves it alone and saves what you draw as a new drawing.
- **Drawings changed elsewhere** — saving replaced a drawing that had changed on another device or in another app while you had it open. Now Brulion says so and leaves the file alone: save yours under another name, and you have both.
- **Excalidraw notes** — the format **Excalidraw note** was offered, but saving in it always failed, and so did saving a drawing opened from an Excalidraw file. Now both are saved, and a drawing from an Excalidraw file goes back into that file with everything you did not change. A link to such a drawing, as Obsidian writes it, opens the drawing and no longer an empty board.
- **Importing from Excalidraw** — a second import of the same file no longer replaces the drawing you have edited since.
- **Cleanup and bases** — **Cleanup** no longer offers `.base` files as unused attachments.
- **Cleanup and other files** — it no longer offers canvases, the background picture of a canvas group, drawings, encrypted notes, favorites, files of plugins, your own extensions or the page of your theme either.
- **PDF pages** — upright pages are no longer squashed, and PDFs, drawings and other attachments open in their own viewers.

**Extensions**
- **Menu items that work** — **Check in habit** and **Log workout set** now write to your notes. The items that did nothing (such as “Make flashcard” and “Cloze”) are gone.
- **Settings and commands** — the settings of the built-in extensions take effect, commands that do not exist are no longer offered, and the command palette also has the commands of your own extensions once **Restricted mode** is off. **Run this version** switches the extension on, and in the desktop and Android apps `brulion.ai` answers through the provider of **Settings → AI**.
- **Extension API page** — this guide now says which parts of the API the app does not have yet.

**Gym, habits and flashcards**
- **One unit and rest time** — the Gym view ignored the unit and rest time of its settings; now both places set the same. Ticking a set no longer converts its weight.
- **Weights without a unit** — a line such as `60 5×5` is read in the gym's unit, a workout takes the rest time of its plan (`rest::`), and a progression step in kg or lb is converted correctly.
- **Two workouts in a day** — a set you logged always went into the first one, even when that was a run noted in one line. Now it goes into the workout that has or plans its exercise.
- **Times and decimals in plans** — a planned plank (`3×60 s`) turned into repetitions, and 61.25 kg into 61.3 kg. Now a plan keeps its times, distances and weights, and **Log workout set** asks for the time of a plank.
- **Habits in the journal** — a habit you tick in the app is now also a line in that day's journal note, and a check you change in the note shows in the **Habits** view. A day without a note gets one, made from the journal template. Checks in your notes that 0.53.0 did not count now count, so your completion rate may change; days ticked in older versions stay done. A day whose note is encrypted gets no line.
- **Habit schedules** — schedules such as `every 2 days` or `every month on the 15th` counted as daily. Now they are read as written, and one Brulion does not understand is marked as a problem. The completion rate counts from the habit's start, and extra check-offs do not lengthen a streak, so your numbers may change.
- **Flashcards** — the **Type answer** and **Folders as decks** switches can be clicked, and every `Q :: A` line of a block is shown as a card of its own.

**Tasks, search and writing**
- **Dependencies of tasks** — the Tasks view shows what a task waits for, and marks a missing task or a cycle; a click on `⛔` brings the other task into view. A task's details stay in the window, also in a split one, instead of opening below the whole list.
- **Graph** — the **Tags** switch adds tags and no longer missing pages.
- **Search, tags and calendar** — a wrong regular expression is reported instead of showing no results, a tag's page can show more than its first blocks, and changing the month also moves the selected day.
- **Spell checking** — a note with many unknown words no longer freezes the app, and a correction changes the word you clicked, not another copy of it.
- **Writing assistant** — the style buttons can be clicked, and the style, the language and your instruction all reach the model.
- **Agents** — `@` in a message of a project's thread offers the project's files and folders.
- **Agents' answers** — on a busy computer an answer or your question could go missing in a thread, stop halfway or stand there twice. Now each is there once. What an agent wrote before you stopped it is kept too, and so is a message still waiting when you stop the agent, choose another one or quit Brulion. The cursor stays in the field after the first message of a thread, so you can write the next one at once.

**Android and small screens**
- **Typing and touch** — the bar above the keyboard follows the field you edit, Enter on a phone starts a new line in chats, small buttons are easier to hit, and **All pages** has a **Select** button.
- **Leaving with Home** — what you had typed into a field of a note without leaving it was lost when Android later ended the app. Now it is saved as you leave, and the field stays open, so you can go on typing.
- **Reminders** — the settings show whether Android's battery optimisation may delay them, with a button to change it.
- **Font and display size** — changing them in Android with Brulion open put the page under the status bar, lost the text being typed and made Back close the app instead of an open window. This no longer happens. The first tap or click on a table cell now opens it, also on a computer.
- **Font size and zoom** — some starts ignored the font size set in Android, and the **UI & editor zoom** set in Brulion was gone once the keyboard came up. Now the two are multiplied, so if you use both, text may be larger than before. **Reset look** also ends the zoom at once.
- **A rare hang** — Brulion could stop responding while Android made its window anew. This cause is gone.

**Windows, menus and pasting**
- **Menus on right-click** — tabs, links, search results, calendar events and agent threads have one, also with a long press or the menu key.
- **Formatted text** — text copied from a web page or a document is pasted as Markdown; Ctrl+Shift+V pastes it as plain text.
- **Focus and small windows** — after a menu or dialog closes, the keyboard focus returns to where it was, and menus stay inside the window. Focus mode (F8) no longer squeezes the text into a narrow strip, and the **Source mode** setting works.
- **Start and shortcuts** — the window opens in your theme without a flash, the tray menu is in your language from the start, and on Windows browser shortcuts such as F5 no longer reload Brulion.
- **macOS 13.3 or later** — the interface needs a newer web engine than older macOS versions have, so the stated minimum has been raised from macOS 11.
- **Dashes and quotes on a Mac** — while you typed, macOS turned `--` into a long dash and straight quotes into curly ones, which broke a CSS snippet, a query or an agent's command. Now they stay as you type them; Brulion's own replacement of `--` in notes works as before.

## 0.53.0 — December 20, 2026

**Unified Agents Workspace & Mobile UX**
- **Single-sidebar Agents workspace (`web`)** — unified Code and Agents into a single **Projects / Devices / Notes** sidebar with a 3 px coral active indicator (`DESIGN.md`), 2-line thread title clamping, and a compact single-row bottom utility footer (`Agents · Devices · Usage · ⚡`), retiring the duplicate-sidebar split and legacy manual ACP Agents tab (discovery and configuration stay in `AcpAgentsManagerModal`).
- **Central thread canvas, right dock & terminal polish (`web`)** — paired the unified thread canvas (live ACP plan checklist, inline permission approvals with raw JSON and invisible-character markers, collapsible tool calls with inline diffs, and streaming `AgentMarkdown` GFM rendering with clickable `path/to/file.rs:42` links) with a right tabbed **Changes | Files | History** workspace dock, a bottom PTY terminal dock (fixing `cursorCol`, auto-focus, scrollback, and modal focus/Escape handling), offline cache status badges on `RemoteThreadCanvas`, full Nocny 2 / Papier 2 token hygiene, and mobile (`412×915`) polish hiding the redundant bottom `mobile-pill` in Agents mode.

**Tailscale/ACP-Only Live AI Chat & Thread Sync**
- **Vault sync exclusion & collision-free IDs (`brulion-sync`, `brulion-app-shell`)** — excluded `.brulion/chats/` from regular vault sync (`Nextcloud/WebDAV`, Folder sync, Syncthing `.stignore`, GitHub) per `docs/DECISIONS.md`; replaced sequential thread/message counters with UTC-ms + monotonic counter + 8-byte `brulion_crypto::system_random` IDs so restarts and independent devices never collide; and moved matching legacy `AI/*.md` files to `.trash/` when deleting legacy `ai-note-*` threads.
- **Relayed transcripts, remote management & offline cache (`brulion-acp`, `brulion-ipc`, `brulion-cli-serve`, `src-tauri`, `web`)** — added relayed `GET /acp/v1/chats/page?device=<id>` (with strict raw and JSON-escaped byte-size bounds), `POST /acp/v1/chats/delete` and `POST /acp/v1/chats/rename` (plus `acp_remote_thread_delete` and `acp_remote_thread_rename`), stabilized canonical `AI/thread--<tid>.md` paths across live/stopped transitions, resumed stopped ACP threads in `host_chat_send`, stopped linked live ACP sessions on thread deletion, forwarded `_meta["brulion/code"]` and `_meta["brulion/notes"]`, and added a bounded atomic (`0o600`) device-local offline cache (`remote-threads-cache.json`) cleared on device unpair.

**Rich Markdown & Safe `file://` Links in Agent Chat**
- **Shared chat Markdown renderer & safe `file://` resolution (`web`)** — replaced duplicated chat mini-parsers in `AgentsView`, `RemoteThreadCanvas`, and `ChatSidePane` with a shared `ChatMarkdownBody` GFM renderer (aligned tables, blockquotes, nested lists, task lists `- [ ]` / `- [x]`, headings, `---` dividers, reference link definitions, CRLF, `~~~` fences, and streaming unclosed code blocks) and parsed inline-formatted Markdown link labels with safe `file://` resolution (opening project `#L10` / `#L10-L20` links in the Files dock and vault notes in Brulion while keeping directories and out-of-vault paths non-clickable and never emitting `<a href="file://...">`).

**Offline-First YouTube Embeds & Categorized `/` Slash Menu**
- **Offline-first YouTube embeds (`brulion-markdown`, `brulion-app-editor`, `brulion-io`, `brulion-app-shell`, `brulion-cli`, `web`)** — added a bounded, linear-time `youtubeembed` parser (`#![forbid(unsafe_code)]`) supporting Obsidian `![](url)` / `![[url|caption]]`, Logseq `{{video url}}`, and official `<iframe>` snippets (validating 11-char IDs, timestamps, playlists, and Shorts while rejecting untrusted hosts and malformed markup); rendered zero-network `YouTubeEmbedCard` previews with opt-in sandboxed `youtube-nocookie.com` playback, static HTML `<figure class="youtube-embed">` export, RPC `RichYouTubeEmbedBlock`, and `youtubeEmbeds` in `brulion-cli page read --rich-blocks` and MCP `brulion_page_read`.
- **Categorized `/` slash menu & `/youtube` / `/x` pickers (`web`)** — removed the 14-item `/` autocomplete truncation, grouped commands into 6 sticky-header categories with 85 EN/PL/DE translations, added native Brulion note actions (callouts `[!TIP]` / `[!WARNING]` / `[!NOTE]-`, quote `>`, note/block embeds `![[]]` / `(())`, formula tables `=sum(above)`, inline calc `` `= expr` ``, `query`, Kanban `view:board`, `base`, LaTeX `math`, due/reminder/alarm shortcuts `📅 ` / `⏰ ` / `⏰! `, `habit::`, `#workout`, flashcards `::`, Cloze `{{c1::}}`, text highlight, footnote `^[]`, comment `%%%%`, property `key::`, macro `{{}}`, inline `AES-256` encryption, and `TemplatePickerModal`), and added inline `/youtube` and `/x` insertion panels in both `BlockItem` and `BlockOutliner`.

**Nested Folder Tree & Mobile Navigation**
- **Recursive indented folder tree & single-tap mobile toggle (`web`)** — replaced the flat folder list in both the desktop sidebar (`PageTree`) and mobile drawer (`MobileChrome`) with a shared recursive folder tree (`folderTree.ts`) featuring vertical guide lines (`--brulion-tree-guide`), open/closed folder icons, short leaf folder names, recursive subtree page totals, auto-expanding target folders on page/subfolder creation, and full-tree Collapse All / Expand All; fixed the mobile double-tap folder collapse bug so every tap toggles on the first touch, kept user folders collapsed by default on phones unless they contain the active page, fixed default Journals collapse for the Rust backend (`systemKind === 'journals'`), guarded hover styles behind `@media (hover: hover)`, and prevented a duplicate Journal entry in the mobile drawer when the bottom pill is hidden in Agents mode.

## 0.52.0 — December 20, 2026

**Images & Offline-First X Post Embeds**
- **Copy, share & desktop image insertion (`web`, `src-tauri`, `brulion-android`)** — added clipboard copy and native sharing for notebook images across desktop, Android, and web (closing a `brulion-android` vault-jail bypass in image clipboard/share permissions and bounding PNG decode memory); restored desktop image insertion via the native file picker, `/image` slash menu, clipboard paste, and drag-and-drop.
- **Offline-first X post embeds (`brulion-markdown`, `web`, `src-tauri`)** — renders standalone X/Twitter post URLs as offline-first cached embed cards with an opt-in live widget, strict domain/sandbox gating, and consistent embed parity across reading and editor modes.

**Sync Conflicts UX & Reliability**
- **Conflicts placement & immediate clearing (`web`, `brulion-app-shell`, `src-tauri`)** — placed the sync conflicts indicator directly beside the sync control and cleared resolved sync conflicts immediately from the main window and sidebar without requiring a reload.
- **PTY reader drain race & ACP fixes (`src-tauri`, `web`)** — fixed `PtySessionHandle` in `src-tauri/src/code_pty.rs` so `info()` and `snapshot()` wait for both `stdout` and `stderr` pipe reader threads to drain to EOF before reporting `running = false` and `exit_code` (preserving trailing output on rapid command exits), and fixed ACP thread rollback isolation and X-embed gating regressions.

**AI-Agent Control: 200-Command CLI, Live IPC & Windows Named Pipes**
- **`brulion-cli` 200 commands, semantic search & TLS (`brulion-cli`, `brulion-semantic`)** — expanded `brulion-cli` and MCP to 200 commands with `page read --rich-blocks` (including X embeds), local hybrid `search --semantic` (`local-ngram-tfidf-v1`), and full CRUD for comments, trash, conflicts, templates, config, and extension toggles; wired real `rustls` TLS into `mcp serve` and `acp serve`, added `app hooks serve`, automatic MCP vault refresh, and shell-state AI fallback.
- **Live IPC parity, Command Palette & Windows named pipes (`src-tauri`, `web`)** — implemented 13 previously stubbed IPC control methods, navigate/settings parity, and a real Remote MCP supervisor; exposed 55 Command Palette actions, ACP thread orchestration, and vault image actions via live IPC; and added a safe Windows named-pipe remote-control server (`WindowsPipeControl`) verified by Windows CI integration tests.

**Security Hardening, QA & Release Engineering**
- **Threat model, BiDi warnings & parser hardening (`docs`, `rust`, `web`)** — added `docs/THREAT_MODEL.md` and explicit no-stub engineering standards, surfaced bidirectional and invisible-character safety warnings in ACP UI, added a static recursion audit, parser limit-ladder tests, `scripts/devloop.sh`, stricter workspace lints (`clippy.toml`), dependency allowlists, and unwrap hardening.
- **Hover/popover QA & release notes (`tests`, `scripts`, `.github`)** — expanded Desktop and Mobile QA sweeps to cover hover controls, dropdowns, popovers, and context menus; closed unit-test coverage gaps and de-flaked wall-clock tests across plugins, web, and Tauri; and standardized concise English-only GitHub Release notes.

## 0.51.0 — December 19, 2026

**ACP-First T3Code & Notes Control Plane**
- **Two-mode Agents workspace & custom ACP agents (`web`, `src-tauri`, `brulion-app-shell`)** — rebuilt Agents around BYOS ACP coding agents (**Claude Code, Codex, OpenCode, Antigravity, Gemini CLI**, and user-defined custom ACP agents via `acp_agents_manage` and `AcpAgentsManagerModal`) with two modes: **T3Code** (code projects, isolated per-thread `git worktree` with base-branch selection, or Scratch folders — strictly isolated from vault Notes MCP by default) and **Notes** (attaching `brulion-cli mcp --vault` only when Notes access is enabled); removed direct API model / "Configure AI" prompts from Agents, added live ACP session options (`AgentsAcpOptionsBar` / `acp_session_set_option`) and queue/steer controls (`AgentsQueueBar` / `acp_session_queue`, `acp_session_resume_queue`), and added 57 EN/PL/DE i18n keys.
- **Auto-start orchestrator, live Notes toggle & agent delegation (`src-tauri`, `brulion-app-shell`, `web`)** — added `acp_thread_send` auto-orchestration (automatically picking, spawning, or resuming ACP sessions per thread without manual session start, provisioning `git worktree` / Scratch directories, queuing/steering active turns, and passing one-shot handoff context on agent or permission changes); added `acp_thread_set_notes_access` to toggle vault Notes MCP access mid-thread including inside code-project threads (restarting idle sessions with conversation handoff); added `acp_thread_delegate` (`/delegate` command and `AcpDelegateModal`) to spawn linked child threads delegated to another ACP agent in the same or a new `git worktree`; and extended `AgentThread`, `AgentsSendParams`, `AgentsRecordTurnParams`, and 3-way thread sync with backward-compatible `notesAccess`, `acpAgentId`, `acpSessionId`, `worktreePath`, `branch`, `envMode`, `targetDeviceId`, `parentThreadId`, `forkFromMessageId`, and `branchLabel` metadata.

**NixOS Linux Autostart & Packaging**
- **NixOS wrapper resolution & autostart self-healing (`src-tauri`, `nix`)** — unwrapped Nix `makeWrapper` / `wrapGAppsHook3` `.brulion-wrapped` executables to stable Nix profile wrappers (falling back to unwrapped sibling `bin/brulion` under `nix run`) when enabling **Start at login**, added `X-KDE-autostart-phase=2`, and self-healed existing stale `~/.config/autostart/io.github.januszbit.brulion.desktop` entries on startup (preserving disabled entries, declarative Home Manager symlinks, and custom non-Nix launchers); added `git` and `python3` to `nix/packages/tauri.nix` `nativeCheckInputs` and invoked `python3` directly in ACP unit tests so `nix build .#brulion` and NixOS VM tests pass cleanly inside the sandbox; and stabilized `MediaSemanticUi.test.tsx` against async status badge hydration races.

## 0.50.4 — December 18, 2026

**Desktop, Mobile, Tablet & Android UI/UX Fixes**
- **Drawing Board, PDF Viewer, Modals & Vim (`web`, `brulion-app-shell`, `src-tauri`)** — fixed SVG Drawing Board opacity scale (`0..1` ↔ `5..100` integer contract, eliminating invisible `opacity="0.05"` exports) and collapsed the drawing style panel by default on phones; portaled modals into `document.body` and suppressed WebKitGTK native overlay scrollbars bleeding across open dialogs; synchronized `settings.vimMode` with live `vimModeEnabled` across bootstrap/updates/toggles and kept `.shell-statusbar` single-line in `VIM -- INSERT --`; added `ResizeObserver` PDF stage fitting (eliminating left-edge clipping on desktop and phone), a 268 px sidebar for all three tabs, and non-wrapping `/ totalPages`; and wired interactive native Luau VM prompts (`brulion.choose`/`ask`/`form` + chained questions) and LCS approval diffs.
- **Responsive Layout, Contrast, Localization & Overlays (`web`, `brulion-app-shell`)** — widened the tablet navigation rail to 90 px with 2-line centered labels and collapsed it on Settings, Agents, and Projects with a back bar; fixed vertical split-pane bar wrapping, 108 px framed margin gutter, Papier 2 field/button contrast in Integrations/Import & Export/Publish, `SettingsShortcutsSection` search icon alignment, full EN/PL/DE localization of all 19 importers, 13 exporters, and built-in extension settings (`silownia`, `nawyki`, `fiszki`, `asystent`), `AppLockModal` button gating, `ScanView` translucent polygon fill and stylesheet, `QuickCapture`, `TrayCalendarPopup`, `CalendarDayView`, `VaultSwitcher`, `LogsView`, `RemotePublishPanel`, `SlashMenu`/`BlockMenu` upward edge-flip, `AndroidShareSheet` scrollTop guard, Polish notification plurals, image embed/lightbox polish, and automated Desktop + Mobile QA sweeps.

**Native Android & Mobile Platform**
- **Alarms, Quick Add, Widgets, AI & Back (`brulion-android`, `web`)** — wrapped `AlarmActivity` in a `ScrollView` and deferred alarm dismissal until keyguard unlock succeeds; upgraded `QuickAddActivity` and home-screen widget touch targets (`>= 44–48dp`), vector icons, and TalkBack accessibility; kept widget inbox entries until saved and preserved alarms/widgets across the Docs vault; kept `AgentService` running for remote runs with a working Stop action; exposed AI model selection and the connect-to-computer flow on Android; forwarded reminder settings and CalDAV event alarms to the native scheduler and surfaced missed late reminders without repeating; enforced `uriPolicy` on live `brulion://` links, scoped share-in assets, avoided `getUserMedia` in Android `ScanView` in favor of photo import, and hid unpermitted microphone/camera controls; synced English default resources with the in-app language; fixed mobile keyboard toolbar reminder/list/image buttons; and closed in-view panels on Android Back across Bases, Search, Tasks, Agents, and PDF viewer.

**Editor, AI, Code Mode, Reminders, Sync & Browser WASM**
- **Editor, AI, Code Mode & Browser WASM (`web`, `src-tauri`, `brulion-app-shell`)** — merged concurrent external edits into Source-mode drafts on autosave; prevented `page.create`, `page.extract`, Quick Capture, `brulion://new`, and voice transcripts from overwriting existing or case-twin notes; hydrated `aiConfig` on startup, wired local GGUF `llama-server` lifecycle and `WritingDialog`, kept partial AI answers on failed streams, and persisted failed AI/ACP turns; stopped CodeView shortcuts from hijacking live PTY keys and fixed literal git pathspecs & CRLF/`--`/`++` hunk staging; rendered notebook pictures in the browser WASM edition from `blob:` URLs and re-checked local notes before browser WebDAV writes/deletes; located tasks fresh on reminder notification Done/Snooze; read desktop CalDAV reminders from backend `state_dir` and preserved exact instants on DST repeated-hour alarms; accepted `"cancel"` in the desktop deletion guard; and stabilized Graph settings, calendar range, attachment list, and PDF/web navigation history.
- **Security & Data Integrity (`rust`, `src-tauri`)** — bound saved WebDAV/Nextcloud, Syncthing, Git, CalDAV, and remote Publish secrets to target kind and server origin; swept stale Secret Drop files after crashed runs and explicitly unlocked `OsSecretFs` `flock` on unlock and `Drop`; purged local page history when encrypting an inline selection; kept non-UTF-8 and unreadable notes intact across note writes, page properties, drawing saves, global replace, reminders, Gym, and automation (preserving EOL/BOM with CAS retries); persisted `protect_salt` and partial publish/unpublish manifests; and gave `brulion-cli` a default HTTP driver for remote publish and cloud import.

## 0.50.3 — December 17, 2026

**AI Agents & Remote Threads (T3 Code Redesign)**
- **T3 Code desktop & light/dark hierarchy (`AgentsView`, `agentsUnified`, `ChatRichCards`)** — replaced stacked chat tabs and always-visible automation strips with a single 48 px header (inline double-click thread rename and ghost `Code`/`Changes`/`Terminal` panel toggles); rebuilt the sidebar with distinct surface contrast, live thread search, collapsible **Projects → Devices → Notes** folders, neutral active selection without coral striping, hover-revealed rename/delete actions with clean ellipsis, and a slim 2-tier utility footer; added a centered Draft Hero directly above the elevated `rounded-2xl` floating composer (upward model/ACP agent picker, mode selector, circular `↑`/`■` send/stop button, and quiet `BranchToolbar`); moved the scrollbar flush to the viewport edge around the 736 px reading column; and refined user bubbles, semantic list indentation, collapsible single-line `WorkLog`/thinking disclosures, and the Plan + Approval card.
- **Remote threads & mobile polish (`RemoteThreadCanvas`)** — aligned `RemoteThreadCanvas` 1:1 with T3 Code visuals and behavior (single desktop header without stacking, centered timeline, quiet activity rows, floating composer, `DiffPanel`-style changes drawer, and flush remote PTY dock) and collapsed the `412×915` phone Agents chrome from five rows to one 46 px top bar with a slide-over thread/utility drawer and single-row composer footer.

**Tailscale ACP Pairing**
- **Codeless tailnet pairing & HTTP scheme (`brulion-cli`, `src-tauri`)** — wired `LocalApiWhois` and `TailnetTrust` into `brulion-cli acp serve` for `--tailscale` and `--tailscale-serve` (honoring `--no-tailnet-trust` and `--tailnet-user` and defaulting `--tailscale-serve` `public_url` to `https://{dns}`); fixed Tailscale host sharing URLs, pairing URIs, QR codes, and `.brulion/config.json` offers to emit plain `http://` over WireGuard; persisted `AcpSharePanel` Tailscale/Trust settings via `acp_share_configure` with live restart on toggle while running and one-click restart on port edits; and added an explicit **Check Tailscale** opt-in probe for fresh profiles while keeping non-probing privacy defaults intact.

## 0.50.2 — December 16, 2026

**License**
- **Relicensed to MIT** — switched Brulion's license across the repository, manifests, and source headers from AGPL-3.0-or-later to MIT.

**Security, Encryption & Privacy Hardening**
- **Encrypted notes & App Lock** — scrubbed every decrypted copy across active, split, stacked, outline, block, backlink, stats, comment, history, QR, and inline state on lock and vault lock (`scrubLockedNotes`); purged plaintext history and comment quotes when encrypting a note; blocked vault automation rules and `page.merge` from modifying `.mdenc` notes and made `AddTag` atomic; refused to destroy non-UTF-8 files in `encryption.encryptNote`; disabled Windows WebView2 autofill plaintext leaks; measured App Lock wrong-PIN throttling on a monotonic clock; and redacted automation `key` parameters and captured text from deep-link logs.
- **Web, MCP, ACP & Publish security** — removed `dangerouslySetInnerHTML` from chat SVG previews and pairing QR codes while stripping SVG processing instructions, comments, and CDATA; enforced Origin, `POST /mcp`, `Content-Type: application/json`, and App Lock checks on the Desktop MCP HTTP server; enforced fail-closed ACP device scopes across streams, turns, and projects; capped in-flight HTTP and loopback control buffers and webhook request deadlines; replaced Windows `cmd /C start` project opening with `tauri_plugin_opener::open_path`; prevented folder publishing from writing or deleting through symlinks below the target root; and bounded parser depth, allocation, and backtracking across `brulion-qtjson`, `brulion-pdfoutline`, `brulion-diagram`, `brulion-vim`, `brulion-periodic`, `brulion-qxml`, and `brulion-dates`.

**Sync, CalDAV, Android & Reliability**
- **Sync & CalDAV** — fixed the deletion guard's `Allow` action to delete only the approved list; implemented real Nextcloud WebDAV sync in `brulion-cli acp serve --nextcloud`; handled CalDAV 507-truncated listings, 50-round sync caps, `calendar-multiget` GET fallbacks, empty-calendar confirmation holds, autumn DST repeat-hour event alarms, and case-insensitive `MAILTO:` normalization; added stale file cleanup on folder publishing and WebDAV partial-manifest preservation on fatal errors; added Forgejo/Gitea tree paging and Todoist per-listing page budgets; and kept keychain sentinels intact when the keychain is unreadable.
- **Android, Editor, Plugins & Web UI** — fixed Android background automation to read keys and `uriPolicy` from Tauri's app config directory; protected Android SAF folder sync against 2-second mtime size divergence, missed deletions, and concurrent local edits; preserved CRLF line endings, UTF-8 char boundaries, grapheme clusters, and IME composition across editor, AI writing, `asystent`, `fiszki`, `silownia`, `calc`, `chart`, `dataview`, `luau`, `ipcDomInput`, and Web Clipper; and fixed stale-response and navigation-history races across `appStore`, `PdfViewer`, `DrawingBoard`, `GymView`, `GraphView`, `CanvasView`, `HabitsView`, `CalendarEventDialog`, `SearchView`, `Backups`, and `CodeView`.

**Autonomous Tests & CI**
- **Cross-stack test expansion** — added substantive unit, property/fuzz, integration, and E2E suites across Rust crates (`brulion-qurl`, `brulion-qtjson`, `brulion-qxml`, `brulion-publish`, `brulion-pdfoutline`, `brulion-rpc-tsgen`, `brulion-app-chats`, `brulion-app-sync`, `brulion-app-workspace-ops`, `brulion-caldav`, `brulion-cli-serve`, `brulion-secretdrop`, `brulion-webhook`, `brulion-host`), built-in WASM plugins (`fiszki`, `nawyki`, `asystent`, `silownia`), `src-wasm`, `src-tauri`, Android Kotlin JVM helpers, Web views/shell, Web Clipper hostile-page & packaged Chrome E2E, NixOS KVM VM tests (`web-vm` & `acp-vm`), Syncthing encrypted-note conflicts, real Apache WebDAV publishing, and encrypted-notes WASM + desktop E2E.

## 0.50.1 — December 16, 2026

**Android Cold-Start Performance**
- **Backend shell fast path (`brulion-app-shell`)** — eliminated synchronous compilation of the four built-in WASM plugins during `extensions.list`, capped `journal.list` file reads to the requested limit instead of scanning the entire journal history, and cached extension overlay scans during `app.bootstrap`.
- **Native Android & Tauri startup (`src-tauri`)** — moved `BrulionAndroidPlugin.load` Binder calls (`ReminderNotifier.ensureChannels`, default launcher shortcuts, and tapped notification cancellation) onto the background worker thread via `OffMainThread`, allowed vault and gym photo asset scopes before gate opening, and opened `StartupGate` immediately in `finish_setup` while deferring webhooks, MCP/Chat Hooks auto-start, and the device publisher onto a background startup thread.
- **Two-phase frontend bootstrap & lazy views (`web`)** — split `useAppStore.bootstrap()` into 7 critical first-paint RPCs (`app.bootstrap`, `tree.list`, `journal.list`, `tabs.state`, `settings.get`, `lock.status`, `layout.get`) plus asynchronous Phase 2 hydration with stale-response guards across vault switches and concurrent view loaders; code-split `TasksView`, `SearchView`, `AllPagesView`, `TagsView`, `CommandPalette`, and `ChatSidePane` via `lazyWithPreload` (shrinking the entry JS bundle from 1 284 kB to 1 145 kB); staggered idle chunk preloads and deferred Android shortcut/widget sync past initial paint.

**Mobile Journal & Image Viewer Fixes**
- **Fullscreen image lightbox zoom, pan & pinch** — rebuilt `ImageLightbox` with bounded `translate3d + scale` transforms so zoomed images stay within bounds without clipping at the top/left or covering the toolbar; added pinch-to-zoom, cursor-centred wheel zoom, double-tap/double-click zoom toggle, drag panning, percentage click-to-reset, and `+`/`-`/`0` keyboard shortcuts; wired both Journal and Attachments to open the shared fullscreen viewer.
- **Mobile Journal horizontal overflow** — constrained `.ofm-embed` containers, images with explicit widths (such as `![[photo.png|800]]`), mobile resize handles, and long URLs or inline code spans (`overflow-wrap: anywhere`) inside `.note-canvas--mobile` and the phone scroll sheet so day headings and dividers no longer shift off screen.

## 0.50.0 — December 15, 2026

**Cross-Device Agents & Code Mode**
- **Phone-published threads back to desktop** — mobile Brulion publishes its local threads (`POST /devices/publish`) and answers relayed requests (`GET /devices/inbox?wait=`) so paired desktop computers list, follow, and steer phone threads live, while timed-out `504` requests are cleared from the inbox cleanly.
- **Live interactive remote PTY terminal** — remote Code projects open an interactive PTY terminal inside `RemoteThreadCanvas` on both desktop and mobile (ordered UTF-8 input, resize, stop, automatic reconnect, mobile quick-keys, zero-`unsafe` `StdPtyFactory` in `brulion-cli acp serve`, and automatic host cleanup when leaving).
- **Image attachments in remote threads** — remote thread composers attach PNG, JPEG, WebP, and GIF images (via picker, paste, or drag-and-drop; triple-validated by byte signature, extension, and size cap with localized `en`/`pl`/`de` refusals), send them over `POST /acp/v1/chats/send` to ACP agents, and render them in the remote transcript via strictly scoped `GET chats/picture`.
- **Code mode reliability** — preserved local PTY terminal keystroke order via per-session FIFO queues and a non-blocking backend writer thread, routed project thread composer prompts to linked live ACP sessions, reloaded the Changes panel git status on open and after agent turns, made `brulion-cli app chat start --project` create a live Agents thread, and reported focused editor `selection` offsets in `brulion-cli app`.

**Obsidian Compatibility, Bases & Block Comments**
- **Advanced Canvas portals and Bases map view** — rendered Obsidian Advanced Canvas portals and Bases map views natively.
- **Touch range selection and batched writes in Bases** — added long-press/drag touch range selection with corner handles, a floating Copy / Paste / Clear bar (`en`/`pl`/`de`), single-RPC multi-cell writes (`bases.saveCells`) wired to embedded hosts, and full Bases keyboard-grid documentation in the guides, shortcuts list, and `DESIGN.md`.
- **Block comments polish** — enabled commenting on a block from Reading mode selection and from the block menu (creating a `` `^id` `` only on submit), scrolling to and highlighting the target block when clicking a thread's block badge, and added a guide section in English, Polish, and German.

**Search, Gym, Flashcards, Browser WASM & Performance**
- **Attachment full-text search** — restored searching text inside PDF, DOCX, PPTX, ODT, and EPUB attachments.
- **Offline Gym photos and full cross-platform catalog** — cached `free-exercise-db` photos on device for offline workouts (with a Settings cache-clear action) and exposed the full 879-exercise catalog through `gym.exercises` in `brulion-app-shell` across desktop, Android, and browser WASM.
- **Flashcards compatibility** — added `tracked_files.json` FSRS state compatibility and picture occlusion card support.
- **Worker-thread startup, quarantined WASM snapshots & localization** — opened notebooks on background worker threads in `brulion-app-shell` (L1), added listing, download, restore, and deletion of quarantined snapshots in Browser WASM Backups, unified German `"Lernkarten"` and built-in extension naming, shared the inline token regex factory between `InlineMarkdown` and `clickCaretOffset`, and added dynamic Tauri command/event documentation contract checks and `--remap-path-prefix` guidance for user WASM plugins.

## 0.49.0 — December 15, 2026

**Performance, Device State & Privacy**
- **Faster cold start and persistent index cache** — notebooks open beside the WebView from a persistent `index-cache.bin` (parsing only changed notes), with lazy dictionaries, lazy browser parity and CSS chunks, incremental vault word counts, and path-by-path external file watching.
- **Unified private device state and privacy defaults** — desktop app and `brulion-cli` share one owner-only device state folder (`<app data>/vaults/<id>`) with matching timezone-aware cache identity and seamless migration from legacy `.brulion/state`; Android moves device state out of synced folders into private app storage and excludes `vaults`, `.brulion-keystore`, and `models` from Android Auto Backup and device-to-device transfer; fresh profiles default `webPicturesShown` to off (including in extension views).

**Features & Views**
- **Cross-device agents and Code mode** — live cross-device agent thread visibility, streaming, and remote steering, synced `.brulion/chats/` threads, loopback grant serving on Windows, isolated Tailscale probing, and IPC-isolated in-app `previewUrl` windows in Code mode.
- **Bases keyboard grid, touch drag-and-drop, block comments & Gym media** — full keyboard navigation, range selection, TSV copy/paste, Delete, and one-step Undo in Bases tables; Pointer Events touch drag-and-drop in Bases and Calendar; block comments with block badges, single-write saves, and backup/GitHub/WebDAV sync; exercise photos and demonstration videos in Gym catalog and active workouts.
- **Flashcards, Todoist & German parity** — cloze rendering in plain blocks, headings, callout titles, footnote definitions, reading view, and page outline with PageRank ease weighting via `brulion.links`; Todoist import of completed tasks, archived projects, and task comments with localized `brulion-tr` warnings wired live in every host; full German support in queries, dates, priorities, habits, Web Clipper, and store texts.

**Reliability, Sync & Packaging**
- **Conflict resolution and safe saves** — `ConflictResolver` wired into `brulion-app-shell` for drawings, canvases, Markdown, `.brulion/comments/`, `.brulion/config.json`, and `.brulion/chats/*.json` (with deterministic primary thread selection); whole-note compare-and-swap guards (`page.write`, AI Apply, Android share), Canvas background-reload protection, React error boundaries, media playback safety gates (`.webm` video embeds and WebKitGTK plugin checks), and editor fixes (click-to-caret placement, SlashMenu clicks, split-block keystroke buffer, append-row autocomplete & `Alt+Enter`, input rules timing).
- **Browser WASM, dictionaries & F-Droid** — browser WASM protects unread/damaged snapshots, enforces single-tab ownership, fixes WebDAV sync, versions WASM assets by build ID, and shows a localized save-failure notice with Retry and JSON export; desktop packages bundle `en_US`, `pl_PL`, and `de_DE` Hunspell dictionaries (reloading personal dictionaries live); restored Brulion's F-Droid repository on GitHub Pages with per-ABI Android `versionCode`s (`arm64-v8a` + `armeabi-v7a`), Google Play build hardening, and reproducible built-in `.wasm` plugins.

## 0.48.0 — December 13, 2026

**Capture, reminders & tasks**
- **Quick capture reads dates and keeps every keystroke** — a captured line with a date becomes a task: "jutro o 18" gets a reminder (⏰), "w piątek" a due date (📅), through the shell's new `journal.capture` RPC (the parser `brulion-cli capture` uses), and the toast says what the line became; keys typed while the Quick Capture window opens are kept, and the window hides instead of closing, so every later capture shows at once; `Ctrl+N` → title → `Enter` keeps the caret and the words typed after the rename.
- **The journal's missed-reminders banner works** — Done completes the real task, Snooze moves the real line by the configured snooze length, each item opens its note, and Dismiss persists (new `reminders.dismissMissed` RPC); `- ⏰` bullets under done tasks no longer show, recurring reminders show their latest missed occurrence, and alarms come first.
- **Tasks, calendar & Android reminders** — editing a task keeps CRLF, inline code and the `⏰!` alarm flag, and a time-only reminder anchors to the task's date; the Tasks reminder popover gets date, time, alarm and Save, and "+1 h" crosses midnight; the calendar's day view ticks off the right task; Android reminders keep stable keys, and the Android app no longer crashes at start-up.

**Backups, core & CLI**
- **Backups and settings** — backups no longer hold every earlier backup (`.brulion-backups` is ignored, and a custom backup folder leaves this notebook's archives out); a notebook opened again keeps its device settings.
- **Core and CLI fixes** — renames and moves never rewrite non-UTF-8 notes with U+FFFD, and reads never follow symlinks out of the notebook; `remind list` uses local time, "w pon. o 9" keeps its time and "o 24:00" is understood, while street names and version numbers are no longer read as dates; money no longer loses a grosz on half-grosz amounts; fixed `in:journals`/`in:pages` search, re-import of `İ`/`ẞ` extensions, long Polish and CJK titles, and `task depend` on a task waiting for itself.

**Nocny 2 polish**
- **Chips, states and views** — task chips draw Lucide icons and dates in the interface's words instead of the note's emoji (also in reading mode and search results), with chips for 🔁 rules and ✅/❌ dates; task states in words ("In progress", "Cancelled", "Waiting") and priorities as arrows; an even 3×2 Inspector tab grid with "+N more"; dots in narrow calendar month cells and "+N more" on one line; switches in Settings; toasts marked with an icon; calculations in ink; the rail's icons in the command palette; the code block's Copy, accessible names and quotation marks in Polish and German.

## 0.47.0 — December 13, 2026

**Agents, AI Chat & Obsidian/Logseq Parity**
- **First-class Antigravity ACP/IDE support, live AI Chat & ACP streaming** — added built-in **Antigravity** (`agy acp` binary probing, `agy login` auth hint) as an ACP coding agent and **Open in IDE** (`agy --goto`) target across desktop, CLI, and Code Mode; renamed the Tauri v2 ACP event to `brulion://acp-event`, added shell-quote-aware command splitting, fallback polling, formatted approval cards with collapsible raw JSON, and collapsible completed tool calls with Edit diff previews; fixed desktop AI Chat streaming and Ollama/OpenAI SSE tool-calling (removing the duplicate `model`/`modelOverride` key), defaulted new threads to the configured model, and enabled Markdown rendering in AI Chat.
- **Obsidian Bases power toolbar, Stacked sidebar & Split workspace** — added an inline Bases power toolbar (diacritic-insensitive quick row filter, inline Sort + ASC/DESC, collapsible Table Group-By, `+ New` quick-add inheriting `file.hasTag(...)` tags, custom `file.name` display names, and right-aligned numeric columns & summaries); added a Logseq-style **Stack** Inspector tab with collapsible Markdown preview cards (`Shift+Click` to stack, `Alt+Click` to split on wiki-links and PageTree rows), horizontal/vertical split toggle, pane swap, draggable 25–75% resize handle, persistent desktop Properties state, prose-vs-document word count tooltip, and PDF Cite-to-Journal.
- **JSON Canvas, file routing, Search breadcrumbs & views** — upgraded JSON Canvas with smooth colored cubic Bezier edges & arrowheads, high-contrast pill edge labels above cards, live rendered Markdown + property/tag previews inside `file` nodes, and vibrant group header pills; routed `.base` and `.canvas` cleanly to `BasesView` / `CanvasView` across `openPage`, links, IPC, and `Ctrl+O` Quick Switcher; tightened Search precision (dropping fuzzy false positives when exact or diacritic-folded hits exist) with Logseq parent-block breadcrumb trails (` › `), structured single-card Markdown transclusions, clean `↩` footnotes, deduplicated `[#A]`/`[#B]`/`[#C]` task priority badges, Graph label stroke halos & deterministic force relaxation, and non-mid-word Calendar month truncation.

**Mobile Overhaul, Security & Reliability**
- **412×915 mobile layout overhaul & desktop UI polish** — gave note rich blocks full width on phones in Document/Outline modes (callouts, tables, `calc`, Mermaid, LaTeX, transclusions), collapsed mobile Edit buttons to compact icons, cleaned up scrollable tables so all columns fit cleanly, fixed display LaTeX wrapping and wide Mermaid scrolling, expanded the Mobile Inspector drawer to full width with a balanced 3×2 tab grid, arranged Agents tabs in a 2×2 grid with inline Projects access, collapsed mobile Search filters/operators behind a toggle, compacted Bases into 2 rows, moved Calendar `+` inline, increased Graph height, flush-aligned the Journal header, raised clearance above the mobile pill, and fixed desktop rail focus tooltips, footer divider curve, and extension slot spacing.
- **Cross-stack security, Code Mode & WASM/Extensions fixes** — enforced backend App Lock across `AppShell::handle_rpc` and the IPC server, tightened SHA-256 extension & `.wasm` approval verification with `.stignore` exclusion, added a hostile `brulion_alloc` guard, strict SVG sanitizer, `GET /mcp` auth & Host DNS rebinding guard, CSPRNG pairing codes without Tailscale auto-trust bypass, CalDAV SSRF redirect guard, PBKDF2 iteration cap, and `io_publish` path traversal guard; added truncated diff previews (`>256 KiB`) and exact 1-based UTF-16 Repo Search highlighting in Code Mode, bounded the WASM extension approval modal, fixed `ExtensionsView` VM reload loops, and unlocked Browser WASM Settings panels.

## 0.46.2 — December 13, 2026

**Extensions, Modularity & Security**
- **Disabled extensions vanish from every menu & persist everywhere** — turning off built-in extensions (`Siłownia`, `Nawyki`, `Fiszki`, and `Asystent` on web) persists across reloads in both Browser WASM and desktop, removes them immediately from the desktop rail, mobile drawer/pill, `Agents ▾` switcher, Command Palette, and Settings → Layout, and blocks stale-tab/history/RPC access centrally.
- **Modular extension runtime & strict approvals** — added a single destination registry, generic `<ExtensionSlot>`, `ExtensionHostView`, and `replaceView` (permanently protecting Settings and Extensions in both Rust and Web); `extensions_vm` and `brulion-app-shell` now run notebook extensions (`page:`, `wasm:`, `file:`) and edited built-in overrides only when switched on and explicitly approved (hashing companion `.wasm` binaries together with their notes), unload disabled extensions, and never instantiate unapproved WASM during listing.

**Persistence, Shell & UI/UX Fixes**
- **Structural WASM & desktop persistence** — replaced the static WASM persistence allowlist with monotonic `TrackingFs` revision tracking (`persistenceRevision()`) so every mutating RPC persists to IndexedDB automatically; opening/closing offline Docs no longer wipes the user's browser notebook, production WASM builds no longer fall back silently to mock data, desktop `shell-state.json` preserves all 6 automation sections (secrets in keychain) and unknown keys, `TrackingFs` suppresses own-write watcher echoes structurally across all RPCs, and deleted Markdown `#nawyk` habits stay deleted via tombstones.
- **Shell input, overlay stack, tabs & tablet** — Code mode terminals now own all key chords (`Ctrl+W`, `Ctrl+N`, `Ctrl+K`, `?`, `Alt+arrows`), Intro/Start screens suppress background shortcuts, a unified overlay stack closes only the topmost modal on `Escape` while honoring inner `preventDefault()` and mobile drawer `Tab` focus traps, closing active middle tabs or deleting pages focuses the neighbor tab cleanly, and tablet viewports (`720–899 px`) gain a dismissible right-edge Inspector sheet (`Ctrl+\`).
- **Editor, calendar & Nocny 2 polish** — scoped `::` flashcards to flashcard decks, fixed local dates in `{{date}}`/Quick Capture/midnight "+1 hour", hardened date autocomplete, IME composition, collapsed-sibling Backspace, viewport-clamped popovers, and same-line calendar deduplication (preserving alarms and multiple times), added an honest browser CalDAV notice, enforced the One Warm Light Rule in Inspector & Command Palette, fixed Extensions overflow, removed the duplicate Appearance heading, showed honest local sync status in the phone drawer, and removed monospace from prose empty states.

## 0.46.1 — December 12, 2026

**Editor, Views & UI Fixes**
- **Editor, undo & spell checking** — fixed losing block edits after `ArrowUp`/`ArrowDown` at block boundaries, eliminated false external-conflict notices when undoing (`Ctrl+Z`) after save normalization, fixed `Escape` → `Ctrl+Z` and jumping from Search results to target lines, fixed Focus Mode (`F8` + `Escape`), pinned tabs (`Ctrl+W`), custom keyboard shortcuts, modal focus restoration and close-time edit flushing, and stopped falling back to an English (`en_US`) dictionary when the UI language's dictionary is missing.
- **Linux PDF preview, Settings & view polish** — replaced the blank WebKitGTK PDF `<iframe>` with the canvas PDF viewer across Attachments and PDF tabs; gave Settings independent navigation and content scrolling so lower sections stay visible; kept overdue tasks under Overdue in the Inspector's Day tab; fixed Note Composer, Audio Recorder, Table Editor, Slides (ignoring `---`/`--` inside code blocks), Web Viewer, Reading mode (no duplicate `<h1>`), localized StatusBar counters, Tray Calendar date sync, mobile Bases horizontal tabs, toggle accessibility/i18n labels, and SVG sanitization in AI chat cards.

**Android, Browser WASM & Desktop Backend Fixes**
- **Android alarms & native plugin** — decoupled 90-day Android reminder sync from the Calendar month cursor so browsing months never clears scheduled AlarmManager alarms; fixed 24 issues in the Kotlin plugin covering reminder sounds, App Lock (`FLAG_SECURE` and biometrics), Android 15/16 alarm and IME insets, Back gesture restoration after resume, atomic folder writes, Automation receiver verification, Quick Add draft cleanup, batched spell checking and Android manifest merging.
- **Browser WASM & E2EE** — persisted browser backups and settings in WASM snapshots, blocked unencrypted WebDAV uploads when E2EE is enabled, fixed the WebCrypto BRL1 decryption form in published pages, improved structured RPC errors and `vault.close` cleanup, used local dates in PWA runtime, and guarded against broken `wasm-opt < 117`.
- **Desktop Rust & Tauri backend** — added the `anthropic-version` header in `brulion-ai`, hardened Linux PTY terminals (`TIOCSCTTY`, `SIGHUP`, full writes), fixed window dragging, AppImage autostart, `brulion://capture` deduplication, resilient D-Bus reminders, per-notebook deletion guards, PDF 1.5+ object stream text extraction, empty WAV guards and Android-safe keychain paths.

## 0.46.0 — December 12, 2026

**New & Back from 0.38**
- **Initial setup wizard & Start screen** — first launch opens a 4-step setup wizard (language, look & accent, reminders/permissions, note mode and notebook folder), and the Start screen lists recent notebooks with live folder status, Locate / Remove actions with undo, and quick shortcuts to Nextcloud, GitHub and import.
- **Legacy Qt notebooks & Nextcloud migration** — upgrading from pre-Rust Brulion preserves Nextcloud sync settings, renders existing vault images and PDFs cleanly (including `#page=N` links), opens `.pdf`, `.canvas` and `.svg`/`.excalidraw` wikilinks, and imports existing `AI/*.md` conversations.
- **Secrets stay out of clipboard history** — recovery keys, URI link keys, webhook/chat-hook tokens and device pairing codes are copied with platform secret flags (`x-kde-passwordManagerHint` on Linux, concealed pasteboard on macOS, clipboard history exclusion on Windows, hidden preview on Android).
- **Linux WebView crash recovery** — when WebKitGTK's page process terminates, Brulion automatically reloads the view (up to three times per minute) and notifies you with a toast instead of leaving a frozen window.

**Editor, Journal & Desktop Fixes**
- **Typed block text is never dropped** — edits in a block or the new-block row are flushed when leaving via shortcuts (`Ctrl+,`, `Ctrl+J`, `Ctrl+W`, `Ctrl+Tab`), tray actions or deep links; if another program (Syncthing, Nextcloud, external editor) modifies the page — or even the very block being edited — your typing is kept right below it with a notice.
- **Unwritten days, weeks & months** — opening a journal day without a note (Go to day, Calendar, Yesterday / Tomorrow) or opening This week / This month previews its template and writes the file only on your first change.
- **Reliable native events, Search & navigation** — desktop event subscriptions stay registered once for the life of the page (`brulion://` links run once without duplicating pages, update checks no longer repeat on every edit, remote control requests are never dropped); Search immediately focuses its field when opened; command navigation runs once; the extension source dialog shows its source immediately; macOS watches symlinked notebooks; and Android's system Back closes the share sheet.
- **Desktop remote control & E2E verification** — `brulion-cli app` (`find`, `click`, `type`, `key`, `wait`, `inspect`, `screenshot`) and `--size WxH` drive the live desktop window with real WebKitGTK PNG screenshots on Linux, backed by automated E2E suites for real Desktop (Linux, macOS, Windows) and Android apps plus generated Rust-to-TypeScript RPC types.

## 0.45.1 — December 11, 2026

**Back from 0.38**
- **Journal stream** — each day starts straight with its date, Today / Yesterday badge, "Open as page" (clicking the date opens it too) and its blocks underneath, with "N days with notes" and "Go to day…" above the days and a thin line between them. The quick-capture field, week/month cards, Today strip, Plan/Tasks for the day and On this day leave the stream and remain accessible from the Day side panel, status bar, command palette and "Go to day…".
- **Clicking a missing `[[link]]` creates the page** — clicking an unresolved `[[wiki-link]]` across notes, Reading mode, the journal, Tasks, flashcards and table cells checks frontmatter aliases first and otherwise creates a new empty page (keeping folder paths and using the journal template for dates, while never turning missing attachments into pages or writing to the documentation notebook).

**Packaging**
- **Android & Nix** — slimmer Android APKs via stripped `libc++_shared.so` and parallel per-ABI release builds; Nix flake structured with `flake-parts`, `import-tree` and `git-hooks-nix` with identical packages and modules.

## 0.45.0 — December 11, 2026

**Back from 0.38**
- **Upgrading from Brulion 0.38 keeps your notebook** — the first start after an upgrade from the Qt app, on the computer and on Android, opens the notebook you had, with your recent notebooks, language, theme and accent. New installs follow the system's light or dark theme.
- **Document mode** — notes with `brulion: document` open as continuous text with ordinary lists (•, 1.). The switch above a note reads Document · Outline · Source · Reading, and the title is not repeated as a heading.
- **Command palette and keys** — about 25 commands are back (yesterday's and tomorrow's journal, back and forward, tabs, rename, move to trash, copy link, history, export, QR code, note mode, system theme, language, About), and so are Alt+←/→, Ctrl+W, Ctrl+Tab and F2.
- **One tab while you move around** — opening a view or a page replaces the current tab; Ctrl+T, or Ctrl+Enter in the quick switcher, opens a new one.

**Fixes**
- **Enter no longer breaks Polish text** — splitting a block, indenting and the typing rules counted the cursor position wrongly after letters such as ą or ż and after emoji.
- **Calculations in the journal** — `calc` blocks, table formulas and embeds in journal days show their results again.
- **Spell checking with real dictionaries** — the Hunspell dictionaries installed on the computer instead of a short word list that marked correct words; without a dictionary the system's own checker works.
- **Flashcards** — `::` inside code, comments and maths no longer makes a card, nested decks are back, and both faces show formatting and links.
- **Readable lists** — Tasks, Tags, the calendar and the side panel show links and text instead of raw Markdown.
- **`brulion-cli app`** finds the running desktop app again; the browser edition's zip runs at any path.

## 0.44.2 — December 10, 2026

**Mobile & Outliner Fixes**
- **No accidental block selection while touch-scrolling** — restricted outliner row-boundary band selection to mouse pointers so finger and stylus scrolls never trigger or stick across `pointercancel`; cancelled bullet-handle long-presses cleanly on `pointercancel`, container scroll, or finger movement (`> 8 px`); raised the deliberate touch long-press threshold to `500 ms`; prevented trailing synthetic clicks from immediately deselecting or zooming after a bullet hold; and disabled competing native text selection while dragging or selecting blocks.

## 0.44.1 — December 10, 2026

**Fixes & Editor**
- **Source mode auto-save, Reading mode, embedded `query` blocks & rich editing** — added debounced auto-save and mode/page-switch flush in Source mode (`Ctrl+S`); rendered callouts, GFM tables, fenced code, `query`/`dataview`/`calc`/`mermaid`/`chart` blocks, and multi-state tasks cleanly in Reading mode; evaluated native ```` ```query ```` blocks in Outline mode; stacked display math limits (`\sum`), evaluated inline `` `= expr` `` calculations and Markdown inside table cells, stripped duplicate raw task metadata beside chips, unified Page/StatusBar word counts, rejected empty page titles, and styled unresolved `[[wiki-links]]` distinctly.
- **Compact Desktop Page header, folders, shortcuts & layout** — replaced the 7-row Desktop Page header with a single compact toolbar, collapsible Properties, grouped `⋯` More menu, and calm Reading mode; added folder creation and page moving (`folder.create` / `page.move`) with PageTree context menus; restored `Ctrl+,`, `Ctrl+/`, `Ctrl+E`, `Ctrl+T`, and `Ctrl+N` title focus; eliminated Desktop Rail hover shift; fixed Sketch/Drawing toolbar & zoom layout; added scrollable TabStrip with ‹ › buttons; fixed multi-line phone block editing and added **Bases** to the phone drawer.

**Browser WASM, Persistence & Polish**
- **Settings persistence, live i18n, spellcheck, vault reset & WASM backups** — persisted theme and UI language across reloads; refreshed all localized backend slices on live language switch (including German `Woche` labels and `#trainingsplan` gym tag); expanded built-in EN/PL/DE spellcheck dictionaries with inflection support; reset vault state cleanly on notebook switch; refreshed Calendar & upcoming alarms immediately; fixed WASM Extensions Live View; exposed **Download ZIP** and **Browser snapshot (JSON)** Export/Import in Settings → Backups; fixed Import/Export default format crash; deduplicated auto-dismissing toasts; synced `MemFs` timestamps to the browser clock; excluded `tasks: ignore` from open-task counts; and fixed toggle switch tracks, Tags highlights/counts, Security PIN status, Inspector links, Search operator chips, modal inputs, segmented highlights, truncation/overlaps across Gym/Habits/All Pages/Agents/Calendar, and EN/PL/DE pluralization.

## 0.44.0 — December 10, 2026

**New**
- **Complete pre-Rust feature parity across editor, views & settings** — outliner drag-and-drop, bulk block operations, BlockMenu, spellcheck, WritingDialog, multi-state tasks, autocomplete, Vim & FindBar; rich inline blocks, interactive tables/bases, typed properties, media tiles & mobile bar; `ScanView`, stylus/highlighter `DrawingBoard`, `<canvas>` `PdfViewer`, Code Mode PTY/Git hunk staging, Canvas multi-select/align/distribute/PNG+SVG export, and unified grouped-card menus/Settings with themes, layout & custom shortcuts (zero unwired core Rust crates).
- **Reminders, CalDAV, productivity suite, sync/backup & I/O** — desktop reminder scheduler & full **Settings → Reminders** UI; Calendar Day/Week views, multi-account CalDAV CRUD/RSVP & VALARM scheduling; persistent Tasks actions/filters/queries/time tracking, Habits calendar/heatmap/CRUD, Flashcards FSRS optimizer/type-answer/stats & dedicated **Gym** view; background sync & backup schedules, deletion guard, 3-way merge, OS keychains, Git wizards, cloud import, PDF/BRL1 export, remote publish, QR scanner & Web Clipper.
- **Local LLM (GGUF), streaming AI tools, remote ACP, Whisper & automations** — on-device GGUF inference, streaming AI chat with vault tools and reports, remote ACP agent sharing, local E5 semantic search, Whisper voice dictation & media player; reactive vault automations, user macros, extension UI slots, MCP server supervisor & Chat Hooks server.

**Platforms, PWA & Packaging**
- **Full Android & desktop platform parity** — Android home-screen widgets, Share Target, Quick Settings tiles, Quick Add, biometrics, SAF storage & background services; desktop CLI IPC server, Quick Capture, Tray Calendar popup, detached Page windows, global timer/update banners, diagnostics/logs viewer & onboarding wizard.
- **WASM PWA, browser feature parity & Tauri v2 packaging manifests** — installable browser PWA (`manifest.webmanifest`, offline `sw.js`, PNG icons, install/update banner, StatusBar pill & **Settings → Application** PWA card); browser WebDAV/Nextcloud sync with CORS guidance, direct AI chat (OpenAI/Ollama/Anthropic), GitHub/CalDAV, Web Crypto `BRL1` publishing, hybrid semantic search, local automations, PDF annotations & Web Notifications; all 6 store packaging manifests (Flathub, F-Droid, Homebrew, AUR, Winget, Inno Setup) migrated to Tauri v2.

## 0.43.0 — December 9, 2026

**New**
- **Lossless Obsidian vault parity & 133-method unified RPC shell** — lossless direct open, import, and round-trip `obsidian-zip` export preserving `.canvas`, `.base`, `.excalidraw`, `.obsidian/*.json`, and `snippets/*.css` with relocation rewriting; full Obsidian Flavored Markdown (explicit image dimensions, all 13 foldable callout families, footnotes, KaTeX math, 15 pure-Rust Mermaid diagram types, image lightbox, `cssclasses`, 6-color highlights); dedicated **Obsidian Bases** (Table/Board/Cards/List/Calendar), **JSON Canvas 1.0** editing & SVG export, **PDF Viewer Tab**, **Web Viewer** with clipper, typed **YAML Properties** & **All Properties**, Obsidian search operators & **Explain Search**, In-File Find & Replace, **Note Composer** (Merge/Extract), **Slides**, **Audio Recorder**, **Visual Table Editor**, Inspector Outline/Footnotes/Unlinked Mentions/Outgoing Links/Local Graph, enhanced **Global Graph**, **Bookmarks**, **Unique/Random Note**, live **CSS Snippets**, **Custom Hotkeys**, **Workspaces**, **Stacked Tabs**, Split Right/Down, live Status Bar counts, and **Restricted Mode** (133 JSON-RPC methods and 19 destinations across Desktop, Android, and Web WASM).
- **Pure-Rust WebAssembly (`wasmi`) plugin runtime & all 4 built-in plugins ported to WASM** — added `brulion-wasm-plugins` over `wasmi` with JSON-over-memory ABI v1, fuel/memory sandboxing, interactive `ask`/`choose`/`form`/`ai` suspend/resume, special-folder Markdown plugin notes (`Plugins/`, `Wtyczki/`, `Erweiterungen/` with embedded `wasm+gzip` blocks or companion `.wasm` files), guest Rust SDK (`plugins/brulion-plugin-sdk`), and ported all four built-in plugins (**Habits**, **Gym**, **Flashcards**, **AI Assistant**) to `wasm32-unknown-unknown` running identically across Desktop, Android, `brulion-cli` (adding `wasm list`, `wasm pack`, `wasm check`, `wasm run` — 187 commands total), and Browser WASM alongside Luau.
- **Notebook creation, deletion & built-in offline documentation** — added multi-vault creation and safe deletion (`vault.delete`, with remove-from-list vs. delete-folder guards on Desktop/Android and browser storage deletion + multi-vault snapshot persistence in Web WASM), embedded DEFLATE-compressed offline documentation (`docs/guide/en`, `pl`, `de`, 35 pages per language) reachable from the Vault Switcher, Rail, Mobile Drawer, Settings, Command Palette, and `Ctrl+Shift+B`, and fixed `#heading`/`^block` wikilink resolution.

**Packaging & Mobile Fixes**
- **Slim per-ABI Android APKs & compressed built-in assets** — split sideloaded Android packages into signed `arm64-v8a` and `armeabi-v7a` APKs with DEFLATE-compressed `.so` libraries and `lld --icf=safe` while keeping the universal 4-ABI Google Play `.aab` with 16 KB page-aligned libraries, and DEFLATE-compressed built-in extension sources and data catalogs at build time with lazy inflation on first use.
- **Android 15/16 IME viewport stability & mobile Settings / Sync fixes** — stopped Chromium M139+ edge-to-edge visual viewport panning and blank voids when opening the soft keyboard (`AndroidInsetsObserver` host padding + `interactive-widget=resizes-content`), prevented portrait phones from flipping into landscape mode while typing, extended keyboard scroll-into-view to Settings forms, eliminated horizontal clipping of mobile Settings rows and paths, and improved contrast and localization in **Settings → Sync**.

## 0.42.3 — December 8, 2026

**Android & Touch UX**
- **Native Android Back gesture, edge-to-edge IME docking, landscape phone shell & `fontScale`** — added `AndroidBackHandler` (`OnBackPressedCallback`) with priority-order dismissal (popover → modal → drawer/inspector → editor focus → navigation history → root exit) and `AndroidInsetsObserver` so `MobileKeyboardBar` docks cleanly above the soft keyboard on Android 15/16; rotated phones stay in the mobile shell with side cutout safe areas instead of opening 3 desktop panes, and typography scales via `rem` tokens driven by system `fontScale`.
- **Touch-native bottom sheets & Command Palette** — converted the **Agents** model picker, Page actions menu, and Editor Slash `/` / `[[` / `#` / date menus into full-width sheets docked cleanly above `MobileKeyboardBar` or the bottom pill; replaced the non-clickable `Esc` keycap in **Command Palette** and **Quick Switcher** with a tappable `×` button and hid desktop shortcut badges on phones.
- **Streamlined mobile `Agents` & `MobileChrome`** — condensed mobile **Agents** from 7 header rows into 2 compact rows with a **Threads & devices** bottom sheet and mobile-friendly empty **Projects** state; kept root bottom-pill tabs back-free, replaced the avatar with `←` on deep screens, moved the Inspector button into the top bar (eliminating right-edge Back conflicts), added `role="dialog"` + `×` close to the Inspector, routed drawer Sync to **Settings → Sync**, and hid duplicate H1 titles on secondary views.

**Fixes & Daily Views**
- **Outliner indentation, Tasks reminders (`⏰`), Search, Calendar, Extensions/Tags/Vaults & Graph/Canvas** — reserved a left fold slot so nested child bullets indent clearly beneath parent bullets on mobile and desktop; hid the dead `Today` brief button on empty vaults; added one-tap `⏰` reminder presets (`09:00`, `14:00`, `18:00`, `+1h`, custom) and `No due date` grouping in **Tasks**; added Recent pages & Popular tags discovery in **Search**; added localized day headings and month swipe gestures in **Calendar**; fixed mobile layouts in **Extensions**, **Tags**, and **Vaults**; collapsed mobile **Graph** filters and **Canvas** tools; improved empty **Habits**/**Flashcards** states and fixed Polish/EN/DE count plurals.

## 0.42.2 — December 8, 2026

**New**
- **Logseq-style dynamic inline block creation** — replaced the bottom quick-capture form on note pages with an inline ghost bullet (`Add block…` / `Click to write…`) and clickable empty canvas below your blocks (also available under every day in the Journal); supports continuous `Enter` flow, `Tab`/`Shift+Tab` indenting, `Ctrl+Enter` inline task toggles, `Backspace` outdent/merge, `ArrowUp`/`ArrowDown` transitions, Page Title `Enter` jump into blocks, auto-pruning untouched empty blocks on blur, and `[[`/`#`/`/` autocomplete.

**Fixes**
- **Linux Luau extensions & glibc 2.41+ AppImage** — pinned `LC_NUMERIC=C` before GTK init so built-in Luau extensions (`silownia.luau`, `asystent.luau`) load cleanly with zero `Malformed number` errors on Polish/German Linux locales; replaced linuxdeploy's legacy `AppRun.wrapped` ELF binary with a portable bash launcher so `AppImage` starts cleanly on glibc 2.41–2.44+ (NixOS, Arch, Fedora).
- **Desktop Inspector, Settings, Rail, Agents, Journal & Search** — dynamic localized `Day` week strip in the Right Inspector, live app version in **Settings → About**, scrollable Left Rail with pinned bottom utilities (no clipped **Settings** at 800 px height), **Agents** empty-canvas card with `+ New thread in notes` / `+ New thread in project` CTAs (desktop & phone), collapsed empty Daily Briefs, and single-line segmented tabs.
- **Android 16 edge-to-edge, Search & default vault name** — injected native `WindowInsets` (`statusBars | displayCutout` and `navigationBars`) into `--brulion-safe-top`/`--brulion-safe-bottom` CSS variables so the drawer footer and keyboard bar clear Android 16 gesture bars, hid WebView's duplicate native search `×` icon, and named fresh private Android vaults `Brulion` (`B`) while preserving existing `vault` data on upgrades.

## 0.42.1 — December 8, 2026

**Android & Mobile Redesign**
- **v0.38.3-inspired mobile shell** — seamless `--brulion-bg` top app bar with circular coral vault avatar, contextual `←` back button, `Folder > Page` breadcrumb, clean notification badge, `⋮` overflow menu, grouped left drawer with collapsible folder tree, and floating 4-tab bottom pill with scroll fade.
- **Above-the-fold Journal & uncluttered Note view** — compact pill quick-capture with circular coral `+`, single-row horizontal periodic chips, split day header (`Today · Monday` + Literata date), and collapsed Daily Brief summary on phones; page actions moved into a compact top tags/star/`···` row with collapsible properties and a coral active-block margin dot.
- **Monochrome Mobile Keyboard Editing Bar** — compact 44 px `BrulionIcon` icon strip (outdent, indent, move up/down, task, link, tag, `/`, date, reminder, undo/redo, hide keyboard) with capture-phase focus detection that hides the bottom pill cleanly without appearing over non-note composers like Agents.
- **Native Android system bars & WebView ergonomics** — adds `set_system_bars` to `brulion-android` to keep status/navigation bar icon contrast and window/WebView background in sync with `Nocny 2` ↔ `Papier 2`, hides WebView scrollbars & overscroll glow, prevents cold-start white flashes, and enables edge-to-edge layout.

**Fixes**
- **Mobile Settings, Tasks, Search, Calendar & Agents** — fixed the 2-column Settings CSS specificity bug on phones (restoring clean 1-column layout with 2-up Theme cards), eliminated red swipe-action corner slivers and duplicate titles in Tasks, added a Search clear `×` button and proportional mode switcher, switched compact Calendar cells to semantic colored dots, and fixed Agents branch overflow and composer clearance.

## 0.42.0 — December 8, 2026

**New & Redesign**
- **Borderless Nocny 2 & all 226 original Brulion SVG icons** — hides vertical side margin hairlines by default for a calm writing surface (toggleable in **Settings → Appearance**), restores all 226 pre-rewrite `assets/icons/*.svg` icons via `<BrulionIcon />`, and adds the collapsible Daily Brief strip, floating Selection Toolbar (`B`, `I`, `Code`, `[[Link]]`, `Encrypt`, `Comment`, `Ask AI`), `[[link]]` hover previews, cleaner `→` flashcards, muted `^blockId` tokens, and `← From: ...` back navigation.
- **Native app feel (zero browser tap/focus rectangles)** — eliminates browser tap highlight flashes, click focus outline rectangles, accidental chrome text selection, overscroll bounce, and webview `F5`/`Ctrl+R`/browser context menus while keeping full keyboard `:focus-visible` navigation and normal text selection in notes, chat, diffs, and terminal.
- **Unified Agents + Code mode (T3 Code layout)** — merges **Agents** and **Code** into one destination with a folding desktop rail and `Agents ▾` switcher (never two competing sidebars), collapsible **Notes / Projects / Devices (Tailscale)** sections, compact `5h`/`7d` usage & limits footer, provider-grouped searchable model chooser, live plan checklist + progress bar, inline `1 / 2 / 3` approval cards with keyboard shortcuts, and toggleable right **Changes (Diff)** panel & bottom **Terminal** dock.
- **Settings search & status pills, Graph Cockpit, Planning & Mobile UX** — live multilingual (`PL`/`EN`/`DE`) Settings search, Core vs. Integrations & Tools grouping with live status pills, interactive pan/zoom/filter/drag **Graph Cockpit** with live note preview, desktop Task Detail Inspector + mobile swipe actions, same-day calendar task/reminder deduplication, expandable Search match counts (`N notes · M matches`), and a standalone **Mobile Keyboard Editing Bar** that hides the bottom pill while typing.
- **Faster startup (<500 kB code-splitting), Visual PDF Preview & Gym Quick Access** — lazy-loads heavy views and modals (dropping the main JS bundle from `892 kB` to `312 kB`), adds a visual PDF page preview synced with outline and incremental annotations, and adds one-click **Gym (`silownia.luau`)** quick access with the original `dumbbell` icon in the Command Palette and Extensions.

## 0.41.0 — December 8, 2026

**New**
- **Full pre-rewrite feature parity on pure Rust + Tauri v2 + React/Vite/WASM** — wired all pre-rewrite subsystems end-to-end across `brulion-app-shell` (104 typed RPCs for Desktop, Android, and WASM), native Tauri v2 (83 commands), and the Nocny 2 React UI.
- **End-to-end encrypted sync, `.mdenc` / inline encryption & App Lock** — AES-SIV + 64 KiB AES-256-GCM encrypted sync (`brulion-sync`), Obsidian Meld Encrypt compatible `.mdenc` full-note & inline ``%%🔐...🔐%%`` encryption (`brulion-encryption` with wiped session keyring), and PBKDF2-SHA512 App Lock with retry backoff and auto-lock (`brulion-applock`).
- **Rich note blocks, Reading Mode & editor power features** — live `calc`, `dataview`, `mermaid`, and `chart` blocks with 3-mode Outline / Source / Reading Mode, dual-pane Split View, Slash `/` menu with natural-language dates/reminders/alarms (`brulion-dates`), Vim mode (`brulion-vim`), threaded note comments (`brulion-comments`), page icons/covers & live `theme::` pages, and persistent SVG Drawing Board + Excalidraw import (`brulion-drawing`).
- **Vault lifecycle, 19-format import, 12-format export & protected static site publishing** — Trash & Restore, Page Version History with line diff & rollback, Vault Cleanup, Periodic weekly/monthly notes, Templates, Polish-aware Page & Vault Statistics, multi-part SVG QR code sharing (`brulion-qr`), 19 native importers, 12 exporters (incl. `paper-html`), and password-protected static site publishing (`brulion-publish`).
- **Live sandboxed Luau Extensions VM & Gym Log** — real `brulion-extensions` Luau VM executing Gym Log (`silownia.luau` + offline PL/EN Exercise Encyclopedia), Habits (`nawyki.luau`), Flashcards (`fiszki.luau`), Assistant (`asystent.luau`), and user vault extensions with declarative view rendering and an interactive Luau console.
- **GitHub/GitLab/Codeberg sync, CalDAV, Syncthing & automation** — repo sync (`brulion-github`), CalDAV calendars & bidirectional VTODO tasks (`brulion-caldav`), Syncthing live status & `.stignore` helper, scheduled AI conversations (`brulion-schedule`), and loopback webhook automation (`brulion-webhook`).
- **Code Mode, real ACP coding agents, PDF/Media/DocScan & local semantic search** — Git diffs/hunks/stage/commit/branches/worktrees/checkpoints (`brulion-gitcli`), workspace file browser & ANSI terminal (`brulion-term`), local stdio ACP coding agents (`brulion-acp`) with tool approval cards, token usage/cost (`brulion-agentusage`), subscription rate limits (`brulion-agentlimits`), ephemeral Secret Drop cards (`brulion-secretdrop`), Tailscale remote pairing (`brulion-tailscale`), PDF outline & incremental annotations (`brulion-pdfoutline`), `#t=` media timestamps & transcripts (`brulion-media`), SSRF-guarded web picture download (`brulion-webpicture`), multi-page JPEG scan to PDF (`brulion-docscan`), and local hybrid semantic search (`brulion-semantic`).

## 0.40.0 — December 7, 2026

**Changes**
- **100% pure Rust + Tauri v2 + React/Vite/WASM (zero C++/Qt)** — removed all legacy C++, Qt 6, QML, CMake, Emscripten, and `brulion-bridge` code (`-1.84M` lines); NixOS `packages.brulion` now defaults to the Tauri v2 desktop app beside zero-Qt `brulion-cli`, and `services.brulion-web` serves the Rust+WASM bundle.
- **Real Nextcloud / WebDAV & Local Folder sync** — full bidirectional 3-way merge and conflict resolution powered by `brulion-sync` on desktop and Android (`rustls-tls`), with owner-only `0600` credential storage, connection testing, and a **Settings → Sync** configuration panel.
- **Real AI providers (Anthropic & OpenAI-compatible)** — live assistant replies in **Agents** powered by `brulion-ai` for Anthropic Messages API and OpenAI-compatible servers (OpenAI, OpenRouter, Ollama), with bounded active-page context, redacted API key storage, connection testing, and **Settings → AI**.
- **Native Tauri v2 & Android integration** — persistent appearance, language, and tray settings across restarts; a localized welcome starter journal on brand-new vaults; native desktop folder picker, external URL opener, real vault image previews, graceful tray quit flush, and Android permissions & native reminder/alarm scheduling with tap-to-open note navigation.

**Fixes**
- **Rust+WASM re-entrant RPC** — switched `brulion-wasm`'s global bridge closures from `FnMut` to `Fn` so event listeners (such as `vault.changed` refreshing the UI) never trigger recursive-closure exceptions in Chromium, backed by a new Desktop + Mobile Playwright E2E suite.

## 0.39.1 — December 7, 2026

**Fixes**
- **First-launch startup (Android & Desktop)** — Tauri v2 now automatically opens or creates the default notebook (`~/Brulion` on desktop; `/storage/emulated/0/Brulion` when writable or `<app_data>/vault` on Android) on fresh installs or when `lastVault` is missing, instead of failing with `vault_not_open`.
- **Readable RPC errors & recovery** — Tauri `{ code, message }` rejections are normalized into `RpcCallError` instances (never rendering `[object Object]`), empty-vault startup opens the notebook switcher cleanly, and the error fallback provides a Retry button.
- **Android 15/16 edge-to-edge top safe area** — mobile top bar, drawers, and notification popover now apply `env(safe-area-inset-top)` padding so controls never overlap the system status bar.
- **Notebook paths & calendar range** — `~` paths are expanded in the Tauri backend, new-notebook path suggestions derive from the active notebook's parent folder, and initial calendar loading uses the current local month dynamically.

## 0.39.0 — December 7, 2026

**Changes**
- **Pure-Rust core & unified shell (`brulion-app-shell`)** — 117 pure-Rust crates power notebook parsing, indexing, FTS search, the outliner and document editor, tasks, calendar, reminders, calc/formulas, Dataview/Bases, flashcards (FSRS), habits, canvas, sync (Nextcloud/WebDAV, GitHub, CalDAV), encrypted notes, app lock, Luau extensions, and 12-format import/export.
- **Tauri v2 desktop & Android shells + Nocny 2 React/Vite UI** — native cross-platform packages for Linux x86_64 & aarch64 (`.AppImage`, `.deb`, `.rpm`), Windows x86_64 (NSIS `.exe`, `.msi`, portable `.zip`), macOS Apple Silicon (`.dmg`), and Android (universal `.apk` + Play `.aab`), with a native system tray, file watcher, exact alarms, and full English, Polish, and German localization.
- **Standalone Rust+WASM browser edition (`brulion-wasm`)** — runs directly in any modern browser with IndexedDB/localStorage persistence, published live on GitHub Pages and downloadable as `brulion-web-wasm-0.39.0.zip` for self-hosting.
- **Pure-Rust `brulion-cli` (183 commands)** — standalone zero-Qt binaries for Linux x86_64/aarch64, Windows x86_64, and macOS arm64, with full MCP/ACP remote servers, OAuth 2.1, hooks, and NixOS flake support (`brulion-cli` / `brulion-tauri`).

**Note**
- First official Rust + Tauri v2 + React/Vite/WASM release; `v*` tags now build and publish through `.github/workflows/tauri-release.yml`, with the legacy Qt 6.12 workflow kept as a manual fallback.

## 0.38.3 — December 6, 2026

**Changes**
- **Agents** — a turn that leaves work going on after it ended says so under its answer ("Claude Code is waiting for 2 tasks running in the background and goes on when they end."); when such work ends the agent goes on by itself and the thread shows that turn as running ("Working for …", Stop) with its answer like any turn's.

**Fixes**
- A cell holding an escaped pipe (`\|`) no longer breaks the table: the block stays a table in every reader, as markdown-it reads it.
- A GitHub notebook's folder path is trimmed segment by segment, so the spaces around a folder's name stay and reading a path twice changes nothing.

**Note**
- The move to Rust goes on with nothing changed in the app: the notebook, the search, the calculations, the sync and Code mode's logic are ported crate by crate, each tested against the C++ it replaces.

## 0.38.2 — December 6, 2026

**Changes**
- **Maintenance** — nothing changes in the app: the phone's swipe on a task ("Tomorrow", "Delete") is tested reliably on a busy machine, and the Windows and Linux test builds get more time.

## 0.38.1 — December 6, 2026

**Changes**
- **Agents** — an answer being written shows no empty bullet or bare heading; the Changes button's on state without a red border; a turn that changed nothing keeps the Changes panel folded; labelled terminal tools; larger diff line numbers, "Thoughts" and a new thread's question.
- **Calendar** — a task and its reminder on the same day are one entry with the bell; busy weeks get more room; full titles on hover.
- **Notes** — link suggestions under the caret unless the window has no room; find hits in amber; a heavier fold arrow; the rail's count on its icon's corner; line icons for the theme commands; Appearance starts with Theme and Text size.
- **Phone** — a deeper backdrop behind the drawer, roomier rows.

## 0.38.0 — December 5, 2026

**Changes**
- **Agents** — measured in a blind UX benchmark against T3 Code and Obsidian, seven rounds: a calm new thread, one column of places beside the thread list, a thread that starts at the top with the permission card under the step that waits for you ("Waiting for you", "Writing the answer…"), "Needs approval" in the list, the turn's diff opening when the turn ends, Open in… in its own menu, Commit secondary during a turn, Stop with its key.
- **Changes panel and terminal** — diffs in syntax colours; "No changes in this turn" shows what is uncommitted; the terminal keeps its height, has a maximise button, labelled tools and readable colours, and folds the Changes panel on a short window.
- **Themes** — Settings → Appearance shows System, Light and Dark as previews; a theme command in the palette previews the switch.
- **Search, find and folding** — readable hits on an amber mark, the folder next to a result's title, labelled find options with "1 of 4" in its own place, fold arrows at rest and "N hidden" on a folded block.
- **Calendar** — two-line entries, "+N more", and "Coming up" on an empty day.
- **Easier to read** — larger secondary text, muted text at 4.5:1 or more, the focus tooltip clear of the sidebar, no spelling marks on key names, Settings without the page tree.
- **Phone** — the drawer as one flat list with large rows; a caret that never blinks out.
- **Rust** — every build links Rust and runs SHA-2 in it; Markdown, the index, canvases, Dataview, database views, reminders, attachments and the sync engine are ported and tested, not used by the app yet.

## 0.37.0 — December 4, 2026

**Changes**
- **An agent's thread you can follow** — while the agent works, a live block above its answer shows the working time, its plan as a checklist and the running tool call (the finished ones folded); afterwards a quiet "Worked for N s" line. Tool calls are folded into one summary line by default. Esc stops the agent.
- **Permission requests in words** — the card names the command and its description, the raw JSON under Details; answer with 1…9, Enter or Esc.
- **Answers that read well** — in Inter, code blocks with Copy and syntax colours (also while the answer streams), diff lines tinted, long lines scrolling sideways, ruled tables, file paths as links.
- **Code mode's frame** — the Changes panel beside the thread, never over it, updated during a turn; Agents opens the last thread or a new one in your project; thread rows with their age; the terminal's cursor stays drawn and the terminal Ctrl+J opens takes the keyboard; an agent thread's notification opens it in Code mode.
- **Agents with your notes** — the AI chat's conversations are listed in Agents under Notes.
- **Keyboard** — the palette understands Polish and German words, puts strong matches first and keeps the keyboard while the app starts; New page from the palette makes "Untitled" with its title selected; Ctrl+J puts the caret at the end of today; Ctrl+/ lists the shortcuts.
- **Theme** — the system's theme by default (dark when the system has none); a sun/moon button on the rail switches it with a cross-fade.
- **Search and the editor** — results show tables as cells, highlight the words and say "+N more in this note", and open with the find bar; the caret never lands after a trailing `^id`; spelling underlined only in the edited block by default (Settings → Editor → "Underline in the whole page"), none in a note whose language has no dictionary; no all-caps labels.
- **Settings → AI** — claude.ai and ChatGPT, AI agents and the model on the device have their own tab. The capture button left the top bar and the phone's pill (quick capture stays in the palette, Ctrl+Shift+N, the launcher and the tray).
- **Extensions** — the Luau API is called `brulion` now; `b` stays as its old name and keeps working, new code writes `brulion`. `brulion.app.settings()` has no `captureButton` any more.

## 0.36.8 — December 3, 2026

**Changes**
- **A coding thread as in T3 Code** (the new look) — the header reads *project / thread* with a ⋯ menu (rename, find, a side question, open as a page); the conversation and the message field share one column in the middle, the agent's answers as plain text; the message field is a card with who answers and its model (the agents on the left, their models on the right with a search, OpenCode's models grouped by provider), the approvals, the agent's options, a picture, dictation and a round send; where the agent works and the branch under it.

## 0.36.7 — December 3, 2026

**Changes**
- **Drawn by Qt again** — Atrament, Brulion's own renderer, is paused: the views are drawn as before 0.36.0, and its switches (Settings → Editor, Settings → Code mode) are gone.
- **Agents in the new look** — the panel is named Agents; its one main action starts a new conversation.
- **Your devices in Agents** (the new look) — what waits for you and what is working on each of your devices, then the devices: your other computers, phones and browsers with their conversations, followed and steered from any of them; a phone or the browser shares through the computer it is paired with; your computers in the tailnet listed with Pair; Settings → AI → Devices: what each may do here.
- **The model on the device and long pages** — a page too long for it comes as its beginning, its end and the lines with the question's words.
- **More of the new look** — All pages, Tags, the graph, the PDF viewer, pictures, canvases, drawings (with their toolbars), sounds and videos and Obsidian Bases; section headers in sentence case; the Calendar's month on a phone without week numbers; the margin beside notes without its line down the page (its marks stay).

**Fixes**
- Agents is no longer lit in the bottom bar or the rail while Settings opened from Code mode are shown.

## 0.36.5 — December 2, 2026

**Fixes**
- 0.36.4 was tagged but not published: the Windows release job's toasts self-test on a phone clicked Undo before the Atrament toast's button had been measured. The test now waits for the button; 0.36.0–0.36.3 were stopped earlier by fixed November dates, the app's start order, the narrow agenda's day sheet and the block menu's Copy link item.
- Releases no longer upload the app to Google Play. The Play AAB stays in the workflow artifact for a manual upload in Play Console (docs/GOOGLE_PLAY.md).

**Note**
- This is the first published version of 0.36.

## 0.36.4 — December 2, 2026

**Fixes**
- 0.36.3 was tagged but not published: the Windows release job's shell self-test looked for the block menu's “Copy link” item before the menu's delegate had shown it. The test now waits for the item; 0.36.0–0.36.2 were stopped earlier by fixed November dates, the app's start order and the narrow agenda's day sheet.

**Note**
- The tag v0.36.4 was not published: its release stopped on the Windows toasts' self-test.

## 0.36.3 — December 2, 2026

**Fixes**
- 0.36.2 was tagged but not published: on the aarch64 release runner the narrow agenda's self-test sent Escape to the list before the day's sheet had the keyboard, so the sheet stayed over the Journal button. The self-test now closes the sheet through its dialog; 0.36.0 and 0.36.1 were stopped earlier by fixed November dates and the app's start order.

**Note**
- The tag v0.36.3 was not published: its release stopped on the Windows shell's self-test.

## 0.36.2 — December 1, 2026

**Fixes**
- 0.36.0 and 0.36.1 were tagged but not published: the release tests used fixed November dates and the app's start order differed between builds. A saved journal place now waits for its day, and the start order matches the build (Nix included).
- Tasks and All pages on a phone keep one row of chrome in the new look, with chips that fade at its end; the next reminder and how soon it is appear in the status bar in amber, with a button to its note.
- Search in the new look bolds a match in ink, not coral; Calendar's day uses the sentence-case "Plan dnia"; fonts added after the first frame reach Atrament's lists and the browser's page probe.
- The Windows app starts through Atrament's Win32 platform with its own event loop; on Android the library follows the build's start order and a button press no longer cancels a click while the focus moves.

**Note**
- The tag v0.36.2 was not published: its release stopped on the narrow agenda's self-test. The tags of 0.36.0 and 0.36.1 were stopped by the same test with November's dates.

## 0.36.1 — December 1, 2026

**New**
- **Views drawn by Atrament, now by default** — the lists, the calendar (a swipe turns the month and the week on the phone too), search, the AI chat's messages, Code mode's file view and diff, Settings, the graph (pinch to zoom), canvases, the PDF viewer, pictures, the sound and video screen, the drawing editor's paper, the gym's, flashcards' and habits' pages, embedded database views, the notices, the status bar and the phone's bottom bar. **Settings → Application → For developers → Draw the views with Atrament** turns it off.
- **A new look to try** — **Settings → Appearance → New look**: true black and cool paper, notes in Literata, and a **margin** whose marks show a reminder (amber) or an overdue task (crimson); **Outline style → Lines** draws bullets as stations on a line. Tasks are in it (overdue first, chips that never cut, swipe for Tomorrow or Delete); All pages names the system folders in your language; the graph keeps its labels inside.
- **Your notes' font in the editor drawn by Atrament** (Literata in the new look); SVG pictures in notes drawn by Brulion itself.
- **For extensions** — `b.ui.header`, `b.ui.tabs`, `b.ui.timer`, `b.ui.pager` and an icon for `b.ui.run`.

**Changes**
- **Easier to hit on the phone** — Atrament's controls take a press within 48 dp; switch and check box rows 44 px high.
- **Faster rich text** — pasting HTML, imports and the Word export through Brulion's own HTML reader; the Nix package reads PDFs through PDFium.
- **Free memory given back** as soon as the app leaves the front.

**Fixes**
- Pasting a link no longer offers to save "1 picture from the internet"; adding a task to a page with a database view no longer closes the app; the graph zooms with two fingers on the phone again; a click on the rail is no longer lost while the focus moves; pictures in a Word export kept as PNG or JPEG, turned the right way up.

**Note**
- Atrament on its own platforms draws through the graphics card on Linux with Wayland by default; screen readers, input methods, drag and drop and the system's file pickers work there; the journal opens on Android without Qt Quick (in your language, for a finger) and keeps its place; on Windows screen readers follow the caret through paragraphs and read the formatting.
- 0.36.0 was tagged but not published: its release stopped on tests with November's dates.

## 0.35.0 — November 29, 2026

**New**
- **Brulion in German** — the app, the command line, the documentation and sample notebooks, the built-in extensions and dates, repetitions and calculations in German words.
- **Notebooks on Codeberg, GitLab or a server of your own** — synced like a GitHub notebook, each server with its own token.
- **A notebook that is a Git repository (computer)** — the Sync center shows its branch and changes; **Sync with Git** commits, rebases on the remote's commits and pushes.
- **Comments in a shared notebook** — the page's menu → **Comments**: threads, answers, **Resolve**; one file per comment in `.brulion/comments`; `brulion-cli comment list|add`.
- **Who changed what** — a page's **Version history** in a shared Nextcloud folder shows the server's versions with their authors.
- **PDF notes and highlights** — **Highlight** and **Add a note here…** written into the PDF; **Make searchable** for scans.
- **Invitations from Brulion** — **Invite them** and **Who is free?** in the event dialog, through your CalDAV calendar.

**Changes**
- **Text while recording on Android** — the words heard so far and the level meter; M4A once saved.
- **Search in more documents** — DOC, PPT, RTF, ODS sheets and ODP slides, a DOCX's comments, headers and footers, pictures inside documents.
- **Flashcards, further** — random order, typed clozes, cloze patterns of your own, tags and folders left out.
- **The terminal of another computer** — a thread of another computer's project, or a thread without a project run there, opens its terminal there.
- **Players and voice notes in the browser** — through the browser's own media elements and recorder.
- **The notes opened last, ready** — kept as views of their own, scroll kept.
- **Reminders as chips everywhere** — in source mode and a table's edited cell too.
- **More drawn by Atrament** — Settings, Code mode's diff, the search field and the task list's chips.

**Fixes**
- Advanced Canvas portals and centred text in shaped cards; a Markdown link's label spell-checked; a chat answer in a background browser tab comes as a notification; the desktop gives memory back when the system runs low; a big notebook loads faster; Code mode counts the lines of a file changed just after a commit.

## 0.34.0 — November 29, 2026

**New**
- **Ready at once** — every view built ahead and kept; **Settings → Application → Save memory** for the frugal rules of before.
- **Threads without a project with another computer's agent** — a **No project** thread on the phone runs with a paired computer's agent, in a folder of its own there.
- **Select text in the AI chat** — drag and **Ctrl+C**; on a phone **Select text** in the message's menu.
- **Woken when the AI asks** — *Settings → Extensions → AI → Ring like an alarm when the AI asks*.
- **Vim, further** — visual block (**Ctrl+V**), Vim's own patterns in / ? :s :g, the jump list (**Ctrl+O** / **Ctrl+I**).
- **Database views edited in Atrament** — cells edited, cards and pills dragged where Atrament draws them; Code mode's file viewer drawn by Atrament.
- **Changes panel** — hunks of untracked, added and deleted files staged, reverted or sent to the trash.

**Changes**
- **Code mode on a phone** — the message field above the navigation bar, a new thread's options in one row.
- **Two computers, one project** — a thread page names its computer; neither project hides the other.
- **Back where you were** — a view let go comes back scrolled where it was.
- **Less memory where it counts** — translations read in place, one image plugin a format, program pages given back on Windows and Android, a leaner AppImage.

**Fixes**
- Inline code in a table of an AI answer is boxed on its own text (no empty boxes above it).
- A menu item's name stays whole beside a long description.
- The calendar's day panel no longer loops on narrow rows; Code mode on Windows follows `t3.json` without a watcher.

## 0.33.0 — November 28, 2026

**New**
- **Your computer's agents, live on your phone** — what the desktop app runs itself (a Code mode thread, any conversation with an agent) shows on the phone under **On your computers** as it works: the answer as it is written, tool calls and plan; answer its question, **Stop** it or write the next message — with pictures too — in line there or steered in now. The agent's options are the computer's and change there, a message held there after Stop shows with **Resume**, and conversations that ended there lately are listed even when sharing started after they ended. A thread of the computer's project runs its turns in the app there; `brulion-cli app chat live`, `answer`, `option`, `resume`, `send --steer --pictures` ([[Code mode#On the phone]]).
- **End-to-end encrypted sync** — the Nextcloud account's **End-to-end encryption** card encrypts names and files before they leave the device; a password and a recovery key open the notebook elsewhere, **Change the password…** seals the key anew. Every device needs 0.33 or later ([[Sync#End-to-end encryption]]).
- **Code mode writes for you** — an empty commit message is written by the AI, then committed; a pull request's title and description, a new worktree's branch name and **Regenerate title** come from the AI too.
- **Settle and snooze threads** — **Settle** a finished thread, **Snooze** one until a time while its agent works; a new message brings it back. Files dropped on a thread start its message ([[Code mode]]).
- **Find in the file viewer** — **Ctrl+F** in Code mode's Files tab.
- **Atrament edits pages** — **Settings → Editor → Draw the editor with Atrament** now edits pages and the journal there: every kind of block, chips and menus, spelling, Vim keys, block selection and drag to move.
- **Code mode's git from the phone** — **Commit…**, **Push**, **Create PR…** and **Revert this turn…** for a thread of another computer's project, done there; a new worktree there from a branch you pick among that computer's.
- **Code mode** — single lines and hunks staged, thrown away and reverted; the AI names new threads and their branches; AI-written pull requests follow the repository's template; threads without a project (**Turn into project**); Markdown rendered and ZIP files listed in the file viewer.
- **More drawn by Atrament** — the journal, database views, the calendar's views, search results, the task list, sounds and videos (behind its settings).
- **Search in more documents** — spreadsheets, ODP presentations, PPTX speaker notes.
- **Invitations answered** — **Your answer** in an event's dialog.
- **Flashcards, typed** — **Type the answer**; the review algorithm in the notebook's settings.
- **Photo and scan** — `/Photo` (the camera's photo at the caret) and `/Scan document` (photos of pages as one PDF: corners found and corrected, straightened, a scan's look).
- **A GitHub notebook's history** — **Version history** lists the repository's commits of a page; **Commit by itself** commits a while after the last edit.
- **Database views in Atrament** — `view:board`, `view:calendar` and `base` blocks drawn by Atrament; a click on a table's cell edits it.
- **PDF pages in the file viewer** — Code mode's Files tab.
- **Two computers, one project** — projects of two computers with the same id both listed on the phone.
- **FSRS fitted to you** — **Fit to my reviews** in the flashcards' settings, `brulion-cli card fit`.
- **The notebook's own dictionary** — `.brulion/dictionary.txt`, synced.
- **Extensions replace views** — `b.app.replaceView`.
- **Reminders of subscribed calendars** — an ICS subscription's **Ring the reminders of events**.
- **Calendars from the command line** — `brulion-cli calendar add`, `edit`, `delete` (and the MCP tools).

**Changes**
- **Photos the right way up** — a photo stored sideways (EXIF orientation) is shown upright everywhere, and search's boxes in it sit where you see the words.
- **Subtasks moved in another app** — a CalDAV task moved under another task (Tasks.org, Thunderbird) moves in your notes too; a series changed "from this one on" shows its new repetition from then on.
- **Free/busy of the people invited** — a CalDAV account asks it through its scheduling outbox (not shown in the event's dialog yet).
- **Large files without large memory** — a device's sync folder copies large files in pieces; a Joplin JEX is read file by file.
- **A photo for the AI chat survives** — it stays with the message's draft when Android closed the app while the camera was in front.

**Fixes**
- The model on the device writes reminders' `⏰` again (it wrote `⭐`).

## 0.32.0 — November 26, 2026

**New**
- **Clone a repository in Code mode** — **Clone a repository…** (in the projects' menu, the empty states and the palette) makes a project of a repository that is not on this computer yet, as in T3 Code: one of your GitHub repositories (listed through the GitHub CLI), `owner/name`, any git address or a repository's page. It clones in the background into `~/.brulion/projects/<name>` or a folder you pick (**Settings → Extensions → Code mode → Cloned repositories** changes the default), tries https when ssh cannot sign in (and the other way round), and opens a new thread in the project when it is done ([[Code mode#Projects]]).
- **The notes back from the server** — when every synced note vanishes from the notebook folder (a lost memory card, a folder emptied by another program), sync still pauses instead of deleting them on the server, and the Sync center now offers **Download the notes from the server** (**Copy the notes from the folder** for a phone's folder): one sync that works like the very first one — the notes come back and nothing is deleted on either side ([[Sync]]).
- **Atrament, to try** — Brulion's own way of drawing its interface, meant to take over from Qt Quick one view at a time and to need less memory: **Settings → Extensions → Code mode → Draw terminals with Atrament** draws Code mode's terminal on the graphics card, and **Settings → Editor → Draw the editor with Atrament** draws pages — for reading only so far: text, headings, quotes, lists and tasks, with links that open and task boxes that tick; other blocks keep their place empty. Both stay off until you turn them on.

**Fixes**
- **Add a project…** in the palette opens the folder picker (it did nothing).

## 0.31.0 — November 26, 2026

**New**
- **Code mode — your coding agents in your projects** — Claude Code, Codex or OpenCode works in threads of a project of yours, as in T3 Code: a thread in its own git worktree from a branch you pick (a pull request too: `#123`), the project's scripts from its `t3.json`, a terminal for each thread with splits and search (PowerShell or cmd on Windows), Ctrl+P and search across the project's files, `@` to hand the agent a file, and a notification when a thread needs you. Switch with the rail's top button or the palette ([[Code mode]]).
- **Changes, commits and pull requests** — the Changes panel shows what a turn, the uncommitted work, the branch or a commit changed; stage, unstage or discard a file or a hunk, commit the files you tick (the message written by AI if you like), push, open a pull request — also to another base or from a fork — and undo one turn or go back to before it.
- **Work you can follow** — above an agent's answer a folded log ("Worked for 25 s · 1 file changed · 1 command run") opens to the plan and the tool calls with their results and diffs; Ctrl+F finds text in a thread; **Edit from here** can put the project's files back too.
- **Threads from your phone** — a Code mode thread goes on from the phone through the computer that shares its agents: the turn runs there, in the project, and the phone shows its changes.

**Changes**
- **A third of the memory** — Brulion takes about 130 MB fifteen seconds after the start instead of about 400 MB, and about 140 MB with its window hidden; with 10,000 notes about 280 MB instead of 700 MB. Views, dialogs and menus are made when first used and let go when hidden, and the index is a third smaller.
- **Extensions on the command line read the notebook's settings** — in `brulion-cli extension run`, `b.app.get` and `b.app.settings()` see the notebook's own settings.

## 0.30.0 — November 25, 2026

**New**
- **A model of your own** — **Add a model file…** (under the three models on the device) takes a GGUF file of another model — Qwen3, Llama 3.2, Gemma 3, Phi-4 mini, SmolLM… Brulion reads what the file says of itself first and tells you why when it cannot use it; it writes to it in its chat format (ChatML, Llama 3, Gemma, Phi, Mistral, DeepSeek), lets a model that thinks think and keeps its tool calls to the assistant's tools by a grammar. **Fewer tools for small models** in the assistant's settings gives a small one 8 tools instead of 12 ([[AI#A model of your own]]).
- **The model on the device on more systems** — the AppImage (x86_64, aarch64) and Windows carry llama.cpp and whisper.cpp: the model on the device, search by meaning and transcripts work there too, none of them loaded before its first use. On Android a model answering or downloading goes on with the screen off and behind another app (a foreground service with its notification).
- **Text while recording** — the words show under the recorder as you speak, and in the AI chat's field while you dictate; a longer recording becomes paragraphs of whole sentences, each starting with the moment it was said (`[[Lecture.m4a#t=83|1:23]]`, a click plays it from there) ([[Audio, video and voice notes]]).
- **A side question** — `/btw` and a question, or the speech-bubble button next to the conversation's name, asks beside the conversation in a **side chat** that knows it; **Bring into the conversation** brings the answer in.
- **Agents that wake their parent** — an agent can let a sub-conversation wake it instead of waiting: its end comes back as a message ("↩ Sub-conversation … answered:").
- **Archived by themselves** — **Settings → Extensions → AI → Archive conversations untouched for** puts away conversations older than a day, three days, a week or 30 days (pinned, answering and waiting ones stay).
- **A secret the agent asks for** — a token, a password, a PIN or a key is asked for in a **private card** of the conversation, never in the chat; the agent gets it as a file only you can read, deleted when its answer ends ([[AI#A secret the agent asks for]]).
- **Webhooks** — **Also start it by a webhook** in a scheduled conversation's **Edit…**: a `POST` to its own address starts it (GitHub, Home Assistant, cron, iOS Shortcuts; on this computer, in your tailnet or through a proxy of yours) ([[AI#Webhooks]]).
- **What an agent used** — the row of Claude Code and Codex in **Settings → Extensions → AI agents** says what it used today and in 30 days, and **Usage…** shows it day by day for 7, 30 or 90 days, per model and project, with the cost of the same tokens on the API; also `brulion-cli acp usage`.
- **The assistant changes the app** — with a model on the network the assistant also changes Brulion itself when you ask: the theme, the font size, an accent, a button in the top bar, opening a view.
- **An agent on another computer changes the app on the phone** — with **Let it change the app while it runs** in the agent's **Edit…**, its tools on the computer change Brulion on this device while it answers and look at it in screenshots (through `brulion-cli acp serve`).
- **Pictures in the browser** — the AI chat's paperclip picks pictures in the browser version too.

**Changes**
- Whisper (speech recognition) computes with fewer threads on a busy processor, so a transcript no longer slows the rest of the computer.

## 0.29.1 — November 24, 2026

**New**
- **HTML export with a password** — exporting a page, a folder or the notebook as an HTML document has a **Protect with a password** switch: the file is encrypted (AES-256, the password typed twice) and opens with the password in a current browser, also from a disk or an e-mail. A forgotten password cannot be recovered ([[Import and export]]).
- **Pictures in a dark theme** — a picture lies on a light, dimmed backing, so transparent diagrams and scans with dark lines stay readable; an opaque photo covers it. **Settings → Editor → Light background under pictures in a dark theme** turns it off, and **Note options…** sets it for one note (`picture-backing`, in Polish `jasne-tlo`).
- **Far less memory for pictures** — a picture is decoded at the size its frame shows it, and only while it is in or near the view: a page of 40 phone photos takes about 0.5 GB at most instead of 2.1 GB and scrolls without stalls. Memory freed is given back to the system once the app is quiet.

**Fixes**
- The AI chat on a phone fits the screen again: the chips of an agent conversation wrap instead of pushing the messages, the message field and Send past the right edge.
- Small leaks: two dialogs, an extension notification's button and two lists that were never cleared.

## 0.29.0 — November 23, 2026

**New**
- **The AI chat grows up** — write on while it answers (messages wait in line, **Send now** with Ctrl+Enter), **Edit from here** and **Fork from here** on a message, **Quote**, how much an agent may do without asking (per conversation), the files a turn changed with **Undo these changes**, agents that hand work to other agents, conversations on a schedule ("every day at 7:30"), Claude Code's and Codex's subscription limits beside the agent, dictation on the computer, and charts, Mermaid diagrams and formulas drawn in answers. The list has pinned and archived conversations, a search through the messages and badges for the ones that need you.
- **Report an AI answer** — **Report response…** in an answer's menu: pick a reason, see and edit the report, then send it — or only hide the answer.
- **Reminders in words** — a reminder in the block you edit reads "tomorrow 18:00", has its menu (snooze, change, remove) and the caret steps over it as one character.
- **Tables by keyboard** — the arrows and Tab move between cells; Shift+arrows select cells to copy, cut, clear or paste (TSV, CSV, Markdown tables); a database view's field moves with Tab and the arrows too.
- **Dataview: inline queries and calendars** — `` `= this.file.name` `` shows its value, and a `CALENDAR` query is a month of your pages.
- **Search inside documents** — the whole-notebook search reads Word (DOCX), PowerPoint (PPTX), OpenDocument (ODT) and EPUB files too (`in:documents`).
- **Password-protected websites** — publishing can encrypt every page and picture; visitors open them with the password, in their browser.
- **Calendar events ring** — the alarms of CalDAV events ring like your reminders; a series changed "this and following", subtasks moved under another task, `brulion-cli calendar`.
- **Themes as pages** — a page with a ```` ```theme ```` block is a theme you pick in **Settings → Appearance → Themes**, synced with the notebook and shared as a file; **Save the look as a theme page**.
- **Spelling everywhere** — underlines in Markdown source mode (Ctrl+E) and in the blocks you are not editing, with the same suggestions.
- **Note options** — **Note options…** in a page's menu: line numbers in code blocks, frames around pictures, the text width and whether its tasks show in Tasks, for that note alone (page properties, synced with the file). For the whole device: **Settings → Editor → Line numbers in code blocks** and **Frame around pictures** (pictures now sit on the page's colour, without a frame).
- **Flashcards** — the Spaced Repetition plugin's settings (separators, an end-of-card marker, bold and curly clozes, folders as decks) belong to the notebook, and notes tagged `#review` are reviewed as a whole.
- **Vim keys** — Ctrl+A / Ctrl+X on numbers, sentences, H M L, macros (`q`, `@`), `:g` and `:normal`.
- **Extensions** — `b.app.inputRule` (`->` becomes `→` as you type), `b.app.tagStyle` (a tint for blocks tagged `#pilne`), five more places for their buttons (a tab's menu, the folder tree, the phone's bottom bar, the keyboard's toolbar, sharing), the notebook's settings in `b.app.settings()`, and macros' values in Tasks, backlinks, query results and copied text.
- **Backups** — **Restore from a file…** (**Settings → Backups**) takes a Brulion backup from anywhere, also another notebook's, and says first what it holds; files of any size are restored in little memory, and the browser compresses big files in its backups too.
- **And more** — formulas from articles in the Web Clipper, Polish instructions for 144 exercises in the gym, a Google Play build that syncs a folder you pick, big attachments synced and imported in little memory, the phone's settings as a plain list.

**Fixes**
- A dialog closed over a page no longer gives the keyboard to the hidden Journal.
- Code blocks in extension views lose their fences and wrap.

## 0.28.1 — November 22, 2026

**New**
- **Search by meaning** — **Settings → Search → Search by meaning** finds notes by what they mean, not only by their words: "apple cake" finds "Szarlotka babci", an English query a Polish note. The first time it downloads a small model (Multilingual E5 Small, 126 MB) that then runs on this device, offline. Off by default; on the computer and Android ([[Search#Search by meaning]]).
- **Names beside the views** — on the computer the rail of views widens when the pointer rests on it: the notebook's name, each view's name with its badge and shortcut, the sync status. It opens over the page panel, so nothing moves, and narrows when the pointer leaves; Tab widens it too. The views come in groups split by lines, the selected one in the accent's tint with a pill at the edge. **Settings → Appearance → Layout → Names beside the views' icons** turns it off (the names show in tooltips again).
- **"Ink"** — a warm, charcoal dark background with warm, paper-white text: **Settings → Appearance → Dark background → Ink** (also `--surface ink` and `b.app.settings`).
- **Browser-like tabs** — on the graphite and ink backgrounds the active tab has rounded corners and joins the page as in a web browser.
- **The sidebar button stays put** — hiding the page panel no longer moves its button: the panel slides away under the rail and comes back the same way, at the width you left it.
- **Tabs scroll into view** — a new tab (Ctrl+T) or a chosen one scrolls into view; ‹ › at the bar's ends when the tabs don't fit.
- **On the phone** — the editing toolbar goes away with the keyboard (Back, the keyboard's own key) and comes back with a tap on the text; a new AI conversation's suggestions scroll in place of the messages, so the message field stays above the keyboard; tables in AI answers show as tables.

**Fixes**
- An older save of what search by meaning had read could land after its notebook closed, over a newer one.

## 0.28.0 — November 22, 2026

**New**
- **A new look** — graphite instead of black: layers of grey, softer shapes and the accent on each view's main button (black and blue-grey stay: **Settings → Appearance → Dark background**). On a phone: a floating navigation bar that names the view you are in, the notebook's round mark in place of ☰, the drawer's icons with names, the page menus as sheets from the bottom edge, the settings as a list of sections; reading mode and the side panel in **⋮**. Shorter texts in the settings, the journals and templates folders shown as Journal and Templates.
- **Interface size** — **Settings → Appearance → Interface size**: Automatic (larger on large screens — a 1440p monitor 115 %, 4K at 100 % 150 %) or 90–175 %; also **Larger interface** (Ctrl+Alt+=), **Smaller interface** (Ctrl+Alt+-) and **Interface size: automatic** (Ctrl+Alt+0) in the palette. On the computer; phones keep their sizes.
- **Share agents with the phone** — **Settings → Extensions → AI agents → Share agents with the phone**: the computer runs its agents for your other devices on the notebook it has open and shows the pairing QR code. In a tailnet the address comes from Tailscale, the phone finds the agents in the notebook's settings (**Add** beside each) and your own devices pair without a code ([[AI#An agent on another computer]]).
- **The agent works while the phone sleeps** — on Android a quiet notification ("Claude Code is answering…", with **Stop**) keeps the answer coming with the screen off; the agent's question waits for the phone (an hour, `acp serve --question-wait`).
- **Brulion's assistant in Zed and JetBrains** — `brulion-cli acp agent` ([[Command line and AI agents#Brulion's assistant in your editor]]).
- **claude.ai and ChatGPT from the app** — **Settings → Extensions → claude.ai and ChatGPT** runs the remote MCP server while Brulion runs.
- **The app as code** — `b.app` lets extensions set the theme and settings and add buttons and entries to the app's bars; AI agents change the running app live, each change undoable ([[Extension API]]).
- **The gym's exercise pictures**, fetched when an exercise opens.
- **Tables** — `<br>` in a cell breaks its line (a header up to three lines); a scroll bar under a table wider than the page.
- **AI agents' options** say what they set: "Model: Opus 5.5", "Effort: high", "Mode: auto"; an Off/On option is a switch (**Fast mode**).

**Fixes**
- A rare crash when quitting (a list still being built as the window closed).
- The autosave after typing in Markdown source no longer pauses the window.

## 0.27.0 — November 21, 2026

**New**
- **Your AI agent on the phone** — the AI chat on the phone (and in the browser) can be answered by Claude Code, Codex or OpenCode running on a computer of yours, with your subscription: `brulion-cli acp serve` runs the agent there, in that computer's copy of the notebook (with `--nextcloud` kept in sync before and after every turn; on NixOS the service `services.brulion-acp`). Pair once: scan the QR code `brulion-cli --format text acp pair` shows with the phone's camera and tap **Pair**, or **Settings → Extensions → AI agents → Add → An agent on another computer…** with the address and the code. Everything of an agent in the chat works the same, while its files, commands and Brulion's tools are that computer's. The phone may sleep meanwhile, and when Android ends Brulion during a turn, the agent finishes on the computer and the answer comes in when Brulion starts again. Reach the computer only in your own network (a tailnet, a VPN): [[AI#An agent on another computer]].

## 0.26.0 — November 20, 2026

**New**
- **AI agents in the chat (ACP)** — **Settings → Extensions → AI agents → Add** sets up an AI agent you run on the computer: Claude Code (`npx -y @agentclientprotocol/claude-agent-acp`), Codex, Gemini CLI, OpenCode or **Another agent…** with a command of your own; **Check** starts it in the notebook's folder and says whether it answers and with which model. Chosen as who answers a conversation, it answers over the Agent Client Protocol and signs in by itself, so your Claude Pro/Max or ChatGPT subscription works. It reads and changes the notebook's files through Brulion (never outside the notebook, never an encrypted page), runs commands as terminals whose output shows in the conversation, and gets Brulion's tools through `brulion-cli mcp`. The conversation shows its plan and its steps, a file's change as a diff, and its questions (**Allow**, **Reject** …; a message with **Open** when you are elsewhere); its model, mode and effort are chips above the conversation, remembered for its next sessions, with the context it uses and what it cost; `/` lists its commands; **Stop** cancels its turn and its commands. A conversation resumes its session after a restart, a new one when it changed meanwhile, and a deleted one closes it. Desktop only.

## 0.25.0 — November 20, 2026

**New**
- **Flashcards** — a note tagged `#flashcards` (or `#fiszki`) is a deck: `Capital of Peru::Lima` is a card, `:::` makes two (both ways), a line `?` makes a card of several lines, and highlighted text (`The highest are ==Rysy==`) and Anki's `{{c1::…}}` make clozes; Logseq's `#card` blocks work as they are. Brulion asks each card just before you would forget it, scheduled with FSRS (as in Anki): **Flashcards** in the sidebar lists the decks by tag, page or folder with what is due today, a session grades a card **Again**, **Hard**, **Good** or **Easy** (1–4, **Undo** with U), and **Statistics** shows the days, the share remembered and the reviews to come. Each review is saved next to its card in the Spaced Repetition plugin's or Logseq's own format; `brulion-cli card due` and `card review` let an agent quiz you. See [[Flashcards]].
- **Canvases** — `.canvas` files in the open JSON Canvas format of Obsidian Canvas: text cards, notes (the whole page or a section), pictures, drawings, PDFs, files and web addresses on an endless board, grouped and connected with lines — **New canvas** in the palette, the pages menu or a folder's menu; a double click adds a card, a page dragged from the sidebar becomes one, and dragging from a card's side connects it. A canvas made in Obsidian opens as it is, and Brulion changes only what you change. Its notes and links are backlinks and in the graph, search finds its cards, a rename rewrites the canvases that show the page, sync merges a canvas card by card (**Merge canvases** in the sync center when it cannot), and **More** exports it as a PNG or SVG picture. See [[Canvas]].
- **Database views** — query blocks filter by the properties of pages and blocks with two colons — `cost::>100`, `status::"in progress"`, `due::today..+7d`, `owner::[[John Smith]]`, `due::none`, `-status::done` —, sort and group by them, and show the results with `view:table`, `view:board`, `view:gallery`, `view:calendar` or `view:list`: a cell you click changes that one property in its page (Ctrl+Z, or **Undo** in the message), a card dragged to another column or an entry to another day writes its new value, `columns:` adds formula columns and `summary:` sums and averages. See [[Queries]].
- **Obsidian Bases** — a `.base` file opens as a page with its views (table, cards, list, board), filters, formulas, sorting, groups and summaries as in Obsidian; a note shows a base's view where it embeds it (`![[Books.base]]`, `![[Books.base#Reading]]`) or in a `base` code block. Editing a cell or dragging a card writes the note's property, and a new sort or set of columns is written back into the base. `brulion-cli query` and `brulion-cli base` print these views as tables. See [[Queries]].
- **Other calendars** — **Sync center → Calendars** (or **Manage calendars…** in the calendar) subscribes to a calendar by its address (`https://…`, `webcal://…`; Google Calendar's secret iCal address) — read-only, fetched every 1, 6 or 24 hours — and connects CalDAV accounts — Nextcloud, Fastmail, iCloud, Radicale, Baïkal…: their events show in the calendar in their colours (**New event…**, **Edit** and **Delete** in a CalDAV calendar, **Note in the journal** in any), and their tasks become task lines on the calendar's page, synced both ways: the status, the dates, the priority, the repetition, the reminders and the tags. When many synced tasks would go at once, nothing is deleted until you confirm it. On Android the background check syncs them too. See [[Journal, calendar and templates]] and [[Sync]].
- **Encrypted notes** — **Encrypt selection…** in the text's menu (or `/encrypt`) turns text into a locked chip, **Encrypt page…** turns a page into a `.mdenc` file (**New encrypted page…** in the palette makes a new one): in the file, on other devices, on the server and in backups there is only scrambled text, AES-256-GCM in the formats of Obsidian's Meld Encrypt plugin, so the same notes open there with the same password. A password you typed is remembered for 5 minutes (**Settings → Privacy**: 1 minute to 1 hour) and never written anywhere; search, tasks, reminders and publishing leave encrypted text out. A forgotten password cannot be recovered. See [[Privacy and encryption]].
- **App lock** — **Settings → Privacy → Set a PIN…** (4 to 16 digits) puts a PIN in front of the whole app; on Android **Use the phone's lock** takes your fingerprint, face or screen lock instead (the browser has the PIN only). It locks when Brulion starts, after you leave it (at once or after a while) and on a computer after a while without input; **Lock Brulion** in the palette locks at once. While it is locked nothing of your notes shows, the encrypted notes lock too, Android's widgets say "Brulion is locked" and the recent apps show no picture of it. See [[Privacy and encryption]].
- **Search in PDFs and pictures** — the whole-notebook search (Ctrl+Shift+F) also reads the text of the notebook's PDFs and pictures, in the background, on the device: a PDF result names its page and opens at it with the words highlighted, a picture opens with the words framed and its **Recognized text**; **Attachments** under the field and `in:pdf`, `in:pictures` (`w:pdf`, `w:obrazy`) narrow it. **Settings → Search** turns on text recognition (OCR) of scans and photos with Tesseract — built into the Nix package with Polish and English; on other Linux systems and on Windows install Tesseract. On Android PDFs are read from Android 15, without OCR; the browser version does not read attachments. See [[Search]].
- **Audio, video and voice notes** — `![[Lecture.mp3]]` or `![[Trip.mp4]]` is a player (MP3, M4A, WAV, Ogg, Opus, FLAC, 3GP; MP4, WebM, OGV, MOV, MKV): speed from 0.5× to 2×, full screen for a video, one at a time, and a recording plays on in a small bar while you go elsewhere; `#t=1:23` starts at a moment, and **Copy link to 1:23** copies such a link. `/Voice note`, the microphone above the phone's keyboard, **Record voice note** in the palette or quick capture records into the attachments folder (`Recording 2026-11-20 18.30.m4a`), and with a speech model downloaded (**Settings → Extensions → Speech**: Base 78 MB, Small 252 MB, Large Turbo 547 MB) Brulion writes down what was said right under it, on the device, with OpenAI's Whisper; **More → Transcribe** does it for any recording. Players on Linux, Windows and Android (the browser opens a recording in a new tab); speech to text in the Android app and the Nix package. See [[Audio, video and voice notes]].
- **AI in the editor** — with the AI assistant on, select text (or put the cursor in a block, or select blocks) and choose **Rewrite…** — **Shorter**, **Clearer**, **Fix spelling and grammar**, **More formal**, **More casual**, a translation or your own words —, **Continue writing** or **Summarize**: in the text's or the block's menu, the palette (**AI: Rewrite…**, Ctrl+Shift+A) and behind the ✨ on the phone's toolbars; in source mode too. You see the answer as it is written and, for a rewrite, what changes word by word; the note changes only with **Replace** or **Insert**, and one **Undo** takes it back. See [[AI]].
- **The AI chat grows** — several conversations answer at once (the model on the device one after another); the paperclip adds pictures (a file, a pasted or dropped picture, **Take a photo** on the phone); on Android the microphone dictates; every message shows its time; a conversation's menu renames or deletes it, with **Undo**; a conversation too long for a small model is read from a later question on, with a line where that starts; the model's thinking is folded to one grey line. An extension's command with `chat = true` can answer instead of the assistant (**Answers: …**). See [[AI]].
- **Pictures for Brulion's own model** — Brulion Assistant 1.7B and LFM3 1.7B read text only: with LFM3-VL 2B downloaded too, Brulion loads it for a picture in their place (a few seconds more) and goes on with the chosen model afterwards — one model in memory at a time. The settings say which model looks at pictures for the one you chose. See [[AI]].
- **Your notes in claude.ai and ChatGPT** — `brulion-cli mcp serve` is a remote MCP server over HTTPS for the custom connectors of claude.ai (also in the Claude app) and ChatGPT: set a password with `brulion-cli mcp password`, start the server behind a reverse proxy or a tunnel (Tailscale Funnel, Cloudflare Tunnel), add its address with `/mcp` in the app and sign in; the sign-in page lets the app only read or also write, and deleting pages stays off without `--allow-destructive`. `mcp clients` lists the connected apps, `mcp revoke` disconnects them. On NixOS: the hardened service `services.brulion-mcp`. See [[Command line and AI agents]].
- **Publishing** — **Publish**, the third tab of **Import and export** (also **Publish…** in a page's menu, **Publish folder…** in a folder's, on a tag's overview and in the palette): a page, folders, tags or the whole notebook — with the pages they link to if you like — as **Web pages** (a page per note, an index, tag pages, backlinks, a search box) or **One document**, to GitHub Pages, a Nextcloud folder with a public link (with a password and an expiry date if you like), a WebDAV server or a folder. **Preview** lists what would change and every page left out with the reason; a publish sends only what changed (on GitHub one commit), a file someone changed at the target is replaced only when you say so, and **Unpublish…** removes it all. Pages with `publish: false`, encrypted pages and fragments, hidden folders and conflict copies are never published. `brulion-cli publish` does the same. See [[Import and export]].
- **Brulion Web Clipper** — a browser extension for Chrome, Chromium, Brave, Edge (121 or newer) and Firefox (140 or newer): the article of a page, the selection, the whole page, a screenshot, a link or a picture goes into the notebook as Markdown with its pictures — a new page (in `Clippings`), today's journal or a heading's section, through a template (Brulion's own, in the style of Obsidian's Web Clipper or Joplin, or a page of your templates folder). Alt+Shift+B opens it, Alt+Shift+K clips at once. The browser hands the clip to `brulion-cli` on the same computer: **Settings → Application → Browser extension (Web Clipper) → Connect browsers**, or `brulion-cli clip install` (on NixOS `programs.brulion.webClipper`). It is not in the browsers' stores yet: its packages are among the release's files (`brulion-clipper-…-chrome.zip`, `brulion-clipper-…-firefox.xpi`). See [[Import and export]].
- **More imports** — **CSV** (Excel, LibreOffice, Google Sheets, Numbers…): a page per row with its cells as typed properties and an Obsidian base as the table, or one page with the table; the **Columns and properties** card maps the titles, the text and every column first, and exports of old Polish Excel, `;` separators and files without a header row are recognised. **Airtable** (a CSV with its attachments, or a personal access token), **Todoist** (projects as pages of tasks with sections, subtasks, priorities, dates, repeats, labels and comments — through the API token or from an export), **OneNote** (signing in to Microsoft with `Notes.Read`; not in the browser version) and **Apple Notes** (the Mac's `group.com.apple.notes` folder copied over). `brulion-cli import <file, folder or ZIP>` does the same, and `--dry-run` shows the plan. See [[Import and export]].
- **Automation** — `brulion://` links open a page (at a heading, a block or a line), a day's journal, a search or a view, or add a quick note, a task with its dates, text at the end or the start of a page, or a new page from a template: `brulion://task?text=Call%20mum&remind=tomorrow%206pm`. **Settings → Automation** makes a link and tries it. A link that writes shows "Write from a link?" first, unless it carries the notebook's automation key (kept on this device); a link never deletes or overwrites anything. Linux and Windows open them from anywhere (`xdg-open`, `start`), the browser after **Allow** as `web+brulion:` links, and a link in a note is clickable. On Android: Tasker, Automate and MacroDroid intents (with the key written in the background, also with Brulion closed, and a result broadcast), the Quick Settings tiles **Quick note** and **New task**, and shortcuts on the app's icon. `brulion-cli uri build`, `open` and `run`. See [[Automation]].
- **Extension macros and views in pages** — `{{ext:silownia/rekord Squat}}` in any note shows what the extension computes, always current (type `{{` to pick one; exports to HTML, PDF and Word show the value), and a template variable such as `{{silownia/plan Legs}}` fills a template when it is used. A `view` code block draws an extension's view inside a page (**View: …** in the slash menu), and a view can be a section of the side panel beside pages or journal days — the habits show the day's checks there. Views get text fields, selects, sliders, dates, switches and progress bars, and Luau code is coloured in `luau` blocks and in source mode. See [[Extensions]] and [[Extension API]].
- **Extension engine** — reactions hear other extensions' changes (`by`) and new events: `"task"`, `"journal"`, `"open"`, `"day"`, `"timer"`. An extension keeps settings of its own (`b.settings`, **Settings** beside it in **Settings → Extensions**), starts a timer (`b.timer`) that counts under the top bar and ends with a notification — on Android also with Brulion closed —, shares code through `b.require`, gets the selected text as `ctx.selection` and keyboard shortcuts (`key =`, **Settings → Keyboard shortcuts**), and can be copied into another notebook. On a computer and on Android Luau's type checker reads the code on every save and shows a warning with its line ("runs · 1 type warning, line 14: …"); `--!strict` checks your own annotations too. New `b` functions change single blocks and lines (`b.insertBlock`, `b.setTask`, `b.setProperty`, `b.replaceLine`…), find pages and blocks by property and compute dates (`b.addDays`, `b.weekday`…). `brulion-cli extension diff`, `settings` and `copy`. See [[Extension API]].
- **Gym** — the **Exercise catalog** of 879 exercises (Brulion's 51 and free-exercise-db, public domain) to search in English or Polish and narrow by muscle, equipment and kind, with muscles and instructions, added to today's workout or as a page; **Volume**: sets × reps × weight per muscle and week (primary muscles the whole, secondary ones half), against the weeks before, with a chart and a heat map; **Weight**: weigh-ins as `- 82.5 kg 18% morning #weight`, a trend and its change over 7 and 30 days (`{{ext:silownia/waga}}` anywhere); kg or lb in its settings. Every exercise of **Today** is a card of the same three lines, and on Android the rest timer's notification comes with Brulion closed too. See [[Gym]].
- **Vim keys** — **Settings → Editor → Vim keys** (or **Vim keys** in the palette, or the top of **Settings → Keyboard shortcuts**) gives the block editor and Markdown source mode Vim's normal, insert, visual and replace modes, with the mode in the status bar (`NORMAL`, `INSERT`): motions with counts, `f` / `t`, operators with motions and text objects (`ciw`, `da(`, `yip`), `dd`, `yy`, `p` and `P` on whole blocks, `o` / `O`, `>>` / `<<`, `J`, undo by change (`u`, Ctrl+R) and `.`, searches (`/`, `?`, `n`, `*`), `:s` and `:%s` (plain text), `:w`, `:q`, registers (`"a`, `"+` for the system clipboard), marks and folds (`za`, `zR`). Ctrl+R is redo, Esc leaves focus mode, and the app's own shortcuts keep working. See [[Keyboard shortcuts]].

**Changes**
- **Read and run** — an extension that is new or changed elsewhere is approved after you read it: the button shows its code — what changed since you approved it here, in green and red, or all of it —, what it may do and what it asks for anew, and **Run this version** approves exactly that version; when a sync changes it meanwhile, nothing is approved. See [[Extensions]].
- **Habits in Luau** — the habits are a built-in extension, like the gym: **Settings → Extensions → Habits** switches them off and on, and **The habits' code → Edit the code** puts their code into a page you can change (so do **The flashcards' code** and, under AI, **The assistant's code**). The view says how many of today's habits are done; a right click or a long press on a habit or a day offers done, skipped, no check, the journal and the definition; ← → and PgUp / PgDn turn the months and **This month** comes back; a habit Brulion doesn't understand or one written twice gets a card that says so, and the check-offs of two journal notes of one day both count. `{{ext:nawyki/seria Reading}}` shows a streak. See [[Habits]].
- **The start screen** — it fits a wide window (two columns, no scrolling at 1280×800) and puts **Recent notebooks** first, each with its folder and when you last opened it (a click or Enter opens it); a notebook whose folder is gone is marked "Folder not found" (or "Not available" when a network folder doesn't answer), nothing is created there, and **Remove from list** (×, Delete) takes it off — the folder itself is never touched. **Open notebook** opens or creates a folder (an Obsidian vault as it is), with **Import notes**, **Open from GitHub…** and **Try the sample notebook** below. Up to 12 recent notebooks are kept (was 8). See [[Getting started]].
- **A smaller APK** — the Android APK is less than half as big (about 51 instead of 117 MB): its native libraries are compressed, and Android unpacks them when it installs the app (some 40 MB more on the phone). The Nix package and the AppImage leave out the program's symbol table, a third of its file.
- **`--profile <name>`** — the app and `brulion-cli` take a profile on the command line; test runs (`--selftest-…`, `--screenshot`) use the profile "test" by themselves and no longer fill your recent notebooks.

**Fixes**
- **The AI chat's bubbles** — an answer with inline code, a tag or a date fills its bubble again; it shrank to a few letters a line.
- **Windows** — a PDF the search has read is closed at once, so a file manager or Syncthing can rename, replace or delete it; the file of a cancelled voice note is removed once the system lets go of it; the remote MCP server saves its sign-ins also while another program holds the file open.

## 0.24.0 — November 19, 2026

**New**
- **Brulion's own assistant model** — Settings → AI → On this device offers Brulion Assistant 1.7B first: LFM3 1.7B trained for the assistant's own tools, a 97 MB addition to LFM3 1.7B's file. It does more of what you ask (232 of 245 test tasks instead of 174) and answers at once, with a few dozen words instead of minutes of thinking. A device that already uses the former default model keeps it.
- **The AI chat as it is written** — the answer appears word by word, and before it what the model is thinking, in small grey letters; with the model on the device you also see how fast it writes ("16.7 tok/s", over the last two seconds). With Claude, an OpenAI-compatible server and the model on the device alike. See [[AI]].

**Changes**
- **Stop** stops the model too: the model on the device stops writing and a provider's connection is closed, so your next question does not wait behind the stopped answer.
- **The assistant no longer finds its own conversation** when it searches or lists your notes — it holds your question word for word, and a small model read it instead of your notes, losing minutes on a phone.
- **Less drawing while the AI answers**: the AI's spinners turn in steps, the ✨ on the top bar stands still while the chat shows the answer, and only the paragraph being written is laid out again — drawing the window sixty times a second took the processor from the model on a phone.
- **Smooth in big notebooks**: a note is saved in the background, and only what is on screen and what the change touches is refreshed — in a notebook of 10 000 notes the app no longer stops for about 0.3 s whenever you pause typing.
- **Faster to start and to open**: the app starts with a third of the objects it made before (dialogs and menus come when first opened), a page of thousands of blocks opens with 40 % less work and its linked references are made as you scroll to them, a big notebook loads its index with a third of the work, and the page switcher shows the recent pages at once.
- **Safer saving**: right before a save replaces a note it checks again that no other program changed it meanwhile (also on USB sticks and network drives with coarse file times), and the leftovers of an interrupted save are cleaned up.
- **Qt 6.12** — Brulion is built with Qt 6.12 on every platform (the browser version with Emscripten 5.0.5); on Linux with Clang, as on Android and in the browser: the app is 3 % smaller, `brulion-cli` 20 % and the AppImage 5–8 %.
- **A slow or hot phone** writes on: an answer of the model on the device ends only after five minutes without any progress, no longer five minutes after the question.

## 0.23.0 — November 16, 2026

**New**
- **AI chat** — talk to the AI assistant as in a messenger: your messages on the right, its answers on the left, and you go on asking — "And next week?", "Move the rent to Friday". While it works it says what it does ("Reading “Shopping”…"), and **Stop** ends it; a change it wants to make is asked in the conversation (**Allow**, **Allow every change of this question**, **No**); an answer that failed has **Try again**. On a wide window your conversations are listed beside the one you read. Every conversation is a page in the folder **AI/**, named after your first question — read it on the phone, search it, link it; its tasks stay out of your lists and a reminder in an answer never rings. See [[AI]].

**Changes**
- **The ✨ button** opens the chat: **New conversation** (the page on screen goes along), **New conversation beside the page** (in the side panel), **Conversations** and **Summarise this page** (a new conversation). The answers no longer go into today's note: the day's journal gets a link to the conversation. In the palette: **AI chat** and **AI: new conversation**.
- **The model on the device** keeps its threads on a phone's fast cores and reads the assistant's instructions only once: what it read of them stays on the device for the questions after, also once the model was loaded again.
- **Extensions**: `b.status("…")` says what a command waiting for an answer is doing (the chat shows it under the AI's dots); `palette = false` keeps a command out of the palette. See [[Extension API]].

## 0.22.0 — November 15, 2026

**New**
- **A model on this device** — choose **On this device** in **Settings → Extensions → AI**, press **Download**, and the AI assistant answers with no key, no account and no internet: nothing you ask leaves the device — on the phone too. Two models by Liquid AI: **LFM3-VL 2B** (1.2 GB) sees pictures, **LFM3 1.7B** (1.0 GB) reads text only and is the better one at searching the notebook. It is small and slower than a model in the cloud: a summary, a question about a note or the text of a photographed receipt go well, a long task with many steps may go astray; a fast phone answers in about half a minute. It takes about 2.5 GB of memory while it is loaded and leaves it ten minutes after its last answer. In the Android app and the Nix package for Linux; the AppImage, the Windows version and the browser do not have it yet. See [[AI]].
- **The AI looks at pictures** — ask about a photo, a scan or a screenshot in your notes ("What did I pay for milk? The receipt is in Shopping.") and the assistant looks at it, when the model can see: Claude, or LFM3-VL on the device. Extensions pass pictures to a model with `b.ai({ prompt = "…", images = { "receipt.jpg" } })`. See [[Extension API]].

**Changes**
- **A phone's screen stays on** while the model on the device answers or is downloaded: off the screen Android slows the app down and then stops it.
- **The event log** says of the model on the device how long it took to load, to read and to write each answer, and how a download went (**Settings → Application → Event log**).
- **Android backup** leaves a downloaded model out: on a new phone it is downloaded again.

## 0.21.1 — November 15, 2026

**New**
- **Numbers typed into the gym** — the number between **−** and **+** on the gym's "Today" (and in any extension view's stepper) is a field: tap it, type `82,5` and press Enter. **−** and **+** from a number between two steps go to the next step.
- **Sync with one click** — the sync icon at the bottom of the icon bar on the left syncs at once (Nextcloud or GitHub). A right click or a long press opens the sync center, and so does a click while a sync runs.

**Changes**
- **Typing in very long pages** — a letter typed into a block changes that block only: the page no longer checks its numbering, its blank lines and its end after every keystroke. In a page of 5000 blocks the page's own work per keystroke is about a tenth of what it was; ticking a task, indenting, undo and redo cost about half.
- **A sync with nothing to do** — notes that have the size and time of their last sync are no longer read and compared: a notebook of 10,000 files is checked in about 0.3 instead of 0.75 s (besides the server's answer), and a sync after a few changes takes about half as long.
- **Pages first** — the page panel of the sidebar starts with **Pages**, then **Favorites** and **Recent**. The order you chose in **Settings → Appearance → Layout** stays.
- **Sturdier builds** — every release is built with the protections Qt's own libraries are built with: a mistake in reading a damaged note stops the program instead of letting it run on. It costs 0–4 % in the parts that read and compute notes.
- **The AI assistant's confirmation** says when it shows only the beginning of a change and how many characters there are, and its text scrolls instead of ending after 18 lines. **Settings → Extensions → AI** says when the address is not encrypted (`http://` to another machine). See [[AI]].
- **Extensions** — a view whose function returns nothing, a text or a table that is no node is an error that names the extension and the view (it used to be an empty view); a `nil` among the children of `b.ui.column` or `b.ui.row` is left out; `b.pages` and `b.blocks` take only a table as a filter and refuse a date that is no day. A view that lists the pages of one tag is hundreds of times faster in a large notebook. See [[Extension API]].

**Fixes**
- **Hidden folders under every name** — the folders Brulion never syncs, backs up or indexes (`.git`, `.obsidian`, `.brulion`, `.trash`) are also left alone under the other names a system opens them by: `.GIT`, `.git.`, `GIT~1` and names with invisible characters. A server, a repository or a backup that named a file there could reach a program's settings.
- **Titles and tasks are text** — a page title, a task or a file name with `<…>` in it is always shown as written; some places of the interface could take it for formatting.
- **Servers** — an answer of a Nextcloud or WebDAV server is accepted only up to the size that was asked for (a server that goes on sending no longer fills the memory), a listing of folders without an end stops, and a redirect never sends your login on to another address or port.
- **Very long runs of accents** — a name or a link with thousands of combining marks no longer stops the app for minutes.
- **Extensions and trust** — an extension you approved stays approved when you edit it here; when a sync changed its code a moment before your edit was saved, the merged code now waits for **Run** instead of running unread. Code among a page's properties (the frontmatter) never runs. `b.replaceBlock` changes only the lines of notes: an extension allowed to write could rewrite other text files in the notebook's folder. A "change" reaction hears your edits and no longer what the extension itself wrote.
- **Android backup** — the system's backup and the transfer to a new phone no longer carry the passwords and tokens (Nextcloud, GitHub, AI): Brulion asks for them again on the new phone.
- **Other users of this computer** can no longer read the history and the search index of your notebooks (Linux).
- **Focus mode** — **Esc** leaves it again after the AI menu or the assistant's question was closed.
- **Command line** — `brulion-cli` shows a terminal the control characters a note may carry (escape sequences) as symbols; a pipe or a file gets every byte.
- **Brulion on your own server (NixOS)** — the app can no longer be shown inside another site's frame (`services.brulion-web.frameAncestors`).

## 0.21.0 — November 14, 2026

**New**
- **AI writes extensions** — ask the [[AI]] assistant for a new command, view or reaction ("a command that counts the words of today's note"): it reads how extensions are written, tries its code on your notes without changing anything, and with your yes writes the page into **Extensions/**. The code then waits for you like code from another device: read the page and press **Run** when you agree with what it does; every later change by the AI waits again. See [[Extensions]].
- **Extensions from agents** — `brulion-cli extension docs`, `list`, `show`, `check`, `run`, `eval` and `write` (also as MCP tools) let an agent such as Claude Code read the API, check a page, try a command, view or reaction (what it would write comes back as a diff) and write the page. See [[Command line and AI agents]].
- **`b.checkExtension(name, text)`** tries a page's text as an extension without saving it. See [[Extension API]].

**Fixes**
- **Nix packages** — `nix build .#brulion-cli` and the flake's checks no longer stop on a missing file.

## 0.20.0 — November 13, 2026

**New**
- **A note as a QR code** — **QR code…** in the page menu (**⋯**, on a phone **⋮**), in **More**, or **Share as QR code…** in the palette shows the note as a QR code: point another phone's camera at it and the note's text appears there — no internet, no account and no app on the other side. **QR code…** in a block's menu (or in **More** of a selection) shares only those blocks. **Markdown** gives the note as written, **Plain text** what "Copy as plain text" gives; **Include the title** puts the page's title first. A longer note is cut into a few codes of about the same size (**Code 1 of 3**, ‹ › or the arrow keys), twenty at most. See [[Import and export]].
- **Scripting documented** — two new pages: [[Extension API]] (everything an extension's code can call, the limits and the error messages) and [[Extension recipes]] (ten pieces to copy: commands, views with actions, reactions to saves and changes, a review written by a model). [[Extensions]] now says how the code runs, and [[AI]] shows a model with tools.

**Fixes**
- **The path on phones** — the page path on the top bar no longer runs under the buttons (such as **✨**) on narrow screens: when it is tight, the first parts go into **…**, and in the end only the page's title stays.

## 0.19.1 — November 13, 2026

**Changes**
- **Notes in Inter** — note text is now set in **Inter**, the interface's font, by default, in bold italic too; **Literata** stays in **Settings → Editor → Font → Serif**, and a font you chose before stays. See [[Getting started]].

## 0.19.0 — November 12, 2026

**New**
- **AI that knows your whole notebook** — **Ask the AI…** (the top bar's **✨**, or **AI: ask or ask to do…** in the palette) no longer sees only the page on screen: it searches and reads all your notes by itself — pages, the journal, tasks with their dates, tags, reminders — so you can ask "What do I have to do this week?" or "What did I write about the trip?". Asked to, it changes them too: it adds to a page or a day, creates or rewrites a page, changes a line or ticks off a task. **Every change waits for your yes**: a window shows what it would write — **Allow**, **Allow every change of this question** or **No**. The answer goes into today's note, with `✏️ Changed: [[…]]` naming the pages it changed. On a server of your own pick a model that supports tools. See [[AI]].
- **Ignore a page's tasks** — **Ignore tasks on this page** in the page's menu (**⋯**, on a phone **⋮**) keeps the page's checkboxes — a checklist to copy, a packing list, a book's notes — out of **Tasks**, the calendar, task queries and widgets: the page gets `tasks: ignore` (`zadania: ignoruj` with a Polish interface). On the page they work as before and their reminders still ring; **Show this page's tasks in Tasks** brings them back, and a query naming the page (`page:`) shows them. See [[Tasks]].
- **An agent of your own** — extensions get `b.search` (full-text search over every note), `b.query` (the query language: tasks, dates, tags, reminders) and `b.ai` with tools, which the model calls and the extension runs. See [[Extensions]].

**Changes**
- **Questions of extensions** — the lines of a question after its first show under its title (what a change would write); on the phone toasts move to the top while such a question is open, and "Asking AI…" shows once per question.

## 0.18.1 — November 12, 2026

**New**
- **Tap a date to change it** — a tap or click on a date marker (📅, ⏳, 🛫, ✅, ➕, ❌) opens the date window on it, with a calendar and a time — in notes, query results, embedded blocks, tables and the **Tasks** view (there the rest of a task's row still opens its note). The right-click / long-press menu stays. See [[Tasks]].
- **A separate reminder next to a date** — the date window's **+**, beside **Reminder** and **Alarm**, adds a reminder or an alarm right after the date, which stays: the window says the date stays, **Add** writes it, `Ctrl+Z` takes it away. A task has one due date, so a second one is not offered. A task with a date keeps its calendar button at the end of its line as a **+** for the same. See [[Reminders and alarms]].
- **AI a tap away** — while **Settings → Extensions → AI → AI assistant** is on, the top bar has a **✨** button, on the phone too: **Ask about this page…**, **Summarise this page** and **AI settings…**. In the journal it asks about today's note; the button spins while the model answers. See [[AI]].

**Changes**
- **Settings in tabs on the phone** — on narrow windows the settings' sections are tabs at the top, one section at a time, instead of one long list to scroll through.
- **A field above the keyboard** — a settings field near the end of a short section is scrolled above the on-screen keyboard again.

## 0.18.0 — November 12, 2026

**New**
- **Extensions in your notebook** — as in Emacs and TiddlyWiki, your notebook can carry its own code. A page tagged `extension` (or `rozszerzenie`) is an extension: the code in its `luau` blocks adds commands to the palette, views of its own and reactions to saves and changes, and everything around the code is documentation. Save the page and its code runs again at once; an error names the line of the page (the page's corner has a button to it) while the version before the error keeps running. Code that arrives from another device, a sync or an import runs on a device only after you approve it there (**Run** in the page's corner or in **Settings → Extensions**); what you write here in Brulion stays approved. **New extension** (Settings → Extensions, or the palette) writes a page with an example. **Settings → Extensions → The gym's code → Edit the code** turns the gym's own source into a page of your notebook that runs instead of the built-in one; **Restore** brings the built-in back. See [[Extensions]].
- **Luau console** — **Luau console** in the palette runs Luau with your notebook's API: `b.today()`, `#b.pages({})`, `b.blocks({ tag = "project" })`. Values show below, variables stay for the next line, ↑ and ↓ bring back what you typed, and whatever extensions print shows there too. **Run Luau block** runs the `luau` block under the cursor and shows its result.
- **AI, also on the phone** — **Settings → Extensions → AI**: Claude (an API key from platform.claude.com), any OpenAI-compatible API (OpenAI, OpenRouter) or a server of your own (Ollama, LM Studio, no key needed), the model and **Check**. The key stays on this device only. The **AI assistant** (switched on there) adds **AI: ask about this page** and **AI: summarise this page** to the palette: the answer goes into today's note under your question. Extensions with the `ai` permission can ask a model with `b.ai`. A Claude or ChatGPT subscription cannot be used by other apps; an API key is billed by use. See [[AI]].

**Changes**
- **Pages open faster** — a page is counted for the word count once, right after it shows, instead of twice before: a 5000-block page opens about a third sooner.
- **Gym** — the exercises of a workout (`- [ ]` items under a `#workout` item of a day) are no longer listed in Tasks; the item with the tag itself still is, and a query with `tag:trening` shows them all.

## 0.17.0 — November 11, 2026

**New**
- **Gym** — a training log in your journal, Brulion's first extension (written in Luau, a small sandboxed scripting language). Switch it on in **Settings → Extensions → Gym**. You write the sets as ordinary notes (`[[Squat]] 100 kg 5×5`, `BW+10 kg 3×8`, `5 km 27:30`), a page tagged `workout-plan` is a plan, and **Start a workout** writes it into today's note with the weights of the last session — heavier when every set was done. The **Gym** view has today's workout (tick an exercise off, − / + for the last set's weight and reps, add or remove a set, a rest timer with a notification) and the progress of every exercise (its record, a chart and its sessions). Everything stays plain Markdown. See [[Gym]].
- **A date, a reminder or an alarm** — the date dialog has a choice above the calendar: the date itself, **Reminder** or **Alarm**. This is the dialog of the calendar button on a task, **Pick a date…**, the **Due date** and **Scheduled** commands, a date chip's **Change date…**, and of dates in query results, tables, Tasks and the calendar. Choosing Reminder or Alarm asks for a time (the default reminder time from the settings) and writes `⏰ 2026-11-12 09:00` or `⏰! 2026-11-12 09:00` instead of the 📅 ⏳ 🛫 date, in its place and with its 🔁 rule; one Ctrl+Z takes it back. See [[Reminders and alarms]].

## 0.16.4 — November 11, 2026

**New**
- **Add a date to a task** — a task without a date has a small calendar button at the end of its first line: on a computer when you point at the task or edit it, on a phone while you edit it. The **Add date** chip on a row of Tasks does the same. Its menu has **Today**, **Tomorrow** and **Next week** (the first day of next week), each with its date, and **Pick a date…** for the calendar. The day is written at the end of the task's first line as its due date (`📅 2026-11-12`), and one Ctrl+Z (or **Undo** in Tasks) takes it back. Done and cancelled tasks, tasks with a date already (`📅`, `⏳`, Logseq's `SCHEDULED:`/`DEADLINE:`) and read-only pages have no button. See [[Tasks]].

**Changes**
- **Search ready for typing** — every time Search is shown (from the bottom navigation, a shortcut, or back from another view) its field has the cursor and the previous query is selected, so typing replaces it. On a phone the keyboard comes up at once.

## 0.16.3 — November 10, 2026

**Changes**
- **Views ready from the start** — a moment after the notebook opens and its index is ready, Tasks, Calendar, Journal, All pages and Search are built in the background, one at a time, so even the first switch to one is instant (it took 0.5–1 s on a phone). A view still being built is finished at once when you open it, and a view built this way takes the keyboard only when it is shown. Only the window's main pane does this; the split pane and a page's own window build nothing ahead.
- **Reminders in the block you edit** — a reminder `⏰ …` or an alarm `⏰! …` in the block being edited stays a chip in its colours instead of turning into plain text. A click or tap opens the date and time dialog and the cursor stays where it was; the change is undone with one Ctrl+Z. The chip shows the date as it is written in the note; in Markdown source mode and in table cells it is still text. See [[Reminders and alarms]].

## 0.16.2 — November 10, 2026

**Changes**
- **Links to files and folders** — a note or attachment that is a symbolic link is no longer listed, read or changed: a synced or copied link could make any file of yours part of the notebook. A link to a folder inside the notebook still works; a link to a folder outside it is followed only when *Settings → Notebook → Follow links to folders outside the notebook* is on. That setting is kept on this device only, never in the synced configuration, and it covers `brulion-cli`, the MCP server and Android's background sync too. A device that already followed such a link when it updated keeps it on, so nothing it showed disappears and sync deletes nothing on the server.
- **Limits against hostile notes** — tables, calculations, a `:LOGBOOK:` clock (a running clock counts at most 366 days), list nesting (exports and the clipboard keep 100 levels, deeper items follow on the last one), Dataview expressions and the values and results a query builds (copying counts as work too) are bounded far above anything real: a note made to freeze or crash the app stops with a message instead. Notes over 1 GB are not read, and an MCP request line over 16 MiB is refused.
- **Dataview** — only the rows a query shows are worked out (up to 74% less work), and reading `key:: value` fields no longer slows down on long notes. An error in a row that is not shown no longer fails the query.

**Fixes**
- Nextcloud: when the app password could not be saved or removed from the system's keychain, nothing said so; now a message does.
- Windows: a picture with another computer's address (`file://server/…`, `\\server\share`) is loaded only when it lies in an open notebook.
- The whole code was reviewed and simplified (smart pointers, C++20, Qt guidelines), with no change in what you see; it is a little faster.

## 0.16.1 — November 9, 2026

**Note**
- Version 0.16.0 was not published: its tests failed on the build servers. The app's self-test clicked a link on a page that was still returning to where it had been scrolled, and the drawing editor's test found the fault fixed below. Everything new in 0.16.0, described below, is available from this version on.

**Changes**
- **Views stay ready** — Journal, Pages, Search, Tasks and Calendar stay in their tab once shown: switching back to one is instant (building it anew took 0.5–1 s on a phone), and it comes back scrolled where it was. A view left this way ends its editing first. Other views are still made anew when opened.

**Fixes**
- On a busy device the buttons of a view that had just opened could lose their tooltips and stop changing colour: in the drawing toolbar the pen stayed highlighted after another tool was chosen. Qt's cleanup of unused memory, done in small steps since Qt 6.8, could take them for unused while the view was being built; Brulion now has it do its work in one go, as before.

## 0.16.0 — November 8, 2026

**New**
- **Notebooks on GitHub** — a GitHub repository, or one folder of a branch, is a notebook on every platform, the browser too, with no git: **Open from GitHub…** on the start screen takes the address of the repository or of a folder on github.com, and *Sync center → GitHub → Keep this notebook on GitHub* links the notebook you have. New versions arrive when the notebook opens, every 15 minutes while Brulion is in front and with **Get the newest version**; a note changed on both sides is merged line by line, and when that is impossible GitHub's version is kept beside yours in **Conflicts**. Your changes go back only when you ask: as a commit, or as a pull request from a branch of your own (in your fork when the repository is not yours). Public repositories need no account; to send changes, paste a personal access token — it is kept on this device and sent only to GitHub. See [[Sync#GitHub|GitHub]].
- **Dataview queries** — a code block with the language `dataview`, from a vault shared with Obsidian, shows its results instead of its code: LIST, TABLE with its columns and TASK, with FROM (tags, folders, links), WHERE, SORT, GROUP BY, FLATTEN and LIMIT, page fields, `key:: value` fields and Dataview's functions. Read-only, except that tasks can be checked off. Nothing runs as a script: `dataviewjs`, `CALENDAR` and functions with regular expressions say they are not supported. See [[Queries#Dataview queries from Obsidian|Dataview queries]].
- **Open in the browser** — the download page runs the browser version of the latest release itself, nothing to download (GitHub Pages host it next to the page); on a Mac, an iPhone, an iPad or a Chromebook it is the main button.
- **The documentation in the browser** — **Brulion Documentation** (the notebook switcher, Ctrl+Shift+B) is in the browser version too, offline, as on the desktop and Android.

**Changes**
- **Android: the alarm screen** — black (OLED pixels off), with the time large, the date, the reminder and its page, **Done** and **Open note** as chips, and at the bottom a slider: drag the bell left to snooze, right for OK. A tap alone answers nothing (the bell shakes), so a brush in a pocket does not silence it; letting go early springs it back. With TalkBack there are two plain buttons instead.
- **Import from Logseq** keeps the tasks' `:LOGBOOK:` drawers, so their clocked time and status history come along; the export to Obsidian leaves them out (Obsidian would show them as text). See [[Tasks#Time tracking|Time tracking]].

**Fixes**
- A journal day whose note was deleted (in the trash, by another program, by sync) no longer shows its text; edits not saved yet are still kept and saved again.

## 0.15.0 — November 8, 2026

**Note**
- Version 0.14.2 was not published: on Windows its tests found that a page shown again in its tab now returns to where it was scrolled a moment later — a fix of 0.14.2 —, which moved a link the self-test was about to click. The test now waits until the link is in view; nothing changes in the app. Everything new in 0.14.2, described below, is available from this version on.

**New**
- **Menus by keyboard** — the arrow keys walk every menu (context menus, the menu of a sidebar row from the Menu key, the top bar's **More**…) and Enter picks the item; closing a menu gives the focus back to where it was, an edited text keeping its selection.
- **Every command in the / menu** — a bare **/** (and the phone toolbar's Commands button) lists all the commands and scrolls; it starts with the kinds used most — Task: to do, Heading 1, Heading 2, Table, Reminder…, Due date…, File…, Image… — then text blocks, dates, inserts, data, and the other task statuses last.
- **Pick a day in the agenda** — a day's header in the calendar's agenda selects the day (a tap or click; Up, Down and Enter on a computer): its number gets the dark disc, the side panel shows it and on a phone the day's sheet opens, to add a task or reminder. The list stays where it is.
- **Android: Back zooms out first** — on a block you zoomed into, the system's Back zooms out one level at a time before it leaves the page; in the journal it goes back to the whole day.
- **A download page** — Brulion's page on GitHub Pages (the one with the F-Droid repository) opens with direct links to the latest release's files, with their sizes, and a big button for your system: Android, Windows, Linux or the browser version.

**Changes**
- **Reading mode is an eye** — the top bar's button, the page menu and the palette show an eye: the open book is the journal's again (on a phone the two sat one above the other), **Brulion Documentation** has a question mark, the side panel's “Open in the main view” the external-link arrow. See [[Document and outline#Reading mode|Reading mode]].
- **The month on a computer lists its entries again** — the month grid shows titled entries whenever the mouse is used and a cell is at least 72 px wide, instead of the phone's icons; in a narrow cell an entry shows its title without the time, which is in its tooltip and the day panel. Touch screens keep the icons.
- **Trash** — a row shows **Restore** and a **⋯** menu (also a right click or a long press) with **Delete for good…**; **Empty trash** is an ordinary button with red text, its confirmation stays red.
- **Confirmations name the item in a frame** — deleting a page and the like show its name as written, with its icon, in a frame above the message.
- **Asking before what can't be undone** — the sync history's **Clear history…** asks first; *Settings → Appearance* ends with **Restore the default look…**, which asks and says what it resets (the accent colour, backgrounds, text size, fonts, density, line spacing) and what stays (the theme, the layout, the text width). An item that deletes is the last of its menu, set apart by a line; “Don't repeat” and “No priority” are ordinary choices, not red.
- **Dialogs say what is wrong at the field** — the rename dialog marks a taken name at the field; the new folder dialog refuses the name of a folder that exists (in any letter case), a hidden name or a file in the way, and says why.
- **A new reminder in the calendar saves only a time you chose** — a time typed in the add dialog applies on Enter, when you leave the field or on Add, never while you type (“25:00” no longer became 02:00); for today the quick times already past are disabled and a past time is pointed out.
- **The PDF's Go to page** (Ctrl+G) takes the digits typed — the page shown is selected, the first digit replaces it — and a page the PDF has not is said at the field.
- **On a phone** — Search's filters take two rows (the scope alone on the first, Replace…, the folder and the number of results below), so the view no longer runs off the screen; a PDF search's long message (a PDF without text) takes its own line and × stays on screen; the accent colours fit one line (or two of the same length); Back from a sync conflict returns to the list of conflicts.
- **Drawing** — plain paper has a blank sheet instead of the rectangle's square, Duplicate its own icon, and Select and Shapes a small caret: a second click opens their menu.
- **Past days in the agenda** are said with colours instead of a fade, so their text stays readable.

**Fixes**
- Names in dialogs, tooltips, chips and empty states are shown as written: a page named with HTML tags (“<b>Ważne”) no longer came out bold, nor could pass for another name. A value with “<” no longer reads “&lt;” in a menu.
- Chart labels and series names show what the table shows, without `**`, `*` or link brackets.
- Tasks rows and habit cards sit in their header's column instead of hanging to the left.
- The sidebar's daily notes and the tab and window titles of days follow a language switch; the event log's tab is “Event log” and the views' tabs have their icons; key hints follow custom shortcuts, arrows shown as ↑ ↓ ← →.

## 0.14.2 — November 7, 2026

**Changes**
- **Reading mode on the top bar** — the **book** button that switches reading mode moved from a page header's buttons and the **More** menu to the top bar, on pages and the journal at every width; it is highlighted while reading mode is on. The page menu (**⋯**), the palette, **Ctrl+Shift+E** and *Settings → Editor* switch it as before. See [[Document and outline#Reading mode|Reading mode]].

**Fixes**
- The page icon dialog shows its emoji again — the grid of choices was blank.
- A folder in the top bar's path (a page in a folder) opens that folder in All pages again, not the list of all pages.
- Switching a journal day to source mode (Ctrl+E) opens it as a page in source mode again.
- **More export options…** in a page's export dialog opens the Import and export view with that page and format chosen again.
- Going back to a page scrolled only within its header (above the first block) returns to the same place.

## 0.14.1 — November 7, 2026

**Note**
- Version 0.14.0 was not published: its tests found that the scroll bar's new track, which a press pages, counted in the check of touch target sizes as a target of its own, 9 pixels wide. A scroll bar is no such target — the wheel, the keys and dragging the page do what it does — so the check now leaves its track out, as it does the bar. Nothing changes in the app. Everything new in 0.14.0, described below, is available from this version on.

## 0.14.0 — November 7, 2026

**New**
- **Reading mode** — pages and the journal for reading only: a tap or click follows links, opens pictures, PDFs and embedded notes, folds and zooms in, but never starts editing, so on a phone the keyboard doesn't pop up while you read and nothing changes a note by accident. You switch it with the **book** button next to the star in a page's header, “Reading mode” in the page menu (**⋯**), in the **More** menu or in the palette, **Ctrl+Shift+E**, or in *Settings → Editor*; Brulion remembers it on this device. Selecting and copying, find, a table's filter, the version history, export and print still work; whatever would change the note shows a notification with **Edit**, which turns reading mode off. See [[Document and outline#Reading mode|Reading mode]].
- **Wheel scrolling like in a web browser** — on a computer each notch of the mouse wheel scrolls the same distance (three lines), smoothly, however fast you turn the wheel; before, the distance depended on the speed, and quick notches scrolled less. A press on the scroll bar's track beside the thumb scrolls a screen towards the pointer, smoothly, and repeats while you hold it; Shift+press jumps there as before. Touchpad scrolling stays as it was.

**Changes**
- **Phone: the bottom navigation holds views only** — by default Journal, Pages (all pages and folders), Search, Tasks and Calendar. Quick capture is the **+** in the top bar, the sidebar opens with the menu button (three lines) or a swipe from the left edge, and the top bar's search field shows only when the bottom bar has no Search. The bar has the page's colour with a thin edge on top. You choose its five views in *Settings → Appearance → Layout*; views you chose before stay, with a fifth added. See [[Getting started#Sidebar|Sidebar]].
- **Calendar month on phones: icons instead of dots** — a day shows a small icon for each kind of open entry, most urgent first: a red exclamation mark — overdue, an amber bell — a reminder or alarm, a blue calendar — due, a violet hourglass — scheduled. Done entries get no icon, and a short grey line under the day's number marks a journal entry. See [[Journal, calendar and templates#Calendar|Calendar]].
- **Smoother scrolling of long pages** — a page of up to 1000 blocks (300 on phones and in the browser) creates all its blocks when it opens — the ones on screen at once, the rest in the background — so scrolling it no longer builds and drops blocks on the way. It takes a little more memory, about 0.1–0.2 MB a block.
- **A smaller app** — the Android app is 93 MB instead of 106 MB, the browser version 55 MB instead of 61 MB (17 MB to download instead of 18.5 MB) and the Linux program 68 MB instead of 78 MB.
- **Graph: more visible links** — the lines between notes in the graph and in the local graph are stronger and never thinner than one pixel, so in a large graph they no longer fade into the background.
- The side panel's tab on the right edge of a phone shows only its arrow, without the number of backlinks; the backlinks are listed in the panel.

## 0.13.1 — November 7, 2026

**Note**
- Version 0.13.0 was not published: its tests found that text written into a PDF with the new built-in fonts lost some characters — an em dash between words, “fi” — when it was copied or searched. Fixed in this version (below). Everything new in 0.13.0, described below, is available from this version on.

**Fixes**
- The built-in fonts no longer join letters into ligatures or swap a dash for a contextual one: text in PDFs made with them keeps every character when you copy, search or select it.

## 0.13.0 — November 7, 2026

**New**
- **The “Nocny” look** — the new default look: dark and dense, on true black (OLED screens save battery), with a **coral** accent; in the light theme the coral is darker. Coral is a new accent colour in *Settings → Appearance*; red and the other colours stay there. Reminders and alarms (`⏰`) are amber whatever the accent, so they never look like the accent or like overdue tasks in red. See [[Getting started#Appearance|Appearance]].
- **Built-in fonts** — Brulion brings its fonts: Inter for the interface, Literata for notes (the “Serif” choice) and JetBrains Mono for code, formulas and dates. Notes look the same on every device and in the browser; any installed font can still be chosen.
- **Side panel in sections** — the side panel folds into sections, each with its count: for a page **Outline**, **Backlinks**, **Unlinked mentions** and **Local graph** (the pages linked to and from it); for a day of the journal **Day plan** (the day's reminders and dates by the hour, with coloured bars), **Tasks** (open tasks due by that day, overdue ones in red), **A year ago** (that day's journal a year before), **Backlinks** and **Calendar**. A click on a section's title folds or unfolds it. See [[Links and backlinks]].
- **Side panel on phones** — a small tab on the right edge, with the number of backlinks, or the panel button in the top bar opens the side panel as a drawer from the right; a tap on the dimmed page, a swipe to the right or Back closes it. Android's back gesture leaves the tab alone.
- **Status bar** — on a computer a thin bar along the bottom of the window shows the sync status (green “synced”), the edited block (“Block 3 of 12”), the word count and the command palette's key.

**Changes**
- Tabs are square, with a coral edge on top of the active one.
- *All pages*: the journals folder (a journal's breadcrumb leads there) always lists its daily notes, in date order, and its row counts them.

## 0.12.1 — November 6, 2026

**Note**
- Version 0.12.0 was not published: on Windows, the PDF viewer's self-test saw a PDF reopened at page 2 end up on page 3 — fixed in this version (below). Everything new in 0.12.0, described below, is available from this version on.

**Changes**
- **Calendar from the tray icon with one click on Linux** — a click on Brulion's tray icon now opens the calendar on every desktop (before, only on Windows); *Settings → Application → Click on the tray icon → Window* brings back the window. Under Wayland on KDE Plasma (and other desktops with the layer shell) the calendar opens in the bottom-right corner of the screen, next to the panel, instead of wherever the desktop put it. See [[Journal, calendar and templates#Calendar from the tray icon|Calendar from the tray icon]].

**Fixes**
- The PDF viewer: a page jumped to before the real page sizes were read (a PDF reopened at its page, on a slow computer) stays the current page. Before, with pages of different sizes the view could end up on another page, and Back didn't return to the right one.

## 0.12.0 — November 6, 2026

**New**
- **Subtasks under their task** — the **Tasks** view lists a task's subtasks (the `- [ ]` items indented below it) under it, indented by depth and in the note's order, done ones too, in the task's section. A subtask more urgent than that section — overdue under a task for later, or open under a done one — stays on its own in its own section. Filters apply to subtasks as to any task. The home-screen widget on Android keeps a flat list. See [[Tasks#Subtasks|Subtasks]].
- **Folding subtasks** — a task with subtasks folds them with the arrow before its progress counter (**3/5**) or with Left / Right. Folding is only how the view looks: nothing is written to the file.
- **Documentation in English** — the in-app documentation is now also in English, and the documentation (“Brulion Documentation”) and the “Sample notebook” follow the interface language; there is a new English sample notebook. The English interface uses English examples (habits such as `habit:: every day`, repeat rules).

**Changes**
- On phones and narrow windows the ☰ button is always the first in the top bar, also with the keyboard open. On Android there is no back arrow: the system Back button or gesture goes through the same history.
- Smoother scrolling of pages: a block coming onto the screen lays out its text once instead of two to four times, and the scroll bar does about a third of the work per frame. Resizing the window on a page with 300 blocks takes 26 ms instead of 34 ms.

## 0.11.2 — November 6, 2026

**Note**
- Version 0.11.1 was not published: on Windows, the same editor test as in 0.11.0 still checked in one place whether the edited block was back on screen before the editor had scrolled it there, and the new test for deferred calls assumed an order of events that Windows doesn't guarantee — fixed in this version. Everything new in 0.11.0, described below, is available from this version on.

## 0.11.1 — November 5, 2026

**Note**
- Version 0.11.0 was not published: the release was held up by an editor test which, on slower build machines (Windows, Linux with extra memory checks), saw that after leaving a zoomed-in block the edited block didn't come back on screen right away. The editor's deferred scroll ran after other scheduled work instead of before it — fixed in this version. Everything new in 0.11.0, described below, is available from this version on.

## 0.11.0 — November 5, 2026

**Changes**
- The whole interface (more than 18,000 QML bindings and functions) is now compiled to C++ when the app is built, instead of being run by a JavaScript interpreter while the app is running. Nothing looks or works differently; it takes load off the processor when opening views, scrolling and typing, especially on slower phones.

## 0.10.3 — November 5, 2026

**Note**
- Version 0.10.2 was not published: the release was held up by two tests — an interface test where a tooltip covered a button, and a check of the command line in the Nix package — fixed in this version. Everything new in 0.10.0–0.10.2, described below, is available from this version on.

## 0.10.2 — November 5, 2026

**Note**
- Version 0.10.1 was not published: the release was held up by a stylus test in the browser that assumed a light drawing sheet, while the default look is now dark — fixed in this version. Everything new in 0.10.1 and 0.10.0, described below, is available from this version on.

## 0.10.1 — November 5, 2026

**Note**
- Version 0.10.0 was not published: the release was held up by two interface tests which, on slower build machines (Windows, Nix), clicked before the menu and the list of sections were ready — fixed in this version. Everything new in 0.10.0, described below, is available from this version on.

**New**
- **Intro on first launch** — a few steps you can skip: language, look, the permissions reminders need on this device (with a test notification) and the settings of your first notebook. You can run it again from **Settings → General → Run the intro again**. After updating from an earlier version the intro doesn't show up.

**Changes**
- The default interface language is English, and the default look is dark, with a black background. You can pick Polish in the intro or in **Settings → General**.

## 0.10.0 — November 5, 2026

**New**
- **Reminders from other devices on Android** — a reminder added on your computer (also by an AI agent through `brulion-cli`) rings on your phone even when Brulion is closed. Every so often Android checks the last opened notebook in the background — syncing it first if you use Nextcloud — and sets what it finds: new reminders are added, and deleted or moved ones disappear or move. How often (15 min, 30 min, an hour or never) is up to you in **Settings → Reminders → Check notes in the background**; the last check is shown under the setting. See [[Reminders and alarms#Reminders from other devices|Reminders from other devices]].
- **Views bar along the left edge** — the notebook at the top (its first letter switches notebooks), the view icons with tooltips below it, and the sync status and Settings at the bottom. It stays when you hide the pages panel; on a phone it's the left column of the menu. You can change the order of the pages panel's sections (Favorites, Recent, Pages) in **Settings → Appearance → Layout**. See [[Getting started#Sidebar|Sidebar]].
- **Search or type a command** — the field in the top bar opens the quick switch to a page; `>` at the start switches to commands, and the last item of the list searches for words inside your notes. See [[Getting started#Search and navigation|Search and navigation]].
- **New More menu** — the page's actions as icons (Favorite, Rename, Move, History), the **Mode** switch (Document, Outline, Source), **Open in** on a computer (new tab, window, side panel, split), and the notebook's views in the **Notebook** submenu.
- **F-Droid repository** — Brulion has its own F-Droid repository (https://janusz-bit.github.io/brulion/): add it once in F-Droid and new versions arrive on their own.
- **Browser version in a single file** — open the `brulion-web-….html` file from a release straight from your disk, with no server and no internet; your notes stay in the browser even after you download a newer version of the file.

**Changes**
- Nextcloud sync waits a moment when the same notebook is being synced by the background check on Android, and retries on its own.

## 0.9.1 — November 5, 2026

**Note**
- Version 0.9.0 was not published: the release was held up by bugs found by tests and during the build, fixed in this version — among them printing and spell checking in the AppImage and building the Windows version. Everything new in 0.9.0, described below, is available from this version on.

## 0.9.0 — November 4, 2026

**New**
- **Tabs, split view and separate windows** — several pages open at once, each in its own tab with its own history (back / forward) and scroll position. **Ctrl+T** opens a new tab, **Ctrl+W** closes it, **Ctrl+Tab** / **Ctrl+Shift+Tab** and **Ctrl+1…9** switch between them; you can open a page from the sidebar or a list in a new tab with the middle mouse button or **Ctrl+click**, and a link with the middle button or from its menu. **Split view** shows a second page next to the first, and on a computer **Open in new window** gives a page its own window. Tabs are remembered for each notebook; on a phone you switch them with the little square showing the number of tabs in the top bar. See [[Keyboard shortcuts#Tabs, split view and windows|Tabs, split view and windows]].
- **Spell checking** — misspelled words in the block you're editing are underlined, in Polish and English. Right-click (on a phone, tap the word) shows suggestions, **Add to dictionary** and **Ignore**; code, links, addresses, tags, dates and formulas are skipped. On a computer the checking is done by Hunspell with dictionaries bundled with the app, on Android by the keyboard's system spell checker; the browser has no spell checking. **Settings → Editor**. See [[Spell checking|Spell checking]].
- **Link preview** — hovering the mouse over `[[page]]`, `[[page#heading]]` or `((block))` shows a popup with its content; clicking the name opens the page, and links in the popup work. There's no preview on a touch screen (a long press opens the link's menu). See [[Links and backlinks#Link preview|Link preview]].
- **Weekly and monthly notes** — alongside daily ones: `journals/2026-W45.md` (ISO week) and `journals/2026-11.md`, with their own folder, file name format and template (variables `{{week}}`, `{{month}}`, `{{end}}`). Open them with the week number or the month title in the calendar, **Ctrl+Alt+W** and **Ctrl+Alt+M**, the command palette, and `brulion-cli week` and `month`. See [[Journal, calendar and templates#Weekly and monthly notes|Weekly and monthly notes]].
- **Habits** — a list item with `habit:: every day` (or `mon, wed, fri`, `3 times a week`, `every month on the 15th`) is a habit, and checking it off is a task with `#habit` in the daily note. The **Habits** view shows today's check-offs, the current and longest streak, the success rate and a month grid; `brulion-cli habit list`, `tick` and `skip`. See [[Habits|Habits]].
- **Task dependencies** — `🆔 abc123` and `⛔ abc123` from Obsidian Tasks work: a task waits until the task with that ID is done, and Tasks, query results and the editor show what it's waiting for. **Add dependency…** in the task's menu; in queries `is:blocked`, `-is:blocked` and `is:blocking`. A task with subtasks has a “3/5” counter. See [[Tasks#Task dependencies|Task dependencies]].
- **Time tracking on a task** — **Start timer** in the task's menu records time in the task's `:LOGBOOK:` drawer, like Logseq; one timer runs at a time, even after a restart. **Time spent** in Tasks sums up days, pages, tags and tasks, and `brulion-cli task start`, `stop` and `time` do the same from the command line. The **Log task status changes** setting (off by default) adds every status change to `:LOGBOOK:`. See [[Tasks#Time tracking|Time tracking]].
- **Sorting, filtering and CSV in tables** — the column menu has **Sort ascending** and **Sort descending** (numbers, dates, text in Polish order; summary rows stay in place) and **Filter rows**, which hides rows in the view only. You can copy or save a table as CSV, and `/Table from CSV…` inserts a table from a file. See [[Tables and charts|Tables and charts]].
- **Charts** — a ```` ```chart ```` block draws a bar, line or pie chart from the table above, a `calc` block or a query, in the theme's colors; `/Chart` inserts one. HTML export includes the chart as an SVG image. See [[Tables and charts|Tables and charts]].
- **Searching the journal across many days** — **Ctrl+F** in the journal stream counts matches across all days (“3 of 12 · 4 days”), **Enter** goes to the next day with a match, and “Replace all” changes all days and is undone with a single **Undo**. See [[Getting started#Search and navigation|Search and navigation]].
- **Exporting a single page, printing, PDF and Word** — the page menu and the command palette have **Export page…** (Markdown, Markdown with attachments in a ZIP, HTML, PDF, Word, Pandoc; saved to a file, on Android also to Downloads, in the browser as a download, Markdown and HTML also to the clipboard) and **Print…** (**Ctrl+P**: the system print dialog on a computer and on Android, the browser's own printing in the browser). Brulion makes PDF (with embedded fonts, A4 or Letter depending on your region) and Word (DOCX: headings, lists, tasks, tables, pictures, links) by itself, without Pandoc or LaTeX; both formats are also available when exporting the whole notebook. See [[Import and export#A single page|A single page]].
- **PDF viewer: text, table of contents, links, passwords** — select a PDF's text with the mouse or a long press and copy it (**Ctrl+C**). The table of contents takes you to a chapter, links in the PDF work (`http`, `https` and `mailto` addresses), a password-protected PDF asks for the password (it's never stored anywhere), and **Two pages side by side** shows pages in pairs. Existing annotations are visible. On Android, selecting, links and passwords aren't available yet, and the table of contents is only in builds with poppler (Linux, NixOS). See [[Document and outline#PDFs|PDFs]].
- **Other attachments in another app** — **Open in another app** now also works for Office and OpenDocument documents, EPUB, RTF, audio and video; the file is checked by its extension and content, so a program renamed to `.docx` won't be launched.
- **Page icon and cover** — **Add icon…** in the page menu gives a page an emoji or icon, shown before the title, in the tree, in favorites, in the page switcher and before links to it. **Add cover…** puts a picture from the notebook or from the internet as a banner at the top of the page. Stored the same way as the Iconize and Banners plugins for Obsidian (`icon`, `banner`). See [[Tags and properties#Page icon and cover|Page icon and cover]].
- **Colored highlights** — **Highlight…** in the editor menu (on a phone, the highlighter in the toolbar) highlights the selection in one of 9 colors, changes the color or removes the highlight. Stored as `<mark style="background: …">`, like the Highlightr plugin for Obsidian. See [[Document and outline#Colored highlights|Colored highlights]].
- **Statistics and focus mode** — the word count in the corner of the page (with a selection — the selection's), and words, characters and reading time in the page menu. **F8** turns on focus mode: no sidebar, top bar or bottom navigation, just the text in the middle. **Typewriter scrolling** keeps the line you're typing in the middle of the screen. See [[Document and outline#Statistics and focus mode|Statistics and focus mode]].
- **Custom keyboard shortcuts** — **Settings → Keyboard shortcuts** changes the shortcut of any command in the palette (including the ones that have none by default), detects shortcuts already used by other commands and restores the defaults. See [[Keyboard shortcuts#Custom shortcuts|Custom shortcuts]].
- **Aligning and distributing in drawings** — the **Style** panel aligns the selection to the left, center, right, top or bottom and spaces three or more elements evenly horizontally or vertically (**Ctrl+Shift+arrows**, **Alt+H**, **Alt+V**). See [[Drawings#Selection style|Selection style]].
- **Text in every shape** — the triangle, star, speech bubble and the other shapes in the list hold text in the middle, like the rectangle; excalidraw.com shows it too. See [[Drawings#Shapes and arrows|Shapes and arrows]].
- **Clipboard with excalidraw.com** — **Ctrl+C** / **Ctrl+V** (or **Copy** and **Paste** in the menu) move elements between Brulion and excalidraw.com in both directions. See [[Drawings#Duplicating elements and Excalidraw files|Drawings]].
- **PDF pages in the drawing editor** — **Previous** / **Next PDF page** (**PgUp** / **PgDown**) in a drawing on a PDF page opens the drawing of the neighboring page, and if there isn't one, creates it and inserts it into the note next to the current one. See [[Drawings#Notes on slides and PDFs|Notes on slides and PDFs]].
- **Pictures in drawings from Obsidian** — pictures from the “Embedded Files” section of `*.excalidraw.md` drawings show up in the editor and in previews, and HTML and Pandoc export show such drawings as pictures. See [[Drawings#Drawings from Obsidian (Excalidraw)|Drawings from Obsidian]].

**Changes**
- Tags and dates have a rounded background also in backlinks, Tasks, embedded pages, tables and query results, and long rows of these lists end with “…” (formatted text used not to be cut off).
- **Ctrl+click** in backlinks and in the link preview opens the page in a new tab; the side panel is in the menu and under **Ctrl+Enter**.
- The notebook's index is rebuilt once from scratch after the update (new data about tasks and habits).

## 0.8.1 — November 3, 2026

**New**
- **Mermaid diagrams** — a ```` ```mermaid ```` block is drawn in the note as a diagram in the theme's colors, light or dark: flowcharts (`flowchart` or `graph`, directions `TD`, `LR`, `BT`, `RL`), sequence diagrams (`sequenceDiagram`) and pie charts (`pie`). `/Diagram` inserts a ready-made flowchart to adapt, and clicking a diagram shows its source with a live preview; if there's an error, you see which line it's on. Brulion draws diagrams by itself, without the internet and without running anything from the note, so a diagram that came through sync or an import is safe (`click` commands and links are skipped). HTML export includes diagrams as SVG images, while the file keeps just the source. Other diagram types show their source for now. See [[Diagrams|Diagrams]].

**Note**
- Version 0.8.0 was not published: the release was held up by errors in tests and in the Android build, not in how the app works. Everything new in it, described below, is available from this version on.

## 0.8.0 — November 3, 2026

**New**
- **Automatic backups** — Brulion backs up your notebook by itself: a plain ZIP archive with your notes, attachments and the notebook's settings, which you can unpack with any program. Daily or weekly (if nothing has changed, there's no new backup), keeping as many backups as you choose; the oldest one is removed only after the new one has been saved successfully. Backups go to the app's private folder or to a folder you pick (e.g. on a USB stick). **Restore** first shows how many files it will replace, how many will come back and how many will go to the trash, then makes a safety backup of the current state and pauses Nextcloud sync while restoring. All of this is in **Settings → Backups**; automatic backups are on by default, and off in the browser. See [[Backups|Backups]].
- **Find and replace in a note** — **Ctrl+F** opens a search bar in the open note, and **Ctrl+H** opens it with the replace field right away (on a phone: page menu → **Find and replace…**). Matches are highlighted, **Enter** and **Shift+Enter** move between them, and the “Aa”, “ąa” and “Word” buttons match case, Polish letters and whole words. “Replace all” is undone with a single **Ctrl+Z**. See [[Getting started#Search and navigation|Search and navigation]].
- **Replace across the whole notebook** — **Replace in notebook** (the **More** menu, the command palette, “Replace…” in search) shows every match as “before → after”; uncheck what you don't want changed, and a match inside a link is marked, because the link would start pointing somewhere else. After replacing, **Undo** restores the notes, and their previous versions are in the version history too. See [[Getting started#Search and navigation|Search and navigation]].
- **Clickable parts of a nested tag** — in `#work/reports`, clicking `#work` opens the parent tag `work`, and clicking `reports` the whole tag `work/reports`; the tag stays a single label. See [[Tags and properties#A tag is a link to a page|A tag is a link to a page]].
- **Delete with undo** — after moving a page, attachment or folder to the trash from the **More** menu or from **All pages**, the notification has **Undo**. In the page tree the `Delete` key deletes, and the command palette has **Move to trash**. The command line has `brulion-cli file delete`, which also moves attachments to the trash. See [[Sync#Version history and trash|Version history and trash]].

## 0.7.1 — November 2, 2026

**Note**
- Version 0.7.0 was not published: the release was held up by a bug in one of the tests, not in the app. Everything new in it, described below, is available from this version on.

## 0.7.0 — November 2, 2026

**New**
- **More shapes in drawings** — the shape list has 11 new items: **Triangle**, **Right triangle**, **Parallelogram**, **Trapezoid**, **Pentagon**, **Hexagon**, **Star**, **Block arrow**, **Speech bubble**, **Heart** and **Cloud**. In the file they're ordinary closed Excalidraw lines, so excalidraw.com and Obsidian show them too and let you edit them. See [[Drawings#Shapes and arrows|Shapes and arrows]].
- **Resizing and rotating with handles** — the selection has squares on its frame for resizing and a circle for rotating, keeping proportions or in 15° steps with `Shift`. The **Select** tool works as a lasso or a rectangle, and **More** has **Rotate by 90°**, **Flip horizontally** (`Shift+H`), **Flip vertically** (`Shift+V`), **Group** (`Ctrl+G`) and **Ungroup** (`Ctrl+Shift+G`). See [[Drawings#Resizing and rotating|Resizing and rotating]].
- **Selection style in drawings** — the **Style** button above the selection: fill and its pattern, line width and type, corners, line start and end, text size and opacity. Each choice is one undo step. See [[Drawings#Selection style|Selection style]].
- **Table rows and columns** — the cell menu (right-click; on a phone, **More** in the bar above the keyboard) has **Row** and **Column**: inserting, moving, deleting and column alignment. In a cell, **Ctrl+Enter** inserts a row below, **Alt+↑/↓** moves the row, and **Alt+←/→** the column. Formulas keep pointing at the same cells: after inserting a row above `B2`, the reference changes to `B3`, and a reference to a deleted row or column becomes `REF!`, which the cell shows as `#ERR`. See [[Calculations#Tables with formulas|Tables with formulas]] and [[Keyboard shortcuts#Table cell|Table cell]].
- **Clean up** — a new view (the **More** menu and the command palette) with notes and attachments that no link, tag or query leads to. Choose what to move to the trash: notes, attachments or individual files, and **Undo** brings them all back. Journals, templates, favorites and hidden files aren't listed there. See [[Sync#Version history and trash|Version history and trash]].
- **New version notice on Android and Windows** — once a day Brulion asks GitHub about the latest release, and if it's newer, a notice appears under the top bar. **View on GitHub** opens the release page, and the × hides the notice until the next version. GitHub sees your device's address; nothing about your notes is sent. You can turn this off in **Settings → Application → Check for new versions**. See [[Getting started#New version|New version]].

## 0.6.3 — November 2, 2026

**New**
- **Custom drawing background color** — the **Drawing background** menu (on a phone, under **More**) has a **Background colour…** item: any color from the grid or typed in as `#fff9db`, with a preview of ink on that background and a warning when the ink would be hard to see. The paper's lines and grid adapt to the color. The color is saved in the drawing, can be undone, and when versions from two devices are merged, the changed one wins. See [[Drawings#Light and dark background|Light and dark background]].

## 0.6.2 — November 2, 2026

**New**
- **Any file as a link** — the `/File…` command inserts a `[[report.docx]]` link to a file of any type at the cursor; you can pick several files at once, also in the browser version. A file from outside the notebook goes to the attachments folder (an identical file that's already there isn't copied a second time), while a file from the notebook stays where it is. A note, picture or PDF opens on click as usual, and other files open read-only in Brulion, as text. See [[Document and outline#Images and files|Images and files]].

## 0.6.1 — November 1, 2026

**New**
- **PDF preview** — a PDF embedded in a note (`![[lecture.pdf]]`, also `![[lecture.pdf#page=3]]` as in Obsidian) shows a thumbnail of the page on a white sheet, with the file name and the number of pages. Clicking it opens the in-app PDF viewer: scrolling through pages, zooming (with fingers, `Ctrl` + wheel, buttons, fit to width, double tap), “Page 3 of 12” with a jump to a page, searching the text ignoring Polish letters and case (on Android from version 15), **Open in another app** and **Draw on this page** — a drawing on the page you're reading goes into the note right under the PDF, so you can take notes on slides straight from the PDF. The link `[[lecture.pdf#page=3]]` opens the PDF at that page, and **Back** or `Esc` closes it. A password-protected PDF shows a padlock instead of an error. In the browser version the PDF opens in a new tab with the browser's built-in PDF viewer. See [[Document and outline#PDFs|PDFs]].
- **Clickable parts of a link to a page in a folder** — in the link `[[Company/Adam Nowak]]` each part of the path is a separate link, like namespaces in Logseq: **Company** opens the page “Company” (by path, name or alias, like an ordinary link), and if there's no such page — the list of pages in the **Company** folder in **All pages**; if there's neither a page nor a folder, clicking creates the page like a link to a page that doesn't exist yet. **Adam Nowak** opens the page `Company/Adam Nowak`, as before. The parts are separated by a gray slash, and the part under the cursor is underlined (on a phone — under your finger). Right-click or a long press on a part opens its menu (**Open** or **Show folder**, **Open in side panel**, **Copy link** or **Copy folder path**). A link with its own text (`[[Company/Adam Nowak|Adam]]`) stays a single link, and while you edit the block the text looks as before. It also works in query results, tables, embedded pages, properties, **Tasks** and backlinks. From the keyboard: **Alt+Enter** in the block being edited opens the link (or link part) under the cursor, **Alt+Shift+Enter** — in the side panel; screen readers see each part and each link in the text as a separate link. See [[Links and backlinks#Links to pages in folders|Links to pages in folders]].

**Fixes**
- Clicking a PDF (or another attachment that isn't a picture or a note, e.g. DOCX or ZIP) no longer opens its content in the editor as text — a typed character could overwrite the file. Such files now open read-only.
- In the browser version, a PDF embedded in a note no longer takes up memory with a copy of the whole file.
- **Android: empty window at startup** — when the system recreates Brulion's window just as the app is starting (e.g. a change of the system theme colors right after launch, or right after switching the phone on), the window no longer stays empty: Brulion restarts itself and opens the notebook, including the note from a tapped notification or the window for text shared from another app.

## 0.6.0 — November 1, 2026

**New**
- **Dark background for drawings** — the **Drawing background** button in the drawing editor (on a phone, in the **More** menu) has three options: **Like the app** (the default: the drawing darkens and lightens along with Brulion's theme, instantly), **Light** and **Dark**. On a dark sheet the colors are adjusted like in Excalidraw's dark mode — light ink, readable colors, dimmed paper lines, and the highlighter stays visible. Colors stored in the drawing don't change, and your choice is saved in the file. Drawing previews in notes and the picture view follow the theme too, and a drawing set to follow the theme also darkens in Obsidian with a dark theme and in a browser that uses a dark theme. See [[Drawings#Light and dark background|Light and dark background]].
- **Editing page properties** — the **Properties** panel now has fields by type: text (with working links), number (also “3,5” and “1 200”), checkbox, date (also “tomorrow”, “on Friday”), date and time, list, tags and aliases. You can add properties (**Ctrl+;** or **Add property** in the page menu — also on a page with no properties at all), rename them or change their type, and delete them without editing the text; suggestions show keys and values from the whole notebook. You can also add and remove tags and aliases in the page header. Only that one property changes — comments, order and the formatting of the rest of the header stay as they were — in the YAML header and in Logseq style (`key:: value`). Every change can be undone, and an expanded panel stays expanded. See [[Tags and properties#Editing in the Properties panel|Editing in the Properties panel]].
- **Shapes, arrows, text and lasso selection in drawings** — new tools in the drawing editor: **Shapes** (rectangle, ellipse, diamond, line and arrow; with `Shift` a square, a circle and angles in 15° steps), **Text** in four sizes (also labels inside shapes) and **Select** — a lasso or a tap selects elements, which you can move, duplicate, recolor, bring to front or send to back, or delete from the bar above the selection. Shortcuts as in Excalidraw (V, R, O, D, L, A, T, `Ctrl+D`, `Ctrl+A`, `Delete`, arrows), and each change is one undo step. On a phone held upright the tools get their own row in the toolbar, so they're all on screen. Elements are saved as ordinary Excalidraw elements, so excalidraw.com opens them for further editing. See [[Drawings#Shapes and arrows|Shapes and arrows]] and [[Drawings#Lasso selection|Lasso selection]].
- **Drawings from Obsidian** — `*.excalidraw.md` files of the Excalidraw plugin for Obsidian open in the drawing editor, show up in notes (`![[Drawing.excalidraw]]`, `![[Drawing.excalidraw.md]]`, and also `![[Drawing]]`) and as a picture when opened from the page list, and are saved in the same format: Brulion changes only the drawing's scene and the entries of changed texts, while the frontmatter, the notes on the back of the drawing and the rest of the file stay byte for byte the same — Obsidian will keep opening them. `.excalidraw` files can be edited too. Pictures pasted in Obsidian show up as gray rectangles for now, and drawings with frames are view-only. See [[Drawings#Drawings from Obsidian (Excalidraw)|Drawings from Obsidian]].
- **Open in Brulion and sharing beyond Android** — on a computer you can open `.md` and `.txt` files in Brulion from your file manager (on Windows the installer adds **Open with → Brulion**, on Linux **Open with → Other application → Brulion** — the desktop entry from the Nix package and the AppImage; either way without changing your default program, even on a desktop with no default programs at all). The same **Save to Brulion** window as on Android appears: the file goes into today's journal or becomes a new page, and the original stays untouched; a file from the open notebook simply opens, and several files at once go into one window, also when Brulion is already running. The browser version installed as an app (Chrome or Edge on Android) is in other apps' **Share** menu — text and links go into the same window, also when Brulion is already open in another tab. See [[Journal, calendar and templates|Journal, calendar and templates]].
- **Notes on slides and PDFs** — a drawing can sit on a picture or a PDF page from a lecture: the `/Drawing on a picture or PDF…` command (also `/slide`, `/pdf`) and **Insert a drawing on a picture or PDF…** in the block menu insert a drawing on the chosen picture, and for a PDF — one drawing for each page you pick in the window with page thumbnails (you can also type them, e.g. “1-3, 7”; at most 60 at once). In the drawing editor, the **Paper** menu has **Backdrop from a picture or PDF…**, **Another PDF page…** and **Remove backdrop**. The eraser won't erase the backdrop and the lasso won't select it, on a dark sheet it darkens like a PDF reader's night mode, and its picture is stored in the drawing file, so Obsidian, the browser and excalidraw.com show the slide with your notes. PDFs work on Android, Windows and Linux (Nix package and AppImage), and pictures in the browser. See [[Drawings#Notes on slides and PDFs|Notes on slides and PDFs]].
- **Merging drawings** — a drawing's conflict copy from Syncthing (`Drawing.sync-conflict-….svg`, also for drawings from Obsidian, `*.excalidraw.md`) is shown in the Sync center as two drawings side by side, with a preview of the result and the number of elements in each, and the **Merge drawings** button combines the lines and shapes from both versions into one drawing. Lines erased on only one device come back after such a merge. The previous version stays in the version history and the copy goes to the trash — unless it's a drawing from Obsidian whose copy has different notes (frontmatter, notes on the back): then the copy stays, and the center shows how the notes differ, so you can move them over before deleting it. Nextcloud merges a drawing changed on two devices by itself, element by element, instead of leaving a copy (what was erased on one device disappears). See [[Drawings#Saving and sync|Saving and sync]].

**Changes**
- **A more comfortable text width** — the default text width in the editor is now 680 px (about 85 characters per line instead of about 95), so long paragraphs are easier to read. If you prefer it wider, choose **Wide** or **Full** in **Settings → Editor → Text width**; **Narrow** is now 600 px. A previously chosen **Normal** or **Narrow** switches to the new width, and a custom width stays unchanged.
- **A calmer look** — `#tags` and dates in the text are rounded labels like in the page header (a lighter background with some space inside), so they don't look like a selection, and `code` and ==highlights== have rounded corners. List bullets in a document are the same dots everywhere, and nested lists have thin indent lines like an outline; the indent lines in an outline are more visible, and the page tree in the sidebar and in the drawer has the same lines under the folder arrows. The sidebar, the note and the side panel are separated by a single thin line instead of a double one. In document mode, headings have more space above and below them. Calculations (the `calc` block) use the note's font and size instead of a small fixed-width font, and the digits of the results have equal widths, so they still line up in a column (aligning the inputs with spaces is no longer preserved); the frame appears only while editing. Search results (title and snippet) use a single typeface, quoted blocks in **Links** under the page are the same size as in the side panel, and the counter on the **Links** tab is gray instead of red. The list of the command palette and the quick switcher ends on a whole row and shows its scroll bar right away, and on a computer all its rows have the same height (the description, e.g. the page's folder, sits next to the name); the note behind the palette and behind windows in the middle of the screen fades instead of just darkening. A switch also shows its state with a mark on the knob (a check mark when on, a cross when off), an off switch is more visible (3:1 contrast), and in the dark theme the selected option of an option switch is clearly lighter and option switches have no border.
- **Phone: + Note in the bottom bar and bigger touch targets** — quick capture is a **+ Note** button in the bottom bar (before **Menu**) instead of a round button over the content, so nothing covers the text, the calendar or search results anymore; you can turn it off, as before, in **Settings → Appearance → Layout**. The bottom bar's buttons share its width according to the length of their names, so “Calendar” or “Journal” fit completely even with a larger text size and on narrow phones. The drawer is opened with **Menu** in the bottom bar (or a swipe from the left edge), and the top bar has a menu button (three lines) only when there's no bottom bar: with the keyboard open and in the drawing editor; otherwise the title starts at the edge of the content. List bullets, numbers, day dates in the journal, the page title and the bar under a day are easier to hit with a finger. Rows in the drawer are shorter (44 px), so more pages fit in it, the “⋯” next to pages is quieter, and **Import notes** follows the same rhythm as the other navigation items. The note mode switch (document / outline) is in the page's **⋯** menu instead of next to the title, and a page that starts with its own title has its buttons (star, menu) at the end of its tag row instead of in a separate row above them.
- **Properties panel** — on a phone the key and value sit side by side (as on a computer), so the expanded panel fits all properties and the beginning of the note; when some key is too long for its column (e.g. “last updated”), all keys sit above their values, so none is cut off. The expanded panel has no border, and tags and aliases aren't repeated under the page title then (they're in the panel); the collapsed panel doesn't repeat tags and aliases shown in the header, and shows dates the same way as the expanded one (e.g. “Thu, Oct 29”). Values are the same size as the names (also while editing), rows of lists (tags, aliases, lists) have the same height as the others, pages and people in a list are uniform filled labels (you can tell a page by its icon), and there's more space between the panel and the note's text. On a phone, list labels have no ×: you remove them from the label's menu (long press; for an ordinary list item or alias a tap is enough — like the labels under the page title; both menus are the same), the “+” button never sits alone in a row, and in the dark theme the expanded panel is lighter than the page.
- **Sidebar and tag pages** — the **Favorites** section appears only once you star your first page, and **Recent** skips the page that's open (the tree highlights it). On a tag page, **Tag overview** is the **#** button next to the title, and **Tasks with this tag** is in the page's **⋯** menu (on a computer too), so the note starts higher up. Backlinks under the page aren't repeated when the side panel shows them (the **Links** tab); after closing it or switching to another tab they're back right away.
- **Settings** — rows are separated by thin lines, and on a phone the settings aren't in a frame (the header and the rows start at the same edge). A short choice or button (e.g. **Light background** or **Choose…**) sits next to its description on a phone too, and only those that don't fit beside it (e.g. **Theme**, **Text size**) go under the description at full width, with options as even as possible — so the settings page is shorter.
- **Calendar** — the selected day is a dark circle around the number (as in the date picker), cells no longer have a background for weekends or days of another month, and an alarm in the grid isn't a solid amber bar. Completed entries aren't struck through, just gray with a check mark, and cancelled ones are struck through with a cross — as in **Tasks**, in the month, the week and the day panel. In a day, the entries to do come first, the day's buttons (**Open journal**, **Add task**, **Add reminder**) are an even list under the date, and an empty day plan is a short note instead of a picture.
- **Import from Trilium: a drawing is one file** — a *canvas* note from Trilium now becomes a single SVG drawing file (the picture drawn by Trilium with the Excalidraw scene inside) instead of a picture plus a separate `.excalidraw` file. You can open it in the drawing editor and keep drawing, moving and changing elements; excalidraw.com opens it too, and other programs show the picture from Trilium. Pictures pasted into the drawing in Trilium are inside it, not in separate files. See [[Drawings#Drawings and other apps|Drawings and other apps]].
- **Excalidraw drawings with shapes can be edited** — a drawing from excalidraw.com with shapes, arrows, text or pasted pictures is no longer view-only: Brulion draws it by itself (smoothly, with text in its own font) and you can draw in it, move and change elements. Only drawings with frames or embedded web pages remain view-only. Changes from another device while the drawing is open are now merged element by element (something moved here and there stays moved). See [[Drawings#Drawings and other apps|Drawings and other apps]].
- **Faster opening of large notebooks and less memory** — notes are indexed on several cores at once, and the finished index is saved on the device (in Brulion's data, not in the notebook), so the next time you open the notebook Brulion only re-analyzes the notes changed since last time (it still reads all files to check that). A notebook with 10,000 notes is fully indexed on a computer in under a second instead of about 1.9 s, and the index takes 60% less memory (the whole app: about 340 instead of 510 MB). On a computer and a phone, search is complete as soon as the index is ready. The browser also remembers the finished index (separately from the version history and settings, so if it runs out of space, only the index is lost) and has full search right away on later visits; on the first visit, as before, search catches up a moment after the notes have loaded. `brulion-cli` uses the same index as the app. The first launch after updating Brulion rebuilds the index from scratch. See [[File format|File format]].
- **Phone: bottom navigation comes back after hiding the keyboard** — when you hide the keyboard with the Back button or its own key and keep writing, the bottom bar with Journal, Calendar and Tasks is back on screen, and the toolbar sits right above it (the same goes for the block selection tools). A sliding keyboard covers the navigation and the toolbar slides in along with it, without jumping. Tapping a navigation button ends writing and opens that view. Works in the Android app and in the browser version on a phone. See [[Getting started#Writing on a phone|Writing on a phone]].
- **A smaller app, system file pickers** — the Android version is about 15 MB smaller (about 4.6 MB less to download), the Windows version about 7 MB (the installer 3 MB), the AppImage about 4.5 MB, and the browser version downloads about 2.3 MB less on the first visit, so on a slower connection it opens about a second sooner. File and folder pickers (import, export, “Picture…”, event log, reminder sound, notebook folder) are the system ones everywhere: on Android, on Windows and on Linux with GNOME or KDE as before, and the AppImage shows the desktop's dialog through xdg-desktop-portal on every desktop with a portal, GNOME and XFCE included (without a portal — Brulion's own dialog, in its colors: background, text and accent, dark ones too). In the browser you can pick several files to import or several pictures at once; a file over the limit (512 MB for import, 200 MB for a picture) is skipped without being read, and when the chosen files together would exceed 1.5 GB for import or 512 MB of pictures, the rest aren't read (import tells you about it just like on a computer, skipped pictures are listed). See [[Import and export#Import|Import]].
- **Faster refreshing in large notebooks** — after each save, Tasks, Calendar, reminders, query blocks and Android widgets recompute only the changed note instead of the whole notebook: in a notebook with 10,000 notes this work takes about 6 ms on a computer instead of about 112 ms, so typing with the task list or calendar open no longer stutters when saving. The results are exactly the same as before.
- **Faster undo on long pages** — Ctrl+Z and Ctrl+Shift+Z no longer reload the whole page, they only change the blocks the step affects: on a page with 5000 blocks an undo takes as long as Enter (on a computer about 13 instead of 33 ms). Collapsed blocks, zoom and the open editor stay in place after undo, also when the undo changes their text, and pasted Markdown text, a template or a change of the note mode take up only the changed blocks in the undo history.
- **A smooth graph** — the **Graph** view is laid out in a separate thread and drawn by the graphics card: you can pan it, zoom it and drag pages from the very first moment, and a dragged page follows your finger without delay. A small graph unfolds smoothly over about a second, a large one (a notebook with 10,000 notes, 4000 pages in the graph) appears after about 0.1 s instead of about 1 s, and panning and zooming while it's being laid out respond 2–3 times faster, even on a computer without a graphics card. On a phone the graph animates 60 times a second instead of 30. With the **Reduce motion** setting the graph doesn't unfold on screen: a spinner turns for a moment, and then the finished layout appears. See [[Links and backlinks#Graph|Graph]].

**Fixes**
- **Browser version on a phone: the toolbar sits on the keyboard** — in Brave on Android there was an empty strip between the formatting bar and the keyboard (Brave reports too small a height for the visible part of the page when it hides its bottom bar). Now the browser itself shrinks the page above the keyboard, so the bar rests on it in Brave, Chrome and Firefox (in Chrome and Brave only the browser's own autofill bar sits between them), and the app's top bar no longer escapes off the screen after tapping a block low on the page.
- **Enter in a zoomed-in heading or paragraph** — in an outline, after “Zoom in” on a heading or paragraph, Enter at the end (or in the middle) of the text inserted a block outside the zoom and the cursor disappeared. Now the zoom ends and the new block appears below with the cursor in it; Ctrl+Z goes back to the zoom. In a zoomed-in list item, Enter in the middle of the text moves the rest into a new sub-item, which stays visible (also when the item had no children or was collapsed). Undo and redo no longer leave the cursor in a hidden block: a zoom that doesn't include it ends, and collapsed items above it expand. Zooming out (the arrow or the path above the blocks) while typing in a sub-item of a collapsed item expands it, so the block you're typing in stays on screen.
- **Phone: a drawer without empty strips** — on Android the drawer (**Menu**) counted the system bars twice: there was an empty strip above the notebook name, and the sync bar at the bottom was too tall and covered the last pages of the tree (e.g. “Recipes”). Now the notebook name is right under the status bar, and the sync bar right above the navigation bar (buttons or the gesture line), so a few more rows fit in the tree.
- **Phone: the drawer shows the open page and a new folder** — the row of the open page in the tree (“Show the open page”), of a new folder and of a page from “Show in tree” sometimes landed under the sync bar at the bottom of the drawer, and tapping it opened Sync. Now the tree scrolls so the whole row is visible — also when the drawer opens after hiding the keyboard or after the window is resized — until you scroll the list yourself.
- **The stylus draws with pressure** — in the drawing editor the stylus only drew like a mouse: the line had the same width everywhere (Brulion's notification layer hid the sheet from the stylus), and on Android a finger after the stylus kept drawing instead of moving the sheet. Now the line gets thicker as you press harder, and the other end of the stylus and its side button erase. See [[Drawings#Stylus, finger and mouse|Stylus, finger and mouse]].
- **Browser version: the other end of the stylus erases** — the eraser on the other end of the stylus drew like a pen in the browser instead of erasing.
- **Drawings: undo after saving and changes from another device** — a change undone or redone (Ctrl+Z, Ctrl+Shift+Z) after the drawing was saved now counts like any new change. Merging with a version from another device (with the drawing open, **Merge drawings** in the Sync center, Nextcloud) and the Excalidraw plugin in Obsidian no longer take it for an older version — before, what was drawn after an undo could disappear, and the undone change could come back.
- **Browser version: the drawing is saved after the last line** — especially in Firefox, anything Brulion does with a delay could stall: the drawing's last line stayed unsaved (saving happens 1.2 s after a change) until something else changed. Now such saves always happen.

## 0.5.0 — October 28, 2026

**New**
- **Drawings in notes** — the `/Drawing` command (on a phone also the **Drawing** button above the keyboard) inserts a drawing and opens it for drawing: a pen with stylus pressure, a highlighter, an eraser (also with the other end of the stylus), colors and widths, plain, lined or grid paper, undo. When you draw with a stylus, fingers only move and zoom the sheet; on a phone without a stylus, your finger draws. A drawing is an SVG file in the attachments: Obsidian shows it as a picture, excalidraw.com opens it for editing, Syncthing syncs it, and changes from two devices are merged line by line. Clicking a drawing in a note opens it again. See [[Drawings|Drawings]].
- **Import from Microsoft To Do** — **Import notes → Microsoft To Do → Sign in to Microsoft**: enter a code at microsoft.com/devicelogin (also on a phone), and Brulion downloads all your lists — each becomes a page with tasks: status, importance, due date, reminder, recurrence, categories as tags, note, steps, links and files. Signing in requires your own free app registration in Microsoft Entra — the guide walks you through it step by step. Without it you can import a JSON file saved from Graph Explorer. See [[Import and export#Microsoft To Do|Microsoft To Do]].
- **Menus on markers and links** — right-click or a long press now also opens a menu on 🔁 (change the rule, ready-made rules, “Don't repeat”), on the priority (from “Highest” to “No priority”), on a link to a day `[[2026-10-20]]` (open, copy, move the date), on a `#tag` and on a `[[link]]` (“Open”, “Open in side panel”, “Copy link”). The reminder menu has **Repeat** and **Priority** submenus. Date menus also work in query results, embedded blocks, table cells, the **Tasks** view and the calendar — the change goes into the note with the task, and you can undo it with the **Undo** button. Only that one marker changes. In the Tasks view a long press on a tag now opens the tag's menu (the tag page is in it, and also under Ctrl+click). See [[Tasks|Tasks]] and [[Links and backlinks|Links and backlinks]].
- **Settings from an Obsidian vault** — an Obsidian folder opened as a notebook automatically takes over the journal folder, file names and template, the templates folder and the attachments folder from Obsidian's settings (`.obsidian/`), as long as the notebook has no settings of its own. **Settings → Notebook** shows what it took over, and **Save to the notebook** writes it to `.brulion/config.json`. See [[Import and export#An Obsidian vault without importing|An Obsidian vault without importing]].
- **Selecting blocks from several journal days** — in the **Journal** view you can select blocks from several days at once: Shift+click on a block of another day, drag with the mouse, Shift+arrows past the edge of a day, or on a phone tap a block of another day. You can copy such a selection (also as text), and each day's blocks go to the clipboard under a link to that day. See [[Document and outline#Selecting and copying|Selecting and copying]].
- **A rename on the server arrives as a rename** — a folder or page that was renamed or moved on another device or in Nextcloud in the browser gets the same new name here. Notes aren't downloaded again and don't go to the trash, and their version history, favorites and collapsed blocks follow them. When you rename a page in Brulion, sync moves it on the server with a single command, just like a folder — also when you keep writing in it right afterwards. See [[Sync#Folders|Folders]].
- **Pictures from the internet: zoom, pasting and export** — clicking a shown picture opens it full-window (fitted or at actual size). For a pasted picture address (“Copy picture address” in a browser) and a fragment of a web page with pictures, Brulion offers to save them in the notebook right away. Export to HTML and Pandoc asks whether to keep the picture addresses or include copies of the pictures. See [[Links and backlinks#Pictures from the internet|Pictures from the internet]].
- **A look made to measure** — a new **Settings → Appearance** section: the accent color (six ready-made ones or your own — Brulion makes sure text on it stays readable), a white background instead of paper and a black background for OLED screens, the interface font, compact density on a computer, and in the **Layout** part — which items the sidebar shows, which four buttons the bottom navigation has on a phone, and whether the quick capture button is visible. In **Settings → Editor**, any installed font for notes and code, and line spacing. Theme, text size and reduced motion moved from the General section to Appearance. See [[Getting started#Appearance|Appearance]].
- **Windows notifications with buttons, and autostart** — on Windows, reminders and alarms are now Windows notifications with **Snooze** and **OK** buttons, and clicking one opens the note. An alarm stays on screen and rings until you respond; you pick the sound from the Windows notification sounds (also **Play sample**). A new switch, **Settings → Application → Start when you sign in** (and a task in the installer), starts Brulion hidden in the tray right after you sign in, so reminders ring from the start of the day. See [[Reminders and alarms#Notifications|Notifications]].
- **Share → Brulion** — on Android, Brulion is in other apps' **Share** menu: you can save a page from the browser, selected text or `.md` and `.txt` files (several at once too) in today's journal or as a new page. Before saving you can edit the text and change the page title; nothing is saved without your consent and nothing overwrites existing pages. See [[Journal, calendar and templates|Journal, calendar and templates]].
- **Android widgets** — on the phone's home screen: **Tasks — My day** (overdue and today's tasks, in a bigger widget also tomorrow's), **Calendar** (the month with dots and an agenda — tasks with a time first) and **Notes** (today's journal, quick capture, favorite and recent pages). Tapping a task opens the note at that line, and **+** adds a task without opening the app: you pick the day, time and alarm with buttons, and the task goes into today's journal right away, even when Brulion is closed. See [[Tasks#Android widgets|Android widgets]].
- **“Done” in the reminder notification** — a reminder on a task has a **Done** button in the notification next to **Snooze** and **OK**: it marks the task as done (`[x]` with a `✅` date; a recurring task gets its next due date) without opening the note. Works on Linux, on Windows, on Android (also on the alarm screen and with the app closed — the change goes into the note the next time the app starts, dated when you tapped it) and on the banner of missed reminders. See [[Reminders and alarms#Notifications|Notifications]].
- **Calendar from the tray icon** — on a computer, Brulion's icon next to the clock opens a small calendar, like the clock in Windows 7 and 10: today's date, the month with dots, and the tasks and reminders of the selected day, plus **Open Brulion** and **Quick capture…**. Clicking a task shows that day in Brulion's window, and clicking outside hides the calendar. On Windows a simple click on the icon opens it, on Linux the **Calendar** item in its menu. See [[Journal, calendar and templates#Calendar from the tray icon|Calendar from the tray icon]].

**Changes**
- **Clicking the tray icon on Windows** now opens the calendar instead of the window. You can bring back the old behavior in *Settings → Application → Click on the tray icon → Window*. A double click always shows the window.
- **The menu of a picture from the internet** now opens with a right-click or a long press (a click enlarges the picture). The menu has a new item, **View picture**.
- **Faster copying of blocks on a Linux computer** — the formatted version of the copy (for mail and document editors) is created only when you paste it into such a program. Copying a whole page with 5000 blocks now takes a few milliseconds instead of about 40, and pasting into Brulion, a code editor or a terminal doesn't create it at all.

**Fixes**
- **Enter at the start of a task's text** inserts an empty task above it, just like in an ordinary list item. The text stays in its block along with its status (a done task doesn't come back as not done) and its sub-items — before, the block was split after the hidden `[ ]`, and the text moved to the new block. See [[Document and outline|Document and outline]].
- **Redo (Ctrl+Shift+Z) doesn't lose an empty paragraph** — after Enter at the start of a paragraph or heading and an undo, redo also brings back the inserted empty block, and the cursor returns to it.
- HTML and Pandoc export: a picture inserted as `![[https://…/cat.jpg]]` was a “missing attachment” — now it's a picture.
- Browser version: a picture from the internet whose site doesn't allow other sites to fetch it (CORS), or one from `http://` in Brulion opened over `https://`, shows that reason instead of “No connection”. Picture requests no longer send headers that made some servers reject them in the browser.
- **The scroll bar doesn't jump** — on long pages, in the journal, in the **Tasks** view, in the calendar agenda, in the version history and in the event log, the scroll bar's handle moves only together with the content, instead of jumping back and forth while scrolling. Its position is counted in blocks (in the journal: in days), so it moves more slowly through a very long day than through a short one, and collapsed blocks don't count.

## 0.4.5 — October 26, 2026

**New**
- **Pictures from the internet** — a picture from an `https://…` address in a note, `![description](https://example.com/cat.jpg)` or with the `/` command → **Picture from the internet…**. Brulion doesn't download anything until you click **Show** (in **Settings → Editor** you can turn on showing them without asking). A downloaded picture works offline too, and **Save to notebook** saves a copy of it in the attachments. See [[Links and backlinks#Pictures from the internet|Pictures from the internet]].
- **Windows version (testing)** — an installer or a portable version (ZIP) for Windows 10 and 11. Reminders are shown by an icon in the system tray.

**Fixes**
- Nextcloud sync on an Android phone and on Windows: when only the letter case of a folder name changed on another device (`projects` → `Projects`), the notes from that folder could end up in the trash. Now the folder is renamed.
- Saving a note that the system briefly refused (e.g. while an antivirus program is checking the file) is retried.

## 0.4.4 — October 25, 2026

**New**
- **Export for Pandoc** — the “Pandoc Markdown (ZIP)” format in the **Import and export** view: a single `.md` document with the whole notebook, a folder or a page, plus the attachments that links lead to. `pandoc "Notebook.md" -o "Notebook.docx"` in the unpacked folder turns it into a Word file (or LibreOffice, PDF or EPUB). `[[…]]` links and block references lead to places in the document, embeds are inserted, and formulas, callouts, tables, tasks and footnotes stay formulas, boxes, tables, checkboxes and footnotes. Dates and reminders are written out in words (“due: 2026-10-20”). See [[Import and export#A document for Pandoc|Import and export]].

## 0.4.2 — October 24, 2026

**New**
- **Changing a date from a menu** — right-click a date marker (📅, ⏳, 🛫, ✅, ➕, ❌) or long-press it with your finger: “Change date…” (a calendar with time), “Today”, “Tomorrow”, “A day later”, “A week later”, “Remove date”. On a ⏰ reminder the menu has “Change date and time…”, “An hour later”, “Tomorrow at this time”, “A week later”, an “Alarm” switch and “Delete reminder”. Only that date changes — the rest of the line stays the same — and you can undo the change with `Ctrl+Z`. An ordinary click on the marker still starts editing. Works in notes and in the journal. See [[Tasks|Tasks]] and [[Reminders and alarms|Reminders and alarms]].

## 0.4.1 — October 24, 2026

**Changes**
- **Removed the “Select text” view** from version 0.4.0 — it didn't work well on phones. To copy, select whole blocks: long-press a block's text on a phone, and on a computer use Shift+arrows, drag with the mouse or Ctrl+click. You can select part of several paragraphs character by character in Markdown source mode (`Ctrl+E` or **More → Markdown source**). See [[Document and outline|Document and outline]].

## 0.4.0 — October 24, 2026

**Note**
- **Tags are now links to pages** (as in Logseq): clicking `#work` opens the page “work”, and its backlinks show the blocks with that tag. The old tag view (subtags, tasks, pages tagged as a whole) is under “Tag overview” in the page header and in the tag list. Renaming a page also fixes the tags that name it. See [[Tags and properties|Tags and properties]].
- **Moving or renaming a page can fix links and tags in other notes**, so that they keep leading to the same files: when two pages have the same name, `[[Home]]` becomes `[[Projects/Home]]`, and `#home` becomes `#Projects/Home`. Query filters (`path:`, `page:`, `tag:`, `ref:`) and Markdown links follow the page too. Before moving, you see how many notes will change.
- **Nextcloud now syncs folders too** — empty folders in both directions, and renaming a folder goes to the server as a single operation. Empty folders left over from renames in older versions will show up once on the other side; delete the ones you don't need, and the deletion syncs too. When the whole notebook lives in a single folder and you rename it and then, before syncing, delete or change a note in it, Brulion will ask you to confirm the deletions. See [[Sync|Sync]].
- **On a computer, dragging the mouse over text selects blocks** instead of scrolling the page — scroll with the wheel or the touchpad (or with your finger on a touch screen, as before).
- **On a phone, the bottom navigation hides while you type**, and the toolbar sits on the keyboard. On Android 11–14 the window now reaches under the system bars, as on 15 and newer.

**New**
- **Moving pages and folders** — “Move to…” in the menu of a page and a folder in the tree (right-click, or “⋯” on a phone), in the **More** menu, in the page menu, in the page list and in the command palette; on a computer also by dragging with the mouse onto a folder or onto the “Pages” header (the notebook's root folder). Links, embeds, references to headings and blocks, tags and query filters pointing at the moved files are fixed, and you can undo the move from the notification. A “/” in the new name moves the page (e.g. `Archive/Home`). See [[Getting started|Getting started]].
- **New folders everywhere** — “New folder” in the “+” menu next to the “Pages” header (also in the root folder), in the command palette and in the move window. A new page goes straight into the folder of the open page; you can change that in the new page window.
- **The folder tree** shows the open page, sorts in Polish order (numbers by value), has the journal folder at the top with readable dates, and remembers expanded folders even after a rename. “All pages” browses folders one by one (“With subfolders”).
- **Copying a link to an item, heading or page** — block menu → “Copy link”: `((id))`, `[[Page#^id]]`, `[[Page#Heading]]` or an embed. You open the block menu by right-clicking any block (also a paragraph or a heading), and on a phone with the “More” button in the bar above the keyboard; `Ctrl+Shift+C` copies `((id))`, and there are commands in the palette too. A clicked link scrolls to the target and highlights it. See [[Links and backlinks|Links and backlinks]].
- **Selecting and copying groups of blocks** — Shift+arrows, dragging with the mouse, Shift+click and Ctrl+click (individual items), and on a phone a long press on a block's text: handles, “One by one” mode and a selection bar. Copy, Cut, Delete, Copy as plain text, indenting and moving whole blocks with their items; text from other apps (HTML) is pasted as Markdown. See [[Document and outline|Document and outline]].
- **“Select text”** — the whole page as one text you can select character by character across paragraphs (on Android with the system handles); in the page menu, under **More** and in the command palette.
- **The toolbar is always at the keyboard** (phone) — in the journal, on a page, in table cells and in source mode; it follows a sliding keyboard. Windows, menus and messages don't hide under the keyboard or cover the line you're writing.
- **A command line for AI agents** — `brulion-cli` reads and writes notes, the journal, tasks, reminders with dates in plain words (“tomorrow 9:00”), queries, tags and backlinks, and moves pages; results in JSON. `brulion-cli mcp` is an MCP server for agents, and once you turn it on in the settings (*Application → For developers*), an agent can also control the running app (`brulion-cli app …`). See [[Command line and AI agents|Command line and AI agents]].

**Changes**
- `#` suggests tags and pages, and the `ref:` filter in queries covers tags too. See [[Queries|Queries]].
- A page's backlinks show the blocks with its tag; a page that doesn't exist yet shows what already leads to it.
- Renaming or moving the folder of the journal, templates, attachments or new pages updates the notebook's settings.
- A line added by another program (e.g. an agent or sync) next to where you're writing merges without a conflict.
- You can rename or move a journal note like a file (in the tree, in the page list, `F2`); the journal view by date doesn't have these commands.

**Fixes**
- The editor doesn't jump to the top of the page when the page header changes height, e.g. after narrowing the window.
- Query results don't overlap the text below them, the “today” marker in calendars moves on at midnight, the reminder window changes language together with the app, and calculation results follow wrapped text.
- Android: the first item of a tall menu doesn't hide under the status bar, and a word still being typed on the keyboard (Gboard) counts in the windows for a new page, folder, quick capture and renaming.
- A deleted or renamed empty folder disappears from the tree right away; names of new folders are cleaned up like page names, and a name that would make the folder hidden is rejected.
- Typing doesn't lose the keyboard when the file changes from outside.
- A reference to a block that contains Markdown shows just the block's text.

## 0.3.7 — October 22, 2026

**New**
- **Changelog** — this page: every change in Brulion since the first version, newest first, with notes when you need to do something yourself. There's a link to it in [[Contents|Contents]].

## 0.3.6 — October 22, 2026

**Note**
- Formulas written since 0.3.3 as `\(…\)` or `\[…\]` now show up as plain text in brackets — change them to `$…$` and `$$…$$`.
- A function call with a comma that could be either a decimal comma or an argument separator (e.g. `round(2,5)`) now gives an error — add a semicolon or use a dot.
- If two notebooks on this device sync with one Nextcloud folder (versions 0.3.1–0.3.5 could have set this up), neither of them syncs, not even after “Sync now”. The sync status at the bottom of the sidebar tells you which notebook they share the folder with; in the Sync center choose “Choose another folder” and give one of them a new folder.
- After “Sign out”, turn Nextcloud sync on in each notebook separately.
- If you opened the documentation in 0.3.0 with Nextcloud turned on, its pages may have ended up in your notebook. You'll find them in the **Tags** view under the tag `dokumentacja` and can safely delete them — see [[Sync|Sync]].

**New**
- **Task status menu** — right-click a task's checkbox or long-press it and choose: To do, In progress, Done, Waiting, Cancelled or No status (the task then becomes an ordinary list item). Works everywhere you see a task checkbox: in a note and the journal, in query results, in embedded blocks, in backlinks, on tag pages, in the calendar and in the Tasks view. A normal click still checks the task off. See [[Tasks|Tasks]].
- **Ctrl+Shift+Enter** opens the same menu in the editor, and on a phone — a long press on the **Task** button in the bar above the keyboard.
- **Status with the `/` command** — “Task: to do”, “Task: in progress”, “Task: done”, “Task: waiting”, “Task: cancelled” and “Task: no status”. Words like `/waiting`, `/deferred`, `/none`, `/todo` or `/done` work too.
- **The documentation updates together with the app** — new pages are added, pages you haven't changed get the new version (the previous one stays in the page's history), and unchanged pages that the new version no longer has go to the trash. Pages you've changed or deleted stay the way you left them. Until now, documentation created by an older version didn't get new pages or fixes — for example the [[Math formulas|Math formulas]] page from 0.3.3.
- **Linux: AppImage updates** — releases have `.zsync` files, so you can update the AppImage (also from earlier versions) with AppImageUpdate, Gear Lever or AppImageLauncher.

**Changes**
- **When a dollar starts a formula** — right before the opening `$` and right after the closing one there can't be a letter or a digit, and a `$` after a space doesn't close anything. Thanks to this, `Netflix 15$, Spotify 10$`, `10$/h` or `$PATH:$HOME` stay plain text and don't swallow links or reminders. An inline formula doesn't continue past an empty line, and a lone `$$` or an unclosed `$` no longer hides the formulas after it. See [[Math formulas|Math formulas]].
- **A backslash and a bracket are just a bracket** — `\(` and `\[` show a bracket again, as in Obsidian and as imports from other programs write them; in 0.3.3–0.3.5 the brackets disappeared and the text between them became a formula. Formulas are `$…$`, `$$…$$` and the `math` block.
- **A formula between `$$` lines** — when each `$$` stands on its own line, all the lines between them belong to one formula, including those starting with `+`, `-`, `>` or `1.` — they don't break up into a list or a quote, also in an outline item. An empty line ends such a formula.
- **What's in a formula stays a formula** — a tag, link, task due date or reminder typed inside a formula no longer goes into tags, backlinks or the calendar, and such a reminder doesn't ring (the editor showed it as part of the formula anyway). A block ID (`^id`, `id::`) and `collapsed::` always work.
- **Dollars in imports** — importing text from HTML, Evernote, Google Keep, Notion databases, Trilium and calendars adds a backslash before `$` where two dollars would form a formula: `Price $10, Netflix 15$` is saved as `Price \$10, Netflix 15$`. Unpaired dollars, code, addresses and property values stay unchanged. See [[Import and export|Import and export]].
- **Decimal comma in functions** — in a call without a semicolon, a comma between digits is a decimal comma whenever that reading is the only one that fits the function: `sqrt(2,25)` gives 1.5 (an error until now). When both readings fit, as in `round(2,5)` or `round(net * 1,23)`, Brulion shows an error instead of guessing (until now `round(2,5)` silently gave 2). See [[Calculations|Calculations]].
- **Picture text is read-only** — “Show as text” shows the file without letting you edit it (until now an accidentally typed character was saved in place of the picture), only the first 200 KB of a large file, and changes to the file on disk, e.g. from sync, show up right away. Ctrl+E switches between the picture and the text both ways, and the **More** menu for a picture has “Show as text” and “Show picture” instead of the note mode switch.
- **Nextcloud: a separate folder for each notebook** — Brulion suggests a server folder separately for each notebook: “Notes” for the first account, and for further notebooks their name (e.g. “Work”, and if that's taken — “Work 2”). You can't save a folder that another notebook on this device already syncs with (nor a folder inside it or above it) — Brulion tells you which notebook that is. Until now every notebook was offered “Brulion”. See [[Sync|Sync]].
- **Nextcloud: “Sign out”** turns off sync in all notebooks on this device, because the app password is shared, and saving a different server or user turns it off in the other notebooks. Until now other notebooks could start sending notes to the new account on their own.

**Fixes**
- **Formula security** — a synced or imported note can no longer insert its own HTML through a formula with `\left<` … `\right>` (a remote image loaded without a click, a script in the HTML export). Brulion's interface doesn't load anything from the network at all; sync works as before.
- **Formula stability** — a very deeply nested formula no longer crashes the app (the part deeper than 48 levels is shown as source), and a note with hundreds of thousands of unclosed `\sqrt[` no longer freezes it for many seconds.
- **Drawing formulas** — `\left\{`, `\big\{` and `\left\|` (sets, piecewise functions), `\bigcup`, `\bigcap` and similar, `\limits`, `\nolimits` and `\displaystyle`, an emoji or `𝔸` in a subscript or superscript, `\&` and braces in matrix cells, and a matrix inside a matrix now come out correctly. `\text{…}` shows `\&`, `\%` and `\$` as the plain characters.
- **HTML export** also shows a `math` block as a formula when it's an outline or journal item (that's how `/Math formula` writes it in an outline); other code blocks in list items come out as code.
- **Import from Trilium** — a formula that would read differently in a paragraph than in Trilium (e.g. because of a `$` in the text next to it) stays code with the LaTeX source, as before 0.3.3, and a word with a hash (e.g. `#urgent`) in the text next to dollars no longer accidentally becomes a tag.
- **Browser: emoji instead of empty squares** — the bells of reminders and alarms (`⏰`, `🔔`), task markers and other emoji are now drawn by Brulion's own fallback font (Noto Emoji and Noto Sans Math, SIL OFL 1.1 license): in one color, the color of the text. It also works for hands with a skin tone from the phone's keyboard and for symbols within text written in Cyrillic or Greek.
- **Linux: emoji and symbols** — without an emoji font, Brulion uses the same fallback fonts, and it draws the block embed symbol ⧉ and rare math symbols with them even next to a color emoji font.
- **Code blocks (a bug from 0.3.5)** — a change in a code block that has a `^id` ID under it (added by “Copy block reference” and `((`), an `id::` property or more text of the same item no longer turns the rest of the page (or the item's children) into code after saving. A `` ``` `` line typed in an unclosed code block closes it again.
- **Code started in a paragraph** — a `` ``` `` line typed in a paragraph or list item and pasted code without a closing line get a closing line, and an opening line on its own (e.g. `` ```js ``) is closed when you move to another block. So code doesn't take the following blocks along with their tasks and reminders. Enter and pasting between these lines work as in a code block. See [[Document and outline|Document and outline]].
- Enter at the end of a task whose text starts with `` ```js `` starts the next task instead of inserting a code block into it.
- A task whose text starts with inline code is shown in full in the Tasks view, and the Logseq import doesn't lose that code.
- **Documentation** — on Android, opening it no longer turns off your notebook's alarms and reminders. After a restart your notebook opens, not the documentation; quick capture goes to your notebook, and tapping a reminder while reading opens the note in your notebook. The documentation also disappears from the list of recent notebooks. See [[Reminders and alarms|Reminders and alarms]].
- Going back to a notebook whose folder has disappeared (deleted, moved, on a disconnected card) with Ctrl+Shift+B or the “Switch notebook” menu no longer creates an empty notebook in its place: Brulion warns that the folder isn't available and removes it from the recent list.
- **Nextcloud: settings from 0.3.0** go to the notebook that was being synced back then. Since 0.3.1 they were taken over by the first notebook opened — even a different one, e.g. when the synced one was on a card that wasn't inserted — and that notebook synced with the old folder. A notebook that lost its settings this way goes back to its own folder when you turn sync on again.
- **Nextcloud: one folder, one sync** — the same notebook folder opened through a different path (e.g. on Android `/sdcard/…` and `/storage/emulated/0/…`) has a single sync setting; until now turning it on through the second path could connect the notebook to a different folder on the server.
- **Pictures** — under an open picture you see the notes that embed it or link to it; the Links tab in the side panel shows them again (since 0.3.4 it was empty for a picture). A small picture isn't stretched when fitted to the view. Formats the device can't read (WebP and AVIF on Android, in the browser and in the NixOS package) are named instead of a loading error — also in a picture embedded in a note. In a narrow view the size button is a magnifying glass icon, so the file name is visible.
- **Clock** — dragging the hand also works when you start from a number (e.g. from the selected value), and touching the center of the dial no longer switches to minutes. On a phone held sideways the dial gets smaller and the hour and minute fields sit next to it, so you see the whole clock without scrolling. The focus outline shows only when you use the keyboard.
- After picking the default reminder time on the clock (*Settings → Notebook*), a time changed on another device shows up right away, and leaving the field no longer saves the old value.
- **Source mode on a phone** — you scroll the text with your finger, a tap places the cursor, and a long press selects a word; until now the text couldn't be scrolled past the first screen.
- Names of folders, notebooks and pages in menus and in the navigation path show up exactly as they're written — a name that looks like HTML tags (e.g. from sync or an import) no longer changes how things look.
- **Browser** — the welcome page of the sample notebook points to the documentation pages in the project's repository, not to the documentation notebook, which doesn't exist in the browser.
- The browser version and the one run with `nix run github:janusz-bit/brulion` show the right version number (after the 0.3.5 release they still showed 0.3.4).
- **Documentation pages** fixed where they didn't match the app — among other things, you set the default reminder time in *Settings → Notebook*, and Ctrl+Enter after “done” goes back to no status. The [[Reminders and alarms|Reminders and alarms]] page explains which notebook does the reminding, and [[Contents|Contents]] how the documentation gets updated.

## 0.3.5 — October 21, 2026

**New**
- **Time on a clock** — you pick the time in the reminder window, in the add window in the calendar and the default reminder time in the settings on a round clock, as on Android: hours 00–11 on the outer ring, 12–23 on the inner one, minutes labeled every five, and you set the exact minute by tapping or dragging around the dial. The clock works with the keyboard too, and you can still type the time by hand.

**Changes**
- **Code blocks** — a `` ``` `` line typed or pasted in a code block stays its content: Brulion lengthens the block's hidden fence by itself. Enter opens a code block also after a line with a longer fence and with any language name, and an embedded code block shows just the code, without the fence lines.

## 0.3.4 — October 20, 2026

**New**
- **Pictures as photos** — clicking an embedded picture or a link to a picture file shows just the photo, fitted to the view. Clicking it (or the “Zoom to actual size” button) shows the natural size, which you move around by dragging; “Fit to view” goes back.

**Changes**
- A picture file is no longer loaded into the editor as text — that produced unreadable characters. That older view opens with “Show as text” in the picture bar or Ctrl+E, and “Show picture” in the page menu goes back to the photo.

## 0.3.3 — October 20, 2026

**New**
- **Math formulas** — Brulion instantly draws LaTeX in a note as a readable formula, without the internet and without running any code: inline between `$…$`, on its own line between `$$…$$` or in a `math` block (also `latex` and `tex`), which you edit in place and insert with the `/Math formula` command. Brulion understands Greek letters, subscripts and superscripts, fractions, roots, matrices, systems of equations (`cases`) and alignment (`aligned`); `\$` is a plain dollar sign. The file keeps the LaTeX source, and HTML export shows the finished formulas. In 0.3.3–0.3.5, `\(…\)` and `\[…\]` were formulas too — since 0.3.6 they're ordinary brackets again.
- **Import from Trilium** brings formulas over as formulas, not as code.
- **Documentation** — a new page, [[Math formulas|Math formulas]], with live examples. Documentation created by an earlier version got it only in 0.3.6.

## 0.3.2 — October 20, 2026

**Fixes**
- The “Switch notebook” menu opens the chosen notebook or the documentation on the first click — until now the first click did nothing.

## 0.3.1 — October 19, 2026

**Changes**
- **Nextcloud in each notebook separately** — turning sync on and the folder on the server now belong to the notebook, while the server and account stay shared. Any other notebook, the documentation included, starts without sync. The existing setting is taken over by the first notebook opened after the update (except the documentation and the sample notebook).

**Fixes**
- Notes no longer move between notebooks. In 0.3.0, Nextcloud sync was shared by all notebooks, so after switching notebooks (e.g. to the documentation) the same server folder synced with the second notebook, and the notes of one ended up in the other.

## 0.3.0 — October 19, 2026

**New**
- **Documentation written in Brulion** — a separate notebook, “Brulion Documentation”: 14 pages with live examples (modes, links, tags, tasks, reminders, calculations, queries, journal and templates, sync, import and export, shortcuts, file format). It's created the first time you open it, and you can edit it however you like. Start with [[Contents|Contents]]. The browser, which has a single notebook, has no documentation.
- **Quick notebook switching** — the “Switch notebook” button next to the notebook name in the sidebar opens a menu with recent notebooks, the documentation and an “Open another notebook…” item.
- **Ctrl+Shift+B** takes you to the documentation and back to the previous notebook; you'll find the same command in the command palette (Ctrl+K).

## 0.2.1 — October 19, 2026

**New**
- **The event log** shows what the app and sync were doing, also during previous runs. You open it from *Settings → Application → Event log*, from *Settings → Sync*, from the Sync center or by typing “log” in the command palette (Ctrl+K). You can filter the entries (e.g. Sync, Network, Notebook, only warnings and errors) and search them, also without Polish letters.
- **The log is easy to send** when something doesn't work. **Copy** works everywhere, on Android there are also **Share** and **Save to Downloads**, on a computer **Save as…** and **Open folder**, and in the browser **Download**. Brulion removes passwords, app passwords, tokens and cookies before anything gets into the log; the log doesn't contain the content of your notes (note names and the server address may appear in it). The log stays on the device until you share it yourself, and in the browser it covers only the current session.
- **Detailed log** (a switch in *Settings → Application*) also records every request to the server. When sync is giving you trouble, turn it on, sync again, and only then send the log.
- **Live sync progress** in the Sync center: the stage (e.g. “Checking files on the server… folder 12 of about 40”), the files being transferred and the elapsed time, and the **Stop** button interrupts the sync.
- **Sync history** — the last 20 runs on this device: when and why they started, how long they took, what they transferred and what errors there were (described in plain words). **Details** shows where the time went, how many requests went to the server and which files couldn't be synced. Runs that are waiting for you (a conflict to merge, a paused mass deletion) are highlighted.

**Changes**
- NixOS: installing from the flake (`nix build`, `nix run`, `programs.brulion`) no longer compiles and runs the tests, so it takes less time.

**Fixes**
- **Sync doesn't run forever** — when the Nextcloud server stops responding, a warning appears after about 20 s, and after 3 minutes without progress the run ends with an error giving the reason. Brulion retries the sync by itself: you see when the next attempt will be, and a **Try now** button.

## 0.2.0 — October 18, 2026

**New**
- **Import from Trilium Notes** — a ZIP export (“This note & all descendants”, in HTML or Markdown format) from Trilium 0.10x, TriliumNext 0.9x and zadam/trilium 0.6x. The note tree becomes pages and folders, day notes go into the journal, labels become tags and properties, relations become links, and pictures and files become attachments. See [[Import and export|Import and export]].
- For developers: you can build the Android APK with Nix: `nix build github:janusz-bit/brulion/v0.2.0#brulion-android`.

**Changes**
- **Faster startup** — with a notebook of 10,000 notes the window appears on a computer after about 0.2 s instead of 0.45 s, and on a slower device after 0.5 s instead of 2.3 s; the journal's content also shows up sooner. In Chromium-based browsers reopening Brulion is roughly a quarter faster, because the browser remembers the app's compiled code.
- **Large notes don't freeze the app** — after startup and after each autosave of a very large note (from about 200 KB), Brulion stopped responding: on a computer for 0.9–1.6 s, on a slower device for as long as a dozen or so seconds. Now it's a fraction of a second at most. Searching large notes is faster too.
- **Faster views and typing** — the Tasks view opens twice as fast, Calendar and Agenda 10–30% faster, and the graph on a slower device is laid out in 2.6 s instead of over 40 s. On very long pages (thousands of blocks), characters appear roughly twice as fast on a slower device. Block suggestions after `((` and page suggestions after `[[` are faster too.
- **Faster import of long lists from HTML** (e.g. from Evernote or Notion) — 20,000 items load in 0.2 s instead of 13 s.
- **Smaller downloads** — the Android APK is smaller (87.1 → 84.9 MB), even though it now includes OpenSSL, and the browser app's file is over half a megabyte smaller.
- **Queries on a touch screen** — a query block first shows 20 results instead of 50 (still 50 when using a mouse); a **Show more** button adds the rest.
- **Tables** — when using a mouse, the **Row** and **Column** buttons under a table appear after you select the table or while you edit a cell, not just on hover, so the table doesn't grow under the cursor while you scroll. On a touch screen the buttons are always visible.

**Fixes**
- **Android: HTTPS and Nextcloud work** — the app was missing OpenSSL, so every HTTPS connection failed with a “TLS initialization failed” error, and the connection test reported an untrusted certificate even with a correctly set up server. Now the APK includes OpenSSL 3, and Brulion also trusts CA certificates you've installed on your phone, so your own Nextcloud server with your own CA works just like on a computer.
- **Scrolling without jumps** — a long journal, large pages and the Tasks view don't stutter, and the content doesn't jump (before, by as much as 1500 px). On Android, a fling starts at the speed of your finger (before, about 0.7 of that speed), and catching a fling in progress doesn't jerk.
- **Android: typed dates and times are accepted** — a date typed on the touch keyboard in the reminder or date window was lost, and a time only counted when a tap elsewhere moved the focus. Now the entry is confirmed by Enter, leaving the field, hiding the keyboard and the **Save** button; the due date and recurrence windows work the same way. The keyboard's action key now says “Done” instead of “Next”.
- **Android: export suggests a file name** — the system save window opened with an empty name, and now it suggests e.g. `Brulion-2026-10-18.zip` in the Downloads folder.
- **Browser: indexing doesn't stop halfway** — the note index paused until you moved the mouse; now it finishes on its own.
- **Import: safe page names** (in all formats) — names reserved on Windows (`CON`, `NUL`…) get a `_`, so such a notebook also syncs with Windows, and invisible characters that change text direction are removed from file names.

## 0.1.1 — October 16, 2026

**New**
- **Reminder and alarm sound** — in *Settings → Reminders* you choose the **Reminder sound** and the **Alarm sound** separately: Default, Ringtone or Silent; **Play sample** lets you listen to it. This setting applies to this device only.
- **Sound on Android** — **Choose ringtone…** opens the system list of ringtones (including the ones you've added yourself); there's also a Vibrate mode and a **System notification settings** button.
- **Sound on Linux** — a sound from the desktop's sound theme or your own `.oga`, `.ogg` or `.wav` file; it's played by the desktop's notification service (e.g. in GNOME or KDE Plasma).
- **Sound in the browser** — Default or Silent; an alarm with the default sound beeps for a few seconds while Brulion's tab is open.
- **Importing notes is easier to find** — **Import notes** is in the **More** menu (⋮) and in the drawer on a phone; a new notebook has an import button under the empty journal, and the welcome screen has a “Notes in another app?” card.
- **Android: import from the phone** — **Choose files…** (a long press selects several files), **Choose a folder…** (e.g. a whole Obsidian vault or Logseq graph) or a typed path. Brulion recognizes the format by itself, from the content of the files, and neither a large folder nor files from Google Drive freeze the app.

**Changes**
- An empty folder in the page tree in the sidebar shows “Empty folder” when expanded.

**Fixes**
- **Android: a tap does what it should** — tapping an item in the drawer, the All pages list, favorites or the Tasks view, or a block's bullet, opened the context menu, so the page, folder or task didn't open. Now the context menu opens with a long press (or the right mouse button).

## 0.1.0 — October 15, 2026

The first release of Brulion — for Android, Linux and the browser. From the start it can do:

- **Two note modes** — an outline with blocks, indenting, collapsing and zooming in (like Logseq) or a document with continuous text and a live preview (like Obsidian). You pick the mode when creating a page and can change it at any time — see [[Document and outline|Document and outline]].
- **A journal** with a page for every day, and templates — see [[Journal, calendar and templates|Journal, calendar and templates]].
- **Links** between pages, block references, backlinks and a graph of connections, plus tags and properties — see [[Links and backlinks|Links and backlinks]] and [[Tags and properties|Tags and properties]].
- **Search** across the content of all notes (also without Polish letters) and quick switching to pages.
- **Tasks** compatible with the Obsidian Tasks plugin: due dates, priorities, recurrence, the Tasks view and a calendar (month, week, agenda) — see [[Tasks|Tasks]].
- **Reminders and alarms** (`⏰` and `⏰!`) — on Android they work even with the app closed and after the phone restarts. You can type dates in words, in Polish or English. See [[Reminders and alarms|Reminders and alarms]].
- **Calculations** in `calc` blocks (variables, percentages, units, currencies), tables with spreadsheet-like formulas and sums inside text — see [[Calculations|Calculations]].
- **Queries** — a `query` block gathers tasks and blocks from the whole notebook as you go; see [[Queries|Queries]].
- **Sync** through Syncthing (a plain folder, merging conflict copies) or Nextcloud/WebDAV (in the background, three-way merge, protection against mass deletion) — see [[Sync|Sync]].
- **Version history and trash** — compare and restore previous versions of a note, and recover deleted pages.
- **Import** from Obsidian, Logseq, Notion, Evernote, Google Keep, Joplin, Simplenote, Roam, Bear, Markdown and TXT files, HTML and iCalendar, and **export** to 9 formats: ZIP with Markdown, Obsidian layout, Logseq layout, HTML website, a single HTML file, JSON, iCalendar, OPML and a CSV of tasks — see [[Import and export|Import and export]].
- A command palette (Ctrl+K), quick capture to the journal, a toolbar above the keyboard on phones and a “Sample notebook” with notes to try things out.
- The interface in Polish (English available), light and dark themes.
- **Platforms** — Android 9 or newer (arm64 APK), Linux (AppImage for x86_64 and aarch64, a NixOS package) and the browser, also installed as an app and offline.
