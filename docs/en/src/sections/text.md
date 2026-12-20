<a id="text"></a>
## Text and annotations

[简体中文](../zh-CN/index.html#text)

Text can be literal or mathematical, inherit a theme role or carry local style and
layout, and be grouped into annotations, headers and formulas. This section
starts with a layout walkthrough, then covers point labels, annotation options,
formula preparation and measuring the rendered text.

<a id="text-layout"></a>
### Walkthrough: a fixed data reference and an adaptable heading

![A data-anchored note beside a locally fitted TextPanel heading](gallery/text-layout/text_layout_outlined.svg)

The left panel's note refers to data coordinates (2, 3), not necessarily an
observed sample. Its reference and block anchor are separate: the data position
stays fixed while `bottom_left` and rotation determine how text is drawn around
it. Neither moves scientific points:

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-reference}}
```

The right panel has a different responsibility. Its heading clones the theme's
TextPanel title style at 14.25 CSS pixels, then explicitly permits local fitting
down to 10.25 and end ellipsis within the declared two-line bound. No other text
or scientific content receives that permission:

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-fitting}}
```

Canvas combines the Plot and TextPanel. The preserve-text publication and the
outlined gallery image come from one frozen scene, not separate layout runs:

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-publication}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 12_text_layout`.

[Complete source](examples/lichtung-plot/12_text_layout.rs) · [Shared output helper](examples/lichtung-plot/support/output.rs) ·
[Full-size SVG](gallery/text-layout/text_layout_outlined.svg) ·
[Selectable-text SVG](gallery/text-layout/text_layout.svg) ·
[TextLayout API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.TextLayout.html) · [Back to gallery](#gallery)

### Labels on individual points

Both `Scatter` and `elements::PointLayerAdapter` accept `labels_at` with
`elements::PointLabels`. For an ndarray view use
`plot.labels_at((words.view(), present.view()), PointLabels::default())?`.
Logical order includes reversed views; `false` or `None` hides only the label.
For Polars,
`plot.labels_at("equation", PointLabels::default().syntax(TextSyntax::Math))?`
imports the selected strings as formulas; without `syntax` they stay literal.
Borrowed Series and Column values are captured immediately. Both adapters also
accept `data::TextValues`; existing `Text` trees are never reparsed. Read
`data::DataRole::Labels` on the owning layer for original values. A supplemental
point layer resolves fields and counts rows in its own source.

A Full recipe keeps the label request and selector. To replace a Polars table,
call `recipe.build_with([("data", &replacement)])?` with the original string
field names. For a native text binding, use `data::TextValues` or bind an
ndarray view, for example
`bindings.bind("labels_at", (words.view(), present.view()))?`. Both views
follow their own logical strides. A Polars string field supplies `category`, not
`text_values`. Check `recipe.bindings()` for the actual name: direct point-layer
labels normally use `points_labels_at` and align with `points_x` and
`points_y`, independently of the Line.

<a id="label-repel"></a>
### Repel overlapping observation labels

Pass `text.LabelRepel` to `Scatter.labels_at(..., repel=...)` or to a Line's
`point_layer(..., labels_at=..., label_repel=...)`. Omitting it keeps ordinary
label placement, while `repel=None` clears it on rebinding. Distances are CSS
pixels: `box_padding_px`, `point_padding_px` and `min_leader_px` must be
finite and nonnegative, `max_iterations` positive, and `seed` an exact integer.
`direction` restricts motion to `"both"`, `"x"` or `"y"`. `max_overlaps`
may suppress labels whose initial collision count exceeds the threshold, and
`failure="error"|"hide"` chooses reporting or suppression for other unresolved
conflicts. Leaders inherit `AnnotationTheme.label_leader` when `leader=None`,
are disabled by `False`, or use a complete `Stroke`; `leader_arrow` accepts
`ArrowStyle`. `get_point_labels().repel` reads the bound declaration back.

`out.layout_report().label_repels` lists `LabelRepelReport` records in original
member order with the actual `reference`, `panel`, `row_slot`, `row_id`,
`anchor`, optional `box_rect`, `offset`, `leader` path, `hidden`,
`hide_reason` (`LabelHideReason`) and `conflicts`. Each `LabelConflict`
identifies the opposing `reference` when addressable, `obstacle_rect` and the
`overlap` clearance envelope. Full recipes retain the repel policy, original
label source and true bindings; Style recipes retain only its visual request
without scientific values. Full recipes preserve the complete Theme with its
`theme` and `default_theme` slots, while Style records the effective root
Theme. Both retain `AnnotationTheme.text_frame` and
`AnnotationTheme.label_leader`, encode leaders as complete `Stroke`
declarations, and never store solved label boxes, conflicts or leader paths.
Nonportable paints, callbacks or nested formula failures fail at their field like
other strokes. The collection can also be mounted independently after reading a
`DataLabel` child; it keeps the original anchors and uses the new panel without
installing sibling points.

```python
from lichtung_plot import Color, Theme, scatter
from lichtung_plot.layout import LabelHideReason
from lichtung_plot.style import Stroke
from lichtung_plot.text import LabelRepel

