#include "pdfviewmodel.h"

#include "clipboard.h"
#include "pdfrenderpool.h"

#include "pdfpages.h"
#include "pdfsearch.h"
#include "pdftext.h"

#include <QCoreApplication>
#include <QElapsedTimer>
#include <QFileInfo>
#include <QPointer>
#include <QScopedValueRollback>

#include <algorithm>
#include <cmath>
#include <limits>
#include <mutex>
#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::pdfview {

namespace {

/// `task` back on the GUI thread (it checks there that the model has not gone: a QPointer).
void post(std::function<void()> task)
{
    if (QCoreApplication *app = QCoreApplication::instance())
        QMetaObject::invokeMethod(app, std::move(task), Qt::QueuedConnection);
}

QString number(qreal value)
{
    return QString::number(value, 'f', 2);
}

constexpr qreal NaN = std::numeric_limits<qreal>::quiet_NaN();

/// PdfViewModel::setOcrLookup()'s function (shared: a search job keeps the one it started with).
std::mutex &ocrLookupLock()
{
    static std::mutex lock;
    return lock;
}

std::shared_ptr<const PdfViewModel::OcrLookup> &ocrLookupSlot()
{
    static std::shared_ptr<const PdfViewModel::OcrLookup> slot;
    return slot;
}

std::shared_ptr<const PdfViewModel::OcrLookup> currentOcrLookup()
{
    const std::lock_guard lock(ocrLookupLock());
    return ocrLookupSlot();
}

int lettersIn(QStringView text)
{
    int n = 0;
    for (const QChar c : text) {
        if (c.isLetterOrNumber())
            ++n;
    }
    return n;
}

/// What a job on the pool reads: the file at its version, with the viewer's password ("" none).
struct Source {
    QString file;
    QString version;
    QString password;

    PdfReaderPool::Lease acquire(platform::PdfInfo *info = nullptr) const
    {
        return PdfReaderPool::instance().acquire(file, version, info, password);
    }
};

/// A rectangle in points as fractions of a page of `points`.
QRectF fractionOf(const QRectF &r, QSizeF points)
{
    return QRectF(r.x() / points.width(), r.y() / points.height(), r.width() / points.width(),
                  r.height() / points.height());
}

/// A rectangle for QML: {x, y, width, height, box (the same as a rect)}.
QVariantMap rectEntry(const QRectF &r)
{
    return {{u"x"_s, r.x()}, {u"y"_s, r.y()}, {u"width"_s, r.width()}, {u"height"_s, r.height()}, {u"box"_s, r}};
}

} // namespace

// ---- PdfVisiblePages -----------------------------------------------------------------------

PdfVisiblePages::PdfVisiblePages(PdfViewModel *model) : QAbstractListModel(model), m_model(model) { }

int PdfVisiblePages::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() || m_first < 0 ? 0 : m_last - m_first + 1;
}

QVariant PdfVisiblePages::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() < 0 || index.row() >= rowCount())
        return {};
    const int i = m_first + index.row();
    switch (role) {
    case PageRole: return i + 1;
    case XRole: return m_model->rectOfIndex(i).x();
    case YRole: return m_model->rectOfIndex(i).y();
    case WidthRole: return m_model->rectOfIndex(i).width();
    case HeightRole: return m_model->rectOfIndex(i).height();
    case BaseWidthRole: return std::ceil(m_model->baseSizeOfIndex(i).width());
    case BaseHeightRole: return std::ceil(m_model->baseSizeOfIndex(i).height());
    case FailedRole: return m_model->failedIndex(i);
    case DetailUrlRole: return m_model->detail(i + 1).value(u"url"_s).toUrl();
    case DetailBoxRole: return m_model->detail(i + 1).value(u"box"_s).toRectF();
    default: return {};
    }
}

QHash<int, QByteArray> PdfVisiblePages::roleNames() const
{
    static const QHash<int, QByteArray> names{{PageRole, "page"},
                                              {XRole, "pageX"},
                                              {YRole, "pageY"},
                                              {WidthRole, "pageWidth"},
                                              {HeightRole, "pageHeight"},
                                              {BaseWidthRole, "baseWidth"},
                                              {BaseHeightRole, "baseHeight"},
                                              {FailedRole, "failed"},
                                              {DetailUrlRole, "detailUrl"},
                                              {DetailBoxRole, "detailBox"}};
    return names;
}

void PdfVisiblePages::reset()
{
    setRange(-1, -1);
}

void PdfVisiblePages::setRange(int first, int last)
{
    if (first < 0 || last < first) {
        if (m_first >= 0) {
            beginRemoveRows({}, 0, m_last - m_first);
            m_first = m_last = -1;
            endRemoveRows();
        }
        return;
    }
    if (m_first < 0 || last < m_first || first > m_last) {
        // Disjoint (a jump): all rows anew.
        reset();
        beginInsertRows({}, 0, last - first);
        m_first = first;
        m_last = last;
        endInsertRows();
        return;
    }
    if (first > m_first) {
        beginRemoveRows({}, 0, first - m_first - 1);
        m_first = first;
        endRemoveRows();
    }
    if (last < m_last) {
        beginRemoveRows({}, last - m_first + 1, m_last - m_first);
        m_last = last;
        endRemoveRows();
    }
    if (first < m_first) {
        beginInsertRows({}, 0, m_first - first - 1);
        m_first = first;
        endInsertRows();
    }
    if (last > m_last) {
        beginInsertRows({}, m_last - m_first + 1, last - m_first);
        m_last = last;
        endInsertRows();
    }
}

void PdfVisiblePages::geometryChanged()
{
    // (The detail pictures too: a page's box was for the old geometry, none until the view settles.)
    if (m_first >= 0)
        Q_EMIT dataChanged(
                index(0), index(m_last - m_first),
                {XRole, YRole, WidthRole, HeightRole, BaseWidthRole, BaseHeightRole, DetailUrlRole, DetailBoxRole});
}

void PdfVisiblePages::detailsChanged()
{
    if (m_first >= 0)
        Q_EMIT dataChanged(index(0), index(m_last - m_first), {DetailUrlRole, DetailBoxRole});
}

void PdfVisiblePages::pageChanged(int i)
{
    if (m_first >= 0 && i >= m_first && i <= m_last)
        Q_EMIT dataChanged(index(i - m_first), index(i - m_first), {FailedRole});
}

