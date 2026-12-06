// QSettings' INI dialect as Qt itself writes and reads it — the oracle of the Rust crate
// brulion-qsettings (rust/crates/brulion-qsettings, docs/RUST.md): for every case the values are
// written through a real QSettings(path, IniFormat) and the file's bytes compared with the golden
// file tests/data/qsettings/<case>.ini; then the golden file is read back through QSettings and the
// values compared with what a reader gets. The crate's own tests (tests/golden.rs) read the same
// files and the same cases — keep the two lists of cases in step.
//
// A mismatch prints the bytes that were written in full (a C string, octal escapes for anything
// not printable ASCII) so the golden file can be corrected from the log.
#include <QDebug>
#include <QDir>
#include <QFile>
#include <QMap>
#include <QPair>
#include <QRect>
#include <QSettings>
#include <QTemporaryDir>
#include <QTest>
#include <QVariantList>
#include <QVariantMap>

using namespace Qt::StringLiterals;

namespace {

/// One key of a case: the value written, and the value `QSettings::value()` gives back from the file.
struct Row {
    QString key;
    QVariant written;
    QVariant read;
};

/// What a case holds: the file that exists before the values are written (empty for none), the rows.
struct Case {
    QByteArray seed;
    QList<Row> rows;
};

/// A value that reads back as it was written.
Row same(const QString &key, const QVariant &value)
{
    return {key, value, value};
}

/// A value that reads back as `text` (numbers and booleans are strings in a file).
Row asText(const QString &key, const QVariant &value, const QString &text)
{
    return {key, value, QVariant(text)};
}

QVariantMap recent(const QString &path, const QString &name, const QString &lastOpened)
{
    return {{u"path"_s, path}, {u"name"_s, name}, {u"lastOpened"_s, lastOpened}};
}

QMap<QString, Case> makeCases()
{
    QMap<QString, Case> cases;

    cases[u"plain_strings"_s].rows = {
            same(u"name"_s, u"Brulion"_s),     same(u"ui/language"_s, u"pl"_s),
            same(u"ui/theme"_s, u"dark"_s),    same(u"vaults/current"_s, u"/home/jan/Notatki"_s),
            same(u"text"_s, u"hello world"_s),
    };

    cases[u"polish"_s].rows = {
            same(u"ąćęłńóśźż"_s, u"wartość"_s),
            same(u"notatki/zażółć"_s, u"Gęślą jaźń ĄĆĘŁŃÓŚŹŻ"_s),
            same(u"język/ustawienia"_s, u"Zażółć"_s),
    };

    cases[u"key_chars"_s].rows = {
            same(u"key with spaces"_s, u"1"_s), same(u"grp/key with spaces"_s, u"2"_s),
            same(u"pct/100%"_s, u"3"_s),        same(u"100%/x"_s, u"4"_s),
            same(u"eq/a=b"_s, u"5"_s),          same(u"semi/a;b"_s, u"6"_s),
            same(u"plus/a+b"_s, u"7"_s),        same(u"dots/a.b-c_d"_s, u"8"_s),
    };

    // A backslash in a key is a separator like "/" (Qt's documentation says so; the crate's guess).
    cases[u"key_backslash"_s].rows = {
            same(u"back\\slash"_s, u"1"_s),
    };

    cases[u"value_quoting"_s].rows = {
            same(u"v/comma"_s, u"a, b"_s),
            same(u"v/semicolon"_s, u"a;b"_s),
            same(u"v/equals"_s, u"a=b"_s),
            same(u"v/quotes"_s, u"say \"hi\""_s),
            same(u"v/leading"_s, u"  lead"_s),
            same(u"v/trailing"_s, u"trail  "_s),
            same(u"v/inner"_s, u"in ner"_s),
            same(u"v/empty"_s, QString(u""_s)),
            same(u"v/backslash"_s, u"C:\\dir\\file"_s),
            same(u"v/single"_s, u"it's"_s),
    };

    cases[u"value_escapes"_s].rows = {
            same(u"e/newline"_s, u"line1\nline2"_s),
            same(u"e/tab"_s, u"a\tb"_s),
            same(u"e/cr"_s, u"a\rb"_s),
            same(u"e/control"_s, QString(QString(QChar(1)) + u"abc"_s)),
            same(u"e/del"_s, QString(QChar(0x7f))),
            same(u"e/bell"_s, QString(QString(QChar(7)) + QChar(8) + QChar(12) + QChar(11))),
    };

    // Non-ASCII in values: raw UTF-8, or \xhhhh escapes of UTF-16 units?
    cases[u"value_unicode"_s].rows = {
            same(u"u/pl"_s, u"zażółć gęślą jaźń"_s),
            same(u"u/emoji"_s, QString::fromUtf8("\xf0\x9f\x98\x80")),
            same(u"u/latin1"_s, u"é"_s),
    };

    // QString::fromUtf8 drops a BOM at the start of every run of plain text, so U+FEFF there is lost.
    cases[u"value_bom"_s].rows = {
            {u"bom/lead"_s, QString(QString(QChar(0xfeff)) + QChar(u'x')), QVariant(u"x"_s)},
            same(u"bom/mid"_s, QString(u"a"_s + QChar(0xfeff) + u"b"_s)),
            {u"bom/after_escape"_s, QString(u"a\n"_s + QChar(0xfeff) + u"b"_s), QVariant(u"a\nb"_s)},
    };

    cases[u"string_lists"_s].rows = {
            same(u"l/empty"_s, QVariant()), // an empty list is "@Invalid()", which reads back as nothing
            {u"l/one"_s, QStringList{u"solo"_s}, QVariant(u"solo"_s)},
            same(u"l/two"_s, QStringList{u"a"_s, u"b"_s}),
            same(u"l/comma"_s, QStringList{u"x, y"_s, u"z"_s}),
            same(u"l/spaces"_s, QStringList{u" lead"_s, u"trail "_s}),
            same(u"l/polish"_s, QStringList{u"zażółć"_s, u"gęślą"_s}),
            same(u"l/emptyitem"_s, QStringList{u"a"_s, u""_s, u"b"_s}),
            {u"l/one_empty"_s, QStringList{QString(u""_s)}, QVariant(QString(u""_s))},
    };
    // (the empty list is written as a QStringList, not as an invalid QVariant)
    cases[u"string_lists"_s].rows[0].written = QStringList();

    cases[u"numbers_bools"_s].rows = {
            asText(u"n/int"_s, 42, u"42"_s),
            asText(u"n/negative"_s, -7, u"-7"_s),
            asText(u"n/double"_s, 1.5, u"1.5"_s),
            asText(u"n/whole_double"_s, 3.0, u"3"_s),
            asText(u"n/small_double"_s, 0.1, u"0.1"_s),
            asText(u"n/bool_true"_s, true, u"true"_s),
            asText(u"n/bool_false"_s, false, u"false"_s),
            asText(u"n/longlong"_s, QVariant::fromValue(qint64(9223372036854775807LL)), u"9223372036854775807"_s),
            asText(u"n/uint"_s, QVariant::fromValue(quint32(4000000000u)), u"4000000000"_s),
    };

    // How a double is spelled: QString::number(d, 'g', QLocale::FloatingPointShortest).
    cases[u"double_formats"_s].rows = {
            asText(u"d/exp_big"_s, 1e100, u"1e+100"_s),
            asText(u"d/exp_small"_s, 1e-7, u"1e-07"_s),
            asText(u"d/million"_s, 1234567.0, u"1234567"_s),
            asText(u"d/third"_s, 1.0 / 3.0, u"0.3333333333333333"_s),
    };

    cases[u"bytearray"_s].rows = {
            same(u"b/plain"_s, QByteArray("abc")),
            same(u"b/empty"_s, QByteArray("")),
            same(u"b/zeros"_s, QByteArray("a\0b\0", 4)),
            same(u"b/parens"_s, QByteArray("(x)")),
    };

    // Bytes from 0x80 on are Latin-1 characters in the text the value is written as.
    cases[u"bytearray_high"_s].rows = {
            same(u"b/high"_s, QByteArray("\xff\x80\xe9", 3)),
    };

    // A QVariantList of one value is written as an @Variant(…) (a QDataStream of version 4.0).
    cases[u"variant_single_list"_s].rows = {
            same(u"s/one"_s, QVariantList{QVariant(u"a"_s)}),
            same(u"s/stringlist"_s, QVariantList{QVariant(QStringList{u"a"_s, u"b"_s})}),
    };

    cases[u"variant_map"_s].rows = {
            same(u"m/map"_s,
                 QVariantMap{
                         {u"n"_s, 7}, {u"s"_s, u"txt"_s}, {u"b"_s, true}, {u"list"_s, QStringList{u"p"_s, u"q"_s}}}),
            same(u"m/polish"_s, QVariantMap{{u"zażółć"_s, u"gęślą"_s}}),
    };

    // A list of any other count is a comma separated list of its values' text.
    cases[u"variant_lists_text"_s].rows = {
            {u"l2/two"_s, QVariantList{QVariant(1), QVariant(true)}, QVariant(QStringList{u"1"_s, u"true"_s})},
            {u"l2/empty"_s, QVariantList(), QVariant()},
    };

    // What the app stores under "vaults/recent" (QVariantMap of QStrings, newest first).
    cases[u"vaults_recent"_s].rows = {
            same(u"vaults/recent"_s,
                 QVariantList{QVariant(recent(u"/home/jan/Notatki"_s, u"Notatki"_s, u"2026-12-06T10:00:00"_s)),
                              QVariant(recent(u"/home/jan/Zażółć"_s, u"Zażółć"_s, u"2026-12-05T08:30:00"_s))}),
    };
    cases[u"vaults_recent_one"_s].rows = {
            same(u"vaults/recent"_s,
                 QVariantList{QVariant(recent(u"/home/jan/Notatki"_s, u"Notatki"_s, u"2026-12-06T10:00:00"_s))}),
    };

    cases[u"qt_geometry"_s].rows = {
            same(u"g/rect"_s, QRect(1, 2, 3, 4)),
            same(u"g/size"_s, QSize(5, 6)),
            same(u"g/point"_s, QPoint(7, 8)),
    };

    cases[u"invalid"_s].rows = {
            same(u"i/invalid"_s, QVariant()),
            same(u"i/after"_s, u"x"_s),
    };

    cases[u"groups"_s].rows = {
            same(u"top"_s, u"1"_s),   same(u"a/b"_s, u"2"_s),     same(u"a/c"_s, u"3"_s),   same(u"a/d/e"_s, u"4"_s),
            same(u"a/d/f"_s, u"5"_s), same(u"a/d/g/h"_s, u"6"_s), same(u"x/y/z"_s, u"7"_s),
    };

    // A group named General is not the General section.
    cases[u"general_section"_s].rows = {
            same(u"top"_s, u"1"_s),
            same(u"General/viaGroup"_s, u"2"_s),
            same(u"a/b"_s, u"3"_s),
    };

    // The order the keys are inserted in is not the order they are written in (fresh file).
    cases[u"order_fresh"_s].rows = {
            same(u"zeta"_s, u"1"_s), same(u"alpha"_s, u"2"_s), same(u"mid"_s, u"3"_s),  same(u"g2/b"_s, u"4"_s),
            same(u"g1/z"_s, u"5"_s), same(u"g1/a"_s, u"6"_s),  same(u"g2/a"_s, u"7"_s),
    };

    // …and with capitals: QString order, or without regard to case?
    cases[u"order_case"_s].rows = {
            same(u"Zed"_s, u"1"_s),   same(u"alpha"_s, u"2"_s),  same(u"Upper"_s, u"3"_s),
            same(u"lower"_s, u"4"_s), same(u"Beta/x"_s, u"5"_s), same(u"alpha2/y"_s, u"6"_s),
    };

    // A file that exists: unknown keys stay, comments go, a key set keeps its place, new keys and
    // sections come where Qt puts them.
    cases[u"rewrite"_s].seed = "[General]\nzeta=1\nalpha=2\nunknown=keep\n\n[ui]\nz=1\na=2\n; a comment\n";
    cases[u"rewrite"_s].rows = {
            same(u"ui/m"_s, u"3"_s),
            same(u"ui/a"_s, u"9"_s),
            same(u"new/k"_s, u"x"_s),
    };

    // What src/app/shell/appsettings.cpp stores besides the recent notebooks.
    cases[u"appsettings_like"_s].rows = {
            same(u"ui/language"_s, u"pl"_s),
            same(u"ui/theme"_s, u"dark"_s),
            asText(u"ui/fontScale"_s, 1.25, u"1.25"_s),
            asText(u"ui/reducedMotion"_s, true, u"true"_s),
            same(u"ui/more/hidden"_s, QStringList{u"habits"_s, u"gym"_s}),
            {u"ui/rail/order"_s, QStringList{u"notes"_s}, QVariant(u"notes"_s)},
            same(u"search/recent"_s, QVariant(QStringList())),
            asText(u"chatHooks/port"_s, 8791, u"8791"_s),
            same(u"vaults/current"_s, u"/home/jan/Notatki"_s),
            same(u"app/newNotebookConfig"_s, QVariantMap{{u"weekStartsOn"_s, 1},
                                                         {u"defaultReminderTime"_s, u"9:00"_s},
                                                         {u"journalFileFormat"_s, u"yyyy-MM-dd"_s}}),
    };
    // (an empty QStringList reads back as nothing)
    cases[u"appsettings_like"_s].rows[6].read = QVariant();

    return cases;
}

const QMap<QString, Case> &cases()
{
    static const QMap<QString, Case> all = makeCases();
    return all;
}

QString goldenPath(const QString &name)
{
    return QString::fromUtf8(BRULION_TEST_DATA) + u"/qsettings/"_s + name + u".ini"_s;
}

QByteArray readBytes(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return {};
    return file.readAll();
}

bool writeBytes(const QString &path, const QByteArray &bytes)
{
    QFile file(path);
    return file.open(QIODevice::WriteOnly) && file.write(bytes) == bytes.size();
}

/// `bytes` as a C string literal: printable ASCII as it is, the rest as three-digit octal escapes.
QString cString(const QByteArray &bytes)
{
    QString out = u"\""_s;
    for (const char c : bytes) {
        const auto b = static_cast<unsigned char>(c);
        if (c == '\n')
            out += u"\\n"_s;
        else if (c == '"')
            out += u"\\\""_s;
        else if (c == '\\')
            out += u"\\\\"_s;
        else if (b >= 0x20 && b < 0x7f)
            out += QLatin1Char(c);
        else
            out += QString::asprintf("\\%03o", static_cast<unsigned>(b));
    }
    return out + u"\""_s;
}

QString describe(const QVariant &value)
{
    QString text;
    QDebug(&text).noquote() << value;
    return QString::fromLatin1(value.typeName()) + u" "_s + text.trimmed();
}

} // namespace

