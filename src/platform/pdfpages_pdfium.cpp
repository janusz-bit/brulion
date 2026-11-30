// PDF pages through PDFium's C API (pdfpages.h; fpdfview.h, fpdf_text.h, fpdf_doc.h, fpdf_edit.h):
// the Nix build (nixpkgs' `pdfium`, found by its PDFiumConfig.cmake) — Atrament's "Qt Quick out"
// (docs/ATRAMENT.md "M5's PDF step"): the same library Qt PDF wraps, without Qt PDF.
//
// PDFium is not thread-safe: every call into it, from any reader on any thread, holds one
// process-wide mutex (PdfiumLock; the library is initialised once, on first use, and never torn
// down). The file is read through FPDF_FILEACCESS from a QFile the reader owns, so a path is never
// handed to PDFium in some 8-bit encoding and the file is never read whole.
//
// Geometry: a page's /Rotate applied as poppler's — FPDF_GetPageSizeByIndexF() and
// FPDF_RenderPageBitmap() (rotate 0) apply it themselves; text boxes, links and destinations come in
// PDF user space (bottom-left origin) and are mapped onto the page as shown by PageFrame (its
// bounding box: the media box clipped to the crop box, turned by the rotation).
//
// Text: one character of FPDFText at a time (FPDFText_GetUnicode: a character beyond the BMP
// becomes a surrogate pair, both units sharing its box), its loose box (font ascent to descent: one
// height per line), PDFium's generated spaces and line breaks without one — then, as poppler's,
// matched by pdfsearch.h and selected by pdftext.h (the carets nearest to two points). The outline:
// FPDFBookmark_* walked with a set of the entries seen (PDFium leaves a looping outline to the
// caller). Links and outline entries lead to a page of this PDF (a /Dest, a GoTo action) or, for a
// link, to a URI action's address that pdfLinkUrlAllowed() lets through; a GoToR, Launch or
// JavaScript action is never followed. A password: only when PDFium asks for one (a PDF protected by
// its owner's password alone opens without), in UTF-8 — PDFium converts it to Latin-1 itself for the
// older security handlers.
#include "pdfpages.h"
#include "pdfsearch.h"
#include "pdftext.h"

#include <fpdf_doc.h>
#include <fpdf_edit.h>
#include <fpdf_text.h>
#include <fpdfview.h>

#include <QFile>
#include <QSet>

#include <algorithm>
#include <cmath>
#include <limits>
#include <memory>
#include <mutex>
#include <type_traits>

using namespace Qt::StringLiterals;

namespace brulion::platform {

namespace {

std::mutex &pdfiumMutex()
{
    static std::mutex mutex;
    return mutex;
}

/// Holds PDFium for the calls of its scope (the library initialised by the first one).
class PdfiumLock {
public:
    PdfiumLock() : m_guard(pdfiumMutex())
    {
        static std::once_flag once;
        std::call_once(once, [] {
            FPDF_LIBRARY_CONFIG config{};
            config.version = 2;
            FPDF_InitLibraryWithConfig(&config);
        });
    }

private:
    std::lock_guard<std::mutex> m_guard;
};

template<typename Handle, void (*Close)(Handle)>
struct Closer {
    void operator()(Handle handle) const { Close(handle); }
};
template<typename Handle, void (*Close)(Handle)>
using Owned = std::unique_ptr<std::remove_pointer_t<Handle>, Closer<Handle, Close>>;
using DocumentPtr = Owned<FPDF_DOCUMENT, FPDF_CloseDocument>;
using PagePtr = Owned<FPDF_PAGE, FPDF_ClosePage>;
using TextPagePtr = Owned<FPDF_TEXTPAGE, FPDFText_ClosePage>;
using BitmapPtr = Owned<FPDF_BITMAP, FPDFBitmap_Destroy>;

/// The most outline entries one outline() visits (MaxPdfOutlineItems caps only the ones kept):
/// entries without a title or a target are read but not kept.
constexpr qsizetype MaxOutlineEntriesRead = 20 * MaxPdfOutlineItems;

/// The file PDFium reads, a block at a time (FPDF_FILEACCESS).
class FileSource {
public:
    explicit FileSource(const QString &path) : m_file(path) { }

