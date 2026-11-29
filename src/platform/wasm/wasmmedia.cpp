// wasmmedia.h: the page's media elements and MediaRecorder, kept in tables of the page's
// globalThis (__brulionMedia, __brulionMics) by number.
#include "wasm/wasmmedia.h"

#include <emscripten.h>
#include <emscripten/em_js.h>

#include <cstdlib>
#include <emscripten/em_js.h>

// JavaScript in EM_JS: semicolons everywhere, double quotes only, no comments (see wasmstorage.cpp).
// A video's element is laid over the canvas inside #screen's box, under nothing of the page; it
// takes no pointer (the app's controls stay the app's).
EM_JS_DEPS(brulion_wasm_media, "$UTF8ToString,$stringToNewUTF8");
EM_JS(int, brulion_media_create, (int video), {
    var table = globalThis.__brulionMedia || (globalThis.__brulionMedia = {next : 1, items : {}});
    var id = table.next++;
    var el = document.createElement(video ? "video" : "audio");
    el.preload = "auto";
    el.playsInline = true;
    el.setAttribute("aria-hidden", "true");
    el.style.position = "fixed";
    el.style.display = "none";
    el.style.pointerEvents = "none";
    el.style.zIndex = "5";
    el.style.background = "black";
    el.style.objectFit = "contain";
    document.body.appendChild(el);
    table.items[id] = {el : el, url : ""};
    return id;
});
EM_JS(void, brulion_media_destroy, (int id), {
    var item = globalThis.__brulionMedia && globalThis.__brulionMedia.items[id];
    if (!item) {
        return;
    }
    item.el.pause();
    item.el.removeAttribute("src");
    item.el.remove();
    if (item.url) {
        URL.revokeObjectURL(item.url);
    }
    delete globalThis.__brulionMedia.items[id];
});
EM_JS(void, brulion_media_load, (int id, const char *data, int size, const char *mime), {
    var item = globalThis.__brulionMedia.items[id];
    if (item.url) {
        URL.revokeObjectURL(item.url);
        item.url = "";
    }
    if (size <= 0) {
        item.el.removeAttribute("src");
        item.el.load();
        return;
    }
    item.url = URL.createObjectURL(new Blob([HEAPU8.slice(data, data + size)], {type : UTF8ToString(mime)}));
    item.el.src = item.url;
    item.el.load();
});
EM_JS(void, brulion_media_play, (int id), {
    var p = globalThis.__brulionMedia.items[id].el.play();
    if (p && p.catch) {
        p.catch(function(e) {});
    }
});
EM_JS(void, brulion_media_pause, (int id), { globalThis.__brulionMedia.items[id].el.pause(); });
EM_JS(void, brulion_media_seek, (int id, double s), {
    try {
        globalThis.__brulionMedia.items[id].el.currentTime = s;
    } catch (e) {
    }
});
EM_JS(void, brulion_media_rate, (int id, double r), { globalThis.__brulionMedia.items[id].el.playbackRate = r; });
EM_JS(void, brulion_media_volume, (int id, double v, int muted), {
    var el = globalThis.__brulionMedia.items[id].el;
    el.volume = v;
    el.muted = !!muted;
});
EM_JS(void, brulion_media_read, (int id, double *out), {
    var el = globalThis.__brulionMedia.items[id].el;
    var at = out >> 3;
    HEAPF64[at] = el.currentTime;
    HEAPF64[at + 1] = el.duration;
    HEAPF64[at + 2] = el.paused ? 1 : 0;
    HEAPF64[at + 3] = el.ended ? 1 : 0;
    HEAPF64[at + 4] = el.readyState;
    HEAPF64[at + 5] = el.error ? el.error.code : 0;
    HEAPF64[at + 6] = el.videoWidth || 0;
    HEAPF64[at + 7] = el.videoHeight || 0;
});
EM_JS(void, brulion_media_place, (int id, double x, double y, double w, double h, int shown), {
    var el = globalThis.__brulionMedia.items[id].el;
    var screen = document.getElementById("screen");
    if (!shown || !screen || w <= 0 || h <= 0) {
        el.style.display = "none";
        return;
    }
    var box = screen.getBoundingClientRect();
    el.style.left = (box.left + x) + "px";
    el.style.top = (box.top + y) + "px";
    el.style.width = w + "px";
    el.style.height = h + "px";
    el.style.display = "block";
});

