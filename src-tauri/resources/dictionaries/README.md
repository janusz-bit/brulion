# Brulion's bundled spelling dictionaries

The desktop packages (Linux, Windows, macOS) carry these Hunspell dictionaries, so spell checking
works without dictionaries installed on the machine. `src-tauri/tauri.conf.json`
(`bundle.resources`) puts this folder into Tauri's resource directory as `dictionaries/`, and
`brulion-spell` (`bundled_dictionary_dirs`) finds it there. Dictionaries installed on the machine
for other languages are found as well.

The files are unmodified copies of the dictionaries nixpkgs builds from their upstream releases.

| Files | Language | Source | Version | Licence |
|---|---|---|---|---|
| `en_US.aff`, `en_US.dic` | English (United States) | SCOWL / [wordlist.aspell.net](https://wordlist.aspell.net/), `hunspell-en_US-2026.02.25.zip` | 2026.02.25 | SCOWL licence (permissive, see `README_en_US.txt`); affix file: BSD licence of Geoff Kuenning's Ispell |
| `pl_PL.aff`, `pl_PL.dic` | Polish | [sjp.pl](https://sjp.pl/slownik/en/) via [LibreOffice dictionaries](https://github.com/LibreOffice/dictionaries) `libreoffice-6.3.0.4` | generated 2017-05-14 | GPL, LGPL, MPL, Apache 2.0 and Creative Commons ShareAlike (any of them, see `README_pl_PL.txt`) |
| `de_DE.aff`, `de_DE.dic` | German (Germany) | [igerman98](https://www.j3e.de/ispell/igerman98/) by Björn Jacke, `igerman98-20161207.tar.bz2` | 20161207 | GNU GPL version 2 or version 3 (`Copyright_de_DE.txt`, `COPYING_GPLv2`, `COPYING_GPLv3`) |

Brulion is licensed under the MIT License (`LICENSE`). It distributes the Polish dictionary under
Apache 2.0 (one of its multi-licence choices) and ships the standalone German dictionary data files
(`de_DE.aff`, `de_DE.dic`) separately under their own GNU GPL version 2 or 3 terms (compatible with
MIT; full licence texts are included alongside them).

SHA-256 of the dictionaries:

```
526e1dc32d1c0e8806dd72809c017b5546f2104b08b9424a4c47311aca526cca  en_US.aff
ab012ae86ce4b46b60db5b150869288de9c4a87bc747911764e582125b1b961e  en_US.dic
7c37b9bde78054e43365b488a13859094c88bc66664b5b7a7bb073626454b38e  pl_PL.aff
215fd73aa47b11e7fdd2e4d655e9fe37be4acdae16ff833badcfdfce79110aad  pl_PL.dic
3a0ebc22cd6801722b639aa9b25cd4b85ec4ea2f9a2098e9d9d75bf6f70c1be0  de_DE.aff
0e4632799b13d75c1e205c38fa9def97fd699c61d97fbda02f9384e9454ff040  de_DE.dic
```

To update one, build nixpkgs' `hunspellDicts.<name>` (for example
`nix build --inputs-from . nixpkgs#hunspellDicts.pl_PL`), copy its `share/hunspell/` files and
its `share/doc/` README here, and update this table, `THIRD_PARTY_NOTICES.md` at the repository's
root and the checksums.
