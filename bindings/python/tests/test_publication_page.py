"""Read real frozen publication operations without replaying the plot."""

import gc
import hashlib
import weakref

import pytest

import lichtung_plot as lp
from lichtung_plot.composition import ImageAsset
from lichtung_plot.coordinates import DataClip
from lichtung_plot.elements import Path2D, PixelData
from lichtung_plot.output import PublicationItem, PublicationPage, PublicationPaint
from lichtung_plot.style import LinePattern, Paint, Stroke


def shape(path, paint):
    return lp.Element.path(path).transform("figure_px").fill(paint).stroke(False)


def test_mask_printer_reads_compound_path_after_owner_drop():
    ring = (Path2D.rect(10, 20, 60, 50)
            .extend_path(Path2D.rect(20, 30, 20, 20)).fill_rule("evenodd"))
    out = lp.Drawing().size(192, 96).add(shape(ring, lp.Color(0, 0, 0))).render()
    owner = weakref.ref(out)
    page = out.publication_page()
    del out
    gc.collect()
    assert owner() is None
    assert isinstance(page, PublicationPage)
    assert page.size_css_px == (192, 96) and page.physical_size is None
    assert page.fonts == page.images == ()
    assert isinstance(page.items, tuple)
    masks = []
    for item in page.items:
        assert isinstance(item, PublicationItem) and item.kind == "fill"
        assert isinstance(item.paint, PublicationPaint)
        color = item.paint.opaque_srgb8
        assert color in ((0, 0, 0), (255, 255, 255))
        if color == (0, 0, 0):
            masks.append(item)
    mask, = masks
    del page
    assert mask.rule == "evenodd"
    verbs = mask.path.verbs()
    assert verbs[0] == ("M", 10, 20) and verbs.count(("Z",)) == 2
    assert {verb[0] for verb in verbs} == {"M", "L", "Z"}
    with pytest.raises(AttributeError):
        mask.rule = "nonzero"
    with pytest.raises(AttributeError):
        mask.paint.color = lp.Color(1, 2, 3)


def test_glyph_runs_keep_face_permissions_utf8_and_design_geometry():
    calls = 0

    def tick(context):
        nonlocal calls
        calls += 1
        return context.format_builtin()

    out = (lp.scatter(x=[0, 1], y=[0, 1]).size(210, 148, unit="mm")
           .title("AΩ").x_tick_format(lp.NumericFormat.value_function(tick)).render())
    initial = calls
    page = out.publication_page()
    assert page.size_css_px == (out.width, out.height)
    assert page.physical_size == out.physical_size
    assert "AΩ" in page.description
    fonts = {(font.file_digest, font.face_index) for font in page.fonts}
    runs = [item for item in page.items if item.kind == "glyph_run" and item.source == "AΩ"]
    assert calls == initial > 0 and runs
    del page, out
    for run in runs:
        face = run.font
        assert (face.file_digest, face.face_index) in fonts
        assert len(face.file_digest) == 32
        data = face.embedding_bytes
        if data is None:
            assert not face.allows_subsetting
        else:
            assert isinstance(data, bytes)
            assert hashlib.sha256(data).digest() == face.file_digest
        start, end = run.span
        assert run.source.encode()[start:end].decode()
        assert run.font_size > 0 and not run.construction_part
        for glyph in run.glyphs:
            assert glyph.cluster in (0, 1) and glyph.glyph_id > 0
            assert glyph.transform.coeffs[4:] == glyph.position
            assert glyph.outline.verbs()


def test_clip_group_stroke_and_tile_resources_are_scoped():
    png = lp.Drawing().size(16, 16).encode("png", scale=1)
    tile = Paint.tile(ImageAsset.from_png_bytes(png), (6, 8))
    fade = Paint.linear((0, 0), (1, 0), [(0, lp.Color(0, 0, 0)), (1, lp.Color(0, 0, 0, alpha=.25))])
    rect = Path2D.rect(10, 10, 50, 40)
    pen = Stroke(lp.Color(230, 0, 0), 3, cap="round", pattern=LinePattern.dashes([7, 3], offset=2))
    clip = DataClip.path(Path2D.rect(0, 0, 80, 80), transform="figure_px")
    group = (lp.Element.group([shape(rect, tile), shape(rect, fade).stroke(pen)])
             .composite(opacity=.5, blend="multiply").clip(clip))
    page = lp.Drawing().size(120, 96).add(group).render().publication_page()
    image, = page.images
    assert image.mime_type == "image/png" and image.as_bytes() == png
    assert not image.requires_viewer_fonts and not image.has_pixel_field
    assert image.sample_local((0, 0), (1, 0, 0, 1)) is None
    w, h, rgba = image.decode_srgba8()
    assert (w, h, len(rgba)) == (16, 16, 16 * 16 * 4)
    stack = []
    pens = []
    paints = []
    for item in page.items:
        if item.kind.startswith("push_"):
            stack.append(item)
        elif item.kind == "pop":
            stack.pop()
        elif item.kind == "stroke":
            pens.append((item.style.cap, item.style.dashes, item.style.dash_offset))
        elif item.kind == "fill" and item.paint.kind != "solid":
            assert any(s.kind == "push_clip" for s in stack)
            assert any(s.kind == "push_group" and s.blend == "multiply" and s.opacity == .5 for s in stack)
            paints.append(item.paint)
        assert item.kind != "image"
    assert not stack and pens == [("round", (7, 3), 2)]
    cell, gradient = paints
    assert cell.kind == "tile" and cell.size == (6, 8)
    embedded, = cell.items
    assert embedded.kind == "image" and embedded.image.as_bytes() == png
    assert gradient.kind == "linear" and gradient.opaque_srgb8 is None
    assert gradient.stops[1].color.alpha == .25


def test_deferred_field_samples_survive_page_drop():
    data = PixelData.scalar([[0., 1.]], extent=(0, 2, 0, 1), stage="values", sampling="bilinear")
    out = lp.Drawing().size(96, 64).x_limits(0, 2).y_limits(0, 1).add(lp.Element.image(data)).render()
    item, = [op for op in out.publication_page().items if op.kind == "image"]
    assert item.image.has_pixel_field
    x, y = 58, 32
    pixels = out.pixels(transparent=True)
    offset = y * pixels.stride + x * 4
    expected = bytes(pixels.view)[offset:offset + 4]
    del out
    sample = item.image.sample_local((x + .5, y + .5), (1, 0, 0, 1))
    assert sample == pytest.approx(tuple(channel / 255 for channel in expected), abs=1/255)
    with pytest.raises(lp.DataError):
        item.image.sample_local((float("nan"), 0), (1, 0, 0, 1))

def test_pattern_and_radial_ink_keep_local_geometry():
    ink = lp.Color(10, 20, 30)
    background = lp.Color(255, 255, 255)
    hatch = Paint.hatch(45, 10, 1, ink, background=background)
    radial = Paint.radial((.5, .5), .5, [(0, ink), (1, background)],
                          focal=(.3, .3), spread="reflect")
    page = (lp.Drawing().size(160, 100)
            .add(shape(Path2D.rect(10, 10, 40, 40), hatch))
            .add(shape(Path2D.rect(70, 10, 40, 40), radial))
            .render().publication_page())
    pattern, fade = [op.paint for op in page.items if op.kind == "fill" and op.paint.kind != "solid"]
    assert (pattern.angle, pattern.spacing, pattern.width, pattern.background) == (45, 10, 1, background)
    assert (fade.center, fade.radius, fade.focus, fade.spread) == ((.5, .5), .5, (.3, .3), "reflect")
    assert not fade.user_space and fade.opaque_srgb8 is None
