// PageController: the page's properties as typed fields (docs/UI.md "Page properties") — the
// `pageProperties` description for the properties panel and the page header, the single-property
// edits (markdown/pageprops.h) as undo steps, and the key / value suggestions.
#include "pagecontroller.h"

#include "blocklistmodel.h"
#include "blocktext.h"
#include "editorhost.h"
#include "util/unicode.h"

#include "markdown/frontmatter.h"
#include "markdown/notemode.h"
#include "markdown/noteoptions.h"
#include "markdown/pagelook.h"
#include "markdown/properties.h"
#include "text/text.h"
#include "util/paths.h"

#include <QByteArrayView>
#include <QSet>
#include <QUrl>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::editor {

using markdown::PropertyEditStatus;
using markdown::PropertySource;
using markdown::PropertyType;

namespace {

QString nfcLower(const QString &s)
{
    return unicode::nfc(s).toLower();
}

/// Where property `key` of the page is (`source` when named), else where new ones go.
PropertySource sourceFor(const markdown::PageProperties &props, const QString &source, const QString &key)
{
    if (const auto named = markdown::parsePropertySource(source))
        return *named;
    const auto it = std::ranges::find_if(props.items, [&](const markdown::PageProperty &p) {
        return p.source == PropertySource::Yaml ? p.key == key : nfcLower(p.key) == nfcLower(key);
    });
    return it != props.items.cend() ? it->source : props.addTarget();
}

/// A sentence for a field's error or a toast: why an edit was refused ("" when it was not).
QString reasonFor(PropertyEditStatus status, const QString &type, const QString &keyProblem)
{
    switch (status) {
    case PropertyEditStatus::Changed:
    case PropertyEditStatus::Unchanged: return {};
    case PropertyEditStatus::NotFound: return PageController::tr("This property was changed elsewhere");
    case PropertyEditStatus::Unsafe:
        return PageController::tr("The page's properties are not in a form Brulion can edit safely. Change them in "
                                  "the Markdown source (Ctrl+E).");
    case PropertyEditStatus::KeyExists: return PageController::tr("A property with this name exists");
    case PropertyEditStatus::Reserved:
        return PageController::tr("The note mode is switched with the button in the page header");
    case PropertyEditStatus::InvalidKey:
        if (keyProblem == u"logseqKey")
            return PageController::tr("Logseq-style keys (key:: value) may only have letters a–z, digits, - and _");
        if (keyProblem == u"lineBreak")
            return PageController::tr("A name cannot have line breaks");
        return PageController::tr("Enter a name");
    case PropertyEditStatus::InvalidValue:
        if (type == u"number")
            return PageController::tr("Not a number");
        if (type == u"date")
            return PageController::tr("Not a date");
        if (type == u"datetime")
            return PageController::tr("Not a date and time");
        if (type == u"checkbox")
            return PageController::tr("Neither yes nor no");
        if (type == u"aliases")
            return PageController::tr("An alias with this character cannot be used in a link");
        if (type == u"tags")
            return PageController::tr("Not a tag");
        return PageController::tr("This value cannot be written");
    }
    return {};
}

QVariantMap editResult(PropertyEditStatus status, const QString &reason)
{
    const bool ok = status == PropertyEditStatus::Changed || status == PropertyEditStatus::Unchanged;
    return {{u"ok"_s, ok}, {u"status"_s, markdown::propertyEditStatusName(status)}, {u"reason"_s, reason}};
}

/// The toast after a type change that could not keep the value.
QString lostReason(const QString &type, const QString &value)
{
    if (type == u"number")
        return PageController::tr("The value “%1” is not a number — it was cleared.").arg(value);
    if (type == u"checkbox")
        return PageController::tr("The value “%1” is neither yes nor no — it was cleared.").arg(value);
    if (type == u"date")
        return PageController::tr("The value “%1” is not a date — it was cleared.").arg(value);
    if (type == u"datetime")
        return PageController::tr("The value “%1” is not a date and time — it was cleared.").arg(value);
    return PageController::tr("The value “%1” could not be kept — it was cleared.").arg(value);
}

std::optional<PropertyType> listKind(const QString &kind)
{
    if (kind == u"tags")
        return PropertyType::Tags;
    if (kind == u"aliases")
        return PropertyType::Aliases;
    return std::nullopt;
}

/// A value from QML: a JS array arrives as QtQml's QJSValue — the list it holds, through the
/// converter QtQml registers for its type (the editor's model links no QtQml: docs/ATRAMENT.md
/// "M5, step 2").
QVariant fromQml(const QVariant &value)
{
    if (QByteArrayView(value.metaType().name()) != "QJSValue" || !value.canConvert<QVariantList>())
        return value;
    return value.toList();
}

/// editResult() of setting or adding property `key` as `type` in `source` (a key with a fixed type
/// is checked as that type).
QVariantMap keyEditResult(PropertyEditStatus status, const QString &key, const QString &type, PropertySource source)
{
    const auto fixed = markdown::fixedPropertyType(key);
    return editResult(status, reasonFor(status, fixed ? markdown::propertyTypeName(*fixed) : type,
                                        markdown::checkPropertyKey(key, source)));
}

} // namespace

