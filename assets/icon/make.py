# /// script
# requires-python = ">=3.13"
# dependencies = []
# ///
"""Draw the micwm app icon as pixel art and write the .iconset PNGs.

The icon is the three blocks of the landing page logo (site/tile.svg) in paper,
floating in a sky-blue tile over a grassy hill with a dark ledge. It is drawn on
a pixel grid and scaled up by whole numbers, so every size stays crisp. The two
smallest sizes get their own grids, because the large one cannot shrink without
blurring.

`assets/icon/build.sh` runs this and then packs the PNGs into micwm.icns.
"""

import struct
import sys
import zlib
from dataclasses import dataclass
from pathlib import Path

type Rgba = tuple[int, int, int, int]
type Canvas = list[list[Rgba]]
type Pixels = set[tuple[int, int]]

CLEAR: Rgba = (0, 0, 0, 0)


def hex_rgba(value: str) -> Rgba:
    """Turn "#rrggbb" into an opaque RGBA tuple."""
    return (int(value[1:3], 16), int(value[3:5], 16), int(value[5:7], 16), 255)


PAPER = hex_rgba("#fffdf1")
SKY = hex_rgba("#008aff")
GLOW = hex_rgba("#badfff")
SHADOW = hex_rgba("#165eb9")
LEDGE = hex_rgba("#13569e")
LEDGE_DARK = hex_rgba("#0d3f78")
GRASS = hex_rgba("#4fb83a")
GRASS_TOP = hex_rgba("#8fdc4a")
SOIL = hex_rgba("#2f7d2e")
SOIL_DARK = hex_rgba("#1d5424")
SUN = hex_rgba("#ffdf58")
INK = hex_rgba("#102946")

NEIGHBORS = ((1, 0), (-1, 0), (0, 1), (0, -1))


@dataclass(frozen=True)
class Logo:
    """Proportions of the logo: a tall block on the left, two on the right.

    Attributes:
        width: Width of the whole logo.
        height: Height of the whole logo.
        gap: Space between the blocks.
        notch: Size of the square cut from each outer corner.
        split: Height of the upper right block.

    """

    width: int
    height: int
    gap: int
    notch: int
    split: int

    def pixels(self) -> Pixels:
        """Return the pixels the logo covers, with its top left at (0, 0)."""
        w, h, n = self.width, self.height, self.notch
        left = (w - self.gap + 1) // 2
        right_x = left + self.gap
        lower_y = self.split + self.gap
        corners = [(0, 0), (0, h - n), (w - n, 0), (w - n, h - n)]
        cut = {
            (cx + x, cy + y) for cx, cy in corners for x in range(n) for y in range(n)
        }
        pixels: Pixels = set()
        for y in range(h):
            for x in range(w):
                in_left = x < left
                in_right = x >= right_x and (y < self.split or y >= lower_y)
                if (in_left or in_right) and (x, y) not in cut:
                    pixels.add((x, y))
        return pixels


@dataclass(frozen=True)
class Ridge:
    """A hill along the bottom of the tile.

    Attributes:
        fill: Color of the hill.
        crest: Color of its top edge.
        peaks: (x, height, run) of each peak: the hill rises one pixel every
            `run` columns towards it.

    """

    fill: Rgba
    crest: Rgba
    peaks: tuple[tuple[int, int, int], ...]


@dataclass(frozen=True)
class Grid:
    """Pixel geometry of one icon grid.

    Attributes:
        size: Width and height of the grid.
        inset: Gap between the grid edge and the tile's ink outline.
        radius: Tile corner radius.
        ledge: Height of the ledge under the tile face.
        logo: The logo's proportions.
        glow: Whether the logo gets a light line above its dark shadow.
        sparkles: (x, y, arm, color) of each twinkle.
        ridges: Hills, drawn back to front.
        ground: Rows at the bottom of the face the logo is centered above.

    """

    size: int
    inset: int
    radius: int
    ledge: int
    logo: Logo
    glow: bool = False
    sparkles: tuple[tuple[int, int, int, Rgba], ...] = ()
    ridges: tuple[Ridge, ...] = ()
    ground: int = 0


def rounded(size: int, inset: int, radius: int) -> Pixels:
    """Return a square with stepped, circular corners, `inset` from each edge."""
    lo, hi = inset, size - inset
    pixels: Pixels = set()
    for y in range(lo, hi):
        for x in range(lo, hi):
            cx = min(max(x + 0.5, lo + radius), hi - radius)
            cy = min(max(y + 0.5, lo + radius), hi - radius)
            if (x + 0.5 - cx) ** 2 + (y + 0.5 - cy) ** 2 <= radius**2:
                pixels.add((x, y))
    return pixels


def shifted(pixels: Pixels, dx: int, dy: int) -> Pixels:
    """Return the pixels moved by (dx, dy)."""
    return {(x + dx, y + dy) for x, y in pixels}


def sparkle(cx: int, cy: int, arm: int) -> Pixels:
    """Return a plus-shaped twinkle like those around the landing page wordmark."""
    pixels = {(cx + d, cy) for d in range(-arm, arm + 1)}
    pixels |= {(cx, cy + d) for d in range(-arm, arm + 1)}
    if arm > 1:
        pixels |= {(cx + dx, cy + dy) for dx in (-1, 0, 1) for dy in (-1, 0, 1)}
    return pixels


