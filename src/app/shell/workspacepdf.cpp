// Workspace — PDFs of the notebook (docs/UI.md "PDF viewer"): the thumbnails of embedded PDFs
// (EditorHost::pdfThumbnail, cached as PNG files by pdfview::PdfThumbnails), "Open in another
// app" (platform::openFileExternally: the system's viewer, Android's ACTION_VIEW, the
// browser's new tab — also for the other attachments of platform/externalfiles.h's allow-list),
// "Draw on this page" (a drawing on a PDF page, embedded right after the PDF in the note the
// viewer was opened from: notebook::insertBlockAfterEmbed) and the drawing editor's previous /
// next PDF page (the neighbouring page's drawing beside the current one's).
#include "workspace.h"

#include "externalfiles.h"
#include "openexternal.h"
#include "pdfpages.h"
#include "pdfrenderpool.h"
#include "pdfthumbnails.h"
#include "pdfviewmodel.h"

#include "drawing/backdrop.h"
#include "drawing/drawing.h"
#include "markdown/inline.h"
#include "pdfoutline/pdfannotate.h"
#include "pdftextlayer.h"
#include "attachmentindexer.h"
#include "notebook/embeds.h"
#include "util/paths.h"
#include "vault/vault.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QGuiApplication>
#include <QLocale>
#include <QScreen>
#include <QStandardPaths>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

/// The thumbnails' cap: 64 MiB, 32 MiB on a phone.
qint64 thumbnailCacheBytes()
{
#ifdef Q_OS_ANDROID
    return 32LL * 1024 * 1024;
#else
    return pdfview::PdfThumbnails::DefaultCacheBytes;
#endif
}

/// The file's first bytes, as many as platform::externalFileType() looks at.
QByteArray headOf(const QString &file)
{
    QFile f(file);
    if (!f.open(QIODevice::ReadOnly))
        return {};
    return f.read(platform::ExternalFileHeadBytes);
}

/// The stat of the file `path` names in the notebook (std::nullopt: none, or a folder).
std::optional<FileStat> fileStat(const Vault *vault, const QString &path)
{
    if (!vault || path.isEmpty())
        return std::nullopt;
    const std::optional<FileStat> st = vault->stat(paths::normalize(path));
    return st && !st->isDir ? st : std::nullopt;
}

} // namespace

void Workspace::attachAttachments()
{
    if (!m_vault)
        return;
    // The records are the device's, shared by its notebooks (one per content); the manifest is this
    // notebook's, named after its id. Never inside the notebook.
    QString dir = m_attachmentCacheDir;
    if (dir.isEmpty()) {
        const QString base = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
        dir = base.isEmpty() ? QString() : QDir(base).filePath(u"attachment-text"_s);
    }
    m_attachments->attach(m_vault.get(), dir,
                          dir.isEmpty() ? QString() : QDir(dir).filePath(attachments::manifestFileName(m_vault->id())));
    // The PDF viewer's search reads the OCR text of scanned pages (its jobs keep the lookup, which
    // finds nothing once the indexer is gone; the notebook opened last sets it).
    {
        pdfview::PdfViewModel::setOcrLookup(
                [lookup = m_attachments->pageLookup()](const QString &file, const QString &version,
                                                       int page) -> std::optional<pdfview::PdfViewModel::OcrText> {
                    // version: "<mtime ms>-<size>" (fileVersion()).
                    const qsizetype dash = version.lastIndexOf(u'-');
                    if (dash <= 0)
                        return std::nullopt;
                    bool okTime = false;
                    bool okSize = false;
                    const qint64 mtime = QStringView(version).first(dash).toLongLong(&okTime);
                    const qint64 size = QStringView(version).sliced(dash + 1).toLongLong(&okSize);
                    if (!okTime || !okSize)
                        return std::nullopt;
                    const std::optional<attachments::Page> read = lookup(file, size, mtime, page);
                    if (!read || read->source != attachments::PageSource::Ocr)
                        return std::nullopt;
                    return pdfview::PdfViewModel::OcrText{read->text, attachments::ocrCharBoxes(*read)};
                });
    }
}

bool Workspace::pdfViewable() const
{
    return platform::pdfAvailable();
}

bool Workspace::pdfSearchable() const
{
    return platform::pdfTextAvailable();
}

bool Workspace::isPdf(const QString &path) const
{
    return paths::isPdfPath(path);
}

