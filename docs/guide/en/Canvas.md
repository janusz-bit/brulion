---
tags: [documentation]
aliases: [Canvases, Whiteboard, Whiteboards, Obsidian Canvas, JSON Canvas, Mind map, Board]
brulion: document
---
# Canvas

A **canvas** is a whiteboard: cards laid out freely on an endless surface and connected with lines. A card can be a short text (Markdown), one of your notes, another file of the notebook, or a web address. Groups frame several cards under a label. Use it for planning a project, mind maps, mood boards, a map of how your notes hang together, or a wall of sticky notes before an exam.

A canvas is a `.canvas` file in the open **JSON Canvas** format — the same one Obsidian Canvas uses. A canvas made in Obsidian opens and can be edited in Brulion, and the other way round; Brulion changes only what you change and keeps everything else in the file byte for byte (also settings of Obsidian plugins it doesn't know).

## A new canvas
- In the **Canvas** view, **New board** makes an empty canvas in the notebook's main folder and opens it. Its file gets a name with a number (`canvas-….canvas`). Canvases aren't in the sidebar's list of pages: to rename one, rename its file in the folder of the notebook, or in Obsidian.
- A canvas opens from the list at the top of the **Canvas** view, from a link `[[Plan.canvas]]`, from search and from the quick switcher (`Ctrl+O`). One that another program or a sync adds shows up in that list by itself.

## Adding cards
- **Add card** puts a text card on the canvas; double-click it to write. Text is Markdown: headings, lists, `**bold**`, `[[links]]`, `#tags`, tasks.
- **Add note** lets you choose a page of the notebook, **Add web link** takes an address, and **Add group** adds a frame with a label.
- To connect two cards, select one, press **Connect** and click the other.

## What cards show
- A **text card** shows its Markdown formatted.
- A **note card** shows the title of the page, its first tags and properties, and the beginning of its text. Double-click it, or click its title, to open the page.
- Pictures, drawings, PDFs and other files on a canvas made in Obsidian show their name. Web links show the address, and a click opens it.

## Moving around
- **Move the canvas**: hold `Space` and drag, or drag with the middle mouse button. On a touch screen drag with one finger.
- **Zoom in** and **Zoom out** are in the toolbar, and **Fit** shows the whole canvas, as far as it fits at 35 %.
- On a phone, **Tools** in the toolbar shows the buttons for undo, the grid, export and zoom.

## Selecting and editing
- Click a card or a line to select it; `Shift`+click adds a card to the selection. With a mouse, drag on an empty spot to select several cards with a rectangle; `Ctrl+A` selects all of them.
- Drag selected cards to move them. Drag the bottom right corner of a card to resize it. **Snap to grid** lines cards up while you do either.
- Double-click a text card or a group to edit its text; `Esc` or a click outside ends editing.
- With one card selected, the toolbar has **Connect**, colours and **Delete card**. With a line selected, it has a field for its label, colours and **Delete**.
- With several cards selected, a bar on the canvas aligns them, distributes them evenly, colours, duplicates or deletes them.
- **Undo** and **Redo** (`Ctrl+Z`, `Ctrl+Shift+Z`) work for every change but the label and the colour of a line. `Ctrl+D` duplicates the selected cards and `Del` deletes them.
- The arrow keys move the selected cards by one point, with `Shift` by ten, and with the grid on by a step of it; `Esc` clears the selection.

## Links, search and renaming
- Notes on a canvas and `[[links]]` in its text cards count as links: the note's **backlinks** show the canvas (a click opens it), and so does the graph.
- **Search** finds canvases by the text of their cards; a result opens the canvas.
- When you **rename or move** a page or a file, every canvas that shows it or links to it follows: Brulion rewrites the path in the canvas file.
- Tasks and reminders written on a canvas card are just text there: they don't appear in **Tasks** and never ring.
- **Advanced Canvas portals** from Obsidian (`portal`, `interdimensionalEdges`) render as read-only miniature previews of the target canvas with click-through to open it, guard against missing or cyclic targets, and round-trip all plugin fields losslessly on save.

## Saving, sync and export
- A canvas saves itself a moment after each change. When another device or Obsidian changes it while you have it open, both versions are merged card by card. If its file is damaged or only partly synced, it is left as it is: Brulion says so, keeps your changes, and saves them once the file can be read again.
- When the same canvas changed on two devices, the sync merges it card by card (a card moved on one and edited on the other keeps both changes). When that's not possible, choose in **Sync conflicts** which version to keep. **Keep both** puts the cards of both on one canvas; when one of the files is damaged, only one version can be kept.
- **Export** in the toolbar → **Export PNG** or **Export SVG** downloads a picture of the whole canvas, or of the **Selected cards only**.

> [!example] Try it
> In the **Canvas** view press **New board**, then **Add card** twice, move the cards apart and connect them.