void PageController::updatePageProperties()
{
    // The leading frontmatter rows — a YAML block, then the first block of `key::` lines — are the
    // page's properties, as the edits (readPageProperties() of the text) and the index see them:
    // more `key::` blocks after a blank line are shown as property rows but are the page's text.
    // In source mode the source text (called after an edit made there and when the mode changes).
    const markdown::BlockDocument &doc = m_model->document();
    QString propertyText = m_sourceMode ? m_sourceText : QString();
    int rows = 0;     // the leading frontmatter rows (none in source mode)
    int yamlRow = -1; // the rows of the two blocks
    int logseqRow = -1;
    while (!m_sourceMode && rows < doc.count() && doc.at(rows).kind == BlockKind::Frontmatter) {
        const bool yaml = markdown::findFrontmatter(doc.at(rows).body).has_value();
        if (yaml ? rows > 0 : logseqRow >= 0)
            break;
        propertyText += doc.at(rows).body + u'\n';
        (yaml ? yamlRow : logseqRow) = rows;
        ++rows;
    }
    QVariantMap map = m_pageProperties;
    if (!m_pagePropertiesRead || propertyText != m_pagePropertiesText) {
        m_pagePropertiesRead = true;
        m_pagePropertiesText = propertyText;
        const markdown::PageProperties props = markdown::readPageProperties(propertyText);
        QVariantList items;
        QVariantList tags;
        QVariantList aliases;
        QSet<QString> seenTags;
        QSet<QString> seenAliases;
        m_lookProperties.clear();
        for (const markdown::PageProperty &p : props.items) {
            items.append(pagePropertyMap(p));
            // The look's properties (keys lower case, as parseNote() keeps them): lists by their items.
            if (const QString key = p.key.toLower(); !m_lookProperties.contains(key))
                m_lookProperties.insert(key, p.type == PropertyType::List ? QVariant(p.items) : p.value);
            const auto fixed = markdown::fixedPropertyType(p.key);
            if (!fixed || p.type != *fixed)
                continue;
            QVariantList &list = *fixed == PropertyType::Tags ? tags : aliases;
            QSet<QString> &seen = *fixed == PropertyType::Tags ? seenTags : seenAliases;
            for (const QString &name : p.items) {
                if (const QString folded = nfcLower(name); !seen.contains(folded)) {
                    seen.insert(folded);
                    list.append(QVariantMap{{u"name"_s, name},
                                            {u"source"_s, markdown::propertySourceName(p.source)},
                                            {u"property"_s, p.key},
                                            {u"editable"_s, p.editable}});
                }
            }
        }
        updateLook();
        updateNoteOptions();
        map = {{u"items"_s, items},
               {u"tags"_s, tags},
               {u"aliases"_s, aliases},
               {u"canAdd"_s, props.canAdd()},
               {u"addTarget"_s, markdown::propertySourceName(props.addTarget())},
               {u"hasYaml"_s, props.yaml.has_value()},
               {u"hasLogseq"_s, props.logseq.has_value()},
               {u"editable"_s, !props.yaml || props.yaml->editable},
               {u"problem"_s, props.yaml ? props.yaml->problem : QString()}};
    }
    int shown = 0;
    while (shown < rows && !m_model->isRowVisible(shown))
        ++shown;
    map.insert(u"visibleRow"_s, shown < rows ? shown : -1);
    // The add row of the block new properties go to, when it is shown (a frontmatter holding only
    // `brulion` is hidden: then the draft adds, also above shown `key::` lines).
    const int addRow = map.value(u"addTarget"_s).toString() == u"logseq" ? logseqRow : yamlRow;
    map.insert(u"addRow"_s, addRow >= 0 && m_model->isRowVisible(addRow) ? addRow : -1);
    if (map == m_pageProperties)
        return;
    m_pageProperties = map;
    Q_EMIT pagePropertiesChanged();
}

