# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Draw the background of the micwm disk image window.

The window is 660 x 400 points. The scene is meadow.webp, a 1320 x 800 crop of
the landing page's meadow (`magick site/meadow.webp -crop 1320x800+176+0`). Over
it go a pixel caption and the pixel arrow of the landing page's "Get started"
button, which points from the app icon at (165, 200) to the Applications folder
at (495, 200).

`assets/dmg/build.sh` runs this with ImageMagick's `magick` on the PATH and
combines the two PNGs it writes into background.tiff.
"""

import struct
import subprocess
import sys
import zlib
from pathlib import Path

type Rgba = tuple[int, int, int, int]

WIDTH, HEIGHT = 660, 400
CAPTION = "Drag micwm to Applications"
CAPTION_Y = 52
CAPTION_PIXEL = 3
ARROW_CENTER = (330, 200)
ARROW_PIXEL = 6


def hex_rgba(value: str) -> Rgba:
    """Turn "#rrggbb" into an opaque RGBA tuple."""
    return (int(value[1:3], 16), int(value[3:5], 16), int(value[5:7], 16), 255)


PAPER = hex_rgba("#fffdf1")
SUN = hex_rgba("#ffdf58")
GLOW = hex_rgba("#badfff")
SHADOW = hex_rgba("#165eb9")

# Nine rows per glyph: 0-6 hold capitals and ascenders, 2-6 the x-height, and
# 7-8 descenders.
FONT = {
    " ": "... ... ... ... ... ... ... ... ...",
    "A": ".###. #...# #...# ##### #...# #...# #...# ..... .....",
    "D": "####. #...# #...# #...# #...# #...# ####. ..... .....",
    "a": "..... ..... .###. ....# .#### #...# .#### ..... .....",
    "c": ".... .... .### #... #... #... .### .... ....",
    "g": "..... ..... .#### #...# #...# #...# .#### ....# ####.",
    "i": "# . # # # # # . .",
    "l": "#. #. #. #. #. #. .# .. ..",
    "m": "..... ..... ####. #.#.# #.#.# #.#.# #.#.# ..... .....",
    "n": "..... ..... ####. #...# #...# #...# #...# ..... .....",
    "o": "..... ..... .###. #...# #...# #...# .###. ..... .....",
    "p": "..... ..... ####. #...# #...# #...# ####. #.... #....",
    "r": ".... .... #.## ##.. #... #... #... .... ....",
    "s": "..... ..... .#### #.... .###. ....# ####. ..... .....",
    "t": "... .#. ### .#. .#. .#. ..# ... ...",
    "w": "..... ..... #...# #...# #.#.# #.#.# .#.#. ..... .....",
}

# The arrow of the landing page's "Get started" button, one 2 x 2 block of its
# 18 x 18 grid per pixel, with a longer shaft.
ARROW = [
    "............#...",
    ".............#..",
    "..............#.",
    "################",
    "..............#.",
    ".............#..",
    "............#...",
]


class Canvas:
    """An RGBA image of whole points, `scale` device pixels per point."""

    def __init__(self, scale: int) -> None:
        """Make a transparent canvas of the window's size at `scale`."""
        self.scale = scale
        self.width = WIDTH * scale
        self.height = HEIGHT * scale
        self.rows = [bytearray(self.width * 4) for _ in range(self.height)]

    def square(self, x: int, y: int, size: int, color: Rgba) -> None:
        """Fill a size x size point square whose top left is (x, y)."""
        s = self.scale
        for row in range(y * s, (y + size) * s):
            line = self.rows[row]
            line[x * s * 4 : (x + size) * s * 4] = bytes(color) * (size * s)

    def png(self) -> bytes:
        """Encode the canvas as an RGBA PNG."""
        raw = b"".join(b"\x00" + bytes(row) for row in self.rows)

        def chunk(kind: bytes, data: bytes) -> bytes:
            body = kind + data
            crc = struct.pack(">I", zlib.crc32(body))
            return struct.pack(">I", len(data)) + body + crc

        header = struct.pack(">IIBBBBB", self.width, self.height, 8, 6, 0, 0, 0)
        return b"".join(
            [
                b"\x89PNG\r\n\x1a\n",
                chunk(b"IHDR", header),
                chunk(b"IDAT", zlib.compress(raw, 9)),
                chunk(b"IEND", b""),
            ]
        )


def sprite(
    canvas: Canvas,
    rows: list[str],
    origin: tuple[int, int],
    pixel: int,
    color: Rgba,
) -> None:
    """Draw a bitmap of '#' and '.' with paper-style drop shadows.

    Like the landing page wordmark, each lit pixel gets a light line under it
    and a dark shadow under that.
    """
    x0, y0 = origin
    lit = [
        (x0 + col * pixel, y0 + row * pixel)
        for row, line in enumerate(rows)
        for col, ch in enumerate(line)
        if ch == "#"
    ]
    shadow = pixel // 2 + 1
    for x, y in lit:
        canvas.square(x, y + shadow + 1, pixel, SHADOW)
        canvas.square(x, y + shadow, pixel, SHADOW)
    for x, y in lit:
        canvas.square(x, y + 1, pixel, GLOW)
    for x, y in lit:
        canvas.square(x, y, pixel, color)


def caption(canvas: Canvas) -> None:
    """Draw the caption centered at CAPTION_Y, with "micwm" in sun yellow."""
    glyphs = [FONT[ch].split() for ch in CAPTION]
    width = sum(len(g[0]) + 1 for g in glyphs) - 1
    x = (WIDTH - width * CAPTION_PIXEL) // 2
    accent = range(CAPTION.index("micwm"), CAPTION.index("micwm") + len("micwm"))
    for i, glyph in enumerate(glyphs):
        color = SUN if i in accent else PAPER
        sprite(canvas, glyph, (x, CAPTION_Y), CAPTION_PIXEL, color)
        x += (len(glyph[0]) + 1) * CAPTION_PIXEL


def arrow(canvas: Canvas) -> None:
    """Draw the arrow centered on ARROW_CENTER."""
    cx, cy = ARROW_CENTER
    x = cx - len(ARROW[0]) * ARROW_PIXEL // 2
    y = cy - len(ARROW) * ARROW_PIXEL // 2
    sprite(canvas, ARROW, (x, y), ARROW_PIXEL, PAPER)


def main() -> None:
    """Write background.png and background@2x.png into the folder in argv[1]."""
    here = Path(__file__).resolve().parent
    out = Path(sys.argv[1])
    scene = here / "meadow.webp"
    for scale, name in ((1, "background.png"), (2, "background@2x.png")):
        canvas = Canvas(scale)
        caption(canvas)
        arrow(canvas)
        overlay = out / f"overlay@{scale}x.png"
        overlay.write_bytes(canvas.png())
        size = f"{WIDTH * scale}x{HEIGHT * scale}"
        subprocess.run(  # noqa: S603 - fixed arguments, magick from the PATH
            [  # noqa: S607
                "magick",
                str(scene),
                "-filter",
                "Box",
                "-resize",
                f"{size}!",
                "(",
                "-size",
                f"{WIDTH * scale}x{HEIGHT * scale * 45 // 100}",
                "gradient:#00398470-#00398400",
                "-background",
                "none",
                "-extent",
                size,
                ")",
                "-composite",
                str(overlay),
                "-composite",
                "-strip",
                "-define",
                "png:exclude-chunks=date,time",
                str(out / name),
            ],
            check=True,
        )
        overlay.unlink()
    sys.stdout.write(f"wrote background.png and background@2x.png in {out}\n")


if __name__ == "__main__":
    main()
