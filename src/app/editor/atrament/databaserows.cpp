// Database views drawn by Atrament (docs/ATRAMENT.md "Database views"): a ```query block with
// `view:` or a ```base block as QueryBlockView draws it with DatabaseView inside — the query
// block's frame and filters, the view's header and notice, then its layout: a table (the columns'
// labels with the sorted one's arrow, the rows' cells as rendered text read from the model's HTML
// once, the summaries, sideways scrolled when wider than the text column), a list, a gallery, a
// board or a calendar. Drawn when it fails and when nothing matches too; a click on
// the table beside its cells, a status or priority cell and a day's click hand the row to the QML
// view (onDatabaseCell) until the row leaves the view.
#include "databasetexts.h"
#include "mediarows_p.h"

#include "blocklistmodel.h"
#include "pagecontroller.h"
#include "pageicons.h"

namespace brulion::editor::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;

namespace {

// A column's field by its role's name (ViewResultModel's columnModel is a list of maps).
QVariant columnField(const QAbstractItemModel *columns, int c, const QByteArray &name)
{
    const QHash<int, QByteArray> roles = columns->roleNames();
    return columns->index(c, 0).data(roles.key(name, -1));
}

ViewFacts factsOf(const ViewResultModel &m)
{
    return {m.ready(), m.ok(), m.error(), m.problems(), m.notice(), m.shownRows().isEmpty(), m.complete()};
}

ViewCount countOf(const ViewResultModel &m)
{
    return {m.ok(), int(m.shownRows().size()), m.total(), m.type() == u"tasks", m.kind() == u"calendar"};
}

// Whether the view's layout is drawn: its rows in (a board and a calendar even without any).
bool showsLayout(const ViewResultModel &m)
{
    return m.ready() && m.ok() && (!m.shownRows().isEmpty() || m.kind() == u"board" || m.kind() == u"calendar");
}

} // namespace

namespace {

// The page drawn again when the view's model changes (its results, a row's data).
template<class View>
void followView(ViewResultModel &model, View &v, at::App *app, at::EntityId self)
{
    auto redraw = [app, self] {
        if (app)
            app->updateEntity<PageView>(self, [](PageView &, at::Context<PageView> &c) { c.notify(); });
    };
    v.connections.push_back(QObject::connect(&model, &ViewResultModel::resultChanged, &model, redraw));
    v.connections.push_back(QObject::connect(&model, &QAbstractItemModel::modelReset, &model, redraw));
    v.connections.push_back(QObject::connect(&model, &QAbstractItemModel::dataChanged, &model, redraw));
}

} // namespace

ViewResultModel *PageView::databaseModel(int row) const
{
    if (!m_media || !m_model || row < 0 || row >= m_model->rowCount())
        return nullptr;
    const QModelIndex index = m_model->index(row, 0);
    const quint64 uid = index.data(BlockListModel::UidRole).toString().toULongLong();
    const QString source = m_model->editTextAt(row);
    // (The view's language: "query" for a ```query with `view:`, "base" for a ```base block.)
    const QString language = index.data(BlockListModel::QueryRole).toMap().value(u"view"_s).toString();
    Media::View &v = m_media->views[uid];
    v.frame = m_frame;
    v.block = uid;
    v.embed = -1;
    if (!v.model) {
        v.model = std::make_unique<ViewResultModel>();
        ViewResultModel *model = v.model.get();
        model->beginSetup();
        model->setController(m_controller);
        model->setLanguage(language);
        model->setBlockRow(row);
        model->setSource(source);
        model->finishSetup();
        followView(*model, v, m_media->app, m_media->self);
        return model;
    }
    if (v.model->controller() != m_controller.data())
        v.model->setController(m_controller);
    v.model->setLanguage(language);
    v.model->setSource(source); // (edited elsewhere: debounced by the model)
    v.model->setBlockRow(row);
    return v.model.get();
}

// The model of the block `row`'s `embed`-th embed, an Obsidian base (`e`: its path, its view's
// name): made when first drawn, kept while it is; `this` its expressions' note the page.
ViewResultModel *PageView::embedModel(int row, int embed, const QVariantMap &e) const
{
    const quint64 uid = m_model->uidAt(row);
    Media::View &v = m_media->views[viewKeyOf(uid, embed)];
    v.frame = m_frame;
    v.block = uid;
    v.embed = embed;
    const QString path = e.value(u"path"_s).toString();
    const QString name = e.value(u"view"_s).toString();
    const QString page = m_controller ? m_controller->path() : QString();
    if (!v.model) {
        v.model = std::make_unique<ViewResultModel>();
        ViewResultModel *model = v.model.get();
        model->beginSetup();
        model->setController(m_controller);
        model->setLanguage(u"base"_s);
        model->setBasePath(path);
        model->setViewName(name);
        model->setThisPath(page);
        model->finishSetup();
        followView(*model, v, m_media->app, m_media->self);
        return model;
    }
    if (v.model->controller() != m_controller.data())
        v.model->setController(m_controller);
    v.model->setBasePath(path);
    v.model->setViewName(name);
    v.model->setThisPath(page);
    return v.model.get();
}

