"""Offline color measurements for the Python binding and a local review gallery.

Run with an installed binding, Pillow, Playwright, PyMuPDF and pypdfium2.
Supply a trusted local gallery and Chromium executable. JSON goes to stdout;
all diagnostic changes to SVGs are in memory. Requires the examples' original
inputs, ordering and SVG geometry. These are measurements, not vision tests.
"""

import argparse
import base64
import io
import json
import math
import platform
import xml.etree.ElementTree as ET
from contextlib import closing
from functools import cache
from importlib.metadata import version
from itertools import combinations, groupby, pairwise
from pathlib import Path
from statistics import median

import lichtung_plot as lp
import pymupdf
import pypdfium2
from lichtung_plot.scales import (
    ComponentColorScale,
    ContinuousColorScale,
    CvdSpec,
    QualitativePalette,
    SequentialGradient,
    contrast_ratio,
)
from lichtung_plot.style import OpaqueColor
from PIL import Image
from playwright.sync_api import sync_playwright

BLACK, WHITE = (0, 0, 0), (255, 255, 255)


@cache
def color(rgb):
    return OpaqueColor(*rgb)


@cache
def lab(rgb):
    return color(rgb).components("oklab")


def ratio(a, b=WHITE):
    return contrast_ratio(color(a), color(b))


def rgb(value):
    return tuple(bytes.fromhex(value.removeprefix("#")))


def image(data):
    return Image.open(io.BytesIO(data)).convert("RGB")


def points(node):
    return [tuple(map(float, pt.split(","))) for pt in node.get("points").split()]