theme = Theme.publication()
annotations = theme.annotations.copy_with(
    label_leader=Stroke(Color.hex("#335577"), width=0.75)
)
plot = (
    scatter(x=[1.0, 1.0, 1.0], y=[1.0, 1.0, 1.0])
    .source_rows([71, 93, 4])
    .size(620, 290)
    .x_limits(0.0, 2.0)
    .y_limits(0.0, 2.0)
    .theme(theme.copy_with(annotations=annotations))
    .labels_at(
        ["a", "much longer", "cc"],
        repel=LabelRepel(direction="x", seed=42, point_padding_px=4.0),
    )
)
out = plot.render()
reports = out.layout_report().label_repels
assert [report.row_id for report in reports] == [71, 93, 4]
assert all(not report.hidden and report.leader is not None for report in reports)
assert b"#335577" in out.encode("svg", preserve_text=True).lower()

hidden = (
    scatter(x=[1.0, 1.0], y=[1.0, 1.0])
    .labels_at(
        ["first", "second"],
        repel=LabelRepel(max_overlaps=0, failure="hide"),
    )
    .render()
    .layout_report()
    .label_repels
)
assert hidden[0].hide_reason is LabelHideReason.OVERLAP_LIMIT
assert hidden[0].conflicts[0].reference is not None
```

### Brackets between data endpoints

`Element.bracket(start, end)` keeps both typed `DataPosition` endpoints (or
coordinate pairs) and projects them as a directed page chord. The default is a
left curly bracket, zero offset and 15 CSS px depth; `bracket_shape`,
`bracket_side`, `bracket_offset_px` and `bracket_depth_px` choose the
drawing, and `bracket_text` adds an optional label.

`Element.bracket_template()` binds one pair per row from a real `Layer`'s
`x0`, `y0`, `x1`, `y1` and optional `text` inputs. The same binding uses
logical column indices on ndarray and exact field names on Polars through
`LayerAdapter::from_data(...).endpoints(...).text(...)`; no statistical
comparison is inferred or performed.

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole

direct = (lp.Element.bracket((10.0, 2.0), (1000.0, 8.0))
          .bracket_shape("square").bracket_side("right")
          .bracket_text("span").bracket_depth_px(15.0).bracket_offset_px(-3.0))
spec = direct.get_bracket()
assert spec is not None and spec.endpoints is not None
assert (spec.shape, spec.side) == ("square", "right")
assert (spec.bracket_depth_px, spec.bracket_offset_px) == (15.0, -3.0)

rows = {"x0": [0.0, 1.0], "y0": [2.0, 3.0], "x1": [3.0, 4.0], "y1": [4.0, 5.0],
        "label": ["A vs B", "C vs D"], "id": [40, 11]}
plot = lp.scatter(x=[0.0, 4.0], y=[1.0, 6.0]).add(
    lp.Layer([lp.Element.bracket_template()], data=rows, x0="x0", y0="y0",
             x1="x1", y1="y1", text="label", source_rows="id"),
    name="brackets",
)
span = plot.element_ref(parent=plot.element_ref("brackets"), role=ElementRole.BRACKET)
assert span.role == ElementRole.BRACKET
plot.edit_elements(span.row_id(11), bracket_offset_px=5.0)
assert plot.element_properties(span.row_id(11)).bracket_offset_px == 5.0
assert plot.element_properties(span.row_id(40)).bracket_offset_px is None
assert plot.render().encode("svg")
```

<a id="text-options"></a>
### Text policies and ownership

A `Text` keeps its original source and optional complete `TextTheme` and
`TextLayout` instructions. Replacing it with a plain string keeps previous
instructions; supplying a style or layout replaces that entire instruction. An
explicit default layout resets to owner defaults. Titles, subtitles, captions,
axis titles, color-guide titles, Canvas headers, TextPanel titles and bodies, and
panel notes share this model.

