<a id="family-walkthroughs"></a>
## More scientific walkthroughs

[简体中文](../zh-CN/index.html#family-walkthroughs)

These six walkthroughs show the remaining plot families with synthetic or
supplied values. Each section explains the question, the visible differences and
the inputs to replace; the complete program for every figure is included.

<a id="distribution-diagnostics"></a>
### Distribution diagnostics: shape, reference and summary

[简体中文](../zh-CN/index.html#distribution-diagnostics)

![Density, normal Qq, Boxplot and Violin views of grouped synthetic measurements](gallery/distribution-diagnostics/distribution_diagnostics.svg)

How do three groups differ in shape, spread and tails? Density, Boxplot and
Violin all use the three synthetic delay groups. Density emphasizes the
smoothed shape; Boxplot compresses each group into a summary; Violin keeps the
density shape and adds a compact summary. Qq instead uses only the 72 Warm hold
observations and a quartile-based normal reference line. A departure from that
line is descriptive here, not a normality test or a significance decision.

```rust
{{#include ../../../../crates/lichtung-plot/examples/18_distribution_diagnostics.rs:example}}
```

Each panel binds its samples to the family it uses. To adapt the figure, replace
the three sample arrays for the grouped views and the Warm hold sample for Qq.

Run `cargo run --locked --offline -p lichtung-plot --example 18_distribution_diagnostics`.
[Complete source](examples/lichtung-plot/18_distribution_diagnostics.rs) ·
[Full-size SVG](gallery/distribution-diagnostics/distribution_diagnostics.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="estimate-comparisons"></a>
### Estimate comparisons: choose the question, not just the mark

[简体中文](../zh-CN/index.html#estimate-comparisons)

![PointInterval, Coefficient, Dumbbell, Bar and HorizontalBar with supplied values](gallery/estimate-comparisons/estimate_comparisons.svg)

Which quantities are being compared? PointInterval places estimates with
bounds; Coefficient shows named additive contrasts against a zero-effect
reference. Dumbbell connects before and after positions, making the pairing
explicit. Bar shows the absolute after-hold titer, whereas HorizontalBar shows
the after-minus-before change, whose zero means no change. The panels differ in
both the question and the quantity, not only in mark orientation.

The estimates, interval endpoints and paired positions are supplied by the
caller. Read their labeled units; the renderer does not estimate an inferential
model, calculate these intervals or test a difference.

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
### Ordered processes: identity, path, condition and accumulation

[简体中文](../zh-CN/index.html#ordered-processes)

![Repeated trajectories, an ordered path, condition profiles and a waterfall](gallery/ordered-processes/ordered_processes.svg)

When does order matter? Trajectory keeps repeated-unit group identity. LinePath
preserves source order, so a loop is not replaced by an ordinary x-sorted line.
Use `Plot::line_path(x, y)` for one path, or
`Plot::line_path_grouped(x, y, group)` for explicitly grouped paths; Python's
`line_path` accepts an optional `group=` binding. Interaction compares
profiles over categorical conditions. Waterfall accumulates ordered deltas from
an explicit starting total.

Keep unit identity, path order, condition identity and the starting total in the
input data. Themes and display labels do not reconstruct those meanings.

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

How do parts make up a whole, compared with individual observations? StackedBar
and StackedHorizontalBar require both category and series identities to describe
the components of each stack. Beeswarm instead uses categorical rows and numeric
observation positions. Use `Plot::beeswarm(category, value)` for theme-colored
points, or `Plot::beeswarm_colored(category, value, color)` with a fixed
`Color` or a numeric color variable; Python's `color=` is optional. The three
panels contrast component profiles with individual observations; continuous
color is not a substitute for the required stack series channel.

All quantities are synthetic demonstrations. Use the labeled axes and color
guide to distinguish amount, row identity and the additional color variable.

```rust
{{#include ../../../../crates/lichtung-plot/examples/21_composition_profiles.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 21_composition_profiles`.
[Complete source](examples/lichtung-plot/21_composition_profiles.rs) ·
[Full-size SVG](gallery/composition-profiles/composition_profiles.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="joint-measurements"></a>
### Joint measurements: the relationship and its marginals

[简体中文](../zh-CN/index.html#joint-measurements)

![Paired synthetic assay measurements with native marginal displays](gallery/joint-measurements/joint_measurements.svg)

How do two measurements vary together, and how is each distributed on its own?
A joint view shows the relationship; marginals show each variable separately.
Marginal keeps these views attached to the paired inputs and their units. The
display does not establish independence, causation or an inferential result.

```rust
{{#include ../../../../crates/lichtung-plot/examples/22_joint_measurements.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 22_joint_measurements`.
[Complete source](examples/lichtung-plot/22_joint_measurements.rs) ·
[Full-size SVG](gallery/joint-measurements/joint_measurements.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

#### Customizing marginal regions

Use `Plot::marginal(x, y).joint(center)?.top(top)?.right(right)?` to replace
the three drawings. Select a region by path, for example
`PanelPath::root().marginal(MarginalRegion::Right)`. A projected function
receives paired rows in input order: Joint gets `X` and `Y`, Top gets paired
x as `Value`, and Right gets paired y as `Value`. On Right, `axis_in` edits
the statistic axis with physical X and the measurement axis with physical Y. For
a Q-Q plot those are the theoretical normal quantiles and the observations. Top
and univariate Matrix cells put observations on physical X.

Parent `source_rows`, `hue` and `group` edits regenerate projected draws; an
existing `Plot` used as a region keeps its own rows and observations.
`get_panel` snapshots an explicitly mounted child with its local edits and
callbacks. A standalone Full recipe records `axis_order = "transposed"` when
needed, such as a Right histogram or a Top Q-Q plot; remounting on the same side
preserves the physical axes and layers. A detached projected `xy` or
`samples` recipe keeps non-contiguous `row_slots` and its original column
slots and IDs (for example `row_slots = [0, 2]` when one paired row is
excluded); binding still expects original-length columns and rejects
out-of-range slots. A non-portable declaration reports its actual reason during
capture. Export the parent when new data should recompute paired membership.

`theme_in`, `axis_in` and `overlay_with` accept an explicit path list for
mounted regions and edit each selected child once. An unmounted native default
region (for example the built-in kernel-density strip, Joint scatter or diagonal
density cell) is not part of a mounted-region control batch: select it
separately, and a mixed batch fails before changing anything. Inset batches use
a different rule: one `target` batch may select both native default regions
and mounted drawings. Pass `None` to `theme_in` to clear an explicit slot.
Full recipes record an independent `Plot` as `draw.plot` and a bound
`PanelDraw::recipe` as `draw.recipe`; a function is process-local, so capture
reports its actual regional draw path.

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

How do several named numeric variables move together pairwise? Matrix compares
their pairwise views with variable names and units on each pair of coordinates.
It is not a heatmap inferred from a rectangular array or a collection of
arbitrary Canvas cells. These synthetic associations are illustrative, not
causal findings.

Matrix owns its complete grid. Place it in a Canvas as one plot. To combine it
with other plots in `facet_series`, use free scales because the grid has no
single measurement window to share.

```rust
{{#include ../../../../crates/lichtung-plot/examples/23_multivariate_assay.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 23_multivariate_assay`.
[Complete source](examples/lichtung-plot/23_multivariate_assay.rs) ·
[Full-size SVG](gallery/multivariate-assay/multivariate_assay.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

#### Customizing matrix cells

`Plot::matrix_pairs(x_vars, y_vars)` builds an ordered rectangular matrix
from original variable keys; a key may appear on both axes and a 1×1 rectangle
is valid. `PanelPath::root().matrix(x, y)` addresses an occupied pair by those
keys, not by position. `corner(true)` is positional: it removes columns to the
right of the row diagonal before matching keys, so a masked pair has no child
and `pair_mark` rejects it. `diagonal` selects equal keys regardless of
position; `upper` and `lower` classify distinct keys strictly above or below
the positional diagonal, and `off_diagonal` is the general bivariate fallback.
`pair_mark(x, y, draw)` overrides one occupied original-key pair ahead of them,
and `clear_pair_mark(x, y)` resumes that rule. Clearing the last explicit pair
with no other rules restores a native Matrix Full recipe.

An independent `Plot` passed as a regional draw keeps its own rows and IDs
across parent `source_rows`, `hue` and `group` edits, and `get_panel`
snapshots the edited mount. A projected `PanelDraw::recipe` binds the cell's
`X` and `Y` (or `Value` on equal keys) and survives Full capture; a function
renders locally but fails capture at its `plot.matrix...` draw path.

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
