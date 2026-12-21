# The runtime libraries of Brulion's Linux desktop binary (WebKitGTK and what it plays and draws
# with), as a list: the one list of nix/packages/tauri.nix (the release package) and
# nix/packages/ci-app-wrap.nix (a CI-built binary run without compiling). Imported through
# callPackage, so both get it from the same nixpkgs.
{
  glib,
  glib-networking,
  gsettings-desktop-schemas,
  gst_all_1,
  gtk3,
  libayatana-appindicator,
  librsvg,
  libsoup_3,
  openssl,
  webkitgtk_4_1,
}:
[
  glib
  glib-networking # TLS for the webview (WebDAV sync, images over https)
  gsettings-desktop-schemas
  # What WebKitGTK plays a note's audio and video with. Their lib/gstreamer-1.0 folders go into
  # the wrapper's GST_PLUGIN_SYSTEM_PATH_1_0, beside the `asset://` source that
  # cargo-tauri.hook adds — alone, that one leaves WebKit without its audio output, and the
  # page's process ends at the first <audio> or <video>.
  # (gst-plugins-bad is left out: WebKit only warns that it would like its WebVTT encoder
  # and fakevideosink, WebM and MP4 play without it, and it adds 300 MiB to the closure.)
  gst_all_1.gstreamer
  gst_all_1.gst-plugins-base # playbin, appsink, Ogg, Opus, Vorbis
  gst_all_1.gst-plugins-good # autoaudiosink, Matroska/WebM, MP4, WAV, FLAC, MP3, VP8/VP9
  gst_all_1.gst-libav # H.264, AAC
  gtk3
  libayatana-appindicator
  librsvg
  libsoup_3
  openssl
  webkitgtk_4_1
]