void PageController::updateLook()
{
    const markdown::PageLook look = markdown::pageLook(m_lookProperties);
    const markdown::PageCover &c = look.cover;
    QVariantMap cover{{u"kind"_s, QString()}, {u"target"_s, c.target}, {u"position"_s, c.position},
                      {u"url"_s, QString()},  {u"state"_s, QString()}, {u"host"_s, QString()},
                      {u"error"_s, QString()}};
    if (c.kind == markdown::PageCover::Kind::File) {
        const QString path = m_host ? m_host->resolveLink(c.target, m_path) : QString();
        const bool ready = !path.isEmpty() && paths::isPicturePath(path) && m_host->canDecodePicture(path);
        cover.insert(u"kind"_s, u"file"_s);
        cover.insert(u"state"_s, ready ? u"ready"_s : u"missing"_s);
        if (ready)
            cover.insert(u"url"_s, m_host->assetUrl(path).toString());
    } else if (c.kind == markdown::PageCover::Kind::Web) {
        // QML loads nothing from the network: the host's cached copy, once the user allowed it.
        cover.insert(u"kind"_s, u"web"_s);
        const QVariantMap picture = m_host ? m_host->webPicture(c.target) : QVariantMap();
        cover.insert(u"state"_s, picture.value(u"state"_s, u"ask"_s).toString());
        cover.insert(u"url"_s, picture.value(u"url"_s).toString());
        cover.insert(u"error"_s, picture.value(u"error"_s).toString());
        cover.insert(u"host"_s, QUrl(c.target).host());
    }
    const QVariantMap map{{u"icon"_s, pageIconMap(availablePageIcon(look.icon))}, {u"cover"_s, cover}};
    if (map == m_look)
        return;
    m_look = map;
    Q_EMIT lookChanged();
}

void PageController::updateNoteOptions()
{
    const markdown::NoteOptions o = markdown::noteOptions(m_lookProperties);
    const auto flag = [](std::optional<bool> value) { return value ? (*value ? u"on"_s : u"off"_s) : QString(); };
    const QVariantMap map{{u"lineNumbers"_s, flag(o.lineNumbers)},
                          {u"pictureFrames"_s, flag(o.pictureFrames)},
                          {u"pictureBacking"_s, flag(o.pictureBacking)},
                          {u"textWidth"_s, o.textWidth ? markdown::noteTextWidthName(*o.textWidth) : QString()},
                          {u"tasks"_s, o.tasksIgnored ? u"ignore"_s : QString()}};
    if (map == m_noteOptions)
        return;
    m_noteOptions = map;
    Q_EMIT noteOptionsChanged();
}

int PageController::codeLineNumbers() const
{
    const QString v = m_noteOptions.value(u"lineNumbers"_s).toString();
    return v.isEmpty() ? -1 : v == u"on" ? 1 : 0;
}

int PageController::pictureFrames() const
{
    const QString v = m_noteOptions.value(u"pictureFrames"_s).toString();
    return v.isEmpty() ? -1 : v == u"on" ? 1 : 0;
}

int PageController::pictureBacking() const
{
    const QString v = m_noteOptions.value(u"pictureBacking"_s).toString();
    return v.isEmpty() ? -1 : v == u"on" ? 1 : 0;
}

int PageController::textWidth() const
{
    const auto width = markdown::noteTextWidthFromName(m_noteOptions.value(u"textWidth"_s).toString());
    return width ? markdown::noteTextWidthPixels(*width) : -1;
}