ViewResultModel *PageView::databaseModelAt(int row, int embed) const
{
    if (embed < 0)
        return databaseModel(row);
    return m_model && row >= 0 && row < m_model->rowCount() ? viewModel(viewKeyOf(m_model->uidAt(row), embed)) : nullptr;
}

bool PageView::drawsDatabase(int row) const
{
    if (!(m_mediaKinds & Databases))
        return false;
    ViewResultModel *model = databaseModel(row);
    if (!model || heldElsewhere(model, m_model->uidAt(row)))
        return false;
    return !m_media->views[m_model->uidAt(row)].qml;
}

// Held by another than its cell's field here (DatabaseView's editor): the QML view's.
bool PageView::heldElsewhere(ViewResultModel *model, quint64 uid) const
{
    return model->held() && heldViewUid() != uid;
}

// A database view's block (QueryBlockView's with DatabaseView in it): the query block's frame —
// "Query" or "Base", the filters —, the view's header (its name or kind, how many rows), what is
// wrong or missing, then its layout once it has rows to show (a board and a calendar always).
at::AnyElement PageView::databaseRow(std::size_t row, const QModelIndex &index, float textX)
{
    ViewResultModel *model = databaseModel(int(row));
    const quint64 uid = m_model->uidAt(int(row));
    const QString label = queryBlockLabel(model->language());
    return queryLine(row, index, uid, databaseBody(queryFrame(row, index, textX, label, label, QString()), row, uid, *model));
}

// An embedded base (EmbedView's DatabaseView: `![[Projekty.base]]`, `#View` its view) in the
// block's embeds: the view's header, notice, layout and new row's field.
at::AnyElement PageView::databaseEmbed(std::size_t row, int embed, const QVariantMap &e)
{
    const quint64 key = viewKeyOf(m_model->uidAt(int(row)), embed);
    ViewResultModel *model = embedModel(int(row), embed, e);
    const MediaLook &look = m_mediaLook;
    // (EmbedView's DatabaseView: no frame of its own, the view in the text's column.)
    at::Div frame = at::div()
                            .wFull()
                            .flexCol()
                            .gap(look.spacing)
                            .role(at::Role::Group)
                            .ariaLabel(u16View(e.value(u"name"_s).toString()));
    return databaseBody(std::move(frame), row, key, *model);
}

// A view's header, its notice, its layout once it has rows to show (a board and a calendar always)
// and its new row's field, in `frame`.
at::Div PageView::databaseBody(at::Div &&frame, std::size_t row, quint64 key, ViewResultModel &model)
{
    clampViewCells(key, &model); // (its rows gone: the cell cursor kept on the last, or ended)
    std::move(frame).child(databaseHead(key, model));
    const DatabaseNotice notice = databaseNotice(factsOf(model));
    if (!notice.text.isEmpty())
        std::move(frame).child(at::div()
                                       .textSize(m_mediaLook.smallSize)
                                       .textColor(notice.error ? m_mediaLook.danger : m_mediaLook.faint)
                                       .child(at::text(u16View(notice.text))));
    if (showsLayout(model))
        std::move(frame).child(databaseLayout(row, key));
    if (std::optional<at::AnyElement> field = viewAddField(key))
        std::move(frame).child(std::move(*field));
    return std::move(frame);
}

// The view's header (DatabaseView's): the base's view by its name, else the layout's kind; how many
// rows it shows ("3 of 40 rows" when limited, not a calendar's).
at::AnyElement PageView::databaseHead(quint64 key, const ViewResultModel &model)
{
    const QStringList names = model.viewNames();
    at::Div head = at::div()
                           .id(u"viewHeader")
                           .flexRow()
                           .itemsCenter()
                           .gap(8)
                           .h(m_metrics.touch ? 40 : 28)
                           .textSize(m_mediaLook.smallSize)
                           .child(iconElement(databaseKindIcon(model.kind()), m_mediaLook.smallSize + 2, m_palette.muted))
                           .child(at::div().fontSemibold().textColor(m_palette.muted).whitespaceNowrap().child(
                                   at::text(u16View(databaseTitle(names, model.viewIndex(), model.kind())))))
                           .child(at::div().flex1().minW(0).overflowHidden().whitespaceNowrap().textColor(m_mediaLook.faint).child(
                                   at::text(u16View(databaseCount(countOf(model))))));
    if (model.canAddRow() && model.kind() != u"board")
        std::move(head).child(databaseAddTool(key, model));
    if (names.size() > 1)
        std::move(head).child(databaseTool(key, u"chevron-down"_s, translated("DatabaseView", "Views of this base"), u"views"_s));
    if (model.canChangeView() && model.ok())
        std::move(head).child(databaseTool(key, u"columns-2"_s, translated("DatabaseView", "Columns"), u"columns"_s));
    return std::move(head);
}

// A small icon button of the view's header (BIconButton "small"), its click the caller's.
at::Div PageView::databaseToolBox(const QString &icon, const QString &label, const QString &id) const
{
    return at::div()
            .id(at::ElementId(u16View(id)))
            .relative()
            .size(m_metrics.touch ? 32 : 24)
            .flexRow()
            .itemsCenter()
            .justifyCenter()
            .rounded(m_mediaLook.radiusSm)
            .hover([hover = m_mediaLook.hover](at::Style &s) { s.background = at::Background::solid(hover); })
            .cursorPointer()
            .role(at::Role::Button)
            .ariaLabel(u16View(label))
            .child(iconElement(icon, 16, m_palette.muted));
}

