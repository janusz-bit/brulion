// Webhooks that start a scheduled conversation (webhook.h): a facade over brulion-webhook (Rust,
// docs/RUST.md; the bridge is rust/crates/brulion-bridge/src/webhook.rs). Strings convert here;
// tokens, paths, bodies, the run's message and the rate limits are Rust's. tst_webhook_differential
// keeps a frozen copy of the C++ this replaced and checks both against it.
#include "webhook.h"

#include "bridge/qstring.h"
#include "brulion-bridge/webhook.rs.h"

#include <utility>

namespace brulion::webhook {

namespace {

namespace rsw = rs::webhook;

rsw::BodyKind toRust(BodyKind kind)
{
    switch (kind) {
    case BodyKind::Empty: return rsw::BodyKind::Empty;
    case BodyKind::Text: return rsw::BodyKind::Text;
    case BodyKind::Json: return rsw::BodyKind::Json;
    case BodyKind::Form: return rsw::BodyKind::Form;
    }
    return rsw::BodyKind::Empty;
}

BodyKind toQt(rsw::BodyKind kind)
{
    switch (kind) {
    case rsw::BodyKind::Text: return BodyKind::Text;
    case rsw::BodyKind::Json: return BodyKind::Json;
    case rsw::BodyKind::Form: return BodyKind::Form;
    default: return BodyKind::Empty;
    }
}

BodyError toQt(rsw::BodyError error)
{
    switch (error) {
    case rsw::BodyError::TooLarge: return BodyError::TooLarge;
    case rsw::BodyError::NotUtf8: return BodyError::NotUtf8;
    case rsw::BodyError::Charset: return BodyError::Charset;
    case rsw::BodyError::Binary: return BodyError::Binary;
    default: return BodyError::None;
    }
}

/// Rust counts sizes unsigned; a negative one (never a real size) is none.
std::size_t sizeOf(qsizetype bytes)
{
    return std::size_t(qMax<qsizetype>(bytes, 0));
}

} // namespace

QString newToken()
{
    return bridge::toQString(rsw::new_token());
}

bool isToken(QStringView text)
{
    const bridge::Utf8 utf8(text);
    return rsw::is_token(utf8.str());
}

bool sameToken(QStringView a, QStringView b)
{
    const bridge::Utf8 first(a);
    const bridge::Utf8 second(b);
    return rsw::same_token(first.str(), second.str());
}

int findToken(const QStringList &known, QStringView given)
{
    rust::Vec<rust::String> list;
    list.reserve(std::size_t(known.size()));
    for (const QString &token : known)
        list.push_back(bridge::toRustString(token));
    const bridge::Utf8 utf8(given);
    return int(rsw::find_token(std::move(list), utf8.str()));
}

QString tokenOfPath(QByteArrayView path)
{
    return bridge::toQString(rsw::token_of_path(bridge::toSlice(path)));
}

QString masked(QStringView token)
{
    const bridge::Utf8 utf8(token);
    return bridge::toQString(rsw::masked(utf8.str()));
}

QString maskPaths(const QString &text)
{
    const bridge::Utf8 utf8(text);
    return bridge::toQString(rsw::mask_paths(utf8.str()));
}

QString kindName(BodyKind kind)
{
    return bridge::toQString(rsw::kind_name(toRust(kind)));
}

std::optional<BodyKind> kindFromName(QStringView name)
{
    const bridge::Utf8 utf8(name);
    const rsw::KindResult found = rsw::kind_from_name(utf8.str());
    if (!found.found)
        return std::nullopt;
    return toQt(found.kind);
}

QString cutUtf8(const QString &text, qsizetype maxBytes, bool *cut)
{
    const bridge::Utf8 utf8(text);
    const rsw::Cut result = rsw::cut_utf8(utf8.str(), sizeOf(maxBytes));
    if (cut)
        *cut = result.cut;
    return bridge::toQString(result.text);
}

std::optional<Body> readBody(QByteArrayView body, QByteArrayView contentType, BodyError *error)
{
    const rsw::ReadResult result = rsw::read_body(bridge::toSlice(body), bridge::toSlice(contentType));
    if (error)
        *error = toQt(result.error);
    if (result.error != rsw::BodyError::None)
        return std::nullopt;
    Body out;
    out.kind = toQt(result.body.kind);
    out.text = bridge::toQString(result.body.text);
    out.bytes = qsizetype(result.body.bytes);
    out.cut = result.body.cut;
    return out;
}

QString message(const QString &prompt, const Body &body, bool polish)
{
    const bridge::Utf8 promptUtf8(prompt);
    const rsw::Body rustBody{toRust(body.kind), bridge::toRustString(body.text), sizeOf(body.bytes), body.cut};
    return bridge::toQString(rsw::message(promptUtf8.str(), rustBody, polish));
}

struct RateLimit::State {
    explicit State(qint64 intervalMs) : limit(rsw::rate_limit_new(intervalMs)) { }
    State(const State &other) : limit(other.limit->copy()) { }
    rust::Box<rsw::RateLimit> limit;
};

RateLimit::RateLimit(qint64 intervalMs) : m_state(std::make_unique<State>(intervalMs)) { }

RateLimit::RateLimit(const RateLimit &other) : m_state(std::make_unique<State>(*other.m_state)) { }

RateLimit &RateLimit::operator=(const RateLimit &other)
{
    if (this != &other)
        m_state = std::make_unique<State>(*other.m_state);
    return *this;
}

RateLimit::RateLimit(RateLimit &&) noexcept = default;

RateLimit &RateLimit::operator=(RateLimit &&) noexcept = default;

RateLimit::~RateLimit() = default;

qint64 RateLimit::wait(const QString &key, qint64 nowMs) const
{
    const bridge::Utf8 utf8(key);
    return qint64(m_state->limit->wait(utf8.str(), nowMs));
}

void RateLimit::ran(const QString &key, qint64 nowMs)
{
    const bridge::Utf8 utf8(key);
    m_state->limit->ran(utf8.str(), nowMs);
}

void RateLimit::forget(const QString &key)
{
    const bridge::Utf8 utf8(key);
    m_state->limit->forget(utf8.str());
}

struct Window::State {
    State(int max, qint64 windowMs) : window(rsw::window_new(std::size_t(qMax(0, max)), windowMs)) { }
    State(const State &other) : window(other.window->copy()) { }
    rust::Box<rsw::Window> window;
};

Window::Window(int max, qint64 windowMs) : m_state(std::make_unique<State>(max, windowMs)) { }

Window::Window(const Window &other) : m_state(std::make_unique<State>(*other.m_state)) { }

Window &Window::operator=(const Window &other)
{
    if (this != &other)
        m_state = std::make_unique<State>(*other.m_state);
    return *this;
}

Window::Window(Window &&) noexcept = default;

Window &Window::operator=(Window &&) noexcept = default;

Window::~Window() = default;

bool Window::allow(const QString &key, qint64 nowMs)
{
    const bridge::Utf8 utf8(key);
    return m_state->window->allow(utf8.str(), nowMs);
}

} // namespace brulion::webhook
