<a id="family-walkthroughs"></a>
## More scientific walkthroughs

[简体中文](../zh-CN/index.html#family-walkthroughs)

These six programs add eighteen family panels to the earlier workflows. They use
synthetic measurements or caller-supplied illustrations, not research findings.
Read each panel's quantities and axis units before comparing marks. The complete
owned source is included for each figure; it is not a second plotting implementation.

<a id="distribution-diagnostics"></a>
### Distribution diagnostics: shape, reference and summary

[简体中文](../zh-CN/index.html#distribution-diagnostics)

![Density, normal Qq, Boxplot and Violin views of grouped synthetic measurements](gallery/distribution-diagnostics/distribution_diagnostics.svg)

Density, Boxplot and Violin use all three groups of synthetic delays. Density
emphasizes smoothed shape; Boxplot compresses each group into a summary, while
Violin retains its density shape. Qq instead uses only the 72 Warm hold observations
and a quartile-based normal reference line. A departure from that reference is
descriptive evidence here, not a normality test or a significance decision.

The source binds samples to these distinct families rather than turning one
family's prepared geometry into another's data:

```rust
{{#include ../../../../crates/lichtung-plot/examples/18_distribution_diagnostics.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 18_distribution_diagnostics`.
[Complete source](examples/lichtung-plot/18_distribution_diagnostics.rs) ·
[Full-size SVG](gallery/distribution-diagnostics/distribution_diagnostics.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="estimate-comparisons"></a>
### Estimate comparisons: choose the question, not just the mark

[简体中文](../zh-CN/index.html#estimate-comparisons)

![PointInterval, Coefficient, Dumbbell, Bar and HorizontalBar with supplied values](gallery/estimate-comparisons/estimate_comparisons.svg)

PointInterval places estimates with bounds; Coefficient shows named additive
contrasts against a zero-effect reference. Dumbbell connects before/after positions,
making the pairing explicit. Bar shows absolute after-hold titer, whereas
HorizontalBar shows after-minus-before change, whose zero means no change.
The panels differ in both question and quantity, not merely mark orientation.

The estimates, interval endpoints and paired positions are supplied by the caller.
Read their labeled units; the renderer is not estimating an inferential model,
calculating these intervals or testing a difference:

```rust
{{#include ../../../../crates/lichtung-plot/examples/19_estimate_comparisons.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 19_estimate_comparisons`.
[Complete source](examples/lichtung-plot/19_estimate_comparisons.rs) ·
[Full-size SVG](gallery/estimate-comparisons/estimate_comparisons.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

<a id="ordered-processes"></a>
### Ordered processes: identity, path, condition and accumulation

[简体中文](../zh-CN/index.html#ordered-processes)

![Repeated trajectories, an ordered path, condition profiles and a waterfall](gallery/ordered-processes/ordered_processes.svg)

Trajectory keeps repeated-unit group identity. LinePath preserves source order so
a loop is not replaced by an ordinary x-sorted line. Use `Plot::line_path(x,y)`
for one path, or `Plot::line_path_grouped(x,y,group)` for explicitly grouped paths.
Python's `line_path` accepts an optional `group=` binding.
Interaction compares profiles
over categorical conditions. Waterfall accumulates ordered deltas from an explicit
starting total. These are four different meanings of connection or order, not four
line styles.

The synthetic quantities and their units belong to the example. Keep unit identity,
path order, condition identity and the starting total in the inputs; do not ask a
theme or a display label to reconstruct them:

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

StackedBar and StackedHorizontalBar require both category and series identities
to describe components of each stack. Beeswarm instead uses categorical rows
and numeric observation positions. Use `Plot::beeswarm(category,value)`
for theme-colored points, or `Plot::beeswarm_colored(category,value,color)`
with a fixed Color or a numeric color variable. Python's `color=` is optional.
The three panels
contrast component profiles with individual observations; continuous color is not
a substitute for the required stack series channel.

All quantities are synthetic demonstrations. Use the labeled axes and color guide
to distinguish amount, row identity and the additional measured color quantity:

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

A joint view asks how two measurements vary together; the marginals show how each
variable is distributed on its own. Marginal keeps these views attached to the
paired synthetic assay inputs and their units. The display does not establish
independence, causation or an inferential test.

This is a standalone Marginal figure. It is not a generic faceting recipe:

```rust
{{#include ../../../../crates/lichtung-plot/examples/22_joint_measurements.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 22_joint_measurements`.
[Complete source](examples/lichtung-plot/22_joint_measurements.rs) ·
[Full-size SVG](gallery/joint-measurements/joint_measurements.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

Use `Plot::marginal(x, y).joint(center)?.top(top)?.right(right)?` to replace the
three drawings. Select a region by path, for example
`PanelPath::root().marginal(MarginalRegion::Right)`.
A projected function receives the paired rows in input order; Joint gets `X` and `Y`,
Top gets paired x as `Value`, and Right gets paired y as `Value`. On Right,
`axis_in` edits the statistic with physical X and the measurement with physical Y.
For Q-Q, these are the theoretical normal quantiles and the observations.
Top and univariate Matrix cells put the observations on physical X.
Parent `source_rows`/`hue`/`group` edits regenerate projected draws; an existing `Plot`
used as a region keeps its own rows and observations. `get_panel` snapshots an explicitly
mounted child with its local edits and callbacks. A standalone Full recipe records
`axis_order = "transposed"` when needed (e.g. a Right histogram or a Top Q-Q plot).
Remounting on the same side preserves the physical axes and layers. A detached projected
`xy`/`samples` recipe keeps non-contiguous `row_slots` and its original column slots/IDs
(for example `row_slots = [0, 2]` when one paired row is excluded); binding still expects
the original-length columns and rejects out-of-range slots. If a captured declaration is
not portable, capture reports that actual reason. Export the parent when you want new
data to recompute paired membership.

`theme_in`, `axis_in` and `overlay_with` accept an explicit path list for mounted regions
and edit each selected child once. An unmounted native default region (for example the
built-in KDE strip, Joint scatter or diagonal density cell with no mounted child) is not
part of a mounted-region control batch: select it separately, and a mixed batch fails
before changing anything. Inset batches use a different contract: one `target` batch may
select both native default regions and mounted drawings. Pass `None` to `theme_in` to
clear an explicit slot. Full recipes record an independent `Plot` as `draw.plot` and a
bound `PanelDraw::recipe` as `draw.recipe`; a function is process-local, so capture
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

Matrix compares several named numeric assay variables through their pairwise
views. Variable names and units make each coordinate pair interpretable; this is
not a Heatmap inferred from a rectangular array, nor a collection of arbitrary
Canvas cells. These synthetic associations are illustrative, not causal findings.

Matrix owns its complete grid. Place it in Canvas as one plot. To combine it
with other plots in `facet_series`, use free scales: the grid has no single
measurement window to share.

```rust
{{#include ../../../../crates/lichtung-plot/examples/23_multivariate_assay.rs:example}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 23_multivariate_assay`.
[Complete source](examples/lichtung-plot/23_multivariate_assay.rs) ·
[Full-size SVG](gallery/multivariate-assay/multivariate_assay.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [Back to gallery](#gallery)

`Plot::matrix_pairs(x_vars, y_vars)` builds an ordered rectangular matrix from
original variable keys; a key may appear on both axes and a 1×1 rectangle is valid.
`PanelPath::root().matrix(x, y)` addresses an occupied pair by those keys, not by
position. `corner(true)` is positional: it removes columns to the right of the row
diagonal before matching keys, so a masked pair has no child and `pair_mark` rejects it.
`diagonal` selects equal keys regardless of position; `upper` and `lower` classify
distinct keys strictly above or below the positional diagonal, and `off_diagonal` is
the general bivariate fallback. `pair_mark(x, y, draw)` overrides one occupied
original-key pair ahead of them and `clear_pair_mark(x, y)` resumes that rule.
Clearing the last explicit pair with no other rules restores a native Matrix Full
recipe.

An independent `Plot` passed as a regional draw keeps its own rows and IDs across parent
`source_rows`/`hue`/`group` edits, and `get_panel` snapshots the edited mount. A projected
`PanelDraw::recipe` binds the cell's `X`/`Y` (or `Value` on equal keys) and survives Full
capture; a function renders locally but fails capture at its `plot.matrix...` draw path.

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