// A tool of the view's header opening one of its menus under it.
at::AnyElement PageView::databaseTool(quint64 key, const QString &icon, const QString &label, const QString &menu)
{
    const PageView *self = this;
    auto bounds = std::make_shared<at::Rect>();
    return databaseToolBox(icon, label, menu)
            .onClick([self, key, menu, bounds](const at::ClickEvent &, at::Window &, at::App &) {
                self->askDatabaseMenu(key, menu, {}, at::Point{bounds->left(), bounds->bottom()});
            })
            .child(at::canvas([bounds](at::Rect b, at::Window &, at::App &) { *bounds = b; }).absolute().inset(0));
}

// A view's menu asked of the host, for the view's block row (an embedded base: its embed's index
// told too, `embed`, so the host's menus act on that view's model).
void PageView::askDatabaseMenu(quint64 key, const QString &menu, QVariantMap args, at::Point at) const
{
    if (!onDatabaseMenu)
        return;
    if (const int embed = embedOfView(key); embed >= 0)
        args.insert(u"embed"_s, embed);
    onDatabaseMenu(rowOfView(key), menu, args, at);
}

// The table: its header, its rows, its summaries; a click hands it to the QML view. A list: its
// rows' lines.
at::AnyElement PageView::databaseLayout(std::size_t row, quint64 key)
{
    ViewResultModel *model = viewModel(key);
    using Layout = at::AnyElement (PageView::*)(std::size_t, quint64);
    static const std::pair<QStringView, Layout> layouts[] = {{u"list", &PageView::databaseList},
                                                             {u"gallery", &PageView::databaseGallery},
                                                             {u"board", &PageView::databaseBoard},
                                                             {u"calendar", &PageView::databaseCalendar}};
    for (const auto &[kind, layout] : layouts)
        if (model->kind() == kind)
            return (this->*layout)(row, key);
    QAbstractItemModel *columns = model->columnModel();
    // (DatabaseView's columns: as wide as the model says — the title 220, a number 104 … —, a finger's
    // narrower title.)
    std::vector<float> widths;
    for (int c = 0; c < columns->rowCount(); ++c)
        widths.push_back(float(model->columnWidth(c, m_metrics.touch)));
    at::Div table = at::div().flexCol().minW(float(model->tableWidth(m_metrics.touch))).child(databaseHeader(key, *model, widths));
    for (int r = 0; r < model->rowCount(); ++r)
        std::move(table).child(databaseCells(key, r, model->data(model->index(r), ViewResultModel::CellsRole).toStringList(),
                                             widths));
    if (std::optional<at::Div> summaries = databaseSummaries(columns, widths))
        std::move(table).child(std::move(*summaries));
    const MediaLook &look = m_mediaLook;
    const quint64 uid = key;
    const at::EntityId selfId = m_selfId;
    return at::div()
            .id(at::ElementId::number(uid))
            .relative()
            .wFull()
            .flexCol()
            .overflowXScroll()
            .role(at::Role::Table)
            .ariaLabel(u16View(translated("DatabaseView", "Table")))
            .when(!look.uiFamily.empty(), [&look](at::Div &&d) { return std::move(d).fontFamily(look.uiFamily); })
            // (A cell's field: its keys before the field's own.)
            .when(openViewUid() == uid,
                  [selfId](at::Div &&d) {
                      return std::move(d).captureKeyDown(
                              [selfId](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                                  stopWhenHandled(w, a, selfId, [&e](PageView &v, at::Context<PageView> &c) {
                                      return v.viewFieldKey(e.keystroke, c);
                                  });
                              });
                  })
            .onClick([selfId](const at::ClickEvent &, at::Window &, at::App &a) {
                a.updateEntity<PageView>(selfId, [](PageView &v, at::Context<PageView> &c) { v.endViewCells(c); });
            })
            .child(std::move(table));
}

// A list (DatabaseView's listComponent): each shown row's line, one line; a click opens the row
// (on this page: the editor scrolls to it, onQueryAnswer).
at::AnyElement PageView::databaseList(std::size_t row, quint64 key)
{
    ViewResultModel *model = viewModel(key);
    const MediaLook &look = m_mediaLook;
    const quint64 uid = key;
    Media::View &v = m_media->views[uid];
    if (v.cells.empty())
        v.cells.resize(1);
    PageView *self = this;
    at::Div list = at::div().flexCol();
    const QList<int> shown = model->shownRows();
    for (qsizetype k = 0; k < shown.size(); ++k) {
        const int r = shown.at(k);
        const auto rt = renderedOnce(v.cells.front(), std::size_t(k), model->rowLine(r));
        std::move(list).child(at::div()
                                      .id(at::ElementId(u"line", quint64(r)))
                                      .px(8)
                                      .py(4)
                                      .rounded(look.radiusSm)
                                      .hover([hover = look.hover](at::Style &s) { s.background = at::Background::solid(hover); })
                                      .cursorPointer()
                                      .role(at::Role::ListItem)
                                      .onClick([self, row, uid, r](const at::ClickEvent &, at::Window &, at::App &) {
                                          if (ViewResultModel *m = self->viewModel(uid)) {
                                              const QVariantMap answer = m->open(r);
                                              if (self->onQueryAnswer)
                                                  self->onQueryAnswer(int(row), answer);
                                          }
                                      })
                                      .child(at::text(u16View(rt->text)).spans(renderedSpans(*rt, m_palette)).maxLines(1)));
    }
    return databaseFrame(row, uid, translated("DatabaseView", "List"), std::move(list).py(4));
}