def center(node):
    xs, ys = zip(*points(node))
    return (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2


def marks(root, tag="circle"):
    return root.findall(f".//{{*}}g[@clip-path]//{{*}}{tag}")


def xy(node):
    return float(node.get("cx")), float(node.get("cy"))


def pixel(im, pt):
    return im.getpixel(tuple(map(math.floor, pt)))


def uri(svg):
    return "data:image/svg+xml;base64," + base64.b64encode(svg).decode()


def original(page, svg):
    page.goto(uri(svg))
    return image(page.screenshot())


def heatmap(page, paper):
    """One frozen native scene per paper, with reciprocal and same-color controls."""
    gradient = SequentialGradient.blend([color(BLACK), color(WHITE)])
    theme = lp.Theme.publication()
    paint = lp.Color(*paper)
    surfaces = theme.surfaces.copy_with(plot_panel=paint, canvas_root=paint)
    out = (
        lp.heatmap(grid=[[0.0, 1.0]])
        .size(640, 360)
        .theme(theme.copy_with(surfaces=surfaces, axes=theme.axes.copy_with(grid=None)))
        .continuous_color_scale(ContinuousColorScale.sequential(gradient=gradient))
        .fill_alpha(fixed=0.75)
        .annotations(True)
        .render()
    )
    svg = out.encode("svg", preserve_text=True)
    root = ET.fromstring(svg)
    cells = marks(root, "polygon")
    texts = marks(root, "text")
    pdf = out.encode("pdf", text="embedded")
    with pymupdf.open(stream=pdf, filetype="pdf") as doc:
        sheet = doc[0]
        fonts = {f[3]: len(doc.extract_font(f[0])[-1]) for f in sheet.get_fonts()}
        if not fonts or not all(fonts.values()):
            raise ValueError("Missing embedded font data")
        spans = [
            s
            for b in sheet.get_text("dict")["blocks"]
            for line in b.get("lines", [])
            for s in line["spans"]
        ]
        pix = sheet.get_pixmap(dpi=96)
        mupdf = Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
    with closing(pypdfium2.PdfDocument(pdf)) as doc:
        pdfium = doc[0].render(scale=96 / 72).to_pil().convert("RGB")
    images = {
        "PNG": image(out.encode("png", dpi=96)),
        "SVG": original(page, svg),
        "MuPDF": mupdf,
        "PDFium": pdfium,
    }
    rows = []
    for cell, text, fill in zip(cells, texts, (BLACK, WHITE), strict=True):
        x, y = map(round, center(cell))
        (span,) = [
            s
            for s in spans
            if s["text"] == text.text
            and abs(s["bbox"][0] / 0.75 - x) < 10
            and abs(s["bbox"][1] / 0.75 - y) < 12
        ]
        row = {
            "fill": cell.get("fill"),
            "alpha": cell.get("fill-opacity"),
            "svg_ink": text.get("fill"),
            "pdf_ink": f"#{span['color']:06X}",
        }
        fg = lp.Color(*fill, alpha=0.75)
        row["linear_black_white"] = [
            contrast_ratio(ink, fg, backdrop=color(paper)) for ink in map(color, (BLACK, WHITE))
        ]
        for name, im in images.items():
            patch = im.crop((x - 40, y - 40, x - 24, y - 24))
            ((_, bg),) = patch.getcolors()
            # Check polarity using every changed pixel around the glyph.
            ink = im.crop((x - 10, y - 10, x + 10, y + 10))
            counts = ink.getcolors(400)
            row[name] = {
                "background": bg,
                "black": ratio(BLACK, bg),
                "white": ratio(WHITE, bg),
                "darker": sum(n for n, p in counts if sum(p) < sum(bg)),
                "lighter": sum(n for n, p in counts if sum(p) > sum(bg)),
            }
        rows.append(row)
    return {"font_bytes": fonts, "cells": rows}


def nearest(sample, key):
    distances = [math.dist(lab(sample), lab(p)) for p in key]
    best = min(distances)
    return [i for i, d in enumerate(distances) if d == best]


def normal(i):
    i += 1
    u = i * 0.618033988749895 % 1
    v = i * 0.414213562373095 % 1
    return math.sqrt(-2 * math.log(u)) * math.cos(math.tau * v)


def aliquots():
    # Reconstruct both x (for row alignment) and independent UV readings.
    rows = [
        (x + 4 * normal(j + off), uv + 0.07 * normal(j + off + 500))
        for x, uv, off in [(50, 0.72, 0), (37, 0.50, 80), (24, 0.29, 160)]
        for j in range(32)
    ]
    xs, ys = zip(*rows)
    return xs, [(y - min(ys)) / (max(ys) - min(ys)) for y in ys]


def inverse(page, svg, xs, truth):
    root = ET.fromstring(svg)
    dots = marks(root)
    coords = list(map(xy, dots))
    if sorted(range(len(xs)), key=xs.__getitem__) != sorted(range(len(dots)), key=coords.__getitem__):
        raise ValueError("Observation order or x geometry changed")
    (bar,) = root.findall(".//{*}linearGradient")
    x, bottom, top = (float(bar.get(k)) for k in ("x1", "y1", "y2"))
    height = bottom - top
    rows = range(math.ceil(top), math.floor(bottom))
    stops = [(float(s.get("offset")), s.get("stop-color")) for s in bar]
    source = [
        min((abs(t - u) for u, c in stops if c == d.get("fill")), default=None)
        for d, t in zip(dots, truth, strict=True)
    ]
    result = {
        "stop_errors": source,
        "positions": truth,
        "interval": 1 / height,
        "source": [d.get("fill") for d in dots],
        "alpha": sorted({d.get("fill-opacity", "1") for d in dots}),
    }
    for case in ("original", "opaque"):
        im = original(page, svg) if case == "original" else image(page.screenshot())
        key = [pixel(im, (x, y)) for y in rows]
        samples = [pixel(im, p) for p in coords]
        indices = [nearest(p, key) for p in samples]
        sets = [[(bottom - rows[i] - 0.5) / height for i in hits] for hits in indices]
        errors = [median(hits) - t for hits, t in zip(sets, truth, strict=True)]
        result[case] = {
            "median_abs": median(map(abs, errors)),
            "median_signed": median(errors),
            "max_abs": max(map(abs, errors)),
            "over_quarter": sum(abs(e) > 0.25 for e in errors),
            "ties": sum(len(h) > 1 for h in sets),
            "split": sum(h[-1] - h[0] + 1 != len(h) for h in indices),
            "span": max(max(h) - min(h) for h in sets),
            "distance": [min(abs(p - t) for p in h) for h, t in zip(sets, truth, strict=True)],
            "nearest": sets,
            "pixels": samples,
        }
        if case == "original":
            page.locator("g[clip-path] circle").evaluate_all(
                "dots => dots.forEach(d => d.setAttribute('fill-opacity','1'))"
            )

    # The final iteration used the opaque reference. Only consecutive identical
    # rows around its closest hit contribute to the quantization allowance.
    def plateau(hits, target):
        closest = min(hits, key=lambda i: abs((bottom - rows[i] - 0.5) / height - target))
        lo = hi = closest
        while lo > 0 and key[lo - 1] == key[closest]:
            lo -= 1
        while hi + 1 < len(key) and key[hi + 1] == key[closest]:
            hi += 1
        return (hi - lo) / height

    ref = result["opaque"]
    result["over_budget"] = sum(
        a > b + 1 / height + plateau(h, t)
        for a, b, h, t in zip(
            result["original"]["distance"], ref["distance"], indices, truth, strict=True
        )
    )
    return result


def distinctions(colors):
    palette = QualitativePalette.fixed(list(map(color, colors)))
    modes = [None, CvdSpec.grayscale()] + [
        model(s) for model in (CvdSpec.protan, CvdSpec.deutan, CvdSpec.tritan) for s in (0.5, 1)
    ]
    result = {}
    for mode in modes:
        paints = palette.simulate_cvd(mode).colors if mode else palette.colors
        values = [(c.red, c.green, c.blue) for c in paints]
        pairs = combinations(range(len(values)), 2)
        d, i, j = min((math.dist(lab(values[i]), lab(values[j])), i, j) for i, j in pairs)
        name = mode.mode if mode else "normal"
        if mode and mode.severity is not None:
            name += f"_{mode.severity}"
        result[name] = {"delta": d, "pair": [i + 1, j + 1], "colors": [values[i], values[j]]}
    return result


def categories():
    labels = list(map(str, range(12)))
    results = {}
    for theme in (lp.Theme.publication, lp.Theme.nature, lp.Theme.science, lp.Theme.chi):
        plot = lp.stacked_bar(category=["A"] * 12, value=[1.0] * 12, series=labels)
        svg = plot.theme(theme()).size(1100, 700).encode("svg")
        root = ET.fromstring(svg)
        bars = [rgb(e.get("fill")) for e in marks(root, "polygon")]
        keys = [rgb(e.get("fill")) for e in root.findall(".//{*}g[@id='legend']//{*}polygon")]
        if len(bars) != 12 or len(keys) != 12:
            raise ValueError("Expected twelve stacked segments and twelve keys")
        results[theme.__name__] = {"colors": bars, "keys": keys, "distances": distinctions(bars)}
    return results


def component_alpha():
    gradient = SequentialGradient.blend([color(BLACK), color((255, 0, 0))])
    scales = [
        ContinuousColorScale.sequential(gradient=gradient, alpha_range=(0.25, 0.75)),
        ContinuousColorScale.sequential(gradient=gradient),
    ]
    plot = (
        lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0])
        .size(800, 600)
        .point_color(components=[[0.0, 1.0], [1.0, 0.0]], scale=ComponentColorScale.combine(scales))
    )
    result = {}
    for alpha in (None, 0.75, 0.0):
        scene = plot if alpha is None else plot.copy().point_alpha(fixed=alpha)
        root = ET.fromstring(scene.encode("svg"))
        result["scale" if alpha is None else str(alpha)] = {
            "points": [e.attrib for e in marks(root)],
            "key_tiles": len(root.findall(".//{*}polygon")),
        }
    return result


