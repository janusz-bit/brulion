# The colour test font of atrament-text's tests (tests/color.rs): COLRv0 layers and COLRv1 paint
# graphs over two outlines, three palette colours, one glyph in the text's colour (0xFFFF). Regenerate with
#   nix shell --impure --expr 'let p = (builtins.getFlake "nixpkgs").legacyPackages.x86_64-linux;
#     in p.python3.withPackages (ps: [ps.fonttools])' -c python3 make-color-fonts.py atrament-color-test.ttf
import sys

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


def square(pen, x0, y0, x1, y1):
    pen.moveTo((x0, y0))
    pen.lineTo((x0, y1))
    pen.lineTo((x1, y1))
    pen.lineTo((x1, y0))
    pen.closePath()


glyphs = {}
for name in [".notdef", "space"]:
    glyphs[name] = TTGlyphPen(None).glyph()
pen = TTGlyphPen(None)
square(pen, 0, 0, 800, 800)
glyphs["square"] = pen.glyph()
pen = TTGlyphPen(None)
square(pen, 200, 200, 600, 600)
glyphs["inner"] = pen.glyph()
# The colour glyphs' own outlines (a plain renderer's fallback): the square.
for name in ["solid", "gradient", "layers", "foreground"]:
    pen = TTGlyphPen(None)
    square(pen, 0, 0, 800, 800)
    glyphs[name] = pen.glyph()

fb = FontBuilder(1000, isTTF=True)
fb.setupGlyphOrder(list(glyphs))
fb.setupCharacterMap({0x20: "space", 0x41: "solid", 0x42: "gradient", 0x43: "layers", 0x44: "foreground"})
fb.setupGlyf(glyphs)
# The left side bearings are the outlines' xMin (a TrueType outline is moved to its bearing).
lsb = {"inner": 200}
fb.setupHorizontalMetrics({g: (1000 if g != ".notdef" else 500, lsb.get(g, 0)) for g in glyphs})
fb.setupHorizontalHeader(ascent=900, descent=-200)
fb.setupNameTable({"familyName": "Atrament Color Test", "styleName": "Regular"})
fb.setupOS2(sTypoAscender=900, sTypoDescender=-200, usWinAscent=900, usWinDescent=200)
fb.setupPost()
# Red, blue, a translucent green.
fb.setupCPAL([[(1.0, 0.0, 0.0, 1.0), (0.0, 0.0, 1.0, 1.0), (0.0, 0.6, 0.0, 0.5)]])
fb.setupCOLR(
    {
        # COLRv0: the square in blue, the inner square in red over it.
        "layers": [("square", 1), ("inner", 0)],
        # COLRv0: the square in blue, the inner square in the text's colour (0xFFFF) over it.
        "foreground": [("square", 1), ("inner", 0xFFFF)],
        # COLRv1: the square filled red.
        "solid": {
            "Format": 10,  # PaintGlyph
            "Glyph": "square",
            "Paint": {"Format": 2, "PaletteIndex": 0, "Alpha": 1.0},  # PaintSolid
        },
        # COLRv1: the square, a linear gradient from red (left) to blue (right).
        "gradient": {
            "Format": 10,
            "Glyph": "square",
            "Paint": {
                "Format": 4,  # PaintLinearGradient
                "ColorLine": {
                    "Extend": "pad",
                    "ColorStop": [
                        {"StopOffset": 0.0, "PaletteIndex": 0, "Alpha": 1.0},
                        {"StopOffset": 1.0, "PaletteIndex": 1, "Alpha": 1.0},
                    ],
                },
                "x0": 0, "y0": 0, "x1": 800, "y1": 0, "x2": 0, "y2": 800,
            },
        },
    }
)
fb.save(sys.argv[1])
