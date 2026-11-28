// Path helpers of the vault (vaultutil_p.h), its bounded reads, and .brulion/config.json parsing
// (vaultconfig.h).
#include "filesystemtraits.h"
#include "vault/vaultconfig.h"
#include "vault/vaultutil_p.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QTemporaryDir>
#include <QTest>

using namespace brulion;
using namespace Qt::StringLiterals;

class TestVaultPaths : public QObject {
    Q_OBJECT
private Q_SLOTS:
    // ---- path helpers --------------------------------------------------------------------
    void ancestors_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<QStringList>("expected");
        QTest::newRow("deep") << u"a/b/c.md"_s << QStringList{u"a"_s, u"a/b"_s};
        QTest::newRow("top level") << u"c.md"_s << QStringList{};
        QTest::newRow("polish") << u"Książki/Żółw/Lalka.md"_s << QStringList{u"Książki"_s, u"Książki/Żółw"_s};
        QTest::newRow("empty") << QString() << QStringList{};
    }
    void ancestors()
    {
        QFETCH(QString, path);
        QFETCH(QStringList, expected);
        QCOMPARE(vaultutil::ancestors(path), expected);
    }

    void within_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<QString>("dir");
        QTest::addColumn<bool>("within");
        QTest::addColumn<bool>("strictly");
        QTest::newRow("inside") << u"a/b.md"_s << u"a"_s << true << true;
        QTest::newRow("same") << u"a"_s << u"a"_s << true << false;
        QTest::newRow("prefix only") << u"ab/c.md"_s << u"a"_s << false << false;
        QTest::newRow("root contains all") << u"x.md"_s << QString() << true << true;
        QTest::newRow("root itself") << QString() << QString() << true << false;
        QTest::newRow("sibling with space") << u"a b/c.md"_s << u"a"_s << false << false;
        QTest::newRow("deeper") << u".trash/a/b/c.md"_s << u".trash"_s << true << true;
    }
    void within()
    {
        QFETCH(QString, path);
        QFETCH(QString, dir);
        QFETCH(bool, within);
        QFETCH(bool, strictly);
        QCOMPARE(vaultutil::isWithin(path, dir), within);
        QCOMPARE(vaultutil::isStrictlyWithin(path, dir), strictly);
    }

    void rebase_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<QString>("from");
        QTest::addColumn<QString>("to");
        QTest::addColumn<QString>("expected");
        QTest::newRow("file in folder") << u"a/x/y.md"_s << u"a"_s << u"b"_s << u"b/x/y.md"_s;
        QTest::newRow("the folder itself") << u"a"_s << u"a"_s << u"Archiwum/a"_s << u"Archiwum/a"_s;
        QTest::newRow("to root") << u"a/x.md"_s << u"a"_s << QString() << u"x.md"_s;
        QTest::newRow("from root") << u"x.md"_s << QString() << u"b"_s << u"b/x.md"_s;
        QTest::newRow("polish") << u"Projekty/Dom/ściana.md"_s << u"Projekty"_s << u"Archiwum/Projekty 2025"_s
                                << u"Archiwum/Projekty 2025/Dom/ściana.md"_s;
    }
    void rebase()
    {
        QFETCH(QString, path);
        QFETCH(QString, from);
        QFETCH(QString, to);
        QFETCH(QString, expected);
        QCOMPARE(vaultutil::rebase(path, from, to), expected);
    }

    void insertBeforeExtension_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<bool>("isDir");
        QTest::addColumn<QString>("expected");
        QTest::newRow("markdown") << u"a/b.md"_s << false << u"a/b 2.md"_s;
        QTest::newRow("no extension") << u"a/Zakupy"_s << false << u"a/Zakupy 2"_s;
        QTest::newRow("dot file") << u".env"_s << false << u".env 2"_s;
        QTest::newRow("dot in folder name") << u"v1.0/notatka"_s << false << u"v1.0/notatka 2"_s;
        QTest::newRow("folder keeps dots") << u"Archiwum.2025"_s << true << u"Archiwum.2025 2"_s;
        QTest::newRow("two dots") << u"plik.tar.gz"_s << false << u"plik.tar 2.gz"_s;
        QTest::newRow("keeps case") << u"Raport.PDF"_s << false << u"Raport 2.PDF"_s;
    }
    void insertBeforeExtension()
    {
        QFETCH(QString, path);
        QFETCH(bool, isDir);
        QFETCH(QString, expected);
        QCOMPARE(vaultutil::insertBeforeExtension(path, u" 2"_s, isDir), expected);
    }

    void uniqueName()
    {
        const QSet<QString> taken{u"Nowa notatka.md"_s, u"Nowa notatka 2.md"_s, u"Raport.PDF"_s, u"Projekt"_s};
        const auto isTaken = [&](const QString &p) { return taken.contains(p); };
        QCOMPARE(vaultutil::uniqueName(u"Inna.md"_s, isTaken), u"Inna.md"_s);
        QCOMPARE(vaultutil::uniqueName(u"Nowa notatka.md"_s, isTaken), u"Nowa notatka 3.md"_s);
        QCOMPARE(vaultutil::uniqueName(u"Raport.PDF"_s, isTaken), u"Raport 2.PDF"_s);
        QCOMPARE(vaultutil::uniqueName(u"Projekt"_s, isTaken, true), u"Projekt 2"_s);
    }

    void trashStamp()
    {
        QCOMPARE(vaultutil::trashStamp(QDateTime(QDate(2026, 10, 14), QTime(10, 11, 12))), u"20261014-101112"_s);
        QCOMPARE(vaultutil::trashStamp(QDateTime(QDate(2026, 1, 2), QTime(3, 4, 5))), u"20260102-030405"_s);
    }

    void stripTrashStamp_data()
    {
        QTest::addColumn<QString>("segment");
        QTest::addColumn<QString>("expected");
        QTest::newRow("file") << u"a (20261014-101112).md"_s << u"a.md"_s;
        QTest::newRow("numbered") << u"x (20261002-090000) 3.md"_s << u"x.md"_s;
        QTest::newRow("folder") << u"Notatki (20261001-080000)"_s << u"Notatki"_s;
        QTest::newRow("no stamp") << u"Zażółć gęślą jaźń.md"_s << u"Zażółć gęślą jaźń.md"_s;
        QTest::newRow("stamp in the middle stays") << u"a (20261014-101112) b.md"_s << u"a (20261014-101112) b.md"_s;
        QTest::newRow("not a stamp") << u"a (2026).md"_s << u"a (2026).md"_s;
    }
    void stripTrashStamp()
    {
        QFETCH(QString, segment);
        QFETCH(QString, expected);
        QCOMPARE(vaultutil::stripTrashStamp(segment), expected);
    }

    void isTextPath_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<bool>("text");
        QTest::newRow("md") << u"a.md"_s << true;
        QTest::newRow("MD upper") << u"a.MD"_s << true;
        QTest::newRow("markdown") << u"a.markdown"_s << true;
        QTest::newRow("json") << u".brulion/config.json"_s << true;
        QTest::newRow("canvas") << u"Tablica.canvas"_s << true;
        QTest::newRow("png") << u"assets/zdjęcie.png"_s << false;
        QTest::newRow("pdf") << u"a.pdf"_s << false;
        QTest::newRow("no extension") << u"Zakupy"_s << false;
    }
    void isTextPath()
    {
        QFETCH(QString, path);
        QFETCH(bool, text);
        QCOMPARE(vaultutil::isTextPath(path), text);
    }

    void isTracked_data()
    {
        QTest::addColumn<QString>("path");
        QTest::addColumn<bool>("tracked");
        QTest::newRow("note") << u"Strona.md"_s << true;
        QTest::newRow("config") << u".brulion/config.json"_s << true;
        QTest::newRow("other brulion file") << u".brulion/cache.json"_s << false;
        QTest::newRow("brulion folder") << u".brulion"_s << false;
        QTest::newRow("trash") << u".trash/old.md"_s << false;
        QTest::newRow("obsidian") << u".obsidian/app.json"_s << false;
        QTest::newRow("syncthing temp") << u"~syncthing~Strona.md.tmp"_s << false;
        QTest::newRow("conflict copy") << u"Strona.sync-conflict-20261014-101010-ABCDEFG.md"_s << true;
        QTest::newRow("root") << QString() << false;
    }
    void isTracked()
    {
        QFETCH(QString, path);
        QFETCH(bool, tracked);
        QCOMPARE(vaultutil::isTracked(path), tracked);
    }

    void decodeUtf8()
    {
        QCOMPARE(vaultutil::decodeUtf8(QByteArray("\xEF\xBB\xBFzaż\xC3\xB3\xC5\x82\xC4\x87\r\n")), u"zażółć\r\n"_s);
        QCOMPARE(vaultutil::decodeUtf8("a\r\nb\rc\n"_ba), u"a\r\nb\rc\n"_s);
        QCOMPARE(vaultutil::decodeUtf8(QByteArray()), QString());
    }

    void readContent_data()
    {
        // "file", "link" (to such a file), "folder", "missing", or an absolute path of the system.
        QTest::addColumn<QString>("kind");
        QTest::addColumn<QByteArray>("content"); // of the file; for the system's, how it starts
        QTest::addColumn<qint64>("limit");
        QTest::addColumn<int>("status");
        using S = vaultutil::ContentRead::Status;
        const QByteArray note("# Zakupy\r\n- mleko, jaja\nzażółć gęślą jaźń\n");
        const QByteArray big = QByteArray("ąę").repeated(1024);
        QTest::newRow("a note") << u"file"_s << note << qint64(1024) << int(S::Ok);
        QTest::newRow("exactly the limit") << u"file"_s << big << qint64(big.size()) << int(S::Ok);
        QTest::newRow("one byte over") << u"file"_s << big << qint64(big.size() - 1) << int(S::TooBig);
        QTest::newRow("empty") << u"file"_s << QByteArray() << qint64(0) << int(S::Ok);
        QTest::newRow("missing") << u"missing"_s << QByteArray() << qint64(1024) << int(S::Failed);
        QTest::newRow("a folder") << u"folder"_s << QByteArray() << qint64(1024) << int(S::Failed);
        QTest::newRow("a link to a file") << u"link"_s << note << qint64(1024) << int(S::Link);
        // Files that report no size are read to their end, which some never reach.
        QTest::newRow("a file of /proc") << u"/proc/self/status"_s << "Name:"_ba << qint64(1 << 20) << int(S::Ok);
        QTest::newRow("a file of /proc over the limit")
                << u"/proc/self/status"_s << QByteArray() << qint64(16) << int(S::TooBig);
        QTest::newRow("a device without end") << u"/dev/zero"_s << QByteArray() << qint64(100'000) << int(S::TooBig);
    }
    void readContent()
    {
        QFETCH(QString, kind);
        QFETCH(QByteArray, content);
        QFETCH(qint64, limit);
        QFETCH(int, status);
        QTemporaryDir tmp;
        QString path = tmp.filePath(u"Notatka.md"_s);
        if (kind == u"file" || kind == u"link") {
            QFile file(kind == u"file" ? path : tmp.filePath(u"cel.md"_s));
            QVERIFY(file.open(QIODevice::WriteOnly) && file.write(content) == content.size());
            file.close();
            if (kind == u"link") {
                BRULION_SKIP_WITHOUT_SYMLINKS();
                QVERIFY(QFile::link(file.fileName(), path));
            }
        } else if (kind == u"folder") {
            QVERIFY(QDir().mkpath(path));
        } else if (kind != u"missing") {
            path = kind;
            if (!QFileInfo::exists(path))
                QSKIP("not on this system");
        }
        const vaultutil::ContentRead read = vaultutil::readContent(path, limit);
        QCOMPARE(int(read.status), status);
        QCOMPARE(read.ok(), status == int(vaultutil::ContentRead::Status::Ok));
        QCOMPARE(read.error.isEmpty(), status != int(vaultutil::ContentRead::Status::Failed));
        if (!read.ok())
            QVERIFY(read.bytes.isEmpty());
        else if (kind == u"file")
            QCOMPARE(read.bytes, content);
        else
            QVERIFY(read.bytes.startsWith(content) && read.bytes.size() < limit);
    }

    // ---- config parsing -----------------------------------------------------------------
    void parseEmptyObject()
    {
        const ParsedVaultConfig parsed = parseVaultConfig("{}");
        QVERIFY(sameVaultConfig(parsed.config, VaultConfig{}));
        QVERIFY(parsed.warnings.isEmpty());
        QVERIFY(parsed.raw.isEmpty());
    }

    void parseMergesOverDefaults()
    {
        const ParsedVaultConfig parsed = parseVaultConfig(
                R"({"version":1,"journalsFolder":"Dziennik","weekStartsOn":0,"defaultReminderTime":"8:30","future":{"on":true}})");
        QVERIFY2(parsed.warnings.isEmpty(), qPrintable(parsed.warnings.join(u'\n')));
        VaultConfig expected;
        expected.journalsFolder = u"Dziennik"_s;
        expected.weeklyFolder = u"Dziennik"_s; // weekly and monthly notes follow the daily ones
        expected.monthlyFolder = u"Dziennik"_s;
        expected.weekStartsOn = Qt::Sunday;
        expected.defaultReminderTime = QTime(8, 30);
        QVERIFY(sameVaultConfig(parsed.config, expected));
        QCOMPARE(parsed.raw.value("future"_L1).toObject().value("on"_L1).toBool(), true);
    }

    void parseSyntaxSample()
    {
        // The example of docs/SYNTAX.md §1 equals the defaults.
        const QByteArray json = "{\"version\": 1, \"journalsFolder\": \"journals\", "
                                "\"journalFileFormat\": \"yyyy-MM-dd\", \"newPagesFolder\": \"\", "
                                "\"attachmentsFolder\": \"assets\", \"templatesFolder\": \"templates\", "
                                "\"journalTemplate\": \"templates/journal.md\", "
                                "\"defaultReminderTime\": \"09:00\", \"weekStartsOn\": 1, "
                                "\"journalMode\": \"outline\", \"pageMode\": \"document\"}";
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY(parsed.warnings.isEmpty());
        QVERIFY(sameVaultConfig(parsed.config, VaultConfig{}));
    }

    void parseInvalidDocument_data()
    {
        QTest::addColumn<QByteArray>("json");
        QTest::newRow("not json") << "{ to nie jest JSON"_ba;
        QTest::newRow("array") << "[1, 2]"_ba;
        QTest::newRow("string") << "\"journals\""_ba;
        QTest::newRow("empty") << QByteArray();
    }
    void parseInvalidDocument()
    {
        QFETCH(QByteArray, json);
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY(sameVaultConfig(parsed.config, VaultConfig{}));
        QCOMPARE(parsed.warnings.size(), 1);
        QVERIFY(parsed.raw.isEmpty());
    }

    void parseInvalidValues_data()
    {
        QTest::addColumn<QByteArray>("json");
        QTest::addColumn<QString>("key");
        QTest::newRow("folder number") << QByteArray(R"({"journalsFolder": 5})") << u"journalsFolder"_s;
        QTest::newRow("format without day")
                << QByteArray(R"({"journalFileFormat": "yyyy-MM"})") << u"journalFileFormat"_s;
        QTest::newRow("format empty") << QByteArray(R"({"journalFileFormat": "  "})") << u"journalFileFormat"_s;
        QTest::newRow("time 24:00") << QByteArray(R"({"defaultReminderTime": "24:00"})") << u"defaultReminderTime"_s;
        QTest::newRow("time no minutes") << QByteArray(R"({"defaultReminderTime": "9"})") << u"defaultReminderTime"_s;
        QTest::newRow("time number") << QByteArray(R"({"defaultReminderTime": 900})") << u"defaultReminderTime"_s;
        QTest::newRow("week 8") << QByteArray(R"({"weekStartsOn": 8})") << u"weekStartsOn"_s;
        QTest::newRow("week fraction") << QByteArray(R"({"weekStartsOn": 1.5})") << u"weekStartsOn"_s;
        QTest::newRow("week string") << QByteArray(R"({"weekStartsOn": "1"})") << u"weekStartsOn"_s;
        QTest::newRow("version 2") << QByteArray(R"({"version": 2})") << u"version"_s;
        QTest::newRow("template null") << QByteArray(R"({"journalTemplate": null})") << u"journalTemplate"_s;
        QTest::newRow("journal mode unknown") << QByteArray(R"({"journalMode": "kanban"})") << u"journalMode"_s;
        QTest::newRow("journal mode empty") << QByteArray(R"({"journalMode": ""})") << u"journalMode"_s;
        QTest::newRow("page mode number") << QByteArray(R"({"pageMode": 1})") << u"pageMode"_s;
        QTest::newRow("page mode bool") << QByteArray(R"({"pageMode": true})") << u"pageMode"_s;
        QTest::newRow("page mode polish") << QByteArray(R"({"pageMode": "dokument"})") << u"pageMode"_s;
        QTest::newRow("page mode null") << QByteArray(R"({"pageMode": null})") << u"pageMode"_s;
    }
    void parseInvalidValues()
    {
        QFETCH(QByteArray, json);
        QFETCH(QString, key);
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY(sameVaultConfig(parsed.config, VaultConfig{}));
        QCOMPARE(parsed.warnings.size(), 1);
        QVERIFY2(parsed.warnings.first().contains(key), qPrintable(parsed.warnings.first()));
    }

    void parseValidValues()
    {
        const QByteArray json = "\xEF\xBB\xBF{\"journalsFolder\":\"./Dziennik//2026/\","
                                "\"newPagesFolder\":\"Strony\\\\Nowe\",\"journalFileFormat\":\" dd.MM.yyyy \","
                                "\"templatesFolder\":\"Szablony\",\"journalTemplate\":\"Szablony/dzień.md\","
                                "\"attachmentsFolder\":\"Załączniki\",\"weekStartsOn\":6,"
                                "\"defaultReminderTime\":\"07:05\"}";
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY2(parsed.warnings.isEmpty(), qPrintable(parsed.warnings.join(u'\n')));
        const VaultConfig &c = parsed.config;
        QCOMPARE(c.journalsFolder, u"Dziennik/2026"_s);
        QCOMPARE(c.newPagesFolder, u"Strony/Nowe"_s);
        QCOMPARE(c.journalFileFormat, u"dd.MM.yyyy"_s);
        QCOMPARE(c.templatesFolder, u"Szablony"_s);
        QCOMPARE(c.journalTemplate, u"Szablony/dzień.md"_s);
        QCOMPARE(c.attachmentsFolder, u"Załączniki"_s);
        QCOMPARE(c.weekStartsOn, Qt::Saturday);
        QCOMPARE(c.defaultReminderTime, QTime(7, 5));
    }

    void parseWeekStart_data()
    {
        QTest::addColumn<int>("value");
        QTest::addColumn<int>("expected");
        QTest::newRow("0 = Sunday (v1 convention)") << 0 << int(Qt::Sunday);
        QTest::newRow("1 = Monday") << 1 << int(Qt::Monday);
        QTest::newRow("3 = Wednesday") << 3 << int(Qt::Wednesday);
        QTest::newRow("6 = Saturday") << 6 << int(Qt::Saturday);
        QTest::newRow("7 = Sunday (Qt)") << 7 << int(Qt::Sunday);
    }
    void parseWeekStart()
    {
        QFETCH(int, value);
        QFETCH(int, expected);
        const ParsedVaultConfig parsed =
                parseVaultConfig(QJsonDocument(QJsonObject{{u"weekStartsOn"_s, value}}).toJson());
        QVERIFY(parsed.warnings.isEmpty());
        QCOMPARE(int(parsed.config.weekStartsOn), expected);
    }

    void parseNoteModes_data()
    {
        QTest::addColumn<QByteArray>("json");
        QTest::addColumn<int>("journalMode");
        QTest::addColumn<int>("pageMode");
        QTest::newRow("defaults") << "{}"_ba << int(NoteMode::Outline) << int(NoteMode::Document);
        QTest::newRow("swapped") << QByteArray(R"({"journalMode":"document","pageMode":"outline"})")
                                 << int(NoteMode::Document) << int(NoteMode::Outline);
        QTest::newRow("explicit defaults") << QByteArray(R"({"journalMode":"outline","pageMode":"document"})")
                                           << int(NoteMode::Outline) << int(NoteMode::Document);
        QTest::newRow("case and spaces") << QByteArray(R"({"journalMode":" Document ","pageMode":"OUTLINE"})")
                                         << int(NoteMode::Document) << int(NoteMode::Outline);
        QTest::newRow("only page mode") << QByteArray(R"({"pageMode":"outline"})") << int(NoteMode::Outline)
                                        << int(NoteMode::Outline);
    }
    void parseNoteModes()
    {
        QFETCH(QByteArray, json);
        QFETCH(int, journalMode);
        QFETCH(int, pageMode);
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY2(parsed.warnings.isEmpty(), qPrintable(parsed.warnings.join(u'\n')));
        QCOMPARE(int(parsed.config.journalMode), journalMode);
        QCOMPARE(int(parsed.config.pageMode), pageMode);
    }

    void noteModesRoundTrip()
    {
        VaultConfig config;
        config.journalMode = NoteMode::Document;
        config.pageMode = NoteMode::Outline;
        QVERIFY(!sameVaultConfig(config, VaultConfig{}));
        // An unknown value read from a newer device falls back to the default; unknown keys stay.
        const ParsedVaultConfig old = parseVaultConfig(R"({"pageMode":"kanban","przyszłość":"żółw"})"_ba);
        QCOMPARE(old.config.pageMode, NoteMode::Document);
        const QByteArray json = serializeVaultConfig(config, old.raw);
        QVERIFY(json.contains("\"journalMode\": \"document\""));
        QVERIFY(json.contains("\"pageMode\": \"outline\""));
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY2(parsed.warnings.isEmpty(), qPrintable(parsed.warnings.join(u'\n')));
        QVERIFY(sameVaultConfig(parsed.config, config));
        QCOMPARE(parsed.raw.value(u"przyszłość"_s).toString(), u"żółw"_s);
        // Each mode field takes part in the comparison.
        VaultConfig journalOnly;
        journalOnly.journalMode = NoteMode::Document;
        QVERIFY(!sameVaultConfig(journalOnly, VaultConfig{}));
        VaultConfig pageOnly;
        pageOnly.pageMode = NoteMode::Outline;
        QVERIFY(!sameVaultConfig(pageOnly, VaultConfig{}));
    }

    void periodicKeys()
    {
        // Their own folders, formats and templates; a format that cannot work is a warning.
        const ParsedVaultConfig parsed = parseVaultConfig(
                R"({"journalsFolder":"Dziennik","weeklyFolder":"Dziennik/Tygodnie","weeklyFileFormat":" 'Tydzień' ww yyyy ",)"
                R"("weeklyTemplate":"szablony/tydzień.md","monthlyFileFormat":"yyyy-MM-dd","monthlyTemplate":"szablony/miesiąc.md"})"_ba);
        QCOMPARE(parsed.config.weeklyFolder, u"Dziennik/Tygodnie"_s);
        QCOMPARE(parsed.config.weeklyFileFormat, u"'Tydzień' ww yyyy"_s);
        QCOMPARE(parsed.config.weeklyTemplate, u"szablony/tydzień.md"_s);
        QCOMPARE(parsed.config.monthlyFolder, u"Dziennik"_s);
        QCOMPARE(parsed.config.monthlyFileFormat, u"yyyy-MM"_s);
        QCOMPARE(parsed.config.monthlyTemplate, u"szablony/miesiąc.md"_s);
        QCOMPARE(parsed.warnings.size(), 1);
        QVERIFY(parsed.warnings.first().contains(u"monthlyFileFormat"_s));
        // Written back and read again; each key takes part in the comparison.
        const ParsedVaultConfig again = parseVaultConfig(serializeVaultConfig(parsed.config, parsed.raw));
        QVERIFY2(again.warnings.isEmpty(), qPrintable(again.warnings.join(u'\n')));
        QVERIFY(sameVaultConfig(again.config, parsed.config));
        for (QString VaultConfig::*field :
             {&VaultConfig::weeklyFolder, &VaultConfig::weeklyFileFormat, &VaultConfig::weeklyTemplate,
              &VaultConfig::monthlyFolder, &VaultConfig::monthlyFileFormat, &VaultConfig::monthlyTemplate}) {
            VaultConfig other = parsed.config;
            other.*field += u"x"_s;
            QVERIFY(!sameVaultConfig(other, parsed.config));
        }
        // An unusable format set in memory is written as the default.
        VaultConfig broken;
        broken.weeklyFileFormat = u"ww"_s;
        QCOMPARE(vaultConfigToJson(broken).value("weeklyFileFormat"_L1).toString(), u"yyyy-'W'ww"_s);
    }

    // The flashcards' settings: the Spaced Repetition plugin's, in one object, only what differs
    // from its defaults written, an invalid value a warning and the default.
    void flashcardsDefaults()
    {
        const ParsedVaultConfig parsed = parseVaultConfig("{}");
        const FlashcardsConfig &fc = parsed.config.flashcards;
        QVERIFY(fc.tags.isEmpty());
        QCOMPARE(fc.singleLineSeparator, u"::"_s);
        QCOMPARE(fc.singleLineReversedSeparator, u":::"_s);
        QCOMPARE(fc.multilineSeparator, u"?"_s);
        QCOMPARE(fc.multilineReversedSeparator, u"??"_s);
        QCOMPARE(fc.multilineEndMarker, QString());
        QVERIFY(fc.clozeHighlights);
        QVERIFY(!fc.clozeBold);
        QVERIFY(!fc.clozeCurly);
        QVERIFY(!fc.foldersAsDecks);
        QVERIFY(fc.reviewTags.isEmpty()); // #review
        // The plugin's note-review algorithm, with its defaults.
        QCOMPARE(fc.baseEase, 250);
        QCOMPARE(fc.easyBonus, 1.3);
        QCOMPARE(fc.lapsesIntervalChange, 0.5);
        QCOMPARE(fc.maxNoteInterval, 36525);
        QVERIFY(fc.loadBalance);
        // Nothing of it in a file that never set it.
        QVERIFY(!serializeVaultConfig(parsed.config, parsed.raw).contains("flashcards"));
        QVERIFY(!vaultConfigToJson(parsed.config).contains(u"flashcards"_s));
    }

    void flashcardsParse_data()
    {
        QTest::addColumn<QByteArray>("json");
        QTest::addColumn<int>("warnings");
        QTest::addColumn<QString>("field");
        QTest::addColumn<QString>("expected");
        QTest::newRow("tags as a list") << R"({"flashcards":{"tags":["#Fiszki"," flashcards/Język ","fiszki","a b"]}})"_ba << 0
                                        << u"tags"_s << u"fiszki,flashcards/język"_s;
        QTest::newRow("tags as a text") << R"({"flashcards":{"tags":"#Fiszki, żółwie  #słówka"}})"_ba << 0 << u"tags"_s
                                        << u"fiszki,żółwie,słówka"_s;
        QTest::newRow("tags of numbers") << R"({"flashcards":{"tags":[1,2]}})"_ba << 1 << u"tags"_s << QString();
        QTest::newRow("an empty list is none") << R"({"flashcards":{"tags":[]}})"_ba << 0 << u"tags"_s << QString();
        QTest::newRow("a single-line separator") << R"({"flashcards":{"singleLineSeparator":" → "}})"_ba << 0
                                                 << u"single"_s << u" → "_s;
        QTest::newRow("a separator switched off") << R"({"flashcards":{"singleLineReversedSeparator":""}})"_ba << 0
                                                  << u"singleReversed"_s << QString();
        QTest::newRow("a multi-line separator is trimmed") << R"({"flashcards":{"multilineSeparator":" ?? "}})"_ba << 0
                                                           << u"multi"_s << u"??"_s;
        QTest::newRow("an end marker") << R"({"flashcards":{"multilineEndMarker":" --- "}})"_ba << 0 << u"endMarker"_s
                                       << u"---"_s;
        QTest::newRow("a line break in a separator") << R"({"flashcards":{"multilineSeparator":"a\nb"}})"_ba << 1
                                                     << u"multi"_s << u"?"_s;
        QTest::newRow("a separator of 41 characters")
                << (R"({"flashcards":{"singleLineSeparator":")"_ba + QByteArray(41, 'x') + R"("}})"_ba) << 1
                << u"single"_s << u"::"_s;
        QTest::newRow("a separator that is no text") << R"({"flashcards":{"singleLineSeparator":5}})"_ba << 1
                                                     << u"single"_s << u"::"_s;
        QTest::newRow("not an object") << R"({"flashcards":[1]})"_ba << 1 << u"single"_s << u"::"_s;
        QTest::newRow("a flag that is no flag") << R"({"flashcards":{"clozeBold":"yes"}})"_ba << 1 << u"bold"_s
                                                << u"false"_s;
        QTest::newRow("clozes") << R"({"flashcards":{"clozeBold":true,"clozeCurly":true,"clozeHighlights":false}})"_ba
                                << 0 << u"clozes"_s << u"false,true,true"_s;
        QTest::newRow("folders") << R"({"flashcards":{"foldersAsDecks":true}})"_ba << 0 << u"folders"_s << u"true"_s;
        QTest::newRow("clozes as inputs") << R"({"flashcards":{"clozesAsInputs":true}})"_ba << 0 << u"clozesAsInputs"_s
                                          << u"true"_s;
        QTest::newRow("a random note") << R"({"flashcards":{"openRandomNote":true}})"_ba << 0 << u"openRandomNote"_s
                                       << u"true"_s;
        QTest::newRow("review tags as a list") << R"({"flashcards":{"reviewTags":["#Powtórka","review","review"]}})"_ba << 0
                                               << u"reviewTags"_s << u"powtórka,review"_s;
        QTest::newRow("review tags as a text") << R"({"flashcards":{"reviewTags":"#Nauka, żółw"}})"_ba << 0
                                               << u"reviewTags"_s << u"nauka,żółw"_s;
        QTest::newRow("review tags that are none") << R"({"flashcards":{"reviewTags":5}})"_ba << 1 << u"reviewTags"_s
                                                   << QString();
        QTest::newRow("the algorithm") << R"({"flashcards":{"baseEase":300,"easyBonus":1.5,"lapsesIntervalChange":0.8,"maxNoteInterval":365,"loadBalance":false}})"_ba
                                       << 0 << u"algorithm"_s << u"300,1.5,0.8,365,false"_s;
        QTest::newRow("the algorithm at its limits") << R"({"flashcards":{"baseEase":130,"easyBonus":5,"lapsesIntervalChange":0.1,"maxNoteInterval":1}})"_ba
                                                     << 0 << u"algorithm"_s << u"130,5,0.1,1,true"_s;
        QTest::newRow("the algorithm out of range") << R"({"flashcards":{"baseEase":129,"easyBonus":0.9,"lapsesIntervalChange":1.1,"maxNoteInterval":36526}})"_ba
                                                    << 4 << u"algorithm"_s << u"250,1.3,0.5,36525,true"_s;
        QTest::newRow("the algorithm in words") << R"({"flashcards":{"baseEase":"dużo","loadBalance":"tak"}})"_ba << 2
                                                << u"algorithm"_s << u"250,1.3,0.5,36525,true"_s;
        // The plugin's tags and folders to ignore.
        QTest::newRow("tags to ignore") << R"({"flashcards":{"tagsToIgnore":"#Szkic, plan/Stary"}})"_ba << 0
                                        << u"tagsToIgnore"_s << u"szkic,plan/stary"_s;
        QTest::newRow("note tags to ignore") << R"({"flashcards":{"noteTagsToIgnore":["#Wstrzymane"]}})"_ba << 0
                                             << u"noteTagsToIgnore"_s << u"wstrzymane"_s;
        QTest::newRow("folders to ignore") << "{\"flashcards\":{\"foldersToIgnore\":[\" Archiwum \",\"**/\x2a.excalidraw.md\",\"Archiwum\"]}}"_ba
                                           << 0 << u"foldersToIgnore"_s << u"Archiwum|**/\x2a.excalidraw.md"_s;
        QTest::newRow("cloze patterns") << R"({"flashcards":{"clozePatterns":["<<[123;;]answer[;;hint]>>","|[123;;]answer[;;hint]|"]}})"_ba
                                        << 0 << u"clozePatterns"_s << u"<<[123;;]answer[;;hint]>>|"
                                                                     "|[123;;]answer[;;hint]|"_s;
        QTest::newRow("folders to ignore that are none") << R"({"flashcards":{"foldersToIgnore":[1]}})"_ba << 1
                                                         << u"foldersToIgnore"_s << QString();
        // FSRS's own parameters (fitted to the review log): 21 numbers, kept inside FSRS's bounds.
        QTest::newRow("FSRS parameters") << R"({"flashcards":{"fsrsWeights":[0.212,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,0.2]}})"_ba << 0 << u"weights"_s
                                         << u"0.212,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,0.2"_s;
        QTest::newRow("FSRS parameters out of bounds")
                << R"({"flashcards":{"fsrsWeights":[500,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,5]}})"_ba
                << 0 << u"weights"_s << u"100,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,0.8"_s;
        QTest::newRow("twenty FSRS parameters") << R"({"flashcards":{"fsrsWeights":[0.212,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658]}})"_ba << 1 << u"weights"_s
                                                << QString();
        QTest::newRow("an FSRS parameter in words")
                << R"({"flashcards":{"fsrsWeights":[0.212,1.2931,2.3065,8.2956,6.4133,0.8334,3.0194,0.001,1.8722,0.1666,0.796,1.4835,0.0614,0.2629,1.6483,0.6014,1.8729,0.5425,0.0912,0.0658,"dużo"]}})"_ba << 1 << u"weights"_s << QString();
        QTest::newRow("no FSRS parameters") << R"({"flashcards":{"fsrsWeights":[]}})"_ba << 0 << u"weights"_s
                                            << QString();
        QTest::newRow("FSRS parameters as a text") << R"({"flashcards":{"fsrsWeights":"0.2"}})"_ba << 1
                                                   << u"weights"_s << QString();
        QTest::newRow("a fraction of a whole ease") << R"({"flashcards":{"baseEase":250.5}})"_ba << 1 << u"algorithm"_s
                                                    << u"250,1.3,0.5,36525,true"_s;
    }
    void flashcardsParse()
    {
        QFETCH(QByteArray, json);
        QFETCH(int, warnings);
        QFETCH(QString, field);
        QFETCH(QString, expected);
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QCOMPARE(parsed.warnings.size(), warnings);
        const FlashcardsConfig &fc = parsed.config.flashcards;
        const auto flag = [](bool on) { return on ? u"true"_s : u"false"_s; };
        QString got;
        if (field == u"tags"_s)
            got = fc.tags.join(u',');
        else if (field == u"single"_s)
            got = fc.singleLineSeparator;
        else if (field == u"singleReversed"_s)
            got = fc.singleLineReversedSeparator;
        else if (field == u"multi"_s)
            got = fc.multilineSeparator;
        else if (field == u"endMarker"_s)
            got = fc.multilineEndMarker;
        else if (field == u"bold"_s)
            got = flag(fc.clozeBold);
        else if (field == u"clozes"_s)
            got = flag(fc.clozeHighlights) + u',' + flag(fc.clozeBold) + u',' + flag(fc.clozeCurly);
        else if (field == u"folders"_s)
            got = flag(fc.foldersAsDecks);
        else if (field == u"clozesAsInputs"_s)
            got = flag(fc.clozesAsInputs);
        else if (field == u"openRandomNote"_s)
            got = flag(fc.openRandomNote);
        else if (field == u"reviewTags"_s)
            got = fc.reviewTags.join(u',');
        else if (field == u"tagsToIgnore"_s)
            got = fc.tagsToIgnore.join(u',');
        else if (field == u"noteTagsToIgnore"_s)
            got = fc.noteTagsToIgnore.join(u',');
        else if (field == u"clozePatterns"_s)
            got = fc.clozePatterns.join(u'|');
        else if (field == u"foldersToIgnore"_s)
            got = fc.foldersToIgnore.join(u'|');
        else if (field == u"weights"_s) {
            QStringList numbers;
            for (double w : fc.fsrsWeights)
                numbers << QString::number(w);
            got = numbers.join(u',');
        } else if (field == u"algorithm"_s)
            got = QStringList{QString::number(fc.baseEase), QString::number(fc.easyBonus),
                              QString::number(fc.lapsesIntervalChange), QString::number(fc.maxNoteInterval),
                              flag(fc.loadBalance)}
                          .join(u',');
        QCOMPARE(got, expected);
    }

    void flashcardsRoundTrip()
    {
        VaultConfig config;
        FlashcardsConfig &fc = config.flashcards;
        fc.tags = {u"fiszki"_s, u"słówka/łatwe"_s};
        fc.singleLineSeparator = u" => "_s;
        fc.multilineSeparator.clear(); // off
        fc.multilineEndMarker = u"---"_s;
        fc.clozeHighlights = false;
        fc.clozeBold = true;
        fc.foldersAsDecks = true;
        fc.reviewTags = {u"powtórka"_s};
        fc.baseEase = 230;
        fc.easyBonus = 1.2;
        fc.loadBalance = false;
        fc.fsrsWeights = {0.3, 1.2931, 4.5, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796,
                          1.4835, 0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.25};
        // A key of a newer version stays, and so does everything else of the file.
        const ParsedVaultConfig old =
                parseVaultConfig(R"({"flashcards":{"przyszłość":[1,2],"clozeCurly":true},"inne":"żółw"})"_ba);
        QVERIFY(old.config.flashcards.clozeCurly);
        const QByteArray json = serializeVaultConfig(config, old.raw);
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY2(parsed.warnings.isEmpty(), qPrintable(parsed.warnings.join(u'\n')));
        QVERIFY(sameVaultConfig(parsed.config, config));
        QVERIFY(!parsed.config.flashcards.clozeCurly); // the config's value, not the old file's
        const QJsonObject o = parsed.raw.value(u"flashcards"_s).toObject();
        QCOMPARE(o.value(u"przyszłość"_s).toArray().size(), 2);
        QCOMPARE(parsed.raw.value(u"inne"_s).toString(), u"żółw"_s);
        QVERIFY(!o.contains(u"singleLineReversedSeparator"_s)); // the default is not written
        QVERIFY(!o.contains(u"clozeCurly"_s));
        QCOMPARE(o.value(u"baseEase"_s).toInt(), 230);
        QCOMPARE(o.value(u"easyBonus"_s).toDouble(), 1.2);
        QCOMPARE(o.value(u"loadBalance"_s).toBool(true), false);
        QVERIFY(!o.contains(u"lapsesIntervalChange"_s)); // the defaults are not written
        QVERIFY(!o.contains(u"maxNoteInterval"_s));
        QCOMPARE(o.value(u"fsrsWeights"_s).toArray().size(), 21);
        QCOMPARE(o.value(u"fsrsWeights"_s).toArray().at(2).toDouble(), 4.5);
        QCOMPARE(parsed.config.flashcards.reviewTags, QStringList{u"powtórka"_s});
        QCOMPARE(o.value(u"reviewTags"_s).toArray(), QJsonArray{u"powtórka"_s});
        QCOMPARE(o.value(u"multilineSeparator"_s).toString(), QString()); // "off" is written
        QVERIFY(o.contains(u"multilineSeparator"_s));
        // Back to the defaults: the object goes, with nothing else of its own left in it.
        const ParsedVaultConfig plain = parseVaultConfig(serializeVaultConfig(VaultConfig{}, parseVaultConfig(json).raw));
        QVERIFY(plain.raw.value(u"flashcards"_s).toObject().keys() == QStringList{u"przyszłość"_s});
        const ParsedVaultConfig ownOnly = parseVaultConfig(R"({"flashcards":{"clozeBold":true}})"_ba);
        QVERIFY(!serializeVaultConfig(VaultConfig{}, ownOnly.raw).contains("flashcards"));
        // A "flashcards" that is no object is left alone unless something is to be written.
        const ParsedVaultConfig broken = parseVaultConfig(R"({"flashcards":"x"})"_ba);
        QCOMPARE(parseVaultConfig(serializeVaultConfig(broken.config, broken.raw)).raw.value(u"flashcards"_s).toString(),
                 u"x"_s);
        // Each field takes part in the comparison.
        for (bool FlashcardsConfig::*flag : {&FlashcardsConfig::clozeHighlights, &FlashcardsConfig::clozeBold,
                                             &FlashcardsConfig::clozeCurly, &FlashcardsConfig::foldersAsDecks}) {
            VaultConfig other;
            other.flashcards.*flag = !(other.flashcards.*flag);
            QVERIFY(!sameVaultConfig(other, VaultConfig{}));
        }
        for (QString FlashcardsConfig::*field :
             {&FlashcardsConfig::singleLineSeparator, &FlashcardsConfig::singleLineReversedSeparator,
              &FlashcardsConfig::multilineSeparator, &FlashcardsConfig::multilineReversedSeparator,
              &FlashcardsConfig::multilineEndMarker}) {
            VaultConfig other;
            other.flashcards.*field += u"x"_s;
            QVERIFY(!sameVaultConfig(other, VaultConfig{}));
        }
        VaultConfig tagged;
        tagged.flashcards.tags = {u"x"_s};
        QVERIFY(!sameVaultConfig(tagged, VaultConfig{}));
        VaultConfig reviewed;
        reviewed.flashcards.reviewTags = {u"x"_s};
        QVERIFY(!sameVaultConfig(reviewed, VaultConfig{}));
        VaultConfig eased;
        eased.flashcards.lapsesIntervalChange = 0.7;
        QVERIFY(!sameVaultConfig(eased, VaultConfig{}));
        eased = VaultConfig{};
        eased.flashcards.maxNoteInterval = 30;
        QVERIFY(!sameVaultConfig(eased, VaultConfig{}));
        eased = VaultConfig{};
        eased.flashcards.fsrsWeights = fc.fsrsWeights;
        QVERIFY(!sameVaultConfig(eased, VaultConfig{}));
        QVERIFY(!serializeVaultConfig(VaultConfig{}, {}).contains("fsrsWeights"));
    }

    void flashcardsApplyAndSettings()
    {
        FlashcardsConfig c;
        QVERIFY(applyFlashcardsConfig(c, {{u"tags"_s, u"#Fiszki, Języki"_s}, {u"clozeBold"_s, true},
                                          {u"multilineEndMarker"_s, u" ---"_s}}));
        QCOMPARE(c.tags, (QStringList{u"fiszki"_s, u"języki"_s}));
        QVERIFY(c.clozeBold);
        QCOMPARE(c.multilineEndMarker, u"---"_s);
        QVERIFY(applyFlashcardsConfig(c, {{u"tags"_s, QStringList{u"#A"_s, u"b"_s}}}));
        QCOMPARE(c.tags, (QStringList{u"a"_s, u"b"_s}));
        // One bad value, an unknown key or a value of the wrong kind: nothing changes.
        const FlashcardsConfig before = c;
        QVERIFY(!applyFlashcardsConfig(c, {{u"clozeCurly"_s, true}, {u"singleLineSeparator"_s, u"a\nb"_s}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"clozeCurly"_s, u"yes"_s}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"nope"_s, 1}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"singleLineSeparator"_s, 5}}));
        QVERIFY(c == before);
        // What the extension gets: every setting, the tags only when the notebook has any.
        const QVariantMap m = flashcardsSettings(c);
        QCOMPARE(m.value(u"tags"_s).toString(), u"a, b"_s);
        QCOMPARE(m.value(u"singleLineSeparator"_s).toString(), u"::"_s);
        QCOMPARE(m.value(u"multilineEndMarker"_s).toString(), u"---"_s);
        QCOMPARE(m.value(u"clozeBold"_s).toBool(), true);
        QVERIFY(!flashcardsSettings(FlashcardsConfig{}).contains(u"tags"_s));
        QVERIFY(!flashcardsSettings(FlashcardsConfig{}).contains(u"reviewTags"_s));
        // The tags of notes to review the same way.
        QVERIFY(applyFlashcardsConfig(c, {{u"reviewTags"_s, u"#Powtórka, nauka"_s}}));
        QCOMPARE(c.reviewTags, (QStringList{u"powtórka"_s, u"nauka"_s}));
        QCOMPARE(flashcardsSettings(c).value(u"reviewTags"_s).toString(), u"powtórka, nauka"_s);
        QVERIFY(applyFlashcardsConfig(c, {{u"reviewTags"_s, QString()}}));
        QVERIFY(c.reviewTags.isEmpty());
        QVERIFY(!applyFlashcardsConfig(c, {{u"reviewTags"_s, 5}}));
        // The note-review algorithm: numbers in their ranges (an integer ease and interval), a flag.
        QVERIFY(applyFlashcardsConfig(c, {{u"baseEase"_s, 280}, {u"easyBonus"_s, 1.6}, {u"lapsesIntervalChange"_s, 0.4},
                                          {u"maxNoteInterval"_s, 3650}, {u"loadBalance"_s, false}}));
        QCOMPARE(c.baseEase, 280);
        QCOMPARE(c.easyBonus, 1.6);
        QCOMPARE(c.lapsesIntervalChange, 0.4);
        QCOMPARE(c.maxNoteInterval, 3650);
        QVERIFY(!c.loadBalance);
        const QVariantMap algorithm = flashcardsSettings(c);
        QCOMPARE(algorithm.value(u"baseEase"_s).toInt(), 280);
        QCOMPARE(algorithm.value(u"easyBonus"_s).toDouble(), 1.6);
        QCOMPARE(algorithm.value(u"lapsesIntervalChange"_s).toDouble(), 0.4);
        QCOMPARE(algorithm.value(u"maxNoteInterval"_s).toInt(), 3650);
        QCOMPARE(algorithm.value(u"loadBalance"_s).toBool(), false);
        const FlashcardsConfig eased = c;
        QVERIFY(!applyFlashcardsConfig(c, {{u"baseEase"_s, 1001}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"easyBonus"_s, u"dużo"_s}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"maxNoteInterval"_s, 0}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"loadBalance"_s, 1}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"baseEase"_s, true}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"clozeBold"_s, u"true"_s}}));
        QVERIFY(c == eased);
        // A number as a settings field types it: a dot or a comma.
        QVERIFY(applyFlashcardsConfig(c, {{u"easyBonus"_s, u" 1,45 "_s}, {u"baseEase"_s, u"260"_s}}));
        QCOMPARE(c.easyBonus, 1.45);
        QCOMPARE(c.baseEase, 260);
        QVERIFY(!applyFlashcardsConfig(c, {{u"baseEase"_s, u"260,5"_s}}));
        // Folders to ignore: a text of them (by commas) or a list; given to the extension as a list.
        QVERIFY(applyFlashcardsConfig(c, {{u"foldersToIgnore"_s, u"Archiwum, Kursy/*/*.md"_s},
                                          {u"tagsToIgnore"_s, u"#Szkic"_s}}));
        QCOMPARE(c.foldersToIgnore, (QStringList{u"Archiwum"_s, u"Kursy/*/*.md"_s}));
        QCOMPARE(flashcardsSettings(c).value(u"foldersToIgnore"_s).toStringList(), c.foldersToIgnore);
        QCOMPARE(flashcardsSettings(c).value(u"tagsToIgnore"_s).toString(), u"szkic"_s);
        QVERIFY(applyFlashcardsConfig(c, {{u"foldersToIgnore"_s, QString()}, {u"tagsToIgnore"_s, QString()}}));
        QVERIFY(c.foldersToIgnore.isEmpty() && c.tagsToIgnore.isEmpty());
        QVERIFY(!flashcardsSettings(c).contains(u"foldersToIgnore"_s));
        // Cloze patterns: a text of them one per line.
        QVERIFY(applyFlashcardsConfig(c, {{u"clozePatterns"_s, u"<<[123;;]answer[;;hint]>>\n\n|[123;;]answer[;;hint]|"_s}}));
        QCOMPARE(c.clozePatterns.size(), 2);
        QCOMPARE(flashcardsSettings(c).value(u"clozePatterns"_s).toStringList(), c.clozePatterns);
        // FSRS's parameters: 21 numbers (a list, or a text the settings or the command line give),
        // clipped to FSRS's bounds; an empty one is the defaults again.
        QVariantList weights;
        for (double w : {0.212, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, 0.001, 1.8722, 0.1666, 0.796,
                         1.4835, 0.0614, 0.2629, 1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.9})
            weights << w;
        QVERIFY(applyFlashcardsConfig(c, {{u"fsrsWeights"_s, weights}}));
        QCOMPARE(c.fsrsWeights.size(), 21);
        QCOMPARE(c.fsrsWeights.last(), 0.8);
        QCOMPARE(flashcardsSettings(c).value(u"fsrsWeights"_s).toList().size(), 21);
        QVERIFY(applyFlashcardsConfig(c, {{u"fsrsWeights"_s, u"0.3, 1.2931, 2.3065, 8.2956, 6.4133, 0.8334, 3.0194, "
                                                             "0.001, 1.8722, 0.1666, 0.796, 1.4835, 0.0614, 0.2629, "
                                                             "1.6483, 0.6014, 1.8729, 0.5425, 0.0912, 0.0658, 0.2"_s}}));
        QCOMPARE(c.fsrsWeights.first(), 0.3);
        const FlashcardsConfig fitted = c;
        QVERIFY(!applyFlashcardsConfig(c, {{u"fsrsWeights"_s, QVariantList{1, 2, 3}}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"fsrsWeights"_s, u"1, 2, dużo"_s}}));
        QVERIFY(!applyFlashcardsConfig(c, {{u"fsrsWeights"_s, 5}}));
        QVERIFY(c == fitted);
        QVERIFY(applyFlashcardsConfig(c, {{u"fsrsWeights"_s, QString()}}));
        QVERIFY(c.fsrsWeights.isEmpty());
        QVERIFY(!flashcardsSettings(c).contains(u"fsrsWeights"_s));
        QCOMPARE(normalizeFlashcardTags({u"#Żółw"_s, u"  "_s, u"#"_s, u"a b"_s, u"żółw"_s}), (QStringList{u"żółw"_s}));
    }

    // The notebook's theme page (docs/SYNTAX.md §13 "Theme pages"): a Markdown file's path,
    // written only while one is picked.
    void themePage_data()
    {
        QTest::addColumn<QByteArray>("json");
        QTest::addColumn<QString>("theme");
        QTest::addColumn<int>("warnings");
        QTest::newRow("none") << "{}"_ba << QString() << 0;
        QTest::newRow("a page") << R"({"themePage":"Motywy/Sepia ciepła.md"})"_ba << u"Motywy/Sepia ciepła.md"_s << 0;
        QTest::newRow("normalised") << "{\"themePage\":\"./Motywy//Żółty.md\"}"_ba << u"Motywy/Żółty.md"_s << 0;
        QTest::newRow("empty") << R"({"themePage":""})"_ba << QString() << 0;
        QTest::newRow("not a page") << R"({"themePage":"Motywy/obraz.png"})"_ba << QString() << 1;
        QTest::newRow("hidden folder") << R"({"themePage":".obsidian/theme.md"})"_ba << QString() << 1;
        QTest::newRow("kept in the notebook") << R"({"themePage":"../inny/Motyw.md"})"_ba << u"inny/Motyw.md"_s << 0;
        QTest::newRow("a number") << R"({"themePage":3})"_ba << QString() << 1;
    }
    void themePage()
    {
        QFETCH(QByteArray, json);
        QFETCH(QString, theme);
        QFETCH(int, warnings);
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QCOMPARE(parsed.config.themePage, theme);
        QCOMPARE(parsed.warnings.size(), warnings);
        // Written back only while there is one; a file's invalid value goes with the save.
        const QByteArray saved = serializeVaultConfig(parsed.config, parsed.raw);
        QCOMPARE(saved.contains("themePage"), !theme.isEmpty());
        const ParsedVaultConfig again = parseVaultConfig(saved);
        QCOMPARE(again.config.themePage, theme);
        QVERIFY(again.warnings.isEmpty());
        VaultConfig other = parsed.config;
        other.themePage = u"Motywy/Inny.md"_s;
        QVERIFY(!sameVaultConfig(other, parsed.config));
        // Cleared: gone from the file, whatever it held.
        other.themePage.clear();
        QVERIFY(!serializeVaultConfig(other, again.raw).contains("themePage"));
    }

    void serializeRoundTrip()
    {
        VaultConfig config;
        config.journalsFolder = u"Dziennik"_s;
        config.journalFileFormat = u"dd.MM.yyyy"_s;
        config.newPagesFolder = u"Strony"_s;
        config.defaultReminderTime = QTime(8, 30);
        config.weekStartsOn = Qt::Sunday;
        const QJsonObject raw{{u"pluginX"_s, QJsonObject{{u"on"_s, true}}}, {u"journalsFolder"_s, u"stary"_s}};
        const QByteArray json = serializeVaultConfig(config, raw);
        QVERIFY(json.endsWith('\n'));
        QVERIFY(json.contains("\n    \"")); // indented
        const ParsedVaultConfig parsed = parseVaultConfig(json);
        QVERIFY(parsed.warnings.isEmpty());
        QVERIFY(sameVaultConfig(parsed.config, config));
        QCOMPARE(parsed.raw.value("version"_L1).toInt(), 1);
        QCOMPARE(parsed.raw.value("weekStartsOn"_L1).toInt(), 0);
        QCOMPARE(parsed.raw.value("defaultReminderTime"_L1).toString(), u"08:30"_s);
        QCOMPARE(parsed.raw.value("pluginX"_L1).toObject().value("on"_L1).toBool(), true);
    }

    void serializeSanitises()
    {
        VaultConfig config;
        config.journalFileFormat = u"yyyy"_s; // not usable: one file per year
        config.defaultReminderTime = QTime(); // invalid
        config.weekStartsOn = static_cast<Qt::DayOfWeek>(0);
        config.journalsFolder = u"/Dziennik/../Dni/"_s;
        config.journalMode = static_cast<NoteMode>(7);
        config.pageMode = static_cast<NoteMode>(-1);
        const QJsonObject json = vaultConfigToJson(config);
        QCOMPARE(json.value("journalFileFormat"_L1).toString(), u"yyyy-MM-dd"_s);
        QCOMPARE(json.value("defaultReminderTime"_L1).toString(), u"09:00"_s);
        QCOMPARE(json.value("weekStartsOn"_L1).toInt(), 1);
        QCOMPARE(json.value("journalsFolder"_L1).toString(), u"Dni"_s);
        QCOMPARE(json.value("journalMode"_L1).toString(), u"outline"_s);
        QCOMPARE(json.value("pageMode"_L1).toString(), u"document"_s);
        QCOMPARE(json.size(), 17); // with the weekly and monthly notes' six
    }

    void usableJournalFormat_data()
    {
        QTest::addColumn<QString>("format");
        QTest::addColumn<bool>("usable");
        QTest::newRow("iso") << u"yyyy-MM-dd"_s << true;
        QTest::newRow("polish") << u"dd.MM.yyyy"_s << true;
        QTest::newRow("underscores") << u"yyyy_MM_dd"_s << true;
        QTest::newRow("month names") << u"MMM d, yyyy"_s << true;
        QTest::newRow("nested folders") << u"yyyy/MM/dd"_s << true;
        QTest::newRow("no year") << u"dd.MM"_s << false;
        QTest::newRow("literal") << u"'dziennik'"_s << false;
        QTest::newRow("empty") << QString() << false;
    }
    void usableJournalFormat()
    {
        QFETCH(QString, format);
        QFETCH(bool, usable);
        QCOMPARE(isUsableJournalFormat(format), usable);
    }

    void configPath() { QCOMPARE(vaultConfigPath(), u".brulion/config.json"_s); }
};

QTEST_GUILESS_MAIN(TestVaultPaths)
#include "tst_vault_paths.moc"
