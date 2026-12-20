<a id="themes"></a>
## Themes, fonts and scales

[简体中文](../zh-CN/index.html#themes)

Theme is a complete immutable value with eight components: SurfaceTheme,
TypographyTheme, AxisTheme, LegendTheme, CompositionTheme, MarkTheme,
AnnotationTheme and ColorScales. `publication`, `nature`, `science` and `chi` are
ordinary complete constructors. Plot and Canvas have independent explicit
`theme` and local `default_theme` slots. A local explicit theme wins over the
parent's effective value, which wins over the local default, then Publication.
Use `theme_in` to override a derived row facet's inherited theme. An independent
Plot inside a `Faceted` figure keeps both slots when detached.
Clear either slot with `None`; inspect the
authored slots through `get_theme()` and `get_default_theme()`.

`AnnotationTheme.text_frame` is a complete `TextFrameTheme` with padding, optional fill and
stroke, and `copy_with`. It resolves inherited fields of measured text frames; the Python
entry points are documented with measured text. `AnnotationTheme.label_leader` is an
independent complete `Stroke` initialized by each preset from its annotation foreground at
0.75 CSS px, used only by repelled leaders that inherit their pen. Change it through
`Theme.annotations.copy_with(label_leader=...)`; explicit leader strokes ignore it.

`paper.with_context(|| ...)` supplies the Rust construction default within a
synchronous closure. Python uses `with Theme.context(paper): ...` and follows
ContextVar task propagation. New owners capture the value once; copying and
rendering existing configurations never select a new ambient default.

`Theme::new` accepts all components. `customize` makes a working copy;
ThemeBuilder::new accepts a complete base. Component `property(value)` edits
validate complete values; paired readers are `get_property()`. Read-only Theme
components retain names such as `typography()`. `build()` validates without font discovery.

```rust
{{#include ../../../../crates/lichtung-plot/examples/02_themes.rs:example}}
```

All eighteen text roles own stack, RGBA color, positive fractional CSS font size,
weight and leading. FontFamily::named is one literal identity, not a CSS stack
expression; GenericFontFamily explicitly chooses Serif/SansSerif/Monospace.
FontStack retains nonempty ordered entries, including duplicates. Availability is
checked when a render consumes the role, not during theme construction.
ThemeBuilder::font_stack edits all roles once; later local replacements win normally.

RelativeSpacing::new retains the exact binary rational; `ratio(u32,u32)` retains
the reduced mathematical ratio. Spacing resolves against the owning text role,
not root dimensions or approximate `as_f64` inspection. A Shared guide's chrome
uses Canvas, while source mark appearance remains Plot-owned.

Built-in legends are frameless, and heatmap value cells and annotated missing
rows omit their ordinary outlines. To restore the 0.1.0 appearance explicitly:

```rust
use lichtung_plot::{Color, Theme, layout::RelativeSpacing, theme::{LegendFrameTheme, OutlineTheme}};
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
```

### Color and exact paint

Data mappings use opaque OpaqueColor; exact/role paint uses RGBA Color with
independent alpha. A fixed QualitativePalette must cover the raw domain; an
extendable palette preserves its prefix and extends deterministically without
cycling. CategoricalColorMap uses unique trimmed control-free raw keys, not aliases.
Unused entries and repeated colors are valid; missing used keys fail even with Hidden guides.

CategoricalColorScale selects a complete palette/map. Heatmap, Beeswarm and
numeric Scatter `point_color` share `ContinuousColorScale` (`sequential`,
`diverging`, `cyclic`, `binned`), optional matching gradient, exact
`ColorDomain`, scalar `Normalization` (`linear`, `log`, `symlog`, `asinh`,
`power`, `two_slope`, `control_points`, `cyclic`, `binned`, or non-portable
`function`), and `ColorExtremes` (`under`, `over`, `missing`). Non-positive
values under `log` fail explicitly rather than mapping to `under`. Missing
gradient uses Theme; missing domain uses prepared values. Constant domains are
valid; diverging domains contain their center inclusively, placing the neutral
stop at its exact normalized physical position. Stops are strictly ordered with
exact endpoints 0/1; diverging also needs a 0.5 neutral. Built-in sequential
gradients use `#F7FBFF → #08306B`.

For positive values, `Normalization::log(0.5)?` in Rust or
`Normalization.log(0.5)` in Python keeps the declared base. Both 0.5 and 2
place 1 halfway along a color domain from 0.25 to 4. Reverse the gradient
to exchange the endpoint colors. For signed values, use `symlog` with a
finite base greater than 1 and positive finite `linthresh` and `linscale`.
The linear center reaches ±`linscale` at ±`linthresh`. A smaller base such
as 0.5 would make the outer branches double back and is rejected.

Named static colors use explicit namespaces (`OpaqueColor::named` /
`Color::named`) across `css:` (148 CSS Color 4 entries), `xkcd:` (949 CC0
entries), and `crayon:` (120 Seaborn BSD-3-Clause entries) with no cross-catalog
fallback. Working-space conversions, premultiplied RGBA `mix`, `desaturate`,
`saturate`, palette generators (`hls`, `husl`, `named`, `sample`), and gradient
helpers (`light`, `dark`, `blend`, `cubehelix`, `from_hues`, `at`, `reversed`,
`truncated` preserving interior stops, `concat`) support `srgb`, `srgb_linear`,
`hsl`, `hsv`, `hsluv`, `oklab`, `oklch`, D50 `cielab`/`cielch`, and
`display_p3` with `reduce_chroma`, `clip_rgb`, or `error` gamut policies.
Non-sRGB and composite (`truncated`/`concat`) gradients emit adaptive SVG stops
within `0.5/255` RGB8 error; `binned` scales render discrete filled blocks with
boundary ticks and `under`/`over` caps across `Heatmap`, `Beeswarm`, and `Scatter`.
Multi-component `ComponentColorScale` (`table` for `[ny, nx, 3|4]` LUTs with
`cells` or single-pass working-space `bilinear` sampling and square/circular radial clamping; `combine` for
`srgb_add`/`srgb_sub` and exact float alpha products) drives
`ColorChannel::components` (serialized in portable recipes via inline-table
`values = { c0 = ..., c1 = ... }` column references) and `PixelData::components` with joint valid-tuple
auto-domains and 2D or multi-bar guides.

Exact element styles override only their own fields. PointLayer color, radius and
alpha remain independent; a separately set alpha replaces the complete color's
alpha coefficient in either setter order. Supplemental layers, outlines and text do not
inherit a scientific data-alpha instruction.

### Inspect the colors readers will see

For five categories, start with five colors. In Python, find the closest
pair under simulated color vision deficiency (CVD):

```python
from lichtung_plot.scales import CvdSpec, QualitativePalette

sample = QualitativePalette.named("tableau10").sample(5)
view = CvdSpec.deutan(0.5)
preview = sample.simulate_cvd(view)
distance, i, j = sample.min_perceptual_distance(cvd=view)
```

`i` and `j` index both `sample.colors` and `preview.colors` from zero.
The preview leaves the original palette unchanged. Try `"okabe_ito"` or
`"seaborn:colorblind"` and compare the same number of categories.
For a custom count, `QualitativePalette.husl(5)` and `QualitativePalette.hls(5)`
both default to `hue=0.0`, `saturation=0.7` and `lightness=0.55`.

For a gradient in Rust, `let view = CvdSpec::deutan(0.5)?;` and
`let sample = gradient.sample(9)?;` give you a reusable observer and nine
fixed colors. `sample.simulate_cvd(view)?` preserves their order.
`sample.min_perceptual_distance(Some(view))?` identifies the closest pair
by OKLab distance and zero-based indices. Use `None` for the original colors.
`CvdSpec` and `contrast_ratio` are in `lichtung_plot::scales`.

Check the entire frozen figure with `out.simulate_cvd_with_options(view,
PixelOptions::default().matte(white))?`. Choose the actual paper color:
simulation follows composition. For individual paints use
`contrast_ratio(fg, bg)?` or `contrast_ratio_with_backdrop(fg, bg, white)?`
when the background is translucent. Keep redundant cues such as line patterns
or labels for categories that remain difficult to distinguish.

### Data alpha and explanations

`point_alpha`, `line_alpha` and `fill_alpha` accept a fixed coefficient or complete AlphaEncoding
value on supported exact families, returning Result. Original observation slots remain aligned, including
unavailable/filtered rows. SourceRows IDs are diagnostic, not indices. Supplied
Raincloud points follow original group/point order. `single` explicitly broadcasts
one value. Collective series/aggregates require complete unique raw keyed tuples;
Histogram bins use exact finite lower<upper intervals, optionally owning facet keys.
No mean/first/last reduction or repeated-row agreement is inferred.

AlphaValues::new owns finite coefficients in [0,1] without an explanation. Linear/Log10 declare
finite increasing domains; constant data and ascending/descending/constant coefficient
ranges are valid. Outside finite values clamp, invalid/null/nonfinite inputs fail
with source index; Log10 additionally needs positive distinguishable transformed
endpoints. Quarters over [0,1] retain [0,0.25,0.5,0.75,1] without early
quantization. Continuous functions evaluate distinct required source/examples
once in numeric order; categorical functions use first-observed keys. No callback
is retained. Threshold equality belongs to the right interval; select preserves a
complete pooled declaration for compatible Shared guides.

Zero alpha retains scientific membership, geometry and statistics. Data alpha
replaces, rather than multiplies, the resolved coefficient. Repeated setters replace the
complete instruction; `AlphaEncoding::theme()` resets it. Declared Point/Line/Fill
sections follow existing guide content. Continuous alpha uses at most five explicit
domain examples, not an inferred inverse ramp. Context keys neutralize data-bound
alpha to 1; undeclared coefficients do not invent an explanation. Shared compatibility
requires complete recipes, not merely matching coefficients; Hidden does not skip binding validation.

```rust
{{#include ../../../../crates/lichtung-plot/examples/08_data_alpha.rs:example}}
```

LegendComposition::Combined keeps complete observed keys. Separate explains
group-style, joint, hue-color, literal and supplemental sections in order, then
continuous color and declared alpha, within one frame/placement owner. A dense
five-group/four-hue Interaction can explain 20 observed keys or 5+4 marginal keys;
sparse input need not make Separate smaller. Neither invents unobserved combinations.

Independent Interaction group-style/hue mappings can separate; same-field mappings
stay joint, and unsupported independent pairs fail before fonts. Shared uses Canvas
composition/chrome and source Plot mark geometry; PerPlot retains child choices.
Repeated identities must agree on labels/styles/complete keys, and explicit child
guide positions remain incompatible with Shared. Hidden skips explanatory semantics,
not scientific scales. Heatmap/Beeswarm and Matrix retain one native guide track.

```rust
{{#include ../../../../crates/lichtung-plot/examples/06_legend_sections.rs:example}}
```

### Reuse a complete theme

A complete Theme can be shared as a native declaration without resolving fonts
or rendering a figure:

```python
from lichtung_plot import Theme
from lichtung_plot.recipe import Recipe

paper = Theme.nature()
saved = paper.recipe("paper.toml")
same = saved.theme()
another = Recipe.read("paper.toml").theme()
```

Rust uses `theme.recipe(path)?` and `recipe::Recipe::read(path)?.theme()?`.
`get_recipe()` captures the same declaration without a file. Built-ins and
customized components, exact lengths, colors, alpha and ordered font selections
round-trip independently of the reader's construction context. For example:

```toml
recipe_version = "0.7.0"

[theme]
preset = "nature"

[theme.typography.root.title]
font_size = 18.5
color = { rgb = "#198264", alpha = 0.5 }
```
See [composition](#composition), [text](#text) and the
[appearance ownership specification](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/04_VISUAL_PROPERTY_OWNERSHIP.md).
