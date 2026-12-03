#include "win32/win32system.h"

#include <windows.h>

// (After windows.h, which they need.)
#include <objbase.h>
#include <propvarutil.h>
#include <shellapi.h>
#include <shlwapi.h>
#include <shobjidl.h>
#include <wincodec.h>

#include "win32/win32dragdrop.h"

#include <algorithm>
#include <cmath>

namespace brulion::atrament::win32 {

// --- the pure parts --------------------------------------------------------------------------------

PixelSize fittedSize(int width, int height, int maxSide)
{
    const int longer = std::max(width, height);
    if (maxSide <= 0 || longer <= maxSide)
        return {width, height};
    const double k = double(maxSide) / longer;
    return {std::max(1, int(std::lround(width * k))), std::max(1, int(std::lround(height * k)))};
}

std::uint32_t transformOfOrientation(int orientation)
{
    switch (orientation) {
    case 2: return WICBitmapTransformFlipHorizontal;
    case 3: return WICBitmapTransformRotate180;
    case 4: return WICBitmapTransformFlipVertical;
    case 5: return WICBitmapTransformRotate90 | WICBitmapTransformFlipHorizontal; // (transpose)
    case 6: return WICBitmapTransformRotate90;
    case 7: return WICBitmapTransformRotate270 | WICBitmapTransformFlipHorizontal; // (transverse)
    case 8: return WICBitmapTransformRotate270;
    default: return WICBitmapTransformRotate0;
    }
}

std::u16string filterPatternOf(std::u16string_view mimeType)
{
    struct Pattern {
        std::u16string_view mime;
        std::u16string_view pattern;
    };
    static constexpr Pattern kPatterns[] = {
            {u"image/*", u"*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp;*.heic;*.heif;*.tif;*.tiff"},
            {u"image/png", u"*.png"},
            {u"image/jpeg", u"*.jpg;*.jpeg"},
            {u"image/gif", u"*.gif"},
            {u"image/webp", u"*.webp"},
            {u"audio/*", u"*.mp3;*.m4a;*.ogg;*.opus;*.wav;*.flac"},
            {u"video/*", u"*.mp4;*.webm;*.mov;*.mkv"},
            {u"application/pdf", u"*.pdf"},
            {u"text/markdown", u"*.md;*.markdown"},
            {u"text/plain", u"*.txt"},
            {u"text/csv", u"*.csv"},
            {u"application/json", u"*.json"},
            {u"application/zip", u"*.zip"},
    };
    for (const Pattern &p : kPatterns)
        if (p.mime == mimeType)
            return std::u16string(p.pattern);
    return {};
}

// --- WIC ---------------------------------------------------------------------------------------------

namespace {

// COM for this call's thread, if it has none yet (the picture cache's workers); undone after.
struct ComOnThisThread {
    bool mine = false;
    ComOnThisThread() { mine = SUCCEEDED(CoInitializeEx(nullptr, COINIT_MULTITHREADED)); }
    ~ComOnThisThread()
    {
        if (mine)
            CoUninitialize();
    }
};

template<typename T>
struct Com {
    T *p = nullptr;
    ~Com()
    {
        if (p)
            p->Release();
    }
    T **out() { return &p; }
    T *operator->() const { return p; }
};

// The frame's EXIF Orientation (1 when it has none): JPEG's App1 IFD, TIFF's and HEIF's own.
int orientationOf(IWICBitmapFrameDecode *frame)
{
    Com<IWICMetadataQueryReader> reader;
    if (FAILED(frame->GetMetadataQueryReader(reader.out())))
        return 1;
    for (const wchar_t *query : {L"/app1/ifd/{ushort=274}", L"/ifd/{ushort=274}", L"System.Photo.Orientation"}) {
        PROPVARIANT value;
        PropVariantInit(&value);
        if (SUCCEEDED(reader->GetMetadataByName(query, &value)) && value.vt == VT_UI2) {
            const int orientation = value.uiVal;
            PropVariantClear(&value);
            return orientation;
        }
        PropVariantClear(&value);
    }
    return 1;
}

} // namespace

std::optional<DecodedImage> decodeWithWic(std::span<const std::uint8_t> bytes, int maxSide)
{
    if (bytes.empty())
        return std::nullopt;
    ComOnThisThread com;
    Com<IWICImagingFactory> factory;
    if (FAILED(CoCreateInstance(CLSID_WICImagingFactory, nullptr, CLSCTX_INPROC_SERVER, IID_IWICImagingFactory,
                                reinterpret_cast<void **>(factory.out()))))
        return std::nullopt;
    Com<IWICStream> stream;
    Com<IWICBitmapDecoder> decoder;
    Com<IWICBitmapFrameDecode> frame;
    if (FAILED(factory->CreateStream(stream.out()))
        || FAILED(stream->InitializeFromMemory(const_cast<BYTE *>(bytes.data()), DWORD(bytes.size())))
        || FAILED(factory->CreateDecoderFromStream(stream.p, nullptr, WICDecodeMetadataCacheOnDemand, decoder.out()))
        || FAILED(decoder->GetFrame(0, frame.out())))
        return std::nullopt;
    UINT width = 0, height = 0;
    if (FAILED(frame->GetSize(&width, &height)) || width == 0 || height == 0)
        return std::nullopt;
    // Scaled first (fewer pixels to turn), then turned as EXIF says, then premultiplied RGBA8.
    const auto transform = WICBitmapTransformOptions(transformOfOrientation(orientationOf(frame.p)));
    const bool sideways = transform & WICBitmapTransformRotate90;
    const PixelSize upright =
            fittedSize(sideways ? int(height) : int(width), sideways ? int(width) : int(height), maxSide);
    const PixelSize stored = sideways ? PixelSize{upright.height, upright.width} : upright;
    IWICBitmapSource *source = frame.p;
    Com<IWICBitmapScaler> scaler;
    if (stored.width != int(width) || stored.height != int(height)) {
        if (FAILED(factory->CreateBitmapScaler(scaler.out()))
            || FAILED(scaler->Initialize(source, UINT(stored.width), UINT(stored.height),
                                         WICBitmapInterpolationModeFant)))
            return std::nullopt;
        source = scaler.p;
    }
    Com<IWICBitmapFlipRotator> rotator;
    if (transform != WICBitmapTransformRotate0) {
        if (FAILED(factory->CreateBitmapFlipRotator(rotator.out())) || FAILED(rotator->Initialize(source, transform)))
            return std::nullopt;
        source = rotator.p;
    }
    Com<IWICFormatConverter> converter;
    if (FAILED(factory->CreateFormatConverter(converter.out()))
        || FAILED(converter->Initialize(source, GUID_WICPixelFormat32bppPRGBA, WICBitmapDitherTypeNone, nullptr, 0,
                                        WICBitmapPaletteTypeCustom)))
        return std::nullopt;
    DecodedImage image;
    image.width = upright.width;
    image.height = upright.height;
    image.pixels.resize(std::size_t(image.width) * std::size_t(image.height) * 4);
    if (FAILED(converter->CopyPixels(nullptr, UINT(image.width * 4), UINT(image.pixels.size()), image.pixels.data())))
        return std::nullopt;
    return image;
}

// --- the file dialog ----------------------------------------------------------------------------------

namespace {

std::string pathOf(IShellItem *item)
{
    std::string path;
    PWSTR name = nullptr;
    if (item && SUCCEEDED(item->GetDisplayName(SIGDN_FILESYSPATH, &name))) {
        path = utf8Of(reinterpret_cast<const char16_t *>(name));
        CoTaskMemFree(name);
    }
    return path;
}

void setUp(IFileDialog *dialog, const FilePickRequest &request)
{
    FILEOPENDIALOGOPTIONS options = 0;
    dialog->GetOptions(&options);
    options |= FOS_FORCEFILESYSTEM;
    if (request.kind == FilePickRequest::Kind::OpenFiles)
        options |= FOS_ALLOWMULTISELECT;
    if (request.kind == FilePickRequest::Kind::OpenFolder)
        options |= FOS_PICKFOLDERS;
    dialog->SetOptions(options);
    if (!request.title.empty())
        dialog->SetTitle(reinterpret_cast<LPCWSTR>(request.title.c_str()));
    // Filters: one a MIME type known here, then any file.
    std::vector<std::u16string> names, specs;
    for (const std::u16string &mime : request.mimeTypes)
        if (const std::u16string spec = filterPatternOf(mime); !spec.empty()) {
            names.push_back(mime);
            specs.push_back(spec);
        }
    if (request.kind != FilePickRequest::Kind::OpenFolder && !specs.empty()) {
        names.push_back(u"*.*");
        specs.push_back(u"*.*");
        std::vector<COMDLG_FILTERSPEC> filters;
        for (std::size_t i = 0; i < specs.size(); ++i)
            filters.push_back(
                    {reinterpret_cast<LPCWSTR>(names[i].c_str()), reinterpret_cast<LPCWSTR>(specs[i].c_str())});
        dialog->SetFileTypes(UINT(filters.size()), filters.data());
    }
    if (request.kind == FilePickRequest::Kind::SaveFile && !request.suggestedName.empty()) {
        // (A path: its folder opened, its name suggested.)
        const std::u16string &suggested = request.suggestedName;
        const std::size_t slash = suggested.find_last_of(u"\\/");
        std::u16string name = suggested;
        if (slash != std::u16string::npos) {
            const std::u16string folder = suggested.substr(0, slash);
            name = suggested.substr(slash + 1);
            IShellItem *item = nullptr;
            if (SUCCEEDED(SHCreateItemFromParsingName(reinterpret_cast<LPCWSTR>(folder.c_str()), nullptr,
                                                      IID_IShellItem, reinterpret_cast<void **>(&item)))) {
                dialog->SetFolder(item);
                item->Release();
            }
        }
        dialog->SetFileName(reinterpret_cast<LPCWSTR>(name.c_str()));
    }
}

} // namespace

std::vector<std::string> showFileDialog(void *owner, const FilePickRequest &request)
{
    std::vector<std::string> chosen;
    const bool save = request.kind == FilePickRequest::Kind::SaveFile;
    IFileDialog *dialog = nullptr;
    if (FAILED(CoCreateInstance(save ? CLSID_FileSaveDialog : CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER,
                                save ? IID_IFileSaveDialog : IID_IFileOpenDialog, reinterpret_cast<void **>(&dialog))))
        return chosen;
    setUp(dialog, request);
    if (SUCCEEDED(dialog->Show(static_cast<HWND>(owner)))) {
        IShellItemArray *items = nullptr;
        if (!save && SUCCEEDED(static_cast<IFileOpenDialog *>(dialog)->GetResults(&items))) {
            DWORD count = 0;
            items->GetCount(&count);
            for (DWORD i = 0; i < count; ++i) {
                IShellItem *item = nullptr;
                if (SUCCEEDED(items->GetItemAt(i, &item))) {
                    chosen.push_back(pathOf(item));
                    item->Release();
                }
            }
            items->Release();
        } else {
            IShellItem *item = nullptr;
            if (SUCCEEDED(dialog->GetResult(&item))) {
                chosen.push_back(pathOf(item));
                item->Release();
            }
        }
    }
    dialog->Release();
    std::erase(chosen, std::string());
    return chosen;
}

bool shellOpen(const std::string &url)
{
    if (url.empty())
        return false;
    const int units = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, url.data(), int(url.size()), nullptr, 0);
    if (units <= 0)
        return false;
    std::wstring target(std::size_t(units), L'\0');
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, url.data(), int(url.size()), target.data(), units);
    if (target.size() > 5 && CompareStringOrdinal(target.c_str(), 5, L"file:", 5, TRUE) == CSTR_EQUAL) {
        // (Explorer and the files' apps take paths, spaces and all: what the URL names, decoded.)
        std::wstring path(MAX_PATH * 4, L'\0');
        DWORD size = DWORD(path.size());
        if (FAILED(PathCreateFromUrlW(target.c_str(), path.data(), &size, 0)))
            return false;
        path.resize(size);
        target = std::move(path);
    }
    const auto result =
            reinterpret_cast<INT_PTR>(ShellExecuteW(nullptr, nullptr, target.c_str(), nullptr, nullptr, SW_SHOWNORMAL));
    return result > 32;
}

} // namespace brulion::atrament::win32
