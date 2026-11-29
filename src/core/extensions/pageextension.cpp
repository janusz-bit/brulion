#include "extensions/pageextension.h"

#include "extensions/notebookhost.h"
#include "markdown/frontmatter.h"
#include "sync/diff.h"
#include "text/text.h"

#include <QCryptographicHash>
#include <QRegularExpression>

#include <algorithm>
#include <optional>

using namespace Qt::StringLiterals;

namespace brulion::extensions {

namespace {

struct Fence
{
    QChar ch;
    qsizetype length = 0;
    QString lang;
};

/// A line that opens a fenced block: indentation, an optional list marker ("- ", "* ", "+ ",
/// "1. ", "1) " — Logseq writes code blocks inside list items), then ``` or ~~~ (three or more).
std::optional<Fence> openingFence(QStringView line)
{
    qsizetype i = 0;
    const auto skipBlanks = [&] {
        while (i < line.size() && (line[i] == u' ' || line[i] == u'\t'))
            ++i;
    };
    skipBlanks();
    if (i + 1 < line.size() && (line[i] == u'-' || line[i] == u'*' || line[i] == u'+') && line[i + 1] == u' ') {
        i += 2;
        skipBlanks();
    } else {
        qsizetype d = i;
        while (d < line.size() && line[d].isDigit() && d - i < 9)
            ++d;
        if (d > i && d + 1 < line.size() && (line[d] == u'.' || line[d] == u')') && line[d + 1] == u' ') {
            i = d + 2;
            skipBlanks();
        }
    }
    if (i >= line.size() || (line[i] != u'`' && line[i] != u'~'))
        return std::nullopt;
    const QChar ch = line[i];
    qsizetype n = 0;
    while (i + n < line.size() && line[i + n] == ch)
        ++n;
    if (n < 3)
        return std::nullopt;
    const QStringView info = line.sliced(i + n).trimmed();
    if (ch == u'`' && info.contains(u'`'))
        return std::nullopt; // inline code, not a fence (CommonMark)
    qsizetype end = 0;
    while (end < info.size() && !info[end].isSpace())
        ++end;
    QString lang = info.first(end).toString().toLower();
    while (lang.startsWith(u'{') || lang.startsWith(u'.'))
        lang.remove(0, 1);
    if (lang.endsWith(u'}'))
        lang.chop(1);
    return Fence{ch, n, lang};
}

bool closesFence(QStringView line, const Fence &open)
{
    const QStringView t = line.trimmed();
    return t.size() >= open.length && std::ranges::all_of(t, [&](QChar c) { return c == open.ch; });
}

bool isCodeLanguage(const QString &lang) { return lang == u"luau" || lang == u"lua"; }

QStringList linesOf(QStringView content)
{
    QStringList out;
    for (QStringView line : content.split(u'\n')) {
        if (line.endsWith(u'\r'))
            line.chop(1);
        out << line.toString();
    }
    return out;
}

/// The line of linesOf(content) the page's text starts at: after the frontmatter the parser
/// finds (markdown::findFrontmatter), 0 without one. The same rule as the page's: what a reader
/// sees as the page's properties is never code that runs, and no code block they see is skipped
/// (a byte order mark before the first `---`, a `---` that is indented).
qsizetype firstBodyLine(QStringView content)
{
    const std::optional<markdown::FrontmatterBlock> frontmatter = markdown::findFrontmatter(content);
    return frontmatter ? content.first(frontmatter->bodyStart).count(u'\n') : 0;
}

/// A code block: its fence lines (close = -1 when it runs to the end) and its own lines.
struct CodeBlock
{
    qsizetype open = 0, close = -1;
    QStringList lines;
};

/// The code blocks of a page from its line `first` on (firstBodyLine()): those of `language`, the
/// extension's Luau when it is "".
QList<CodeBlock> codeBlocks(const QStringList &lines, qsizetype first, const QString &language = QString())
{
    QList<CodeBlock> out;
    std::optional<Fence> fence;
    bool code = false;
    for (qsizetype i = first; i < lines.size(); ++i) {
        const QString &line = lines[i];
        if (!fence) {
            fence = openingFence(line);
            if (fence) {
                code = language.isEmpty() ? isCodeLanguage(fence->lang) : fence->lang == language;
                if (code)
                    out.append(CodeBlock{i, -1, {}});
            }
            continue;
        }
        if (closesFence(line, *fence)) {
            if (code)
                out.last().close = i;
            fence.reset();
            code = false;
            continue;
        }
        if (code)
            out.last().lines << line;
    }
    return out;
}

/// The words of a property value: a list or "a, b c", without brackets, '#' or quotes.
QStringList wordsOf(const QVariant &value)
{
    QStringList raw;
    if (value.metaType().id() == QMetaType::QStringList || value.metaType().id() == QMetaType::QVariantList)
        raw = value.toStringList();
    else
        raw << value.toString();
    QStringList out;
    static const QRegularExpression separators(u"[,;\\s]+"_s);
    for (const QString &item : std::as_const(raw)) {
        for (QString word : item.split(separators, Qt::SkipEmptyParts)) {
            word.remove(u'[').remove(u']').remove(u'"').remove(u'\'');
            while (word.startsWith(u'#'))
                word.remove(0, 1);
            if (!word.isEmpty())
                out << word;
        }
    }
    return out;
}

/// A page property by any of `keys` (case-insensitive): a `key:: value` line, else the frontmatter.
QVariant pageProperty(const ParsedNote &note, std::initializer_list<QStringView> keys)
{
    for (const QVariantMap *map : {&note.properties, &note.frontmatter}) {
        for (auto it = map->cbegin(); it != map->cend(); ++it) {
            for (QStringView key : keys)
                if (it.key().compare(key, Qt::CaseInsensitive) == 0)
                    return it.value();
        }
    }
    return {};
}

QString padded(const QStringList &lines, const QList<CodeBlock> &blocks)
{
    QStringList src(lines.size());
    for (const CodeBlock &b : blocks) {
        for (qsizetype k = 0; k < b.lines.size(); ++k)
            src[b.open + 1 + k] = b.lines[k];
    }
    return src.join(u'\n');
}

} // namespace

bool isExtensionPage(const ParsedNote &note)
{
    // note.tags has every tag of the page (blocks too): the cheap test first.
    if (std::ranges::none_of(extensionTags(), [&](const QString &t) { return note.tags.contains(t); }))
        return false;
    const QStringList tags = pageTags(note);
    return std::ranges::any_of(extensionTags(), [&](const QString &t) { return tags.contains(t); });
}

QString extensionId(const QString &title)
{
    const QString folded = text::foldKey(title);
    QString out;
    out.reserve(folded.size());
    for (const QChar c : folded) {
        if ((c >= u'a' && c <= u'z') || (c >= u'0' && c <= u'9'))
            out += c;
        else if (!out.isEmpty() && !out.endsWith(u'-'))
            out += u'-';
    }
    while (out.endsWith(u'-'))
        out.chop(1);
    out = out.left(64);
    while (out.endsWith(u'-'))
        out.chop(1);
    return out.isEmpty() ? u"extension"_s : out;
}

QList<FencedBlock> fencedBlocks(QStringView content, const QString &language)
{
    const QStringList lines = linesOf(content);
    QList<FencedBlock> out;
    for (const CodeBlock &b : codeBlocks(lines, firstBodyLine(content), language.toLower()))
        out.append(FencedBlock{int(b.open), int(b.close), b.lines});
    return out;
}

ExtensionCode extensionCode(QStringView content)
{
    const QStringList lines = linesOf(content);
    const QList<CodeBlock> blocks = codeBlocks(lines, firstBodyLine(content));
    ExtensionCode out;
    out.source = padded(lines, blocks);
    QStringList parts;
    for (const CodeBlock &b : blocks) {
        parts << b.lines.join(u'\n');
        if (out.firstLine < 0 && !b.lines.isEmpty())
            out.firstLine = int(b.open + 1);
    }
    out.code = parts.join(u"\n\n"_s);
    out.blocks = int(blocks.size());
    out.unclosed = !blocks.isEmpty() && blocks.last().close < 0;
    return out;
}

QString codeBlockAt(QStringView content, int line)
{
    const QStringList lines = linesOf(content);
    for (const CodeBlock &b : codeBlocks(lines, firstBodyLine(content))) {
        const qsizetype end = b.close < 0 ? lines.size() - 1 : b.close;
        if (line >= b.open && line <= end)
            return padded(lines, {b});
    }
    return {};
}

QStringList permissionsFrom(const QStringList &words, QStringList *unknown)
{
    QStringList out;
    for (const QString &word : words) {
        const QString w = text::foldKey(word);
        QString canonical;
        if (w == u"write" || w == u"zapis" || w == u"pisanie")
            canonical = u"write"_s;
        else if (w == u"ai" || w == u"si")
            canonical = u"ai"_s;
        else if (w == u"app" || w == u"aplikacja")
            canonical = u"app"_s;
        else if (w == u"read" || w == u"odczyt")
            continue; // reading is always allowed
        if (canonical.isEmpty()) {
            if (unknown)
                *unknown << word;
        } else if (!out.contains(canonical)) {
            out << canonical;
        }
    }
    out.sort();
    return out;
}

QString extensionHash(const QStringList &permissions, const QString &code)
{
    QStringList sorted = permissions;
    sorted.sort();
    const QByteArray data = "brulion-extension/1\n" + sorted.join(u',').toUtf8() + '\n' + code.toUtf8();
    return QString::fromLatin1(QCryptographicHash::hash(data, QCryptographicHash::Sha256).toHex());
}

Extension PageExtension::extension() const
{
    Extension e;
    e.id = id;
    e.source = source;
    e.permissions = permissions;
    e.name = title;
    return e;
}

PageExtension readPageExtension(const VaultPath &path, const ParsedNote &note, QStringView content)
{
    PageExtension out;
    out.path = path;
    out.title = note.title;
    out.id = extensionId(note.title);
    const ExtensionCode code = extensionCode(content);
    out.source = code.source;
    out.code = code.code;
    out.firstLine = code.firstLine;
    out.blocks = code.blocks;
    QStringList unknown;
    out.permissions = permissionsFrom(wordsOf(pageProperty(note, {u"permissions", u"uprawnienia"})), &unknown);
    out.description = pageProperty(note, {u"description", u"opis"}).toString().trimmed();
    const QStringList overrides = wordsOf(pageProperty(note, {u"overrides", u"zastępuje", u"zastepuje"}));
    out.overrides = overrides.isEmpty() ? QString() : extensionId(overrides.first());
    if (code.blocks == 0)
        out.problems << u"no ```luau block"_s;
    if (code.unclosed)
        out.problems << u"unclosed ```luau block"_s;
    for (const QString &word : std::as_const(unknown))
        out.problems << u"unknown permission: "_s + word;
    out.hash = extensionHash(out.permissions, out.code);
    return out;
}

QString extensionPageText(const QString &language, const QString &description, const QStringList &permissions,
                          const QString &code)
{
    const bool en = language != u"pl"; // (English for every language but Polish)
    QVariantMap properties{{u"tags"_s, QStringList{en ? u"extension"_s : u"rozszerzenie"_s}}};
    const QString descriptionKey = en ? u"description"_s : u"opis"_s;
    const QString permissionsKey = en ? u"permissions"_s : u"uprawnienia"_s;
    if (!description.trimmed().isEmpty())
        properties.insert(descriptionKey, description.simplified());
    QStringList words;
    for (const QString &p : permissionsFrom(permissions))
        words << (p == u"write" && !en ? u"zapis"_s : p);
    if (!words.isEmpty())
        properties.insert(permissionsKey, words);
    QStringList lines{markdown::stringifyFrontmatter(properties, {u"tags"_s, descriptionKey, permissionsKey}).chopped(1)};
    QString body = code;
    body.replace(u"\r\n"_s, u"\n"_s);
    while (body.endsWith(u'\n'))
        body.chop(1);
    // A fence longer than every run of backticks starting a line of the code: the code stays whole.
    qsizetype longest = 0;
    for (const QStringView line : QStringView(body).split(u'\n')) {
        const QStringView t = line.trimmed();
        qsizetype n = 0;
        while (n < t.size() && t.at(n) == u'`')
            ++n;
        longest = std::max(longest, n);
    }
    const QString fence(std::max<qsizetype>(3, longest + 1), u'`');
    lines << fence + u"luau"_s << body << fence;
    return lines.join(u'\n') + u'\n';
}

int errorLine(const QString &title, const QString &error)
{
    const QString first = error.section(u'\n', 0, 0);
    const QString prefix = title + u':';
    if (!first.startsWith(prefix))
        return -1;
    qsizetype i = prefix.size();
    int line = 0;
    while (i < first.size() && first.at(i).isDigit() && line < 10000000)
        line = line * 10 + first.at(i++).digitValue();
    if (i == prefix.size() || i >= first.size() || first.at(i) != u':' || line < 1)
        return -1;
    return line - 1;
}

QString newExtensionPage(const QString &language)
{
    if (language != u"pl") {
        return uR"md(---
tags: [extension]
description: My first extension — a command, a view and a hook.
---
This page is an **extension**: the code in its `luau` blocks runs in Brulion. Change it and save —
Brulion loads it again at once; an error names the line of this page. Everything the code can call
is on the page "Extension API" of Brulion's documentation (the palette: "Brulion Documentation"),
ready pieces to copy on "Extension recipes".

A command in the palette (Ctrl+K): "Hello".

```luau
b.command("hello", function(ctx)
    return "Hello! Today is " .. b.today()
end, { label = "Hello" })
```

A view: the pages tagged #project (the palette: "Projects").

```luau
b.view("projects", function(params)
    local links = {}
    for _, name in b.pages({ tag = "project" }) do
        table.insert(links, b.ui.link(name))
    end
    if #links == 0 then
        return b.ui.empty("No projects", "Tag a page #project.")
    end
    return b.ui.column({ b.ui.heading("Projects"), b.ui.column(links) })
end, nil, { label = "Projects" })
```

A hook: every page saved here, in the Luau console (the palette: "Luau console").

```luau
b.on("save", function(event)
    print("Saved: " .. event.page)
end)
```
)md"_s;
    }
    return uR"md(---
tags: [rozszerzenie]
opis: Moje pierwsze rozszerzenie — polecenie, widok i reakcja na zapis.
---
Ta strona to **rozszerzenie**: kod w jej blokach `luau` działa w Brulionie. Zmień go i zapisz —
Brulion od razu wczyta go od nowa; błąd wskaże wiersz tej strony. Wszystko, co kod może wywołać,
opisuje strona „API rozszerzeń” w dokumentacji Brulionu (w palecie: „Dokumentacja Brulionu”),
a gotowe kawałki do skopiowania — „Przepisy na rozszerzenia”.

Polecenie w palecie (Ctrl+K): „Powitanie”.

```luau
b.command("powitanie", function(ctx)
    return "Dzień dobry! Dziś jest " .. b.today()
end, { label = "Powitanie" })
```

Widok: strony z tagiem #projekt (w palecie: „Projekty”).

```luau
b.view("projekty", function(params)
    local linki = {}
    for _, nazwa in b.pages({ tag = "projekt" }) do
        table.insert(linki, b.ui.link(nazwa))
    end
    if #linki == 0 then
        return b.ui.empty("Brak projektów", "Dodaj do strony tag #projekt.")
    end
    return b.ui.column({ b.ui.heading("Projekty"), b.ui.column(linki) })
end, nil, { label = "Projekty" })
```

Reakcja na zapis: każda zapisana tu strona w konsoli Luau (w palecie: „Konsola Luau”).

```luau
b.on("save", function(zdarzenie)
    print("Zapisano: " .. zdarzenie.page)
end)
```
)md"_s;
}