`Text::clear_style()` and `clear_layout()` remove only that value's optional
local instruction. To remove a retained owner instruction, use
`clear_title_style()` or `clear_title_layout()` on Plot or Canvas, or the
corresponding subtitle, caption, axis-title, color-label or PointLayer
legend-label methods. `NumericExplanation` also has independent `clear_style()`
and `clear_layout()`. Content and the other field stay unchanged; style falls back
to the effective Theme, even after a later Theme edit. Absent layout is still
distinct from a present `TextLayout::default()`. An unstyled Text carries no
clearing command into an existing slot: ordinary replacement still preserves
omitted instructions. These edits never render.

Authored whitespace and newlines are preserved, including blank lines; CRLF is
one break. Empty authored prose occupies one empty line. Tabs and unsupported
controls fail. Exact `AxisTick` empty labels instead suppress text while
retaining the tick. Automatic names use Labels humanization, raw spelling or
aliases without changing raw identity.

For exact ticks, pair each position with the text to display. On an axis spanning
0 to 2, `p.x_ticks([(0, "start"), (1, ""), (2, Text.math("x_2"))])` in Python
leaves the middle tick unlabeled and typesets the last subscript. In Rust use
`p.x_ticks(vec![(0., Text::new("start")), (1., Text::new("")), (2., Text::math("x_2"))])`.
Existing `AxisTick` lists still take literal strings. Supply positions in
increasing data order even for a reversed axis.

Plot title and subtitle alignment are independent. Canvas panel defaults apply
only when the child has no explicit instruction; caption alignment is independent.
Start, Center and End heading instructions are physical after content insets.
Text layout also distinguishes logical Start/End from physical Left/Right in its
line-alignment program. Panel instructions do not change Canvas-owned prose,
headers or TextPanel content. Each TextPanel title and body can choose its own
complete style and layout; omission uses the independent Canvas roles, and local
sizes drive their own padding and gaps. Axis-title style owns its relative
clearances, including shared facet titles. Shared color-guide titles require
complete equal Text requests, including explicit resets.

<a id="text-frame"></a>
### Background frames around measured text

A `TextLayout` may carry one complete `TextFrame` for the selected rectangular
text block. The frame reserves its four padding edges when wrapping, fitting and
anchoring, and freezes as a vector background behind the same clipped text;
`Text::outline()` and `Output::text_outline()` still report glyphs and math
rules only. Square is the default; `shape="round"` requires a finite
nonnegative `radius_px` (clamped to half the shorter padded side), and
`shape="pill"` uses that half-side radius directly.

On `TextFrame`, `padding=None` inherits the host role, and `fill` and
`stroke` distinguish inheritance (`None`), explicit disabling (`False`) and
actual paints (`Paint`, `Color`, `OpaqueColor`, `Stroke`). `copy_with`
keeps omitted fields while explicit `None` clears padding or restores
inheritance; `TextLayout.copy_with(frame=None)` removes the whole frame. A
surrounding `Text` keeps its layout unless explicitly replaced or cleared.

```python
from lichtung_plot import Color, Text
from lichtung_plot.style import Stroke
from lichtung_plot.layout import Insets, Length
from lichtung_plot.text import TextFrame, TextLayout

frame = TextFrame(
    shape="round", radius_px=4,
    padding=Insets.symmetric(horizontal=Length.px(6), vertical=Length.px(3)),
    fill=Color(255, 255, 255, alpha=0.9),
    stroke=Stroke(Color.hex("#888888"), width=0.8),
)
badge = Text.math(r"R^2 = 0.94").copy_with(layout=TextLayout(frame=frame))
```

`TextMetrics.frame_bounds` is the local unstroked background path box;
`text_ink_bounds` and `page_text_ink_bounds` exclude the frame, while
`ink_bounds`, `page_ink_bounds` and `visible_bounds` include its paint. Theme
role `annotations.text_frame` is a complete `TextFrameTheme` (`padding`,
optional `fill` and `stroke`, plus `copy_with`); its built-in values are
one-quarter em per edge, white paper fill and a solid annotation-foreground stroke
at half the preset axis width. Set it through
`Theme.annotations.copy_with(text_frame=...)` or
`Theme.copy_with(annotations=...)`. A frame inherits omitted fields from the
actual host theme role, and explicit `False` disables one paint without dropping
padding.

### Math and formulas

#### Measure a formula in a label

`Text::new("$x_2$")` prints the dollar signs and underscore literally. To write
the root mean square of two values, use
`Text::math(r"\sqrt{\frac{a^2+b^2}{2}}")`. To add a prefix, combine a plain
`RMS: ` run and a `TextRun::Math` run in `Text::runs`. In Python the
constructors are `Text.math`, `TextRun.math` and `Text.runs`.

