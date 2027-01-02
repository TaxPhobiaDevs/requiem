# /// script
# requires-python = ">=3.10"
# dependencies = ["resvg-py==0.6.0", "pillow==13.0.0"]
# ///
"""Make Tempo's icons from the mark's SVGs. Run it with scripts/icons.sh.

The mark is one path, `mark`: an hourglass of liquid metal.
glyph.svg is the mark; glyph-16, glyph-20 and glyph-24 are the same drawn on the
pixels of those sizes.

What's made from them, each at the pixel size it's shown at, so the system
never scales one (that made them blurred):
- The tray on Windows and Linux (tray/STATE-N.png): the mark alone, everything
  round it transparent. Idle, white for a dark taskbar (glyph),
  near black for a light one (glyph-light), and a grey where the bar's
  colour can't be known, Linux's (glyph-any); while capturing, in the state's
  colour: between theme.rs's dark and light ones, so it reads on both bars.
- The app icon (glyph-icon/N.png): the window's, and those of Linux's icon
  theme. The mark in chrome on a near-black plate. PNG, not SVG: the small sizes have
  drawings of their own.
- icon.ico, for Windows: the same.
- macOS's menu bar (tray-mac.png): the mark alone, 36 px with 2 px clear.
  Shown as a template image, which macOS tints; while capturing the app colours
  it (tray_badge.rs).
- macOS's app icon: icon-mac.svg, the mark on Apple's plate, icon-1024.png and
  tempo.icns from it.
- The empty library page (glyph.png): 512 px in the middle of a 768 canvas,
  tinted by the theme.
- Discord's art asset (discord-logo.png): the plate, edge to edge.
"""

import io
import struct
import xml.etree.ElementTree as ET
from pathlib import Path

import resvg_py
from PIL import Image

ASSETS = Path(__file__).resolve().parent.parent / "crates/app/assets"
WHITE = "#ffffff"
# The plate, lighter at the top.
PLATE = ("#25272b", "#0c0d0f")
# Polished chrome, from the mark's top left: the sharp step in the middle is
# the horizon a mirror shows.
CHROME = ((0, "#ffffff"), (0.28, "#cfd5de"), (0.49, "#5d6674"), (0.52, "#eef2f7"), (0.78, "#9aa2b1"), (1, "#f7f9fc"))
# The same without the step, which only smudges a small icon.
SILVER = ((0, "#ffffff"), (1, "#b4bcc9"))
STATES = {
    "glyph": WHITE,
    "glyph-light": "#1f1f1f",
    "glyph-any": "#868b94",
    "clipping": "#1DB874",
    "recording": "#F0443F",
    "streaming": "#9B5CF6",
}
TRAY_SIZES = (16, 20, 24, 28, 32, 40, 48, 64)
APP_SIZES = (16, 22, 24, 32, 48, 64, 96, 128, 192, 256)
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
# Where the mark is in glyph.svg: a 56 square at (4, 4).
START, SPAN = 4, 56


def path(name: str) -> str:
    """The `d` of a mark's SVG."""
    return next(el.attrib["d"] for el in ET.parse(ASSETS / name).getroot() if el.attrib.get("id") == "mark")


BIG = path("glyph.svg")
SMALL = {n: path(f"glyph-{n}.svg") for n in (16, 20, 24)}


def png(svg: str, size: int) -> bytes:
    return bytes(resvg_py.svg_to_bytes(svg_string=svg, width=size, height=size, skip_system_fonts=True))


def canvas(size: float, body: str) -> str:
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">{body}</svg>'


def draw(d: str, at: float, scale: float, colour: str) -> str:
    """The mark moved by `at` and scaled."""
    return f'<g transform="translate({at} {at}) scale({scale})"><path fill-rule="evenodd" fill="{colour}" d="{d}"/></g>'


def fitted(size: float, margin: float, colour: str = WHITE) -> str:
    """glyph.svg filling `size` but for `margin` all round."""
    scale = (size - 2 * margin) / SPAN
    return draw(BIG, margin - START * scale, scale, colour)