    /// Opened for reading; false for a missing or unreadable file and one PDFium's length cannot
    /// hold.
    bool open()
    {
        if (!m_file.open(QIODevice::ReadOnly)
            || quint64(m_file.size()) > std::numeric_limits<decltype(m_access.m_FileLen)>::max())
            return false;
        m_access.m_FileLen = decltype(m_access.m_FileLen)(m_file.size());
        m_access.m_GetBlock = &FileSource::block;
        m_access.m_Param = &m_file;
        return true;
    }

    FPDF_FILEACCESS *access() { return &m_access; }

private:
    static int block(void *param, unsigned long position, unsigned char *buffer, unsigned long size)
    {
        auto *file = static_cast<QFile *>(param);
        return file->seek(qint64(position)) && file->read(reinterpret_cast<char *>(buffer), qint64(size)) == qint64(size)
                       ? 1
                       : 0;
    }

    QFile m_file;
    FPDF_FILEACCESS m_access{};
};

QString loadError(unsigned long error)
{
    switch (error) {
    case FPDF_ERR_FILE: return u"The file cannot be read"_s;
    case FPDF_ERR_FORMAT: return u"Not a PDF"_s;
    case FPDF_ERR_PASSWORD: return u"The PDF is protected with a password"_s;
    case FPDF_ERR_SECURITY: return u"Unsupported security scheme"_s;
    default: return u"The PDF cannot be read"_s;
    }
}

/// A page's place in PDF user space and its rotation: points of the page mapped onto the page as
/// shown (top-left origin, rotation applied, in points).
class PageFrame {
public:
    explicit PageFrame(FPDF_PAGE page)
    {
        FS_RECTF box{};
        if (FPDF_GetPageBoundingBox(page, &box)) {
            m_left = box.left;
            m_top = box.top;
            m_width = box.right - box.left;
            m_height = box.top - box.bottom;
        }
        m_rotation = FPDFPage_GetRotation(page);
    }

    /// (x, y) of user space on the page as shown: turned clockwise by the rotation's quarters.
    QPointF map(double x, double y) const
    {
        const double u = x - m_left;
        const double v = m_top - y;
        switch (m_rotation) {
        case 1: return {m_height - v, u};
        case 2: return {m_width - u, m_height - v};
        case 3: return {v, m_width - u};
        default: return {u, v};
        }
    }

    QRectF map(const FS_RECTF &rect) const
    {
        return QRectF(map(rect.left, rect.top), map(rect.right, rect.bottom)).normalized();
    }

    /// Not turned by a quarter: a height of user space is one of the page as shown.
    bool upright() const { return m_rotation % 2 == 0; }
    /// The shown page's height.
    double shownHeight() const { return upright() ? m_height : m_width; }

    double left() const { return m_left; }

private:
    double m_left = 0;
    double m_top = 0;
    double m_width = 0;
    double m_height = 0;
    int m_rotation = 0;
};

/// A character's box on the page as shown; empty for one PDFium made up (a space between words, a
/// line break) and one without a box.
QRectF charBox(FPDF_TEXTPAGE text, int index, const PageFrame &frame)
{
    FS_RECTF box{};
    if (FPDFText_IsGenerated(text, index) == 1 || !FPDFText_GetLooseCharBox(text, index, &box))
        return {};
    return frame.map(box);
}

/// The y (user space) a destination shows at the top of its page: /XYZ's top, /FitH's, /FitBH's,
/// /FitR's; false for a destination without one (/Fit, a null top).
bool destinationTop(FPDF_DEST dest, double &y)
{
    FPDF_BOOL hasX = 0;
    FPDF_BOOL hasY = 0;
    FPDF_BOOL hasZoom = 0;
    FS_FLOAT x = 0;
    FS_FLOAT top = 0;
    FS_FLOAT zoom = 0;
    if (FPDFDest_GetLocationInPage(dest, &hasX, &hasY, &hasZoom, &x, &top, &zoom)) {
        y = top;
        return hasY;
    }
    unsigned long count = 0;
    FS_FLOAT params[4] = {0, 0, 0, 0};
    const unsigned long view = FPDFDest_GetView(dest, &count, params);
    if ((view == PDFDEST_VIEW_FITH || view == PDFDEST_VIEW_FITBH) && count >= 1) {
        y = params[0];
        return true;
    }
    if (view == PDFDEST_VIEW_FITR && count >= 4) {
        y = params[3];
        return true;
    }
    return false;
}

/// An outline entry's title (UTF-16LE from PDFium).
QString bookmarkTitle(FPDF_BOOKMARK bookmark)
{
    const unsigned long bytes = FPDFBookmark_GetTitle(bookmark, nullptr, 0);
    if (bytes <= sizeof(char16_t))
        return {};
    QString title(qsizetype(bytes / sizeof(char16_t)), Qt::Uninitialized);
    FPDFBookmark_GetTitle(bookmark, title.data(), static_cast<unsigned long>(title.size() * sizeof(char16_t)));
    title.truncate(title.size() - 1); // (its NUL)
    return title;
}

/// A URI action's address (bytes, read as UTF-8); empty when longer than any allowed one.
QString actionUri(FPDF_DOCUMENT doc, FPDF_ACTION action)
{
    const unsigned long bytes = FPDFAction_GetURIPath(doc, action, nullptr, 0);
    if (bytes <= 1 || bytes > static_cast<unsigned long>(MaxPdfUrlLength) + 1)
        return {};
    QByteArray uri(qsizetype(bytes), '\0');
    FPDFAction_GetURIPath(doc, action, uri.data(), bytes);
    return QString::fromUtf8(uri.constData(), uri.size() - 1);
}

/// An outline walked once: the entries kept and the ones seen (a loop of /Next or /First ends).
struct OutlineWalk {
    QList<PdfOutlineItem> out;
    QSet<const void *> seen;