def native_points(page):
    xs = [float(i) for i in range(7)]
    values = [0.0, 0.07, 0.24, 0.48, 0.65, 0.89, 1.0]
    results = {}
    for name, plot in [
        ("scatter", lp.scatter(x=xs, y=xs).point_color(numeric=values)),
        ("swarm", lp.beeswarm(category=["A"] * len(xs), value=xs, color=values)),
    ]:
        svg = plot.size(900, 540).encode("svg")
        results[name] = inverse(page, svg, xs, values)
    # Keep two-degree steps throughout, including the wrap, plus exact endpoints.
    angles = [0.0, *map(float, range(1, 360, 2)), 360.0]
    xs = list(map(float, range(len(angles))))
    plot = lp.scatter(x=xs, y=xs).point_color(numeric=angles)
    svg = plot.size(1550, 600).continuous_color_scale(ContinuousColorScale.cyclic(0, 360)).encode("svg")
    dots = marks(ET.fromstring(svg))
    im = original(page, svg)
    if len(dots) != len(angles) or dots != sorted(dots, key=xy):
        raise ValueError("Phase geometry changed")
    for name, colors in [
        ("source", [rgb(d.get("fill")) for d in dots]),
        ("pixels", [pixel(im, xy(d)) for d in dots]),
    ]:
        steps = [math.dist(lab(a), lab(b)) for a, b in pairwise(colors[1:-1])]
        results[name] = {
            "endpoints": [colors[0], colors[-1]],
            "seam": [colors[-2], colors[1]],
            "jump": math.dist(lab(colors[-2]), lab(colors[1])),
            "max_step": max(steps),
        }
    return results


