#include "webgpurenderer.h"

#include "gpu/environment.h"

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
#include <initializer_list>
#include <string_view>
#include <unordered_map>
#include <utility>

namespace brulion::atrament {

extern const char *const kAtramentWgsl; // atrament.wgsl, compiled in (CMake: atramentwgsl.cpp)

namespace {

constexpr int kKinds = kGpuKinds;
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

const char *nameOfBackend(WGPUBackendType type)
{
    static constexpr std::pair<WGPUBackendType, const char *> names[] = {
            {WGPUBackendType_Vulkan, "Vulkan"}, {WGPUBackendType_Metal, "Metal"},
            {WGPUBackendType_D3D12, "D3D12"},   {WGPUBackendType_D3D11, "D3D11"},
            {WGPUBackendType_OpenGL, "OpenGL"}, {WGPUBackendType_OpenGLES, "OpenGL ES"},
            {WGPUBackendType_WebGPU, "WebGPU"},
    };
    const auto *it = std::find_if(std::begin(names), std::end(names), [type](const auto &n) { return n.first == type; });
    return it != std::end(names) ? it->second : "other";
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

namespace {

// What an asynchronous call's callback gives back: whether it came, the object, the message.
template<typename Object>
struct Answer {
    bool done = false;
    Object object = nullptr;
    std::string message;
};

template<typename Status, typename Object, Status Success>
void deliver(Status status, Object object, WGPUStringView message, void *userdata1, void *)
{
    auto *a = static_cast<Answer<Object> *>(userdata1);
    a->done = true;
    a->object = status == Success ? object : nullptr;
    a->message = text(message);
}

// webgpu.h's request pattern: `start` gets the callback info (delivered by ProcessEvents), the
// device's events run until the answer came.
template<typename Info, typename Object, typename Status, Status Success, typename Start>
Answer<Object> request(WebGpuDevice::Handles &h, Start &&start)
{
    Answer<Object> answer;
    Info info = {};
    info.mode = WGPUCallbackMode_AllowProcessEvents;
    info.callback = &deliver<Status, Object, Success>;
    info.userdata1 = &answer;
    start(info);
    h.waitUntil([&] { return answer.done; });
    return answer;
}

WGPUInstance createInstance()
{
    WGPUInstanceDescriptor descriptor = WGPU_INSTANCE_DESCRIPTOR_INIT;
#if defined(ATRAMENT_WGPU_NATIVE)
    // BRULION_WEBGPU_BACKEND=vulkan|gl (Android: debug.atrament.webgpu.backend) limits wgpu-native
    // to one backend (tests, a driver to avoid, a build with OpenGL ES forced to it).
    WGPUInstanceExtras extras = {};
    extras.chain.sType = WGPUSType(WGPUSType_InstanceExtras);
    if (const std::optional<std::string> backend = setting("BRULION_WEBGPU_BACKEND", "debug.atrament.webgpu.backend")) {
        const std::string_view b(*backend);
        extras.backends = b == "gl" ? WGPUInstanceBackend_GL : b == "vulkan" ? WGPUInstanceBackend_Vulkan : 0;
        descriptor.nextInChain = &extras.chain;
    }
#endif
    return wgpuCreateInstance(&descriptor);
}

// The high-performance adapter or, with `fallback`, a software one (lavapipe, SwiftShader, WARP:
// offered only when asked for).
Answer<WGPUAdapter> requestAdapter(WebGpuDevice::Handles &h, bool fallback)
{
    WGPURequestAdapterOptions options = WGPU_REQUEST_ADAPTER_OPTIONS_INIT;
    options.powerPreference = WGPUPowerPreference_HighPerformance;
    options.forceFallbackAdapter = fallback;
    return request<WGPURequestAdapterCallbackInfo, WGPUAdapter, WGPURequestAdapterStatus,
                   WGPURequestAdapterStatus_Success>(
            h, [&](WGPURequestAdapterCallbackInfo info) { wgpuInstanceRequestAdapter(h.instance, &options, info); });
}

void reportUncapturedError(const WGPUDevice *, WGPUErrorType, WGPUStringView message, void *, void *)
{
    std::fprintf(stderr, "atrament webgpu: %s\n", text(message).c_str());
}

Answer<WGPUDevice> requestDevice(WebGpuDevice::Handles &h)
{
    WGPUDeviceDescriptor descriptor = WGPU_DEVICE_DESCRIPTOR_INIT;
    descriptor.label = view("atrament");
    descriptor.uncapturedErrorCallbackInfo.callback = reportUncapturedError;
    return request<WGPURequestDeviceCallbackInfo, WGPUDevice, WGPURequestDeviceStatus,
                   WGPURequestDeviceStatus_Success>(
            h, [&](WGPURequestDeviceCallbackInfo info) { wgpuAdapterRequestDevice(h.adapter, &descriptor, info); });
}

} // namespace

std::unique_ptr<WebGpuDevice> WebGpuDevice::create(std::string *error)
{
    auto fail = [error](std::string why) -> std::unique_ptr<WebGpuDevice> {
        if (error)
            *error = std::move(why);
        return nullptr;
    };
    std::unique_ptr<WebGpuDevice> d(new WebGpuDevice);
    Handles &h = *d->m_handles;
    h.instance = createInstance();
    if (!h.instance)
        return fail("no WebGPU instance");
    Answer<WGPUAdapter> adapter = requestAdapter(h, false);
    if (!adapter.object)
        adapter = requestAdapter(h, true);
    if (!adapter.object)
        return fail("no WebGPU adapter: " + adapter.message);
    h.adapter = adapter.object;
    WGPUAdapterInfo info = WGPU_ADAPTER_INFO_INIT;
    if (wgpuAdapterGetInfo(h.adapter, &info) == WGPUStatus_Success) {
        d->m_adapterName = text(info.device);
        d->m_backendName = nameOfBackend(info.backendType);
        wgpuAdapterInfoFreeMembers(info);
    }
    const Answer<WGPUDevice> device = requestDevice(h);
    if (!device.object)
        return fail("no WebGPU device: " + device.message);
    h.device = device.object;
    h.queue = wgpuDeviceGetQueue(h.device);
    return d;
}

#if !defined(__EMSCRIPTEN__)
void WebGpuDevice::createAsync(Created done)
{
    std::string error;
    std::unique_ptr<WebGpuDevice> device = create(&error);
    done(std::move(device), std::move(error));
}
#else
// The browser: requestAdapter, then requestDevice, each answered from the browser's event loop
// (WGPUCallbackMode_AllowSpontaneous) — nothing here may wait for them.
void WebGpuDevice::createAsync(Created done)
{
    struct Job {
        std::unique_ptr<WebGpuDevice> device;
        Created done;
        void finish(std::string error)
        {
            Created callback = std::move(done);
            std::unique_ptr<WebGpuDevice> d = error.empty() ? std::move(device) : nullptr;
            delete this;
            callback(std::move(d), std::move(error));
        }
    };
    auto *job = new Job{std::unique_ptr<WebGpuDevice>(new WebGpuDevice), std::move(done)};
    Handles &h = *job->device->m_handles;
    h.instance = wgpuCreateInstance(nullptr);
    if (!h.instance)
        return job->finish("no WebGPU instance");
    WGPURequestAdapterOptions options = WGPU_REQUEST_ADAPTER_OPTIONS_INIT;
    options.powerPreference = WGPUPowerPreference_HighPerformance;
    WGPURequestAdapterCallbackInfo onAdapter = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    onAdapter.mode = WGPUCallbackMode_AllowSpontaneous;
    onAdapter.userdata1 = job;
    onAdapter.callback = [](WGPURequestAdapterStatus status, WGPUAdapter adapter, WGPUStringView message, void *u,
                            void *) {
        auto *job = static_cast<Job *>(u);
        if (status != WGPURequestAdapterStatus_Success)
            return job->finish("no WebGPU adapter: " + text(message));
        Handles &h = *job->device->m_handles;
        h.adapter = adapter;
        WGPUAdapterInfo info = WGPU_ADAPTER_INFO_INIT;
        if (wgpuAdapterGetInfo(adapter, &info) == WGPUStatus_Success) {
            job->device->m_adapterName = text(info.device);
            job->device->m_backendName = nameOfBackend(info.backendType);
            wgpuAdapterInfoFreeMembers(info);
        }
        WGPUDeviceDescriptor descriptor = WGPU_DEVICE_DESCRIPTOR_INIT;
        descriptor.label = view("atrament");
        descriptor.uncapturedErrorCallbackInfo.callback = reportUncapturedError;
        WGPURequestDeviceCallbackInfo onDevice = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
        onDevice.mode = WGPUCallbackMode_AllowSpontaneous;
        onDevice.userdata1 = job;
        onDevice.callback = [](WGPURequestDeviceStatus status, WGPUDevice device, WGPUStringView message, void *u2,
                               void *) {
            auto *job = static_cast<Job *>(u2);
            if (status != WGPURequestDeviceStatus_Success)
                return job->finish("no WebGPU device: " + text(message));
            Handles &h = *job->device->m_handles;
            h.device = device;
            h.queue = wgpuDeviceGetQueue(device);
            job->finish({});
        };
        wgpuAdapterRequestDevice(adapter, &descriptor, onDevice);
    };
    wgpuInstanceRequestAdapter(h.instance, &options, onAdapter);
}
#endif

// ---- the renderer

struct WebGpuRenderer::State {
    using Stats = WebGpuRenderer::Stats;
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

        bool upToDate(const AtlasPage &page) const
        {
            return copied && revision == page.revision && width == page.width && height == page.height;
        }
        // The dirty rectangle holds every change since the page was last cleaned: enough when that
        // was this mirror's own copy and the page kept its size and kind.
        bool needsWhole(const AtlasPage &page) const
        {
            return !copied || width != page.width || height != page.height || kind != page.kind
                   || revision < page.cleanRevision;
        }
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
    std::size_t uploadWhole(PageMirror &m, const AtlasPage &page);
    std::size_t uploadDirty(PageMirror &m, const AtlasPage &page);
    void uploadFrame(const GpuFrame &frame, float opacity);
    void encode(const GpuFrame &frame, WGPUTextureView target, Color clear, Stats &stats);
    WGPUBindGroup pageGroup(GpuTexture texture) const;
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
        // (Entry points in atrament.wgsl: the stem + Vertex / Fragment.)
        const GpuKindLayout &info = gpuKindLayout(GpuKind(k));
        const std::string vertexEntry = std::string(info.name) + "Vertex";
        const std::string fragmentEntry = std::string(info.name) + "Fragment";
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
        fragment.entryPoint = view(fragmentEntry);
        fragment.targetCount = 1;
        fragment.targets = &target;

        WGPURenderPipelineDescriptor d = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
        d.label = view(vertexEntry);
        d.layout = info.textured ? texturedPipelineLayout.get() : plainPipelineLayout.get();
        d.vertex.module = module.get();
        d.vertex.entryPoint = view(vertexEntry);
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
        if (m.upToDate(page))
            continue;
        uploaded += m.needsWhole(page) ? uploadWhole(m, page) : uploadDirty(m, page);
        m.copied = true;
        m.revision = page.revision;
        m.width = page.width;
        m.height = page.height;
        m.kind = page.kind;
        atlas.markClean(i);
    }
    return uploaded;
}

namespace {
bool complete(const AtlasPage &page)
{
    return page.width > 0 && page.height > 0
           && page.pixels.size()
                      >= std::size_t(page.width) * std::size_t(page.height) * std::size_t(page.bytesPerPixel());
}
} // namespace

// A new texture for the page (its size or kind changed, or it was cleaned by another renderer).
std::size_t WebGpuRenderer::State::uploadWhole(PageMirror &m, const AtlasPage &page)
{
    m.texture = texture(page.width, page.height,
                        page.kind == AtlasKind::Alpha ? WGPUTextureFormat_R8Unorm : WGPUTextureFormat_RGBA8Unorm);
    m.view.reset(wgpuTextureCreateView(m.texture.get(), nullptr));
    m.group = texturedGroup(m.view.get());
    if (!complete(page))
        return 0;
    write(m.texture.get(), 0, 0, page.width, page.height, page.pixels.data(), page.width * page.bytesPerPixel(),
          page.pixels.size());
    return page.pixels.size();
}

// The page's dirty rectangle into its texture (rows of the page's stride: no copy).
std::size_t WebGpuRenderer::State::uploadDirty(PageMirror &m, const AtlasPage &page)
{
    if (!complete(page))
        return 0;
    const auto clampTo = [](float v, int hi) { return std::clamp(int(std::floor(v)), 0, hi); };
    const int x = clampTo(page.dirty.left(), page.width);
    const int y = clampTo(page.dirty.top(), page.height);
    const int w = std::clamp(int(std::ceil(page.dirty.right())), x, page.width) - x;
    const int h = std::clamp(int(std::ceil(page.dirty.bottom())), y, page.height) - y;
    if (w <= 0 || h <= 0)
        return 0;
    const int bpp = page.bytesPerPixel();
    const std::size_t start = (std::size_t(y) * std::size_t(page.width) + std::size_t(x)) * std::size_t(bpp);
    write(m.texture.get(), x, y, w, h, page.pixels.data() + start, page.width * bpp, page.pixels.size() - start);
    return std::size_t(w) * std::size_t(h) * std::size_t(bpp);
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

// A texture's bind group (null: none was made).
WGPUBindGroup WebGpuRenderer::State::pageGroup(GpuTexture texture) const
{
    if (texture.source == GpuTexture::Source::Picture) {
        auto it = pictures.find(texture.image);
        return it != pictures.end() ? it->second.group.get() : nullptr;
    }
    const auto &mirrors = pages[texture.source == GpuTexture::Source::Atlas ? 0 : 1];
    return texture.page < mirrors.size() ? mirrors[texture.page].group.get() : nullptr;
}

WGPUBindGroup WebGpuRenderer::State::groupOf(const GpuBatch &batch) const
{
    if (batch.texture.source == GpuTexture::Source::None)
        return plainGroup.get();
    if (WGPUBindGroup group = pageGroup(batch.texture))
        return group;
    // A texture that could not be made: nothing to sample.
    return batch.kind == GpuKind::Sprite ? emptyAlphaGroup.get() : emptyColorGroup.get();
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

// The frame's globals (device pixels → clip space, the opacity) and instances into the buffers.
void WebGpuRenderer::State::uploadFrame(const GpuFrame &frame, float opacity)
{
    const float w = float(std::max(1, frame.width));
    const float h = float(std::max(1, frame.height));
    const float values[8] = {2 / w, -2 / h, -1, 1, std::clamp(opacity, 0.0f, 1.0f), 0, 0, 0};
    wgpuQueueWriteBuffer(queue, globals.get(), 0, values, sizeof values);
    if (frame.instances.empty())
        return;
    const std::uint64_t needed = (frame.instances.size() + 3) & ~std::uint64_t(3);
    if (needed > instancesSize) {
        WGPUBufferDescriptor bd = WGPU_BUFFER_DESCRIPTOR_INIT;
        bd.usage = WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst;
        bd.size = std::max<std::uint64_t>(needed, instancesSize * 2);
        instances.reset(wgpuDeviceCreateBuffer(device, &bd));
        instancesSize = bd.size;
    }
    wgpuQueueWriteBuffer(queue, instances.get(), 0, frame.instances.data(), frame.instances.size());
}

// One render pass: `target` cleared to `clear` (premultiplied, as the CPU renderer's), then one
// instanced draw per batch.
void WebGpuRenderer::State::encode(const GpuFrame &frame, WGPUTextureView target, Color clear, Stats &stats)
{
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, nullptr);
    const double a = std::clamp(double(clear.a), 0.0, 1.0);
    const auto c = [a](float v) { return std::clamp(double(v), 0.0, 1.0) * a; };
    WGPURenderPassColorAttachment attachment = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    attachment.view = target;
    attachment.loadOp = WGPULoadOp_Clear;
    attachment.storeOp = WGPUStoreOp_Store;
    attachment.clearValue = {c(clear.r), c(clear.g), c(clear.b), a};
    WGPURenderPassDescriptor pd = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    pd.colorAttachmentCount = 1;
    pd.colorAttachments = &attachment;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &pd);
    int current = -1;
    WGPUBindGroup bound = nullptr;
    wgpuRenderPassEncoderSetVertexBuffer(pass, 0, corners.get(), 0, 8 * sizeof(float));
    for (const GpuBatch &batch : frame.batches) {
        if (int(batch.kind) != current) {
            current = int(batch.kind);
            wgpuRenderPassEncoderSetPipeline(pass, pipelines[std::size_t(current)].get());
            bound = nullptr;
        }
        const WGPUBindGroup group = groupOf(batch);
        if (group != bound) {
            wgpuRenderPassEncoderSetBindGroup(pass, 0, group, 0, nullptr);
            bound = group;
        }
        wgpuRenderPassEncoderSetVertexBuffer(pass, 1, instances.get(), batch.offset,
                                             std::uint64_t(batch.count) * gpuKindLayout(batch.kind).stride);
        wgpuRenderPassEncoderDraw(pass, 4, batch.count, 0, 0);
        ++stats.batches;
        stats.instances += batch.count;
    }
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, nullptr);
    wgpuQueueSubmit(queue, 1, &commands);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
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
    s.uploadFrame(frame, opacity);
    s.encode(frame, static_cast<WGPUTextureView>(targetView), clear, m_stats);
    m_stats.textures = s.pictures.size();
    for (const auto &mirrors : s.pages)
        m_stats.textures += std::size_t(std::count_if(mirrors.begin(), mirrors.end(),
                                                      [](const State::PageMirror &m) { return bool(m.texture); }));
}

// ---- offscreen

struct WebGpuOffscreen::Handles {
    Texture texture;
    TextureView view;
};

WebGpuOffscreen::WebGpuOffscreen(WebGpuDevice &device, int width, int height)
    : m_device(device)
    , m_handles(std::make_unique<Handles>())
    , m_width(width)
    , m_height(height)
{
    if (width <= 0 || height <= 0)
        return;
    WGPUTextureDescriptor td = WGPU_TEXTURE_DESCRIPTOR_INIT;
    td.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_CopySrc;
    td.size = {std::uint32_t(width), std::uint32_t(height), 1};
    td.format = WGPUTextureFormat_RGBA8Unorm;
    m_handles->texture = Texture(wgpuDeviceCreateTexture(device.handles().device, &td));
    if (m_handles->texture)
        m_handles->view = TextureView(wgpuTextureCreateView(m_handles->texture.get(), nullptr));
}

WebGpuOffscreen::~WebGpuOffscreen() = default;

bool WebGpuOffscreen::isValid() const
{
    return bool(m_handles->view);
}

void *WebGpuOffscreen::view() const
{
    return m_handles->view.get();
}

void WebGpuOffscreen::finish()
{
    bool done = false;
    WGPUQueueWorkDoneCallbackInfo callback = WGPU_QUEUE_WORK_DONE_CALLBACK_INFO_INIT;
    callback.mode = WGPUCallbackMode_AllowProcessEvents;
    callback.callback = [](WGPUQueueWorkDoneStatus, WGPUStringView, void *userdata1, void *) {
        *static_cast<bool *>(userdata1) = true;
    };
    callback.userdata1 = &done;
    WebGpuDevice::Handles &h = m_device.handles();
    wgpuQueueOnSubmittedWorkDone(h.queue, callback);
    h.waitUntil([&] { return done; });
}

std::optional<std::vector<Pixel>> WebGpuOffscreen::read()
{
    if (!isValid())
        return std::nullopt;
    WebGpuDevice::Handles &h = m_device.handles();
    const int w = m_width;
    const int ht = m_height;
    const std::uint32_t rowBytes = (std::uint32_t(w) * 4 + 255) & ~255u; // copies align rows to 256 bytes
    WGPUBufferDescriptor bd = WGPU_BUFFER_DESCRIPTOR_INIT;
    bd.usage = WGPUBufferUsage_CopyDst | WGPUBufferUsage_MapRead;
    bd.size = std::uint64_t(rowBytes) * std::uint64_t(ht);
    const Buffer readback(wgpuDeviceCreateBuffer(h.device, &bd));
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(h.device, nullptr);
    WGPUTexelCopyTextureInfo source = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    source.texture = m_handles->texture.get();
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

std::optional<std::vector<Pixel>> renderToPixels(WebGpuDevice &device, WebGpuRenderer &renderer,
                                                 const GpuFrame &frame, Atlas &atlas, Atlas &pathAtlas, Color clear,
                                                 float opacity)
{
    if (frame.width <= 0 || frame.height <= 0 || !renderer.isValid())
        return std::nullopt;
    WebGpuOffscreen target(device, frame.width, frame.height);
    if (!target.isValid())
        return std::nullopt;
    renderer.render(frame, atlas, pathAtlas, target.view(), clear, opacity);
    return target.read();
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

namespace {

// The chained source struct naming the window, filled from the platform's handles (each kind of
// handle its own struct, kept alive by the caller for the surface's creation).
struct SurfaceSources {
#if !defined(__EMSCRIPTEN__)
    WGPUSurfaceSourceWaylandSurface wayland = WGPU_SURFACE_SOURCE_WAYLAND_SURFACE_INIT;
    WGPUSurfaceSourceWindowsHWND win32 = WGPU_SURFACE_SOURCE_WINDOWS_HWND_INIT;
    WGPUSurfaceSourceAndroidNativeWindow android = WGPU_SURFACE_SOURCE_ANDROID_NATIVE_WINDOW_INIT;
#else
    WGPUEmscriptenSurfaceSourceCanvasHTMLSelector canvas = WGPU_EMSCRIPTEN_SURFACE_SOURCE_CANVAS_HTML_SELECTOR_INIT;
#endif

    // Null: a handle this build cannot present to (a canvas outside the browser, a native window
    // inside it).
    WGPUChainedStruct *chain(const NativeSurface &native)
    {
        return std::visit([this](const auto &handle) { return of(handle); }, native.handle);
    }
#if !defined(__EMSCRIPTEN__)
    WGPUChainedStruct *of(const NativeSurface::Wayland &w)
    {
        wayland.display = w.display;
        wayland.surface = w.surface;
        return &wayland.chain;
    }
    WGPUChainedStruct *of(const NativeSurface::Win32 &w)
    {
        win32.hinstance = w.hinstance;
        win32.hwnd = w.hwnd;
        return &win32.chain;
    }
    WGPUChainedStruct *of(const NativeSurface::Android &a)
    {
        android.window = a.window;
        return &android.chain;
    }
    WGPUChainedStruct *of(const NativeSurface::Canvas &) { return nullptr; }
#else
    template<typename Native>
    WGPUChainedStruct *of(const Native &)
    {
        return nullptr;
    }
    WGPUChainedStruct *of(const NativeSurface::Canvas &c)
    {
        canvas.selector = view(c.selector);
        return &canvas.chain;
    }
#endif
};

template<typename T>
bool offered(const T *values, std::size_t count, T value)
{
    return std::find(values, values + count, value) != values + count;
}

// The first of `wanted` among the `count` `values` offered, else `otherwise`.
template<typename T>
T firstOffered(const T *values, std::size_t count, std::initializer_list<T> wanted, T otherwise)
{
    for (const T w : wanted)
        if (offered(values, count, w))
            return w;
    return otherwise;
}

WGPUCompositeAlphaMode alphaMode(const WGPUSurfaceCapabilities &caps)
{
    return offered(caps.alphaModes, caps.alphaModeCount, WGPUCompositeAlphaMode_Premultiplied)
                   ? WGPUCompositeAlphaMode_Premultiplied
                   : WGPUCompositeAlphaMode_Auto;
}

} // namespace

std::unique_ptr<WebGpuSurface> WebGpuSurface::create(WebGpuDevice &device, const NativeSurface &native,
                                                     std::string *error)
{
    auto fail = [error](std::string why) -> std::unique_ptr<WebGpuSurface> {
        if (error)
            *error = std::move(why);
        return nullptr;
    };
    WebGpuDevice::Handles &h = device.handles();
    SurfaceSources sources;
    WGPUSurfaceDescriptor d = WGPU_SURFACE_DESCRIPTOR_INIT;
    d.nextInChain = sources.chain(native);
    if (!d.nextInChain)
        return fail("a window this build cannot present to");
    std::unique_ptr<WebGpuSurface> s(new WebGpuSurface(device));
    s->m_handles->surface = wgpuInstanceCreateSurface(h.instance, &d);
    if (!s->m_handles->surface)
        return fail("no WebGPU surface for this window");
    WGPUSurfaceCapabilities caps = WGPU_SURFACE_CAPABILITIES_INIT;
    if (wgpuSurfaceGetCapabilities(s->m_handles->surface, h.adapter, &caps) != WGPUStatus_Success
        || caps.formatCount == 0)
        return fail("the adapter cannot present to this window");
    // An 8-bit format without sRGB conversion: the CPU renderer blends sRGB values as they are.
    s->m_handles->format = firstOffered(caps.formats, caps.formatCount,
                                        {WGPUTextureFormat_BGRA8Unorm, WGPUTextureFormat_RGBA8Unorm}, caps.formats[0]);
    // The platform paces frames (Wayland's frame callback, the display link): a present that waits
    // for the display itself (FIFO: Mesa's Wayland WSI blocks a whole refresh) only adds that wait.
    // Mailbox replaces a frame not yet shown; FIFO where nothing else is offered.
    s->m_handles->presentMode = firstOffered(caps.presentModes, caps.presentModeCount,
                                             {WGPUPresentMode_Mailbox, WGPUPresentMode_Immediate},
                                             WGPUPresentMode_Fifo);
    s->m_handles->alpha = alphaMode(caps);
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