QString Workspace::fileVersion(const QString &path) const
{
    const std::optional<FileStat> st = fileStat(m_vault.get(), path);
    return st ? QString::number(st->mtime) + u'-' + QString::number(st->size) : QString();
}

QString Workspace::fileSizeText(const QString &path) const
{
    const std::optional<FileStat> st = fileStat(m_vault.get(), path);
    return st ? QLocale().formattedDataSize(st->size, 1, QLocale::DataSizeTraditionalFormat) : QString();
}

pdfview::PdfThumbnails *Workspace::pdfThumbnails() const
{
    if (m_pdfThumbnails)
        return m_pdfThumbnails;
    auto *self = const_cast<Workspace *>(this);
    QString dir = m_pdfThumbnailDir;
    if (dir.isEmpty()) {
        const QString base = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
        dir = base.isEmpty() ? QString() : QDir(base).filePath(u"pdf-thumbnails"_s);
    }
    m_pdfThumbnails = new pdfview::PdfThumbnails(dir, self);
    m_pdfThumbnails->setCacheBytes(thumbnailCacheBytes());
    const QScreen *screen = QGuiApplication::primaryScreen();
    m_pdfThumbnails->setLongSide(pdfview::PdfThumbnails::longSideForRatio(screen ? screen->devicePixelRatio() : 1));
    connect(m_pdfThumbnails, &pdfview::PdfThumbnails::changed, self, [self](const QString &file) {
        const QString path = self->m_pdfAsked.value(file);
        if (!path.isEmpty())
            Q_EMIT self->pdfThumbnailChanged(path);
    });
    return m_pdfThumbnails;
}

QVariantMap Workspace::pdfThumbnail(const QString &rawPath, int page) const
{
    if (!platform::pdfAvailable())
        return {{u"state"_s, u"unsupported"_s}};
    const QString path = paths::normalize(rawPath);
    const std::optional<FileStat> st = fileStat(m_vault.get(), path);
    if (!st)
        return {{u"state"_s, u"failed"_s}, {u"error"_s, tr("This PDF cannot be read.")}, {u"locked"_s, false}};
    const QString file = m_vault->absolutePath(path);
    m_pdfAsked.insert(file, path);
    const pdfview::PdfThumbnails::Entry e = pdfThumbnails()->entry(file, st->size, st->mtime, std::max(1, page));
    using State = pdfview::PdfThumbnails::State;
    QVariantMap out{{u"pages"_s, e.pages},
                    {u"pageWidth"_s, e.pagePoints.width()},
                    {u"pageHeight"_s, e.pagePoints.height()},
                    {u"locked"_s, e.error == u"locked"}};
    switch (e.state) {
    case State::Loading: out.insert(u"state"_s, u"loading"_s); break;
    case State::Unsupported: out.insert(u"state"_s, u"unsupported"_s); break;
    case State::Ready:
        out.insert(u"state"_s, u"ready"_s);
        // (Kept in memory only — tests — there is no file to show.)
        out.insert(u"url"_s, e.file.isEmpty() ? QUrl() : QUrl::fromLocalFile(e.file));
        out.insert(u"width"_s, e.pixels.width());
        out.insert(u"height"_s, e.pixels.height());
        break;
    case State::Failed:
        // A cache that cannot be written: the file's chip (a click still opens the viewer).
        out.insert(u"state"_s, e.error == u"cache" ? u"unsupported"_s : u"failed"_s);
        out.insert(u"error"_s, e.error == u"locked"       ? tr("PDF protected with a password")
                               : e.error == u"unreadable" ? tr("This PDF cannot be read.")
                               : e.error == u"nopages"    ? tr("This PDF has no pages.")
                                                          : tr("No preview"));
        break;
    }
    return out;
}

void Workspace::pdfFileChanged(const QString &path, const QString &oldPath)
{
    if (!m_vault)
        return;
    for (const QString &p : {path, oldPath}) {
        if (p.isEmpty() || !paths::isPdfPath(p))
            continue;
        // Its open readers closed (Windows: Syncthing can replace the file); a new mtime is a new
        // thumbnail key, so the next ask draws it again.
        const QString file = m_vault->absolutePath(p);
        pdfview::PdfReaderPool::instance().forget(file);
        if (m_pdfAsked.contains(file))
            QMetaObject::invokeMethod(this, [this, p] { Q_EMIT pdfThumbnailChanged(p); }, Qt::QueuedConnection);
    }
}

