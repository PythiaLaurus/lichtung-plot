<a id="data"></a>
## 原生数据与科学责任

[English](../en/index.html#data)

绘图器接收 `NumericValues`、`CategoryValues`、`BooleanValues` 及明确的科学输入类型，
不依赖 dataframe 运行时。它们持有不可变快照。外部容器转换属于应用边界；调用者之后
修改容器，不会改变已经构造的图。

数值保留原始对齐槽位，并将有效性单独保存。null 与 NaN 不能互换；非有限值或不可用
数据是否适用，由实际图族判断。`SourceRows` 提供诊断身份，不是压缩后的数组下标。
请区分行位置、来源 ID 和原始类别键；过滤一个通道时，其他关联通道必须同步对齐。

类别默认按首次观察顺序排列。显式顺序必须恰好包含每个渲染类别；按值排序需要每个
类别有无歧义的值。`Labels::humanized()` 修改展示文字，`Labels::raw()` 保留原始拼写，
alias 覆盖展示标签。它们都不改变科学身份，完整类别域仍会接受展示名称歧义检查。

### 从表格读取测量值

仪器以毫米记录高度变化，报告要求用厘米。使用 PyArrow 22.0.0 时，把单位写在
字段上，再从表中选列。第二次实验缺失读数，第三次实验仍在原来的位置。

```python
import pyarrow as pa
import lichtung_plot as lp
from lichtung_plot.data import DataRole

field = pa.field("rise", pa.float64(), metadata={"org.lichtung.plot.unit": "v1:mm"})
schema = pa.schema([pa.field("run", pa.int32()), field])
readings = pa.Table.from_arrays([[1, 2, 3], [10., None, 25.]], schema=schema)
plot = lp.scatter(readings, x="run", y="rise").y_target_unit("cm")
y = plot.data(DataRole.Y).numeric()
assert y.unit.expression == "mm"
assert list(y.converted("cm")) == [1., None, 2.5]
plot.save_with("rise.svg", "svg")
```

保存 Parquet 时要保留 Arrow schema。单独传入 `readings["rise"]` 会丢失字段元数据。
对于自定义单位，把 `unit.to_arrow_metadata()` 返回的字符串编码为 UTF-8，写入
同一个字段键，就能同时保存单位定义。

也可以直接把 Pint 或 Astropy 的量传给 `y`，或选取 Pint-Pandas 列。对于 FITS、
ECSV 和 VOTable 文件，先用 Astropy 读取，再传入返回的 `Table` 或 `QTable`。
例如，`mJy` 列可以用 `.y_target_unit("W/m^2/Hz")` 显示。Astropy 表中的 `ct`
表示计数。自行声明时请写 `count`，原生科学语法中的 `ct` 是质量单位克拉。
支持的版本见 `bindings/python/REFERENCE.md`。

### 配方中的 CSV 和 TSV 列

无表头文件的首列为时间、末列为水深时，可保留第一行数据，读入后再为列命名：

```toml
[bindings.data]
path = "readings.csv"
has_header = false
schema = [{ source = { index = 0 }, dtype = "u16" },
          { source = { index = -1 }, dtype = "f64" }]
null_values = [{ source = { index = -1 }, values = ["NA"] }]
column_units = [{ source = { index = -1 }, unit = "mm" }]
key_map = { time = { index = 0 }, depth = { index = -1 } }
```

可用 `lichtung-plot check` 检查完整示例
`crates/lichtung-plot-cli/examples/headerless/depth.toml`。位置从零开始，
`-1` 随当前文件宽度指向末列。遇到重复表头请按位置选择。唯一表头可用简写
`schema = { depth = "f64" }` 和 `null_values = { depth = ["NA"] }`。
记录数组可混用 `source = "0"`（原始表头名 `0`）和 `source = { index = 0 }`
（第一列）。每项配置中同一物理列只能出现一次。字符串数组形式
`null_values = ["NA"]` 对所有列生效。

Rust 的 `BindingSource::schema` 和 `field_null_values` 接受
`BindingSelector::index(-1)`，可与 `BindingSelector::key("time")` 混用。
Python 的 `recipe.set_binding_source("data", path, has_header=False,
schema={0: "u16", -1: "f64"}, null_values={-1: ["NA"]})` 只接受内置
`str` 和 `int` 键，拒绝布尔值。用内存数据覆盖绑定时，文件读取选项、
文件单位和键映射均不生效。

### 样本、估计和给定几何

- `BarInput::samples` 展示单元均值，默认使用确定性的 95% 百分位 bootstrap 区间。
  `ErrorBar::confidence_interval().level(...)?` 可指定水平，并选择 Student-t，
  或显式配置 `Bootstrap` 的种子和重采样次数。
- `BarInput::estimates` 接收每个单元的一个估计。`estimates_with_error_bars`
  的 `Bounds` 必须包含该估计。
- 独立区间使用 `BarInput::estimates_with_intervals(mean, lower, upper)`。
  例如 `[0, 1, 2, 3, 94]` 的均值是 20，中央 50% 区间为 `[1, 3]`。Python 写作
  `bar(category=["A"], estimate=[20.], interval=([1.], [3.]))`。图中同时显示估计和区间，
  读回保留三个给定值。两端点默认继承估计单位，也可各自声明相容的单位。
- `HistogramInput`、`RaincloudInput` 在构造时选择样本或给定几何，之后不能混用。
  `HistogramGeometry::bins(lower,upper,height,stat)` 保留给定箱高；可选的
  `.kde(...)`、`.rug(...)` 各自拥有独立对齐的列，省略组件不补算。
  Raincloud 的摘要、密度、散点各自对齐，原始 category／hue 键匹配摘要组；摘要顺序决定
  显示顺序，散点透明度对应原始散点行。
- 样本直方图可以保留自己的分箱和 rug，同时通过
  `HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y })` 添加调用者计算的 KDE；
  坐标使用对齐的 `NumericValues` 列。`HistogramStat::Density` 选择展示的统计量。
- 样本列自带毫米单位时，`HistogramBins::Width(10.)` 设置的箱宽为 10 mm。
  横轴改用厘米显示后，每箱宽 1 cm。把配方重绑到自带厘米单位的新列，
  箱宽仍为 1 cm，`data` 读回的原始列也保留厘米单位。

绘图器可以计算明确约定的展示统计，但不选择假设检验。请将调整后的 p 值作为
`Significance` 展示数据传入。下面的完整示例构造显式两两比较，本身不进行推断检验：

```rust
{{#include ../../../../crates/lichtung-plot/examples/03_inject_stats.rs:example}}
```

`Significance::between` 推断 `Pairwise` 放置类型；附着式注释使用另一种类型化放置。
各图族的能力决定允许哪些放置方式。参见[图族选择](#families)和[文本注释](#text)。
依赖数据的对齐、域及注释错误，会尽可能在字体工作开始前检查。

pairwise 家族可配置局部括注呈现，而不改变已给定结果、原槽、系列目标或来源绑定：
`SignificanceLayout::inside()`（默认）保留自动数据范围扩展，
`SignificanceLayout::outside()` 则在值轴增长端外按实测保留外侧轨带，且绝不扩大
固定数据窗。`order(SignificanceOrder::SpanAscending)` 先按实际投影跨度、再按原锚
次序打包；`hide_ns(true)` 只隐藏显示为 `ns` 的结果，仍保留其声明与布局记录槽位。
可选有限非负 `step_px`／`tick_height_px` 局部覆盖面板主题。用
`plot.significance_layout(layout)?` 应用策略，`get_significance_layout()` 读取声明，
`significance_layout(None)?` 清除并恢复主题几何与原锚次序；固定画幅不足时明确拒绝。
ndarray 与 Polars 适配器转发同一 builder 和读回，其
`significance_pairwise`／`significance_pairwise_from_data` 产出的
`Significance<Pairwise>` 直接交 `.significance(...)`。

```rust
use lichtung_plot::elements::{SignificanceLayout, SignificanceOrder};

let layout = SignificanceLayout::outside()
    .order(SignificanceOrder::SpanAscending)
    .hide_ns(true)
    .step_px(14.0)?
    .tick_height_px(4.0)?;
let chart = Plot::bar(category, BarInput::estimates(estimate))
    .series(series)
    .significance(results)
    .significance_layout(layout)?;
assert_eq!(chart.get_significance_layout(), Some(layout));
let restored = chart.clone().significance_layout(None)?;
assert_eq!(restored.get_significance_layout(), None);
```

捕获的 `Layer` 快照暴露 `get_significance_layout()` 与 `get_significance()`。
`Output::layout_report()` 中每个面板的 `LayoutNode::significance()` 按原标注顺序给出
`SignificanceComparison` 记录，含 `source_index()`、`placement()`、`is_hidden()`、
`level()`、`line()` 与 `tips()`；隐藏项保留原槽和放置类型，几何为 `None`。
Full 与 Style 配方都携带 `significance_layout`；套用 Style 配方只改变呈现策略，
不替换已给定结果。

### 常量响应的 R² 读回

当参与拟合的响应值全部相等时，总平方和为零，R² 未定义。
`stats::regression::ols` 和 `ols_with_operation` 返回
`(intercept, slope, Option<f64>)`，此时第三项和
`FitDiagnostics::r_squared()` 均为 `None`。拟合线和残差仍可读回。
若预测变量为常量，斜率无法确定，拟合仍报错。

若应用明确约定对精确拟合的常量响应记 1 分，可在调用端选择该约定：

```rust
use lichtung_plot::stats::regression::ols;
let (_, _, r2) = ols(&[0., 1., 2.], &[5., 5., 5.])?;
assert_eq!(r2, None);
let score = r2.unwrap_or(1.0);
# Ok::<(), lichtung_plot::Error>(())
```

```python
from lichtung_plot import regression

fit = regression(x=[0., 1., 2.], y=[5., 5., 5.]).stat_result()
r2 = fit.groups()[0].diagnostics.r_squared
score = 1.0 if r2 is None else r2
```
