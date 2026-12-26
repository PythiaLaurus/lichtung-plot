<a id="axes"></a>
## Axes and numeric presentation

[简体中文](../zh-CN/index.html#axes)

Axes separate three decisions: the scientific domain and units, tick positions
(`TickGeneration`), and the spelling of numbers (`NumericFormat`). Setting a
unit or a limit does not choose a formatter, and adding a suffix does not change
the data. This section starts with a complete numeric walkthrough, then covers
measured units, tick placement and date formats.

<a id="numeric-policies"></a>
### Walkthrough: six numeric contexts in one composition

![Numeric formatting policies across six Canvas panels](gallery/numeric-policies/numeric_formats.svg)

One formatting system can serve different scientific contexts. First construct
a percentage policy, a bounded adaptive policy and scientific notation. The
percent factor is explicit; changing displayed numbers does not change
coordinates:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-formatters}}
```

The scatter plot at the top left uses automatic tick positions. The callback
adds `start:` to the first y-axis label after formatting it as a percentage.
The point at 0.125 still lies at 12.5% of one unit:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-axis}}
```

Compare the heatmap cells with the color scale: the cells show fractions,
while the scale shows percentages. The remaining panels show how to label
close estimates, format waterfall totals in pounds, display powers of ten
on a forest plot, and share a scale factor.

The lower left uses `Scientific` with three significant digits. `1.00e0`
means 1.00 × 10⁰. To show `1.00` instead, use `Decimal` with two fractional
digits. The lower right deliberately repeats `km` on x and prints the common
factor ×10⁶ once on y. If all distances use kilometres, a single axis label
such as `Distance (km)` usually reads more easily. When values are in metres,
convert the axis to kilometres before labelling it that way.

Both SVG files come from a single rendered `Output`:

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-composition}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 05_numeric_formats`
to execute the complete example in the working directory.

[Complete source](examples/lichtung-plot/05_numeric_formats.rs) · [Shared output helper](examples/lichtung-plot/support/output.rs) ·
[Full-size SVG](gallery/numeric-policies/numeric_formats.svg) ·
[Selectable-text SVG](gallery/numeric-policies/numeric_formats_text.svg) ·
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html) · [Back to gallery](#gallery)

<a id="measurements"></a>
### Measurements and display units

A probe records 3, 12 and 18 millimetres. To compare its trace with a drawing in
centimetres, declare the measurements in mm and select cm for display. The point
at one second appears at 1.2 cm, while the original column remains available in
millimetres.

```rust
use lichtung_plot::{output::Format, units::Quantity, NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    let plot = Plot::line(
        NumericValues::new("time", [0., 1., 2.]),
        NumericValues::new("displacement", [3., 12., 18.]),
    )
    .x_unit("s")?
    .y_unit("mm")?
    .y_limits(0., 20.)
    .y_target_unit("cm")?;
    plot.save_with("displacement.svg", Format::svg())?;
    let step = Quantity::new(12., "mm")?.to("cm")?;
    assert_eq!(step.value(), 1.2);
    Ok(())
}
```

```python
import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.units import Quantity, UnitTarget

plot = lp.line(x=[0., 1., 2.], y=[3., 12., 18.]).x_unit("s").y_unit("mm")
plot.y_limits(0, 20).y_target_unit("cm")
plot.save_with("displacement.svg", "svg")
assert plot.data(DataRole.Y).numeric().unit.expression == "mm"

plot.y_target_unit(UnitTarget.automatic(domain="visible"))
plot.y_limits(Quantity(0, "mm"), Quantity(20, "mm"))
plot.save_with("automatic.svg", "svg")
```

The first window spans **0–2 cm** because the limits were entered while mm was
active. Moving the limit call after the fixed target makes the same numbers span
**0–20 cm**. A `Quantity` makes either order unambiguous. An automatic target
uses the training range by default; the second Python figure uses the visible
range instead. `NumericUnit` adds literal text to formatted numbers; use a
scientific target to move the coordinates.

When measured columns with different units share one axis, specify a common
target or request automatic selection. A bare column needs a source declaration.
A title such as “Distance (cm)” does not supply measurement information.

#### Marking a measured position

The guide and marker below both refer to the 12 mm reading at 1 s. The point is
specified in milliseconds and centimetres. You can change the display unit
after adding it; the marker radius stays in CSS pixels.

```python
import lichtung_plot as lp
from lichtung_plot.units import Quantity

trace = lp.line(x=[0., 1., 2.], y=[3., 12., 18.]).x_unit("s").y_unit("mm")
reading = Quantity(12., "mm")
trace.guide_horizontal(reading)
trace.add(lp.Element.point(x=Quantity(1000., "ms"), y=Quantity(1.2, "cm")).point_radius(5.))
trace.y_target_unit("cm")
frame = trace.render_for_picking()
assert frame.project(1., reading) == frame.project(1., 1.2)
frame.output.save_with("reading.svg", "svg")
```

A bare number in `frame.project` uses the displayed coordinates of that frame.
A `Quantity` keeps its own unit. The frozen projection still maps 12 mm to the
same point if you edit `trace` later.

<a id="distribution-units"></a>
#### Reading a distribution after changing units

A period histogram has two bins, 1–2 s and 2–4 s, with probability masses 0.25
and 0.75. Converting to frequency reverses their order. The second bin now spans
0.25–0.5 Hz, so its height is 0.75 / 0.25 = **3 per Hz**. The area still gives
the probability.

```python
import lichtung_plot as lp
from lichtung_plot.stats import BinField
from lichtung_plot.units import Equivalency

