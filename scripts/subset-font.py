# /// script
# requires-python = ">=3.10"
# dependencies = ["fonttools==4.69.1"]
# ///
"""從完整的 Cubic 11 產生遊戲內嵌的子集字型 assets/fonts/stay-alive-pixel.ttf。

用法（在 repo 任何位置）：uv run scripts/subset-font.py

1. 執行 crates/game/tests/font.rs 裡被忽略的 write_charset，依遊戲會顯示的文字
   （介面字串、facts.toml、關卡、chapters.ron、原始碼字面值與可列印 ASCII）寫出
   assets/fonts/charset.txt。
2. 用 fontTools 只留 charset.txt 裡的字，去掉 OpenType 排版表（像素字型用不到）。
3. 改名：上游把「Cubic」與「俐方體」列為保留名稱，子集屬於 OFL 的修改版本，
   字族名稱改成 Stay Alive Pixel；著作權（name ID 0）與設計者（name ID 9）原樣保留。

字集裡有 Cubic 11 本身沒有的字時，列出那些字並以非零狀態結束，不產生字型。

產物照樣以 SIL OFL 1.1 發布，見 ASSETS.md。
"""

import subprocess
import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "assets/fonts/Cubic_11.ttf"
TARGET = ROOT / "assets/fonts/stay-alive-pixel.ttf"
CHARSET = ROOT / "assets/fonts/charset.txt"

FAMILY = "Stay Alive Pixel"
STYLE = "Regular"
POSTSCRIPT = "StayAlivePixel-Regular"
# 會帶出字型名稱的 name ID：字族、唯一識別、全名、PostScript 名、排版字族與 WWS 字族。
RENAMED_IDS = {1, 3, 4, 6, 16, 17, 18, 21, 22}
RESERVED = ("Cubic", "俐方體", "俐方体", "俐方")


def write_charset() -> None:
    subprocess.run(
        [
            "cargo",
            "test",
            "-p",
            "stay-alive",
            "--test",
            "font",
            "--",
            "--ignored",
            "--exact",
            "write_charset",
        ],
        cwd=ROOT,
        check=True,
    )


def rename(font: TTFont) -> None:
    table = font["name"]
    version = table.getDebugName(5) or ""
    table.names = [n for n in table.names if n.nameID not in RENAMED_IDS]
    for name_id, value in {
        1: FAMILY,
        2: STYLE,
        3: f"{POSTSCRIPT};{version}",
        4: f"{FAMILY} {STYLE}",
        6: POSTSCRIPT,
    }.items():
        table.setName(value, name_id, 3, 1, 0x409)
    table.setName(
        f"{FAMILY}：Stay Alive 用的 Cubic 11（俐方體 11 號）子集，由 scripts/subset-font.py 產生。",
        10,
        3,
        1,
        0x409,
    )
    for n in table.names:
        if n.nameID in RENAMED_IDS:
            text = n.toUnicode()
            for word in RESERVED:
                if word in text:
                    sys.exit(f"name ID {n.nameID} 仍含保留名稱 {word!r}：{text}")


def missing_from(font: TTFont, text: str) -> list[str]:
    """text 裡 font 沒有字形的字（依碼位排序、不重複）。"""
    cmap = font.getBestCmap()
    return sorted({c for c in text if ord(c) not in cmap})


def main() -> None:
    write_charset()
    text = "".join(c for c in CHARSET.read_text(encoding="utf-8") if c not in "\r\n")
    missing = missing_from(TTFont(SOURCE), text)
    if missing:
        sys.exit(f"Cubic 11 沒有這些字，請改用別的字：{''.join(missing)}")
    options = subset.Options()
    options.layout_features = []
    options.drop_tables += ["GSUB", "GPOS", "GDEF", "DSIG", "FFTM"]
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    options.recalc_timestamp = False
    # 不更新 head.modified，同樣的字集每次產出同樣的檔案。
    font = TTFont(SOURCE, recalcTimestamp=False)
    subsetter = subset.Subsetter(options)
    subsetter.populate(text=text)
    subsetter.subset(font)
    rename(font)
    font.save(TARGET)
    print(
        f"{TARGET.relative_to(ROOT)}：{len(text)} 字，"
        f"{SOURCE.stat().st_size:,} → {TARGET.stat().st_size:,} bytes"
    )


if __name__ == "__main__":
    main()
