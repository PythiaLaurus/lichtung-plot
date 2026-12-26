<a id="python"></a>
## Python: inputs, plots and reusable output

[简体中文](../zh-CN/index.html#python)

Start with a list of measurements, a NumPy array or a table. Choose a plot from
the [54 families](#families), add labels and export it. The same plot can serve
as a quick preview or a final figure. See [installation](#installation) for
CPython 3.10 or newer and optional data providers.

`bindings/python/REFERENCE.md` has examples for named panels, axis formatting
and legend placement. Your editor can also show the available options for each
exact plot class through the installed type hints.

### Make a first figure

Save this as `trend.py`, run `python trend.py` in the environment where you
installed the package, then open `trend.svg` in a browser:

```python
from lichtung_plot import line

trend = line(x=[0, 5, 20], y=[1, 2, 3]).title("Response over time")
out = trend.svg("trend.svg")
out.pdf("trend.pdf")
```

In a uv project, run `uv run python trend.py`. The PDF reuses the frozen
`Output` returned by the SVG export, so statistics, layout and callbacks are
not repeated. See [output files](#output) for more formats, sizes and animation.

### Select data and variables

Pass Python lists and tuples, NumPy arrays (including `MaskedArray`), or
pandas or eager Polars DataFrames and Series. Pint, Astropy, Pint-Pandas and
PyArrow are described under [reading measurements from a table](#data); all of
these providers are optional, and Polars works without PyArrow. In constructors
and source-plus-variable calls, `data` is the only positional argument and the
scientific fields are keywords. You can mix direct variables and source
selectors in one call. Arrow C Data and C Stream are used by supported
providers; implementing a protocol alone does not make an arbitrary object
a supported source. Convert other producers to one of the listed types first.

Use `col[key]` for one variable and `cols[...]` for a nonempty ordered
collection, even if it contains only one column. A bare list or tuple always
means data, never a collection of selectors. For a NumPy source, integers are
column positions. For pandas, keys are exact original labels, including valid
non-string keys, so an integer key is not reinterpreted as a position. For
positional sources, slices with signed steps follow logical column order and
reject out-of-range bounds instead of clipping them. Display labels and aliases
never change how columns are looked up or which observations belong to a
series.

Numeric inputs keep missing entries, and `bool` is not a numeric observation.
In a NumPy `MaskedArray`, masked entries are missing. pandas object columns are
accepted only as string-or-null categories, not as arbitrary objects. Dates,
timezone-aware datetimes and durations bind as exact temporal coordinates.
Naive datetimes are rejected rather than assigned a time zone; NumPy
`datetime64[D]` and `datetime64[W]` arrays supply calendar dates, whereas
sub-day `datetime64` arrays carry no time zone and cannot supply instants.
Decimal or nested values and NumPy object arrays require explicit projection
upstream. Columns you do not bind are not imported or converted just because a
table contains them.

Each binding copies the values it binds. If the plot keeps a main table as its
source, later explicit edits such as `.hue("condition")` or `.source_rows(...)`
look up the current column in that table, but they do not refresh values that
were already bound. Passing a Series by itself does not give access to its
parent table. With `data=None`, a call accepts direct values only and never
falls back to the main source.

### Plot and Canvas objects

Plot and Canvas configuration methods change the object in place and return it,
so calls can be chained. Use `.copy()` to make an independent configuration; it
does not reload observations. Placing a Plot in a Canvas captures its current
configuration, callbacks and projection sources, so later edits to the original
Plot do not change the placed panel.

Immutable settings such as `Theme`, `Text` and numeric policies produce new
values through the keyword-only `.copy_with(...)`. Omitted fields stay
unchanged, and `None` clears a field only where the API allows it. For methods
that set text, omitting `style` and `layout` keeps the existing settings;
passing `None` explicitly clears that local setting so the parent setting or
the theme default applies again.

Every final export or render call on a Plot or Canvas starts a new render and
leaves the object usable whether it succeeds or fails. An `Output` holds one
immutable frozen scene: publishing it again does not rerun callbacks, statistics
or layout. Python callbacks run during preparation and rendering, never when a
frozen `Output` is published. If Python raises during preparation, the original
exception propagates unchanged instead of being replaced by a lower-level error.

### Labels, units and supplied results

Scatter plots and Line point layers accept `labels_at`. Pass strings for literal
labels, or `Text` values for formulas and rich text. On a Scatter plot,
`plot.labels_at(col["equation"], syntax="math")` parses the selected string
column as formulas; omit `syntax` to keep strings literal. A list such as
`[Text.math("x_1"), "control", None]` gives a formula, a literal label and an
unlabeled point, with one entry per original observation. Use
`plot.data(DataRole.LABELS).value` to inspect the captured values.

On a Line,
`line.point_layer(samples, x="t", y="v", labels_at=col["eq"], label_syntax="math", label_alpha=0.8)`
reads only the rows and fields of `samples`. `label_layout`, `label_color` and
`label_alpha` override label appearance without changing the markers. Use
`labels=` on its own for the original literal category binding. Read the first
added layer with `line.read_element(line.element_ref(0))`; `values(DataRole.LABELS)`
returns the input labels and `get_point_labels()` returns the explicit options.
A Full recipe keeps the label request and selector. When rebuilding, provide
replacement labels in the same order as the new coordinates and row IDs,
including `None` for missing labels:

```python
from lichtung_plot import Text, scatter
from lichtung_plot.data import DataRole

plot = scatter(x=[0, 1], y=[2, 3]).source_rows([19, 904])
plot.labels_at([Text.math("x_1"), None])
recipe = plot.get_recipe()
rows = {"x": [1, 0], "y": [3, 2], "source_rows": [904, 19]}
updated = recipe.build({**rows, "labels_at": [None, Text.math("x_2")]})
trees = updated.data(DataRole.LABELS).value
again = recipe.build({**rows, "labels_at": trees})
```

Check `recipe.bindings()` for binding names and the `value_type` of each
requirement. A `category` binding takes original strings and parses them only
under the saved `syntax`. When a binding selects a table field, provide
replacement data under the same field key. A `text_values` binding takes
`TextValues` or a list/tuple containing at least one `Text`; strings in that
replacement become literal `Text` (use `Text.from_markup` when you want markup).
Direct Line point layers bind `points_labels_at` alongside `points_x` and
`points_y`.

A Line point layer, `point_layer(data=None, *, x, y, ...)`, takes independent
points with optional labels, `Color`, radius, opacity and a whole-layer legend
label. A legend style or layout requires `legend_label`; explicit `None` for
either clears that setting. `Bar` and
`HorizontalBar` instead require `category` and `value`, with optional `Color`, a
positive radius and a positioned series; they do not accept point labels, legend
settings or separate alpha. Each layer has its own row count and source.
Numeric reference guides also take optional color, width and pattern overrides;
finite geometry outside the view is clipped without changing the data window.

On a faceted host, `point_layer` takes the same mutually exclusive routing
keywords as overlays. `facet=` selects one original panel or typed crossed
address (for a single tuple-valued key, use `FacetKey.raw(...)` or
`FacetCell.single(...)`); `target="all"` broadcasts; `target=path` or a
nonempty sequence of paths selects actual panels. `split="site"` binds each
point from a column in this layer's own source, `split=["A", "B", "A"]` gives
literal keys, and `split_row=` with `split_column=` uses the crossed form. A
split never reads fields from the host plot. `facet`/`target`, `split`, and the
paired `split_row`/`split_column` are mutually exclusive. The route is checked
before the layer is added, so wrong keys, dimensions, lengths, nulls or empty
intersections leave the plot unchanged. Read it back with
`layer.get_point_target()` (`None`, `"all"`, a `FacetCell` or a tuple of
`PanelPath` values) and `layer.get_point_split()`
(`FacetBinding.get_wrap()` or `get_grid()`); `DataRole.SPLIT` and
`FACET_COLUMN` expose the same sources, and Full recipes rebind the point
layer's own target and split fields.

Use `x_unit`, `y_unit` and the target-unit methods to work with measured values;
[distributions after unit conversion](#distribution-units) shows units on
samples and bin edges and how to read them back with `stat_result()`. Existing
`NumericValues` can be passed as `samples`, `value` or numeric columns of
supplied geometry and keep their units.

For a sample histogram, `.bins(edges=[0., 1., 4.])` counts values in
`[0, 1)` and `[1, 4]`. With samples `[-1., 0., 1., 2., 4., 5.]` the counts
are 1 and 3, so `.stat("density")` gives both bins height 0.25. Only the
four admitted samples enter the internal KDE and rug. To zoom while keeping
all samples, set an axis window instead. `get_bins()` reads back the original
selection. `.bins()` restores automatic binning.

For the same edges, `.bin_closure("right")` gives `[0, 1]` and `(1, 4]`,
with two observations each. For integer observations, `.bins(discrete=True)`
centers a bin on every integer in the range. Use `.bins(width=2., center=1.)`
or `.bins(width=2., boundary=0.)` to place boundaries at even values.

For a width that depends on sample size, try
`.bins(width=lambda s: 0.5 if len(s) >= 100 else 1.0)`. The function
receives a `SampleView` for each required `bin_scope` population.
`.bins(edges=f)` lets `f` choose the edges in the original unit. Even
when groups share a denominator, each contributes only observations inside
its own edges. `get_bins()` returns the callable. To save a full recipe,
replace the function with a fixed rule.

Return to the original left-closed bins `[0, 1)` and `[1, 4]` and add
`weights=[100., 1., 2., 1., 2., 100.]` to the six samples above.
The two bins now have masses 1 and 5. `.stat("density")` gives heights
1/6 and 5/18, with areas summing to one. `.stat("frequency")` gives the
mass per unit of the measurement, 1 and 5/3. Use `.stat("percent")`
to report the shares as percentages. `BinField.COUNT` still returns 1 and 3;
`BinField.MASS` returns 1 and 5.

With these bin masses of 1 and 5, `.stat("density").cumulative("reverse")`
gives `[1., 5/6]`. The rightmost bin includes its own mass. With
`.cumulative(True)` the heights are `[1/6, 1.]`. Both directions integrate
over the actual bin widths. `.cumulative(False)` restores the density heights.

To compare the contributions of different treatments, call
`histogram(data, samples="rain", hue="arm").stat("probability").normalization("within_panel")`.
Each color shows one treatment's share of all observations in the panel.
Use `.stat_result(group="X")` to retrieve the bins for arm X. For a
distinct graphical group and hue, select `GroupKey.tuple((group, hue))`.

To compare the composition of each bin, use `position="fill"`:

```python
import lichtung_plot as lp

p = lp.histogram(
    samples=[0.2, 0.3, 1.2, 1.3], weights=[2., 6., 2., 6.],
    hue=["X", "Y", "X", "Y"], position="fill",
).bins(edges=[0., 1., 2.])
counts = p.render()
probabilities = p.stat("probability").render()
```

X contributes 2 of 8 weight units in each bin, so its first share is 1/4.
Each treatment puts half its weight in each bin. With group probabilities
the two heights are equal, so X now fills half the bar.
`.position("stack")` adds the heights and `.position("dodge")` places
them side by side. Keep the same edges for every group in the panel.
`.position(None)` restores overlapping bars.

For faceted samples, `.bin_scope("plot")` uses one set of bin edges. The
default `.bin_scope("panel")` estimates them separately in each panel.
`.bin_scope(by=["site"]).normalization(by=["period"])` compares sampling
periods on each site's bins while reporting shares of the total mass for
each period. The two choices are independent.

To group positive values by powers of ten, use
`.bin_space("log10", reference=1.).bins(width=1., boundary=0.)`.
The reference is in the sample unit. Add `.stat("density").bin_measure("transformed")`
for probability per decade. The bin fields report log coordinates and
`result.geometry.get_bins()` gives the displayed edges and heights.

For supplied histograms, use
`histogram(data, bin_lower=..., bin_upper=..., bin_height=..., bin_stat="density")`.
For rates per decade, supply `decade_widths` in the same table. For example,
heights 0.4 and 0.3 with widths 1 and 2 integrate to probabilities 0.4 and 0.6.
Optional kernel-density and rug components take their own `kde_data` and
`rug_data` sources; without a source they take direct values. `get_geometry()`
returns the original bin values, statistic, scientific dimension names and any
supplied auxiliary components.

Use `kde_overlay="match_area"` or `kde_overlay="expected_bin_mass"` to give a
histogram a same-dimension KDE overlay. For a sample histogram the internal KDE
is fitted on the admitted positive-mass observations. For an unscaled
density curve with a rug, omit the overlay and use
`.stat("density").composite("kde_and_rug")`. Supplied `kde_x` and `kde_y`
define the curve directly.
`match_area` multiplies the non-cumulative curve by `sum(height * width)` (or
scales the cumulative curve by the highest cumulative height); for example
count bars of equal width 2 and total 10 give `20 f(x)`.

`expected_bin_mass` integrates the KDE over each bin and scales the
probability by the population. The overlay uses the same statistic, denominator
and units as the bars. For a cumulative histogram, it sums the expected
increments in the chosen direction, including the current bin. Supplied
piecewise-linear integrals, expected-bin scaling and match-area products retain
exact precision until the final displayed value. `get_kde_overlay()`
reads the rule and `.kde_overlay(None)` clears it. Results expose `.kde_overlay`,
`.kde_scale` and the unscaled `.kde_raw` pair, while `.geometry.get_kde()`
contains the actual displayed overlay curve. That result geometry is display
readback, not raw density input, and passing it directly as `geometry=...` is
rejected rather than scaling it twice. To apply a rule again, rebuild supplied
geometry from the bins and `.kde_raw`:

```python
import lichtung_plot as lp

plot = lp.histogram(
    samples=[0., 1., 2., 3.], kde_overlay="match_area",
).bins(edges=[0., 1., 3.])
result = plot.stat_result()
assert result.kde_raw is not None
bins = result.geometry.get_bins()
x, raw_density = result.kde_raw
raw_plot = lp.histogram(
    bin_lower=bins.bin_lower,
    bin_upper=bins.bin_upper,
    bin_height=bins.bin_height,
    bin_stat=bins.bin_stat,
    value_dimension=result.geometry.value_dimension,
    height_dimension=result.geometry.height_dimension,
    kde_x=x,
    kde_y=raw_density,
    kde_overlay="match_area",
)
raw_plot.render()
```

Use `element="bars"` (default), `"step"`, or `"frequency_polygon"` on
`histogram(...)` or chained `.element(...)` (with `.get_element()` readback) to
switch bin rendering without changing statistics, membership, or overlays.
`"step"` traces contiguous shared-edge bins without redundant drops to zero, and
`"frequency_polygon"` connects real bin centers while keeping disconnected
dodged subslots and zero-denominator `fill` bins isolated. Both full and style
recipes preserve `histogram_element`.

Sample `density` accepts optional `kernel`, `bandwidth` and `adjust` arguments,
with the same chained methods and `get_kernel()`, `get_bandwidth()`,
`get_adjust()` readback. `kernel` is `"gaussian"`, `"epanechnikov"`,
`"triangular"` or `"uniform"`; `bandwidth` is `"scott"`, `"silverman"`, a
positive absolute width in source units, or `Bandwidth.absolute(h)`. Explicit
absolute bandwidth allows a singleton or constant group; `stat_result()` and
frozen results report the actual kernel and bandwidth.

After `from lichtung_plot.stats import Kernel`, define a triangular shape
with `k = Kernel.function(lambda u: 1 - abs(u), support=(-1., 1.))`.
`density(value=[0.], kernel=k, bandwidth=2.)` has density 0.5 at `x=0`.
`get_kernel()` returns the declaration including `shape`. The result
identifies the kernel as `Kernel.FUNCTION`.

The same three settings apply to `violin`, `raincloud`, `histogram`,
`matrix` and `marginal`. For example,
`histogram(samples=[1., 2., 4.], kernel=k, bandwidth=1.).stat("density").composite("kde_and_rug")`
fits a triangular density on the histogram grid. Automatic grids keep
nominal nodes when they leave at least four intervals per fitted bandwidth;
otherwise they add nodes near the samples for each bandwidth, preserve exact
distinct endpoints, and skip a gap only when the kernel has fallen to zero at
both ends. If the grid cannot provide that resolution within 2,048 nodes, or
the support cannot be represented, preparation fails. For categorical samples
the bandwidth function can read `g.category` and `g.series`. Supplied curves
and replacement panels retain their own values and settings.

With `density(value=[0.], bandwidth=lambda g: 2.0)`, the callable returns
a width in input units. Use `Bandwidth.factor_function(lambda g: 0.5)`
for half the sample standard deviation on data with nonzero spread.
The callback sees a group's positive-mass values and their original
`slots`, `row_ids` and `weights`. Read the function itself with
`get_bandwidth().callback`. Use built-in rules for portable recipes.

For example, `density(value=[0.], kernel="triangular", bandwidth=2.,
support=(-1., 1.), cumulative=True)` retains the full distribution. Its
`DensityField.CUMULATIVE` runs from 0.125 to 0.875. Set
`support_norm="within_support"` to obtain conditional probabilities from
zero to one. Use `boundary="reflect"` only for physical boundaries enclosing
all positive-mass observations. `.support(None)` restores automatic limits.

`density(value=[2., 6.], weights=[1., 3.])` puts three quarters of the mass
at the second observation before smoothing. Its Scott bandwidth uses an
effective sample size of 1.6 and a weighted sample variance of 8. Inspect
the column with `.get_weights()` and restore equal mass with `.weights(None)`.

With `density(value=[0.], kernel="triangular", bandwidth=2.,
grid=[-1., 0., 1.], cumulative=True)` the density is `[.25, .5, .25]`
and the cumulative probabilities are `[.125, .5, .875]`. Use `.get_grid()`
to inspect the original points or `.grid(None)` to restore automatic placement.

To compare group shares along the measurement axis, evaluate the groups
at matching coordinates. Here both groups have the same distribution and
their masses are in a 1:3 ratio. Group A occupies the lower quarter of
the band. With the default group denominators, each would occupy half.

```python
import lichtung_plot as lp

profiles = lp.density(
    value=[0., 0.], hue=["A", "B"], weights=[1., 3.],
    bandwidth=1., grid_scope="panel",
    normalization="within_panel", position="fill",
)
output = profiles.render()
```

Use `.position("stack")` for the sum of the heights, or
`.position(None)` for overlapping curves. A filled profile breaks where
the sum is zero. `.stat_result(group="A")` keeps A's own density values.

For precomputed density curves, use `lp.density_curve(x=..., density=...)`
with optional `hue`, `group`, `position`, faceting, and physical units.
Each group keeps its supplied `(x, density)` nodes without re-estimation,
and `stat_result()` reports `kernel is None`, `bandwidth is None`, and
`denominator is None` with per-node original members.

For a density faceted by site and time with experimental arm mapped to hue,
`.grid_scope(by=["site"])` shares evaluation points between arms and times
at each site. `.normalization(by=["site", "arm"])` then divides each
curve by its site and arm population across time. Inspect the rules with
`.get_grid_scope()` and `.get_normalization()`. For the mass of the entire
sample declaration use `.normalization("pooled")`.

<a id="py-ecdf"></a>

`ecdf(samples=v)` draws the empirical cumulative distribution. Equal values
are merged into one jump in a stable sort; `tail="at_or_below"` (the default)
is `X <= x`, `tail="above"` or `complementary=True` is `X > x`, and
`tail="at_or_above"` is `X >= x`. `stat="proportion"` (default), `"count"`
and `"percent"` select the vertical statistic; `count` keeps exact integer
counts without weights. Use `.weights(w)` for nonnegative masses and
`.normalization("within_group" | "within_panel" | "pooled")` to choose the
denominator explicitly.

For proportions, let `W` be the group's mass, `D` the selected denominator
and `C(x)` the group's mass at or below `x`. The three tails give `C(x) / D`,
`(W - C(x)) / D` and `(W - C(x⁻)) / D`, respectively, where `C(x⁻)` counts
only mass strictly below `x`. With a shared denominator, subtracting the
group's cumulative proportion from one would include other groups.

`result.x`, `result.mass`, `result.values`, `result.tail`, `result.stat`,
`result.denominator`, `result.members(...)` and `result.fields` expose the
actual jumps and original members. `EcdfField` names `X`, `MASS` and `VALUES`,
plus `GROUP` and `HUE` for grouped and colored curves.
The line uses the original x unit and converts display targets; `y_unit` and
`y_target_unit` follow the count or probability unit. Target-unit conversion
rounds the exact mass ratio only at the final binary64 value, including the
strict-tail baseline and weighted counts. In increasing source order,
`at_or_below` and `above` are right-continuous; `at_or_above` is left-continuous.
A strictly decreasing unit conversion reverses the displayed jump order and
swaps left and right continuity, preserving the original comparison and members.
No jitter is added. `complementary` and `tail` are mutually exclusive. A
non-default normalization scope is named on the automatic statistic axis unless
an explicit `y_label` is supplied.

<a id="py-rugplot"></a>

`rugplot(data=None, *, value=..., side="bottom", length=None, baseline="edge", hue=None, group=None)`
draws one marginal tick (`ElementRole.RUG`) per observation at its original
`DataRole.VALUE` without aggregation or jitter. `value` accepts numeric,
temporal, categorical, or raw-key inputs; `side` (`"bottom"`, `"top"`,
`"left"`, `"right"`) selects the hosting edge and value axis, `length` selects
the theme `sampled_rug_height` (`None`/`"theme"`) or an explicit fraction in
`[0, 1]` (distinct from stroke `line_width`), and `baseline` selects `"edge"`
or a finite perpendicular coordinate. Use `.get_side()`, `.get_length()`, and
`.get_baseline()` for readback. Overlaying `lp.rugplot(value=x)` on a scatter
plot leaves the y range unchanged. A numeric baseline shares the y units
and scale when the ticks are on the bottom or top edge.

<a id="py-eventplot"></a>

`eventplot(data=None, *, time=None, lane=None, event_sets=None, line_offsets=None, line_lengths=None, orientation="horizontal", length=None, hue=None, group=None)`
draws event ticks (`ElementRole.EVENT`) at original observed times across one
or more lanes, preserving duplicates, empty lanes, original keys, and per-lane
`DataRole.TIME` domains. Single-lane `eventplot(time=...)` omits `DataRole.LANE`.
`orientation` defaults to `"horizontal"` and supports `"vertical"`; fixed
`length` is style-only, whereas `line_offsets` (`DataRole.LINE_OFFSETS`) and
`line_lengths` (`DataRole.LINE_LENGTHS`) are independent per-lane raw quantities
whose endpoints `[center - length/2, center + length/2]` convert to display
units after computation.

`dotplot(data=None, *, value=None, centers=None, edges=None, counts=None, quantile_values=None, quantile_probabilities=None, binning=None, bin_width=None, bin_edges=None, bin_closure=None, bin_scope=None, quantiles=None, layout=None, stack_direction=None, dot_size=None, stack_ratio=None, orientation=None, weights=None, weight_kind=None, hue=None, group=None)`
builds a standalone `Dotplot` (`ElementRole.POINT`) in one of four mutually
exclusive forms: sample binned dotplots (`value=...`, defaulting to per-group
Wilkinson `binning="dotdensity"` and upward stacking, or fixed-edge
`binning="histodot"` with `bin_closure`, shared `bin_scope`, independent
`position`, and exact integer frequency weights), supplied integer-count bins
(`centers=..., counts=...` or `edges=..., counts=...`, preserving exact roles
without fake centers/edges and using `MemberKey.repeat(...)`), sample
equal-probability quantile dotplots (`value=..., quantiles=k`, mutually
exclusive with binning options, supporting unweighted type-7 or weighted mass
quantiles and `layout="stack" | "weave" | "swarm"` with `MemberKey.level(p)`),
or supplied equal-probability quantile dots (`quantile_values=...,
quantile_probabilities=...`). For a single result, read
`p.render_with_results().results[0].value` to obtain a `DotplotResult` or
`QuantileDotResult`. With multiple entries, select by `panel` and `group`
before reading `value`.

```python
import lichtung_plot as lp

p = lp.dotplot(value=[0.2, 0.9, 1.1], bin_width=1.0)
result = p.render_with_results().results[0].value
assert list(result.counts) == [3]
```

<a id="py-timeline"></a>

`timeline(data=None, *, start, end=None, duration=None, lane=None, lane_lower=None, lane_height=None, overlap="overlay", hue=None, group=None)`
draws horizontal interval spans (`ElementRole.TIMELINE_SPAN`) from mutually
exclusive `end` (`DataRole.END`) or nonnegative `duration`
(`DataRole.DURATION`, never fabricating `End`). Zero-duration intervals stay
visible and pickable as instantaneous ticks, while reversed intervals or
negative durations report their source row. Omitting `lane` places all spans on
one implicit lane; `overlap="pack"` assigns deterministic non-overlapping
sub-rows independently within each categorical lane without altering times.
Use `lane_lower` and a positive `lane_height` together to set each span’s
vertical extent to `[lower, lower + height]` (`DataRole.LANE_LOWER`,
`DataRole.LANE_HEIGHT`). These columns determine the Y-axis units and
exclude `lane` and `overlap="pack"`.

<a id="set-diagrams"></a>
`euler` accepts the same indicator columns, flags, counts and mass as
`upset`. The default fits exclusive areas. For example, when all 20
members of B also belong to A, the A-only count is 10:

```python
from lichtung_plot import euler

p = euler(set_keys=["A", "B"], count_mode="inclusive",
          intersections={("A",): 30, ("B",): 20, ("A", "B"): 20})
r = p.stat_result()
print(dict(zip(r.region_keys, r.region_counts)), r.diag_error)
p.boundaries(r.boundaries)
```

Use `shape="ellipse"` to allow unequal semi-axes. To measure known
boundaries, pass `Geometry2D.keyed_ellipses(keys, centers, semi_axes,
rotation_deg, unit="mm")` or `Geometry2D.keyed_polygons(keys, polygons)`.
The keys can be in a different order. Read `r.areas` in squared planar
units and `r.boundaries.get_keyed_ellipses()` for reusable parameters.
If a fit misses `area_tolerance=0.01`, `allow_approximate=True` permits
a figure marked with the actual maximum share error. Inspect `r.status`,
`r.iterations` and `r.geometry_error` separately.

Choose `mode="venn"` for schematic areas and a label even for zero
quantities. Use up to three circles or four ellipses, or supply complete
boundaries. `region_labels=False` hides the quantities.

<a id="py-upset"></a>

`upset(data=None, *, membership=None, sets=None, set_keys=None, flags=None, intersections=None, intersection_mass=None, count_mode=None, unit=None, weights=None, source_rows=None)`
renders coordinated UpSet intersection bars, leftward marginal set bars, a
membership dot-and-connector matrix, and optional stacked attribute sub-panels
from a `SetMembership` value, table indicator columns (`sets=cols[...]`),
direct 2D boolean indicators, supplied exact arbitrary-precision integer
counts, or supplied nonnegative physical mass. Set keys preserve authored
order and distinct types (`1` vs `"1"`). Inclusive supplied domains require
every non-empty subset (and optional `()` for total population) and invert
via exact superset Möbius inversion. Display filters (`.min_intersection(...)`,
`.max_intersections(...)`, `.sort_by(...)`, `.intersection_mode(...)`) change
what is shown without altering full-domain marginals, union, or population in
`UpsetResult`. Use `.attribute_panel(...)` with `PanelDraw.function` or
`PanelDraw.recipe` on indicator data (projecting `s.category("intersection")`),
or an independent `Plot` on supplied counts/mass.

<a id="py-ohlc"></a>

`ohlc(data=None, *, time, open, high, low, close, style="candle", bar_width=None)`
draws candlesticks (`style="candle"`, `ElementRole.WICK` and
`ElementRole.CANDLE_BODY`) or traditional tick bars (`style="ticks"`,
`ElementRole.WICK`, `ElementRole.OPEN_TICK`, and `ElementRole.CLOSE_TICK`) at
exact observed numeric or temporal coordinates (`DataRole.TIME`,
`DataRole.OPEN`, `DataRole.HIGH`, `DataRole.LOW`, `DataRole.CLOSE`, plus
`DataRole.BAR_WIDTH` for bound width columns). Prices are validated in source
units (`low <= min(open, close) <= max(open, close) <= high`) before unit
conversion, reporting original source rows on error. Equal open and close values
remain visible as a horizontal crossbar, and clipped or broken edges never
fabricate end-caps. Use `.style(...)`, `.get_style()`, `.clear_style()`,
`.bar_width(px=...|duration=...|data=...)`, `.get_bar_width()`, and
`.clear_bar_width()` on the returned `Ohlc` owner.

<a id="py-calendar-heatmap"></a>

`calendar_heatmap(data=None, *, dates, values, week_start="monday", month_borders=True, aggregate=None, timezone=None, locale=None, show_values=False)`
draws a proleptic Gregorian year-by-week calendar heatmap
(`PlotKind.CALENDAR_HEATMAP`) from civil dates (`DateValues` / `datetime.date`)
or instants (`TimeValues` / timezone-aware `datetime.datetime`) and numeric
`values` (`DataRole.TIME`, `DataRole.VALUE`). Each spanned year occupies its own
row panel anchored to the nearest `week_start` on or before January 1, keeping
partial-week inactive slots, unobserved days, observed-missing (`None`) days,
true zero values, and empty intermediate years distinct. Duplicate local dates
are rejected by default; pass `aggregate="sum" | "mean" | "min" | "max" | "count"`
to reduce readings by local date. A sum requires additive units. Counts have
no measurement unit. In `CalendarResult`, `valid_counts` gives the number of
finite readings on each date, and `members(i)` includes missing readings.
A day with only missing readings has count zero; a day without rows has no
value. Color conversion follows aggregation. Cells (`ElementRole.CELL`) and
value labels (`ElementRole.DATA_LABEL`) keep their `(year, date)` keys when
`week_start` changes. Stepped month borders (`ElementRole.PATH`) follow the
new cell edges. Read `CalendarResult` with `stat_result()` or from the corresponding
entry’s `value` in `render_with_results().results`.

`stage_funnel(data=None, *, stage, value, series=None, encoding="width", connectors=False, show_values=False, percent_labels=None)`
draws a standalone ordered stage retention/volume funnel (`plots.StageFunnel`,
`PlotKind.STAGE_FUNNEL`, emitting `ElementRole.FUNNEL_STAGE`, optional
`ElementRole.CONNECTOR`, and `ElementRole.DATA_LABEL`) with discrete raw keys
on `stage` and optional `series` (`DataRole.STAGE`, `DataRole.VALUE`,
`DataRole.SERIES`). `encoding` accepts `"width"` / `StageFunnelEncoding.WIDTH`
(proportional horizontal width) or `"area"` / `StageFunnelEncoding.AREA`
(exact 2D polygon-area proportionality, supporting zeros, rebounds, and
large-magnitude normalization). Configure `.series(...)`, `.encoding(...)`,
`.connectors(...)`, `.show_values(...)`, `.percent_labels(...)` (`"initial"`,
`"previous"`, `"total"` per series; `"previous"` is omitted at the first stage
or after a zero stage), `.value_format(...)` (`"stage_value"`), and
`.percent_format(...)` (`"stage_percent"`), and read `StageFunnelResult` from
`.stat_result()` or the corresponding entry’s `value` in `render_with_results().results`.

<a id="py-stem"></a>

`stem(data=None, *, position=..., value=..., baseline=None, head="circle", orientation="vertical", hue=None, group=None)`
draws a two-dimensional stem (lollipop) plot with real `DataRole.POSITION`,
`DataRole.VALUE`, and optional per-observation `DataRole.BASELINE` roles.
`position` accepts categorical, raw-key, numeric, date, instant, or duration
values; duplicate positions are retained without aggregation. `baseline`
defaults to true zero in the value source unit (converted to the effective
display unit) or accepts `Baseline.constant(...)` / `Baseline.values(...)`;
nonlinear value axes (such as `log10`) require an explicit in-domain baseline.
`head="none"` draws stem segments only (`ElementRole.STEM`) without emitting
`ElementRole.STEM_HEAD`; `orientation="horizontal"` swaps the displayed axes.
Use `.get_baseline()`, `.get_head()`, and `.get_orientation()` for readback.

<a id="py-errorbar"></a>

`errorbar(data=None, *, x=..., y=..., arms=None, xerr=None, x_minus=None, x_plus=None, x_lower=None, x_upper=None, x_lower_only=None, x_upper_only=None, x_error_unit=None, yerr=None, y_minus=None, y_plus=None, y_lower=None, y_upper=None, y_lower_only=None, y_upper_only=None, y_error_unit=None, hue=None, group=None, center="point", caps="theme", arm_order="below_center", arm_color=None, arm_width=None, arm_pattern=None, cap_width=None)`
draws a standalone two-dimensional Cartesian errorbar plot with `DataRole.X`,
`DataRole.Y`, and one composite `DataRole.ERROR_ARMS` (`ErrorArms` /
`RangeErrors` / `BooleanBinding`). Each error axis selects exactly one of
symmetric (`*err`), asymmetric offsets (`*_minus` + `*_plus`), or explicit
endpoints (`*_lower` + `*_upper`), and at least one axis is required. Only
explicit scalar magnitudes broadcast; length-1 sequences must match the
observation count. Temporal offsets use real `Duration` values and endpoints
use real dates/timestamps/durations; numeric offsets compute endpoints in
source units (separating absolute and temperature-difference units) before
display conversion and nonlinear transforms. `.interval_selection(..., axis=...)`
supports shared or independent X/Y arm selection (`domain="full" | "drawn"`),
validating all parent rows before selection. Window and axis-break clipping
draws only visible interval pieces without fabricating centers, caps, or limit
arrows, while `ElementRole.POINT`, `ElementRole.LINE`, `ElementRole.ERROR_BAR`,
`ElementRole.ERROR_CAP`, and `ElementRole.LIMIT_MARKER` preserve axis and
lower/upper side identity for inspection, editing, and picking.
A shared `center` or `intersects` range applies only to axes with error arms.
Each axis keeps its own source unit when a recipe binds replacement columns.

<a id="py-strip"></a>

`strip(data=None, *, category=..., value=..., position=None, orientation="vertical", native_scale=False, hue=None, group=None)`
draws individual observations on a categorical or `native_scale` axis with real
`DataRole.CATEGORY` and `DataRole.VALUE` roles and original row IDs
(`source_rows`). `position` defaults to identity (`None`) and accepts `Position`
declarations or `"identity"`, `"jitter"`, `"dodge"`, and `"jitter_dodge"`
shortcuts, reusing the common position and scatter point projection, color,
size, label, editing (`ElementRole.POINT`), and picking pipelines.
`orientation="horizontal"` swaps the displayed category and value axes without
changing data meaning, with default jitter and dodge displacing along the
category axis. Use `.get_position()`, `.get_orientation()`, and
`.get_native_scale()` for readback.

<a id="py-ridgeline"></a>

`ridgeline(category=..., value=...)` draws each density along the x-axis.
With `native_scale=True`, a series of doses at 2, 4 and 10 has baseline
spacings in the ratio 1:3. The tallest ridge spans the smallest positive
spacing divided by `1 - overlap`. The default `overlap=0.5` makes it twice
that spacing. Changing the overlap leaves the density and grid unchanged.
Each `ElementRole.DENSITY_FILL` keeps its group and source rows across
windows and open breaks on either axis.

`violin` and `ridgeline` share KDE grids (`grid_scope`) and density
normalization (`profile_scope`). A ridge defaults to `normalization="area"`.
Reuse a `DensityProfiles` result with `ridgeline(curves=profiles)` or supply
a table with `ridgeline(data, category="dose", coordinate="x", density="f")`.
For count normalization, attach actual sample sizes with `profiles.counts(...)`.
Use `profiles.observations(..., source_rows=...)` to identify individual
observations independently of the curve nodes.

For a supplied violin, `inner="points"` and `inner="stick"` use the
observation table's IDs and appear as `INNER_POINT` and `INNER_STICK`.
The optional raw overlay uses `RAW_POINT`. A mean has role `MEAN`.
Select a requested quantile with `MemberKey.level(p).group(key)`.
A measured auxiliary column may use a compatible unit. For example, a
curve in milliseconds can carry observations in seconds. A bare mean
of 1000 on that curve is displayed as 1 when the target unit is seconds.

`DataRole.CURVES` exposes the node table and each supplied auxiliary table
in its own domain. A recipe stores the original category dimension in
`category_dimension`. The ordered `group_columns` form preserves extra
dimensions and their column types. For example, `dimension="hue"` names
a variable, and `dimension={role="hue"}` selects the grouping role.

<a id="step-and-stairs"></a>

Use `step` for observations and `stairs` for interval heights. With the
default `where="post"`, the first reading of 3 holds from time 0 until
time 2. The final reading of 4 is at time 5. For `stairs`, the three edges
bound two intervals with heights 3 and 7. The default is `fill=False`.

```python
import lichtung_plot as lp

readings = lp.step(x=[0, 2, 5], y=[3, 7, 4])
intervals = lp.stairs(edges=[0, 2, 5], values=[3, 7])
readings.render()
intervals.render()
```

<a id="py-filled-regions"></a>

`area(data=None, *, x=..., value=..., baseline=None, interpolate="linear", orientation="vertical", hue=None, group=None)`,
`ribbon(data=None, *, x=..., lower=..., upper=..., where=None, interpolate="linear", orientation="vertical", hue=None, group=None)`,
and `fill_between(data=None, *, x=..., first=..., second=..., condition=None, where=None, interpolate="linear", orientation="vertical", hue=None, group=None)`
share one native filled-region engine across numeric, temporal, and categorical
`x` axes. `area` fills between `value` and a constant or per-row `baseline`
(default constant `0.0`; nonlinear value axes require an explicit in-domain
baseline) and emits `ElementRole.AREA`. `ribbon` draws an ordered envelope
(`lower <= upper` in original source units, no center line, `ElementRole.BAND`)
with optional adjacent-endpoint boolean mask `where`. `fill_between` fills
between two potentially crossing curves (`ElementRole.AREA`), defaulting to
all spans or accepting mutually exclusive `condition="above"`/`"below"` or
`where=...` mask. Linear crossings and `step_mid` midpoints evaluate in
original source units before display conversion or axis projection; `step_mid`
rejects categorical `x`, nonfinite `±inf` is rejected, missing values break
runs, and `.get_baseline()`, `.get_where()`, `.get_condition()`,
`.get_interpolate()`, and `.get_orientation()` provide configuration readback.

<a id="py-summary-line"></a>

`summary_line(data, x=..., value=...)` summarizes repeated observations per
actual `(group, hue, x)` cell using the same engine as `Stat.summary`, without
changing ordinary `line`'s unique-x contract. It defaults to `statistic="mean"`
and no interval band; pass `interval=DisplayInterval.levels([0.5, 0.8, 0.95], method="quantile")`
(or `method="hdi"`) for sample-derived multi-level bands drawn widest-first,
with non-nested HDI bounds preserved and individual bands addressable by
`MemberKey.level(...)`. Optional `weights` (case or exact integer
`weight_kind="frequency"`), `units` (independent sampling units), `missing`,
and `output_unit` follow `Stat.summary`. For one group, `plot.stat_result()`
returns a `StatResult` with center fields (`SummaryField`) and multi-level
bounds (`IntervalField`). To use the results from the displayed figure,
select the entry for the desired panel and group and read its `value`:

```python
import pandas as pd
from lichtung_plot import summary_line
from lichtung_plot.stats import DisplayInterval, SummaryField

draws = pd.DataFrame({
    "day": [1, 1, 1, 2, 2, 2, 3, 3, 3],
    "pred": [1., 2., 3., 2., 4., 6., 3., 5., 7.],
    "arm": ["A"] * 9,
})
plot = summary_line(
    draws, x="day", value="pred", hue="arm",
    statistic="median",
    interval=DisplayInterval.levels([0.5, 0.8, 0.95], method="quantile"),
)
run = plot.render_with_results()
result = run.results[0].value
assert list(result.values(SummaryField.ESTIMATE)) == [2., 4., 5.]
```

For precomputed intervals, pass unique probabilities in `(0, 1]` to
`IntervalBands` in the order of the rows in the two endpoint matrices.
Each column corresponds to one original observation. Set both endpoints
to `None` to omit that interval. A missing pair interrupts only that level
of a line band. The center and other levels remain available.

`line(...).band_levels(bands)` and `point_interval(..., intervals=bands)`
draw larger probability levels first and preserve non-nested bounds. Use
`DataRole.INTERVALS` to read back the supplied values and `MemberKey.level(...)`
to pick or edit one level:

```python
from lichtung_plot import IntervalBands, line, point_interval

bands = IntervalBands(
    [0.5, 0.95],
    [[1.5, 2.4, 3.2], [1.0, 1.8, 2.5]],
    [[2.5, 3.6, 4.8], [3.0, 4.2, 5.5]],
)
p_line = line(x=[1.0, 2.0, 3.0], y=[2.0, 3.0, 4.0]).band_levels(bands)
p_est = point_interval(category=["A", "B", "C"], estimate=[2.0, 3.0, 4.0], intervals=bands)
```

Attached results are available on `Bar`, `HorizontalBar` and `Coefficient`;
pairwise results on `Bar`, `HorizontalBar`, `StackedBar`,
`StackedHorizontalBar`, `Boxplot`, `Violin` and `Raincloud`. Call
`significance_attached` or `significance_pairwise` with an optional `data`
argument, positional or keyword: omit it to use the main source, pass a table
to read its columns, or pass explicit `None` to accept direct values only.
Targets are ordinary categorical variables, optional category/series pairs, or
explicit `target_value`, `left_value` or `right_value` literals. Only explicit
`target_value`/`left_value`/`right_value`, `mark` and `facet` arguments select
scalar broadcasting; a one-element variable remains a vector. `facet` selects
one literal raw level or grid pair; `split` binds a per-result facet variable;
`split_row` and `split_column` bind both dimensions of a grid. Supply only one
of these scope forms.

`marks` can be numeric values with `mapping` omitted, categorical values with
an explicit `mapping`, or a literal `mark` with both omitted. A literal `mark`
is a displayed p-value, `"ns"`, or one to four stars. Values at or above 0.05
display as `"ns"`; smaller values use the conventional one- to four-star
thresholds. `mapping=None` is invalid. Duplicate pairs in an ordered mapping are
kept so the renderer can validate the keys actually used. Targets and facet
values are raw levels, not semantic field keys or display aliases. The caller
supplies tests and adjustments; the renderer computes neither.

`elements.SignificanceLayout` is an immutable local policy for supplied pairwise
comparisons. Construct it with keyword-only `placement` (`"inside"` by default
or `"outside"`), `order` (`"anchor"` by default or `"span_ascending"`),
`hide_ns=False`, and optional finite nonnegative CSS-pixel `step_px` and
`tick_height_px` (`None` inherits the panel theme). `copy_with(...)` derives a
new value; the getters return the declared overrides without computing bracket
positions. Pairwise families accept `plot.significance_layout(layout)` and copy
it to the primary layer. `None` clears the local policy and restores theme
spacing and anchor order, and other families reject this call.
`plot.get_significance_layout()` returns the declaration or `None`; a `Layer`
snapshot from `read_element(...)` provides both `get_significance_layout()` and
`get_significance()`. With `"outside"`, the plot reserves a measured outer band
beyond the increasing value edge without expanding a fixed data window;
`"inside"` allows automatic data-limit expansion. `order="span_ascending"`
packs brackets by their actual projected span before using the fallback order.
`hide_ns=True` hides only supplied results that display as `"ns"`; their
declaration, batch, source position and facet assignment remain intact.
Supplied values, series targets and source bindings do not change.

`Output.layout_report()` exposes each `LayoutNode.significance` as a tuple of
immutable `SignificanceComparison` records in original annotation order:
`source_index` is the original input position, including hidden entries;
`placement` is `"inside"` or `"outside"`; `is_hidden` reports suppression;
`level` is the zero-based bracket tier nearest the data; and `line` and `tips`
each contain two `(x, y)` endpoints in output CSS pixels, measured from the
top-left corner, or `None` when hidden. Full and Style recipes keep
`significance_layout`; applying a Style recipe replaces the local presentation
policy without replacing supplied results or bindings.

```python
from lichtung_plot import bar
from lichtung_plot.elements import SignificanceLayout

p = bar(category=["Control", "Treated", "High"], estimate=[1.0, 1.6, 2.1])
p.significance_pairwise(left_value="Control", right=["Treated", "High"],
                        marks=[0.04, 0.20])
p.significance_layout(
    SignificanceLayout(placement="outside", order="span_ascending",
                       hide_ns=True, step_px=14, tick_height_px=4)
)
p.encode("svg")
p.significance_layout(None)  # restore theme spacing and anchor order
```

### Bar extents and directed records

`bar` accepts `height`, `start`/`end`, and matrix `heights`/`estimates`
forms in addition to samples and absolute estimates. `height` is a signed delta
from `baseline`; `start`/`end` are directed absolute endpoints and reject a
baseline. Chained `.bar_width(...)`, `.baseline(...)`, `.spacing(...)` and
`.bar_align(...)` declare full entity width, baseline, intra-group gap and
alignment independently. Read them with `.get_bar_width()`,
`.get_baseline()`, `.get_spacing()` and `.get_bar_align()`; clear width or
baseline with `.clear_bar_width()` or `.clear_baseline()`. `.spacing(gap=...)`
declares a ratio of the series sub-slot; `data=`, `duration=` and `px=` declare
the net gap in original units, exact time or CSS pixels. When both width and
gap are explicit, each grouped body is allocated by its full width and
half-gap padding on both sides around the original anchor. Bound vectors,
matrices and `CellValues.keyed` tables follow original entity keys. The same
prepared centers and endpoints drive error arms, attached significance labels,
supplemental bar points, picking and recipe readback.

Each matrix has one row per category and one column per series, in the order
of `categories` and `series_keys`. Use `minus` and `plus` for nonnegative
distances from each bar end. The first bar below ends at 7, so its error
limits are 6 and 9.

```python
import lichtung_plot as lp

plot = lp.bar(
    categories=["Control", "Treated"], series_keys=["A", "B"], baseline=10.,
    heights=[[-3., 2.], [4., 5.]],
    minus=[[1., 1.], [2., 3.]], plus=[[2., 1.], [1., 4.]],
)
plot.encode("svg")
```

To specify absolute limits, replace the two distance matrices with `lower`
and `upper` matrices of the same shape. Each pair must enclose its bar end.
With `estimates` the matrix already gives the end, even with a nonzero baseline.

For `start`/`end` records or matrix `estimates`, apply `minus` and `plus` at
the original end before converting the two limits. For example, a period of
3 s with distances of 1 s and 3 s spans 2–6 s. Displayed as frequency, the
limits are 1/6 and 1/2 Hz. A distance without a unit inherits the source
axis unit, even if the end column is in milliseconds. Signed heights require
an affine conversion.

### Alpha, series keys and numeric policies

Alpha values are finite opacity coefficients from 0 to 1. Lists, tuples and
external numeric arrays use the same range; Booleans and missing values are
rejected. Set one fixed opacity with `point_alpha(fixed=0.5)`, one value per
observation with `point_alpha(values)`, broadcast one bound value with
`single=`, or reset with `point_alpha(None)`. Line and fill have matching
setters. For wide data, `Wide.cells(values)` addresses expanded cells and
`Wide.columns()` uses the generated column keys for categories, series or
facets; `Alpha.keyed`, `.columns` and `.bins` create independent alpha
bindings. Choose exactly one mapping from `linear`, `log10`, `threshold`,
`continuous` or `categories`. Keys match raw values, not display aliases.
Mappers run when values are bound and are not stored as persistent callbacks.
Alpha never filters observations, changes values or alters which observations
belong to a series. See the [alpha mapping example](#python-alpha).

Use `series_key` to name a whole Scatter plot or ordinary Line. For example,
`model.series_key("Fit")` adds a legend entry alongside the model's mapped
keys. `model.get_series_key()` returns `Text("Fit")`, and a `Text` argument
keeps its full content and styling. `False` hides the series entry; `None`
restores the automatic policy, and readback returns those values.
`host.overlay(model)` inherits the request; `host.overlay(model, key=None)`
clears the name only for that attachment. `key=False` suppresses the attached
primary's automatic keys, and `key="Prediction"` replaces its discrete entries.
The same rule applies to `host.add(layer)` for a layer read from a plot.
Independent point-layer entries keep their own labels.

`NumericFormat`, `NumericPrecision`, unit, locale and factor policies, and
`TickGeneration` locators describe how to display values without turning
coordinates into formatted strings. `NumericFormat.from_specifier(...)`
compiles a display policy; it does not transform data. Theme and text behavior
are described under [themes](#themes) and [text and annotations](#text).
Persistent callbacks are stored separately for each target.
`numeric_format(format, target=...)` applies to x/y major and minor ticks,
secondary and floating-axis ticks, Matrix variable ticks, color, size, width
and alpha guide labels, Heatmap values, Coefficient estimate labels and
Waterfall totals; specialized setters use the same targets. Tick-generation
callbacks attach to x/y axes, and `TimeTicks` callbacks to temporal axes. A
callback's context and nested views are valid only during that call. Copies
keep unedited callbacks; rendering or exporting again may invoke them again,
while publishing a frozen `Output` does not.

### Arrange panels with Canvas

Build a grid with `Canvas.grid(rows, columns)` or a mosaic with
`Canvas.mosaic(...)`. Place an item with
`page.panel(row, column, item, name=...)`, and reserve deliberate blank space
with `page.reserve(row, column, min_width=..., min_height=..., name=...)`.
Reservations take part in grid sizing; placing content into a named reservation
fills its whole footprint. `name_panel(row, column, name)` names an existing
panel, `slots()` lists the grid's cells, spans and reservations, and
`overwrite=True` replaces existing content. Set spans with `column_span=` and
`row_span=`.

`Canvas.free()` creates a gridless canvas. Place an item with a fractional
`(left, top, width, height)` tuple or `LayoutRect.fraction(...)` /
`LayoutRect.pixels(...)` as `rect=`, with `at=`/`box=` using CSS pixels, a
`PlacePoint`, `RectRef` or `BoxTarget`, or by passing a complete `Placement`.
These placement forms are mutually exclusive. `free_panels()` lists free items
in current paint order. `get_rect(path)` and `set_rect(path, rect)` read or
change a `LayoutRect` declaration (`get_rect` returns `None` for `at`/`box`
items). `move_free_panels(...)`, `remove_free_panels(...)` and
`replace_free_panel(path, item)` manage items and never reuse canonical paths.
Failed moves, removals or replacements leave the canvas unchanged. Replacing
content invalidates old element references while keeping the panel's path,
name, order and placement declaration.
`Output.layout_report().rect(RectRef.panel(path))` reports the frozen measured
rectangle, not the authored one.

`Canvas.split(*, x_cuts=(), y_cuts=())` creates an ordinary Canvas grid with
explicit CSS-pixel or fractional cuts. Cuts must be in bounds and ordered;
invalid cuts fail instead of being sorted or ignored. Full and Layout recipes
keep split cuts, and Style capture and `apply_style` preserve them.
`canvas.subgrid(row, column, child, ...)` places a nested Canvas;
`canvas.panel` also accepts a child Canvas with the same grid, span, named
override and free-rectangle forms as a Plot. Address nested panels with full,
prefixed `PanelPath` values, and bind a nested reserved or vacant cell with
`RectRef.slot(row, column, *, owner=...)` (defaulting to the root grid, or
naming the owning nested Canvas). Nested fixed images and frozen content keep
their own frames and do not expose internal axes as layers of the enclosing
Canvas.

Declare track sizes with `layout.TrackSize`: `natural()`, `fixed(px)`,
`weight(w)`, `minmax(min_px, max_px)` and
`aspect(opposite_index, width_per_height)`. An aspect track references only one
opposite track, excluding gaps and gutters; it requires a finite positive ratio
and an in-range opposite index, and does not grow with content. Use
`Canvas.align(axis, panels, box=..., edges=...)` to align sibling plotting areas
or whole allocated panel boxes. `box="plot_area"` requires sibling Plots with
one direct scientific area, while `"allocated"` also aligns text, elements,
axes, images and nested canvases as whole panels. Invalid selectors, fewer than
two members, cross-level targets or non-Plot plot-area targets fail without
changing the canvas. Alignment changes geometry only; each member keeps its own
domain, ticks and labels. `range_group` and `scale_group` (with the rules in
[facets and Canvas](#composition)) share scientific axes without changing
geometry; conflicting windows or incompatible tick policies fail before
callbacks run.

`plot.component(item, *, side=None, gap=None, facet=None, target=None)`
attaches a local `Element`, `Text`, `TextPanel` rail, `GridLines`, a borrowed
`Axis` and `Ticks`, an authored legend, a table or fixed media. On a faceted
Plot, every rail, borrowed axis, `GridLines` declaration or floating component
needs an explicit occupied-panel target; an untargeted `GridLines` covers all
occupied panels. `facet=` names one literal original key (including `"all"` if
that is a real key) or a typed crossed address. `target=` accepts `"all"`, a
`PanelPath`, a path sequence or a reusable `PanelSelection`. Invalid targets
leave existing components unchanged. `get_components()` returns ordered
`PlotComponent` snapshots with `side`, `gap`, `get_target()` and getters for the
attached item; reattaching a view preserves its side, gap, target, grid breaks
and placement unless overridden. Floating components use
`plot.component(item, at=..., box=..., ...)` or `plot.component(Placement(...))`.
Full recipes keep floating components and insets. Use
`GridLines.major(axis)` / `GridLines.minor(axis)` and
`Axis.from_panel(path, axis)` to borrow tick positions. `Axis.from_panel(...)`
and standalone `Axis` and `Ticks` also work in `compose` and `Placement`, and
Full recipes keep axis and tick placements. Attach `GridLines` to a Plot with
`plot.component(item)` and no side or gap; it cannot be placed directly, and
Full recipes keep `GridLines` components.

`Element.group(children).layout(BadgeLayout())`, or a custom
`layout.ComponentLayout`, adds responsive layout to a standalone group or a
Plot component rail. The protocol implements `intrinsic(ctx)` and
`measure(ctx, constraints)` and returns a `ComponentPlan` or
`ComponentFitMiss`, using real size, baseline, ink and clip measurements. The
context is valid only during that synchronous call on the originating thread;
outdated contexts, plans or placements from another host are rejected, Python
exceptions propagate unchanged, and frozen outputs do not run layout again.
Responsive groups may contain other responsive groups; an ordinary group can
keep an icon and its labels together as one unit. Plot layers, overlays,
`LegendSymbol.build` and recipes do not support responsive layouts. To bend
text along a curve, use `Element.pathtext(path, "North", transform="local")`
with a `Path2D`.

`guides.Legend` declarations, `Legend.groups([...])`, `LegendGroup`,
`LegendEntry` and `LegendSymbol` can be attached or placed directly.
`plot.legend_content(prepend=..., append=..., edit=..., replace=...)` and the
matching Canvas method edit an automatic legend on top of an unedited baseline.
`replace=` cannot be combined with the incremental keywords, and calling with
no arguments restores automatic generation. `get_legend_content()` returns a
read-only `LegendContent` snapshot. `LegendRef.group(...)`, `LegendEdit` and
`LegendAnchor` address groups and entries of an automatic legend for
replacement, insertion, removal, movement or updates; references require the
plot to keep its automatic legend. `Legend.shared()` and
`Legend.from_panel(path)` move a live effective legend through
`Canvas.panel(Placement(...))` or a floating `plot.component(...)`. Only one
editable destination can claim each guide, and shared or panel-sourced legends
cannot be attached as a side guide rail. Full recipes keep authored legends,
legend edits and legend-route placements. `LegendSymbol.image(asset, ...)` wraps
an `ImageAsset` without reading a path again. `LegendSymbol.build(callback, ...)`
builds a key through a callback once per effective operation, propagates
exceptions unchanged and allows retry. `LegendGroup.colorbar(scale, ..., domain=...)`
and `AlphaMapping` create standalone colorbar or alpha declarations; conflicting
domains fail immediately, and scales without a domain are validated during
preparation.

### Facets: split one plot and share axes

Use `facet_row`, `facet_column`, `facet_grid` or `facet_wrap` to split one plot
(the Rust `FacetSpec` equivalents are described under [facets and
Canvas](#composition)). A plot in a Canvas keeps one panel path per facet, for
example `PanelPath.root().panel(name).facet(("N", "dry"))`, or
`PanelPath::from((0, 1)).facet("B")` in Rust. Facet addresses use the
levels-only model shared with `layout`: `FacetKey.raw(key)` keeps a tuple or
other raw key as one level, `FacetKey.nested(*levels)` combines two or more
levels, and `FacetMargin.total()` selects a total distinct from the literal
`"all"`. `FacetCell.single(level)` and `FacetCell.grid(row, column)` build
addresses; use `FacetCell.single(...)` for a tuple-valued single key, since a
two-tuple address is a grid cell. Equality and hashing keep values apart even
where Python equality would merge them, such as `True`, `1` and `1.0`, or
`-0.0` and `0.0`. Literal `"all"` is still a raw key; `target="all"` broadcasts.

Use `p.facet_empty("keep")` to show missing combinations of existing levels.
Place an explanation with
`p.text_annotation(TextPosition.axes(0.5, 0.5), "No sample", facet=("S", "dry"))`.
Fractions start at the lower left; an empty panel can have a theme and explicit
relative-position text but has no data axes. `"drop"` is the default;
`get_facet_empty()` reads the policy on both `Plot` and `Faceted`, and
`Faceted.facet_empty(...)` sets it on an independent root.

`theme_in(theme, facet=... | target=...)`, `axis_in(...)` and
`get_theme_in(path)` set or read local theme and axis overrides. Only explicit
theme overrides are stored: the root theme or default and any inherited theme
do not become per-panel entries, while `target="all"` writes an explicit
override for every occupied panel. `theme_in(None, ...)` clears an override.
`axis_in` accepts the same options and local secondary axes as a Plot and
validates the whole call against the receiver's state at entry, changing
nothing on failure. Both `Plot` and `Faceted` provide
`select_panels(*, row=None, column=None, margins=True)`, which checks the
original-key rules immediately and returns a reusable `layout.PanelSelection`
without keeping a reference to the source figure. Passing it as `target=`
resolves it again against the current receiver. `Plot.component(...)` uses the
same `facet=`/`target=` parsing, including `PanelSelection`, for rails,
`GridLines`, borrowed axes and floating placements.

`facet_space("equal" | "by_x_span" | "by_y_span" | "by_both")` and
`get_facet_space()` set and read how panel tracks are sized.
`facet_axes(mode, labels=None)` controls primary tick labels and rejects
`mode="outer", labels="all"`. `facet_shrink(bool)` chooses whether positions are
trained on final drawn geometry (`True`) or raw samples (`False`) and accepts
only Python `bool`; `get_facet_shrink()` returns `None` until set.
`facet_scales("fixed" | "free_x" | "free_y" | "free")` and
`facet_order(*, rows=None, columns=None)` update a facet root atomically and
leave order, themes and scales unchanged on error. `get_panel(PanelPath)`
returns an independent Plot of the same family with its own callbacks and
theme settings; `replace_panel(path, plot)` replaces one original key while old
snapshots remain isolated. Full recipes keep acquisition order and rebuild
through `RecipeFigure::Faceted`; conflicts between shared scales are checked
during preparation, so retry with `free_y` or another compatible setting.

Independent plots form a `Faceted` root through
`facet_series(panels, *, layout=...)`, where `panels` is an ordered iterable of
`(original key, Plot)` pairs and `layout.FacetLayout` chooses row, column, grid
or wrapped placement. Each item is captured as a snapshot when iterated, without
keeping the external Python Plot or source table; duplicate keys, wrong
dimensions, empty input and non-Plot items fail early. `Faceted` supports
`copy`, sizing, theme and legend-policy settings, `source_rows`, `theme_in`,
`select_panels`, `facet_scales`, `facet_order`,
`facet_axes`, `preflight`, `layout_report`, rendering and picking, the usual
publication methods, `compose`, and Full `get_recipe`/`recipe`. It also
provides `elements`, `element_ref`, `element_info`, `element_properties`,
`read_element` and the supported element edits, `data_roles` and `data` with
the same arguments, references and errors as `Plot` and `Canvas`. Use
`series.legend_policy("shared").legend_composition("separate")` to combine
compatible keys from independent panels into one legend with separate sections;
`"hidden"` hides legends and `"per_plot"` restores each plot's own settings.
Shared-scale conflicts are checked during preparation, and `get_panel` still
returns each panel's local legend.

### Map observations into facets

`facet_map` builds a `Faceted` from a table or array. Map local names to source
selectors to declare the columns your drawing function reads. For example, plot
mass against time per site and add regional summaries:

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import PanelDraw
from lichtung_plot.layout import FacetVars

table = pd.DataFrame({"region": ["N", "N", "N"], "site": ["A", "B", "A"],
                      "time": [1., 2., 3.], "mass": [3., 4., 5.], "id": [10, 11, 12]})
points = PanelDraw.function(
    lambda s: lp.scatter(x=s.numeric("t"), y=s.numeric("m")),
    numeric={"t": "time", "m": "mass"},
)
page = lp.facet_map(table, row=FacetVars.nested("region", "site"), draw=points)
page.source_rows("id").facet_margins(over=["site"])
```

Each occupied panel receives a read-only `data.PanelData`. `s.data` contains
only the fields you declared through `numeric`, `category`, `boolean` or `id`;
`s.slots` gives parent row positions and `s.source_rows` gives their bound row
IDs. Pass native columns directly to keep this row relationship. Rebinding IDs
runs affected draws again; rendering and reordering do not.

`page.map_facets(draw, target=selection, mode="overlay")` adds layers; the
default `mode="replace"` replaces child plots. It also accepts `facet=` to
target one facet. A failed batch leaves earlier children in place.
`facet_margins(over=..., mode="independent", draw=...)` pools only the named
fields; the default `"nested"` also pools inner fields.
`facet_shrink(False)` includes corresponding raw measurements when training
positions. Function draws remain process-local.

If a plot already has a row split, `plot.map_facets(lp.scatter)` builds a new
root from its captured X and Y columns. Pass `draw_options={"y": "mass"}` to
use an extra column; only the new selection reads the table. A function draw can
read original roles as `s.x` and `s.y`. The source plot and its layers stay
independent of the new root. For a native constructor, put its arguments in
`draw_options`, for example
`lp.facet_map(table, row="site", draw=lp.scatter, draw_options={"x": "time", "y": "mass"})`;
the same syntax works with `map_facets` and `facet_margins`. The constructor
receives panel fields automatically, so omit `data`. These draws can be saved
in a Full recipe.

You can also reuse a Full Plot recipe through `PanelDraw.recipe`, for example
`draw=PanelDraw.recipe(Recipe.read("pair.toml"), bind={"data": PanelRole.DATA})`.
Import `Recipe` from `lichtung_plot.recipe` and `PanelRole` from
`lichtung_plot.data`. The draw saves the declaration and populates it only from
the fields you bind to the supplied table; it never reads the child recipe's
default file. `PanelRole.X`, `Y` and `VALUE` require matching roles on the
parent panel; a column merely named `"x"` does not create one.

An existing `Plot` passed as `draw=` to `facet_map`, `map_facets` or
`facet_margins` produces independent snapshots with their own rows, IDs, axes
and callbacks. Changing `source_rows`, `hue` or `group` on the parent does not
rewrite it, and later edits to the source Plot do not affect mounted copies.
Full capture stores it as `draw.plot`; a projected `PanelDraw.recipe` is stored
as `draw.recipe`; a function draw is process-local, and Full capture reports
its actual draw path (`faceted.map.draw` here) without running it again.

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import DataRole, PanelDraw, PanelRole
from lichtung_plot.layout import PanelPath

table = pd.DataFrame({"group": ["A", "B", "A"], "x": [1., 2., 3.], "y": [4., 5., 6.]})
fit = lp.line(x=[0., 4.], y=[1., 5.]).source_rows([70, 71])
page = lp.facet_map(table, row="group", draw=fit).source_rows([20, 21, 22])
assert page.get_panel(PanelPath.root().facet("A")).data(DataRole.X).source_rows == (70, 71)

inner = lp.scatter(pd.DataFrame({"x": [0.], "y": [0.]}), x="x", y="y").get_recipe()
projected = PanelDraw.recipe(inner, bind={"data": PanelRole.DATA})
assert lp.facet_map(table, row="group", draw=projected).get_recipe().bindings()

local = PanelDraw.function(
    lambda s: lp.scatter(x=s.numeric("x"), y=s.numeric("y")),
    numeric={"x": "x", "y": "y"},
)
local_page = lp.facet_map(table, row="group", draw=local)
local_page.encode("svg")
try:
    local_page.get_recipe()
except lp.DataError as error:
    assert "faceted.map.draw" in str(error)
```

### Marginals, matrices, insets and zoom

`lp.marginal(data, x=..., y=..., joint=..., top=..., right=...)` mounts regional
drawings at `PanelPath.root().marginal(region)`.
`MarginalRegion.JOINT`, `MarginalRegion.TOP` and `MarginalRegion.RIGHT` select
the region. The joint region receives paired X and Y values; Top receives
paired x as `Value`, and Right receives paired y as `Value`. Function draws
read the projection through `s.x`/`s.y` or `s.value`; an existing `Plot` keeps
its own rows. On Right, physical X is the statistic axis, so
`axis_in("x", target=right, ...)` edits the theoretical normal quantiles for
`right=lp.qq`. Observations run vertically on Right and horizontally on Top and
in univariate Matrix cells. `get_panel(path)` returns a detached snapshot with
physical axes. Its Full recipe records `axis_order = "transposed"` when needed,
such as a Right histogram or a Top Q-Q plot; remounting on the same side keeps
the axes and layers. A detached projected `xy`/`samples` recipe keeps
non-contiguous `row_slots` plus original column positions and IDs (`row_slots`
still expects columns of the original length); declarations that cannot be
ported, such as callback formatters, fail capture with the actual reason.
Export the parent if new data should recompute paired membership.
`theme_in(None, target=path)` clears the explicit override.

`lp.matrix(data, x_vars=cols[...], y_vars=cols[...], corner=True)` selects an
ordered rectangle of raw keys. `PanelPath.root().matrix(x, y)` and
`pair_mark(x, y, ...)` address original keys, while `corner` masks positions
(columns to the right of the row diagonal) before keys are matched, so a masked
pair rejects `pair_mark`. `pair_mark` overrides one occupied pair and
`clear_pair_mark` resumes `diagonal`/`off_diagonal`/`lower`/`upper`; clearing
the last pair with no other rule restores a native Matrix recipe. `theme_in`
and `axis_in` accept explicit region paths or `target=[...]` lists for mounted
drawings. Unmounted native default regions (built-in kernel density, density or
scatter without a mounted child) must be selected separately, so a control
batch mixing native default and mounted regions fails atomically. Inset
`target` batches follow a different rule and may select both. Row-faceted plots
also accept `facet=`.

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import DataRole, PanelData
from lichtung_plot.layout import MarginalRegion, PanelPath

right = PanelPath.root().marginal(MarginalRegion.RIGHT)
top = PanelPath.root().marginal(MarginalRegion.TOP)
def counts(s: PanelData):
    return lp.histogram(samples=s.value).bins(count=5)
chart = (lp.marginal(x=[1., 3., 0., 2.], y=[1., 4., 2., 3.], top=counts, right=counts)
         .source_rows([10, 11, 12, 13])
         .theme_in(lp.Theme.science(), target=[top, right])
         .axis_in("x", target=right, title="count"))
assert chart.get_panel(right).data(DataRole.SAMPLES).source_rows == (10, 11, 12, 13)
chart.theme_in(None, target=right)

frame = pd.DataFrame({"t": [0., 2., 1.], "v": [2., 1., 4.], "w": [1., 3., 2.]})
fit = lp.line(x=[0., 4.], y=[1., 5.]).source_rows([70, 71])
grid = lp.matrix(frame, x_vars=lp.cols["t", "v"], y_vars=lp.cols["v", "w"],
                 corner=True, lower=fit).source_rows([10, 11, 12])
cell = PanelPath.root().matrix("t", "w")
assert grid.get_panel(cell).data(DataRole.X).source_rows == (70, 71)
grid.pair_mark("t", "w", "blank").clear_pair_mark("t", "w")
grid.encode("svg")
```

`plot.inset(child, *, rect, facet=None, target=None, connectors=False, source_window=None)`
captures a child Plot into the parent's final scientific plotting area and
returns the parent. A bare `(left, top, width, height)` tuple is a fraction of
the parent's final plotting area; use `LayoutRect.pixels(...)` for fixed CSS
pixels or `LayoutRect.fraction(...)`. A faceted parent requires `facet` (one
literal raw or crossed facet key; `facet="all"` addresses a literal key named
`"all"`, never a broadcast) or `target` (`"all"` broadcasts; a `PanelPath`, a
`PanelSelection` or a sequence of paths selects panels). The keywords are
mutually exclusive, and explicit targets must name occupied panels. Matrix and
Marginal can be inset children. To place an inset inside a composite, pass one
or more explicit region paths as `target`, such as
`PanelPath.root().marginal(MarginalRegion.RIGHT)`; each region uses its own
final plotting area and the same original inset index.

`connectors=True` joins the source frame to the inset. Without `source_window`,
the child's axes must correspond to the parent's so the renderer can infer the
parent frame from the child's actual final window. Pass
`AxisWindow2D(x=(lo, hi), y=(lo, hi))` as `source_window` to mark an explicit
parent-data region without changing the child window; its typed numeric, date,
instant and duration bounds and validation preserve nanoseconds, timezone
metadata and fold readback. Each selected child lives at
`PanelPath.root().facet(key).inset(index)` or `PanelPath.root().inset(index)`
on a single-panel parent, with nested `.inset(...)` steps in declaration order.
A broadcast mounts independent occurrences at each occupied panel.
`PanelPath.inset(index)` accepts `SupportsIndex` using the nonnegative index
protocol. Child text metrics, outlines, elements, edits, projections, picking,
nested insets and repeated Canvas mounts resolve through each actual
`PanelPath`. Attaching snapshots the receiver before rect/target conversions and
`PanelSelection` resolution, and snapshots the child's configuration and
callbacks without keeping the child Plot alive. If the parent changes during
conversion, insertion fails without changing anything; Python exceptions
propagate unchanged. Full recipes keep insets and their child bindings.

`Canvas.facet_zoom` mounts two editable panels named `context` and `zoom`. Give
`x_limits`, `y_limits` or both; the detail uses the same observations and
inherits each omitted axis from the overview, including automatic ranges. The
first rendering shares y when only x limits are given. The next step gives the
peak its own y window and marks a slightly wider interval on the overview:

```python
from lichtung_plot import Canvas, line
from lichtung_plot.coordinates import AxisWindow2D
from lichtung_plot.layout import ZoomRegion

signal = line(x=[0., 12., 13., 14.5, 30.], y=[0., 2., 8., 3., 1.]).x_limits(0., 30.)
page = Canvas.facet_zoom(signal, x_limits=(12., 14.5), zoom_ratio=1.5).size(960, 400)
overview = page.render()
page.axis_in("zoom", "y", window=(1., 9.))
marker = AxisWindow2D(x=(11., 15.), y=(0., 9.))
page.set_zoom_region(ZoomRegion("context", "zoom", source_window=marker))
assert page.get_zoom_regions()[0].source_window == marker
detail = page.get_panel("zoom").title("Peak")
assert page.render().encode("svg") and detail.render().encode("svg")
```

`source_window` changes only the overview marker. Without it, the band and two
links follow the detail's actual window. Use `show_region` and `connectors` to
show or hide them. `side` places the detail on `left`, `right` (default), `top`
or `bottom`, and `zoom_ratio` sets its relative track weight. `get_panel`
returns an independent Plot. Edit the mounted detail with
`page.axis_in("zoom", "y", window="auto")`, or make it follow the overview again
with `page.set_zoom_region(ZoomRegion("context", "zoom", inherit_axes=("y",)))`.
`page.remove_zoom_region("context", "zoom")` detaches the regions while keeping
both panels.

### Tables and reusable recipes

`Table` declarations and detached `Cell` values attach through the same
`plot.component(..., side=..., gap=..., facet=...)` rail path. A mounted table
keeps its cell values, sources, display overrides, spans, headers, tracks,
numeric formats and explicit or construction-default theme.
`get_components()[i].get_table()` returns an isolated `Table` snapshot (or
`None` for other component kinds), and reattaching the view keeps side, gap,
target and theme without replacing the source table.

```python
from lichtung_plot import NumericFormat, Text, scatter
from lichtung_plot.plots import Cell, Table

table = (
    Table.empty(2, 2)
    .set_cell(0, 0, "A")
    .set_cell(0, 1, 3)
    .set_cell(1, 0, "B")
    .set_cell(1, 1, 5)
    .column_headers(["site", "n"])
    .table_value_format(1, NumericFormat.from_specifier(".1f"))
)
cell = Cell("total", display=Text("All sites"), column_span=2)
host = (
    scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    .size(640, 420)
    .component(table, side="bottom", gap=6.0)
    .component(cell, side="right", gap=4.0)
)
host.encode("svg")
```

Recipes save the actual input selections and configuration, so you can supply
new observations later without writing old rows into TOML. Use
`get_recipe()`/`recipe(path)` for a Full recipe; `get_recipe(scope="style")` and
`apply_style(...)` transfer compatible appearance while keeping the target's
data and prose. On a Canvas, `get_recipe(scope="layout")` keeps named grid
anchors and layout policies for later filling. Rebuild a Full recipe with
`recipe.build(...)`, and check `recipe.bindings()` for binding names and
requirement types. A Full recipe rebuilds the concrete plot or figure family.
Functions, process-local callbacks and nonportable declarations fail capture
with a specific reason instead of being silently replaced. `CompositionPlan`
keeps an ordered list of placements over its own native or fixed-image base.
The Rust equivalents are `get_recipe`, `get_recipe_with_scope`,
`recipe::Bindings` and `build_with`; rebuilding a Full recipe returns the
actual `RecipeFigure` variant.

To bend text along a path, use `plot.pathtext(route, "North", bend=True)` or
`Element.pathtext(route, "North", bend=True)`, with a `Path2D` or live
`ElementRef` as `route`. An independent table can use
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`. Read
the setting with `element.get_path_text().bend`. Continuously bent text needs
outlined SVG or PNG. Full recipes store `guide.bend` and the original `Path2D`
or the independent layer's `x`/`y` selections; query the rebuilt plot for fresh
references. Use `repeat_groups(true)` to label each original connection group
and `group(key)` to edit one label. Style recipes match path labels by the same
position in the named layer and its groups, keeping the target's words, path,
direction, station, bending, gap and group edits; an ordinary text element
cannot stand in for a path label.

### Complete Python reference programs

These four examples use supported input routes and the same native renderer.
Choose a Python environment as described under [running the complete
examples](#build-docs), then run one from the repository root, for example:

```sh
"$LICHTUNG_PYTHON" -I -B bindings/python/examples/scientific_composition.py
```

With no argument, an example writes into the working directory; an optional
directory argument redirects output. Each complete source includes input
construction, composition and all three publications.

<a id="python-inputs"></a>
### One assay through four input routes

[简体中文](../zh-CN/index.html#python-inputs)

![The same synthetic assay through native Python, NumPy, pandas and eager Polars](gallery/python-inputs/four_inputs.svg)

All four panels bind the same time, response and group values. NumPy selects
columns by position; pandas and Polars select named fields. The unused pandas
Decimal and Polars Struct columns show that binding selected variables does not
convert the whole table. All four panels label their quantities with the same
units.

```python
{{#include ../../../../bindings/python/examples/four_inputs.py:example}}
```

[Complete source](examples/lichtung-plot-python/four_inputs.py) ·
[Full-size SVG](gallery/python-inputs/four_inputs.svg) ·
[Selectable-text SVG](gallery/python-inputs/four_inputs_text.svg) ·
[PNG preview](gallery/python-inputs/four_inputs.png) · [Python interface](#python)

<a id="python-figures"></a>
### Scientific composition: four kinds of input

[简体中文](../zh-CN/index.html#python-figures)

![Python Line, Bar intervals, unavailable Forest estimate and annotated Heatmap](gallery/python-figures/scientific-composition.svg)

The Line panel takes a wide y array, keeps the actual time coordinates and
draws both series separately. The Bar uses supplied illustrative bounds rather
than confidence intervals computed from samples. Forest marks the unavailable
estimate with an explicit status instead of inferring it from null values.
Black outlines on the Heatmap mark manually selected example cells; the Boolean
mask is a display choice, not a statistical flag and not a filter on the values.
All four panels use synthetic values and label their quantities.

```python
{{#include ../../../../bindings/python/examples/scientific_composition.py:example}}
```

[Complete source](examples/lichtung-plot-python/scientific_composition.py) ·
[Full-size SVG](gallery/python-figures/scientific-composition.svg) ·
[Selectable-text SVG](gallery/python-figures/scientific-composition-text.svg) ·
[PNG preview](gallery/python-figures/scientific-composition-preview.png) · [Python interface](#python)

<a id="python-alpha"></a>
### Alpha mappings: supplied coverage is not confidence

[简体中文](../zh-CN/index.html#python-alpha)

![Python categorical observation alpha and numeric Heatmap cell alpha](gallery/python-alpha/alpha-mappings.svg)

The Scatter mapper converts supplied coverage classes into opacity values; the
Heatmap uses a linear alpha mapping of supplied coverage fractions. Signal
values and color stay separate from coverage. Neither mapping implies
statistical confidence, and alpha never filters observations or changes their
values.

```python
{{#include ../../../../bindings/python/examples/alpha_mappings.py:example}}
```

[Complete source](examples/lichtung-plot-python/alpha_mappings.py) ·
[Full-size SVG](gallery/python-alpha/alpha-mappings.svg) ·
[Selectable-text SVG](gallery/python-alpha/alpha-mappings-text.svg) ·
[PNG preview](gallery/python-alpha/alpha-mappings-preview.png) · [Python interface](#python)

<a id="python-results"></a>
### Independent observations and supplied comparisons

[简体中文](../zh-CN/index.html#python-results)

![Python supplied trend and band beside Bar intervals, observations and comparison brackets](gallery/python-results/supplied-results.svg)

The Line shows four supplied trend positions and their band alongside six
independent observations and one legend entry for the whole point layer. The
Bar has three supplied intervals, six independent points and two supplied
comparisons. The literal `left_value="Control"` applies to both right-hand
comparisons; a one-element variable is not guessed to be a broadcast. Bounds
and displayed p-values are illustrative: the renderer does not fit the trend,
calculate a test or adjust p-values.

```python
{{#include ../../../../bindings/python/examples/supplied_results.py:example}}
```

[Complete source](examples/lichtung-plot-python/supplied_results.py) ·
[Full-size SVG](gallery/python-results/supplied-results.svg) ·
[Selectable-text SVG](gallery/python-results/supplied-results-text.svg) ·
[PNG preview](gallery/python-results/supplied-results-preview.png) ·
[Python interface](#python) · [Back to gallery](#gallery)
