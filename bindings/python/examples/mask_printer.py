"""Print a triangle and a perforated frame with a custom PostScript device.

Pass an output directory or use the current directory. The device writes
mask-pair.ps and mask-triangle.ps."""

from io import BytesIO
from pathlib import Path
import sys

from lichtung_plot import Color, Drawing, Element, RenderError
from lichtung_plot.elements import Path2D
from lichtung_plot.output import (
    DeviceCapabilities,
    DeviceTarget,
    DeviceWriter,
    JobInfo,
    PageInfo,
    Pages,
    PublicationItem,
    PublicationJob,
)

BLACK = (0, 0, 0)
WHITE = (255, 255, 255)


class MaskPrinter:
    def capabilities(self) -> DeviceCapabilities:
        return DeviceCapabilities.byte_pages(".ps", "application/postscript").polygon_fills(
            [BLACK, WHITE]
        )

    def check(self, job: PublicationJob) -> None:
        for n, page in enumerate(job.page_info, 1):
            if page.point_frame().page_box[2] > 144:
                raise RenderError(f"page {n} exceeds 2 inches")

    def begin(self, target: DeviceTarget, job: JobInfo) -> "Sheets":
        writer = target.writer
        if writer is None:
            raise RenderError("MaskPrinter requires a byte writer")
        writer.write_all(b"%!PS\n")
        return Sheets(writer)


class Sheets:
    def __init__(self, writer: DeviceWriter) -> None:
        self.writer = writer

    def line(self, text: str) -> None:
        self.writer.write_all((text + "\n").encode("ascii"))

    def begin_page(self, page: PageInfo) -> None:
        # Map top-left CSS pixels (96/in) to bottom-left points (72/in).
        frame = page.point_frame()
        _, _, w_pt, h_pt = frame.page_box
        matrix = " ".join(str(v) for v in frame.css_to_pt)
        self.line(f"<< /PageSize [{w_pt} {h_pt}] >> setpagedevice")
        self.line(f"gsave [{matrix}] concat")

    def draw_items(self, items: tuple[PublicationItem, ...]) -> None:
        for item in items:
            if item.kind != "fill":
                raise RenderError("expected a filled polygon")
            color = item.paint.opaque_srgb8
            if color not in (BLACK, WHITE):
                raise RenderError("expected opaque black or white")
            gray = 0 if color == BLACK else 1
            self.line(f"{gray} setgray newpath")
            for verb in item.path.verbs():
                match verb:
                    case ("M", x, y):
                        self.line(f"{x} {y} moveto")
                    case ("L", x, y):
                        self.line(f"{x} {y} lineto")
                    case ("Z",):
                        self.line("closepath")
                    case _:
                        raise RenderError(f"unsupported path verb: {verb[0]}")
            self.line({"nonzero": "fill", "evenodd": "eofill"}[item.rule])

    def end_page(self) -> None:
        self.line("grestore showpage")

    def finish(self) -> None:
        self.line("%%EOF")


def sheet(width: int, path: Path2D) -> Drawing:
    shape = Element.path(path).transform("figure_px").fill(Color(*BLACK)).stroke(False)
    return Drawing().size(width, 96).add(shape)


def masks() -> tuple[Drawing, Drawing]:
    triangle = Path2D([(10, 20), (30, 20), (30, 40)], closed=True)
    frame = (
        Path2D.rect(12, 12, 168, 72)
        .extend_path(Path2D.rect(36, 30, 120, 36))
        .fill_rule("evenodd")
    )
    return sheet(96, triangle), sheet(192, frame)


def main() -> None:
    directory = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.cwd()
    directory.mkdir(parents=True, exist_ok=True)
    triangle, frame = masks()
    printer = MaskPrinter()
    book = Pages([triangle, frame])
    book.save_with(directory / "mask-pair", printer)
    stream = BytesIO()
    book.write_to(stream, printer)
    assert stream.getvalue() == book.encode(printer)

    output = triangle.save_with(directory / "mask-triangle", printer)
    assert output.publication_page().size_css_px == (96, 96)


if __name__ == "__main__":
    main()