void Workspace::releasePdfReaders(const QString &path)
{
    if (!m_vault || path.isEmpty())
        return;
    const QString file = m_vault->absolutePath(path);
    if (paths::isPdfPath(path))
        pdfview::PdfReaderPool::instance().forget(file);
    else if (QFileInfo(file).isDir())
        // A folder may hold open PDFs: every idle reader closed (at most PdfReaderPool::MaxIdle;
        // the next page or thumbnail opens its file again). A reader drawing a page at this moment
        // still holds its file until it is done.
        pdfview::PdfReaderPool::instance().closeIdle();
}

namespace {

/// A normalized path that leaves the notebook (normalize() keeps a leading ".."), or an absolute one.
bool leavesNotebook(const QString &path)
{
    return path.startsWith(u"../"_s) || path == u".."_s || QDir::isAbsolutePath(path);
}

/// The file of the notebook `rawPath` names: its path and its absolute file; empty when it leaves
/// the notebook or is no file.
std::pair<QString, QString> insideFile(const Vault *vault, const QString &rawPath)
{
    const QString path = paths::normalize(rawPath);
    if (!vault || path.isEmpty() || leavesNotebook(path) || !vault->reaches(path))
        return {};
    const QString file = vault->absolutePath(path);
    if (!QFileInfo(file).isFile())
        return {};
    return {path, file};
}

/// The drawing editor's drawing (`prepared`: svg, name, page) of a page of `pdfPath`, saved as a new
/// attachment: its path, "" when it could not be (saveAttachment() said why).
QString saveDrawingOfPage(Workspace &ws, const QString &pdfPath, const QVariantMap &prepared, const QByteArray &svg)
{
    QString name = prepared.value(u"name"_s).toString().trimmed();
    if (name.isEmpty())
        name = QFileInfo(paths::basename(pdfPath)).completeBaseName().trimmed();
    if (name.isEmpty())
        name = Workspace::tr("Drawing");
    const int page = std::max(0, prepared.value(u"page"_s).toInt());
    return ws.saveAttachment(EditorHost::drawingFileNameOn(name, page) + u".svg"_s, svg);
}

} // namespace

bool Workspace::canOpenInOtherApp(const QString &rawPath) const
{
    const auto [path, file] = insideFile(m_vault.get(), rawPath);
    return !file.isEmpty() && platform::externalFileType(paths::basename(path), headOf(file)).allowed();
}

bool Workspace::openInOtherApp(const QString &rawPath)
{
    if (!m_vault || rawPath.isEmpty())
        return false;
    const QString normalized = paths::normalize(rawPath);
    const QString name = paths::basename(normalized.isEmpty() ? rawPath : normalized);
    const auto [path, file] = insideFile(m_vault.get(), rawPath);
    // A file of the notebook on the allow-list, by its name and by its first bytes.
    const platform::ExternalFileType type =
            file.isEmpty() ? platform::ExternalFileType() : platform::externalFileType(name, headOf(file));
    if (!type.allowed()) {
        Q_EMIT errorOccurred(paths::isPdfPath(rawPath)
                                     ? tr("“%1” is not a PDF file.").arg(name)
                                     : tr("Brulion does not hand “%1” to other apps: only documents, spreadsheets, "
                                          "presentations, e-books, audio, video and text files go out.")
                                               .arg(name));
        return false;
    }
    const bool pdf = type.kind == u"pdf"_s;
    QByteArray bytes;
#ifdef Q_OS_WASM
    // The browser's tab gets the bytes (IDBFS is no file its viewer could open).
    if (QFileInfo(file).size() > MaxAttachmentBytes) {
        Q_EMIT errorOccurred(tr("“%1” is too large to open here.").arg(name));
        return false;
    }
    bytes = readAttachment(path);
    if (bytes.isEmpty()) {
        Q_EMIT errorOccurred(tr("Could not open “%1” in another app.").arg(name));
        return false;
    }
#endif
    switch (platform::openFileExternally(file, type.mimeType, name, bytes)) {
    case platform::OpenResult::Opened: return true;
    case platform::OpenResult::Blocked:
        Q_EMIT noticeOccurred(pdf ? tr("The browser blocked the new tab: the PDF was downloaded instead.")
                                  : tr("The browser blocked the new tab: the file was downloaded instead."));
        return true;
    case platform::OpenResult::NoApp:
        Q_EMIT errorOccurred(pdf ? tr("No app on this device opens PDF files.")
                                 : tr("No app on this device opens “%1”.").arg(name));
        return false;
    case platform::OpenResult::Failed: break;
    }
    Q_EMIT errorOccurred(tr("Could not open “%1” in another app.").arg(name));
    return false;
}

