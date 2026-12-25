---
tags: [documentation]
brulion: document
---
# Getting started

## Notebooks and folders
Brulion keeps your notes as plain `.md` files in a folder you choose — that folder is your **notebook**. There is no account and no database; you back it up by copying the folder, and you can open the same folder in Obsidian or Logseq.

On first start the **start screen** asks for a notebook: under **Open or create a notebook** you pick a folder — a new one, one you sync with Syncthing, or an Obsidian vault, which opens as it is — and click **Open notebook** (a folder that does not exist yet is created). **Other ways to start** below it: **Import notes** from another app, **Open from GitHub…** and **Try the sample notebook** — the “Sample notebook” with notes to try things out.

When you come back to the start screen (no notebook open, or “Open another notebook…”), **Recent notebooks** come first: each with its folder and when you last opened it; a click or Enter opens it. A notebook whose folder is gone — deleted, moved, on a drive that is not plugged in — is marked “Folder not found” (or “Not available” when a network folder does not answer); nothing is created there, and **Remove from list** (the × of the row, or Delete) takes it off the list — the folder itself is never touched. Plug the drive in again and the notebook is back. A notebook from a temporary folder that has been cleaned up leaves the list by itself.

You manage your notebooks in the **Notebooks** switcher — open it from the notebook button at the top of the left sidebar (on a phone: in the navigation drawer), from *Settings → Notebook*, or via “Switch notebook” in the command palette (`Ctrl+K`). From there you can:
- **Add a new notebook** — enter a name and folder path (on desktop you can also pick an existing folder with **Open folder…**, and on Android switch to the shared Syncthing folder).
- **Delete a notebook** — click the trash icon next to a notebook and choose **Remove from list only** (files on disk stay untouched) or **Delete folder from disk** (permanently deletes the folder and all its notes; in the browser app it deletes the notebook from browser storage). Deleting the active notebook switches automatically to the next available one.
- **Open Brulion Documentation** — the built-in offline guide available in every app (desktop, Android, and browser). You can also toggle it from the help icon in the sidebar, the mobile drawer or overflow menu, *Settings → About*, the command palette, or with **Ctrl+Shift+B**.

## Your first entry
1. Open the **Journal** (Ctrl+J) — that is today's page.
2. Start typing. Every line that starts with a dash is a separate block.
3. Changes are saved automatically; there is no “Save” button. If another device or program changes the very block you are typing in, both stay: the changed block and, right below it, what you typed — and Brulion tells you so.

The day's page is only created with your first change — just looking doesn't create anything.

## Writing on a phone
While you type, the toolbar sits right above the keyboard — in the journal and on every page, even while you scroll. It has indenting, moving blocks, task, link `[[`, tag `#`, `/` commands, due date, reminder, picture, undo and redo, and **More** (⋯) — the block menu, e.g. with copying a link to the block; when there are more buttons than fit on the screen, swipe the toolbar sideways. The bottom navigation hides while the keyboard is open; the sidebar opens with the notebook's round button (its first letter) in the top left corner, which is always there.

- **Hide keyboard** (the last button of the toolbar) ends typing: it hides the keyboard and the toolbar, and the bottom navigation comes back.
- When you hide the keyboard with the Back button or a key on the keyboard itself, the bottom navigation (Journal, Pages, Search…) comes back and the toolbar stays right above it with all its tools — tap the text and the keyboard returns. A navigation button ends typing and opens its view.
- In a table cell the toolbar has Undo, Redo, **Next cell** and Hide keyboard; in the Markdown source (More → Mode → Source) — `[[`, `#`, `/`, Undo, Redo and Hide keyboard.
- Dialogs that slide up from the bottom (quick capture, reminder, rename), suggestions while typing and form fields (e.g. in the settings) also always stay above the keyboard.

