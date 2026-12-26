<a id="families"></a>
## 选择图族

[English](../en/index.html#families)

每张图都属于一个确定的图族，各有自己的构造函数和选项。
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
列出已发布版本的签名。开发树的接口文档可在本地运行 `cargo doc -p lichtung-plot --no-deps`
生成。请根据已有数据和要表达的比较选择图族。各图族会拒绝不支持的选项。

下表列出全部 54 个图族及相应的示例和用法：

| 构造函数 | 用途与必需输入 | 示例与用法 |
| --- | --- | --- |
| `scatter` | 成对观测，坐标轴可用数值、时间或类别 | [酶反应](#first-plot) |
| `histogram` | 原始样本或调用者给定的箱高 | [校准残差](#calibration) |
| `density` | 平滑后的样本分布 | [分布诊断](#distribution-diagnostics) |
| `ecdf` | 经验累计分布，可带权重与尾部方向 | [分布诊断](#distribution-diagnostics) |
| `rugplot` | 在同一轴上按每条观测的位置绘制短线 | [Python](#py-rugplot) |
| `eventplot` | 按原始观测时刻在单轨或多轨（含异长与空轨）绘制事件刻痕的事件栅图 | [Python](#py-eventplot) |
| `dotplot` | 堆叠点图（`dotdensity`／`histodot` 样本分箱、给定箱计数）与同族等概率分位点图（`quantiles(k)`、`stack`/`weave`/`swarm`） | [每个点的含义](#dot-meaning) |
| `timeline` | 基于 `start`/`end` 或 `start`/`duration` 的水平时间区间图，支持单轨／分类多轨（`overlay`/`pack`）或成对逐段 `lane_lower`/`lane_height` 横道 | [Python](#py-timeline) |
| `ohlc` | 在真实连续或精确时刻上绘制开高低收蜡烛图（`candle`）或传统刻线图（`ticks`），支持自动局部正间隔或显式 `px`/`data`/`duration` 宽度 | [Python](#py-ohlc) |
| `qq` | 样本分位数与正态参照的比较 | [分布诊断](#distribution-diagnostics) |
| `point_interval` | 带区间边界的估计值 | [估计比较](#estimate-comparisons) |
| `errorbar` | 二维直角坐标误差棒图，支持水平、竖直或双轴 `ErrorArms`（对称／非对称偏移或显式端点）、单／双侧限界箭头与独立逐轴区间选择 | [Python](#py-errorbar) |
| `line` | 横轴可用数值、时间或类别的折线，可附带区间带 | [时间响应](#time-response) |
| `horizon` | 将有符号偏差折叠成色带，每组一条窄板 | [读地平线图](#horizon) |
| `area` | 序列与常量或逐行真实基线之间的填面区域（`linear`、`step_pre`、`step_post`、`step_mid`） | [填面区域](#py-filled-regions) |
| `ribbon` | 有序填面区间带（`lower <= upper`，无中心线），支持可选布尔 `where` 掩码与方向 | [填面区域](#py-filled-regions) |
| `fill_between` | 两条可交叉曲线之间的填面区域，支持全填、`above`、`below` 或 `where` 掩码 | [填面区域](#py-filled-regions) |
| `step` | 有序观测阶跃系列（`pre`、`post` 或 `mid`） | [阶跃与区间](#step-and-stairs) |
| `stairs` | `n + 1` 单调边界上的分段常量阶梯，可选基线与填充 | [阶跃与区间](#step-and-stairs) |
| `summary_line` | 重复观测的分组汇总折线，支持单级与多级样本区间 | [Python](#py-summary-line) |
| `trajectory` | 按显式分组保持分离的重复轨迹 | [有序过程](#ordered-processes) |
| `partial_dependence` | 给定的 ICE 个体曲线与外部或逐列计算的总体平均曲线 | [部分依赖](#partial-dependence) |
| `stackplot` | 共同或独立采样的 x 轴上各系列的贡献量 | [叠面积](#stackplot) |
| `line_path` | 按输入顺序连接的数值路径，可选沿路径法向的度量空间误差带 | [有序过程](#ordered-processes) |
| `stem` | 从真实基线指向各观测值的二维针状／棒棒糖图，可选圆头与竖／横方向 | [Python](#py-stem) |
| `strip` | 分类轴或原尺度轴上的单个原观测点带，默认 identity，支持稳定 jitter、组内 dodge 与竖／横方向 | [Python](#py-strip) |
| `interaction` | 分类条件上的剖面，以及分组估计和边界 | [有序过程](#ordered-processes) |
| `coefficient` | 具名加性对比或估计，可带可用性状态、详情和数值标签 | [估计比较](#estimate-comparisons) |
| `forest` | 相对参照值的估计与区间，可按 Log10 显示 | [效应与区间](#effect-intervals) |
| `dumbbell` | 用连接线配对的成对位置 | [估计比较](#estimate-comparisons) |
| `confusion_matrix` | 真实与预测类别配对，或带标签的方阵 | [分类误差](#confusion-matrix) |
| `heatmap` | 用连续数值着色的分类行列网格 | [响应热图](#expression-heatmap) |
| `calendar_heatmap` | 基于公历日期或时刻与数值的年度周历热图，支持逐日聚合、阶梯月界、周首切换与跨年共享色尺 | [Python](#py-calendar-heatmap) |
| `bar` | 以纵柱表示样本汇总、给定估计值、计数或权重之和 | [估计比较](#estimate-comparisons) |
| `horizontal_bar` | 以横柱表示样本汇总、给定估计值、计数或权重之和 | [估计比较](#estimate-comparisons) |
| `stacked_bar` | 按类别与系列纵向堆叠原值或份额 | [组成剖面](#composition-profiles) |
| `stacked_horizontal_bar` | 按类别与系列横向堆叠原值或份额 | [组成剖面](#composition-profiles) |
| `boxplot` | 根据样本或供值摘要绘制四分位箱体与须端 | [分布诊断](#distribution-diagnostics) |
| `boxenplot` | 根据样本或供值分位层绘制嵌套分位区间 | [深分位箱图](#nested-quantiles) |
| `violin` | 分组的镜像、单侧或 split 样本／供值曲线小提琴及真实内标 | [分布诊断](#distribution-diagnostics) |
| `ridgeline` | 以水平测量 x、沿垂直类别基线叠排的样本或供值 `DensityProfiles` 山脊密度图，支持 `overlap`、`area`/`width`/`count` 归一与 `profile_scope`/`grid_scope` | [Python](#py-ridgeline) |
| `raincloud` | 带密度、摘要和散点的分组样本，或完整给定的几何 | [不止于均值](#distributions) |
| `data_ellipse` | 加权 t 或正态椭圆、数据定距圆 | [数据椭圆](#data-ellipse) |
| `covariance_ellipse` | 配对样本或给定协方差的散布椭圆 | [协方差](#covariance-ellipse) |
| `regression` | 数值关系与展示用拟合回归线 | [校准](#calibration) |
| `marginal` | 两个数值变量的联合视图与边际分布 | [联合测量](#joint-measurements) |
| `matrix` | 具名数值变量的散点矩阵，不是任意单元矩阵 | [多变量实验](#multivariate-assay) |
| `beeswarm` | 分类行上打包排列的散点，可用固定颜色或数值变量着色 | [组成剖面](#composition-profiles) |
| `indicator` | 单个读数、绝对或相对差量，或直接给定的差量 | [单指标](#indicator) |
| `waffle` | 精确计数或对质量配额取整 | [整数格](#waffle) |
| `waterfall` | 从显式起始总量开始累积的有序正负增量，或按系列分阶段的 `relative`/`absolute`/`total` 瀑布 | [有序过程](#ordered-processes) |
| `euler` | 按互斥区域的量拟合面积、测量给定边界，或绘制 Venn 示意图 | [集合图](#set-diagrams) |
| `upset` | 基于布尔指标矩阵／选列、精确整数计数或带单位质量的集合交集 UpSet 图，包含交集柱、边际集合柱、点阵连接线与对齐属性子板 | [Python](#py-upset) |
| `stage_funnel` | 按原顺序与原量展示阶段留存／体量的宽度（`width`）或真实二维面积（`area`）漏斗，支持离散系列堆叠、相邻连接与按系列分母的数值／百分比标签 | [阶段漏斗](#stage-encoding) |

如果已有点、线段、矩形、路径或多边形面，可用
[`geometry` 在绘图板上绘制](#supplied-geometry)。

每个图族都规定了必需的数据通道；可选的 hue、group 或 color 设置不能替代它们。
例如，堆叠柱形图需要类别和组成／系列标签，蜂群图则需要分类行和数值位置。给定箱高
或雨云摘要等几何时，绘图器直接展示这些值，不会重新分析来生成它们。

#### 沿路径的法向误差带

数据驱动的 `line_path` 支持 `.normal_band(error, metric)` 与可选显式法向
`.normals(N)`（`[n, 2]`），在显示目标单位换算、反轴与非线性轴投影之前，于原始坐标的
声明度量中沿路径法向生成对称误差带。默认 `NormalMetric::isotropic()` 在无量纲坐标或
可通约物理差量单位中计算（例如 `m` 与 `cm`，或 `°C`/`°F` 配 `Δ°C`/`Δ°F` 误差）；
`NormalMetric::scaled(x, y)` 显式声明每单位法向距离对应的双正有限坐标尺度。切向在各连续
段首末取单侧差分、内点取中心差分，并在缺口与分组边界干净断开，不跨缺口连接。显式法向
直接在声明度量中归一化，可跨过重合顶点。距离缺失时，`break` 同时断开线与带，
`connect` 则连接两侧保留的观测。两条边沿用路径连接模板，默认直接连接投影后的端点。
拾取带段时可查到两端明供的法向分量。

<a id="indicator"></a>
#### 单指标

Python 用 `indicator(value=120, reference=100, delta="relative")`，Rust 用
`Plot::indicator(120).delta(100, Delta::Relative)`。相对差为 0.2，默认显示
20%。改用 `"absolute"` 得到带符号的差 20。未选差量时只显示读数；选了差量
而省略参照时，使用本次读数作参照，之前的渲染不会影响结果。参照为零时
仍显示读数，并说明相对差不可得。

以米为单位比较两个读数，可用 `indicator(value=1.2, unit="m", reference=100,
reference_unit="cm", delta="absolute")`。温度点相减得到温差；计算相对差时
需要有物理零点的比例标度。若只知道减少了三米，用
`indicator(delta_value=-3, delta_kind="absolute", unit="m")`，或
`Plot::indicator_delta(-3, Delta::Absolute).unit("m")?`。

从表中明选最后一个有效读数，用 `indicator(data, value="reading",
reduction="last_valid")`。要显示估计值，可选 `"mean"`、`"median"`、
`"sum"` 或分位概率。通过 `stat_result().value_members` 追溯参与计算的原槽。
原值和差量分别用 `number_format` 和 `delta_format` 设置格式，可独立编辑
`INDICATOR_NUMBER` 和 `INDICATOR_DELTA` 图元。用
`lichtung-plot template indicator --input-mode records` 生成 CSV 配方模板，
再填写文件路径并选择读数列。

<a id="waffle"></a>
#### 华夫图：读懂整数格中的组成比例

三份样品质量相同。把十格分给它们，每份先得三格，还剩一格。
余量相同，按输入顺序分给第一份。

```python
import lichtung_plot as lp

labels = ["A", "B", "C"]
p = lp.waffle(category=labels, mass=[1., 1., 1.], rows=2, columns=5)
r = p.stat_result()
assert list(r.blocks) == [4, 3, 3]
assert list(r.proportions) == [1 / 3] * 3
```

报告 A 的质量份额时仍写三分之一。它的配额为 10/3 格，取整误差为 +2/3 格。
`r.cells` 记录本次分配的位置。`order="column_major"` 按列填充，
`start="bottom_right"` 从右下角开始，`gap=0.1` 表示间隙占格距的一成。
这些设置都不改变份额。

要固定每格代表的量，可用 `mass=[1., 3., 5.], unit_value=2., rows=2`。
默认先对总配额 4.5 取整，恰逢一半时取偶数，得到四格。再按最大余数法
分配，结果为 `[1, 1, 2]`。`rounding="nearest"` 对各类独立取整，得到
`[0, 2, 2]`。`floor` 和 `ceil` 也逐类计算。质量总和须为正，使用同一
可加单位。重复类别请先汇总。

精确计数可用 `lp.waffle(category=labels, count=[2, 0, 3], rows=2)`。
两行三列中占用五格。用类别和从零开始的类内重复号编辑单格，改变填充顺序
后仍可选中它。按质量分配时可编辑整类。若需逐格编辑某次分配，保留原结果，
用原类别顺序和 `count=list(r.blocks)` 新建计数图。

Rust 写法为 `Plot::waffle(WaffleInput::mass(categories, mass)).grid(2, 5)?`
或 `Plot::waffle(WaffleInput::counts(categories, counts)).rows(2)?`。
选列可用 `nd::Waffle::mass_from_data(a.view(), 0, 1)?` 或
`pl::Waffle::counts_from_data(&df, "category", "count")?`。
读取 CSV 时，先用 `lichtung-plot template waffle --input-mode mass` 生成模板，
填写绑定路径以及 `category` 和 `mass` 的列名，发布前运行
`lichtung-plot check chart.toml`。

<a id="dot-meaning"></a>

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

<a id="stage-encoding"></a>

#### 阶段漏斗（`stage_funnel`）

使用 `Plot::stage_funnel(stage, value)`（或 Python
`stage_funnel(data=None, *, stage=..., value=..., series=..., encoding="width")`、
`nd::StageFunnel::new`、`pl::StageFunnel::from_data`）按原阶段顺序与非负原量绘制
阶段漏斗，支持宽度成比（`StageFunnelEncoding::Width`，默认）或真实二维截台多边形
面积成比（`StageFunnelEncoding::Area`）。允许零值与回升，不按显示文本合并不同原键，
也不虚构缺项；按需启用 `.connectors(true)`、`.show_values(true)` 与按同系列
`Initial`/`Previous`/`Total` 计算的 `.percent_labels(...)`（前段为 0 或首段时
`Previous` 缺值）。Python 的 `stat_result()` 返回包含比例和几何的 `StageFunnelResult`。
漏斗的测量轴须连续且为线性尺度。非线性尺度或断口会改变宽度或面积比例，绘制时会报错。
要查看渲染时使用的结果，可读 `render_with_results().results` 中对应条目的 `value`。

```rust
use lichtung_plot::{
    plots::{StageFunnelDenominator as D, StageFunnelEncoding},
    CategoryValues, NumericValues, Plot,
};

let plot = Plot::stage_funnel(
    CategoryValues::new("stage", ["Visit", "Signup", "Paid"])?,
    NumericValues::new("users", [100.0, 60.0, 30.0]),
)
.encoding(StageFunnelEncoding::Area)
.connectors(true)
.show_values(true)
.percent_labels([D::Initial, D::Previous, D::Total]);
```

```python
import lichtung_plot as lp

plot = lp.stage_funnel(
    stage=["Visit", "Signup", "Paid"],
    value=[100.0, 60.0, 30.0],
    encoding="area",
    connectors=True,
    show_values=True,
    percent_labels=["initial", "previous", "total"],
)
```

### 混用图族与排列子图

`Plot::erase()` 把精确图族转换为 `Plot<kind::Any>`，便于与其他图族放在一起。
它保留公共配置、预检和发布能力，但之后不能再用图族专属的设置方法，因此应先配置好
精确图，再擦除或放入 Canvas。`Matrix` 和 `Marginal` 嵌套在 Canvas 中，或作为
整图加入 `facet_series` 时，会保留各自的内部区域；`facet_map` 可按分组行构造
复合图。参见[分面与 Canvas](#composition)。

[Python 接口](#python)同样以精确类提供这 54 个图族及各自的选项。可按科学问题浏览
[图库](#gallery)，找到完整图形和源码。

<a id="horizon"></a>
### 读地平线图

两个站点在同一时刻分别达到峰值和谷值。取共同基线 10、带宽 2，在上下对齐的窄板中比较偏差。

```python
import lichtung_plot as lp

p = lp.horizon(
    x=[0, 1, 2, 0, 1, 2],
    value=[10, 15, 10, 10, 5, 10],
    group=["A", "A", "A", "B", "B", "B"],
    baseline=10, bands=3, band_width=2, negative="below",
)
r = p.stat_result()
assert r.observations[1].thickness == (2.0, 2.0, 1.0)
assert r.observations[4].deviation == -5.0
```

时刻 1，按颜色深浅可读出两站都填满了两层。用完整层数乘以带宽，再加上第三层的高度，
得到偏差幅度 `2 × 2 + 1 = 5`。
颜色和方向表示正负。`negative="below"` 将负偏差画在零线下方，默认的 `"mirror"` 将正负两侧都向上折叠。
参考值随时间变化时，`baseline` 可传入与原始行对齐的一列。

省略 `band_width` 时，所有组共用的带宽等于全体最大绝对偏差除以 `bands`（默认 4）。
缩放视窗保持带宽不变。响应缺失会断开色带。指定带宽后，超出覆盖范围会报错；
设置 `saturate=True` 可用折角标出超限点，并通过 `stat_result()` 读取完整偏差。

<a id="partial-dependence"></a>
### 比较个体响应与总体平均曲线

假设在三个温度下分别预测了两个人的响应。个体条件期望（ICE）矩阵的每一行
记录同一个人在各温度下的预测值，三列的均值依次为 2、3、4。另一项研究给出
的总体部分依赖曲线为 10、11、12。将它传给 `average`，即可与这两个人比较：

```python
import lichtung_plot as lp

p = lp.partial_dependence(
    grid=[0, 1, 2], individual=[[1, 2, 3], [3, 4, 5]],
    individual_ids=["B", "A"], average=[10, 11, 12],
    rug_values=[0.2, 0.4, 0.5, 1.7], average_name="Study population",
).line_alpha(fixed=0.35)
r = p.centered(True).stat_result()
assert list(r.average) == [10, 11, 12]
assert list(r.display_average) == [0, 1, 2]
assert r.counts is None
```

三条曲线此时重合，因为各自相对于首个预测值都增加了两个单位。用
`centered(False)` 查看原始水平。`reference` 从 0 开始计数，缩放窗口后仍指向
原网格上的位置。若响应以摄氏度计量，居中后设置 `y_target_unit("Δ°F")`，
升高 1 °C 就显示为 1.8 Δ°F。

省略 `average`，即可从给定的 ICE 逐列计算平均值。结果的 `counts`、
`weight_sums` 和 `members` 分别记录每列的有效人数、权重总量与成员行号。
选择 `missing="omit_null"` 后，各列的成员可能不同；权重总量为零的列留下断口。
用 `rug_quantiles([0.1, 0.5, 0.9])` 可将逐个特征观测的刻线换成该样本的分位刻线。

Rust 可将二维 `NdArray` 传给
`Plot::partial_dependence(DependenceInput::individual(grid, ice, ids)?)`；
只有总体曲线时用 `DependenceInput::average(grid, pdp)?`。Python 可按网格顺序用
`individual=lp.cols["cold", "mild", "warm"]` 选列，以 `individual_ids="id"` 指定
个体键。用 `grid_data`、`average_data` 和 `rug_data` 从其他表取对应字段。
运行 `lichtung-plot template partial_dependence --input-mode individual` 生成 TOML 模板。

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

<a id="covariance-ellipse"></a>
### 读懂协方差椭圆

`covariance_ellipse(x=[1, 2, 3], y=[2, 1, 3], n_std=2)` 使用完整配对，样本分母为 n−1。
用 `group` 分组，或用 `weights` 指定可靠性权重。可从
`render_with_results().results` 逐组读取中心、协方差和半轴。两倍标准差描述散布，
不能据此推断均值置信域。

已有矩阵时用 `covariance_ellipse(center=[0, 0], covariance=[[4, 0], [0, 1]], n_std=2)`，
半轴为 4 和 2。奇异矩阵可退化为线段或点。

协方差椭圆和数据椭圆均在原始单位下拟合。显示单位可作仿射换算。若要从周期
数据拟合频率分布，先将各观测换成频率。对数坐标轴只改变拟合轮廓的投影。

<a id="data-ellipse"></a>
### 选择数据椭圆的尺度

`data_ellipse(table, x="x", y="y", weights="w", method="t", level=.75)`
迭代降低远点的权重。默认 ν=5、容差 0.01、上限 25 次；可用
`tolerance=1e-10` 和 `max_iterations=500` 收紧精度。
`method="norm"` 使用可靠性加权样本协方差。两种方法都用自由度
(2, n−1) 的 F 分位定标。零权有效行计入 n，但不贡献权重。每组至少要有四个完整配对，
正权数据须张成二维。

指定 `method="euclid", radius=3` 可绘制定距圆，还可给出 `center=[0, 0]`。
有单位时半径默认采用横坐标差量单位，也可指定与两轴相容的 `radius_unit="cm"`。
宽画布可使轮廓看起来拉长，数据距离保持不变。

<a id="supplied-geometry"></a>
### 绘制已有的二维几何

[English](../en/index.html#supplied-geometry)

两段测线之间有一段未测区域。为每段测线单独建立一个 `Path2D`，第一段的终点和
第二段的起点就不会相连。再把测站作为另一层加入，方便分别编辑。

```python
import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.elements import ElementRole, Geometry2D, Path2D

west = Path2D([(0., 1.), (1., 2.)])
east = Path2D([(3., 1.), (5., 2.)])
p = lp.geometry(Geometry2D.paths([west, east]))
p.add(Geometry2D.points([0., 5.], [1., 2.]))
tracks = p.element_ref(parent=p.element_ref(0), role=ElementRole.PATH)
original = p.read_element(tracks).values(DataRole.GEOMETRY).value
assert isinstance(original, Geometry2D)
assert original.get_paths() == [west, east]
p.edit_elements(tracks.row_slot(1), line_width=2.0)
p.render()
```

Rust 中，`Plot::geometry(shapes)?` 返回带两条可见坐标轴的 `Plot<kind::Drawing>`。
第一层位于 `LayerSlot::Added(0)`，画布没有主观测层。用 `add` 追加几何对象，
或用 `overlay` 叠加一幅完整绘图中的图层。

```rust
use lichtung_plot::{elements::Geometry2D, NumericValues, Plot, Result};

fn survey() -> Result<()> {
    let shapes = Geometry2D::segments(
        NumericValues::new("east_start", [0., 3.]),
        NumericValues::new("north_start", [1., 1.]),
        NumericValues::new("east_end", [1., 5.]),
        NumericValues::new("north_end", [2., 2.]),
    )?;
    Plot::geometry(shapes)?.render()?;
    Ok(())
}
```

- `points(x, y)` 接收坐标对，`segments(x0, y0, x1, y1)` 接收两个端点，
  `rects(x0, x1, y0, y1)` 接收四条边的绝对坐标。每列保留自己的单位，例如
  横轴的距离和纵轴的时间可以分别设置显示单位。Python 可用
  `Geometry2D.points("east", "north", data=table)` 选列。在 ndarray 和
  Polars 适配器中使用 `Geometry::points_from_data`，分别传列索引和列名。
- `paths` 保留移动、曲线、有向圆弧和闭合命令。开放路径默认描边，闭合路径
  默认填充。`polygons(mp)` 按输入顺序逐面绘制 `MultiPolygon`。每个 `Polygon`
  分别声明外环和孔，集合的填充规则逐面生效。需要一个复合区域时，使用
  `Geometry2D.multi_polygon(mp)`。
- `lp.Layer.geometry(shapes, source_rows=[91, 12])` 为两条记录指定原始 ID。
  隐藏第一条后，`row_id(12)` 仍指向第二条。孔和曲线命令都不占用额外的行。
  `DataClip.path` 接收单个区域；列式几何或多条独立路径无法转换为一条裁剪路径。

从 CSV 绘制矩形时，先运行
`lichtung-plot template geometry --input-mode rects -o boxes.toml`，
在 `[bindings.data]` 下设置 `path = "data.csv"`，提供 `x0,x1,y0,y1` 四列。
依次运行 `lichtung-plot check boxes.toml` 和
`lichtung-plot run boxes.toml --action image -o boxes.svg`。`points` 和
`segments` 模板也支持选列；`paths` 和 `polygons` 模板直接提供可编辑的内联坐标。