EM_JS(int, brulion_mic_supports, (const char *mime), {
    return typeof MediaRecorder !== "undefined" && MediaRecorder.isTypeSupported(UTF8ToString(mime)) ? 1 : 0;
});
EM_JS(int, brulion_mic_create, (), {
    var table = globalThis.__brulionMics || (globalThis.__brulionMics = {next : 1, items : {}});
    var id = table.next++;
    table.items[id] = {state : 0, error : "", chunks : [], bytes : null, level : 0};
    return id;
});
EM_JS(void, brulion_mic_start, (int id, const char *mimePtr), {
    var mic = globalThis.__brulionMics.items[id];
    var mime = UTF8ToString(mimePtr);
    var fail = function(state, why) {
        mic.state = state;
        mic.error = String(why);
    };
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
        fail(4, "this browser gives no microphone to the page");
        return;
    }
    navigator.mediaDevices.getUserMedia({audio : true}).then(function(stream) {
        if (mic.state !== 0) {
            stream.getTracks().forEach(function(t) { t.stop(); });
            return;
        }
        mic.stream = stream;
        try {
            var ctx = new AudioContext();
            var analyser = ctx.createAnalyser();
            analyser.fftSize = 1024;
            ctx.createMediaStreamSource(stream).connect(analyser);
            var samples = new Float32Array(analyser.fftSize);
            mic.ctx = ctx;
            mic.measure = function() {
                analyser.getFloatTimeDomainData(samples);
                var peak = 0;
                for (var i = 0; i < samples.length; i++) {
                    peak = Math.max(peak, Math.abs(samples[i]));
                }
                return peak;
            };
        } catch (e) {
            mic.measure = null;
        }
        var rec = new MediaRecorder(stream, {mimeType : mime});
        mic.rec = rec;
        rec.ondataavailable = function(e) {
            if (e.data && e.data.size > 0) {
                mic.chunks.push(e.data);
            }
        };
        rec.onstop = function() {
            stream.getTracks().forEach(function(t) { t.stop(); });
            if (mic.ctx) {
                mic.ctx.close();
            }
            if (mic.state === 6) {
                return;
            }
            new Blob(mic.chunks, {type : mime}).arrayBuffer().then(function(buffer) {
                mic.bytes = new Uint8Array(buffer);
                mic.state = 5;
            }, function(e) { fail(4, e); });
        };
        rec.onerror = function(e) { fail(4, e.error || "the recording failed"); };
        mic.state = 8;
    }, function(e) { fail(e && e.name === "NotAllowedError" ? 3 : 4, e && e.message ? e.message : e); });
});
EM_JS(void, brulion_mic_record, (int id), {
    var mic = globalThis.__brulionMics.items[id];
    if (mic.rec && mic.state === 8) {
        mic.rec.start(1000);
        mic.state = 1;
    }
});
EM_JS(void, brulion_mic_pause, (int id), {
    var mic = globalThis.__brulionMics.items[id];
    if (mic.rec && mic.state === 1) {
        mic.rec.pause();
        mic.state = 2;
    }
});
EM_JS(void, brulion_mic_resume, (int id), {
    var mic = globalThis.__brulionMics.items[id];
    if (mic.rec && mic.state === 2) {
        mic.rec.resume();
        mic.state = 1;
    }
});
EM_JS(void, brulion_mic_finish, (int id), {
    var mic = globalThis.__brulionMics.items[id];
    if (mic.rec && (mic.state === 1 || mic.state === 2)) {
        mic.state = 7;
        mic.rec.stop();
    }
});
EM_JS(void, brulion_mic_abort, (int id), {
    var mic = globalThis.__brulionMics.items[id];
    var was = mic.state;
    mic.state = 6;
    if (mic.rec && (was === 1 || was === 2)) {
        mic.rec.stop();
    } else if (mic.stream) {
        if (mic.ctx) {
            mic.ctx.close();
        }
        mic.stream.getTracks().forEach(function(t) { t.stop(); });
    }
    mic.chunks = [];
    mic.bytes = null;
});
EM_JS(int, brulion_mic_state, (int id), { return globalThis.__brulionMics.items[id].state; });
EM_JS(char *, brulion_mic_error, (int id), { return stringToNewUTF8(globalThis.__brulionMics.items[id].error); });
EM_JS(double, brulion_mic_level, (int id), {
    var mic = globalThis.__brulionMics.items[id];
    return mic.measure && mic.state === 1 ? mic.measure() : 0;
});
EM_JS(int, brulion_mic_size, (int id), {
    var mic = globalThis.__brulionMics.items[id];
    return mic.bytes ? mic.bytes.length : 0;
});
EM_JS(void, brulion_mic_take, (int id, char *out), {
    var mic = globalThis.__brulionMics.items[id];
    if (mic.bytes) {
        HEAPU8.set(mic.bytes, out);
        mic.bytes = null;
    }
});
EM_JS(void, brulion_mic_destroy, (int id), {
    var mic = globalThis.__brulionMics && globalThis.__brulionMics.items[id];
    if (!mic) {
        return;
    }
    if (mic.rec && mic.rec.state !== "inactive") {
        mic.state = 6;
        mic.rec.stop();
    } else if (mic.stream) {
        mic.stream.getTracks().forEach(function(t) { t.stop(); });
    }
    delete globalThis.__brulionMics.items[id];
});

