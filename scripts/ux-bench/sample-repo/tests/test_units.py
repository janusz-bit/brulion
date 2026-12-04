import unittest

from pantry.scale import scale
from pantry.units import convert


class UnitsTest(unittest.TestCase):
    def test_same_unit(self):
        self.assertEqual(convert(3, "ml", "ml"), 3)

    def test_litres(self):
        self.assertEqual(convert(1.5, "l", "ml"), 1500)

    def test_cups_to_teaspoons(self):
        self.assertEqual(convert(1, "cup", "tsp"), 48.68)

    def test_unknown_unit(self):
        with self.assertRaises(ValueError):
            convert(1, "pinch", "ml")

    def test_scale(self):
        self.assertEqual(scale([("flour", 200, "ml")], 2, 3), [("flour", 300, "ml")])


if __name__ == "__main__":
    unittest.main()