def ridge_pixels(ridge: Ridge, size: int, bottom: int) -> Pixels:
    """Return the pixels of a hill standing on row `bottom`."""
    pixels: Pixels = set()
    for x in range(size):
        height = max(h - abs(x - px) // run for px, h, run in ridge.peaks)
        pixels |= {(x, bottom - d) for d in range(max(height, 0))}
    return pixels


def draw(grid: Grid) -> Canvas:
    """Draw one icon grid."""
    n = grid.size
    canvas: Canvas = [[CLEAR] * n for _ in range(n)]

    def fill(pixels: Pixels, color: Rgba) -> None:
        for x, y in pixels:
            if 0 <= x < n and 0 <= y < n:
                canvas[y][x] = color

    outline = rounded(n, grid.inset + 1, grid.radius - 1)
    rim = set().union(*(shifted(outline, dx, dy) for dx, dy in NEIGHBORS))
    fill(rim - outline, INK)
    face = outline & shifted(outline, 0, -grid.ledge)
    ledge, ledge_dark = (SOIL, SOIL_DARK) if grid.ridges else (LEDGE, LEDGE_DARK)
    fill(outline, ledge)
    fill(outline - shifted(outline, 0, -1), ledge_dark)

    face_top = min(y for _, y in face)
    face_bottom = max(y for _, y in face)
    fill(face, SKY)
    for ridge in grid.ridges:
        hill = ridge_pixels(ridge, n, face_bottom)
        fill(hill & face, ridge.fill)
        fill((hill - shifted(hill, 0, 1)) & face, ridge.crest)

    sky_bottom = face_bottom - grid.ground
    left = (n - grid.logo.width) // 2
    top = face_top + (sky_bottom - face_top + 1 - grid.logo.height) // 2
    logo = shifted(grid.logo.pixels(), left, top)
    depth = 3 if grid.glow else 1
    fill(shifted(logo, 0, depth) & face, SHADOW)
    fill(shifted(logo, 0, depth - 1) & face, SHADOW)
    if grid.glow:
        fill(shifted(logo, 0, 1), GLOW)
    fill(logo, PAPER)

    for x, y, arm, color in grid.sparkles:
        fill(sparkle(x, y, arm) & face, color)
    return canvas


def png(canvas: Canvas, scale: int) -> bytes:
    """Encode a canvas as an RGBA PNG, each pixel a scale x scale square."""
    rows = []
    for row in canvas:
        line = b"".join(bytes(px) * scale for px in row)
        rows.extend([b"\x00" + line] * scale)
    side = len(canvas) * scale

    def chunk(kind: bytes, data: bytes) -> bytes:
        body = kind + data
        crc = struct.pack(">I", zlib.crc32(body))
        return struct.pack(">I", len(data)) + body + crc

    header = struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)
    return b"".join(
        [
            b"\x89PNG\r\n\x1a\n",
            chunk(b"IHDR", header),
            chunk(b"IDAT", zlib.compress(b"".join(rows), 9)),
            chunk(b"IEND", b""),
        ]
    )


GRID_16 = Grid(
    size=16,
    inset=1,
    radius=3,
    ledge=1,
    logo=Logo(10, 9, 1, 1, 4),
    ridges=(Ridge(GRASS, GRASS_TOP, ((0, 1, 99),)),),
    ground=1,
)
GRID_32 = Grid(
    size=32,
    inset=3,
    radius=6,
    ledge=1,
    logo=Logo(16, 13, 2, 1, 6),
    sparkles=((26, 6, 1, SUN),),
    ridges=(Ridge(GRASS, GRASS_TOP, ((0, 3, 9), (10, 4, 4), (26, 3, 4))),),
    ground=2,
)
GRID_64 = Grid(
    size=64,
    inset=6,
    radius=12,
    ledge=3,
    logo=Logo(30, 26, 3, 3, 12),
    glow=True,
    sparkles=((50, 13, 2, SUN), (12, 18, 1, PAPER)),
    ridges=(Ridge(GRASS, GRASS_TOP, ((0, 5, 99), (16, 9, 4), (49, 8, 4))),),
    ground=4,
)

# iconset file name -> (grid, scale)
ICONSET = {
    "icon_16x16.png": (GRID_16, 1),
    "icon_16x16@2x.png": (GRID_32, 1),
    "icon_32x32.png": (GRID_32, 1),
    "icon_32x32@2x.png": (GRID_64, 1),
    "icon_128x128.png": (GRID_64, 2),
    "icon_128x128@2x.png": (GRID_64, 4),
    "icon_256x256.png": (GRID_64, 4),
    "icon_256x256@2x.png": (GRID_64, 8),
    "icon_512x512.png": (GRID_64, 8),
    "icon_512x512@2x.png": (GRID_64, 16),
}


def main() -> None:
    """Write every iconset PNG into micwm.iconset next to this script."""
    out = Path(__file__).resolve().parent / "micwm.iconset"
    out.mkdir(exist_ok=True)
    drawn = {grid: draw(grid) for grid in (GRID_16, GRID_32, GRID_64)}
    for name, (grid, scale) in ICONSET.items():
        (out / name).write_bytes(png(drawn[grid], scale))
    sys.stdout.write(f"wrote {len(ICONSET)} images to {out}\n")


if __name__ == "__main__":
    main()