// ---- PdfViewModel ---------------------------------------------------------------------------

struct PdfViewModel::SizeJob {
    Source source;
    int laid = 0;
    int generation = 0;
    std::shared_ptr<std::atomic_bool> cancel;
    QPointer<PdfViewModel> self;
};

PdfViewModel::PdfViewModel(QObject *parent) : QObject(parent), m_settleTimer(this), m_searchTimer(this)
{
    m_pages = new PdfVisiblePages(this);
    connect(this, &PdfViewModel::selectionChanged, this, &PdfViewModel::selectionPageRectChanged);
    connect(this, &PdfViewModel::layoutChanged, this, &PdfViewModel::selectionPageRectChanged);
    m_searchAvailable = platform::pdfTextAvailable();
    m_selectionAvailable = platform::pdfSelectionAvailable();
    m_passwordAvailable = platform::pdfPasswordAvailable();
    m_settleTimer.setSingleShot(true);
    m_settleTimer.setInterval(SettleMs);
    connect(&m_settleTimer, &QTimer::timeout, this, &PdfViewModel::settle);
    m_searchTimer.setSingleShot(true);
    m_searchTimer.setInterval(SearchDebounceMs);
    connect(&m_searchTimer, &QTimer::timeout, this, &PdfViewModel::startSearch);
    connect(&PdfReaderPool::instance(), &PdfReaderPool::pageFailed, this, &PdfViewModel::onPageFailed);
    m_layout.setGeometry(m_viewportWidth, m_margin, m_gap, m_maxFitWidth);
}

PdfViewModel::~PdfViewModel()
{
    if (m_openCancel)
        m_openCancel->store(true);
    if (m_searchCancel)
        m_searchCancel->store(true);
    m_latestSelectJob->store(-1);
    releasePassword();
}

QAbstractListModel *PdfViewModel::pages() const
{
    return m_pages;
}

void PdfViewModel::setFile(const QString &file)
{
    if (file == m_file)
        return;
    m_file = file;
    // Another file starts at its top, fitted, and never with the last one's password.
    m_password.clear();
    m_passwordRejected = false;
    releasePassword();
    m_keepPage = 0;
    m_keepScale = 0;
    m_keepFit = true;
    Q_EMIT sourceChanged();
    scheduleReload();
}

void PdfViewModel::setVersion(const QString &version)
{
    if (version == m_version)
        return;
    m_version = version;
    Q_EMIT sourceChanged();
    // The same file changed (sync, another program): opened again at the same page and zoom.
    keepPosition();
    scheduleReload();
}

void PdfViewModel::scheduleReload()
{
    // What the open running now finds is the last file's or version's: dropped from now on (it
    // would hold that file's password again).
    ++m_generation;
    if (m_reloadQueued)
        return;
    m_reloadQueued = true;
    // (One open for a file and a version set one after the other by QML's bindings.)
    QMetaObject::invokeMethod(
            this,
            [this] {
                m_reloadQueued = false;
                open();
            },
            Qt::QueuedConnection);
}

void PdfViewModel::keepPosition()
{
    if (m_status != Status::Ready || m_currentPage <= 0)
        return;
    const QRectF r = m_layout.rect(m_currentPage - 1);
    m_keepPage = m_currentPage;
    m_keepFraction = r.height() > 0 ? std::clamp((m_contentY - r.y()) / r.height(), 0.0, 1.0) : 0;
    m_keepScale = m_layout.scale();
    m_keepFit = m_fitWidth;
}

void PdfViewModel::reload()
{
    keepPosition();
    open();
}

void PdfViewModel::unlock(const QString &password)
{
    m_password = password;
    m_passwordRejected = false;
    open();
}

void PdfViewModel::setPasswordAvailable(bool available)
{
    if (available == m_passwordAvailable)
        return;
    m_passwordAvailable = available;
    Q_EMIT statusChanged();
}

void PdfViewModel::releasePassword()
{
    if (m_heldPasswordFile.isEmpty())
        return;
    PdfReaderPool::instance().releasePassword(m_heldPasswordFile);
    m_heldPasswordFile.clear();
}

void PdfViewModel::setStatus(Status status)
{
    m_status = status;
    Q_EMIT statusChanged();
}

void PdfViewModel::fail(const QString &message, bool locked)
{
    m_error = message;
    m_locked = locked;
    m_layout.setPages({});
    m_totalPages = 0;
    m_pages->reset();
    setStatus(Status::Failed);
    Q_EMIT layoutChanged();
    updateCurrentPage();
}

void PdfViewModel::open()
{
    ++m_generation;
    m_pinnedPage = 0;
    if (m_openCancel)
        m_openCancel->store(true);
    m_openCancel = std::make_shared<std::atomic_bool>(false);
    cancelSearch();
    // The rows anew: their pictures (QML asks pageUrl() when a row comes), failed pages and
    // details are the last document's.
    m_pages->reset();
    m_failed.clear();
    m_error.clear();
    m_locked = false;
    clearSelection();
    m_links.clear();
    m_linksAsked.clear();
    ++m_linkRevision;
    Q_EMIT linksChanged();
    if (!m_outline.isEmpty()) {
        m_outline.clear();
        Q_EMIT outlineChanged();
    }
    if (m_file.isEmpty() || !platform::pdfAvailable()) {
        m_layout.setPages({});
        setStatus(m_file.isEmpty() ? Status::Loading : Status::Unsupported);
        Q_EMIT layoutChanged();
        return;
    }
    if (!QFileInfo(m_file).isFile()) {
        fail(tr("The file is no longer in the notebook."));
        return;
    }
    setStatus(Status::Loading);
    const int generation = m_generation;
    const Source source{m_file, m_version, m_password};
    const std::shared_ptr<std::atomic_bool> cancel = m_openCancel;
    const QPointer<PdfViewModel> self(this);
    PdfRenderPool::start(
            [=] {
                if (cancel->load())
                    return;
                platform::PdfInfo info;
                PdfReaderPool::Lease lease = source.acquire(&info);
                if (!lease) {
                    post([self, generation, info, password = source.password] {
                        if (self && generation == self->m_generation)
                            self->openFailed(info, password);
                    });
                    return;
                }
                const int count = lease->pageCount();
                const QSizeF first = lease->pageSize(1);
                post([self, generation, count, first, source] {
                    if (self && generation == self->m_generation)
                        self->opened(count, first, source.file, source.password);
                });
                // The real sizes, a chunk per task (pages drawn meanwhile go first: higher
                // priority). Qt PDF and poppler: microseconds a page; Android: ~1 ms.
                lease = {};
                const SizeJob job{.source = source,
                                  .laid = std::min(count, MaxViewerPages),
                                  .generation = generation,
                                  .cancel = cancel,
                                  .self = self};
                readSizes(std::make_shared<SizeJob>(job), 2);
            },
            PdfRenderPool::Sizes);
}

