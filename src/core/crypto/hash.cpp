#include "crypto/hash.h"

#include "bridge/qstring.h"
#include "brulion-bridge/crypto.rs.h"

#include <bearssl_hash.h>
#include <bearssl_hmac.h>

#include <cstring>

namespace brulion::crypto {

namespace {

const br_hash_class *vtableOf(Hash hash)
{
    return hash == Hash::Sha512 ? &br_sha512_vtable : &br_sha256_vtable;
}

/// Wipes a BearSSL context when it goes out of scope.
template<typename T>
struct WipedOnExit {
    T &value;
    ~WipedOnExit() { wipe(&value, sizeof value); }
};

/// HMAC-`hash` of `parts` (in order) under `key`, written to `out` (digestSize bytes).
void hmacInto(Hash hash, QByteArrayView key, std::initializer_list<QByteArrayView> parts, char *out)
{
    br_hmac_key_context keyContext;
    WipedOnExit<br_hmac_key_context> keyWiped{keyContext};
    br_hmac_key_init(&keyContext, vtableOf(hash), key.data(), std::size_t(key.size()));
    br_hmac_context context;
    WipedOnExit<br_hmac_context> contextWiped{context};
    br_hmac_init(&context, &keyContext, 0);
    for (const QByteArrayView &part : parts)
        if (!part.isEmpty())
            br_hmac_update(&context, part.data(), std::size_t(part.size()));
    br_hmac_out(&context, out);
}


} // namespace

// digest(), digestSize() and Hasher: a facade over brulion-crypto (Rust, docs/RUST.md: Phase 0's
// first function in Rust; tst_crypto_differential checks it against BearSSL). HMAC, PBKDF2 and HKDF
// below stay on BearSSL's hashes until the module moves.

namespace {

rs::crypto::Hash rustHash(Hash hash)
{
    return hash == Hash::Sha512 ? rs::crypto::Hash::Sha512 : rs::crypto::Hash::Sha256;
}

} // namespace

qsizetype digestSize(Hash hash)
{
    return qsizetype(rs::crypto::digest_size(rustHash(hash)));
}

QByteArray digest(Hash hash, QByteArrayView data)
{
    QByteArray out(digestSize(hash), Qt::Uninitialized);
    const bool written = rs::crypto::digest(rustHash(hash), bridge::toSlice(data), bridge::toMutableSlice(out));
    Q_ASSERT(written);
    Q_UNUSED(written)
    return out;
}

struct Hasher::State {
    explicit State(Hash h) : hash(h), hasher(rs::crypto::hasher_new(rustHash(h))) {}
    Hash hash;
    rust::Box<rs::crypto::Hasher> hasher;
};

Hasher::Hasher(Hash hash) : m_state(std::make_unique<State>(hash)) {}

Hasher::~Hasher() = default;

void Hasher::add(QByteArrayView data)
{
    if (!data.isEmpty())
        m_state->hasher->add(bridge::toSlice(data));
}

QByteArray Hasher::result() const
{
    QByteArray out(digestSize(m_state->hash), Qt::Uninitialized);
    const bool written = m_state->hasher->result(bridge::toMutableSlice(out));
    Q_ASSERT(written);
    Q_UNUSED(written)
    return out;
}

QByteArray hmac(Hash hash, QByteArrayView key, QByteArrayView data)
{
    QByteArray out(digestSize(hash), Qt::Uninitialized);
    hmacInto(hash, key, {data}, out.data());
    return out;
}

SecureBytes pbkdf2(Hash hash, QByteArrayView password, QByteArrayView salt, quint32 iterations, qsizetype length)
{
    if (iterations == 0 || length <= 0)
        return {};
    const qsizetype hashLength = digestSize(hash);
    // The key's inner and outer pads are hashed once (br_hmac_key_init keeps both states); every
    // round then costs two compressions.
    br_hmac_key_context keyContext;
    WipedOnExit<br_hmac_key_context> keyWiped{keyContext};
    br_hmac_key_init(&keyContext, vtableOf(hash), password.data(), std::size_t(password.size()));
    br_hmac_context context;
    WipedOnExit<br_hmac_context> contextWiped{context};

    SecureBytes out(length);
    // U and T of RFC 8018 as 64-bit words (8 of them for SHA-512): the round's XOR is a few
    // operations even in an unoptimised build, where the per-byte loop cost more than the hashing.
    constexpr qsizetype Words = br_sha512_SIZE / sizeof(quint64);
    quint64 u[Words] = {};
    quint64 t[Words] = {};
    const qsizetype words = hashLength / qsizetype(sizeof(quint64));
    const std::size_t hashBytes = std::size_t(hashLength);
    const qsizetype blocks = (length + hashLength - 1) / hashLength;
    for (qsizetype block = 1; block <= blocks; ++block) {
        const unsigned char counter[4] = {static_cast<unsigned char>(block >> 24),
                                          static_cast<unsigned char>(block >> 16),
                                          static_cast<unsigned char>(block >> 8), static_cast<unsigned char>(block)};
        br_hmac_init(&context, &keyContext, 0);
        if (!salt.isEmpty())
            br_hmac_update(&context, salt.data(), std::size_t(salt.size()));
        br_hmac_update(&context, counter, sizeof counter);
        br_hmac_out(&context, u);
        std::memcpy(t, u, hashBytes);
        for (quint32 i = 1; i < iterations; ++i) {
            br_hmac_init(&context, &keyContext, 0);
            br_hmac_update(&context, u, hashBytes);
            br_hmac_out(&context, u);
            for (qsizetype k = 0; k < words; ++k)
                t[k] ^= u[k];
        }
        const qsizetype offset = (block - 1) * hashLength;
        std::memcpy(out.data() + offset, t, std::size_t(qMin(hashLength, length - offset)));
    }
    wipe(u, sizeof u);
    wipe(t, sizeof t);
    return out;
}


SecureBytes hkdf(Hash hash, QByteArrayView ikm, QByteArrayView salt, QByteArrayView info, qsizetype length)
{
    const qsizetype hashLength = digestSize(hash);
    if (length <= 0 || length > 255 * hashLength)
        return {};
    // Extract: PRK = HMAC(salt, IKM), a salt of zeros when none is given.
    const SecureBytes zeros(hashLength);
    SecureBytes prk(hashLength);
    hmacInto(hash, salt.isEmpty() ? zeros.view() : salt, {ikm}, prk.data());
    // Expand: T(i) = HMAC(PRK, T(i-1) | info | i).
    SecureBytes out(length);
    SecureBytes t(hashLength);
    for (qsizetype at = 0, i = 1; at < length; at += hashLength, ++i) {
        const char counter = char(i);
        hmacInto(hash, prk.view(), {i == 1 ? QByteArrayView() : t.view(), info, QByteArrayView(&counter, 1)}, t.data());
        std::memcpy(out.data() + at, t.constData(), std::size_t(qMin(hashLength, length - at)));
    }
    return out;
}

} // namespace brulion::crypto
