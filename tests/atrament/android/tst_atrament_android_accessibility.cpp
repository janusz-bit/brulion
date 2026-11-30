// Atrament's semantic tree as Android's virtual views (src/atrament/android/androidaccessibility.h)
// on the desktop: the gallery's Controls, drawn on the test platform at a phone's density, read
// as the AccessibilityNodeInfos TalkBack gets — classes, texts, states, actions, ranges, bounds in
// the view's px, ids that stay —, Android's actions as Atrament's requests (one performed on the
// window toggles the switch), and a frame's changes as Android's events.
#include "android/androidaccessibility.h"
#include "gallery.h"
#include "text/fonts.h"
#include "ui/atrament.h"
#include "ui/testplatform.h"

#include <QtTest>

#include <algorithm>

using namespace brulion::atrament;
using namespace brulion::atrament::droid;

namespace {

std::shared_ptr<FontCollection> loadFonts()
{
    static std::shared_ptr<FontCollection> fonts = [] {
        auto f = std::make_shared<FontCollection>();
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Regular.ttf");
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/ui/BrulionInter-Medium.ttf");
        f->addFontFile(BRULION_SOURCE_DIR "/assets/fonts/BrulionEmoji.ttf");
        f->setFallbackFamilies({u"Brulion Emoji", u"Brulion Inter"});
        return f;
    }();
    return fonts;
}

QString q(std::u16string_view s)
{
    return QString::fromUtf16(s.data(), qsizetype(s.size()));
}

struct Harness {
    std::shared_ptr<TestPlatform> platform = std::make_shared<TestPlatform>();
    App app{platform, loadFonts()};
    TestWindow &tw = platform->newWindow({400, 1400}, 2.0f);
    Entity<gallery::Gallery> gallery = app.newEntity<gallery::Gallery>();
    Window *window = nullptr;
    VirtualIds ids;
    Harness()
    {
        tw.setRasterize(false);
        gallery.update(app, [](gallery::Gallery &g, Context<gallery::Gallery> &) { g.section = 1; });
        window = &app.openWindow(tw, gallery);
        window->setAccessibilityEnabled(true);
        tw.settle();
    }
    const AccessibilityTree &tree() { return window->accessibilityTree(); }
    const AccessibilityNode *find(Role role, std::u16string_view name = {})
    {
        for (const AccessibilityNode *n : tree().nodes())
            if (n->role == role && (name.empty() || n->name == name))
                return n;
        return nullptr;
    }
    NodeInfo info(const AccessibilityNode &n) { return nodeInfo(tree(), n, 2.0f, ids); }
};

AccessibilityEvent ev(AccessibilityEvent::Type type, AccessNodeId node, AccessNodeId parent = 0)
{
    AccessibilityEvent e{type, 0, 0, {}, {}};
    e.node = node;
    e.parent = parent;
    return e;
}

bool hasAction(const NodeInfo &i, int action)
{
    return std::ranges::find(i.actions, action) != i.actions.end();
}

} // namespace

