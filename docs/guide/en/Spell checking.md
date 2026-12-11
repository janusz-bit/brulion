---
tags: [documentation]
brulion: document
---
# Spell checking

Brulion underlines in red the words its dictionary doesn't know — in English and in Polish, also both languages at once. It checks the block you are editing and the Markdown source (Ctrl+E); the rest of the page stays clean unless you turn on **Underline in the whole page** (see Settings below). A note written in another language can say so with the property `lang` (e.g. `lang: es`): without a dictionary for that language, Brulion underlines nothing in it.

## Correcting
- **On a computer** right-click the underlined word. At the top of the menu are the suggestions — a click inserts the corrected word (Ctrl+Z undoes it). Below them:
  - **Add “…” to dictionary** — the word goes into your personal dictionary and isn't underlined any more,
  - **Ignore** — the word isn't underlined until you close Brulion.
- **On phones and tablets** tap the underlined word — the same suggestions appear.
- **In a block you are not editing** right-click the underlined word: the same suggestions, **Add to dictionary** and **Ignore**. A suggestion corrects the block without opening it (Ctrl+Z undoes it). The text of a `[description](address)` link is underlined there only while you edit the block. On phones and tablets tap the block to edit it, then tap the word.
- **In the Markdown source** (Ctrl+E) right-click the underlined word — on phones and tablets tap it. Ctrl+Z undoes a correction there too.

The word you are typing right now isn't underlined until you finish it.

## What is checked
Only ordinary text. Brulion skips:
- `inline code`, code blocks, calculations (`calc`) and queries,
- in the Markdown source also the properties at the top of the file (the front matter between `---` lines) and formulas between `$$` lines,
- `[[Page]]` links, block references, web and email addresses (the text of a link `[description](address)` is checked),
- `#tags`, dates, reminders, recurrence and task priorities (📅 ⏰ 🔁 ⏫…),
- formulas `$…$`, property names `key::`, the words `TODO`/`DONE`, comments `%%…%%`,
- numbers and words with digits (`mp3`, `COVID-19`), abbreviations in capitals (`PDF`, `NASA`), names like `iPhone`, file names and paths.

Words with a hyphen (`well-known`) and with an apostrophe (`don't`) are checked as a whole or in parts. An abbreviation with a period (`e.g.`, `np.`) is correct if the dictionary knows it with the period.

## Settings
**Settings → Editor**:
- **Check spelling** — turns underlining on and off.
- **Underline in the whole page** — underlines also in the blocks you are not editing. Off by default (on Android every word on the screen would also go to the system's checker).
- **Spelling languages** — *Automatic* (the app's language, the system's language and English: e.g. with a Polish interface, Polish and English), *English*, *Polish* or *Both*. A word is correct if any of the chosen languages knows it.
- **Personal dictionary** — the list of added words: add or remove them here.

The personal dictionary belongs to the notebook: it is saved in the notebook (the file `.brulion/dictionary.txt`, one word per line) and goes with it through sync — Nextcloud and Syncthing alike —, so a word added on the phone is known on the computer too. Words added on two devices at the same time are both kept, and a word removed on one device is gone on the other. A notebook opened for the first time on this version starts with the words this device had before (they were a setting of the device, for all notebooks).

A word added as `London` is also correct as `LONDON`, but not as `london`. A word added in lowercase (`brulion`) is also correct at the start of a sentence (`Brulion`).

## On different devices
- **Computer (Linux, Windows, macOS)** — Brulion loads real Hunspell `.aff`/`.dic` dictionaries from the system (`DICPATH`, `$XDG_DATA_DIRS/hunspell`, `/usr/share/hunspell`, `/usr/share/myspell`, NixOS `/run/current-system/sw/share/hunspell` and `~/.nix-profile/share/hunspell`, LibreOffice dictionary extensions, or macOS `/Library/Spelling`). When no dictionary is installed for the chosen languages, Brulion's own checker stays off by default and leaves spell checking to the native WebView checker; it never marks words without a real dictionary.
- **Android** — Brulion leaves app-level checking off by default so Android's native WebView/keyboard spell checker handles underlining with the system dictionaries.
- **Browser** — without local Hunspell dictionaries, Brulion's own checker stays off by default and the browser's built-in spell checker handles edited text.
