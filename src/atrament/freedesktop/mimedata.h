#pragma once
// Data by MIME type on the Linux desktop (docs/ATRAMENT.md "M4: drag and drop on Linux"): what a
// selection or a drag offers and what a paste or a drop reads — Wayland's offers and X11's
// selection targets (XDND's too) name the same types. Text as UTF-8 (`textMimeType`), files as
// text/uri-list's file:// URIs (RFC 2483, percent-encoded UTF-8). Pure: the protocols' code moves
// the bytes.
#include "ui/platform.h"

#include <optional>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace brulion::atrament::freedesktop {

// The text type to ask an owner for, of those it offers: UTF-8 by name first, then the X11 names,
// plain text last (taken as UTF-8); nullopt when it offers no text.
std::optional<std::string> textMimeType(const std::vector<std::string> &offered);

// The types a copy offers its text as, in that order.
const std::vector<std::string> &copiedMimeTypes();

// The local files of a text/uri-list (file:// with no host or localhost; comments, other schemes,
// other hosts and lines with a bad escape left out), as UTF-8 paths.
std::vector<std::string> filesOfUriList(std::string_view list);
// Absolute paths as a text/uri-list (each line ends with CRLF; a relative path left out).
std::string uriListOf(const std::vector<std::string> &files);

// What a drop reads of what a drag offers: its best text type, then text/uri-list.
std::vector<std::string> dropReadTypes(const std::vector<std::string> &offered);
// The bytes read by type as the drop's data: text as "text/plain", text/uri-list as given and its
// files.
using Payloads = std::vector<std::pair<std::string, std::string>>;
DragData dragDataOf(const Payloads &read);
// What a drag of `data` offers, by type, with its bytes: its "text/plain" under every copied type,
// other texts by their own, its files as text/uri-list (unless a text is that already).
Payloads dragPayloads(const DragData &data);
// The bytes of `type` (nullopt: not offered).
std::optional<std::string> payloadOf(const Payloads &payloads, std::string_view type);

} // namespace brulion::atrament::freedesktop
