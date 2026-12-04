// The Qt oracle of the Rust ports (docs/RUST.md R6, "Before the bridge"): what Qt itself answers
// for the inputs a crate's differential test checks. Reads lines "<mode> <input as hex>" on stdin,
// writes one line of result each. The crates' tests/oracle/*.py scripts drive it and write their
// fixtures; build it inside the dev shell (nix develop) with:
//
//   clang++ -std=c++20 -O1 -fPIC $(pkg-config --cflags Qt6Core Qt6Network) qt_oracle.cpp -o qt_oracle \
//       $(pkg-config --libs Qt6Core Qt6Network) -Wl,-rpath,$(pkg-config --variable=libdir Qt6Core)
//
// Modes:
//   json <bytes>     QJsonDocument::fromJson: "ERR <QJsonParseError::ParseError>" or
//                    "OK <toJson(Indented) as hex> <toJson(Compact) as hex>"
//   jsoninsert <keys> QJsonObject with the "\n"-separated keys inserted in order (values 0, 1, …):
//                    its toJson(Compact) as hex
//   trimmed <utf8>   QString::trimmed(), as hex UTF-8
//   lower <utf8>     QString::toLower(), as hex UTF-8
//   upper <utf8>     QString::toUpper(), as hex UTF-8
//   utf8stateless <bytes>  QStringDecoder(Utf8, Stateless): "ERR" or "OK <the text as hex UTF-8>"
//   fromutf8 <bytes>       QString::fromUtf8(), as hex UTF-8
//   utf8default <bytes>    QStringDecoder(Utf8, Flag::Default).decode() (stateful), as hex UTF-8
//   bytelower <bytes>      QByteArray::toLower(), as hex
//   hostaddress <utf8>     QHostAddress(text): "NULL", or "<4|6> <toString()> <isLoopback 0|1>
//                          <toIPv4Address ok 0|1> <toIPv4Address>"
//   urlquery <utf8>        QUrlQuery with addQueryItem("addr", text): toString(QUrl::FullyEncoded)
//   bytetoll <bytes>       QByteArray::toLongLong(&ok): "OK <n>" or "ERR"
//   strtoll <utf8>         QString::toLongLong(&ok): "OK <n>" or "ERR"
//   icase <utf8 a\nb>      QString::compare(a, b, Qt::CaseInsensitive) == 0: "1" or "0"
//   simplified <utf8>      QString::simplified(), as hex UTF-8
//   number <utf8 "f|g|e prec value">  QString::number(value, f, prec) of the value read by toDouble()
//   strtod <utf8>          QString::toDouble(&ok): "OK <%.17g>" or "ERR"
//   strtoint <utf8>        QString::toInt(&ok): "OK <n>" or "ERR"
//   fixed2 <ascii>         QByteArray::number(QByteArray::toDouble(), 'f', 2)
//   double <ascii>   QByteArray::toDouble: "OK|ERR <QByteArray::number(d, 'g', shortest) as hex>"
//   tobase64 <bytes>       QByteArray::toBase64(), as hex
//   frombase64 <bytes>     QByteArray::fromBase64() (tolerant), as hex
//   frombase64strict <bytes>  fromBase64Encoding(AbortOnBase64DecodingErrors): "OK <hex>" or "ERR"
//   bytetouint <"base bytes">  QByteArray::toUInt(&ok, base): "OK <n>" or "ERR"
//   strtouint <"base utf8">    QString::toUInt(&ok, base): "OK <n>" or "ERR"
//   arg <utf8 template\x1fa1[\x1fa2[\x1fa3]]>  template.arg(a1) / .arg(a1, a2) / .arg(a1, a2, a3),
//                          as hex
//   htmlescape <utf8>      QString::toHtmlEscaped(), as hex
//   graphemes <utf8>       QTextBoundaryFinder(Grapheme): the boundaries after the start, UTF-16
//                          positions joined by spaces
//   icasestarts|icaseends|icasecontains <utf8 a\nb>  a.startsWith/endsWith/contains(b,
//                          Qt::CaseInsensitive): "1" or "0"
//   isodatetime <utf8>     QDateTime::fromString(text, Qt::ISODate) (run with TZ=UTC): "INVALID" or
//                          "<toString(yyyy-MM-ddTHH:mm:ss.zzz)> <L|U|O> <offsetFromUtc>" (L: local time),
//                          then " <QDate::fromString(text, Qt::ISODate) as yyyy-MM-dd or INVALID>"
#include <QByteArray>
#include <QCoreApplication>
#include <QDateTime>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QLocale>
#include <QHostAddress>
#include <QString>
#include <QStringList>
#include <QUrlQuery>
#include <QStringDecoder>
#include <QTextBoundaryFinder>

