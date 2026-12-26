<a id="data"></a>
## Data and tables

[简体中文](../zh-CN/index.html#data)

lichtung-plot works with its own immutable typed values (`NumericValues`,
`CategoryValues`, `BooleanValues`) and explicit scientific input types; it
does not depend on a dataframe runtime. Binding copies the supplied data into a
snapshot, so changing your arrays or tables afterward does not alter an existing
plot. Convert or project external containers at the application boundary before
plotting.

### Values, missing entries and categories

Numeric values keep every original row position and store missingness
separately. A missing entry and NaN are different: each plot family decides
whether unavailable or non-finite values are displayed. `SourceRows` carries
original row IDs for diagnostics and output metadata; these IDs are not the
compacted array positions. Keep row positions, source IDs and raw category
labels distinct, and when filtering data, filter every associated channel
together.

Categories appear in first-observed order by default. An explicit order must
list every rendered category exactly once; an order derived from values needs
one unambiguous value per category. `Labels::humanized()` changes the display
text, `Labels::raw()` preserves the original spelling, and aliases override
display labels. None of these changes the underlying category key, and the
complete category set is checked so display names cannot become ambiguous.

For discrete `group` and `hue`, a null slot stays missing when you bind the
data. A tuple or interval used as a key must identify every component.
For example, `("site", 3)` and `("site", 3.0)` are distinct keys. A tuple
containing NaN cannot identify a group. If you want missing sites to form a
group, assign them a label such as `"Unknown site"` before binding.

### Read measurements from a table

A gauge records readings in millimetres, while the report shows centimetres.
With PyArrow 22.0.0, attach the unit to the field and select the field from the
table. The second run is missing its reading, so the third run stays at its
original position:

```python
import pyarrow as pa
import lichtung_plot as lp
from lichtung_plot.data import DataRole

field = pa.field("rise", pa.float64(), metadata={"org.lichtung.plot.unit": "v1:mm"})
schema = pa.schema([pa.field("run", pa.int32()), field])
readings = pa.Table.from_arrays([[1, 2, 3], [10., None, 25.]], schema=schema)
plot = lp.scatter(readings, x="run", y="rise").y_target_unit("cm")
y = plot.data(DataRole.Y).numeric()
assert y.unit.expression == "mm"
assert list(y.converted("cm")) == [1., None, 2.5]
plot.save_with("rise.svg", "svg")
```

The stored readings stay in millimetres (`y.unit.expression == "mm"`), while
`converted("cm")` converts them for display and keeps the missing entry in
place as `[1., None, 2.5]`. The saved plot shows the y axis in centimetres.

When saving Parquet, keep the Arrow schema: passing just `readings["rise"]`
loses the field metadata. For a custom unit, store the UTF-8 bytes of
`unit.to_arrow_metadata()` under the same field key
(`org.lichtung.plot.unit`) so the definitions travel with the field.

You can also pass a Pint or Astropy quantity as `y`, or select a Pint-Pandas
column. For FITS, ECSV or VOTable files, read the file with Astropy first and
pass the resulting `Table` or `QTable`. For example, a flux column in `mJy`
can be displayed with `.y_target_unit("W/m^2/Hz")`. In an Astropy table,
`ct` means a count; when declaring this unit yourself, use `count`, because
the scientific spelling `ct` means carat. Supported producer versions are
listed in the
[Python reference](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md#bind-measurements-and-arrow-columns).

### CSV and TSV columns in recipes

For a headerless file with time in the first column and depth in the last, keep
the first row as data and assign names when reading:

```toml
[bindings.data]
path = "readings.csv"
has_header = false
schema = [{ source = { index = 0 }, dtype = "u16" },
          { source = { index = -1 }, dtype = "f64" }]
null_values = [{ source = { index = -1 }, values = ["NA"] }]
column_units = [{ source = { index = -1 }, unit = "mm" }]
key_map = { time = { index = 0 }, depth = { index = -1 } }
```

Try the complete example with `lichtung-plot check` on
`crates/lichtung-plot-cli/examples/headerless/depth.toml`. Positions start at
zero, and `-1` selects the last column at the current width. Use positions when
headers repeat; with unique headers, `schema = { depth = "f64" }` and
`null_values = { depth = ["NA"] }` are shorthand. Entries in the same list can
mix `source = "0"` (the original header named `0`) and
`source = { index = 0 }` when they identify different columns. Within one
option list, each physical column can be declared at most once; a string list
such as `null_values = ["NA"]` applies to every column.

In Rust, pass `BindingSelector::index(-1)` to `BindingSource::schema` and
`field_null_values`, and use `BindingSelector::key("time")` alongside
positions. In Python,
`recipe.set_binding_source("data", path, has_header=False, schema={0: "u16", -1: "f64"}, null_values={-1: ["NA"]})`
accepts plain `str` and `int` keys; booleans are rejected. Supplying data in
memory bypasses the file's reading options, file units and key map.

### Place groups at measured doses

A dose of 4 mg is closer to 2 mg than to 10 mg. Set `native_scale=True`
to show the two gaps in a 1:3 ratio. The two measurements at 2 mg give
one mean of 2. An independent point at 7 mg sits halfway between 4 and 10 mg.

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues
from lichtung_plot.stats import SummaryField

dose = NumericValues.measured([2., 2., 4., 10.], "mg")
p = lp.bar(category=dose, samples=[1., 3., 5., 7.], native_scale=True)
p.add(lp.Layer(lp.Element.point(),
               x=NumericValues.measured([7.], "mg"), y=[6.]))
assert list(p.stat_result().values(SummaryField.ESTIMATE)) == [2., 5., 7.]
svg = p.render().encode("svg")
```

```rust
use lichtung_plot::{NumericValues, Plot};

let dose = NumericValues::new("dose", [2., 2., 4., 4., 10., 10.]);
let response = NumericValues::new("response", [1., 3., 4., 6., 5., 9.]);
let boxes = Plot::boxplot(dose, response).native_scale(true).x_unit("mg")?;
assert!(boxes.get_native_scale());
```

The default spacing is even. Use `p.native_scale(False)` to return to
it on a plot of grouped observations. Strings such as `"001"` always stay
categorical. To reverse measured positions use `x_reversed(True)` or
`y_reversed(True)` on the position axis.

Relative widths use the closest pair of distinct positions across facets.
On a log axis, equal ratios give equal spacing. Dates follow calendar days;
timestamps follow elapsed time, so two local times with different UTC offsets
can denote the same instant. Supply a typed time column to retain nanoseconds.

### Separate coincident observations

Two measurements have the same dose and response. Give each record a
stable ID so that its horizontal displacement stays the same when you
reorder the rows. Here the displacement is at most 0.25 dose units.
The second step moves the points three CSS pixels up.

```python
import lichtung_plot as lp
from lichtung_plot.plots import Position, PositionOffset

offset = Position.jitter(x=0.25, seed=7).then(
    Position.nudge(y=PositionOffset.px(-3))
)
plot = lp.scatter(x=[10., 10., 12.], y=[2., 2., 3.])
plot.source_rows([42, 17, 9]).position(offset)
frame = plot.render_for_picking()
plot.position(None)
```

```rust
use lichtung_plot::{
    data::SourceRows, plots::{Position, PositionOffset}, NumericValues, Plot,
};

let offset = Position::jitter().x(0.25).seed(7)
    .then(Position::nudge().y(PositionOffset::Px(-3.)));
let plot = Plot::scatter(
    NumericValues::new("dose", [10., 10., 12.]),
    NumericValues::new("response", [2., 2., 3.]),
)
.source_rows(SourceRows::new([42, 17, 9])?)
.position(offset);
let frame = plot.render_for_picking()?;
let centered = plot.position(None);
```

`get_position()` returns the declared steps. Jitter can still leave
points overlapping. Use `width=0.2` in Python or `.width(0.2)` in Rust
for a half-amplitude of one fifth of the closest spacing between doses.
On a time axis, use a duration for an elapsed shift. Point labels follow
the points. A hit reports the original measurement and source ID.

### Place groups side by side

At dose 10, the two treatment arms have the same response. Give them
separate positions along the dose axis. At dose 12 only arm A appears.
By default it keeps its left-hand slot; `compact=True` centers it at 12.

```python
import lichtung_plot as lp
from lichtung_plot.data import GroupDimension
from lichtung_plot.plots import Position

offset = Position.dodge(by=[GroupDimension.GROUP], compact=True)
plot = lp.scatter(x=[10., 10., 12.], y=[2., 2., 3.])
plot.group(["A", "B", "A"]).position(offset)
frame = plot.render_for_picking()
```

```rust
use lichtung_plot::{
    data::GroupDimension, plots::Position, CategoryValues, NumericValues, Plot,
};

let offset = Position::dodge().by([GroupDimension::Group])?.compact(true);
let plot = Plot::scatter(
    NumericValues::new("dose", [10., 10., 12.]),
    NumericValues::new("response", [2., 2., 3.]),
)
.group(CategoryValues::new("arm", ["A", "B", "A"])?)
.position(offset);
let frame = plot.render_for_picking()?;
```

The default **full** span is 0.8 times the smallest dose spacing. Here
the centers are 9.6 and 10.4. To give a span in response units instead,
use `Position.dodge(y=0.6)` or `Position::dodge().y(0.6)`. Bind hue
independently for color. Without `by`, each observed combination of
group and hue gets a slot. `jitter_dodge` adds reproducible jitter
within each slot; `jitter_fraction` sets its half-amplitude as a
fraction of the slot width (default 0.2).

### Separate overlapping observations without moving the other measurement

Four observations share both coordinates. A swarm step spreads them along
the dose axis after projection, keeping every response value and source ID
unchanged. `axis="y"` spreads vertically while preserving dose; in Rust
use `Position::swarm().axis(PositionAxis::Y)`.

```python
import lichtung_plot as lp
from lichtung_plot.plots import Position

plot = lp.scatter(x=[10., 10., 10., 10.], y=[2., 2., 2., 2.])
plot.source_rows([42, 17, 9, 31]).position(Position.swarm(axis="x"))
frame = plot.render_for_picking()
```

```rust
use lichtung_plot::{
    data::SourceRows, plots::Position, NumericValues, Plot,
};

let plot = Plot::scatter(
    NumericValues::new("dose", [10., 10., 10., 10.]),
    NumericValues::new("response", [2., 2., 2., 2.]),
)
.source_rows(SourceRows::new([42, 17, 9, 31])?)
.position(Position::swarm());
let frame = plot.render_for_picking()?;
```

Points use their actual projected glyph radius and stroke, including
per-observation size, shape, outline and path-effect overrides. Automatic
sizing projects every swarm stop through the configured window and axes
(including log, reversed and transposed axes), accounts for the mapped size
channel and ignores observations outside that stop's panel. Coincident
centers with collision radius 3 CSS px end at least 6 CSS px apart. Initially
isolated points stay fixed; colliding groups translate as a whole when needed,
arrange around fixed points and spread inward at a fixed panel edge when the
full glyph span fits. Each swarm stop uses its own projected anchor, including
earlier displacements, to decide window participation. Labels, manual
placement offsets and picking follow the same placement while hits report
the original measurement, ID and group. If a fixed panel cannot fit the
packed span, rendering reports that panel and its required space; widen the
plot or choose another position policy instead of losing observations.

For a displacement that depends on other observations, use
`Position.function`. Each call sees the retained marks of one panel in
input order. This example separates two readings with the same coordinates
by 12 CSS px, using stable IDs so sorting the rows keeps each side fixed.

```python
import lichtung_plot as lp
from lichtung_plot.plots import Position

def split_pair(context):
    return [(-6 if item.source_rows[0] % 2 == 0 else 6, 0) for item in context.items]

plot = lp.scatter(x=[1, 1], y=[2, 2]).source_rows([42, 17])
plot.position(Position.function(split_pair, space="css_px"))
frame = plot.render_for_picking()
```

```rust
use lichtung_plot::{
    data::SourceRows, plots::{Position, PositionSpace}, NumericValues, Plot,
};

let split = Position::function(PositionSpace::CssPx, |ctx| {
    Ok(ctx.items().iter().map(|item| {
        let dx = if item.source_rows()[0] % 2 == 0 { -6. } else { 6. };
        (dx, 0.)
    }).collect::<Vec<_>>())
});
let plot = Plot::scatter(
    NumericValues::new("dose", [1., 1.]),
    NumericValues::new("response", [2., 2.]),
)
.source_rows(SourceRows::new([42, 17])?)
.position(split);
let frame = plot.render_for_picking()?;
```

Without explicit IDs, use `slot`; `source_rows` is empty. Each item
provides its `original` coordinates, `group_key` and current `anchor`.
For `space="data"` (`PositionSpace::Data`), numeric offsets use the
original units and affect axis training. A time anchor reports elapsed
nanoseconds from the exact original value. Use `item.shift` with a
duration offset to move it. For `css_px`, anchors are measured right and
down from the panel's upper left; `ink_radius` includes the stroke.
The callback must return one finite pair per item in order, or one typed
`shift` per item in any order. Use the views only inside the callback.
Layout can request several projections; encoding the same output again
keeps the displayed positions. Full recipes cannot store a function.

### Samples, estimates and supplied geometry

- `BarInput::samples` displays each cell's arithmetic mean with a deterministic
  95% percentile bootstrap interval by default (1,000 resamples, seed 0). Use
  `ErrorBar::confidence_interval()` to choose the confidence level and either a
  Student-t interval or a deterministic bootstrap with an explicit seed and
  resample count.
- A sample bar can show the median and the full observed range. In Python,
  `from statistics import median`, then
  `bar(category=["A"]*3, samples=[1., 7., 4.], statistic=median, error_bar=lambda g: (min(g), max(g)))`
  gives a center of 4 and absolute endpoints 1 and 7. In Rust use
  `Summary::Median` with
  `ErrorBar::function(|g| Ok(Some((quantile(g.values(), 0.)?, quantile(g.values(), 1.)?))))`,
  importing `quantile` from `lichtung_plot::stats::distribution`. Use
  `Summary::function` for a custom center. Return `None` (`Ok(None)` in
  Rust) to omit the interval for a cell. Equal endpoints give zero width.
- Each callback sees the cell's observations in input order. Python's
  `SampleView` is a numeric sequence with `values`, `slots`, optional `row_ids`
  and `sampling_units`, `category`, `series`, and the input `unit`. Read the
  original facet keys with `dimension(GroupDimension.FACET_ROW)` for row facets
  or `dimension(GroupDimension.FACET_COLUMN)` for column and wrapped facets;
  absent roles return `None`. The interval function also sees `estimate`. Copy
  any values you need during the call. Bootstrap repeats the estimator on each
  draw with the corresponding rows, including repetitions. A callback can change
  the quantity being measured: declare its output unit with `y_unit` (`x_unit`
  on horizontal bars). Raw-sample bars can replace `statistic` and `error_bar`
  independently after construction; `get_statistic()` and `get_error_bar()`
  read the policies, including callables, without evaluating them. Supplied
  estimates and intervals reject those sample-only setters and report both as
  `None`. A portable recipe stores built-in policies only; `Summary::function`
  and `ErrorBar::function` callbacks must be replaced by supplied computed
  estimates and endpoints before saving.
- To represent three observations of 1 and one of 5, use
  `bar(category=["A","A"], samples=[1.,5.], weights=[3,1], weight_kind="frequency", error_bar="hidden")`.
  The mean is 2. `SummaryField.N` counts two input rows and
  `SummaryField.WEIGHT_SUM` reports four observations. In Rust, pass
  `IntegerValues::new("n", [3.into(), 1.into()])?` and `WeightKind::Frequency`
  to `.weights(...)`. The ndarray and Polars adapters also accept a column
  index or name. Use an integer column for frequencies.
- For relative mass, use `.weights([0.75, 0.25])`. A weighted median or
  quantile selects the first value that reaches the requested cumulative
  mass. SD, mean SE and Student-t intervals require actual counts when
  weighted. For large frequencies, choose an analytic interval or hide it:
  the bootstrap limits the expanded population to one million observations
  and the population times resamples to 100 million. Use `.weights(None)`
  in Python or `.clear_weights()?` in Rust to remove the binding.
  A callback receives the original observations, `weights` and `weight_kind`.
  During frequency bootstrap, each sampled occurrence has weight one.
- `BarInput::estimates` accepts one estimate per cell. With
  `estimates_with_error_bars`, the supplied `Bounds` must enclose the
  estimate, inclusively.
- Use `BarInput::estimates_with_intervals(mean, lower, upper)` for an interval
  that is independent of the estimate and need not contain it. For the five
  observations `[0, 1, 2, 3, 94]`, the mean is 20 while the central 50%
  interval is `[1, 3]`, which lies entirely below the mean. In Python,
  `bar(category=["A"], estimate=[20.], interval=([1.], [3.]))` supplies all
  three values explicitly; the plot draws the estimate at 20 and the interval
  from 1 to 3 without changing either. Interval endpoints inherit the estimate's
  unit unless they declare their own compatible unit.
- Keep every estimate and show alternating intervals with
  `.interval_selection(every=2, start=1)` in Python or
  `.interval_selection(IntervalSelection::every(2)?.start(1))` in Rust
  (`elements::IntervalSelection`). This draws arms at slots 1, 3, 5, …
  in the original order. With supplied bounds, `mask="show"` selects true
  entries in a Boolean column and `source_rows=[42]` selects record ID 42.
  In the Rust adapters use `.interval_selection_mask(...)?` with a column
  selector or Boolean vector.
- Sample bars count summary cells in first-seen order. Use
  `.interval_selection(cells=[("North", "A", "treated")])` to select one
  facet, category and series by their original keys. Omit dimensions you
  have not bound. For a stride within each series, add `by="series"`.
  `center=(1., 2.)` tests the estimate and `intersects=(1., 2.)` tests
  the interval, in the input unit. All bounds still contribute to automatic
  limits unless you specify `domain="drawn"`. Read the rule with
  `get_interval_selection()` and restore all arms with
  `.interval_selection(None)` or Rust `.clear_interval_selection()`.
- Directed bars distinguish relative heights from absolute endpoints.
  `BarInput::heights` draws from the resolved baseline to `baseline + height`
  (negative heights are allowed); `BarInput::spans(start, end)` draws directly
  between ordered endpoints and accepts no baseline. On temporal value axes
  heights are exact durations and spans use matching temporal values; a missing
  time baseline is an error, never Unix epoch. Python uses
  `bar(df, category="x", height="h", baseline="b", native_scale=True)`,
  `bar(df, category="x", start="s", end="e")`, and
  `bar(df, categories="cat", series_keys=keys, heights=matrix, baseline=b)`;
  `estimates=matrix` supplies absolute matrix endpoints. Supplied
  `estimates`/`samples` still draw from the baseline to the absolute value.
- For matrix bars, supply errors in `[category, series]` order. Rust accepts
  `.matrix_offsets(minus, plus)?` for distances or `.matrix_bounds(lower, upper)?`
  for absolute limits. Pass a pair of `NdArray` values to the core, two `ArrayView2`
  views to the ndarray adapter, or ordered column selectors such as
  `.matrix_offsets(["a_minus", "b_minus"], ["a_plus", "b_plus"])?` to Polars.
- Width, baseline, gap and alignment are independent declarations:
  `.bar_width(MarkWidth::slot/data/duration/px(...))`,
  `.baseline(Baseline::constant(...)/values(...))`,
  `.spacing(BarSpacing::gap_fraction/data/duration/px(...))` and
  `.bar_align(BarAlign::{Center,Start,End})`. In Python, pass a `MarkWidth`
  to `.bar_width(...)` or choose one of `slot`, `data`, `duration` and `px`,
  for example `.bar_width(px=12)`. For `.spacing(...)`, pass a spacing rule
  or choose one of `gap`, `data`, `duration` and `px`, for example `.spacing(gap=0.2)`.
  Set `.baseline(...)` and `.bar_align("center")` separately. Alignment also
  accepts `"start"` and `"end"`. Scalars broadcast; per-cell vectors
  may repeat a consistent value but conflicting source values in one cell are
  errors, and `CellValues.keyed` supplies an entity table by original
  facet/position/series keys. `get_bar_width()`, `get_baseline()`,
  `get_spacing()` and `get_bar_align()` read declarations without preparing;
  `clear_bar_width()` and `clear_baseline()` restore family defaults. Marks,
  error arms/caps, attached significance, supplemental points, picking and
  recipe readback share the same prepared entity centers and endpoints.
  Recipes capture `bar_width`, `baseline`, `bar_align` and `bar_spacing`;
  style recipes transfer only scalar width/spacing and alignment.
- For grouped bars, `.position(Position::dodge().x(4.0))` fixes the full
  group span at four source units on a native numeric x axis. In Python use
  `.position(Position.dodge(x=4.0))`; use `y` on a horizontal bar. With two
  series at 10 and `.spacing(gap=0.25)`, the centers are 9 and 11 and the
  bodies are 1.5 units wide. Use a slot fraction for ordinal keys, a duration
  for temporal differences, or `PositionOffset.px(40)` for a fixed screen span.
  Absent series keep their slots. `compact=True` closes those slots at each
  anchor, whereas `.spacing("compact")` removes padding inside each slot.
  `.position("identity")` puts all series at the same anchor in Python;
  `.position(None)` restores the default. `get_position()` reads the declaration.
- `HistogramInput` and `RaincloudInput` choose raw samples or supplied geometry
  at construction. `HistogramGeometry::bins(lower, upper, height, stat)` keeps
  the supplied bin heights; optional `.kde(...)` and `.rug(...)` supply their
  own aligned columns, and any omitted component is not computed. A raincloud
  aligns its summary, density and point components independently: raw category
  and hue keys match across those components, summary order controls the
  displayed group order, and point transparency follows the original point rows.
- A sample histogram can keep its own bins and rug while adding a kernel density
  computed elsewhere through
  `HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y })`, using
  aligned `NumericValues` columns. `HistogramStat::Density` selects which
  statistic is displayed.
- `Plot::kde_overlay(KdeOverlay::MatchArea)` scales a sample KDE or supplied
  density curve to the displayed histogram area (or the highest cumulative
  value) so count, probability, percent and frequency axes can share one
  axis. `KdeOverlay::ExpectedBinMass` integrates the KDE over each bin and
  multiplies by the population, drawing one derived node per bin center in
  the displayed statistic. Supplied KDE values are used as supplied and are
  never re-estimated. An implicit sample overlay fits its internal KDE
  without adding a rug; the legacy density composite keeps its rug. Read the
  requested rule with `get_kde_overlay()`, the actual match-area multiplier
  and raw density with `HistogramResult::kde_scale()` and `kde_raw()`.
  Supplied piecewise-linear integrals, expected-bin scaling and match-area
  products remain exact until the final displayed value; the displayed
  match-area density combines original density, exact multiplier and display
  position Jacobian before rounding, while `kde_raw` independently rounds raw
  natural-unit columns and rejects nonzero conversions that underflow.
- `Plot::element(HistogramElement::Bars | Step | FrequencyPolygon)` and
  `get_element()` switch bin geometry between filled bars (default), a
  shared-edge step outline without redundant drops to zero, and a frequency
  polygon through real bin centers without fabricating outer observations.
  Disconnected dodged subslots, single bins, and zero-denominator `fill` gaps
  never connect across another group's slot. Switching `element` preserves
  statistics, membership, `ElementRole::Bin` keys, alpha, manual edits,
  picking, and both full and style recipes.
- A bin width is a physical quantity. When samples are measured in millimetres,
  `HistogramBins::Width(10.)` sets a 10 mm width; displaying the axis in
  centimetres shows 1 cm-wide bins. A recipe retains that width when the sample
  column is replaced with readings stored in centimetres, and `data` reports
  the replacement readings in centimetres.

With an active KDE overlay, `HistogramResult::geometry()` is display readback:
its bins hold displayed heights and its KDE column holds the scaled or derived
overlay curve, not raw density. Supplying that geometry directly to another
histogram is rejected instead of treating the curve as raw density or scaling
it twice. To apply an overlay again, rebuild fresh geometry from the bins and
`kde_raw()`, copying any explicit dimensions, decade widths or rug you need:

```rust
let bins = result.geometry().get_bins();
let (x, raw_density) = result.kde_raw().unwrap();
let raw = lichtung_plot::plots::HistogramGeometry::bins(
    bins.bin_lower().clone(),
    bins.bin_upper().clone(),
    bins.bin_height().clone(),
    bins.bin_stat(),
)
.kde(x.clone(), raw_density.clone());
```

The renderer computes documented display statistics but does not choose
hypothesis tests. Supply adjusted p-values as `Significance` display data. The
complete example below builds explicit pairwise comparisons without performing
an inferential test; the three groups and the two p-values are all supplied by
the caller:

```rust
{{#include ../../../../crates/lichtung-plot/examples/03_inject_stats.rs:example}}
```

`Significance::between` infers `Pairwise` placement; attached annotations use
a different typed placement. Each plot family determines which placements it
accepts. See [plot families](#families) and [text and annotations](#text).
Data-dependent alignment, domain and annotation errors are reported before font
work when possible.

### Share a custom statistic between elements

These four readings in millimetres form two pairs. Each mean belongs to
two original records. A single layer computes the means once and uses the
same values for both the line and the points.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import Stat, StatField

position = StatField.numeric("position")
height = StatField.numeric("height", unit="mm")

def pair_means(group):
    a, b, c, d = group.values(DataRole.Y)
    return group.result(
        {position: [1, 2], height: [(a + b) / 2, (c + d) / 2]},
        members=[group.take([0, 1]), group.take([2, 3])],
    )

stat = Stat.function([position, height], pair_means)
coords = dict(x=after_stat(position), y=after_stat(height))
layer = Layer(
    [Element.line(**coords), Element.point(**coords)],
    stat=stat, y=[2, 4, 5, 9], source_rows=[10, 34, 52, 60],
)
page = Drawing(axes=("x", "y")).add(layer).render_with_results()
result = page.results[0].value
assert list(result.values(height)) == [3, 7]
assert [m.row_id for m in result.members(height)[0].entries[0].members] == [10, 34]
```

With both `group` and `hue`, `group.key.keys` holds the original group
then the hue, in the same order as for a histogram or density curve.
Binding both roles to the same field gives one key.

Reuse each `StatField` declaration wherever you select that column. A new
field with the same name has its own identity. `group.take` uses positions
within the current group; use `group.take([])` for a known empty set and
`None` for unknown membership. Reading `stat.outputs()` or exporting the
frozen `page.output` does not run the function. For a custom function,
`Stat.compute(layer)` returns a tuple with one `StatResult` per observed
group. `layer.stat_result()` returns a single result for a single group or
a whole-panel operation such as ranking. For a per-group operation with
several groups, select an original key with
`layer.stat_result(group=...)` in Python or
`layer.stat_result_group(&GroupKey)` in Rust. The `group` argument accepts a
`GroupKey`, one non-tuple original key, or a tuple of group-and-hue keys. Pass
`GroupKey.single((g, h))` to select one tuple-valued original key; a bare tuple
(or `GroupKey.tuple((g, h))`) is the distinct ordered group-and-hue combination.
Both adapter `LayerAdapter` values forward these result methods. Ambiguous,
unknown and empty selections fail without calling the function. Functions live
in the current process and cannot be saved in a portable recipe.

### Plot a signal relative to its peak

Subtract a background of 2 from each mean, then divide the excess by
the largest excess in the group. The two plotted heights are 0.5 and 1.
The result table keeps both original means.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import MappingExpression as Expr, after_stat
from lichtung_plot.stats import Stat, SummaryField as F

signal = after_stat(F.ESTIMATE)
excess = Expr.binary("subtract", signal, Expr.literal(2.0))
height = excess.normalize_max("group")
point = Element.point(y=height)
layer = Layer([Element.line(y=height), point], stat=Stat.summary(),
              x=[0, 0, 1, 1], y=[3, 5, 7, 5])
plot = Drawing(axes=("x", "y")).add(layer)
run = plot.render_with_results()
assert list(run.results[0].value.values(F.ESTIMATE)) == [4, 6]
assert point.get_mappings()[0].expression == height
```

Choose `"panel"` for one maximum across the groups in each panel, or
`"plot"` to share it across facets of the plot. Use `by=[...]` with
`GroupDimension` values or original field names for another grouping.
The maximum must be defined and nonzero. The ratio has unit `1`.

`binary` accepts `add`, `subtract`, `multiply` and `divide`. All fields on
a mark must share a result domain. A literal repeats on that domain.
For a measured signal, supply a `Quantity` in a compatible unit for the
background. Subtracting two instants yields a duration. Integer sums,
differences and products retain exact values until conversion to a
coordinate. Inspect the operands with `get_binary()` or
`get_normalize_max()` and reuse `mapping.expression` on another mark.
A full recipe stores the expressions and recomputes the peak on new data.

Rust and both adapters use `elements::MappingExpression` and `MappingOp`.
For example, `MappingExpression::binary(MappingOp::Subtract, signal,
MappingExpression::literal(2.0))?.normalize_max(DistributionScope::Group)?`
computes the same relative heights.

### Apply a function to result rows

For dimensionless readings, plot the logarithm of one plus the mean.
The function receives the sum and the exact observation count in the
order listed. The table keeps the original sums.

```python
from math import log1p
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.elements import MappingExpression as Expr, after_stat
from lichtung_plot.stats import Stat, SummaryField as F

def log_mean(row):
    total, n = row
    return log1p(total / n)

height = Expr.function(inputs=[after_stat(F.ESTIMATE), after_stat(F.N)],
                       output=DataRole.Y, function=log_mean)
layer = Layer(Element.line(y=height), x=[1, 1, 2], y=[2, 4, 7],
              stat=Stat.summary("sum"))
run = Drawing(axes=("x", "y")).add(layer).render_with_results()
assert list(run.results[0].value.values(F.ESTIMATE)) == [6, 7]
assert height.get_function()[2] is log_mean
```

The callback receives a tuple for each row with all inputs present.
A missing operand leaves a gap. For a categorical coordinate, return a
key. Integers and tuples keep their identity as categories.
Measured numbers arrive as `Quantity`
values in the units of the statistical table. Return a compatible
quantity for a measured coordinate. Display conversion comes later.

Rust uses `MappingExpression::function(inputs, DataRole::Y, f)?` with
`f: Fn(&[MappingValue]) -> Result<MappingValue>`. `get_function()` exposes
the original inputs, target and callback. A function stays in the current
process. You can export the frozen figure, but a full recipe cannot store
the callback.

### Map element paints after statistics

An element can map a statistical output to a paint color and derive its complete
fill material from the same resolved base stroke. The line color maps the
summary hue through the layer's categorical color scale; the fill copies the
resolved stroke paint and applies its own alpha coefficient without flattening
gradients or textures.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import AestheticProperty, after_scale, after_stat
from lichtung_plot.stats import Stat, SummaryField as S

band = (
    Element.ribbon(
        x=after_stat(S.X),
        lower=after_stat(S.LOWER),
        upper=after_stat(S.UPPER),
        line_color=after_stat(S.HUE),
        fill=after_scale(AestheticProperty.STROKE_PAINT).with_alpha(0.4),
    )
)
layer = Layer(
    [band],
    x=[1, 1, 2, 2, 1, 1, 2, 2],
    y=[1, 2, 3, 30, 4, 6, 8, 10],
    hue=["a", "a", "a", "a", "b", "b", "b", "b"],
    stat=Stat.summary("mean", interval="sd"),
)
Drawing(axes=("x", "y")).add(layer).render()
```

In Python, `Element.get_mappings()` returns a tuple of `ElementMapping` objects.
Each `.expression` is an immutable `MappingExpression`. The `.target` is a
`DataRole` for coordinates or an `AestheticProperty` for visual properties.
Rust represents these targets as `MappingTarget::Data(DataRole)` and
`MappingTarget::Property(AestheticProperty)`. On a mark read from its layer,
`inherited` identifies default coordinates,
connection keys, size, width and color mappings used by that mark. For
example, a point with `Stat.count_points()` inherits an area mapping from
`CountPointsField.WEIGHT_SUM`. Selecting the same field explicitly sets
`inherited` to false. A bound start refers to its original column. After
replacing that column, bind the new source explicitly before reusing the
expression. For portable recipes, bind a start vector to a layer role and
select that role in `stage`. Use a plain string for a unique input name.
For a table, `col[7]` and `col["7"]` select different keys.

`after_scale(AestheticProperty)` reads the element's resolved
baseline attribute, including fixed and theme values and explicit member
overrides; a disabled or absent material fails instead of creating a solid
substitute. `mix(other, fraction)` interpolates usable solid colors, and
`stage(start=..., after_stat=..., after_scale=...)` records stage-specific
branches such as a source category, a `SummaryField` or `IntervalField`, and a
derived paint material; every declared branch is resolved at its own stage,
start inputs must match the layer's original aligned bindings, and paint color
scales train once from each mapping's complete actual domain across statistical
groups using exact raw keys. `NormalizeMax` and `Function` subexpressions in the
`after_stat` branch share the same partition, callback and recipe rules as
coordinate mappings. An explicitly selected Group or Hue paint prepares its own
legend from the mapping's original keys, colors, material and effective alpha;
continuous paint domains use the native continuous legend path. Full recipes
preserve the expression tree and its field/property families.

### Summarize repeated measurements

At day 1 the readings 0 and 8 have median 4. Their central 50% interval
runs from 2 to 6, and their full range runs from 0 to 8. The line reads
one estimate per day. The bands read a separate table with one row per
day and probability level.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import DisplayInterval, IntervalField as I, Stat, SummaryField as S

band = Element.ribbon(x=after_stat(I.X), lower=after_stat(I.LOWER),
                      upper=after_stat(I.UPPER))
trend = Element.line(x=after_stat(S.X), y=after_stat(S.ESTIMATE))
levels = DisplayInterval.levels([0.5, 1.0], method="quantile")
layer = Layer([band, trend], x=[1, 1, 2, 2], y=[0, 8, 3, 7],
              stat=Stat.summary("median", interval=levels))
run = Drawing(axes=("x", "y")).add(layer).render_with_results()
result = run.results[0].value
assert list(result.values(S.ESTIMATE)) == [4, 5]
assert list(result.values(S.N)) == [2, 2]
assert list(result.values(I.LOWER)) == [2, 4, 0, 3]
```

By default `Stat.summary()` computes means without intervals. Use
`interval="sd"` for one sample standard deviation on either side of the
estimate, or `DisplayInterval.percentile(10, 90)` for the 10th and 90th
percentiles. These single intervals use `S.LOWER` and `S.UPPER`. Weighted
percentile endpoints share the 0–100 lookup of `Stat.percentiles(at=...)`,
targeting the exact declared endpoint divided by 100; unweighted endpoints
retain type-7 binary64 interpolation. A custom interval receives the original
observations and `g.estimate`; return absolute endpoints or `None` to leave
a gap.

`DisplayInterval.levels` accepts distinct probabilities in `(0, 1]`.
Quantiles use linear interpolation for ordinary samples and the empirical
inverse CDF for weighted samples. With `method="hdi"`, each band spans the
shortest closed interval containing at least the requested mass. Equal
widths favor the lower interval. These intervals can overlap without nesting.
Read `result.interval_method` and `result.intervals_nested` to check how the
bounds were computed and whether they nest. Use `result.members(I.LOWER)`
to trace each endpoint to its observations.


### Show observed ranges with a range strip

A range strip gives each category one track: a line from the smallest to the
largest observation, a diamond at the selected center (median by default) and
one fixed 6 CSS px tick per observation. Set `show_rows=False` to hide the
individual observations, or change `tick_px` for another fixed width.

```python
import math
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

import pandas as pd
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import Path2D, after_stat
from lichtung_plot.guides import LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.recipe import Recipe
from lichtung_plot.stats import DisplayInterval, Stat, SummaryField as S
from lichtung_plot.style import PointShape, Stroke

class RangeStrip:
    def __init__(self, *, center="median", show_rows=True, tick_px=6.0, key=True):
        if not math.isfinite(tick_px) or tick_px <= 0:
            raise ValueError("tick_px must be positive and finite")
        self.center, self.show_rows, self.tick_px, self.key = (
            center, show_rows, tick_px, key
        )
        self.range_color, self.center_color = "#203F5B", "#C44E52"
        self.range_pen = Stroke(self.range_color, 1.5)
        self.center_pen = Stroke(self.center_color, 1.0)
        self.tick_shape = PointShape.path(Path2D([(-1.0, 0.0), (1.0, 0.0)]))
        self.tick_pen = Stroke(self.range_color, 1.0, cap="butt")
        self.diamond = PointShape.diamond()

    def _tick(self, *, x=None, y=None):
        mark = Element.point() if x is None else Element.point(x=x, y=y)
        return (mark.point_shape(self.tick_shape)
                    .point_radius(self.tick_px / 2.0)
                    .fill(False)
                    .point_outline(self.tick_pen))

    def raw_layer(self, data=None, *, group, value, source_rows=None):
        return Layer([self._tick()], data=data, x=group, y=value,
                     source_rows=source_rows)

    def center_name(self):
        return {"median": "Median", "mean": "Mean", "sum": "Sum"}.get(
            self.center, "Center")

    def legend_group(self, *, observations, range_label, center_label):
        entries = [
            LegendEntry(range_label, LegendSymbol.line(
                color=self.range_color, width=1.5)),
            LegendEntry(center_label, LegendSymbol.point(
                color=self.center_color, shape=self.diamond, radius=3)),
        ]
        if observations:
            entries.append(LegendEntry("Single observation", LegendSymbol.line(
                color=self.range_color, width=1.0)))
        return LegendGroup.entries(entries)

    def plot(self, data=None, *, group, value, source_rows=None, unit=None):
        raw = self.raw_layer(data, group=group, value=value,
                             source_rows=source_rows)
        gx = after_stat(S.X)
        span = Element.segment(
            x0=gx, y0=after_stat(S.LOWER), x1=gx, y1=after_stat(S.UPPER)
        ).stroke(self.range_pen)
        middle = (Element.point(x=gx, y=after_stat(S.ESTIMATE))
                  .point_shape(self.diamond)
                  .fill(self.center_color)
                  .point_outline(self.center_pen))
        summary = raw.copy().set_elements([span, middle]).stat(
            Stat.summary(self.center,
                         interval=DisplayInterval.percentile(0, 100)))
        drawing = Drawing(axes=("x", "y"))
        if unit is not None:
            drawing.y_unit(unit)
        if self.show_rows:
            drawing.add(raw, name="observations")
        drawing.add(summary, name="ranges")
        if self.key:
            drawing.component(self.legend_group(
                observations=self.show_rows,
                range_label="Observed range",
                center_label=self.center_name()), side="right")
        return drawing

    def supplied(self, summary, *, group, lower, estimate, upper,
                 unit=None, observations=None):
        span = Element.segment().stroke(self.range_pen)
        middle = (Element.point()
                  .point_shape(self.diamond)
                  .fill(self.center_color)
                  .point_outline(self.center_pen))
        layer = Layer(
            [span, middle], data=summary, x=group, y=estimate,
            x0=group, y0=lower, x1=group, y1=upper,
        )
        show_observations = self.show_rows and observations is not None
        drawing = Drawing(axes=("x", "y"))
        if unit is not None:
            drawing.y_unit(unit)
        if show_observations:
            drawing.add(observations, name="observations")
        drawing.add(layer, name="ranges")
        if self.key:
            drawing.component(self.legend_group(
                observations=show_observations,
                range_label="Supplied range",
                center_label="Center"), side="right")
        return drawing

a = pd.DataFrame({"sex": ["male", "female", "female"],
                  "bill_length_mm": [39.1, 39.5, 40.3],
                  "original_row": [1, 2, 3]})
b = pd.DataFrame({"sex": ["female", "male", "female", "male"],
                  "bill_length_mm": [36.7, 39.3, 38.9, 39.2],
                  "original_row": [5, 6, 7, 8]})
strip = RangeStrip()
plot_a = strip.plot(a, group="sex", value="bill_length_mm",
                    source_rows="original_row", unit="mm")

result = plot_a.render_with_results().results[0].value
assert list(result.values(S.LOWER)) == [39.1, 39.5]
assert list(result.values(S.ESTIMATE)) == [39.1, 39.9]
assert list(result.values(S.UPPER)) == [39.1, 40.3]

asymmetric = pd.DataFrame({"sex": ["one"] * 3,
                           "bill_length_mm": [1.0, 2.0, 100.0],
                           "original_row": [11, 12, 13]})
samples = asymmetric["bill_length_mm"].tolist()
result = strip.plot(asymmetric, group="sex", value="bill_length_mm",
                    source_rows="original_row").render_with_results().results[0].value
assert list(result.values(S.ESTIMATE)) == [median(samples)] == [2.0]
assert list(result.values(S.LOWER)) == [1.0]
assert list(result.values(S.UPPER)) == [100.0]

given = pd.DataFrame({"sex": ["male", "female"], "lo": [39.1, 39.5],
                      "mid": [39.1, 39.9], "hi": [39.1, 40.3]})
supplied = strip.supplied(given, group="sex", lower="lo", estimate="mid",
                          upper="hi", unit="mm")
assert not supplied.render_with_results().results

with TemporaryDirectory() as temp:
    path = Path(temp) / "strip.toml"
    plot_a.get_recipe().write(path)
    recipe = Recipe.read(path)
    rebuilt = recipe.build({"layer_0_data": b, "layer_1_data": b})
    result = rebuilt.render_with_results().results[0].value
    assert list(result.values(S.ESTIMATE)) == [37.8, 39.25]
```

The range line and ticks are blue; the center diamond is red. The range line
and diamond read the same `Stat.summary` result, so endpoints, center and
members come from one preparation; original row IDs stay on the observations.
A single observation gives equal lower, center and upper values. The
`supplied` method accepts one summary row per category with explicit lower,
center and upper values: its legend labels the range as supplied, calls the
center "Center" because it need not be a median, and includes the
"Single observation" key only when observations are actually drawn. With
`show_rows=False`, passing an observations layer draws nothing from it.

Recipes retain the two input bindings `layer_0_data` and `layer_1_data`, so
replacing both tables rebuilds the samples, summary and members for new data.
In Rust, use
`Element::segment(after_stat(SummaryField::X), after_stat(SummaryField::Lower),
after_stat(SummaryField::X), after_stat(SummaryField::Upper))` for mapped
ranges, `Element::segment_xy` for explicit coordinates,
`Element::segments` for inline arrays, and `Element::segment_template()`
with `Layer::endpoints` for supplied ranges.

### Exact frequencies and sampling units on a layer

With `weight_kind="frequency"`, each weight gives the exact number of times
the measurement occurred. The two counts here differ by one. The weighted
median is 8 because the larger observation occurs more often.

```python
from lichtung_plot import Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.stats import Stat, SummaryField as F

layer = Layer(Element.point(), stat=Stat.summary("median"),
              x=[1., 1.], y=[0., 8.], weights=[2**53, 2**53 + 1],
              weight_kind="frequency")
result = layer.stat_result()
assert list(result.values(F.ESTIMATE)) == [8.]
assert list(result.values(F.WEIGHT_SUM)) == [2**54 + 1]
assert list(layer.integer(DataRole.WEIGHTS)) == [2**53, 2**53 + 1]
```

`Layer` and `Drawing.add` default to numeric case weights, including when
all entries are integers. For a cluster bootstrap, pass the original
participant or site keys in `sampling_units=`. A custom `Stat.function`
reads either weight representation with `group.values(DataRole.WEIGHTS)`
and the cluster keys with `group.values(DataRole.SAMPLING_UNITS)`.
Full recipes for built-in summaries keep both bindings when replacing data.

In Rust, pass `IntegerValues` to `Layer::weights` for frequencies or
`NumericValues` for case weights. Use `Layer::sampling_units` for cluster
keys. The ndarray and Polars adapters use `frequency_weights`, `weights`
and `sampling_units`, respectively. Binning and density accept numeric weights
only; binning, density, point reductions and percentiles reject cluster keys.

### Percentiles within observed groups

`Stat::percentiles([0., 25., 50., 75., 100.])?` in Rust or
`Stat.percentiles(at=[0, 25, 50, 75, 100])` in Python requests finite,
unique percentiles in `[0, 100]` in declaration order. Use
`Stat::percentiles_count(5)?` / `Stat.percentiles(count=5)` for
`count >= 2` equally spaced percentiles including 0 and 100. `at` and
`count` are mutually exclusive, and `get_at()` / `get_count()` read back
which declaration was used. The Rust constructors return a `Result`; invalid
requests fail before any observations are evaluated.

The reduction uses each actual panel facet, `group`, and `hue`; `x` is
not required. The declaration fixes the actual lookup, never a read-back 0–100
output field. Bound numeric case weights or exact frequency weights use the
empirical inverse CDF of the exact cumulative mass: `at` targets the exact
ratio of the declared binary64 percentile to exact 100, and `count` targets
`index/(count-1)`. Unweighted explicit `at` retains type-7 binary64
interpolation on the declared value divided by 100. Unweighted `count` takes
the exact integer type-7 rank `(n-1)*index/(count-1)`: a zero remainder
returns that order statistic, and a nonzero remainder interpolates the adjacent
order statistics through the numeric kernel with the exact remainder ratio,
without generating a rounded 0–100 intermediate. Each group is sorted once for
all requested percentiles. Missing or non-finite observations and weights are
errors. Weights must be dimensionless, finite, nonnegative and have positive total mass in each
actual group. Zero-weight observations remain members, and percentiles reject
`sampling_units` and `compare_key`. The output fields are
`PercentileField::{Percentile, Y, Group, Hue}`: `Percentile` is the
requested 0–100 value, `Y` inherits the response unit, and `Group` /
`Hue` are present when those roles are bound. Result rows are keyed by the
requested percentile, and every derived row retains the actual response and
weight members without creating new observation IDs.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import PercentileField as P, Stat

point = Element.point(x=after_stat(P.PERCENTILE), y=after_stat(P.Y))
line = Element.line(x=after_stat(P.PERCENTILE), y=after_stat(P.Y))
layer = Layer(
    [point, line], y=[0., 8.],
    stat=Stat.percentiles(count=5),
)
run = Drawing(axes=("x", "y")).add(layer).render_with_results()
result = run.results[0].value
assert list(result.values(P.PERCENTILE)) == [0., 25., 50., 75., 100.]
assert list(result.values(P.Y)) == [0., 2., 4., 6., 8.]
```

### Rank groups at each observation time

A and B tie for first in round 1. They occupy places 1 and 2, so their
average rank is 1.5. The line and points use the same table. Reversing
the vertical axis puts first place at the top.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import RankField as F, Stat

path = Element.line(x=after_stat(F.X), y=after_stat(F.RANK),
                    group=after_stat(F.GROUP))
layer = Layer([path, Element.point()], stat=Stat.rank(ties="average"),
              x=[1, 1, 1, 2, 2, 2], y=[10, 10, 8, 11, 8, 9],
              group=["A", "B", "C", "A", "B", "C"])
plot = Drawing(axes=("x", "y")).add(layer).y_reversed(True)
run = plot.render_with_results()
table = run.results[0].value
assert list(table.values(F.RANK)) == [1.5, 1.5, 3, 1, 3, 2]
assert list(table.values(F.SCORE)) == [10, 10, 8, 11, 8, 9]
```

`ties="min"` (the default) assigns 1, 1, 3 in round 1. `"dense"` assigns
1, 1, 2. `"ordinal"` breaks ties in the order groups first appear in the
panel. Use `descending=False` when the smallest score wins. Each panel
compares all groups at each x, even when a separate `hue` is bound.
Supply one score per group and x. `missing="omit_null"` leaves a gap
where a score is null and ranks the remaining scores.

In Rust, import `lichtung_plot::elements::LineGrouping` to write
`Element::line().group(after_stat(RankField::Group))`. Bind the score
column to y and use `Stat::rank(RankTies::Average)` with a `Layer` or
either `LayerAdapter`. For ranks you have already computed, plot them
directly as y on an ordinary grouped line.

### Connect adjacent observations with a template

When each row is one sample, `line(y=[4, 7, 5], by_row_position=True)`
uses x = 0, 1, 2. In Rust, call `Plot::line_indexed(y)` with `NumericValues`.
The positions follow input order, including missing samples. A pandas
index has no effect. If a recipe receives five samples, the new x runs
from 0 through 4. Supply x explicitly for irregular sampling times.

For two rows of measurements from three sensors, arrange both coordinates
as two-by-three matrices. `line_path(x_columns=X, y_columns=Y)` connects the
two readings of each sensor. `scatter(x_cells=X, y_cells=Y)` draws six points.
The Rust calls are `Plot::line_path_columns(x, y)?` and `Plot::scatter_cells(x, y)?`.
When all sensors share the same two times, pass a two-element vector for
the path's x coordinate. A one-column matrix still represents one sensor.

Two instruments may record different numbers of observations. Use
`line_path(series=[("A", xa, ya), ("B", xb, yb)])` or Rust
`Plot::line_path_series([("A", xa, ya), ("B", xb, yb)])`. Supply x and y
of equal length within each pair. Paths follow the input order of each
instrument. You can replace either pair with a longer record in a recipe.
To read a single x vector, find the matching `reference.group_key` in
`p.data_roles(role=DataRole.X)` and pass the reference to `p.data`.

To compare the distributions, pass `s = [("A", ya), ("B", yb)]` to
`histogram(sample_sets=s)`, `boxplot(sample_sets=s)` or `violin(sample_sets=s)`.
The histogram uses shared bin edges within each panel. For weighted counts,
supply `weights=[("B", wb), ("A", wa)]`. The keys match each weight vector
to its samples even when the order changes. Each weight vector must match
the length of its own sample. In Rust use `Plot::histogram(HistogramInput::sample_sets(s)?)`,
`Plot::boxplot_sample_sets(s)?` or `Plot::violin_sample_sets(s)?`.

Suppose you recorded `x=[3, 1, 2, 4, 5]` and `y=[30, 10, None, 40, 50]`.
With `line(x=x, y=y, gaps="break")` the missing response falls at x = 2
after sorting. The first point stands alone, and the line runs from 3
through 4 to 5. With `gaps="connect"` the first point connects to x = 3.
`trajectory` makes this choice independently for each subject. `line_path`
uses input order, so the two runs for `break` go from 3 to 1 and from 4
to 5. It can also split at a missing x. Sorted series require x on every
row. A NaN has the same effect as a null here; infinity is invalid.

The default `gaps="family_default"` requires complete observations.
Rust and both adapters use `.gaps(GapPolicy::Break)` or
`.gaps(GapPolicy::Connect)` from `plots`. Read the selection with
`.get_gaps()`. Full recipes preserve it when you replace the data.

By default, `line` sorts by x and `line_path` follows the input order.
Both draw straight segments between projected observations. Choose
`linear`, `hv`, `vh`, `mid` or `smoothstep` to interpolate before
projection. `smoothstep` follows `v = 3u² − 2u³`, with adaptive
subdivision to bound the error on screen.

In a two-column template, `u` controls the x displacement and `v` controls
the y displacement. Between `(0, 0)` and `(4, 8)`, `(.25, .75)` gives
`(1, 6)`. Coefficients outside `[0, 1]` extrapolate; numeric axes include
these vertices when computing automatic limits. Use finite values within
the axis domain. An invalid coefficient is reported with its row and axis.

The curve retains the original endpoints. Picking reports the original
endpoint pairs, including their group, without creating observations for
the new vertices. Gaps, group boundaries, facets and axis breaks separate
the visible runs. Time interpolation uses exact local differences;
categorical x positions use the distance between displayed slots.

In Python, configure a line, a path, or an Element directly:

```python
from lichtung_plot import line_path

plot = line_path(x=[0.0, 4.0], y=[0.0, 8.0]).connection([[0.25, 0.75]])
assert plot.get_connection() == ((0.25, 0.75),)
```

In a rank chart, connect each team across periods and use color to show its division:

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import RankField as F, Stat

path = Element.line(group=after_stat(F.GROUP), line_color=after_stat(DataRole.HUE),
                    connection="smoothstep")
layer = Layer([path], stat=Stat.rank(), x=[1, 1, 1, 2, 2, 2],
              y=[10, 9, 8, 11, 8, 9], group=["A", "B", "C", "A", "B", "C"],
              hue=["East", "East", "West", "East", "East", "West"])
plot = Drawing(axes=("x", "y")).add(layer).y_reversed(True)
```

Core Rust uses the same geometry kernel:

```rust
use lichtung_plot::{plots::ConnectionTemplate, CategoryValues, NumericValues, Plot};

let path = Plot::line_path(
    NumericValues::new("x", [0., 4.]),
    NumericValues::new("y", [0., 8.]),
)
.connection(ConnectionTemplate::new([[0.25, 0.75]])?)?
.show_markers(false);
path.render()?;

let period = NumericValues::new("period", [1., 1., 2., 2.]);
let rank = NumericValues::new("rank", [1., 2., 2., 1.]);
let team = CategoryValues::new("team", ["A", "B", "A", "B"])?;
let bump = Plot::line(period, rank)
    .group(team.clone())
    .hue(team)
    .y_reversed(true)
    .connection(ConnectionTemplate::smoothstep())?;
bump.render()?;
```

**Coloring connections and selecting markers.** The Python example gives
each of the three segments a different color. `markers_at` selects the first
and third observations. Hiding and restoring the markers preserves this
choice. If you add a separate point layer, it stays visible.

```python
from lichtung_plot import line_path

p = line_path(x=[0., 1., 2., 3.], y=[1., 3., 2., 4.])
p.line_color(segments=["#b63b32", "#198264", "#2359ad"]).markers_at([0, 2])
p.show_markers(False).show_markers(True)
assert p.line_segments() == ((0, 1), (1, 2), (2, 3))
p.render()
```

The Rust example maps four vertex values to color and selects every other marker.

```rust
use lichtung_plot::{elements::IntervalSelection, scales::ColorChannel, NumericValues, Plot};

let path = Plot::line_path(
    NumericValues::new("x", [0., 1., 2., 3.]),
    NumericValues::new("y", [1., 3., 2., 4.]),
)
.line_color(ColorChannel::vertices(NumericValues::new("T", [7., 4., 5., 9.])))
.markers_at(IntervalSelection::every(2)?);
path.render()?;
```

Use `vertices=` for a value at each original row. Its color reaches halfway
along each neighboring stroke. For `segments=`, read `line_segments()` to
see the exact ordered pairs after grouping, faceting, ordering and handling
gaps. Colors follow the original slot of the outgoing endpoint. A table
column can supply segment values with nulls at every unused slot. Numeric
and categorical channels have scale guides; literal colors have none.

`markers_at(mask=...)`, `markers_at(source_rows=...)` and `markers_at(every=2)`
select observations. `markers_at(distance=30.)` snaps targets spaced 30 CSS
pixels apart to projected vertices. The path and its data keep every vertex.
Call `markers_at()` to restore all markers.

Both Rust adapters forward the same setting. Ordinary `Scatter` also accepts
categorical or explicit `RawKeyValues` coordinates on `x` and `y` independently,
and ordinary `Line` accepts categorical or explicit `RawKeyValues` `x` while
ordering each series along the real discrete axis order and preserving exact
keys on projection, picking, and recipe rebinding. Discrete `group` / `hue`
channels accept exact strings as well as unitless finite numeric, exact integer,
or Boolean columns from the same table without formatting keys into strings or
widening text-only category roles:

```rust
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use ndarray::array;
use polars_core::prelude::df;

let a = array![[0., 0.], [4., 8.]];
let path = nd::LinePath::from_data(a.view(), 0, 1)?
    .connection(nd::plots::ConnectionTemplate::new([[0.25, 0.75]])?)?;
path.render()?;
let source = array![
    [1., 1., 10., 1.],
    [1., 2., 20., 1.],
    [2., 2., 10., 1.],
    [2., 1., 20., 1.]
];
let bump = nd::Line::from_data(source.view(), 0, 1)?
    .group(2)?
    .hue(3)?
    .y_reversed(true)
    .connection(nd::plots::ConnectionTemplate::smoothstep())?;
bump.render()?;

let frame = df!("x" => [0., 4.], "y" => [0., 8.])?;
let path = pl::LinePath::from_data(&frame, "x", "y")?
    .connection(pl::plots::ConnectionTemplate::new([[0.25, 0.75]])?)?;
path.render()?;
let frame = df!("year" => [1., 1., 2., 2.], "rank" => [1., 2., 2., 1.],
                "team" => ["A", "B", "A", "B"])?;
let bump = pl::Line::from_data(&frame, "year", "rank")?
    .group("team")?
    .hue("team")?
    .y_reversed(true)
    .connection(pl::plots::ConnectionTemplate::smoothstep())?;
bump.render()?;
```

### Univariate function lines and 2D parametric curves

`line` and `line_path` also accept direct mathematical functions as a mutually
exclusive alternative to coordinate columns. Construction never calls the
function; `sample_result()` performs one fresh evaluation, `render_with_results()`
evaluates once and shares the `SampleResult` across both `output` and `results`,
and replaying a frozen `Output` invokes the function zero times.

```python
import math
from lichtung_plot import line, line_path
from lichtung_plot.stats import CurveSampling, Function

parabola = line(function=lambda x: x * x, domain=(0.0, 2.0), samples=3)
sample = parabola.sample_result()
assert list(sample.x) == [0.0, 1.0, 2.0]
assert list(sample.y) == [0.0, 1.0, 4.0]

circle = line_path(
    function=Function.parametric(Function.cos(), Function.sin()),
    parameter=(0.0, math.tau),
    periodic=True,
    sampling=CurveSampling.fixed(4),
)
```

In Rust, `Plot::line_function` and `Plot::line_path_function` use the same
`CurveDomain`, `CurveSampling`, `Function`, `ParametricFunction`, and
`SampleResult` types under `stats`:

```rust
use std::f64::consts::TAU;
use lichtung_plot::{Plot, stats::{CurveSampling, Function, ParametricFunction}};

let parabola = Plot::line_function((0.0, 2.0), |x: f64| x * x)
    .sampling(CurveSampling::fixed(3)?);
let sample = parabola.sample_result()?;

let circle = Plot::line_path_function(
    (0.0, TAU),
    ParametricFunction::components(Function::cos(), Function::sin()),
)
.periodic(true)
.sampling(CurveSampling::fixed(4)?);
```

Adaptive sampling tests 1/4, 1/2, and 3/4 probes against each chord while
reusing shared endpoints and interior probes; returning `None` creates an
explicit curve break without bridging, whereas non-finite outputs fail as
`InvalidValue`. Evaluation runs in source quantity units before display-unit
conversion, and `domain="host_axis"` (`CurveDomain::host_axis()`) adopts an
overlaid host's independent x-axis window. Fixed x axes share the window across
facets; free x axes sample each panel's own window.

`parameter(...)` replaces the full domain, including its unit and periodicity.
To reverse the circle, use `circle.parameter((math.tau, 0.0)).periodic()` in
Python or `circle.parameter((TAU, 0.0)).periodic(true)` in Rust. This evaluates
four distinct nodes and closes the seam without sampling both ends.

Portable recipes serialize native
`Function` declarations and composed parametric curves without data bindings
(or rebind explicit `nodes`), and reject arbitrary closures naming the
offending `function` field.

### Compare bin counts and density

The first bin has one record and the second has three. Their masses are
2 and 4. The second bin is twice as wide, so their probability densities
are equal. Use `F.COUNT` to plot record counts or `F.DENSITY` to plot
probability per unit of x.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import BinField as F, Stat

point = Element.point(x=after_stat(F.CENTER), y=after_stat(F.COUNT))
layer = Layer(point, x=[0., 1., 2., 3.], weights=[2., 0., 3., 1.],
              stat=Stat.bin(bins=[0., 1., 3.]))
result = layer.stat_result()
assert list(result.values(F.COUNT)) == [1, 3]
assert list(result.values(F.MASS)) == [2., 4.]
assert list(result.values(F.DENSITY)) == [1 / 3, 1 / 3]
plot = Drawing(axes=("x", "y")).add(layer)
```

`Stat.bin` uses the sample histogram rules. Here 1 belongs to the second
bin and 3 is included at the outer edge. `bin_closure("right")` moves an
interior tie to the lower bin. Use `bin_scope("plot")` for common edges
and `normalization("pooled")` for a common denominator across panels.
`cumulative("reverse")` adds upper-tail fields while preserving each
bin's original contributors. Pass a function as `width=` or `edges=` to
select bins from each population. `layer.get_stat().get_bins()` reads
the rule without running it.

### Evaluate a density at chosen positions

Here the observations at 1 and 3 carry one quarter and three quarters of
the mass. The line shows the density. Read the cumulative probability to
find the fraction of the mass at or below a position.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import DensityField as F, Stat

curve = Element.line(x=after_stat(F.X), y=after_stat(F.DENSITY))
fit = (Stat.density(bandwidth=1.0).kernel("triangular")
       .grid([0., 1., 2., 3., 4.]).cumulative(True))
layer = Layer(curve, x=[1., 3.], weights=[1., 3.], stat=fit)
result = layer.stat_result()
assert list(result.values(F.DENSITY)) == [0., 0.25, 0., 0.75, 0.]
assert list(result.values(F.CUMULATIVE)) == [0., 0.125, 0.25, 0.625, 1.]
plot = Drawing(axes=("x", "y")).add(layer)
```

The five evaluation positions are independent of the two observations.
Use `fit.grid(None)` to return to automatic positions. For grouped data,
`fit.grid_scope("plot")` gives each group the same coordinates, while
`fit.normalization("pooled")` makes the integral of each group's curve
equal to its share of the total mass under whole-density normalization.
These methods return a new declaration. Use `layer.get_stat()` to inspect
the version bound to a layer.

### Count coincident points or keep one observation

At the same position, several observations may represent a large share of
the sample. `Stat.count_points()` maps their total weight to area by default.
Here the marker area shows each location's share of the total weight. The
endpoints supplied to `SizeScale.area` are radii in CSS pixels.

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.scales import SizeScale
from lichtung_plot.stats import CountPointsField as F, Stat

sample = dict(x=[1, 1, 3], y=[4, 4, 7], source_rows=[41, 7, 30])
points = Element.point().point_size(
    after_stat(F.PROP), scale=SizeScale.area(0, 9, domain=(0, 1))
)
drawing = Drawing(axes=("x", "y")).add(
    points, **sample, weights=[1, 3, 2], stat=Stat.count_points()
)
result = drawing.stat_result()
assert list(result.values(F.COUNT)) == [2, 1]
assert list(result.values(F.WEIGHT_SUM)) == [4, 2]
assert list(result.values(F.PROP)) == [4 / 6, 2 / 6]

kept = Layer(Element.point(), **sample, stat=Stat.unique_rows())
unique = kept.stat_result()
assert unique.representative_slots == (0, 2)
assert unique.domains()[0].source_rows == (41, 30)
```

`count_points` and `unique_rows` produce one whole scientific table; an
explicit group selection fails. `group` defines each denominator within a
panel. Without it, each `hue` has its own denominator; without either, the
denominator covers the panel.
Distinct hues still yield separate points within a group. Counts include
zero-weight observations. When a group has zero total weight its share is
undefined. Select `F.COUNT` to show the number of observations instead.
Weights must be finite and nonnegative. Use `missing="omit_null"` to
discard a row with a missing measurement or weight.

`Stat.unique_rows()` keeps the first record in input order for each distinct
combination of bound values. IDs identify the records. To distinguish
otherwise identical rows by a quality flag, pass `compare_key=flags`.
Both statistics retain the original observations in `result.members(field)`.
For a picked statistical point, `source_members` gives the same relations.

### Displaying supplied significance comparisons

Pairwise plot families let you adjust bracket presentation without changing the
supplied results, original positions, series targets or source bindings:

- `SignificanceLayout::inside()` (the default) keeps automatic expansion of
  the data limits. `SignificanceLayout::outside()` reserves a measured outer
  band beyond the increasing-value edge and never expands a fixed data window.
- `order(SignificanceOrder::SpanAscending)` packs brackets by their actual
  projected span before falling back to the original anchor order.
  `hide_ns(true)` hides only results displayed as `ns`, while keeping their
  declaration and position in the layout report.
- Optional finite nonnegative `step_px` and `tick_height_px` override the
  panel theme locally. Apply a policy with `plot.significance_layout(layout)?`,
  read it with `get_significance_layout()`, and clear it with
  `significance_layout(None)?` to restore theme geometry and anchor order. A
  panel too small for the policy is rejected during preflight.

The ndarray and Polars adapters expose the same builder and readback;
`elements::significance_pairwise` and `elements::significance_pairwise_from_data`
return `Vec<Significance<Pairwise>>`, which `.significance(...)` accepts directly.

```rust
use lichtung_plot::{
    elements::{
        Significance, SignificanceLayout, SignificanceMark, SignificanceOrder, SignificanceTarget,
    },
    plots::BarInput,
    CategoryValues, NumericValues, Plot, Result,
};

fn main() -> Result<()> {
    let category = CategoryValues::new("group", ["A", "A", "B", "B"])?;
    let estimate = NumericValues::new("estimate", [5., 3., 4., 5.]);
    let series = CategoryValues::new("sample", ["x", "y", "x", "y"])?;
    let results = [
        Significance::between(
            SignificanceTarget::category_series("A", "x"),
            SignificanceTarget::category_series("B", "x"),
            SignificanceMark::PValue(0.02),
        ),
        Significance::between(
            SignificanceTarget::category_series("A", "y"),
            SignificanceTarget::category_series("B", "y"),
            SignificanceMark::PValue(0.004),
        ),
    ];
    let layout = SignificanceLayout::outside()
        .order(SignificanceOrder::SpanAscending)
        .hide_ns(true)
        .step_px(14.0)?
        .tick_height_px(4.0)?;
    let chart = Plot::bar(category, BarInput::estimates(estimate))
        .series(series)
        .significance(results)
        .significance_layout(layout)?;
    assert_eq!(chart.get_significance_layout(), Some(layout));
    let restored = chart.clone().significance_layout(None)?;
    assert_eq!(restored.get_significance_layout(), None);
    Ok(())
}
```

A captured `Layer` snapshot also exposes `get_significance_layout()` and
`get_significance()`. In `Output::layout_report()`, each panel's
`LayoutNode::significance()` is an ordered slice of
`SignificanceComparison` records with `source_index()`, `placement()`,
`is_hidden()`, `level()`, `line()` and `tips()`. Hidden entries keep their
original position and placement, with `level()`, `line()` and `tips()` returning
`None`. Full and Style recipes both
store `significance_layout`; applying a Style recipe changes presentation
without replacing the supplied results.

### R² for a constant response

When every fitted response value is equal, the total sum of squares is zero and
R² is undefined. `stats::regression::ols` and `ols_with_operation` return
`(intercept, slope, Option<f64>)`, and `FitDiagnostics::r_squared()` also
returns `None` in this case. The fitted line and residuals remain available. A
constant predictor still leaves the slope undefined and causes the fit to fail.

If your application treats an exact constant fit as R² = 1, apply that
convention explicitly:

```rust
use lichtung_plot::stats::regression::ols;

fn main() -> lichtung_plot::Result<()> {
    let (intercept, slope, r_squared) = ols(&[0., 1., 2.], &[5., 5., 5.])?;
    assert_eq!((intercept, slope, r_squared), (5., 0., None));
    let score = r_squared.unwrap_or(1.0);
    assert_eq!(score, 1.0);
    Ok(())
}
```

```python
from lichtung_plot import regression

fit = regression(x=[0., 1., 2.], y=[5., 5., 5.]).stat_result()
r2 = fit.groups()[0].diagnostics.r_squared
score = 1.0 if r2 is None else r2
```

### Violin sides, inner marks and supplied curves

`Plot::violin` and `violin(...)` default to mirrored bodies (`both`), per-group
peak normalization (`width`), and an inner box-and-whisker (`auto`). Use
`side("left")`, `side("right")`, or `side("split")` (with optional explicit
`sides` mapping and `spine="center"` or `"slot_edge"`), `position("identity")`
or `Position::dodge()` (with `gap` in `[0, 1)`), `orientation("horizontal")`,
and `inner("box" | "quartiles" | "points" | "stick" | "none")`.

```python
from lichtung_plot import violin
from lichtung_plot.plots import DensityProfiles

p = (
    violin(category=["A", "A", "A", "A", "A", "A", "A", "A"],
           value=[0., 2., 4., 6., 1., 3., 5., 7.],
           series=["X", "X", "X", "X", "Y", "Y", "Y", "Y"])
    .side("split")
    .inner("quartiles")
)

profiles = DensityProfiles(["A", "A", "A"], [0., 2., 4.], [0.1, 0.5, 0.1])
profiles = profiles.observations(["A", "A", "A"], [0.5, 2.0, 3.5]).counts(["A"], [3])
supplied = violin(curves=profiles).side("left").inner("stick").normalization("count")
```

Supplied `DensityProfiles` preserve original keys and curves without re-running
KDE or fabricating samples. Independent auxiliary domains (`summaries`,
`observations`, `counts`, `means`, `extrema`, `quantiles`) can be attached and
rebound separately; requesting a mark or `count` normalization without its real
domain fails cleanly. `normalization("area" | "count")` compares profiles across
`profile_scope` (`"panel"` by default, or `"group"`, `"plot"`, or `by=[...]`).

### Boxplot Quartiles, Whiskers, Notches, Means And Supplied Summaries

`Plot::boxplot` and `boxplot(...)` keep Type-7 linear quartiles (`linear`),
observed `1.5 * IQR` whiskers (`iqr`), hidden means, no notches, and uniform
fliers (`all`) by default. Sampled boxplots can additionally select
`quartile_method("plotly_linear" | "inclusive" | "exclusive")`,
`whiskers("theoretical_fences" | ("iqr", k) | ("percentiles", lo, hi))`,
`auto_range(True)` for zero-IQR groups, `notch("asymptotic")` or
`notch("bootstrap", resamples=..., seed=...)`, `show_means(True)` with
`mean_style("point" | "line")`, and `show_fliers(False)` or
`fliers("classified")` (distinguishing ordinary outliers strictly outside the
inner fence from far outliers reaching `3 * IQR`).

```python
from lichtung_plot import boxplot
from lichtung_plot.plots import BoxSummary

sampled = (
    boxplot(category=["A"] * 5, value=[0., 1., 2., 3., 100.])
    .quartile_method("exclusive")
    .whiskers("theoretical_fences")
    .notch("asymptotic")
    .show_means(True)
    .fliers("classified")
)

summary = (
    BoxSummary(["A"], [1.0], [2.0], [3.0], [0.0], [3.0])
    .fences([-2.0], [6.0])
    .means([2.2])
    .notches([1.3], [2.7])
    .outliers(["A"], [100.0], source_rows=[517])
)
supplied = boxplot(summary=summary).show_means(True).fliers("classified")
```

Supplied `BoxSummary` preserves original keys, actual `low`/`high` whisker
endpoints, and independent `fences`, `means`, `notches`, and `outliers` without
estimating from samples. Unclamped notches extending beyond `[q1, q3]` are
retained as supplied; requesting means, notches, classified fliers, or raw
overlays without their real domain fails with a role-specific error.

Select a mean point or line with `ElementRole.MEAN`. A series edit applies
across categories. To edit one box, use its picked `member_key` to select
that category and series. `outliers(..., source_rows=...)` assigns IDs in
the outliers’ own row domain. Recipes rebind these IDs with the values.

<a id="nested-quantiles"></a>

### Letter values and nested quantiles

For deep-quantile distributions, `boxenplot` is an independent family supporting
both sampled observations (`k_depth` in `"tukey"`, `"full"`, `"proportion"`,
`"trustworthy"`, or an explicit positive integer; `width_method` in
`"exponential"`, `"linear"`, or `"area"`; `show_fliers`) and caller-supplied
`LetterValues`:

```python
from lichtung_plot import boxenplot
from lichtung_plot.plots import LetterLevel, LetterValues

sampled = (
    boxenplot(category=["A"] * 256, value=list(range(256)))
    .k_depth("trustworthy", trust_alpha=0.05)
    .width_method("area")
)

lv = LetterValues.from_layers(
    center_keys=["A"],
    median=[50.0],
    layer_keys=["A", "A"],
    levels=[LetterLevel.probabilities(0.25, 0.75), LetterLevel.probabilities(0.125, 0.875)],
    lower=[25.0, 12.5],
    upper=[75.0, 87.5],
).outliers(["A"], [150.0])
supplied = boxenplot(summary=lv).width_method("linear")
```

Supplied `LetterValues` retains separate center, nested layer, and optional
outlier domains under `DataRole.SUMMARY` without running `k_depth` or
synthesizing missing row identities; crossing layers and conflicting repeated
medians are rejected.

For a flat table, repeat the median on every layer row of the group. Picking
the median returns all these rows. To assign center IDs, use `from_layers`
with separate center rows. Pass outlier IDs to `.outliers(..., source_rows=...)`;
recipes rebind these IDs with the outlier table. The `area` method divides
each wing’s probability mass by its displayed height. For example, converting
periods to frequencies moves the high-period wing to the low-frequency side.
