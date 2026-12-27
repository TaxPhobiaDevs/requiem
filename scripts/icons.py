# /// script
# requires-python = ">=3.10"
# dependencies = ["resvg-py==0.6.0", "pillow==13.0.0"]
# ///
"""Make Requiem's icons from the mark's SVGs. Run it with scripts/icons.sh.

The mark has two parts, by id: `hold`, the arc and its stem, and `moment`, the
dot; `ground` is the arch they fill. glyph.svg is the mark; glyph-16, glyph-20 and glyph-24 are the same drawn
on the pixels of those sizes.

What's made from them, each at the pixel size it's shown at, so the system
never scales one (that made them blurred):
- The tray on Windows and Linux (tray/STATE-N.png): white on a dark ground, its
  own arch and a pixel more, so it reads on a light bar as well as a dark one. While capturing, `hold` is
  in the state's colour (theme.rs: live, rec, stream) and the dot stays white.
- The app icon (glyph-icon/N.png): the window's, and those of Linux's icon
  theme. The same up to 32 px, where the mark needs all the room; bigger, on
  a plate. PNG, not SVG: the small sizes have drawings of their own.
- icon.ico, for Windows: the same, but on its own ground up to 64 px, as the
  taskbar shows it at 24 to 48 and the window's icon there is tray/glyph-64.png.
- macOS's menu bar (tray-mac.png): the mark alone, 32 px with 2 px clear.
  Shown as a template image, which macOS tints. While capturing the app colours
  it (tray_badge.rs) and needs to know which part is the dot: tray-mac-dot.png.
- macOS's app icon: icon-mac.svg, the mark on Apple's plate, icon-1024.png and
  hasteclip.icns from it.
- The empty library page (glyph.png): 512 px in the middle of a 768 canvas,
  tinted by the theme.
"""

import io
import struct
import xml.etree.ElementTree as ET
from pathlib import Path

import resvg_py
from PIL import Image

ASSETS = Path(__file__).resolve().parent.parent / "crates/app/assets"
SVG = "{http://www.w3.org/2000/svg}"
WHITE = "#ffffff"
BLACK = "#000000"
STATES = {"glyph": WHITE, "clipping": "#3DD68C", "recording": "#FF5050", "streaming": "#A970FF"}
TRAY_SIZES = (16, 20, 24, 28, 32, 40, 48, 64)
APP_SIZES = (16, 22, 24, 32, 48, 64, 96, 128, 192, 256)
ICO_SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)
# Where the mark is in glyph.svg: (4, 4) to (60, 60).
START, SPAN = 4, 56


def parts(name: str) -> dict[str, tuple[str, str]]:
    """Each part of a mark's SVG, by id: its element's name and attributes."""
    out = {}
    for el in ET.parse(ASSETS / name).getroot():
        if "id" in el.attrib:
            attrs = " ".join(f'{k}="{v}"' for k, v in el.attrib.items() if k != "id")
            out[el.attrib["id"]] = (el.tag.removeprefix(SVG), attrs)
    assert set(out) == {"ground", "hold", "moment"}, name
    return out


BIG = parts("glyph.svg")
SMALL = {n: parts(f"glyph-{n}.svg") for n in (16, 20, 24)}


def png(svg: str, size: int) -> bytes:
    return bytes(resvg_py.svg_to_bytes(svg_string=svg, width=size, height=size, skip_system_fonts=True))


def canvas(size: float, body: str) -> str:
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}">{body}</svg>'


def draw(mark: dict, at: float, scale: float, hold: str | None = WHITE, moment: str | None = WHITE, ground: float = 0) -> str:
    """The mark moved by `at` and scaled. A part whose colour is None is left
    out; `ground`: how far the dark ground reaches past the mark, if any."""
    body = ""
    if ground:
        d = mark["ground"][1]
        body += f'<g stroke="{BLACK}" stroke-width="{2 * ground / scale}" stroke-linejoin="round"><path {d} style="fill:{BLACK}"/></g>'
    for name, colour in (("hold", hold), ("moment", moment)):
        if colour:
            tag, attrs = mark[name]
            body += f'<{tag} {attrs} fill="{colour}"/>'
    return f'<g transform="translate({at} {at}) scale({scale})">{body}</g>'


def fitted(size: float, margin: float, **look) -> str:
    """glyph.svg filling `size` but for `margin` all round."""
    scale = (size - 2 * margin) / SPAN
    return draw(BIG, margin - START * scale, scale, **look)


def grounded(size: int, hold: str = WHITE) -> bytes:
    """The mark on its own ground, for a bar of any colour."""
    drawn = max((n for n in SMALL if n <= size), default=16)
    if size - drawn <= 2:
        body = draw(SMALL[drawn], (size - drawn) / 2, 1, hold=hold, ground=1)
    else:
        # 2 px clear puts the stem, a quarter of the mark, on whole pixels.
        body = fitted(size, 2, hold=hold, ground=min(2, size / 28))
    return png(canvas(size, body), size)


def plated(size: int) -> bytes:
    """The mark on a plate that nearly fills the icon."""
    edge = round(size / 32)
    side = size - 2 * edge
    plate = f'<rect x="{edge}" y="{edge}" width="{side}" height="{side}" rx="{side * 0.225}"/>'
    margin = round(size * 0.215)
    return png(canvas(size, plate + fitted(size, margin)), size)


def mac_svg() -> str:
    mark = "\n  ".join(f'<{tag} id="{name}" {attrs}/>' for name, (tag, attrs) in BIG.items() if name != "ground")
    # 480 of the plate's 824, and 6 up: the open right side leaves the mark's
    # weight low.
    scale = 480 / SPAN
    x = 512 - 32 * scale
    return f"""<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <!-- Made by scripts/icons.sh from glyph.svg: change that one.
       Apple's icon grid: an 824 plate, 100 in, corners of 185.4, a soft shadow. -->
  <defs>
    <filter id="shadow" x="-20%" y="-20%" width="140%" height="140%">
      <feDropShadow dx="0" dy="10" stdDeviation="10" flood-color="#000" flood-opacity="0.3"/>
    </filter>
  </defs>
  <rect x="100" y="100" width="824" height="824" rx="185.4" fill="#000" filter="url(#shadow)"/>
  <g transform="translate({x:.3f} {x - 6:.3f}) scale({scale:.5f})" fill="#fff">
  {mark}
  </g>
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
            write(f"tray/{state}-{size}.png", grounded(size, colour))
    for size in APP_SIZES:
        write(f"glyph-icon/{size}.png", grounded(size) if size <= 32 else plated(size))
    write("icon.ico", ico([(size, grounded(size) if size <= 64 else plated(size)) for size in ICO_SIZES]))
    write("tray-mac.png", png(canvas(36, fitted(36, 2)), 36))
    write("tray-mac-dot.png", png(canvas(36, fitted(36, 2, hold=None)), 36))
    write("glyph.png", png(canvas(768, draw(BIG, 128, 8)), 768))
    mac = mac_svg()
    write("icon-mac.svg", mac.encode())
    write("icon-1024.png", png(mac, 1024))
    write("hasteclip.icns", icns(mac))
    print("icons made")


if __name__ == "__main__":
    main()
