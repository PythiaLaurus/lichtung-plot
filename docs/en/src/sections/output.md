<a id="output"></a>
## Output, fonts and errors

[简体中文](../zh-CN/index.html#output)

One render freezes a scene. You can then publish it as SVG, PNG, PDF, EPS, PGF,
PiCTeX, PSD, a ZIP archive, pixel buffers or an animation, at other sizes or
cropped regions. Publishing the same `Output` again never reruns statistics,
font discovery, callbacks or layout.

### Publish a frozen scene

`.svg` converts every text element to outlines using the font files installed
for the operation, then checks that no text elements remain. The file needs no
fonts on the recipient's machine, but visible glyph outlines cannot be selected
or searched and depend on the fonts used to generate it. `.svg_preserve_text`
writes SVG with selectable, searchable, editable text and an ordered fallback
font list, without embedding the font data; the viewer needs suitable fonts. Both
forms can be published from the same frozen `Output`.

Plot and Canvas exports read the current configuration without exhausting it:
you can keep editing and exporting after either success or failure.
`preflight()` validates a figure without writing output, and `render()` returns
a frozen `Output` without writing a file. Calling a direct export twice renders
twice; only reusing the same `Output` replays the frozen scene. An `Output` is
cloneable, and copies share one immutable scene. Export methods return a result
that supports chaining, and a conversion or I/O error leaves the original usable.
Later configuration edits or changes to external callback state do not affect an
already frozen scene.

PNG rasterizes the outlined scene. `.png` exports at 300 DPI with balanced
compression and records the physical pixel density in the file. `.png_preview`
uses the figure's CSS-pixel dimensions, balanced compression and no density
metadata. `.png_with_options` lets you set `PngSizing` and `PngCompression`
independently on each call. `Output::width` and `height` always report the
figure's CSS dimensions, regardless of the raster size requested for an export.

In Python, pass `preserve_text=True` to `svg` to keep selectable text. For PNG,
choose one of `dpi=300`, `width=960`, `height=480` or `scale=1`; these sizing
options are mutually exclusive. The optional `compression` keyword selects the
encoding preset, and PNG still defaults to 300 DPI. The same frozen `Output`
can be encoded, written to a stream or saved to a file without rendering again:

```python
import io
from lichtung_plot import Canvas, line

trend = line(x=[1, 2, 3], y=[8, 11, 14])
out = Canvas.grid(1, 1).panel(0, 0, trend, name="survey").render()
attachment = out.encode("png", width=960)
stream = io.BytesIO()
out.write_to(stream, "png", width=960)
out.save_with("plot", "png", width=960)
assert attachment == stream.getvalue()

px = out.pixels()                   # source-sized, non-premultiplied RGBA8
view = px.view                      # read-only memoryview, shape (h,w,4)
dst = bytearray(view.nbytes)
out.pixels_into(dst, width=px.width, height=px.height)
```

In Rust, use `output::Format::png().sizing(PngSizing::Width(960))` with
`encode`, `write_to(&mut writer, format)` or `save_with(path, format)`.
Converting an explicit `PngOptions` to `Format` keeps all its options. For a
`Composite` built on a flat bitmap, omitting the PNG size uses 1×; taking its
`Output` restores the normal 300 DPI default. Pixel reads default to 1× on every
receiver.

A `PixelBuffer` records the actual row stride, row order, pixel format and, if
requested, density; its view remains valid even after the figure is gone. You
can ask for premultiplied channels or opaque RGB8 when needed; RGB8 needs an
opaque matte to resolve residual transparency. To read into an existing buffer
with a row stride, Rust provides
`PixelTarget::rgba8(&mut dst, width, height, stride)?`. Python accepts a
writable shaped byte buffer, or a flat buffer plus width, height and an optional
signed stride. Only active pixel bytes are written. If a binary write fails, the
stream may already contain a confirmed prefix; if a pixel write fails after it
starts, some active pixels may be left in an indeterminate state. Keep the
`Output` so you can retry the same frozen image with another target.

### Reports, plates and separate figures

Use PDF when readers need to move between pages. In Python, a bookmark points to
a zero-based page position. Here it opens the second copy of Spring:

```python
from lichtung_plot import line
from lichtung_plot.output import Pages

a = line(x=[1, 2, 3], y=[8, 11, 14]).title("Spring").render()
b = line(x=[1, 2, 3], y=[15, 12, 9]).title("Autumn").render()
book = Pages([a, b, a]).bookmark(2, "Spring revisited")
book.pdf("seasons.pdf", text="embedded")
```

PDF outlines labels by default, and bookmarks work in either text mode. To make
labels searchable and copyable, request embedded text as above. If a font does
not permit embedding or a glyph sequence cannot be mapped back to Unicode,
export fails and reports the page and text. If a font forbids subsetting, only
a permitted standalone, non-variable TrueType face can be embedded in full.
For a single figure with outlined text, use `a.pdf("spring.pdf")`.

Embedded PDF keeps the letters of a ligature together and records a tall
mathematical delimiter once even when the font draws it from several pieces.
When a variable font changes by weight, the file contains a static subset for
each weight used in the figure; this applies to variable TrueType and CFF2
fonts. Before sharing a multilingual report, test searching for a signed number
and copying the surrounding label in your reader, since readers can differ in
how they select mixed Arabic and Latin text.

For print, `a.eps("spring.eps")` exports one outlined figure, and PostScript
keeps each sheet's size. PS files and image archives cannot carry bookmarks, so
keep the bookmarked PDF separate. To remove bookmarks from an existing `Pages`
collection in place, call `book.clear_bookmarks()`. Using the same `a` and `b`
figures, export three pages as a PostScript file and two image archives:

```python
plates = Pages([a, b, a])
plates.ps("sheets.ps")
plates.archive("plates.zip", format="png", scale=1)
svg_zip = plates.encode("zip", image="svg", preserve_text=True)
```

Both ZIP files contain three images. Read `items` in `manifest.json` for the
order and filenames. The file method takes `format=`, while the byte encoder
takes `image=`; both default to PNG.

### Keeping a value and its unit together in Arabic labels

In right-to-left text, a minus sign or degree symbol may end up on the wrong
side of the number, and `°C` can appear as `C°` when read left to right. This
is Unicode bidirectional layout, applied before PDF export. To keep an entire
measurement readable left to right, wrap the sign, number and unit together in
LRI (U+2066) and PDI (U+2069). Wrapping only `°C` leaves the minus sign outside
the isolate.

Run this Rust example with DejaVu Sans installed. It prints the SHA-256 and face
index of each font actually used; check them against your font file if the
result looks different:

```rust
use lichtung_plot::{
    coordinates::Transform2D,
    output::{Format, PdfText},
    text::{FontFamily, FontStack},
    Element, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let theme = Theme::publication()
        .customize()
        .font_stack(FontStack::new([FontFamily::named("DejaVu Sans")?])?)?
        .build()?;
    for (file, label) in [
        ("angle.pdf", "الزاوية \u{2066}−45°\u{2069}"),
        ("temperature.pdf", "درجة الحرارة \u{2066}−12.5 °C\u{2069}"),
    ] {
        let out = Plot::drawing()
            .size(640, 320)
            .theme(theme.clone())
            .add(Element::text(label).at((320., 160.), Transform2D::figure_px())?)?
            .render()?;
        for face in out.publication_page()?.fonts() {
            println!("{file}: {:02x?} #{}", face.file_digest(), face.face_index());
        }
        out.save_with(file, Format::pdf().text(PdfText::Embedded))?;
    }
    Ok(())
}
```

With DejaVu Sans 2.37, the two measurements display as `−45°` and
`−12.5 °C` from left to right. The isolate controls remain part of the source
text. Embedded PDF preserves the logical spelling, including the micro sign
(U+00B5) in `dB re 20 µPa` and `dB re 1 µPa`. Readers may still drop control
characters, reorder words or ligature parts, or insert line breaks. For example,
PDFium 126 copies the isolated temperature after the Arabic label as
`C° −12.5`, whereas MuPDF 1.28.2 finds `−12.5 °C` in this example. Check both
the visible label and copy/search behavior in the reader you target.

Type Arabic words in their normal reading order. For example, keep `سلام` even
if PDFium 126 copies it as `سالم`; MuPDF 1.28.2 recovers the original word. For
`ضغط الصوت −12.5 dB re 20 µPa`, both readers find the complete reference, but
MuPDF separates the minus sign from the digits. If signed values must be
searchable, test the full value as well as the unit.

### Choose a format for the receiving application

For the web, `a.svgz("spring.svgz", compression_level=6)` writes a
gzip-compressed SVG (levels 0–9). Serve it as `image/svg+xml` with
`Content-Encoding: gzip`. For a layer editor,
`a.save_with("spring.psd", "psd", layers="native")` keeps supported layers as
pixel layers; the default flattens them into one layer. Omit `dpi` to keep the
source dimensions; `dpi=300` also resamples the image.

For LaTeX, load `pgf` and `graphicx`. Export with
`a.pgf("spring", graphics="vector_only")` and include `\input{spring.pgf}`.
Outlined text keeps its glyph shapes. If the figure uses external images,
export it with its resources using
`a.pgf_bundle("paper.zip", text="document", raster_dpi=192)`, unpack the whole
ZIP next to the paper, and use `\input{figure.pgf}`. The paper's fonts can
change label widths at the saved positions. In mixed mode, local raster content
is sampled at 300 DPI by default; omit `raster_dpi` when using
`graphics="vector_only"`.

For a PiCTeX manuscript, load `pictexwd`. For a separate black-on-white drawing
`plate` whose labels use printable ASCII, export with
`plate.save_with("plate.tex", "pictex")` and include `\input{plate.tex}`. If
you use color or paint white over existing marks, also load `xcolor` and pass
`mode="color_package"`. `Pages` places the pictures consecutively without
inserting page breaks.

### Compare measurements over time

Water temperature rose by 3 °C at five river sites from January to February. If
each month chose its own vertical range, the rise could disappear visually. Pass
both plots to `Frames` before rendering; by default they share axis ranges and
use a fixed layout that keeps plotting areas aligned between frames:

```python
from lichtung_plot import line
from lichtung_plot.animation import Frames

sites = [1, 2, 3, 4, 5]
jan = line(x=sites, y=[2, 4, 3, 6, 4]).title("January").size(480, 320)
feb = line(x=sites, y=[5, 7, 6, 9, 7]).title("February").size(480, 320)
frames = Frames([(jan, 0.2), (feb, 0.35)])

frames.apng("river.apng", loop_count=3)
frames.html("river.html", playback="frames", loop_count=0)
frames.archive("river.zip", format="png", scale=1)
```

Each pair is a plot and its display time in seconds. The animation shows January
for 0.2 s, cuts directly to February, and holds February for 0.35 s; one pass
lasts 0.55 s. Use APNG for an animated image, or HTML for a standalone player
with pause and seek controls. Both default to one pass; the APNG here plays
three times. The HTML player opens paused and loops indefinitely once started
(`loop_count=0`). For MP4, use `frames.mp4("river.mp4", codec="h264", fps=20)`
and choose repeat behavior in the player.

To hold a frame for exactly 1/30 second or use a fractional video frame rate,
construct `Fraction` from integers. A Python float such as `1 / 30` rounds to
33,333,333 ns, a delay APNG cannot represent exactly. Using the `jan` and
`feb` plots above:

```python
from fractions import Fraction

short = Frames([(jan, Fraction(1, 30)), (feb, Fraction(1, 30))])
assert short.frame(0).duration_fraction == Fraction(1, 30)
short.apng("short.apng")
short.mp4("short.mp4", fps=Fraction(30000, 1001))
```

For these holds, reading `duration_ns` raises `DataError`. In a recipe, write
`duration = "1/30s"` and, for video resampling, `fps = "30000/1001"`. MP4, MOV
and AVIF can preserve these exact intervals. WebM and MKV require whole
milliseconds unless you set `fps`, in which case each sample boundary rounds to
the nearest millisecond. GIF requires whole centiseconds, and WebP whole
milliseconds.

The ZIP contains one PNG per frame, for colleagues who want individual images.
Read `items` in `manifest.json` in order; each entry gives the filename and
`duration_seconds`, here `"1/5"` and `"7/20"`.

### Export regions and backgrounds

Use the frozen `out` from the first Python example in this section, which has a
named `survey` panel. You can export a fixed rectangle, the actual plotting area
or a tight crop around the content:

```python
from lichtung_plot.layout import Rect, RectRef, Insets, Length
from lichtung_plot.output import ExportRegion

out.png("detail", region=Rect(10, 20, 40, 20), scale=2)
out.svg("data-area", region=RectRef.plot_area("survey"))  # a named Canvas panel
out.png("paper", region="tight", pad=Insets(
    left=Length.px(2), right=Length.px(3),
    top=Length.px(1), bottom=Length.px(4),
))
px = out.pixels(region="tight", pad=0, transparent=True)
```

A numeric `pad` is measured in CSS pixels. To set each edge separately, use
`Length.px` inside `Insets`; the shorter theme units are relative to the font
size. `pad="layout"` reuses the root figure's resolved padding. In Rust, attach
`ExportRegion::rect(rect)` or `ExportRegion::tight().pad(insets)` to `Format`
or `PixelOptions`.

A tight region ignores the figure's paper background when finding the content
boundary and uses the actual frozen marks, stroke extents, glyph outlines, clips
and image alpha channel. `ExportRegion.tight().include(ref)` also includes an
allocated rectangle in the boundary search; `.exclude(batch.reference)` ignores
a closed batch's boundary contribution; `.within(rect)` limits the search area.
For effects the renderer cannot evaluate, supply an explicit rectangle or use
`ExportRegion.tight().pixel_coverage(scale=2)` to sample the alpha boundary at
that resolution. Padding never reveals content that was already clipped.
`transparent=True` removes the figure's paper background, including inside
fixed embedded panels, and `matte=Color(...)` fills the final background with
an opaque color. None of these options change the original scene, even when the
chosen rectangle extends outside the viewport.

WebP and TIFF preserve transparency by default. To replace the paper with a
cream background, pass `transparent=True, matte=Color(255, 250, 230)`; every
frame of an animated WebP or page of a TIFF uses that background. Use
`lossless=True` when WebP colors must be exact.

JPEG 2000 (`.jp2`) uses the source size by default. To publish a one-inch
square at 300 × 300 pixels, use `out.encode("jp2", dpi=300)` or, in Rust,
`Format::jp2().sizing(PngSizing::Dpi(300.))`. This records both the sampling and
display resolution. JP2 rejects any density it cannot store and read back
exactly; if you only need pixel dimensions, set width, height or scale instead.

### Sizes and output destinations

Plots, Canvases and standalone Faceted figures are sized from their content by
default. `width(600)` sets an exact outer CSS width and derives the height.
`height(800)` keeps the natural width and requires the content to fit in
exactly 800 CSS pixels of height. `max_width(600)` caps the natural width
without stretching a smaller figure. `size(600, 400)` requests an exact width
and height. Each setter replaces the previous request, so
`size(...).max_width(...)` clears the explicit height. A zero dimension fails
during preflight, and a size limit never shrinks or truncates text unless you
request that separately. A Canvas controls the size of figures placed inside it.

`get_size()` returns the requested size before rendering. For example, after
`height(800)`, Rust returns `Some(layout::SizeRequest::Height(800.0))` and
Python returns `{"height": 800.0}`. `clear_size()` restores content-based
sizing and makes `get_size()` return `None`. Recipes keep the size request when
data is rebound.

Publication units set the page size independently of scientific axis units. For
an absolute size, Rust uses
`size_with_unit(210., 297., SizeUnit::Millimeter)?` (import `layout::SizeUnit`);
Python uses `size(210, 297, unit="mm")`. Inches, centimeters, millimeters and
CSS/PDF points are supported. Read the original request back with
`Output::physical_size()` or the Python property `output.physical_size`.
Logical dimensions are binary64 CSS pixels, so an A4 page keeps its fractional
viewport and exports as 2480 × 3508 pixels at 300 DPI.

SVG exports append `.svg` and PNG exports append `.png` unless the final
filename already ends with that complete suffix, compared case-insensitively in
ASCII. The suffix is never replaced: `plot.v1` becomes `plot.v1.svg`, passing
`plot.png` to `svg` produces `plot.png.svg`, and `.plot` becomes
`.plot.svg`. Suffix handling works on non-UTF-8 paths and happens after
conversion. The parent directory must already exist; directory paths, including
symlinks to directories, fail. The example command-line helper writes to the
current directory by default and creates an optional directory argument for
convenience.

Each file is written to a temporary staging path next to the destination and
then published atomically. If preflight or conversion fails, an existing
destination is left untouched and staging files are removed. Chained calls are
not one transaction over all files; each publication is independent.

### Check the printed size before submission

`Theme.nature()`, `Theme.science()` and `Theme.chi()` set the visual style
(palette, typography, frames and marks); `Theme.publication()` is the neutral
starting point. `.for_reading("paper")` then sets absolute text, stroke, marker,
tick and spacing sizes for reading at print size (`"screen"`, `"presentation"`
and `"poster"` increase them for other viewing distances) while keeping the
theme's colors, fonts, shapes and line patterns. It does not set page size, and
it is best applied before local size overrides. Set the physical page separately
with `.size(width, height, unit="mm")`; in Rust use
`size_with_unit(width, height, SizeUnit::Millimeter)?`.

`PublicationSpec` describes only the final publication target, independent of
the theme. `PublicationSpec.nature(1)` and `nature(2)` select 89 mm and 183 mm
widths (with a 170 mm maximum height for the Nature checks);
for Science, pass `1`, `2` or `3` to `PublicationSpec.science` for 57, 121 or
184 mm. `PublicationSpec.chi(1)` and `PublicationSpec.chi(2)` use the CHI
`sigconf` widths of 3.42 in (86.868 mm) and 7 in (177.8 mm). For another
publisher's column, pass the actual width to `PublicationSpec.custom(105.0)`.
Read the selected preset with `spec.preset` (Rust: `spec.preset()`).
Use `spec.width_mm` when sizing the plot at final size. Nature and Science
apply their preset heuristics for text, panel tags, strokes, markers and rasters
as applicable. CHI and custom widths have no mandatory font thresholds. The
preset dimensions and rules are review aids, not a substitute for the publisher's
current author instructions.

`Output.publication_report(spec)` checks one frozen output at the target width
without re-laying it out or running callbacks. It reports source and final size,
proportional `scale`, smallest and largest measured text, stroke, marker and
raster values, font embedding counts and structured findings (`warning`,
`advisory`, `limitation`). If the page width differs from the target, the report
scales the frozen page proportionally; it does not reformat the content. Laying
out directly at the intended width avoids shrinking text and marks: with
`Theme.nature().for_reading("paper")`, a direct 89 mm figure and a direct 183 mm
figure both measure 6.38 pt at their own widths, while inspecting the 183 mm page
at the 89 mm Nature one-column target gives `scale=0.486` and 3.10 pt, below
Nature's 5-7 pt ordinary-text range. Re-layout the figure at 89 mm instead of
printing the wider page scaled down.

By default the report samples the frozen page once at its **final width**
using 450 DPI for Nature main figures and CHI, or 300 DPI for Science and
custom widths. The library chooses 450 DPI for CHI inspection because
ACM TAPS recommends more than 300 PPI. In Rust, use `spec.dpi(300.0)?`
to override the density,
`spec.raster_width_px(750)?` for a fixed device width or `spec.without_sampling()`
to skip the raster step and its device limits. Read `report.sample_width_px()`
and `report.sample_height_px()` for the actual grid. A final 89 × 57 mm page
gives 1577 × 1010 for Nature by default and 1051 × 673 at explicit 300 DPI
or the custom default. Specifying 1051 pixels instead gives 1051 × 674:
the device rounds the proportional height up for a fixed width. Changing
the grid leaves the theme, export options and `min_raster_dpi` unchanged.

`min_raster_dpi` measures the lowest effective pixels per inch of fixed
bitmaps at their final placement, even with sampling disabled. For Nature,
below 300 PPI check the photographic minimum if applicable; from 300 to
under 450 PPI review the main-figure image export checklist. Extended Data
has separate requirements. Science warns below 300 PPI.

CHI asks for vector diagrams. If you need to use a bitmap for a diagram,
it must have at least 300 PPI. The report cannot tell whether a bitmap
is a diagram. Below 300 PPI it flags this conditional minimum and the
ACM TAPS recommendation in one advisory. At 300 PPI it mentions only
TAPS. Above 300 PPI it gives no resolution advisory.

A 3242-pixel image across 183 mm gives
449.9825 PPI even though the 450 DPI sampling grid is 3242 pixels wide.
Raster findings use `unit="ppi"` and retain the original measurement.
Threshold checks allow for floating-point roundoff in placement.

Use `spec.transparent(true)` to remove native paper and `spec.matte(Some(color))`
to place an opaque color behind the sampled page. If any pixels still need
a backdrop, the report counts them and leaves `max_pixel_contrast()` unset.
Otherwise, this ratio compares the lightest and darkest pixels on the page.
Below 3:1, check the contrast of fine details. Even a high ratio can come from
unrelated pixels, so inspect labels and individual marks in context.

In Python, use `spec.copy_with(dpi=300)` or
`spec.copy_with(raster_width_px=750, transparent=True, matte=color)` with an
opaque color. Pass the returned spec to `page.publication_report`. Read
`report.sample_width_px`, `report.sample_height_px`, `report.non_opaque_pixel_count`
and `report.max_pixel_contrast` as properties. All four are `None` when you
skip sampling with `spec.copy_with(dpi=None, raster_width_px=None)`.

Use `report.local_coverage(...)` with `"text_contrast"`, `"mark_contrast"`,
`"mark_visibility"`, `"color_scale"`, `"color_separation"` or `"guide_match"`
for measured, partially measured, unknown and disabled counts. For a pixel
local finding, `finding.site` locates the owner and representative CSS-pixel
position; for a static scale finding (`color_scale`, `color_separation`,
`guide_match`), `finding.scale_scope` locates the panel, layer and channel.
Sampled ratios describe the measured sites using available outline or interior
pixels; they do not grade unsampled parts of a mark or certify legibility or
journal compliance.

**Inspect a recipe from the command line**

Run these commands from `crates/lichtung-plot-cli/examples/response` or the
directory containing `response.toml` and `response.csv`. The installed Python
command uses the same native implementation. Each line inspects the complete
figure without writing `response.svg`.

```sh
lichtung-plot publication-report response.toml --preset nature --columns 1
lichtung-plot publication-report response.toml --preset nature --columns 1 --dpi 300
lichtung-plot publication-report response.toml --width-mm 89 --no-sampling
lichtung-plot publication-report response.toml --width-mm 89 --raster-width-px 750
lichtung-plot publication-report response.toml --width-mm 89 --json > report.json
```

The first two commands check a Nature main figure at the same 89 mm width,
first at the preset's 450 DPI and then at 300 DPI. `--width-mm 89` selects
custom sizing without publisher-specific thresholds and defaults to 300 DPI.
A fixed 750-pixel grid can model a 375 CSS pixel image on a 2× display. Add
`--transparent --matte '#FFFFFF'` to remove native paper and sample against
white. This leaves authored fills and the contents of flat assets unchanged.
Choose at most one of `--dpi`, `--raster-width-px` and `--no-sampling`.
`--no-sampling` skips the grid and retains static measurements, including
provable clipping and opaque overpaint.

The shell redirects JSON to `report.json`. Read `spec.dpi`, `sample_width_px`
and `sample_height_px` for the selected grid. `min_raster_dpi` measures
embedded bitmaps at final size. Check `findings` and `coverage` even on exit
0. Black axes on white can give a whole-page upper bound of 21:1 while the
points are nearly invisible. Check the counts in `coverage.local_checks`.
Local pixel findings have `scope="local"` and a `site`, while static color
findings (`color_scale`, `color_separation` and `guide_match`) have
`scope="static"` and a `scale_scope`, separate from the whole-page upper
bound. Those three static color checks run even with `--no-sampling`; only
per-row `source_values` remains `not_performed`.
For pages or frames, inspect each entry of `reports` in order. Each includes
an `occurrence` with a zero-based index, optional name and, for frames, exact
duration. Text output numbers pages and frames from one.

Check each publisher's guidance after choosing a reading size. For example,
`Theme.science().for_reading("paper")` gives a 3 pt scatter circle and an
8 pt panel tag at the original width. The Science checks flag both. For a
6 pt circle, set the scatter radius to 4 CSS px. For a 10 pt panel letter,
use a bold uppercase letter with a font size of `10 * 96 / 72` CSS px:

```python
from lichtung_plot import Text, Theme, scatter
from lichtung_plot.output import PublicationSpec

spec = PublicationSpec.science(1)
base = Theme.science().for_reading("paper")
points = base.marks.points
points = points.copy_with(radii=points.radii.copy_with(scatter=4))
theme = base.copy_with(marks=base.marks.copy_with(points=points))
tag = theme.typography.annotations.panel_tag.copy_with(
    font_size=10 * 96 / 72, weight="bold"
)
page = (
    scatter(x=[1, 2, 3], y=[1, 3, 2])
    .theme(theme)
    .panel_tag(Text("A", style=tag))
    .size(spec.width_mm, 55, unit="mm")
    .render()
)
report = page.publication_report(spec)
print(report.min_marker_pt, report.panel_tag_min_pt)
for finding in report.findings:
    print(finding.severity, finding.message)
```

Keep text selectable or editable by choosing the matching publication form:
`svg(..., preserve_text=True)` keeps editable SVG text (the viewer needs the
fonts), and `pdf(..., text="embedded")` embeds searchable, copyable text. The
outlined default preserves appearance without editable text. The report counts
visible native font faces and their editable/installable embedding and
subsetting flags, and emits advisories when embedding or subsetting is
unavailable; embedding permission flags do not settle font licences.

Reports are evidence for human review. `None` measurements and zero measured
mark counts indicate missing evidence. An empty list of
`findings` does not certify publisher, typographic or font-licence compliance.
The audit only classifies native frozen marks: mathematics, unknown text roles,
non-uniform or sheared transforms, clipped marks, paths or pattern tiles that
cannot be classified, external SVGs and undetermined rasters are reported as
limitations rather than hard verdicts. Check the exported file in the intended reader and the
publisher's current requirements as well.

Compare a direct 89 mm layout, a direct 183 mm layout and the 183 mm output
measured at 89 mm:

```python
from lichtung_plot import Theme, scatter
from lichtung_plot.output import PublicationSpec

single = PublicationSpec.nature(1)
double = PublicationSpec.nature(2)
points = (
    scatter(x=[0.3, 0.6, 1.0, 1.3, 1.6, 2.0, 2.3, 2.5],
            y=[0.17, 0.25, 0.44, 0.49, 0.66, 0.74, 0.9, 0.95])
    .hide_point_outline()
    .x_label("Concentration (mg/L)")
    .y_label("Absorbance")
    .theme(Theme.nature().for_reading("paper"))
)
narrow = points.size(single.width_mm, 57, unit="mm").render()
wide = points.size(double.width_mm, 88, unit="mm").render()
for label, out, spec in [
    ("89 mm", narrow, single),
    ("183 mm", wide, double),
    ("183 -> 89 mm", wide, single),
]:
    report = out.publication_report(spec)
    print(label, f"scale={report.scale:.3f}",
          f"min_text={report.min_text_pt:.2f} pt",
          f"warnings={[f.check for f in report.findings if f.severity == 'warning']}")
```

In Rust, the equivalent calls are `theme.for_reading(ReadingContext::Paper)?`,
`size_with_unit(spec.width_mm(), height, SizeUnit::Millimeter)?` and
`output.publication_report(spec)?`. The complete examples are
`crates/lichtung-plot/examples/reading_sizes.rs` and
`bindings/python/examples/reading_sizes.py`.

### Fonts and failure

Each text role that is actually used has its own font stack. The default order
is Noto Sans, Noto Sans CJK SC, DejaVu Sans, Liberation Sans, Arial, sans-serif.
If a visible glyph is missing or no candidate in the stack matches, rendering
fails rather than substituting an unrelated family. Install the fonts you need
before rendering. Replacing a theme's font stack does not require the old fonts
for text roles that are not drawn.

Constructors check constraints that do not depend on data. During preparation,
scientific alignment, domains and applicability are checked before font work
where possible. Actual geometry and text fitting use the selected fonts and
constraints. Arithmetic, allocation, I/O, font and fit errors are propagated;
there is no fallback renderer and no retry with reduced content. Reproducible
output requires the same source, configuration, dependencies and font
environment; do not expect byte-identical files across revisions, operating
systems or font installations.

Download both SVG versions of the [text layout example](#text-layout) to compare
outlined and selectable text in your browser.