void PdfViewModel::openFailed(const platform::PdfInfo &info, const QString &password)
{
    const bool locked = info.locked;
    const bool empty = info.pages == 0 || info.error.contains(u"no pages"_s);
    // A wrong password is never kept.
    m_passwordRejected = locked && !password.isEmpty();
    if (locked) {
        m_password.clear();
        releasePassword();
    }
    fail(locked && m_passwordAvailable ? tr("This PDF is protected with a password.")
         : locked                      ? tr("This PDF is protected with a password: Brulion cannot open it.")
         : empty                       ? tr("This PDF has no pages.")
                                       : tr("This PDF cannot be read."),
         locked);
}

void PdfViewModel::opened(int count, QSizeF first, const QString &file, const QString &password)
{
    if (count <= 0) {
        fail(tr("This PDF has no pages."));
        return;
    }
    m_passwordRejected = false;
    if (!password.isEmpty() && m_heldPasswordFile != file) {
        // The image provider draws its pages with it from now on (memory only).
        releasePassword();
        PdfReaderPool::instance().holdPassword(file, password);
        m_heldPasswordFile = file;
    }
    m_totalPages = count;
    m_layout.setPages(QList<QSizeF>(std::min(count, MaxViewerPages), first));
    // Fitted, or the zoom kept across a reload.
    m_fitWidth = m_keepFit || !(m_keepScale > 0);
    if (!m_fitWidth)
        m_layout.setScale(m_keepScale);
    setStatus(Status::Ready);
    applyGeometry();
    const QPointF at = m_keepPage > 0 ? positionForPage(m_keepPage, m_keepFraction) : QPointF();
    m_contentX = at.x();
    m_contentY = at.y();
    if (m_keepPage > 0)
        pinPage(m_keepPage);
    updateVisible();
    updateCurrentPage();
    Q_EMIT moveViewport(at.x(), at.y());
    if (!m_searchText.trimmed().isEmpty())
        startSearch();
    loadOutline();
}

void PdfViewModel::readSizes(const std::shared_ptr<SizeJob> &job, int from)
{
    if (job->cancel->load() || from > job->laid)
        return;
    QList<QSizeF> sizes;
    const int to = std::min(job->laid, from + SizeChunk - 1);
    {
        const PdfReaderPool::Lease reader = job->source.acquire();
        if (!reader)
            return;
        sizes.reserve(to - from + 1);
        for (int page = from; page <= to && !job->cancel->load(); ++page)
            sizes.append(reader->pageSize(page));
    }
    post([self = job->self, generation = job->generation, from, sizes] {
        if (self)
            self->sizesArrived(generation, from, sizes);
    });
    if (to < job->laid)
        PdfRenderPool::start([job, to] { readSizes(job, to + 1); }, PdfRenderPool::Sizes);
}

void PdfViewModel::sizesArrived(int generation, int from, const QList<QSizeF> &sizes)
{
    if (generation != m_generation || m_status != Status::Ready)
        return;
    // The current position anchored: a uniform PDF never moves, a mixed one keeps its page.
    const PdfPageLayout::Anchor anchor = m_layout.anchorAt(QPointF(m_contentX + m_viewportWidth / 2, m_contentY));
    const qreal before = m_layout.scale();
    if (!m_layout.setPageSizes(from - 1, sizes))
        return;
    if (m_fitWidth)
        m_layout.setScale(m_layout.fitWidthScale());
    // (The view following this move is no scroll away from a page jumped to.)
    const QScopedValueRollback relayout(m_relayout, true);
    const QPointF point = m_layout.pointOf(anchor);
    QPointF at = clampedPosition(QPointF(point.x() - m_viewportWidth / 2, point.y()));
    if (m_pinnedPage > 0) {
        // A page jumped to before the real sizes arrived (a PDF of mixed pages opened at a page)
        // stays where the jump puts it now, and stays current: the earlier sizes were guesses.
        at = positionForPage(m_pinnedPage, 0);
        m_pinnedY = at.y();
    }
    Q_EMIT layoutChanged();
    m_pages->geometryChanged();
    if (std::abs(at.x() - m_contentX) > 0.5 || std::abs(at.y() - m_contentY) > 0.5) {
        m_contentX = at.x();
        m_contentY = at.y();
        Q_EMIT moveViewport(at.x(), at.y());
    }
    updateVisible();
    updateCurrentPage();
    if (before != m_layout.scale())
        m_settleTimer.start();
}

void PdfViewModel::setViewportWidth(qreal width)
{
    if (qFuzzyCompare(width + 1, m_viewportWidth + 1))
        return;
    m_viewportWidth = std::max<qreal>(0, width);
    Q_EMIT geometryInputChanged();
    applyGeometry();
}

void PdfViewModel::setViewportHeight(qreal height)
{
    if (qFuzzyCompare(height + 1, m_viewportHeight + 1))
        return;
    m_viewportHeight = std::max<qreal>(0, height);
    Q_EMIT geometryInputChanged();
    updateVisible();
    updateCurrentPage();
    m_pages->geometryChanged(); // (the base pictures' cap follows the viewport)
}

void PdfViewModel::setDevicePixelRatio(qreal ratio)
{
    if (!(ratio > 0) || qFuzzyCompare(ratio, m_dpr))
        return;
    m_dpr = ratio;
    Q_EMIT geometryInputChanged();
    m_pages->geometryChanged();
}

void PdfViewModel::setMargin(qreal margin)
{
    if (qFuzzyCompare(margin + 1, m_margin + 1))
        return;
    m_margin = margin;
    Q_EMIT geometryInputChanged();
    applyGeometry();
}

