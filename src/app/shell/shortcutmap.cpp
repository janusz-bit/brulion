#include "shortcutmap.h"

#include "appsettings.h"

#include "text/text.h"

#include <QKeyCombination>
#include <QKeySequence>

#include <algorithm>
#include <optional>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

constexpr Qt::KeyboardModifiers CommandModifiers = Qt::ControlModifier | Qt::AltModifier | Qt::MetaModifier;

std::optional<QKeyCombination> combinationOf(const QString &normalized)
{
    const QKeySequence seq = QKeySequence::fromString(normalized, QKeySequence::PortableText);
    if (seq.count() != 1)
        return std::nullopt;
    return seq[0];
}

/// Not a key of a shortcut: none, one Qt does not know, or a modifier alone.
bool isNoShortcutKey(int key)
{
    return key == 0 || key == Qt::Key_unknown || key == Qt::Key_Shift || key == Qt::Key_Control || key == Qt::Key_Alt
           || key == Qt::Key_Meta || key == Qt::Key_AltGr || key == Qt::Key_Super_L || key == Qt::Key_Super_R
           || key == Qt::Key_Hyper_L || key == Qt::Key_Hyper_R || key == Qt::Key_CapsLock || key == Qt::Key_NumLock;
}

/// The keys used where commands are not (normalized -> area), built once.
const QHash<QString, QString> &reservedKeys()
{
    static const QHash<QString, QString> keys = [] {
        QHash<QString, QString> out;
        const auto add = [&out](const QString &area, std::initializer_list<const char *> sequences) {
            for (const char *s : sequences) {
                const QString n = ShortcutMap::normalize(QString::fromLatin1(s));
                Q_ASSERT(!n.isEmpty());
                out.insert(n, area);
            }
        };
        // Editing text: the clipboard, undo, moving and selecting by words, Ctrl+Enter (dialogs
        // accept with it too), Alt+Enter (follow a link). (Ctrl+Tab and Ctrl+Shift+Tab are the tab
        // commands' defaults.)
        add(u"text"_s, {"Ctrl+A",         "Ctrl+C",          "Ctrl+V",          "Ctrl+X",           "Ctrl+Z",
                        "Ctrl+Y",         "Ctrl+Shift+Z",    "Ctrl+Ins",        "Shift+Ins",        "Shift+Del",
                        "Ctrl+Backspace", "Ctrl+Del",        "Ctrl+Left",       "Ctrl+Right",       "Ctrl+Up",
                        "Ctrl+Down",      "Ctrl+Home",       "Ctrl+End",        "Ctrl+Shift+Left",  "Ctrl+Shift+Right",
                        "Ctrl+Shift+Up",  "Ctrl+Shift+Down", "Ctrl+Shift+Home", "Ctrl+Shift+End",   "Ctrl+Return",
                        "Ctrl+Enter",     "Alt+Return",      "Alt+Enter",       "Alt+Shift+Return", "Alt+Shift+Enter"});
        // Blocks: fold, the task status menu, moving blocks.
        add(u"blocks"_s, {"Ctrl+.", "Ctrl+Shift+Return", "Ctrl+Shift+Enter", "Alt+Up", "Alt+Down"});
        // The drawing editor (docs/UI.md "Drawing editor").
        add(u"drawing"_s, {"Ctrl+D", "Ctrl+]", "Ctrl+[", "Ctrl+Shift+]", "Ctrl+Shift+[", "Ctrl+Shift+}", "Ctrl+Shift+{",
                           "Alt+H", "Alt+V", "Ctrl+0", "Ctrl++", "Ctrl+-", "Ctrl+=", "Ctrl+Shift+="});
        // The PDF viewer.
        add(u"pdf"_s, {"Ctrl+G", "F3", "Shift+F3"});
        // The canvas view (docs/UI.md "Canvas view"; its other keys are the drawing editor's too).
        add(u"canvas"_s, {"Ctrl+Shift+G"});
        // Tabs: the browsers' keys AppShell has besides the tab commands (docs/UI.md "Tabs, split
        // view and windows").
        add(u"tabs"_s, {"Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9",
                        "Ctrl+PgUp", "Ctrl+PgDown"});
        // Menus: the menu key's and the context menu's.
        add(u"menus"_s, {"F10", "Shift+F10"});
        // The AI chat's list: its first nine conversations (docs/UI.md "AI chat").
        add(u"chat"_s, {"Alt+1", "Alt+2", "Alt+3", "Alt+4", "Alt+5", "Alt+6", "Alt+7", "Alt+8", "Alt+9"});
        return out;
    }();
    return keys;
}

