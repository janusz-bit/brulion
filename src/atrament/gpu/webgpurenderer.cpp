#include "webgpurenderer.h"

#include <webgpu/webgpu.h>
#if __has_include(<webgpu/wgpu.h>)
#include <webgpu/wgpu.h> // wgpu-native: wgpuDevicePoll
#define ATRAMENT_WGPU_NATIVE 1
#endif

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <string_view>
#include <unordered_map>
#include <utility>

namespace brulion::atrament {

extern const char *const kAtramentWgsl; // atrament.wgsl, compiled in (CMake: atramentwgsl.cpp)

namespace {

constexpr int kKinds = 5;
// Pictures not drawn for this many frames lose their textures.
constexpr std::uint64_t kPictureIdleFrames = 120;

WGPUStringView view(std::string_view s)
{
    return {s.data(), s.size()};
}

std::string text(WGPUStringView s)
{
    if (!s.data)
        return {};
    return s.length == WGPU_STRLEN ? std::string(s.data) : std::string(s.data, s.length);
}

struct KindInfo {
    const char *vertex;
    const char *fragment;
    std::uint64_t stride;
    int vec4s; // per-instance attributes, locations 1…
    bool textured;
};

const KindInfo &kindInfo(GpuKind kind)
{
    static const KindInfo kinds[kKinds] = {
            {"quadVertex", "quadFragment", sizeof(GpuQuadInstance), int(sizeof(GpuQuadInstance) / 16), false},
            {"shadowVertex", "shadowFragment", sizeof(GpuShadowInstance), int(sizeof(GpuShadowInstance) / 16), false},
            {"spriteVertex", "spriteFragment", sizeof(GpuSpriteInstance), int(sizeof(GpuSpriteInstance) / 16), true},
            {"imageVertex", "imageFragment", sizeof(GpuImageInstance), int(sizeof(GpuImageInstance) / 16), true},
            {"underlineVertex", "underlineFragment", sizeof(GpuUnderlineInstance),
             int(sizeof(GpuUnderlineInstance) / 16), false},
    };
    return kinds[int(kind)];
}

template<typename T, void (*Release)(T)>
struct Handle {
    T value = nullptr;
    Handle() = default;
    explicit Handle(T v) : value(v) { }
    Handle(Handle &&o) noexcept : value(std::exchange(o.value, nullptr)) { }
    Handle &operator=(Handle &&o) noexcept
    {
        if (this != &o) {
            reset();
            value = std::exchange(o.value, nullptr);
        }
        return *this;
    }
    Handle(const Handle &) = delete;
    Handle &operator=(const Handle &) = delete;
    ~Handle() { reset(); }
    void reset(T v = nullptr)
    {
        if (value)
            Release(value);
        value = v;
    }
    T get() const { return value; }
    explicit operator bool() const { return value != nullptr; }
};

using Buffer = Handle<WGPUBuffer, wgpuBufferRelease>;
using Texture = Handle<WGPUTexture, wgpuTextureRelease>;
using TextureView = Handle<WGPUTextureView, wgpuTextureViewRelease>;
using BindGroup = Handle<WGPUBindGroup, wgpuBindGroupRelease>;
using BindGroupLayout = Handle<WGPUBindGroupLayout, wgpuBindGroupLayoutRelease>;
using PipelineLayout = Handle<WGPUPipelineLayout, wgpuPipelineLayoutRelease>;
using RenderPipeline = Handle<WGPURenderPipeline, wgpuRenderPipelineRelease>;
using ShaderModule = Handle<WGPUShaderModule, wgpuShaderModuleRelease>;

} // namespace

// ---- the device

struct WebGpuDevice::Handles {
    WGPUInstance instance = nullptr;
    WGPUAdapter adapter = nullptr;
    WGPUDevice device = nullptr;
    WGPUQueue queue = nullptr;