void PdfViewModel::setGap(qreal gap)
{
    if (qFuzzyCompare(gap + 1, m_gap + 1))
        return;
    m_gap = gap;
    Q_EMIT geometryInputChanged();
    applyGeometry();
}

void PdfViewModel::setMaxFitWidth(qreal width)
{
    if (qFuzzyCompare(width + 1, m_maxFitWidth + 1))
        return;
    m_maxFitWidth = width;
    Q_EMIT geometryInputChanged();
    applyGeometry();
}

void PdfViewModel::applyGeometry()
{
    const PdfPageLayout::Anchor anchor = m_layout.anchorAt(QPointF(m_contentX, m_contentY));
    const QScopedValueRollback relayout(m_relayout, true);
    m_layout.setGeometry(m_viewportWidth, m_margin, m_gap, m_maxFitWidth);
    if (m_fitWidth)
        m_layout.setScale(m_layout.fitWidthScale());
    Q_EMIT layoutChanged();
    m_pages->geometryChanged();
    if (m_status == Status::Ready && anchor.index >= 0 && m_fitWidth) {
        // Fit width follows the view's width; the page at the top stays at the top, a page jumped
        // to where the jump puts it now.
        const QPointF point = m_pinnedPage > 0
                                      ? positionForPage(m_pinnedPage, 0)
                                      : m_layout.pointOf(PdfPageLayout::Anchor{anchor.index, 0, anchor.fy});
        const QPointF at = clampedPosition(QPointF(0, point.y()));
        if (m_pinnedPage > 0)
            m_pinnedY = at.y();
        if (std::abs(at.y() - m_contentY) > 0.5 || std::abs(at.x() - m_contentX) > 0.5) {
            m_contentX = at.x();
            m_contentY = at.y();
            Q_EMIT moveViewport(at.x(), at.y());
        }
    }
    updateVisible();
    updateCurrentPage();
}

int PdfViewModel::zoomPercent() const
{
    return int(std::lround(m_layout.scale() / PdfPageLayout::PointsToLogical * 100));
}

qreal PdfViewModel::contentWidth() const
{
    return m_layout.contentSize().width();
}

qreal PdfViewModel::contentHeight() const
{
    return m_layout.contentSize().height();
}

QSizeF PdfViewModel::baseSizeOfIndex(int index) const
{
    const QRectF r = m_layout.rect(index);
    if (r.isEmpty())
        return {};
    const qreal viewport = m_viewportWidth * m_viewportHeight;
    const qreal page = r.width() * r.height();
    // At most a screenful of pixels (the DPR cancels out: both sides are × dpr²).
    const qreal k = viewport > 0 ? std::min(1.0, std::sqrt(viewport / page)) : 1.0;
    return QSizeF(std::max(1.0, r.width() * k), std::max(1.0, r.height() * k));
}

QPointF PdfViewModel::clampedPosition(QPointF content) const
{
    const QSizeF size = m_layout.contentSize();
    const qreal maxX = std::max<qreal>(0, size.width() - m_viewportWidth);
    const qreal maxY = std::max<qreal>(0, size.height() - m_viewportHeight);
    return QPointF(std::clamp(content.x(), 0.0, maxX), std::clamp(content.y(), 0.0, maxY));
}

void PdfViewModel::setViewport(qreal contentX, qreal contentY)
{
    if (!std::isfinite(contentX) || !std::isfinite(contentY))
        return;
    m_contentX = contentX;
    m_contentY = contentY;
    if (m_pinnedPage > 0 && !m_relayout && std::abs(contentY - m_pinnedY) > 1)
        m_pinnedPage = 0; // scrolled away from the jump (not the view following a new layout)
    updateVisible();
    updateCurrentPage();
    m_settleTimer.start();
}

void PdfViewModel::pinPage(int page)
{
    m_pinnedPage = m_layout.count() > 0 ? std::clamp(page, 1, m_layout.count()) : 0;
    m_pinnedY = m_contentY;
    updateCurrentPage();
}

void PdfViewModel::updateVisible()
{
    if (m_status != Status::Ready || m_layout.count() == 0 || m_viewportHeight <= 0) {
        m_pages->reset();
        return;
    }
    const auto [first, last] = m_layout.range(m_contentY - m_viewportHeight / 2, m_contentY + m_viewportHeight * 1.5);
    m_pages->setRange(first, last);
    if (first >= 0)
        loadLinks(first + 1, last + 1);
}

void PdfViewModel::updateCurrentPage()
{
    // The page under 40 % of the view's height; scrolled to the end (the last pages may never get
    // that high), the last one in view.
    const qreal maxY = m_layout.contentSize().height() - m_viewportHeight;
    const bool atEnd = maxY > 0 && m_contentY >= maxY - 0.5;
    const qreal y = atEnd ? m_contentY + m_viewportHeight - 1 : m_contentY + 0.4 * m_viewportHeight;
    const int index = m_status == Status::Ready ? m_layout.indexAt(y) : -1;
    const int page = index >= 0 && m_pinnedPage > 0 ? m_pinnedPage : index + 1;
    if (page == m_currentPage)
        return;
    m_currentPage = page;
    Q_EMIT currentPageChanged();
}

void PdfViewModel::settle()
{
    m_settleTimer.stop();
    m_settledScale = m_layout.scale();
    m_settledRect = QRectF(m_contentX, m_contentY, m_viewportWidth, m_viewportHeight);
    ++m_detailRevision;
    Q_EMIT detailChanged();
    m_pages->detailsChanged();
}

QRectF PdfViewModel::pageRect(int page) const
{
    return m_layout.rect(page - 1);
}

int PdfViewModel::pageAt(qreal x, qreal y) const
{
    if (m_status != Status::Ready || !std::isfinite(x) || !std::isfinite(y))
        return 0;
    return m_layout.indexAt(QPointF(x, y)) + 1;
}

