// AtramentView's views other than the editor's (docs/ATRAMENT.md "The views in Atrament (M3)"),
// each a kind of kKinds: `view: "tasks"` — TasksView over the TaskListModel in `viewModel` —,
// `view: "search"` — SearchResultsView over the SearchResultModel —, `view: "agenda"` — AgendaView
// over the CalendarModel —, `view: "pages"` — PagesView over the PageListModel (All pages) —,
// `view: "tags"` — TagListView over the TagListModel —, `view: "graph"` — LinkGraphView over the
// GraphModel —, the model-less `"picture"` (PictureView: a picture attachment) —, `view: "pdfpages"` — PdfPagesView
// over the PDF viewer's PdfViewModel —, `view: "month"`, `"week"`, `"daypanel"` — MonthView, WeekView, DayPanelView
// over it —, `view: "codefile"` — CodeLinesView over Code mode's CodeFileDocument —, `view: "chat"` —
// ChatTranscriptView over the AI chat's ChatMessageModel —, `view: "extension"` — an extension's view,
// ExtensionPageView over the shell's ExtensionViewModel —, the model-less
// `"bottomnav"` (the phone's bottom navigation, its height told), `"statusbar"` (the status bar
// along wide windows' bottom), `"toasts"` (BToastHost's stack, its height told), `"pagetree"` (the
// sidebar's tree: PageTreeView over FolderTreeModel's rows),
// the model-less `"searchfield"`, `"settings"` (a group of setting rows, its height told) and `"diff"`
// (Code mode's diff rows); a view with a list footer (the chat's) has the `footer` item placed there;
// their look from `viewLook` and
// the item's colours, their rows' requests as `viewAction` (x, y in this item: the Atrament window's
// coordinates are the item's).
#include "atramentview.h"

#ifdef BRULION_HAS_ATRAMENT_VIEWS
#include "agendaview.h"
#include "bottomnav.h"
#include "calendarmodel.h"
#include "canvasboardview.h"
#include "canvaseditor.h"
#include "chatmodels.h"
#include "chattranscript.h"
#include "codefiledocument.h"
#include "codelinesview.h"
#include "dateshelper.h"
#include "daypanelview.h"
#include "diffview.h"
#include "drawingcanvas.h"
#include "drawingpaperview.h"
#include "graphmodel.h"
#include "graphview.h"
#include "mediascreenview.h"
#include "monthview.h"
#include "pagelistmodel.h"
#include "pagesview.h"
#include "pagetree.h"
#include "palette.h"
#include "pdfpagesview.h"
#include "pdfviewmodel.h"
#include "pictureview.h"
#include "searchfield.h"
#include "searchmodel.h"
#include "searchview.h"
#include "settingsview.h"
#include "statusbar.h"
#include "taglistmodel.h"
#include "tagsview.h"
#include "tasklistmodel.h"
#include "tasksview.h"
#include "toasts.h"
#include "uimodels.h"
#include "weekview.h"
#ifdef BRULION_HAS_EXTENSION_VIEWS_ATRAMENT
#include "extensionpageview.h"
#include "extensionviewmodel.h"
#endif

#include <QQmlContext>
#include <QQmlEngine>
#endif

#include <QDebug>

#include <algorithm>

using namespace Qt::StringLiterals;
namespace at = brulion::atrament;
namespace views = brulion::views::atr;

// A view other than the editor's as AtramentView drives it: its look, where its rows' parts are, its
// current row.
struct AtramentView::Views {
    virtual ~Views() = default;
    virtual at::AnyView view() const = 0;
    virtual void setLook(const QVariantMap &look) = 0;
    virtual std::optional<at::Rect> partBounds(int row, const QString &part) const = 0;
    virtual int currentRow() const = 0;
    virtual void setCurrentRow(int row) = 0;
    virtual void showRow(int row) = 0;
    virtual void setFooterHeight(float height) = 0;
    // The parts of its rows still QML the last frame laid out (the chat's work logs and drawings)
    // and their items' sizes told back; none for the other views.
    struct HostedPart {
        int row = -1;
        int number = 0;
        QString part;
        at::Rect bounds;
    };
    virtual std::vector<HostedPart> hostedParts() const = 0;
    virtual void setPartSize(int number, const QString &part, at::Size size) = 0;
    // A command of the view's own (none: ignored).
    virtual void command(const QString &, const QVariantMap &) { }
};