Call `measure()` on the whole label. Numerator and denominator increase the space
above and below the baseline within **one** line. Use the line's `advance` to
continue writing and `ink_bounds` to locate painted marks; trailing spaces can
increase the first without changing the second. Coordinates are local CSS pixels
before rotation, placement or clipping. The standalone base style is the
Publication theme's TextPanel body.

The formula inherits the surrounding font stack. To use a different installed
family for math alone, set `TextRunStyle::math_family` (Python:
`math_family` on the run). A tall radical can need several joined glyphs. If the
selected font lacks the required construction, the error identifies the symbol
and face. Choose a math font that provides it and measure again.

To let a long sum wrap after the first plus sign, write
`Text::math(r"a+\allowbreak b+c")`. The break is optional: at natural width the
spacing matches `a+b+c`. To allow a break after any outer binary operator, use
`Text::math("a+b+c").math_breaks(MathBreaks::Binary)` (Python:
`Text.math("a+b+c", math_breaks="binary")`). `Relations` allows breaks after
operators such as `=`, and `RelationsAndBinary` allows both. These options
also honor explicit breaks. A unary minus creates no break; fractions and matrix
cells stay together. `NoSoftWrap` disables all optional breaks.

#### Place a formula image on the baseline

Use `FormulaBox` when the producer supplies a baseline measured down from the
image top in CSS pixels. A `viewBox` gives only a ratio, so specify `width` or
`height`; omit both for an image with intrinsic dimensions.

```python
from lichtung_plot import Text, scatter
from lichtung_plot.composition import ImageAsset
from lichtung_plot.text import FormulaBox, TextRun, TextTarget

asset = ImageAsset.from_svg_bytes(
    b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 12">'
    b'<path d="M1 4h14M1 8h14" stroke="black" stroke-width="2"/></svg>'
)
box = FormulaBox.from_asset(asset, width=16, baseline=10)
label = Text.runs([TextRun.formula(box, alt="equals")])
assert label.parts[0].formula_box == box
assert label.source == "" and label.semantic_text() == "equals"
out = scatter(x=[0, 1], y=[1, 2]).title(label).render()
assert out.text_metrics(TextTarget.title()).lines[0].advance == 16
```

The image contributes no source characters. Without `alt` on the run or an
enclosing node, `semantic_text()` raises `DataError`, while the label still
measures and renders. Even a preserve-text SVG keeps the graphic as an image.

For independent pen metrics, import `Rect` from `lichtung_plot.layout` and use
`FormulaBox.with_metrics(asset, advance=20, ascent=10, descent=2, viewport=Rect(-2, -10, 16, 12))`.
The image starts 2 px left of the pen and ends 6 px before the next pen position.
Rust, ndarray and Polars share `FormulaBox::with_metrics` and
`TextRun::formula`.

#### Rebind a formula in a recipe

The `label` above uses in-memory SVG bytes. Its Full recipe asks for a complete
`FormulaBox`, so a replacement supplies the image and its metrics. Pass the box
directly or select one from a collection:

```python
from lichtung_plot import Drawing

full = Drawing().title(label).get_recipe()
binding, = full.bindings()
req, = binding.requirements
assert req.value_type == "formula_box"
full.check({binding.name: box})

larger = FormulaBox.from_asset(asset, width=24, baseline=15)
full.set_selector(req.role, index=-1)
built = full.build({binding.name: [box, larger]})
assert isinstance(built, Drawing)
title = built.get_title()
assert title is not None and title.parts[0].formula_box == larger
assert built.render().text_metrics(TextTarget.title()).lines[0].advance == 24
assert not full.style().bindings()
```

`built.get_recipe()` keeps `index=-1`: it selects the last box in the next list
or tuple. For a dictionary, use `full.set_selector(req.role, key="rate")` and
`full.build({binding.name: {"rate": larger}})`. The run keeps its description and
local style. Applying Style transfers appearance while keeping the receiver's box
and description. In Rust, ndarray and Polars use the same `recipe::Bindings`.
For example, with inputs named `data` and `terms`, use
`Bindings::new().bind("data", source)?.bind("terms", &boxes[..])?` for an
indexed selection; for `key`, bind a nested `&Bindings`.

#### Prepare a LaTeX formula offline

The standard Python package includes `LocalLatex`. Provide Tectonic 0.15.0 with
the required packages and fonts already cached, and Ghostscript 10. The defaults
are `tectonic` and `gs` on `PATH`; pass `tectonic=...` and
`ghostscript=...` paths to select other executables.

