#include "webgl2renderer.h"

#include "pagesync.h"

#if defined(__EMSCRIPTEN__)
#include <emscripten/html5.h>
#endif
#include <GLES3/gl3.h>

#include <algorithm>
#include <array>
#include <cstring>
#include <string_view>
#include <unordered_map>
#include <utility>

namespace brulion::atrament {

extern const char *const kAtramentGlsl; // atrament.glsl, compiled in (CMake: atramentglsl.cpp)

namespace {

// The attribute locations every kind may use: 0 the unit square's corner, 1… its vec4s.
constexpr int kMaxVec4s = 9;

// A GL name freed with `Delete` (glDeleteTextures and the like take a count and an array).
template<void (*Delete)(GLsizei, const GLuint *)>
struct Name {
    GLuint id = 0;
    Name() = default;
    explicit Name(GLuint name) : id(name) { }
    ~Name() { reset(); }
    Name(const Name &) = delete;
    Name &operator=(const Name &) = delete;
    Name(Name &&o) noexcept : id(std::exchange(o.id, 0)) { }
    Name &operator=(Name &&o) noexcept
    {
        if (this != &o) {
            reset();
            id = std::exchange(o.id, 0);
        }
        return *this;
    }
    void reset()
    {
        if (id)
            Delete(1, &id);
        id = 0;
    }
};
void deleteTextures(GLsizei n, const GLuint *names)
{
    glDeleteTextures(n, names);
}
void deleteBuffers(GLsizei n, const GLuint *names)
{
    glDeleteBuffers(n, names);
}
void deleteFramebuffers(GLsizei n, const GLuint *names)
{
    glDeleteFramebuffers(n, names);
}
void deleteVertexArrays(GLsizei n, const GLuint *names)
{
    glDeleteVertexArrays(n, names);
}
using TextureName = Name<deleteTextures>;
using BufferName = Name<deleteBuffers>;
using FramebufferName = Name<deleteFramebuffers>;
using VertexArrayName = Name<deleteVertexArrays>;

struct Program {
    GLuint id = 0;
    GLint scale = -1;
    GLint offset = -1;
    GLint opacity = -1;
    GLint page = -1;
};

const char *defineOf(GpuKind kind)
{
    switch (kind) {
    case GpuKind::Quad: return "QUAD";
    case GpuKind::Shadow: return "SHADOW";
    case GpuKind::Sprite: return "SPRITE";
    case GpuKind::Image: return "IMAGE";
    case GpuKind::Underline: return "UNDERLINE";
    }
    return "";
}

// One stage of a kind: atrament.glsl after its version, precision and defines.
GLuint compile(GLenum stage, GpuKind kind, std::string *error)
{
    const std::string header = std::string("#version 300 es\nprecision highp float;\nprecision highp int;\n"
                                           "precision highp sampler2D;\n#define ")
                               + (stage == GL_VERTEX_SHADER ? "VERTEX" : "FRAGMENT") + "\n#define " + defineOf(kind)
                               + "\n";
    const char *sources[2] = {header.c_str(), kAtramentGlsl};
    const GLuint shader = glCreateShader(stage);
    glShaderSource(shader, 2, sources, nullptr);
    glCompileShader(shader);
    GLint ok = GL_FALSE;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &ok);
    if (ok)
        return shader;
    char log[1024] = {};
    glGetShaderInfoLog(shader, sizeof log, nullptr, log);
    *error = std::string(defineOf(kind)) + (stage == GL_VERTEX_SHADER ? " vertex: " : " fragment: ") + log;
    glDeleteShader(shader);
    return 0;
}

Program link(GpuKind kind, std::string *error)
{
    const GLuint vertex = compile(GL_VERTEX_SHADER, kind, error);
    const GLuint fragment = vertex ? compile(GL_FRAGMENT_SHADER, kind, error) : 0;
    Program p;
    if (!fragment) {
        glDeleteShader(vertex);
        return p;
    }
    p.id = glCreateProgram();
    glAttachShader(p.id, vertex);
    glAttachShader(p.id, fragment);
    glLinkProgram(p.id);
    glDeleteShader(vertex);
    glDeleteShader(fragment);
    GLint ok = GL_FALSE;
    glGetProgramiv(p.id, GL_LINK_STATUS, &ok);
    if (!ok) {
        char log[1024] = {};
        glGetProgramInfoLog(p.id, sizeof log, nullptr, log);
        *error = std::string(defineOf(kind)) + " link: " + log;
        glDeleteProgram(p.id);
        p.id = 0;
        return p;
    }
    p.scale = glGetUniformLocation(p.id, "scale");
    p.offset = glGetUniformLocation(p.id, "offset");
    p.opacity = glGetUniformLocation(p.id, "opacity");
    p.page = glGetUniformLocation(p.id, "page");
    return p;
}

// A texture sampled with texelFetch only (no filtering, no mipmaps: complete at level 0).
TextureName makeTexture(int width, int height, AtlasKind kind, const void *pixels)
{
    GLuint id = 0;
    glGenTextures(1, &id);
    glBindTexture(GL_TEXTURE_2D, id);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    glPixelStorei(GL_UNPACK_ROW_LENGTH, 0);
    const bool alpha = kind == AtlasKind::Alpha;
    glTexImage2D(GL_TEXTURE_2D, 0, alpha ? GL_R8 : GL_RGBA8, std::max(1, width), std::max(1, height), 0,
                 alpha ? GL_RED : GL_RGBA, GL_UNSIGNED_BYTE, pixels);
    return TextureName(id);
}

} // namespace

