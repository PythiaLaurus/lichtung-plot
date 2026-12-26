<a id="confusion-matrix"></a>
## 读懂混淆矩阵

[English](../en/index.html#confusion-matrix)

四个真实类别为 A 的样本中，三个被判为 A；两个 B 样本都判对了。
从顶部第一行开始横向读，每行表示一个真实类别，每列表示一个预测类别。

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

A → B 格显示 1 和 25%。真实类别 C 没有样本，整行比例均缺失。
改用 `normalize="pred"` 可从预测结果反查：三个预测为 B 的样本中有一个实际为 A。
用 `"all"` 时，该格占全部样本的六分之一。用 `display_mask` 隐藏格子会保留原分母。

若原表为 `d`，可用 `lp.confusion_matrix(d, true_labels="actual",
predicted_labels="guess", weights="exposure")` 累加非负权量。
已有汇总表时，给出 `labels=["A", "B"]`，再从 `counts=[[3, 1], [0, 2]]`、
`mass=`、`proportions=` 中选一种。给定比例时还需给出 `normalized_by="true"`、
`"pred"` 或 `"all"`；每组须完整且合计为一，或整组缺失。汇总表没有原始个体成员。

Rust 入口是 `Plot::confusion_matrix(ConfusionInput::predictions(actual,
predicted)?).normalize(ConfusionNormalization::True)?`。ndarray 和 Polars
适配器用 `ConfusionMatrix::from_data` 按列号或列名选取原数据。
从 CSV 作图可先运行 `lichtung-plot template confusion_matrix --input-mode predictions`。
