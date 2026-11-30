#include "freedesktop/mimedata.h"

#include "freedesktop/xkbinput.h"

#include <algorithm>
#include <array>

namespace brulion::atrament::freedesktop {

namespace {

constexpr std::string_view kUriList = "text/uri-list";
constexpr std::string_view kPlain = "text/plain";

bool contains(const std::vector<std::string> &v, std::string_view s)
{
    return std::find(v.begin(), v.end(), s) != v.end();
}

int hexDigit(char c)
{
    if (c >= '0' && c <= '9')
        return c - '0';
    const char lower = char(c | 0x20);
    return lower >= 'a' && lower <= 'f' ? lower - 'a' + 10 : -1;
}

// `s` with its %XX escapes decoded; nullopt for a bad one or an encoded NUL.
std::optional<std::string> percentDecoded(std::string_view s)
{
    std::string out;
    for (std::size_t i = 0; i < s.size(); ++i) {
        if (s[i] != '%') {
            out += s[i];
            continue;
        }
        const int hi = i + 2 < s.size() ? hexDigit(s[i + 1]) : -1;
        const int lo = hi >= 0 ? hexDigit(s[i + 2]) : -1;
        if (lo < 0 || (hi == 0 && lo == 0))
            return std::nullopt;
        out += char(hi * 16 + lo);
        i += 2;
    }
    return out;
}

bool startsWithNoCase(std::string_view s, std::string_view prefix)
{
    return s.size() >= prefix.size()
           && std::equal(prefix.begin(), prefix.end(), s.begin(),
                         [](char a, char b) { return a == char(b | (b >= 'A' && b <= 'Z' ? 0x20 : 0)); });
}

// The local path of one line of a uri-list (nullopt: not a local file).
std::optional<std::string> fileOfUri(std::string_view uri)
{
    constexpr std::string_view scheme = "file://";
    if (!startsWithNoCase(uri, scheme))
        return std::nullopt;
    uri.remove_prefix(scheme.size());
    const std::size_t slash = uri.find('/');
    if (slash == std::string_view::npos)
        return std::nullopt;
    const std::string_view host = uri.substr(0, slash);
    if (!host.empty() && host != "localhost")
        return std::nullopt;
    return percentDecoded(uri.substr(slash));
}

std::string_view trimmed(std::string_view s)
{
    const auto space = [](char c) { return c == ' ' || c == '\t' || c == '\r'; };
    while (!s.empty() && space(s.front()))
        s.remove_prefix(1);
    while (!s.empty() && space(s.back()))
        s.remove_suffix(1);
    return s;
}

// RFC 3986's unreserved characters and the path's slashes: kept as they are in a URI.
bool unreserved(unsigned char c)
{
    constexpr std::string_view kept = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~/";
    return c != 0 && kept.find(char(c)) != std::string_view::npos;
}

} // namespace

std::optional<std::string> textMimeType(const std::vector<std::string> &offered)
{
    for (const char *type :
         {"text/plain;charset=utf-8", "UTF8_STRING", "text/plain;charset=UTF-8", "STRING", "TEXT", "text/plain"})
        if (contains(offered, type))
            return std::string(type);
    return std::nullopt;
}

const std::vector<std::string> &copiedMimeTypes()
{
    static const std::vector<std::string> types{"text/plain;charset=utf-8", "UTF8_STRING", "text/plain"};
    return types;
}

std::vector<std::string> filesOfUriList(std::string_view list)
{
    std::vector<std::string> files;
    while (!list.empty()) {
        const std::size_t end = list.find('\n');
        const std::string_view line = trimmed(list.substr(0, end));
        list.remove_prefix(end == std::string_view::npos ? list.size() : end + 1);
        if (line.empty() || line.front() == '#')
            continue;
        if (std::optional<std::string> file = fileOfUri(line))
            files.push_back(std::move(*file));
    }
    return files;
}

std::string uriListOf(const std::vector<std::string> &files)
{
    static constexpr std::array<char, 16> hex{'0', '1', '2', '3', '4', '5', '6', '7',
                                              '8', '9', 'A', 'B', 'C', 'D', 'E', 'F'};
    std::string list;
    for (const std::string &file : files) {
        if (file.empty() || file.front() != '/')
            continue;
        list += "file://";
        for (const unsigned char c : file)
            unreserved(c) ? void(list += char(c)) : void((list += '%', list += hex[c >> 4], list += hex[c & 15]));
        list += "\r\n";
    }
    return list;
}

std::vector<std::string> dropReadTypes(const std::vector<std::string> &offered)
{
    std::vector<std::string> types;
    if (std::optional<std::string> text = textMimeType(offered))
        types.push_back(std::move(*text));
    if (contains(offered, kUriList))
        types.emplace_back(kUriList);
    return types;
}

DragData dragDataOf(const Payloads &read)
{
    DragData data;
    for (const auto &[type, bytes] : read) {
        const bool uris = type == kUriList;
        data.texts.emplace_back(uris ? type : std::string(kPlain), utf16FromUtf8(bytes));
        if (uris)
            data.files = filesOfUriList(bytes);
    }
    return data;
}

Payloads dragPayloads(const DragData &data)
{
    Payloads out;
    bool uris = false;
    for (const auto &[type, text] : data.texts) {
        const std::string bytes = utf8FromUtf16(text);
        uris = uris || type == kUriList;
        if (type != kPlain) {
            out.emplace_back(type, bytes);
            continue;
        }
        for (const std::string &copied : copiedMimeTypes())
            out.emplace_back(copied, bytes);
    }
    if (!uris && !data.files.empty())
        out.emplace_back(kUriList, uriListOf(data.files));
    return out;
}

std::optional<std::string> payloadOf(const Payloads &payloads, std::string_view type)
{
    const auto p = std::find_if(payloads.begin(), payloads.end(), [type](const auto &x) { return x.first == type; });
    return p == payloads.end() ? std::nullopt : std::optional<std::string>(p->second);
}

} // namespace brulion::atrament::freedesktop