#ifdef BRULION_HAS_ATRAMENT_VIEWS
namespace {

// One of views/atrament's views: its entity, made over its model, its requests the item's
// viewAction; its look from the map, its parts by name, its current row.
template<class View>
struct EntityViews final : AtramentView::Views {
    at::App &app;
    at::Entity<View> entity;
    template<class Model>
    EntityViews(at::App &a, Model *model, QPointer<AtramentView> item)
        : app(a)
        , entity(a.newEntity<View>(model))
    {
        entity.update(app, [item](View &v, [[maybe_unused]] at::Context<View> &cx) {
            v.onAction = [item](const QString &action, const QVariantMap &args) {
                if (item)
                    Q_EMIT item->viewAction(action, args);
            };
            if constexpr (requires { v.onContentHeight; })
                v.onContentHeight = [item](float height) { AtramentView::tellContentHeight(item, height); };
            // (A view over the app's player: the media view's screen.)
            if constexpr (requires(at::Context<View> &c) { v.setMediaSource(nullptr, c); })
                if (item)
                    v.setMediaSource(item->mediaSource(), cx);
        });
    }
    at::AnyView view() const override { return at::AnyView{entity.id(), &at::renderView<View>}; }
    void setLook(const QVariantMap &map) override
    {
        const typename View::Look look = View::Look::fromMap(map);
        entity.update(app, [&look](View &v, at::Context<View> &cx) { v.setLook(look, cx); });
    }
    std::optional<at::Rect> partBounds(int row, const QString &part) const override
    {
        return entity.read(app).partBounds(row, View::partNamed(part));
    }
    int currentRow() const override { return entity.read(app).currentRow(); }
    void setCurrentRow(int row) override
    {
        entity.update(app, [row](View &v, at::Context<View> &cx) { v.revealRow(row, cx); });
    }
    void setFooterHeight([[maybe_unused]] float height) override
    {
        // (Only a view with a list footer keeps room for one: the chat's.)
        if constexpr (requires(View &v, at::Context<View> &cx) { v.setFooterHeight(height, cx); })
            entity.update(app, [height](View &v, at::Context<View> &cx) { v.setFooterHeight(height, cx); });
    }
    std::vector<HostedPart> hostedParts() const override
    {
        std::vector<HostedPart> out;
        if constexpr (requires(const View &v) { v.hostedParts(); })
            for (const auto &p : entity.read(app).hostedParts())
                out.push_back({p.row, p.number, p.part, p.bounds});
        return out;
    }
    void setPartSize([[maybe_unused]] int number, [[maybe_unused]] const QString &part,
                     [[maybe_unused]] at::Size size) override
    {
        if constexpr (requires(View &v, at::Context<View> &cx) { v.setPartSize(number, part, size, cx); })
            entity.update(app, [&](View &v, at::Context<View> &cx) { v.setPartSize(number, part, size, cx); });
    }
    void command(const QString &name, const QVariantMap &args) override
    {
        if constexpr (requires(View &v, at::Context<View> &cx) { v.command(name, args, cx); })
            entity.update(app, [&](View &v, at::Context<View> &cx) { v.command(name, args, cx); });
    }
    void showRow(int row) override
    {
        entity.update(app, [row](View &v, at::Context<View> &cx) {
            if constexpr (requires { v.showRow(row, cx); })
                v.showRow(row, cx);
            else
                v.revealRow(row, cx);
        });
    }
};

// The app's QML singleton `name` (null: none, or no engine).
QPointer<QObject> singleton(QQmlEngine *engine, const char *name)
{
    return engine ? engine->singletonInstance<QObject *>("Brulion", name) : nullptr;
}

// A date in words as the app's QML says it (its DatesHelper): `style` formatLong, formatHuman…
std::function<QString(const QString &)> dateWords(QQmlEngine *engine, QString (brulion::ui::DatesHelper::*style)(const QString &) const)
{
    QPointer<brulion::ui::DatesHelper> dates = qobject_cast<brulion::ui::DatesHelper *>(singleton(engine, "DatesHelper"));
    return [dates, style](const QString &date) { return dates ? (dates.data()->*style)(date) : date; };
}

// A daily note's day in short words (Workspace.journalDate, DatesHelper.formatShort; "": not one).
std::function<QString(const QString &)> journalDayWords(QQmlEngine *engine)
{
    const QPointer<QObject> workspace = singleton(engine, "Workspace");
    const auto shortDate = dateWords(engine, &brulion::ui::DatesHelper::formatShort);
    return [workspace, shortDate](const QString &path) {
        QString date;
        if (workspace)
            QMetaObject::invokeMethod(workspace.data(), "journalDate", Q_RETURN_ARG(QString, date), Q_ARG(QString, path));
        return date.isEmpty() ? date : shortDate(date);
    };
}

// What a view needs from the app beside its model (its hooks).
void configure(views::TasksView &, QQmlEngine *) { }
#ifdef BRULION_HAS_EXTENSION_VIEWS_ATRAMENT
void configure(brulion::extensionviews::atr::ExtensionPageView &v, QQmlEngine *engine)
{
    v.formatDate = dateWords(engine, &brulion::ui::DatesHelper::formatShort);
}
#endif
void configure(views::SearchResultsView &v, QQmlEngine *engine)
{
    v.formatDate = dateWords(engine, &brulion::ui::DatesHelper::formatLong);
}
void configure(views::PagesView &v, QQmlEngine *engine)
{
    v.formatDate = dateWords(engine, &brulion::ui::DatesHelper::formatLong);
}
void configure(views::TagListView &, QQmlEngine *) { }
void configure(views::LinkGraphView &, QQmlEngine *) { }
void configure(views::PdfPagesView &, QQmlEngine *) { }
void configure(views::MediaScreenView &, QQmlEngine *) { }
void configure(views::CanvasBoardView &, QQmlEngine *) { }
void configure(views::DrawingPaperView &, QQmlEngine *) { }
void configure(views::PictureView &, QQmlEngine *)
{
    AtramentView::provideDrawingPictures(); // (a drawing opened as a page: its preview)
}
void configure(views::MonthView &, QQmlEngine *) { }
void configure(views::SearchFieldView &, QQmlEngine *) { }
void configure(views::SettingsView &, QQmlEngine *) { }
void configure(views::DiffView &, QQmlEngine *) { }
void configure(views::CodeLinesView &, QQmlEngine *) { }
void configure(views::ChatTranscriptView &, QQmlEngine *) { }
void configure(views::BottomNavView &, QQmlEngine *) { }
void configure(views::StatusBarView &, QQmlEngine *) { }
void configure(views::ToastsView &, QQmlEngine *) { }
void configure(views::PageTreeView &v, QQmlEngine *engine)
{
    v.formatDate = dateWords(engine, &brulion::ui::DatesHelper::formatShort);
}
void configure(views::PaletteView &, QQmlEngine *) { }
void configure(views::DayPanelView &v, QQmlEngine *engine)
{
    v.formatHuman = dateWords(engine, &brulion::ui::DatesHelper::formatHuman);
    v.formatLong = dateWords(engine, &brulion::ui::DatesHelper::formatLong);
    v.journalDay = journalDayWords(engine);
}
void configure(views::WeekView &v, QQmlEngine *engine)
{
    // Now's line: DatesHelper.now() ("YYYY-MM-DD HH:mm", the app's --now too) in minutes.
    QPointer<brulion::ui::DatesHelper> dates = qobject_cast<brulion::ui::DatesHelper *>(singleton(engine, "DatesHelper"));
    v.nowMinutes = [dates] {
        const QTime t = dates ? QTime::fromString(dates->now().mid(11, 5), u"HH:mm"_s) : QTime();
        return t.isValid() ? t.hour() * 60 + t.minute() : -1;
    };
}
void configure(views::AgendaView &v, QQmlEngine *engine)
{
    v.formatHuman = dateWords(engine, &brulion::ui::DatesHelper::formatHuman);
    v.journalDay = journalDayWords(engine);
}

// A view's kind: its name (AtramentView.view) and how it is made over `viewModel` (null: the model
// is not its kind's).
using Maker = std::shared_ptr<AtramentView::Views> (*)(at::App &, QObject *, QPointer<AtramentView>, QQmlEngine *);
// The view over `model` (null for a model-less kind) with the app's hooks.
template<class View, class Model>
std::shared_ptr<AtramentView::Views> made(at::App &app, Model *model, QPointer<AtramentView> item, QQmlEngine *engine)
{
    auto views = std::make_shared<EntityViews<View>>(app, model, item);
    views->entity.update(app, [engine](View &v, at::Context<View> &) { configure(v, engine); });
    return views;
}
template<class View, class Model>
std::shared_ptr<AtramentView::Views> make(at::App &app, QObject *model, QPointer<AtramentView> item, QQmlEngine *engine)
{
    auto *m = qobject_cast<Model *>(model);
    return m ? made<View>(app, m, item, engine) : nullptr;
}
// A view with no model of its own (the search field: its look's map is all it is given).
template<class View>
std::shared_ptr<AtramentView::Views> makeAlone(at::App &app, QObject *, QPointer<AtramentView> item, QQmlEngine *engine)
{
    return made<View>(app, static_cast<QObject *>(nullptr), item, engine);
}
struct Kind {
    QStringView name;
    Maker make;
};
const Kind kKinds[] = {
        {u"tasks", &make<views::TasksView, brulion::planning::TaskListModel>},
        {u"search", &make<views::SearchResultsView, brulion::content::SearchResultModel>},
        {u"pages", &make<views::PagesView, brulion::content::PageListModel>},
        {u"tags", &make<views::TagListView, brulion::content::TagListModel>},
        {u"graph", &make<views::LinkGraphView, brulion::planning::GraphModel>},
        {u"picture", &makeAlone<views::PictureView>},
        {u"pdfpages", &make<views::PdfPagesView, brulion::pdfview::PdfViewModel>},
        {u"mediascreen", &makeAlone<views::MediaScreenView>},
        {u"canvasboard", &make<views::CanvasBoardView, brulion::canvasview::CanvasEditor>},
        {u"drawingpaper", &make<views::DrawingPaperView, brulion::drawingview::DrawingCanvas>},
        {u"searchfield", &makeAlone<views::SearchFieldView>},
        {u"settings", &makeAlone<views::SettingsView>},
        {u"bottomnav", &makeAlone<views::BottomNavView>},
        {u"statusbar", &makeAlone<views::StatusBarView>},
        {u"toasts", &makeAlone<views::ToastsView>},
        {u"pagetree", &make<views::PageTreeView, QAbstractItemModel>},
        {u"palette", &make<views::PaletteView, brulion::ui::PaletteFilter>},
        {u"diff", &makeAlone<views::DiffView>},
        {u"agenda", &make<views::AgendaView, brulion::planning::CalendarModel>},
        {u"month", &make<views::MonthView, brulion::planning::CalendarModel>},
        {u"week", &make<views::WeekView, brulion::planning::CalendarModel>},
        {u"daypanel", &make<views::DayPanelView, brulion::planning::CalendarModel>},
        {u"codefile", &make<views::CodeLinesView, brulion::codefiles::CodeFileDocument>},
        {u"chat", &make<views::ChatTranscriptView, brulion::content::ChatMessageModel>},
#ifdef BRULION_HAS_EXTENSION_VIEWS_ATRAMENT
        {u"extension", &make<brulion::extensionviews::atr::ExtensionPageView, brulion::shell::ExtensionViewModel>},
#endif
};

const Kind *kindNamed(const QString &name)
{
    const auto it = std::find_if(std::begin(kKinds), std::end(kKinds), [&name](const Kind &k) { return k.name == name; });
    return it != std::end(kKinds) ? it : nullptr;
}

} // namespace
#endif

