// A Compound File Binary (OLE2, [MS-CFB]) read through a device: the container of the old Office
// formats (DOC, PPT; officebinary_p.h). Only what reading their text needs: the streams of the root
// storage by name. Bounded and safe, as files come from anywhere: the FAT, the directory and every
// stream read are capped, a chain of sectors that loops or leaves the file ends the stream (no
// stream rather than a wrong one), nothing is ever written. Part of the attachments module (private).
#pragma once

#include <QByteArray>
#include <QHash>
#include <QList>
#include <QString>
#include <QStringView>

#include <optional>

QT_BEGIN_NAMESPACE
class QIODevice;
QT_END_NAMESPACE

namespace brulion::attachments {

class CompoundFile {
public:
    /// `maxStreamBytes`: a larger stream is refused (stream() gives nullopt).
    CompoundFile(QIODevice &device, qint64 maxStreamBytes);

    /// False for a file that is no compound file, or one whose FAT or directory is unreadable.
    bool open();
    /// The bytes of the root storage's stream `name` (as the directory spells it, any case);
    /// nullopt when there is none or it cannot be read whole.
    std::optional<QByteArray> stream(QStringView name);

private:
    struct Entry {
        quint32 start = 0;
        quint64 size = 0;
    };
    bool readSector(quint32 sector, QByteArray &out);
    /// The first `maxSectors` sectors of the chain from `start` (nullopt: it loops or leaves the table).
    std::optional<QList<quint32>> chain(const QList<quint32> &table, quint32 start, qsizetype maxSectors) const;
    std::optional<QByteArray> readChain(quint32 start, quint64 size);
    std::optional<QByteArray> readMiniChain(quint32 start, quint64 size);
    /// The FAT's sectors: the header's 109, then the DIFAT's chain.
    std::optional<QList<quint32>> difatOf(const QByteArray &header, quint32 fatSectors);
    bool readFat(const QByteArray &header);
    /// The directory entry at `at` of `bytes` (`first`: the directory's first, the root).
    void addEntry(const QByteArray &bytes, qsizetype at, bool first);
    bool readDirectory(quint32 start);
    bool readMiniFat(quint32 start, quint32 sectors);

    QIODevice &m_device;
    qint64 m_maxStream;
    qint64 m_sectorSize = 512;
    qint64 m_sectors = 0; ///< the sectors the file holds
    quint32 m_miniCutoff = 4096;
    QList<quint32> m_fat;
    QList<quint32> m_miniFat;
    Entry m_root;
    std::optional<QByteArray> m_miniStream; ///< read when a small stream is first asked for
    QHash<QString, Entry> m_streams; ///< by lower-case name
};

} // namespace brulion::attachments
