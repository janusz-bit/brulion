// markdown::parseNote for Rust: UTF-8 in, the blocks flattened out (src/lib.rs).
#include "brulion-core-ffi/src/shim.h"
#include "brulion-core-ffi/src/lib.rs.h"

#include "markdown/parse.h"

#include <QByteArray>
#include <QString>

namespace brulion_ffi {

namespace {
QString fromRust(rust::Str s)
{
    return QString::fromUtf8(s.data(), qsizetype(s.size()));
}
rust::String toRust(QStringView s)
{
    const QByteArray utf8 = s.toUtf8();
    return rust::String(utf8.constData(), std::size_t(utf8.size()));
}
} // namespace

rust::Vec<FfiBlock> parse_note(rust::Str path, rust::Str content)
{
    const brulion::ParsedNote note = brulion::markdown::parseNote(fromRust(path), fromRust(content));
    rust::Vec<FfiBlock> out;
    out.reserve(std::size_t(note.blocks.size()));
    for (const brulion::Block &b : note.blocks) {
        FfiBlock f;
        f.kind = std::uint8_t(b.kind);
        f.depth = b.depth;
        f.heading_level = b.headingLevel;
        f.parent = b.parent;
        f.task = b.task ? std::int8_t(b.task->status) : std::int8_t(-1);
        f.text = toRust(b.text.view());
        for (const QString &t : b.tags)
            f.tags.push_back(toRust(t));
        out.push_back(std::move(f));
    }
    return out;
}

} // namespace brulion_ffi