class TstIpcSettingsIni : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void write_data()
    {
        QTest::addColumn<QString>("name");
        for (auto it = cases().begin(); it != cases().end(); ++it)
            QTest::newRow(qPrintable(it.key())) << it.key();
    }
    void write()
    {
        QFETCH(QString, name);
        const Case &c = cases().value(name);
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString path = dir.filePath(QString(name + u".ini"_s));
        if (!c.seed.isEmpty())
            QVERIFY(writeBytes(path, c.seed));
        {
            QSettings settings(path, QSettings::IniFormat);
            for (const Row &row : c.rows)
                settings.setValue(row.key, row.written);
            settings.sync();
            QCOMPARE(settings.status(), QSettings::NoError);
        }
        const QByteArray actual = readBytes(path);
        const QByteArray golden = readBytes(goldenPath(name));
        if (actual == golden)
            return;
        // (Not QString::arg: the bytes hold "%25"-like text that arg would take for placeholders.)
        QString report =
                u"\ncase "_s + name + u": the file Qt wrote differs from tests/data/qsettings/"_s + name + u".ini\n"_s;
        report += u"--- actual ("_s + QString::number(actual.size()) + u" bytes) as a C string:\n"_s + cString(actual)
                  + u"\n"_s;
        report += u"--- golden ("_s + QString::number(golden.size()) + u" bytes) as a C string:\n"_s + cString(golden)
                  + u"\n"_s;
        report += u"--- actual as text:\n"_s + QString::fromUtf8(actual) + u"--- end"_s;
        QFAIL(qPrintable(report));
    }

    void read_data() { write_data(); }
    void read()
    {
        QFETCH(QString, name);
        const Case &c = cases().value(name);
        QTemporaryDir dir;
        QVERIFY(dir.isValid());
        const QString path = dir.filePath(QString(name + u".ini"_s));
        const QByteArray golden = readBytes(goldenPath(name));
        QVERIFY2(!golden.isEmpty(), qPrintable(QString(u"missing or empty golden file "_s + goldenPath(name))));
        QVERIFY(writeBytes(path, golden));

        QSettings settings(path, QSettings::IniFormat);
        QCOMPARE(settings.status(), QSettings::NoError);
        QStringList problems;
        for (const Row &row : c.rows) {
            if (!settings.contains(row.key))
                problems += u"%1: not in the file"_s.arg(row.key);
            const QVariant actual = settings.value(row.key);
            if (actual.typeId() != row.read.typeId() || actual != row.read)
                problems += u"%1: read %2, expected %3"_s.arg(row.key, describe(actual), describe(row.read));
        }
        if (c.seed.isEmpty()) {
            QStringList expected;
            for (const Row &row : c.rows)
                expected += QString(row.key).replace(u'\\', u'/');
            expected.sort();
            QStringList keys = settings.allKeys();
            keys.sort();
            if (keys != expected)
                problems += u"allKeys: %1, expected %2"_s.arg(keys.join(u'|'), expected.join(u'|'));
        }
        QVERIFY2(problems.isEmpty(), qPrintable(QString(u"case "_s + name + u":\n"_s + problems.join(u'\n'))));
    }

    // The range messages of the remote control ("line is between 0 and 1e+07", src/ipc/controlprotocol.cpp)
    // print their limits with QString::arg(double): 'g', six significant digits. Every limit the
    // protocol has; the Rust port (brulion-ipc's protocol.rs) prints the same text.
    void rangeLimits_data()
    {
        QTest::addColumn<double>("limit");
        QTest::addColumn<QString>("text");
        const QList<QPair<double, QString>> rows = {
                {0, u"0"_s},           {-1, u"-1"_s},           {1, u"1"_s},           {8, u"8"_s},
                {100, u"100"_s},       {200, u"200"_s},         {500, u"500"_s},       {1000, u"1000"_s},
                {2000, u"2000"_s},     {10000, u"10000"_s},     {30000, u"30000"_s},   {60000, u"60000"_s},
                {100000, u"100000"_s}, {-100000, u"-100000"_s}, {120000, u"120000"_s}, {600000, u"600000"_s},
                {900000, u"900000"_s}, {1e7, u"1e+07"_s},       {1e9, u"1e+09"_s},     {1e15, u"1e+15"_s},
        };
        for (const auto &[limit, text] : rows)
            QTest::newRow(qPrintable(text)) << limit << text;
    }
    void rangeLimits()
    {
        QFETCH(double, limit);
        QFETCH(QString, text);
        QCOMPARE(u"%1"_s.arg(limit), text);
    }
};

QTEST_GUILESS_MAIN(TstIpcSettingsIni)
#include "tst_ipc_settings_ini.moc"