def coverage(root, im, bare, origin, scale):
    """All nominal interior pixel centers; removing marks retains the grid."""
    result = []
    bins = sorted(root.findall(".//{*}polygon"), key=lambda p: -center(p)[1])
    swatches = [pixel(im, [o + v * scale for o, v in zip(origin, center(k))]) for k in bins]
    for dot in marks(root):
        x, y = (o + v * scale for o, v in zip(origin, xy(dot)))
        r = float(dot.get("r")) * scale
        inner = r - float(dot.get("stroke-width", 0)) * scale / 2
        disk = [
            (i, j)
            for i in range(math.floor(x - r), math.ceil(x + r))
            for j in range(math.floor(y - r), math.ceil(y + r))
            if math.hypot(i + 0.5 - x, j + 0.5 - y) <= r
        ]
        core = [(i, j) for i, j in disk if math.hypot(i + 0.5 - x, j + 0.5 - y) <= inner]
        sample = tuple(round(median(c)) for c in zip(*(im.getpixel(p) for p in core)))
        result.append(
            {
                "median_rgb": sample,
                "bins": nearest(sample, swatches) if sample and swatches else None,
                "diameter": 2 * r,
                "disk": len(disk),
                "core": len(core),
                "white": sum(ratio(im.getpixel(p)) >= 3 for p in disk),
                "local": sum(ratio(im.getpixel(p), bare.getpixel(p)) >= 3 for p in disk),
                "exact": sum(im.getpixel(p) == rgb(dot.get("fill")) for p in core),
            }
        )
    return result


def traces(root, im, bare, origin, scale):
    results = []
    ox, oy = origin
    for curve in marks(root, "polyline"):
        pts = points(curve)
        ratios = []
        for col in range(math.ceil(ox + 400 * scale), math.floor(ox + 620 * scale)):
            x = (col + 0.5 - ox) / scale
            (x0, y0), (x1, y1) = next((a, b) for a, b in pairwise(pts) if a[0] <= x <= b[0])
            row = math.floor(oy + scale * (y0 + (x - x0) * (y1 - y0) / (x1 - x0)))
            ratios.append(
                max(
                    ratio(im.getpixel((col, y)), bare.getpixel((col, y)))
                    for y in range(row - 2, row + 3)
                )
            )
        good = [r >= 3 for r in ratios]
        results.append(
            {
                "stroke": curve.get("stroke"),
                "columns": len(good),
                "reached": sum(good),
                "peak": max(ratios),
                "longest_gap": max((len(list(g)) for ok, g in groupby(good) if not ok), default=0),
            }
        )
    return results


def paired(browser, directory, figures, width=None, dpr=1, *, print_width=False):
    page = browser.new_page(
        offline=True, viewport={"width": width or 1600, "height": 1200}, device_scale_factor=dpr
    )
    if width:
        page.goto((directory / "index.html").as_uri())
    results = {}
    for name in ("A05", "B02", "B03", "B04"):
        svg = figures[name]
        root = ET.fromstring(svg)
        tag = "polyline" if name == "A05" else "circle"
        if width:
            img = page.locator(f"#{name} img")
            img.scroll_into_view_if_needed()
            img.evaluate("i => i.decode()")
            box = img.bounding_box()
            origin = (box["x"] * dpr, box["y"] * dpr)
            scale = box["width"] * dpr / float(root.get("width"))
            im = image(page.screenshot())
            for item in marks(root, tag):
                item.set("visibility", "hidden")
            img.evaluate("async (i, src) => {i.src=src; await i.decode()}", uri(ET.tostring(root)))
            if img.bounding_box() != box:
                raise ValueError("Page moved during paired measurement")
        else:
            origin = (0, 0)
            scale = 1051 / float(root.get("width")) if print_width else 1
            im = original(page, svg)
            if print_width:
                page.locator("svg").evaluate("s => {s.style.width='1051px';s.style.height='auto'}")
                box = page.locator("svg").bounding_box()
                if abs(box["height"] - scale * float(root.get("height"))) > 0.1:
                    raise ValueError("Unexpected SVG aspect ratio")
                im = image(page.screenshot())
            page.locator(f"g[clip-path] {tag}").evaluate_all(
                "items => items.forEach(i => i.style.visibility='hidden')"
            )
        bare = image(page.screenshot())
        expected = {"A05": 3, "B02": 6, "B03": 5, "B04": 6}
        if len(marks(root, tag)) != expected[name]:
            raise ValueError(f"{name}: check mark shapes and counts before measuring")
        measure = traces if name == "A05" else coverage
        results[name] = {
            "origin": origin,
            "scale": scale,
            "rows": measure(root, im, bare, origin, scale),
        }
        if name == "B03":
            # A darkening sequential scale is expected on the example's white paper.
            samples = [tuple(row["median_rgb"]) for row in results[name]["rows"]]
            truth = [15, 17, 20, 22, 19]
            results[name]["ordered_pairs"] = sum(
                bool(samples[i] and samples[j])
                and (ratio(samples[i]) - ratio(samples[j])) * (truth[i] - truth[j]) > 0
                for i, j in combinations(range(len(samples)), 2)
            )
    page.close()
    return results


