# Python reference

This reference covers `lichtung-plot` 0.8.0. Use a matching wheel for your
platform and standard CPython 3.10 or later. Install it in the environment
that runs your Python code. Start with [your first figure](README.md) or
browse the [complete examples](examples/).

- [Select columns and preserve row identity](#select-columns-and-preserve-row-identity)
- [Add observations and supplied comparisons](#add-observations-and-supplied-comparisons)
- [Map opacity to data](#map-opacity-to-data)
- [Arrange and align panels](#arrange-and-align-panels)
- [Attach components to a plot](#attach-components-to-a-plot)
- [Scientific units](#scientific-units-on-plot-axes), [Pint and Astropy](#bind-measurements-and-arrow-columns), [measured tables](#recording-a-unit-on-an-arrow-field) and [CF time](#fixed-durations-and-cf-time-coordinates)
- [Independent axes](#independent-axes)
- [Format numbers and dates](#format-numbers-and-dates)
- [Move a legend into the grid](#move-a-legend-into-the-grid)
- [Independent legend panels](#independent-legend-panels)
- [Edit automatic legends](#edit-automatic-legends)
- [Read guide hits](#read-guide-hits)
- [Customize themes and measure text](#customize-themes-and-measure-text)
- [Reuse recipes and rendered figures](#reuse-recipes-and-rendered-figures)
- [Describe a figure and inspect reading order](#describe-a-figure-and-inspect-reading-order)
- [Files, streams and filename suffixes](#send-a-figure-to-a-file-or-a-stream)
- [Multipage reports](#change-one-page-in-a-saved-report), [image archives](#send-independent-pages-as-images) and [AVIF collections](#choose-a-cover-for-an-avif-collection)
- [Frames and animated images](#compare-measurements-over-time-with-frames), [offline playback](#share-an-offline-player-or-an-animated-image) and [video](#export-a-silent-video)
- [Static HTML](#share-a-single-offline-page), [layered PSD](#hand-a-figure-to-a-designer), [LaTeX](#include-a-figure-in-a-latex-paper) and [PDF metadata](#describe-a-pdf-in-a-document-library)

## Select columns and preserve row identity

Pass a table as the first argument and each variable by keyword. For example,
a pandas DataFrame with three numeric columns named `Time`, `Control` and
`Treated`:

```python
import pandas as pd
from lichtung_plot import col, cols, scatter

frame = pd.DataFrame({
    "Time": [0., 1., 2.],
    "Control": [1., 2., 3.],
    "Treated": [2., 3., 4.],
})
plot = scatter(frame, x=col["Time"], y=cols["Control", "Treated"])
plot.x_label("Time (hours)")
```

You can mix selectors and direct vectors in a single call. A two-dimensional
NumPy source uses positional columns, for example `col[0]` and `cols[1, 2]`. `col[...]` selects
one variable; `cols[...]` selects a nonempty ordered collection, even with one
column. Positional selectors admit negative indices and signed-step slices, but
never clip out-of-range bounds. pandas keys are exact complete hashable labels,
not expressions or stringified identities. Bare lists/tuples always mean data.

Scatter preserves actual `x` for multiple y variables. Use
`scatter(frame, y=cols["Control", "Treated"], by_row_position=True)` to request row x,
or `scatter(frame, by_row_position=True, numeric_only=True)` for explicit numeric
discovery. These modes do not infer x or source IDs from a DataFrame index.

Use `line(y=[7, 2, 8], by_row_position=True)` for a single series at
x = 0, 1, 2. `line(frame, y="signal", by_row_position=True)` also uses
row positions and leaves group and hue unset. A column collection such as
`y=cols["signal"]` keeps the column identity as its group and hue. A
full recipe regenerated with a longer vector extends the row positions.

With numeric matrices `X` and `Y` of shape `(2, 3)`, use
`line_path(x_columns=X, y_columns=Y)` for three two-point paths and
`scatter(x_cells=X, y_cells=Y)` for six points. Use a length-two vector
instead of either matrix to share a coordinate across paths. In a table,
`line_path(data, x_columns=col["time"], y_columns=cols["a", "b"])` shares time.
Pass `Wide.cells(ids)` to `source_rows` for one unique ID per cell.
For a projected draw, `facet_map(data, column="site", draw=scatter,
draw_options={"x_cells": cols["x1", "x2"], "y_cells": cols["y1", "y2"]})`
selects both coordinate pairs on each site's original rows.

For paths from separate instruments, pass
`line_path(series=[("A", xa, ya), ("B", xb, yb)])`. Each pair can have a
different length. To select columns per instrument, use
`("A", table_a, "time", "value")` in place of the first tuple.
Choose a coordinate by its original key, for example
`ref = next(i.reference for i in p.data_roles(role=DataRole.X) if i.reference.group_key == GroupKey.single("B"))`,
then `p.data(ref)`. Import `DataRole` and `GroupKey` from `lichtung_plot.data`.

For samples of different lengths, use `s = [("A", [1., 2.]), ("B", [3., 4., 5.])]`
with `histogram(sample_sets=s)`, `boxplot(sample_sets=s)` or `violin(sample_sets=s)`.
An entry such as `("A", table_a, "voltage")` reads one column from its own table.
Histogram weights match the original keys: `histogram(sample_sets=s,
weights=[("B", [1., 0., 2.]), ("A", [3., 1.])])`. Use `.sample_weights(w)`
to replace all mass vectors or `.weights(None)` to remove them. Select
`DataRole.SAMPLES` for a histogram and `DataRole.VALUE` for a box or violin,
using `reference.group_key` as above.

`line_path(x=..., y=...)` connects a single path in input order, retaining
repeated x coordinates. For independent paths supply the actual `group=`
variable. Ordinary `line` keeps its increasing-x and unique-x-per-series
rules. `step(x=..., y=..., where="post", group=None, hue=None)` creates an
ordered observation step plot (`where` is `"pre"`, `"post"`, or `"mid"`,
configurable via `.where(...)` and readable via `.get_where()`). Step accepts
numeric, exact temporal, and categorical x (`where="mid"` requires an
interpolable x axis), hides observation markers by default (`.show_markers(True)`
shows real observations only, never step corners), and preserves original-unit
ordering and midpoints under unit conversion. Use `show_markers(False)` to hide
the existing path or line markers.

`line`, `trajectory` and `line_path` reject missing coordinates by default
(`gaps="family_default"`). Set `gaps="break"` to split at a null or NaN y,
or `gaps="connect"` to connect the surrounding observations. A sorted series
needs x to place every observation. An input-ordered path can also split at
a missing x. Infinity remains invalid. Use `.gaps(...)` to change the policy
and `.get_gaps()` to inspect it.

`stairs(data=None, *, edges=..., values=..., baseline=None, fill=False, close_chord=False, orientation="vertical", indexed=False)`
renders `n` constant-height intervals over `n + 1` strictly monotonic numeric
or exact temporal edges (or explicit `indexed=True` for `0..=n` edges),
with optional scalar or `n`-length `baseline`, explicit `fill`/`close_chord`,
and display-only `orientation`.

### Stack independently sampled rates

`stackplot(frame, x="day", value="rate", series="arm")` expects one row per
observation. Use `RawKeyValues` for typed series keys such as the number
`1` and the string `"1"` in the same column. For separate sources supply
`(key, x, value)` or `(key, table, x_selector, value_selector)` per series.
To retain the parts of each record outside the other series' time range:

```python
from lichtung_plot import stackplot

p = stackplot(
    series=[("A", [1, 3, 5], [2, 5, 1]), ("B", [2, 4, 6], [3, 6, 7])],
    alignment="union_support",
)
run = p.render_with_results()
result = run.results[0].value
before, after = result.spans[-2:]
assert before.right.start == 1 and after.left.start == 0
assert before.right.thickness == after.left.thickness == 6.5
```

`span.members` indexes `result.observations`; `result.members(i)` traces
span `i` back to the two recorded endpoints. The default `exact` leaves
missing cells open. `interpolate` uses only common continuous support.
Use `.group(segment_ids)` to separate continuous runs
within each series. Supply keys in observation order, concatenating independent
series in declaration order and reading a matrix row by row. Two runs of
the same series must have disjoint interiors.

Interpolation and zero crossings use the source x coordinate. Converting
wavelength to frequency reverses the displayed x values. `span.left` and
`span.right` still follow increasing wavelength, and the member pair keeps
that order.

When the grid is already shared, `stackplot(x=x, series_keys=keys, thickness=t)`
reads `t[series, x]` in logical order. Choose `normalization="sign"` for
separate positive and negative shares, or `"total"` for a positive total
of nonnegative contributions. The centered `sym`, `wiggle` and
`weighted_wiggle` baselines require nonnegative thicknesses.

Stack only quantities that can be added, even when displaying percentages.
Use temperature **differences** (`"Δ°C"` or `"Δ°F"`). For a column whose
temperature role is unknown, declare the difference in its original scale.
Temperature readings (`"K"`, `"degC"`) and logarithmic positions (`"dBm"`,
`"dB_SPL_20uPa"`, logarithmic ratios) cannot supply thicknesses. Convert
independent power levels to linear power before passing them to `stackplot`.
The raw thickness axis must also use an additive unit.

For normalized stacks, `y_unit` declares the input unit. `y_target_unit`
controls the share scale. Here the lower layer contributes 1 kg and occupies
25% of the stack:

```python
amounts = stackplot(
    x=[0, 1], series_keys=["A", "B"], thickness=[[1, 1], [3, 3]],
    normalization="total",
).y_unit("kg").y_target_unit("%")
node = amounts.stat_result().spans[0].left
assert (node.value, node.thickness, node.end) == (1, 25, 25)
```

To replace a table later, supply it with its column names when constructing
the plot. Here `a` has `day` and `rate` columns, and `b` and `b_next` have
`t` and `flow` columns:

```python
p = stackplot(
    series=[("A", a, "day", "rate"), ("B", b, "t", "flow")],
    alignment="union_support",
)
frozen = p.render_with_results()
recipe = p.get_recipe()
first, second = recipe.bindings()
updated = recipe.build({first.name: a, second.name: b_next})
```

The new plot uses the time range of `b_next`. `frozen` retains the earlier
result and output. If a replacement column is missing, the exception's
`diagnostic.message` identifies its binding and role, such as
`plot.input.series[1].value`.

### If a column fails to bind

Numeric coordinates admit supported primitive numeric data and nulls, not bools.
Categorical `hue` accepts strings/nulls at construction or through `.hue(...)`.
NumPy strided/reversed views and MaskedArray inputs retain logical order and
validity; a true NumPy mask means missing. pandas nullable columns retain their
available null/NaN distinction. Dates, timezone-aware datetimes and durations
bind as exact temporal coordinates from built-in Python values and NumPy, pandas or
Polars data. NumPy `datetime64[D]` and `datetime64[W]` arrays supply calendar
dates; `NaT` and masked entries are missing. Sub-day `datetime64` columns
carry no timezone and cannot supply instants. Decimal/nested observations and NumPy object arrays require
an explicit upstream projection. pandas object columns are admitted only as
string/null categories. Unbound columns are not materialized
merely because they belong to a source.

Each binding takes a snapshot. Changing the table leaves existing x and y
values untouched, but a later `.hue(col["group"])` or `.source_rows(...)`
looks up the current column in the retained main table. A Series passed on
its own gives no access to its parent table. See
[the four input routes](examples/four_inputs.py). That example needs NumPy,
pandas, `polars==1.41.2` and `polars-runtime-32==1.41.2`. Direct lists and
tuples need no data provider.

Use explicit axis titles for pandas variables. `Labels(aliases=...)` expects
an ordered sequence of pairs addressing raw identities, independent of pandas
lookup labels. `labels.copy_with(aliases=None)` clears the aliases.
Use `point_color(categories=groups, name="Treatment")` to name a list, tuple
or unnamed array. The same rule applies to numeric color vectors. Named
`CategoryValues`, `NumericValues`, Series and selected table columns keep their
own names. Without a name the color key shows just the unit, if any.

### Supply computed geometry

Sample histograms accept `.bins(count=5)`, `.bins(width=2.)` or
`.bins(edges=[0., 1., 4.])`. Call `.bins()` to restore automatic selection.
For these choices `get_bins()` returns the count, width, tuple of edges or
`"auto"`, respectively.
`.bins(discrete=True)` uses integer centers with half-integer edges
and reads back as `"integers"`. A fixed width accepts either `center` or
`boundary` for alignment. For example, `.bins(width=2., center=1.)` reads
back as `("center", 2., 1.)`. The boundary form returns `("boundary", width, b)`.
Explicit edges are finite and strictly increasing in the sample unit. Only
observations inside the outer edges enter the denominator, internal KDE
and rug. `.bin_closure("left")` (default) assigns an interior tie to the
bin on its right. `.bin_closure("right")` assigns it to the preceding bin.
Both rules include the outer endpoints. `get_bin_closure()` reads back
the rule, independently of `.bins()`. The frozen result records it in
`result.bin_closure`, which is `None` for supplied heights. `x_limits` only
clips the view.

Use `.bins(width=f)` or `.bins(edges=f)` to choose bins from the data. Each
call to `f` receives the `SampleView` for one `bin_scope` population, in
source order, including zero-weight rows. The view exposes original slots,
optional row IDs and weights, the sample unit and the keys defining that
population. The width must be positive and finite, in sample units or in
decades for log10 bins. Returned edges follow the explicit-edge rules above.
With a shared denominator, each population contributes only the observations
inside its own edges.

A preparation calls `f` once per required population in first-seen order.
`get_bins()` returns `f` itself. Replacing the rule releases that reference.
Callback exceptions propagate unchanged. Full recipes cannot store functions.
Exporting a frozen result reuses the computed edges.

`.bin_space("log10", reference=1.)` trains bins on log10(x/reference).
Give the positive reference in the original sample unit. All samples must
be positive. Explicit edges still use the original variable. The bin
table gives log coordinates; the geometry uses display coordinates.
`.bin_measure("transformed")` selects density or frequency per decade.
The default `"data"` gives a rate per unit of the displayed variable.
`get_bin_space()` and `result.bin_space` return `("data", None)` or
`("log10", reference)`. Read the rate measure via `get_bin_measure()` or
`result.bin_measure`. A per-decade rate keeps its integration widths in
`result.geometry.get_bins().decade_widths` when reconstructing raw supplied
geometry from its bins and `kde_raw` for `histogram(geometry=...)`.
For supplied `bin_stat="density"` or `"frequency"`, pass `decade_widths=`
with one positive integration width per bin in the same input table.
The heights are already per decade. Display coordinates may have been
converted, so the supplied widths determine the integral.

`histogram(data, samples="x", weights="w")` adds each finite, nonnegative
weight to its bin. `.weights(None)` restores equal weights. `get_weights()`
returns the original column. For mass m in a bin of width d and total
admitted mass D, `.stat(...)` selects `"count"` (m), `"frequency"` (m/d),
`"probability"` (m/D), `"percent"` (100m/D) or `"density"` (m/(D d)).
`result.bins.values(BinField.COUNT)` always counts rows. `BinField.MASS`
contains sums of weights, and `result.denominator` is a float with weights,
an integer without them and `None` for supplied geometry. Zero-weight rows
still affect automatic edges and appear in the rug. Only admitted rows of
positive weight enter the internal density estimate.

`histogram(data, samples="rain", hue="arm")` computes a histogram for each
observed arm. Use `.stat_result(group="X")` to select one arm or
`.render_with_results()` to keep all groups. For two distinct fields,
pass `GroupKey.tuple((group_key, hue_key))`. The optional `BinField.GROUP`
and `BinField.HUE` columns carry original keys, including in empty bins.
Each bin's members refer only to that group's observations.

`histogram(..., position="stack")` adds group heights in each bin;
`"fill"` shows each group's share of that sum. `"dodge"` puts the bars
side by side. All three need matching bin edges across the panel.
`Position.dodge(width=0.8, compact=True)` fills the central 80% of each
bin with the series present in the panel. To stack replicates separately
within each treatment, use
`Position.stack().then(Position.dodge(by=["arm"]))` with `arm` bound as
a grouping field. `get_position()` returns the declaration.
`.position(None)` restores the default overlap. The original heights,
units and memberships remain available from `stat_result(group=...)`.
Use a separate plot for a density curve or rug when showing filled shares.

`.bin_scope("panel")` estimates edges within each panel, the default.
Use `"plot"` for one set of edges, or `.bin_scope(by=["site"])` to train
separate edges at each site across all sampling periods. The normalization
is independent: `.normalization("pooled")` divides probabilities by the
admitted mass across the plot; `.normalization(by=["period"])` uses all
sites in the same period. `"within_group"` is the default, and
`"within_panel"` pools within a panel. `get_bin_scope()` and
`get_normalization()` return the selected name or dimension tuple.

Use `.cumulative(True)` to include each bin and the bins to its left, or
`.cumulative("reverse")` to include the bin and those to its right. A display
axis reversal leaves these sums unchanged. `.cumulative(False)` restores
separate bin heights. `get_cumulative()` returns `"off"`, `"forward"` or
`"reverse"`. `get_stat()` reports the original statistic. A cumulative
frequency reports mass; a cumulative density reports probability. Sample
results retain each original bin and add `BinField.CUMULATIVE_MASS`,
`CUMULATIVE_PROBABILITY` and `CUMULATIVE_PERCENT`. For supplied bins only
the field implied by the declared height is added. Use `result.cumulative`
and `result.bin_stat` to inspect the direction and resulting height.

For already computed histograms, supply `bin_lower`, `bin_upper`,
`bin_height` and `bin_stat` (count, probability or density). KDE and rug
are independent optional components: use `kde_x/kde_y` and
`rug_x/rug_baseline/rug_top` with their own `kde_data` and `rug_data`
if selecting fields. Without an auxiliary source, those components require
direct values. `get_geometry()` reads the retained original components; use
`value_dimension` and `height_dimension` to override scientific names
independently of display labels.

Sample `density`, `violin`, `raincloud`, internal `histogram` KDE, and
native `matrix` and `marginal` densities accept `kernel` (`"gaussian"`, `"epanechnikov"`,
`"triangular"`, `"uniform"`), `bandwidth` (`"scott"`, `"silverman"`, a
positive absolute width in source units, or `Bandwidth.absolute(h)`) and a
positive `adjust` factor. Chain `.kernel(...)`, `.bandwidth(...)`,
`.adjust(...)` and read the declarations with `.get_kernel()`,
`.get_bandwidth()`, `.get_adjust()`. `DensityResult.kernel` and
`.bandwidth` and frozen results retain the actual computation; an explicit
positive absolute bandwidth allows singleton and constant samples.
The parameters leave grid selection and display normalization specific
to each family. The legacy histogram density triple plot uses
`.stat("density").composite("kde_and_rug")`. `kde_overlay="match_area"` or
`"expected_bin_mass"` instead scales a sample internal KDE (without a rug
unless the composite is also selected) or a supplied KDE to the displayed
histogram units; supplied curves are never re-estimated. `get_kde_overlay()`
reads the rule and `.kde_overlay(None)` clears it. Results expose `.kde_overlay`,
`.kde_scale` and raw `.kde_raw` columns while `result.geometry.get_kde()` holds
the displayed overlay. A result geometry with an overlay is display readback and
is rejected as direct supplied geometry instead of being scaled twice; construct
a fresh histogram from its bins and `.kde_raw` columns to apply a rule again.
Supplied piecewise-linear integrals, expected-bin scaling and match-area
products retain exact values until rounding final displayed nodes; `.kde_scale`
is that multiplier rounded to binary64 and `.kde_raw` remains unscaled.
Supplied geometry and curves reject nondefault estimation policies. A replacement
region uses its own plot's configuration.

`histogram(..., element="bars")` (default), `"step"`, or `"frequency_polygon"`
and chained `.element(...)` / `.get_element()` select how prepared histogram
bins are drawn without changing bin edges, statistics, membership, or KDE/rug
overlays. `"step"` traces shared-edge runs without redundant drop-to-zero
vertical segments between adjacent bins; `"frequency_polygon"` connects real
bin centers (exact overflow-safe midpoints of each bin interval, matching
`BinField.CENTER`) without fabricating outer observations,
and keeps disconnected dodged subslots, single bins, and bins separated by
zero-denominator `fill` bins isolated within their own interval. Emitted marks
keep `ElementRole.BIN`, original `MemberKey.bin(lower, upper)`, per-bin alpha,
manual edits, and picking. Both full and style recipes preserve
`histogram_element`.

`Kernel.function(lambda u: 1 - abs(u), support=(-1., 1.))` declares a
triangular shape on standardized offsets. Omit `support` for the real line.
Optional keywords are `integral` (positive area), `cdf` (normalized cumulative
probability), `atol=1e-11`, `rtol=1e-9`, and `max_evals=16384` per integral.
Read `.get_kernel().shape` and `.cdf` on a custom `KernelFunction`.
`DensityResult.kernel` reports `Kernel.FUNCTION` for such a law. A full
recipe requires a built-in kernel.

`bandwidth=lambda g: 2.0` and `Bandwidth.function(f)` choose an absolute
width in input units. `Bandwidth.factor_function(f)` returns a multiplier
of the sample standard deviation. `adjust` applies afterwards. Each
function receives a `SampleView` of positive-mass observations. Its
`dimension(GroupDimension.HUE)` reads the original hue key. The view
expires on return. Read the callable back with `get_bandwidth().callback`.
A full recipe cannot include a callable bandwidth.

`support=(lower, upper)` sets the evaluation interval in input units.
`boundary="truncate"` keeps all samples. `boundary="reflect"` requires positive-mass samples
inside explicit physical limits and mirrors their kernels about each end.
`support_norm="whole_density"` keeps the full probability distribution;
`"within_support"` conditions it on the evaluation interval. Reflected
densities already integrate to one inside the limits. Use `cumulative=True`
to draw the integral. The result includes `DensityField.CUMULATIVE` alongside
`DensityField.DENSITY`. Use the four same-named methods and their `get_`
counterparts to edit and inspect these settings. `.support(None)` restores
the natural interval.

Pass `weights=` or call `.weights(values)` on `density` for nonnegative
probability masses. Inspect them with `.get_weights()` or restore equal mass
with `.weights(None)`. Scott and Silverman use the effective sample size
`sum(w)**2 / sum(w**2)` and unbiased weighted covariance. An absolute
bandwidth also works with one positive weight. Zero weights retain their
original members and have no effect on the fitted curve. The result's
`denominator` is the sum of the weights (`float`), or the observation count
(`int`) when weights were omitted.

Use `grid=[-1., 0., 1.]` or `.grid(EvaluationGrid.points(points))` to
evaluate a density at exact coordinates. Provide at least two finite, strictly
increasing points. With explicit `support`, all nodes must lie inside it.
`.get_grid()` and `DataRole.EVALUATION_GRID` retain the original coordinates.
`.grid(None)` restores automatic placement. The grid has its own length and
stays intact when observations are divided into panels.

`density` accepts `grid_scope="group" | "panel" | "plot"` and
`normalization="within_group" | "within_panel" | "pooled"`. Choose original
keys with `.grid_scope(by=["site"])` and
`.normalization(by=["site", GroupDimension.HUE])`. A getter returns the
policy string or a tuple of the selected dimensions. Each curve retains
its own bandwidth and members. The result's `denominator` reports the
population mass. Both density and cumulative probability include the
group's share of that mass.

`density(..., position="stack")` adds the evaluated heights at each
coordinate. `"fill"` shows each group's fraction of that total, leaving
gaps where the total is zero. With `cumulative=True`, the heights are
cumulative probabilities. Use `grid_scope="panel"` or set `grid` to give
all groups matching coordinates. Each group keeps its own bandwidth.
Neither placement changes the denominator or the fields returned by
`stat_result(group=...)`. Use `.position(None)` to restore overlap.

`density_curve(data=None, *, x, density, hue=None, group=None, position=None)`
renders precomputed `(x, density)` curves within the same `Density` family.
Each group requires at least two finite strictly increasing `x` coordinates
and finite nonnegative `density` values; supplied curves are never re-estimated,
normalized, or interpolated, and reject sample-only options (`kernel`,
`bandwidth`, `adjust`, `weights`, `grid`, `grid_scope`, `normalization`,
`support`, `boundary`, `support_norm`, `cumulative`). `DensityResult` reports
`kernel=None`, `bandwidth=None`, `denominator=None`, per-node original
members for `DataRole.X` and `DataRole.DENSITY`, and no `DensityField.CUMULATIVE`.
Stacking and filling require matching original `x` coordinates across groups
in each panel.

### Box summaries and letter values

`boxplot(category=..., value=...)` takes observations. Use `quartile_method`
(`"linear"`, `"plotly_linear"`, `"inclusive"` or `"exclusive"`) and `whiskers`
(`"iqr"`, `"theoretical_fences"`, either paired with a factor, or
`("percentiles", low, high)`) to specify how the summary is computed.
`auto_range=True` extends the whiskers to the sample extremes for zero IQR.
`notch="asymptotic"` uses the IQR and group size. `notch="bootstrap"` takes
an explicit `notch_seed` and defaults to 1,000 resamples.

`boxplot(summary=BoxSummary(category, q1, median, q3, low, high, ...))`
uses the supplied whisker endpoints. Attach `.means(...)`, `.notches(lo, hi)`,
`.fences(lo, hi)` and `.outliers(category, values, source_rows=...)` to the
summary as needed. Flat columns use `q1`, `median`, `q3`, `low`, `high`,
optional `mean`, `notch_lower`/`notch_upper` and `lower_fence`/`upper_fence`.
Use `notch="supplied"` for supplied bounds. Set `show_means=True` to draw
`ElementRole.MEAN` as a `"point"` or `"line"` with `mean_style`. Use
`fliers="all"`, `"classified"` or `"none"`; `show_fliers=False` conflicts
with an explicit request to draw fliers.

`boxenplot(category=..., value=..., k_depth="tukey")` estimates nested
quantile layers. Other depths are an integer from 1 to 52, `"full"`,
`"proportion"` with `outlier_prop` (default 0.007), and `"trustworthy"`
with `trust_alpha` (default 0.05). `width_method` takes `"exponential"`,
`"linear"` or `"area"`. `show_fliers=False` hides outliers.

Use `boxenplot(summary=LetterValues.from_layers(center_keys, median,
layer_keys, levels, lower, upper, ...))` for separate center and layer
tables. Each level is a probability pair or a `LetterLevel`. For flat
tables use `boxenplot(category=..., level=..., lower=..., upper=...,
median=...)`; repeat each group's median on all its rows. Center IDs
require a separate center table. Both forms support independent outliers
via `LetterValues.outliers(category, values, source_rows=...)`.

Both plot families expose the supplied input under `DataRole.SUMMARY`
and the prepared result via `.stat_result()`. Put series and facet keys on
the summary itself. Recipes rebind outlier IDs with their own observations.

### Marginal rugplots

`rugplot(data=None, *, value=..., side="bottom", length=None, baseline="edge", hue=None, group=None)`
draws one short tick mark (`ElementRole.RUG`) per observation at its original
value (`DataRole.VALUE`) without deduplication or jitter. `value` accepts
numeric, date, instant, duration, categorical, or raw-key columns. `side`
selects `"bottom"` (default), `"top"`, `"left"`, or `"right"` (mapping `value`
to X for `"bottom"`/`"top"` and Y for `"left"`/`"right"`). `length` accepts a
fraction in `[0, 1]` or `"theme"`/`None` to use the active theme's
`sampled_rug_height`; tick length is a layout fraction, distinct from
`line_width` and never a data weight. `baseline` accepts `"edge"` (default) or
a finite perpendicular coordinate. Use `.side(...)`, `.get_side()`, `.length(...)`,
`.get_length()`, `.clear_length()`, `.baseline(...)`, `.get_baseline()`, and
`.clear_baseline()` on the returned `Rugplot` owner.

### Event raster plots (`eventplot`)

`eventplot(data=None, *, time=None, lane=None, event_sets=None, line_offsets=None, line_lengths=None, orientation="horizontal", length=None, hue=None, group=None)`
draws event ticks (`ElementRole.EVENT`) at original observed times without
deduplication or jitter. Pass either flat `time` (single lane without adding a
synthetic `DataRole.LANE`, or multi-lane with `lane=...`) or ragged keyed
`event_sets` (`{key: times}` or `(key, times)` / `(key, table, col)`),
preserving empty lanes, original keys, and per-lane `DataRole.TIME` domains.

### Filled regions (`area`, `ribbon`, `fill_between`)

- `area(data=None, *, x, value, baseline=None, interpolate="linear", orientation="vertical", hue=None, group=None)`
  fills between `value` and a constant (default `0.0`) or observation-aligned
  `baseline` column (`ElementRole.AREA`). Missing (`None`/`NaN`) responses break
  runs; infinite values fail. `interpolate` accepts `"linear"`, `"step_pre"`,
  `"step_post"`, or `"step_mid"` (`"step_mid"` requires a numeric or temporal
  predictor axis).
- `ribbon(data=None, *, x, lower, upper, where=None, orientation="vertical", interpolate="linear", hue=None, group=None)`
  draws an ordered band (`lower <= upper` in original source units;
  `ElementRole.BAND`) without requiring a center curve. Optional `where` binds
  an observation-aligned boolean mask (`DataRole.WHERE`) that selects adjacent
  spans only where both endpoints are `True` without extrapolating crossings.
- `fill_between(data=None, *, x, first, second, condition=None, where=None, orientation="vertical", interpolate="linear", hue=None, group=None)`
  fills between two potentially crossing curves (`ElementRole.AREA`). By default
  all valid intervals are filled; pass either `condition="above" | "below"`
  (splitting linear spans at exact original-unit curve intersections before
  projection, or respecting step boundaries under `step_*`) or `where=mask`
  (mutually exclusive).
`orientation` defaults to `"horizontal"` (time on X, lanes on Y) and also
supports `"vertical"`. Fixed `length` (`None`/`"theme"` or a fraction in
`[0, 1]`) is a style-only extent; `line_offsets` (`DataRole.LINE_OFFSETS`) and
`line_lengths` (`DataRole.LINE_LENGTHS`) are independent per-lane raw quantities
(position and delta units), computing `[center - length/2, center + length/2]`
before display unit conversion. Use `.lane(...)`, `.clear_lane()`,
`.line_offsets(...)`, `.clear_line_offsets()`, `.line_lengths(...)`,
`.clear_line_lengths()`, `.orientation(...)`, `.get_orientation()`,
`.length(...)`, `.get_length()`, and `.clear_length()` on the returned
`Eventplot` owner.

### Dotplots and equal-probability quantile dotplots (`dotplot`)

`dotplot(data=None, *, value=None, centers=None, edges=None, counts=None, quantile_values=None, quantile_probabilities=None, binning=None, bin_width=None, bin_edges=None, bin_closure=None, bin_scope=None, quantiles=None, layout=None, stack_direction=None, dot_size=None, stack_ratio=None, orientation=None, weights=None, weight_kind=None, hue=None, group=None)`
constructs a standalone `Dotplot` (`ElementRole.POINT`) in one of four mutually
exclusive input modes:

- **Sample binned dotplot (`value=...`)**: defaults to per-group Wilkinson
  dot-density (`binning="dotdensity"`) with upward stacking; also supports
  fixed-edge `binning="histodot"` (`bin_width` or `bin_edges`, `bin_closure`
  `"left"` / `"right"`), cross-group `bin_scope` (`"group"`, `"panel"`, `"plot"`,
  or grouping dimensions), independent `position(...)` (`"identity"`, `"stack"`,
  `"dodge"`), and exact nonnegative integer frequency weights
  (`weights=..., weight_kind="frequency"`). Returns `DotplotResult` entries from
  `render_with_results()`.
- **Supplied bins (`centers=..., counts=...` or `edges=..., counts=...`)**:
  draws exact nonnegative integer dot counts without fabricating edges, centers,
  or observation rows; marks use `MemberKey.repeat(...)`.
- **Sample equal-probability quantile dotplot (`value=..., quantiles=k`)**:
  computes `k` equal-probability midpoints `(i + 0.5) / k` (unweighted type-7 or
  nonnegative case/frequency weighted mass generalized inverse), mutually
  exclusive with binning options. Supports `layout="stack" | "weave" | "swarm"`,
  preserving `MemberKey.level(p)` + group identity and returning
  `QuantileDotResult` (`probability_mass == 1 / k`, `sample_count == n`).
- **Supplied equal-probability quantiles (`quantile_values=..., quantile_probabilities=...`)**:
  validates that probabilities form the exact midpoint set `{(i + 0.5) / k}`
  (rejecting arbitrary quantiles or scaled percentages) and returns
  `QuantileDotResult` with `sample_count=None`.

Use `.binning(...)`, `.get_binning()`, `.bin_scope(...)`, `.get_bin_scope()`,
`.quantiles(k)`, `.get_quantiles()`, `.layout(...)`, `.get_layout()`,
`.stack_direction(...)`, `.get_stack_direction()`, `.dot_size(...)`,
`.get_dot_size()`, `.stack_ratio(...)`, `.get_stack_ratio()`,
`.orientation(...)`, `.get_orientation()`, `.position(...)`, `.get_position()`,
`.weights(...)`, `.clear_weights()`, `.get_weights()`, and `.get_weight_kind()`
on the returned `Dotplot` owner.

### Timeline interval plots (`timeline`)

`timeline(data=None, *, start, end=None, duration=None, lane=None, lane_lower=None, lane_height=None, overlap="overlay", hue=None, group=None)`
draws horizontal interval spans (`ElementRole.TIMELINE_SPAN`) from either
`start` + `end` (`DataRole.START`, `DataRole.END`) or `start` + nonnegative
`duration` (`DataRole.START`, `DataRole.DURATION`, preserving the authored
duration role without fabricating an `End` column). `end` and `duration` are
mutually exclusive; reversed intervals and negative durations report their
source row, while zero-duration intervals remain visible and pickable as
instantaneous ticks. Without `lane` or `lane_lower`/`lane_height`, all spans
occupy one implicit categorical lane. Optional `lane` (`DataRole.LANE`) places
spans across categorical lanes in first-seen order; `overlap="overlay"`
(default) draws spans in source order on the lane band, and `overlap="pack"`
assigns deterministic non-overlapping sub-rows independently within each lane
without altering times or affecting other lanes. For explicit per-span vertical
bar extents, pass paired `lane_lower` and positive `lane_height`
(`DataRole.LANE_LOWER`, `DataRole.LANE_HEIGHT`), which are mutually exclusive
with `lane` and `overlap="pack"` and derive Y-axis units from vertical
positioning rather than the horizontal time axis. Use `.lane(...)`,
`.clear_lane()`, `.lane_extent(lane_lower, lane_height)`,
`.clear_lane_extent()`, `.overlap(...)`, `.get_overlap()`, and
`.clear_overlap()` on the returned `Timeline` owner.

### UpSet intersection plots (`upset`)

`upset(data=None, *, membership=None, sets=None, set_keys=None, flags=None, intersections=None, intersection_mass=None, count_mode=None, unit=None, weights=None, source_rows=None)`
constructs an exact set-membership UpSet plot (`PlotKind.UPSET`,
`DataRole.SET_MEMBERSHIP`, `SetMembership`). Inputs support three distinct
domains: indicator rows (`data` + `sets=cols[...]` or `set_keys` + `flags`,
with optional nonnegative `weights` switching counts to physical mass),
supplied exact integer `intersections` (`SetMembership.counts(...)`, never
passing through float), and supplied nonnegative `intersection_mass`
(`SetMembership.mass(..., unit=...)`). Set keys preserve authored order and
typed key identity (for example `1` vs `"1"`). Inclusive supplied domains
require every non-empty subset (and optional `()` for total population) and
invert via exact superset Möbius inversion. Display options
(`.intersection_mode(...)`, `.sort_by(...)`, `.min_intersection(...)`,
`.clear_min_intersection()`, `.max_intersections(...)`, `.include_outside(...)`,
`.include_empty_subsets(...)`, `.missing(...)`) affect display only; marginal
`set_counts`/`set_mass`, `union_count`/`union_mass`, and
`population_count`/`population_mass` in `UpsetResult` (`stat_result()` or
`render_with_results()`) remain exact for the full domain. Use
`.attribute_panel(draw)` to mount aligned attribute sub-panels via `PanelDraw`
(indicator mode projects `s.category("intersection")` and attached columns;
supplied counts/mass reject expansion into synthetic individuals and accept
independent `Plot`s), addressed by `PanelPath.root().upset_attribute(i)`.

### OHLC candlestick and tick plots (`ohlc`)

`ohlc(data=None, *, time, open, high, low, close, style="candle", bar_width=None)`
draws financial open-high-low-close candlesticks (`style="candle"`, emitting
`ElementRole.WICK` and `ElementRole.CANDLE_BODY`) or traditional tick bars
(`style="ticks"`, emitting `ElementRole.WICK`, `ElementRole.OPEN_TICK`, and
`ElementRole.CLOSE_TICK`) at observed continuous numeric or exact temporal
coordinates (`DataRole.TIME`, `DataRole.OPEN`, `DataRole.HIGH`, `DataRole.LOW`,
`DataRole.CLOSE`, plus `DataRole.BAR_WIDTH` when a per-record width column is
bound). Price invariants `low <= min(open, close) <= max(open, close) <= high`
are validated in raw source units prior to display conversion; invalid, null, or
non-finite rows report their original source row identity. Equal open and close
values render as a visible horizontal crossbar, and window or axis-break cuts
never fabricate synthetic end-caps. Use `.style(...)`, `.get_style()`,
`.clear_style()`, `.bar_width(...)` (accepting `MarkWidth` or one of `px=`,
`duration=`, or `data=`), `.get_bar_width()`, and `.clear_bar_width()` on the
returned `Ohlc` owner.

### Calendar heatmaps (`calendar_heatmap`)

`calendar_heatmap(data=None, *, dates, values, week_start="monday", month_borders=True, aggregate=None, timezone=None, locale=None, show_values=False)`
draws exact proleptic Gregorian year-by-week calendar heatmaps (`PlotKind.CALENDAR_HEATMAP`)
from civil dates (`DateValues` / `datetime.date`) or instants (`TimeValues` /
timezone-aware `datetime.datetime`, resolved into local Gregorian civil dates via
explicit `timezone` or the source's display zone) paired with numeric `values`
(`DataRole.TIME`, `DataRole.VALUE`). Each spanned Gregorian year occupies its own
row panel anchored to the nearest `week_start` (`"monday"` or `"sunday"`) on or
before January 1, separating partial-week inactive padding, unobserved in-year
days, observed-missing (`None`) days, true zero values, and empty intermediate
years. Duplicate local dates are rejected by default; pass
`aggregate="sum" | "mean" | "min" | "max" | "count"` to aggregate daily duplicates
(`"count"` drops any measurement unit). Cell identity uses `(year, date)` and
remains invariant under `week_start` changes. Call `render_with_results()` or
`stat_result()` for a `CalendarResult` carrying `dates`, `year`, `week`, `weekday`,
`values`, `states`, `years`, `empty_years`, `year_bounds`, `month_borders`, and
`members(index)`. Use `.week_start(...)`, `.month_borders(...)`, `.aggregate(...)`,
`.timezone(...)`, `.locale(...)`, `.show_values(...)` (and matching `get_*`/`clear_*`
methods) on the returned `CalendarHeatmap` owner.

### Paired scatter and data ellipses

`covariance_ellipse(x=x, y=y, n_std=2)` draws a contour from complete
pairs. For known parameters, pass `center=[0, 0]` and
`covariance=[[4, 0], [0, 1]]` in place of the observations. With the default
multiplier of two, the semi-axes are 4 and 2. A singular covariance can
produce a segment or a point.

For a fitted contour at a probability level, use
`data_ellipse(x=x, y=y, method="norm", level=.75)` or `method="t"` for
a robust fit. Both require at least four complete pairs and positive mass
spanning two dimensions. `method="euclid", radius=3` specifies a distance
in the horizontal difference unit by default. The two axes must then
measure compatible distances or both be unitless.

Sample fits accept `group=` and nonnegative `weights=`. They use the
original measurements. Display units may change by an affine conversion;
a nonlinear unit change would require a new fit. Read each entry's
`value.center`, `value.semi_axes` and `value.members()` in
`plot.render_with_results().results`. A supplied covariance has no
observation members.

### Empirical cumulative distributions

`ecdf(samples=v)` computes the exact empirical cumulative distribution. Equal
values are merged into one jump in a stable sort, and all source rows of a tie
remain members of that jump. `tail="at_or_below"` (default) is the right-continuous
`X <= x` cumulative share; `complementary=True` or `tail="above"` is the strict
right-continuous `X > x` reverse tail; `tail="at_or_above"` is the inclusive
`X >= x` left-continuous reverse tail. `complementary` and `tail` are mutually
exclusive declarations. Use `.get_tail()`, `.get_complementary()` and
`.get_stat()` to read the configuration. `stat="proportion"` (default),
`"count"` and `"percent"` select the vertical statistic.

`weights=` or `.weights(values)` supplies finite nonnegative mass; inspect it
with `.get_weights()` and restore equal mass with `.weights(None)`. For mass `m`
at a jump, cumulative mass `C`, group total `W` and selected population
denominator `D`, ordinary values are `C/D` (or `C` for count), complementary
values are `(W-C)/D`, and `at_or_above` values are `(W-C_previous)/D`; `percent`
multiplies by 100. The complement is always computed from the group's own `W`,
never as `1 - F` against a shared denominator. `.normalization("within_group" |
"within_panel" | "pooled")` and `.normalization(by=[...])` choose `D`. A
positive required denominator must exist; a zero-mass observed group contributes
zero to a positive pooled denominator, while a zero required denominator fails
with its group and option. A non-default normalization scope is named on the
automatic statistic axis unless an explicit `y_label` is supplied.

`result = plot.stat_result()` returns an `EcdfResult` with `.x`, `.mass`,
`.values`, `.tail`, `.stat`, `.denominator`, `.fields`, `.domains()` and
`.members(at, domain=...)`. Unweighted mass is exact integer counts; weighted
mass is numeric with the weight unit. Count remains an exact integer payload
without weights (with a `count` field unit when the x axis is measured);
proportion has unit `1` and percent has unit `%`. `EcdfField.X`, `MASS` and `VALUES`
name the fields, with `GROUP` and `HUE` for grouped and colored curves;
`.fields.values(EcdfField.VALUES)` reads the payload and
`.fields.members(EcdfField.VALUES)` reads each jump's original members. A
grouped or faceted ECDF uses `.stat_result(group=...)` or `render_with_results()`;
`result.denominator` reports the selected count or weight sum.

The line preserves the original x coordinate and converts x display targets with
`x_unit`/`x_target_unit` without swapping the inequality; a decreasing target
reverses the displayed jump order and continuity without changing members.
`y_unit` and `y_target_unit` follow the count mass unit or the dimensionless
probability unit (including `%`); target conversion uses the exact mass ratio
and rounds only the final binary64 value, including strict-tail baselines and
weighted counts. `hide` and style edits affect the line appearance only. A full
recipe stores `input.samples.values` and optional `weights`, plus
`ecdf_normalization`, `ecdf_stat`, and, when set, either a Boolean `ecdf_complementary` or
`ecdf_tail = "at_or_below" | "above" | "at_or_above"`. Replacing data recomputes
the jumps and members; a frozen output and its result are not recomputed.

`stem(data=None, *, position=..., value=..., baseline=None, head="circle", orientation="vertical", hue=None, group=None)`
constructs a `Stem` plot with `DataRole.POSITION`, `DataRole.VALUE`, and
optional bound `DataRole.BASELINE` (when using `Baseline.values(...)`).
`position` accepts categorical, raw-key, numeric, date, instant, or duration
values; duplicate positions are retained. The default baseline is true zero in
the value source unit; nonlinear value scales require an explicit in-domain
baseline. `head="circle"` (default) emits `ElementRole.STEM` and
`ElementRole.STEM_HEAD`, while `head="none"` draws stems only without
`ElementRole.STEM_HEAD`. `orientation="vertical" | "horizontal"` swaps the
displayed axes. `.baseline(...)`, `.clear_baseline()`, `.get_baseline()`,
`.head(...)`, `.get_head()`, `.orientation(...)`, and `.get_orientation()`
configure and inspect these settings; full recipes store `input.records`
(`position`, `value`, optional `position_type`), optional `baseline`,
`stem_head`, and `orientation`.

`errorbar(data=None, *, x=..., y=..., xerr=None, x_minus=None, x_plus=None, x_lower=None, x_upper=None, x_lower_only=None, x_upper_only=None, x_error_unit=None, yerr=None, y_minus=None, y_plus=None, y_lower=None, y_upper=None, y_lower_only=None, y_upper_only=None, y_error_unit=None, arms=None, hue=None, group=None, center="point", caps="theme", arm_order="below_center", arm_color=None, arm_width=None, arm_pattern=None, cap_width=None)`
constructs a two-dimensional Cartesian `Errorbar` plot with `DataRole.X`,
`DataRole.Y`, and one composite `DataRole.ERROR_ARMS` (`ErrorArms` /
`RangeErrors` / `BooleanBinding`). Each error axis selects exactly one of
symmetric (`*err`), asymmetric offsets (`*_minus` + `*_plus`), or explicit
endpoints (`*_lower` + `*_upper`), and at least one axis is required. Only
explicit scalar magnitudes broadcast; length-1 sequences must match the
observation count. Temporal offsets use real `Duration` values and endpoints use
real dates/timestamps/durations; numeric offsets compute endpoints in source
units before unit conversion (separating absolute and temperature-difference
units) and nonlinear transforms. `center` selects `"point"` (default),
`"line"`, `"line_points"`, or `"none"`; `caps` selects `"theme"`, `"none"`, or
a CSS pixel width; `arm_order` selects `"below_center"` or `"above_center"`.
`.interval_selection(..., axis=None | "x" | "y")` supports independent per-axis
selection and `domain="full" | "drawn"`, validating all parent rows before
selection. Window and axis-break clipping emits only visible interval segments
with no fabricated centers, caps, or limit arrows. Element inspection, editing,
and picking distinguish `ElementRole.POINT`, `ElementRole.LINE`,
`ElementRole.ERROR_BAR`, `ElementRole.ERROR_CAP`, and
`ElementRole.LIMIT_MARKER` by both `axis` (`AxisRef.x()` / `AxisRef.y()`) and
`side` (`ElementSide.LOWER` / `ElementSide.UPPER`). Full recipes store
`input.records` (`x`, `y`, `x_error`, `y_error`), optional `errorbar_*` style
fields, and shared or per-axis `interval_selection` / `interval_selections`.

`strip(data=None, *, category=..., value=..., position=None, orientation="vertical", native_scale=False, hue=None, group=None)`
constructs a `Strip` plot with `DataRole.CATEGORY` and `DataRole.VALUE`,
retaining every observation's original identity and row ID (`source_rows`).
`category` accepts categorical, raw-key, numeric, date, instant, or duration
values; with `native_scale=False` (default) positions are placed in discrete
category slots, while `native_scale=True` projects numeric or temporal
positions at their true physical coordinates and units. `position` defaults to
identity (`None`) and accepts `Position` declarations or `"identity"`,
`"jitter"`, `"dodge"`, and `"jitter_dodge"` shortcuts, reusing the common
position and scatter point projection, color, size, label, editing
(`ElementRole.POINT`), and picking pipelines. `orientation="vertical" | "horizontal"`
swaps the displayed category and value axes without changing data meaning;
default jitter and dodge displace along the category axis. `.orientation(...)`,
`.get_orientation()`, `.position(...)`, `.get_position()`, `.native_scale(...)`,
`.point_color(...)`, `.point_size(...)`, and `.labels_at(...)` configure and
inspect the plot; full recipes store `input.records` (`category`, `value`,
optional `category_type`), optional `position`, `native_scale`, and
`orientation`.

`ridgeline(data=None, *, category=..., value=..., series=None, kernel="gaussian", bandwidth="scott", adjust=1.0, native_scale=False, overlap=0.5, normalization="area")`
constructs a `Ridgeline` plot stacking horizontal density profiles along
vertical category or `native_scale` baselines. Supply precomputed profiles with
`ridgeline(curves=profiles)` or `ridgeline(data, category=..., coordinate=..., density=..., series=...)`;
supplied curves are exposed as `DataRole.CURVES` and preserve their own grid
nodes, counts, and densities without re-running KDE or accepting `kernel`,
`bandwidth`, `adjust`, or `grid_scope`. Defaults are `normalization="area"` and
`overlap=0.5` (`0 <= overlap < 1`), keeping
`baseline_spacing / peak_height == 1 - overlap` (relative to minimum positive
anchor spacing under `native_scale=True` without shifting anchors), without
clipping the top ridge or altering scientific densities, grids, divisors, or
counts. `.overlap(...)`, `.get_overlap()`, `.normalization(...)`,
`.get_normalization()`, `.profile_scope(...)`, `.get_profile_scope()`,
`.grid_scope(...)`, `.get_grid_scope()`, `.series_order(...)`,
`.get_series_order()`, `.native_scale(...)`, `.get_native_scale()`,
`.get_profiles()`, and `.stat_result()` configure and inspect the plot. Each
profile emits `ElementRole.DENSITY_FILL` clipped across open `x_breaks`. Full
recipes store `input.samples` or `input.curves` plus `ridgeline_overlap`,
`ridgeline_normalization`, `ridgeline_profile_scope`, optional
`ridgeline_grid_scope`, optional `ridgeline_series_order`, and optional
`native_scale`.

For rectangular heatmaps, `y_labels` accepts literal labels or a bound
categorical column. `highlight_cells` accepts a flat cell-aligned Boolean
variable or a matching rectangle; true adds a highlight outline and keeps the
underlying value visible. The highlight outline is painted inward from the
unchanged cell boundary: its full width runs into the cell and clamps to the
cell when it reaches half the shorter side, so it adds no outward extent and
remains visible on missing cells. The style comes from
`theme.annotations.cells.highlight_outline`; ordinary cell and merged-row
outlines remain centered.

`annotations(False)` on a heatmap hides cell values while retaining their
format and the color guide. See [scientific_composition.py](examples/scientific_composition.py).

## Add observations and supplied comparisons

Use `point_layer(...)` to overlay independent observations. Each call adds
a layer. Supply its own table or direct values; `data=None` means direct
values only. On a line, supply x and y, with optional labels, radius, color,
alpha and legend text. On bars, use category and value, optionally a positioned
series, color and radius. Bar points inherit omitted paint and radius from the
theme and have no separate legend or alpha option.

For reference lines, `guide_horizontal`, `guide_vertical` and `guide_segment`
accept color, width and pattern overrides. They leave data limits intact.
Pass a `Quantity` for a position in a different unit. For example,
`plot.guide_horizontal(Quantity(12, "mm"))` marks 1.2 on a cm axis.
`DataCoordinate.numeric(Quantity(12, "mm"))` exposes `value == 12` and
`unit == Unit("mm")`. A bare `copy_with(value=15)` keeps that unit;
`copy_with(value=Quantity(1.5, "cm"))` sets both fields. Use
`DataCoordinate.numeric(15)` for a new, unqualified coordinate.

### Place scatter points with a function

Import `Position` and `PositionOffset` from `lichtung_plot.plots`. Use
`plot.position(Position.function(f, space="data"))` to move anchors in the
input units before training the axes, or `space="css_px"` to move them
after projection. For example, `lambda c: [(m.anchor[0], 0) for m in c.items]`
doubles each current numeric x coordinate in data space. `m.original` stays
unchanged. Compose with `.then(...)`; on an individual step, `get_function()`
returns the original callable.

`PositionContext.items` follows the panel's input order. Each item exposes
`slot`, `source_rows`, `group_key`, `original`, `anchor` and `ink_radius`.
Inspect `context.ranges` and `context.units`; screen callbacks also have
`panel_size` and `project(x, y)` in panel-local CSS pixels, positive right
and down. Return one `(dx, dy)` per item or use `item.shift` to address
items by slot. For example, on a time x axis with a numeric y axis, use
`item.shift(PositionOffset.duration(delta), PositionOffset.data(0))`.
Keep the views within the call. Export the rendered output to share a plot
that uses a function; a full TOML recipe cannot store executable code.

### Label individual points

Scatter `labels_at(values, *, layout=None, color=None, alpha=None, syntax=None,
repel=None)` accepts a column selector or a list/tuple of strings, Text and
missing entries. Only an explicit syntax parses strings. On Line, use
`point_layer(x=[1], y=[2], labels_at=["x_1"], label_syntax="math")` or the
original `labels=` for literal categories. Read `DataRole.LABELS` on the owning
layer; mixed sequences return `lichtung_plot.data.TextValues`.

For collision avoidance pass `text.LabelRepel` as `repel=` on Scatter or
`label_repel=` on a Line point layer. Set `seed` for repeatable placement.
`leader=None` inherits `theme.annotations.label_leader`. Inspect
`out.layout_report().label_repels` for each label's row, offset, leader,
reason for hiding and conflicting rectangles.

When rebuilding a recipe, check `recipe.bindings()`. Direct label vectors
usually appear as `labels_at` or `points_labels_at`. A `category` requirement
accepts strings or a selected field. For `text_values` use `TextValues` or a
list or tuple containing `Text`. Use `None` for gaps. Strings in that vector
are literal.

### Place comparisons outside the data window

Applicable families expose `significance_attached` and `significance_pairwise`.
They consume caller-supplied p-values,
literal marks or explicitly mapped categories; the renderer performs no tests or
p-value adjustments. Omit `data` to use the retained main source, give an
independent result table positionally or with `data=`, or use `data=None` for
direct values only. Use `facet="site A"` or `facet=(row, column)` for one actual
panel, `split=...` for per-result facet keys, or `split_row=..., split_column=...`
for per-result grid keys. These scope forms are mutually exclusive.
Explicit `target_value`/`left_value`/`right_value`, `mark` and `facet`
select scalar broadcasting;
ordinary length-one variables stay vectors. Targets and facets use raw levels,
not display aliases.

```python
from lichtung_plot import bar
from lichtung_plot.elements import SignificanceLayout

plot = bar(category=["Control", "Treated"], estimate=[1.0, 1.6])
plot.significance_pairwise(left=["Control"], right=["Treated"], marks=[0.04])
brackets = SignificanceLayout(
    placement="outside", order="span_ascending", hide_ns=True,
)
plot.significance_layout(brackets)
```

This reserves a band on the increasing value edge. `hide_ns=True` hides
supplied `ns` marks while preserving the records. `step_px` and
`tick_height_px` override theme spacing. Use `plot.significance_layout(None)`
to reset. Each layout node's `significance` records retain the original
`source_index`, level, line and tips. See [supplied_results.py](examples/supplied_results.py).

### Sample bar statistics

`bar` and `horizontal_bar` with `samples=` accept
`statistic="mean"`, `"median"`, `"sum"`, or `("quantile", q)` with
`0 <= q <= 1`; omission keeps the arithmetic mean. The same bars accept
`error_bar=` with a built-in `ErrorBar` or callable. `statistic(...)` and
`error_bar(...)` replace the raw-sample policies independently after
construction, and `get_statistic()` / `get_error_bar()` read them back,
including callables, without evaluating them. Supplied estimates and intervals
reject these sample-only setters and return `None` from both getters.
Standard error and Student-t error bars require the mean statistic; standard
deviation remains observation spread and percentile intervals remain the
original observation distribution. Bootstrap intervals recompute the selected
statistic on every resample, including sampling-unit bootstrap. A `sum` statistic
uses the same additive-unit validation as stacked bars, rejecting temperature
points and logarithmic levels. Sample `stat_result()` fields report the selected
estimate. Built-in policies are recorded in recipes; a callable summary or
interval policy is readable in-process but cannot be saved to a portable recipe.
Custom summary and interval callables receive a `SampleView` whose
`dimension(GroupDimension.FACET_ROW)` returns row-facet original keys and
`dimension(GroupDimension.FACET_COLUMN)` returns column- and wrap-facet original
keys, or `None` for an absent role, including in each bootstrap draw.

### Supplied bar intervals

`bar` and `horizontal_bar` accept `estimate` with `interval=(lower, upper)`.
For example, `bar(category=["A"], estimate=[20.], interval=([1.], [3.]))`
shows a mean outside its central percentile interval. Each endpoint is a
column or a data selector. All positions must be finite and `lower <= upper`.
Use the separate `lower=` and `upper=` keywords for error bars that must
enclose the estimate. Both forms preserve the supplied values and member
rows in `stat_result()` and omit sample counts.

### Bar extents and directed records

`bar` and `horizontal_bar` accept `height=` (a signed delta from
`baseline=`) and `start=`/`end=` (directed absolute endpoints that reject a
baseline), in addition to samples and absolute estimates. `bar` also accepts
`categories=`, `series_keys=`, and a `heights=` or `estimates=` matrix in
`[category, series]` order. Pass `minus=` and `plus=` matrices of the same
shape for nonnegative distances from each bar end, or `lower=` and `upper=`
for absolute bounds that include that end. With a baseline of 10 and a height
of −3, distances of 1 and 2 give limits of 6 and 9. Each matrix has one
source unit. For temperature readings, specify the distances in temperature
difference units.

For `start`/`end` records or matrix `estimates`, apply `minus` and `plus` at
the original end before converting the two limits. For example, a period of
3 s with distances of 1 s and 3 s spans 2–6 s. Displayed as frequency, the
limits are 1/6 and 1/2 Hz. A distance without a unit inherits the source
axis unit, even if the end column is in milliseconds. Signed heights require
an affine conversion.
Import `DataRole` from `lichtung_plot.data`. Read the original distances
with `plot.data(DataRole.ERROR_ARMS).value.y.get_offsets()` for vertical
bars or use `.value.x.get_offsets()` for horizontal bars.

Width, baseline, intra-group gap and alignment are
independent declarations:

```python
from lichtung_plot.plots import BarSpacing, Baseline, GapUnit, MarkWidth, WidthUnit
from lichtung_plot.data import CellValues

p = bar(frame, category="x", height="h", baseline="b", native_scale=True)
p.bar_width(data="w")          # or slot=..., duration=..., px=..., MarkWidth...
p.baseline(Baseline.values([10., -3.]))  # constant(...) or a bound column/table
p.bar_align("start")           # "center", "start" or "end"
p.spacing(gap=0.25)            # fraction, data=..., duration=..., px=...
p.get_bar_width(); p.get_baseline(); p.get_bar_align(); p.get_spacing()
p.clear_bar_width(); p.clear_baseline()
```

On ordinary grouped bars, `p.position(Position.dodge(x=4.0))` sets the full
group span in original units on a native numeric axis. Use `y` for horizontal
bars, `PositionOffset.slot(0.8)` for a relative span, a `Duration` on a time
axis, or `PositionOffset.px(40)` for screen space. Missing series reserve
slots unless `compact=True`. Select the bound series with
`by=[GroupDimension.SERIES]` or its column name. `p.position("identity")`
overlays series; `p.position(None)` clears the declaration. Read it with
`p.get_position()`. With a fixed span, a width and its padding must fit the
series slot. `spacing("compact")` removes padding.

Scalar controls broadcast; per-cell vectors must be consistent and
`CellValues.keyed(keys=["station", "dose", "arm"], values="w")` supplies an
entity table by original facet, position and series keys. Bound controls are
read back with `plot.data(DataRole.BAR_WIDTH)`, `BASELINE`, and `GAP`
payloads `MarkWidth`, `Baseline`, and `BarSpacing`. Error bars, attached
significance, bar point layers, picking and frozen recipes all use the same
prepared entity center and endpoints. Full recipes preserve the input mode and
control declarations; style recipes transfer only scalar width, spacing and
alignment without moving target baselines.

### Select interval strokes

Use `interval_selection` on point intervals, forest plots, coefficients
with bounds, interactions and ordinary bars in either orientation. Choose
one rule per call. All observations and calculated intervals remain in the
scientific result, including bounds omitted from the drawing.

```python
from lichtung_plot import point_interval

p = point_interval(category=list("abcdef"), estimate=[10.] * 6,
                   lower=[9.] * 6, upper=[13.] * 6)
p.interval_selection(every=2, start=1)
saved = p.get_interval_selection()
p.interval_selection(intersects=(11., 12.), domain="drawn")
p.interval_selection(saved)
p.interval_selection(None)
```

- `every=2, start=1`, `slice=slice(1, 6, 2)`, and `indices=[1, 3, 5]` select
  the same three slots here. Counting starts at zero in input order, before
  facet and category ordering. Add `by="series"` for a separate count per
  series. In an interaction, each observed group and hue pair forms a trace.
- For supplied bounds, `source_rows=[42]` matches an explicit ID.
  `mask="show"` or a Boolean vector selects the true entries. A mask must
  have one non-null entry per observation.
- Sample bars count summary cells in order of first occurrence. Pass
  `cells=[("A", "treated")]` for category A and series treated. Prepend
  the original facet keys when faceted.
- `center=(lo, hi)` tests the estimate. `intersects=(lo, hi)` tests whether
  any part of the arm touches this closed range in the input unit.
  Automatic limits include every valid bound by default. Choose
  `domain="drawn"` to exclude the omitted bounds, or `indices=[]` to hide
  every arm.

### Supplied multi-level intervals (`IntervalBands`)

Use `IntervalBands(levels, lower, upper, *, unit=None)` to supply
pre-computed multi-level bounds (`levels` of length `[k]` in `(0, 1]`,
`lower` and `upper` nullable `[k, n]` matrices). Attach them to a line via
`Line.band_levels(bands, *, unit=None)` or wide/matrix form
`Line.band_levels(levels=..., lower=..., upper=..., unit=None)` (mutually
exclusive), or pass `intervals=bands` to `point_interval(...)` (mutually
exclusive with `lower`/`upper`):

```python
from lichtung_plot import IntervalBands, line, point_interval

bands = IntervalBands(
    [0.5, 0.95],
    [[1.0, None, 3.0], [0.0, 2.0, 1.0]],
    [[3.0, None, 5.0], [4.0, 5.0, 5.0]],
)
p_line = line(x=[1.0, 2.0, 3.0], y=[2.0, 3.0, 4.0]).band_levels(bands)
p_est = point_interval(category=["A", "B", "C"], estimate=[2.0, 3.0, 4.0], intervals=bands)
```

Supply probabilities as fractions (for example, `0.95` for 95%). For a table
with one column pair per probability, pass column selectors in the same order
as `levels`: `plot.band_levels(levels=[0.5, 0.95], lower=["lo50", "lo95"],
upper=["hi50", "hi95"])`. A `None` pair removes that interval only. A line
breaks the band at missing pairs after applying its center gap policy.
`band_levels` rejects a line that already has single bounds; calling `band`
replaces the current band with a single pair of bounds.

`plot.data(DataRole.INTERVALS)` exposes two independent domains (`[k]`
levels and `[k, n]` bounds / wide columns / long-table records) without
fabricating observation `source_rows`.

### Read R² for a constant response

`FitDiagnostics.r_squared` is `float | None`. Equal responses have zero
total variation, so R² is undefined even when every prediction is exact.
The fitted coefficients and residuals remain available. If a downstream
score must be finite, choose a convention explicitly. This example counts an
exact constant fit as 1.0 and otherwise preserves the defined R²:

```python
from lichtung_plot import regression

fit = regression(x=[0., 1., 2.], y=[5., 5., 5.]).stat_result()
r2 = fit.groups()[0].diagnostics.r_squared
assert r2 is None
score = 1.0 if r2 is None else r2
```

## Map opacity to data

Use finite coefficients from 0 to 1. Missing values and Booleans are invalid.

| Meaning | Example |
| --- | --- |
| Constant paint | `plot.point_alpha(fixed=0.5)` |
| One value per row | `plot.point_alpha(values)` |
| One value for the whole layer | `plot.point_alpha(single=col["quality"])` |
| Clear the override | `plot.point_alpha(None)` |

A length-one vector does not broadcast. For wide data, `data.Wide.cells(values)`
addresses expanded cells and `Wide.columns()` uses the generated column keys.
Use `scales.Alpha.keyed`, `.columns` or `.bins` for independent keys or bounds.
Specify fields by raw name or `col[original_key]` for a bound pandas key.

Pick one mapping with `linear`, `log10`, `threshold`, `continuous` or
`categories`. Reuse the result of `get_point_alpha()` or the corresponding
line or fill getter. Mapped values retain the inputs and evaluated mapping;
`get_keyed()` and `get_bins()` expose supplied keys and bounds.
See [alpha_mappings.py](examples/alpha_mappings.py).

For a standalone alpha legend, construct a validated `AlphaMapping` with
`linear(domain, range)`, `log10(domain, range)`, `categorical(entries)`,
`threshold(boundaries, alphas)` or `continuous(domain, evaluated_or_mapper, *,
samples=())`. The continuous table form uses exact evaluated pairs without
interpolation; the callable form eagerly evaluates each sorted distinct domain
or sample coordinate once and retains no mapper. Pass the mapping to
`LegendGroup.alpha(mapping, symbol, *, component=None, title=None, examples=None,
format=None)`; multi-part symbols require a zero-based flattened `component`,
and numeric formatting requires continuous samples or nonempty threshold
boundaries. Ordered sequence inputs reject strings, unordered containers and
iterators, and preserve raw category keys such as `True`, `1` and `"1"`.

## Arrange and align panels

Plot and Canvas configuration methods change the object and return it for
chaining. Use `.copy()` before making a variation. Inserting a plot or child
canvas captures its configuration at that point. Finish editing the child
before insertion or replace the panel to pick up later changes.

### Name a panel or reserve a slot

```python
from lichtung_plot import Canvas, line

chart = line(x=[0, 1, 2], y=[2, 4, 3])
page = Canvas.grid(1, 2).panel(0, 0, chart, name="trend")
page.reserve(0, 1, min_width=140, min_height=80, name="notes")
page.panel("notes", title="Sampling", body="One reading per hour.")
page.panel("trend", chart.copy().title("Response"), overwrite=True)
```

Use `name=` when placing by numeric grid coordinates, reserving a grid slot
or placing freely. Omit `name=` when addressing a slot by name or `PanelPath`.
You can also name an existing anchor with `page.name_panel(0, 0, "trend")`.
Coordinates start at zero. Set `row_span` and `column_span` at the anchor.
Overwriting intersecting panels removes each entire panel, including cells
outside the new span.

### Choose what should line up

For two vertically stacked plots, `page.align("x", ["upper", "lower"])`
lines up their plotting areas. `page.range_group("x", ["upper", "lower"])`
shares limits. These settings are independent.

| Desired result | Setting |
| --- | --- |
| Align the space allocated to siblings, including text or nested canvases | `align(..., box="allocated")` |
| Align one physical edge or the center | `edges="start"`, `"end"` or `"center"`; default `"both"` |
| Align first horizontal text baselines | `align("y", panels, box="allocated", edges="baseline")` |
| Share limits while preserving individual transforms, directions and ticks | `range_group(..., mode="domain")` |
| Share major and minor positions and formatting | `range_group(..., mode="ticks")` |

Alignment needs at least two distinct direct siblings. Start means left or
top even on reversed axes. Every baseline target must have a real baseline.
Inspect `alignments()` or remove one axis's groups with `clear_alignment("x")`.

Range groups also accept complete paths into nested canvases and compatible
secondary `AxisRef` values. Select each occurrence once by its anchor.
Explicit windows must agree. Shared ticks use the tightest plotting span and
require compatible scales, breaks, directions, units and time zones. Use
`clear_range_group("x")` before removing a required panel.

### Size tracks and facets

Use `column_track(index, size)` or `row_track(index, size)` with
`layout.TrackSize.natural()`, `.fixed(px)`, `.weight(w)` or `.minmax(lo, hi)`.
For `.aspect(opposite_index, width_per_height)`, a column gets the referenced
row's height times the ratio; a row gets the column's width divided by it.
Gaps and gutters are excluded. `clear_column_track` and `clear_row_track`
restore ordinary allocation.

`Canvas.split(x_cuts=..., y_cuts=...)` uses ordered CSS-pixel numbers or
`layout.PositionComponent` values. Cuts must stay in bounds and strictly
increasing. Inspect `get_x_cuts()` and `get_y_cuts()` for fractions and
offsets. Both `page.get_recipe()` and `page.get_recipe(scope="layout")`
preserve the cuts of a split canvas.

For facets, `facet_space` accepts `"equal"`, `"by_x_span"`, `"by_y_span"`
or `"by_both"`. `facet_empty("keep")` preserves unobserved grid crossings;
`"drop"` omits them. `facet_shrink(True)` trains automatic positions on
statistical outputs, intervals and required geometry; `False` also includes
raw observations of the same quantity. Pass a Python `bool`.
`get_facet_shrink()` returns `None` when no policy applies, otherwise the
stored or effective `bool`.

### Position and reorder free panels

`Canvas.free()` has no grid. Grid and split canvases can also hold free
panels. Choose one placement form:

- `page.panel(chart, rect=(left, top, width, height))` uses **fractions**.
  Use `layout.LayoutRect.pixels(...)` for a fixed rectangle.
- `page.panel(chart, at=(x, y))` or `page.panel(chart, box=(x, y, w, h))`
  uses **CSS pixels**. These forms also accept a `PlacePoint` or a
  `RectRef`/`BoxTarget`, respectively.
- `page.panel(placement)` takes a complete `composition.Placement`.

`free_panels()` lists panels in paint order. A `rect` of `None` indicates a
placement. Use `get_rect` and `set_rect` for authored rectangles, and
`out.layout_report().rect(RectRef.panel(path))` for the measured result.

`move_free_panels(targets, before=...)` preserves relative order. Alternatives
are `after=`, `to="above"` and `to="below"`. Choose direct siblings and an
anchor outside the selection. `replace_free_panel(path, item)` preserves the
name and path but invalidates old element references. `remove_free_panels(targets)`
retires those paths.

## Attach components to a plot

Use `plot.component(item, side="right", gap=8)` to reserve space beside a
plot. The gap is in CSS pixels. Pass `Text("Note")` for prose: a bare string
here names an image file. Other choices include a `TextPanel`, an `Element`,
a table or detached cell, a legend group, an image or a frozen output.

For a floating component use `at=` or `box=` in place of `side` and `gap`.
A complete `Placement` already supplies its position. Reserved slots belong
to Canvas. Inspect `plot.get_components()` in declaration order. Reattaching
a returned view keeps its target and placement options unless overridden.

On faceted plots, `facet="all"` selects the literal key `"all"`;
`target="all"` broadcasts. Use `FacetCell.single(("N", "all"))` for a
single tuple-valued key. A `PanelPath`, sequence of paths or `PanelSelection`
can target occupied panels. Untargeted grid lines cover all occupied panels.

For a responsive group, use `Element.group(children).layout(layout.BadgeLayout())`
on a Canvas or as a plot component. Put a label directly in the group to
allow wrapping. Group the label with an icon to keep their relative positions
fixed. A custom `layout.ComponentLayout` supplies `intrinsic(ctx)` and
`measure(ctx, constraints)`; use the context only during that call.
Responsive groups may directly contain responsive groups. An ordinary group
cannot wrap a responsive descendant.

## Independent axes

Place a ruler in a Canvas without a data plot. Choose `Axis.bottom`, `top`,
`left` or `right`. Use `values=` for category bands or automatic limits.

### Category bands

Pass a string column directly, including a nullable list or tuple, a NumPy
string vector or a supported pandas or Polars Series. `CategoryValues` holds
literal strings. Use `RawKeyValues` for typed keys, including numbers that
should form bands rather than a continuous scale.

```python
from lichtung_plot import Canvas, Text
from lichtung_plot.coordinates import Axis, CategoryLabelSelection
from lichtung_plot.data import RawKeyValues
from lichtung_plot.formatting import Labels

groups = RawKeyValues("group", [1, None, True, "1", 1])
axis = Axis.left(
    values=groups, category_order=("1", True, 1),
    category_label=[(True, "Flag"), (1, Text.math("x^2"))],
    category_labels=CategoryLabelSelection(every=2),
    labels=Labels(aliases=[("1", "Control")]),
)
out = Canvas.grid(1, 1).panel(0, 0, axis).render()
```

`category_label` takes ordered pairs so Python never merges `True` and `1`
as dictionary keys. `get_category_label(key)` returns just the authored
override. It wins over `Canvas.labels()`, which supersedes the axis's
`labels`. Distinct keys need distinct display text, even for skipped labels.

`get_values()` keeps the source rows, including repeats and nulls.
`get_category_keys()` returns the distinct keys in first-seen order or
the complete `category_order` you supplied. Reversal and label selection
leave these tick indices intact. Selection accepts the same `every`, `offset`
and `endpoints` options as `plot.x_category_labels()`.

### Scientific units on plot axes

Use `x_unit` or `y_unit` to declare what the original numbers measure.
Choose a target to convert measurements on the same axis. Bare limits
capture the current fixed target or, without one, the source unit.

```python
from lichtung_plot import line
from lichtung_plot.data import DataRole
from lichtung_plot.units import Quantity, Unit, UnitRegistry, UnitTarget

plot = line(x=[0., 1.], y=[10., 20.]).x_unit("s").y_unit("mm")
plot.y_limits(0, 20).y_target_unit("cm")  # displays 0–2 cm
assert plot.get_y_target_unit().fixed_unit == Unit("cm")
assert plot.get_y_physical_limits()[1] == (20, Unit("mm"))
assert plot.data(DataRole.Y).numeric().unit.expression == "mm"
plot.overlay(line(x=[0., 1.], y=[1., 2.]).x_unit("s").y_unit("cm"))
```

Calling `y_limits(0, 20)` after selecting cm would set a 0–20 cm window.
Use `y_limits(Quantity(0, "mm"), Quantity(20, "mm"))` to make the window
independent of call order. `UnitTarget.automatic()` uses the training domain;
`domain="visible"` selects the visible range. Passing `None` to a target
setter restores inference. Clearing a source declaration preserves units
attached to the original column. Read the effective unit and explicit limits
from the rendered panel’s `LayoutNode.y_unit` and `y_physical_limits`.
Use `NumericValues.converted("cm")` to produce a separate column with its
original validity mask and source positions.

`UnitRegistry.standard().define("lab_step", Quantity(0.5, "mm"))` returns
a new scope. Pass its `parse("lab_step")` result directly to the plot to
retain the definition. For scalar conversions use `Quantity(20, "°C").to("°F")`;
for repeated conversions use `Unit("°C").converter_to("°F")`. The converter's
`convert` method accepts exact Python integers as well as floats. Use
`Unit("°C").delta()` for temperature differences.

Select physical equivalencies explicitly on each axis or conversion:

```python
from lichtung_plot import line
from lichtung_plot.units import Equivalency

spectral = Equivalency.spectral()
spectrum = line(x=[500., 600.], y=[1., 2.]).x_unit("nm").x_limits(400, 800)
spectrum.x_target_unit("Hz", equivalency=spectral)
assert spectrum.get_x_equivalency() == spectral
```

A 500 nm vacuum wavelength corresponds to 599,584,916,000,000 Hz. The
800 nm endpoint gives the lower frequency. A fixed target is required.
Passing `x_target_unit(None)` clears the target and active relation. Limits
already set in Hz retain the relation needed to recover their wavelengths,
including after a full recipe round trip. To convert a column independently,
pass `equivalency=spectral` to `NumericValues.converted("Hz", ...)`.

Before replacing measured data, inspect the requirements for each role:

```python
from lichtung_plot import line
from lichtung_plot.units import Equivalency, Unit

plot = line(x=[500., 600.], y=[1., 2.]).x_unit("nm")
plot.x_target_unit("Hz", equivalency=Equivalency.spectral())
recipe = plot.get_recipe()
roles = {r.role: r for b in recipe.bindings() for r in b.requirements}
axis = roles["plot.input.xy.x"]
assert axis.source_unit == Unit("nm")
assert axis.target_unit.fixed_unit == Unit("Hz")
assert axis.equivalency == Equivalency.spectral()
```

Here bare replacement numbers are wavelengths in nanometres. When the
original column supplies its own unit instead, `observed_unit` records
that fact and the replacement needs compatible metadata. You can replace
a column in nm with a column in µm. A column in Hz would change the
measured quantity. The spectral relation applies only to the display.
For a group of columns, `observed_column_units` pairs each original
selector with its measurement unit.

A sample recipe also remembers the unit used for the statistic. Here the
instrument switches from millimetres to centimetres between runs. The
10 mm bins still span 1 cm after rebinding.

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues
from lichtung_plot.stats import BinField

first = NumericValues.measured([0., 4., 10., 20.], "mm")
chart = lp.histogram(samples=first).bins(width=10.).x_target_unit("cm")
second = NumericValues.measured([0., 0.4, 1., 2.], "cm")
updated = chart.get_recipe().build({"values": second})
assert list(updated.stat_result().bins.values(BinField.WIDTH)) == [1., 1.]
```

Add local distance guides with `scale_bar`. A bare length captures the current
fixed target or unique source unit; with x in km, `scale_bar(5)` still measures
5 km after `x_target_unit("m")`. Pass a `Quantity` or `unit=` (not both) for a
length independent of the target:

```python
from lichtung_plot import line

profile = line(x=[0., 5., 10.], y=[80., 65., 50.]).x_unit("km").y_unit("m")
profile.scale_bar(5).x_target_unit("m")
profile.scale_bar(500, unit="m", anchor="top_right")
```

`anchor` is `"bottom_left"` (default), `"bottom_right"`, `"top_left"` or
`"top_right"`; only the primary x axis is supported. A scale bar converts
interval magnitudes as differences (a 10 °C interval spans 18 °F), labels the
declared magnitude and unit, and measures one local interval at its corner,
not across a break. It requires a measured numeric x axis and rejects gaps at
the anchor, spans over a break, collapsed endpoints, non-positive lengths,
insufficient room and mappings without a verifiable horizontal inverse rather
than trimming the distance. The segment and full label stay clear of the
visible panel frame: the default 12 CSS px corner inset applies unless a visible
frame stroke reserves its inward half-width plus 2 CSS px (and the segment
includes its own stroke half-width), which moves the anchor inward and
re-projects the length instead of shortening it. Labels shift inward just enough
to fit or the bar fails rather than clipping. `facet` or `target` broadcasts to
selected panels, using each panel's own unit for a bare length and requiring a
`Quantity` to be compatible with every selected panel. Read a bar back from its
element with `get_scale_bar()` (`length`, `Unit | None`, `anchor`); recipes,
frozen replay, remounting and style transfer retain the length.

### Matrix variables and marginal densities

Pass a drawing function to use each panel's measurements. For example,
`matrix(data, variables=cols["x", "y"], diagonal=ecdf, off_diagonal=covariance_ellipse)`
draws each variable's empirical distribution and fits an ellipse to the
complete pairs in each off-diagonal cell. Read `entry.panel` alongside
`entry.value` in `plot.render_with_results().results` to identify the cell.

For marginal plots, `.top(rugplot).right(dotplot, draw_options={"quantiles": 4})`
places the ticks along the horizontal measurement and the four dots along
the vertical measurement. On rebinding, each strip uses the corresponding
column of the new paired data. A separately supplied plot keeps its own
data and row identities.

Use original column keys to set the measurement on both axes of a matrix
variable. For example, a wavelength column can display frequency alongside
a power column in dBm:

```python
import pandas as pd
from lichtung_plot import cols, matrix
from lichtung_plot.layout import PanelPath
from lichtung_plot.units import Equivalency, Quantity, Unit

data = pd.DataFrame({"wave": [490., 500., 512., 532.], "power": [8., 9., 10., 11.]})
plot = matrix(data, variables=cols["wave", "power"])
plot.matrix_unit("wave", "nm").matrix_unit("power", "mW")
plot.matrix_target_unit("wave", "THz", equivalency=Equivalency.spectral())
plot.matrix_target_unit("power", "dBm")
curve = plot.stat_result(panel=PanelPath.root().matrix("wave", "wave"))
assert curve.bandwidth_reference == Unit("nm")
assert curve.display_bandwidth is None
```

`matrix_target_unit("wave", None)` clears the target and relation.
`matrix_unit("wave", None)` removes the explicit declaration and keeps
any column metadata. For `marginal`, use `x_target_unit` for the top
strip and `y_target_unit` for the right strip. A custom power level can
be passed as `Unit.log_level("dB", Quantity(2., "mW"), "power")`.

The kernel is evaluated in the original coordinates. Under a nonlinear
projection, `bandwidth` is still the source width, `bandwidth_unit` is
its interval unit, and the display has no single width. Each density
is converted at its own position. On a dBm axis the density unit is
`Unit("dBm").delta().pow(-1)`.

### Align table columns to a physical X axis

```python
from lichtung_plot import line, table
from lichtung_plot.layout import PanelPath

clock = line(x=[0, 10000], y=[0, 1]).x_unit("ms").x_limits(0, 10000)
labels = table(rows=[["start", "sample", "end"]])
labels.align_columns(PanelPath.root(), positions=[0, 2, 10]).column_position_reference("s")
clock.component(labels, side="bottom")
clock.x_target_unit("s")  # "sample" stays at 2 s, previously 2000 ms
```

For different units in the same table, pass a `Quantity` for each position.
`get_column_alignment()` returns the `(panel_path, axis, positions)` tuple
with the original magnitudes, and `get_column_position_references()` returns
the units in column order.
Bare numbers without a reference use the panel's current coordinates.
`column_position_unit()` accepts a `Unit` or unit string `str` and declares
a literal tick-unit constraint that must match major tick labels when present;
it never converts positions.

### Logarithmic levels and densities

```python
from lichtung_plot.units import Quantity, Unit

air = Unit("dB_SPL_20uPa")
water = Unit("dB_SPL_1uPa")
custom = Unit.log_level("SPL", Quantity(5, "µPa"), kind="rms_sound_pressure")
reading = Quantity(20, "µPa")
assert reading.to(air).value == 0
assert round(reading.to(water).value, 4) == 26.0206
assert air.reference == Quantity(20, "µPa")
assert air.format("unicode") == "dB re 20 µPa"
assert Quantity(50, "µPa").to(custom).value == 20
assert air.delta().log_kind == "amplitude"
```

A level captures a positive linear reference with physical dimensions.
Use `Unit.log_ratio("dB", kind="power")` for a power ratio or
`kind="amplitude"` for an amplitude ratio. Named levels such as `dBm`
carry their own reference. Bare `SPL` needs a reference pressure. Bare
`dBu` is ambiguous. Use `dBu_audio` for voltage relative to 775 mV RMS,
`dBu_field` for field strength relative to 1 µV/m, or `dBµW` for power
relative to 1 µW. Read the original spelling with `expression` and use
`format("unicode")` for a canonical label. Automatic axis titles use the
canonical unit spelling; `plot.y_label(air.format("unicode"))` sets an
explicit title.

Inspect `Unit.family`, `kind`, `dimension` and `symbolic_factors` to identify
the measurement and its remaining dependencies. `contexts` maps conditional
identities to descriptions. `measurements` maps versioned CODATA identities
to immutable `Measurement` records with a source definition name (`unit`),
decimal strings (`nominal`, `standard_uncertainty`) and a rational `exponent`.
A nominal value alone cannot authorize conversion. These factors must cancel.

`Converter.derivative(at)` returns the signed local slope.
`propagate_uncertainty(at, uncertainty)` uses its magnitude for first-order
propagation. Use `convert_density(at, density)` for a continuous density and
`convert_bin_density((lower, upper), density)` for the mean density of a
finite bin. Both take values in the source coordinate. See
`examples/scientific_units.py` for sound pressure plots and a vacuum
spectrum converted from W/nm to W/THz.

### Bind measurements and Arrow columns

Pass a one-dimensional quantity directly, or select a column by its original
key. Selecting a quantity copies the magnitudes, mask and source unit, so
changing the original array later leaves the bound measurements intact.
Keep the source table available for subsequent selectors, such as `.hue("site")`.

```python
import numpy as np
import pint
from lichtung_plot import scatter
from lichtung_plot.data import DataRole

ureg = pint.UnitRegistry()
length = ureg.Quantity(np.ma.array([10, 15, 20], mask=[0, 1, 0]), "mm")
plot = scatter(x=[1, 2, 3], y=length)
assert list(plot.data(DataRole.Y)) == [10, None, 20]
```

The optional producer integrations support these versions:

- **Pint 0.24.4 or 0.26.2**: `Quantity` with a NumPy magnitude, including masked
  arrays. Scale, offset, converter type and dependencies are checked
  for standard units, including metre, second, gram, mole, derived SI units,
  electronvolts, Celsius, Fahrenheit and their differences. A verified Pint
  year of 365.25 days imports as `yr`. Simple positive scale definitions
  such as `lab_step = 0.5 * mm` retain their own registry dependencies.
  Arbitrary converters, fractional powers and redefined standard units fail.
- **Pint-Pandas 0.7.1 or 0.8.0**: `PintArray` or a Series with `PintType`, including
  DataFrame columns. Its storage and `isna()` determine which
  values are available. Data already merged into a missing entry remain missing.
- **Astropy 6.1.7 or 8.0.3**: `Quantity`, masked quantities, `Column`, `MaskedColumn`,
  `Table` and `QTable`. Built-in unit identity is checked for supported SI
  units and integer powers. Use Astropy's `Table.read` or `QTable.read` for
  FITS, ECSV, VOTable (VOUnit) and Astropy Parquet metadata. The plot receives
  the decoded table. Astropy's `ct` means `count` and `AU` maps to `au`.
  Other supported units include `Angstrom`, `pc`, `Jy`, `eV`, and decimal
  prefixes such as `mJy` or `THz`. One mJy is 10⁻²⁹ W m⁻² Hz⁻¹.
  Custom units with a standard unit's name are rejected.
- **PyArrow 22.0.0**: `Array` and `RecordBatch` export Arrow C Data;
  `ChunkedArray` and `Table` export C streams. Numeric, Boolean, UTF-8 and
  dictionary columns preserve logical order, offsets and validity. Timezone-aware
  timestamps and durations retain integer precision. Table cells and row IDs
  preserve large integers.

When plotting Arrow or Astropy integer columns, the numeric values must
fit exactly in binary64, including when you rebind a recipe. For example,
`2**53 + 1` can be a row ID or a table cell, but cannot be a plotted coordinate.

### Recording a unit on an Arrow field

Use the field key `org.lichtung.plot.unit`. The short value `v1:mm` names a
standard scientific unit. The full value also carries custom definitions,
the quantity kind and any logarithmic reference:

```python
from lichtung_plot.units import Quantity, Unit, UnitRegistry

registry = UnitRegistry.standard().define("gauge_step", Quantity(0.5, "mm"))
step = registry.parse("gauge_step")
metadata = {b"org.lichtung.plot.unit": step.to_arrow_metadata().encode("utf-8")}
assert Unit.from_arrow_metadata(metadata[b"org.lichtung.plot.unit"].decode()) == step
```

Pass `metadata=metadata` when constructing the PyArrow field. Keep the
field on a table or record batch and preserve the Arrow schema when writing
Parquet. Extracting just the array discards its field declaration.
An Arrow schema with `Conventions` set to `CF-1.10`, `CF-1.11` or `CF-1.12`
can also use recognized CF field `units`, such as `m s-1`, `kg m-2 s-1`,
`degree_Celsius` or a fixed-interval time coordinate like
`days since 2000-01-01`. An unrelated `units` key alone does not declare a
unit.

For a displayed table, `table.table_field(i).unit` gives the original unit
text. Read `measurement_unit` for the resolved scientific `Unit`, including
custom definitions, or `cf_reference` for a decoded time coordinate. A plain
label supplies neither. Integer cells retain their exact values even if a
floating-point plotting vector would round them.

CF temperatures without a known point or difference role have
`unit.kind == "temperature_unspecified"`. Confirm the role with the data
provider before assigning `temperature` or `temperature_difference` via
`unit.with_kind(...)`. On a Celsius column use
`plot.y_unit("°C").y_target_unit("K")` for readings or
`plot.y_unit("Δ°C").y_target_unit("ΔK")` for differences. A reading of
20 °C becomes 293.15 K. A difference of 20 °C is a difference of 20 K.
A display target alone cannot resolve the missing role.

### Fixed durations and CF time coordinates

```python
from lichtung_plot.data import CfTimeReference, Duration, TimeValues
from lichtung_plot.units import Quantity, Unit

step = Duration.from_ratio(1, 1000, "s")
assert step == Duration.from_unit(1, Unit("ms")) == Quantity(1, "ms").to_duration()
assert step.whole_units("ns") == 1_000_000
assert step.to_quantity("s").value == 0.001

ref = CfTimeReference("ns since 2000-01-01 00:00:00.000000001Z")
times = TimeValues.from_cf("clock", [0, None, 1], ref)
assert times.cf_reference == ref
assert ref.encode_integer(ref.decode_integer(2**63 + 1)) == 2**63 + 1
```

Use integer counts or `from_ratio` for exact input. `whole_units` requires a
whole count. Use fixed linear units such as `yr` (365.25 days). Calendar
`month`, ambiguous `year` and logarithmic levels are rejected. Convert
a level to a linear quantity before taking its duration.
`Quantity` holds a binary64 value. Converting to nanoseconds
rounds once, with ties to even; a nonzero duration that rounds to zero fails.

`TimeValues.from_cf("clock", offsets, units="hours since 2000-01-01",
calendar="gregorian", time_scale="unix")` also accepts the declaration
directly. Integer offsets stay exact. For fractional offsets `decode` and
`decode_ratio` round the final instant to even nanoseconds. An offset that
would disappear at the epoch raises `DataError`. `encode` returns a float
after exact subtraction; `encode_integer` requires a whole offset.

Read `cf_reference` on a time column, its role or component info, or a recipe
binding requirement. For a key vector, `requirement.temporal_type` identifies
a date, instant or duration even when no values are present. Other roles
return `None`. A full CF recipe expects another decoded CF time column.
It keeps the replacement column's own epoch and reference.

CF time uses a fixed-day Gregorian subset. Supported calendars are
`standard`, `gregorian` and `proleptic_gregorian`; `standard` and `gregorian`
apply only after the Gregorian reform, while `proleptic_gregorian` also covers
earlier Gregorian dates. Missing scale uses Unix civil time. UTC/TAI
conversion needs an authoritative offset history and leap-second policy.
Keep other calendar coordinates with their source offsets and metadata.

### Numeric and temporal rulers

Pass `values=` for automatic limits, `window=` for an
increasing pair of endpoints, or both to override the limits while keeping
the observations.

```python
from lichtung_plot.coordinates import Axis
from lichtung_plot.data import Timestamp, TimeValues

start = 1_800_000_000_000_000_000
times = TimeValues.unix_ns("arrival", [start, None, start + 1, start + 11])
clock = Axis.top(values=times)
assert clock.get_options().window is None

first_ns = (Timestamp.from_unix_ns(start), Timestamp.from_unix_ns(start + 1))
detail = Axis.bottom(values=times, window=first_ns)
original = detail.get_values()
assert isinstance(original, TimeValues) and tuple(original) == tuple(times)
```

`values` accepts one quantitative column: a `NumericValues`, `DateValues`,
`TimeValues` or `DurationValues` object, a list or tuple, a one-dimensional
NumPy array or a pandas or Polars Series. Nulls stay in the
snapshot but do not set limits. On a numeric or temporal ruler,
`get_values()` returns the original `NumericValues`, `DateValues`,
`TimeValues` or `DurationValues`, or `None` for a window alone. Even two
observations use automatic limits when passed as `values`.

For a numeric window with exact labels:

```python
from lichtung_plot import Canvas, Text
from lichtung_plot.coordinates import Axis, AxisRef
from lichtung_plot.layout import PanelPath, RectRef
from lichtung_plot.text import TextTarget

ruler = Axis.bottom(
    window=(0, 10), major=[(0, "0"), (2, Text.math("2")), (10, "10")],
    title="Time (s)",
)
options = ruler.get_options()
out = Canvas.grid(1, 2).panel(0, 0, ruler, column_span=2).name_panel(0, 0, "time").render()
anchor = PanelPath.root().panel("time")
frame = out.layout_report().rect(RectRef.panel(anchor))
second = out.text_metrics(TextTarget.tick_label(AxisRef.x(), 1), panel=anchor)
```

`get_options()` reads the immutable declaration. `exact_ticks` retains the
original positions and `Text` labels; it is `None` when using `generation`.
Omit `major` for automatic ticks. For numbers, pass a `TickGeneration` and use the
`axis_in` keywords for `scale`, `reversed`, `breaks`, `format`, `minor`,
`minor_format`, `title`, `visible`, `unit` and `target_unit`. The effective minor
formatter is available through `options.minor_ticks.get_format()`.

Automatic and target tick locators on an unanchored continuous numeric axis
keep ticks clear of visible frame corners when the perpendicular frame side and
tick stroke are visible, including with explicit limits or an explicit maximum
tick count. For outward ticks, the tick center stays at least one tick length
plus half the frame and tick stroke widths from that side; the display domain,
explicit window and mark positions stay unchanged. Fixed tick lists are the
exception: explicit positions keep their authored endpoints. Exact-count,
fixed-requirement/interval, callback, calendar/time, anchored-baseline and
categorical ticks also retain their original endpoint membership.

### Secondary measurements

```python
from lichtung_plot import scatter
from lichtung_plot.coordinates import AxisOptions, AxisRef
from lichtung_plot.layout import PanelPath
from lichtung_plot.units import Quantity, Unit

plot = scatter(x=[1., 2.], y=[15., 25.]).y_unit("°C")
plot.secondary_axis("right", unit="°F")
rain = AxisOptions(unit="mm", target_unit="cm", window=(Quantity(0, "mm"), Quantity(3, "cm")))
plot.secondary_axis("right", independent=rain)
rain_axis = AxisRef.secondary("right", 1)
plot.overlay(scatter(x=[1., 2.], y=[10., 20.]), y_axis=rain_axis)
plot.axis_in(rain_axis, target_unit="m")
assert plot.get_secondary_axis(rain_axis, panel=PanelPath.root()).independent.unit == Unit("mm")
```

`unit=` on a standard secondary axis names its fixed display unit. Use
`equivalency=Equivalency.spectral()` explicitly to show wavelength as frequency.
`factor=` with optional `offset=`, or `transform=UnitTransform...`, installs
a manual relationship. Its `input_unit` retains the primary reference used
when it was installed; `result_unit` describes its output. The three forms
are mutually exclusive. Missing secondary indices raise `DataError`.

`axis_in` accepts `unit`, `target_unit`, `equivalency` and `result_unit`
where applicable. Pass `None` to clear a source, independent target, or manual
result. An independent facet can have its own display target while all rows
keep their source unit. `AxisOptions.physical_limits` records both endpoint
references. `get_secondary_axis` without `panel` reads the original declaration.

### Date and time coordinates

Dates outside years 1–9999 are returned as immutable `data.Date` values.
For example, `data.Date(0, 2, 29).isoformat()` returns `"0000-02-29"`.
Use `data.Date.fromisoformat("-0001-12-31")` or pass a signed year, month
and day. The `year`, `month` and `day` properties are exact. A date works
as a recipe key or axis coordinate without a timezone. Years 1–9999 read
back as `datetime.date` and match the corresponding `data.Date` keys.

Use `datetime.date` or `data.Date` for dates, an aware `datetime` or `Timestamp` for
instants, and `timedelta` or `Duration` for elapsed time. The `window` and
`exact_ticks` properties return `date`/`data.Date`, `Timestamp` or `Duration`, respectively.
Use `major=TimeTicks(...)` for time ticks, or pair typed positions with
`str` or `Text` labels. Numeric scales, breaks, formatters, minor ticks
and result units do not apply.

```python
from datetime import date
from lichtung_plot import Canvas
from lichtung_plot.coordinates import Axis, TimeTicks
from lichtung_plot.formatting import TimeFormat

days = (date(2024, 2, 28), date(2024, 3, 2))
daily = TimeTicks.calendar("day", format=TimeFormat.concise())
ruler = Axis.top(window=days, major=daily, title="Sampling dates")
out = Canvas.grid(1, 1).panel(0, 0, ruler).render()
```

`options.generation` returns the declared `TimeTicks` or `TickGeneration`
(automatic by default). A `TimeTicks.function` locator receives the exact
domain and the placement's `canvas_cell` and `span_pixels`. Instants use
the common zone of the observations (or the endpoints for a window alone),
falling back to UTC unless you override it with `zone=`.

### Show just the marks or borrow another panel's axis

Control the ruler presentation without changing its declaration. Each method
returns a new `Axis`; the original stays unchanged:

```python
from lichtung_plot import Canvas
from lichtung_plot.coordinates import Axis, Ticks

bare = Axis.bottom(window=(0, 10), title="Time")
marks = bare.show_labels(False).show_ticks(True).show_title(False)
assert bare.labels_visible and marks.ticks_visible and not marks.labels_visible

# Standalone major/minor bands keep their own label visibility and the original axis.
band = Ticks.major(bare).show_labels(False)
assert not band.labels_visible and not band.is_minor
assert band.get_axis().get_options().window == bare.get_options().window
page = Canvas.grid(1, 2).panel(0, 0, marks).panel(0, 1, band)
```

`Ticks.major(axis)` works with all axis kinds. `Ticks.minor(axis)` requires
a numeric axis with minor ticks enabled. Independent axes and bands use their
declared side when attached with `plot.component(...)`.

Use `Axis.from_panel("trend", "x")` to follow a placed plot's x axis, or
pass `AxisRef.secondary("right", 0)` for its first right secondary axis.
A single name resolves within the declaring canvas. Use a complete `PanelPath`
to reach a nested source. `get_source()` returns the path and axis reference.
When composing onto frozen output, the first base supplies the axis.

For grid lines use `plot.component(GridLines.major(axis))` from
`lichtung_plot.coordinates`. Category lines follow every band even if labels
are sparse. Minor lines require enabled numeric minor ticks. Grid lines take
neither `side` nor `gap`. Inspect them with `plot.get_grid_lines()`.

## Format numbers and dates

`numeric_format(format, target=...)` changes one display role. Major and
minor tick labels, guide labels, heatmap cells, estimates and totals can use
different formats. Plot, axis, secondary/floating axis, `MinorTicks` and
`LegendGroup` format setters accept `NumericFormat | str | None`, parsing a
string specifier via `NumericFormat.from_specifier(...)`. A unit suffix leaves
the data unchanged.
`NumericFormat.value_function` formats individual values; `.set_function`
sees the set together. Keep any data you need from a callback before it
returns, since its context expires then.

Exact ticks take precedence over generation. `get_x_tick_generation()` and
`get_y_tick_generation()` still return the underlying policy, which you can
reuse on another plot. See [complete_numeric.py](examples/complete_numeric.py).

`TimeFormat.concise()` shares common date and zone information in an axis
note. Set `show_context=False` to keep the necessary fields on the ticks.
The default format is locale-invariant; a supported BCP 47 locale selects
that locale's date and time conventions.

```python
from datetime import date
from lichtung_plot import line
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.formatting import TimeFormat

days = [date(2024, 2, 28), date(2024, 2, 29), date(2024, 3, 1)]
fmt = TimeFormat.concise(locale="fr", context_formats={"day": "Année %Y"})
plot = line(x=days, y=[2., 3., 1.]).x_tick_generation(TimeTicks.calendar("day", format=fmt))
output = plot.render()
```

`formats`, `zero_formats` and `context_formats` override ordinary ticks,
boundary ticks and the note respectively. Each accepts a mapping from
`TimeGranularity` (`year`, `month`, `day`, `hour`, `minute`, `second` or
`subsecond`) to strftime patterns and reads back as an immutable mapping.
Quarter and week steps use month and day formatting. `TimeTicks.elapsed`
and `TimeTicks.function` accept the same format. A plain pattern string is
shorthand for `TimeFormat.pattern(...)`; explicit tick labels are verbatim.

`TimeTicks.calendar("minute", step=15, ambiguous="both", nonexistent="skip")`
keeps both occurrences of a repeated local time and skips missing readings.
For `ambiguous`, choose `"earlier"` or `"later"` to select one occurrence
before clipping, or `"error"` to reject ambiguity. For `nonexistent`,
`"next_valid"` moves to the first valid time on the same date and `"error"`
rejects a gap. Seconds, minutes and hours default to `"skip"`; day and
larger units default to `"next_valid"`. Both omit a wholly skipped date.
`TimeFormat.concise()` shows each repeated reading's actual UTC offset.

Weekly ticks align to the Monday of the opening week. Set `week_anchor`
to a `datetime.date` or `data.Date` to choose a weekday and a fixed starting week. For
example, `TimeTicks.calendar("week", step=2, week_anchor=date(2024, 1, 7))`
keeps the same alternating Sundays when the window changes.

## Move a legend into the grid

Use `Legend.from_panel` to move a Plot's whole legend to another panel.
The Plot keeps its theme, data and number formatting.

```python
from lichtung_plot import Canvas, heatmap
from lichtung_plot.guides import Legend

page = Canvas.grid(1, 2).size(800, 400).panel(0, 0, heatmap(grid=[[10, 17]]))
page.name_panel(0, 0, "profile").panel(0, 1, Legend.from_panel("profile"))
page.name_panel(0, 1, "key")
local = page.render()

page.legend_policy("shared").panel("key", Legend.shared(), overwrite=True)
shared = page.render()
```

A zero-based `(row, column)` or `PanelPath` also selects the source.
The default `"per_plot"` policy uses `from_panel`; `"shared"` uses only
`shared()`. Other requests stay dormant, including both under `"hidden"`.
Place each legend once. Replacing a source updates the next render;
replacing a route restores the usual placement. Previously rendered
outputs keep their original legends.

On an editable Canvas the legend **moves**. Choose one destination per
legend. A free destination can use `at=` for natural size or `box=` for
reflow. A reserved slot works with `Placement(..., slot=RectRef.slot(...))`.
Replacing a grid source at the same anchor updates the next render. Remove a
dependent route before replacing its free source. Removing the destination
restores automatic placement.

On frozen `Output`, composing a legend **copies** it. Repeated composition
adds copies. A flat image has no automatic legend to borrow.

## Independent legend panels

Use a `LegendGroup` for a colorbar or literal keys in a Canvas grid. It needs
no data plot and stays independent of any shared legend.

### Colorbars

For a colorbar, give the scale its own domain or pass `domain=` to
`LegendGroup.colorbar` (accepting `ColorDomain` or a `(min, max)` tuple, as do
`ContinuousColorScale` and `ComponentColorScale`); an automatic scale without data validates and applies
the supplied domain without changing the original scale. An existing scale
domain may be omitted or passed equal (checked without re-running callbacks),
while a conflicting domain raises `DataError` directly. Values increase upwards
by default (`"vertical"`) or to the right (`"horizontal"`).

```python
from lichtung_plot import Canvas, NumericFormat, Text
from lichtung_plot.guides import LegendGroup
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ColorDomain, ContinuousColorScale
from lichtung_plot.text import TextTarget

scale = ContinuousColorScale.diverging(0, domain=ColorDomain(-2, 6))
bar = LegendGroup.colorbar(
    scale, title=Text("Temperature change"), orientation="horizontal",
    format=NumericFormat(suffix=" °C"),
)
out = Canvas.grid(1, 1).panel(0, 0, bar).name_panel(0, 0, "change").render()
anchor = PanelPath.root().panel("change")
center = out.text_metrics(TextTarget.guide_number(0, 1), panel=anchor)
```

`format=None` uses the default numeric formatting. A set formatter sees the
complete tick set for each placement, with `context.owner.canvas_cell`
identifying its anchor. Query an optional explanation with
`TextTarget.guide_explanation(0)`. Frozen output queries do not call the
formatter again. Vertical colorbar numbers center on each tick's first-line
visual center; horizontal colorbar labels share a common top-aligned first line
below the bar. Colorbar ticks point outwards by default. Automatic layout
can skip crowded labels. Text metrics and picking retain the source tick
indices, so the visible indices can have gaps. Use `with_ticks(...)` to
request fixed positions when you need a particular tick.

Color keys use the field name and display unit. A `Labels` alias replaces
the field name. Unnamed data and plain matrices contribute no placeholder
title. To hide the heading and free its space, use `color_label(None)`.
Use `color_label("")` to reserve one blank line instead.

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues

dose = NumericValues.measured([1., 2.], "Gy", name="Dose")
heat = lp.heatmap(x=["A", "B"], y=["Day 1", "Day 1"], fill=dose)
automatic = heat.render()                    # Dose (Gy)
no_heading = heat.color_label(None).render()
renamed = heat.color_label("Dose on day 1 (Gy)").render()
```

The same title applies to each component of a multi-component key. Pass
`layout=TextLayout(alignment="start")` or `"end"` to change the default
center alignment. For shared guides, use the same text, style and layout on
every contributing plot. Numeric labels stay visible when the title is hidden.

A single vertical heatmap bar matches the cell array by default. Use
`heatmap_fraction` in `(0, 1]` to center a shorter bar, or `None` for the
compact `minimum` and `preferred` lengths in label em. Required labels
can increase the minimum. `thickness` is independent of other legend keys
and defaults to one label em. Set `colorbar_tick_direction` to `"inward"`,
`"outward"`, `"both"` or `None` (numbers only).

```python
import lichtung_plot as lp
from lichtung_plot.layout import RelativeSpacing
from lichtung_plot.scales import ContinuousColorScale, Normalization

theme = lp.Theme.publication()
bar = theme.legend.gradient_lengths.copy_with(
    heatmap_fraction=0.75, thickness=RelativeSpacing(1.2),
)
legend = theme.legend.copy_with(gradient_lengths=bar, colorbar_tick_direction="both")
scale = ContinuousColorScale.sequential(normalization=Normalization.log(10.0))
heat = lp.heatmap(grid=[[1., 10.], [25., 100.]]).size(640, 420)
heat.theme(theme.copy_with(legend=legend))
heat.continuous_color_scale(scale.with_ticks([1., 10., 100.]))
out = heat.render()
```

Heatmaps and standalone bars adapt the default numeric labels to the bar length.
Explicit formats, control points and custom normalization functions keep a stable
set. Compact channel keys keep the endpoints and any interior center by default.
`with_ticks(count=5)` requests five equally spaced data values including the
ends; a single tick marks the midpoint. Explicit positions use the scale’s
reference unit and must increase strictly within its domain. For bins, choose
a subset of boundaries or keep all boundaries by default. Format values with
`heat.color_label_format(...)`. A whole-set formatter receives the selected
values and the full domain even when both endpoints are omitted.

Numeric points use darker default gradients than cells. When a heatmap and a
beeswarm share a colorbar, both use the point gradient. To use the same light
end as a standalone heatmap, pass
`gradient=lp.Theme.publication().color_scales.sequential` to
`ContinuousColorScale.sequential(...)`. An explicit gradient on the scale
overrides the theme. All contributors to a shared colorbar must agree on the
final gradient and tick settings. For shorthand scale configuration,
`categorical_color_scale(...)` accepts a `QualitativePalette` or
`CategoricalColorMap` directly, and `continuous_color_scale(...)` and
`PixelData.scalar(...)` accept a `SequentialGradient` directly
(`DivergingGradient` still requires an explicit `center`). General color inputs
accept `Color | OpaqueColor | str` (hex `#RRGGBB`/`#RRGGBBAA` or namespaced
`css:`, `xkcd:` or `crayon:`), while opaque palette, map, stop and gradient
roles accept `OpaqueColor | str` and reject translucent alpha.

### Swatches

To choose three colors, use `QualitativePalette.named("tableau10").sample(3).colors`.
Call `QualitativePalette.named_ids()` for the complete tuple of built-in names
(`okabe_ito`, `tableau10`, `seaborn:deep`, `seaborn:muted`, `seaborn:pastel`
and `seaborn:colorblind`). Sampling a fixed palette requires enough entries
for all categories. `hls(n)` and `husl(n)` both default to `hue=0.0`,
`saturation=0.7` and `lightness=0.55`.

For a strip of adjacent colors, pass a `QualitativePalette` or an ordered
sequence of colors. Omit `labels` for a plain strip, or supply one string
or `Text` per color. The optional `title` accepts `str` or `Text`.
`cell_size` fixes the square side in CSS pixels.

```python
from lichtung_plot import Canvas, Color, Text
from lichtung_plot.guides import LegendGroup
from lichtung_plot.scales import QualitativePalette

preview = LegendGroup.swatches(QualitativePalette.hls(5))
strip = LegendGroup.swatches(
    ["#3B6FB6", Color(208, 128, 66, alpha=0.8)],
    labels=["A", Text.math("B_2")], title="Palette", orientation="vertical",
    cell_size=32,
)
frame = Canvas.grid(1, 2).panel(0, 0, preview).panel(0, 1, strip).render_for_picking()
```

The default order runs left to right; vertical strips run top to bottom.
For a visible tile, `hit.guide.index` is its original zero-based position
and `hit.guide.color` is the supplied RGBA. Transparent tiles keep their
positions but yield no hit.

### Check color separation and contrast

```python
from lichtung_plot.scales import CvdSpec, QualitativePalette, contrast_ratio
from lichtung_plot.style import OpaqueColor

red, blue = OpaqueColor(255, 0, 0), OpaqueColor(0, 0, 255)
sample = QualitativePalette.extendable([red, blue]).sample(5)
view = CvdSpec.deutan(0.5)
preview = sample.simulate_cvd(view)
closest = sample.min_perceptual_distance(cvd=view)
white = OpaqueColor(255, 255, 255)
ratio = contrast_ratio(preview.colors[0], white)
```

Use the actual category count. For sequential or diverging gradients use
`gradient.sample(9).simulate_cvd("deutan")`, or put selected `gradient.at(t)`
colors into `QualitativePalette.fixed(...)`. The preview is a new fixed palette.
`min_perceptual_distance()` compares original samples; `cvd=` compares simulated
samples. The result is `(OKLab distance, i, j)` with the first zero-based pair
on ties, or `None` for one color. Repeated colors may give distance zero.

`"protan"`, `"deutan"` and `"tritan"` accept `severity=` in `[0, 1]`
(default 1, zero for identity). `"grayscale"` uses linear luminance.
Omit `severity` for grayscale and for a complete `CvdSpec`. Its `mode` and
`severity` are read-only. `contrast_ratio(fg, bg, backdrop=white)` composites
in linear RGB. A translucent `bg` requires an opaque backdrop.

To inspect a full colorbar, marks and labels, use
`out = plot.render()` then `out.simulate_cvd(view, matte=white, scale=1)`.
It accepts the same options as `out.pixels()` and returns a `PixelBuffer`.
The matte is composited before simulation. With residual transparency,
the preview preserves alpha and the eventual viewing background is unknown.
The plot and frozen output retain their original colors.

### Custom keys

`LegendSymbol.combine` draws parts from back to front:

```python
from lichtung_plot import Canvas, Color, Text
from lichtung_plot.guides import LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.layout import PanelPath
from lichtung_plot.style import LinePattern, PointShape
from lichtung_plot.text import TextTarget

orange = Color(208, 128, 66, alpha=0.8)
treatment_key = LegendSymbol.combine([
    LegendSymbol.line(orange, width=2, pattern=LinePattern.short_dash()),
    LegendSymbol.point(orange, shape=PointShape.triangle_up(), radius=4, outline=None),
])
keys = LegendGroup.entries([
    LegendEntry("Control", LegendSymbol.fill(Color.hex("#3B6FB6"))),
    LegendEntry(Text("Treatment"), treatment_key),
], title="Sample")
page = Canvas.grid(2, 1).panel(0, 0, keys, row_span=2).name_panel(0, 0, "key")
out = page.render()
anchor = PanelPath.root().panel("key")
treatment = out.text_metrics(TextTarget.guide_entry(0, 1), panel=anchor)
```

Omit the first color or pass `None` to use the Canvas theme. Built-in point
shapes are the closed filled shapes `circle`, `square`, `diamond`,
`triangle_up`, and `triangle_down`, the open stroke shapes `plus`, `cross`,
and `asterisk`, and the closed hollow shapes `hollow_circle`, `hollow_square`,
`hollow_triangle_up`, and `hollow_diamond`, accepted as strings or via the
matching `PointShape.<name>()` constructors; `PointShape.path(...)` supplies a
custom marker. Built-in shapes share equal-optical-weight outer extents aligned between
filled and hollow twins: `circle`/`hollow_circle` use outer radius `1.00 * r`,
`square`/`hollow_square` use outer half-side `0.90 * r`,
`diamond`/`hollow_diamond` use outer axial half-extent `1.20 * r`, and
`triangle_up`/`triangle_down`/`hollow_triangle_up` use outer circumradius
`1.35 * r`. Open stroke and
hollow markers draw with `fill="none"`, category-colored strokes of width
`max(1.5, 0.30 * r)` CSS px (round caps for open strokes, inset mitered
contours for hollow polygons), and omit the backdrop halo outline. The same
names work for `plot.point_shape(...)`, `Element.point_shape(...)`,
`LegendSymbol.point(...)` and `InteractionStyle`. A point inherits its marker outline; ordinary point
keys use opaque paint rather than the theme's mark alpha, while an explicit
`Color` alpha or fixed alpha is preserved and mapped alpha appears in alpha
guide sections instead of the symbol key. `fill()` uses the theme bar body,
while `fill(color)` alone is a plain swatch. Set `outline=None` to disable a
stroke, or supply `lichtung_plot.theme.PointOutlineTheme` for a point and
`lichtung_plot.theme.OutlineTheme` for a fill. Point radius is a positive
integer in CSS pixels. Lines accept `LinePattern` values or the built-in
pattern names; gap paint is not supported. Line handles span twice the key
width (2em by default), while point, fill, swatch, continuous-guide, image and
callback-built keys use the key width. Key centers follow the first line's
visual center, keeping multi-line labels aligned to the first line and row
baselines consistent.

For a custom drawing, `LegendSymbol.build(callback)` calls a no-argument
function returning an `Element`. A single `LegendEntry` or bare `LegendSymbol`
can also occupy a panel directly.

### Combine legend groups

Use `Legend.groups([...])` to stack independent `LegendGroup` sections in
one panel in declaration order. Each section keeps its own orientation,
title, labels and callbacks; shared callback objects and equal colorbar
domains are still evaluated separately for each section. Sections are
separated by `theme.legend.spacing.section_gap` (default 1.5 legend-label em),
independently of `title_gap`, which remains the gap between a section title and
its body; adjust it with `copy_with(section_gap=RelativeSpacing(...))`.
Omitting `section_gap` or passing `None` to `LegendSpacing(...)` uses 1.5 em.

```python
from lichtung_plot import Canvas, Color, Text
from lichtung_plot.guides import Legend, LegendGroup
from lichtung_plot.scales import ColorDomain, ContinuousColorScale

colors = LegendGroup.swatches(
    ["#3B6FB6", Color(208, 128, 66, alpha=0.8)],
    labels=["A", "B"], title=Text("Palette"),
)
scale = ContinuousColorScale.diverging(0, domain=ColorDomain(-2, 6))
bar = LegendGroup.colorbar(scale, title="Change", orientation="horizontal")
page = Canvas.grid(1, 1).panel(0, 0, Legend.groups([colors, bar]))
out = page.render()
```

`legend.source` returns the tuple of groups, the source selector for a
borrowed legend or `"shared"`.

## Edit automatic legends

Each `plot.legend_content(...)` call replaces the previous plan. Call it
without arguments to restore automatic generation. `canvas.legend_content`
applies only to the shared legend. Inspect either with `get_legend_content()`.

- Use `prepend=` or `append=` for independent `LegendGroup` sections.
- Use `edit=` for ordered changes to the original automatic legend.
  `LegendAnchor.before(ref)` and `.after(ref)` identify gaps in that original
  order. `LegendEdit` can insert, remove, move (`move_to`), update a label
  or symbol, or replace an item.
- Use `replace=` alone to specify the complete order. Mix authored groups
  with `LegendRef` selections. Use lists or tuples for multiple items;
  generators and sets do not supply an indexable sequence.

For a plot with a temperature colorbar, keep the bar and follow it with
the `keys` group above by matching the raw field and domain:

```python
from lichtung_plot.guides import LegendRef

temperature = LegendRef.group("colorbar", field="temp", domain=(1.0, 9.0))
plot.legend_content(replace=[temperature, keys])
```

A reference needs the plot's automatic legend. It cannot resolve inside
a standalone legend or a prepended or appended group. Choose `"entries"`,
`"swatches"`, `"colorbar"` or `"alpha"`. Use either `field` or ordered
`fields`. Narrow a match with `.entry(value)`, `.entry_pair(pairs)`,
`.alpha_sample(raw)` or `.alpha_interval(lo, hi)`.

For example, `LegendRef.group("alpha", field="score", target="fill",
unit="bin", domain=(0.0, 10.0))` addresses a continuous fill scale.
A domain is a finite ordered tuple; equal endpoints are allowed for colorbars
only. Omit `domain` for an alpha interval.

## Read guide hits

For each hit from `frame.hit_test(x, y)`, read `guide = hit.guide`. It is
`None` for an element hit. Otherwise `hit.panel` identifies the destination
panel, including for a moved legend. Indices refer to the complete guide
before hiding or clipping: `guide.section` is the zero-based section, and
`guide.index` is the zero-based key ordinal in that section (or the source
tick or bin for colorbars). Use `guide.kind` to select the applicable fields:

| `guide.kind` | Fields |
| --- | --- |
| `"swatch"` | `color` is the original RGBA `Color`. |
| `"symbol"` | `part` is the zero-based paint order in the flattened key (back to front), including transparent parts. `color` is the fill or line RGBA and `outline` is the outline RGBA or `None`. |
| `"image"`, `"custom"` | `part` is the zero-based paint order in the flattened key (back to front); `color` and `outline` are `None`. |
| `"colorbar_tick"` | `value` is the original float, before scaling or label formatting. |
| `"colorbar_bin"` | `lower` and `upper` are the original boundaries, `closed` identifies the included endpoints, and `color` is the bin's RGBA `Color` before compositing. |
| `"axis_tick"` | `section` is `None`. Read `axis`, `is_minor`, `index`, `value`, `numeric_operand` or `category_key`. |

For a bin, `closed` is `"left"`, `"right"`, `"both"` or `"neither"`,
describing which endpoints belong to the bin.

## Customize themes and measure text

`with Theme.context(theme): ...` sets the default for new figures in that
Python context. Each new figure captures the current theme when constructed.
A new asyncio task inherits the context at task creation. `asyncio.to_thread`
propagates the context when its coroutine runs. For a thread pool, use
`copy_context().run` from `contextvars` when you need explicit propagation.
Plot, Canvas and Faceted expose separate `theme` and `default_theme` slots
with matching getters; either can be cleared using `None`. A child without an
explicit theme inherits its parent's effective theme before considering its
own default. Copying and publishing use the already captured configuration.

`Theme.publication()`, `Theme.nature()`, `Theme.science()` and `Theme.chi()`
return complete appearance presets; a preset selects appearance, not page
width. `theme.for_reading(context)` returns a new theme with absolute sizes for
text roles, pen widths, point radii and tick lengths in the `"paper"`,
`"screen"`, `"presentation"` or `"poster"` reading contexts; other names
raise `ValueError`. It keeps palette, typefaces, weights, patterns, visible frame
sides and optional mark visibility unchanged. Contexts assign absolute sizes,
so reapplying or switching never compounds them; later role edits take
precedence, font-relative spacing follows its resized role while fixed pixel
spacing stays fixed. Recipes record the reading context and subsequent edits.
See [Portable Theme declarations](../../specs/03_THEME_SYSTEM.md#portable-theme-declarations).

Theme values are immutable. Derive a leaf with `copy_with` and replace it
in each parent. Omitted fields keep their values and sources. Supplying
a mark property, palette or gradient fixes it even when it matches the
preset. `None` disables an optional field. For example, to add a legend
frame and heatmap cell outlines:

```python
from lichtung_plot import Color, Theme
from lichtung_plot.layout import RelativeSpacing
from lichtung_plot.theme import LegendFrameTheme, OutlineTheme

base = Theme.publication()
frame = LegendFrameTheme(
    fill=Color(255, 255, 255, alpha=0.8),
    outline=OutlineTheme(color=Color(200, 200, 200), width=1.0),
    radius=RelativeSpacing.ratio(2, 11),
)
outline = OutlineTheme(color=Color(255, 255, 255), width=0.5)
cells = base.marks.cells.copy_with(cell_outline=outline, missing_row_outline=outline)
theme = base.copy_with(
    legend=base.legend.copy_with(frame=frame),
    marks=base.marks.copy_with(cells=cells),
)
```

Ordinary, grouped and stacked bars in both orientations, histogram bins,
waterfall bars and their automatic swatches omit outlines by default; add
outlines via `theme.marks.fills.bodies.bar_body`, `histogram_bin` or
`waterfall_bar` using `DataOutlineTheme.fixed(OutlineTheme(color=..., width=...))`
from `lichtung_plot.theme`. Uncertainty marks keep their own strokes.

#### Beeswarm measurements and breaks

`beeswarm(category=groups, value=measurements)` packs points along each
category track. Use `.x_scale("log10")` for positive measurements that span
several orders of magnitude. An open `x_breaks` interval hides points in its
interior. Hidden points take no packing space and the remaining points keep
their original row identities.

#### Staged Waterfall (`waterfall`)

`waterfall(...)` retains the legacy single-series cumulative signature
`waterfall(data=None, *, category, delta, base)` and adds the staged mode
`waterfall(data=None, *, category, value, measure, series=None, base=0.0)`:

- `measure`: a sequence of `WaterfallMeasure = Literal["relative", "absolute", "total"]`
  or a real data column validated strictly against those three spellings.
- `value`: per-stage difference values (`total` rows may be `None`; `relative` and
  `absolute` rows require finite values).
- `series`: optional categorical grouping (also configurable via `.series(...)`) with
  independent running balances and dodged sub-bands per stage.
- `base`: scalar `float` (default `0.0`) or per-row numeric baseline column (also
  configurable via `.base(...)`); every row in the same series must share one unique
  finite baseline.
- Display controls: `.connectors(bool)`, `.terminal_total(bool)` (defaults to `True`
  for legacy delta mode, `False` for staged mode), and `.direction_cues(bool)`.
- Data role & scientific result readback: `DataRole.CATEGORY`, `DataRole.VALUE`,
  `DataRole.MEASURE` (`tuple[WaterfallMeasure, ...]`), optional `DataRole.SERIES` and
  `DataRole.BASELINE` (never forging `DataRole.DELTA` in staged mode); `stat_result()`
  reports `WaterfallField.CATEGORY`, `SERIES`, `MEASURE`, `VALUE`, `BASELINE`,
  `START`, `END`, and `BALANCE` with exact per-series `SourceMembers`.

An open break on the measurement axis splits a crossing bar into visible
pieces. The running balance still includes the full contribution. A connector
at a hidden balance is omitted.

#### Stage Funnel (`stage_funnel`)

`stage_funnel(data=None, *, stage, value, series=None, encoding="width", connectors=False, show_values=False, percent_labels=None)`
draws quantities in stage order (`plots.StageFunnel`, `PlotKind.STAGE_FUNNEL`).
Keep the axes linear and continuous so the widths or areas retain their
proportions.

- `stage`, `value`, and optional `series` bind discrete raw keys (`DataRole.STAGE`,
  `DataRole.SERIES`) and nonnegative additive quantities (`DataRole.VALUE`) without
  merging distinct raw keys by display text or inventing missing stages. Rebounds and
  zero stages are preserved; duplicate `(series, stage)` pairs, negative/nonfinite/null
  values, null keys, empty input, non-additive physical units, and contradictory
  per-series stage orders under `Observed` order fail explicitly.
- `encoding`: `StageFunnelEncoding.WIDTH` (`"width"`, default) makes horizontal stage
  width strictly proportional to quantity; `StageFunnelEncoding.AREA` (`"area"`) solves
  true 2D frustum trapezoid areas proportional to quantity (including zeros, rebounds,
  and large-magnitude exact normalization).
- On-demand display controls: `.connectors(bool)`, `.show_values(bool)`,
  `.percent_labels(denominators)` with `StageFunnelDenominator`
  (`"initial"`, `"previous"`, `"total"`, evaluated within each series; `"previous"` is
  absent at the first stage of a series or after a zero stage), and independent
  `.value_format(...)` (`"stage_value"`) and `.percent_format(...)` (`"stage_percent"`).
- Element roles & readback: emits `ElementRole.FUNNEL_STAGE`, `ElementRole.CONNECTOR`,
  and `ElementRole.DATA_LABEL` addressed by `MemberKey.stage(...)` (and series group
  when bound). Use `stat_result()` or read the `plots.StageFunnelResult` from
  `render_with_results().results[0].value`
  (`encoding`, `stages`, `series`, `values`, `ratio_to_initial`, `ratio_to_previous`,
  `ratio_to_total`, `top_widths`, `bottom_widths`, `heights`, `area_shares`, `domains`,
  `members`).

`typography.annotations.panel_tag` is a separate text role from `panel_text`.
When constructing `AnnotationTextRoles(...)`, omit `panel_tag` or pass `None`
to initialize it from `panel_text`. Later edits keep the two roles independent.
Explicit `plot.panel_tag(text, corner=...)` identifiers and automatic
`Canvas.auto_panel_tags(PanelTagSequence.lower_alpha(...))` tags use
`panel_tag`, so restyling ordinary corner notes does not restyle panel
identifiers. Built-in presets use bold panel tags; `None` clears automatic tag
rules.

`TickTheme` owns tick `stroke`, positive integer `length`, and four independent
directions: `x_major_direction`, `x_minor_direction`, `y_major_direction` and
`y_minor_direction`. Each accepts `"outward"` (default), `"inward"` or
`"both"`: outward extends away from the data area toward the labels, inward
extends into the data area, and both splits the total tick length evenly across
the spine centerline. Directions apply to standard primary and secondary x and
y axes, including top/right and axis panels; labels stay outside the plot and
ticks are not clipped to the data area. Floating axes keep their independent
`tick_side` control. Fixed/exact tick positions stay unchanged (and keep their
authored endpoints). Change one direction with
`ticks.copy_with(x_major_direction="inward")`.

`title_alignment(alignment)` and `subtitle_alignment(alignment)` choose
`"start"`, `"center"` or `"end"`. A title or subtitle whose alignment is
`"center"` (the built-in default) on an ordinary single plot or embedded Canvas
child plot centers on the actual scientific plot area and clamps to stay
complete within its post-inset span; long headings wrap. `"start"`/`"end"`,
explicit text anchors or offsets, Canvas root headings, captions and complex
compositions remain relative to the content span.

### Edit a formula or locate a run

Plain strings treat dollar signs literally. Use `Text.math` for a formula
body or `Text.from_markup` for explicitly marked prose.

```python
from lichtung_plot import Text
from lichtung_plot.text import TextRun

rate = Text.from_markup("Rate $a$", syntax="mathtext", alt="old rate")
updated = rate.replace_run([1], TextRun.math("b", alt="new variable"))
assert updated.source == "Rate b" and updated.alt is None
assert rate.markup_source == ("mathtext", "Rate $a$")
water = Text.runs(["H", TextRun.subscript("2"), "O"])
```

Paths index declaration children from zero. `get_markup_span(path)` and
`get_character_span(path, byte)` locate original UTF-8 byte ranges; a changed
run invalidates the enclosing markup and its positions. A local paint edit
preserves descriptions, while a change in meaning clears dependent descriptions.
Use `run.copy_with(font_size=12)` for fixed CSS pixels or `relative_size=1.2`
for a multiple of the parent size. `run.style` exposes only explicit overrides.

### Check a label before placing it

Use `Text.measure(*, style=None, bounds=None, cancel=None)` to measure standalone
text, including mixed prose and formulas. The base `TextTheme` defaults to
`Theme.publication().typography.composition.body`
(the TextPanel body), even with explicit bounds. The text's own style replaces
the base. Each supplied maximum intersects the corresponding `TextLayout`
limit. Without a width limit only mandatory breaks start new lines.

```python
from lichtung_plot import Text
from lichtung_plot.text import TextBounds, TextRun

note = Text.runs(["Peak: ", TextRun.plain("42", relative_size=1.2), "\nControl"])
metrics = note.measure(bounds=TextBounds(max_lines=2))
assert metrics.line_count == 2
assert metrics.first_baseline == metrics.lines[0].baseline
```

For a label with a fraction under a radical, select an installed math family
on the formula run. This example uses DejaVu Math TeX Gyre. The fraction adds
height to the label while the surrounding words stay on one baseline.

```python
from lichtung_plot import Text
from lichtung_plot.text import TextRun

rms = TextRun.math(r"\sqrt{\frac{a^2+b^2}{2}}", math_family="DejaVu Math TeX Gyre")
label = Text.runs(["RMS: ", rms])
line, = label.measure().lines
print(line.advance, line.baseline, line.ink_bounds.height)
```

`math_family` defaults to the surrounding font stack. A font can cover
ordinary letters yet lack the parts needed for a tall radical. If measurement
reports a missing construction, choose a suitable installed math font and
measure the revised label.

For a long formula, `Text.math(r"a+\allowbreak b+c")` offers a break after
the first plus. To allow breaks after either plus, use
`Text.math("a+b+c", math_breaks="binary")`. Both `Text.math` and `TextRun.math`
accept `"explicit"` (the default), `"relations"`, `"binary"` and
`"relations_and_binary"`. The last three add outer operator boundaries to
the explicit ones. Use `copy_with(math_breaks="relations")` to change the
policy without rewriting the formula. A width limit lets the paragraph
choose among these breaks; `wrapping="no_soft_wrap"` disables them.

### Find text after rendering

`out.text_metrics(target, panel=path)` measures the placed occurrence.
Use the complete `PanelPath` for nested panels. `page_ink_bounds` precedes
clipping; `visible_bounds` encloses surviving ink. A line's `page_baseline`
gives two `(x, y)` endpoints in CSS pixels from the output's top left.

| `TextTarget` | Which index to use |
| --- | --- |
| `column_header(i)`, `row_header(i)` | Starting track of the header. |
| `facet_strip(i)` | 0 for a single or combined strip; row 0 and column 1 for split strips. |
| `panel_annotation(i)` | Declaration order, including hidden notes. |
| `tick_label(axis, i)`, `minor_tick_label(axis, i)` | Original position, before thinning. Major and minor indices are separate. |
| `guide_entry(section, entry)` | Position after merging keys. Query shared Canvas legends at the root. |
| `element(ref)` | Select a row with `ref.row_id(id)` or `ref.row_slot(index)`. |

## Reuse recipes and rendered figures

### Replace data or keep only the layout

```python
from lichtung_plot import Canvas, line
from lichtung_plot.recipe import Recipe

trend = line(x=[0., 5., 20.], y=[1., 2., 3.]).title("Response")
recipe = trend.recipe("trend.toml")
later = Recipe.read("trend.toml").build(
    {"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]}
)
later.svg("later")
later.apply_style(trend.get_recipe(scope="style"))
page = Canvas.grid(1, 1).panel(0, 0, later, name="trend")
layout = page.get_recipe(scope="layout")
filled = layout.build().panel("trend", later)
out = filled.render()
data = out.encode("png", width=960)
```

Recipes retain original selections, plot configuration and named input
requirements without serializing observation rows. `Recipe.read`,
`Recipe.template`, `check` and `run` use the same TOML recipe format. Local
CSV/TSV, JSON, NPY/NPZ and Parquet readers require no optional provider.
Explicit memory inputs replace the corresponding default file source.

For CSV/TSV, `add_binding` and `set_binding_source` accept `schema` and
per-column `null_values` dictionaries keyed by plain `str` or `int`. Use
positions for headerless files and repeated headers. Build a table-backed
recipe, then point its `"data"` binding at a small headerless CSV in a
temporary directory so the example never touches files in the current
directory:

```python
import tempfile
from pathlib import Path

import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import DataRole

frame = pd.DataFrame({"time": [0, 1], "depth": [10., 12.]})
recipe = lp.scatter(frame, x=lp.col["time"], y=lp.col["depth"]).get_recipe()
assert [binding.name for binding in recipe.bindings()] == ["data"]
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp) / "readings.csv"
    path.write_text("0,10\n1,NA\n2,14\n", encoding="utf-8")
    recipe.set_binding_source(
        "data", path, has_header=False,
        schema={0: "u16", -1: "f64"}, null_values={-1: ["NA"]},
        key_map={"time": {"index": 0}, "depth": {"index": -1}},
    )
    recipe.check()
    built = recipe.build()
    assert list(built.data(DataRole.Y)) == [10., None, 14.]
    built.svg(Path(tmp) / "readings.svg")
```

Positions start at zero and count back from the current width when negative.
`"0"` selects a unique original header named `0`. Names and positions can
mix, but each dictionary must address a physical column at most once.
Boolean keys and subclasses of `str` or `int` are rejected. A list of
strings in `null_values` applies to every column. File options refer to
the original columns before `key_map`. Use `recipe.check()` to validate
the selected values against the declared types.

To apply appearance alone, use `target.apply_style(Recipe.read(path).style())`.
This also works for `facet_series` and portable `facet_map` draws. Function
draws cannot supply portable styles. A full recipe can capture plot insets,
floating components and legend routes such as `Legend.from_panel("trend")`.
Use `recipe.bindings()` to see which inputs you need to supply when rebuilding.

### Describe a figure and inspect reading order

Use `alt_text(str_or_text)` on a plot or canvas to describe what readers should
notice. `get_alt_text()` returns the author's `Text`, or `None`. For a faceted
plot, describe the group on the plot. For a separate `Faceted` collection,
describe its source plots or the enclosing canvas.

```python
import lichtung_plot as lp

plot = lp.scatter(x=[1, 2, 3], y=[2, 1, 4]).title("Daily rates")
output = plot.alt_text("Rates dip on day two and peak on day three.").render()
report = output.accessibility()
print(report.root.label, report.root.alt_text)
nodes = report.nodes
for index in report.root.children:
    print(nodes[index].role, nodes[index].label)
```

The read-only `AccessibilityReport` in `lichtung_plot.output` comes from this
render. Its `nodes` tuple is indexed by occurrence; follow each node's
`children` indices for reading order. Use `report.cell_headers(index)` for
the header indices of a table cell. A node's `issue` flags known gaps such
as an unlabelled image. `omitted_markers` counts scatter markers represented
in aggregate. With `render_with_results().output`, series summaries give each
requested result domain's shape, group and statistic, including histogram
`bin_stat`. Domain sizes can overlap and should not be added as row counts.

Set `page = output.publication_page()` to inspect the drawing operations.
`page.accessibility()` reads the same report. For each `index, item` in
`enumerate(page.items)`, `page.item_node(index)` returns the matching node
index or `None` when an operation has no corresponding accessibility node.

`output.publication_report(spec, *, cancel=None)` checks a frozen output at a target width
without repeating layout or scientific callbacks. A
`PublicationSpec` is independent of theme and reading context:
`PublicationSpec.nature(1)` and `nature(2)` select 89 mm and 183 mm widths with
a 170 mm maximum height; `science(1)`, `science(2)` and `science(3)` select
57, 121 and 184 mm respectively. `chi(1)` and `chi(2)` select ACM CHI `sigconf`
widths 3.42 in (86.868 mm) and 7 in (177.8 mm);
`custom(width_mm)` accepts a finite positive, representable width. Read `preset`,
`columns` (`None` for custom), `width_mm`, `width_in` and `max_height_mm`; use
`spec.width_mm` with `.size(width, height, unit="mm")` to lay out directly at
final size. Invalid column counts or widths raise `DataError`. `PublicationSpec`,
`PublicationReport`, `PublicationFinding`, `PublicationCoverage` and
`PublicationSite` are exported from `lichtung_plot.output`.

```python
from lichtung_plot import scatter
from lichtung_plot.output import PublicationSpec

spec = PublicationSpec.science(2)
output = scatter(x=[0, 1], y=[2, 4]).size(spec.width_mm, 70, unit="mm").render()
report = output.publication_report(spec)
print(report.spec.preset, report.spec.width_mm, report.final_height_mm, report.scale)
print(report.sample_width_px, report.sample_height_px, report.max_pixel_contrast)
print(report.ordinary_text_min_pt, report.min_marker_pt, report.min_raster_dpi)
for finding in report.findings:
    print(finding.severity, finding.check, finding.message)
```

Nature main figures and CHI start with `dpi=450.0`, Science and custom
widths with `dpi=300.0`. All start with `raster_width_px=None`,
`transparent=False`, `matte=None`. Use `spec.copy_with(...)` to change
these read-only properties. Either a positive finite `dpi` or an integer
`raster_width_px` from 1 through 4294967295 replaces the sampling choice.
Giving both non-`None` values raises `DataError`. Omitting both preserves the
choice. `None` clears the corresponding mode when active; use
`spec.copy_with(dpi=None, raster_width_px=None)` to disable sampling in
either mode. `transparent=True` removes native paper before sampling; `matte`
accepts `style.OpaqueColor` or a fully opaque `Color` and reads back as an
`OpaqueColor`. Use `matte=None` to clear it.

DPI applies to the final physical width. The report rounds both axes to the
nearest pixel, with ties up; a fixed pixel width rounds the proportional
height up. For a final 89 × 57 mm figure, Nature defaults to 1577 × 1010 pixels.
`spec.copy_with(dpi=300)` or `PublicationSpec.custom(89)` gives 1051 × 673 and
`raster_width_px=1051` gives 1051 × 674. Sampling is subject to the same
limits as `pixels` and shares the report's `cancel` token.

`report.sample_width_px` and `report.sample_height_px` give the actual grid.
`report.non_opaque_pixel_count` counts all pixels still needing a backdrop.
If this count is zero, `report.max_pixel_contrast` is the luminance contrast
ratio between the darkest and lightest pixels. A value below 3:1 gives a
`mark_contrast` advisory. A higher value gives no assurance of local contrast.
If any pixel needs a backdrop, the ratio is `None` and the report gives a
limitation. When sampling is disabled, all four properties are `None`.

Use `report.local_coverage(check)` with `"text_contrast"`, `"mark_contrast"`,
`"mark_visibility"`, `"color_scale"`, `"color_separation"` or `"guide_match"`
for occurrence/scope counts (`measured`, `unknown`, `disabled`, `invisible`),
the `partial` subset of measured entries, and `attempted_sites`,
`measured_sites` and `weak_sites`; only `"source_values"` returns `None`.
For pixel checks (`"text_contrast"`, `"mark_contrast"`, `"mark_visibility"`),
these are local observations of finished pixels, including outlines or
interiors where supported; unsampled or unattributed regions remain
unchecked. Turning off sampling still allows static clipping, overpaint and
color-scale findings. The 4.5:1 text and 3:1 mark screens are review
thresholds, not certification.

For a local finding, `finding.site` is a `PublicationSite` with `item`,
`position_css_px`, and the optional accessibility `owner`, `panel`
(a `PanelPath`), `role`, `layer` and `placement`. `reason` identifies the
condition; `affected` and `checked` count occurrences in that owner group.

`report.local_coverage("color_scale")`, `report.local_coverage("color_separation")`
and `report.local_coverage("guide_match")` count static color mapping scopes
with measured evidence (and `partial` when bounded sampling applies) or unknown
coverage, even if sampling is off. `color_scale` checks periodic seams and exact
adjacent bin colors. `color_separation` evaluates normal, CVD and grayscale OKLab
separation for categorical, binned, diverging and component scopes over the
effective viewing backdrop, honoring bound auxiliary cues and reporting
`unknown_backdrop` when `transparent=True` has no `matte`. `guide_match`
compares composited mark and bound guide key colors in OKLab, reporting
`mark_guide_appearance_mismatch` for visible shifts and
`independent_alpha_ambiguity` when an independent data-mapped opacity channel is
bound. Static color findings use `finding.scale_scope` for the panel, layer,
channel, nearest placement and figure owner where known, and have no pixel sites.
The representative position may describe clipped or unresolved geometry
rather than a sampled pixel. Whole-page bounds and unrelated findings have
no local site.

The report evaluates the frozen page scaled proportionally to the target width
without changing it. It exposes `spec`, `source_width_mm`, `source_height_mm`,
`final_height_mm`, `scale`, text bounds (`min_text_pt`, `max_text_pt`,
`ordinary_text_min_pt`, `ordinary_text_max_pt`, `panel_tag_min_pt`,
`panel_tag_max_pt`) with counts (`text_run_count`, `panel_tag_count`,
`math_run_count`), stroke bounds (`min_stroke_pt`, `max_stroke_pt`) and
`stroke_count`, marker bounds (`min_marker_pt`, `max_marker_pt`) and
`marker_count`, `min_raster_dpi`, `max_raster_dpi`, `raster_image_count`,
`external_svg_count`, and font counts (`font_count`, `embeddable_font_count`,
`subsettable_font_count`). Marker size is the larger of the width and height
of the marker shape before adding an outline. A shadow or a separate outline
does not add to the marker count. Each fixed image contributes the lower of its
horizontal and vertical DPI to the reported range. An advisory gives the number of
images whose resolution depends on the export DPI. The report accounts for
nested transforms and clipping. It flags measurements that may be incomplete
because of non-uniform scaling, partial clipping, math, unclassified paths,
pattern tiles, unknown text roles or external SVGs. Findings have
`severity` (`"warning"`, `"advisory"` or `"limitation"`), `check` (covering
height, text size, panel tags, math, strokes, markers, raster resolution, font
embedding, transforms, clipping, path classification, unknown roles, whole-page
and local contrast, visibility, color scale, color separation, guide match and external SVGs), optional `measured` and `unit` (mm, pt, ppi,
ratio or oklab), and `message`;
`has_warnings` and `has_limitations` summarize them. Nature and
Science apply preset heuristics (Nature: 170 mm height, 5–7 pt ordinary text,
8 pt bold lowercase tags, 0.25–1 pt strokes; Science: 5 pt minimum text, 10 pt
bold uppercase tags, 0.5 pt minimum stroke, 6 pt markers and 300 PPI rasters);
Nature advises checking photographs below 300 PPI where applicable and
the main-figure export checklist from 300 to under 450 PPI.

CHI asks for vector diagrams and sets a 300 PPI minimum for bitmap diagrams
when vectors are impractical. The report cannot classify bitmap content.
Below 300 PPI, one advisory explains this conditional minimum and the
ACM TAPS recommendation of more than 300 PPI. At 300 PPI, only the TAPS
advice remains. Above 300 PPI there is no resolution finding. The library
chooses 450 DPI for CHI sampling.

`min_raster_dpi` depends only on fixed images at final placement and remains
available without sampling. Fixed raster findings use `unit="ppi"`.
Threshold comparisons allow for floating-point roundoff in placement;
`measured`, `min_raster_dpi` and `max_raster_dpi` retain the original values.
Custom widths impose no publisher thresholds. Absent measurements
and zero measured mark counts indicate missing evidence. Findings assist
human review and do not certify publisher, typographic or font-licence compliance.

To carry that description into a publication, use the same frozen output:

```python
output.svg("rates.svg")
output.pdf("rates.pdf", tagged=True, text="embedded")
```

In the SVG, a reader can follow the references to the title and description.
The PDF has a structure tree for reading order and selectable text. You can
request either feature separately. Review the exported PDF with your target
reader before making a PDF/UA conformance claim.

### Send a figure to a file or a stream

`preflight()` validates a configuration. `render()` freezes one scene. Direct
publication calls on a plot each render again, so reuse one `Output` for
consistent callback results across formats. Choose one PNG sizing option:
`dpi`, `width`, `height` or `scale`. Plots and their frozen outputs default
to 300 DPI. A `Composite` built on a flat image defaults to source size.
`png_preview` uses source dimensions without density metadata.

`out.save_with(path, format)` selects a device explicitly. A matching suffix
is kept, ignoring case. Otherwise the default suffix is appended:
`out.save_with("trial.v2", "pdf")` writes `trial.v2.pdf`. Use the same
format names with `encode` and `write_to`.

| Format | Default suffix | Also accepted |
| --- | --- | --- |
| `jpeg` | `.jpeg` | `.jpg` |
| `tiff` | `.tiff` | `.tif` |
| `svgz` | `.svgz` | `.svg.gz` |
| `rgba` | `.rgba` | `.raw` |
| `html` | `.html` | `.htm` |
| `pictex` | `.tex` | |
| `pgf_bundle` | `.zip` | |

For other built-in single-figure formats the suffix is a dot followed by the format
name. `Pages` and `Frames` use `zip` for an ordered image archive.

For example, you can save a PDF for print and send the same figure to
an image processing program as a portable pixmap:

```python
from io import BytesIO
from lichtung_plot import line

out = line(x=[0, 1, 2], y=[1, 4, 2]).render()
out.pdf("response")
stream = BytesIO()
out.write_to(stream, "ppm", width=960, transfer="srgb", maxval=1023)
assert stream.getvalue().startswith(b"P6\n")
```

PPM needs an opaque background. It uses BT.709 by default. Select
`encoding="p3"` for readable decimal samples. For a transparent image,
`out.save_with("overlay", "bmp", transparent=True)` keeps alpha in a
32-bit bitmap when needed. `out.encode("sgi", compression="rle")` returns
the four color and alpha planes in a single SGI file. These three formats
start at source size. Use `width`, `height` or `scale` to resample.
BMP also accepts `dpi` to set the sampling resolution and record print density.

For a notebook, `lichtung_plot.output.mime_bundle(out, include=["image/png"],
png_scale=2)` returns display data and metadata at twice the pixel density.
When both SVG and PNG are allowed, the notebook display uses SVG up to
2 MiB and PNG above that size.

For a custom device, see [the PostScript mask printer](examples/mask_printer.py)
for a byte writer and [the borrowed Cairo context](examples/borrowed_cairo.py)
for `draw_to`. Only the Cairo example requires `cairocffi` and a local Cairo library.

### Change one page in a saved report

A book keeps the figures you gave it. You can revise a single page
without changing other occurrences of the same figure. Save the recipe
to reuse the layout and page order.

```python
from lichtung_plot import Drawing
from lichtung_plot.output import Pages
from lichtung_plot.recipe import LayoutTarget, Recipe

summary = Drawing().size(480, 320).title("Overview")
detail = Drawing().size(640, 480).title("Detail")
book = Pages([summary, detail, summary]).bookmark(2, "Overview")
book.replace(0, Drawing().size(480, 320).title("Revised overview"))
book.recipe("report.toml")

report = Recipe.read("report.toml")
layout = report.run(action="layout", layout_target=LayoutTarget.page(1))
report.set_output(action="pages", output="report.pdf")
report.run()
```

`book.page(2).render()` prepares the original overview alone. Page
numbers start at zero. If a recipe declares a name, pass it as a string,
even if it consists only of digits. A page supplied as a rendered
`Output` or `Composite` needs that frozen figure as a binding when
rebuilding the recipe. Use `report.bindings()` to find its key.
A frozen page can be published again but has no editable layout.

### Include PiCTeX pictures in LaTeX

Use a `Drawing` with black ink on white paper. Load `pictexwd` in
the LaTeX preamble and include the result with `\input{plates.tex}`.
Each occurrence keeps its own size. The first picture below is one inch
wide and the second is two inches wide.

```python
import lichtung_plot as lp
from lichtung_plot.output import Pages

def bar(width):
    mark = lp.Element.rect(8, 16, width - 16, 3).transform("figure_px")
    return lp.Drawing().size(width, 72).add(mark.fill(lp.Color(0, 0, 0)).stroke(False))

out = bar(96).save_with("bar", "pictex", text="document")
book = Pages([out, bar(192)])
book.save_with("plates.tex", "pictex")
```

A multi-picture file contains consecutive pictures. Insert any page breaks
in the calling document. For RGB or white overpainting, load `xcolor`
and pass `mode="color_package"` to
`save_with`, `encode` or `write_to`. The default is `mode="pure"`.
Labels use the document font; printable ASCII such as `%_#` is escaped
automatically. Image assets, partial opacity and rotated text fail with
a page and item diagnostic. Choose PDF for figures that need those marks.

### Send independent pages as images

Give each occurrence its own destination, including repeated pages.
Use a ZIP when the recipient needs one file or one binary stream.

```python
import io
import lichtung_plot as lp
from lichtung_plot.output import Pages

a = lp.Drawing().size(96, 72)
b = lp.Drawing().size(144, 96)
book = Pages([a, b, a])
book.write_sequence(["first", "second", "again"], "png", scale=1)
book.archive("plates", format="png", scale=1)  # plates.zip
raw = book.encode("zip", image="svg", preserve_text=True)
book.write_to(io.BytesIO(), "zip", image="svg", preserve_text=True)
book.save_with("vector.zip", "zip", image="svg", preserve_text=True)
```

`archive` takes `format=`. For the `"zip"` device, choose the inner
format with `image=`. Both default to PNG. Pass single-image options
alongside that selector and use `cancel=` for the whole operation.
Independent images cannot carry document bookmarks.

Read `manifest.json` version 1 in `items` order, even if the ZIP directory
lists members in a different order. Each occurrence records its relative
`name`, `width`, `height`, `unit`, `mime` and `sha256`. Pages have no
duration. A failed named archive preserves the previous file. A writer
may have accepted a prefix; inspect `OperationError.effect` for `StreamPrefix`.

`write_sequence` accepts an ordered iterable of paths. `%` is literal.
Before the first replacement, the renderer checks the count and detects
aliases after suffix completion and parent resolution. Each replacement
is atomic. If a later page fails, earlier files remain installed. Inspect
`lichtung_plot.errors.SequencePartial` on `OperationError.effect`:
`installed` is the ordered tuple of completed paths, `failed_index` is
zero-based and `failed_path` includes the suffix. `OperationError.error`
retains the underlying exception.

### Send a preview and keep a print copy

For a small preview, choose a pixel width and a JPEG quality. Keep the
full figure for a higher-resolution TIFF, or publish a lossless WebP when
fine lines and transparency matter on the web.

```python
from lichtung_plot import line
from lichtung_plot.output import Pages

morning = line(x=[6, 8, 10], y=[9, 12, 16]).title("Morning")
evening = line(x=[18, 20, 22], y=[17, 14, 12]).title("Evening")
out = morning.jpeg("preview.jpg", width=640, quality=85)
out.webp("morning", lossless=True, transparent=True, width=960)
Pages([out, evening]).tiff("readings.tif", dpi=300, compression="lzw")
```

JPEG needs an opaque canvas. If your image has transparent edges, pass
`matte=Color(255, 255, 255)` with `Color` from `lichtung_plot` to print
them on white. WebP and TIFF preserve transparency by default. Pass
`matte` to apply a background to every frame or page. A lossless WebP takes
no quality setting. TIFF compression changes the file size without changing
the samples.

### Compare measurements over time with `Frames`

Water temperature rose by 3 °C at each of five river sites. If you let
each month fill its own vertical range, the curves can look identical.
Pass the configured plots to `Frames` together so the change stays visible.

```python
from lichtung_plot import line
from lichtung_plot.animation import Frames
from lichtung_plot.data import Duration

sites = [1, 2, 3, 4, 5]
jan = line(x=sites, y=[2, 4, 3, 6, 4]).title("January").size(480, 320)
feb = line(x=sites, y=[5, 7, 6, 9, 7]).title("February").size(480, 320)
series = Frames([(jan, 0.2), (feb, Duration(350_000_000))])

first, second = series.render()
assert (first.duration_ns, second.duration_ns) == (200_000_000, 350_000_000)
frames = Frames([first, second])
```

For physical axes, set a common target such as `y_target_unit("cm")` or
`y_target_unit(UnitTarget.automatic())` on the plots. With shared domains,
automatic selection uses observations from all configured frames. Each
axis that needs an equivalency must explicitly select it on its own plot.
`series.domains("per_frame")` allows each figure to select its own unit.
Inspect the effective units on the rendered layout nodes. A `TimedOutput`
keeps the units and projection of that particular render.

Each pair gives a figure and a positive display time. You can also append
an existing `ConfiguredFrame` or `TimedOutput` without passing another duration.
For example, `Frames([first]).push(second)` adds the second frame in place
and returns the same sequence. Integers and floats denote seconds; floats
round to nanoseconds. Use `Duration` for an exact integer number of
nanoseconds. A time that rounds to zero fails. Here the
picture cuts directly to February at 0.2 s and stays there for 0.35 s.

For exact rational seconds, pass `fractions.Fraction` to either `Frames`
or `TimedOutput`. Configured and frozen frames both expose the exact
`duration_fraction` and a floating-point `duration`. Reading `duration_ns`
raises `DataError` if the hold includes a fractional nanosecond.

```python
from fractions import Fraction

clip = Frames([(jan, Fraction(1, 30)), (feb, Fraction(1, 30))])
assert clip.render()[0].duration_fraction == Fraction(1, 30)
clip.apng("clip.apng")
clip.mp4("clip.mp4", fps=Fraction(30000, 1001))
```

Use `Fraction(1, 30)` directly. The float `1 / 30` rounds to a hold that
APNG cannot represent. In TOML the corresponding settings are
`duration = "1/30s"` and `fps = "30000/1001"` for video.

`Frames` captures each configuration at insertion. The defaults,
`.domains("shared")` and `.layout("fixed")`, pool corresponding automatic
axis ranges and align plotting areas, allowing room for labels across the
sequence. If labels cannot fit, enlarge the figures. Use `.domains("per_frame")`
for independent ranges or `.layout("per_frame")` for independent placement.

`series.render()` freezes the plots together. Reusing the resulting
`TimedOutput` objects in `frames` keeps that layout for every export below.
For a still, use `second.output.svg("february.svg")`. Already rendered
figures keep their original axes. If you mix a configuration and a frozen
output, select both per-frame policies before rendering:

```python
mixed = Frames([(jan, 0.2), second])
mixed.domains("per_frame").layout("per_frame")
```

#### Share an offline player or an animated image

```python
frames.html("inspect.html", playback="frames")
frames.html("present.html", playback="video", video="webm", loop_count=3)
frames.apng("river.apng", loop_count=3)
frames.gif("river.gif", loop_count=0)
frames.webp("river.webp", lossless=True)
frames.avif("river.avif", lossless=True)
```

`frames.apng` accepts `.apng` (the default) or `.png`. Animated AVIF
accepts `.avif` (the default) or `.avifs`.

Open either HTML file directly in a browser. The player starts paused and
includes its media, playback controls and script. The default `"frames"`
mode embeds individual PNGs. Choose `"video"` to embed one silent WebM
or MP4 stream; the browser must support the chosen codec. For transparent
WebM, check that the browser also supports VP9 alpha. Seeking to 200 ms
in the PNG player selects February. Screen refresh and decoding can limit
how precisely a browser displays short frames.

For HTML and animated images, `loop_count` counts complete passes. The
default is one, `3` plays the sequence three times (1.65 s here), and `0`
repeats indefinitely. For a simple palette image choose GIF. Use APNG for
lossless full color, or try animated WebP or AVIF where readers support
them. Omit `quality` when requesting lossless WebP or AVIF.

The encoder must be able to represent the delays. GIF needs whole
hundredths of a second and WebP needs whole milliseconds. APNG stores
seconds as a fraction whose reduced numerator and denominator must each
fit in 16 bits. A one-nanosecond hold is valid in `Frames` but fails APNG
export. Keep the same pixel dimensions across frames for animation.

#### Export a silent video

```python
frames.mp4("river.mp4", codec="h264", fps=20)
frames.webm("overlay.webm", codec="vp9", transparent=True, alpha="preserve")
frames.mkv("samples.mkv", codec="ffv1", pixel_format="bgra8", transparent=True)
frames.mov("edit.mov", profile="prores_4444", transparent=True, alpha="preserve")
```

MP4/H.264 needs opaque frames with even width and height. MOV defaults
to opaque ProRes 422 HQ. To place a curve over other footage, remove the
paper with `transparent=True` and preserve alpha with VP9 or ProRes 4444
as shown. MKV/FFV1 stores lossless BGRA samples including alpha. If an
opaque format encounters transparency, supply an opaque `matte` such as
`Color(255, 255, 255)` from `lichtung_plot`. Leave `matte` out when using
`alpha="preserve"`.

Without `fps`, WebM and MKV require whole milliseconds; MP4 and MOV choose
a time scale for the supplied durations. Setting `fps` samples the timeline
at an integer or `Fraction` rate. MP4 and MOV keep the exact cadence;
WebM and MKV round absolute sample boundaries to milliseconds. At 20 fps
the example yields four January frames and seven
February frames. A shorter hold can fall between sample times. Set repeat
behavior in the video player; a video file export rejects `loop_count`.

#### Deliver individual images or save the export settings

```python
frames.archive("months.zip", format="png", scale=1)
svg_zip = frames.encode("zip", image="svg", preserve_text=True)
frames.write_sequence(["jan.png", "feb.png"], "png", scale=1)

recipe = series.get_recipe()
recipe.set_output(action="animation", output="review.png", loop_count=3)
recipe.run(bindings={
    "frame_0_x": sites, "frame_0_y": [2, 4, 3, 6, 4],
    "frame_1_x": sites, "frame_1_y": [5, 7, 6, 9, 7],
})
```

`archive` selects the inner format with `format=`; the `"zip"` encoder
uses `image=`. Both default to PNG. Read `manifest.json` in `items` order.
Each entry records its `name` and exact `duration_seconds` as a fraction
(`"1/5"` and `"7/20"` here). For separate files, give `write_sequence` one
path per occurrence, including repeats.

The recipe records how to plot the data. Supply the observations when you
run it. Use `recipe.bindings()` to look up the names for your own figures.
For the recipe's `animation` action, a `.png` or `.apng` destination
infers APNG. To choose explicitly, pass `device="apng"` to `set_output`.
Changing the destination at execution time keeps the declared encoder.
For direct delivery, `frames.encode("apng")` returns bytes and
`frames.write_to(stream, "apng")` writes to a binary stream. Invalid
options fail before writing. If the stream itself fails, it may already
contain a prefix; check `OperationError.effect` before retrying.

### Choose a cover for an AVIF collection

A viewer that opens just one image can show the cover. Here the second
plot is the cover, and the first plot appears twice in the collection.

```python
from lichtung_plot import Color, line
from lichtung_plot.output import Pages

before = line(x=[0, 1, 2], y=[2, 5, 3]).title("Before")
after = line(x=[0, 1, 2], y=[3, 4, 4]).title("After")
out = before.avif("preview.avif", width=640, quality=85, chroma="444")
Pages([out, after, out]).avif("comparison.avif", primary=1, lossless=True)
out.save_with("archive.jp2", "jp2", alpha=False, matte=Color(255, 255, 255))
smaller = out.encode("jp2", ratio=8.0)
```

`width=640` applies only to the preview file. The returned `Output`
keeps the full scene, so both the collection and JP2 start at source size.
`Pages.avif()` writes the collection and returns `None`.

`primary` counts from zero and defaults to the first occurrence. Choosing
a cover keeps the original order. Pages can differ in size and have no
durations. An invalid index, bookmarks or `primary` on a single figure
raises an error.

Both formats start at source size and keep transparency. Use
`transparent=True` to remove the figure paper. `alpha=False` requires
opaque pixels; the example fills any transparent areas with white.
JP2 saves one image losslessly by default. A finite `ratio` above 1
requests lossy compression, which can affect opacity too. JP2 rejects
`quality`. If you pass `lossless=False`, supply `ratio` too. Use
`out.encode("jp2", dpi=300)` to sample at 300 DPI and record the capture
and display resolution. A density that cannot round-trip through the JP2
fields raises `DataError`. Width, height and scale omit physical density.

AVIF defaults to `quality=75` (0–100), `speed=6` (0–10), `full_range=True` and
`chroma="420"`. Choose `"444"` for fine colored lines, `"422"` for half
horizontal chroma resolution or `"400"` for monochrome. `lossless=True`
selects full-range `"444"` and rules out `quality`. AVIF keeps alpha
lossless even with lossy color.

Pass `icc` as RGB profile bytes describing the existing sRGB colors.
AVIF also accepts `xmp` as XML text and `exif` as TIFF bytes with
orientation absent or 1. Use `dpi` to generate Exif density or supply
your own `exif` separately. Choose only one of `dpi`, `width`, `height`
and `scale`. `pasp=(4, 3)` records positive horizontal
and vertical pixel spacings independently of DPI.

### Windows metafiles

```python
import lichtung_plot as lp

plot = lp.line(x=[1., 2., 3.], y=[4., 8., 5.])
emf = plot.encode("emf", text="outline")
plot.save_with("wide.wmf", "wmf", units_per_inch=720)
```

Both devices draw glyph outlines. For a WMF grid overflow, reduce
`units_per_inch` (default 1440) or use EMF. A lower value rounds positions
more coarsely. If a local bitmap exceeds 32,767 samples along either axis,
reduce `raster_dpi` or use EMF. Use `graphics="vector_only"` to reject
local bitmaps.

### QuickDraw PICT

```python
import lichtung_plot as lp

plot = lp.line(x=[1., 2., 3.], y=[4., 8., 5.]).point_alpha(fixed=1.0)
plot.save_with("trace.pict", "pict", graphics="vector_only")
```

PICT v2 rounds geometry to an integer CSS-pixel grid and outlines text.
Each frame dimension must fit in 1–32767 pixels. For plots with images,
use mixed output, for example `plot.encode("pict", raster_dpi=300)`.
Changing the sampling density leaves the frame grid unchanged. PICT
does not accept whole-image `dpi`, `width`, `height` or `scale`. If
translucent marks have no known background, supply an opaque background
with `matte=lp.Color(255, 255, 255)`.

### Reduce a figure to a GIF palette

For a small illustration, start with `palette="auto"`. This keeps exact
colors if they fit; otherwise the encoder selects a palette. For example,
to preview a curve at screen resolution:

```python
import lichtung_plot as lp

curve = lp.line(x=[0, 1, 2, 3], y=[2, 5, 3, 4])
curve.gif("curve.gif", scale=1, dither="floyd_steinberg", comment="Trial 1")
```

For a static GIF, a plot defaults to 300 DPI sampling with no dithering.
Use `scale=1` for source size, as above. Animated GIFs from `Frames` default
to source size. GIF files do not store DPI.
Use `palette="exact"` to fail if the image needs more than 256 entries,
or supply 1–256 opaque colors to match an existing palette. With
transparent pixels, reserve one entry for transparency. Choose a finite
`threshold` from 0 to 1. For partially transparent edges, choose a background
with `matte=lp.Color(255, 255, 255)` or set `threshold=0.5` to make pixels
below half opacity transparent and all others opaque. These two choices
are mutually exclusive. A single figure produces one image with no loop.

### PostScript and EPS

```python
import lichtung_plot as lp
from lichtung_plot.output import Pages

a = lp.Drawing().size(96, 144).title("A")
b = lp.Drawing().size(144, 96).title("B")
out = a.eps("plate.eps")
Pages([out, b]).ps("papers.ps")
```

EPS accepts one figure. PS preserves page order and individual sizes.
For a book named `book`, `book.clear_bookmarks()` removes all bookmarks in place.
Save the bookmarked PDF first, or create a separate `Pages` for PS.
Both outline text by default. Use `text="embedded"` for Type 3 fonts
when the font permits printable subsets. Embedding fails if glyphs
require rasterization. Mixed graphics sample transparent regions at 300 DPI
by default. Supply an opaque `matte` when the background behind a translucent
mark is unknown. Use `graphics="vector_only"` without `raster_dpi` to reject
local sampling.

### Share a single offline page

`out.html("profile.html")` saves a rendered `Output` as a self-contained
page. It embeds the same outlined SVG as `out.encode("svg")`, including
the accessible description, and scales down on narrow screens. It has
no script or interactive controls. Use `out.encode("html")` for bytes or
`out.write_to(stream, "html")` for a binary stream.

### Hand a figure to a designer

To let someone hide an annotation in a layer editor, keep the original
drawing and export PSD layers. Here the blue background and the
red highlight can be switched on and off separately.

```python
import lichtung_plot as lp

blue = lp.Element.rect(0, 0, 240, 120).fill(lp.Color(40, 80, 150))
red = lp.Element.rect(40, 20, 90, 80).fill(lp.Color(210, 60, 45))
art = lp.Drawing().size(240, 120)
art.add(blue.transform("figure_px").stroke(False), name="Background")
art.add(red.transform("figure_px").stroke(False).opacity(0.5), name="Highlight")
art.save_with("highlight.psd", "psd", layers="native", dpi=300)
```

At 300 DPI, the 240 × 120 CSS pixel drawing becomes 750 × 375 pixels.
Omit `dpi` to keep the original dimensions. Both modes default to
`compression="rle"` (lossless PackBits).

The layers contain pixels, including rasterized labels. For a flat
handoff, the default `layers="merged"` preserves transparency in one
layer. Choose that mode for an imported bitmap or a scene that needs
filters or a non-normal blend. Use `compression="none"` to disable compression.

### Put an SVG in a web page

To identify a layer from a stylesheet or a script, name it when you add it.
With `emit_element_ids=True`, the SVG group carries that name in
`data-lichtung-name`. The two copies of a layer in a repeated panel have
different IDs, so you can target each one individually.

```python
from lichtung_plot import Drawing, Element

band = Element.rect(8, 12, 80, 24).transform("figure_px")
figure = Drawing().size(96, 48).add(band, name="reference band")
out = figure.svg("band", emit_element_ids=True)
out.svgz("band", emit_element_ids=True, compression_level=6)
```

Serve `band.svgz` as `image/svg+xml` with `Content-Encoding: gzip`.
If your program needs an array of pixels, `out.pixels()` provides the
dimensions and a read-only view. `out.encode("rgba")` gives just the
top-down RGBA bytes for a consumer that already knows the dimensions.

### Include a figure in a LaTeX paper

```python
from lichtung_plot import line

out = line(x=[0, 1, 2], y=[1, 4, 2]).render()
out.pgf("response", graphics="vector_only")
out.pgf_bundle("submission.zip", text="document", raster_dpi=192)
```

Load `pgf` and `graphicx` in the paper and use `\input{response.pgf}`.
The default `text="outline"` preserves the frozen glyphs. Select
`text="document"` to use the paper's fonts at the saved positions.
Their metrics can differ. Ordinary labels such as `yield_%` are literal.

If a figure needs image files, choose `pgf_bundle` and unpack the entire
ZIP beside the paper. Use `\input{figure.pgf}` from that directory so
the relative resource paths resolve. `out.encode("pgf_bundle")` returns
the complete ZIP; `out.write_to(stream, "pgf_bundle")` sends it to a binary
writer. Neither method creates other files. Local sampling defaults to
300 DPI in mixed mode. Omit `raster_dpi` for `graphics="vector_only"`.

### Describe a PDF in a document library

Use `DocumentMetadata` to give the file a searchable title and author.
The label printed on the figure can stay short. A single figure and an
entire book accept the same properties:

```python
from lichtung_plot import line
from lichtung_plot.output import DocumentMetadata, Pages

spring = line(x=[1, 2, 3], y=[8, 11, 14]).title("Spring")
autumn = line(x=[1, 2, 3], y=[15, 12, 9]).title("Autumn")
details = DocumentMetadata(
    title="River temperature by season (°C)",
    author="Field team",
    keywords=["river", "temperature"],
)
book = Pages([spring, autumn])
book.bookmark(0, "Spring survey").bookmark(1, "Autumn survey")
book.pdf("seasons", metadata=details)
```

Bookmark numbers start at zero. Repeat a page in the book and you can
link to either occurrence. The file has no creation date unless you
supply `creation_time` as a
`lichtung_plot.data.Timestamp` with whole-second precision.

To let readers search and copy the labels on the page, pass
`text="embedded"` to `pdf`. This requires fonts that allow embedding
and text that can be mapped back to Unicode. If a label cannot be
embedded faithfully, the error identifies the page and text. The default
`text="outline"` draws the labels as paths and keeps the bookmarks usable.

Embedded labels retain the original characters of ligatures, combining
marks and assembled mathematical delimiters. For a variable TrueType or
CFF2 font, the selected weight is frozen in a static subset. A variable
font must provide usable instance data and permit subsetting. A reader's
selection of mixed right-to-left and left-to-right text can vary; check
the order of signs, digits and units when copying a technical label.

### Position content on a finished figure

When adding a `composition.Placement`, distinguish **where it goes** from
**which axes its content uses**:

- `layout.PlacePoint.axes(rect.x(0.5), 20)` combines a rectangle coordinate
  with a fixed CSS-pixel coordinate. Apply `.offset(dx, dy)` after positioning.
- `PlacePoint.project((x, y), panel=path)` places the target on the frozen
  base's scientific axes. Either coordinate may be a `Quantity`. For example,
  `PlacePoint.project((Quantity(10, "mm"), 5.))` places x at 1 on a cm axis.
  `projected_units` returns the two source units alongside the raw coordinates
  in `projected_target`. Choose a secondary axis with, for example,
  `x_axis=AxisRef.secondary("top", 0)`. Use typed dates, aware instants or
  durations. For Boolean, numeric or tuple category keys use
  `DataCoordinate.key(...)`; for positioned series use `key_series` or
  `category_series`.
- For content that needs a scientific projection, use
  `Placement(..., projection_from=path)` to borrow from the first base or
  `projection_from=(output, path)` to borrow from another frozen figure.
  New measurements convert to the supplier's frozen units. Bare columns
  require explicit source defaults on physical axes. Each projected quantity
  or new layer can use the equivalency selected on its own frozen axis.
  The placement's `x_axis` and `y_axis` select the content axes independently
  of the projected target. Fixed images and text do not take a projection.