Pass a trusted math body without `$` delimiters. Only `tex.math()` runs the
tools. Here it scales the typeset 10 TeX pt em to 16 CSS pixels:

```python
from lichtung_plot import Text, scatter
from lichtung_plot.text import LocalLatex, TextRun

tex = LocalLatex(preamble=r"\usepackage{amsmath}")
box = tex.math(r"x_i=\frac{\alpha}{\sqrt{1+t^2}}", size_px=16)
caption = Text.runs([TextRun.formula(
    box, alt="x sub i equals alpha over the square root of one plus t squared",
)])
out = scatter(x=[0, 1], y=[1, 2]).caption(caption).render()
assert b"data:image/png;" in out.encode("svg", preserve_text=True)
```

Reuse the resulting `FormulaBox` in labels or pass it to a recipe as a
`formula_box` input. The box owns the transparent PNG and pen metrics.
Measurement, rendering and frozen replay need no TeX installation. If a package
is missing, `math()` reports the offline compiler error.

#### Publish a title with a fraction

Pass the complete label to `title`, `subtitle` or `caption` on a Plot or
Canvas. For example,
`plot.title(Text::runs(vec!["Rate ".into(), TextRun::Math(r"\frac{12}{34}".into())]).alt_text("twelve over thirty-four"))`
places the fraction beside the word; the description covers the whole title. The
title role supplies the base style unless the label sets one.

You can also pass a `Text` to either field of `TextPanel::new`, or to
`column_header`, `row_header` and `row_title` on a Canvas. A header spanning
two columns uses their combined width; a panel body wraps within its cell. Use
`panel.get_body()` to reuse the formula and styling elsewhere.

For an axis title, pass the label to `x_label`, `y_label` or a secondary or
floating axis's `label` method. The fraction bar rotates with the digits. An
axis-wide numeric explanation or date context stays separate from the title, even
if the title ends with a superscript.

To show a common factor once, pass a label such as `Text::math("10^3")` to
`NumericExplanation::text` on the numeric format. Labels themselves stay
literal. A set formatter can replace the common block by returning
`NumericLabels` with an explanation. Set the factor in the numeric policy or
formatter: writing a formula alone does not rescale values.

Use `color_label`, `point_size_label` or `line_width_label` for the
corresponding guide title. A point layer's `legend_label` sets the text beside
its symbol. To share a color guide, reuse the same `Text`, including its
description; matching visible words alone do not establish compatibility.

Render once. A preserve-text SVG keeps numerator and denominator as separately
positioned text and the bar as a shape. If a tall delimiter needs several joined
glyphs, preserve-text export reports the token it cannot represent. Use the same
`Output` for outlined SVG or PNG.

#### Reading a formula from the right

Putting a formula in a right-to-left paragraph leaves its internal order
unchanged. To read the formula itself from the right, use
`Text::math("12<345").math_direction(MathDirection::RightToLeft)` or
`Text.math("12<345", math_direction="right_to_left")` in Python. Visual order
from the left is `345>12`; digits keep their order, and `semantic_text()` still
reads `12<345`. Presentation MathML can specify the same direction on the root
with `<math dir="rtl">`.

Trailing mathematical scripts appear on the left, and the first matrix column is
on the right. Rows still run from top to bottom. A square root needs a font with a
right-to-left radical that joins the bar on its left; if the font lacks that
glyph, measurement reports the missing construction.

### Measure the rendered text

Queries run on the frozen `Output` you plan to publish. They report the selected
lines after wrapping, fitting and elision, even if you later edit the plot. Page
coordinates are CSS pixels from the output's top left, increasing right and down,
independent of export resolution. `page_baseline` runs from pen origin to the end
of the advance, including trailing spaces. `page_logical_bounds` encloses
transformed line boxes; `page_ink_bounds` encloses painted glyphs and rules.
Both are `Rect` values before clipping. `visible_bounds` accounts for text and
viewport clips before other objects cover the text. Fully clipped text retains
lines and baselines but has no visible bounds. Whitespace can have logical bounds
without ink. Hidden text has `is_hidden` set, no lines and no page bounds.
Standalone `measure()` returns the same `TextMetrics` type with all page fields
set to `None`.

#### Locating a title

In Rust, import `text::TextTarget` from the core, ndarray or Polars crate and
call `out.text_metrics(TextTarget::title())?`. In Python:

```python
from lichtung_plot.text import TextTarget

title = out.text_metrics(TextTarget.title())
for line in title.lines:
    if line.page_baseline is not None:
        (x0, y0), (x1, y1) = line.page_baseline
```

