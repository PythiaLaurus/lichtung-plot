<a id="data"></a>
## 数据与表格

[English](../en/index.html#data)

绘图器接收 `NumericValues`、`CategoryValues`、`BooleanValues` 和明确的科学输入类型，
不依赖 dataframe 运行时。每个输入值持有不可变快照，构造之后再修改调用方的容器不会
改变图形。外部容器应在应用边界先完成转换或投影。

### 数值、缺失值与类别

数值保留原始对齐槽位，并把有效性单独保存。空值与 NaN 含义不同：非有限值或不可用
数据是否适用，由具体图族决定。`SourceRows` 提供诊断身份，不是压缩后的数组下标。
请区分行位置、来源标识与原始类别键；过滤一个通道时，同步对齐所有关联通道。

类别默认按首次观察顺序排列。显式顺序必须恰好列出每个渲染类别一次；按值排序要求
每个类别对应无歧义的值。`Labels::humanized()` 改变展示文字，`Labels::raw()`
保留原拼写，别名覆盖展示标签。这些策略都不改变科学身份，完整类别域仍会检查展示名称
是否产生歧义。

### 从表格读取测量值

仪器以毫米记录读数，报告要求用厘米。使用 PyArrow 22.0.0 时，把单位写在字段上，
再从表中选列。第二次实验缺失读数，第三次实验仍留在原来的位置：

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

保存 Parquet 时保留 Arrow schema；单独传入 `readings["rise"]` 会丢失字段元数据。
自定义单位还要把 `unit.to_arrow_metadata()` 返回的字节按 UTF-8 写入同一字段键，
以便保存单位定义。

也可以把 Pint 或 Astropy 量传给 `y`，或选取 Pint-Pandas 列。FITS、ECSV 和
VOTable 文件先用 Astropy 读取，再传入得到的 `Table` 或 `QTable`。例如，`mJy`
通量列可用 `.y_target_unit("W/m^2/Hz")` 显示。Astropy 表中的 `ct` 表示计数；
自行声明时请写 `count`，因为科学语法中的 `ct` 是质量单位克拉。支持的数据提供库版本见
`bindings/python/REFERENCE.md`。

### 配方中的 CSV 与 TSV 列

无表头文件的首列为时间、末列为水深时，可保留第一行数据，读入后再指定名称：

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

可用 `lichtung-plot check` 验证完整示例
`crates/lichtung-plot-cli/examples/headerless/depth.toml`。位置从零开始，`-1`
随当前文件宽度指向末列。表头重复时按位置选择；表头唯一时可用简写
`schema = { depth = "f64" }` 和 `null_values = { depth = ["NA"] }`。
记录数组可混用 `source = "0"`（原始表头名为 `0`）和 `source = { index = 0 }`，
前提是它们指向不同列。每项配置中同一物理列只能声明一次；字符串列表
`null_values = ["NA"]` 对所有列生效。

Rust 中把 `BindingSelector::index(-1)` 传给 `BindingSource::schema` 和
`field_null_values`，也可与 `BindingSelector::key("time")` 混用。Python 中
`recipe.set_binding_source("data", path, has_header=False, schema={0: "u16", -1: "f64"}, null_values={-1: ["NA"]})`
只接受 `str` 和 `int` 键，拒绝布尔值。用内存数据覆盖绑定时，文件读取选项、
文件单位和键映射均不生效。

### 样本、估计与给定几何

- `BarInput::samples` 默认显示单元均值，并计算确定性的 95% 百分位 bootstrap
  区间。`ErrorBar::confidence_interval().level(...)?` 可指定置信水平，并选择
  Student-t 或显式 `Bootstrap` 种子与重采样次数。
- `BarInput::estimates` 接收每个单元的一个估计值；使用
  `estimates_with_error_bars` 时，给定的 `Bounds` 必须包含该估计值。
- 独立区间使用 `BarInput::estimates_with_intervals(mean, lower, upper)`。
  例如 `[0, 1, 2, 3, 94]` 的均值为 20，中央 50% 区间为 `[1, 3]`。Python 写作
  `bar(category=["A"], estimate=[20.], interval=([1.], [3.]))`。图中同时保留
  两个位置和全部三个给定值；区间端点默认继承估计值单位，也可各自声明相容的单位。
- `HistogramInput` 和 `RaincloudInput` 在构造时选择样本或给定几何。
  `HistogramGeometry::bins(lower, upper, height, stat)` 保留给定箱高；可选的
  `.kde(...)` 和 `.rug(...)` 各自持有独立对齐的列，省略的组件不会补算。
  Raincloud 的摘要、密度和散点各自对齐；原始 category 与 hue 键匹配摘要组，
  摘要顺序决定显示顺序，散点透明度对应原始散点行。
- 样本直方图可以保留自己的分箱和 rug，同时通过
  `HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y })` 添加调用方
  计算的核密度曲线，坐标使用对齐的 `NumericValues` 列。`HistogramStat::Density`
  选择显示的统计量。
- 样本列以毫米计时，`HistogramBins::Width(10.)` 表示箱宽 10 mm。横轴改用
  厘米显示后，每箱宽 1 cm。把配方重绑到以厘米记录的新列时，箱宽仍为 1 cm，
  `data` 读回的新列也保留厘米单位。

绘图器可以计算明确约定的展示统计量，但不代为选择假设检验。请把调整后的 p 值作为
`Significance` 展示数据传入。下面的完整示例构造显式两两比较，本身不执行推断检验：

```rust
{{#include ../../../../crates/lichtung-plot/examples/03_inject_stats.rs:example}}
```

`Significance::between` 推断 `Pairwise` 放置方式；附着式注释使用另一种类型化放置。
各图族决定允许哪种放置。参见[图族选择](#families)与[文本与注释](#text)。
依赖数据的对齐、域与注释错误会尽可能在字体计算前报告。

### 显示给定的显著性比较

两两比较图族可以调整局部括注呈现，而不改变已给定结果、原始槽位、系列目标或来源绑定：

- `SignificanceLayout::inside()` 为默认值，保留自动数据范围扩展；
  `SignificanceLayout::outside()` 在值轴增长端外侧预留实测轨带，且绝不扩大固定
  数据窗。
- `order(SignificanceOrder::SpanAscending)` 先按实际投影跨度、再按原锚点顺序打包。
  `hide_ns(true)` 只隐藏显示为 `ns` 的结果，仍保留其声明与布局记录槽位。
- 可选有限非负 `step_px` 与 `tick_height_px` 局部覆盖面板主题。用
  `plot.significance_layout(layout)?` 应用策略，`get_significance_layout()` 读取，
  `significance_layout(None)?` 清除并恢复主题几何与原锚点顺序。面板无法容纳策略时，
  在预检阶段报错。

ndarray 与 Polars 适配器提供同一构造器和读回；它们的 `significance_pairwise` 与
`significance_pairwise_from_data` 返回的 `Significance<Pairwise>` 可直接交给
`.significance(...)`。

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

捕获的 `Layer` 快照也提供 `get_significance_layout()` 与 `get_significance()`。
在 `Output::layout_report()` 中，每个面板的 `LayoutNode::significance()` 按原标注
顺序返回 `SignificanceComparison` 记录，包含 `source_index()`、`placement()`、
`is_hidden()`、`level()`、`line()` 与 `tips()`；隐藏项保留原槽位和放置方式，
几何为 `None`。完整配方与 Style 配方都保存 `significance_layout`；套用 Style
配方只改变呈现策略，不替换已给定结果。

### 常量响应的 R²

当参与拟合的响应值全部相等时，总平方和为零，R² 没有定义。
`stats::regression::ols` 和 `ols_with_operation` 返回
`(intercept, slope, Option<f64>)`，此时 `FitDiagnostics::r_squared()` 也返回
`None`。拟合线和残差仍然可用。若预测变量为常量，斜率仍无定义，拟合会报错。

如果应用约定精确拟合的常量响应计 1 分，请在调用端显式采用该约定：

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
