<a id="themes"></a>
## Themes and color scales

[简体中文](../zh-CN/index.html#themes)

Choose a theme for the appearance of the figure, then set its reading distance
and physical dimensions. For example, a small journal figure and a slide can
use the same colors with different text sizes and line widths.

| Start with | Appearance |
| --- | --- |
| `publication` (default) | A frame on four sides, light dashed grid and the eight Okabe–Ito colors |
| `nature` | Compact lettering, bottom and left axes, no background grid |
| `science` | Large solid points, bottom and left axes, no background grid |
| `chi` | Dark category colors, bold title and legend headings, light solid grid |

These are starting points. Check the current instructions for your publisher,
including lettering at the final size, file format and accessibility. Use the
same observations to compare all four presets:

```rust
{{#include ../../../../crates/lichtung-plot/examples/02_themes.rs:example}}
```

### Choose a reading distance

`for_reading` adjusts text, line widths, point radii, tick lengths and spacing
that depends on the font size. It keeps your colors, fonts, shapes and line
patterns. Set the page size separately. This example lays out a figure at
89 mm wide, then prepares a larger version for projection.

```python
import lichtung_plot as lp

base = lp.Theme.nature()
plot = lp.scatter(x=[0.2, 0.5, 0.9, 1.2], y=[0.1, 0.24, 0.42, 0.58])
plot.x_label("Concentration (mg/L)").y_label("Absorbance")
plot.theme(base.for_reading("paper")).size(89, 58, unit="mm").svg("paper.svg")
plot.theme(base.for_reading("presentation")).size(1200, 675).svg("slides.svg")
```

In Rust, use `theme.for_reading(ReadingContext::Paper)?` with
`lichtung_plot::theme::ReadingContext`. Select a context before making local
size adjustments. Reapplying the same context resets those sizes.

| Python | Rust | Tick labels | Legend entries | Scatter radius |
| --- | --- | ---: | ---: | ---: |
| `paper` | `Paper` | 8.5 | 7.5 | 2 |
| `screen` | `Screen` | 16 | 14 | 3 |
| `presentation` | `Presentation` | 24 | 22 | 5 |
| `poster` | `Poster` | 36 | 32 | 8 |

Sizes are CSS pixels. At the original print size, 8.5 CSS px is about 6.4 pt.
Reducing a whole page to half its width would halve that text size. Lay out
the figure again at its new dimensions if labels become hard to read.

### Customize a figure or a single panel

Set a theme on the Canvas to give its panels a consistent appearance. A panel
with its own `theme` keeps it. Use `theme_in` to change a facet. Setting
`theme` to `None` restores inheritance. Without an inherited theme, the plot
uses its `default_theme` or falls back to Publication. `get_theme()` and
`get_default_theme()` tell you which choices were set on that plot.

For a series of new plots, use `paper.with_context(|| ...)` in Rust or
`with Theme.context(paper): ...` in Python. This sets defaults for plots
created in that scope. Existing plots and their copies keep their settings.

For individual changes use `customize()` and `build()` in Rust, or `copy_with`
in Python. Bars, histogram bins, waterfall bars and their legend keys have no
outline by default. For adjacent bins of the same height, set an outline on
`histogram_bin` to make the boundary visible. Use `waterfall_bar` for waterfall
steps. This example adds a dark edge to ordinary, grouped and stacked bars
without changing error bars or the other two chart types:

```python
from lichtung_plot import Color, Theme, bar
from lichtung_plot.theme import DataOutlineTheme, OutlineTheme

base = Theme.publication()
fills = base.marks.fills
edge = DataOutlineTheme.fixed(OutlineTheme(color=Color(35, 45, 55), width=0.8))
body = fills.bodies.bar_body.copy_with(outline=edge)
fills = fills.copy_with(bodies=fills.bodies.copy_with(bar_body=body))
outlined = base.copy_with(marks=base.marks.copy_with(fills=fills))
bar(category=["A", "B"], estimate=[3.0, 5.0]).theme(outlined).svg("bars.svg")
```

Forest and Coefficient reference lines use a neutral medium gray (`#808080`),
with the `medium_dash` pattern. The width is 0.8 CSS px in Nature and 1 CSS px
in Publication, Science and CHI. `for_reading` adjusts the width for the
intended reading distance. To change that shared look, edit
`marks.strokes.references.estimate_reference` in the theme; to change one plot,
edit its `reference_line` element. Explicit colors, widths and patterns are
preserved. Other reference roles, including bar zero lines, waterfall references
and point-interval references, remain independent.

Titles and subtitles center on the plotting area of a single plot or panel,
even with a legend to one side. Long headings shift to stay within the
available width. An overall Canvas title centers on the full content area.

Each text role has its own font list, size, weight, line spacing and color.
For example, `typography.annotations.panel_tag` controls bold panel letters
independently of `panel_text` for corner notes. Choose the lettering explicitly
when using automatic tags. `ThemeBuilder::font_stack` sets all roles together.
Use `FontFamily::named` for one installed family or `GenericFontFamily` for a
generic preference. The renderer tries the `FontStack` in order when the
figure uses that text. For a gap of half a local font size, use
`RelativeSpacing::ratio(1, 2)?`.

`annotations.text_frame` controls padding, fill and stroke around text.
`annotations.label_leader` sets the default line connecting a displaced
label to its point. You can override the line for one label. Legends have
no frame by default. Heatmap cells, including merged rows for missing values,
also omit their usual outlines. `highlight_cells` draws the border inside each
selected cell so that adjacent colors stay intact. A thick border can cover a
very narrow cell. Enlarge the figure or reduce the line width in that case.
To add a frame and thin cell borders:

```rust
use lichtung_plot::{
    layout::RelativeSpacing,
    theme::{LegendFrameTheme, OutlineTheme},
    CategoryValues, Color, NumericValues, Plot, Theme,
};

fn main() -> lichtung_plot::Result<()> {
    let base = Theme::publication();
    let frame = LegendFrameTheme::new(
        Color::rgba(255, 255, 255, 0.8)?,
        Some(OutlineTheme::new(Color::rgb(200, 200, 200), 1.0)?),
        RelativeSpacing::ratio(2, 11)?,
    )?;
    let outline = OutlineTheme::new(Color::rgb(255, 255, 255), 0.5)?;
    let cells = base.marks().get_cells().clone()
        .cell_outline(Some(outline.clone()))?.missing_row_outline(Some(outline))?;
    let theme = base.customize()
        .legend(base.legend().clone().frame(Some(frame))?)
        .marks(base.marks().clone().cells(cells)?)
        .build()?;
    Plot::heatmap(
        CategoryValues::new("Sample", ["A", "B", "A", "B"])?,
        CategoryValues::new("Time", ["Before", "Before", "After", "After"])?,
        NumericValues::new("Response", [0.4, 0.6, 0.8, 0.7]),
    ).theme(theme).svg("response-grid.svg")?;
    Ok(())
}
```

To color cells by response and label them with sample counts, supply
`annotation_values` in the same order as the observations. A true entry in
`display_mask` hides that cell and excludes it from automatic color limits.

```python
import lichtung_plot as lp

response = [[0, 1, 2], [3, 1000, None]]
count = [[10, 20, 30], [40, 50, 60]]
hide = [[False, False, False], [False, True, False]]
grid = (lp.heatmap(grid=response).x_labels(["u", "v", "w"]).y_labels(["A", "B"])
        .color_range("robust").annotation_values(count).annotations(True)
        .display_mask(hide).size(780, 550))
grid.svg("response.svg")
```

The visible responses set the color limits to 0.06 and 2.94. The missing
response has no count label. `grid.display_mask(None)` reveals the response
of 1000 with its count of 50. `grid.annotation_values(None)` restores
response labels. Literal labels such as `"001"` keep their spelling;
`cell_value_format` applies to numbers only. Rust accepts `NumericValues`
or `TextValues` for annotations and `BooleanValues` for the mask.

When a separate table lists the cells in a different order, use
`CellValues.keyed(table, keys=["site", "channel"], values="count")` from
`lichtung_plot.data`. Pass the result to `annotation_values`. For a mask,
select a Boolean column and pass the result to `display_mask`. Supply one
pair of original row and column keys per record. For a matrix, use zero-based
row and column positions. `get_annotation_values_table()` returns the
captured table in its own order; `get_annotation_values()` reads the labels
in heatmap input order.

Rust accepts `CellValues::keyed(group_keys, values)?`. For ndarray,
`binding::cell_values(rows.view(), columns.view(), counts.view())?`
captures three one-dimensional views. For Polars, use
`binding::cell_values(&table, ["site", "channel"], "count")?`.

### Colors, gradients and scales

To keep treatments recognizable across plots, give each category a fixed
color in a `CategoricalColorMap`. Use the original names, even when the
legend shows aliases. Keys must be unique, trimmed and free of control
characters. Include every category in the data, even with a hidden legend.
You can reuse a color or list categories absent from one plot.

Alternatively, give `CategoricalColorScale` a `QualitativePalette`.
A fixed palette needs at least one color per category. An extendable palette
adds colors in a consistent order while keeping the original ones. Use
`OpaqueColor` for data mappings and RGBA `Color` for individual marks and
theme settings.

Heatmap, Beeswarm and numeric Scatter `point_color` share
`ContinuousColorScale` (`sequential`, `diverging`, `cyclic`, `binned`),
with optional matching gradient, exact `ColorDomain`, scalar `Normalization`
(`linear`, `log`, `symlog`, `asinh`, `power`, `two_slope`,
`control_points`, `cyclic`, `binned` or non-portable `function`) and
`ColorExtremes` (`under`, `over`, `missing`). Non-positive values under
`log` fail explicitly rather than mapping to `under`. A missing gradient uses
the theme; a missing domain uses prepared values. Setting sequential or diverging
on `ColorScales` (or passing that field to Python `copy_with`) marks that role
explicit; omitted fields preserve their prior role setting. Constant domains are valid.
Diverging domains include their center inclusively and place the neutral stop at
its exact normalized physical position. Stops are strictly ordered with exact
endpoints 0 and 1, and diverging scales also need a 0.5 neutral stop. Built-in
ColorScales sequential gradients use `#F7FBFF → #08306B` and diverging uses
`#3182BD → #F7F7F7 → #DE2D26`.

To keep outliers from dominating a continuous color scale, use
`plot.color_range("robust")` in Python or `plot.color_range(ColorRange::robust())?`
in Rust. The 2nd and 98th percentiles set the candidate limits. To keep zero
as the lower bound, use `plot.color_range("robust", lower=0)` or
`plot.color_range(ColorRange::robust().lower(0.)?)?`. The data retain their
original values. For different percentiles, use `"quantiles", quantiles=(0.05, 0.95)`
or `ColorRange::quantiles(0.05, 0.95)?`. A `scale_group` pools observations
before computing percentiles. `get_color_range()` returns the policy.
In Python, pass a scale channel or reference to `get_scale()` to read the
trained limits.

Automatic continuous and categorical color scales are chosen for their mounted
role and resolved panel surface (light or dark, point/line or area, or mixed
shared scope). Built-in OKLab-interpolated candidates for sequential, diverging
and cyclic scales are selected for surface contrast, grayscale separation and
simulated color-vision deficiency (protan, deutan and tritan), while preserving
the full area gradient on standalone heatmaps and keeping diverging neutral
stops exact at `0.5`. Ordinary points use 80% opacity. Raw observations alongside a
distribution use 65%, so overlapping samples appear darker. `Publication`,
`Nature` and `CHI` draw a thin rim in the panel background color. `Science`
omits this rim on primary points. Categorical point keys use the same opacity
as the marks. Numeric color scales keep the original RGB colors for comparison
with the color bar. You can set your own point opacity, outline or RGBA colors.

When colors are close under grayscale or CVD simulation, categorical plots
assign unused auxiliary encodings unless the channel is already occupied by
`point_size`, an explicit shape/pattern or `group`: scatter points cycle 11
interleaved built-in shapes (`circle`, `plus`, `square`, `cross`,
`triangle_up`, `hollow_circle`, `diamond`, `asterisk`, `hollow_square`,
`hollow_triangle_up`, `hollow_diamond` — 12 named built-in shapes total
including `triangle_down`, plus custom paths), curves cycle 4 line patterns,
and categorical `bar`, `horizontal_bar`, `stacked_bar` and
`stacked_horizontal_bar` plots cycle 6 low-frequency bar hatches (`Solid`,
`DiagonalUp`, `DiagonalDown`, `Horizontal`, `Vertical`, `WideDiagonal`) with
contrast-checked same-hue hatch lines and `0.8 px` inset backdrop-colored
separator borders (also added between multi-category stacked bars when the
bar outline is inherited `None`). At high cardinality where an auxiliary slot
repeats, automatic categorical palettes stratify lightness across categories
sharing that slot. Line-plus-band plots pair curves and bands for visible
separation, and single-series position-encoded bars use one accent color rather
than cycling unrelated category hues. Explicit gradients, palettes and overrides
take precedence and must agree across a shared scale. Nearby values or many
categories in grayscale can still look alike; inspect the rendered output with
`publication_report` and `simulate_cvd` after changing backgrounds, opacity or
palettes.

To use the area gradient for points, pass it to the scale or set it explicitly
on the theme’s `ColorScales`. In Python, `copy_with` keeps the defaults for
fields you omit. For lines, map numeric values to width (`line_width` with
`WidthScale`) or opacity (`line_alpha`).

For positive values, `Normalization::log(0.5)?` in Rust or
`Normalization.log(0.5)` in Python keeps the declared base. Both 0.5 and 2 place
1 halfway along a color domain from 0.25 to 4. Reverse the gradient to exchange
endpoint colors. For signed values, use `symlog` with a finite base greater than
1 and positive finite `linthresh` and `linscale`. The linear center reaches
±`linscale` at ±`linthresh`; a smaller base such as 0.5 would double back the
outer branches and is rejected.

Named static colors require explicit namespaces (`OpaqueColor::named` /
`Color::named`): `css:` (148 CSS Color 4 entries), `xkcd:` (949 CC0 entries)
and `crayon:` (120 Seaborn BSD-3-Clause entries), with no cross-catalog fallback.
Working-space conversions, premultiplied RGBA `mix`, `desaturate`, `saturate`,
palette generators (`hls`, `husl`, `named`, `sample`) and gradient helpers
(`light`, `dark`, `blend`, `cubehelix`, `from_hues`, `at`, `reversed`,
`truncated` preserving interior stops, `concat`) support `srgb`,
`srgb_linear`, `hsl`, `hsv`, `hsluv`, `oklab`, `oklch`, D50
`cielab`/`cielch` and `display_p3`, with `reduce_chroma`, `clip_rgb` or
`error` gamut policies.

Non-sRGB and composite (`truncated`/`concat`) gradients emit adaptive SVG stops
within `0.5/255` RGB8 error. `binned` scales render discrete filled blocks with
labels at bin boundaries and optional `under`/`over` caps on heatmaps, beeswarm
plots and scatter plots. Colorbar ticks point outwards. Set the legend’s
`colorbar_tick_direction` to `inward`, `both` or `outward`, or use `None` to
keep the numbers alone. With automatic formatting, heatmaps and standalone bars
adjust the number of labels to the available length. Explicit formats,
control points and custom normalization functions keep a fixed set of values.
Compact channel keys show the ends and any interior center by default. For exact positions, use `scale.tick_positions([1., 10., 100.])?`
in Rust or `scale.with_ticks([1., 10., 100.])` in Python. Use `tick_count(5)?`
or `with_ticks(count=5)` for five equally spaced data values including the ends.
The color normalization determines the corresponding distances on the bar.

A single heatmap’s vertical colorbar matches its cell array. The title, end
labels and missing key have their own space. In `GradientLengths`, set
`heatmap_fraction` to `0.75` for a centered three-quarter bar or to `None` for
a compact bar. A short bar can grow to leave room for required tick labels.
Shared and multi-section legends use compact sizing. `thickness` takes a
`RelativeSpacing` in label em (default 1); it does not resize ordinary legend keys.

With automatic sizing, each heatmap column has room for its own label. If you
set a narrow width, choose fewer visible labels or rotate them so readers can
still distinguish the columns.

To encode more than one measurement in a color, use `ComponentColorScale`
with `ColorChannel::components` for marks or `PixelData::components` for a
grid. Automatic ranges use observations with valid values for all components.

- For two measurements, `table` accepts a color array of shape `[ny, nx, 3]`
  or `[ny, nx, 4]`. Use `cells` for discrete colors or `bilinear` to interpolate
  in the chosen color space. The key can be square or circular.
- To mix separate scales, use `combine` with `srgb_add` or `srgb_sub`. Opacities
  multiply. Two components share a two-dimensional key; three or more get
  separate bars. Binned scales keep the actual bin widths, including narrow
  intervals. Choosing fewer tick labels leaves those boundaries intact.

In a recipe, list the component columns in order, for example
`values = { c0 = ..., c1 = ... }`.

Exact element styles override only their own fields. PointLayer color, radius and
alpha remain independent; a separately set alpha replaces the complete color's
alpha coefficient in either setter order. Supplemental layers, outlines and text
do not inherit a scientific data-alpha instruction.

### Check the colors readers will see

For five categories, start with five colors. In Python, find the closest pair
under simulated color vision deficiency:

```python
from lichtung_plot.scales import CvdSpec, QualitativePalette

sample = QualitativePalette.named("tableau10").sample(5)
view = CvdSpec.deutan(0.5)
preview = sample.simulate_cvd(view)
distance, i, j = sample.min_perceptual_distance(cvd=view)
```

`i` and `j` index both `sample.colors` and `preview.colors` from zero. The
preview leaves the original palette unchanged. Try `"okabe_ito"` or
`"seaborn:colorblind"` and compare the same number of categories. For a custom
count, `QualitativePalette.husl(5)` and `QualitativePalette.hls(5)` both
default to `hue=0.0`, `saturation=0.7` and `lightness=0.55`.

For a gradient in Rust, `let view = CvdSpec::deutan(0.5)?;` and
`let sample = gradient.sample(9)?;` give a reusable observer and nine fixed
colors. `sample.simulate_cvd(view)?` preserves their order;
`sample.min_perceptual_distance(Some(view))?` identifies the closest pair by
OKLab distance and zero-based indices. Use `None` for the original colors.
`CvdSpec` and `contrast_ratio` are in `lichtung_plot::scales`.

Check the entire frozen figure with
`out.simulate_cvd_with_options(view, PixelOptions::default().matte(white))?`.
Choose the actual paper color; simulation follows composition. For individual
paints use `contrast_ratio(fg, bg)?` or
`contrast_ratio_with_backdrop(fg, bg, white)?` when the background is
translucent. Keep redundant cues such as line patterns or labels for categories
that remain difficult to distinguish.

### Data alpha and legend explanations

Use `point_alpha`, `line_alpha` or `fill_alpha` to show an additional variable.
For example, you can make less reliable observations fainter. A value of 0
makes a mark transparent while keeping it in the analysis. A value of 1 makes
it opaque. The last alpha setting replaces the previous value, including the
theme's opacity. Use `AlphaEncoding::theme()` to restore the theme.

Choose how to match values to marks:

- For one value per observation, supply values in input order, including
  positions for missing and filtered rows. Source row IDs help diagnose errors.
  For supplied raincloud points, keep the original group and point order.
- Use `single` to apply one value to every mark.
- For a whole series or a summary, give one value per unique combination of
  grouping keys. For histogram bins, use their exact lower and upper edges and
  include facet keys where needed. Compute any averaging yourself.

`AlphaValues::new` accepts finite coefficients from 0 to 1. To show the
underlying variable in a legend, use a mapping. Linear and Log10 mappings
require finite increasing domain limits. For Log10 both limits must be positive
and distinguishable after conversion. Opacity can increase, decrease or remain
constant, even when all observed values are equal. Finite values outside the
domain use the nearest endpoint. Missing or nonfinite inputs report their
position. At a threshold, equality selects the upper interval.

A continuous callback receives distinct observations and legend examples in
numeric order, once per value. A categorical callback receives keys in order
of first appearance. The mapping stores the resulting values. `select` lets
subsets keep a common mapping for a shared legend.

The example compares per-observation and per-series opacity. The legend shows
up to five representative values for a continuous mapping. Ordinary series
keys stay legible while the opacity examples display the mapping. An empty
square marks the location of a fully transparent sample. Its outline appears
only in the legend. A fixed coefficient alone adds no legend section.

```rust
{{#include ../../../../crates/lichtung-plot/examples/08_data_alpha.rs:example}}
```

### Combine or separate legend entries

If a point's shape identifies its group and its color identifies a second
variable, readers can look up each combination or decode the two features
separately. With five groups and four colors, `LegendComposition::Combined`
can show 20 entries. `Separate` needs only five shape keys and four color
keys. For sparse data the combined legend may be shorter: it lists just the
combinations present. In the separate legend, each color uses the same circle:
the color can occur with any group shape. Mappings of the same variable stay together.

Symbols align with the center of the first line of each label. Line samples
are about two em long by default so you can compare dash patterns.
Headings center over their own sections by default. To left-align them, use
`plot.guide_text_layout("title", TextLayout(alignment="start"))` in Python or
`plot.guide_text_layout(GuideTextRole::Title, TextLayout::default().alignment(TextAlignment::Start))`
in Rust. This also aligns category headings and the individual headings on
multi-component color keys. When a heading is wider than its entries, the
entries align under the heading. Python `color_label(None)` explicitly omits a
color title and its row; an unset title derives meaningful source names and
units, and an authored string or `Text` replaces the title on every color key.

`LegendSpacing.section_gap`
separates sections by 1.5 label em, including adjacent size and color scales
in one column. `title_gap` sets the space below each heading. For horizontal
entries, `key_label_gap` defaults to 0.4 em and the column gap to 1.6 em. When opacity
encodes data, the category key stays opaque and the alpha key shows the mapped values.

Use `Shared` to give panels a common legend. The Canvas determines its layout
and frame; the plots supply the symbols. Repeated categories need matching
labels and styles, and opacity mappings must agree across panels. Remove any
per-panel legend positions first. Choose `PerPlot` to keep separate legends.
`Hidden` removes the legend; the plotted data must still match the scales.
Heatmaps, beeswarm plots and matrices each have one dedicated legend area.

In the example, G1–G5 use a circle, square, diamond, upward triangle and
downward triangle. Each also has a line pattern. H1–H4 use colors from dark to light. Trace
the diamonds to compare all four conditions for G3. In Python, pass
`point_shape="diamond"` to `InteractionStyle`, or use
`PointShape.diamond()` when a marker object is needed.

```rust
{{#include ../../../../crates/lichtung-plot/examples/06_legend_sections.rs:example}}
```

### Save and reuse a complete theme

Share your layout and colors by saving a theme to a TOML file. Saving the
settings requires neither the selected fonts nor a rendered figure:

```python
from lichtung_plot import Theme
from lichtung_plot.recipe import Recipe

paper = Theme.nature().for_reading("paper")
saved = paper.recipe("paper.toml")
same = saved.theme()
another = Recipe.read("paper.toml").theme()
```

Rust uses `theme.recipe(path)?` and `recipe::Recipe::read(path)?.theme()?`;
`get_recipe()` captures the same declaration in memory. Built-ins and customized
components, exact lengths, colors, alpha and ordered font selections round-trip
independently of the reader's construction context. For example:

```toml
recipe_version = "0.7.0"

[theme]
preset = "nature"

[theme.typography.root.title]
font_size = 18.5
color = { rgb = "#198264", alpha = 0.5 }
```

See [facets and Canvas](#composition) for arranging themed panels and [text and
annotations](#text) for measured text styles and frames.