// A gallery (DatabaseView's cards): each shown row a card wrapped across the column.
at::AnyElement PageView::databaseGallery(std::size_t row, quint64 key)
{
    ViewResultModel *model = viewModel(key);
    const MediaLook &look = m_mediaLook;
    const quint64 uid = key;
    at::Div cards = at::div().flexRow().flexWrap().gap(look.spacing).p(look.spacing);
    const QList<int> shown = model->shownRows();
    for (qsizetype k = 0; k < shown.size(); ++k)
        std::move(cards).child(databaseCard(row, uid, shown.at(k), 200, CardIn::Gallery));
    return databaseFrame(row, uid, translated("DatabaseView", "Gallery"), std::move(cards));
}

// A board: a column per group (its label and count) with its rows' cards, sideways scrolled; a
// card dragged hands the board to the QML view (which moves it between the columns).
at::AnyElement PageView::databaseBoard(std::size_t row, quint64 key)
{
    ViewResultModel *model = viewModel(key);
    const MediaLook &look = m_mediaLook;
    const quint64 uid = key;
    // (Every column as tall as the tallest: a card is dropped anywhere along its column.)
    at::Div columns = at::div().flexRow().gap(look.spacing).p(look.spacing);
    Media::View &view = m_media->views[uid];
    for (int g = 0; g < model->groupCount(); ++g) {
        const QList<int> rows = model->groupRows(g);
        at::Div column =
                at::div()
                        .relative()
                        .w(240)
                        .flexShrink0()
                        .flexCol()
                        .gap(look.spacing)
                        .rounded(look.radiusSm)
                        // (The column a dragged card is over: tinted.)
                        .when(dragTargets(uid, g), [&look](at::Div &&d) { return std::move(d).bg(look.hover); })
                        .child(boundsTracker(&view.groups, g))
                        .role(at::Role::List)
                        .ariaLabel(u16View(model->groupLabel(g)))
                        .child(at::div()
                                       .flexRow()
                                       .gap(6)
                                       .px(4)
                                       .textSize(look.smallSize)
                                       .fontSemibold()
                                       .textColor(m_palette.muted)
                                       .child(at::text(u16View(model->groupLabel(g))))
                                       .child(at::div().flex1().child(at::text(u16View(QString::number(rows.size())))))
                                       .when(model->canAddRow(), [&](at::Div &&d) {
                                           return std::move(d).child(databaseToolBox(u"plus"_s, translated("DatabaseView", "New in “%1”").arg(model->groupLabel(g)),
                                                                                     u"add:"_s + QString::number(g))
                                                                             .onClick([selfId = m_selfId, uid, g](const at::ClickEvent &, at::Window &w, at::App &a) {
                                                                                 a.updateEntity<PageView>(selfId, [&](PageView &v, at::Context<PageView> &c) {
                                                                                     v.startViewAdding(uid, g, -1, c);
                                                                                 });
                                                                                 w.stopPropagation();
                                                                             }));
                                       }));
        for (const int r : rows)
            std::move(column).child(databaseCard(row, uid, r, 240, CardIn::Board, g));
        std::move(columns).child(std::move(column));
    }
    return databaseFrame(row, uid, translated("DatabaseView", "Board"),
                         at::div().overflowXScroll().trackScroll(view.boardScroll).child(std::move(columns)));
}

// A calendar: the month's title with its arrows, the weekdays, 6 weeks of days with their rows as
// pills (three, then "+N"); a pill's click opens its row, a day's (other than a pill) opens the new
// row's field for that day at a double click (a Dataview calendar's: the QML view's, which lists the
// day's pages).
at::AnyElement PageView::databaseCalendar(std::size_t row, quint64 key)
{
    ViewResultModel *model = viewModel(key);
    const MediaLook &look = m_mediaLook;
    const quint64 uid = key;
    PageView *self = this;
    auto arrow = [&](const QString &icon, const QString &words, int months) {
        return at::div()
                .id(at::ElementId(u"month", quint64(months + 1)))
                .size(26)
                .flexRow()
                .itemsCenter()
                .justifyCenter()
                .roundedFull()
                .cursorPointer()
                .role(at::Role::Button)
                .ariaLabel(u16View(words))
                .onClick([self, uid, months](const at::ClickEvent &, at::Window &, at::App &) {
                    if (ViewResultModel *m = self->viewModel(uid))
                        m->moveMonth(months);
                })
                .child(at::text(u16View(icon)));
    };
    at::Div head = at::div()
                           .flexRow()
                           .itemsCenter()
                           .gap(6)
                           .px(8)
                           .py(6)
                           .fontSemibold()
                           .child(arrow(u"‹"_s, translated("DatabaseView", "Previous month"), -1))
                           .child(at::div().flex1().child(at::text(u16View(model->monthTitle()))))
                           .child(arrow(u"›"_s, translated("DatabaseView", "Next month"), 1));
    at::Div weekdays = at::div().flexRow().textSize(look.tinySize).textColor(m_palette.muted);
    for (const QString &name : model->weekDays())
        std::move(weekdays).child(at::div().flex1().px(6).child(at::text(u16View(name))));
    at::Div grid = at::div().flexCol().child(std::move(head)).child(std::move(weekdays));
    for (int w = 0; w < 6; ++w) {
        at::Div week = at::div().flexRow();
        for (int d = w * 7; d < w * 7 + 7; ++d)
            std::move(week).child(databaseDay(row, uid, d));
        std::move(grid).child(std::move(week));
    }
    return databaseFrame(row, uid, translated("DatabaseView", "Calendar"), std::move(grid));
}