namespace brulion::platform::wasm {

MediaElement::MediaElement(bool video) : m_id(brulion_media_create(video ? 1 : 0)) { }

MediaElement::~MediaElement()
{
    brulion_media_destroy(m_id);
}

void MediaElement::load(const QByteArray &bytes, const QString &mime)
{
    brulion_media_load(m_id, bytes.constData(), int(bytes.size()), mime.toUtf8().constData());
}

void MediaElement::play()
{
    brulion_media_play(m_id);
}

void MediaElement::pause()
{
    brulion_media_pause(m_id);
}

void MediaElement::seek(double seconds)
{
    brulion_media_seek(m_id, seconds);
}

void MediaElement::setRate(double rate)
{
    brulion_media_rate(m_id, rate);
}

void MediaElement::setVolume(double volume, bool muted)
{
    brulion_media_volume(m_id, volume, muted ? 1 : 0);
}

void MediaElement::read(double out[8]) const
{
    brulion_media_read(m_id, out);
}

void MediaElement::place(double x, double y, double w, double h, bool shown)
{
    brulion_media_place(m_id, x, y, w, h, shown ? 1 : 0);
}

// (The states' numbers are the JavaScript's: 0 asking, 1 recording, 2 paused, 3 denied, 4 failed,
// 5 done, 6 aborted — told as Failed —, 7 finishing, 8 ready: the microphone given, not recording.)
MicRecorder::MicRecorder() : m_id(brulion_mic_create()) { }

MicRecorder::~MicRecorder()
{
    brulion_mic_destroy(m_id);
}

bool MicRecorder::supports(const QString &mime)
{
    return brulion_mic_supports(mime.toUtf8().constData()) != 0;
}

void MicRecorder::start(const QString &mime)
{
    brulion_mic_start(m_id, mime.toUtf8().constData());
}

void MicRecorder::record()
{
    brulion_mic_record(m_id);
}

void MicRecorder::pause()
{
    brulion_mic_pause(m_id);
}

void MicRecorder::resume()
{
    brulion_mic_resume(m_id);
}

void MicRecorder::finish()
{
    brulion_mic_finish(m_id);
}

void MicRecorder::abort()
{
    brulion_mic_abort(m_id);
}

MicRecorder::State MicRecorder::state() const
{
    switch (brulion_mic_state(m_id)) {
    case 0:
        return State::Asking;
    case 1:
        return State::Recording;
    case 2:
        return State::Paused;
    case 3:
        return State::Denied;
    case 5:
        return State::Done;
    case 7:
        return State::Finishing;
    case 8:
        return State::Ready;
    default:
        return State::Failed;
    }
}

QString MicRecorder::error() const
{
    char *text = brulion_mic_error(m_id);
    const QString out = QString::fromUtf8(text);
    free(text);
    return out;
}

double MicRecorder::level() const
{
    return brulion_mic_level(m_id);
}

QByteArray MicRecorder::take()
{
    QByteArray out(brulion_mic_size(m_id), Qt::Uninitialized);
    if (!out.isEmpty())
        brulion_mic_take(m_id, out.data());
    return out;
}

} // namespace brulion::platform::wasm