void AtramentView::setViewModel(QObject *model)
{
    if (setBeforeView(m_viewModel, model, "the view's model"))
        Q_EMIT viewModelChanged();
}

void AtramentView::setViewLook(const QVariantMap &look)
{
    m_viewLook = look;
    Q_EMIT viewLookChanged();
    applyViewLook();
}

// The views of attachView() other than the gallery and the editor's; false: not one of them.
bool AtramentView::attachOtherView()
{
#ifdef BRULION_HAS_ATRAMENT_VIEWS
    const Kind *kind = kindNamed(m_view);
    if (!kind)
        return false;
    m_views = kind->make(atramentApp(), m_viewModel.data(), this, qmlEngine(this));
    if (!m_views) {
        if (m_viewModel)
            qWarning() << "AtramentView: the" << m_view << "view needs its model as viewModel";
        return true; // (attached once the model is set)
    }
    applyViewLook();
    tellViewFooterHeight();
    attach(atramentApp(), m_views->view());
    m_attached = true;
    return true;
#else
    return false;
#endif
}

void AtramentView::applyViewLook()
{
    if (!m_views)
        return;
    QVariantMap look = m_viewLook;
    if (!look.contains(u"text"_s))
        look.insert({{u"text"_s, m_textColor}, {u"muted"_s, m_mutedColor}, {u"link"_s, m_linkColor}});
    m_views->setLook(look);
}

