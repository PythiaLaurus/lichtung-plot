<a id="confusion-matrix"></a>
## Reading a confusion matrix

[简体中文](../zh-CN/index.html#confusion-matrix)

Of four samples known to be A, three were classified as A. Both B samples
were classified correctly. Read across a row to see how each true class
was classified. The first row starts at the top.

```python
import lichtung_plot as lp
from lichtung_plot.formatting import NumericPrecision

plot = lp.confusion_matrix(
    true_labels=["A", "A", "A", "A", "B", "B"],
    predicted_labels=["A", "A", "A", "B", "B", "B"],
    labels=["A", "B", "C"], normalize="true", annotation="both",
    highlight_diagonal=True,
).proportion_format(lp.NumericFormat(rate="percent",
                                    precision=NumericPrecision.fractional(0)))
result = plot.confusion_result()
assert result.denominators == (4, 2, None)
assert result.proportions[0, 1] == 0.25
assert result.members(0, 1) == (3,)
plot.svg("classification.svg")
```

The A → B cell shows 1 and 25%. Class C has no true samples, so its entire
row has undefined proportions. `normalize="pred"` answers a different
question: one of the three predictions of B was actually A. With `"all"`,
the same cell contributes one sixth. Hiding cells with `display_mask`
leaves these denominators intact.

For a table `d`, pass `lp.confusion_matrix(d, true_labels="actual",
predicted_labels="guess", weights="exposure")` to sum nonnegative mass.
For an existing summary, pass `labels=["A", "B"]` and exactly one of
`counts=[[3, 1], [0, 2]]`, `mass=` or `proportions=`. Fractions require
`normalized_by="true"`, `"pred"` or `"all"`; each group sums to one or
is entirely missing. Supplied tables have no record members.

The Rust entry point is `Plot::confusion_matrix(ConfusionInput::predictions(actual,
predicted)?).normalize(ConfusionNormalization::True)?`. The ndarray and Polars
adapters provide `ConfusionMatrix::from_data` with column indices or names.
For CSV, start with `lichtung-plot template confusion_matrix --input-mode predictions`.
