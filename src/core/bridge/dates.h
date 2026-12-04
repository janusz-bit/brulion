// brulion::bridge — QDate ↔ rs::Date (Rust: jiff::civil::Date; brulion-bridge's src/dates.rs).
// rs::Date counts years as QDate does (no year 0); Rust converts to jiff's astronomical years.
// jiff's range is the years -9999 … 9999: a QDate outside it crosses fine but is no date in Rust.
#pragma once

#include "brulion-bridge/dates.rs.h"

#include <QDate>

namespace brulion::bridge {

/// An invalid QDate gives {0, 0, 0}, no date.
rs::Date toRust(QDate date);
/// {0, 0, 0} and impossible dates give an invalid QDate.
QDate toQDate(const rs::Date &date);

} // namespace brulion::bridge