/// Ctrl+Alt with these letters is AltGr on Windows: ą ć ę ł ń ó ś ź ż on the Polish keyboard.
bool isAltGrLetter(QKeyCombination c)
{
    if ((c.keyboardModifiers() & (Qt::ControlModifier | Qt::AltModifier)) != (Qt::ControlModifier | Qt::AltModifier))
        return false;
    switch (c.key()) {
    case Qt::Key_A:
    case Qt::Key_C:
    case Qt::Key_E:
    case Qt::Key_L:
    case Qt::Key_N:
    case Qt::Key_O:
    case Qt::Key_S:
    case Qt::Key_X:
    case Qt::Key_Z: return true;
    default: return false;
    }
}

QString areaName(const QString &area)
{
    if (area == u"text")
        return ShortcutMap::tr("editing text");
    if (area == u"blocks")
        return ShortcutMap::tr("blocks in the editor");
    if (area == u"drawing")
        return ShortcutMap::tr("drawings");
    if (area == u"pdf")
        return ShortcutMap::tr("the PDF viewer");
    if (area == u"canvas")
        return ShortcutMap::tr("the canvas");
    if (area == u"tabs")
        return ShortcutMap::tr("switching tabs");
    if (area == u"chat")
        return ShortcutMap::tr("opening the AI chat's conversations");
    return ShortcutMap::tr("menus");
}

} // namespace

ShortcutMap::ShortcutMap(AppSettings *settings, QObject *parent) : QObject(parent), m_settings(settings) { }

QString ShortcutMap::normalize(const QString &text)
{
    const auto combination = combinationOf(text.trimmed());
    if (!combination || isNoShortcutKey(combination->key()))
        return {};
    const QKeyCombination clean(combination->keyboardModifiers() & ~Qt::KeypadModifier, combination->key());
    const QString out = QKeySequence(clean).toString(QKeySequence::PortableText);
    // Something Qt reads but cannot write back the same way is no shortcut people can type.
    return combinationOf(out) == clean ? out : QString();
}

QString ShortcutMap::reservedUse(const QString &normalized)
{
    const auto combination = combinationOf(normalized);
    if (!combination)
        return {};
    if (isAltGrLetter(*combination))
        return u"altgr"_s;
    return reservedKeys().value(normalized);
}

QString ShortcutMap::reservedIn(const QString &normalized, const QString &scope)
{
    const QString area = reservedUse(normalized);
    // (Code mode shows no drawing, PDF, canvas nor the AI chat's list; its Ctrl+1–9 are its threads.)
    if (scope == u"code"
        && (area == u"drawing" || area == u"pdf" || area == u"canvas" || area == u"tabs" || area == u"chat"))
        return {};
    return area;
}

QString ShortcutMap::ownerKey(const QString &scope, const QString &sequence)
{
    return scope.isEmpty() ? sequence : scope + u'\n' + sequence;
}

bool ShortcutMap::typesText(const QString &normalized)
{
    const auto combination = combinationOf(normalized);
    if (!combination)
        return true;
    if (combination->keyboardModifiers() & CommandModifiers)
        return false;
    const int key = combination->key();
    return key < Qt::Key_F1 || key > Qt::Key_F35;
}

void ShortcutMap::setActions(const QList<Action> &actions)
{
    m_actions = actions;
    load();
}

const ShortcutMap::Action *ShortcutMap::find(const QString &id) const
{
    const auto it = std::ranges::find(m_actions, id, &Action::id);
    return it == m_actions.cend() ? nullptr : &*it;
}

void ShortcutMap::load()
{
    m_custom.clear();
    const QVariantMap stored = m_settings ? m_settings->shortcutOverrides() : QVariantMap();
    for (const Action &a : std::as_const(m_actions)) {
        const auto it = stored.constFind(a.id);
        // (A value with a comma comes back from the INI file as a list: never a shortcut.)
        if (it == stored.cend() || it->typeId() != QMetaType::QString)
            continue;
        const QString text = it->toString().trimmed();
        if (text.isEmpty()) {
            if (!a.defaultSequence.isEmpty())
                m_custom.insert(a.id, QString());
            continue;
        }
        const QString n = normalize(text);
        if (n.isEmpty() || n == a.defaultSequence || typesText(n) || !reservedIn(n, a.scope).isEmpty())
            continue;
        m_custom.insert(a.id, n);
    }
    rebuild();
}

