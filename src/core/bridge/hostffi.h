// The C++ half of the host's implementations of brulion-host's traits (brulion-bridge's
// src/host.rs, docs/RUST.md R7): the functions Rust calls. The types are cxx's, defined in
// "brulion-bridge/host.rs.h" (declared here only). See bridge/host.h for C++'s side.
#pragma once

#include "rust/cxx.h"

#include <cstdint>

namespace brulion::rs::host {

struct HostClockReading;
struct HostHttpRequest;
struct HostHttpResponse;
struct HostCommand;
struct HostOutput;
struct HostHttpCallback;
struct HostProcessCallback;

/// Local wall-clock time (bridge::setHostClock's, else the system's), UTC ms, monotonic ms.
HostClockReading clock_read();
/// Queues the request on the host's main thread; its callback runs there, never before this returns.
std::uint64_t http_send(HostHttpRequest request, rust::Box<HostHttpCallback> callback);
void http_cancel(std::uint64_t id);
/// Queues the process's start on the host's main thread; its callback runs there.
std::uint64_t process_spawn(HostCommand command, rust::Box<HostProcessCallback> callback);
void process_kill(std::uint64_t id);

/// Rust's probe_http / probe_process are done: bridge::HostProbe's signals.
void probe_http_done(std::uint64_t token, HostHttpResponse response);
void probe_process_done(std::uint64_t token, HostOutput output);

} // namespace brulion::rs::host