namespace {

/// The first property named `key` in any case (either block), or nullptr.
const markdown::PageProperty *findAnyCase(const markdown::PageProperties &props, QStringView key)
{
    const auto it = std::ranges::find_if(
            props.items, [&](const markdown::PageProperty &p) { return p.key.compare(key, Qt::CaseInsensitive) == 0; });
    return it != props.items.cend() ? &*it : nullptr;
}

/// Set `key` where the page has it (any case: the key as written), else where new properties go.
markdown::PropertyEditResult setLookProperty(const QString &content, QStringView key, const QVariant &value,
                                             PropertyType type)
{
    const markdown::PageProperties props = markdown::readPageProperties(content);
    if (const markdown::PageProperty *p = findAnyCase(props, key))
        return markdown::setPageProperty(content, p->source, p->key, value, type);
    return markdown::setPageProperty(content, props.addTarget(), key.toString(), value, type);
}

/// Remove every property named one of `keys` (any case, either block); Unchanged when none.
markdown::PropertyEditResult removeLookProperties(const QString &content, std::initializer_list<QStringView> keys)
{
    markdown::PropertyEditResult out{content, PropertyEditStatus::Unchanged};
    for (const QStringView key : keys) {
        for (int guard = 0; guard < 8; ++guard) {
            const markdown::PageProperties props = markdown::readPageProperties(out.content);
            const markdown::PageProperty *p = findAnyCase(props, key);
            if (!p)
                break;
            const markdown::PropertyEditResult r = markdown::removePageProperty(out.content, p->source, p->key);
            if (r.status != PropertyEditStatus::Changed)
                return {content, r.status};
            out = r;
        }
    }
    return out;
}

/// The first property of the page named one of `keys` (in their order; any case), or nullptr.
const markdown::PageProperty *findFirstOf(const markdown::PageProperties &props, const QStringList &keys)
{
    for (const QString &key : keys) {
        if (const markdown::PageProperty *p = findAnyCase(props, key))
            return p;
    }
    return nullptr;
}

} // namespace

QVariantMap PageController::setNoteOption(const QString &name, const QString &given)
{
    if (refusesEdit())
        return readOnlyResult();
    using markdown::NoteOption;
    const auto option = markdown::parseNoteOptionName(name);
    const QString value = given.trimmed();
    const auto width = markdown::noteTextWidthFromName(value);
    const bool valid = !option ? false
                       : value.isEmpty()                    ? true
                       : *option == NoteOption::TextWidth  ? width.has_value()
                       : *option == NoteOption::Tasks      ? value == u"ignore"
                                                           : value == u"on" || value == u"off";
    if (!valid)
        return editResult(PropertyEditStatus::InvalidValue, tr("Not an option of a note"));
    const QStringList keys = markdown::noteOptionKeys(*option);
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        if (value.isEmpty()) {
            markdown::PropertyEditResult out{content, PropertyEditStatus::Unchanged};
            for (const QString &key : keys) {
                const markdown::PropertyEditResult r = removeLookProperties(out.content, {QStringView(key)});
                if (r.status != PropertyEditStatus::Changed && r.status != PropertyEditStatus::Unchanged)
                    return markdown::PropertyEditResult{content, r.status};
                if (r.status == PropertyEditStatus::Changed)
                    out = r;
            }
            return out;
        }
        // The key the note has (its language decides the value's), else the interface's.
        const markdown::PageProperties props = markdown::readPageProperties(content);
        const markdown::PageProperty *existing = findFirstOf(props, keys);
        const bool polish = existing ? existing->key.compare(keys.value(1), Qt::CaseInsensitive) == 0
                                     : m_locale == dates::UiLocale::Polish;
        QVariant written;
        PropertyType type = PropertyType::Text;
        switch (*option) {
        case NoteOption::LineNumbers:
        case NoteOption::PictureFrames:
        case NoteOption::PictureBacking:
            written = value == u"on";
            type = PropertyType::Checkbox;
            break;
        case NoteOption::TextWidth: written = markdown::noteTextWidthValue(*width, polish); break;
        case NoteOption::Tasks: written = polish ? u"ignoruj"_s : u"ignore"_s; break;
        }
        if (existing)
            return markdown::setPageProperty(content, existing->source, existing->key, written, type);
        return markdown::setPageProperty(content, props.addTarget(), markdown::noteOptionKey(*option, polish), written,
                                         type);
    });
    return editResult(status, reasonFor(status, {}, {}));
}