struct WebGl2Renderer::State {
    bool valid = false;
    std::string error;
    std::uint64_t frameNumber = 0;
    std::array<Program, kGpuKinds> programs;
    VertexArrayName vertexArray;
    BufferName corners, instances;
    std::size_t instancesSize = 0;
    TextureName emptyAlpha, emptyColor;

    struct PageMirror : pagesync::PageCopy {
        TextureName texture;
    };
    std::array<std::vector<PageMirror>, 2> pages; // the atlas, the path atlas
    struct PictureMirror : pagesync::PictureCopy {
        TextureName texture;
    };
    std::unordered_map<std::uint64_t, PictureMirror> pictures;

    ~State()
    {
        for (const Program &p : programs)
            if (p.id)
                glDeleteProgram(p.id);
    }

    bool build();
    std::size_t uploadWhole(PageMirror &m, const AtlasPage &page);
    std::size_t uploadDirty(PageMirror &m, const AtlasPage &page);
    std::size_t syncAtlas(int slot, Atlas &atlas);
    std::size_t syncPictures(const GpuFrame &frame);
    GLuint textureOf(const GpuBatch &batch) const;
    void uploadInstances(const GpuFrame &frame);
    void draw(const GpuFrame &frame, GLuint framebuffer, Color clear, float opacity, Stats &stats);
};

bool WebGl2Renderer::State::build()
{
    for (int k = 0; k < kGpuKinds; ++k) {
        programs[std::size_t(k)] = link(GpuKind(k), &error);
        if (!programs[std::size_t(k)].id)
            return false;
    }
    GLuint id = 0;
    glGenVertexArrays(1, &id);
    vertexArray = VertexArrayName(id);
    glGenBuffers(1, &id);
    corners = BufferName(id);
    glGenBuffers(1, &id);
    instances = BufferName(id);
    glBindVertexArray(vertexArray.id);
    static const float unitSquare[8] = {0, 0, 1, 0, 0, 1, 1, 1};
    glBindBuffer(GL_ARRAY_BUFFER, corners.id);
    glBufferData(GL_ARRAY_BUFFER, sizeof unitSquare, unitSquare, GL_STATIC_DRAW);
    glEnableVertexAttribArray(0);
    glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 0, nullptr);
    for (GLuint a = 1; a <= kMaxVec4s; ++a)
        glVertexAttribDivisor(a, 1);
    glBindVertexArray(0);
    // What a batch whose texture could not be made samples: nothing.
    const std::uint8_t zero[4] = {};
    emptyAlpha = makeTexture(1, 1, AtlasKind::Alpha, zero);
    emptyColor = makeTexture(1, 1, AtlasKind::Color, zero);
    return glGetError() == GL_NO_ERROR;
}

