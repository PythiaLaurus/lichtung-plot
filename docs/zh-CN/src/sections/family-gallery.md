<a id="family-walkthroughs"></a>
## 更多科学绘图讲解

[English](../en/index.html#family-walkthroughs)

这六个程序在前述工作流之外增加十八个图族面板，使用合成测量或调用者给定的示意值，
不报告研究发现。比较图元之前，先看各面板的变量及轴单位。每张图都包含所属程序的完整
源码引用，不维护另一套绘图实现。

<a id="distribution-diagnostics"></a>
### 分布诊断：形状、参照与摘要

[English](../en/index.html#distribution-diagnostics)

![同组合成测量的 Density、正态 Qq、Boxplot 与 Violin 视图](gallery/distribution-diagnostics/distribution_diagnostics.svg)

Density、Boxplot 和 Violin 使用全部三组的合成延迟。Density 突出平滑后的分布形状；
Boxplot 把各组观测压缩成摘要，Violin 则保留其密度形状。Qq 只使用 Warm hold 的
72 个观测，并采用基于四分位数的正态参考线。此处偏离参照只是描述性示意，
不是正态性检验，也不是显著性判断。

源码将样本分别绑定到这些不同图族，而不是把一个图族准备好的几何当作另一个图族的数据：

```rust
{{#include ../../../../crates/lichtung-plot/examples/18_distribution_diagnostics.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 18_distribution_diagnostics`。
[完整源码](examples/lichtung-plot/18_distribution_diagnostics.rs) ·
[原尺寸 SVG](gallery/distribution-diagnostics/distribution_diagnostics.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="estimate-comparisons"></a>
### 估计比较：先选问题，再选图元

[English](../en/index.html#estimate-comparisons)

![使用给定数值的 PointInterval、Coefficient、Dumbbell、Bar 与 HorizontalBar](gallery/estimate-comparisons/estimate_comparisons.svg)

PointInterval 展示带边界的位置估计；Coefficient 展示具名加性对比，以零表示无效应。
Dumbbell 连接前后两个位置，明确表达配对。Bar 展示保温后的绝对滴度，
HorizontalBar 则展示后减前的变化量，其零点表示无变化。各面板的问题和数量都不同，
不只是图元朝向不同。

估计、区间端点和配对位置全部由调用者提供。请按标出的单位阅读；渲染器没有估计推断模型、
计算这些区间或检验差异：

```rust
{{#include ../../../../crates/lichtung-plot/examples/19_estimate_comparisons.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 19_estimate_comparisons`。
[完整源码](examples/lichtung-plot/19_estimate_comparisons.rs) ·
[原尺寸 SVG](gallery/estimate-comparisons/estimate_comparisons.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="ordered-processes"></a>
### 有序过程：身份、路径、条件与累积

[English](../en/index.html#ordered-processes)

![重复轨迹、有序路径、条件剖面与瀑布图](gallery/ordered-processes/ordered_processes.svg)

Trajectory 保留重复单元的分组身份；LinePath 保持来源顺序，不把回环替换为普通按 x
排序的线。单轨用 `Plot::line_path(x,y)`，按实际键连接多轨用
`Plot::line_path_grouped(x,y,group)`；Python 的 `line_path` 可省略 `group=`。
Interaction 比较分类条件上的剖面；Waterfall 从显式起始总量累积有序增量。
这是四种不同的连接或顺序语义，不是四种线条样式。

合成变量及单位由示例给出。单元身份、路径顺序、条件身份和起始总量应保留在输入中，
不能要求主题或展示标签替数据重建这些含义：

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

StackedBar 与 StackedHorizontalBar 必须同时给出分类和系列身份，才能描述每个堆叠中的
组成部分。Beeswarm 使用分类行和数值观测位置。用 `Plot::beeswarm(category,value)`
取主题点色，或 `Plot::beeswarm_colored(category,value,color)` 指定完整 Color 或数值颜色变量。
Python 的 `color=` 可省略。三个面板对照组成
剖面与个体观测；连续颜色不能替代堆叠图必需的系列通道。

这些量均为合成演示。结合标注的轴和颜色图例，区分数值大小、行身份与额外的颜色测量量：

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

联合视图关注两个测量量如何一起变化，边际视图分别展示每个变量自身的分布。
Marginal 让这些视图共同对应成对的合成实验输入及其单位。图形本身不证明独立性、
因果关系，也不执行推断检验。

这里发布独立的 Marginal 图，不是通用分面配方：

```rust
{{#include ../../../../crates/lichtung-plot/examples/22_joint_measurements.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 22_joint_measurements`。
[完整源码](examples/lichtung-plot/22_joint_measurements.rs) ·
[原尺寸 SVG](gallery/joint-measurements/joint_measurements.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

用 `Plot::marginal(x, y).joint(center)?.top(top)?.right(right)?` 分别替换三个区域的画法。
按路径选区，例如 `PanelPath::root().marginal(MarginalRegion::Right)`。
按投影传入的函数会按输入顺序接收成对行：Joint 取 `X` 与 `Y`，Top 取成对 x 作为 `Value`，
Right 取成对 y 作为 `Value`。Top／Right 工厂按逻辑 `(value, statistic)` 轴编写；Right 挂载在
物理 `(statistic, value)` 轴上，因此 `axis_in` 用物理 X 编辑统计量轴、用物理 Y 编辑测量轴。
父图修改 `source_rows`／`hue`／`group` 会重建投影画法；作为区域使用的已有 `Plot`
保留自己的行与观测。`get_panel` 快照显式挂载的子图及其局部编辑和回调。Right 快照已拥有
物理 `(statistic, value)` 轴；其独立 Full 配方记录 `axis_order = "transposed"`，读取或
再次挂载时不会再次交换轴或图层。独立捕获的投影 `xy`／`samples` 配方保留非连续
`row_slots`（例如剔除一个成对行后的 `row_slots = [0, 2]`）以及原始列槽与标识；换绑仍须
提供原始长度的列，并拒绝越界槽位。若捕获内容含不可移植声明，会报告其实际原因。若希望
从新数据重新计算成对成员，请导出父图。

`theme_in`、`axis_in` 与 `overlay_with` 接受显式路径列表来批量编辑已挂载区域，每块只编辑
一次。未挂载的原生默认区（例如没有挂载子图的内置 KDE 条带、Joint 散点或对角线密度单元）
不是已挂载子图，应单独选择；控制批次混入原生默认区与已挂载区域时，会在改动任何区域前失败。
inset 的批量合同不同：一个 `target` 批次可同时选择原生默认区和已挂载区域。给 `theme_in`
传 `None` 可清除显式槽位。Full 配方把独立 `Plot` 保存为 `draw.plot`，把绑定的
`PanelDraw::recipe` 保存为 `draw.recipe`；函数只在当前进程有效，捕获时会报告实际区域画法
路径。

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

Matrix 通过两两视图比较多个具名数值实验变量。变量名称与单位使每一对坐标可解释；
它不是从矩形数组猜出的 Heatmap，也不是任意 Canvas 单元的集合。
这些合成关联用于演示，不构成因果发现。

Matrix 自己拥有完整网格，在 Canvas 中作为一张整图放置。用 `facet_series` 和其他图
组合时选择自由尺度，因为整个网格没有可共享的单一测量窗。

```rust
{{#include ../../../../crates/lichtung-plot/examples/23_multivariate_assay.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 23_multivariate_assay`。
[完整源码](examples/lichtung-plot/23_multivariate_assay.rs) ·
[原尺寸 SVG](gallery/multivariate-assay/multivariate_assay.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

`Plot::matrix_pairs(x_vars, y_vars)` 按原变量键建立有序矩形矩阵；同一键可同时出现在两轴，
1×1 矩形也有效。`PanelPath::root().matrix(x, y)` 按原键而非位置寻址已占用单元。
`corner(true)` 按位置裁切：先去掉位于行对角线右侧的列，再匹配键，因此被遮罩的键对没有子图，
`pair_mark` 会拒绝它。`diagonal` 不论位置选择相等原键；`upper`、`lower` 按位置对角线区分位于其上方或下方的
不等原键，`off_diagonal` 是通用二元画法回退。`pair_mark(x, y, draw)` 以原键覆盖单个已占用
单元并优先于这些规则，`clear_pair_mark(x, y)` 则恢复区域规则。若没有其他规则，清除最后
一个显式键对会恢复原生 Matrix Full 配方。

作为区域画法传入的独立 `Plot` 在父图修改 `source_rows`／`hue`／`group` 时保留自己的行与
标识，`get_panel` 快照带局部编辑的挂载子图。投影 `PanelDraw::recipe` 绑定该单元的
`X`／`Y`（同键单元为 `Value`）并可保存进 Full 配方；函数只在本地出图，捕获时会在实际的
`plot.matrix...` 画法路径报错。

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
