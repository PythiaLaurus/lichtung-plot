<a id="families"></a>
## 选择图族

[English](../en/index.html#families)

每张图都属于一个确定的图族，各有自己的构造函数和选项。
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
列出可用签名；不适用于某个图族的选项会被拒绝，而不会悄悄忽略。选图族时，先看手里
的数据和要表达的比较，而不只看图元外形。

下表列出全部 42 个图族及相应的示例和用法：

| 构造函数 | 用途与必需输入 | 图形及源码讲解 |
| --- | --- | --- |
| `scatter` | 在 x、y 上成对出现的数值观测 | [酶反应](#first-plot) |
| `histogram` | 原始样本或调用者给定的箱高 | [校准残差](#calibration) |
| `density` | 平滑后的样本分布 | [分布诊断](#distribution-diagnostics) |
| `ecdf` | 经验累计分布，可带权重与尾部方向 | [分布诊断](#distribution-diagnostics) |
| `rugplot` | 在同一轴上按每条观测的位置绘制短线 | [边缘短线](#python) |
| `eventplot` | 按原始观测时刻在单轨或多轨（含异长与空轨）绘制事件刻痕的事件栅图 | [时间响应](#time-response) |
| `dotplot` | 堆叠点图（`dotdensity`／`histodot` 样本分箱、给定箱计数）与同族等概率分位点图（`quantiles(k)`、`stack`/`weave`/`swarm`） | [分布诊断](#distribution-diagnostics) |
| `timeline` | 基于 `start`/`end` 或 `start`/`duration` 的水平时间区间图，支持单轨／分类多轨（`overlay`/`pack`）或成对逐段 `lane_lower`/`lane_height` 横道 | [时间响应](#time-response) |
| `qq` | 样本分位数与正态参照的比较 | [分布诊断](#distribution-diagnostics) |
| `point_interval` | 带区间边界的估计值 | [估计比较](#estimate-comparisons) |
| `errorbar` | 二维直角坐标误差棒图，支持水平、竖直或双轴 `ErrorArms`（对称／非对称偏移或显式端点）、单／双侧限界箭头与独立逐轴区间选择 | [Python](#python) |
| `line` | 普通数值折线系列，可附带区间带 | [时间响应](#time-response) |
| `area` | 序列与常量或逐行真实基线之间的填面区域（`linear`、`step_pre`、`step_post`、`step_mid`） | [Python](#python) |
| `ribbon` | 有序填面区间带（`lower <= upper`，无中心线），支持可选布尔 `where` 掩码与方向 | [Python](#python) |
| `fill_between` | 两条可交叉曲线之间的填面区域，支持全填、`above`、`below` 或 `where` 掩码 | [Python](#python) |
| `step` | 有序观测阶跃系列（`pre`、`post` 或 `mid`） | [时间响应](#time-response) |
| `stairs` | `n + 1` 单调边界上的分段常量阶梯，可选基线与填充 | [时间响应](#time-response) |
| `summary_line` | 重复观测的分组汇总折线，支持单级与多级样本区间 | [Python](#python) |
| `trajectory` | 按显式分组保持分离的重复轨迹 | [有序过程](#ordered-processes) |
| `stackplot` | 共同或独立采样的 x 轴上各系列的贡献量 | [叠面积](#stackplot) |
| `line_path` | 按输入顺序连接的数值路径 | [有序过程](#ordered-processes) |
| `stem` | 从真实基线指向各观测值的二维针状／棒棒糖图，可选圆头与竖／横方向 | [有序过程](#ordered-processes) |
| `strip` | 分类轴或原尺度轴上的单个原观测点带，默认 identity，支持稳定 jitter、组内 dodge 与竖／横方向 | [分布诊断](#distribution-diagnostics) |
| `interaction` | 分类条件上的剖面，以及分组估计和边界 | [有序过程](#ordered-processes) |
| `coefficient` | 具名加性对比或估计，可带可用性状态、详情和数值标签 | [估计比较](#estimate-comparisons) |
| `forest` | 相对参照值的估计与区间，可按 Log10 显示 | [效应与区间](#effect-intervals) |
| `dumbbell` | 用连接线配对的成对位置 | [估计比较](#estimate-comparisons) |
| `heatmap` | 用连续数值着色的分类行列网格 | [响应热图](#expression-heatmap) |
| `bar` | 竖向样本或给定估计 | [估计比较](#estimate-comparisons) |
| `horizontal_bar` | 横向样本或给定估计 | [估计比较](#estimate-comparisons) |
| `stacked_bar` | 带显式类别与系列／组成标签的竖向堆叠 | [组成剖面](#composition-profiles) |
| `stacked_horizontal_bar` | 带显式类别与系列／组成标签的横向堆叠 | [组成剖面](#composition-profiles) |
| `boxplot` | 根据样本或供值摘要绘制四分位箱体与须端 | [分布诊断](#distribution-diagnostics) |
| `boxenplot` | 根据样本或供值分位层绘制嵌套分位区间 | [深分位箱图](#data) |
| `violin` | 分组的镜像、单侧或 split 样本／供值曲线小提琴及真实内标 | [分布诊断](#distribution-diagnostics) |
| `ridgeline` | 以水平测量 x、沿垂直类别基线叠排的样本或供值 `DensityProfiles` 山脊密度图，支持 `overlap`、`area`/`width`/`count` 归一与 `profile_scope`/`grid_scope` | [分布诊断](#distribution-diagnostics) |
| `raincloud` | 带密度、摘要和散点的分组样本，或完整给定的几何 | [不止于均值](#distributions) |
| `regression` | 数值关系与展示用拟合回归线 | [校准](#calibration) |
| `marginal` | 两个数值变量的联合视图与边际分布 | [联合测量](#joint-measurements) |
| `matrix` | 具名数值变量的散点矩阵，不是任意单元矩阵 | [多变量实验](#multivariate-assay) |
| `beeswarm` | 分类行上打包排列的散点，可用固定颜色或数值变量着色 | [组成剖面](#composition-profiles) |
| `waterfall` | 从显式起始总量开始累积的有序正负增量，或按系列分阶段的 `relative`/`absolute`/`total` 瀑布 | [有序过程](#ordered-processes) |

每个图族都规定了必需的数据通道；可选的 hue、group 或 color 设置不能替代它们。
例如，堆叠柱形图需要类别和组成／系列标签，蜂群图则需要分类行和数值位置。给定箱高
或雨云摘要等几何时，绘图器直接展示这些值，不会重新分析来生成它们。

#### 点堆图中每个点的含义

`Plot::dotplot(values).binning(DotplotBinning::dotdensity_width(1.0)?)`
从每箱首个值开始，遇到比它大 1 或更多的值时开新箱。`0.2、0.9、1.1` 三条观测
因此都堆在极值中点 `0.65`。改用 `DotplotBinning::histodot_edges([0.0, 1.0, 2.0])?`，
同样的观测在第一箱有两点，第二箱有一点。已有箱计数时可用
`Plot::dotplot_bin_edges(edges, counts)`。若计数表有 `n` 行，`n + 1` 个边界
需要独立的数据源。

要让各组点数一致，可用 `Plot::dotplot(values).quantiles(4)?`，在第 12.5、37.5、
62.5、87.5 百分位各画一点。每点代表四分之一的概率质量。
通过 `render_with_results()` 的 `ScientificResult::QuantileDots` 可同时读取概率和分位值。

#### 分系列阶段瀑布

当各阶段同时包含相对增量（`relative`）、重设余额的绝对量（`absolute`）与不回加的
小计（`total`）时，可使用 `Plot::waterfall_stages(category, value, measures)`
（或 Python `waterfall(category=..., value=..., measure=..., series=..., base=...)`、
`nd::Waterfall::stages(c, v, m)`、`pl::Waterfall::stages_from_data(&df, "stage", "v", "measure")`），
并按需绑定 `.series(...)` 独立系列、标量 `.base(...)` 或逐行真实基线 `.base_values(...)`：

```rust
use lichtung_plot::{plots::WaterfallMeasure as M, CategoryValues, NumericValues, Plot};

let plot = Plot::waterfall_stages(
    CategoryValues::new("stage", ["Start", "Sub", "Reset", "Adjust", "Final"])?,
    NumericValues::nullable("v", [Some(3.0), None, Some(10.0), Some(-2.0), None]),
    vec![M::Relative, M::Total, M::Absolute, M::Relative, M::Total],
)
.base(5.0)
.connectors(true)
.terminal_total(false);
```

```python
import lichtung_plot as lp

plot = lp.waterfall(
    category=["Start", "Sub", "Reset", "Adjust", "Final"],
    value=[3.0, None, 10.0, -2.0, None],
    measure=["relative", "total", "absolute", "relative", "total"],
    base=5.0,
).connectors(True).terminal_total(False)
```

### 混用图族与排列子图

`Plot::erase()` 把精确图族转换为 `Plot<kind::Any>`，便于与其他图族放在一起。
它保留公共配置、预检和发布能力，但之后不能再用图族专属的设置方法，因此应先配置好
精确图，再擦除或放入 Canvas。`Matrix` 和 `Marginal` 嵌套在 Canvas 中，或作为
整图加入 `facet_series` 时，会保留各自的内部区域；`facet_map` 可按分组行构造
复合图。参见[分面与 Canvas](#composition)。

[Python 接口](#python)同样以精确类提供这 42 个图族及各自的选项。可按科学问题浏览
[图库](#gallery)，找到完整图形和源码。

<a id="stackplot"></a>
### 在不同采样位置叠面积

两台仪器隔日交替报告速率。要保留两份记录各自的完整时间范围，可分别传入系列，
选择 `union_support`：

```python
import lichtung_plot as lp

p = lp.stackplot(
    series=[("A", [1, 3, 5], [2, 5, 1]), ("B", [2, 4, 6], [3, 6, 7])],
    alignment="union_support",
)
run = p.render_with_results()
result = run.results[0].value
```

第 5 天 B 的厚度为 6.5。随着 A 结束，B 的底从 1 跳到 0。
`result.spans` 的最后两段保留了两侧的值。显式缺值会断开支撑；
同一 x 上的多条记录按输入次序表达跳跃。`interpolate` 只保留所有系列的共同连续
支撑。默认的 `exact` 只连接相邻采样列，缺格留空。

单张表可用 `lp.stackplot(d, x="day", value="rate", series="arm")`。
用 `.group(segment_ids)` 为每条观测指定段键，各系列在段内按 x 排序。
同一系列的两段不能覆盖同一开区间。
已有共同网格时，传入 `x`、`series_keys` 和每行一个系列的 `thickness`。
Rust 提供 `Plot::stackplot`、`Plot::stackplot_series` 和 `Plot::stackplot_matrix`。
ndarray 与 Polars 适配器提供 `Stackplot::new`、`from_data`、`series`、
`series_from_data` 和 `matrix`。

默认零基线分别累加正负贡献。`normalization="sign"` 把各非空侧的绝对总量
分别归一到 1；`"total"` 要求各值非负且总和为正。非负数据还可选
`baseline="sym"`、`"wiggle"` 或 `"weighted_wiggle"`。

即使显示百分比，原始贡献也必须能够相加。温度变化量可用 `Δ°C` 或 `Δ°F`，
温度读数（如 20 °C）不能直接堆叠。温标角色未知时，须按原刻度明确声明为差量。
独立功率若以 dBm 记录，先换算成 mW 再传入；显示未归一的厚度时也要用线性功率单位。

两种归一方式都可用 `.y_unit("kg").y_target_unit("%")` 声明输入为千克，
按百分比显示份额。贡献量为 1 kg 和 3 kg 时，两层厚度为 25 和 75，
结果中的 `value` 仍以千克计。插值和过零点按原 x 坐标计算，
把波长换算成频率后，结果仍按原波长顺序保留两端。

<a id="bar-counts"></a>
### 普通柱与横置柱的显式计数与加权质量

`Bar` 与 `HorizontalBar` 支持显式计数输入（Rust `BarInput::counts()`，Python
`count=True`），按类别（及可选的系列与分面单元）直接统计真实行数，而不构造全 1
伪样本；附带 `.weights(...)`（或 `weights=...`）时按单元累加非负可加权重质量，
保持原物理单位与目标单位换算，并在统计结果中同时保留精确行数（`SummaryField::N`）
与原始观测溯源。

```rust
use lichtung_plot::{
    plots::BarInput,
    CategoryValues, NumericValues, Plot,
};

let counts = Plot::bar(
    CategoryValues::new("group", ["A", "A", "B"])?,
    BarInput::counts().weights(
        NumericValues::new("mass", [250.0, 500.0, 125.0]).unit("g")?,
    ),
)
.y_target_unit("kg")?;
```

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues

p = lp.bar(
    category=["A", "A", "B"],
    count=True,
    weights=NumericValues.measured([250.0, 500.0, 125.0], "g"),
).y_target_unit("kg")
```

<a id="stacked-bar-shares"></a>
### 堆叠柱内的占比

同一类别中，同一系列的各行相加得到一段柱。用 `.normalization("total")`
显示各段占本类别总量的比例，要求各段之和分别非负、类别总量为正。
表示增减时可选 `"sign"`，正值各段合计为 1，负值各段合计为 −1。
默认的 `"none"` 保留原单位下的各段总量。每个分面独立计算比例。

下例第一段合计 3 kg，占全柱的 75%。横向堆叠时改用 `x_target_unit("%")`。
Rust 的两种方向都可用 `.normalization(StackNorm::Total)` 或传入
`StackNorm::Sign`；`StackNorm` 位于 `lichtung_plot::plots`。

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues

p = lp.stacked_bar(
    category=["A", "A", "A"],
    series=["solid", "solid", "liquid"],
    value=NumericValues.measured([1.0, 2.0, 1.0], "kg"),
).normalization("total").y_target_unit("%")
```

<a id="bar-labels"></a>
### 普通柱、横置柱与堆叠柱的柱标签

`Bar`、`HorizontalBar`、`StackedBar` 与 `StackedHorizontalBar` 均支持通过
`.bar_labels(...)` 附着真实的 `DataLabel` 图元。显示值与锚点相互独立，均按准备后的
真实柱段计算：例如底为 `10`、段高为 `3`、端点为 `13`、误差外端为 `15` 的柱，
`value="segment"` 显示 `3`，`value="endpoint"` 显示 `13`，而 `anchor` 可独立选择
`center`（`11.5`）、`edge`（`13`）或 `error_end`（`15`）。省略参数时默认使用
`endpoint` + `edge`。

当所选柱实体没有绘制误差棒时（例如堆叠柱段、未给误差界的估计柱或已隐藏区间），
`anchor="error_end"` 自动回落到 `edge`。负向柱与反转值轴均保持正确的科学标值与
外侧放置方向；显式轴窗裁切只裁切视窗外的锚点而绝不篡改显示值，自动值轴则会扩展
范围以保护默认边缘留白。数值柱标签复用 `.bar_label_format(...)`（即
`NumericTarget::BAR_LABEL`／`"bar_label"`），目标单位换算时端点走点换算、`segment`
走差量换算而不叠加仿射偏移。

自定义文字（`BarLabels::text`／`text=...`）与逐实体 CSS 像素间距
（`padding_values`／`padding=...`）按真实柱实体槽位或 `(facet..., position[, series])`
原键表（`CellValues`）对齐，不要求提供聚合前的原始观测行数。

```rust
use lichtung_plot::{
    plots::{BarInput, BarLabelAnchor, BarLabels, Baseline},
    CategoryValues, NumericFormat, NumericValues, Plot,
};

let plot = Plot::bar(
    CategoryValues::new("group", ["A", "B"])?,
    BarInput::heights_with_offsets(
        NumericValues::new("delta", [3.0, -2.0]),
        NumericValues::new("lo", [1.0, 1.5]),
        NumericValues::new("hi", [2.0, 1.0]),
    ),
)
.baseline(Baseline::constant(10.0))
.bar_labels(BarLabels::segment().anchor(BarLabelAnchor::ErrorEnd))
.bar_label_format(NumericFormat::from_specifier("+.1f")?);
```

```python
import lichtung_plot as lp

p = (
    lp.bar(category=["A", "B"], height=[3.0, -2.0], minus=[1.0, 1.5], plus=[2.0, 1.0])
    .baseline(10.0)
    .bar_labels(value="segment", anchor="error_end", padding=5.0)
    .bar_label_format("+.1f")
)
```