    // Lets callbacks run until `done` holds (native: wgpu-native polls the device; Dawn and the
    // browser deliver through ProcessEvents).
    void waitUntil(const std::function<bool()> &done)
    {
        for (int spins = 0; !done() && spins < 1000000; ++spins) {
#if defined(ATRAMENT_WGPU_NATIVE)
            if (device)
                wgpuDevicePoll(device, true, nullptr);
#endif
            wgpuInstanceProcessEvents(instance);
        }
    }
};

WebGpuDevice::WebGpuDevice() : m_handles(std::make_unique<Handles>()) { }

WebGpuDevice::~WebGpuDevice()
{
    if (m_handles->queue)
        wgpuQueueRelease(m_handles->queue);
    if (m_handles->device)
        wgpuDeviceRelease(m_handles->device);
    if (m_handles->adapter)
        wgpuAdapterRelease(m_handles->adapter);
    if (m_handles->instance)
        wgpuInstanceRelease(m_handles->instance);
}

std::unique_ptr<WebGpuDevice> WebGpuDevice::create(std::string *error)
{
    auto fail = [error](std::string why) -> std::unique_ptr<WebGpuDevice> {
        if (error)
            *error = std::move(why);
        return nullptr;
    };
    std::unique_ptr<WebGpuDevice> d(new WebGpuDevice);
    Handles &h = *d->m_handles;
    WGPUInstanceDescriptor instanceDescriptor = WGPU_INSTANCE_DESCRIPTOR_INIT;
#if defined(ATRAMENT_WGPU_NATIVE)
    // BRULION_WEBGPU_BACKEND=vulkan|gl limits wgpu-native to one backend (tests, a driver to avoid).
    WGPUInstanceExtras extras = {};
    extras.chain.sType = WGPUSType(WGPUSType_InstanceExtras);
    if (const char *backend = std::getenv("BRULION_WEBGPU_BACKEND")) {
        const std::string_view b(backend);
        extras.backends = b == "gl" ? WGPUInstanceBackend_GL : b == "vulkan" ? WGPUInstanceBackend_Vulkan : 0;
        instanceDescriptor.nextInChain = &extras.chain;
    }
#endif
    h.instance = wgpuCreateInstance(&instanceDescriptor);
    if (!h.instance)
        return fail("no WebGPU instance");

    struct Request {
        bool done = false;
        WGPUAdapter adapter = nullptr;
        WGPUDevice device = nullptr;
        std::string message;
    } request;
    WGPURequestAdapterOptions options = WGPU_REQUEST_ADAPTER_OPTIONS_INIT;
    options.powerPreference = WGPUPowerPreference_HighPerformance;
    WGPURequestAdapterCallbackInfo adapterCallback = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    adapterCallback.mode = WGPUCallbackMode_AllowProcessEvents;
    adapterCallback.callback = [](WGPURequestAdapterStatus status, WGPUAdapter adapter, WGPUStringView message,
                                  void *userdata1, void *) {
        auto *r = static_cast<Request *>(userdata1);
        r->done = true;
        if (status == WGPURequestAdapterStatus_Success)
            r->adapter = adapter;
        else
            r->message = text(message);
    };
    adapterCallback.userdata1 = &request;
    wgpuInstanceRequestAdapter(h.instance, &options, adapterCallback);
    h.waitUntil([&] { return request.done; });
    if (!request.adapter) {
        // No GPU: a software one (lavapipe, SwiftShader, WARP), which implementations offer only
        // when asked for — what a machine without a GPU (CI) draws with.
        request = {};
        options.forceFallbackAdapter = true;
        wgpuInstanceRequestAdapter(h.instance, &options, adapterCallback);
        h.waitUntil([&] { return request.done; });
    }
    if (!request.adapter)
        return fail("no WebGPU adapter: " + request.message);
    h.adapter = request.adapter;

    WGPUAdapterInfo info = WGPU_ADAPTER_INFO_INIT;
    if (wgpuAdapterGetInfo(h.adapter, &info) == WGPUStatus_Success) {
        d->m_adapterName = text(info.device);
        switch (info.backendType) {
        case WGPUBackendType_Vulkan: d->m_backendName = "Vulkan"; break;
        case WGPUBackendType_Metal: d->m_backendName = "Metal"; break;
        case WGPUBackendType_D3D12: d->m_backendName = "D3D12"; break;
        case WGPUBackendType_D3D11: d->m_backendName = "D3D11"; break;
        case WGPUBackendType_OpenGL: d->m_backendName = "OpenGL"; break;
        case WGPUBackendType_OpenGLES: d->m_backendName = "OpenGL ES"; break;
        case WGPUBackendType_WebGPU: d->m_backendName = "WebGPU"; break;
        default: d->m_backendName = "other"; break;
        }
        wgpuAdapterInfoFreeMembers(info);
    }

    request.done = false;
    WGPUDeviceDescriptor descriptor = WGPU_DEVICE_DESCRIPTOR_INIT;
    descriptor.label = view("atrament");
    descriptor.uncapturedErrorCallbackInfo.callback = [](const WGPUDevice *, WGPUErrorType, WGPUStringView message,
                                                         void *, void *) {
        std::fprintf(stderr, "atrament webgpu: %.*s\n", int(message.length == WGPU_STRLEN ? std::strlen(message.data)
                                                                                           : message.length),
                     message.data);
    };
    WGPURequestDeviceCallbackInfo deviceCallback = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    deviceCallback.mode = WGPUCallbackMode_AllowProcessEvents;
    deviceCallback.callback = [](WGPURequestDeviceStatus status, WGPUDevice device, WGPUStringView message,
                                 void *userdata1, void *) {
        auto *r = static_cast<Request *>(userdata1);
        r->done = true;
        if (status == WGPURequestDeviceStatus_Success)
            r->device = device;
        else
            r->message = text(message);
    };
    deviceCallback.userdata1 = &request;
    wgpuAdapterRequestDevice(h.adapter, &descriptor, deviceCallback);
    h.waitUntil([&] { return request.done; });
    if (!request.device)
        return fail("no WebGPU device: " + request.message);
    h.device = request.device;
    h.queue = wgpuDeviceGetQueue(h.device);
    return d;
}

// ---- the renderer

struct WebGpuRenderer::State {
    WGPUDevice device = nullptr;
    WGPUQueue queue = nullptr;
    WGPUTextureFormat format = WGPUTextureFormat_RGBA8Unorm;
    bool valid = false;
    std::uint64_t frameNumber = 0;

