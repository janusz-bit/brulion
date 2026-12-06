// The interface's layout as text (uilayout.h): a facade over brulion-uilayout (Rust, docs/RUST.md;
// the bridge is rust/crates/brulion-bridge/src/uilayout.rs). Strings and lists are converted here;
// the reading, printing and the vocabulary are Rust's. tst_uilayout_differential keeps a frozen copy
// of the C++ this replaced and checks both against it.
#include "uilayout/uilayout.h"

#include "bridge/qstring.h"
#include "brulion-bridge/uilayout.rs.h"

#include <utility>

namespace brulion::uilayout {

namespace {

namespace rsl = rs::uilayout;

rust::Vec<rust::String> toRust(const QStringList &list)
{
    rust::Vec<rust::String> out;
    out.reserve(std::size_t(list.size()));
    for (const QString &s : list)
        out.push_back(bridge::toRustString(s));
    return out;
}

QStringList toQt(const rust::Vec<rust::String> &list)
{
    QStringList out;
    out.reserve(qsizetype(list.size()));
    for (const rust::String &s : list)
        out.append(bridge::toQString(s));
    return out;
}

rsl::Layout toRust(const Layout &layout)
{
    rsl::Layout out;
    for (const Place &p : layout.places)
        out.places.push_back(rsl::Place{bridge::toRustString(p.name), toRust(p.items)});
    out.warnings = toRust(layout.warnings);
    return out;
}

} // namespace

const Place *Layout::place(QStringView name) const
{
    for (const Place &p : places)
        if (p.name == name)
            return &p;
    return nullptr;
}

const Vocabulary &defaultVocabulary()
{
    static const Vocabulary vocabulary = [] {
        Vocabulary out;
        for (const rsl::Place &p : rsl::default_vocabulary())
            out.insert(bridge::toQString(p.name), toQt(p.items));
        return out;
    }();
    return vocabulary;
}

Layout parse(QStringView text, const Vocabulary &vocabulary)
{
    rust::Vec<rsl::Place> known;
    for (auto it = vocabulary.cbegin(); it != vocabulary.cend(); ++it)
        known.push_back(rsl::Place{bridge::toRustString(it.key()), toRust(it.value())});
    const bridge::Utf8 utf8(text);
    const rsl::Layout read = rsl::parse(utf8.str(), std::move(known));
    Layout out;
    out.places.reserve(qsizetype(read.places.size()));
    for (const rsl::Place &p : read.places)
        out.places.append(Place{bridge::toQString(p.name), toQt(p.items)});
    out.warnings = toQt(read.warnings);
    return out;
}

QString print(const Layout &layout)
{
    return bridge::toQString(rsl::print(toRust(layout)));
}

QString blockOf(QStringView note)
{
    const bridge::Utf8 utf8(note);
    return bridge::toQString(rsl::block_of(utf8.str()));
}

QStringList shown(const Layout &layout, QStringView place, const QStringList &fallback)
{
    const bridge::Utf8 utf8(place);
    return toQt(rsl::shown(toRust(layout), utf8.str(), toRust(fallback)));
}

} // namespace brulion::uilayout