Use `subtitle()` or `caption()` for the other two roles. By default all three
select the root Plot or Canvas; a faceted Plot owns its headings across all
facets. If the selected owner has no such role, Python raises `DataError` even if
another panel has it. Rust uses the same method names.

#### Selecting Canvas headers and panel text

Pass `panel=` to read a child Plot's `title()`, `subtitle()` or `caption()`.
In this example, `root.panel("data")` and `root.panel(0, 0)` select the same
Plot. The notes occupy two cells; use their top-left anchor `(1, 1)`:

```python
from lichtung_plot import Canvas, scatter
from lichtung_plot.layout import PanelPath, TextPanel
from lichtung_plot.text import TextTarget

plot = scatter(x=[1, 2], y=[3, 4]).title("Readings")
canvas = Canvas.grid(2, 3).panel(0, 0, plot).name_panel(0, 0, "data")
canvas.panel(1, 1, TextPanel("Notes", "Two readings"), column_span=2)
canvas.column_header(1, 2, "Details").row_header(0, 2, "Sample").row_title(1, "Series")
out = canvas.render()

root = PanelPath.root()
heading = out.text_metrics(TextTarget.title(), panel=root.panel("data"))
header = out.text_metrics(TextTarget.column_header(1))
body = out.text_metrics(TextTarget.text_panel_body(), panel=root.panel(1, 1))
```

`column_header(start_column)`, `row_header(start_row)` and `row_title(row)`
use the same zero-based positions as `get_column_header`, `get_row_header` and
`get_row_title`. The “Details” header starts at column 1; column 0 is a gap and
column 2 is covered, so the getter returns `None` for either and the metrics query
raises `DataError`. Python rejects booleans and negative indices. Use
`text_panel_title()` for “Notes” and `text_panel_body()` for its entire body,
even when it wraps. In Rust, including ndarray and Polars, use
`out.text_metrics(TextTarget::column_header(1))?` for the header and
`out.text_metrics_in(&PanelPath::root().panel(1, 1), TextTarget::text_panel_body())?`
for the body. Use `PanelPath::root().panel_named("data")` for the named Plot.

#### Measuring axis titles, tick labels and notes

Use a coordinate `AxisRef` to select the axis. Here the first tick has no label,
so “Start” keeps its original index 1:

```python
from lichtung_plot import scatter
from lichtung_plot.coordinates import AxisRef
from lichtung_plot.text import TextTarget

plot = scatter(x=[0, 1, 2], y=[1, 3, 2]).x_label("Time")
plot.x_ticks([(0, ""), (1, "Start"), (2, "End")])
out = plot.render()
x = AxisRef.x()
title = out.text_metrics(TextTarget.axis_title(x))
start = out.text_metrics(TextTarget.tick_label(x, 1))
```

In Rust, ndarray and Polars, use `coordinates::AxisRef` and
`out.text_metrics(TextTarget::tick_label(AxisRef::X, 1))?`. The same factories
accept Y, a secondary axis or a named floating axis. For example, Python's
`AxisRef.secondary("right", 1)` selects the second axis declared on the right,
counting hidden axes. `AxisRef.floating("fit")` requires a floating axis
declared with that name.

Exact ticks use zero-based input positions. An empty label has no text to query;
a nonempty label suppressed by a visibility rule returns hidden metrics.
Generated ticks follow the selected tick set before labels are thinned.
`minor_tick_label(axis, index)` uses its own set. Reversing an axis preserves all
these indices.

Use `axis_explanation(axis)` for the major set's numeric note,
`minor_tick_explanation(axis)` for the minor set's note, and
`time_context(axis)` for a generated time context such as a shared year. Each
must exist on the selected axis. For a shared facet title, query the plot itself;
for a local title, pass the facet path with `panel=` (Rust:
`text_metrics_in`). For a plot inside a Canvas, start at its panel anchor.

#### Measuring legend and channel labels

Here “East” appears twice: once as the series key in the legend and once as a
category on the point color scale. Each has its own page position:

```python
from lichtung_plot import scatter
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ScaleChannel, ScaleRef
from lichtung_plot.text import TextTarget

plot = scatter(x=[1, 2], y=[3, 4]).series_key("East")
plot.point_color(categories=["East", "West"])
out = plot.render()
color = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_COLOR)
series = out.text_metrics(TextTarget.guide_entry(0, 0))
category = out.text_metrics(TextTarget.scale_entry(color, 0))
```

