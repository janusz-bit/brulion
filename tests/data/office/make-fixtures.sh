#!/usr/bin/env bash
# The old binary Office files of tst_documenttext (Word 97–2003 DOC, PowerPoint 97–2003 PPT), written
# by LibreOffice from the flat OpenDocument sources next to them, so a real program made them:
#
#   stary.doc    stary.fodt: a heading, Polish text with a line break, a footnote, a header, a table,
#                a page-number field — UTF-16 pieces
#   ascii.doc    ascii.fodt: two English paragraphs — 8-bit (windows-1252) pieces
#   slajdy.ppt   slajdy.fodp: three slides (Polish, ASCII), speaker notes on the first
#
# Run from anywhere; needs the internet the first time (nixpkgs' LibreOffice). No thumbnail is saved
# (it would be most of a PPT's bytes).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
profile="$(mktemp -d)"
trap 'rm -rf "${profile}"' EXIT
mkdir -p "${profile}/user"
cat > "${profile}/user/registrymodifications.xcu" <<'XCU'
<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Common/Save/Document"><prop oor:name="GenerateThumbnail" oor:op="fuse"><value>false</value></prop></item>
</oor:items>
XCU
soffice=(soffice)
command -v soffice >/dev/null || soffice=(nix shell nixpkgs#libreoffice -c soffice)
for pair in stary.fodt:doc ascii.fodt:doc slajdy.fodp:ppt; do
    "${soffice[@]}" "-env:UserInstallation=file://${profile}" --headless --convert-to "${pair#*:}" "${pair%:*}" >/dev/null
done
ls -l stary.doc ascii.doc slajdy.ppt
