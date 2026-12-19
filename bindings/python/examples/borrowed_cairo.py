"""Borrow a cairocffi context to print solid polygon masks on a host page.

Requires cairocffi and the Cairo shared library. Pass a PDF filename in an
existing directory, or omit it to write borrowed.pdf in the current directory.
The host controls the coordinate system (one user unit per CSS pixel), clip
and page lifetime.
"""
from __future__ import annotations

from pathlib import Path
import sys

import cairocffi as cairo

from lichtung_plot import Color, Drawing, Element
from lichtung_plot.elements import Path2D
from lichtung_plot.output import DeviceCapabilities


class CairoPage:
    """An application device for black, white and red polygon fills."""

    def __init__(self, context):
        self.context = context

    @classmethod
    def borrowed(cls, context):
        return cls(context)

    def capabilities(self):
        return DeviceCapabilities.native_page().polygon_fills(
            [(0, 0, 0), (255, 255, 255), (255, 0, 0)]
        )

    def check(self, job):
        # Reading the current path also checks the context's sticky status.
        self.context.copy_path()

    def begin(self, target, job):
        return Recording(self.context, target.defer())


class Recording:
    def __init__(self, host, contact):
        self.contact = contact
        self.host = host
        self.saved = False

    def begin_page(self, page):
        width, height = page.size_css_px
        self.surface = cairo.RecordingSurface(cairo.CONTENT_COLOR_ALPHA, (0, 0, width, height))
        self.pen = cairo.Context(self.surface)

    def draw_items(self, items):
        pen = self.pen
        for item in items:
            red, green, blue = item.paint.opaque_srgb8
            pen.set_source_rgb(red / 255, green / 255, blue / 255)
            pen.set_fill_rule(cairo.FILL_RULE_EVEN_ODD if item.rule == "evenodd" else cairo.FILL_RULE_WINDING)
            pen.set_antialias(cairo.ANTIALIAS_NONE if item.crisp_edges else cairo.ANTIALIAS_DEFAULT)
            for op, *coords in item.path.verbs():
                {"M": pen.move_to, "L": pen.line_to, "Z": pen.close_path}[op](*coords)
            pen.fill()

    def end_page(self):
        # These operators leave the host's current path (including curves)
        # intact. Cairo save/restore alone does not preserve the path.
        self.contact()
        self.host.save()
        self.saved = True
        self.host.set_operator(cairo.OPERATOR_OVER)
        self.host.set_source_surface(self.surface, 0, 0)
        self.host.paint()
        self._restore()

    def _restore(self):
        if self.saved:
            self.saved = False
            self.host.restore()

    def abort(self):
        self._restore()

    def finish(self):
        # The host still owns the current page and its enclosing document.
        self.surface.finish()


def sample():
    path = Path2D.rect(0, 0, 36, 22)
    ink = Element.path(path).transform("figure_px").fill(Color(255, 0, 0)).stroke(False)
    return Drawing().size(36, 22).add(ink)


def main(destination: Path):
    pdf = cairo.PDFSurface(str(destination), 144, 108)
    context = cairo.Context(pdf)
    context.rectangle(1, 1, 20, 3)
    context.fill()
    context.save()
    context.translate(10, 20)
    context.scale(.75, .75)
    sample().draw_to(CairoPage.borrowed(context))
    context.restore()
    context.rectangle(1, 100, 20, 3)
    context.fill()
    context.show_page()
    pdf.finish()


if __name__ == "__main__":
    main(Path(sys.argv[1] if len(sys.argv) > 1 else "borrowed.pdf"))