// A calendar's day (`d` of the grid's 42): its number, its first three rows as pills ("+N" for the
// rest), tinted while a dragged pill is over it; a double click beside the pills adds a row to the day.
at::AnyElement PageView::databaseDay(std::size_t row, quint64 uid, int d)
{
    ViewResultModel *model = viewModel(uid);
    const MediaLook &look = m_mediaLook;
    const at::EntityId selfId = m_selfId;
    const QList<int> rows = model->dayRows(d);
    // (The rows past the three pills: "+N", also in the day's name for screen readers.)
    const QString more = rows.size() > 3 ? u"+"_s + QString::number(rows.size() - 3) : QString();
    at::Div day =
            at::div()
                    .id(at::ElementId(u"day", quint64(d)))
                    .relative()
                    .when(dragTargets(uid, d), [&look](at::Div &&e) { return std::move(e).bg(look.hover); })
                    .child(boundsTracker(&m_media->views[uid].days, d))
                    .flex1()
                    .minW0()
                    .minH(72)
                    .flexCol()
                    .gap(2)
                    .p(4)
                    .borderT(1)
                    .borderColor(look.frame)
                    .role(at::Role::Cell)
                    .ariaLabel(u16View(more.isEmpty() ? model->dayDate(d) : model->dayDate(d) + u", "_s + more))
                    .onClick([selfId, row, uid, d](const at::ClickEvent &click, at::Window &, at::App &a) {
                        a.updateEntity<PageView>(selfId, [&](PageView &v, at::Context<PageView> &c) {
                            v.dayClicked(row, uid, d, click, c);
                        });
                    })
                    .child(dayNumber(model->dayNumber(d), model->dayIsToday(d), model->dayInMonth(d)));
    for (qsizetype k = 0; k < std::min<qsizetype>(rows.size(), 3); ++k)
        std::move(day).child(databasePill(row, uid, rows.at(k), false));
    if (!more.isEmpty())
        std::move(day).child(inMono(at::div().textSize(look.tinySize).textColor(look.faint)).child(at::text(u16View(more))));
    return std::move(day);
}

// The new look's numbers (MediaLook::newLook) in the mono font with tabular figures; else as they are.
at::Div PageView::inMono(at::Div &&d) const
{
    const MediaLook &look = m_mediaLook;
    if (!look.newLook)
        return std::move(d);
    std::move(d).fontFeatures(u"tnum");
    if (!look.monoFamily.empty())
        std::move(d).fontFamily(look.monoFamily);
    return std::move(d);
}

// A calendar's day number: today's bold (in the new look also in the accent), another month's faint.
at::Div PageView::dayNumber(int number, bool today, bool inMonth) const
{
    const MediaLook &look = m_mediaLook;
    const at::Color ink = today && look.newLook ? look.accent : inMonth ? m_palette.text : look.faint;
    return inMono(at::div()
                          .textSize(look.smallSize)
                          .when(today, [](at::Div &&n) { return std::move(n).fontBold(); })
                          .textColor(ink))
            .child(at::text(u16View(QString::number(number))));
}

// A day clicked beside its pills: a double click (or a screen reader's press) adds a row to it; a
// Dataview calendar's day (read-only, its pages in a menu) is the QML view's.
void PageView::dayClicked(std::size_t row, quint64 uid, int day, const at::ClickEvent &click, at::Context<PageView> &cx)
{
    ViewResultModel *m = viewModel(uid);
    if (!m || !m->canAddRow())
        handDatabaseToQml(row, uid, cx);
    else if (click.clickCount() >= 2 || click.isKeyboard || click.fromAccessibility)
        startViewAdding(uid, -1, day, cx);
}

