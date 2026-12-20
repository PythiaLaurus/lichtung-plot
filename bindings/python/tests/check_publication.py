"""Fresh wheel-only venv: python -IB check_publication.py [--output DIR].

Check native containers without external readers. Save optional artifacts for
independent decoding. Hashes identify this run; they are not golden values.
"""

import argparse
import base64
from fractions import Fraction
import gzip
from hashlib import sha256
from importlib.metadata import distribution
from importlib.util import find_spec
import io
import json
import os
from pathlib import Path
import re
from struct import iter_unpack, pack, unpack_from
import sys
import xml.etree.ElementTree as ET
from zipfile import ZipFile


SIZE = W, H = 96, 72
DELAYS = [Fraction(1, 5), Fraction(7, 20)]
RASTER = "png rgba jpeg gif webp avif jp2 tiff bmp ppm sgi psd".split()
DIRECT = "svg svgz pdf ps eps pgf pictex pict emf wmf".split() + RASTER


def boxes(data):
    """Walk ISO BMFF or JP2 siblings within the enclosing box."""
    while data:
        size, kind = unpack_from(">I4s", data)
        start = 8
        if size == 1:
            size, = unpack_from(">Q", data, 8)
            start = 16
        assert start <= size <= len(data), (kind, size)
        yield kind, data[start:size]
        data = data[size:]


def box(data, kind):
    matches = [value for key, value in boxes(data) if key == kind]
    assert len(matches) == 1, (kind, len(matches))
    return matches[0]


def timeline(data, codec, expected=DELAYS):
    avif = codec == b"av01"
    brand = {b"av01": b"avis", b"avc1": b"isom"}.get(codec, b"qt  ")
    assert box(data, b"ftyp")[:4] == brand and box(data, b"mdat")
    movie = box(data, b"moov")
    handlers = []
    for kind, track in boxes(movie):
        if kind != b"trak":
            continue
        media = box(track, b"mdia")
        handlers.append(box(media, b"hdlr")[8:12])
        header = box(media, b"mdhd")
        hz, = unpack_from(">I", header, 20 if header[0] else 12)
        table = box(box(media, b"minf"), b"stbl")
        entry = box(box(table, b"stsd")[8:], codec)
        assert unpack_from(">HH", entry, 24) == SIZE
        if codec == b"ap4h":
            assert unpack_from(">H", entry, 74) == (32,)  # includes alpha
        runs = list(iter_unpack(">II", box(table, b"stts")[8:]))
        assert sum(n for n, _ in runs) == len(expected)
        delays = [Fraction(ticks, hz) for n, ticks in runs for _ in range(n)]
        assert delays == expected
    assert sorted(handlers) == ([b"auxv", b"pict"] if avif else [b"vide"])
    if avif:
        h = box(movie, b"mvhd")
        hz, total = unpack_from(">IQ" if h[0] else ">II", h, 20 if h[0] else 12)
        assert Fraction(total, hz) == 3 * sum(expected)


def matroska(data, webm, alpha=False):
    assert data.startswith(b"\x1aE\xdf\xa3")
    header, clusters = data.split(b"\x1fC\xb6u", 1)
    assert b"\x2a\xd7\xb1\x83\x0f\x42\x40" in header  # TimestampScale = 1 ms
    assert (b"webm" if webm else b"matroska") in header
    assert (b"V_VP9" if webm else b"V_FFV1") in header
    assert bytes([0xb0, 0x81, W, 0xba, 0x81, H]) in header
    if webm:
        assert (b"\x53\xc0\x81\x01" in header) == alpha  # Video.AlphaMode
    # BlockDuration, in 1 ms ticks, including the final hold.
    assert clusters.index(b"\x9b\x81\xc8") < clusters.index(b"\x9b\x82\x01\x5e")


def tiff(data, pages):
    order = {b"II": "<", b"MM": ">"}[data[:2]]
    magic, pos = unpack_from(order + "HI", data, 2)
    assert magic == 42
    for _ in range(pages):
        assert pos
        count, = unpack_from(order + "H", data, pos)
        pos += 2
        tags = {}
        for _ in range(count):
            tag, kind, n = unpack_from(order + "HHI", data, pos)
            if tag in (256, 257):
                assert n == 1 and kind in (3, 4)
                tags[tag], = unpack_from(order + ("H" if kind == 3 else "I"), data, pos + 8)
            pos += 12
        assert (tags[256], tags[257]) == SIZE
        pos, = unpack_from(order + "I", data, pos)
    assert pos == 0


