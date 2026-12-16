# Third-party notices

Brulion is licensed under the MIT License (`LICENSE`).
Its packages also carry the works of others listed here, each under its own licence.

## Spelling dictionaries (desktop packages)

The desktop packages bundle Hunspell dictionaries from `src-tauri/resources/dictionaries/`, where
their full licence texts and upstream READMEs travel with them (`README.md` there lists sources,
versions and checksums).

### English (United States) — `en_US.aff`, `en_US.dic`

SCOWL-derived Hunspell dictionary, version 2026.02.25, from <https://wordlist.aspell.net/>.

> Copyright 2000-2026 by Kevin Atkinson
>
> Permission to use, copy, modify, distribute, and sell any part of SCOWLv2, or word lists
> created from it, is hereby granted without fee, provided that the above copyright notice
> appears in all copies and that both the above copyright notice and this notice appear in
> supporting documentation. Kevin Atkinson makes no representations about the suitability of
> this database for any purpose. It is provided "as is" without express or implied warranty.

Australian data: Copyright 2016 by Benjamin Titze, under the same terms. The affix file is a
modified version of Geoff Kuenning's Ispell `english.aff` (Copyright 1993, Geoff Kuenning,
Granada Hills, CA; BSD licence with clause 4 removed). The full notices are in
`src-tauri/resources/dictionaries/README_en_US.txt`.

### Polish — `pl_PL.aff`, `pl_PL.dic`

Polish dictionary from sjp.pl (<https://sjp.pl/slownik/en/>), maintained by Marek Futrega,
generated 2017-05-14, as shipped by LibreOffice 6.3.0.4. It is licensed under the GPL, LGPL,
MPL (Mozilla Public License), Apache 2.0 and Creative Commons ShareAlike licences, at the
recipient's choice; Brulion distributes it under Apache 2.0. See
`src-tauri/resources/dictionaries/README_pl_PL.txt`.

### German (Germany) — `de_DE.aff`, `de_DE.dic`

igerman98, version 20161207, <https://www.j3e.de/ispell/igerman98/>.

> igerman98 - dictionaries for German language
> Copyright (C) 1999-2016 Björn Jacke <bjoern@j3e.de>.
>
> This program is free software; you can redistribute it and/or modify it under the terms of
> the GNU General Public License version 2 or 3 as published by the Free Software Foundation.

Brulion ships these standalone Hunspell data files separately under their own GNU GPL version 3
terms (compatible with MIT). Both licence texts ship with it
(`src-tauri/resources/dictionaries/COPYING_GPLv2`, `COPYING_GPLv3`, `Copyright_de_DE.txt`,
`README_de_DE.txt`).
