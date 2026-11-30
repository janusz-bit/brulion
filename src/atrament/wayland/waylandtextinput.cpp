#include "wayland/waylandtextinput.h"

#include "text-input-unstable-v3-client-protocol.h"

#include <wayland-client.h>

#include <cmath>
#include <utility>

namespace brulion::atrament::wayland {

using namespace freedesktop;

struct TextInputEvents {
    static TextInputV3 &of(void *data) { return *static_cast<TextInputV3 *>(data); }
    static void enter(void *data, zwp_text_input_v3 *, wl_surface *surface)
    {
        TextInputV3 &t = of(data);
        t.m_window = t.windowOf ? t.windowOf(surface) : nullptr;
        t.update(t.m_window);
    }
    static void leave(void *data, zwp_text_input_v3 *, wl_surface *)
    {
        TextInputV3 &t = of(data);
        t.disable();
        t.m_window = nullptr;
    }
    static void preedit(void *data, zwp_text_input_v3 *, const char *text, std::int32_t begin, std::int32_t end)
    {
        ImeEvents &e = of(data).m_pending;
        e.preedit = text ? std::optional<std::string>(text) : std::nullopt;
        e.preeditCursorBegin = begin;
        e.preeditCursorEnd = end;
    }
    static void commit(void *data, zwp_text_input_v3 *, const char *text)
    {
        of(data).m_pending.commit = text ? std::optional<std::string>(text) : std::nullopt;
    }
    static void deleteSurrounding(void *data, zwp_text_input_v3 *, std::uint32_t before, std::uint32_t after)
    {
        of(data).m_pending.deleteBefore = before;
        of(data).m_pending.deleteAfter = after;
    }
    static void done(void *data, zwp_text_input_v3 *, std::uint32_t)
    {
        TextInputV3 &t = of(data);
        const ImeEvents events = std::exchange(t.m_pending, ImeEvents{});
        InputHandler *h = t.handler();
        // An empty done changes nothing unless a preedit is shown (it ends it): no reply then, or
        // the input method and the field would answer each other forever.
        if (!h || (events.empty() && !h->markedRange()))
            return;
        t.m_applying = true; // (the handler's edits report their state: sent once, after)
        applyImeEvents(*h, events);
        t.m_applying = false;
        t.m_replyDue = true;
        if (t.requestFrame)
            t.requestFrame(t.m_window);
    }
};

namespace {

const zwp_text_input_v3_listener kTextInput{
        TextInputEvents::enter, TextInputEvents::leave, TextInputEvents::preedit, TextInputEvents::commit,
        TextInputEvents::deleteSurrounding, TextInputEvents::done,
        // (Version 2's: not sent to a version 1 object.)
        [](void *, zwp_text_input_v3 *, std::uint32_t, std::uint32_t) { },
        [](void *, zwp_text_input_v3 *, const char *) { },
        [](void *, zwp_text_input_v3 *, std::uint32_t, std::uint32_t, std::uint32_t) { }};

int whole(float v)
{
    return int(std::lround(v));
}

} // namespace

TextInputV3::~TextInputV3()
{
    detach();
}

void TextInputV3::attach(wl_display *display, zwp_text_input_manager_v3 *manager, wl_seat *seat)
{
    m_display = display;
    if (!manager || !seat || m_input)
        return;
    m_input = zwp_text_input_manager_v3_get_text_input(manager, seat);
    zwp_text_input_v3_add_listener(m_input, &kTextInput, this);
}

void TextInputV3::detach()
{
    if (m_input)
        zwp_text_input_v3_destroy(m_input);
    m_input = nullptr;
    m_sent.reset();
    m_window = nullptr;
}

namespace {

// What a focused element shows the input method: nullopt when it takes no text.
std::optional<TextInputV3::State> stateOf(InputHandler *h)
{
    const std::optional<Surrounding> surrounding = h ? surroundingOf(*h) : std::nullopt;
    if (!surrounding)
        return std::nullopt;
    TextInputV3::State state{*surrounding, {}, contentTypeOf(h->purpose())};
    const std::optional<InputHandler::Selection> sel = h->selection();
    if (const std::optional<Rect> r = sel ? h->boundsForRange(sel->range()) : std::nullopt)
        state.cursor = *r;
    return state;
}

} // namespace

void TextInputV3::update(Target window)
{
    if (!m_input || m_applying || !window || window != m_window)
        return;
    const std::optional<State> state = stateOf(handler());
    if (!state)
        disable();
    else if (m_replyDue || differs(*state))
        send(*state, !m_sent);
}

InputHandler *TextInputV3::handler() const
{
    return m_window && handlerOf ? handlerOf(m_window) : nullptr;
}

bool TextInputV3::differs(const State &state) const
{
    return !m_sent || m_sent->surrounding != state.surrounding || m_sent->content != state.content;
}

void TextInputV3::send(const State &s, bool enable)
{
    if (enable)
        zwp_text_input_v3_enable(m_input);
    zwp_text_input_v3_set_surrounding_text(m_input, s.surrounding.text.c_str(), s.surrounding.cursor,
                                           s.surrounding.anchor);
    zwp_text_input_v3_set_content_type(m_input, s.content.hint, s.content.purpose);
    zwp_text_input_v3_set_cursor_rectangle(m_input, whole(s.cursor.origin.x), whole(s.cursor.origin.y),
                                           whole(s.cursor.size.width), whole(s.cursor.size.height));
    zwp_text_input_v3_commit(m_input);
    wl_display_flush(m_display);
    m_sent = s;
    m_replyDue = false;
}

void TextInputV3::disable()
{
    if (!m_sent || !m_input)
        return;
    zwp_text_input_v3_disable(m_input);
    zwp_text_input_v3_commit(m_input);
    wl_display_flush(m_display);
    m_sent.reset();
    m_replyDue = false;
}

void TextInputV3::forget(Target window)
{
    if (window == m_window) {
        m_window = nullptr;
        disable();
    }
}

} // namespace brulion::atrament::wayland