QPointF PdfViewModel::positionForPage(int page, qreal fraction) const
{
    const int index = std::clamp(page, 1, std::max(1, m_layout.count())) - 1;
    const QRectF r = m_layout.rect(index);
    if (r.isNull())
        return {};
    const qreal top = fraction > 0 ? r.y() + fraction * r.height() : r.y() - std::min(m_gap / 2, r.y());
    // Sideways only when the page is out of sight (two pages side by side, zoomed in).
    const qreal x = r.right() <= m_contentX || r.left() >= m_contentX + m_viewportWidth ? r.x() - m_margin : m_contentX;
    return clampedPosition(QPointF(x, top));
}

QPointF PdfViewModel::positionForTarget(int page, qreal top) const
{
    const QPointF at = positionForPage(page, 0);
    if (!(top >= 0) || !std::isfinite(top))
        return at;
    const QRectF r = m_layout.rect(std::clamp(page, 1, std::max(1, m_layout.count())) - 1);
    if (r.isNull())
        return {};
    return clampedPosition(QPointF(at.x(), r.y() + std::min<qreal>(top, 1) * r.height() - m_gap));
}

QPointF PdfViewModel::applyScale(qreal scale, QPointF viewportPoint, bool fit)
{
    if (m_layout.count() == 0) {
        m_fitWidth = fit;
        m_layout.setScale(fit ? m_layout.fitWidthScale() : scale);
        Q_EMIT layoutChanged();
        return {};
    }
    const QPointF contentPoint(m_contentX + viewportPoint.x(), m_contentY + viewportPoint.y());
    const PdfPageLayout::Anchor anchor = m_layout.anchorAt(contentPoint);
    m_fitWidth = fit;
    m_layout.setScale(fit ? m_layout.fitWidthScale() : scale);
    const QPointF point = m_layout.pointOf(anchor);
    const QPointF at = clampedPosition(point - viewportPoint);
    m_contentX = at.x();
    m_contentY = at.y();
    Q_EMIT layoutChanged();
    m_pages->geometryChanged();
    updateVisible();
    updateCurrentPage();
    m_settleTimer.start();
    return at;
}

QPointF PdfViewModel::zoomAround(qreal factor, QPointF viewportPoint)
{
    if (!(factor > 0) || !std::isfinite(factor))
        return QPointF(m_contentX, m_contentY);
    return applyScale(m_layout.scale() * factor, viewportPoint, false);
}

QPointF PdfViewModel::setScaleAround(qreal scale, QPointF viewportPoint)
{
    if (!(scale > 0) || !std::isfinite(scale))
        return QPointF(m_contentX, m_contentY);
    return applyScale(scale, viewportPoint, false);
}

QPointF PdfViewModel::fitToWidth(QPointF viewportPoint)
{
    return applyScale(m_layout.fitWidthScale(), viewportPoint, true);
}

QUrl PdfViewModel::pageUrl(int page) const
{
    const QRectF r = m_layout.rect(page - 1);
    if (r.isEmpty() || m_file.isEmpty())
        return {};
    return QUrl(u"image://pdfview/"_s + QString::fromLatin1(QUrl::toPercentEncoding(m_file)) + u"?page="_s
                        + QString::number(page) + u"&v="_s + QString::fromLatin1(QUrl::toPercentEncoding(m_version))
                        + u"&w="_s + number(r.width()) + u"&h="_s + number(r.height()),
                QUrl::StrictMode);
}

QVariantMap PdfViewModel::detail(int page) const
{
    const int index = page - 1;
    const QRectF r = m_layout.rect(index);
    if (r.isEmpty() || m_status != Status::Ready || std::abs(m_settledScale - m_layout.scale()) > 1e-9)
        return {};
    if (baseSizeOfIndex(index).width() >= 0.98 * r.width())
        return {}; // the base picture has the page's resolution
    const QRectF visible = m_settledRect.intersected(r);
    if (visible.isEmpty())
        return {};
    // The visible part and 64 logical pixels around it, snapped to 64 (small moves keep the tile).
    constexpr qreal Snap = 64;
    const qreal x0 = std::max(0.0, std::floor((visible.left() - r.x() - Snap) / Snap) * Snap);
    const qreal y0 = std::max(0.0, std::floor((visible.top() - r.y() - Snap) / Snap) * Snap);
    const qreal x1 = std::min(r.width(), std::ceil((visible.right() - r.x() + Snap) / Snap) * Snap);
    const qreal y1 = std::min(r.height(), std::ceil((visible.bottom() - r.y() + Snap) / Snap) * Snap);
    if (x1 <= x0 || y1 <= y0)
        return {};
    QUrl url = pageUrl(page);
    url.setQuery(url.query(QUrl::FullyEncoded) + u"&clip="_s + number(x0) + u',' + number(y0) + u',' + number(x1 - x0)
                         + u',' + number(y1 - y0),
                 QUrl::StrictMode);
    return {{u"url"_s, url},       {u"x"_s, x0},           {u"y"_s, y0},
            {u"width"_s, x1 - x0}, {u"height"_s, y1 - y0}, {u"box"_s, QRectF(x0, y0, x1 - x0, y1 - y0)}};
}

// ---- Search ---------------------------------------------------------------------------------

void PdfViewModel::setSearchAvailable(bool available)
{
    if (available == m_searchAvailable)
        return;
    m_searchAvailable = available;
    Q_EMIT searchAvailableChanged();
    if (!available)
        clearSearch();
}

void PdfViewModel::setOcrLookup(OcrLookup lookup)
{
    const std::lock_guard lock(ocrLookupLock());
    ocrLookupSlot() = lookup ? std::make_shared<const OcrLookup>(std::move(lookup)) : nullptr;
}

void PdfViewModel::setSearchText(const QString &text)
{
    if (text == m_searchText)
        return;
    m_searchText = text;
    if (!m_searchAvailable) {
        Q_EMIT searchChanged();
        return;
    }
    // The running search stops at once (its batches are dropped); the hits shown stay until the new
    // text's first ones, 250 ms later.
    cancelSearch();
    if (text.trimmed().isEmpty()) {
        startSearch();
        return;
    }
    m_searching = true;
    Q_EMIT searchChanged();
    m_searchTimer.start();
}

void PdfViewModel::clearSearch()
{
    m_searchTimer.stop();
    const bool changed = !m_searchText.isEmpty();
    m_searchText.clear();
    startSearch();
    if (changed)
        Q_EMIT searchChanged();
}