QString builtinSourcePage(const Extension &builtin, const QString &language)
{
    const bool en = language != u"pl";
    const QString &source = builtin.source;
    QStringList perms;
    for (const QString &p : builtin.permissions)
        perms << (en ? p : p == u"write" ? u"zapis"_s : p == u"app" ? u"aplikacja"_s : p);
    QString out = u"---\n"_s;
    out += en ? u"tags: [extension]\n"_s : u"tags: [rozszerzenie]\n"_s;
    out += (en ? u"overrides: "_s : u"zastępuje: "_s) + builtin.id + u'\n';
    if (!perms.isEmpty())
        out += (en ? u"permissions: ["_s : u"uprawnienia: ["_s) + perms.join(u", "_s) + u"]\n"_s;
    out += en ? u"description: The source of a built-in extension, run from this page.\n"_s
              : u"opis: Kod wbudowanego rozszerzenia, uruchamiany z tej strony.\n"_s;
    out += u"---\n"_s;
    out += en ? u"This page is the **source of a built-in extension**. While it exists and is approved on this device, "
                "the extension runs from this code instead of the built-in one: change it and save, and the change "
                "works at once. Delete the page to go back to the built-in version (Settings → Extensions).\n"_s
              : u"Ta strona to **kod wbudowanego rozszerzenia**. Dopóki istnieje i jest zatwierdzona na tym urządzeniu, "
                "rozszerzenie działa z tego kodu zamiast z wbudowanego: zmień go i zapisz, a zmiana zadziała od razu. "
                "Usuń stronę, żeby wrócić do wersji wbudowanej (Ustawienia → Rozszerzenia).\n"_s;
    // Sections: "-- Parsing ------------" lines (a title, then dashes to the margin).
    static const QRegularExpression section(u"^-- ([^-].*?) -{8,}\\s*$"_s);
    const QString fence = source.contains(u"```"_s) ? u"~~~~"_s : u"```"_s;
    QStringList lines = linesOf(source);
    while (!lines.isEmpty() && lines.last().isEmpty())
        lines.removeLast();
    QString title = en ? u"Start"_s : u"Początek"_s;
    QStringList chunk;
    const auto flush = [&] {
        while (!chunk.isEmpty() && chunk.last().trimmed().isEmpty())
            chunk.removeLast();
        if (chunk.isEmpty())
            return;
        out += u"\n## "_s + title + u"\n\n"_s + fence + u"luau\n"_s + chunk.join(u'\n') + u'\n' + fence + u'\n';
        chunk.clear();
    };
    for (const QString &line : std::as_const(lines)) {
        if (const QRegularExpressionMatch m = section.match(line); m.hasMatch()) {
            flush();
            title = m.captured(1).trimmed();
            continue;
        }
        if (chunk.isEmpty() && line.trimmed().isEmpty())
            continue;
        chunk << line;
    }
    flush();
    return out;
}

