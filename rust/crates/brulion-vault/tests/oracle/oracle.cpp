// The C++ vault module's pure parts for the Rust port's differential test (tests/oracle/generate.py):
// config.json, Obsidian's settings, the settings note, the dictionary, the flashcards' settings and
// the path helpers of vaultutil. Build (inside `nix develop`, after
// `BRULION_CLANG=1 BUILD_DIR=build-clang scripts/dev-build.sh brulion_core_vault` made build-clang):
//   L=build-clang/src/core
//   clang++ -std=c++20 -O1 -DQT_NO_CAST_FROM_ASCII -DQT_NO_CAST_TO_ASCII -DQT_NO_KEYWORDS -fPIC \
//       $(pkg-config --cflags Qt6Core) -I src/core rust/crates/brulion-vault/tests/oracle/oracle.cpp \
//       -Wl,--start-group $L/vault/libbrulion_core_vault.a $L/markdown/libbrulion_core_markdown.a \
//       $L/periodic/libbrulion_core_periodic.a $L/dates/libbrulion_core_dates.a \
//       $L/fsrsfit/libbrulion_core_fsrsfit.a $L/text/libbrulion_core_text.a $L/log/libbrulion_core_log.a \
//       $L/util/libbrulion_core_util.a -Wl,--end-group -o oracle $(pkg-config --libs Qt6Core)
// Run with TZ=UTC. Each stdin line is "<mode> <input as hex>" (fields of the input joined by the
// byte 0x1f); each output line the hex of the answer's UTF-8: fields joined by U+001F, records by
// U+001E, list items by U+001D (tests/qt_oracle.rs writes the same).
#include "vault/obsidiansettings.h"
#include "vault/settingsnote.h"
#include "vault/vaultconfig.h"
#include "vault/vaultutil_p.h"

#include <QByteArray>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QStringList>
#include <QVariantMap>

#include <iostream>
#include <string>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar G(0x1d);

QString n(qint64 v) { return QString::number(v); }
QString d(double v) { return QString::number(v, 'g', 17); }
QString b(bool v) { return v ? u"1"_s : u"0"_s; }

QString compact(const QJsonObject &o) { return QString::fromUtf8(QJsonDocument(o).toJson(QJsonDocument::Compact)); }

QString flashcardsText(const FlashcardsConfig &c)
{
    QStringList weights;
    for (double w : c.fsrsWeights)
        weights << d(w);
    return QStringList{c.tags.join(G),
                       c.singleLineSeparator,
                       c.singleLineReversedSeparator,
                       c.multilineSeparator,
                       c.multilineReversedSeparator,
                       c.multilineEndMarker,
                       b(c.clozeHighlights),
                       b(c.clozeBold),
                       b(c.clozeCurly),
                       b(c.foldersAsDecks),
                       b(c.clozesAsInputs),
                       b(c.openRandomNote),
                       c.reviewTags.join(G),
                       c.tagsToIgnore.join(G),
                       c.noteTagsToIgnore.join(G),
                       c.foldersToIgnore.join(G),
                       c.clozePatterns.join(G),
                       n(c.baseEase),
                       d(c.easyBonus),
                       d(c.lapsesIntervalChange),
                       n(c.maxNoteInterval),
                       b(c.loadBalance),
                       weights.join(G)}
            .join(F);
}

QString configText(const VaultConfig &c)
{
    return QStringList{c.journalsFolder,
                       c.journalFileFormat,
                       c.newPagesFolder,
                       c.attachmentsFolder,
                       c.templatesFolder,
                       c.journalTemplate,
                       c.defaultReminderTime.toString(u"HH:mm"_s),
                       n(int(c.weekStartsOn)),
                       n(int(c.journalMode)),
                       n(int(c.pageMode)),
                       c.weeklyFolder,
                       c.weeklyFileFormat,
                       c.weeklyTemplate,
                       c.monthlyFolder,
                       c.monthlyFileFormat,
                       c.monthlyTemplate,
                       c.themePage}
                   .join(F)
           + R + flashcardsText(c.flashcards);
}

QString parsedText(const ParsedVaultConfig &p)
{
    return configText(p.config) + R + p.warnings.join(G) + R + compact(p.raw);
}

/// A config of `kind`: 0 the defaults, 1 one with folders of its own (the bases of the tests).
VaultConfig baseOf(const QByteArray &kind)
{
    VaultConfig c;
    if (kind == "1") {
        c.journalsFolder = u"Dziennik"_s;
        c.weeklyFolder = u"Dziennik"_s;
        c.monthlyFolder = u"Miesiące"_s;
        c.templatesFolder = u"Szablony"_s;
        c.attachmentsFolder = QString();
        c.journalTemplate = u"Szablony/Dzień.md"_s;
        c.weekStartsOn = Qt::Sunday;
    } else if (kind == "2") {
        c.journalsFolder = QString();
        c.weeklyFolder = QString();
        c.monthlyFolder = QString();
        c.attachmentsFolder = u"Załączniki"_s;
    }
    return c;
}

std::optional<QByteArray> fileOf(const QByteArray &field)
{
    if (field.startsWith('+'))
        return field.mid(1);
    return std::nullopt;
}

QStringList listOf(const QByteArray &field)
{
    return field.isEmpty() ? QStringList() : QString::fromUtf8(field).split(G);
}

/// A JSON value as a QVariant (toVariant()), an object {"sl": [...]} as a QStringList.
QVariant variantOf(const QJsonValue &v)
{
    if (v.isObject() && v.toObject().keys() == QStringList{u"sl"_s}) {
        QStringList list;
        for (const QJsonValue &item : v.toObject().value(u"sl"_s).toArray())
            list << item.toString();
        return list;
    }
    return v.toVariant();
}