plot = lp.histogram(
    bin_lower=[1., 2.], bin_upper=[2., 4.],
    bin_height=[0.25, 0.375], bin_stat="density",
).x_unit("s").y_unit("1/s")
plot.x_target_unit("Hz", equivalency=Equivalency.period_frequency())
result = plot.stat_result()
units = {info.field: info.get_unit() for info in result.bins.fields()}
assert units[BinField.DENSITY].same_representation("1/Hz")
print(list(result.bins.values(BinField.WIDTH)))    # [0.25, 0.5]
print(list(result.bins.values(BinField.DENSITY)))  # [3.0, 0.5]
```

With samples, choose the bin width in the input unit. Here each bin spans one
second before conversion. Counts and their source rows travel with each bin.
Read `width` in the target difference unit, `frequency` in counts per unit and
`density` in probability per unit. `get_unit()` reports `count` for exact
integer counts in a measured histogram, and `None` for fields without a unit,
such as a group key.

With `.weights(mass)?`, `HistogramStat::Count` sums the weights.
`BinField::Count` retains exact record counts, including zero-weight rows.
If the weights are in kg and the displayed coordinate is in ms,
`HistogramStat::Frequency` yields kg/ms, `Density` yields 1/ms, and `Percent`
reports the mass share as a percentage. Use `get_weights()` to borrow the
bound column and `clear_weights()` to restore equal contributions.

Use `.hue(arm)` to color sample histograms by treatment. To inspect one
treatment, use `.stat_result_group(&panel, &GroupKey::single("X"))?`.
`BinField::Hue` retains the treatment key, and each bin exposes its
original observations. A separate `.group(replicate)` partitions the
samples further without adding colors.

For histograms with common edges, import `lichtung_plot::plots::Position`.
`.position(Position::stack())` shows the sum in each bin.
`.position(Position::fill())` shows shares of that sum. To place bars
side by side, use `.position(Position::dodge().width(0.8))`: the slots
occupy the central 80% of each bin on the displayed scale. Missing series
keep their slots across panels unless you add `.compact(true)`.
`.position(Position::stack().then(Position::dodge().by(["arm"])?))`
stacks separately for each bound treatment `arm`. Reading the results
still gives each series' original heights and units.

For a grid of sites by period, `.bin_scope(DistributionScope::by(["site"])?)`
trains one set of edges per site. Add `.normalization(DistributionNormalization::Pooled)`
to report each bin's share of the total mass admitted to bins across the plot
with `HistogramStat::Probability`.
The same declarations work with ndarray and Polars. Select
`GroupDimension::FacetRow` to refer to the row variable by role.

`Cumulative::Forward` and `Cumulative::Reverse` sum from opposite ends,
including the current bin. For example, `.stat(HistogramStat::Frequency).cumulative(Cumulative::Reverse)` gives the mass from each bin to the right
edge. `get_stat()` returns `Frequency`, while the result geometry records
`Count`. `BinField::CumulativeMass` and `BinField::Mass` let you compare
the running and individual masses.

Rust sample histograms, including the ndarray and Polars adapters, accept
`.bins(HistogramBins::edges(vec![0., 1., 4.])?)`. These coordinates use the
sample unit. By default each bin includes its left edge and the last bin
also includes the right endpoint. To put a sample of 1 in the first bin,
use `.bin_closure(BinClosure::Right)`. Both outer endpoints still count.

Use `.bins(HistogramBins::integers())` for integer counts, including
unobserved integers between the extremes. For a fixed width of 2,
`.bins(HistogramBins::width(2.).center(1.))` and
`.bins(HistogramBins::width(2.).boundary(0.))` both put edges at even values.
`get_bins()` returns the requested rule; `result.geometry().get_bins()`
returns the evaluated bins in display units.

To choose a finer width for larger samples, use
`HistogramBins::width_function(|s| Ok(if s.values().len() >= 100 { 0.5 } else { 1.0 }))`.
The width must be positive and finite. Use the sample unit for ordinary bins
and decades for `BinSpace::Log10`. `HistogramBins::edges_function` takes a
function returning 2 to 1,000,001 finite, strictly increasing edges in the
original unit. Logarithmic bins require positive edges.

Each preparation calls the function once for each required `bin_scope`
population, in first-seen order. The `SampleView` preserves observation
order, including zero-weight rows, original slots, optional IDs and weights,
the source unit and the keys defining the population. Each population
contributes only observations inside its own edges to a shared denominator,
the internal KDE and the rug. `get_bins()` borrows the rule. Full recipes
cannot store functions; frozen output reuses the evaluated edges.

For multiplicative spacing, use `.bin_space(BinSpace::Log10 { reference: 1. })`.
The reference is in the sample unit. With `.bins(HistogramBins::Count(2))`
and observations 1, 2, 10, 100, the edges are 1, 10, 100. The statistical
table reports 0, 1, 2 in log coordinates. The two equal masses give density
heights 1/18 and 1/180 per original unit. `.bin_measure(BinMeasure::Transformed)`
gives 0.5 per decade for each bin. A log display axis alone leaves the
original edges and density measure unchanged.

```rust
use lichtung_plot::{
    plots::HistogramInput, stats::HistogramBins, units::Equivalency, NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let periods = NumericValues::new("period", [1., 1.5, 2., 4.]).unit("s")?;
    let plot = Plot::histogram(HistogramInput::samples(periods))
        .bins(HistogramBins::Width(1.))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?;
    let result = plot.stat_result()?;
    for field in result.bins().fields() {
        let unit = field.get_unit().map(|u| u.expression());
        println!("{}: {unit:?}", field.name());
    }
    Ok(())
}
```

For a continuous density, each evaluated height is divided by the absolute
derivative of the coordinate conversion at that node. The kernel is fitted in
the original measurement space. Converting millimetres to centimetres scales the
bandwidth by 0.1. For period to frequency or wavelength to frequency there is no
single converted bandwidth: `DensityResult.bandwidth_unit` and
`HistogramResult.kde_bandwidth_unit` in Python return the original difference
unit; in Rust call `bandwidth_unit()` or `kde_bandwidth_unit()`. The entire
evaluated support must be valid, including nodes outside the visible window.

Standalone sample densities choose a built-in `kernel` (`gaussian`,
`epanechnikov`, `triangular` or `uniform`), a `bandwidth` rule (`scott`,
`silverman`, or a positive `Absolute(h)` width in the sample unit) and a positive
`adjust` factor. Scott and Silverman use the sample standard deviation; an
explicit absolute width also allows a singleton or constant group. Read the
declarations with `get_kernel()`, `get_bandwidth()` and `get_adjust()`;
scientific results and frozen `render_with_results()` entries retain the actual
kernel and bandwidth.

The same settings apply to sample violins and rainclouds, internal histogram
KDEs, native matrix diagonals and marginal strips. They retain the Gaussian
kernel and Scott rule by default. Each uses its own evaluation grid and
display scaling. A family keeps its nominal evaluation nodes when they leave
at least four intervals per fitted bandwidth; otherwise it adds nodes near
the samples for each bandwidth, preserves distinct exact endpoints, and skips
a gap only when the kernel has already fallen to zero at both ends. If the
grid cannot provide that resolution within 2,048 nodes, or the support cannot
be represented, preparation fails; each fit uses its actual observations,
positive weights and adjusted bandwidth. For a categorical profile use
`g.category()` and `g.series()`
in the bandwidth callback. Mounted panels have independent settings. Supplied
geometry and curves reject nondefault fitting options.

`Kernel::function(|u| Ok(1. - u.abs())).support((-1., 1.))` defines a
triangular kernel. These limits apply to the standardized offset
`u = (x − sample) / h`. Omit them to integrate on the whole real line.
Shapes must be finite and nonnegative. Supply `.integral(1.)` for a known
area or `.cdf(f)` for a normalized cumulative probability. The default
`.tolerance(1e-11, 1e-9)` allows 16,384 evaluations per integral. Failure
to converge within this limit raises an error.

`Bandwidth::function(|_| Ok(2.0))` selects two input units per group,
including singleton groups. `Bandwidth::factor_function(|_| Ok(0.5))`
selects half the sample standard deviation and requires nonzero spread.
Both receive a `SampleView` of positive-mass observations in source order.
Use `g.dimension(GroupDimension::Hue)` inside a function to read a group
key. `adjust` multiplies the resulting width. `get_bandwidth()` borrows
the configured policy; clone it to reuse it in another plot.

Use `.support(-1., 1.)` to evaluate an interval in sample units, or
`.clear_support()` for the automatic limits. The default `DensityBoundary::Truncate`
keeps observations outside this interval. For a physical boundary,
`.boundary(DensityBoundary::Reflect)` reflects kernels at both ends and
normalizes inside the declared support. All positive-mass observations must lie inside.
`.support_norm(SupportNorm::WithinSupport)` conditions on the evaluated interval.
With `.cumulative(true)`, read `DensityField::Cumulative` and `DensityField::Density`
on the same grid. Changing the display limits has no effect on these values.

Use `.weights(mass)?` with finite nonnegative `NumericValues`. A weight of
zero retains the original member and contributes no kernel. For automatic
bandwidths the effective sample size is `(Σw)² / Σw²`. For example, masses
`[1., 3.]` give 1.6. `DensityResult::denominator()` reports
`DistributionMass::Weight(4.)`; without weights it reports an exact
`DistributionMass::Count`. Use `.clear_weights()` to return to equal mass.

Use `.grid(points)?` with a `NumericValues` vector to evaluate exactly those
positions, for example `[-1., 0., 1.]`. The points must be strictly
increasing. Supplied support may extend beyond the evaluation nodes. A
conditional density uses the entire support in that case. `.get_grid()`
returns the authored `EvaluationGrid`; `.clear_grid()` restores automatic
node placement.

In a faceted sample, `.grid_scope(DistributionScope::Plot)` fits every
group at the same coordinates, each with its own bandwidth. With
`.normalization(DistributionNormalization::Pooled)`, a group of two among
ten observations contributes one fifth of the total probability. Sharing
coordinates alone leaves the integral of each full curve at one. Use
`DistributionScope::by(["site"])?` to share nodes only within each site.

On matching grids, `.position(Position::stack())` adds the evaluated
heights at each coordinate. `.position(Position::fill())` divides by their
sum, leaving a gap wherever the sum is zero. For example, densities of 1
and 3 occupy the lower quarter and upper three quarters of the axis.
Choose `.grid_scope(DistributionScope::Panel)` to share coordinates in
each panel. Both positions keep the original fields and denominators.

Precomputed curves use `Plot::density_curve(x, density)` (or
`Density::curve` / `Density::curve_from_data` in the adapters). Each group
must provide at least two finite, strictly increasing `x` coordinates and
finite, nonnegative densities. Supplied curves reuse unit conversions,
nonlinear Jacobians, display windows, stacking and filling on matching
grids, and full/style recipes without running kernel estimation, and
report `None` for kernel, bandwidth and denominator.

For box plots, violins and rainclouds, set the value axis with `y_unit` and
`y_target_unit`. A decreasing conversion exchanges the lower and upper
quartiles. Violin and sample raincloud profiles expose units on `coordinate`,
`density` and `bandwidth`; normalized widths and strip positions are
dimensionless. Supplied bins, kernel-density nodes and raincloud geometry are
reused without fitting, and a supplied curve has no inferred bandwidth. Compare
`plot.get_geometry()` with the converted histogram's `result.geometry` (without
an overlay) or the raincloud's `plot.stat_result()`. If the histogram result
has a KDE overlay, its geometry holds the displayed curve; rebuild raw supplied
geometry from its bins and `kde_raw` columns.

#### Showing a distance with a scale bar

A river profile has samples at 0, 5 and 10 km. Add a 5 km bar at the bottom
left, then switch the axis to metres. The bar still spans 5 km and keeps that
label. The inferred title changes from `Distance (km)` to `Distance (m)`; an
explicit `x_label` keeps your wording.

```rust
use lichtung_plot::{NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    let profile = Plot::line(
        NumericValues::new("distance", [0., 5., 10.]),
        NumericValues::new("elevation", [80., 65., 50.]),
    ).x_unit("km")?.y_unit("m")?.scale_bar(5.)?.x_target_unit("m")?;
    profile.render()?;
    Ok(())
}
```

```python
import lichtung_plot as lp