void AtramentView::tellViewFooterHeight()
{
    if (m_views)
        m_views->setFooterHeight(m_footer ? float(m_footer->height()) : 0.0f);
}

// A view's parts still QML (`delegate`'s items, its required properties `row`, `number`, `part`):
// one item a part painted, kept by number and part, put on its box after each frame, its size told
// back as it changes; hidden while not painted, gone after kPartFrames frames without.
void AtramentView::placeViewParts()
{
    if (!m_views || !m_delegate)
        return;
    constexpr std::uint64_t kPartFrames = 120;
    ++m_viewFrame;
    for (const Views::HostedPart &p : m_views->hostedParts()) {
        ViewPart &slot = m_viewParts[{p.number, p.part}];
        if (!slot.item)
            slot.item = makeViewPart(p.row, p.number, p.part);
        if (!slot.item)
            continue;
        slot.frame = m_viewFrame;
        slot.item->setProperty("row", p.row);
        slot.item->setPosition(QPointF(p.bounds.left(), p.bounds.top()));
        slot.item->setWidth(p.bounds.width());
        slot.item->setVisible(true);
    }
    for (auto it = m_viewParts.begin(); it != m_viewParts.end();) {
        QQuickItem *item = it->second.item.data();
        if (item && it->second.frame != m_viewFrame)
            item->setVisible(false);
        if (m_viewFrame - it->second.frame <= kPartFrames) {
            ++it;
            continue;
        }
        if (item)
            item->deleteLater(); // (QML may still reach it this turn)
        it = m_viewParts.erase(it);
    }
}