def psd(data, native):
    assert data.startswith(b"8BPS\0\1")
    assert unpack_from(">HIIHH", data, 12) == (4, H, W, 8, 3)
    pos = 26
    for _ in range(2):  # color mode and image resources
        pos += 4 + unpack_from(">I", data, pos)[0]
    section, info, count = unpack_from(">IIh", data, pos)
    assert 2 < info < section and pos + 4 + section < len(data)
    assert (count <= -2 if native else count == -1), count


def document(device, data, pages):
    if device == "pdf":
        assert data.startswith(b"%PDF-") and data.rstrip().endswith(b"%%EOF")
        assert len(re.findall(rb"/Type\s*/Page\b", data)) == pages
        assert len(re.findall(rb"/MediaBox\s*\[\s*0\s+0\s+72\s+54\s*\]", data)) == pages
    elif device in ("ps", "eps"):
        assert data.startswith(b"%!PS-Adobe") and data.rstrip().endswith(b"%%EOF")
        assert (b"EPSF" in data.splitlines()[0]) == (device == "eps")
        assert b"%%BoundingBox: 0 0 72 54" in data and data.count(b"%%Page: ") == pages
    elif device == "pictex":
        assert data.count(br"\beginpicture") == data.count(br"\endpicture") == pages
        assert br"\vrule" in data and br"\color[RGB]" in data
    else:
        assert device == "tiff"
        tiff(data, pages)


def png(data):
    assert data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
    assert unpack_from(">II", data, 16) == SIZE
    assert b"IDAT" in data and data.endswith(b"IEND\xae\x42\x60\x82")


def still(files):
    svg = files["svg"]
    root = ET.fromstring(svg)
    assert root.tag == "{http://www.w3.org/2000/svg}svg" and len(root)
    assert gzip.decompress(files["svgz"]) == svg
    assert svg in files["html"] and b"<script" not in files["html"].lower()
    for device in ("pdf", "ps", "eps", "pictex", "tiff"):
        document(device, files[device], 1)
    assert br"\begin{pgfpicture}" in files["pgf"] and br"\pgfqpoint{72bp}{54bp}" in files["pgf"]
    pict = files["pict"]
    assert unpack_from(">6H", pict, 514) == (0, 0, H, W, 17, 0x2ff)
    assert pict.endswith(b"\0\xff")
    emf, wmf = files["emf"], files["wmf"]
    assert emf[40:44] == b" EMF" and unpack_from("<I", emf, 48)[0] == len(emf)
    assert wmf[:4] == b"\xd7\xcd\xc6\x9a" and unpack_from("<H", wmf, 14)[0] == 1440
    png(files["png"])
    raw = files["rgba"]
    assert len(raw) == W * H * 4 and {0, 255} <= set(raw[3::4])
    jpeg = files["jpeg"]
    assert jpeg.startswith(b"\xff\xd8") and jpeg.endswith(b"\xff\xd9")
    sof = re.search(rb"\xff[\xc0-\xc2]..\x08", jpeg, re.S)
    assert sof and unpack_from(">HH", jpeg, sof.end()) == (H, W)
    gif = files["gif"]
    assert gif[:6] == b"GIF89a" and unpack_from("<HH", gif, 6) == SIZE
    assert b"NETSCAPE" not in gif and gif.endswith(b";")
    webp = files["webp"]
    assert webp[:4] == b"RIFF" and webp[8:12] == b"WEBP" and b"ANIM" not in webp
    bits, = unpack_from("<I", webp, webp.index(b"VP8L") + 9)
    assert (bits & 16383, bits >> 14 & 16383) == (W - 1, H - 1)
    avif = files["avif"]
    assert box(avif, b"ftyp")[:4] == b"avif" and box(avif, b"mdat")
    assert b"ispe" + pack(">III", 0, W, H) in box(avif, b"meta")
    jp2 = files["jp2"]
    assert box(jp2, b"jP  ") == b"\r\n\x87\n" and box(jp2, b"jp2c").startswith(b"\xffO")
    assert unpack_from(">II", box(box(jp2, b"jp2h"), b"ihdr")) == (H, W)
    bmp = files["bmp"]
    assert bmp[:2] == b"BM" and len(bmp) == 138 + W * H * 4
    assert unpack_from("<IIIHHI", bmp, 14) == (124, W, H, 1, 32, 3)
    assert bmp[66:74] == b"\0\0\0\xffBGRs"
    header = f"P6\n{W} {H}\n255\n".encode()
    assert files["ppm"].startswith(header) and len(files["ppm"]) == len(header) + W * H * 3
    assert unpack_from(">HBB2xHH", files["sgi"]) == (474, 1, 1, W, H)
    psd(files["psd"], False)