void ShortcutMap::rebuild()
{
    m_effective.clear();
    m_owner.clear();
    // Custom shortcuts first, in the actions' order: one already taken goes (its default may
    // still apply below).
    QStringList dropped;
    for (const Action &a : std::as_const(m_actions)) {
        const auto it = m_custom.constFind(a.id);
        if (it == m_custom.cend() || it->isEmpty())
            continue;
        if (m_owner.contains(ownerKey(a.scope, *it))) {
            dropped.append(a.id);
            continue;
        }
        m_owner.insert(ownerKey(a.scope, *it), a.id);
        m_effective.insert(a.id, *it);
    }
    for (const QString &id : std::as_const(dropped))
        m_custom.remove(id);
    for (const Action &a : std::as_const(m_actions)) {
        if (m_custom.contains(a.id) || a.defaultSequence.isEmpty()
            || m_owner.contains(ownerKey(a.scope, a.defaultSequence)))
            continue;
        m_owner.insert(ownerKey(a.scope, a.defaultSequence), a.id);
        m_effective.insert(a.id, a.defaultSequence);
    }
    Q_EMIT changed();
}

void ShortcutMap::store(const QString &id)
{
    if (!m_settings)
        return;
    const auto it = m_custom.constFind(id);
    m_settings->setShortcutOverride(id, it == m_custom.cend() ? std::nullopt : std::optional<QString>(*it));
}

QVariantMap ShortcutMap::sequences() const
{
    QVariantMap out;
    for (const auto [id, shortcut] : m_effective.asKeyValueRange())
        out.insert(id, shortcut);
    return out;
}

QVariantList ShortcutMap::bindings() const
{
    QVariantList out;
    for (const Action &a : m_actions) {
        const QString s = m_effective.value(a.id);
        if (!s.isEmpty())
            out.append(QVariantMap{{u"id"_s, a.id},
                                   {u"action"_s, a.id},
                                   {u"sequence"_s, s},
                                   {u"scope"_s, a.scope},
                                   {u"shadowed"_s, a.scope.isEmpty() && m_owner.contains(ownerKey(u"code"_s, s))}});
    }
    return out;
}

QVariantList ShortcutMap::shellBindings() const
{
    static const QStringList viewsOwn{u"page.find"_s, u"page.replace"_s, u"page.source"_s, u"page.addProperty"_s};
    QVariantList out;
    for (const Action &a : m_actions) {
        const QString s = m_effective.value(a.id);
        if (!s.isEmpty() && !viewsOwn.contains(a.id) && !(a.id == u"block.copyRef" && s == u"Ctrl+Shift+C"))
            out.append(QVariantMap{{u"id"_s, a.id},
                                   {u"action"_s, a.id},
                                   {u"sequence"_s, s},
                                   {u"scope"_s, a.scope},
                                   {u"shadowed"_s, a.scope.isEmpty() && m_owner.contains(ownerKey(u"code"_s, s))}});
    }
    return out;
}

QString ShortcutMap::sequence(const QString &id) const
{
    return m_effective.value(id);
}

QString ShortcutMap::defaultSequence(const QString &id) const
{
    const Action *a = find(id);
    return a ? a->defaultSequence : QString();
}

bool ShortcutMap::isCustom(const QString &id) const
{
    return m_custom.contains(id);
}

QString ShortcutMap::actionFor(const QString &sequence) const
{
    const QString n = normalize(sequence);
    const QString everywhere = m_owner.value(n);
    return everywhere.isEmpty() ? m_owner.value(ownerKey(u"code"_s, n)) : everywhere;
}

QString ShortcutMap::actionIn(const QString &sequence, const QString &scope) const
{
    return m_owner.value(ownerKey(scope, normalize(sequence)));
}

QString ShortcutMap::scopeOf(const QString &id) const
{
    const Action *a = find(id);
    return a ? a->scope : QString();
}

QString ShortcutMap::title(const QString &id) const
{
    const Action *a = find(id);
    return a ? a->title : QString();
}

QVariantMap ShortcutMap::check(const QString &id, const QString &sequence) const
{
    const Action *a = find(id);
    if (!a)
        return {{u"sequence"_s, normalize(sequence)},
                {u"conflictId"_s, QString()},
                {u"conflictTitle"_s, QString()},
                {u"status"_s, u"unknown"_s},
                {u"message"_s, tr("There is no such command.")}};
    return judge(id, a->scope, sequence);
}

QVariantMap ShortcutMap::checkIn(const QString &scope, const QString &sequence, const QString &except) const
{
    return judge(except, scope, sequence);
}