    bool more() const { return out.size() < MaxPdfOutlineItems && seen.size() < MaxOutlineEntriesRead; }
    /// False when `bookmark` was seen before.
    bool visit(FPDF_BOOKMARK bookmark)
    {
        const qsizetype before = seen.size();
        seen.insert(bookmark);
        return seen.size() > before;
    }
};

/// The file opened by PDFium (null: `error` says why), with `password` when it asks for one — as
/// the user's or the owner's; a PDF protected by its owner's alone opens without. (The lock held.)
DocumentPtr loadDocument(FileSource &source, const QString &password, unsigned long &error)
{
    DocumentPtr doc(FPDF_LoadCustomDocument(source.access(), nullptr));
    error = doc ? FPDF_ERR_SUCCESS : FPDF_GetLastError();
    if (error != FPDF_ERR_PASSWORD || password.isEmpty() || password.size() > MaxPdfPasswordLength)
        return doc;
    doc.reset(FPDF_LoadCustomDocument(source.access(), password.toUtf8().constData()));
    error = doc ? FPDF_ERR_SUCCESS : FPDF_GetLastError();
    return doc;
}

class PdfiumReader final : public PdfReader {
public:
    PdfiumReader(std::unique_ptr<FileSource> source, DocumentPtr doc, int pages)
        : m_source(std::move(source)), m_doc(std::move(doc)), m_pages(pages)
    {
    }

    ~PdfiumReader() override
    {
        const PdfiumLock lock;
        m_doc.reset();
    }

    int pageCount() const override { return m_pages; }

    QSizeF pageSize(int page) override
    {
        const PdfiumLock lock;
        return sizeOf(m_doc.get(), page - 1);
    }

    QImage render(int page, const QSize &full, const QRect &clip) override
    {
        const QRect part = clipOf(full, clip);
        if (part.isEmpty())
            return {};
        const PdfiumLock lock;
        const PagePtr p = pageAt(page);
        QImage image(p ? part.size() : QSize(), QImage::Format_ARGB32_Premultiplied);
        if (image.isNull())
            return {};
        // PDFium's BGRA is QImage's ARGB32 in memory; drawn into the picture's own pixels.
        const BitmapPtr bitmap(
                FPDFBitmap_CreateEx(part.width(), part.height(), FPDFBitmap_BGRA, image.bits(), int(image.bytesPerLine())));
        if (!bitmap)
            return {};
        FPDFBitmap_FillRect(bitmap.get(), 0, 0, part.width(), part.height(), 0xFFFFFFFF);
        // The page scaled to `full`, moved so that `part` lands on the picture (PDFium draws only that).
        FPDF_RenderPageBitmap(bitmap.get(), p.get(), -part.x(), -part.y(), full.width(), full.height(), 0, FPDF_ANNOT);
        // Opaque: white under everything drawn.
        image.reinterpretAsFormat(QImage::Format_RGB32);
        return image;
    }