QVariantMap PageController::setPageIcon(const QString &kind, const QString &name)
{
    if (refusesEdit())
        return readOnlyResult();
    markdown::PageIcon icon;
    if (kind == u"emoji")
        icon = {markdown::PageIcon::Kind::Emoji, name.trimmed()};
    else if (kind == u"app")
        icon = {markdown::PageIcon::Kind::App, name.trimmed()};
    const QString value = markdown::pageIconValue(icon);
    if (!kind.isEmpty() && (value.isEmpty() || markdown::parsePageIcon(value) != icon))
        return editResult(PropertyEditStatus::InvalidValue, tr("Not an emoji or an icon of the app"));
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        if (value.isEmpty())
            return removeLookProperties(content, {markdown::PageIconKey, markdown::PageIconFallbackKey});
        return setLookProperty(content, markdown::PageIconKey, value, PropertyType::Text);
    });
    return editResult(status, reasonFor(status, u"text"_s, {}));
}

QVariantMap PageController::setPageCover(const QString &given)
{
    if (refusesEdit())
        return readOnlyResult();
    const QString target = given.trimmed();
    QString value;
    if (!target.isEmpty()) {
        markdown::PageCover cover = markdown::parsePageCover(target);
        if (cover.kind != markdown::PageCover::Kind::Web) {
            // A notebook file: the shortest link to it, as `[[` completion writes one.
            const QString path = paths::normalize(target);
            QString link = m_host ? m_host->linkTarget(path, m_path) : QString();
            if (link.isEmpty())
                link = path;
            cover = {markdown::PageCover::Kind::File, link, 0.5};
        }
        value = markdown::pageCoverValue(cover);
        // A name no wiki link can hold (`]]`, `|`, `#`) would read as another file.
        if (markdown::parsePageCover(value).target != cover.target)
            return editResult(PropertyEditStatus::InvalidValue, tr("This file's name cannot be used in a link"));
    }
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        if (value.isEmpty())
            return removeLookProperties(content, {markdown::PageCoverKey, markdown::PageCoverPositionKey});
        return setLookProperty(content, markdown::PageCoverKey, value, PropertyType::Text);
    });
    return editResult(status, reasonFor(status, u"text"_s, {}));
}

QVariantMap PageController::setPageCoverPosition(double position)
{
    if (refusesEdit())
        return readOnlyResult();
    const QString value = markdown::coverPositionValue(position);
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        return setLookProperty(content, markdown::PageCoverPositionKey, value, PropertyType::Number);
    });
    return editResult(status, reasonFor(status, u"number"_s, {}));
}

PropertyEditStatus
PageController::applyPropertyEdit(const std::function<markdown::PropertyEditResult(const QString &)> &edit)
{
    if (!m_loaded)
        return PropertyEditStatus::NotFound;
    // A fence being typed is closed first, as save() writes it: the text read again after the edit
    // must not run its code block on over the page.
    closeLoneFence(m_editingUid);
    const QString current = m_sourceMode ? m_sourceText : text();
    const markdown::PropertyEditResult r = edit(current);
    if (r.status != PropertyEditStatus::Changed)
        return r.status;
    if (m_sourceMode) {
        m_sourceText = r.content;
        m_sourceEdited = true;
        Q_EMIT sourceTextChanged();
        markDirty();
        updatePageProperties();
    } else {
        // One undo step; the block being edited (if any) keeps its caret: it follows its block.
        applyText(r.content, Focus{-1, -1});
    }
    resolveMode(false);
    return r.status;
}

bool PageController::applyContentEdit(const std::function<QString(const QString &)> &edit)
{
    if (refusesEdit())
        return false;
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        const QString edited = edit(content);
        return markdown::PropertyEditResult{edited, edited == content ? PropertyEditStatus::Unchanged
                                                                      : PropertyEditStatus::Changed};
    });
    return status == PropertyEditStatus::Changed;
}

QVariantMap PageController::setPageProperty(const QString &source, const QString &key, const QVariant &value,
                                            const QString &type)
{
    if (refusesEdit())
        return readOnlyResult();
    const QString k = key.trimmed();
    PropertySource resolved = PropertySource::Yaml;
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        resolved = sourceFor(markdown::readPageProperties(content), source, k);
        return markdown::setPageProperty(content, resolved, k, fromQml(value),
                                         markdown::parsePropertyType(type).value_or(PropertyType::Text));
    });
    return keyEditResult(status, k, type, resolved);
}

