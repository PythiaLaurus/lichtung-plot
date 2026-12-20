<a id="output"></a>
## Output, fonts and errors

[简体中文](../zh-CN/index.html#output)

One render freezes a scene that can be published as SVG, PNG, PDF, EPS, PGF,
PiCTeX, PSD, ZIP archives, pixel buffers or animations at other sizes and
regions. Publishing the same `Output` never repeats statistics, font discovery,
callbacks or layout.

### Publish a frozen scene

`.svg` outlines every text element using the operation's installed font bytes
and checks that no text elements remain. Recipients need no fonts, but visible
glyph paths are not selectable or searchable text and depend on generation fonts.
`.svg_preserve_text` publishes canonical SVG with selectable, searchable,
editable text and an ordered fallback declaration, without embedding font data;
its viewer needs suitable fonts. Both forms come from the same frozen `Output`.

Plot and Canvas exports borrow their configuration, which stays editable and
usable after success or failure. `preflight()` validates without publishing, and
`render()` freezes an `Output` without writing a file. Calling a direct export
twice performs two new renders; only explicit `Output` reuse replays a frozen
result. `Output` is cloneable: handles share one immutable scene, publishers
borrow the handle and return a shared handle for chaining, and conversion or I/O
failure does not consume the original. Later configuration edits and callback
external-state changes do not alter that scene.

PNG rasterizes the outlined scene. `.png` uses 300 DPI with balanced
compression and physical-density metadata. `.png_preview` uses canonical
CSS-pixel dimensions, balanced compression and no density metadata.
`.png_with_options` selects exact `PngSizing` and `PngCompression` values
independently on each call. `Output::width` and `height` remain canonical CSS
dimensions even after different raster sizes.

In Python, `svg(path, preserve_text=True)` keeps selectable text and
`png(path, dpi=300)`, `png(path, width=960)`, `png(path, height=480)` or
`png(path, scale=1)` selects mutually exclusive raster sizing; the optional
`compression` keyword selects the encoding preset. The default remains 300 DPI.
For the same frozen `Output`, choose a destination independently of the format:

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

px = out.pixels()                   # source-sized, straight RGBA8
view = px.view                      # read-only memoryview, shape (h,w,4)
dst = bytearray(view.nbytes)
out.pixels_into(dst, width=px.width, height=px.height)
```

Rust uses `output::Format::png().sizing(PngSizing::Width(960))` with
`encode`, `write_to(&mut writer, format)` or
`save_with(path, format)`. An explicit `PngOptions` converts into the same
`Format`, retaining all options. For a flat-base `Composite`, omitting PNG size
selects 1×; taking its `Output` restores the ordinary 300-DPI default. Pixel reads
default to 1× on every receiver.

`PixelBuffer` retains actual stride, row order, pixel format and optional
requested density; its view can outlive the figure. Select premultiplied channels
or opaque RGB8 when needed; residual transparency in RGB8 requires an opaque
matte. For an existing buffer with a row stride, Rust uses
`PixelTarget::rgba8(&mut dst, width, height, stride)?`; Python accepts a
writable shaped byte buffer or a flat buffer with width, height and optional
signed stride. Only active pixel bytes change. A failed binary stream may contain
a confirmed prefix, and a failed pixel write after it starts may leave active
pixels indeterminate. Keep the `Output` to retry the same frozen picture with
another target.

### Reports, plates and separate figures

Use PDF when readers need to navigate between pages. In Python a bookmark points
to a zero-based page position. Here it opens the second copy of Spring:

```python
from lichtung_plot import line
from lichtung_plot.output import Pages

a = line(x=[1, 2, 3], y=[8, 11, 14]).title("Spring").render()
b = line(x=[1, 2, 3], y=[15, 12, 9]).title("Autumn").render()
book = Pages([a, b, a]).bookmark(2, "Spring revisited")
book.pdf("seasons.pdf", text="embedded")
```

PDF outlines labels by default and bookmarks work in either mode. For searchable,
copyable labels, use embedded text as above. If a font forbids embedding or a
glyph sequence cannot be mapped back to Unicode, export fails identifying the page
and text. Use `a.pdf("spring.pdf")` for a single outlined figure.

Embedded PDF keeps a ligature's letters together and records a tall mathematical
bracket once, even when the font draws it in pieces. If your font varies by
weight, the file contains a static subset for each weight used in the figure; the
same rule applies to variable TrueType and CFF2 fonts. Before distributing a
multilingual report, try searching for a signed number and copying the surrounding
label in your reader. Readers can differ in selecting mixed Arabic and Latin
text.

For a printer, `a.eps("spring.eps")` produces one figure; PostScript keeps each
sheet's size. PS and independent images cannot carry bookmarks, so create a
separate collection to keep PDF navigation intact. In Python,
`book.clear_bookmarks()` changes the original collection:

```python
plates = Pages([a, b, a])
plates.ps("sheets.ps")
plates.archive("plates.zip", format="png", scale=1)
svg_zip = plates.encode("zip", image="svg", preserve_text=True)
```

Both ZIPs contain three images. Read `items` in `manifest.json` for their order
and filenames. The file helper takes `format=`; the ZIP encoder takes `image=`;
both default to PNG.

### Keeping a value and its unit together in Arabic labels

In right-to-left text, a minus sign or degree sign can appear on the opposite side
of the number; even `°C` can appear as `C°` when read left to right. This comes
from Unicode bidirectional layout before PDF export. To show the whole measurement
left to right, enclose sign, number and unit together in LRI (U+2066) and PDI
(U+2069). Isolating only `°C` leaves the minus sign outside.

Run this Rust example with DejaVu Sans installed. It prints the SHA-256 and face
index of each font actually used; check them against your font file if the result
looks different:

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

With DejaVu Sans 2.37, the two measurements read `−45°` and `−12.5 °C` from left
to right. The controls are part of the source. Embedded PDF keeps the logical
spelling, including the micro sign (U+00B5) in `dB re 20 µPa` and
`dB re 1 µPa`. Readers can still drop controls, reorder words or ligatures, or
insert line breaks. For example, PDFium 126 copies the isolated temperature as
`C° −12.5` after the Arabic label; MuPDF 1.28.2 finds `−12.5 °C` in this
example. Check both the visible label and copy/search in the intended reader.

Enter Arabic words in reading order. For example, keep `سلام` even if PDFium 126
copies it as `سالم`; MuPDF 1.28.2 reads the original word. In
`ضغط الصوت −12.5 dB re 20 µPa`, both readers find the complete reference, but
MuPDF splits the minus sign from the digits. When a signed value must be
searchable, test the full value as well as its unit.

### Choose a format for the receiving application

For the web, `a.svgz("spring.svgz", compression_level=6)` compresses SVG with
gzip (levels 0–9). Serve it as `image/svg+xml` with `Content-Encoding: gzip`.
For a layer editor, `a.save_with("spring.psd", "psd", layers="native")` keeps
supported layers as pixels; the default merges them into one layer. Omit `dpi`
for source dimensions; `dpi=300` also resamples the picture.

For LaTeX, load `pgf` and `graphicx`. With
`a.pgf("spring", graphics="vector_only")`, insert `\input{spring.pgf}`.
Outlines preserve glyph shapes. If the figure needs external images, export one
figure with its resources using
`a.pgf_bundle("paper.zip", text="document", raster_dpi=192)`. Unpack the whole
ZIP beside the paper and use `\input{figure.pgf}`. Document fonts can change
label widths at saved positions. Mixed mode samples local raster content at 300 DPI
by default; omit `raster_dpi` in vector-only mode.

For a PiCTeX manuscript, load `pictexwd`. For a separate black-on-white drawing
`plate` with printable ASCII labels, use
`plate.save_with("plate.tex", "pictex")` and `\input{plate.tex}`. For color or
white overpainting, also load `xcolor` and pass `mode="color_package"`.
`Pages` places pictures consecutively without inserting page breaks.

### Compare measurements over time

At five sites along a river, water temperature rose by 3 °C from January to
February. Scaling each month separately could hide that rise. Pass both plots to
`Frames` before rendering; by default they share axis ranges and use a fixed
layout that aligns plotting areas across frames:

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

Each pair gives a plot and its display time in seconds. The animation cuts
directly from January to February after 0.2 s and holds February for 0.35 s; one
pass takes 0.55 s. Choose APNG for an animated image or HTML for a standalone
player with pause and seek controls. Both default to one pass; the APNG here plays
three times in total. The HTML player starts paused and repeats indefinitely once
started (`loop_count=0`). For MP4, use
`frames.mp4("river.mp4", codec="h264", fps=20)` and set repetition in the player.

For an exact 1/30 second hold or a fractional video rate, supply integers to
`Fraction`. A Python float such as `1 / 30` rounds to 33,333,333 ns, which APNG
cannot store exactly.

```python
from fractions import Fraction

short = Frames([(jan, Fraction(1, 30)), (feb, Fraction(1, 30))])
assert short.frame(0).duration_fraction == Fraction(1, 30)
short.apng("short.apng")
short.mp4("short.mp4", fps=Fraction(30000, 1001))
```

`duration_ns` raises `DataError` for these holds. In a recipe write
`duration = "1/30s"` and, for video resampling, `fps = "30000/1001"`. MP4, MOV
and AVIF can preserve these exact time intervals. WebM and MKV require whole
milliseconds unless you specify `fps`, when each sample boundary rounds to the
nearest millisecond. GIF requires whole centiseconds and WebP whole milliseconds.

For a colleague who needs individual plots, the ZIP contains one PNG per frame.
Read `items` in `manifest.json` in order; each entry gives the filename and
`duration_seconds`, here `"1/5"` and `"7/20"`.

### Publication regions and backgrounds

Reuse `out` with the named `survey` panel from the first Python example in this
section. Export a rectangle, the actual plot area or a tight crop:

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

A numeric `pad` is in CSS pixels. For individual edges use `Length.px` in
`Insets`, since the ordinary theme shorthand is font-relative. `pad="layout"`
reuses the actual resolved native root padding. Rust attaches
`ExportRegion::rect(rect)` or `ExportRegion::tight().pad(insets)` to `Format`
or `PixelOptions`.

Tight regions ignore structural paper when determining the content boundary. They
use actual frozen marks, stroke support, glyph outlines, clips and image alpha. Use
`ExportRegion.tight().include(ref)`, `.exclude(batch.reference)` or
`.within(rect)` to retain an allocated rectangle, disregard a closed batch's
boundary contribution, or limit the search. Unknown effects may require an explicit
rectangle or `ExportRegion.tight().pixel_coverage(scale=2)`, which uses a sampled
alpha boundary at that resolution. Padding never makes previously clipped content
visible. `transparent=True` removes native structural paper (including inside
fixed native panels); `matte=Color(...)` uses an opaque final background. These
choices do not modify the original scene, even when the chosen rectangle extends
outside its viewport.

WebP and TIFF keep transparency by default. To replace the paper with a cream
background, use `transparent=True, matte=Color(255, 250, 230)`. The same
background applies to every animated WebP frame or TIFF page. Use
`lossless=True` for exact WebP colors.

JPEG 2000 (`.jp2`) uses the source size by default. To publish a one-inch square
as 300 × 300 pixels, use `out.encode("jp2", dpi=300)` or Rust
`Format::jp2().sizing(PngSizing::Dpi(300.))`. This records capture and display
resolution. JP2 rejects a density it cannot store and recover; for pixel
dimensions alone, choose width, height or scale.

### Dimensions and destinations

Plot, Canvas and standalone Faceted derive size from content by default.
`width(600)` sets exact outer CSS width and derives height; `height(800)` keeps
natural width and requires content to fit in exactly 800 CSS pixels height.
`max_width(600)` caps the complete natural width without stretching a smaller
figure. `size(600, 400)` requests an exact pair. Each replaces the complete
previous request, so `size(...).max_width(...)` clears an explicit height. Zero
refuses during preflight; requested bounds do not enable unrequested text shrinking
or truncation. Embedded dimensions belong to Canvas.

Read the authored request with `get_size()` before rendering. For example, after
`height(800)` Rust returns `Some(layout::SizeRequest::Height(800.0))` and Python
returns `{"height": 800.0}`. Use `clear_size()` to restore natural sizing and a
`None` result. Recipes retain the request across data rebinding.

Publication units control the page independently of scientific axis units. For
absolute publication sizes, Rust uses
`size_with_unit(210., 297., SizeUnit::Millimeter)?` (import
`layout::SizeUnit`); Python uses `size(210, 297, unit="mm")`. Inches, centimeters,
millimeters and CSS/PDF points are supported. Read the original request through
`Output::physical_size()` or Python `output.physical_size`. Logical dimensions are
binary64 CSS pixels, so an A4 page keeps its fractional viewport and exports
2480 × 3508 pixels at 300 DPI.

SVG calls append `.svg`, PNG calls append `.png`, unless the final native
filename already ends in the complete suffix under ASCII case-insensitive
comparison. Existing text is not replaced: `plot.v1` becomes `plot.v1.svg`,
`plot.png` passed to svg becomes `plot.png.svg`, and `.plot` becomes
`.plot.svg`. Suffix completion does not require UTF-8 and occurs after conversion.
Parents must already exist; directory destinations, including symlinks to
directories, fail. The examples' CLI helper defaults to the working directory and
creates an optional explicitly requested directory for convenience.

Each file is completed at a sibling staging path before atomic publication.
Preflight or conversion failure preserves an existing destination and removes
staging residue. A chain is not a transaction over all files: each publication is
independent.

### Fonts and failure

Each used text role has its own typed font stack. The default order is Noto Sans,
Noto Sans CJK SC, DejaVu Sans, Liberation Sans, Arial, sans-serif. A missing visible
glyph or an empty matching candidate set is an error, not permission to substitute
an unrelated family. Install the fonts you need before rendering. An unused
replaced role does not demand its old fonts.

Constructors validate data-independent invariants; preparation checks scientific
alignment, domains and applicability before fonts when possible. Actual geometry
and text fit use selected fonts and constraints. Arithmetic, allocation, I/O, font
and fit errors propagate; there is no alternate renderer or reduced-content retry.
Deterministic behavior requires matching source, configuration, dependencies and
font environment; do not expect cross-revision, OS or font-installation byte
equality.

Download both SVG versions of the [text layout example](#text-layout) to compare
outlined and selectable text in your browser.