QString Workspace::attachmentPathOf(const QString &target, const QString &fromNote) const
{
    QString path = resolveLink(target, fromNote);
    if (!path.isEmpty())
        return path;
    // As the editor's embeds: a path with folders as written, a bare name in the attachments folder.
    const QString decoded = QUrl::fromPercentEncoding(target.toUtf8());
    if (decoded.contains(u'/'))
        return paths::normalize(decoded);
    QString folder = m_vault ? paths::normalize(m_vault->config().attachmentsFolder) : QString();
    if (folder.isEmpty())
        folder = u"assets"_s;
    return paths::join(folder, decoded);
}

QVariantMap Workspace::addDrawingOnPdfPage(const QString &rawPdfPath, const QVariantMap &prepared,
                                           const QString &rawFromNote, int fromLine)
{
    if (!m_vault)
        return {};
    const QString pdfPath = paths::normalize(rawPdfPath);
    const QByteArray svg = prepared.value(u"svg"_s).toByteArray();
    if (!prepared.value(u"error"_s).toString().isEmpty() || svg.isEmpty() || pdfPath.isEmpty()) {
        Q_EMIT errorOccurred(tr("The drawing could not be made."));
        return {};
    }
    const QString drawing = saveDrawingOfPage(*this, pdfPath, prepared, svg);
    if (drawing.isEmpty())
        return {}; // (saveAttachment() said why)
    const QString fromNote = paths::normalize(rawFromNote);
    const auto embedsIt = [this, &pdfPath, &fromNote](QStringView t) {
        return attachmentPathOf(t.toString(), fromNote) == pdfPath;
    };
    return embedNewDrawing(drawing, fromNote, fromLine, embedsIt, false);
}

QVariantMap Workspace::embedNewDrawing(const QString &drawing, const QString &note, int line,
                                       const std::function<bool(QStringView)> &embedsIt, bool before)
{
    if (!note.isEmpty() && paths::isMarkdown(note) && m_vault->exists(note)) {
        QString target = linkTarget(drawing, note);
        if (target.isEmpty())
            target = paths::basename(drawing);
        const QString body = u"![["_s + target + u"]]"_s;
        // The note may change meanwhile (sync, an editor in the side panel): compare and swap.
        for (int attempt = 0; attempt < 3; ++attempt) {
            bool ok = false;
            const QString content = m_vault->readText(note, &ok);
            if (!ok)
                break;
            const notebook::EmbedInsertion insertion =
                    before ? notebook::insertBlockBeforeEmbed(content, line, embedsIt, body)
                           : notebook::insertBlockAfterEmbed(content, line, embedsIt, body);
            const WriteResult written = writeIfUnchanged(note, insertion.content, content);
            if (written == WriteResult::Written)
                return {{u"path"_s, drawing}, {u"note"_s, note}, {u"journal"_s, false}, {u"line"_s, insertion.line}};
            if (written == WriteResult::Failed)
                return {{u"path"_s, drawing}, {u"note"_s, QString()}, {u"journal"_s, false}};
        }
    }
    // Opened from the tree, the quick switcher, or the note went: today's journal.
    const QString journal = journalPath(now().date().toString(Qt::ISODate));
    QString target = linkTarget(drawing, journal);
    if (target.isEmpty())
        target = paths::basename(drawing);
    const QString written = captureToJournal(u"![["_s + target + u"]]"_s);
    return {{u"path"_s, drawing}, {u"note"_s, written}, {u"journal"_s, !written.isEmpty()}};
}

QString Workspace::noteOfDrawing(const QString &rawDrawingPath, const QString &rawFromNote) const
{
    const QString drawing = paths::normalize(rawDrawingPath);
    const QString from = paths::normalize(rawFromNote);
    if (drawing.isEmpty())
        return {};
    // The note it was opened from, read now (the index may not have seen a drawing just embedded).
    if (m_vault && !from.isEmpty() && paths::isMarkdown(from) && m_vault->exists(from)) {
        bool ok = false;
        const QString content = m_vault->readText(from, &ok);
        if (ok && content.contains(u"![")) {
            for (const auto scan = markdown::extractInline(content); const Link &link : scan.links) {
                if (attachmentPathOf(link.target, from) == drawing)
                    return from;
            }
        }
    }
    const QVariantList links = backlinks(drawing);
    return links.isEmpty() ? QString() : links.first().toMap().value(u"path"_s).toString();
}