def animations(emit, frames):
    def animate(device, **options):
        return emit(frames, "animation." + device, loop_count=3, **options)

    data = animate("apng", transparent=True)
    png(data)
    assert b"acTL" + pack(">II", 2, 3) in data and b"fdAT" in data
    delays = [Fraction(*unpack_from(">HH", data, m.end() + 20))
              for m in re.finditer(b"fcTL", data)]
    assert delays == DELAYS
    data = animate("gif")
    assert data.startswith(b"GIF89a") and b"NETSCAPE2.0\x03\x01\x02\x00" in data
    assert re.findall(rb"!\xf9\x04.(..)", data, re.S) == [b"\x14\0", b"#\0"]
    data = animate("webp", transparent=True, lossless=True)
    assert data[:4] == b"RIFF" and data[8:16] == b"WEBPVP8X" and data[20] & 0x12 == 0x12
    assert data[30:34] == b"ANIM" and unpack_from("<H", data, 42) == (3,)
    assert [int.from_bytes(data[m.end()+16:m.end()+19], "little")
            for m in re.finditer(b"ANMF", data)] == [200, 350]
    timeline(animate("avif", transparent=True, lossless=True, speed=10), b"av01")


def archive(data, expected, timed):
    with ZipFile(io.BytesIO(data)) as package:
        manifest = json.loads(package.read("manifest.json"))
        assert manifest["version"] == 1 and len(package.namelist()) == 3
        for item, image, delay in zip(manifest["items"], expected, DELAYS, strict=True):
            name = item["name"]
            assert not name.startswith("/") and ".." not in name.split("/") and "\\" not in name
            assert package.read(name) == image and sha256(image).hexdigest() == item["sha256"]
            assert (item["width"], item["height"], item["unit"], item["mime"]) == (*SIZE, "px", "image/png")
            if timed:
                assert item["duration_seconds"] == str(delay)
            else:
                assert "duration_seconds" not in item


def players(emit, frames, expected):
    for mode in ("frames", "webm", "mp4"):
        opts = dict(playback="frames") if mode == "frames" else dict(playback="video", video=mode)
        html = emit(frames, mode + ".html", loop_count=3, scale=1, **opts)
        assert b'data-loops="3"' in html and b'data-ends-seconds="1/5 11/20"' in html
        mime = b"image/png" if mode == "frames" else b"video/" + mode.encode()
        sources = re.findall(rb'\bsrc="([^"]+)"', html)
        assert sources and all(s.startswith(b"data:" + mime + b";base64,") for s in sources)
        media = [base64.b64decode(s.split(b",", 1)[1], validate=True) for s in sources]
        if mode == "frames":
            assert media == expected
        else:
            video, = media
            if mode == "webm":
                matroska(video, True)
            else:
                timeline(video, b"avc1")


