#include "attachments/compoundfile_p.h"

#include <QIODevice>
#include <QtEndian>

#include <algorithm>

namespace brulion::attachments {

namespace {

constexpr quint32 EndOfChain = 0xFFFFFFFE;
constexpr quint32 MaxRegularSector = 0xFFFFFFFA;
constexpr qint64 HeaderSize = 512;
constexpr qint64 MiniSectorSize = 64;
/// The directory entries read (a hostile file naming millions: each is 128 bytes).
constexpr qsizetype MaxDirectoryEntries = 100'000;
constexpr unsigned char Signature[] = {0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1};

quint32 u32(const QByteArray &bytes, qsizetype at)
{
    return qFromLittleEndian<quint32>(bytes.constData() + at);
}

quint16 u16(const QByteArray &bytes, qsizetype at)
{
    return qFromLittleEndian<quint16>(bytes.constData() + at);
}

/// The sector numbers of `bytes` (a FAT or DIFAT sector).
void appendNumbers(QList<quint32> &out, const QByteArray &bytes, qsizetype count)
{
    for (qsizetype i = 0; i < count; ++i)
        out.append(u32(bytes, i * 4));
}

} // namespace

CompoundFile::CompoundFile(QIODevice &device, qint64 maxStreamBytes) : m_device(device), m_maxStream(maxStreamBytes) { }

bool CompoundFile::open()
{
    if (!m_device.seek(0))
        return false;
    const QByteArray header = m_device.read(HeaderSize);
    if (header.size() != HeaderSize || !header.startsWith(QByteArrayView(Signature, sizeof Signature)))
        return false;
    const quint16 shift = u16(header, 30);
    if (shift != 9 && shift != 12)
        return false;
    m_sectorSize = qint64(1) << shift;
    m_sectors = (m_device.size() - HeaderSize + m_sectorSize - 1) / m_sectorSize;
    m_miniCutoff = u32(header, 56);
    return readFat(header) && readDirectory(u32(header, 48)) && readMiniFat(u32(header, 60), u32(header, 64));
}

bool CompoundFile::readSector(quint32 sector, QByteArray &out)
{
    if (qint64(sector) >= m_sectors || !m_device.seek(HeaderSize + qint64(sector) * m_sectorSize))
        return false;
    out = m_device.read(m_sectorSize);
    if (out.size() < m_sectorSize)
        out.append(QByteArray(m_sectorSize - out.size(), '\0')); // (the file's last sector, cut short)
    return true;
}

std::optional<QList<quint32>> CompoundFile::difatOf(const QByteArray &header, quint32 fatSectors)
{
    QList<quint32> difat;
    appendNumbers(difat, header.mid(76), 109);
    // More FAT sectors than the header names: the DIFAT's chain (its last number the next one).
    const qsizetype perSector = m_sectorSize / 4;
    quint32 next = u32(header, 68);
    for (qint64 n = 0; next < MaxRegularSector && difat.size() < qsizetype(fatSectors); ++n) {
        QByteArray bytes;
        if (n > m_sectors || !readSector(next, bytes))
            return std::nullopt;
        appendNumbers(difat, bytes, perSector - 1);
        next = u32(bytes, (perSector - 1) * 4);
    }
    if (difat.size() < qsizetype(fatSectors))
        return std::nullopt;
    return difat;
}

bool CompoundFile::readFat(const QByteArray &header)
{
    const quint32 fatSectors = u32(header, 44);
    const std::optional<QList<quint32>> difat =
            qint64(fatSectors) > m_sectors ? std::nullopt : difatOf(header, fatSectors);
    if (!difat)
        return false;
    m_fat.reserve(qsizetype(fatSectors) * (m_sectorSize / 4));
    for (quint32 i = 0; i < fatSectors; ++i) {
        QByteArray bytes;
        if (!readSector(difat->at(i), bytes))
            return false;
        appendNumbers(m_fat, bytes, m_sectorSize / 4);
    }
    return true;
}

std::optional<QList<quint32>> CompoundFile::chain(const QList<quint32> &table, quint32 start, qsizetype maxSectors) const
{
    QList<quint32> out;
    QList<bool> seen(table.size(), false);
    for (quint32 at = start; at != EndOfChain && out.size() < maxSectors; at = table.at(at)) {
        if (at >= quint32(table.size()) || seen.at(at))
            return std::nullopt; // (outside the table, or a loop)
        seen[at] = true;
        out.append(at);
    }
    return out;
}

void CompoundFile::addEntry(const QByteArray &bytes, qsizetype at, bool first)
{
    const quint8 type = quint8(bytes.at(at + 66));
    const qsizetype nameBytes = std::clamp<qsizetype>(u16(bytes, at + 64), 2, 64) - 2;
    const QString name =
            QString::fromUtf16(reinterpret_cast<const char16_t *>(bytes.constData() + at), nameBytes / 2).toLower();
    // (A version 3 file's sizes are 32 bits: the high ones may hold anything.)
    const quint64 size = qFromLittleEndian<quint64>(bytes.constData() + at + 120);
    const Entry entry{u32(bytes, at + 116), m_sectorSize == 512 ? size & 0xFFFFFFFFu : size};
    if (first && type == 5)
        m_root = entry; // (the root entry: the mini stream)
    else if (type == 2 && !m_streams.contains(name))
        m_streams.insert(name, entry);
}

bool CompoundFile::readDirectory(quint32 start)
{
    const std::optional<QList<quint32>> sectors = chain(m_fat, start, MaxDirectoryEntries * 128 / m_sectorSize);
    if (!sectors || sectors->isEmpty())
        return false;
    for (qsizetype i = 0; i < sectors->size(); ++i) {
        QByteArray bytes;
        if (!readSector(sectors->at(i), bytes))
            return false;
        for (qsizetype at = 0; at + 128 <= bytes.size(); at += 128)
            addEntry(bytes, at, i == 0 && at == 0);
    }
    return true;
}

bool CompoundFile::readMiniFat(quint32 start, quint32 sectors)
{
    if (sectors == 0 || start == EndOfChain)
        return true;
    const std::optional<QByteArray> bytes = readChain(start, quint64(sectors) * quint64(m_sectorSize));
    if (!bytes)
        return false;
    appendNumbers(m_miniFat, *bytes, bytes->size() / 4);
    return true;
}

namespace {

/// `size` bytes from the `sectors` of a chain (at least `count` of them), each read by `read`.
template<typename Read>
std::optional<QByteArray> gather(const std::optional<QList<quint32>> &sectors, qsizetype count, quint64 size, Read read)
{
    if (!sectors || sectors->size() < count)
        return std::nullopt;
    QByteArray out;
    out.reserve(qsizetype(size));
    for (const quint32 sector : *sectors) {
        if (!read(sector, out))
            return std::nullopt;
    }
    out.truncate(qsizetype(size));
    return out;
}

} // namespace

std::optional<QByteArray> CompoundFile::readChain(quint32 start, quint64 size)
{
    if (size > quint64(m_maxStream))
        return std::nullopt;
    const qsizetype count = qsizetype((size + quint64(m_sectorSize) - 1) / quint64(m_sectorSize));
    return gather(chain(m_fat, start, count), count, size, [this](quint32 sector, QByteArray &out) {
        QByteArray bytes;
        if (!readSector(sector, bytes))
            return false;
        out += bytes;
        return true;
    });
}

std::optional<QByteArray> CompoundFile::readMiniChain(quint32 start, quint64 size)
{
    if (!m_miniStream)
        m_miniStream = readChain(m_root.start, m_root.size);
    if (!m_miniStream)
        return std::nullopt;
    const qsizetype count = qsizetype((size + MiniSectorSize - 1) / MiniSectorSize);
    const QByteArray &mini = *m_miniStream;
    return gather(chain(m_miniFat, start, count), count, size, [&mini](quint32 sector, QByteArray &out) {
        const qint64 at = qint64(sector) * MiniSectorSize;
        if (at + MiniSectorSize > mini.size())
            return false;
        out += mini.mid(at, MiniSectorSize);
        return true;
    });
}

std::optional<QByteArray> CompoundFile::stream(QStringView name)
{
    const auto it = m_streams.constFind(name.toString().toLower());
    if (it == m_streams.constEnd() || it->size > quint64(m_maxStream))
        return std::nullopt;
    if (it->size == 0)
        return QByteArray();
    return it->size < m_miniCutoff ? readMiniChain(it->start, it->size) : readChain(it->start, it->size);
}

} // namespace brulion::attachments