// A calendar's row as a pill named by its first cell (a task's words, a page's title); a click
// opens it, a press drags it to another day (databasedrag.cpp); `ghost`: the dragged one's copy.
at::AnyElement PageView::databasePill(std::size_t row, quint64 uid, int r, bool ghost)
{
    ViewResultModel *model = viewModel(uid);
    const MediaLook &look = m_mediaLook;
    const QModelIndex at = model->index(r);
    const QString first = at.data(ViewResultModel::TextsRole).toStringList().value(0);
    const QString title = first.isEmpty() ? at.data(ViewResultModel::TitleRole).toString() : first;
    PageView *self = this;
    at::Div pill = at::div()
                           .relative()
                           .px(4)
                           .rounded(look.radiusSm)
                           .bg(look.chipBackground)
                           .textSize(look.tinySize)
                           .textColor(look.chipText);
    if (look.newLook)
        // Its whole words, wrapping — never cut —, at Label's line (1.4), a step over the frame's
        // Layer 3 (the neutral chip is Layer 3 itself: `hover`, ink at 7 %, lifts it).
        std::move(pill).py(2).bg(look.hover).lineHeight(look.tinySize * 1.4f).child(at::text(u16View(title)));
    else
        std::move(pill).child(at::text(u16View(title)).maxLines(1));
    if (ghost)
        return std::move(pill);
    return pressedAsCard(std::move(pill)
                                 .id(at::ElementId(u"pill", quint64(r)))
                                 .cursorPointer()
                                 .role(at::Role::Button)
                                 .ariaLabel(u16View(title))
                                 .onClick([self, row, uid, r](const at::ClickEvent &, at::Window &w, at::App &) {
                                     if (ViewResultModel *m = self->viewModel(uid)) {
                                         const QVariantMap answer = m->open(r);
                                         if (self->onQueryAnswer)
                                             self->onQueryAnswer(int(row), answer);
                                     }
                                     w.stopPropagation();
                                 })
                                 .child(boundsTracker(&m_media->views[uid].cards, r)),
                         m_selfId, row, uid, r, -1);
}

// A database view's frame (the query block's): the layout inside, named for screen readers.
at::AnyElement PageView::databaseFrame(std::size_t row, quint64 uid, const QString &name, at::AnyElement inside)
{
    const MediaLook &look = m_mediaLook;
    std::optional<at::AnyElement> ghost = cardGhost(row, uid);
    return at::div()
            .id(at::ElementId::number(uid))
            .relative()
            .wFull()
            .role(at::Role::List)
            .ariaLabel(u16View(name))
            .when(!look.uiFamily.empty(), [&look](at::Div &&d) { return std::move(d).fontFamily(look.uiFamily); })
            .child(std::move(inside))
            // (Where it is: the dragged card's ghost is placed in it.)
            .child(at::canvas({})
                           .onPrepaint([bounds = &m_media->views[uid].frameBounds](at::Rect b, at::Window &,
                                                                                   at::App &) { *bounds = b; })
                           .absolute()
                           .inset(0))
            .when(ghost.has_value(), [&ghost](at::Div &&d) { return std::move(d).child(std::move(*ghost)); });
}

// What a card does (not the ghost's): a click opens its row; on a board (`group` its column, −1
// elsewhere) a press drags it, where the frame drew it recorded.
at::Div PageView::cardActions(at::Div &&card, std::size_t row, quint64 uid, int r, int group)
{
    PageView *self = this;
    at::Div d = std::move(card)
                        .id(at::ElementId(u"card", quint64(r)))
                        .cursorPointer()
                        .role(at::Role::ListItem)
                        .onClick([self, row, uid, r](const at::ClickEvent &, at::Window &, at::App &) {
                            if (ViewResultModel *m = self->viewModel(uid)) {
                                const QVariantMap answer = m->open(r);
                                if (self->onQueryAnswer)
                                    self->onQueryAnswer(int(row), answer);
                            }
                        });
    if (group < 0)
        return d;
    return pressedAsCard(std::move(d).child(boundsTracker(&m_media->views[uid].cards, r)), m_selfId, row, uid, r,
                         group);
}

// A row's card (DatabaseView's Card): its cover (always in a gallery, else when it has one), its
// headline, three details at most; a click opens the row, on a board (`group` its column) a press
// drags it (databasedrag.cpp). The drag's ghost is its copy, nothing to click.
at::AnyElement PageView::databaseCard(std::size_t row, quint64 uid, int r, float width, CardIn in, int group)
{
    const bool gallery = in == CardIn::Gallery;
    ViewResultModel *model = viewModel(uid);
    const MediaLook &look = m_mediaLook;
    Media::View &v = m_media->views[uid];
    if (v.cells.size() <= std::size_t(r))
        v.cells.resize(std::size_t(r) + 1);
    auto &cache = v.cells[std::size_t(r)];
    const QModelIndex at = model->index(r);
    const auto headline = renderedOnce(cache, 0, at.data(ViewResultModel::HeadlineRole).toString());
    const QString cover = model->rowCover(r);
    const QString colour = model->rowCoverColor(r);
    at::Div card = at::div()
                           .relative()
                           .w(width)
                           .flexCol()
                           .gap(4)
                           .pb(8)
                           .bg(look.queryBackground)
                           .border(1)
                           // (The new look at night: Layer 3 on the page, no line — MediaLook::newLook.)
                           .borderColor(look.newLook && look.dark ? at::transparent() : look.border)
                           .rounded(look.radius)
                           .overflowHidden();
    if (in != CardIn::Ghost)
        card = cardActions(std::move(card), row, uid, r, in == CardIn::Board ? group : -1);
    if (gallery || !cover.isEmpty() || !colour.isEmpty())
        std::move(card).child(databaseCover(cover, colour, u"cover:"_s + QString::number(uid) + u':' + QString::number(r)));
    std::move(card).child(at::div().px(8).pt(gallery ? 0 : 8).fontMedium().child(
            at::text(u16View(headline->text)).spans(renderedSpans(*headline, m_palette)).maxLines(2)));
    const QStringList details = model->rowDetails(r);
    for (qsizetype d = 0; d < std::min<qsizetype>(details.size(), 3); ++d) {
        const auto line = renderedOnce(cache, std::size_t(d) + 1, details.at(d));
        std::move(card).child(at::div().px(8).textSize(look.smallSize).child(
                at::text(u16View(line->text)).spans(renderedSpans(*line, m_palette)).maxLines(1)));
    }
    return std::move(card);
}