QVariantMap PageController::addPageProperty(const QString &source, const QString &key, const QVariant &value,
                                            const QString &type)
{
    if (refusesEdit())
        return readOnlyResult();
    const QString k = key.trimmed();
    PropertySource resolved = PropertySource::Yaml;
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        resolved = markdown::parsePropertySource(source).value_or(markdown::readPageProperties(content).addTarget());
        return markdown::addPageProperty(content, resolved, k, fromQml(value),
                                         markdown::parsePropertyType(type).value_or(PropertyType::Text));
    });
    return keyEditResult(status, k, type, resolved);
}

QVariantMap PageController::removePageProperty(const QString &source, const QString &key)
{
    if (refusesEdit())
        return readOnlyResult();
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        return markdown::removePageProperty(content, sourceFor(markdown::readPageProperties(content), source, key),
                                            key);
    });
    return editResult(status, reasonFor(status, {}, {}));
}

QVariantMap PageController::renamePageProperty(const QString &source, const QString &oldKey, const QString &newKey)
{
    if (refusesEdit())
        return readOnlyResult();
    const QString k = newKey.trimmed();
    PropertySource resolved = PropertySource::Yaml;
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) {
        resolved = sourceFor(markdown::readPageProperties(content), source, oldKey);
        return markdown::renamePageProperty(content, resolved, oldKey, k);
    });
    return editResult(status, reasonFor(status, {}, markdown::checkPropertyKey(k, resolved)));
}

QVariantMap PageController::setPagePropertyType(const QString &source, const QString &key, const QString &type)
{
    if (refusesEdit())
        return readOnlyResult();
    const auto to = markdown::parsePropertyType(type);
    bool lost = false;
    QString previous;
    const PropertyEditStatus status = applyPropertyEdit([&](const QString &content) -> markdown::PropertyEditResult {
        const markdown::PageProperties props = markdown::readPageProperties(content);
        const markdown::PageProperty *p = props.find(sourceFor(props, source, key), key);
        if (!p)
            return {content, PropertyEditStatus::NotFound};
        if (!to || *to == PropertyType::Unsupported || markdown::fixedPropertyType(p->key))
            return {content, PropertyEditStatus::InvalidValue};
        previous = p->text;
        const auto converted = markdown::convertPropertyValue(p->value, p->type, *to);
        lost = !converted;
        return markdown::setPageProperty(content, p->source, p->key, converted.value_or(QVariant()), *to);
    });
    QVariantMap out = editResult(status, reasonFor(status, type, {}));
    lost = lost && out.value(u"ok"_s).toBool();
    out.insert(u"lost"_s, lost);
    if (lost)
        out.insert(u"reason"_s, lostReason(type, previous));
    return out;
}

QVariantMap PageController::addPageListItem(const QString &kind, const QString &item)
{
    if (refusesEdit())
        return readOnlyResult();
    PropertyEditStatus status = PropertyEditStatus::InvalidValue;
    if (const auto k = listKind(kind))
        status =
                applyPropertyEdit([&](const QString &content) { return markdown::addPageListItem(content, *k, item); });
    return editResult(status, reasonFor(status, kind, {}));
}

QVariantMap PageController::removePageListItem(const QString &kind, const QString &item)
{
    if (refusesEdit())
        return readOnlyResult();
    PropertyEditStatus status = PropertyEditStatus::NotFound;
    if (const auto k = listKind(kind))
        status = applyPropertyEdit(
                [&](const QString &content) { return markdown::removePageListItem(content, *k, item); });
    return editResult(status, reasonFor(status, kind, {}));
}

QVariantList PageController::suggestPropertyKeys(const QString &prefix, int limit) const
{
    QVariantList out;
    if (!m_host || limit <= 0)
        return out;
    QSet<QString> own{nfcLower(markdown::NoteModeKey.toString())};
    for (const QVariantList properties = m_pageProperties.value(u"items"_s).toList(); const QVariant &v : properties)
        own.insert(nfcLower(v.toMap().value(u"key"_s).toString()));
    const QString typed = text::foldKey(prefix.trimmed());
    QVariantList contains;
    for (const QVariantList keys = m_host->propertyKeys(); const QVariant &v : keys) {
        const QVariantMap k = v.toMap();
        const QString key = k.value(u"key"_s).toString();
        if (own.contains(nfcLower(key)))
            continue;
        const QString folded = text::foldKey(key);
        if (typed.isEmpty() || folded.startsWith(typed))
            out.append(k);
        else if (folded.contains(typed))
            contains.append(k);
        if (out.size() >= limit)
            return out;
    }
    out.append(contains.first(std::min(limit - out.size(), contains.size())));
    return out;
}