def publication(emit, lp):
    from lichtung_plot.animation import Frames
    from lichtung_plot.composition import ImageAsset, Placement
    from lichtung_plot.output import Pages

    def sheet(x, color):
        drawing = lp.Drawing().size(*SIZE)
        for left, top, rgb in [(x, 8, color), (32, 40, (25, 60, 120))]:
            mark = lp.Element.rect(left, top, 32, 20).transform("figure_px")
            drawing.add(mark.fill(lp.Color(*rgb)).stroke(False))
        return drawing.render()

    a, b = sheet(8, (220, 50, 25)), sheet(56, (20, 160, 70))
    options = {k: dict(scale=1) for k in RASTER}
    options["pictex"] = dict(mode="color_package")
    options["rgba"].update(transparent=True)
    options["bmp"].update(bit_depth=32, transparent=True)
    options["sgi"].update(compression="rle")
    options["webp"].update(lossless=True)
    options["avif"].update(speed=10)
    files = {k: emit(a, "still." + k, **options.get(k, {})) for k in DIRECT}
    files["html"] = emit(a, "still.html")
    still(files)
    psd(emit(a, "native.psd", layers="native", transparent=True, scale=1), True)
    stamp = b.encode("png", width=16)
    comp = a.compose([Placement(ImageAsset.from_png_bytes(stamp), at=(8, 8))])
    with ZipFile(io.BytesIO(emit(comp, "pgf.zip", "pgf_bundle"))) as package:
        resource, = [n for n in package.namelist() if n.startswith("resources/")]
        assert package.read(resource) == stamp and resource.encode() in package.read("figure.pgf")

    pages = Pages([a, b])
    for key in ("pdf", "ps", "pictex", "tiff"):
        document(key, emit(pages, "pages." + key, **options.get(key, {})), 2)
    collection = emit(pages, "pages.avif", primary=1, speed=10, scale=1)
    meta = box(collection, b"meta")[4:]
    count, first, second = unpack_from(">III", box(box(meta, b"grpl"), b"slid"), 8)
    assert count == 2 and first != second and unpack_from(">H", box(meta, b"pitm"), 4)[0] == second
    assert all(k != b"moov" for k, _ in boxes(collection))

    frames = Frames([(a, 0.2), (b, 0.35)])
    expected = [files["png"], b.encode("png", scale=1)]
    assert expected[0] != expected[1]
    archive(emit(pages, "pages.zip", image="png", scale=1), expected, False)
    archive(emit(frames, "frames.zip", image="png", scale=1), expected, True)
    animations(emit, frames)
    timeline(emit(frames, "video.mp4", fps=20), b"avc1", [Fraction(1, 20)] * 11)
    matroska(emit(frames, "video.webm"), True)
    matroska(emit(frames, "alpha.webm", transparent=True, alpha="preserve"), True, True)
    opaque = emit(frames, "video.mkv", pixel_format="bgra8")
    alpha = emit(frames, "alpha.mkv", transparent=True, pixel_format="bgra8")
    matroska(opaque, False)
    matroska(alpha, False)
    assert opaque != alpha
    timeline(emit(frames, "video.mov", profile="prores_422_hq"), b"apch")
    timeline(emit(frames, "alpha.mov", profile="prores_4444", transparent=True, alpha="preserve"), b"ap4h")
    players(emit, frames, expected)

    rate = Fraction(30000, 1001)
    holds = [Fraction(1, 30), 1 / rate]
    exact = Frames(zip((a, b), holds))
    data = emit(exact, "rational.apng")
    assert [Fraction(*unpack_from(">HH", data, m.end() + 20))
            for m in re.finditer(b"fcTL", data)] == holds
    timeline(emit(exact, "rational.avif", transparent=True, loop_count=3, speed=10), b"av01", holds)
    for device, codec in (("mp4", b"avc1"), ("mov", b"apch")):
        timeline(emit(exact, "rational." + device, fps=rate), codec, [1 / rate] * 2)


def main():
    if not __debug__:
        raise RuntimeError("Run without -O: publication checks require assertions")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="also save artifacts for external readers")
    args = parser.parse_args()
    if args.output:
        args.output.mkdir(parents=True, exist_ok=True)
    os.environ["PATH"] = ""
    for provider in ("numpy", "pandas", "polars", "pyarrow", "PIL"):
        assert find_spec(provider) is None, f"Use a clean wheel-only venv; found {provider}"
    import lichtung_plot as lp

    dist = distribution("lichtung-plot")
    assert Path(lp.__file__).resolve() == Path(dist.locate_file("lichtung_plot/__init__.py")).resolve()
    artifacts = {}

    def emit(owner, name, device=None, **options):
        device = device or name.rsplit(".", 1)[1]
        data = owner.encode(device, **options)
        assert type(data) is bytes and data and name not in artifacts, name
        artifacts[name] = dict(device=device, bytes=len(data), sha256=sha256(data).hexdigest())
        if args.output:
            (args.output / name).write_bytes(data)
        return data

    publication(emit, lp)
    print(json.dumps(dict(
        version=dist.version, platform=sys.platform, python=sys.version,
        direct=DIRECT, files=artifacts,
    )))


if __name__ == "__main__":
    main()