class TestAtramentAndroidAccessibility : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void theRootIsTheView()
    {
        Harness h;
        const NodeInfo root = h.info(*h.tree().root());
        QCOMPARE(root.id, a11y::HostId);
        QVERIFY(!root.children.empty());
        // Its children name it as their parent, and their ids lead back to their nodes.
        const AccessibilityNode *first = h.tree().child(*h.tree().root(), 0);
        const NodeInfo child = h.info(*first);
        QCOMPARE(child.parent, a11y::HostId);
        QCOMPARE(child.id, root.children.front());
        QCOMPARE(h.ids.nodeOf(child.id), std::optional<AccessNodeId>(first->id));
        QCOMPARE(h.ids.nodeOf(a11y::HostId), std::optional<AccessNodeId>(h.tree().root()->id));
        // The same node, the same id, frame after frame.
        h.tw.draw();
        QCOMPARE(h.info(*h.tree().find(first->id)).id, child.id);
        QVERIFY(!h.ids.nodeOf(987654));
    }

    void controls()
    {
        Harness h;
        const AccessibilityNode *heading = h.find(Role::Heading, u"Kontrolki");
        QVERIFY(heading);
        NodeInfo i = h.info(*heading);
        QCOMPARE(q(i.className), QStringLiteral("android.widget.TextView"));
        QCOMPARE(q(i.text), QStringLiteral("Kontrolki"));
        QVERIFY(i.heading);
        // Bounds in the view's px: twice the logical ones.
        QCOMPARE(i.bounds, heading->bounds.scaled(2.0f));

        const AccessibilityNode *save = h.find(Role::Button, u"Zapisz");
        QVERIFY(save);
        i = h.info(*save);
        QCOMPARE(q(i.className), QStringLiteral("android.widget.Button"));
        QCOMPARE(q(i.text), QStringLiteral("Zapisz"));
        // (The gallery's buttons take no keyboard focus: TalkBack's own focus reaches them.)
        QVERIFY(i.clickable && i.enabled && !i.checkable);
        QVERIFY(hasAction(i, a11y::ActionClick));
        QVERIFY(!hasAction(i, a11y::ActionSetText));

        const AccessibilityNode *sync = h.find(Role::Switch);
        QVERIFY(sync);
        i = h.info(*sync);
        QCOMPARE(q(i.className), QStringLiteral("android.widget.Switch"));
        QVERIFY(i.checkable);
        QCOMPARE(i.checked, sync->states.checked);
        QVERIFY(!q(i.contentDescription).isEmpty() || !q(i.text).isEmpty());

        const AccessibilityNode *slider = h.find(Role::Slider);
        QVERIFY(slider);
        i = h.info(*slider);
        QCOMPARE(q(i.className), QStringLiteral("android.widget.SeekBar"));
        QVERIFY(i.hasRange);
        QCOMPARE(i.rangeMin, 80.0f);
        QCOMPARE(i.rangeMax, 150.0f);
        QCOMPARE(i.rangeCurrent, 100.0f);
        QVERIFY(hasAction(i, a11y::ActionSetProgress));
        QVERIFY(hasAction(i, a11y::ActionScrollForward));
        QVERIFY(hasAction(i, a11y::ActionScrollBackward));

        const AccessibilityNode *tab = h.find(Role::Tab);
        QVERIFY(tab);
        i = h.info(*tab);
        QVERIFY(i.selected == tab->states.selected);
        QVERIFY(i.clickable);

        // A text input: its text, its name as the hint, editable, its selection, setting text.
        const AccessibilityNode *note = nullptr;
        for (const AccessibilityNode *n : h.tree().nodes())
            if (n->role == Role::TextInput && n->states.multiline)
                note = n;
        QVERIFY(note);
        i = h.info(*note);
        QCOMPARE(q(i.className), QStringLiteral("android.widget.EditText"));
        QVERIFY(q(i.text).startsWith(QStringLiteral("Jutro o 9 zadzwonić do Łucji.")));
        QCOMPARE(q(i.hint), q(note->name));
        QVERIFY(i.editable && i.multiline && i.focusable);
        QVERIFY(hasAction(i, a11y::ActionSetText));
        QVERIFY(hasAction(i, a11y::ActionSetSelection));
        QVERIFY(hasAction(i, note->states.focused ? a11y::ActionClearFocus : a11y::ActionFocus));
        QCOMPARE(i.selectionStart, note->selection.range().start);
        QCOMPARE(i.selectionEnd, note->selection.range().end);
    }

    // From the native audit (impeccable audit.native.md, android.md): a slider says its value, not
    // a bare number; tabs say "2 of 4"; a press that toggles is a ToggleButton; nothing reaches
    // past the scrolling area it is shown in.
    void auditedSemantics()
    {
        Harness h;
        const AccessibilityNode *slider = h.find(Role::Slider);
        NodeInfo i = h.info(*slider);
        // Its value's words ("100 %"), the core's valueText.
        QVERIFY(!slider->valueText.empty());
        QCOMPARE(q(i.stateDescription), q(slider->valueText));

        const AccessibilityNode *sections = h.find(Role::TabList, u"Sekcje");
        QVERIFY(sections);
        QCOMPARE(h.info(*sections).columnCount, 4);
        int index = 0;
        for (const int c : h.tree().childIndexes(*sections)) {
            const NodeInfo tab = h.info(*h.tree().node(c));
            QCOMPARE(tab.columnIndex, index++);
            QCOMPARE(tab.rowIndex, -1);
        }

        // Lubię: a button that is checkable.
        for (const AccessibilityNode *n : h.tree().nodes())
            if (n->role == Role::Button && n->states.checkable)
                QCOMPARE(q(h.info(*n).className), QStringLiteral("android.widget.ToggleButton"));
    }

    // A live region and a pane, built on the test platform: their politeness, their title, and
    // the events that tell TalkBack (a live region's change, a pane's title).
    void liveRegionsAndPanes()
    {
        struct Status {
            AnyElement render(Window &, Context<Status> &)
            {
                return div()
                        .sizeFull()
                        .paneTitle(u"Kontrolki")
                        .child(div().ariaLive(Live::Polite).child(u"Zapisano 0 razy"));
            }
        };
        auto platform = std::make_shared<TestPlatform>();
        App app{platform, loadFonts()};
        TestWindow &tw = platform->newWindow({300, 200}, 2.0f);
        tw.setRasterize(false);
        auto root = app.newEntity<Status>();
        Window &w = app.openWindow(tw, root);
        w.setAccessibilityEnabled(true);
        tw.settle();
        VirtualIds ids;
        const AccessibilityNode *live = nullptr;
        const AccessibilityNode *pane = nullptr;
        for (const AccessibilityNode *n : w.accessibilityTree().nodes()) {
            if (n->live != Live::Off)
                live = n;
            if (!n->paneTitle.empty())
                pane = n;
        }
        QVERIFY(live && pane);
        QCOMPARE(nodeInfo(w.accessibilityTree(), *live, 2.0f, ids).liveRegion, a11y::LivePolite);
        QCOMPARE(q(nodeInfo(w.accessibilityTree(), *pane, 2.0f, ids).paneTitle), QStringLiteral("Kontrolki"));
        using T = AccessibilityEvent::Type;
        const std::vector<AndroidEvent> out =
                androidEvents({ev(T::LiveChanged, live->id), ev(T::PaneChanged, pane->id)}, w.accessibilityTree(), ids);
        QCOMPARE(out.size(), std::size_t(2));
        QCOMPARE(out[0].type, a11y::EventWindowContentChanged);
        QCOMPARE(out[0].contentChangeTypes, a11y::ChangeText);
        QCOMPARE(out[0].id, ids.idOf(live->id, live == w.accessibilityTree().root()));
        QCOMPARE(out[1].type, a11y::EventWindowStateChanged);
        QCOMPARE(out[1].contentChangeTypes, a11y::ChangePaneTitle);
    }

    void clippedToTheScrollingArea()
    {
        // A phone's height: the lower controls are scrolled out of the content's area.
        auto platform = std::make_shared<TestPlatform>();
        App app{platform, loadFonts()};
        TestWindow &tw = platform->newWindow({400, 500}, 2.0f);
        tw.setRasterize(false);
        auto gallery = app.newEntity<gallery::Gallery>();
        gallery.update(app, [](gallery::Gallery &g, Context<gallery::Gallery> &) { g.section = 1; });
        Window &w = app.openWindow(tw, gallery);
        w.setAccessibilityEnabled(true);
        tw.settle();
        VirtualIds ids;
        int partly = 0;
        int hidden = 0;
        for (const AccessibilityNode *n : w.accessibilityTree().nodes()) {
            const AccessibilityNode *scroller = w.accessibilityTree().node(n->scrollAncestor);
            if (!scroller)
                continue;
            const Rect area = scroller->scrollViewport.scaled(2.0f);
            const Rect full = n->bounds.scaled(2.0f);
            const NodeInfo i = nodeInfo(w.accessibilityTree(), *n, 2.0f, ids);
            QVERIFY2(i.bounds.top() >= area.top() - 0.01f && i.bounds.bottom() <= area.bottom() + 0.01f,
                     qPrintable(q(n->name)));
            if (full.bottom() > area.bottom() && full.top() < area.bottom())
                ++partly;
            if (full.top() >= area.bottom()) {
                ++hidden;
                QVERIFY(!i.visible);
            }
        }
        QVERIFY(partly > 0 || hidden > 0); // (the case is there)
        QVERIFY(hidden > 0);
    }

    void actions()
    {
        QCOMPARE(actionRequest(a11y::ActionClick, {}, 0, 0, 0)->action, AccessibilityAction::Click);
        QCOMPARE(actionRequest(a11y::ActionFocus, {}, 0, 0, 0)->action, AccessibilityAction::Focus);
        QCOMPARE(actionRequest(a11y::ActionScrollForward, {}, 0, 0, 0)->action, AccessibilityAction::ScrollForward);
        QCOMPARE(actionRequest(a11y::ActionScrollBackward, {}, 0, 0, 0)->action, AccessibilityAction::ScrollBackward);
        QCOMPARE(actionRequest(a11y::ActionShowOnScreen, {}, 0, 0, 0)->action, AccessibilityAction::ScrollIntoView);
        const auto set = actionRequest(a11y::ActionSetText, u"Zażółć", 0, 0, 0);
        QCOMPARE(set->action, AccessibilityAction::SetValue);
        QCOMPARE(q(set->text), QStringLiteral("Zażółć"));
        const auto sel = actionRequest(a11y::ActionSetSelection, {}, 2, 5, 0);
        QCOMPARE(sel->action, AccessibilityAction::SetSelection);
        QCOMPARE(sel->range.start, 2);
        QCOMPARE(sel->range.end, 5);
        const auto progress = actionRequest(a11y::ActionSetProgress, {}, 0, 0, 120);
        QCOMPARE(progress->action, AccessibilityAction::SetValue);
        QCOMPARE(progress->number, 120.0f);
        QVERIFY(!actionRequest(a11y::ActionAccessibilityFocus, {}, 0, 0, 0)); // TalkBack's own
        QVERIFY(!actionRequest(a11y::ActionClearAccessibilityFocus, {}, 0, 0, 0));
        QVERIFY(!actionRequest(999, {}, 0, 0, 0));

        // Performed on the window: TalkBack's double tap on the switch toggles it.
        Harness h;
        const AccessibilityNode *sync = h.find(Role::Switch);
        const bool before = sync->states.checked;
        const AccessNodeId id = sync->id;
        QVERIFY(h.window->performAccessibilityAction(id, *actionRequest(a11y::ActionClick, {}, 0, 0, 0)));
        h.tw.settle();
        QCOMPARE(h.tree().find(id)->states.checked, !before);
    }

    void events()
    {
        Harness h;
        const AccessibilityNode *save = h.find(Role::Button, u"Zapisz");
        const AccessibilityNode *note = h.find(Role::TextInput);
        const int saveId = h.ids.idOf(save->id);
        const int noteId = h.ids.idOf(note->id);
        using T = AccessibilityEvent::Type;
        const std::vector<AccessibilityEvent> events{
                ev(T::Focus, note->id),
                ev(T::ValueChanged, note->id),
                ev(T::SelectionChanged, note->id),
                ev(T::StateChanged, save->id),
                ev(T::NameChanged, save->id),
                ev(T::ScrollChanged, note->id),
                ev(T::ChildrenChanged, h.tree().root()->id),
                ev(T::TreeReset, 0),
                ev(T::Removed, save->id, h.tree().root()->id),
                ev(T::BoundsChanged, note->id),
        };
        const std::vector<AndroidEvent> out = androidEvents(events, h.tree(), h.ids);
        const std::vector<AndroidEvent> expected{
                {a11y::EventViewFocused, noteId, 0},
                {a11y::EventViewTextChanged, noteId, 0},
                {a11y::EventViewTextSelectionChanged, noteId, 0},
                {a11y::EventWindowContentChanged, saveId, a11y::ChangeStateDescription},
                {a11y::EventWindowContentChanged, saveId, a11y::ChangeText | a11y::ChangeContentDescription},
                {a11y::EventViewScrolled, noteId, 0},
                {a11y::EventWindowContentChanged, a11y::HostId, a11y::ChangeSubtree},
                {a11y::EventWindowContentChanged, a11y::HostId, a11y::ChangeSubtree},
                {a11y::EventWindowContentChanged, a11y::HostId, a11y::ChangeSubtree},
                {a11y::EventWindowContentChanged, noteId, a11y::ChangeUndefined},
        };
        QCOMPARE(out.size(), expected.size());
        for (std::size_t k = 0; k < out.size(); ++k) {
            QCOMPARE(out[k].type, expected[k].type);
            QCOMPARE(out[k].id, expected[k].id);
            QCOMPARE(out[k].contentChangeTypes, expected[k].contentChangeTypes);
        }
        // A node gone forgets its id: a new node never takes an old one's place by accident, and
        // the same node seen again is new to TalkBack.
        QVERIFY(!h.ids.nodeOf(saveId));
        QVERIFY(h.ids.idOf(save->id) != saveId);
        // A value that changed elsewhere than in a text input (a slider's), or on a node not in
        // the tree: its state described anew.
        const AccessibilityNode *slider = h.find(Role::Slider);
        QCOMPARE(androidEvents({ev(T::ValueChanged, slider->id)}, h.tree(), h.ids).at(0).contentChangeTypes,
                 a11y::ChangeStateDescription);
        QCOMPARE(androidEvents({ev(T::ValueChanged, 424242)}, h.tree(), h.ids).at(0).type,
                 a11y::EventWindowContentChanged);
        // Focus on nothing: nothing to tell.
        QVERIFY(androidEvents({ev(T::Focus, 0)}, h.tree(), h.ids).empty());
    }
};

QTEST_GUILESS_MAIN(TestAtramentAndroidAccessibility)
#include "tst_atrament_android_accessibility.moc"