void PdfViewModel::cancelSearch()
{
    if (m_searchCancel)
        m_searchCancel->store(true);
    m_searchCancel.reset();
    ++m_searchJob;
    m_searching = false;
}

void PdfViewModel::startSearch()
{
    m_searchTimer.stop();
    cancelSearch();
    m_hits.clear();
    m_currentHit = -1;
    m_hitsCapped = false;
    m_textless = false;
    m_searchedPages = 0;
    ++m_hitRevision;
    const QString query = m_searchText.trimmed();
    m_searchedText = query;
    if (!m_searchAvailable || query.isEmpty() || m_status != Status::Ready || m_layout.count() == 0) {
        Q_EMIT searchChanged();
        return;
    }
    m_searching = true;
    const int job = m_searchJob;
    m_searchCancel = std::make_shared<std::atomic_bool>(false);
    const std::shared_ptr<std::atomic_bool> cancel = m_searchCancel;
    const QPointer<PdfViewModel> self(this);
    const Source source{m_file, m_version, m_password};
    const int count = m_layout.count();
    const int start = std::clamp(m_currentPage, 1, count);
    const std::shared_ptr<const OcrLookup> ocr = currentOcrLookup();
    Q_EMIT searchChanged();
    PdfRenderPool::start(
            [=] {
                if (cancel->load())
                    return;
                const auto send = [&](const QList<Hit> &hits, int searched, bool sawText, bool done, bool capped) {
                    post([self, job, hits, searched, sawText, done, capped] {
                        if (self)
                            self->searchBatch(job, hits, searched, sawText, done, capped);
                    });
                };
                PdfReaderPool::Lease lease = source.acquire();
                if (!lease) {
                    send({}, 0, false, true, false);
                    return;
                }
                QList<Hit> batch;
                int total = 0;
                int searched = 0;
                int sinceSent = 0;
                bool sawText = false;
                QElapsedTimer timer;
                timer.start();
                for (int k = 0; k < count; ++k) {
                    if (cancel->load())
                        return;
                    const int page = (start - 1 + k) % count + 1;
                    const QString own = lease->pageText(page);
                    if (!own.trimmed().isEmpty())
                        sawText = true;
                    const QSizeF points = lease->pageSize(page);
                    const bool sized = points.width() > 0 && points.height() > 0;
                    const int room = std::min(platform::MaxPdfHitsPerPage, MaxHits - total);
                    const QList<platform::PdfTextHit> found = lease->find(page, query, room);
                    for (const platform::PdfTextHit &h : found) {
                        Hit hit;
                        hit.page = page;
                        hit.start = h.start;
                        if (sized) {
                            for (const QRectF &r : h.rects)
                                hit.rects.append(fractionOf(r, points));
                        }
                        batch.append(std::move(hit));
                        ++total;
                    }
                    // A scan: the words OCR read there, placed by their boxes (already fractions).
                    if (found.isEmpty() && ocr && *ocr && lettersIn(own) < OcrMaxLetters) {
                        if (const std::optional<OcrText> read = (*ocr)(source.file, source.version, page)) {
                            if (!read->text.trimmed().isEmpty())
                                sawText = true;
                            for (const platform::PdfTextRange &range : platform::findPdfText(read->text, query, room)) {
                                Hit hit;
                                hit.page = page;
                                hit.start = int(range.start);
                                hit.rects = platform::pdfRangeRects(read->boxes, range);
                                batch.append(std::move(hit));
                                ++total;
                            }
                        }
                    }
                    ++searched;
                    ++sinceSent;
                    const bool capped = total >= MaxHits;
                    const bool done = capped || k == count - 1;
                    if (done || sinceSent >= 8 || timer.elapsed() >= 100) {
                        send(batch, searched, sawText, done, capped);
                        batch.clear();
                        sinceSent = 0;
                        timer.restart();
                    }
                    if (capped)
                        return;
                }
            },
            PdfRenderPool::Search);
}

void PdfViewModel::searchBatch(int job, const QList<Hit> &hits, int searched, bool sawText, bool done, bool capped)
{
    if (job != m_searchJob)
        return; // an older text's
    for (const Hit &hit : hits) {
        const auto at = std::ranges::upper_bound(m_hits, hit, [](const Hit &a, const Hit &b) {
            return std::pair(a.page, a.start) < std::pair(b.page, b.start);
        });
        m_hits.insert(at, hit);
    }
    m_searchedPages = searched;
    if (done) {
        m_searching = false;
        m_hitsCapped = capped;
        m_textless = !sawText && searched >= m_layout.count();
        m_searchCancel.reset();
    }
    const bool show = m_currentHit < 0 && !m_hits.isEmpty();
    if (show) {
        // The first hit at or after the page the search started from.
        const auto at =
                std::ranges::find_if(std::as_const(m_hits), [this](const Hit &h) { return h.page >= m_currentPage; });
        const Hit &chosen = at == m_hits.cend() ? m_hits.constFirst() : *at;
        m_currentHitPage = chosen.page;
        m_currentHitStart = chosen.start;
    }
    if (!m_hits.isEmpty()) {
        // The current hit kept (earlier pages' hits arrive after the search wrapped).
        const auto at = std::ranges::find_if(std::as_const(m_hits), [this](const Hit &h) {
            return h.page == m_currentHitPage && h.start == m_currentHitStart;
        });
        m_currentHit = at == m_hits.cend() ? 0 : int(at - m_hits.cbegin());
    }
    ++m_hitRevision;
    Q_EMIT searchChanged();
    if (show) {
        const QPointF at = positionForHit(m_currentHit);
        if (std::isfinite(at.x())) {
            m_contentX = at.x();
            m_contentY = at.y();
            updateVisible();
            updateCurrentPage();
            Q_EMIT moveViewport(at.x(), at.y());
        }
    }
}

QVariantList PdfViewModel::hitRects(int page) const
{
    QVariantList out;
    const auto onPage = std::ranges::lower_bound(m_hits, page, {}, &Hit::page); // (the hits are in page order)
    for (auto it = onPage; it != m_hits.cend() && it->page == page; ++it) {
        const bool current = int(it - m_hits.cbegin()) == m_currentHit;
        for (const QRectF &r : it->rects) {
            QVariantMap entry = rectEntry(r);
            entry.insert(u"current"_s, current);
            out.append(entry);
        }
    }
    return out;
}

