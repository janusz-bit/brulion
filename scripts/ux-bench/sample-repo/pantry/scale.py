"""Scale a recipe's ingredients to another number of servings."""

from .units import convert


def scale(ingredients: list[tuple[str, float, str]], servings: int, wanted: int) -> list[tuple[str, float, str]]:
    factor = wanted / servings
    return [(name, round(amount * factor, 2), unit) for name, amount, unit in ingredients]


def to_ml(ingredients: list[tuple[str, float, str]]) -> list[tuple[str, float]]:
    return [(name, convert(amount, unit, "ml")) for name, amount, unit in ingredients]
