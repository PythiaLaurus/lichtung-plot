<a id="family-walkthroughs"></a>
## More scientific walkthroughs

[简体中文](../zh-CN/index.html#family-walkthroughs)

These six walkthroughs explore scientific questions with synthetic or
caller-supplied values. Each section states the question, explains how to read
the panels and which inputs to replace, and includes the complete runnable
program for the figure.

<a id="distribution-diagnostics"></a>
### Distribution diagnostics: shape, reference and summary

[简体中文](../zh-CN/index.html#distribution-diagnostics)

![Density, normal Qq, Boxplot and Violin views of grouped synthetic measurements](gallery/distribution-diagnostics/distribution_diagnostics.svg)

How do three holding schedules differ in shape, spread and tails? The density,
boxplot and violin panels all use the same three synthetic groups of assay
completion delays: Fresh, Cold hold and Warm hold, with 72 observations each
(216 total). The Q-Q panel instead uses only Warm-hold's 72 observations.

- **A - Density** draws one smoothed curve per schedule, showing peaks, spread
  and overlap.
- **B - Normal Q-Q** plots Warm-hold sample quantiles against theoretical
  standard-normal quantiles, with a quartile-based reference line. Points that
  follow the line indicate a shape close to normal; systematic curvature or
  departures in the tails are descriptive here, not a normality test or a
  significance decision.
- **C - Boxplot** summarizes medians and quartiles for all three schedules,
  with jittered dots showing every observation.
- **D - Violin** shows the same grouped measurements as a mirrored density
  with a compact summary and jittered observations, so shape can be compared
  without reducing each group to a box.

```rust
{{#include ../../../../crates/lichtung-plot/examples/18_distribution_diagnostics.rs:example}}
```

Each panel binds its samples to the family it uses. To adapt the figure,
replace the three groups' data for the grouped views and the Warm-hold sample
for the Q-Q panel.

One-dimensional empirical cumulative distributions use `Plot::ecdf(samples)`
with optional finite nonnegative weights, `EcdfTail::{AtOrBelow, Above,
AtOrAbove}`, `EcdfStat::{Proportion, Count, Percent}` and an explicit
`DistributionNormalization` population. Equal values merge into one jump while
retaining every original member. For the strict upper tail `X > x`, the
proportion is `(W - C(x)) / D`, where `W` is the group's total mass,
`C(x)` its mass at or below `x` and `D` the chosen denominator.
See [ECDF in Python](#py-ecdf) for the other tails and result fields.

Run `cargo run --locked --offline -p lichtung-plot --example 18_distribution_diagnostics`.
[Complete source](examples/lichtung-plot/18_distribution_diagnostics.rs) ·
[Full-size SVG](gallery/distribution-diagnostics/distribution_diagnostics.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="estimate-comparisons"></a>
### Estimate comparisons: choose the question, not just the mark

[简体中文](../zh-CN/index.html#estimate-comparisons)

![PointInterval, Coefficient, Dumbbell, Bar and HorizontalBar with supplied values](gallery/estimate-comparisons/estimate_comparisons.svg)

Which quantity does each panel compare? The five panels use supplied synthetic
media summaries for Low carbon, Reference and Enriched treatments:

- **A - PointInterval** shows after-hold titer estimates (42, 56 and 68 mg/L)
  with their supplied intervals.
- **B - Coefficient** shows named additive contrasts against the Reference
  condition: Low carbon -14, Enriched +12 and Long hold -6 mg/L. The zero line
  means no difference from the reference.
- **C - Dumbbell** pairs each medium's before-hold and after-hold positions
  with a connector, making the change for each medium explicit.
- **D - Bar** shows the same absolute after-hold titer estimates and supplied
  bounds as panel A, drawn as vertical bars from zero.
- **E - HorizontalBar** shows the after-minus-before change (4, 2 and 7 mg/L)
  with supplied intervals. Here zero means no change, not the physical baseline
  of concentration.

The panels differ in both the question and the quantity, not just in mark
orientation. Every estimate, interval endpoint and paired position comes from
the caller. The renderer does not fit a model, compute these intervals or test
for a difference.

```rust
{{#include ../../../../crates/lichtung-plot/examples/19_estimate_comparisons.rs:example}}
```

Replace the supplied estimates and bounds in each panel to show your own
results. Keep the unit labels consistent with the values you pass.

Run `cargo run --locked --offline -p lichtung-plot --example 19_estimate_comparisons`.
[Complete source](examples/lichtung-plot/19_estimate_comparisons.rs) ·
[Full-size SVG](gallery/estimate-comparisons/estimate_comparisons.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="ordered-processes"></a>
### Ordered processes: groups, paths, conditions and accumulation

[简体中文](../zh-CN/index.html#ordered-processes)

![Repeated trajectories, an ordered path, condition profiles and a waterfall](gallery/ordered-processes/ordered_processes.svg)

When does order change the meaning of a figure? These four synthetic process
records each use sequence in a different way:

- **A - Trajectory** plots dissolved oxygen for four reactors over the same six
  sampling times (0 to 30 min). Each reactor is drawn as a separate line
  because the reactor label is part of the data, rather than averaging all
  readings into one curve.
- **B - LinePath** follows one heating and cooling cycle. Temperature rises
  from 20 to 36 °C and returns to 20 °C, while dissolved oxygen falls and then
  recovers. The path connects rows in input order, so the returning
  temperatures form a loop; sorting by x would destroy that loop.
- **C - Interaction** compares dissolved-oxygen profiles over Pre-pulse, Pulse
  and Recovery conditions for Low-flow and High-flow aeration. Supplied
  estimates and bounds describe each profile; the bounds are illustrative and
  the figure performs no interaction test.
- **D - Waterfall** starts at an explicit 140 mg oxygen inventory and applies
  signed transfers of -38, +32, -6 and +18 mg in order, ending at 146 mg.

Keep group labels, path order, condition labels and the starting total in the
input data; themes and display labels do not recreate them.
`Plot::line_path(x, y)` draws one path, while
`Plot::line_path_grouped(x, y, group)` draws grouped paths; Python's
`line_path` accepts an optional `group=` binding.

```rust
{{#include ../../../../crates/lichtung-plot/examples/20_ordered_processes.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 20_ordered_processes`.
[Complete source](examples/lichtung-plot/20_ordered_processes.rs) ·
[Full-size SVG](gallery/ordered-processes/ordered_processes.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="composition-profiles"></a>
### Composition profiles: stacks are not colored point rows

[简体中文](../zh-CN/index.html#composition-profiles)

![Vertical and horizontal stacked profiles beside continuously colored Beeswarm observations](gallery/composition-profiles/composition_profiles.svg)

How do parts make up a whole, compared with individual observations? The three
panels use synthetic dissolved-carbon measurements from a treatment process:

- **A - StackedBar** shows absolute dissolved carbon at the Inlet, Midpoint
  and Outlet stages (50, 37 and 24 mg C/L), split into Sugars, Amino acids and
  Organic acids. The stacks show amounts, not percentages.
- **B - StackedHorizontalBar** accounts for one 1 L inlet aliquot: 26 mg C is
  retained and 24 mg C leaves in the effluent, for 50 mg C initially present.
  The same three carbon fractions break down each fate.
- **C - Beeswarm** shows 32 individual aliquots per stage on a dissolved-carbon
  axis, with stage as the categorical row and point color encoding a separate
  continuous measurement, absorbance at 254 nm (AU). It reveals individual
  variation that the stacked totals hide.

`Plot::stacked_bar` and `Plot::stacked_horizontal_bar` require both a category
and a component/series label for each segment. `Plot::beeswarm(category, value)`
uses theme-colored points; `Plot::beeswarm_colored(category, value, color)`
accepts a fixed `Color` or a numeric color variable, and Python's `color=` is
optional. Continuous point color does not replace the series channel required
by a stacked chart.

```rust
{{#include ../../../../crates/lichtung-plot/examples/21_composition_profiles.rs:example}}
```

All quantities are synthetic demonstrations. Read the axes and color guide to
distinguish amount, treatment stage and the additional color variable.

Run `cargo run --locked --offline -p lichtung-plot --example 21_composition_profiles`.
[Complete source](examples/lichtung-plot/21_composition_profiles.rs) ·
[Full-size SVG](gallery/composition-profiles/composition_profiles.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="joint-measurements"></a>
### Joint measurements: the relationship and its marginals

[简体中文](../zh-CN/index.html#joint-measurements)

![Paired synthetic assay measurements with native marginal displays](gallery/joint-measurements/joint_measurements.svg)

How do two measurements vary together, and how is each distributed on its own?
This example uses 96 synthetic aliquots with enzyme activity on the x axis
(U/mL) and product titer on the y axis (mg/L), generated with a positive
association plus noise. The central scatter shows the joint relationship; the
top density summarizes enzyme activity along x and the right density summarizes
product titer along y. Because all three views use the same paired rows, a row
missing either measurement is excluded from the scatter and both marginals
together. The pattern is descriptive: the figure does not establish
independence, causation or an inferential result.

```rust
{{#include ../../../../crates/lichtung-plot/examples/22_joint_measurements.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 22_joint_measurements`.
[Complete source](examples/lichtung-plot/22_joint_measurements.rs) ·
[Full-size SVG](gallery/joint-measurements/joint_measurements.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

#### Customizing marginal regions

Use `Plot::marginal(x, y).joint(center)?.top(top)?.right(right)?` to replace
any of the three default drawings. Select a region by path, for example
`PanelPath::root().marginal(MarginalRegion::Right)`. Each drawing may be an
adapter or core `PanelDraw`, a plain function, or a native `Plot` passed by
value or reference.

A plain function receives the paired rows in input order as a `PanelData`:

- **Joint** receives `X` and `Y`.
- **Top** receives paired x as `Value`, drawn along physical X.
- **Right** receives paired y as `Value`, drawn along physical Y.

On the Right panel, physical X is the statistic axis (for example count or
density, or theoretical quantiles for a Q-Q plot) and physical Y is the
measured value. Use `axis_in` with `AxisRef::X` to edit the statistic or
reference axis and `AxisRef::Y` to edit the measurement axis. For a Q-Q plot,
those are theoretical normal quantiles on X and observations on Y. Top panels
and univariate Matrix cells place observations on physical X.

When the parent's `source_rows`, `hue` or `group` changes, projected function
and adapter drawings are regenerated, while an existing native `Plot` used as
a regional drawing keeps its own rows and IDs. `get_panel` returns a snapshot
of an explicitly mounted child with its local edits and callbacks. A standalone
Full recipe records `axis_order = "transposed"` when needed, such as for a
Right histogram or a Top Q-Q plot; remounting on the same side preserves the
physical axes and layers. A detached projected `xy` or `samples` recipe
remembers its non-contiguous original rows through `row_slots` (for example
`row_slots = [0, 2]` when one paired row is excluded) and keeps the original
input-column positions and observation IDs; rebinding still expects full
original-length columns and rejects out-of-range positions. If a declaration cannot be captured, the
error reports the actual reason. Export the parent plot instead when new data
should recompute which rows are paired.

`theme_in`, `axis_in` and `overlay_with` accept an explicit path list and edit
each selected mounted region once. An unmounted native default region (for
example a built-in kernel-density strip, the Joint scatter or a diagonal density
cell) is not part of a mounted-region batch: target it separately, and a batch
mixing mounted and native default regions fails before changing anything. Inset
batches use a different rule: one `target` batch may include both native
default regions and mounted drawings. Pass `None` to `theme_in` to clear an
explicit theme. Full capture records an independent `Plot` as `draw.plot` and
a bound `PanelDraw::recipe` as `draw.recipe`; a plain function exists only in
the current process, so capture reports the actual regional draw path.

```rust
use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef},
    data::{PanelData, PanelDraw, SourceRows},
    elements::ViewTarget,
    layout::{MarginalRegion, PanelPath},
    plots::HistogramInput,
    stats::HistogramBins,
    NumericValues as N, Plot, Result, Theme,
};

fn regional_marginal() -> Result<()> {
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let bins = PanelDraw::function(|s: &PanelData| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(5)))
    });
    let chart = Plot::marginal(
        N::new("time", [1., 3., 0., 2.]),
        N::new("value", [1., 4., 2., 3.]),
    )
    .source_rows(SourceRows::new([10, 11, 12, 13])?)
    .top(bins.clone())?
    .right(bins)?
    .theme_in(ViewTarget::members([top.clone(), right.clone()])?, Theme::science())?
    .axis_in(
        ViewTarget::panel(right.clone()),
        AxisRef::X,
        AxisOptions::new().label("count"),
    )?;

    let child = chart.get_panel(&right)?;
    child.preflight()?;
    chart.render()?;
    Ok(())
}
```

<a id="multivariate-assay"></a>
### Multivariate assay: named variables, not arbitrary cells

[简体中文](../zh-CN/index.html#multivariate-assay)

![A standalone scatter matrix of named numeric assay variables](gallery/multivariate-assay/multivariate_assay.svg)

How do several named numeric variables move together pairwise? This synthetic
assay measures four variables on the same 96 aliquots: Activity (U/mL), Titer
(mg/L), Residual glucose (g/L) and pH (dimensionless). Matrix places the
variables on both axes: diagonal cells show each variable's density, and
off-diagonal cells show pairwise scatter plots with the variable names and units
on their axes. It is not a heatmap inferred from a rectangular array or a
collection of arbitrary Canvas cells. These synthetic associations are
illustrative, not causal findings.

Matrix is one complete grid in a single plot. Place it in a Canvas as one plot.
To combine it with other plots in `facet_series`, use free scales because the
grid has no single measurement window to share.

```rust
{{#include ../../../../crates/lichtung-plot/examples/23_multivariate_assay.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 23_multivariate_assay`.
[Complete source](examples/lichtung-plot/23_multivariate_assay.rs) ·
[Full-size SVG](gallery/multivariate-assay/multivariate_assay.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

#### Customizing matrix cells

`Plot::matrix_pairs(x_vars, y_vars)` builds an ordered rectangular matrix
from variables referenced by their original keys; a key may appear on both axes
and a 1×1 rectangle is valid. `PanelPath::root().matrix(x, y)` addresses an
occupied cell by those keys, not by position. `corner(true)` masks by
position: it removes cells to the right of the row diagonal before matching
keys, so a masked key pair has no child and `pair_mark` rejects it.
`diagonal` selects equal keys regardless of position; `upper` and `lower`
classify distinct keys strictly above or below the positional diagonal, and
`off_diagonal` is the general bivariate fallback. `pair_mark(x, y, draw)`
overrides one occupied original-key pair ahead of those rules, and
`clear_pair_mark(x, y)` returns that pair to the regional rule. Clearing the
last explicit pair with no other rules remaining restores a native Matrix Full
recipe.

An independent `Plot` passed as a regional drawing keeps its separate rows and
IDs across parent `source_rows`, `hue` and `group` edits, and `get_panel`
snapshots the edited mount. A projected `PanelDraw::recipe` binds the cell's
`X` and `Y` (or `Value` on equal keys) and survives Full capture; a plain
function renders locally but fails capture at its actual `plot.matrix...` draw
path.

```rust
use lichtung_plot::{
    data::{DataRole, SourceRows},
    layout::PanelPath,
    plots::MatrixMark,
    NumericValues as N, Plot, Result,
};

fn regional_matrix() -> Result<()> {
    let time = N::new("time", [1., 2., 3.]);
    let rate = N::new("rate", [2., 1., 4.]);
    let mass = N::new("mass", [3., 5., 2.]);
    let fit = Plot::line(N::new("x", [0., 4.]), N::new("y", [1., 5.]))
        .source_rows(SourceRows::new([70, 71])?);
    let chart = Plot::matrix_pairs(vec![time, rate.clone()], vec![rate, mass])
        .corner(true)
        .lower(&fit)?;
    let cell = PanelPath::root().matrix("time", "mass");
    assert_eq!(
        chart.get_panel(&cell)?.data(DataRole::X)?.source_rows().map(SourceRows::as_slice),
        Some(&[70, 71][..])
    );
    assert!(chart.clone().pair_mark("rate", "rate", MatrixMark::Blank).is_err());

    let chart = chart
        .pair_mark("time", "mass", MatrixMark::Blank)?
        .clear_pair_mark("time", "mass")?
        .source_rows(SourceRows::new([10, 11, 12])?)?;
    assert_eq!(
        chart.get_panel(&cell)?.data(DataRole::X)?.source_rows().map(SourceRows::as_slice),
        Some(&[70, 71][..])
    );
    chart.render()?;
    Ok(())
}
```