    BindGroupLayout plainLayout, texturedLayout;
    PipelineLayout plainPipelineLayout, texturedPipelineLayout;
    std::array<RenderPipeline, kKinds> pipelines;
    Buffer corners, globals, instances;
    std::uint64_t instancesSize = 0;
    BindGroup plainGroup;
    Texture emptyAlpha, emptyColor;
    TextureView emptyAlphaView, emptyColorView;
    BindGroup emptyAlphaGroup, emptyColorGroup;

    struct PageMirror {
        Texture texture;
        TextureView view;
        BindGroup group;
        bool copied = false;
        std::uint64_t revision = 0;
        int width = 0;
        int height = 0;
        AtlasKind kind = AtlasKind::Alpha;
    };
    std::array<std::vector<PageMirror>, 2> pages; // the atlas, the path atlas
    struct PictureMirror {
        Texture texture;
        TextureView view;
        BindGroup group;
        std::uint64_t lastUsed = 0;
    };
    std::unordered_map<std::uint64_t, PictureMirror> pictures;

    BindGroup texturedGroup(WGPUTextureView textureView)
    {
        WGPUBindGroupEntry entries[2] = {WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT};
        entries[0].binding = 0;
        entries[0].buffer = globals.get();
        entries[0].size = 32;
        entries[1].binding = 1;
        entries[1].textureView = textureView;
        WGPUBindGroupDescriptor d = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
        d.layout = texturedLayout.get();
        d.entryCount = 2;
        d.entries = entries;
        return BindGroup(wgpuDeviceCreateBindGroup(device, &d));
    }

    Texture texture(int width, int height, WGPUTextureFormat textureFormat)
    {
        WGPUTextureDescriptor d = WGPU_TEXTURE_DESCRIPTOR_INIT;
        d.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
        d.size = {std::uint32_t(std::max(1, width)), std::uint32_t(std::max(1, height)), 1};
        d.format = textureFormat;
        return Texture(wgpuDeviceCreateTexture(device, &d));
    }

    void write(WGPUTexture target, int x, int y, int width, int height, const std::uint8_t *data, int bytesPerRow,
               std::size_t size)
    {
        WGPUTexelCopyTextureInfo dest = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        dest.texture = target;
        dest.origin = {std::uint32_t(x), std::uint32_t(y), 0};
        WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
        layout.bytesPerRow = std::uint32_t(bytesPerRow);
        layout.rowsPerImage = std::uint32_t(height);
        const WGPUExtent3D extent = {std::uint32_t(width), std::uint32_t(height), 1};
        wgpuQueueWriteTexture(queue, &dest, data, size, &layout, &extent);
    }