// A new texture for the page (its size or kind changed, or it was cleaned by another renderer).
std::size_t WebGl2Renderer::State::uploadWhole(PageMirror &m, const AtlasPage &page)
{
    const bool complete = pagesync::complete(page);
    m.texture = makeTexture(page.width, page.height, page.kind, complete ? page.pixels.data() : nullptr);
    return complete ? page.pixels.size() : 0;
}

// The page's dirty rectangle into its texture (rows of the page's stride: no copy).
std::size_t WebGl2Renderer::State::uploadDirty(PageMirror &m, const AtlasPage &page)
{
    const std::optional<pagesync::TexelRect> r = pagesync::dirtyRect(page);
    if (!r)
        return 0;
    glBindTexture(GL_TEXTURE_2D, m.texture.id);
    glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
    glPixelStorei(GL_UNPACK_ROW_LENGTH, page.width);
    const bool alpha = page.kind == AtlasKind::Alpha;
    glTexSubImage2D(GL_TEXTURE_2D, 0, r->x, r->y, r->width, r->height, alpha ? GL_RED : GL_RGBA, GL_UNSIGNED_BYTE,
                    page.pixels.data() + r->start(page));
    glPixelStorei(GL_UNPACK_ROW_LENGTH, 0);
    return std::size_t(r->width) * std::size_t(r->height) * std::size_t(page.bytesPerPixel());
}

std::size_t WebGl2Renderer::State::syncAtlas(int slot, Atlas &atlas)
{
    return pagesync::sync(
            pages[std::size_t(slot)], atlas,
            [this](PageMirror &m, const AtlasPage &page) { return uploadWhole(m, page); },
            [this](PageMirror &m, const AtlasPage &page) { return uploadDirty(m, page); });
}

std::size_t WebGl2Renderer::State::syncPictures(const GpuFrame &frame)
{
    return pagesync::syncPictures(pictures, frame, frameNumber, [](PictureMirror &m, const ImageData &image) {
        m.texture = makeTexture(image.width, image.height, AtlasKind::Color, image.pixels.data());
        return image.pixels.size() * sizeof(Pixel);
    });
}

// The texture a batch samples (one that could not be made: an empty one, nothing to sample).
GLuint WebGl2Renderer::State::textureOf(const GpuBatch &batch) const
{
    GLuint id = 0;
    if (batch.texture.source == GpuTexture::Source::Picture) {
        if (auto it = pictures.find(batch.texture.image); it != pictures.end())
            id = it->second.texture.id;
    } else if (batch.texture.source != GpuTexture::Source::None) {
        const auto &mirrors = pages[batch.texture.source == GpuTexture::Source::Atlas ? 0 : 1];
        if (batch.texture.page < mirrors.size())
            id = mirrors[batch.texture.page].texture.id;
    }
    if (id)
        return id;
    return batch.kind == GpuKind::Sprite ? emptyAlpha.id : emptyColor.id;
}

void WebGl2Renderer::State::uploadInstances(const GpuFrame &frame)
{
    glBindBuffer(GL_ARRAY_BUFFER, instances.id);
    if (frame.instances.size() > instancesSize) {
        instancesSize = std::max(frame.instances.size(), instancesSize * 2);
        glBufferData(GL_ARRAY_BUFFER, GLsizeiptr(instancesSize), nullptr, GL_STREAM_DRAW);
    }
    if (!frame.instances.empty())
        glBufferSubData(GL_ARRAY_BUFFER, 0, GLsizeiptr(frame.instances.size()), frame.instances.data());
}

