<a id="gallery-recipes"></a>
## Scientific gallery recipes

[简体中文](../zh-CN/index.html#gallery-recipes)

The figures in this gallery illustrate scientific questions and the displays
that answer them. All values are synthetic or supplied by the caller, not
research results. Each walkthrough explains what the figure shows, how to read
its panels and how to replace the inputs; every section links to the complete
runnable source. The examples share a reusable
[gallery theme](examples/lichtung-plot/support/gallery.rs) and
[output helper](examples/lichtung-plot/support/output.rs); examples with
generated variation also use the
[synthetic inputs](examples/lichtung-plot/support/synthetic.rs).

<a id="distributions"></a>
### Raincloud: look beyond the average

![Sample distributions, summaries and observations](gallery/distributions/distributions.svg)

How do three conditions differ beyond their averages? A raincloud shows the
smoothed density, a summary and every individual observation for each group.
This synthetic example has 80 fixed observations per condition: Baseline
(centered near 620 ms), Practice (485 ms) and Transfer (535 ms), with different
spreads and a right-skewed contribution. The figure is descriptive; no
significance test is performed.

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-values}}
```

Pass raw samples to `RaincloudInput::samples`, not precomputed quartiles. Each
condition name is the category label, so no separate hue channel is needed.
The renderer draws the summaries from the samples; the example makes no
inferential claim. The three groups share one completion-time axis, making
their centers, spreads and tails comparable. To show your own groups, replace
the condition blocks or pass your own category and completion-time arrays to
`RaincloudInput::samples`.

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-plot}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 13_distributions`.
[Complete source](examples/lichtung-plot/13_distributions.rs) · [Full-size SVG](gallery/distributions/distributions.svg) ·
[RaincloudInput API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.RaincloudInput.html) · [Back to gallery](#gallery)

<a id="expression-heatmap"></a>
### Heatmap: coordinated responses through time

![An ordered matrix of synthetic expression patterns](gallery/expression-heatmap/expression_heatmap.svg)

How do eight response programs change across eight time points? The log2 fold
change is shown as one matrix, with response programs as rows and times after
stimulus (0, 1, 2, 3, 4, 6, 8 and 12 hours) as columns. You can follow early
induction, transient suppression and later recovery without splitting each
cell into a separate chart. Row and time labels are supplied in their intended
order; the renderer does not infer clustering or biology. Columns are spaced
equally as categories, not in proportion to elapsed time.

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-values}}
```

An explicit diverging scale places zero at a neutral color and fixes the
complete domain to [-2, 2]. Blue marks negative log2 fold change, off-white
marks zero and red marks positive values, so induction and suppression are
comparable across the whole grid. Printing a number in every cell is optional.
To show your own matrix, replace the values and keep the row and column labels
aligned with their order; adjust the fixed domain if your values extend beyond
[-2, 2].

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-plot}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 14_expression_heatmap`.
[Complete source](examples/lichtung-plot/14_expression_heatmap.rs) · [Full-size SVG](gallery/expression-heatmap/expression_heatmap.svg) ·
[ContinuousColorScale API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.ContinuousColorScale.html) · [Back to gallery](#gallery)

<a id="effect-intervals"></a>
### Forest: estimates in the context of uncertainty

![Supplied effect estimates and intervals around zero](gallery/effect-intervals/effect_intervals.svg)

Which brain regions' supplied effects are separated from the no-effect
reference? Complete intervals show both the point estimate and its uncertainty.
This example shows seven named, synthetic standardized effects (in a.u.) with
caller-supplied lower and upper bounds. An interval that lies wholly above or
below zero is visually separated from the reference line; here Prefrontal,
Parietal, Temporal and Hippocampus fall on the positive side, while Occipital,
Insula and Cerebellum cross zero. That reading is descriptive, not a
significance decision. The estimates are not clinical results, computed
confidence intervals or output from hypothesis tests.

```rust
{{#include ../../../../crates/lichtung-plot/examples/15_effect_intervals.rs:effect-plot}}
```

Provide an estimate and lower and upper bounds for each named row to adapt the
figure; the reference line stays at zero unless you configure it.

Run `cargo run --locked --offline -p lichtung-plot --example 15_effect_intervals`.
[Complete source](examples/lichtung-plot/15_effect_intervals.rs) · [Full-size SVG](gallery/effect-intervals/effect_intervals.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [Back to gallery](#gallery)

<a id="time-response"></a>
### Line and band: a response unfolds over time

![Three response dynamics with supplied envelopes](gallery/time-response/time_response.svg)

How do three response curves differ in speed and amplitude? All three start at
a relative response of 1.0 at hour 0 and decline over 24 hours. Compound A
drops fastest and furthest, Compound B has intermediate speed and amplitude,
and Control changes only slightly. The shaded envelopes are supplied
illustrative bounds, not fitted confidence intervals. Each curve's lower and
upper bounds stay aligned with its rows.

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-values}}
```

`hue` separates the three treatments into colored series, while `band` draws
the aligned lower and upper bounds as a shaded envelope. Markers are turned
off because the figure shows the complete trajectories and their envelopes
rather than individual observations.

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-plot}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 16_time_response`.
[Complete source](examples/lichtung-plot/16_time_response.rs) · [Full-size SVG](gallery/time-response/time_response.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [Back to gallery](#gallery)

<a id="calibration"></a>
### Canvas: calibration and residual structure

![A calibration relationship beside its residual distribution](gallery/calibration/calibration.svg)

How well does a calibration hold? The left panel plots detector signal against
concentration for 96 synthetic samples with a descriptive fitted line; the
right panel shows the distribution of their errors relative to the known
generating line. The errors are deviations from
`signal = 2 + 3.2 * concentration`, not residuals from the ordinary
least-squares line drawn on the left. Keeping that distinction explicit avoids
turning a convenient synthetic example into a misleading analysis.

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-values}}
```

The regression is descriptive and disables its interval band. The histogram
uses density normalization, 14 bins, an internal kernel density curve and a rug
of the original generating-model residuals.

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-panels}}
```

Both panels inherit one complete Canvas theme. Composition gives them a common
publication frame while leaving their different x axes (concentration versus
residual) independent, not shared.

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-canvas}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 17_calibration`.
[Complete source](examples/lichtung-plot/17_calibration.rs) · [Full-size SVG](gallery/calibration/calibration.svg) ·
[Canvas API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Canvas.html) · [Back to gallery](#gallery)
