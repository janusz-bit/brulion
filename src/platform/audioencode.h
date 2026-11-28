// A WAV recording made into AAC in MPEG-4 (".m4a") by the system's own encoder — for a voice note
// recorded as WAV where Qt's backend encodes nothing the app hands it (Qt's native Android backend
// has no buffer input; media/voicerecorder.h). Android: MediaCodec and MediaMuxer
// (AudioEncoder.kt), on a thread of its own; elsewhere none (Qt's FFmpeg backend encodes there).
#pragma once

#include <QString>

#include <functional>

namespace brulion::platform {

/// `wav` (16-bit PCM) into `m4a`; `done(ok, error)` on the GUI thread (a half-written `m4a` is
/// removed). An empty function where the system has no encoder.
using WavToM4a = std::function<void(const QString &wav, const QString &m4a,
                                    std::function<void(bool ok, const QString &error)> done)>;
WavToM4a wavToM4aEncoder();

} // namespace brulion::platform