// `framebuffer` cleared to `clear` (premultiplied, as the CPU renderer's), then one instanced draw
// per batch, its instances' vec4s pointed at where the batch's start in the buffer.
void WebGl2Renderer::State::draw(const GpuFrame &frame, GLuint framebuffer, Color clear, float opacity, Stats &stats)
{
    glBindFramebuffer(GL_FRAMEBUFFER, framebuffer);
    glViewport(0, 0, std::max(1, frame.width), std::max(1, frame.height));
    glDisable(GL_DEPTH_TEST);
    glDisable(GL_SCISSOR_TEST);
    glDisable(GL_CULL_FACE);
    const float a = std::clamp(clear.a, 0.0f, 1.0f);
    const auto c = [a](float v) { return std::clamp(v, 0.0f, 1.0f) * a; };
    glClearColor(c(clear.r), c(clear.g), c(clear.b), a);
    glClear(GL_COLOR_BUFFER_BIT);
    glEnable(GL_BLEND);
    glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA); // premultiplied source-over
    glBindVertexArray(vertexArray.id);
    glBindBuffer(GL_ARRAY_BUFFER, instances.id);
    glActiveTexture(GL_TEXTURE0);
    const float w = float(std::max(1, frame.width));
    const float h = float(std::max(1, frame.height));
    int current = -1;
    int enabled = 0;
    for (const GpuBatch &batch : frame.batches) {
        const GpuKindLayout &layout = gpuKindLayout(batch.kind);
        if (int(batch.kind) != current) {
            current = int(batch.kind);
            const Program &p = programs[std::size_t(current)];
            glUseProgram(p.id);
            glUniform2f(p.scale, 2 / w, -2 / h);
            glUniform2f(p.offset, -1, 1);
            glUniform1f(p.opacity, std::clamp(opacity, 0.0f, 1.0f));
            glUniform1i(p.page, 0);
            for (int v = enabled; v < layout.vec4s; ++v)
                glEnableVertexAttribArray(GLuint(1 + v));
            for (int v = layout.vec4s; v < enabled; ++v)
                glDisableVertexAttribArray(GLuint(1 + v));
            enabled = layout.vec4s;
        }
        if (layout.textured)
            glBindTexture(GL_TEXTURE_2D, textureOf(batch));
        for (int v = 0; v < layout.vec4s; ++v)
            glVertexAttribPointer(GLuint(1 + v), 4, GL_FLOAT, GL_FALSE, GLsizei(layout.stride),
                                  reinterpret_cast<const void *>(batch.offset + std::size_t(v) * 4 * sizeof(float)));
        glDrawArraysInstanced(GL_TRIANGLE_STRIP, 0, 4, GLsizei(batch.count));
        ++stats.batches;
        stats.instances += batch.count;
    }
    glBindVertexArray(0);
}

WebGl2Renderer::WebGl2Renderer() : m_state(std::make_unique<State>())
{
    m_state->valid = m_state->build();
    if (!m_state->valid && m_state->error.empty())
        m_state->error = "a GL error while making the renderer's objects";
}

WebGl2Renderer::~WebGl2Renderer() = default;

bool WebGl2Renderer::isValid() const
{
    return m_state->valid;
}

std::string WebGl2Renderer::error() const
{
    return m_state->error;
}

void WebGl2Renderer::render(const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas, unsigned framebuffer, Color clear,
                            float opacity)
{
    State &s = *m_state;
    m_stats = {};
    if (!s.valid)
        return;
    ++s.frameNumber;
    m_stats.uploadedBytes = s.syncAtlas(0, atlas) + s.syncAtlas(1, pathAtlas) + s.syncPictures(frame);
    s.uploadInstances(frame);
    s.draw(frame, GLuint(framebuffer), clear, opacity, m_stats);
    m_stats.textures = s.pictures.size();
    for (const auto &mirrors : s.pages)
        m_stats.textures += std::size_t(std::count_if(mirrors.begin(), mirrors.end(),
                                                      [](const State::PageMirror &m) { return m.texture.id != 0; }));
}

// ---- offscreen

