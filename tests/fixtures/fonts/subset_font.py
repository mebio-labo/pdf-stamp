"""Build the static, renamed test face from the pinned Noto Sans JP source."""

import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont


def main(source, destination):
    with TTFont(source, recalcTimestamp=False) as font:
        instantiateVariableFont(font, {"wght": 400}, inplace=True)
        options = subset.Options()
        options.name_IDs = [0, 5, 13, 14]
        options.name_languages = [0x0409, 0x0411]
        subsetter = subset.Subsetter(options=options)
        chars = "".join(chr(code) for code in range(0x20, 0x7F))
        subsetter.populate(text=chars + "\u00a0\u00e1\u0301\u3000■社外秘透かし検証")
        subsetter.subset(font)

        names = font["name"]
        names.setName("PdfStampTestJP-Regular", 6, 3, 1, 0x0409)
        names.setName("PdfStampTestJP-Regular", 3, 3, 1, 0x0409)
        for lang, family, legacy_family, full_name in [
            (0x0409, "PDF Stamp Test JP", "PDF Stamp Test JP Legacy", "PDF Stamp Test JP Regular"),
            (0x0411, "PDF Stamp テスト", "PDF Stamp テスト旧式", "PDF Stamp テスト 標準"),
        ]:
            names.setName(legacy_family, 1, 3, 1, lang)
            names.setName("Regular", 2, 3, 1, lang)
            names.setName(full_name, 4, 3, 1, lang)
            names.setName(family, 16, 3, 1, lang)
        font.save(destination)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
