<a id="axes"></a>
## 坐标轴与数值呈现

[English](../en/index.html#axes)

坐标轴涉及三项彼此独立的决定：科学坐标范围与单位、刻度位置（`TickGeneration`）和
数字格式（`NumericFormat`）。设置单位或范围不会选择格式，添加后缀也不会改变数据。
本节先给出完整数值案例，再说明测量单位、刻度定位和日期格式。

<a id="numeric-policies"></a>
### 代码讲解：一张图中的六种数字格式

![同一画布中的六种数字格式](gallery/numeric-policies/numeric_formats.svg)

先设置百分比、可变小数位数和科学计数法。百分比格式会把显示的数值乘以 100，
数据点的位置保持不变：

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-formatters}}
```

左上角散点图的刻度位置由程序自动选择。回调先把数值写成百分比，再给第一个
纵轴标签加上 `start:`。例如，原始读数 0.125 对应 12.5%：

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-axis}}
```

对照热图中的数字和色标：格内保留小数，色标显示百分比。其余面板分别展示
如何标出相近的估计值、以英镑显示瀑布图合计、在森林图上标出十的幂，以及
为多组数值共用缩放因子。

左下图指定了 `Scientific` 和三位有效数字，`1.00e0` 表示 1.00 × 10⁰。
若想显示 `1.00`，可选 `Decimal` 并保留两位小数。右下图演示两种写法：
横轴在每个刻度后重复 `km`，纵轴只写一次公共因子 ×10⁶。实际绘图时，若距离
都以千米表示，通常在轴标题中写一次“距离（km）”更简洁。原始数据以米为单位时，
应先将坐标轴换算成千米。

两份 SVG 均由同一个 `Output` 导出：

```rust
{{#include ../../../../crates/lichtung-plot/examples/05_numeric_formats.rs:numeric-composition}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 05_numeric_formats`
即可在当前工作目录执行完整示例。

