---
tags: [documentation]
brulion: document
---
# Spell checking

Brulion underlines in red the words its dictionary doesn't know — in English, Polish and German, also several languages at once. It checks the block you are editing and the Markdown source (Ctrl+E); the rest of the page stays clean unless you turn on **Underline in the whole page** (see Settings below). A note written in another language can say so with the property `lang` (e.g. `lang: es`): without a dictionary for that language, Brulion underlines nothing in it.

## Correcting
- **On a computer** right-click the underlined word. At the top of the menu are the suggestions — a click inserts the corrected word (Ctrl+Z undoes it). Brulion looks them up when the menu opens (“Looking for suggestions…” stands there meanwhile), so a note full of names or words in another language opens without waiting for them. Below them:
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
- **Spelling languages** — choose *English*, *Polish*, *German*, or several at once (by default Brulion checks the app's language together with English). A word is correct if any of the chosen languages knows it.
- **Personal dictionary** — the list of added words: add or remove them here.

The personal dictionary belongs to the notebook: it is saved in the notebook (the file `.brulion/dictionary.txt`, one word per line) and goes with it through sync — Nextcloud, a synced folder, Syncthing and GitHub/GitLab/Forgejo alike — as well as backups (after a restore, sync or external change it reloads automatically, and restoring an older backup without it never deletes it), so a word added on the phone is known on the computer too. Words added on two devices at the same time are both kept, and a word removed on one device is gone on the other. A notebook opened for the first time on this version starts with the words this device had before (they were a setting of the device, for all notebooks).

A word added as `London` is also correct as `LONDON`, but not as `london`. A word added in lowercase (`brulion`) is also correct at the start of a sentence (`Brulion`).

## On different devices
- **Computer (Linux, Windows, macOS)** — desktop packages bundle Hunspell `.aff`/`.dic` dictionaries for English (`en_US`), Polish (`pl_PL`) and German (`de_DE`), so spell checking works out of the box without installing system dictionaries. Brulion checks user folders (`DICPATH`, `BRULION_SPELL_DICTIONARY_DIRS`) first — letting you override a bundled dictionary — then its bundled dictionaries, and also finds system and LibreOffice dictionaries (`$XDG_DATA_HOME`/`$XDG_DATA_DIRS`, `/usr/share/hunspell`, `/usr/share/myspell`, NixOS `/run/current-system/sw/share/hunspell` and `~/.nix-profile/share/hunspell`, macOS `~/Library/Spelling` and `/Library/Spelling`, Windows `%APPDATA%`/`%LOCALAPPDATA%\hunspell`, LibreOffice dictionary extensions) for additional languages. When no dictionary is installed for a chosen language, Brulion never marks words without a real dictionary.
- **Android** — Brulion leaves app-level checking off by default so Android's native WebView/keyboard spell checker handles underlining with the system dictionaries.
- **Browser** — without local Hunspell dictionaries, Brulion's own checker stays off by default and the browser's built-in spell checker handles edited text.
