// Locale of the calc module. Part of the calc module — see calc/calc.h for the overview.
#pragma once

#include "dates/names.h"

namespace brulion::calc {

/// Language of formatted numbers ("1 234,5" / "1,234.5"; German as Polish), value words
/// ("prawda" / "true" / "wahr") and error messages: the UI language shared with the dates module.
/// Enumerators: CalcLocale::Polish, CalcLocale::English, CalcLocale::German. (The words of every
/// language — function names, "z"/"of"/"von", units — are read in each.)
using CalcLocale = dates::UiLocale;

} // namespace brulion::calc