    QString pageText(int page) override
    {
        load(page);
        return m_text;
    }

    QList<PdfTextHit> find(int page, QStringView query, int maxHits) override
    {
        load(page);
        const QList<PdfTextRange> ranges = findPdfText(m_text, query, std::min(maxHits, MaxPdfHitsPerPage));
        QList<PdfTextHit> out;
        out.reserve(ranges.size());
        for (const PdfTextRange &range : ranges)
            out.append(PdfTextHit{
                    .start = int(range.start), .length = int(range.length), .rects = pdfRangeRects(m_boxes, range)});
        return out;
    }

    PdfTextSelection selectText(int page, QPointF from, QPointF to) override
    {
        load(page);
        return selection(pdfRangeBetween(m_boxes, from, to));
    }

    PdfTextSelection selectRange(int page, int start, int length) override
    {
        load(page);
        const qsizetype from = std::clamp<qsizetype>(start, 0, m_text.size());
        const qsizetype to = std::clamp<qsizetype>(qsizetype(start) + std::max(length, 0), from, m_text.size());
        return selection({from, to - from});
    }

    QList<PdfOutlineItem> outline() override
    {
        const PdfiumLock lock;
        OutlineWalk walk;
        addOutline(FPDFBookmark_GetFirstChild(m_doc.get(), nullptr), 0, walk);
        return walk.out;
    }

    QList<PdfLink> links(int page) override
    {
        const PdfiumLock lock;
        QList<PdfLink> out;
        const PagePtr p = pageAt(page);
        if (!p)
            return out;
        const PageFrame frame(p.get());
        int position = 0;
        FPDF_LINK link = nullptr;
        while (out.size() < MaxPdfLinksPerPage && FPDFLink_Enumerate(p.get(), &position, &link)) {
            FS_RECTF area{};
            PdfLink entry;
            if (FPDFLink_GetAnnotRect(link, &area))
                entry.rect = frame.map(area);
            if (pdfUsableBox(entry.rect) && linkTarget(link, entry))
                out.append(entry);
        }
        return out;
    }

    static QSizeF sizeOf(FPDF_DOCUMENT doc, int index)
    {
        FS_SIZEF size{};
        if (!FPDF_GetPageSizeByIndexF(doc, index, &size))
            return {};
        return QSizeF(size.width, size.height);
    }

private:
    /// (The lock held.)
    PagePtr pageAt(int page) const
    {
        return PagePtr(page >= 1 && page <= m_pages ? FPDF_LoadPage(m_doc.get(), page - 1) : nullptr);
    }

    /// The page (1-based) and the top (a fraction of the shown page's height, −1 none) of a
    /// destination; false when it names no page of this PDF. (The lock held.)
    bool target(FPDF_DEST dest, int &page, qreal &top) const
    {
        const int index = dest ? FPDFDest_GetDestPageIndex(m_doc.get(), dest) : -1;
        if (index < 0 || index >= m_pages)
            return false;
        page = index + 1;
        top = -1;
        double y = 0;
        const PagePtr p = destinationTop(dest, y) ? pageAt(page) : nullptr;
        if (p)
            top = topOf(PageFrame(p.get()), y);
        return true;
    }

    /// A destination's top `y` (user space) as a fraction of the shown page's height; −1 on a page
    /// turned by a quarter (the top would need the left too) and for none.
    static qreal topOf(const PageFrame &frame, double y)
    {
        const double fraction = frame.map(frame.left(), y).y() / frame.shownHeight();
        return frame.upright() && std::isfinite(fraction) ? std::clamp(fraction, 0.0, 1.0) : -1;
    }

    /// Where an action leads within this PDF: a GoTo's destination only (a GoToR's is in another
    /// file). (The lock held.)
    bool actionTarget(FPDF_ACTION action, int &page, qreal &top) const
    {
        return FPDFAction_GetType(action) == PDFACTION_GOTO && target(FPDFAction_GetDest(m_doc.get(), action), page, top);
    }

