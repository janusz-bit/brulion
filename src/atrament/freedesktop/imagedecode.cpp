#include "freedesktop/imagedecode.h"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <vector>

#if defined(ATRAMENT_PNG)
#include <png.h>
#endif
#if defined(ATRAMENT_JPEG)
// (jpeglib.h needs FILE and size_t declared before it.)
#include <csetjmp>
#include <cstdio>

#include <jpeglib.h>
#endif
#if defined(ATRAMENT_WEBP)
#include <webp/decode.h>
#endif

namespace brulion::atrament::freedesktop {

namespace {

std::uint32_t be16(const std::uint8_t *p)
{
    return (std::uint32_t(p[0]) << 8) | p[1];
}

std::uint32_t le16(const std::uint8_t *p)
{
    return (std::uint32_t(p[1]) << 8) | p[0];
}

[[maybe_unused]] void premultiply(std::vector<std::uint8_t> &rgba)
{
    for (std::size_t i = 0; i < rgba.size(); i += 4) {
        const std::uint32_t a = rgba[i + 3];
        if (a == 255)
            continue;
        for (std::size_t c = 0; c < 3; ++c) {
            const std::uint32_t t = rgba[i + c] * a; // (qPremultiply's rounding)
            rgba[i + c] = std::uint8_t((t + (t >> 8) + 0x80) >> 8);
        }
    }
}

// The decoded pixels scaled to the stored sides wanted and turned upright.
[[maybe_unused]] DecodedImage finished(DecodedImage image, int storedWidth, int storedHeight, int orientation)
{
    if (image.width != storedWidth || image.height != storedHeight)
        image = scaledDown(image, storedWidth, storedHeight);
    return turnedUpright(std::move(image), orientation);
}

// The stored sides that show as the shown sides fitted to `maxSide` (a quarter turn swaps them).
[[maybe_unused]] void fittedStored(int width, int height, int orientation, int maxSide, int *outWidth, int *outHeight)
{
    const bool sideways = orientation >= 5 && orientation <= 8;
    int w = 0, h = 0;
    fitSides(sideways ? height : width, sideways ? width : height, maxSide, &w, &h);
    *outWidth = sideways ? h : w;
    *outHeight = sideways ? w : h;
}

#if defined(ATRAMENT_PNG)
std::optional<DecodedImage> decodePng(std::span<const std::uint8_t> bytes, int maxSide)
{
    png_image png;
    std::memset(&png, 0, sizeof png);
    png.version = PNG_IMAGE_VERSION;
    if (!png_image_begin_read_from_memory(&png, bytes.data(), bytes.size()))
        return std::nullopt; // (freed by libpng on failure)
    if (png.width == 0 || png.height == 0 || std::uint64_t(png.width) * png.height > MaxDecodedPixels
        || png.width > 0x7fffffffu || png.height > 0x7fffffffu) {
        png_image_free(&png);
        return std::nullopt;
    }
    png.format = PNG_FORMAT_RGBA; // 8-bit sRGB, straight alpha
    // (A 16-bit file without gAMA or sRGB is sRGB, as Qt's reader and browsers take it — libpng's
    // simplified reader would take it as linear light: brighter.)
    png.flags |= PNG_IMAGE_FLAG_16BIT_sRGB;
    DecodedImage image{int(png.width), int(png.height), {}};
    image.pixels.resize(std::size_t(image.width) * std::size_t(image.height) * 4);
    if (!png_image_finish_read(&png, nullptr, image.pixels.data(), 0, nullptr))
        return std::nullopt; // (finish_read frees it either way)
    premultiply(image.pixels);
    int w = 0, h = 0;
    fittedStored(image.width, image.height, 1, maxSide, &w, &h);
    return finished(std::move(image), w, h, 1);
}
#endif

#if defined(ATRAMENT_JPEG)
struct JpegError {
    jpeg_error_mgr manager;
    std::jmp_buf jump;
};

void jpegFailed(j_common_ptr info)
{
    std::longjmp(reinterpret_cast<JpegError *>(info->err)->jump, 1);
}

void jpegWarned(j_common_ptr, int) { }

void jpegSaid(j_common_ptr) { }

std::optional<DecodedImage> decodeJpeg(std::span<const std::uint8_t> bytes, int maxSide)
{
    // (Nothing with a destructor is made between setjmp and a longjmp back to it but `image`,
    // which is made before it.)
    jpeg_decompress_struct info;
    JpegError error;
    DecodedImage image;
    info.err = jpeg_std_error(&error.manager);
    error.manager.error_exit = jpegFailed;
    error.manager.emit_message = jpegWarned; // (a damaged file decodes as far as it goes, as Qt's)
    error.manager.output_message = jpegSaid;
    if (setjmp(error.jump)) {
        jpeg_destroy_decompress(&info);
        return std::nullopt;
    }
    jpeg_create_decompress(&info);
    jpeg_mem_src(&info, bytes.data(), static_cast<unsigned long>(bytes.size()));
    jpeg_save_markers(&info, JPEG_APP0 + 1, 0xffff);
    if (jpeg_read_header(&info, TRUE) != JPEG_HEADER_OK) {
        jpeg_destroy_decompress(&info);
        return std::nullopt;
    }
    int orientation = 1;
    for (jpeg_saved_marker_ptr m = info.marker_list; m; m = m->next) {
        const std::span<const std::uint8_t> payload(m->data, m->data_length);
        if (m->marker == JPEG_APP0 + 1 && payload.size() >= 6 && std::memcmp(payload.data(), "Exif\0\0", 6) == 0) {
            orientation = exifOrientation(payload);
            break; // (the first EXIF segment, as Qt's reader)
        }
    }
    const int width = int(info.image_width), height = int(info.image_height);
    int w = 0, h = 0;
    fittedStored(width, height, orientation, maxSide, &w, &h);
    // Decoded at the smallest eighth that keeps both sides at least the fitted ones.
    info.scale_denom = 8;
    info.scale_num = 8;
    for (unsigned n = 1; n <= 8; ++n) {
        if ((std::int64_t(width) * n + 7) / 8 >= w && (std::int64_t(height) * n + 7) / 8 >= h) {
            info.scale_num = n;
            break;
        }
    }
    const bool cmyk = info.jpeg_color_space == JCS_CMYK || info.jpeg_color_space == JCS_YCCK;
    info.out_color_space = cmyk ? JCS_CMYK : JCS_EXT_RGBA;
    jpeg_calc_output_dimensions(&info);
    if (info.output_width == 0 || info.output_height == 0
        || std::uint64_t(info.output_width) * info.output_height > MaxDecodedPixels) {
        jpeg_destroy_decompress(&info);
        return std::nullopt;
    }
    jpeg_start_decompress(&info);
    image.width = int(info.output_width);
    image.height = int(info.output_height);
    image.pixels.resize(std::size_t(image.width) * std::size_t(image.height) * 4);
    while (info.output_scanline < info.output_height) {
        JSAMPROW row = image.pixels.data() + std::size_t(info.output_scanline) * std::size_t(image.width) * 4;
        if (jpeg_read_scanlines(&info, &row, 1) != 1)
            break; // (the data ended: the rest stays as it is)
    }
    if (cmyk) {
        // Adobe's inverted CMYK (what Photoshop writes), as Qt's reader takes it.
        for (std::size_t i = 0; i < image.pixels.size(); i += 4) {
            std::uint8_t *p = image.pixels.data() + i;
            const std::uint32_t k = p[3];
            p[0] = std::uint8_t((p[0] * k + 127) / 255);
            p[1] = std::uint8_t((p[1] * k + 127) / 255);
            p[2] = std::uint8_t((p[2] * k + 127) / 255);
            p[3] = 255;
        }
    }
    jpeg_abort_decompress(&info); // (finish would fail on a file cut short; the pixels are read)
    jpeg_destroy_decompress(&info);
    return finished(std::move(image), w, h, orientation);
}
#endif

#if defined(ATRAMENT_WEBP)
std::optional<DecodedImage> decodeWebp(std::span<const std::uint8_t> bytes, int maxSide)
{
    WebPDecoderConfig config;
    if (!WebPInitDecoderConfig(&config) || WebPGetFeatures(bytes.data(), bytes.size(), &config.input) != VP8_STATUS_OK)
        return std::nullopt;
    const int width = config.input.width, height = config.input.height;
    if (width <= 0 || height <= 0 || std::uint64_t(width) * std::uint64_t(height) > MaxDecodedPixels
        || config.input.has_animation)
        return std::nullopt; // (an animation: the caller's own decoder plays it)
    int w = 0, h = 0;
    fitSides(width, height, maxSide, &w, &h);
    if (w != width || h != height) {
        config.options.use_scaling = 1;
        config.options.scaled_width = w;
        config.options.scaled_height = h;
    }
    DecodedImage image{w, h, std::vector<std::uint8_t>(std::size_t(w) * std::size_t(h) * 4)};
    config.output.colorspace = MODE_rgbA; // premultiplied
    config.output.is_external_memory = 1;
    config.output.u.RGBA.rgba = image.pixels.data();
    config.output.u.RGBA.stride = w * 4;
    config.output.u.RGBA.size = image.pixels.size();
    const VP8StatusCode status = WebPDecode(bytes.data(), bytes.size(), &config);
    WebPFreeDecBuffer(&config.output);
    if (status != VP8_STATUS_OK)
        return std::nullopt;
    return image;
}
#endif

} // namespace

std::optional<DecodedImage> decodeWithSystemLibraries(std::span<const std::uint8_t> bytes, int maxSide)
{
    if (bytes.size() < 12)
        return std::nullopt;
    const std::uint8_t *b = bytes.data();
#if defined(ATRAMENT_PNG)
    if (std::memcmp(b, "\x89PNG\r\n\x1a\n", 8) == 0)
        return decodePng(bytes, maxSide);
#endif
#if defined(ATRAMENT_JPEG)
    if (b[0] == 0xff && b[1] == 0xd8)
        return decodeJpeg(bytes, maxSide);
#endif
#if defined(ATRAMENT_WEBP)
    if (std::memcmp(b, "RIFF", 4) == 0 && std::memcmp(b + 8, "WEBP", 4) == 0)
        return decodeWebp(bytes, maxSide);
#endif
    (void)b;
    (void)maxSide;
    return std::nullopt;
}

bool decodesPng()
{
#if defined(ATRAMENT_PNG)
    return true;
#else
    return false;
#endif
}

bool decodesJpeg()
{
#if defined(ATRAMENT_JPEG)
    return true;
#else
    return false;
#endif
}

bool decodesWebp()
{
#if defined(ATRAMENT_WEBP)
    return true;
#else
    return false;
#endif
}

void fitSides(int width, int height, int maxSide, int *outWidth, int *outHeight)
{
    int w = width, h = height;
    if (maxSide > 0 && width > 0 && height > 0 && std::max(width, height) > maxSide) {
        if (width >= height) {
            w = maxSide;
            h = std::max(1, int(std::int64_t(height) * maxSide / width));
        } else {
            h = maxSide;
            w = std::max(1, int(std::int64_t(width) * maxSide / height));
        }
    }
    *outWidth = w;
    *outHeight = h;
}

DecodedImage scaledDown(const DecodedImage &image, int width, int height)
{
    if (width == image.width && height == image.height)
        return image;
    if (width < 1 || height < 1 || width > image.width || height > image.height
        || image.pixels.size() != std::size_t(image.width) * std::size_t(image.height) * 4)
        return {};
    // Each axis's taps: the source pixels an output pixel covers and how much of each.
    struct Tap {
        int first = 0;
        std::vector<float> weights;
    };
    const auto tapsOf = [](int from, int to) {
        std::vector<Tap> taps;
        taps.resize(std::size_t(to));
        const double k = double(from) / to;
        for (int i = 0; i < to; ++i) {
            const double a = i * k, b = (i + 1) * k;
            Tap &t = taps[std::size_t(i)];
            t.first = int(std::floor(a));
            const int last = std::min(from - 1, int(std::ceil(b)) - 1);
            for (int j = t.first; j <= last; ++j)
                t.weights.push_back(float(std::max(0.0, std::min(b, j + 1.0) - std::max(a, double(j))) / k));
        }
        return taps;
    };
    const std::vector<Tap> across = tapsOf(image.width, width);
    const std::vector<Tap> down = tapsOf(image.height, height);
    // Rows first (the narrower buffer between: width × the source's height floats).
    std::vector<float> mid(std::size_t(width) * std::size_t(image.height) * 4);
    for (int y = 0; y < image.height; ++y) {
        const std::uint8_t *row = image.pixels.data() + std::size_t(y) * std::size_t(image.width) * 4;
        for (int x = 0; x < width; ++x) {
            const Tap &t = across[std::size_t(x)];
            float acc[4] = {0, 0, 0, 0};
            for (std::size_t k = 0; k < t.weights.size(); ++k)
                for (int c = 0; c < 4; ++c)
                    acc[c] += float(row[(std::size_t(t.first) + k) * 4 + std::size_t(c)]) * t.weights[k];
            std::copy_n(acc, 4, mid.data() + (std::size_t(y) * std::size_t(width) + std::size_t(x)) * 4);
        }
    }
    DecodedImage out{width, height, std::vector<std::uint8_t>(std::size_t(width) * std::size_t(height) * 4)};
    for (int y = 0; y < height; ++y) {
        const Tap &t = down[std::size_t(y)];
        for (int x = 0; x < width; ++x) {
            float acc[4] = {0, 0, 0, 0};
            for (std::size_t k = 0; k < t.weights.size(); ++k) {
                const float *p = mid.data() + ((std::size_t(t.first) + k) * std::size_t(width) + std::size_t(x)) * 4;
                for (int c = 0; c < 4; ++c)
                    acc[c] += p[c] * t.weights[k];
            }
            std::uint8_t *o = out.pixels.data() + (std::size_t(y) * std::size_t(width) + std::size_t(x)) * 4;
            o[3] = std::uint8_t(std::clamp(int(std::lround(acc[3])), 0, 255));
            for (int c = 0; c < 3; ++c) // (premultiplied: no channel above the alpha)
                o[c] = std::min(o[3], std::uint8_t(std::clamp(int(std::lround(acc[c])), 0, 255)));
        }
    }
    return out;
}

DecodedImage turnedUpright(DecodedImage image, int orientation)
{
    if (orientation < 2 || orientation > 8
        || image.pixels.size() != std::size_t(image.width) * std::size_t(image.height) * 4)
        return image;
    const int W = image.width, H = image.height;
    const bool sideways = orientation >= 5;
    DecodedImage out{sideways ? H : W, sideways ? W : H, std::vector<std::uint8_t>(image.pixels.size())};
    for (int y = 0; y < out.height; ++y) {
        for (int x = 0; x < out.width; ++x) {
            int sx = x, sy = y;
            switch (orientation) {
            case 2: sx = W - 1 - x; break;
            case 3: sx = W - 1 - x, sy = H - 1 - y; break;
            case 4: sy = H - 1 - y; break;
            case 5: sx = y, sy = x; break;
            case 6: sx = y, sy = H - 1 - x; break;
            case 7: sx = W - 1 - y, sy = H - 1 - x; break;
            case 8: sx = W - 1 - y, sy = x; break;
            default: break;
            }
            std::copy_n(image.pixels.data() + (std::size_t(sy) * std::size_t(W) + std::size_t(sx)) * 4, 4,
                        out.pixels.data() + (std::size_t(y) * std::size_t(out.width) + std::size_t(x)) * 4);
        }
    }
    return out;
}

int exifOrientation(std::span<const std::uint8_t> app1)
{
    if (app1.size() < 6 + 8 || std::memcmp(app1.data(), "Exif\0\0", 6) != 0)
        return 1;
    const std::span<const std::uint8_t> tiff = app1.subspan(6);
    const bool little = tiff[0] == 'I' && tiff[1] == 'I';
    if (!little && !(tiff[0] == 'M' && tiff[1] == 'M'))
        return 1;
    const auto u16 = [&](std::size_t at) { return little ? le16(tiff.data() + at) : be16(tiff.data() + at); };
    const auto u32 = [&](std::size_t at) {
        return little ? (le16(tiff.data() + at) | (le16(tiff.data() + at + 2) << 16))
                      : ((be16(tiff.data() + at) << 16) | be16(tiff.data() + at + 2));
    };
    if (u16(2) != 42)
        return 1;
    const std::uint32_t ifd = u32(4);
    if (ifd < 8 || std::size_t(ifd) + 2 > tiff.size())
        return 1;
    const std::uint32_t count = u16(ifd);
    for (std::uint32_t k = 0; k < count; ++k) {
        const std::size_t entry = std::size_t(ifd) + 2 + std::size_t(k) * 12;
        if (entry + 12 > tiff.size())
            return 1;
        if (u16(entry) == 0x0112) {
            const std::uint32_t value = u16(entry + 8);
            return value >= 1 && value <= 8 ? int(value) : 1;
        }
    }
    return 1;
}

} // namespace brulion::atrament::freedesktop