For `guide_title(section)` and `guide_entry(section, entry)`, count from zero
in the final legend after sections and keys have merged. A merged key counts
once; hidden labels keep their slots. Select a local legend with `panel=` and a
shared Canvas legend at the root. For continuous color, use
`guide_number(section, index)` in final numeric order and `guide_missing(section)`
for the missing key. Alpha samples use `guide_entry` even when their labels are
numbers. Use `guide_explanation(section)` for a separate numeric note.

Panel channel guides take a `ScaleRef` and do not count as legend sections.
Select the layer that emitted the guide (omit `layer` for the primary layer, or
use `layer=0` for the first added layer) and its concrete channel. Use
`scale_entry(scale, index)` in resolved category order and
`scale_number(scale, index)` in representative order, both zero-based. For
component colors, pass `color.component(i)` to `scale_title`,
`scale_number` and `scale_explanation` in original component order; use
`scale_combination(color)` on the whole scale for its formula. An explicit
`panel=` must match the reference. Rust, ndarray and Polars use the same
`Output` and `text::TextTarget`; use `text_metrics_in` for a local legend.

#### Locating a label by element and panel

Use the `ElementRef` from the plot that produced the output. For example, the
second observation below has source ID 82. It keeps that ID and its original slot
1 even though it is the only point in facet B:

```python
from lichtung_plot import scatter
from lichtung_plot.layout import PanelPath
from lichtung_plot.text import TextTarget

plot = scatter(x=[2, 0], y=[1, 3]).source_rows([74, 82])
plot.labels_at(["a", "b"]).facet_column(["A", "B"])
ref = plot.element_ref().row_id(82)
panel = PanelPath.root().facet("B")
out = plot.render()
label = out.text_metrics(ref, panel=panel)
assert label == out.text_metrics(TextTarget.element(ref))
```

Rust, ndarray and Polars accept `out.text_metrics(&reference)?` or
`out.text_metrics(TextTarget::Element(reference))?`. To select one occurrence,
use `out.text_metrics_in(&panel, &reference)?` (Python: `panel=panel`). The path
must agree with any panel already selected by the reference; if several panels or
rows match, narrow the query to one placement.

For Scatter, select the `DataLabel` child or its layer. A layer is shorthand only
when it owns a single text declaration, counting hidden ones. Use `row_id` for a
source ID or `row_slot` for the original zero-based position before filtering.
For supplemental Line points, use `row_slot` on the supplemental layer itself. A
hidden label returns zero lines; a missing label has no placement and raises an
error. Reattaching a layer creates a new identity, so obtain a fresh reference
from the receiving plot.

#### Measuring facet strips, explanations and cell labels

Both panels contain cell `(C, A)`. Select the west panel to measure its strip,
the local explanation “kg” and the value in that cell:

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole, MemberKey
from lichtung_plot.formatting import NumericExplanation
from lichtung_plot.layout import PanelPath
from lichtung_plot.text import TextTarget

heat = lp.heatmap(x=["A", "A"], y=["C", "C"], fill=[1., 2.])
heat.facet_column(["east", "west"]).annotations(True)
heat.cell_value_format(lp.NumericFormat(explanation=NumericExplanation.text("kg")))
values = heat.element_ref(parent=heat.element_ref(), role=ElementRole.DATA_LABEL)
cell = values.member(MemberKey.cell("C", "A"))
panel = PanelPath.root().facet("west")
out = heat.size(980, 420).render()
strip = out.text_metrics(TextTarget.facet_strip(0), panel=panel)
unit = out.text_metrics(TextTarget.value_explanation(), panel=panel)
assert out.text_metrics(cell, panel=panel) == out.text_metrics(values.row_slot(1))
```

A single or combined strip uses index 0. In a split grid, row and column use 0 and
1 even if one is hidden. Use `TextTarget.axis_title(AxisRef.x())` for the x-axis
title. In Rust, ndarray and Polars, use
`out.text_metrics_in(&panel, TextTarget::facet_strip(0))?`.

Use `MemberKey.cell(row, column)` with original keys even when a triangle is
transposed. A merged empty row uses `MemberKey.level(row)` on `MISSING_ROW`.
Waterfall totals use `level("base")` and `level("terminal")` on `DATA_LABEL`.
For an attached mark or bracket, use `MemberKey.index([i])` on
`SIGNIFICANCE`, where `i` is its position in `get_significance()`.

### Reuse and adapt text declarations

A panel note is a real `Element` declaration, not a snapshot of drawn glyphs. Read
it back from its added layer; `get_at()` returns the exact authored
`TextPosition` (data, panel-fraction or figure-fraction references), never an
inferred ink or bounding-box center; elements without an authored `TextPosition`
return `None`. The mounted note layer adds no observation rows, so same-frame
picks report no source rows or member key.

`TextTarget.panel_annotation(index)` always uses annotation declaration order,
not the added layer slot or current paint order. Here a guide between the two
notes leaves a sparse slot, and moving the second note before the primary layer
changes draw order without changing either index:

```python
from lichtung_plot import Drawing, scatter
from lichtung_plot.coordinates import DataCoordinate
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.text import TextCoordinate, TextPosition, TextTarget