    bool build();
    std::size_t syncAtlas(int slot, Atlas &atlas);
    std::size_t syncPictures(const GpuFrame &frame);
    WGPUBindGroup groupOf(const GpuBatch &batch) const;
};

bool WebGpuRenderer::State::build()
{
    WGPUShaderSourceWGSL wgsl = WGPU_SHADER_SOURCE_WGSL_INIT;
    wgsl.code = view(kAtramentWgsl);
    WGPUShaderModuleDescriptor moduleDescriptor = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
    moduleDescriptor.nextInChain = &wgsl.chain;
    moduleDescriptor.label = view("atrament.wgsl");
    const ShaderModule module(wgpuDeviceCreateShaderModule(device, &moduleDescriptor));
    if (!module)
        return false;

    // Group 0: the globals (binding 0) and, for sprites and images, a texture (binding 1).
    WGPUBindGroupLayoutEntry entries[2] = {WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT, WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT};
    entries[0].binding = 0;
    entries[0].visibility = WGPUShaderStage_Vertex | WGPUShaderStage_Fragment;
    entries[0].buffer.type = WGPUBufferBindingType_Uniform;
    entries[0].buffer.minBindingSize = 32;
    entries[1].binding = 1;
    entries[1].visibility = WGPUShaderStage_Fragment;
    entries[1].texture.sampleType = WGPUTextureSampleType_UnfilterableFloat;
    entries[1].texture.viewDimension = WGPUTextureViewDimension_2D;
    WGPUBindGroupLayoutDescriptor layoutDescriptor = WGPU_BIND_GROUP_LAYOUT_DESCRIPTOR_INIT;
    layoutDescriptor.entryCount = 1;
    layoutDescriptor.entries = entries;
    plainLayout.reset(wgpuDeviceCreateBindGroupLayout(device, &layoutDescriptor));
    layoutDescriptor.entryCount = 2;
    texturedLayout.reset(wgpuDeviceCreateBindGroupLayout(device, &layoutDescriptor));
    for (auto [layout, bindGroupLayout] : {std::pair{&plainPipelineLayout, plainLayout.get()},
                                           std::pair{&texturedPipelineLayout, texturedLayout.get()}}) {
        WGPUPipelineLayoutDescriptor d = WGPU_PIPELINE_LAYOUT_DESCRIPTOR_INIT;
        d.bindGroupLayoutCount = 1;
        d.bindGroupLayouts = &bindGroupLayout;
        layout->reset(wgpuDeviceCreatePipelineLayout(device, &d));
    }

    // Premultiplied source-over.
    WGPUBlendState blend = WGPU_BLEND_STATE_INIT;
    blend.color = {WGPUBlendOperation_Add, WGPUBlendFactor_One, WGPUBlendFactor_OneMinusSrcAlpha};
    blend.alpha = {WGPUBlendOperation_Add, WGPUBlendFactor_One, WGPUBlendFactor_OneMinusSrcAlpha};
    for (int k = 0; k < kKinds; ++k) {
        const KindInfo &info = kindInfo(GpuKind(k));
        WGPUVertexAttribute cornerAttribute = WGPU_VERTEX_ATTRIBUTE_INIT;
        cornerAttribute.format = WGPUVertexFormat_Float32x2;
        cornerAttribute.shaderLocation = 0;
        std::vector<WGPUVertexAttribute> attributes(std::size_t(info.vec4s), WGPU_VERTEX_ATTRIBUTE_INIT);
        for (int i = 0; i < info.vec4s; ++i) {
            attributes[std::size_t(i)].format = WGPUVertexFormat_Float32x4;
            attributes[std::size_t(i)].offset = std::uint64_t(i) * 16;
            attributes[std::size_t(i)].shaderLocation = std::uint32_t(i + 1);
        }
        WGPUVertexBufferLayout buffers[2] = {WGPU_VERTEX_BUFFER_LAYOUT_INIT, WGPU_VERTEX_BUFFER_LAYOUT_INIT};
        buffers[0].stepMode = WGPUVertexStepMode_Vertex;
        buffers[0].arrayStride = 2 * sizeof(float);
        buffers[0].attributeCount = 1;
        buffers[0].attributes = &cornerAttribute;
        buffers[1].stepMode = WGPUVertexStepMode_Instance;
        buffers[1].arrayStride = info.stride;
        buffers[1].attributeCount = attributes.size();
        buffers[1].attributes = attributes.data();

        WGPUColorTargetState target = WGPU_COLOR_TARGET_STATE_INIT;
        target.format = format;
        target.blend = &blend;
        target.writeMask = WGPUColorWriteMask_All;
        WGPUFragmentState fragment = WGPU_FRAGMENT_STATE_INIT;
        fragment.module = module.get();
        fragment.entryPoint = view(info.fragment);
        fragment.targetCount = 1;
        fragment.targets = &target;

        WGPURenderPipelineDescriptor d = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
        d.label = view(info.vertex);
        d.layout = info.textured ? texturedPipelineLayout.get() : plainPipelineLayout.get();
        d.vertex.module = module.get();
        d.vertex.entryPoint = view(info.vertex);
        d.vertex.bufferCount = 2;
        d.vertex.buffers = buffers;
        d.primitive.topology = WGPUPrimitiveTopology_TriangleStrip;
        d.fragment = &fragment;
        pipelines[std::size_t(k)].reset(wgpuDeviceCreateRenderPipeline(device, &d));
        if (!pipelines[std::size_t(k)])
            return false;
    }

    WGPUBufferDescriptor bd = WGPU_BUFFER_DESCRIPTOR_INIT;
    bd.usage = WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst;
    bd.size = 8 * sizeof(float);
    corners.reset(wgpuDeviceCreateBuffer(device, &bd));
    static const float unitSquare[8] = {0, 0, 1, 0, 0, 1, 1, 1};
    wgpuQueueWriteBuffer(queue, corners.get(), 0, unitSquare, sizeof unitSquare);
    bd.usage = WGPUBufferUsage_Uniform | WGPUBufferUsage_CopyDst;
    bd.size = 32;
    globals.reset(wgpuDeviceCreateBuffer(device, &bd));

    WGPUBindGroupEntry entry = WGPU_BIND_GROUP_ENTRY_INIT;
    entry.binding = 0;
    entry.buffer = globals.get();
    entry.size = 32;
    WGPUBindGroupDescriptor gd = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    gd.layout = plainLayout.get();
    gd.entryCount = 1;
    gd.entries = &entry;
    plainGroup.reset(wgpuDeviceCreateBindGroup(device, &gd));

    // What a batch whose texture could not be made samples: nothing.
    emptyAlpha = texture(1, 1, WGPUTextureFormat_R8Unorm);
    emptyColor = texture(1, 1, WGPUTextureFormat_RGBA8Unorm);
    const std::uint8_t zeros[4] = {};
    write(emptyAlpha.get(), 0, 0, 1, 1, zeros, 1, 1);
    write(emptyColor.get(), 0, 0, 1, 1, zeros, 4, 4);
    emptyAlphaView.reset(wgpuTextureCreateView(emptyAlpha.get(), nullptr));
    emptyColorView.reset(wgpuTextureCreateView(emptyColor.get(), nullptr));
    emptyAlphaGroup = texturedGroup(emptyAlphaView.get());
    emptyColorGroup = texturedGroup(emptyColorView.get());
    return plainGroup && emptyAlphaGroup && emptyColorGroup;
}

// Copies what changed in `atlas` since this renderer's last copy of each page — the dirty
// rectangle, or the whole page when another renderer cleaned it since or its size or kind changed
// — and marks the pages clean (as QRhiRenderer::syncAtlas). Returns the bytes uploaded.
std::size_t WebGpuRenderer::State::syncAtlas(int slot, Atlas &atlas)
{
    std::vector<PageMirror> &mirrors = pages[std::size_t(slot)];
    const std::vector<AtlasPage> &atlasPages = atlas.pages();
    if (mirrors.size() < atlasPages.size())
        mirrors.resize(atlasPages.size());
    std::size_t uploaded = 0;
    for (std::uint32_t i = 0; i < atlasPages.size(); ++i) {
        const AtlasPage &page = atlasPages[i];
        PageMirror &m = mirrors[i];
        if (m.copied && m.revision == page.revision && m.width == page.width && m.height == page.height)
            continue;
        const int bpp = page.bytesPerPixel();
        const bool complete
                = page.pixels.size() >= std::size_t(page.width) * std::size_t(page.height) * std::size_t(bpp);
        const bool whole = !m.copied || m.width != page.width || m.height != page.height || m.kind != page.kind
                           || m.revision < page.cleanRevision;
        if (whole) {
            m.texture = texture(page.width, page.height,
                                page.kind == AtlasKind::Alpha ? WGPUTextureFormat_R8Unorm : WGPUTextureFormat_RGBA8Unorm);
            m.view.reset(wgpuTextureCreateView(m.texture.get(), nullptr));
            m.group = texturedGroup(m.view.get());
            if (complete && page.width > 0 && page.height > 0) {
                write(m.texture.get(), 0, 0, page.width, page.height, page.pixels.data(), page.width * bpp,
                      page.pixels.size());
                uploaded += page.pixels.size();
            }
        } else if (complete) {
            const auto clampTo = [](float v, int hi) { return std::clamp(int(std::floor(v)), 0, hi); };
            const int x = clampTo(page.dirty.left(), page.width);
            const int y = clampTo(page.dirty.top(), page.height);
            const int w = std::clamp(int(std::ceil(page.dirty.right())), x, page.width) - x;
            const int h = std::clamp(int(std::ceil(page.dirty.bottom())), y, page.height) - y;
            if (w > 0 && h > 0) {
                // The rows of the page from the rectangle's first texel on (rows of the page's
                // stride: no copy).
                const std::size_t start = (std::size_t(y) * std::size_t(page.width) + std::size_t(x)) * std::size_t(bpp);
                write(m.texture.get(), x, y, w, h, page.pixels.data() + start, page.width * bpp,
                      page.pixels.size() - start);
                uploaded += std::size_t(w) * std::size_t(h) * std::size_t(bpp);
            }
        }
        m.copied = true;
        m.revision = page.revision;
        m.width = page.width;
        m.height = page.height;
        m.kind = page.kind;
        atlas.markClean(i);
    }
    return uploaded;
}

std::size_t WebGpuRenderer::State::syncPictures(const GpuFrame &frame)
{
    std::size_t uploaded = 0;
    for (const std::shared_ptr<const ImageData> &image : frame.pictures) {
        PictureMirror &m = pictures[image->id];
        m.lastUsed = frameNumber;
        if (m.texture || image->width <= 0 || image->height <= 0)
            continue;
        m.texture = texture(image->width, image->height, WGPUTextureFormat_RGBA8Unorm);
        m.view.reset(wgpuTextureCreateView(m.texture.get(), nullptr));
        m.group = texturedGroup(m.view.get());
        const std::size_t bytes = image->pixels.size() * sizeof(Pixel);
        write(m.texture.get(), 0, 0, image->width, image->height,
              reinterpret_cast<const std::uint8_t *>(image->pixels.data()), image->width * 4, bytes);
        uploaded += bytes;
    }
    for (auto it = pictures.begin(); it != pictures.end();) {
        if (frameNumber - it->second.lastUsed > kPictureIdleFrames)
            it = pictures.erase(it);
        else
            ++it;
    }
    return uploaded;
}

WGPUBindGroup WebGpuRenderer::State::groupOf(const GpuBatch &batch) const
{
    WGPUBindGroup group = nullptr;
    switch (batch.texture.source) {
    case GpuTexture::Source::None: return plainGroup.get();
    case GpuTexture::Source::Atlas:
    case GpuTexture::Source::PathAtlas: {
        const auto &mirrors = pages[batch.texture.source == GpuTexture::Source::Atlas ? 0 : 1];
        if (batch.texture.page < mirrors.size())
            group = mirrors[batch.texture.page].group.get();
        break;
    }
    case GpuTexture::Source::Picture: {
        auto it = pictures.find(batch.texture.image);
        if (it != pictures.end())
            group = it->second.group.get();
        break;
    }
    }
    // A texture that could not be made: nothing to sample.
    if (!group)
        group = batch.kind == GpuKind::Sprite ? emptyAlphaGroup.get() : emptyColorGroup.get();
    return group;
}

WebGpuRenderer::WebGpuRenderer(WebGpuDevice &device, std::uint32_t format)
    : m_state(std::make_unique<State>())
{
    m_state->device = device.handles().device;
    m_state->queue = device.handles().queue;
    if (format)
        m_state->format = WGPUTextureFormat(format);
    m_state->valid = m_state->build();
}

WebGpuRenderer::~WebGpuRenderer() = default;

bool WebGpuRenderer::isValid() const
{
    return m_state->valid;
}

void WebGpuRenderer::render(const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas, void *targetView, Color clear,
                            float opacity)
{
    State &s = *m_state;
    m_stats = {};
    if (!s.valid)
        return;
    ++s.frameNumber;
    m_stats.uploadedBytes = s.syncAtlas(0, atlas) + s.syncAtlas(1, pathAtlas) + s.syncPictures(frame);

    // Device pixels → clip space; the opacity.
    const float w = float(std::max(1, frame.width));
    const float h = float(std::max(1, frame.height));
    const float globals[8] = {2 / w, -2 / h, -1, 1, std::clamp(opacity, 0.0f, 1.0f), 0, 0, 0};
    wgpuQueueWriteBuffer(s.queue, s.globals.get(), 0, globals, sizeof globals);
    if (!frame.instances.empty()) {
        const std::uint64_t needed = (frame.instances.size() + 3) & ~std::uint64_t(3);
        if (needed > s.instancesSize) {
            WGPUBufferDescriptor bd = WGPU_BUFFER_DESCRIPTOR_INIT;
            bd.usage = WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst;
            bd.size = std::max<std::uint64_t>(needed, s.instancesSize * 2);
            s.instances.reset(wgpuDeviceCreateBuffer(s.device, &bd));
            s.instancesSize = bd.size;
        }
        wgpuQueueWriteBuffer(s.queue, s.instances.get(), 0, frame.instances.data(), frame.instances.size());
    }

    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(s.device, nullptr);
    // The target holds premultiplied colour, as the CPU renderer's.
    const double a = std::clamp(double(clear.a), 0.0, 1.0);
    const auto c = [a](float v) { return std::clamp(double(v), 0.0, 1.0) * a; };
    WGPURenderPassColorAttachment attachment = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    attachment.view = static_cast<WGPUTextureView>(targetView);
    attachment.loadOp = WGPULoadOp_Clear;
    attachment.storeOp = WGPUStoreOp_Store;
    attachment.clearValue = {c(clear.r), c(clear.g), c(clear.b), a};
    WGPURenderPassDescriptor pd = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    pd.colorAttachmentCount = 1;
    pd.colorAttachments = &attachment;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &pd);
    int current = -1;
    WGPUBindGroup bound = nullptr;
    wgpuRenderPassEncoderSetVertexBuffer(pass, 0, s.corners.get(), 0, 8 * sizeof(float));
    for (const GpuBatch &batch : frame.batches) {
        if (int(batch.kind) != current) {
            current = int(batch.kind);
            wgpuRenderPassEncoderSetPipeline(pass, s.pipelines[std::size_t(current)].get());
            bound = nullptr;
        }
        const WGPUBindGroup group = s.groupOf(batch);
        if (group != bound) {
            wgpuRenderPassEncoderSetBindGroup(pass, 0, group, 0, nullptr);
            bound = group;
        }
        wgpuRenderPassEncoderSetVertexBuffer(pass, 1, s.instances.get(), batch.offset,
                                             std::uint64_t(batch.count) * kindInfo(batch.kind).stride);
        wgpuRenderPassEncoderDraw(pass, 4, batch.count, 0, 0);
        ++m_stats.batches;
        m_stats.instances += batch.count;
    }
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, nullptr);
    wgpuQueueSubmit(s.queue, 1, &commands);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
    m_stats.textures = s.pictures.size();
    for (const auto &mirrors : s.pages)
        for (const auto &m : mirrors)
            m_stats.textures += m.texture ? 1 : 0;
}