profile = lp.line(x=[0., 5., 10.], y=[80., 65., 50.]).x_unit("km").y_unit("m")
profile.scale_bar(5).x_target_unit("m")
profile.scale_bar(500, unit="m", anchor="top_right")
profile.caption(
    "Each scale bar measures a distance at its corner of the plot."
)
profile.render()
```

After `x_target_unit("m")`, a new bare `5` means 5 m. To specify 500 m in either
order, use `Quantity::new(500., "m")?` in Rust or `Quantity(500, "m")` in
Python. Rust also accepts
`scale_bar_with(500., ScaleBarOptions::default().unit("m")?)` with
`ScaleBarOptions` from `lichtung_plot::elements`. Both Rust adapters follow
the same rules. On a log axis the segment measures the interval at its own
corner; choose another corner or a shorter distance if it crosses a break or
does not fit. A bar starts a little way inside the selected corner, which can
be far from the zero tick. A long label may shift inward to clear the frame;
the segment still measures the requested distance.

#### Reading a sound pressure level

For a pressure level, the reference is part of the measurement. Use
`dB re 20 µPa` (common in air) or `dB re 1 µPa` (common underwater). The same
20 µPa root-mean-square pressure gives 0 dB on the first scale and about
26.0206 dB on the second: `20 log₁₀(20 / 1)`. The difference comes from
changing the reference; it says nothing about acoustic energy transferred between
media. A bare `SPL` needs a reference.

| Measurement | Explicit choices |
| --- | --- |
| Signal level | `dBu_audio` for 775 mV RMS, `dBu_field` for 1 µV/m, `dBµW` for 1 µW |
| Gas billing | `US_therm` for 105.4804 MJ, `EC_therm` for 105.506 MJ |
| Volume | `US_cup` for 236.5882365 mL, `FDA_cup` for 240 mL on nutrition labels, `imperial_cup` for 284.130625 mL |
| Pixel density | `254 ppi` equals `100 ppcm`. Converting pixels to physical length requires the pixel pitch. |

#### Adding independent powers

A reading of 0 dBm means 1 mW. For two independent sources, add the powers in
milliwatts. The result is 2 mW, about 3.0103 dBm. Convert a column of levels to
linear power before passing it to a stacked bar.

```rust
use lichtung_plot::units::Quantity;

