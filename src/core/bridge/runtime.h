// brulion::bridge — the Rust half's start (docs/RUST.md, Phase 0). Every binary that links the core
// calls installRust() once its QCoreApplication (and, in the app, the event log's Logger) exists:
// the app (main.cpp), brulion-cli (run.cpp), Android's background processes.
#pragma once

#include <QString>

namespace brulion::bridge {

/// Rust's log records into the event log (bridge/logsink.h), a panic logged and the log written
/// before the abort, tr! through Qt's translators (bridge/translate.h). Calling it again changes
/// nothing.
void installRust();

/// "1.100.0": the Rust the bridge was compiled with.
QString rustVersion();
/// "x86_64-unknown-linux-gnu": the Rust target it was compiled for.
QString rustTarget();

} // namespace brulion::bridge