QVariantMap Workspace::addDrawingBeside(const QString &rawDrawingPath, const QVariantMap &prepared,
                                        const QString &rawNote, bool before)
{
    if (!m_vault)
        return {};
    const QString current = paths::normalize(rawDrawingPath);
    const QString pdfPath = paths::normalize(prepared.value(u"path"_s).toString());
    const QByteArray svg = prepared.value(u"svg"_s).toByteArray();
    if (!prepared.value(u"error"_s).toString().isEmpty() || svg.isEmpty() || pdfPath.isEmpty() || current.isEmpty()) {
        Q_EMIT errorOccurred(tr("The drawing could not be made."));
        return {};
    }
    const QString drawing = saveDrawingOfPage(*this, pdfPath, prepared, svg);
    if (drawing.isEmpty())
        return {}; // (saveAttachment() said why)
    const QString note = paths::normalize(rawNote);
    // Near the line that links to the current drawing (the index's), when the note is indexed.
    const QVariantList links = backlinks(current);
    const auto linking = std::ranges::find_if(
            links, [&note](const QVariant &link) { return link.toMap().value(u"path"_s).toString() == note; });
    const int line = linking == links.cend() ? -1 : linking->toMap().value(u"line"_s).toInt();
    const auto embedsIt = [this, &current, &note](QStringView t) {
        return attachmentPathOf(t.toString(), note) == current;
    };
    return embedNewDrawing(drawing, note, line, embedsIt, before);
}

QVariantList Workspace::drawingsOnPdfPage(const QString &rawPdfPath, int page, const QString &rawNote) const
{
    QVariantList out;
    if (!m_vault || page < 1)
        return out;
    const QString pdfPath = paths::normalize(rawPdfPath);
    const QString note = paths::normalize(rawNote);
    if (pdfPath.isEmpty() || note.isEmpty() || !m_vault->exists(note))
        return out;
    bool ok = false;
    const QString content = m_vault->readText(note, &ok);
    if (!ok || !content.contains(u"!["))
        return out;
    // At most this many drawings are read for one page (a note may embed any number).
    constexpr qsizetype MaxRead = 50;
    QStringList seen;
    for (const auto scan = markdown::extractInline(content); const Link &link : scan.links) {
        if (seen.size() >= MaxRead)
            break;
        const bool embed = link.kind == LinkKind::Embed
                           || (link.kind == LinkKind::Markdown && link.from >= 0 && link.from < content.size()
                               && content.at(link.from) == u'!');
        if (!embed || !link.target.endsWith(u".svg"_s, Qt::CaseInsensitive))
            continue;
        // (The note's link may name a file outside the notebook: never read.)
        const QString path = attachmentPathOf(link.target, note);
        if (path.isEmpty() || leavesNotebook(path) || seen.contains(path))
            continue;
        seen.append(path);
        const std::optional<drawing::Drawing> d = drawing::readDrawing(readAttachment(path));
        const std::optional<drawing::BackdropSource> source = d ? drawing::backdropSource(*d) : std::nullopt;
        if (source && source->page == page && paths::normalize(source->path) == pdfPath)
            out.append(
                    QVariantMap{{u"path"_s, path}, {u"name"_s, QFileInfo(paths::basename(path)).completeBaseName()}});
    }
    return out;
}

QString Workspace::annotatePdf(const QString &path, int page, const QVariantList &areas, const QString &kind,
                               const QString &text)
{
    pdfoutline::NewAnnotation a;
    a.kind = kind == u"note" ? pdfoutline::NewAnnotation::Kind::Note : pdfoutline::NewAnnotation::Kind::Highlight;
    a.page = page;
    a.text = text;
    a.when = QDateTime::currentDateTime();
    for (const QVariant &v : areas) {
        const QVariantMap m = v.toMap();
        const QRectF r(m.value(u"x"_s).toDouble(), m.value(u"y"_s).toDouble(), m.value(u"width"_s).toDouble(),
                       m.value(u"height"_s).toDouble());
        if (r.isValid() || a.kind == pdfoutline::NewAnnotation::Kind::Note)
            a.areas.append(r);
    }
    if (!m_vault || (kind != u"highlight" && kind != u"note") || a.areas.isEmpty())
        return tr("Nothing to mark here.");
    bool ok = false;
    const QByteArray pdf = m_vault->readBinary(paths::normalize(path), &ok);
    if (!ok)
        return tr("The PDF could not be read.");
    QString why;
    const std::optional<QByteArray> written = pdfoutline::addAnnotations(pdf, {a}, &why);
    if (!written)
        return why == u"encrypted" ? tr("Annotations cannot be added to an encrypted PDF.")
               : why == u"page"    ? tr("The PDF has no such page.")
                                   : tr("This PDF cannot be annotated.");
    return writeAttachment(path, *written) ? QString() : tr("The PDF could not be saved.");
}

