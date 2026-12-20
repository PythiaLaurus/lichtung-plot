<a id="families"></a>
## Choosing a plot family

[简体中文](../zh-CN/index.html#families)

Every plot has an exact family with its own constructor and options. The
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
lists the signatures, and unavailable options are rejected rather than ignored.
Choose a family from the data you have and the comparison you want to show, not
only from the shape of a mark.

The table below lists all 25 families and links each one to a figure and code
walkthrough on this page:

| Constructor | Use and input distinction | Figure and source walkthrough |
| --- | --- | --- |
| `scatter` | Paired numeric observations | [Enzyme response](#first-plot) |
| `histogram` | Samples or caller-supplied geometry | [Calibration residuals](#calibration) |
| `density` | Smoothed sample distribution | [Distribution diagnostics](#distribution-diagnostics) |
| `qq` | Sample versus normal quantiles | [Distribution diagnostics](#distribution-diagnostics) |
| `point_interval` | Positioned estimates and intervals | [Estimate comparisons](#estimate-comparisons) |
| `line` | Ordinary numeric line series | [Response over time](#time-response) |
| `trajectory` | Repeated trajectories with constructor-owned group identity | [Ordered processes](#ordered-processes) |
| `line_path` | Numeric paths preserving source order | [Ordered processes](#ordered-processes) |
| `interaction` | Categorical condition profiles, grouped estimates and bounds | [Ordered processes](#ordered-processes) |
| `coefficient` | Named estimates, optional status, detail and value labels | [Estimate comparisons](#estimate-comparisons) |
| `forest` | Estimates and bounds around a reference, including Log10 display | [Effects and intervals](#effect-intervals) |
| `dumbbell` | Paired positions and connectors | [Estimate comparisons](#estimate-comparisons) |
| `heatmap` | Categorical cell coordinates and constructor-owned continuous color | [Response heatmap](#expression-heatmap) |
| `bar` | Vertical samples or supplied estimates | [Estimate comparisons](#estimate-comparisons) |
| `horizontal_bar` | Horizontal samples or supplied estimates | [Estimate comparisons](#estimate-comparisons) |
| `stacked_bar` | Vertical stacks with required series identity | [Composition profiles](#composition-profiles) |
| `stacked_horizontal_bar` | Horizontal stacks with required series identity | [Composition profiles](#composition-profiles) |
| `boxplot` | Grouped sample distribution summaries | [Distribution diagnostics](#distribution-diagnostics) |
| `violin` | Grouped mirrored sample densities | [Distribution diagnostics](#distribution-diagnostics) |
| `raincloud` | Samples or complete supplied distribution geometry | [Beyond the average](#distributions) |
| `regression` | Numeric relationship with display regression | [Calibration](#calibration) |
| `marginal` | Numeric relationship with native marginal displays | [Joint measurements](#joint-measurements) |
| `matrix` | Scatter matrix of named numeric variables, not arbitrary cells | [Multivariate assay](#multivariate-assay) |
| `beeswarm` | Packed points with categorical rows and optional color mapping | [Composition profiles](#composition-profiles) |
| `waterfall` | Ordered deltas and explicit starting total | [Ordered processes](#ordered-processes) |

Required channels cannot be replaced by optional hue, group or color setters.
For example, a stacked bar needs both a category and a series identity, while a
beeswarm uses one categorical row and numeric positions. Supplying geometry
means the renderer displays those values; it does not re-run an analysis to
create them.

### Mixing families and arranging plots

`Plot::erase()` turns an exact plot into `Plot<kind::Any>` for storage beside
other families. It keeps common configuration, preflight and publication, but
does not restore family-specific setters, so configure an exact plot before
erasing it or placing it in a Canvas. `Matrix` and `Marginal` keep their
internal regions when nested in a Canvas or used as whole plots in
`facet_series`; `facet_map` builds a composite from a table grouped by rows.
See [facets and Canvas](#composition).

The [Python interface](#python) provides the same 25 families as exact classes
with their own options. Browse the [gallery](#gallery) by scientific question
to find a complete figure and source.
