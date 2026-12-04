"""Kitchen volume units, as sizes in millilitres."""

UNITS = {
    "ml": 1.0,
    "l": 1000.0,
    "tsp": 4.93,
    "cup": 240.0,
}


def convert(amount: float, from_unit: str, to_unit: str) -> float:
    """Convert `amount` of `from_unit` into `to_unit`, rounded to two decimals."""
    for unit in (from_unit, to_unit):
        if unit not in UNITS:
            known = ", ".join(sorted(UNITS))
            raise ValueError(f"unknown unit {unit!r} (known: {known})")
    return round(amount * UNITS[from_unit] / UNITS[to_unit], 2)
