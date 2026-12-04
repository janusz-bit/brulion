// brulion::bridge — status values from Rust (docs/RUST.md R10: no exceptions, no panics across the
// bridge): a bridge function that can fail returns an rs::Status (brulion-bridge's src/status.rs).
//
//   const rs::DateResult result = rs::date_add_days(bridge::toRust(date), days);
//   if (!bridge::ok(result.status))
//       qCWarning(lcApp) << bridge::message(result.status);
#pragma once

#include "bridge/qstring.h"
#include "brulion-bridge/status.rs.h"

namespace brulion::bridge {

inline bool ok(const rs::Status &status)
{
    return status.code == rs::StatusCode::Ok;
}

/// The status's message for the log ("" when ok).
inline QString message(const rs::Status &status)
{
    return toQString(status.message);
}

} // namespace brulion::bridge