fn main() -> lichtung_plot::Result<()> {
    let source = Quantity::new(0., "dBm")?.to("mW")?;
    let total = Quantity::new(2. * source.value(), "mW")?.to("dBm")?;
    assert!((total.value() - 3.0103).abs() < 0.0001);
    Ok(())
}
```

#### Choosing when to convert observations

The mean of **0 and 20 dBm** is 10 dBm. Display that mean in milliwatts and the
bar ends at **10 mW**. To find the arithmetic mean power, convert the
observations first: 1 and 100 mW average **50.5 mW**. A bar also needs a valid
baseline; 0 dBm maps to 1 mW, while 0 mW has no finite value in dBm.
Here the lower edge of the plot marks **1 mW**, the start of the bar.
The example shows the mean alone. Omit `error_bar="hidden"` and the
fixed limits and ticks to show the interval as well.

A Q–Q plot can show periods as frequencies. Hiding the reference line lets the
points follow the reciprocal relation. To fit a straight line in frequency
coordinates, convert the samples before making the plot.

```python
import lichtung_plot as lp
from lichtung_plot.stats import SummaryField
from lichtung_plot.units import Equivalency

levels = lp.bar(category=["A", "A"], samples=[0., 20.], error_bar="hidden").y_unit("dBm")
levels.y_target_unit("mW")
assert levels.stat_result().values(SummaryField.ESTIMATE)[0] == 10.
levels.y_limits(1., 11.).y_ticks([(v, str(v)) for v in (1, 4, 7, 10)])
levels.size(360, 320).save_with("levels.svg", "svg")