position = TextPosition.coordinates(
    x=TextCoordinate.data(DataCoordinate.numeric(1.5)),
    y=TextCoordinate.data_area_fraction(0.75),
)
plot = scatter(x=[1, 2], y=[3, 4]).size(480, 320).text_annotation(position, "release")
plot.guide_horizontal(3.0)  # Added slot 1; the second note gets slot 2
plot.text_annotation(TextPosition.corner("bottom_right"), "n = 2")
first, second = plot.element_ref(0), plot.element_ref(2)
ref = plot.element_ref(parent=first, role=ElementRole.TEXT)
note = plot.read_element(ref)
assert note.get_at() == position

plot.move_elements(second, before=plot.element_ref(LayerSlot.PRIMARY))
out = plot.render()
assert out.text_metrics(ref) == out.text_metrics(TextTarget.panel_annotation(0))
assert out.text_metrics(second) == out.text_metrics(TextTarget.panel_annotation(1))

# Reattaching creates a new declaration identity and measures in the new host.
host = Drawing().size(480, 320).x_limits(0, 2).add(note)
moved_note = host.element_ref(parent=host.element_ref(0), role=ElementRole.TEXT)
reused = host.render()
frozen = reused.drawn_element(moved_note)  # same-run clipped ink, without remeasurement
```

The frozen `Output` retains its measured text and extracted ink; reading or
reattaching the declaration does not rewrite that earlier output or reuse its
layout in another host. On a faceted Plot, pass `facet=` for one original key
(including literal `"all"`), or `target=` for explicit broadcast (`"all"`)
or panel paths, to `text_annotation`. A predeclared `PlotTextAnnotation` can
carry the same destination through its constructor or
`.facet(...)`/`.target(...)`; read it with `get_target()` or
`layer.get_annotation_target()` (`None`, `"all"`, a `FacetCell` or a
tuple of `PanelPath` values). Call arguments never overwrite a predeclared note's
target, and a faceted plot requires an explicit destination.

### References, anchors and local adaptation

`PlotTextAnnotation::new` anchors to a corner. `at` instead accepts typed
Data, Panel or Figure references; `TextLayout`'s block anchor is a separate
choice. The data reference is projected by the actual panel, not inferred from
screen coordinates. `position()` reads the typed reference. `TextOffset`
chooses Screen or TextLocal CSS offsets. Headers remain centered on their declared
spans while local alignment controls individual lines.

`TextLayout` controls bounds, wrapping, visibility, fractional font fitting,
rotation and overflow. A fixed angle or horizontal replacement is distinct from an
explicit ordered automatic tick-angle list. `AlignAfterRotation` aligns the
rotated box; the default rotates around its selected anchor. Typed data directions
use the actual projection rather than an unscaled numeric slope.

Overflow can refuse, hide, clip, remain visible or explicitly elide Start, Middle
or End with a configured marker and failure policy. The marker is unnecessary when
complete text fits. Original source remains in nonpainting SVG accessibility
metadata. Heatmap's dense three-dot default uses this engine; an explicit default
tick `TextLayout` restores complete wrapping rather than silently deleting
categories.

`TextFit::shrink_to` permits a local fractional floor; a range also allows
bounded growth. `ContentFirst` prefers complete content;
`PreferredSizeFirst` may try allowed ellipsis at the preferred size before
shrinking. Uniform grouping applies only to the eligible actual role group, not
unrelated axes or independent title/body text. Visibility every/greedy selects
text without deleting marks, ticks or grids.

Use a `Text` for a `PlotTextAnnotation` or the message in a
`HeatmapNullRowAnnotation`; the latter still selects the row by its raw key.
`WaterfallLabels` gives starting and ending totals separate names. The block
style applies to the name and value together. If a name ends in a subscript, the
following space and formatted value return to the main baseline; a description on
the name leaves the number audible. `PointLayer::legend_label` has independent
Text and style from point annotations; repeated layer identities must agree on
complete label requests and mark keys. None of these changes scientific
membership.

See the [text-layout walkthrough](#text-layout), [themes](#themes) for role
ownership and [output](#output) for outlined versus selectable text.