def alone(size: int, colour: str) -> bytes:
    """The mark on nothing, for a bar."""
    drawn = max((n for n in SMALL if n <= size), default=16)
    if size - drawn <= 2:
        body = draw(SMALL[drawn], (size - drawn) // 2, 1, colour)
    else:
        body = fitted(size, round(size / 16), colour)
    return png(canvas(size, body), size)


def linear(name: str, stops, ends: str) -> str:
    inner = "".join(f'<stop offset="{at}" stop-color="{colour}"/>' for at, colour in stops)
    return f'<linearGradient id="{name}" {ends}>{inner}</linearGradient>'


def defs(metal=CHROME) -> str:
    """The plate's gradient, the mark's metal, and the light on its edges."""
    plate = linear("plate", zip((0, 1), PLATE), 'x1="0" y1="0" x2="0" y2="1"')
    # In the mark's own units.
    metal = linear("metal", metal, 'gradientUnits="userSpaceOnUse" x1="14" y1="10" x2="54" y2="62"')
    bevel = (
        '<filter id="bevel" x="-20%" y="-20%" width="140%" height="140%">'
        '<feGaussianBlur in="SourceAlpha" stdDeviation="0.9" result="blur"/>'
        '<feSpecularLighting in="blur" surfaceScale="2.6" specularConstant="0.75" specularExponent="24" lighting-color="#fff" result="light">'
        '<feDistantLight azimuth="235" elevation="42"/></feSpecularLighting>'
        '<feComposite in="light" in2="SourceAlpha" operator="in" result="lit"/>'
        '<feComposite in="SourceGraphic" in2="lit" operator="arithmetic" k2="1" k3="1"/></filter>'
    )
    return f"<defs>{plate}{metal}{bevel}</defs>"


def metal_mark(at: float, scale: float, relief: bool) -> str:
    """The mark in metal, with its shadow and lit edges if `relief`."""
    shadow = f'<path d="{BIG}" transform="translate(0 1.4)" fill="#000" opacity="0.45"/>' if relief else ""
    lit = ' filter="url(#bevel)"' if relief else ""
    return f'<g transform="translate({at:.3f} {at:.3f}) scale({scale:.5f})">{shadow}<path fill="url(#metal)"{lit} d="{BIG}"/></g>'


def plated(size: int, edge: int | None = None, rounded: float = 0.225) -> bytes:
    """The mark on a plate that nearly fills the icon."""
    edge = round(size / 32) if edge is None else edge
    side = size - 2 * edge
    plate = f'<rect x="{edge}" y="{edge}" width="{side}" height="{side}" rx="{side * rounded}" fill="url(#plate)"/>'
    # A faint rim, to hold the plate off a dark background. Not on small ones,
    # nor edge to edge.
    if size >= 48 and rounded:
        line = size / 64
        inner = side - line
        plate += f'<rect x="{edge + line / 2}" y="{edge + line / 2}" width="{inner}" height="{inner}" rx="{side * rounded - line / 2}" fill="none" stroke="{WHITE}" stroke-opacity="0.14" stroke-width="{line}"/>'
    # Small, the mark needs all the room there is.
    margin = size * (0.12 if size <= 32 else 0.18)
    scale = (size - 2 * margin) / SPAN
    mark = metal_mark(margin - START * scale, scale, size >= 48)
    return png(canvas(size, defs(CHROME if size >= 48 else SILVER) + plate + mark), size)


def mac_svg() -> str:
    # 540 of the plate's 824.
    scale = 540 / SPAN
    x = 512 - 32 * scale
    shadow = '<filter id="shadow" x="-20%" y="-20%" width="140%" height="140%"><feDropShadow dx="0" dy="10" stdDeviation="10" flood-color="#000" flood-opacity="0.3"/></filter>'
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <!-- Made by scripts/icons.sh from glyph.svg: change that one.
       Apple's icon grid: an 824 plate, 100 in, corners of 185.4, a soft shadow. -->
  {defs()}
  <defs>{shadow}</defs>
  <rect x="100" y="100" width="824" height="824" rx="185.4" fill="url(#plate)" filter="url(#shadow)"/>
  <rect x="106" y="106" width="812" height="812" rx="179.4" fill="none" stroke="{WHITE}" stroke-opacity="0.14" stroke-width="12"/>
  {metal_mark(x, scale, True)}
</svg>
"""


def ico(images: list[tuple[int, bytes]]) -> bytes:
    head, data = struct.pack("<HHH", 0, 1, len(images)), b""
    start = 6 + 16 * len(images)
    for size, img in images:
        side = size % 256  # 256 is written as 0
        head += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(img), start + len(data))
        data += img
    return head + data


def packed(channel: bytes) -> bytes:
    """One channel in the run-length packing of an icns' small icons."""
    out, i, plain = b"", 0, b""

    def flush() -> bytes:
        return b"".join(bytes([len(p) - 1]) + p for p in (plain[k : k + 128] for k in range(0, len(plain), 128)))

    while i < len(channel):
        run = 1
        while run < 130 and i + run < len(channel) and channel[i + run] == channel[i]:
            run += 1
        if run >= 3:
            out += flush() + bytes([run + 125, channel[i]])
            plain = b""
        else:
            plain += channel[i : i + run]
        i += run
    return out + flush()


def icns(svg: str) -> bytes:
    def argb(size: int) -> bytes:
        r, g, b, a = Image.open(io.BytesIO(png(svg, size))).convert("RGBA").split()
        return b"ARGB" + b"".join(packed(c.tobytes()) for c in (a, r, g, b))

    kinds = {"ic11": 32, "ic12": 64, "ic07": 128, "ic13": 256, "ic08": 256, "ic14": 512, "ic09": 512, "ic10": 1024}
    chunks = [("ic04", argb(16)), ("ic05", argb(32))] + [(kind, png(svg, size)) for kind, size in kinds.items()]
    body = b"".join(kind.encode() + struct.pack(">I", 8 + len(data)) + data for kind, data in chunks)
    return b"icns" + struct.pack(">I", 8 + len(body)) + body


def main() -> None:
    def write(name: str, data: bytes) -> None:
        path = ASSETS / name
        path.parent.mkdir(exist_ok=True)
        path.write_bytes(data)

    for state, colour in STATES.items():
        for size in TRAY_SIZES:
            write(f"tray/{state}-{size}.png", alone(size, colour))
    for size in APP_SIZES:
        write(f"glyph-icon/{size}.png", plated(size))
    write("icon.ico", ico([(size, plated(size)) for size in ICO_SIZES]))
    write("tray-mac.png", png(canvas(36, fitted(36, 2)), 36))
    write("glyph.png", png(canvas(768, draw(BIG, 128, 8, WHITE)), 768))
    mac = mac_svg()
    write("icon-mac.svg", mac.encode())
    write("icon-1024.png", png(mac, 1024))
    write("tempo.icns", icns(mac))
    write("discord-logo.png", plated(1024, edge=0, rounded=0))
    print("icons made")


if __name__ == "__main__":
    main()