periods = lp.qq(value=[1., 4., 2., 4.]).y_unit("s")
periods.reference_line("hidden")
periods.y_target_unit("Hz", equivalency=Equivalency.period_frequency())
assert list(periods.stat_result().observed) == [0.25, 0.25, 0.5, 1.]
periods.save_with("frequency-qq.svg", "svg")
```

<a id="axis-reference"></a>
### Tick positions, dates and numeric formats

#### Tick positions and formatting choices

Use `x_limits` and `y_limits` to set the view. On continuous numeric axes,
automatic ticks leave a gap at each visible frame corner, even when you set
the limits, a target count or a maximum count. The gap between the tick and
the perpendicular frame edge is at least one tick length. Grid lines follow
the ticks. Neither setting changes the limits.

To include a particular endpoint, specify `x_ticks` or `y_ticks`. An empty
label keeps the mark without printing text. These lists take precedence
regardless of call order. Fixed intervals, exact counts, position callbacks,
calendar ticks and a bar's zero baseline keep their own endpoint rules.
If two limits are adjacent floating-point values, there is no intermediate
position; the endpoints remain available.

With automatic number formatting, a regular decimal grid uses the precision
needed for the entire set. For example, a step of 0.25 gives `1`, `1.25`,
`1.5`, `1.75`, `2`. Use `NumericFormat` to choose your own rounding,
precision or locale.

Ticks point outward by default. To keep a row of short marks outside the
data while directing longer marks inward, set the major and minor directions
separately. `"both"` divides the length equally across the axis: a 6 px major
tick extends 3 px each way. Labels stay outside. The x settings apply to
horizontal axes, including the top axis, and the y settings to vertical axes,
including the right axis. Floating axes use their own tick side.

```python
from lichtung_plot import Theme, scatter
from lichtung_plot.coordinates import MinorTicks

