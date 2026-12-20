<a id="gallery-recipes"></a>
## Scientific gallery recipes

[简体中文](../zh-CN/index.html#gallery-recipes)

The figures in this gallery illustrate scientific questions and the displays
that answer them. All values are synthetic or supplied by the caller, not
research results. Each walkthrough explains what the figure shows, how to
replace its inputs, and links to the complete runnable source. The examples
share a reusable [gallery theme](examples/lichtung-plot/support/gallery.rs) and
[output helper](examples/lichtung-plot/support/output.rs); examples with
generated variation also use the [synthetic inputs](examples/lichtung-plot/support/synthetic.rs).

<a id="distributions"></a>
### Raincloud: look beyond the average

![Sample distributions, summaries and observations](gallery/distributions/distributions.svg)

How do two conditions differ beyond their averages? A raincloud shows the
density, a summary and every individual observation for each group. Here each
condition has 80 fixed synthetic observations with different centers, spreads
and a small right-skewed contribution. No significance test is performed.

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-values}}
```

Pass raw samples to `RaincloudInput::samples`, not precomputed quartiles. Each
group name is the category identity, so no separate hue channel is needed. The
renderer draws display summaries from the samples; the example makes no
inferential claim. Replace the sample vectors in the two arrays to show your own
groups.

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-plot}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 13_distributions`.
[Complete source](examples/lichtung-plot/13_distributions.rs) · [Full-size SVG](gallery/distributions/distributions.svg) ·
[RaincloudInput API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.RaincloudInput.html) · [Back to gallery](#gallery)

<a id="expression-heatmap"></a>
### Heatmap: coordinated responses through time

![An ordered matrix of synthetic expression patterns](gallery/expression-heatmap/expression_heatmap.svg)

How do eight response programs change across eight time points? A single matrix
shows early induction, transient suppression and later recovery without turning
each cell into a separate chart. Rows and time labels are supplied in their
intended order; the renderer does not infer clustering or biology. Columns are
spaced categorically, not in proportion to elapsed time.

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-values}}
```

An explicit diverging scale places zero at a neutral color and fixes the
complete domain to [-2, 2]. A shared reference makes positive and negative
responses comparable; decorating every cell with a number is optional. To show
your own matrix, replace the values and keep the row and column labels aligned
with their order.

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-plot}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 14_expression_heatmap`.
[Complete source](examples/lichtung-plot/14_expression_heatmap.rs) · [Full-size SVG](gallery/expression-heatmap/expression_heatmap.svg) ·
[ContinuousColorScale API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.ContinuousColorScale.html) · [Back to gallery](#gallery)

<a id="effect-intervals"></a>
### Forest: estimates in the context of uncertainty

![Supplied effect estimates and intervals around zero](gallery/effect-intervals/effect_intervals.svg)

Which effects are separated from the no-effect reference? Complete intervals
show both the point estimate and its uncertainty. Every endpoint in this
example is supplied by the caller; the values are not clinical results, computed
confidence intervals or automatic significance decisions.

```rust
{{#include ../../../../crates/lichtung-plot/examples/15_effect_intervals.rs:effect-plot}}
```

Provide the estimate and bounds for each named row to adapt the figure; the
reference line stays at zero unless you configure it.

Run `cargo run --locked --offline -p lichtung-plot --example 15_effect_intervals`.
[Complete source](examples/lichtung-plot/15_effect_intervals.rs) · [Full-size SVG](gallery/effect-intervals/effect_intervals.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [Back to gallery](#gallery)

<a id="time-response"></a>
### Line and band: a response unfolds over time

![Three response dynamics with supplied envelopes](gallery/time-response/time_response.svg)

How do several response curves differ in speed and amplitude? These three
synthetic curves differ in both, and their shaded envelopes are supplied
illustrative bounds rather than fitted confidence intervals. Lower and upper
values keep the same row alignment as each curve.

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-values}}
```

`hue` separates the three series, while `band` consumes their aligned lower
and upper bounds. Markers are disabled here because the figure shows complete
trajectories and their envelopes rather than individual observations.

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-plot}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 16_time_response`.
[Complete source](examples/lichtung-plot/16_time_response.rs) · [Full-size SVG](gallery/time-response/time_response.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [Back to gallery](#gallery)

<a id="calibration"></a>
### Canvas: calibration and residual structure

![A calibration relationship beside its residual distribution](gallery/calibration/calibration.svg)

How well does a calibration hold? The left panel shows signal against
concentration with a descriptive line; the right panel shows the distribution of
errors relative to the known generating line. These are not residuals from the
displayed ordinary least-squares fit. Keeping that distinction explicit avoids
turning a convenient synthetic example into a misleading analysis.

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-values}}
```

The regression is descriptive and explicitly disables its interval band. The
histogram uses density normalization, a kernel density estimate and a rug of
the original residuals.

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-panels}}
```

Both panels inherit one complete Canvas theme. Composition gives them a common
publication frame without pretending that their different x axes are shared.

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-canvas}}
```

Run `cargo run --locked --offline -p lichtung-plot --example 17_calibration`.
[Complete source](examples/lichtung-plot/17_calibration.rs) · [Full-size SVG](gallery/calibration/calibration.svg) ·
[Canvas API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Canvas.html) · [Back to gallery](#gallery)
