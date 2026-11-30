// QML registration of the block editor classes in brulion_editor (src/app/editor/CMakeLists.txt):
// the classes know nothing about QML; these wrappers make them types of the app's QML module
// "Brulion" (PageController, BlockListModel, BlockRowData, MarkdownHighlighter, SourceTextSync, SourceInputRules,
// MermaidView, ChartView, RichTextPills, RichTextLinks, RenderedTextItem (+ the value type renderedText), LinkPreview,
// SuggestionModel, QueryResultModel, ViewResultModel, StreamSelection, FakeEditorHost, the EditorInput and SpellCheck
// singletons; EditorHost as an uncreatable interface type), so qmllint/qmlcachegen see their full API from the
// library's extracted metatypes. Also PageItem (one item per page, Z10 stage C).
#pragma once

#include "blocklistmodel.h"
#include "blockrowdata.h"
#include "blockviews.h"
#include "chartview.h"
#include "editorhost.h"
#include "editorinput.h"
#include "fakeeditorhost.h"
#include "journaldayitem.h"
#include "linkpreview.h"
#include "markdownhighlighter.h"
#include "mermaidview.h"
#include "notefind.h"
#include "pagecontroller.h"
#include "pageitem.h"
#include "queryresultmodel.h"
#include "renderedtextitem.h"
#include "resultmodels_qml.h"
#include "richtextlinks.h"
#include "richtextpills.h"
#include "sourceinputrules.h"
#include "sourcetextsync.h"
#include "spellcheck.h"
#include "streamfind.h"
#include "streamselection.h"
#include "suggestionmodel.h"
#include "viewresultmodel.h"
#include "vimsession_qml.h"

#include <QJSEngine>
#include <QtQml/qqmlregistration.h>

namespace brulion::editor {

struct PageControllerForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::PageController)
    QML_NAMED_ELEMENT(PageController)
};

struct SourceTextSyncForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::SourceTextSync)
    QML_NAMED_ELEMENT(SourceTextSync)
};

struct SourceInputRulesForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::SourceInputRules)
    QML_NAMED_ELEMENT(SourceInputRules)
};

struct VimSessionForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::QmlVimSession)
    QML_NAMED_ELEMENT(VimSession)
};

struct NoteFindForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::NoteFind)
    QML_NAMED_ELEMENT(NoteFind)
};

struct StreamSelectionForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::StreamSelection)
    QML_NAMED_ELEMENT(StreamSelection)
};

struct StreamFindForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::StreamFind)
    QML_NAMED_ELEMENT(StreamFind)
};

struct BlockListModelForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::BlockListModel)
    QML_NAMED_ELEMENT(BlockListModel)
    QML_UNCREATABLE("BlockListModel is owned by a PageController (PageController.blocks)")
};

struct MarkdownHighlighterForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::MarkdownHighlighter)
    QML_NAMED_ELEMENT(MarkdownHighlighter)
};

struct MermaidViewForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::MermaidView)
    QML_NAMED_ELEMENT(MermaidView)
};

struct ChartViewForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::ChartView)
    QML_NAMED_ELEMENT(ChartView)
};

struct BlockRowDataForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::BlockRowData)
    QML_NAMED_ELEMENT(BlockRowData)
};

struct RichTextPillForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::RichTextPill)
    QML_VALUE_TYPE(richTextPill)
};

struct RichTextPillListForeign {
    Q_GADGET
    QML_FOREIGN(QList<brulion::editor::RichTextPill>)
    QML_ANONYMOUS
    QML_SEQUENTIAL_CONTAINER(brulion::editor::RichTextPill)
};

struct RichTextPillsForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::RichTextPills)
    QML_NAMED_ELEMENT(RichTextPills)
};

struct RenderedTextItemForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::RenderedTextItem)
    QML_NAMED_ELEMENT(RenderedTextItem)
};

struct PageItemForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::PageItem)
    QML_NAMED_ELEMENT(PageItem)
};

// A journal day drawn as one item (journaldayitem.h).
struct JournalDayItemForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::JournalDayItem)
    QML_NAMED_ELEMENT(JournalDayItem)
};

struct RenderedTextRefForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::RenderedTextRef)
    QML_VALUE_TYPE(renderedText)
};

struct RichTextLinksForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::RichTextLinks)
    QML_NAMED_ELEMENT(RichTextLinks)
};

struct LinkPreviewForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::LinkPreview)
    QML_NAMED_ELEMENT(LinkPreview)
};

struct SuggestionModelForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::SuggestionModel)
    QML_NAMED_ELEMENT(SuggestionModel)
};

// The result models as types (properties, casts: PageView makes them in C++ too); QML makes the
// ones with its parser status, ViewResults and QueryResults (resultmodels_qml.h).
struct ViewResultModelForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::ViewResultModel)
    QML_NAMED_ELEMENT(ViewResultModel)
    QML_UNCREATABLE("Make ViewResults in QML (the parser status: one run once its properties are set)")
};

struct QueryResultModelForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::QueryResultModel)
    QML_NAMED_ELEMENT(QueryResultModel)
    QML_UNCREATABLE("Make QueryResults in QML (the parser status: one run once its properties are set)")
};

struct ViewResultsForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::ViewResults)
    QML_NAMED_ELEMENT(ViewResults)
};

struct QueryResultsForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::QueryResults)
    QML_NAMED_ELEMENT(QueryResults)
};

struct FakeEditorHostForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::FakeEditorHost)
    QML_NAMED_ELEMENT(FakeEditorHost)
};

struct EditorInputForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::EditorInput)
    QML_NAMED_ELEMENT(EditorInput)
    QML_SINGLETON
};

struct SpellCheckForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::SpellCheck)
    QML_NAMED_ELEMENT(SpellCheck)
    QML_SINGLETON
public:
    /// The app's one (SpellCheck::instance(), owned by the application: main.cpp binds it to the settings).
    static SpellCheck *create(QQmlEngine *, QJSEngine *)
    {
        SpellCheck *spell = SpellCheck::instance();
        QJSEngine::setObjectOwnership(spell, QJSEngine::CppOwnership);
        return spell;
    }
};

struct EditorHostForeign {
    Q_GADGET
    QML_FOREIGN(brulion::EditorHost)
    QML_NAMED_ELEMENT(EditorHost)
    QML_UNCREATABLE("EditorHost is an interface implemented in C++")
};

// The block views' helpers (blockviews.h) for compiled QML.
struct BlockViewsForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::BlockViews)
    QML_NAMED_ELEMENT(BlockViews)
    QML_SINGLETON
};

// The components of a block's optional parts (blockviews.h), one per engine.
struct BlockPartsForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::BlockParts)
    QML_NAMED_ELEMENT(BlockParts)
    QML_SINGLETON
public:
    static BlockParts *create(QQmlEngine *engine, QJSEngine *) { return new BlockParts(engine); }
};

struct ChipFlowForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::ChipFlow)
    QML_NAMED_ELEMENT(ChipFlow)
};

struct KeyListModelForeign {
    Q_GADGET
    QML_FOREIGN(brulion::editor::KeyListModel)
    QML_NAMED_ELEMENT(KeyListModel)
};

} // namespace brulion::editor