base = Theme.publication()
ticks = base.axes.ticks.copy_with(
    length=6,
    x_major_direction="inward", x_minor_direction="both",
    y_major_direction="both", y_minor_direction="outward",
)
theme = base.copy_with(axes=base.axes.copy_with(ticks=ticks))
minor = MinorTicks.subdivisions(2)
plot = scatter(x=[0, 1, 2], y=[1, 3, 2]).theme(theme)
plot.x_minor_ticks(minor).y_minor_ticks(minor).save_with("ticks.svg", "svg")
```

In Rust, use the same four setters on `TickTheme` with `TickDirection::Inward`,
`TickDirection::Outward` or `TickDirection::Both`.

Actual categorical axes reject numeric instructions; Matrix and special Heatmap
axes do not acquire a global numeric X/Y setter. Matrix accepts
`matrix_tick_format("rain_mm", format)` on the original variable, or
`numeric_format(&format, NumericTarget::matrix_tick("rain_mm"))` in Rust. In
Python use
`numeric_format(format, target="matrix_tick", variable="rain_mm")`. Both
directions use the same policy, and `None` restores only that variable's
default. Display labels and column order do not change the original target.

#### Tick position sources

| `TickGeneration` constructor | Meaning |
| --- | --- |
| `automatic()` | Reset the complete choice to the measured default |
| `target(n)` | Approximately n positions; nice-step deviation or coarsening is allowed |
| `maximum(n)` | Bound the complete generated in-domain list, including endpoints |
| `additive(step)` | First-tried positive linear spacing |
| `log10_decades(step)` | First-tried integral Forest Log10 exponent spacing |
| `exact_count(n, space)` | Exactly n endpoint-including affine positions; zero is empty |
| `interval(step, origin, space, requirement)` | Origin-aligned fixed or preferred lattice |
| `multiplicative(anchor, ratio, requirement)` | Anchored geometric lattice in either direction |
| `function(callback)` | Fallible positions from the final actual view |

Use positive counts for Target and Maximum. To add a limit to an existing
selection, call `maximum_count(Some(n))`; use `None` to remove the limit.
With ExactCount, the limit must allow at least the requested number of ticks.

ExactCount(1) defaults to Lower; `.singleton(...)` selects Lower, Midpoint,
Upper or Position. For n ≥ 2 endpoints remain fixed. On [0, 10], count 4
requests [0, 10/3, 20/3, 10], with each affine position independently rounded
once; it does not coarsen when labels fail to fit. `TickSpace::Data` uses raw
units; Scale uses scientific scale coordinates. On Log10 [0.1, 10], three Scale
positions correspond to exponents [-1, 0, 1], unlike the Data midpoint 5.05.

For `interval(20, 5, Data, Fixed)`, [5, 95] contains [5, 25, 45, 65, 85].
Fixed keeps the complete source or fails a real cap, fit or arithmetic
constraint; a valid empty list stays empty. Preferred may try complete coarser
sources and its documented final candidate. Each origin + k × step uses exact
integer arithmetic and one binary64 rounding, including endpoint rounding cells,
not epsilon membership or f64 indices.

Multiplicative anchors and ratios are finite positive, with ratio ≠ 1. Ratios
below one retain their direction instead of using a rounded reciprocal. Each
member uses the original anchor and exact signed index, not a previous rounded
member. Log10 operands stay mathematical even beyond physical f64 powers;
callbacks see `Multiplicative` operands with canonical signed decimal indices.
A negative linear view or gap may be empty; a view containing zero and positive
values has an infinite near-zero tail and refuses. Preferred uses anchored
stride sublattices, then an original middle member, never an invented off-lattice
midpoint.

To keep ticks inside both ends of [5, 95], set the interval origin to 10
and keep the step at 20. The ticks are then 10, 30, 50, 70 and 90.
For four interior ticks on [0, 10], specify 2, 4, 6 and 8 directly or return
those positions from a callback.
`exact_count(4, …)` always includes both limits.

```rust
{{#include ../../../../crates/lichtung-plot/examples/07_tick_generation.rs:example}}
```

#### Actual-view callbacks and categorical labels

A custom locator receives a `TickContext` with the axis, panel, final range,
how the range was chosen and its length in CSS pixels. It runs when the view
is known. Return data coordinates or specify `Log10Exponents` for exponents.
Original limits are available when the plot retains them.

Positions inside the window keep their input order and indices, including
duplicates. At the same position, identical labels can appear once; conflicting
labels cause a layout error. An empty list leaves the data, frame and title
visible. The renderer uses the positions you return without thinning them.

The example includes both limits in its return value. To draw only a
threshold strictly inside the window, start with an empty vector, push
`50.0` when `lower < 50.0 && 50.0 < upper`, and omit `values.push(upper)`.

```rust
{{#include ../../../../crates/lichtung-plot/examples/10_tick_functions.rs:example}}
```

`CategoryLabelSelection::every(stride)` selects labels without deleting
categories, marks, ticks or grids. Offset must be below stride; First, Last, Both
and None endpoint policies union full-domain endpoints without duplicates.
Stride one is All. x and y choices are independent and use final explicit,
value-derived or facet-local category order. An unlabeled category can still
require text in an annotation or guide.

```rust
{{#include ../../../../crates/lichtung-plot/examples/09_category_labels.rs:example}}
```

#### Concise date and time ticks

Use `TimeTicks` to choose positions and `TimeFormat` to label them. Here two
observations span leap day. A daily calendar includes both limits when they
fall on its grid. To leave a day clear at each end, return just the four
interior dates. `concise()` puts `2024` in a separate axis note and labels
the ticks `02-28`, `29`, `03-01`, `02`. For all six dates, use
`TimeTicks::calendar(CalendarUnit::Day)` or `TimeTicks.calendar("day")`
with the same format.

```rust
use lichtung_plot::{
    coordinates::{TimeTickPositions, TimeTicks},
    data::{Date, DateValues},
    formatting::TimeFormat,
    output::Format,
    NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let days = DateValues::ymd("day", [(2024, 2, 28), (2024, 3, 2)])?;
    let ticks = TimeTicks::function(|_| {
        Ok(TimeTickPositions::Dates(vec![
            Date::new(2024, 2, 28)?, Date::new(2024, 2, 29)?,
            Date::new(2024, 3, 1)?, Date::new(2024, 3, 2)?,
        ]))
    }).format(TimeFormat::concise());
    Plot::line(days, NumericValues::new("value", [1.0, 4.0]))
        .x_limits(Date::new(2024, 2, 27)?, Date::new(2024, 3, 3)?)
        .x_tick_generation(ticks)
        .size(640, 360)
        .save_with("days.svg", Format::svg())?;
    Ok(())
}
```

```python
from datetime import date
import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import DateValues
from lichtung_plot.formatting import TimeFormat

days = [date(2024, 2, 28), date(2024, 3, 2)]
ticks = TimeTicks.function(
    lambda _: [days[0], date(2024, 2, 29), date(2024, 3, 1), days[1]],
    format=TimeFormat.concise(),
)
plot = lp.line(x=DateValues("day", days), y=[1.0, 4.0])
plot.x_limits(date(2024, 2, 27), date(2024, 3, 3)).x_tick_generation(ticks)
plot.size(640, 360).save_with("days.svg", "svg")
```

**Reading the labels.** The first tick after a change restores the relevant year,
month or day. Monthly ticks across New Year can read `2024-11`, `12`, `2025-01`,
`02`. The axis reserves space for its note and exports it with the labels. To put
the year on the first tick instead (`2024-02-28` above), use
`TimeFormat::concise().show_context(false)` or
`TimeFormat.concise(show_context=False)`.

**Language and display zone.** Omit `locale` for invariant text. Try
`TimeFormat::concise().locale("fr")?` or `TimeFormat.concise(locale="fr")`
for `28 févr.` and `1 mars`. Supported BCP 47 tags such as `zh-CN` use bundled
Gregorian data. Unsupported tags fail; the host locale is never used. Choose a
font that covers localized text.

For `TimeValues`, the display zone controls calendar alignment and local labels.
Override it on `TimeTicks` with
`.zone(TimeZone::iana("America/New_York")?)?` in Rust or
`zone=TimeZone.iana("America/New_York")` in Python (`TimeZone` comes from
`data`). Otherwise a common explicit source zone is inherited; mixed or missing
zones use UTC. Dates and durations reject zone overrides. Local input must resolve
daylight-saving folds and gaps; naive datetimes are rejected.

**Repeated and missing times.** A calendar locator keeps both occurrences of a
repeated reading in UTC order. For New York on 2024-11-03, a 15-minute grid over
06:00–06:45 UTC contains four ticks, all in the second 01:00 hour. Use
`TimeFormat::concise()` to show UTC offsets. For a schedule that uses only the
later occurrence and rejects missing readings, write:

```python
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import TimeZone

ticks = TimeTicks.calendar("minute", step=15, zone=TimeZone.iana("America/New_York"),
                           ambiguous="later", nonexistent="error")
```

In Rust, chain `.ambiguous(CalendarAmbiguous::Later)?` and
`.nonexistent(CalendarNonexistent::Error)?` on the calendar policy. Both enums
live in `coordinates`. Full recipes use the Python spellings:

```toml
[plot.axes.x]
time_generation = { kind = "calendar", unit = "minute", step = 15, zone = "America/New_York", ambiguous = "later", nonexistent = "error" }
```

`ambiguous` accepts `both` (default), `earlier`, `later` or `error`; the
choice applies before clipping to the window. `nonexistent` accepts `skip`
(default for seconds, minutes and hours), `next_valid` (default for days and
larger units) or `error`. `next_valid` moves to the first valid time on the same
date, even if midnight advances by only 15 minutes. A skipped date contributes no
tick, and coincident ticks count once. Use `elapsed` for constant spacing in UTC.

**Weeks and fortnights.** By default the sequence starts on the Monday of the
week containing the lower bound. To keep alternate Sundays fixed when panning,
choose one known Sunday:
`TimeTicks.calendar("week", step=2, week_anchor=date(2024, 1, 7))`. The Rust
equivalent is
`TimeTicks::calendar(CalendarUnit::Week).step(2)?.week_anchor(Date::new(2024, 1, 7)?)?`.
Set `week_anchor = "2024-01-07"` in a weekly recipe. Ticks extend both ways
from that local date, including across clock changes.

**Exact positions.** Use typed dates or instants, including on ndarray and Polars
lines; integers alone do not select a time axis. Projection uses exact integer
differences. The formatter reads ordered ticks from `automatic`, `calendar`,
`elapsed` or `function` without shifting fixed positions. For example, a
function returning both New York instants an hour apart during the 2024-11-03
fall-back gives `01:30-04:00` and `01:30-05:00`. Use `elapsed` for fixed
subsecond spacing; built-in labels keep up to nine fractional digits, so instants
one nanosecond apart stay distinct.

**Custom patterns.** The seven `TimeGranularity` keys are `Year`, `Month`,
`Day`, `Hour`, `Minute`, `Second` and `Subsecond` (lowercase in Python).
Quarter steps use Month and week steps use Day. Finer local fields can increase
precision for the whole set. Override just the keys you need with strftime-style
patterns:

- `formats` controls ordinary labels and `zero_formats` controls boundary labels
  such as the first day of a new month. For example, use
  `.zero_formats([(TimeGranularity::Day, "%Y-%m-%d")])?` in Rust
  (`formatting::TimeGranularity`) or
  `zero_formats={"day": "%Y-%m-%d"}` in Python's `concise` call.
- `context_formats` replaces the note using the first tick. An empty pattern
  here turns off the note for that granularity; include any fields needed to
  interpret custom labels.

Omitting `format` keeps automatic labels. For one repeated pattern use
`TimeFormat::pattern("%Y-%m-%d")?` or Python's `format="%Y-%m-%d"`.
Handwritten `x_ticks`/`y_ticks` labels stay verbatim and generate no note. For
`DurationValues`, use automatic labels or a duration pattern such as
`%H:%M:%S`; `concise` requires dates or instants.

#### Numeric format reference

`NumericFormat` supports Decimal, Scientific and Engineering notation, General
significant digits and Integer Decimal/Binary/Octal/HexLower/HexUpper. Fractional
precision is 0..=20, significant digits 1..=21, and adaptive bounds must be
ordered. Decimal scale is -324..=324. Formatting retains the exact binary64
value: at fractional precision 20, `0.1` becomes
`0.10000000000000000555`. A percent suffix alone appends `%`; decimal scaling
or `NumericRate::Percent` explicitly supplies the factor.

`multiplier` applies a finite signed factor exactly before decimal scaling and
rounding, without an intermediate f64 product. Rounding modes are NearestEven
(default), NearestAway, NearestTowardZero, TowardZero, AwayFromZero, Floor and
Ceiling. NegativeZero and TrailingZeros are independent; trimming fractional
zeros does not trim integer zeros. Engineering exponents are multiples of three,
including e0.

Pinned d3-format 3.1.0 locales include 59 named IDs and complete custom token and
grouping definitions; the host locale is never inferred. Grouping, accounting
signs, currency and rate suffixes compose explicitly; currency replaces the rate
suffix, not its factor. `NumericField` width counts Unicode scalars, not CSS
pixels. Literal nonempty prefixes and suffixes are not localized as numeric
digits. Specifier grammar is
`[[fill]align][sign][symbol][0][width][,][.precision][~][type]`, with types
f/e/g/r/s/%/p/d/b/o/x/X/n or omitted. Examples include `.3s`, `,.2f`, `.1%`,
`#08X` and Unicode fill. An omitted type uses trimmed General with 12 significant
digits; explicit types default to 6, except integer precision zero. Invalid
combinations fail.

For SI prefixes, decide whether each value gets its own prefix (`PerValue`),
the whole axis uses one prefix (`WholeSet`), or you supply one (`Fixed`).
The range runs from quecto to quetta. `KeepThreshold` selects a prefix before
rounding. `PromoteOnRounding` can switch to the next prefix if a value rounds
up across a boundary. With `WholeSet` the order of the values has no effect.
`Fixed` requires `KeepThreshold`. You can also use compact decimal notation,
custom thresholds and divisors, powers of ten, or `AutomaticDecimal`. Choose
`Shared` to print a common unit or factor once, or `PerLabel` to repeat it.
Built-in major tick formats keep each value and its unit on one line by
default. Automatic ticks can become less dense to make room. With fixed
positions, widen the plot or shorten the labels if they do not fit.

#### Customize formatted labels

Use `value_function` to change an individual label and `set_function` to
return a `NumericLabels` collection with a common explanation. Supply one
label per input, in the same order. To keep the selected precision, locale
and scale factor, start from `context.format_builtin()` as in the
[scatter example](#numeric-policies). Your callback has the last word on the
displayed text. `builtin()` removes the callback and keeps the other options.

A formatter can see different sets of values as the renderer measures text
and tries different tick spacings. Its context identifies the plot, the
original values, the range and whether this is a measurement. During one
render, the formatter runs once per distinct context, in order. It skips
handwritten tick labels and empty sets. Errors and incorrect label counts
stop the render. Saving the same `Output` again never reruns a callback.
To share a legend, reuse the same formatter or a clone of it. Independently
created functions can produce different results on the combined range.

You can format numeric tick labels (including major and minor ticks on
secondary and floating axes), individual matrix variables (`matrix_tick(key)`),
heatmap and beeswarm color scales, point sizes, line widths, and each axis of
a multi-component color key (`owner=scale_ref.component(i)`). You can also
format finite heatmap values, point estimates in coefficient plots without
intervals, visible waterfall totals and opacity legends for points, lines
or fills.

For example, to format readings and thresholds in a point-opacity legend, use
`point_alpha_label_format(f)` or `numeric_format(f, target="point_alpha_label")`
in Python. Rust accepts `point_alpha_label_format(f)` or
`numeric_format(&f, NumericTarget::POINT_ALPHA_LABEL)?`. Pass `None` to remove
the format. Hiding the legend keeps its format for later use.

#### Change the coordinate system

Choose `AxisScale` for a linear, logarithmic, symmetric log, asinh or logit
axis. A custom `function` scale runs in your program and cannot be saved in a
recipe. Use `AxisInterval` to omit an open interval and mark the break with
slashes, `MinorTicks` to add subdivisions and `Aspect` to set the aspect ratio.
For reference lines and bands, specify `data` or `projected` coordinates with
`GuideSpec::line`, `x_band` or `y_band`. A `SecondaryAxis` can show a conversion
or an independent scale. For custom two-dimensional plots, use `Coordinates`,
`CoordinateGrid` and `FloatingAxis`.

For `log` and `symlog` axes choose a finite base greater than 1. To display
powers of two in descending order, use
`.x_scale(AxisScale::log(2.0)?).x_reversed(true)` in Rust or
`.x_scale(AxisScale.log(2.0)).x_reversed(True)` in Python; keep limits and tick
values in ascending order. On a `symlog` axis, the linear part reaches
`linscale / (1 - 1/base)` at `linthresh`.

Adaptive precision applies to a whole set of labels. When labels overlap,
automatic tick placement can try a different spacing. Explicitly formatted
values may repeat. A log-scale forest plot labels exact powers of ten even
when the corresponding values would overflow a floating-point number.

For a shared legend, use the same format in every panel. It applies to the
combined range. With `mode="domain"` (`RangeShare::Domain`, the default),
panels share a range and can use different units and ticks. Choose
`mode="ticks"` (`RangeShare::Ticks`) to share units, tick positions and labels.

See the [numeric walkthrough](#numeric-policies) and
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html).