[完整源码](examples/lichtung-plot/05_numeric_formats.rs) · [共享输出辅助代码](examples/lichtung-plot/support/output.rs) ·
[原尺寸 SVG](gallery/numeric-policies/numeric_formats.svg) ·
[可选择文字 SVG](gallery/numeric-policies/numeric_formats_text.svg) ·
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html) · [返回图库](#gallery)

<a id="measurements"></a>
### 测量值与显示单位

探头依次读到 3、12 和 18 毫米。为了与以厘米为单位的图纸对照，先声明读数单位为
mm，再选择 cm 显示。图上第 1 秒的位移是 1.2 cm，原始列仍可按毫米读回：

```rust
use lichtung_plot::{output::Format, units::Quantity, NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    let plot = Plot::line(
        NumericValues::new("time", [0., 1., 2.]),
        NumericValues::new("displacement", [3., 12., 18.]),
    )
    .x_unit("s")?
    .y_unit("mm")?
    .y_limits(0., 20.)
    .y_target_unit("cm")?;
    plot.save_with("displacement.svg", Format::svg())?;
    let step = Quantity::new(12., "mm")?.to("cm")?;
    assert_eq!(step.value(), 1.2);
    Ok(())
}
```

```python
import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.units import Quantity, UnitTarget

plot = lp.line(x=[0., 1., 2.], y=[3., 12., 18.]).x_unit("s").y_unit("mm")
plot.y_limits(0, 20).y_target_unit("cm")
plot.save_with("displacement.svg", "svg")
assert plot.data(DataRole.Y).numeric().unit.expression == "mm"

plot.y_target_unit(UnitTarget.automatic(domain="visible"))
plot.y_limits(Quantity(0, "mm"), Quantity(20, "mm"))
plot.save_with("automatic.svg", "svg")
```

第一张图的纵轴窗口是 **0–2 cm**，因为设置上下限时生效单位仍是 mm。把设置范围的
调用移到固定目标之后，同样的数字就表示 **0–20 cm**。`Quantity` 让任一顺序都
无歧义。自动目标默认使用完整训练范围，第二张 Python 图改用可见范围。
`NumericUnit` 只为格式化数字添加文字，移动坐标应改用科学目标单位。

同一轴上组合不同单位的测量列时，应指定共同目标或启用自动选择。裸列需要声明来源单位；
标题如“Distance (cm)”不会提供测量信息。

#### 标出一次测量的位置

下面的参考线和标记都指向第 1 秒的 12 mm 读数。标记位置用毫秒和厘米给出；
添加后仍可切换显示单位，标记半径始终以 CSS 像素计。

```python
import lichtung_plot as lp
from lichtung_plot.units import Quantity

trace = lp.line(x=[0., 1., 2.], y=[3., 12., 18.]).x_unit("s").y_unit("mm")
reading = Quantity(12., "mm")
trace.guide_horizontal(reading)
trace.add(lp.Element.point(x=Quantity(1000., "ms"), y=Quantity(1.2, "cm")).point_radius(5.))
trace.y_target_unit("cm")
frame = trace.render_for_picking()
assert frame.project(1., reading) == frame.project(1., 1.2)
frame.output.save_with("reading.svg", "svg")
```

传给 `frame.project` 的裸数使用该帧的显示坐标；`Quantity` 自带单位。即使之后修改
`trace`，冻结投影仍把 12 mm 映射到同一位置。

<a id="distribution-units"></a>
#### 换单位后怎样读分布

周期直方图有两个箱：1–2 s 和 2–4 s，概率分别为 0.25 和 0.75。换成频率后两个箱的
次序颠倒。原来的第二个箱现在覆盖 0.25–0.5 Hz，箱高为 0.75 / 0.25 = **3 Hz⁻¹**。
箱面积仍等于该箱的概率。

```python
import lichtung_plot as lp
from lichtung_plot.stats import BinField
from lichtung_plot.units import Equivalency

plot = lp.histogram(
    bin_lower=[1., 2.], bin_upper=[2., 4.],
    bin_height=[0.25, 0.375], bin_stat="density",
).x_unit("s").y_unit("1/s")
plot.x_target_unit("Hz", equivalency=Equivalency.period_frequency())
result = plot.stat_result()
units = {info.field: info.get_unit() for info in result.bins.fields()}
assert units[BinField.DENSITY].same_representation("1/Hz")
print(list(result.bins.values(BinField.WIDTH)))    # [0.25, 0.5]
print(list(result.bins.values(BinField.DENSITY)))  # [3.0, 0.5]
```

从样本分箱时，按输入单位指定箱宽。下面每个箱在换算前宽 1 秒。换算时计数和对应的
原始行随箱移动。`width` 用目标单位的差量表示，`frequency` 是每单位计数，
`density` 是每单位概率。带单位的直方图保留精确整数计数，`get_unit()` 可读出
其单位 `count`；组键等没有单位的字段返回 `None`。

调用 `.weights(mass)?` 后，`HistogramStat::Count` 对权重求和。
`BinField::Count` 保留精确的记录数，包含零权行。若权重单位为 kg，
显示坐标单位为 ms，`HistogramStat::Frequency` 的单位为 kg/ms，
`Density` 的单位为 1/ms，`Percent` 用百分数表示质量份额。
用 `get_weights()` 借用绑定列，`clear_weights()` 恢复等权。

用 `.hue(arm)` 按处理组给样本直方图着色。
`.stat_result_group(&panel, &GroupKey::single("X"))?` 读取 X 组的结果。
`BinField::Hue` 保留处理组原键；各箱可以追溯到原观测。
再指定 `.group(replicate)` 可按重复实验细分样本，仍用处理组决定颜色。

直方图共用箱界时，导入 `lichtung_plot::plots::Position`。
`.position(Position::stack())` 显示每箱内各组箱高之和，
`.position(Position::fill())` 显示各组占该和的份额。
用 `.position(Position::dodge().width(0.8))` 将各组并排，
所有槽位合占每个箱在显示尺度上居中的 80%。
各面板为缺失系列保留空槽，加上 `.compact(true)` 即可压紧。
`.position(Position::stack().then(Position::dodge().by(["arm"])?))`
按已绑定的处理组 `arm` 分别堆叠。读回结果时仍能得到各系列的原始箱高和单位。

按站点和时段分面时，`.bin_scope(DistributionScope::by(["site"])?)` 每站定一套箱界。
使用 `HistogramStat::Probability` 时，加上 `.normalization(DistributionNormalization::Pooled)`
可读出每箱占全图入箱质量的比例。ndarray 和 Polars 使用相同声明；
按角色指定分面行变量时可用 `GroupDimension::FacetRow`。

`Cumulative::Forward` 和 `Cumulative::Reverse` 分别从两端开始累计，都包含本箱。
例如，`.stat(HistogramStat::Frequency).cumulative(Cumulative::Reverse)`
给出每箱到右端的质量。`get_stat()` 读回 `Frequency`，结果几何记录 `Count`。
可对照 `BinField::CumulativeMass` 和 `BinField::Mass` 读取累计质量和原箱质量。

Rust 样本直方图及 ndarray、Polars 适配器均可用
`.bins(HistogramBins::edges(vec![0., 1., 4.])?)` 按样本原单位指定箱界。
默认各箱含左端点，末箱另含右端点。用 `.bin_closure(BinClosure::Right)`
可把恰好为 1 的样本计入第一箱，两端最外侧的值仍然计入。

整数观测可用 `.bins(HistogramBins::integers())`，中间未出现的整数也各占一箱。
固定箱宽为 2 时，`.bins(HistogramBins::width(2.).center(1.))` 和
`.bins(HistogramBins::width(2.).boundary(0.))` 都把箱界放在偶数处。
`get_bins()` 读回所选规则，
`result.geometry().get_bins()` 返回按显示单位换算后的实际分箱。

要在样本较多时缩小箱宽，可以使用
`HistogramBins::width_function(|s| Ok(if s.values().len() >= 100 { 0.5 } else { 1.0 }))`。
箱宽须为有限正数，普通分箱用样本单位，`BinSpace::Log10` 用十进对数的间隔。
`HistogramBins::edges_function` 接收返回箱界的函数。箱界用原单位表示，
须有 2 至 1,000,001 个有限值，严格递增；对数分箱还要求箱界为正。

每次计算按首次出现的顺序，对每个所需的 `bin_scope` 总体调用一次函数。
`SampleView` 保留原始观测顺序和零权行，可读原槽位、可选的行 ID 和权重、
样本单位及划分该总体的原键。各总体只有落在自身箱界内的观测才计入共享分母、
内部核密度估计和 rug。`get_bins()` 借用原规则。完整配方不能保存函数；
从定稿导出时复用已算出的箱界。

用 `.bin_space(BinSpace::Log10 { reference: 1. })` 在对数坐标中定箱，参考值使用样本原单位。
对 1、2、10、100 指定 `.bins(HistogramBins::Count(2))`，得到箱界 1、10、100，
统计表中的对数坐标是 0、1、2。两箱质量相同，每原单位的密度分别为 1/18 和 1/180。
改用 `.bin_measure(BinMeasure::Transformed)`，每个数量级的密度均为 0.5。
单独把显示轴改成对数轴，箱界和密度测度保持原样。

```rust
use lichtung_plot::{
    plots::HistogramInput, stats::HistogramBins, units::Equivalency, NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let periods = NumericValues::new("period", [1., 1.5, 2., 4.]).unit("s")?;
    let plot = Plot::histogram(HistogramInput::samples(periods))
        .bins(HistogramBins::Width(1.))
        .x_target_unit_with("Hz", Equivalency::period_frequency())?;
    let result = plot.stat_result()?;
    for field in result.bins().fields() {
        let unit = field.get_unit().map(|u| u.expression());
        println!("{}: {unit:?}", field.name());
    }
    Ok(())
}
```

连续密度的换算逐点进行：每个节点的密度除以该点坐标变换导数的绝对值。
核密度估计始终使用原始测量值。毫米换成厘米，带宽乘 0.1；周期或波长换成频率时，
全域没有统一的换算带宽。此时 Python 的 `DensityResult.bandwidth_unit` 和
`HistogramResult.kde_bandwidth_unit` 返回原估计空间的差量单位；Rust 调用
`bandwidth_unit()` 或 `kde_bandwidth_unit()`。整个求值区间都要满足转换定义域，
包括视窗外的节点。

独立样本密度图可选择内置 `kernel`（`gaussian`、`epanechnikov`、`triangular` 或
`uniform`）、`bandwidth` 规则（`scott`、`silverman` 或按样本单位给出的正
`Absolute(h)` 宽度）以及正的 `adjust` 因子。Scott 和 Silverman 使用样本标准差；
显式绝对带宽也允许单点或常数样本组。可用 `get_kernel()`、`get_bandwidth()` 和
`get_adjust()` 读取配置；科学结果和冻结的 `render_with_results()` 条目保留实际
使用的核与带宽。

样本小提琴和雨云、直方图内部 KDE、矩阵原生对角密度与边际密度条
也接受这些设置。默认仍用 Gaussian 核与 Scott 规则，各自保留原有
求值网格和显示定标。若常规评估节点对每个拟合带宽仍提供至少四个区间，
各族会保留这些节点；否则在样本附近按带宽加密网格，保留互不重复的精确
端点，并只在空隙两端的核值均已降为零时跳过空隙。若网格在 2,048 个节点内
仍无法提供该分辨率，或支撑无法表示，准备会失败；每次拟合使用实际观测
样本、正权与调整后的带宽。类别剖面的带宽回调可用 `g.category()` 与
`g.series()` 读出原键。另行挂载的面板采用
自己的设置；给定几何与曲线拒绝非默认的拟合选项。

`Kernel::function(|u| Ok(1. - u.abs())).support((-1., 1.))` 定义三角核。
这里的支撑取标准化偏移量 `u = (x − 样本值) / h`；省略支撑时在全实线上求积。
形状值必须有限且非负。已知面积时可以加 `.integral(1.)`，也可用 `.cdf(f)`
提供归一后的累计概率。数值积分默认采用 `.tolerance(1e-11, 1e-9)`，
每次积分最多求值 16,384 次；达到上限仍未收敛会报错。

`Bandwidth::function(|_| Ok(2.0))` 为每组选取两个输入单位的带宽，也可用于单点组。
`Bandwidth::factor_function(|_| Ok(0.5))` 取样本标准差的一半，要求组内有变异。
两种函数都接收按原序排列的正质量观测 `SampleView`。在函数内可用
`g.dimension(GroupDimension::Hue)` 读取分组原键。`adjust` 最后乘在所选带宽上。
`get_bandwidth()` 借用当前策略，克隆后可以给另一张图使用。

`.support(-1., 1.)` 按样本单位指定评估域，`.clear_support()` 恢复自动范围。
默认 `DensityBoundary::Truncate` 保留域外观测。若两端是物理边界，
`.boundary(DensityBoundary::Reflect)` 在两端加入镜像核并在域内归一，
所有正质量观测须位于域内。`.support_norm(SupportNorm::WithinSupport)` 按评估域内的
概率质量归一。启用 `.cumulative(true)` 后可在同一网格读取
`DensityField::Cumulative` 与 `DensityField::Density`。改变显示窗不影响这些值。

用 `.weights(mass)?` 传入有限非负的 `NumericValues`。零权行保留原始成员，
不贡献核。自动带宽的有效样本数为 `(Σw)² / Σw²`。例如质量 `[1., 3.]` 的
有效样本数为 1.6，`DensityResult::denominator()` 返回
`DistributionMass::Weight(4.)`；不传权重时返回精确的
`DistributionMass::Count`。`.clear_weights()` 恢复等权。

`.grid(points)?` 接受 `NumericValues`，只在给定坐标（如 `[-1., 0., 1.]`）
求值。坐标须严格递增。若另给的评估域比首末节点更宽，条件密度按整个
评估域归一。`.get_grid()` 返回原始 `EvaluationGrid`，`.clear_grid()` 恢复自动布点。

分面样本的 `.grid_scope(DistributionScope::Plot)` 让各组使用同一组坐标，
每组仍独立拟合带宽。加上 `.normalization(DistributionNormalization::Pooled)`
时，十个观测中有两个属于某组，该组贡献总概率的五分之一。仅共享坐标时，
每组完整曲线的积分仍为一。只在同一站内共享网格可用 `DistributionScope::by(["site"])?`。

网格相同时，`.position(Position::stack())` 在每个坐标累加各组已求得的高度。
`.position(Position::fill())` 再除以该处高度总和，总和为零处断开。
例如，密度为 1 和 3 的两组分别占下方四分之一和上方四分之三。
用 `.grid_scope(DistributionScope::Panel)` 让每个面板内的组共用坐标。
两种排布都保留原始统计字段和分母。

已有密度曲线使用 `Plot::density_curve(x, density)`（适配器中为
`Density::curve` / `Density::curve_from_data`）。每组须提供至少两个有限且
严格递增的 `x` 坐标和有限非负密度。供值曲线直接复用单位换算、非线性
Jacobian、显示窗口、同网格堆叠与填满比例以及完整/样式配方，不会重新估计
核密度，并在结果中对核、带宽和分母返回 `None`。

箱线图、小提琴图和雨云图用 `y_unit`、`y_target_unit` 设置数值轴。递减变换会
交换上下四分位数。小提琴图和样本雨云图可从剖面的 `coordinate`、`density` 和
`bandwidth` 列读出单位；归一化宽度和散点横向位置无量纲。给定箱、核密度曲线
节点或雨云几何会被直接复用，不再估计核密度，也不为给定曲线推断带宽。用
`plot.get_geometry()` 读取原几何，未启用叠层的直方图用 `result.geometry`、
雨云图用 `plot.stat_result()` 读取换算后的几何。若直方图结果启用了 KDE 叠层，
其几何保存显示后的曲线；请由箱列和 `kde_raw` 重建原始给定几何。

#### 在横轴上标出距离

沿河剖面的采样点在 0、5 和 10 km。先在左下角添加 5 km 比例尺，再将横轴改用米
显示。比例尺仍跨越 5 km，标签也保留 `5 km`。自动轴标题从 `Distance (km)`
变为 `Distance (m)`；显式设置的 `x_label` 保留原文。

```rust
use lichtung_plot::{NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    let profile = Plot::line(
        NumericValues::new("distance", [0., 5., 10.]),
        NumericValues::new("elevation", [80., 65., 50.]),
    ).x_unit("km")?.y_unit("m")?.scale_bar(5.)?.x_target_unit("m")?;
    profile.render()?;
    Ok(())
}
```

```python
import lichtung_plot as lp

profile = lp.line(x=[0., 5., 10.], y=[80., 65., 50.]).x_unit("km").y_unit("m")
profile.scale_bar(5).x_target_unit("m")
profile.scale_bar(500, unit="m", anchor="top_right")
profile.caption(
    "Each scale bar measures a distance at its corner of the plot."
)
profile.render()
```

在 `x_target_unit("m")` 之后新填的裸值 `5` 表示 5 m。要在任一顺序下明确指定
500 m，Rust 可传 `Quantity::new(500., "m")?`，Python 可传 `Quantity(500, "m")`。
Rust 也可从 `lichtung_plot::elements` 引入 `ScaleBarOptions`，调用
`scale_bar_with(500., ScaleBarOptions::default().unit("m")?)`。两个 Rust 适配器
规则相同。对数轴上的比例尺只表示所在角落的局部区间；若区间穿过断轴缺口或放不下，
可换一个角落或缩短距离。比例尺从所选角落向内留出空隙，起点不必与零刻度重合。
如果短线段放不下完整标签，文字会向内移动，线段仍表示指定的距离。

#### 怎样读声压级

参考声压是测量定义的一部分。空气测量常用 `dB re 20 µPa`，水下测量常用
`dB re 1 µPa`。同一个 20 µPa 均方根声压，用前者表示是 0 dB，用后者约为
26.0206 dB，差值来自 `20 log₁₀(20 / 1)`。仅改变参考值不能推断两种介质之间的
声能传递。单写 `SPL` 仍需补充参考声压。

| 测量 | 怎样选用明确约定 |
| --- | --- |
| 信号电平 | `dBu_audio` 以 775 mV 有效值为参考，`dBu_field` 以 1 µV/m 为参考，`dBµW` 以 1 µW 为参考 |
| 燃气计费 | `US_therm` 为 105.4804 MJ，`EC_therm` 为 105.506 MJ |
| 容量 | `US_cup` 为 236.5882365 mL，营养标签的 `FDA_cup` 为 240 mL，`imperial_cup` 为 284.130625 mL |
| 像素密度 | `254 ppi` 等于 `100 ppcm`。将像素数换成实际长度还需要像素间距。 |

#### 相加独立信号源的功率

0 dBm 表示 1 mW。两个独立信号源各为 0 dBm，把功率换到毫瓦后相加，得到 2 mW，
约为 3.0103 dBm。画堆叠柱形图时，先把整列电平换成线性功率。

```rust
use lichtung_plot::units::Quantity;

fn main() -> lichtung_plot::Result<()> {
    let source = Quantity::new(0., "dBm")?.to("mW")?;
    let total = Quantity::new(2. * source.value(), "mW")?.to("dBm")?;
    assert!((total.value() - 3.0103).abs() < 0.0001);
    Ok(())
}
```

#### 什么时候转换观测值

**0 和 20 dBm** 的平均电平为 10 dBm。把这个均值显示为毫瓦，柱端是 **10 mW**。
如果要算平均功率，先将两项观测换成 1 和 100 mW，再求算术平均，结果是 **50.5 mW**。
柱形图的基线也必须能换算：0 dBm 对应 1 mW，0 mW 则没有有限的 dBm 值。
下图把纵轴下限设在柱底 **1 mW**，只显示均值。若要同时显示区间，去掉
`error_bar="hidden"` 和固定的纵轴范围及刻度。

在 Q–Q 图里，可以把周期换成频率显示。两者互为倒数，原来的参考直线一般会变成曲线。
下例隐藏参考线，让观测点按频率顺序呈现。若要在频率空间拟合直线，请先换算样本再作图。

```python
import lichtung_plot as lp
from lichtung_plot.stats import SummaryField
from lichtung_plot.units import Equivalency

levels = lp.bar(category=["A", "A"], samples=[0., 20.], error_bar="hidden").y_unit("dBm")
levels.y_target_unit("mW")
assert levels.stat_result().values(SummaryField.ESTIMATE)[0] == 10.
levels.y_limits(1., 11.).y_ticks([(v, str(v)) for v in (1, 4, 7, 10)])
levels.size(360, 320).save_with("levels.svg", "svg")

periods = lp.qq(value=[1., 4., 2., 4.]).y_unit("s")
periods.reference_line("hidden")
periods.y_target_unit("Hz", equivalency=Equivalency.period_frequency())
assert list(periods.stat_result().observed) == [0.25, 0.25, 0.5, 1.]
periods.save_with("frequency-qq.svg", "svg")
```

<a id="axis-reference"></a>
### 刻度位置、日期与数值格式

#### 刻度位置与格式选择

用 `x_limits` 和 `y_limits` 设置显示范围。连续数值轴自动选择刻度时，会在可见的
框角处留白。即使指定了显示范围、期望刻度数或数量上限，刻度线与垂直于它的边框
之间仍至少留出一根刻度线的长度。网格线跟随刻度，显示范围保持不变。

要让某个端点一定有刻度，可以用 `x_ticks` 或 `y_ticks` 明确列出位置。空标签只画
刻度线，省略文字。无论调用顺序如何，明确列出的刻度都优先。固定间隔、精确数量、
自定义位置回调、日历刻度和柱图的零基线各自保留原有的端点规则。如果上下限恰好
是相邻的两个浮点数，中间没有可用位置，仍可在端点画刻度。

自动格式会根据整组十进制刻度选择精度。例如，步长为 0.25 时，标签依次为
`1`、`1.25`、`1.5`、`1.75`、`2`。要自行选择舍入方式、精度或地区格式，
可以设置 `NumericFormat`。

刻度线默认向外。可以分别设置两轴的主次刻度方向，例如让纵轴的短刻度朝外，
长刻度横跨轴线。`"both"` 将总长平分到两侧，6 px 的主刻度线在轴线两侧各占
3 px。标签始终在外侧。横轴设置也适用于顶轴，纵轴设置也适用于右轴。
浮动轴由自身的刻度侧设置控制。

```python
from lichtung_plot import Theme, scatter
from lichtung_plot.coordinates import MinorTicks

base = Theme.publication()
ticks = base.axes.ticks.copy_with(
    length=6,
    x_major_direction="inward", x_minor_direction="both",
    y_major_direction="both", y_minor_direction="outward",
)
theme = base.copy_with(axes=base.axes.copy_with(ticks=ticks))
minor = MinorTicks.subdivisions(2)
plot = scatter(x=[0, 1, 2], y=[1, 3, 2]).theme(theme)
plot.x_minor_ticks(minor).y_minor_ticks(minor).save_with("ticks.svg", "svg")
```

Rust 的 `TickTheme` 提供同名的四个方法，接受 `TickDirection::Inward`、
`TickDirection::Outward` 和 `TickDirection::Both`。

实际分类轴拒绝数值指令；Matrix 和专用 Heatmap 轴没有全局数值 X／Y 设置。Matrix
可按原变量调用 `matrix_tick_format("rain_mm", format)`，Rust 通用入口为
`numeric_format(&format, NumericTarget::matrix_tick("rain_mm"))`，Python 为
`numeric_format(format, target="matrix_tick", variable="rain_mm")`。两个方向共用
该策略，`None` 只恢复该变量的默认格式；显示标题和列顺序不改变原目标。

#### 刻度位置来源

| `TickGeneration` 构造函数 | 含义 |
| --- | --- |
| `automatic()` | 把完整选择重置为基于测量的默认策略 |
| `target(n)` | 约 n 个位置，允许漂亮步长偏差或变稀 |
| `maximum(n)` | 限制域内完整生成列表的数量，包含端点 |
| `additive(step)` | 首先尝试指定的正线性间距 |
| `log10_decades(step)` | 首先尝试 Forest Log10 的整数指数间距 |
| `exact_count(n, space)` | 精确 n 个包含端点的仿射位置；零表示空来源 |
| `interval(step, origin, space, requirement)` | 与原点对齐的固定或优先格点 |
| `multiplicative(anchor, ratio, requirement)` | 双向皆可的锚定几何格点 |
| `function(callback)` | 根据最终实际视图产生可能失败的位置 |

Target 与 Maximum 的数量必须为正。要给现有刻度设置添加数量上限，
调用 `maximum_count(Some(n))`；传 `None` 可清除上限。
若已选 ExactCount，上限至少要能容纳所要求的刻度数量。

ExactCount(1) 默认取 Lower；`.singleton(...)` 可选 Lower、Midpoint、Upper 或
Position。n ≥ 2 时端点保持固定。[0, 10] 上的 count 4 请求
[0, 10/3, 20/3, 10]，每个仿射位置独立舍入一次；标签放不下时不会自行变稀。
`TickSpace::Data` 使用原始单位，Scale 使用科学尺度坐标。Log10 [0.1, 10] 的三个
Scale 位置对应指数 [-1, 0, 1]，不同于 Data 中点 5.05。

`interval(20, 5, Data, Fixed)` 在 [5, 95] 上给出 [5, 25, 45, 65, 85]。
Fixed 保留完整来源，或在真实的上限、适配或算术约束下失败；有效空列表保持为空。
Preferred 可尝试完整的更稀来源及其约定的最终候选。每个 origin + k × step 使用精确
整数算术和一次 binary64 舍入，包括端点舍入单元，而不是 epsilon 判断或 f64 下标。

乘法格点的锚和比率须为有限正数，且 ratio ≠ 1。小于一的比率保留原方向，不转换成
舍入后的倒数。每个成员使用原始锚及精确有符号下标，不递推前一个舍入值。即使超出
物理 f64 幂范围，Log10 操作数仍保留数学含义；回调收到带规范有符号十进制下标的
`Multiplicative` 操作数。全负线性视图或幂之间的空隙可以为空；同时包含零和正值的
视图有趋零的无限尾部，因此拒绝。Preferred 尝试锚定步幅子格点，最后取原格点中间
成员，不凭空制造离开格点的中点。

若要让 [5, 95] 两端都没有刻度，把格点原点改为 10，间隔仍用 20，
就会得到 10、30、50、70、90。若要在 [0, 10] 内只画四个刻度，可直接指定
2、4、6、8，也可以让函数只返回这四个位置。`exact_count(4, …)` 固定包含两端。

```rust
{{#include ../../../../crates/lichtung-plot/examples/07_tick_generation.rs:example}}
```

#### 实际视图回调与分类标签

自定义刻度函数会在视图确定后收到 `TickContext`。可从中查看坐标轴、所在面板、
最终范围、范围的确定方式和轴长（以 CSS 像素计）。若图中保留了原始范围，也可
读取原始范围。返回数据坐标，或用 `Log10Exponents` 明确指定以 10 为底的指数。

落在窗口内的位置按输入顺序保留，重复位置也保留原下标。同一位置的相同标签
可只画一次；文字冲突时会报布局错误。返回空列表时，数据、边框和标题仍然可见。
程序按函数返回的位置绘制，不会自动减少刻度。

下例主动返回了两个端点。若只想标出窗口内部的阈值，用空的 `Vec` 起步，
仅在 `lower < 50.0 && 50.0 < upper` 时加入 `50.0`，并删去 `values.push(upper)`。

```rust
{{#include ../../../../crates/lichtung-plot/examples/10_tick_functions.rs:example}}
```

`CategoryLabelSelection::every(stride)` 只选择标签，不删除类别、图元、刻度或网格。
偏移必须小于步长；First、Last、Both 和 None 端点策略将完整域端点并入集合且不重复。
步长为一即 All。x 与 y 的选择相互独立，并使用最终显式、按值或分面局部的类别顺序。
未标标签的类别仍可能在注释或图例中需要文字。

```rust
{{#include ../../../../crates/lichtung-plot/examples/09_category_labels.rs:example}}
```

#### 简明日期与时间刻度

用 `TimeTicks` 选位置，用 `TimeFormat` 写标签。下例只有两次观测，间隔包含闰日。
按日生成刻度时，恰好落在日历格点上的窗口两端也有刻度。若想两端各空出一天，
让函数只返回中间四天。`concise()` 把共有年份 `2024` 单列为轴说明，标签依次为
`02-28`、`29`、`03-01`、`02`。若要显示全部六天，改用
`TimeTicks::calendar(CalendarUnit::Day)` 或 `TimeTicks.calendar("day")`，保留相同格式。

```rust
use lichtung_plot::{
    coordinates::{TimeTickPositions, TimeTicks},
    data::{Date, DateValues},
    formatting::TimeFormat,
    output::Format,
    NumericValues, Plot,
};

fn main() -> lichtung_plot::Result<()> {
    let days = DateValues::ymd("day", [(2024, 2, 28), (2024, 3, 2)])?;
    let ticks = TimeTicks::function(|_| {
        Ok(TimeTickPositions::Dates(vec![
            Date::new(2024, 2, 28)?, Date::new(2024, 2, 29)?,
            Date::new(2024, 3, 1)?, Date::new(2024, 3, 2)?,
        ]))
    }).format(TimeFormat::concise());
    Plot::line(days, NumericValues::new("value", [1.0, 4.0]))
        .x_limits(Date::new(2024, 2, 27)?, Date::new(2024, 3, 3)?)
        .x_tick_generation(ticks)
        .size(640, 360)
        .save_with("days.svg", Format::svg())?;
    Ok(())
}
```

```python
from datetime import date
import lichtung_plot as lp
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import DateValues
from lichtung_plot.formatting import TimeFormat

days = [date(2024, 2, 28), date(2024, 3, 2)]
ticks = TimeTicks.function(
    lambda _: [days[0], date(2024, 2, 29), date(2024, 3, 1), days[1]],
    format=TimeFormat.concise(),
)
plot = lp.line(x=DateValues("day", days), y=[1.0, 4.0])
plot.x_limits(date(2024, 2, 27), date(2024, 3, 3)).x_tick_generation(ticks)
plot.size(640, 360).save_with("days.svg", "svg")
```

**怎样读标签。** 跨年、跨月或跨日后，第一个刻度会补出相应年、月或日。跨年的月刻度
可以是 `2024-11`、`12`、`2025-01`、`02`。坐标轴为说明预留空间并在导出时
保留。若希望年份写在首个刻度上（上例变为 `2024-02-28`），可用
`TimeFormat::concise().show_context(false)` 或
`TimeFormat.concise(show_context=False)`。

**语言与显示时区。** 省略 `locale` 时使用固定数字格式。改用
`TimeFormat::concise().locale("fr")?` 或 `TimeFormat.concise(locale="fr")`
可看到 `28 févr.` 和 `1 mars`。`zh-CN` 等受支持的 BCP 47 标签使用内置
公历数据；不支持的标签报错，不读取系统区域设置。所选字体须覆盖本地化后的文字。

对于 `TimeValues`，显示时区决定日历刻度如何对齐，也决定本地标签。在
`TimeTicks` 上，Rust 可用 `.zone(TimeZone::iana("America/New_York")?)?`，
Python 可用 `zone=TimeZone.iana("America/New_York")`（`TimeZone` 来自
`data`）。省略时继承所有瞬间共同的显式来源时区；混用或缺失时用 UTC。日期轴和
时长轴不接受时区覆盖。输入本地时间须解析夏令时折叠和跳空；不接受无时区日期时间。

**重复时间与跳空。** 日历刻度默认按 UTC 顺序保留重复时间的两次出现。例如纽约在
2024-11-03 回拨时，UTC 06:00–06:45 每 15 分钟有四个刻度，都落在第二个本地 01 点内。
用 `TimeFormat::concise()` 可显示 UTC 偏移。若排班只用较晚一次，并要求遇到不存在
时刻时报错，可以写：

```python
from lichtung_plot.coordinates import TimeTicks
from lichtung_plot.data import TimeZone

ticks = TimeTicks.calendar("minute", step=15, zone=TimeZone.iana("America/New_York"),
                           ambiguous="later", nonexistent="error")
```

Rust 在日历策略上串接 `.ambiguous(CalendarAmbiguous::Later)?` 和
`.nonexistent(CalendarNonexistent::Error)?`，两个枚举从 `coordinates` 导入。
完整配方使用与 Python 相同的拼写：

```toml
[plot.axes.x]
time_generation = { kind = "calendar", unit = "minute", step = 15, zone = "America/New_York", ambiguous = "later", nonexistent = "error" }
```

`ambiguous` 可取 `both`（默认）、`earlier`、`later` 或 `error`，先选出现
次序再按窗口裁剪。`nonexistent` 可取 `skip`（秒、分、时默认）、`next_valid`
（日及更大单位默认）或 `error`。`next_valid` 取当天跳空结束后的首个有效时刻，
即使午夜只跳过 15 分钟也能对齐。整日不存在时跳过该日，重合刻度只计一次。按 UTC
等间隔排列请用 `elapsed`。

**每周与每两周。** 默认从窗口下界所在周的周一起算。若希望平移窗口后仍在同一组隔周
周日显示刻度，指定其中一个周日：
`TimeTicks.calendar("week", step=2, week_anchor=date(2024, 1, 7))`。Rust 写法是
`TimeTicks::calendar(CalendarUnit::Week).step(2)?.week_anchor(Date::new(2024, 1, 7)?)?`。
周刻度配方可写 `week_anchor = "2024-01-07"`。刻度从该本地日期向前、向后排列，
遇到时钟跳变仍按本地日期对齐。

**精确位置。** 使用带类型的日期或瞬间，ndarray 和 Polars 折线图也一样；单凭整数
不会推断时间轴。投影使用精确整数差。格式器读取 `automatic`、`calendar`、
`elapsed` 或 `function` 生成的有序刻度，不移动指定位置。例如，回调返回纽约
2024-11-03 回拨时钟相隔一小时的两个瞬间时，标签分别显示 `01:30-04:00` 和
`01:30-05:00`。固定亚秒间距用 `elapsed`；内置标签最多保留九位小数，相差一纳秒
的瞬间也能区分。

**自定义格式。** `TimeGranularity` 的七种粒度为 `Year`、`Month`、`Day`、
`Hour`、`Minute`、`Second` 和 `Subsecond`（Python 用对应小写字符串）。
按季度定位用月粒度，按周定位用日粒度。实际本地时间有更细字段时，整组刻度采用更高
精度。只需用 strftime 风格模式覆盖所需粒度：

- `formats` 控制普通标签，`zero_formats` 控制月初等边界标签。例如 Rust 用
  `.zero_formats([(TimeGranularity::Day, "%Y-%m-%d")])?`
  （从 `formatting` 导入 `TimeGranularity`），Python 给 `concise` 传入
  `zero_formats={"day": "%Y-%m-%d"}`。
- `context_formats` 用首个刻度生成替代说明；这里的空模式会关闭该粒度的说明。
  自定义模式时请保留读懂标签所需的字段。

省略 `format` 仍使用自动标签。若每个刻度都用同一模式，Rust 用
`TimeFormat::pattern("%Y-%m-%d")?`，Python 用 `format="%Y-%m-%d"`。
`x_ticks`／`y_ticks` 的手写标签逐字保留，不生成说明。`DurationValues` 时长轴
请用自动标签或 `%H:%M:%S` 等时长模式；`concise` 只适用于日期或瞬间。

#### 数值格式参考

`NumericFormat` 支持 Decimal、Scientific、Engineering、有效数字 General，以及
Decimal／Binary／Octal／HexLower／HexUpper 的 Integer。小数精度为 0..=20，
有效数字为 1..=21，自适应上下界必须有序；十进制缩放范围为 -324..=324。
格式化保留 binary64 的精确值：小数精度 20 下，`0.1` 显示为
`0.10000000000000000555`。单独百分号后缀只追加 `%`；十进制缩放或
`NumericRate::Percent` 才显式提供因子。

`multiplier` 在十进制缩放和舍入前精确应用有限有符号因子，不经过中间 f64 乘积。
舍入可选 NearestEven（默认）、NearestAway、NearestTowardZero、TowardZero、
AwayFromZero、Floor、Ceiling。NegativeZero 与 TrailingZeros 独立；删除小数尾零
不影响整数尾零。Engineering 指数为三的倍数，也包括 e0。

固定 d3-format 3.1.0 locale 包含 59 个具名 ID，也支持完整自定义 token 与分组定义，
不会推断宿主 locale。分组、会计符号、货币与比率后缀可显式组合；货币替换比率后缀，
不取消因子。`NumericField` 宽度按 Unicode 标量计数，不按 CSS 像素。非空字面前后缀
不会被当作数值数字本地化。specifier 语法为
`[[fill]align][sign][symbol][0][width][,][.precision][~][type]`，类型为
f/e/g/r/s/%/p/d/b/o/x/X/n 或省略。示例有 `.3s`、`,.2f`、`.1%`、`#08X`
和 Unicode 填充。省略类型使用去尾零 General／12 位有效数字；显式类型默认精度 6，
整数精度为零。不合法组合会失败。

选择 SI 前缀时，可以让各数值分别选择前缀（`PerValue`），让整条轴共用一个
（`WholeSet`），或自己指定（`Fixed`）。可选范围从 quecto 到 quetta。
`KeepThreshold` 按舍入前的量级选择。若舍入后刚好跨过边界，`PromoteOnRounding`
允许进到下一级前缀。整组共用的前缀与数值排列顺序无关。`Fixed` 需要配合
`KeepThreshold`。也可以用十进制简写、自定义阈值和除数、十的幂或
`AutomaticDecimal`。用 `Shared` 可把共同的单位或因子单独写一次，
用 `PerLabel` 则在每个标签上注明。内置主刻度格式默认让数值和单位保持在同一行。
空间不足时，自动刻度可以减少数量。若固定位置的标签放不下，可加宽图形或缩短标签。

#### 自定义标签

若只需改动单个标签，使用 `value_function`。若要为一组数字加上共同说明，
用 `set_function` 返回 `NumericLabels`，按输入顺序为每个数给出一个标签。
要沿用原先的精度、地区格式和缩放因子，可像[散点图示例](#numeric-policies)
那样先调用 `context.format_builtin()`，再修改文字。图中会原样显示回调返回的文字。
用 `builtin()` 可移除回调并保留其余设置。

测量文字和尝试不同刻度间距时，格式化函数可能收到几组不同的值。通过上下文
可以查看对应的图、原始值和范围，也可判断这次调用是否用于测量。一次绘图中，
回调按顺序执行，每种上下文调用一次。手写刻度标签和空列表会跳过回调。
回调报错或返回的标签数量不符时，绘图会停止。多次保存同一个 `Output` 无需
再次调用。要共用图例，请复用同一个格式化函数或其副本；分别创建的函数
在合并后的范围上可能给出不同结果。

可分别设置以下数字的格式：

- 数值轴刻度，包括次轴和浮动轴的主次刻度，以及矩阵图各变量的刻度
  （`matrix_tick(key)`）；
- 热图和蜂群图的色标，点大小、线宽及点、线、填充不透明度的图例，
  多分量色标的每个坐标轴（`owner=scale_ref.component(i)`）；
- 热图单元格中的有限数值、只给出点估计的系数图标签、视窗内的瀑布图合计值。

例如，修改点不透明度图例中原始读数和阈值的格式，Python 可用
`point_alpha_label_format(f)` 或 `numeric_format(f, target="point_alpha_label")`，
Rust 可用 `point_alpha_label_format(f)` 或
`numeric_format(&f, NumericTarget::POINT_ALPHA_LABEL)?`。传 `None` 可撤销
格式设置。若暂时隐藏图例，下次显示时仍会沿用该格式。

#### 改变坐标系

用 `AxisScale` 选择线性、对数、对称对数、asinh 或 logit 轴。自定义的
`function` 变换在程序里执行，无法保存到配方。用 `AxisInterval` 略去开区间，
断开处以斜杠标示。用 `MinorTicks` 添加次刻度，`Aspect` 指定纵横比。
画参考线或参考带时，可为 `GuideSpec::line`、`x_band` 和 `y_band` 选择
数据坐标（`data`）或投影坐标（`projected`）。`SecondaryAxis` 可以显示同一组值
换算后的读数，也可使用独立标尺。需要自定义二维坐标时，可组合 `Coordinates`、
`CoordinateGrid` 和 `FloatingAxis`。

轴的 `log` 与 `symlog` 底数须为有限且大于 1。要按降序显示 2 的幂，Rust 用
`.x_scale(AxisScale::log(2.0)?).x_reversed(true)`，Python 用
`.x_scale(AxisScale.log(2.0)).x_reversed(True)`；轴限和刻度值仍按升序提供。
`symlog` 轴的线性段在 `linthresh` 处达到 `linscale / (1 - 1/base)`。

自适应精度按整组标签确定。若文字重叠，自动刻度可以尝试另一种间距。显式设置
格式时，多个数值可能显示为相同的文字。对数森林图可以直接按十的幂生成标签，
即使对应的读数超出了浮点数的表示范围。

多图共用图例时，请为各图设置相同的格式，图例会按合并后的范围显示数字。
默认的 `mode="domain"`（`RangeShare::Domain`）让各图共用范围，仍可分别选择
显示单位和刻度。若要统一单位、刻度位置和标签，选 `mode="ticks"`
（`RangeShare::Ticks`）。

参见[数值策略讲解](#numeric-policies)与
[NumericFormat API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.NumericFormat.html)。