    /// A link's page or allowed address: its action decides when it has one (never a launch or a
    /// script), else its /Dest. (The lock held.)
    bool linkTarget(FPDF_LINK link, PdfLink &entry) const
    {
        const FPDF_ACTION action = FPDFLink_GetAction(link);
        if (action && FPDFAction_GetType(action) == PDFACTION_URI) {
            entry.url = actionUri(m_doc.get(), action);
            return pdfLinkUrlAllowed(entry.url);
        }
        if (action)
            return actionTarget(action, entry.page, entry.top);
        return target(FPDFLink_GetDest(m_doc.get(), link), entry.page, entry.top);
    }

    /// `first` and its siblings, each followed by its children, appended to the walk (depth first).
    /// (The lock held.)
    void addOutline(FPDF_BOOKMARK first, int level, OutlineWalk &walk) const
    {
        for (FPDF_BOOKMARK item = first; item && walk.more() && walk.visit(item);
             item = FPDFBookmark_GetNextSibling(m_doc.get(), item)) {
            PdfOutlineItem entry{.title = pdfCleanTitle(bookmarkTitle(item)), .level = level};
            const FPDF_ACTION action = FPDFBookmark_GetAction(item);
            if (action)
                actionTarget(action, entry.page, entry.top);
            else
                target(FPDFBookmark_GetDest(m_doc.get(), item), entry.page, entry.top);
            if (!entry.title.isEmpty() || entry.page > 0)
                walk.out.append(entry);
            if (level + 1 < MaxPdfOutlineDepth)
                addOutline(FPDFBookmark_GetFirstChild(m_doc.get(), item), level + 1, walk);
        }
    }

    PdfTextSelection selection(PdfTextRange range) const
    {
        if (range.length <= 0 || range.start < 0 || range.start + range.length > m_text.size())
            return {};
        return {.start = int(range.start),
                .length = int(range.length),
                .text = pdfCopyText(QStringView(m_text).sliced(range.start, range.length)),
                .rects = pdfRangeRects(m_boxes, range)};
    }

    /// The page's text and a box for each of its UTF-16 units (kept for the last page asked: a
    /// search reads the text, then finds in it).
    void load(int page)
    {
        if (page == m_textPage)
            return;
        m_textPage = page;
        m_text.clear();
        m_boxes.clear();
        const PdfiumLock lock;
        const PagePtr p = pageAt(page);
        const TextPagePtr text(p ? FPDFText_LoadPage(p.get()) : nullptr);
        if (!text)
            return;
        const PageFrame frame(p.get());
        const int count = FPDFText_CountChars(text.get());
        for (int i = 0; i < count; ++i) {
            const char32_t character = char32_t(FPDFText_GetUnicode(text.get(), i));
            const QRectF box = charBox(text.get(), i, frame);
            const QString units = QString::fromUcs4(&character, 1); // (an invalid one: U+FFFD)
            m_text.append(units);
            m_boxes.insert(m_boxes.size(), units.size(), box);
        }
    }

    std::unique_ptr<FileSource> m_source; // (read by m_doc: destroyed after it)
    DocumentPtr m_doc;
    int m_pages = 0;
    int m_textPage = 0;
    QString m_text;
    QList<QRectF> m_boxes;
};

} // namespace

bool pdfAvailable()
{
    return true;
}

QString pdfBackendName()
{
    return u"PDFium"_s;
}

bool pdfTextAvailable()
{
    return true;
}

bool pdfSelectionAvailable()
{
    return true;
}

bool pdfPasswordAvailable()
{
    return true;
}

std::unique_ptr<PdfReader> PdfReader::open(const QString &file, PdfInfo *info, const QString &password)
{
    PdfInfo local;
    PdfInfo &out = info ? *info : local;
    out = PdfInfo();
    auto source = std::make_unique<FileSource>(file);
    if (!source->open()) {
        out.error = loadError(FPDF_ERR_FILE);
        return nullptr;
    }
    const PdfiumLock lock;
    unsigned long error = FPDF_ERR_SUCCESS;
    DocumentPtr doc = loadDocument(*source, password, error);
    const int pages = doc ? FPDF_GetPageCount(doc.get()) : 0;
    if (pages <= 0) {
        out.locked = error == FPDF_ERR_PASSWORD;
        out.error = doc ? u"The PDF has no pages"_s : loadError(error);
        return nullptr;
    }
    out.pages = pages;
    out.pagePoints = {PdfiumReader::sizeOf(doc.get(), 0)};
    return std::make_unique<PdfiumReader>(std::move(source), std::move(doc), pages);
}

} // namespace brulion::platform
