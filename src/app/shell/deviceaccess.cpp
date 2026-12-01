#include "deviceaccess.h"

#include <QJsonArray>
#include <QJsonObject>

using namespace Qt::StringLiterals;

namespace brulion::shell {

QVariantMap DeviceAccess::toMap() const
{
    return {{u"key"_s, key},
            {u"name"_s, name},
            {u"kind"_s, acp::deviceKindName(kind)},
            {u"connection"_s, connection},
            {u"see"_s, scopes.testFlag(acp::Scope::See)},
            {u"steer"_s, scopes.testFlag(acp::Scope::Steer)},
            {u"start"_s, scopes.testFlag(acp::Scope::Start)},
            {u"unpairs"_s, unpairs}};
}

QList<DeviceAccess> pairedAccess(const QVariantList &paired, const QList<DeviceSnapshot> &known)
{
    QList<DeviceAccess> out;
    for (const QVariant &v : paired) {
        const QVariantMap d = v.toMap();
        DeviceAccess a;
        a.key = d.value(u"id"_s).toString();
        if (a.key.isEmpty())
            continue;
        a.name = d.value(u"name"_s).toString();
        a.scopes = acp::scopesFrom(d.value(u"scopes"_s).toStringList()).value_or(acp::Scopes());
        a.unpairs = true;
        for (const DeviceSnapshot &s : known) {
            if (!s.thisDevice && s.id.endsWith(u'#' + a.key)) {
                a.kind = s.kind;
                a.connection = s.connection;
            }
        }
        out << a;
    }
    return out;
}

QList<DeviceAccess> allowedAccess(const QList<DeviceSnapshot> &devices, const QHash<QString, acp::Scopes> &allow)
{
    QList<DeviceAccess> out;
    for (const DeviceSnapshot &s : devices) {
        if (s.thisDevice || s.connection == u"notPaired")
            continue;
        out << DeviceAccess{s.id, s.name, s.kind, s.connection, allow.value(s.id, allow.value(u"*"_s, acp::AllScopes)),
                            false};
    }
    return out;
}

QHash<QString, acp::Scopes> withScope(QHash<QString, acp::Scopes> allow, const QString &key, acp::Scope scope, bool on)
{
    acp::Scopes scopes = allow.value(key, allow.value(u"*"_s, acp::AllScopes));
    scopes.setFlag(scope, on);
    allow.insert(key, scopes);
    return allow;
}

QHash<QString, acp::Scopes> allowFor(const QHash<QString, acp::Scopes> &allow, const QString &url)
{
    QHash<QString, acp::Scopes> out{{u"*"_s, allow.value(u"*"_s, acp::AllScopes)}};
    const QString prefix = url + u'#';
    for (auto it = allow.begin(); it != allow.end(); ++it) {
        if (it.key().startsWith(prefix) && it.key().size() > prefix.size())
            out.insert(it.key().mid(prefix.size()), it.value());
    }
    return out;
}

QJsonObject allowJson(const QHash<QString, acp::Scopes> &allow)
{
    QJsonObject o;
    for (auto it = allow.begin(); it != allow.end(); ++it)
        o.insert(it.key(), QJsonArray::fromStringList(acp::scopeNames(it.value())));
    return o;
}

QHash<QString, acp::Scopes> allowFromJson(const QJsonObject &o)
{
    QHash<QString, acp::Scopes> out;
    for (auto it = o.begin(); it != o.end(); ++it) {
        QStringList names;
        for (const QJsonValue &v : it.value().toArray())
            names << v.toString();
        if (const std::optional<acp::Scopes> s = acp::scopesFrom(names); s && !it.key().isEmpty())
            out.insert(it.key(), *s);
    }
    return out;
}

} // namespace brulion::shell