QString Workspace::addPdfNote(const QString &path, int page, qreal x, qreal y, const QString &text)
{
    return annotatePdf(path, page, {QVariantMap{{u"x"_s, x}, {u"y"_s, y}, {u"width"_s, 0}, {u"height"_s, 0}}}, u"note"_s,
                       text);
}

QVariantMap Workspace::pdfAnnotationAt(const QString &path, int page, qreal x, qreal y) const
{
    if (!m_vault)
        return {};
    bool ok = false;
    const QByteArray pdf = m_vault->readBinary(paths::normalize(path), &ok);
    QVariantMap found;
    for (const pdfoutline::Annotation &a : ok ? pdfoutline::readAnnotations(pdf) : QList<pdfoutline::Annotation>()) {
        if (a.page != page || a.kind == u"Link" || !a.area.adjusted(-0.005, -0.005, 0.005, 0.005).contains(QPointF(x, y)))
            continue;
        const QString kind = a.kind == u"Text" ? u"note"_s : a.kind.toLower();
        found = {{u"index"_s, a.index}, {u"kind"_s, kind}, {u"text"_s, a.text}};
    }
    return found;
}

/// `changes` made to the PDF at `path` (pdfoutline::changeAnnotations), "" or why in words.
QString Workspace::changePdfAnnotations(const QString &path, const QList<pdfoutline::AnnotationChange> &changes)
{
    bool ok = false;
    const QByteArray pdf = m_vault ? m_vault->readBinary(paths::normalize(path), &ok) : QByteArray();
    if (!ok)
        return tr("The PDF could not be read.");
    QString why;
    const std::optional<QByteArray> written = pdfoutline::changeAnnotations(pdf, changes, &why);
    if (!written)
        return why == u"encrypted" ? tr("Annotations cannot be added to an encrypted PDF.")
               : why == u"annotation" || why == u"page" ? tr("The PDF has no such annotation.")
                                                        : tr("This PDF cannot be annotated.");
    return writeAttachment(path, *written) ? QString() : tr("The PDF could not be saved.");
}

QString Workspace::removePdfAnnotation(const QString &path, int page, int index)
{
    return changePdfAnnotations(path, {{pdfoutline::AnnotationChange::Kind::Remove, page, index, {}}});
}

QString Workspace::setPdfAnnotationText(const QString &path, int page, int index, const QString &text)
{
    return changePdfAnnotations(path, {{pdfoutline::AnnotationChange::Kind::SetText, page, index, text}});
}

QString Workspace::makePdfSearchable(const QString &path)
{
    const QString file = paths::normalize(path);
    QList<std::pair<int, attachments::Page>> pages;
    for (int n = 1; m_attachments && n <= 10'000; ++n) {
        const std::optional<attachments::Page> page = m_attachments->page(file, n);
        if (!page)
            break;
        pages.append({n, *page});
    }
    const QList<pdfoutline::PageText> layer = pdfview::textLayerOf(pages);
    if (layer.isEmpty())
        return tr("No recognized text yet: with text recognition on (Settings → Search), Brulion reads "
                  "the scan's pages first.");
    bool ok = false;
    const QByteArray pdf = m_vault ? m_vault->readBinary(file, &ok) : QByteArray();
    if (!ok)
        return tr("The PDF could not be read.");
    QString why;
    const std::optional<QByteArray> written = pdfoutline::addTextLayer(pdf, layer, &why);
    if (!written)
        return why == u"encrypted" ? tr("Annotations cannot be added to an encrypted PDF.")
                                   : tr("This PDF cannot be annotated.");
    return writeAttachment(file, *written) ? QString() : tr("The PDF could not be saved.");
}

} // namespace brulion::shell