## New page
- **Ctrl+N**, the pencil button next to the notebook's name, or “+” next to the **Pages** section in the sidebar (→ “New page”) make the page at once: “Untitled”, its title selected — type the name and press Enter to go on into the page. When you are on a page inside a folder, the new page goes into the same folder. It gets the mode you chose last (document or outline, see [[Document and outline|Document and outline]]).
- Faster still: **Ctrl+K**, type `new page Ideas`, Enter — the page “Ideas” is made and opened with the caret in it.
- To choose the folder and the mode first: **New page in a folder…** in the command palette (or New page with Shift+Enter). The dialog shows the folder as “In folder: Projects”; the × next to it or “Change…” picks another place. The name can also contain `/`, and then the page goes into a folder: `Projects/Home`.
- Shortcut: type `[[Name of a new page]]` in any note and click the link — the page is created.

## Quick capture
**Ctrl+Shift+N** or **Quick capture** in the command palette (on a phone: hold Brulion's icon → **Quick note**, or its Quick Settings tile) opens a single text field. What you type goes to the end of today's journal (from the documentation, Brulion first returns to your own notebook). Dates in it become due dates and reminders: “call Anna tomorrow at 9”.

## Search and navigation
- **Ctrl+O** or the **Search or type a command…** field in the top bar — jump to a page by typing a few letters of its name. The last item of the list searches for the typed words in the text of all notes, and a `>` at the start switches to commands (like the command palette).
- **Ctrl+Shift+F** — search the text of all notes, and of the notebook's PDFs, documents and pictures ([[Search]]); accents can be left out (“cafe” finds “café”). Whenever the search opens, its field is ready for typing: the previous query is selected, so typing replaces it. On a phone the keyboard waits until you tap the field, so **Search** on the bottom navigation first shows your recent searches.
- **Ctrl+F** — find in the open note (on a phone: page menu → **Find and replace…**), **Ctrl+H** — straight to find and replace. Accents and letter case can be ignored; the “Aa”, “ąa” and “Word” buttons narrow the results. The search covers the note's Markdown text, including link addresses. A single **Ctrl+Z** undoes “Replace all”. In the journal stream you search in the day you are writing in.
- **Global search & replace** (**Ctrl+Shift+H**, or **Search & replace** in search, on a phone in the ⋮ menu there) — replace in all notes. First you see the pages with matches and up to five changed lines of each, before and after; untick a page you don't want to change. A match inside a link is replaced too, and the link may then point somewhere else: to rename a page together with its links, rename it instead. Brulion asks first and says how many places on how many pages it changes; pages changed since the preview are left alone and named. After replacing, the **Undo** button restores the notes that still hold what was written, and **Version history** keeps the old text of each of them too (after a replace of more than 64 MB of text there is only the history). Trash, drawings and other files are skipped.
- **Ctrl+K** — command palette. Before you type, it lists the commands you ran last and a few common ones (Go to, Create, Appearance); typing searches every command.
- **Alt+←** / **Alt+→** — back and forward, like in a browser.

## Sidebar
A narrow icon bar runs along the left edge of the window: at the top the notebook button (it opens the list of notebooks), below it the views — Journal, Calendar, Tasks, Habits, All pages, Tags, Graph, Search and more — in groups split by thin lines, and at the bottom the sync status (a click syncs at once) and Settings. Next to it is the pages panel: the notebook's name with a new page button, and the sections **Pages** (the folder tree), **Favorites** and **Recent**. **Favorites** appears once you star your first page (the star in the page header, the **More** menu or the page's menu in the tree), and **Recent** once you open another page (the open page isn't listed there; the tree shows it). You change the order of the sections in *Settings → Appearance → Layout*, e.g. favorites and recent pages above the tree; *Edit as text…* there writes the whole layout in a few lines — the icon bar's order and groups too: `#rail(tasks, journals, |, search, -graph)` puts Tasks first, starts a group with Search and hides Graph, `#tabs(-bar)` hides the tab bar (the top bar's tab switcher shows the tabs then), and `#more(-qrCode, -history)` hides entries of the ⋮ menu. Written in a `brulion-layout` block of the notebook's settings note, it is the notebook's layout: every device with *Use the notebook's layout* on shows it. Rest the mouse pointer on the icon bar and it widens over the pages panel with each icon's name (and its shortcut under the pointer); move away and it narrows again. If you prefer tooltips, turn off *Names beside the views' icons* in *Settings → Appearance → Layout*. The button on the left of the top bar hides the pages panel — the icon bar stays. On a phone the sidebar opens with the notebook's round button in the top left corner or by swiping from the left edge of the screen — one list you scroll: the notebook's row (a tap switches notebooks), the views the bottom bar does not hold, each with its name, then the pages; at its foot the sync status, Theme and Settings; the floating bar at the bottom has the views you use most: Journal, Pages (all pages and folders), Search, Tasks and Calendar, the one you are in with its name beside the icon (a long press on an icon shows its name). On Android the top bar has no back arrow: the system's Back button or gesture goes back to the previous view.

## Folders
Folders organize pages like directories on disk: the page `Projects/Home` is the file `Home.md` in the folder `Projects`.
- **New folder**: “+” next to the **Pages** section → “New folder” (in the notebook's top folder) or the folder's menu → “New folder…” (inside it). Names with characters that aren't allowed are corrected, and hidden ones (starting with a dot, e.g. `.private`) are rejected.
- The **menu** of a page or folder in the tree opens with a right click or a long press; on a phone also with the “⋯” button on every row. For a folder it has, among others, “Show folder pages”, “Search in folder” and “Export folder…”; for a page — “Copy link”.
- **Moving**: “Move to…” (in the tree menu, in a page's **More** menu, in the **All pages** list and in the command palette) shows the folders with a search field, and the last row, “New folder “…””, creates a folder with the typed name right away. Before moving you see how many links will change. On a computer you can also drag a page or folder with the mouse onto another folder (a closed one opens after a moment) or onto the **Pages** heading — into the top folder; Esc cancels the drag. A slash in the rename dialog (F2) moves as well: “Archive/Home” (in the title edited in the page header, a slash is an ordinary character of the title).
- Links and tags always keep leading to the same page (see [[Links and backlinks#Renaming and moving|Renaming and moving]]). Moving the journal, templates or attachments folder also updates the notebook settings.
- A journal day is an ordinary file too: in the tree, in the **All pages** list, with F2 and in the **More** menu of a day opened as a page (“Open as page”) you can rename or move it — e.g. an entry saved under the wrong date. The **Journal** view shows days by date and doesn't have these commands.
- The tree shows and highlights the open page by itself (turn it off in the “+” menu → “Show the open page”), and “Collapse all” closes all folders. The journal folder is at the top, days newest first.
- **All pages** in a folder (“Show folder pages” or the breadcrumbs above a page) show its subfolders above its pages — that is how you browse the notebook folder by folder, also on a phone. “With subfolders” decides whether the list also includes the pages of subfolders.

Views without their own button — the sync settings, trash, cleanup — open from the command palette (Ctrl+K, on a phone ⋮ → **Command palette**), and import and export are in *Settings → Import / export*; **Settings** is also at the bottom of the icon bar. The **More** menu (⋯) of a note has what you do with that note: its history, export, encryption, icon and cover, and on a computer **Open in new window**. The modes (**Document**, **Outline**, **Source**, **Reading**) are in the bar under the title, on a phone at the top of that menu. The event log is in *Settings → Application* and in the palette.

## Appearance
In *Settings → Appearance* you tailor Brulion to yourself — separately on each device (a theme from the notebook goes over it, below):
- **New look** — Brulion's redesign, in progress: a true-black night and cool paper by day, layers instead of lines, notes in the Literata serif and a **margin** left of the text whose marks say what in the note needs you — amber a reminder, crimson an overdue task (on a computer with the time or the number of days; a click opens the reminder or the date). Every colour has one job: coral is "you are here" and the main button, crimson overdue and deleting, amber reminders, violet tags and agents. The new look replaces the choice of background; **Outline style → Lines** draws bullets as rings joined by lines, like stops on a tram map. Views move to it one by one; turning it off goes back to the look you had.
- **Theme**: light, dark or following the system — three cards, each a small picture of the page in that theme with your accent; **accent colour** (coral — the default —, red, blue, green, teal, violet, graphite or **Custom…** — any color from the grid or typed as `#3b7dd8`). The accent highlights today, the current tab and selections; where the chosen color would be hard to read, Brulion uses a lighter or darker shade of it by itself. Warnings and deleting stay red, reminders and alarms amber.
- **Light background**: paper or white; **dark background**: graphite (the default: layers of grey), ink (warm charcoal layers with warm text), blue-grey or black (saves battery on OLED screens).
- **Text size**, **interface font** (Inter, built in, or any installed font) and **density** — compact fits more on a computer screen (on a phone the buttons stay large).
- **Layout**: which items and sections the sidebar shows, in what order Pages, Favorites and Recent appear, and which five views the bottom navigation has on a phone. Hidden views stay in the command palette and under their shortcuts.

The font of notes (sans-serif — Inter, the default —, serif — Literata — or **Other…**), the code font (JetBrains Mono), the text size and the **line spacing** are in *Settings → Editor*. “Restore the default look” goes back to the original colors and fonts. Brulion brings these three fonts with it, so notes look the same on every device. In the browser there is no choice of fonts — only the built-in ones work.

### Themes
A **theme** is a page of the notebook tagged `#theme` with a `theme` block: Brulion's colours for the light and the dark mode, its fonts, how round its corners are and how much room there is between things — written as data, nothing in it runs. *Settings → Appearance → Themes* lists the notebook's theme pages next to **None**, each with its colours in both modes; a click puts one on, at once, over the settings above. The theme you pick is the notebook's: every device that follows the notebook shows it after a sync. **Only on this device** keeps this device's own instead — a phone may wear a darker one.

````markdown
---
tags: [theme]
description: Paper by day, sea green always.
---
```theme
accent: #1f8a80
radius: 9
light:
  bg: #f4ecd8
dark:
  bg: #14110c
```
````

Edit the page and the theme follows at once. A line Brulion cannot use — a misspelt name, a colour that is none, a font this device does not have — is left out and the rest applies; a muted note at the bottom of the page says which line and why. **Save the look as a theme page** writes the look you have now into a new page: to share a theme, copy its page's file into another notebook or send it. The names of the colours are those of [[Extension API#The app|brulion.app.theme]].

On a computer a thin **status bar** runs along the bottom of the window: the sync status on the left (green “synced”; a click syncs at once), on the right the word count of the open page and the command palette's key.

## Speed and memory
Brulion has every view of the navigation ready at once: a moment after the notebook opens it builds the journal, Tasks, the calendar, All pages, Search, Tags, the graph, Settings and Code mode in the background and keeps them, also while you are in another app or the window is hidden, so switching to one and coming back to Brulion shows it at once, scrolled where you left it. So do the few notes you opened last: going back to one (Back, a link, the switcher) shows it at once, where you were. This takes more memory. On a device with little of it, turn on **Settings → Application → Save memory**: views, menus and dialogs you are not using are then let go of and made again when you need them, and a while after you leave Brulion it gives back what it holds. Either way, when the system says it is short of memory (Android, and on a computer when very little is left), Brulion lets go of what is hidden.

## New version
On Android and Windows, Brulion asks GitHub once a day for the latest release. When there is a newer one, a message appears below the top bar, and **View on GitHub** opens the release page, where you can download it. The × hides the message until the next version. GitHub sees the device's address; nothing about your notes is sent. You turn this off in **Settings → Application → Check for new versions**.

## What next
- [[Document and outline|Document and outline]]
- [[Links and backlinks|Links and backlinks]]
- [[Contents|Contents]]