QVariantList PageController::suggestPropertyValues(const QString &key, const QString &prefix, int limit) const
{
    QVariantList out;
    if (!m_host || limit <= 0)
        return out;
    // What the property holds already is not offered again.
    QSet<QString> held;
    for (const QVariantList properties = m_pageProperties.value(u"items"_s).toList(); const QVariant &v : properties) {
        const QVariantMap p = v.toMap();
        if (nfcLower(p.value(u"key"_s).toString()) != nfcLower(key))
            continue;
        const QStringList items = p.value(u"items"_s).toStringList();
        for (const QString &item : items)
            held.insert(nfcLower(item));
        if (items.isEmpty() && !p.value(u"empty"_s).toBool())
            held.insert(nfcLower(p.value(u"value"_s).toString()));
    }
    const auto add = [&](const QVariantMap &m) {
        if (out.size() < limit && !held.contains(nfcLower(m.value(u"value"_s).toString())))
            out.append(m);
    };
    const QString typed = prefix.trimmed();
    const auto fixed = markdown::fixedPropertyType(key);
    if (typed.startsWith(u"[[") && fixed != PropertyType::Tags && fixed != PropertyType::Aliases) {
        QString query = typed.mid(2);
        if (query.endsWith(u"]]"))
            query.chop(2);
        for (const QVariantList pages = m_host->suggestPages(query, limit); const QVariant &v : pages) {
            const QVariantMap page = v.toMap();
            const QString path = page.value(u"path"_s).toString();
            const QString target = m_host->linkTarget(path, m_path);
            if (target.isEmpty())
                continue;
            add({{u"value"_s, QString(u"[["_s + target + u"]]"_s)},
                 {u"count"_s, 0},
                 {u"kind"_s, u"page"_s},
                 {u"title"_s, page.value(u"title"_s)},
                 {u"path"_s, path}});
        }
        return out;
    }
    if (fixed == PropertyType::Aliases)
        return out;
    if (fixed == PropertyType::Tags) {
        const QString tag = typed.startsWith(u'#') ? typed.mid(1) : typed;
        for (const QVariantList tags = m_host->suggestTags(tag, limit + int(held.size())); const QVariant &v : tags) {
            const QVariantMap t = v.toMap();
            add({{u"value"_s, t.value(u"tag"_s)}, {u"count"_s, t.value(u"count"_s)}, {u"kind"_s, u"tag"_s}});
        }
        return out;
    }
    const QVariantList values = m_host->propertyValues(key, typed, limit + int(held.size()));
    for (const QVariant &v : values) {
        const QVariantMap m = v.toMap();
        add({{u"value"_s, m.value(u"value"_s)}, {u"count"_s, m.value(u"count"_s)}, {u"kind"_s, u"value"_s}});
    }
    return out;
}

QString PageController::notebookPropertyType(const QString &key) const
{
    if (!m_host)
        return {};
    if (!m_notebookTypes) {
        m_notebookTypes.emplace();
        for (const QVariantList keys = m_host->propertyKeys(); const QVariant &v : keys) {
            const QVariantMap k = v.toMap();
            m_notebookTypes->insert(nfcLower(k.value(u"key"_s).toString()), k.value(u"type"_s).toString());
        }
    }
    return m_notebookTypes->value(nfcLower(key.trimmed()));
}

QString PageController::noteLanguage() const
{
    QString lang = m_lookProperties.value(u"lang"_s).toString().trimmed();
    if (lang.isEmpty())
        lang = m_lookProperties.value(u"language"_s).toString().trimmed();
    const auto cut = std::ranges::find_if(lang, [](QChar c) { return c == u'-' || c == u'_'; });
    return lang.left(cut - lang.begin()).toLower();
}

} // namespace brulion::editor
