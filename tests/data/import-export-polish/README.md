# Import / export round trip with Polish names

Fixtures of `tests/web/wasm-app.e2e.mjs` ("import/export round trip", "import of malformed
files") and `tests/desktop/import-export.test.mjs`.

* `vault/` — a small Obsidian vault: `Notatki/Żółw — łąka.md` (CRLF line endings, YAML front
  matter, `[[Cel — ćma]]`, `![[zdjęcie ż.png]]`, an inline `<script>` payload),
  `Notatki/Głęboko/Cel — ćma.md` (CRLF) and `Załączniki/zdjęcie ż.png` (a 4×3 PNG, 76 bytes).
  The browser test zips it (the browser's file chooser takes `.md` and `.zip`), the desktop
  test imports the folder.
* `malformed/` — `pusty.md` (0 bytes) and `stary-cp1250.md` (Windows-1250 bytes, no UTF-8).

The repository's `.gitattributes` (`* -text`) checks every file out byte for byte, so the CRLF
notes stay CRLF on Linux, macOS and Windows; both tests check that before they rely on it.