#include <cstdio>
#include <iostream>
#include <string>

using namespace Qt::StringLiterals;

static std::string hex(const QByteArray &b)
{
    return b.toHex().toStdString();
}

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    std::string line;
    while (std::getline(std::cin, line)) {
        const auto space = line.find(' ');
        const std::string mode = line.substr(0, space);
        const QByteArray input = QByteArray::fromHex(
                QByteArray::fromStdString(space == std::string::npos ? std::string() : line.substr(space + 1)));
        if (mode == "json") {
            QJsonParseError error;
            const QJsonDocument doc = QJsonDocument::fromJson(input, &error);
            if (error.error != QJsonParseError::NoError)
                std::cout << "ERR " << int(error.error) << "\n";
            else
                std::cout << "OK " << hex(doc.toJson(QJsonDocument::Indented)) << " "
                          << hex(doc.toJson(QJsonDocument::Compact)) << "\n";
        } else if (mode == "jsoninsert") {
            QJsonObject object;
            int i = 0;
            for (const QString &key : QString::fromUtf8(input).split(u'\n'))
                object.insert(key, i++);
            std::cout << hex(QJsonDocument(object).toJson(QJsonDocument::Compact)) << "\n";
        } else if (mode == "trimmed") {
            std::cout << hex(QString::fromUtf8(input).trimmed().toUtf8()) << "\n";
        } else if (mode == "lower") {
            std::cout << hex(QString::fromUtf8(input).toLower().toUtf8()) << "\n";
        } else if (mode == "upper") {
            std::cout << hex(QString::fromUtf8(input).toUpper().toUtf8()) << "\n";
        } else if (mode == "utf8stateless") {
            QStringDecoder decoder(QStringDecoder::Utf8, QStringDecoder::Flag::Stateless);
            const QString text = decoder.decode(input);
            std::cout << (decoder.hasError() ? std::string("ERR") : "OK " + hex(text.toUtf8())) << "\n";
        } else if (mode == "fromutf8") {
            std::cout << hex(QString::fromUtf8(input).toUtf8()) << "\n";
        } else if (mode == "utf8default") {
            QStringDecoder decoder(QStringDecoder::Utf8, QStringConverter::Flag::Default);
            std::cout << hex(decoder.decode(input).operator QString().toUtf8()) << "\n";
        } else if (mode == "bytelower") {
            std::cout << hex(input.toLower()) << "\n";
        } else if (mode == "hostaddress") {
            const QHostAddress a(QString::fromUtf8(input));
            if (a.isNull()) {
                std::cout << "NULL\n";
            } else {
                bool ok = false;
                const quint32 v4 = a.toIPv4Address(&ok);
                std::cout << (a.protocol() == QAbstractSocket::IPv4Protocol ? "4 " : "6 ") << a.toString().toStdString()
                          << " " << int(a.isLoopback()) << " " << int(ok) << " " << v4 << "\n";
            }
        } else if (mode == "urlquery") {
            QUrlQuery query;
            query.addQueryItem(u"addr"_s, QString::fromUtf8(input));
            std::cout << hex(query.toString(QUrl::FullyEncoded).toUtf8()) << "\n";
        } else if (mode == "bytetoll") {
            bool ok = false;
            const qlonglong n = input.toLongLong(&ok);
            std::cout << (ok ? "OK " + std::to_string(n) : std::string("ERR")) << "\n";
        } else if (mode == "strtoll") {
            bool ok = false;
            const qlonglong n = QString::fromUtf8(input).toLongLong(&ok);
            std::cout << (ok ? "OK " + std::to_string(n) : std::string("ERR")) << "\n";
        } else if (mode == "icase") {
            const QStringList parts = QString::fromUtf8(input).split(u'\n');
            std::cout << int(parts.value(0).compare(parts.value(1), Qt::CaseInsensitive) == 0) << "\n";
        } else if (mode == "simplified") {
            std::cout << hex(QString::fromUtf8(input).simplified().toUtf8()) << "\n";
        } else if (mode == "number") {
            const QStringList parts = QString::fromUtf8(input).split(u' ');
            const double v = parts.value(2).toDouble();
            std::cout << QString::number(v, parts.value(0).at(0).toLatin1(), parts.value(1).toInt()).toStdString() << "\n";
        } else if (mode == "strtod") {
            bool ok = false;
            const double v = QString::fromUtf8(input).toDouble(&ok);
            char buffer[64];
            std::snprintf(buffer, sizeof buffer, "%.17g", v);
            std::cout << (ok ? std::string("OK ") + buffer : std::string("ERR")) << "\n";
        } else if (mode == "strtoint") {
            bool ok = false;
            const int v = QString::fromUtf8(input).toInt(&ok);
            std::cout << (ok ? "OK " + std::to_string(v) : std::string("ERR")) << "\n";
        } else if (mode == "fixed2") {
            std::cout << QByteArray::number(input.toDouble(), 'f', 2).toStdString() << "\n";
        } else if (mode == "double") {
            bool ok = false;
            const double d = input.toDouble(&ok);
            std::cout << (ok ? "OK " : "ERR ") << hex(QByteArray::number(d, 'g', QLocale::FloatingPointShortest)) << "\n";
        } else if (mode == "tobase64") {
            std::cout << hex(input.toBase64()) << "\n";
        } else if (mode == "frombase64") {
            std::cout << hex(QByteArray::fromBase64(input)) << "\n";
        } else if (mode == "frombase64strict") {
            const auto r = QByteArray::fromBase64Encoding(input, QByteArray::AbortOnBase64DecodingErrors);
            std::cout << (r ? "OK " + hex(*r) : std::string("ERR")) << "\n";
        } else if (mode == "bytetouint" || mode == "strtouint") {
            const qsizetype space2 = input.indexOf(' ');
            const int base = input.left(space2).toInt();
            const QByteArray rest = input.mid(space2 + 1);
            bool ok = false;
            const uint v = mode == "bytetouint" ? rest.toUInt(&ok, base) : QString::fromUtf8(rest).toUInt(&ok, base);
            std::cout << (ok ? "OK " + std::to_string(v) : std::string("ERR")) << "\n";
        } else if (mode == "icasestarts" || mode == "icaseends" || mode == "icasecontains") {
            const QStringList parts = QString::fromUtf8(input).split(u'\n');
            const QString a = parts.value(0), b = parts.value(1);
            const bool r = mode == "icasestarts" ? a.startsWith(b, Qt::CaseInsensitive)
                    : mode == "icaseends"        ? a.endsWith(b, Qt::CaseInsensitive)
                                                 : a.contains(b, Qt::CaseInsensitive);
            std::cout << int(r) << "\n";
        } else if (mode == "isodatetime") {
            const QString text = QString::fromUtf8(input);
            const QDateTime t = QDateTime::fromString(text, Qt::ISODate);
            if (!t.isValid()) {
                std::cout << "INVALID";
            } else {
                const char spec = t.timeSpec() == Qt::LocalTime ? 'L' : t.timeSpec() == Qt::UTC ? 'U' : 'O';
                std::cout << t.toString(u"yyyy-MM-ddTHH:mm:ss.zzz"_s).toStdString() << ' ' << spec << ' '
                          << (spec == 'L' ? 0 : t.offsetFromUtc());
            }
            const QDate d = QDate::fromString(text, Qt::ISODate);
            std::cout << ' ' << (d.isValid() ? d.toString(u"yyyy-MM-dd"_s).toStdString() : std::string("INVALID")) << "\n";
        } else if (mode == "htmlescape") {
            std::cout << hex(QString::fromUtf8(input).toHtmlEscaped().toUtf8()) << "\n";
        } else if (mode == "graphemes") {
            const QString t = QString::fromUtf8(input);
            QTextBoundaryFinder finder(QTextBoundaryFinder::Grapheme, t);
            std::string out;
            for (qsizetype at = finder.toNextBoundary(); at > 0; at = finder.toNextBoundary())
                out += (out.empty() ? "" : " ") + std::to_string(at);
            std::cout << out << "\n";
        } else if (mode == "arg") {
            const QStringList f = QString::fromUtf8(input).split(QChar(0x1f));
            const QString &t = f.at(0);
            const QString r = f.size() == 2 ? t.arg(f.at(1))
                    : f.size() == 3         ? t.arg(f.at(1), f.at(2))
                                            : t.arg(f.value(1), f.value(2), f.value(3));
            std::cout << hex(r.toUtf8()) << "\n";
        } else {
            std::cout << "?\n";
        }
    }
    return 0;
}