QPointF PdfViewModel::positionForHit(int index) const
{
    if (index < 0 || index >= m_hits.size())
        return QPointF(NaN, NaN);
    const Hit &hit = m_hits.at(index);
    const QRectF page = m_layout.rect(hit.page - 1);
    if (page.isNull())
        return QPointF(NaN, NaN);
    QRectF bounds;
    for (const QRectF &r : hit.rects)
        bounds = bounds.united(QRectF(page.x() + r.x() * page.width(), page.y() + r.y() * page.height(),
                                      r.width() * page.width(), r.height() * page.height()));
    if (bounds.isNull())
        bounds = QRectF(page.x(), page.y(), page.width(), 1);
    const qreal x = m_layout.contentSize().width() > m_viewportWidth ? bounds.center().x() - m_viewportWidth / 2 : 0;
    return clampedPosition(QPointF(x, bounds.top() - m_viewportHeight * 0.3));
}

QPointF PdfViewModel::nextHit()
{
    if (m_hits.isEmpty())
        return QPointF(NaN, NaN);
    m_currentHit = (m_currentHit + 1) % int(m_hits.size());
    m_currentHitPage = m_hits.at(m_currentHit).page;
    m_currentHitStart = m_hits.at(m_currentHit).start;
    ++m_hitRevision;
    Q_EMIT searchChanged();
    return positionForHit(m_currentHit);
}

QPointF PdfViewModel::previousHit()
{
    if (m_hits.isEmpty())
        return QPointF(NaN, NaN);
    m_currentHit = m_currentHit <= 0 ? int(m_hits.size()) - 1 : m_currentHit - 1;
    m_currentHitPage = m_hits.at(m_currentHit).page;
    m_currentHitStart = m_hits.at(m_currentHit).start;
    ++m_hitRevision;
    Q_EMIT searchChanged();
    return positionForHit(m_currentHit);
}

// ---- Two pages side by side ------------------------------------------------------------------

void PdfViewModel::setTwoPages(bool on)
{
    applySpread(on, m_layout.coverAlone());
}

void PdfViewModel::setCoverAlone(bool on)
{
    applySpread(m_layout.twoPages(), on);
}

void PdfViewModel::applySpread(bool twoPages, bool coverAlone)
{
    if (twoPages == m_layout.twoPages() && coverAlone == m_layout.coverAlone())
        return;
    const int page = m_currentPage;
    m_layout.setSpread(twoPages, coverAlone);
    if (m_fitWidth)
        m_layout.setScale(m_layout.fitWidthScale());
    Q_EMIT spreadChanged();
    Q_EMIT layoutChanged();
    m_pages->geometryChanged();
    if (m_status == Status::Ready && page > 0) {
        // The current page stays in view and stays the current one.
        const QPointF at = positionForPage(page, 0);
        m_contentX = at.x();
        m_contentY = at.y();
        Q_EMIT moveViewport(at.x(), at.y());
        updateVisible();
        pinPage(page);
        m_settleTimer.start();
    } else {
        updateVisible();
        updateCurrentPage();
    }
}

// ---- Selection ----------------------------------------------------------------------------------

void PdfViewModel::setSelectionAvailable(bool available)
{
    if (available == m_selectionAvailable)
        return;
    m_selectionAvailable = available;
    Q_EMIT selectionAvailableChanged();
    if (!available)
        clearSelection();
}

void PdfViewModel::selectText(int page, QPointF from, QPointF to)
{
    if (!std::isfinite(from.x()) || !std::isfinite(from.y()) || !std::isfinite(to.x()) || !std::isfinite(to.y()))
        return;
    startSelection(page, [page, from, to](platform::PdfReader &reader, QSizeF points) {
        return reader.selectText(page, QPointF(from.x() * points.width(), from.y() * points.height()),
                                 QPointF(to.x() * points.width(), to.y() * points.height()));
    });
}

void PdfViewModel::selectWord(int page, QPointF at)
{
    if (!std::isfinite(at.x()) || !std::isfinite(at.y()))
        return;
    startSelection(page, [page, at](platform::PdfReader &reader, QSizeF points) {
        // The characters a few points around it, then the word of the page's text there.
        const QPointF p(at.x() * points.width(), at.y() * points.height());
        platform::PdfTextSelection near;
        for (const qreal d : {3.0, 8.0, 16.0}) {
            // (Two points in one character's two halves of a caret apart give nothing: wider.)
            near = reader.selectText(page, p - QPointF(d, 0), p + QPointF(d, 0));
            if (!near.isEmpty())
                break;
        }
        if (near.isEmpty())
            return near;
        const platform::PdfTextRange word =
                platform::pdfWordAt(reader.pageText(page), near.start + std::max(0, near.length - 1) / 2);
        if (word.length <= 0)
            return near;
        return reader.selectRange(page, int(word.start), int(word.length));
    });
}

void PdfViewModel::selectAll(int page)
{
    startSelection(page, [page](platform::PdfReader &reader, QSizeF) {
        return reader.selectRange(page, 0, int(reader.pageText(page).size()));
    });
}

void PdfViewModel::startSelection(int page,
                                  std::function<platform::PdfTextSelection(platform::PdfReader &, QSizeF)> pick)
{
    if (!m_selectionAvailable || m_status != Status::Ready || page < 1 || page > m_layout.count())
        return;
    const int job = ++m_selectJob;
    m_latestSelectJob->store(job);
    const std::shared_ptr<std::atomic_int> latest = m_latestSelectJob;
    const QPointer<PdfViewModel> self(this);
    const Source source{m_file, m_version, m_password};
    PdfRenderPool::start(
            [=] {
                // (A drag asks again with every move: only the newest is worth the work.)
                if (latest->load() != job)
                    return;
                QString text;
                QList<QRectF> rects;
                if (PdfReaderPool::Lease lease = source.acquire()) {
                    const QSizeF points = lease->pageSize(page);
                    if (points.width() > 0 && points.height() > 0) {
                        const platform::PdfTextSelection picked = pick(*lease.get(), points);
                        text = picked.isEmpty() ? QString() : picked.text;
                        for (const QRectF &r : picked.rects)
                            rects.append(fractionOf(r, points));
                    }
                }
                post([self, job, page, text, rects] {
                    if (self)
                        self->selectionArrived(job, page, text, rects);
                });
            },
            PdfRenderPool::Selection);
}

