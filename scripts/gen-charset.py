#!/usr/bin/env python3
"""Generate scripts/charset-3500.txt: GB2312 level-1 hanzi (3755 chars) + ASCII.

The subset pipeline (scripts/subset-fonts.sh) uses this file as the `--text-file`
for pyftsubset so that CJK fonts ship only the character set a Chinese desktop
user actually needs, keeping the installer lean while still covering daily text.
"""

from pathlib import Path

OUT = Path(__file__).resolve().parent / "charset-3500.txt"


def gb2312_level1() -> list[str]:
    chars: list[str] = []
    for hi in range(0xB0, 0xD8):  # 0xB0A1 .. 0xD7FE
        for lo in range(0xA1, 0xFF):
            try:
                chars.append(bytes([hi, lo]).decode("gb2312"))
            except UnicodeDecodeError:
                continue
    return chars


def main() -> None:
    chars = [chr(c) for c in range(0x20, 0x7F)]
    chars += gb2312_level1()
    OUT.write_text("".join(chars), encoding="utf-8")
    print(f"wrote {OUT} ({len(chars)} chars)")


if __name__ == "__main__":
    main()