// A cell: its rendered text — or the field editing it —, its place in the cursor's rectangle
// (databasecells.cpp: selected for screen readers, tinted when it is several cells, the cursor's
// ring); a click edits it, Shift+click stretches the rectangle.
at::AnyElement PageView::databaseCell(quint64 uid, ViewCell cell, const markdown::RenderedText &text,
                                      float columnWidth)
{
    const ViewCellMark mark = viewCellMark(uid, cell);
    const at::EntityId selfId = m_selfId;
    at::Div d = at::div()
                        .relative()
                        .w(columnWidth)
                        .flexShrink0()
                        .flexCol()
                        .justifyCenter()
                        .px(8)
                        .role(at::Role::Cell)
                        .ariaLabel(u16View(text.text))
                        .selected(mark.picked)
                        .when(mark.tinted, [this](at::Div &&e) { return std::move(e).bg(m_tableLook.picked); })
                        .when(mark.edited, [this](at::Div &&e) { return std::move(e).bg(m_tableLook.input); })
                        .onClick([selfId, uid, cell](const at::ClickEvent &click, at::Window &, at::App &a) {
                            a.updateEntity<PageView>(selfId, [&](PageView &pv, at::Context<PageView> &cx) {
                                pv.viewCellClicked(uid, cell, click, cx);
                            });
                        });
    if (mark.edited)
        std::move(d).child(*m_viewInput);
    else
        // (One line, cut with "…": DatabaseView's cells.)
        std::move(d).child(at::div().flexCol().lineClamp(1).whitespaceNowrap().child(
                at::text(u16View(text.text)).spans(renderedSpans(text, m_palette))));
    // (The cursor's ring over the cell, its size kept.)
    if (mark.cursor)
        std::move(d).child(at::div().absolute().inset(0).border(2).borderColor(m_mediaLook.focusRing));
    return std::move(d);
}

// The summaries under the columns (the ones shown); none: nullopt.
std::optional<at::Div> PageView::databaseSummaries(QAbstractItemModel *columns, const std::vector<float> &widths)
{
    at::Div summaries = at::div().flexRow().textSize(m_mediaLook.tinySize).textColor(m_palette.muted);
    bool any = false;
    for (int c = 0; c < columns->rowCount(); ++c) {
        const QString text = columnField(columns, c, "summaryText").toString();
        any = any || !text.isEmpty();
        const QString shown =
                text.isEmpty() ? QString() : columnField(columns, c, "summaryLabel").toString() + u' ' + text;
        std::move(summaries).child(
                at::div().w(widths.at(std::size_t(c))).flexShrink0().px(8).py(4).child(at::text(u16View(shown)).maxLines(1)));
    }
    if (!any)
        return std::nullopt;
    return summaries;
}

// The view handed to the QML view (a click on a table, a drag on a card): its row the delegate's
// until it leaves the view.
void PageView::handDatabaseToQml(std::size_t row, quint64 uid, at::Context<PageView> &cx, int viewRow, int column)
{
    if (m_media->views[uid].qml)
        return;
    m_media->views[uid].qml = true;
    m_extents.markAllEstimated();
    cx.notify();
    if (onDatabaseCell)
        onDatabaseCell(int(row), viewRow, column);
}

std::optional<at::Rect> PageView::databaseCellBounds(int row, int viewRow, int column) const
{
    // (A row out of the model: uid 0, no view's.)
    return m_model ? viewCellBounds(m_model->uidAt(row), viewRow, column) : std::nullopt;
}

std::optional<at::Rect> PageView::viewCellBounds(quint64 key, int viewRow, int column) const
{
    if (!m_media)
        return std::nullopt;
    const auto it = m_media->views.find(key);
    return it != m_media->views.end() ? it->second.cellBounds(viewRow, column) : std::nullopt;
}

// A card's cover: its picture (decoded by the picture cache), else its colour, else the backing.
at::AnyElement PageView::databaseCover(const QString &picture, const QString &colour, const QString &key)
{
    const MediaLook &look = m_mediaLook;
    const at::Color fill = colour.isEmpty() ? look.backing : cssColor(colour, look.backing);
    PageView *self = this;
    const QUrl url(picture);
    return at::div().wFull().h(120).bg(fill).child(at::canvas([self, url, key](at::Rect b, at::Window &w, at::App &) {
                                                       if (url.isEmpty())
                                                           return;
                                                       const PictureCache::Result p = self->pictureCache().picture(
                                                               key, url, PictureCache::sideFor(b.width(), b.height(), w.scaleFactor()));
                                                       if (p.image)
                                                           w.paintPicture(at::Img::fitRect({float(p.image->width), float(p.image->height)}, b,
                                                                                           at::ObjectFit::Cover),
                                                                          {}, p.image);
                                                   }).absolute().inset(0)).relative();
}