def bins(page, svg):
    root = ET.fromstring(svg)
    im = original(page, svg)
    dots = marks(root)
    keys = sorted(root.findall(".//{*}polygon"), key=lambda p: -center(p)[1])
    expected = [0, 1, 1, 2, 2, 2]
    if len(keys) != 3 or len(dots) != len(expected):
        raise ValueError("Unexpected receiver geometry")
    colors = [pixel(im, center(k)) for k in keys]
    samples = [pixel(im, xy(d)) for d in dots]
    return {
        "expected": expected,
        "source": [d.get("fill") == keys[i].get("fill") for d, i in zip(dots, expected)],
        "keys": colors,
        "hits": [nearest(s, colors) for s in samples],
        "swapped": [nearest(s, colors) for s in [samples[-1], *samples[1:-1], samples[0]]],
        "background": list(map(ratio, colors)),
        "adjacent": [ratio(a, b) for a, b in pairwise(colors)],
        "distances": distinctions(colors),
    }


def gallery(browser, page, directory):
    manifest = json.loads((directory / "figures.json").read_text())
    files = {
        k: (directory / manifest["figures"][k]["file"]).read_bytes()
        for k in ("A01", "A05", "A10", "B02", "B03", "B04", "C13")
    }
    im = original(page, files["A01"])
    dots = marks(ET.fromstring(files["A01"]))
    if len(dots) != 144:
        raise ValueError("Check example series and point shapes before measuring")
    orange = dots[72]
    observed = pixel(im, xy(orange))
    bars = marks(ET.fromstring(files["C13"]), "polygon")[:12]
    if len(bars) != 12:
        raise ValueError("Expected twelve monthly bars")
    colors = [rgb(bar.get("fill")) for bar in bars]
    temps = [rgb(dot.get("fill")) for dot in marks(ET.fromstring(files["B03"]))]

    return {
        "revision": manifest["revision"],
        "A01": {"source": orange.get("fill"), "pixel": observed, "contrast": ratio(observed)},
        "A10": inverse(page, files["A10"], *aliquots()),
        "B02": bins(page, files["B02"]),
        "temperatures": distinctions(temps),
        "temperature_ratio": ratio(temps[2], temps[4]),
        "B03": inverse(page, files["B03"], [0, 1.5, 3, 5, 8], [0, 2 / 7, 5 / 7, 1, 4 / 7]),
        "B04": bins(page, files["B04"]),
        "C13": {"colors": colors, "distances": distinctions(colors)},
        "original": paired(browser, directory, files),
        "width_1051": paired(browser, directory, files, print_width=True),
        "previews": {
            f"{w}@{d}": paired(browser, directory, files, w, d) for w in (375, 1280) for d in (1, 2)
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--chromium", type=Path, required=True)
    parser.add_argument("--gallery", type=Path)
    args = parser.parse_args()
    ET.register_namespace("", "http://www.w3.org/2000/svg")
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=str(args.chromium))
        page = browser.new_page(offline=True, viewport={"width": 1600, "height": 1200})
        results = {
            "chromium": browser.version,
            "python": platform.python_version(),
            "packages": {k: version(k) for k in ("pillow", "playwright", "pymupdf", "pypdfium2")},
            "white": heatmap(page, WHITE),
            "black": heatmap(page, BLACK),
            "points": native_points(page),
            "categories": categories(),
            "components": component_alpha(),
        }
        if args.gallery:
            results["gallery"] = gallery(browser, page, args.gallery.resolve())
        browser.close()
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
