---
tags: [documentation]
brulion: document
---
# Search

**Ctrl+Shift+F** (or **Search** in the icon bar, on a phone in the bottom navigation) searches the whole notebook: the titles and text of your notes, and also the **text of PDFs, documents and pictures** in it. Accents are optional — “cafe” finds “café”, “zolw” finds “żółw” — and the last word may be the start of a word: “wyzn” finds “wyznacznik”. A small typo is forgiven too, but what you typed exactly always comes first. With **search by meaning** on (below), notes close in meaning come in too.

## Results
- A note opens at the line with the words, which are highlighted (the find bar shows “1 of 4”; Enter goes to the next). “+3 more in this note” under a result says how many other lines have them — click it to list those lines under the result, each opening the note there; a table's row shows as its cells.
- A **PDF** shows its page — “Page 3 of 12” — and how many other pages match. It opens in Brulion's PDF viewer **at that page, with the words highlighted**; the arrows of the viewer's search go to the other places.
- A **document** — Word (DOCX, DOC), PowerPoint (PPTX, PPT), OpenDocument text (ODT) or an e-book (EPUB) — shows where the words are: “Slide 3 of 20” for a presentation, “Part 2 of 5” for the others (a part is a few paragraphs; in an e-book, a chapter's file) — and how many others match. It opens the file read-only, with **Open in another app** in its bar; the excerpt under the result shows the passage.
- A **picture** (a photo of a whiteboard, a screenshot) opens with the places of the words framed. **Recognized text** in its bar shows everything that was read in it — you can select and copy it.
- “Recognized text” under a result means the words were read from a picture or a scan (text recognition can make mistakes, so search for a few words if one is not found).
- A PDF, document or picture can also be found by its file name: “wykład” finds “Wykład 3.pdf”.

## Narrowing the search
- **All / Pages / Journals / Attachments** under the field.
- Words in the query itself: `in:pdf`, `in:documents`, `in:pictures`, `in:attachments`, `in:notes`, `in:pages`, `in:journals` — e.g. `in:pdf integral`. Polish works too: `w:załączniki`, `w:dokumenty`, `w:obrazy`, `w:notatki`, `w:dziennik` (also `type:` and `typ:`). Several of them add up: `in:pdf in:pictures`.
- The **Folder** button (or “Search in folder” in a folder's menu) — only one folder and its subfolders.

## Search by meaning
Search can also find notes by **what they mean**, not only by their words: “apple cake” finds “Szarlotka babci”, an English query finds a Polish note, and “kupiłem opony” finds a note about “kupić oponę” — other forms of a word, other languages, related words. It is **off by default**: turn it on in **Settings → Search → Search by meaning**. The first time it downloads a small model (Multilingual E5 Small, 126 MB, best over Wi-Fi), which then runs **on this device, offline** — nothing about your notes is sent anywhere.

- Results by meaning join the results by words, in Search and in **Search the notes for “…”** of the quick switcher (Ctrl+O). What you typed exactly still counts: a note with your words stays among the results.
- A note that holds none of your words but is close in meaning is marked **Close in meaning** ✨; it opens at the passage closest to your query.
- Brulion reads the notebook by meaning **in the background**, at the lowest priority, newest journal days first; meanwhile a line under the search filters says how far it is (“Reading notes by meaning: 120 of 900”) and the notes not read yet are found by their words. The first reading of a big notebook takes a few minutes on a computer, longer on a phone; after that only the notes you change are read again, a moment after you stop typing.
- What was read is kept **on this device** (not in the notebook, so it doesn't go through sync), and opening the notebook again starts from there.
- **Remove** next to the model deletes it and what was read of every notebook; search is by words again.

The model is small, so it is good at related words and other languages, and weaker at whole paraphrases. Encrypted text is never read.

## How attachments are read
Brulion reads attachments **in the background, on this device, offline** — nothing is sent anywhere. The text of a PDF is ready a moment after the notebook opens; a long one is read page by page, so even a 100 MB lecture scan doesn't fill the memory. While reading, a line under the search filters says so (“Reading attachments… 3 of 40”), with **Pause**. A sync in progress and typing come first: reading waits.

What was read is kept on this device (not in the notebook, so it doesn't go through sync): an unchanged file is never read again, and a renamed or moved one keeps its text. A changed file is read again.

**Documents** (DOCX, PPTX, ODT, EPUB), **spreadsheets** (XLSX, ODS) and **presentations in ODP** are ZIP files of XML, so their text is read straight from them, in reading order: paragraphs, text boxes, footnotes, slides' text with their speaker notes, a spreadsheet's cells sheet by sheet (values, not formulas), an e-book's chapters in order; nothing inside (macros, say) is ever run. A scanned PDF whose pages were recognized can keep that text: **Make searchable** in the PDF's **⋯** menu writes the recognized words into the file as invisible text, so other PDF apps can search and select them too. **RTF** files (WordPad, older Word) are read too: their paragraphs, Polish letters included — and so are the old **Word 97–2003 (DOC)** and **PowerPoint 97–2003 (PPT)** files: a document's text with its footnotes and headers, a presentation's slides in order with their speaker notes. A password-protected or damaged document — and one that is far larger than a real one — is found by its file name only. No text recognition is needed.

## Text recognition (OCR)
A scanned PDF page or a picture has no text of its own — **text recognition** reads it from the picture. It is **off by default**, because it takes about a second of one processor core per page (at the lowest priority, so the computer stays responsive). Turn it on in **Settings → Search → Recognize text in pictures and scans (OCR)**. Then:
- photos of notes and whiteboards, screenshots and scans become searchable,
- so do the pictures inside documents — a whiteboard's photo pasted into Word, a slide that is one picture, an e-book's figure: their words find the document at that page,
- a scanned page in the PDF viewer can be searched too (Ctrl+F), with the words highlighted.

**Recognition languages** are automatic — the language of Brulion and English — or chosen by hand. Changing them reads the recognized pages again.

## Settings → Search
- **Search in attachments** — turns reading PDFs, documents and pictures on and off.
- **Recognize text in pictures and scans (OCR)** and its **languages**.
- **In this notebook** — how many files and pages were read, what is being read now, **Pause** / **Resume**.
- **Text kept on this device** — its size; **Clear** reads every file again.
- **Search by meaning** — on and off (the first time it downloads the model), **The model's file** (Download, Stop, Remove), **In this notebook** — how many notes can be found by meaning.

## On different devices
- **Computer (Linux, Windows)** — PDFs are read everywhere. Text recognition uses Tesseract: the Nix package has it with Polish and English built in; elsewhere install it — on Linux the packages `tesseract-ocr`, `tesseract-ocr-pol` and `tesseract-ocr-eng`, on Windows the Tesseract installer (UB Mannheim) with Polish — and restart Brulion. Settings → Search tells you if it is missing. More languages: put their `*.traineddata` files into the folder Settings names.
- **Android** — the text of PDFs from Android 15; no text recognition on the phone (it would make the app much bigger).
- **Browser** — the web version doesn't read PDFs or pictures; it opens them in a new tab, where the browser's own viewer searches them. It doesn't search by meaning either: search there is by words.
- **Search by meaning** runs offline on desktop via local embeddings (or an OpenAI-compatible embeddings endpoint); on Android and in the browser, Brulion uses its lightweight pure-Rust local fallback or a configured remote OpenAI-compatible embeddings endpoint (no on-device GGUF model runs on Android).