// The columns' labels, the sorted one's arrow; where the view can change (DatabaseView's header
// cells), a click sorts by the column — ascending, descending, unsorted again —, a right click or a
// finger held asks for its menu.
// (DatabaseView's header: a band of the sunken background, the labels small, bold and upper-case.)
at::AnyElement PageView::databaseHeader(quint64 uid, const ViewResultModel &model, const std::vector<float> &widths)
{
    const MediaLook &look = m_mediaLook;
    QAbstractItemModel *columns = model.columnModel();
    at::Div header = at::div()
                             .flexRow()
                             .h(m_metrics.touch ? 44 : 32)
                             .bg(m_tableLook.headerBackground)
                             .rounded(look.radiusSm)
                             .textSize(look.tinySize)
                             .fontSemibold()
                             .textColor(m_palette.muted);
    for (int c = 0; c < columns->rowCount(); ++c)
        std::move(header).child(databaseHeaderCell(uid, model, c, widths.at(std::size_t(c))));
    return std::move(header);
}

// A column's label (its sort's arrow); where the view can change, a click sorts by it — ascending,
// descending, unsorted again —, a right click or a finger held asks for its menu.
at::AnyElement PageView::databaseHeaderCell(quint64 uid, const ViewResultModel &model, int c, float width)
{
    QAbstractItemModel *columns = model.columnModel();
    const bool changes = model.canChangeView();
    const PageView *self = this;
    const int sorted = columnField(columns, c, "sorted").toInt();
    const int number = columnField(columns, c, "number").toInt();
    const QString label = columnField(columns, c, "label").toString().toUpper()
                          + (sorted > 0 ? u" ↑"_s : sorted < 0 ? u" ↓"_s : QString());
    at::Div cell = at::div()
                           .id(at::ElementId(u"head", quint64(c)))
                           .w(width)
                           .flexShrink0()
                           .flexCol()
                           .justifyCenter()
                           .px(8)
                           .role(at::Role::ColumnHeader)
                           .ariaLabel(u16View(label))
                           .child(at::div().flexCol().lineClamp(1).whitespaceNowrap().child(at::text(u16View(label))));
    if (changes && !columnField(columns, c, "sortKey").toString().isEmpty())
        std::move(cell).cursorPointer().onClick([self, uid, number, sorted](const at::ClickEvent &, at::Window &w, at::App &) {
            if (ViewResultModel *m = self->viewModel(uid))
                m->sortBy(sorted < 0 ? -1 : number, sorted > 0);
            w.stopPropagation();
        });
    if (!changes)
        return std::move(cell);
    auto menu = [self, uid, number](at::Point p) { self->askDatabaseMenu(uid, u"header"_s, {{u"column"_s, number}}, p); };
    return std::move(cell)
            .onMouseDown(at::MouseButton::Right,
                         [menu](const at::MouseDownEvent &e, at::Window &w, at::App &) {
                             menu(e.position);
                             w.stopPropagation();
                         })
            .onLongPress([menu](at::Point p, at::Window &, at::App &) { menu(p); });
}

// A row's cells as rendered text (one line each), a thin line above it (DatabaseView's rows: 32 px,
// a finger's 44); where it is drawn recorded (databaseCellBounds).
at::AnyElement PageView::databaseCells(quint64 uid, int viewRow, const QStringList &cells, const std::vector<float> &widths)
{
    const MediaLook &look = m_mediaLook;
    Media::View &v = m_media->views[uid];
    if (v.cells.size() <= std::size_t(viewRow))
        v.cells.resize(std::size_t(viewRow) + 1);
    at::Div line = at::div()
                           .relative()
                           .flexRow()
                           .h(m_metrics.touch ? 44 : 32)
                           .borderT(viewRow > 0 ? 1 : 0)
                           .borderColor(look.frame)
                           .textSize(look.smallSize)
                           .role(at::Role::Row);
    for (std::size_t c = 0; c < widths.size(); ++c)
        std::move(line).child(databaseCell(uid, {viewRow, int(c)},
                                           *renderedOnce(v.cells[std::size_t(viewRow)], c, cells.value(qsizetype(c))),
                                           widths[c]));
    const Media *media = m_media.get();
    return std::move(line).child(at::canvas({})
                                         .onPrepaint([media, uid, viewRow, widths](at::Rect b, at::Window &, at::App &) {
                                             Media::View &drawn = media->views[uid];
                                             if (drawn.lines.size() <= std::size_t(viewRow))
                                                 drawn.lines.resize(std::size_t(viewRow) + 1);
                                             drawn.lines[std::size_t(viewRow)] = b;
                                             drawn.columnWidths = widths;
                                         })
                                         .absolute()
                                         .inset(0));
}

} // namespace brulion::editor::atr