// ---- offscreen

std::optional<std::vector<Pixel>> renderToPixels(WebGpuDevice &device, WebGpuRenderer &renderer,
                                                 const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas, Color clear,
                                                 float opacity)
{
    WebGpuDevice::Handles &h = device.handles();
    const int w = frame.width;
    const int ht = frame.height;
    if (w <= 0 || ht <= 0 || !renderer.isValid())
        return std::nullopt;
    WGPUTextureDescriptor td = WGPU_TEXTURE_DESCRIPTOR_INIT;
    td.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_CopySrc;
    td.size = {std::uint32_t(w), std::uint32_t(ht), 1};
    td.format = WGPUTextureFormat_RGBA8Unorm;
    const Texture target(wgpuDeviceCreateTexture(h.device, &td));
    const TextureView targetView(wgpuTextureCreateView(target.get(), nullptr));
    renderer.render(frame, atlas, pathAtlas, targetView.get(), clear, opacity);

    const std::uint32_t rowBytes = (std::uint32_t(w) * 4 + 255) & ~255u; // copies align rows to 256 bytes
    WGPUBufferDescriptor bd = WGPU_BUFFER_DESCRIPTOR_INIT;
    bd.usage = WGPUBufferUsage_CopyDst | WGPUBufferUsage_MapRead;
    bd.size = std::uint64_t(rowBytes) * std::uint64_t(ht);
    const Buffer readback(wgpuDeviceCreateBuffer(h.device, &bd));
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(h.device, nullptr);
    WGPUTexelCopyTextureInfo source = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    source.texture = target.get();
    WGPUTexelCopyBufferInfo destination = WGPU_TEXEL_COPY_BUFFER_INFO_INIT;
    destination.buffer = readback.get();
    destination.layout.bytesPerRow = rowBytes;
    destination.layout.rowsPerImage = std::uint32_t(ht);
    const WGPUExtent3D extent = {std::uint32_t(w), std::uint32_t(ht), 1};
    wgpuCommandEncoderCopyTextureToBuffer(encoder, &source, &destination, &extent);
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, nullptr);
    wgpuQueueSubmit(h.queue, 1, &commands);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);

    struct Map {
        bool done = false;
        bool ok = false;
    } map;
    WGPUBufferMapCallbackInfo callback = WGPU_BUFFER_MAP_CALLBACK_INFO_INIT;
    callback.mode = WGPUCallbackMode_AllowProcessEvents;
    callback.callback = [](WGPUMapAsyncStatus status, WGPUStringView, void *userdata1, void *) {
        auto *m = static_cast<Map *>(userdata1);
        m->done = true;
        m->ok = status == WGPUMapAsyncStatus_Success;
    };
    callback.userdata1 = &map;
    wgpuBufferMapAsync(readback.get(), WGPUMapMode_Read, 0, bd.size, callback);
    h.waitUntil([&] { return map.done; });
    if (!map.ok)
        return std::nullopt;
    const auto *bytes = static_cast<const std::uint8_t *>(wgpuBufferGetConstMappedRange(readback.get(), 0, bd.size));
    std::vector<Pixel> pixels(std::size_t(w) * std::size_t(ht));
    for (int y = 0; y < ht; ++y)
        std::memcpy(pixels.data() + std::size_t(y) * std::size_t(w), bytes + std::size_t(y) * rowBytes,
                    std::size_t(w) * 4);
    wgpuBufferUnmap(readback.get());
    return pixels;
}