QString variantText(const QVariant &v)
{
    switch (v.typeId()) {
    case QMetaType::QString: return u"s:"_s + v.toString();
    case QMetaType::Bool: return u"b:"_s + b(v.toBool());
    case QMetaType::Double: return u"d:"_s + d(v.toDouble());
    case QMetaType::Int:
    case QMetaType::LongLong: return u"i:"_s + n(v.toLongLong());
    case QMetaType::QStringList: return u"l:"_s + v.toStringList().join(G);
    case QMetaType::QVariantList: {
        QStringList items;
        for (const QVariant &item : v.toList())
            items << variantText(item);
        return u"v:"_s + items.join(G);
    }
    default: return u"?"_s;
    }
}

QString answer(const QString &mode, const QByteArray &input)
{
    const QList<QByteArray> f = input.split('\x1f');
    const auto raw = [&](int i) { return f.value(i); };
    const auto at = [&](int i) { return QString::fromUtf8(f.value(i)); };
    if (mode == u"config") {
        const ParsedVaultConfig p = parseVaultConfig(input);
        return parsedText(p) + R + QString::fromUtf8(serializeVaultConfig(p.config, p.raw)) + R
               + compact(vaultConfigToJson(p.config));
    }
    if (mode == u"reserialize") { // the config of one file written over another's
        const ParsedVaultConfig a = parseVaultConfig(raw(0)), other = parseVaultConfig(raw(1));
        return QString::fromUtf8(serializeVaultConfig(a.config, other.raw)) + R
               + b(sameVaultConfig(a.config, other.config));
    }
    if (mode == u"moment") {
        const std::optional<QString> qt = qtDateFormatFromMoment(at(0));
        return qt ? u"+"_s + *qt : u"-"_s;
    }
    if (mode == u"usable")
        return b(isUsableJournalFormat(at(0)));
    if (mode == u"obsidian") {
        const ObsidianVaultFiles files{fileOf(raw(0)), fileOf(raw(1)), fileOf(raw(2)), fileOf(raw(3))};
        const ObsidianAdoption a = adoptObsidianSettings(files, listOf(raw(4)), baseOf(raw(5)));
        return configText(a.config) + R + a.adoptedKeys.join(G) + R + a.warnings.join(G);
    }
    if (mode == u"depends")
        return b(obsidianAdoptionDependsOn(at(0), baseOf(raw(1))));
    if (mode == u"note")
        return b(settingsnote::isSettingsNote(at(0))) + R + compact(settingsnote::noteSettings(at(0)));
    if (mode == u"merged")
        return parsedText(settingsnote::mergedConfig(raw(0), at(1)));
    if (mode == u"mergedover") {
        ParsedVaultConfig base;
        base.config = baseOf(raw(0));
        return parsedText(settingsnote::mergedOver(base, at(1)));
    }
    if (mode == u"changed")
        return compact(settingsnote::changedSettings(parseVaultConfig(raw(0)).config, parseVaultConfig(raw(1)).config));
    if (mode == u"migrate")
        return settingsnote::migratedNote(raw(0), at(1), at(2));
    if (mode == u"with") { // note, key, value as the JSON of [value] ("" undefined)
        const QJsonValue value = raw(2).isEmpty() ? QJsonValue(QJsonValue::Undefined)
                                                  : QJsonDocument::fromJson(raw(2)).array().at(0);
        return settingsnote::withSetting(at(0), at(1), value);
    }
    if (mode == u"dict")
        return parseDictionary(at(0)).join(G) + R + serializeDictionary(at(0).split(u'\n'));
    if (mode == u"apply") { // the flashcards of a config.json, a JSON object of the values to apply
        FlashcardsConfig c = parseVaultConfig(raw(0)).config.flashcards;
        QVariantMap values;
        const QJsonObject o = QJsonDocument::fromJson(raw(1)).object();
        for (auto it = o.constBegin(); it != o.constEnd(); ++it)
            values.insert(it.key(), variantOf(*it));
        const bool ok = applyFlashcardsConfig(c, values);
        QStringList settings;
        const QVariantMap m = flashcardsSettings(c);
        for (auto it = m.constBegin(); it != m.constEnd(); ++it)
            settings << it.key() + u'=' + variantText(*it);
        return b(ok) + R + flashcardsText(c) + R + settings.join(G) + R
               + normalizeFlashcardTags(at(2).split(G)).join(G);
    }
    if (mode == u"paths") { // path, dir, other
        const QString p = at(0), dir = at(1), other = at(2);
        const bool within = vaultutil::isWithin(p, dir);
        return QStringList{vaultutil::ancestors(p).join(G),
                           b(within),
                           b(vaultutil::isStrictlyWithin(p, dir)),
                           within ? vaultutil::rebase(p, dir, other) : u"-"_s,
                           vaultutil::insertBeforeExtension(p, u" 2"_s, false),
                           vaultutil::insertBeforeExtension(p, other, true),
                           vaultutil::stripTrashStamp(p),
                           b(vaultutil::isTextPath(p)),
                           b(vaultutil::isTracked(p)),
                           b(vaultutil::isLeftoverTempName(p)),
                           b(isCommentPath(p)),
                           b(isNotebookSettingsFile(p))}
                .join(F);
    }
    if (mode == u"decode")
        return vaultutil::decodeUtf8(input);
    return u"?"_s;
}

} // namespace

int main()
{
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const QString mode = QString::fromStdString(line.substr(0, space));
        const QByteArray input = QByteArray::fromHex(QByteArray::fromStdString(line.substr(space + 1)));
        std::cout << answer(mode, input).toUtf8().toHex().constData() << '\n';
    }
    return 0;
}
