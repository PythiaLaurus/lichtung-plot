# Confusion matrices

`PlotKind::ConfusionMatrix` uses the Cartesian Heatmap engine, continuous fill
scale, guides, missing marks, cell borders, annotation layout and picking. Its
scientific domain is established before any display transformation.

## Inputs and domains

`Plot::confusion_matrix` accepts one validated `ConfusionInput`. The Python
constructor and the four `plot.input` recipe modes have the same alternatives:

| Mode | Required roles | Meaning |
| --- | --- | --- |
| `predictions` | `true_labels`, `predicted_labels` | Aligned original keys; optional `weights` give each record a finite, nonnegative additive mass. |
| `counts` | `labels`, `counts` | Complete square `NdArray<ExactInteger, 2>` of nonnegative counts. |
| `mass` | `labels`, `mass` | Complete square finite nonnegative `f64` matrix. Optional `mass_unit` agrees with the selected columns. |
| `proportions` | `labels`, `proportions`, `normalized_by` | Nullable square of finite fractions in [0, 1] in the declared denominator direction. |

Both axes share a nonempty, duplicate-free ordered key domain. For predictions
take first occurrence in the true column followed by unseen predicted keys, or
use the complete explicit `labels` (unused classes allowed). Reject missing keys,
uncovered observations, incompatible shapes and non-additive weights. Equality
uses the original key type and value. Distinct keys with identical display text
keep separate slots. The grid has at most 1,000,000 cells. True rows start at
the top, predicted columns at the left. Matrix indices are zero-based in that
original order. Reordering an axis operates on display positions.

Unweighted records contribute one exact count. Weighted records contribute
only mass, including zero. Record membership retains original slots for each
cell. Supplied matrices have no individual membership. Data roles expose
`TrueLabels`, `PredictedLabels` and optional `Weights`, or the supplied `Count`,
`Mass` or `Probability` array, plus explicit `Labels` where present.

## Results and presentation

`confusion_result()` exposes original labels, available counts or mass and its
unit, fractions, effective normalization, denominators, validity and membership.
`normalize` is absent for raw values; `true`, `pred` and `all` divide by the
corresponding row, column or whole matrix. Counts and their sums use arbitrary
precision. Mass sums use scaled compensated addition; an unrepresentable cell
mass is rejected. A positive margin exceeding binary64 is returned as
`ScaledMass { scale, multiple }` (a Python pair denoting the product). An empty
group has no denominator and all its fractions are missing. Supplied fractions
require `normalized_by` from the same three choices. Each group must be wholly
absent or complete with absolute sum error at most 1e-12. Its denominator is
unknown. A supplied fraction table cannot be normalized again.

The automatic fill domain uses visible defined cells. An entirely undefined
fraction table can use [0, 1]. If an exact count exceeds finite binary64, raw
color encodes the ratio to the maximum count with an explicit scale title.
`display_mask` hides true cells without changing the result. `highlight_diagonal`
uses equality of the two original keys. `Cell` and `DataLabel` support native
member addressing by `(true, predicted)`; prediction marks carry source members.

Default annotations show the current quantity. `none`, `count`, `mass`,
`proportion` and `both` select explicit text; reject unavailable quantities.
`both` puts the original count or mass above the fraction. `cell_value_format`
and `proportion_format` have independent numeric sets and must be self-contained
in this mode. Exact counts never use the color projection for text. Raw mass
labels follow the fill display unit; normalized views retain the original mass
unit for the first line and dimensionless fractions for the second. Missing cells
have no numeric text.

Recipes retain the original mode and bindings. The mode table owns `normalize`
or `normalized_by`, `annotation` and `highlight_diagonal`; visual options such as
the two numeric formats remain plot fields. Rebuilding resolves the actual
selectors and repeats shape, key, unit, fraction and annotation validation.
