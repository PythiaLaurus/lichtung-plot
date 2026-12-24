<a id="families"></a>
## Choosing a plot family

[简体中文](../zh-CN/index.html#families)

Every plot belongs to one exact family with its own constructors and options.
The [Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
lists the available signatures, and options that do not apply to a family are
rejected rather than silently ignored. Choose a family from the data you have
and the comparison you want to show, not just from the shape of a mark.

The table below lists all 26 families and links each one to a worked figure and
source walkthrough in this guide:

| Constructor | Use and required input | Figure and code walkthrough |
| --- | --- | --- |
| `scatter` | Paired numeric observations at x and y | [Enzyme response](#first-plot) |
| `histogram` | Raw samples or caller-supplied bin heights | [Calibration residuals](#calibration) |
| `density` | Smoothed sample distribution | [Distribution diagnostics](#distribution-diagnostics) |
| `ecdf` | Empirical cumulative distribution with optional weights and tails | [Distribution diagnostics](#distribution-diagnostics) |
| `qq` | Sample quantiles against a normal reference | [Distribution diagnostics](#distribution-diagnostics) |
| `point_interval` | Estimates with interval bounds | [Estimate comparisons](#estimate-comparisons) |
| `line` | Numeric line series, optionally with a band | [Response over time](#time-response) |
| `trajectory` | Repeated trajectories kept separate by an explicit group | [Ordered processes](#ordered-processes) |
| `line_path` | Numeric paths connected in input order | [Ordered processes](#ordered-processes) |
| `interaction` | Profiles across categorical conditions, with grouped estimates and bounds | [Ordered processes](#ordered-processes) |
| `coefficient` | Named additive contrasts or estimates, with optional availability status, detail and value labels | [Estimate comparisons](#estimate-comparisons) |
| `forest` | Estimates and intervals around a reference, optionally on a Log10 display | [Effects and intervals](#effect-intervals) |
| `dumbbell` | Paired positions joined by connectors | [Estimate comparisons](#estimate-comparisons) |
| `heatmap` | Categorical rows and columns filled by a continuous value | [Response heatmap](#expression-heatmap) |
| `bar` | Vertical samples or supplied estimates | [Estimate comparisons](#estimate-comparisons) |
| `horizontal_bar` | Horizontal samples or supplied estimates | [Estimate comparisons](#estimate-comparisons) |
| `stacked_bar` | Vertical stacks with explicit category and series/component labels | [Composition profiles](#composition-profiles) |
| `stacked_horizontal_bar` | Horizontal stacks with explicit category and series/component labels | [Composition profiles](#composition-profiles) |
| `boxplot` | Grouped sample quartile summaries | [Distribution diagnostics](#distribution-diagnostics) |
| `violin` | Grouped mirrored sample-density estimates | [Distribution diagnostics](#distribution-diagnostics) |
| `raincloud` | Grouped samples with density, summary and points, or complete supplied geometry | [Beyond the average](#distributions) |
| `regression` | Numeric relationship with a fitted display regression line | [Calibration](#calibration) |
| `marginal` | Two numeric variables shown jointly with marginal distributions | [Joint measurements](#joint-measurements) |
| `matrix` | Scatter matrix of named numeric variables, not arbitrary cells | [Multivariate assay](#multivariate-assay) |
| `beeswarm` | Packed points on categorical rows, optionally colored by a fixed color or numeric variable | [Composition profiles](#composition-profiles) |
| `waterfall` | Ordered positive and negative deltas from an explicit starting total | [Ordered processes](#ordered-processes) |

Each family defines which data channels are required; optional hue, group or
color settings cannot stand in for them. A stacked bar, for example, needs both
a category and a component/series label, whereas a beeswarm needs a categorical
row and a numeric position. When you supply geometry such as bin heights or
raincloud summaries, the renderer draws those values directly; it does not
rerun an analysis to compute them.

### Mixing families and arranging plots

`Plot::erase()` converts an exact plot into `Plot<kind::Any>` so it can be
stored beside plots from other families. It keeps common configuration,
preflight and publication, but family-specific setters are no longer available
afterward. Configure the exact plot before erasing it or placing it in a Canvas.
`Matrix` and `Marginal` keep their internal regions when nested in a Canvas or
used as whole plots in `facet_series`; `facet_map` builds a composite from a
table grouped by rows. See [facets and Canvas](#composition).

The [Python interface](#python) provides the same 26 families as exact classes
with their own options. Browse the [gallery](#gallery) by scientific question
to find complete figures and source.
