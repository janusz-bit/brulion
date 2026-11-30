#include "web/webaccessibility.h"

#include "web/webinput.h"

#include <charconv>
#include <cmath>
#include <iterator>

namespace brulion::atrament::web {

namespace {

// The ARIA roles in Role's order; empty: static text (the text itself), no node of its own.
constexpr std::string_view kRoles[] = {
        {},       "application", "group",   "button",   "checkbox",  "radio",       "switch",
        "link",   {},            "heading", "textbox",  "list",      "listitem",    "img",
        "group",  "tablist",     "tab",     "menuitem", "separator", "progressbar", "slider",
        "dialog", "table",       "row",     "cell",     "columnheader",
};
static_assert(std::size(kRoles) == std::size_t(Role::ColumnHeader) + 1);

void appendAscii(std::u16string &out, std::string_view text)
{
    out.append(text.begin(), text.end());
}

// A number as std::to_chars writes it (`args`: its base).
template<class T, class... Args>
void appendChars(std::u16string &out, T value, Args... args)
{
    char buffer[32];
    const auto r = std::to_chars(buffer, buffer + sizeof buffer, value, args...);
    appendAscii(out, std::string_view(buffer, std::size_t(r.ptr - buffer)));
}

void appendNumber(std::u16string &out, double value)
{
    appendChars(out, std::round(value * 100) / 100);
}

void appendEscaped(std::u16string &out, std::u16string_view text)
{
    for (const char16_t c : text) {
        if (c == u'\t')
            out += u"\\t";
        else if (c == u'\n')
            out += u"\\n";
        else if (c == u'\\')
            out += u"\\\\";
        else
            out += c;
    }
}

std::u16string flagsOf(const AccessibilityNode &n)
{
    const AccessibilityStates &s = n.states;
    const std::pair<bool, char16_t> flags[] = {
            {s.focusable, u'f'}, {s.focused, u'F'},  {s.selectable, u's'}, {s.selected, u'S'}, {s.checkable, u'c'},
            {s.checked, u'C'},   {s.mixed, u'm'},    {s.disabled, u'd'},   {s.expandable, u'e'}, {s.expanded, u'E'},
            {s.editable, u't'},  {s.multiline, u'M'}, {s.password, u'p'},  {s.offscreen, u'o'}, {n.hasRange, u'r'},
    };
    std::u16string out;
    for (const auto &[on, letter] : flags)
        if (on)
            out += letter;
    return out;
}

void appendNode(std::u16string &out, const AccessibilityTree &tree, const AccessibilityNode &n)
{
    const AccessibilityNode *parent = tree.parentOf(n);
    const auto tab = [&out] { out += u'\t'; };
    out += domNodeId(n.id);
    tab();
    if (parent)
        out += domNodeId(parent->id);
    tab();
    appendAscii(out, ariaRole(n.role));
    tab();
    out += flagsOf(n);
    for (const float v : {n.bounds.left(), n.bounds.top(), n.bounds.width(), n.bounds.height()}) {
        tab();
        appendNumber(out, std::round(v));
    }
    tab();
    appendNumber(out, n.level);
    for (const float v : {n.range.value, n.range.min, n.range.max}) {
        tab();
        if (n.hasRange)
            appendNumber(out, v);
    }
    tab();
    appendEscaped(out, n.name);
    tab();
    appendEscaped(out, n.value);
    out += u'\n';
}

} // namespace

std::string_view ariaRole(Role role)
{
    return nameAt(kRoles, std::size_t(role), {});
}

std::u16string domSnapshot(const AccessibilityTree &tree)
{
    std::u16string out;
    for (const AccessibilityNode *n : tree.nodes())
        appendNode(out, tree, *n);
    return out;
}

std::u16string domNodeId(AccessNodeId id)
{
    std::u16string out;
    appendChars(out, id, 16);
    return out;
}

std::optional<AccessNodeId> nodeIdFromDom(std::u16string_view text)
{
    // (Empty, too long or not hexadecimal: from_chars says so.)
    std::string ascii;
    for (const char16_t c : text) {
        if (c > 0x7f)
            return std::nullopt;
        ascii += char(c);
    }
    AccessNodeId id{};
    const auto r = std::from_chars(ascii.data(), ascii.data() + ascii.size(), id, 16);
    if (r.ec != std::errc() || r.ptr != ascii.data() + ascii.size() || id == 0)
        return std::nullopt;
    return id;
}

} // namespace brulion::atrament::web