std::optional<std::vector<Pixel>> renderToPixels(WebGl2Renderer &renderer, const GpuFrame &frame, Atlas &atlas,
                                                 Atlas &pathAtlas, Color clear, float opacity)
{
    const int w = frame.width;
    const int h = frame.height;
    if (w <= 0 || h <= 0 || !renderer.isValid())
        return std::nullopt;
    const TextureName target = makeTexture(w, h, AtlasKind::Color, nullptr);
    GLuint id = 0;
    glGenFramebuffers(1, &id);
    const FramebufferName framebuffer(id);
    glBindFramebuffer(GL_FRAMEBUFFER, framebuffer.id);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, target.id, 0);
    if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE)
        return std::nullopt;
    renderer.render(frame, atlas, pathAtlas, framebuffer.id, clear, opacity);
    std::vector<Pixel> pixels(std::size_t(w) * std::size_t(h));
    glBindFramebuffer(GL_FRAMEBUFFER, framebuffer.id);
    glPixelStorei(GL_PACK_ALIGNMENT, 1);
    glReadPixels(0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, pixels.data());
    glBindFramebuffer(GL_FRAMEBUFFER, 0);
    if (glGetError() != GL_NO_ERROR)
        return std::nullopt;
    // GL's rows from the bottom (device y down is clip y up): the top row first, as RasterTarget.
    for (int y = 0; y < h / 2; ++y)
        std::swap_ranges(pixels.begin() + std::ptrdiff_t(y) * w, pixels.begin() + std::ptrdiff_t(y + 1) * w,
                         pixels.begin() + std::ptrdiff_t(h - 1 - y) * w);
    return pixels;
}

// ---- a canvas

#if defined(__EMSCRIPTEN__)

std::unique_ptr<WebGl2Surface> WebGl2Surface::create(const std::string &selector, std::string *error)
{
    const auto fail = [error](std::string why) -> std::unique_ptr<WebGl2Surface> {
        if (error)
            *error = std::move(why);
        return nullptr;
    };
    EmscriptenWebGLContextAttributes attributes;
    emscripten_webgl_init_context_attributes(&attributes);
    attributes.majorVersion = 2;
    attributes.minorVersion = 0;
    attributes.alpha = true;
    attributes.premultipliedAlpha = true; // the frames are premultiplied, as the CPU renderer's
    attributes.antialias = false;
    attributes.depth = false;
    attributes.stencil = false;
    attributes.preserveDrawingBuffer = false;
    const EMSCRIPTEN_WEBGL_CONTEXT_HANDLE context = emscripten_webgl_create_context(selector.c_str(), &attributes);
    if (!context)
        return fail("no WebGL2 context on " + selector);
    if (emscripten_webgl_make_context_current(context) != EMSCRIPTEN_RESULT_SUCCESS) {
        emscripten_webgl_destroy_context(context);
        return fail("the WebGL2 context could not be made current");
    }
    std::unique_ptr<WebGl2Surface> s(new WebGl2Surface);
    s->m_selector = selector;
    s->m_context = context;
    s->m_renderer = std::make_unique<WebGl2Renderer>();
    if (!s->m_renderer->isValid())
        return fail("the WebGL2 shaders did not build: " + s->m_renderer->error());
    return s;
}

WebGl2Surface::~WebGl2Surface()
{
    if (!m_context)
        return;
    emscripten_webgl_make_context_current(EMSCRIPTEN_WEBGL_CONTEXT_HANDLE(m_context));
    m_renderer.reset(); // (its GL objects deleted while the context is current)
    emscripten_webgl_destroy_context(EMSCRIPTEN_WEBGL_CONTEXT_HANDLE(m_context));
}

bool WebGl2Surface::present(const Scene &scene, Atlas &atlas, int width, int height, Color clear)
{
    const auto context = EMSCRIPTEN_WEBGL_CONTEXT_HANDLE(m_context);
    if (emscripten_is_webgl_context_lost(context))
        return false;
    emscripten_webgl_make_context_current(context);
    width = std::max(1, width);
    height = std::max(1, height);
    if (width != m_width || height != m_height) {
        emscripten_set_canvas_element_size(m_selector.c_str(), width, height);
        m_width = width;
        m_height = height;
    }
    const GpuFrame frame = m_builder.build(scene, atlas, width, height);
    m_renderer->render(frame, atlas, m_builder.pathAtlas(), 0, clear); // (shown when the task returns)
    return true;
}

#endif

} // namespace brulion::atrament