QQuickItem *AtramentView::makeViewPart(int row, int number, const QString &part)
{
    QQmlContext *context = m_delegate->creationContext() ? m_delegate->creationContext() : qmlContext(this);
    QObject *object = m_delegate->createWithInitialProperties(
            {{u"row"_s, row}, {u"number"_s, number}, {u"part"_s, part}}, context);
    auto *item = qobject_cast<QQuickItem *>(object);
    if (!item) {
        delete object;
        qWarning() << "AtramentView: the view's delegate made no item for its part" << part;
        return nullptr;
    }
    item->setParent(this);
    item->setParentItem(this);
    const auto tell = [this, item, number, part] {
        if (m_views)
            m_views->setPartSize(number, part, at::Size{float(item->implicitWidth()), float(item->implicitHeight())});
    };
    connect(item, &QQuickItem::implicitWidthChanged, this, tell);
    connect(item, &QQuickItem::implicitHeightChanged, this, tell);
    tell();
    return item;
}

void AtramentView::placeViewFooter()
{
    if (!m_views || !m_footer)
        return;
    const std::optional<at::Rect> b = m_views->partBounds(-1, u"footer"_s);
    m_footer->setVisible(b.has_value());
    if (!b)
        return;
    m_footer->setPosition(QPointF(b->left(), b->top()));
    m_footer->setWidth(b->width());
}

QRectF AtramentView::viewPartRect(int row, const QString &part) const
{
    const std::optional<at::Rect> b = m_views ? m_views->partBounds(row, part) : std::nullopt;
    return b ? QRectF(b->left(), b->top(), b->width(), b->height()) : QRectF();
}

void AtramentView::viewRevealRow(int row)
{
    if (m_views)
        m_views->setCurrentRow(row);
}

void AtramentView::viewShowRow(int row)
{
    if (m_views)
        m_views->showRow(row);
}

void AtramentView::viewCommand(const QString &name, const QVariantMap &args)
{
    if (m_views)
        m_views->command(name, args);
}

int AtramentView::viewCurrentRow() const
{
    return m_views ? m_views->currentRow() : -1;
}