QList<CodeDiffLine> codeDiff(const QString &approved, const QString &code, int context)
{
    const auto linesOfCode = [](const QString &text) {
        QStringList lines = text.split(u'\n');
        for (QString &line : lines)
            if (line.endsWith(u'\r'))
                line.chop(1);
        while (!lines.isEmpty() && lines.last().isEmpty())
            lines.removeLast();
        return lines;
    };
    const QStringList a = linesOfCode(approved), b = linesOfCode(code);
    QList<CodeDiffLine> all;
    qsizetype ia = 0, ib = 0;
    const auto same = [&](qsizetype until) {
        for (; ib < until; ++ia, ++ib)
            all.append({CodeDiffLine::Same, b[ib], int(ib + 1), 1});
    };
    for (const sync::DiffHunk &h : sync::diffLines(a, b)) {
        same(h.bStart);
        for (qsizetype i = 0; i < h.aLength; ++i)
            all.append({CodeDiffLine::Removed, a[h.aStart + i], int(h.aStart + i + 1), 1});
        for (qsizetype i = 0; i < h.bLength; ++i)
            all.append({CodeDiffLine::Added, b[h.bStart + i], int(h.bStart + i + 1), 1});
        ia = h.aStart + h.aLength;
        ib = h.bStart + h.bLength;
    }
    same(b.size());
    // Only the changes with their context: a run of unchanged lines longer than that is one line
    // saying how many there are.
    context = std::max(0, context);
    QList<CodeDiffLine> out;
    for (qsizetype i = 0; i < all.size();) {
        if (all[i].kind != CodeDiffLine::Same) {
            out << all[i++];
            continue;
        }
        qsizetype end = i;
        while (end < all.size() && all[end].kind == CodeDiffLine::Same)
            ++end;
        const qsizetype keepBefore = i == 0 ? 0 : context, keepAfter = end == all.size() ? 0 : context;
        if (end - i <= keepBefore + keepAfter + 1) {
            for (; i < end; ++i)
                out << all[i];
            continue;
        }
        for (qsizetype k = 0; k < keepBefore; ++k)
            out << all[i + k];
        CodeDiffLine skipped;
        skipped.kind = CodeDiffLine::Skipped;
        skipped.count = int(end - i - keepBefore - keepAfter);
        skipped.line = all[i + keepBefore].line;
        out << skipped;
        for (qsizetype k = end - keepAfter; k < end; ++k)
            out << all[k];
        i = end;
    }
    return out;
}

} // namespace brulion::extensions
