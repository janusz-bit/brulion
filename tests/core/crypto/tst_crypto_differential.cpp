// Differential tests of crypto's hashes (docs/RUST.md R6): SHA-256 and SHA-512 by BearSSL (the C++
// implementation crypto/hash.cpp had, called directly here: it stays the oracle) against the Rust
// one (brulion-crypto over the bridge) and against crypto::digest and crypto::Hasher — the facade
// over Rust — on tst_crypto's rows and generated input (Polish text, emoji, NUL, invalid UTF-8,
// the lengths around the blocks, up to 4 KB, and a million bytes), whole and in pieces of every
// size across block boundaries.
#include "bridge/qstring.h"
#include "brulion-bridge/crypto.rs.h"
#include "crypto/hash.h"
#include "differential.h"

#include <QTest>

#include <bearssl_hash.h>

using namespace Qt::StringLiterals;
using namespace brulion;

namespace {

QByteArray bearssl(crypto::Hash hash, QByteArrayView data)
{
    br_hash_compat_context context;
    const br_hash_class *vtable = hash == crypto::Hash::Sha512 ? &br_sha512_vtable : &br_sha256_vtable;
    vtable->init(&context.vtable);
    if (!data.isEmpty())
        vtable->update(&context.vtable, data.data(), std::size_t(data.size()));
    QByteArray out(hash == crypto::Hash::Sha512 ? 64 : 32, Qt::Uninitialized);
    vtable->out(&context.vtable, out.data());
    return out;
}

QByteArray viaRust(crypto::Hash hash, QByteArrayView data)
{
    const rs::crypto::Hash h = hash == crypto::Hash::Sha512 ? rs::crypto::Hash::Sha512 : rs::crypto::Hash::Sha256;
    QByteArray out(qsizetype(rs::crypto::digest_size(h)), Qt::Uninitialized);
    if (!rs::crypto::digest(h, bridge::toSlice(data), bridge::toMutableSlice(out)))
        return "refused"_ba;
    return out;
}

QList<QByteArray> inputs()
{
    QList<QByteArray> all = test::differentialBytes(20261204, 600);
    all.append("abc"_ba);
    all.append("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"_ba);
    all.append(QByteArray(1000000, 'a'));
    return all;
}

} // namespace

class TestCryptoDifferential : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void oneShot_data();
    void oneShot();
    void inPieces_data();
    void inPieces();
    void bridgeRefusesWrongSizes();
};

void TestCryptoDifferential::oneShot_data()
{
    QTest::addColumn<int>("hash");
    QTest::newRow("SHA-256") << int(crypto::Hash::Sha256);
    QTest::newRow("SHA-512") << int(crypto::Hash::Sha512);
}

void TestCryptoDifferential::oneShot()
{
    QFETCH(int, hash);
    const crypto::Hash h = crypto::Hash(hash);
    const auto show = [](const QByteArray &in) { return test::shown(in); };
    QVERIFY(test::agree(
            "BearSSL / Rust", inputs(), [h](const QByteArray &in) { return bearssl(h, in); },
            [h](const QByteArray &in) { return viaRust(h, in); }, show));
    QVERIFY(test::agree(
            "BearSSL / crypto::digest", inputs(), [h](const QByteArray &in) { return bearssl(h, in); },
            [h](const QByteArray &in) { return crypto::digest(h, in); }, show));
    QCOMPARE(crypto::digestSize(h), bearssl(h, {}).size());
}

void TestCryptoDifferential::inPieces_data()
{
    oneShot_data();
}

void TestCryptoDifferential::inPieces()
{
    QFETCH(int, hash);
    const crypto::Hash h = crypto::Hash(hash);
    QByteArray data;
    for (int i = 0; i < 1500; ++i)
        data += char((i * 7 + 3) & 0xff);
    QList<int> pieces;
    for (int piece = 1; piece <= 260; ++piece)
        pieces.append(piece);
    pieces.append({511, 512, 513, 1000, 1499, 1500});
    QVERIFY(test::agree(
            "BearSSL / crypto::Hasher in pieces", pieces, [&](int) { return bearssl(h, data); },
            [&](int piece) {
                crypto::Hasher hasher(h);
                for (qsizetype at = 0; at < data.size(); at += piece)
                    hasher.add(QByteArrayView(data).sliced(at, qMin<qsizetype>(piece, data.size() - at)));
                const QByteArray first = hasher.result();
                return first == hasher.result() ? first : "result() changed"_ba;
            },
            [](int piece) { return u"pieces of %1"_s.arg(piece); }));
    // Adding after a result goes on from where it was.
    crypto::Hasher hasher(h);
    hasher.add("Zażółć "_ba);
    const QByteArray partial = hasher.result();
    hasher.add("gęślą jaźń"_ba);
    QCOMPARE(partial, bearssl(h, "Zażółć "_ba));
    QCOMPARE(hasher.result(), bearssl(h, "Zażółć gęślą jaźń"_ba));
}

void TestCryptoDifferential::bridgeRefusesWrongSizes()
{
    // A status value, never a panic across the bridge (R10): a buffer of the wrong size is refused.
    for (const int size : {0, 31, 33, 64}) {
        QByteArray out(size, 'x');
        QVERIFY(!rs::crypto::digest(rs::crypto::Hash::Sha256, bridge::toSlice("abc"), bridge::toMutableSlice(out)));
        QCOMPARE(out, QByteArray(size, 'x'));
    }
    QByteArray out(64, 'x');
    QVERIFY(!rs::crypto::digest(static_cast<rs::crypto::Hash>(7), bridge::toSlice("abc"), bridge::toMutableSlice(out)));
    QCOMPARE(rs::crypto::digest_size(static_cast<rs::crypto::Hash>(7)), std::size_t(0));
}

QTEST_GUILESS_MAIN(TestCryptoDifferential)
#include "tst_crypto_differential.moc"
