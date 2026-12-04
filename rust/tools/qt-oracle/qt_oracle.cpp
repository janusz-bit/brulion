// The Qt oracle of the Rust ports (docs/RUST.md R6, "Before the bridge"): what Qt itself answers
// for the inputs a crate's differential test checks. Reads lines "<mode> <input as hex>" on stdin,
// writes one line of result each. The crates' tests/oracle/*.py scripts drive it and write their
// fixtures; build it inside the dev shell (nix develop) with:
//
//   clang++ -std=c++20 -O1 -fPIC $(pkg-config --cflags Qt6Core) qt_oracle.cpp -o qt_oracle \
//       $(pkg-config --libs Qt6Core) -Wl,-rpath,$(pkg-config --variable=libdir Qt6Core)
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
//   bytelower <bytes>      QByteArray::toLower(), as hex
//   double <ascii>   QByteArray::toDouble: "OK|ERR <QByteArray::number(d, 'g', shortest) as hex>"
#include <QByteArray>
#include <QCoreApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonParseError>
#include <QLocale>
#include <QString>
#include <QStringDecoder>

#include <iostream>
#include <string>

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
        } else if (mode == "bytelower") {
            std::cout << hex(input.toLower()) << "\n";
        } else if (mode == "double") {
            bool ok = false;
            const double d = input.toDouble(&ok);
            std::cout << (ok ? "OK " : "ERR ") << hex(QByteArray::number(d, 'g', QLocale::FloatingPointShortest)) << "\n";
        } else {
            std::cout << "?\n";
        }
    }
    return 0;
}