void PdfViewModel::selectionArrived(int job, int page, const QString &text, const QList<QRectF> &rects)
{
    if (job != m_selectJob)
        return; // an older request's, or cleared meanwhile
    m_selectedText = text;
    m_selectionPage = text.isEmpty() ? 0 : page;
    m_selectionRects = text.isEmpty() ? QList<QRectF>() : rects;
    ++m_selectionRevision;
    Q_EMIT selectionChanged();
}

void PdfViewModel::clearSelection()
{
    m_latestSelectJob->store(++m_selectJob);
    if (m_selectionPage == 0 && m_selectedText.isEmpty())
        return;
    m_selectedText.clear();
    m_selectionPage = 0;
    m_selectionRects.clear();
    ++m_selectionRevision;
    Q_EMIT selectionChanged();
}

int PdfViewModel::outlineIndexForPage(int page) const
{
    int best = -1;
    for (qsizetype i = 0; i < m_outline.size(); ++i) {
        const int at = m_outline.at(i).toMap().value(u"page"_s).toInt();
        if (at > 0 && at <= page)
            best = int(i);
    }
    return best;
}

QVariantList PdfViewModel::selectionRects(int page) const
{
    QVariantList out;
    if (page < 1 || page != m_selectionPage)
        return out;
    for (const QRectF &r : m_selectionRects)
        out.append(rectEntry(r));
    return out;
}

bool PdfViewModel::copySelection()
{
    if (m_selectedText.isEmpty())
        return false;
    platform::Clipboard *clipboard = platform::clipboard();
    if (!clipboard)
        return false;
    clipboard->setText(m_selectedText);
    return true;
}

// ---- Outline and links --------------------------------------------------------------------------

void PdfViewModel::loadOutline()
{
    const int generation = m_generation;
    const int laid = m_layout.count();
    const Source source{m_file, m_version, m_password};
    const std::shared_ptr<std::atomic_bool> cancel = m_openCancel;
    const QPointer<PdfViewModel> self(this);
    PdfRenderPool::start(
            [=] {
                if (cancel->load())
                    return;
                QList<platform::PdfOutlineItem> items;
                if (const PdfReaderPool::Lease lease = source.acquire())
                    items = lease->outline();
                if (items.isEmpty() || cancel->load())
                    return;
                QVariantList outline;
                outline.reserve(items.size());
                for (const platform::PdfOutlineItem &item : std::as_const(items)) {
                    // (A page beyond the pages laid out leads nowhere.)
                    const int page = item.page >= 1 && item.page <= laid ? item.page : 0;
                    outline.append(QVariantMap{{u"title"_s, item.title},
                                               {u"level"_s, item.level},
                                               {u"page"_s, page},
                                               {u"top"_s, page > 0 ? item.top : -1.0},
                                               {u"targetTop"_s, page > 0 ? item.top : -1.0}});
                }
                post([self, generation, outline] {
                    if (!self || generation != self->m_generation)
                        return;
                    self->m_outline = outline;
                    Q_EMIT self->outlineChanged();
                });
            },
            PdfRenderPool::Outline);
}

void PdfViewModel::loadLinks(int first, int last)
{
    if (m_status != Status::Ready)
        return;
    QList<int> wanted;
    for (int page = std::max(1, first); page <= std::min(last, m_layout.count()); ++page) {
        if (!m_linksAsked.contains(page))
            wanted.append(page);
    }
    if (wanted.isEmpty())
        return;
    // The pages far from the view forgotten (asked again when they come back).
    if (m_linksAsked.size() + wanted.size() > MaxLinkPages) {
        for (auto it = m_linksAsked.begin(); it != m_linksAsked.end();) {
            if (*it < first - 8 || *it > last + 8) {
                m_links.remove(*it);
                it = m_linksAsked.erase(it);
            } else {
                ++it;
            }
        }
    }
    for (const int page : std::as_const(wanted))
        m_linksAsked.insert(page);
    const int generation = m_generation;
    const int laid = m_layout.count();
    const Source source{m_file, m_version, m_password};
    const std::shared_ptr<std::atomic_bool> cancel = m_openCancel;
    const QPointer<PdfViewModel> self(this);
    PdfRenderPool::start(
            [=] {
                if (cancel->load())
                    return;
                const PdfReaderPool::Lease lease = source.acquire();
                if (!lease)
                    return;
                for (const int page : wanted) {
                    if (cancel->load())
                        return;
                    const QSizeF points = lease->pageSize(page);
                    if (!(points.width() > 0) || !(points.height() > 0))
                        continue;
                    QVariantList links;
                    const QList<platform::PdfLink> found = lease->links(page);
                    for (const platform::PdfLink &link : found) {
                        if (link.url.isEmpty() && (link.page < 1 || link.page > laid))
                            continue;
                        QVariantMap entry = rectEntry(fractionOf(link.rect, points));
                        entry.insert(u"url"_s, link.url);
                        entry.insert(u"page"_s, link.page);
                        entry.insert(u"top"_s, link.top);
                        entry.insert(u"targetTop"_s, link.top);
                        links.append(entry);
                    }
                    if (links.isEmpty())
                        continue;
                    post([self, generation, page, links] {
                        if (self)
                            self->linksArrived(generation, page, links);
                    });
                }
            },
            PdfRenderPool::Links);
}

void PdfViewModel::linksArrived(int generation, int page, const QVariantList &links)
{
    if (generation != m_generation || !m_linksAsked.contains(page))
        return;
    m_links.insert(page, links);
    ++m_linkRevision;
    Q_EMIT linksChanged();
}

QVariantList PdfViewModel::linkRects(int page) const
{
    return m_links.value(page);
}

void PdfViewModel::onPageFailed(const QString &file, const QString &version, int page)
{
    if (file != m_file || version != m_version || page < 1)
        return;
    m_failed.insert(page - 1);
    m_pages->pageChanged(page - 1);
}

} // namespace brulion::pdfview

// Its moc here, not in brulion_pdfview's one moc file, which the app's entry would link for any of the
// library's QObjects (docs/ATRAMENT.md, E1).
#include "moc_pdfviewmodel.cpp"