// ---- a window's surface

struct WebGpuSurface::Handles {
    WGPUSurface surface = nullptr;
    WGPUTextureFormat format = WGPUTextureFormat_Undefined;
    WGPUCompositeAlphaMode alpha = WGPUCompositeAlphaMode_Auto;
    WGPUPresentMode presentMode = WGPUPresentMode_Fifo;
    ~Handles()
    {
        if (surface)
            wgpuSurfaceRelease(surface);
    }
};

WebGpuSurface::WebGpuSurface(WebGpuDevice &device) : m_device(device), m_handles(std::make_unique<Handles>()) { }

WebGpuSurface::~WebGpuSurface() = default;

std::unique_ptr<WebGpuSurface> WebGpuSurface::create(WebGpuDevice &device, const NativeSurface &native,
                                                     std::string *error)
{
    auto fail = [error](std::string why) -> std::unique_ptr<WebGpuSurface> {
        if (error)
            *error = std::move(why);
        return nullptr;
    };
    WebGpuDevice::Handles &h = device.handles();
    WGPUSurfaceDescriptor d = WGPU_SURFACE_DESCRIPTOR_INIT;
    WGPUSurfaceSourceWaylandSurface wayland = WGPU_SURFACE_SOURCE_WAYLAND_SURFACE_INIT;
    WGPUSurfaceSourceWindowsHWND win32 = WGPU_SURFACE_SOURCE_WINDOWS_HWND_INIT;
    WGPUSurfaceSourceAndroidNativeWindow android = WGPU_SURFACE_SOURCE_ANDROID_NATIVE_WINDOW_INIT;
#if defined(__EMSCRIPTEN__)
    WGPUEmscriptenSurfaceSourceCanvasHTMLSelector canvas = WGPU_EMSCRIPTEN_SURFACE_SOURCE_CANVAS_HTML_SELECTOR_INIT;
#endif
    if (const auto *w = std::get_if<NativeSurface::Wayland>(&native.handle)) {
        wayland.display = w->display;
        wayland.surface = w->surface;
        d.nextInChain = &wayland.chain;
    } else if (const auto *win = std::get_if<NativeSurface::Win32>(&native.handle)) {
        win32.hinstance = win->hinstance;
        win32.hwnd = win->hwnd;
        d.nextInChain = &win32.chain;
    } else if (const auto *a = std::get_if<NativeSurface::Android>(&native.handle)) {
        android.window = a->window;
        d.nextInChain = &android.chain;
    } else if (const auto *c = std::get_if<NativeSurface::Canvas>(&native.handle)) {
#if defined(__EMSCRIPTEN__)
        canvas.selector = view(c->selector);
        d.nextInChain = &canvas.chain;
#else
        (void)c;
        return fail("an HTML canvas outside the browser");
#endif
    }
    std::unique_ptr<WebGpuSurface> s(new WebGpuSurface(device));
    s->m_handles->surface = wgpuInstanceCreateSurface(h.instance, &d);
    if (!s->m_handles->surface)
        return fail("no WebGPU surface for this window");
    WGPUSurfaceCapabilities caps = WGPU_SURFACE_CAPABILITIES_INIT;
    if (wgpuSurfaceGetCapabilities(s->m_handles->surface, h.adapter, &caps) != WGPUStatus_Success
        || caps.formatCount == 0) {
        return fail("the adapter cannot present to this window");
    }
    // An 8-bit format without sRGB conversion: the CPU renderer blends sRGB values as they are.
    s->m_handles->format = caps.formats[0];
    for (std::size_t i = 0; i < caps.formatCount; ++i) {
        if (caps.formats[i] == WGPUTextureFormat_BGRA8Unorm || caps.formats[i] == WGPUTextureFormat_RGBA8Unorm) {
            s->m_handles->format = caps.formats[i];
            break;
        }
    }
    for (std::size_t i = 0; i < caps.alphaModeCount; ++i)
        if (caps.alphaModes[i] == WGPUCompositeAlphaMode_Premultiplied)
            s->m_handles->alpha = WGPUCompositeAlphaMode_Premultiplied;
    // The platform paces frames (Wayland's frame callback, the display link): a present that
    // waits for the display itself (FIFO: Mesa's WSI blocks a whole refresh) only adds that wait.
    // Mailbox replaces a frame not yet shown; FIFO where nothing else is offered.
    const auto offers = [&](WGPUPresentMode mode) {
        return std::find(caps.presentModes, caps.presentModes + caps.presentModeCount, mode)
               != caps.presentModes + caps.presentModeCount;
    };
    if (offers(WGPUPresentMode_Mailbox))
        s->m_handles->presentMode = WGPUPresentMode_Mailbox;
    else if (offers(WGPUPresentMode_Immediate))
        s->m_handles->presentMode = WGPUPresentMode_Immediate;
    wgpuSurfaceCapabilitiesFreeMembers(caps);
    s->m_renderer = std::make_unique<WebGpuRenderer>(device, std::uint32_t(s->m_handles->format));
    if (!s->m_renderer->isValid())
        return fail("the WebGPU pipelines did not build");
    return s;
}