QVariantMap ShortcutMap::judge(const QString &id, const QString &scope, const QString &sequence) const
{
    const QString n = normalize(sequence);
    QVariantMap out{{u"sequence"_s, n}, {u"conflictId"_s, QString()}, {u"conflictTitle"_s, QString()}};
    const auto result = [&out](const char *status, const QString &message) {
        out.insert(u"status"_s, QString::fromLatin1(status));
        out.insert(u"message"_s, message);
        return out;
    };
    if (n.isEmpty())
        return result(
                "invalid",
                tr("“%1” is not a key combination Brulion can use: press one key with Ctrl, Alt or a function key.")
                        .arg(sequence.trimmed()));
    if (typesText(n))
        return result(
                "typing",
                tr("%1 types or moves the caret in text. Add Ctrl or Alt, or use a function key (F1–F12).").arg(n));
    const QString reserved = reservedIn(n, scope);
    if (reserved == u"altgr")
        return result("reserved", tr("%1 types a Polish letter on Windows (AltGr). Choose another key.").arg(n));
    if (!reserved.isEmpty())
        return result("reserved",
                      tr("%1 is used for %2 and cannot be a command's shortcut.").arg(n, areaName(reserved)));
    if (!id.isEmpty() && (sequence == this->sequence(id) || n == this->sequence(id)))
        return result("same", QString());
    const QString owner = m_owner.value(ownerKey(scope, n));
    if (!owner.isEmpty() && owner != id) {
        out.insert(u"conflictId"_s, owner);
        out.insert(u"conflictTitle"_s, title(owner));
        return result("conflict", tr("%1 is already the shortcut of “%2”.").arg(n, title(owner)));
    }
    return result("ok", QString());
}

bool ShortcutMap::assign(const QString &id, const QString &sequence, bool takeOver)
{
    const QVariantMap verdict = check(id, sequence);
    const QString status = verdict.value(u"status"_s).toString();
    if (status == u"same")
        return true;
    if (status != u"ok" && !(status == u"conflict" && takeOver))
        return false;
    const QString n = verdict.value(u"sequence"_s).toString();
    if (status == u"conflict")
        setNone(verdict.value(u"conflictId"_s).toString());
    if (n == defaultSequence(id))
        m_custom.remove(id);
    else
        m_custom.insert(id, n);
    store(id);
    rebuild();
    return true;
}

void ShortcutMap::clear(const QString &id)
{
    if (!find(id) || sequence(id).isEmpty())
        return;
    setNone(id);
    rebuild();
}

void ShortcutMap::setNone(const QString &id)
{
    // No shortcut is the default of an action without one: nothing custom about it.
    if (defaultSequence(id).isEmpty())
        m_custom.remove(id);
    else
        m_custom.insert(id, QString());
    store(id);
}

QString ShortcutMap::reset(const QString &id)
{
    const Action *a = find(id);
    if (!a || !m_custom.contains(id))
        return {};
    // The action that has its default now ("" for none: no action owns "").
    QString loser = m_owner.value(ownerKey(a->scope, a->defaultSequence));
    if (loser == id)
        loser.clear();
    if (!loser.isEmpty())
        setNone(loser);
    m_custom.remove(id);
    store(id);
    rebuild();
    return loser;
}

void ShortcutMap::resetAll()
{
    m_custom.clear();
    if (m_settings)
        m_settings->clearShortcutOverrides();
    rebuild();
}

QVariantList ShortcutMap::entries(const QString &query, bool assignedOnly) const
{
    const QString q = text::foldKey(query.trimmed());
    QVariantList out;
    for (const Action &a : m_actions) {
        const QString s = m_effective.value(a.id);
        if (assignedOnly && s.isEmpty())
            continue;
        if (!q.isEmpty() && !text::foldKey(a.title).contains(q) && !a.id.contains(q, Qt::CaseInsensitive)
            && !s.contains(q, Qt::CaseInsensitive))
            continue;
        out.append(QVariantMap{{u"id"_s, a.id},
                               {u"action"_s, a.id}, // (a QML delegate cannot name a property "id")
                               {u"title"_s, a.title},
                               {u"sequence"_s, s},
                               {u"defaultSequence"_s, a.defaultSequence},
                               {u"scope"_s, a.scope},
                               {u"custom"_s, m_custom.contains(a.id)}});
    }
    return out;
}

QString ShortcutMap::sequenceForKey(int key, int modifiers) const
{
    if (isNoShortcutKey(key))
        return {};
    Qt::KeyboardModifiers mods = Qt::KeyboardModifiers(modifiers)
                                 & (Qt::ShiftModifier | Qt::ControlModifier | Qt::AltModifier | Qt::MetaModifier);
    if (key == Qt::Key_Backtab) {
        key = Qt::Key_Tab;
        mods |= Qt::ShiftModifier;
    }
    return normalize(QKeySequence(QKeyCombination(mods, Qt::Key(key))).toString(QKeySequence::PortableText));
}

} // namespace brulion::shell
#include "moc_shortcutmap.cpp"
