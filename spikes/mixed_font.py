"""Generate a synthetic font with one normal glyph and one COLR glyph."""

import sys

from fontTools.colorLib.builder import buildCOLR, buildCPAL
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


def rectangle(left, bottom, right, top):
    pen = TTGlyphPen(None)
    if left != right:
        pen.moveTo((left, bottom))
        pen.lineTo((right, bottom))
        pen.lineTo((right, top))
        pen.lineTo((left, top))
        pen.closePath()
    return pen.glyph()


font = FontBuilder(1000, isTTF=True)
glyphs = {
    ".notdef": rectangle(0, 0, 0, 0),
    "A": rectangle(0, 0, 500, 650),
    "B": rectangle(0, 0, 500, 650),
    "left": rectangle(0, 0, 250, 650),
    "right": rectangle(250, 0, 500, 650),
}
font.setupGlyphOrder(list(glyphs))
font.setupCharacterMap({65: "A", 66: "B"})
font.setupGlyf(glyphs)
font.setupHorizontalMetrics(dict.fromkeys(glyphs, (600, 0)))
font.setupHorizontalHeader(ascent=800, descent=-200)
font.setupNameTable({"familyName": "PDF Stamp Spike", "styleName": "Regular"})
font.setupOS2(usWinAscent=800, usWinDescent=200, sTypoAscender=800, sTypoDescender=-200, fsType=0)
font.setupPost()
font.font["COLR"] = buildCOLR({"B": [("left", 0), ("right", 1)]}, version=0)
font.font["CPAL"] = buildCPAL([[(0, 0.8, 0, 1), (0, 0, 0.8, 1)]])
font.save(sys.argv[1])
