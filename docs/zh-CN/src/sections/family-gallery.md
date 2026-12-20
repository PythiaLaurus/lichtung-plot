<a id="family-walkthroughs"></a>
## 更多科学绘图讲解

[English](../en/index.html#family-walkthroughs)

这六篇讲解用合成或给定数值展示其余图族。每节说明所回答的问题、图中可见的差异以及
需要替换哪些输入，并附上每张图的完整程序。

<a id="distribution-diagnostics"></a>
### 分布诊断：形状、参照与摘要

[English](../en/index.html#distribution-diagnostics)

![同组合成测量的 Density、正态 Qq、Boxplot 与 Violin 视图](gallery/distribution-diagnostics/distribution_diagnostics.svg)

三组数据在形状、离散程度和尾部上有何不同？Density、Boxplot 和 Violin 都使用三组
合成延迟数据。Density 突出平滑后的分布形状；Boxplot 把每组压缩成摘要；Violin
保留分布形状并附上紧凑摘要。Qq 只使用 Warm hold 的 72 个观测，并以四分位数为依据
绘制正态参考线。偏离参照线在这里只作描述，不是正态性检验或显著性判断。

```rust
{{#include ../../../../crates/lichtung-plot/examples/18_distribution_diagnostics.rs:example}}
```

各面板把样本绑定到相应图族。换成自己的数据时，分组视图替换三组样本数组，Qq 替换
Warm hold 样本。

运行 `cargo run --locked --offline -p lichtung-plot --example 18_distribution_diagnostics`。
[完整源码](examples/lichtung-plot/18_distribution_diagnostics.rs) ·
[原尺寸 SVG](gallery/distribution-diagnostics/distribution_diagnostics.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="estimate-comparisons"></a>
### 估计比较：先选问题，再选图元

[English](../en/index.html#estimate-comparisons)

![使用给定数值的 PointInterval、Coefficient、Dumbbell、Bar 与 HorizontalBar](gallery/estimate-comparisons/estimate_comparisons.svg)

各面板比较的到底是什么量？PointInterval 展示带边界的估计值；Coefficient 展示
具名加性对比，以零表示无效应。Dumbbell 连接前后两个位置，明确表达配对。Bar 展示
保温后的绝对滴度，HorizontalBar 则展示后减前的变化量，零表示没有变化。各面板不仅
图元方向不同，问题和数量也不同。

估计、区间端点和配对位置全部由调用者提供。请按标出的单位阅读；绘图器不估计推断
模型、不计算这些区间，也不检验差异。

```rust
{{#include ../../../../crates/lichtung-plot/examples/19_estimate_comparisons.rs:example}}
```

换成自己的结果时，替换各面板的给定估计与边界，并保持单位标签与数值一致。

运行 `cargo run --locked --offline -p lichtung-plot --example 19_estimate_comparisons`。
[完整源码](examples/lichtung-plot/19_estimate_comparisons.rs) ·
[原尺寸 SVG](gallery/estimate-comparisons/estimate_comparisons.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="ordered-processes"></a>
### 有序过程：身份、路径、条件与累积

[English](../en/index.html#ordered-processes)

![重复轨迹、有序路径、条件剖面与瀑布图](gallery/ordered-processes/ordered_processes.svg)

什么时候顺序会影响含义？Trajectory 保留重复单元的分组身份。LinePath 保持来源
顺序，不把回环替换成按 x 排序的普通折线。单条路径用 `Plot::line_path(x, y)`，
按实际键分组的路径用 `Plot::line_path_grouped(x, y, group)`；Python 的
`line_path` 可接受可选的 `group=` 绑定。Interaction 比较分类条件上的剖面；
Waterfall 从显式起始总量开始累积有序增量。

请把单元身份、路径顺序、条件身份和起始总量保留在输入数据中；主题和显示标签不会替
数据重建这些含义。

```rust
{{#include ../../../../crates/lichtung-plot/examples/20_ordered_processes.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 20_ordered_processes`。
[完整源码](examples/lichtung-plot/20_ordered_processes.rs) ·
[原尺寸 SVG](gallery/ordered-processes/ordered_processes.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="composition-profiles"></a>
### 组成剖面：堆叠不是带颜色的观测行

[English](../en/index.html#composition-profiles)

![竖向及横向堆叠剖面与连续颜色 Beeswarm 观测](gallery/composition-profiles/composition_profiles.svg)

部分如何组成整体，与单独观测有何不同？StackedBar 和 StackedHorizontalBar 必须
同时给出类别与系列身份，才能描述每个堆叠的组成部分。Beeswarm 使用一行分类和一行
数值位置。用 `Plot::beeswarm(category, value)` 取主题点色，或用
`Plot::beeswarm_colored(category, value, color)` 指定完整 `Color` 或数值颜色
变量；Python 的 `color=` 可省略。三个面板对照组成剖面与个体观测；连续颜色不能
替代堆叠图必需的系列通道。

这些量均为合成演示。结合标注的轴和颜色图例，区分数值大小、行身份与额外的颜色变量。

```rust
{{#include ../../../../crates/lichtung-plot/examples/21_composition_profiles.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 21_composition_profiles`。
[完整源码](examples/lichtung-plot/21_composition_profiles.rs) ·
[原尺寸 SVG](gallery/composition-profiles/composition_profiles.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="joint-measurements"></a>
### 联合测量：关系及其边际分布

[English](../en/index.html#joint-measurements)

![带原生边际展示的成对合成实验测量](gallery/joint-measurements/joint_measurements.svg)

两个测量量怎样一起变化，各自又是怎样分布的？联合视图展示两者关系，边际视图分别
展示每个变量。Marginal 让这些视图共同对应成对输入及其单位。图形本身不证明独立性、
因果关系，也不给出推断结论。

```rust
{{#include ../../../../crates/lichtung-plot/examples/22_joint_measurements.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 22_joint_measurements`。
[完整源码](examples/lichtung-plot/22_joint_measurements.rs) ·
[原尺寸 SVG](gallery/joint-measurements/joint_measurements.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

#### 自定义边际区域

用 `Plot::marginal(x, y).joint(center)?.top(top)?.right(right)?` 分别替换三个
区域的画法。按路径选区，例如 `PanelPath::root().marginal(MarginalRegion::Right)`。
投影函数按输入顺序接收成对行：Joint 取 `X` 和 `Y`，Top 取成对 x 作为 `Value`，
Right 取成对 y 作为 `Value`。在 Right 上，`axis_in` 用物理 X 编辑统计量轴、
用物理 Y 编辑测量轴。对 Q-Q 图，这两轴分别是理论正态分位数和观测值。Top 与 Matrix
单变量格把观测值放在物理 X 轴上。

父图修改 `source_rows`、`hue` 或 `group` 会重建投影画法；作为区域使用的已有
`Plot` 保留自己的行与观测。`get_panel` 快照显式挂载的子图及其局部编辑和回调。
独立 Full 配方仅在需要时记录 `axis_order = "transposed"`，例如 Right 直方图或
Top Q-Q 图；同侧重挂保留物理轴与图层。独立捕获的投影 `xy` 或 `samples` 配方
保留非连续 `row_slots` 及原始列槽与标识（例如排除一个成对行后得到
`row_slots = [0, 2]`）；换绑仍要求原始长度的列，并拒绝越界槽位。捕获时若声明
无法移植，会报告实际原因。若希望新数据重新计算成对成员，请导出父图。

`theme_in`、`axis_in` 与 `overlay_with` 接受显式路径列表，每块已挂载区域只编辑
一次。未挂载的原生默认区（例如内置核密度条带、Joint 散点或对角线密度单元）不属于
已挂载区域批次：请单独选择；混批会在改动任何区域前失败。插图批次采用另一规则：
同一个 `target` 批次可以同时选择原生默认区和已挂载画法。给 `theme_in` 传 `None`
可清除显式槽位。Full 配方把独立 `Plot` 记为 `draw.plot`，把绑定的
`PanelDraw::recipe` 记为 `draw.recipe`；函数只在当前进程有效，捕获时会报告实际
区域画法路径。

```rust
use lichtung_plot::{
    coordinates::{AxisOptions, AxisRef},
    data::{PanelData, PanelDraw, SourceRows},
    elements::ViewTarget,
    layout::{MarginalRegion, PanelPath},
    plots::HistogramInput,
    stats::HistogramBins,
    NumericValues as N, Plot, Result, Theme,
};

fn regional_marginal() -> Result<()> {
    let top = PanelPath::root().marginal(MarginalRegion::Top);
    let right = PanelPath::root().marginal(MarginalRegion::Right);
    let bins = PanelDraw::function(|s: &PanelData| {
        Ok(Plot::histogram(HistogramInput::samples(s.value()?)).bins(HistogramBins::Count(5)))
    });
    let chart = Plot::marginal(
        N::new("time", [1., 3., 0., 2.]),
        N::new("value", [1., 4., 2., 3.]),
    )
    .source_rows(SourceRows::new([10, 11, 12, 13])?)
    .top(bins.clone())?
    .right(bins)?
    .theme_in(ViewTarget::members([top.clone(), right.clone()])?, Theme::science())?
    .axis_in(
        ViewTarget::panel(right.clone()),
        AxisRef::X,
        AxisOptions::new().label("count"),
    )?;

    let child = chart.get_panel(&right)?;
    child.preflight()?;
    chart.render()?;
    Ok(())
}
```

<a id="multivariate-assay"></a>
### 多变量实验：具名变量，而非任意单元

[English](../en/index.html#multivariate-assay)

![具名数值实验变量组成的独立散点矩阵](gallery/multivariate-assay/multivariate_assay.svg)

多个具名数值变量两两之间怎样一起变化？Matrix 为每一对坐标保留变量名称与单位，
用两两视图比较这些变量。它不是从矩形数组猜出的 Heatmap，也不是任意 Canvas 单元的
集合。这里的合成关联仅用于演示，不构成因果结论。

Matrix 拥有完整网格。在 Canvas 中把它作为一张整图放置；用 `facet_series` 与其他
图组合时选择自由尺度，因为整个网格没有可共享的单一测量窗。

```rust
{{#include ../../../../crates/lichtung-plot/examples/23_multivariate_assay.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 23_multivariate_assay`。
[完整源码](examples/lichtung-plot/23_multivariate_assay.rs) ·
[原尺寸 SVG](gallery/multivariate-assay/multivariate_assay.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

#### 自定义矩阵单元

`Plot::matrix_pairs(x_vars, y_vars)` 按原变量键建立有序矩形矩阵；同一键可同时
出现在两轴，1×1 矩形也有效。`PanelPath::root().matrix(x, y)` 按原键而非位置
寻址已占用单元。`corner(true)` 按位置裁切：先去掉行对角线右侧的列，再匹配键，
因此被遮罩的键对没有子图，`pair_mark` 会拒绝它。`diagonal` 不论位置选择相等
键；`upper`、`lower` 按位置对角线区分严格位于上方或下方的不等键；
`off_diagonal` 是通用二元区域回退。`pair_mark(x, y, draw)` 以原键覆盖单个已
占用单元并优先于这些规则，`clear_pair_mark(x, y)` 则恢复区域规则。若没有其他规则，
清除最后一个显式键对会恢复原生 Matrix Full 配方。

作为区域画法传入的独立 `Plot` 在父图修改 `source_rows`、`hue` 或 `group`
时保留自己的行与标识，`get_panel` 快照带局部编辑的挂载子图。投影
`PanelDraw::recipe` 绑定该单元的 `X` 与 `Y`（同键单元为 `Value`），可保存进
Full 配方；函数只在本地出图，捕获时会在实际的 `plot.matrix...` 画法路径失败。

```rust
use lichtung_plot::{
    data::{DataRole, SourceRows},
    layout::PanelPath,
    plots::MatrixMark,
    NumericValues as N, Plot, Result,
};

fn regional_matrix() -> Result<()> {
    let time = N::new("time", [1., 2., 3.]);
    let rate = N::new("rate", [2., 1., 4.]);
    let mass = N::new("mass", [3., 5., 2.]);
    let fit = Plot::line(N::new("x", [0., 4.]), N::new("y", [1., 5.]))
        .source_rows(SourceRows::new([70, 71])?);
    let chart = Plot::matrix_pairs(vec![time, rate.clone()], vec![rate, mass])
        .corner(true)
        .lower(&fit)?;
    let cell = PanelPath::root().matrix("time", "mass");
    assert_eq!(
        chart.get_panel(&cell)?.data(DataRole::X)?.source_rows().map(SourceRows::as_slice),
        Some(&[70, 71][..])
    );
    assert!(chart.clone().pair_mark("rate", "rate", MatrixMark::Blank).is_err());

    let chart = chart
        .pair_mark("time", "mass", MatrixMark::Blank)?
        .clear_pair_mark("time", "mass")?
        .source_rows(SourceRows::new([10, 11, 12])?)?;
    assert_eq!(
        chart.get_panel(&cell)?.data(DataRole::X)?.source_rows().map(SourceRows::as_slice),
        Some(&[70, 71][..])
    );
    chart.render()?;
    Ok(())
}
```