bool WebGpuSurface::present(const Scene &scene, Atlas &atlas, int width, int height, Color clear)
{
    WebGpuDevice::Handles &h = m_device.handles();
    width = std::max(1, width);
    height = std::max(1, height);
    if (width != m_width || height != m_height) {
        WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
        config.device = h.device;
        config.format = m_handles->format;
        config.usage = WGPUTextureUsage_RenderAttachment;
        config.width = std::uint32_t(width);
        config.height = std::uint32_t(height);
        config.alphaMode = m_handles->alpha;
        config.presentMode = m_handles->presentMode;
        wgpuSurfaceConfigure(m_handles->surface, &config);
        m_width = width;
        m_height = height;
    }
    WGPUSurfaceTexture current = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(m_handles->surface, &current);
    if (current.status != WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal
        && current.status != WGPUSurfaceGetCurrentTextureStatus_SuccessSuboptimal) {
        if (current.texture)
            wgpuTextureRelease(current.texture);
        m_width = m_height = 0; // configured again next time
        return false;
    }
    const TextureView target(wgpuTextureCreateView(current.texture, nullptr));
    const GpuFrame frame = m_builder.build(scene, atlas, width, height);
    m_renderer->render(frame, atlas, m_builder.pathAtlas(), target.get(), clear);
#if !defined(__EMSCRIPTEN__)
    wgpuSurfacePresent(m_handles->surface); // (the browser presents when the task returns)
#endif
    wgpuTextureRelease(current.texture);
    return true;
}

} // namespace brulion::atrament
