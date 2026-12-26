<a id="family-walkthroughs"></a>
## 更多科学绘图讲解

[English](../en/index.html#family-walkthroughs)

下面六篇讲解用合成或调用者给定的数值探讨具体的科学问题。每节先说明要回答的问题，再解释
各面板怎样阅读、该替换哪些输入，并附上每张图的完整可运行程序。

<a id="distribution-diagnostics"></a>
### 分布诊断：形状、参照与摘要

[English](../en/index.html#distribution-diagnostics)

![同组合成测量的 Density、正态 Qq、Boxplot 与 Violin 视图](gallery/distribution-diagnostics/distribution_diagnostics.svg)

三组样品保存条件在形状、离散程度和尾部上有何不同？密度图、箱线图和提琴图都使用
同一组合成测定延迟数据，共三种条件：Fresh、Cold hold 和 Warm hold，每组 72 个
观测，合计 216 个。Q-Q 面板只使用 Warm hold 的 72 个观测。

- **A - 密度图**为每种条件画一条平滑密度曲线，用来比较峰值、宽度和重叠程度。
- **B - 正态 Q-Q 图**把 Warm hold 的样本分位数与理论标准正态分位数对照，并画出
  基于四分位数的参照线。点大致沿直线排列，说明分布形状接近正态；系统性的弯曲或
  尾部偏离在这里只是描述，不是正态性检验或显著性判断。
- **C - 箱线图**概括三组的中位数和四分位数，并用抖动散点显示每一个观测。
- **D - 提琴图**把同一组分组的测量画成镜像密度，并附上紧凑摘要和抖动散点，便于
  在不止看箱体的情况下比较分布形状。

```rust
{{#include ../../../../crates/lichtung-plot/examples/18_distribution_diagnostics.rs:example}}
```

每个面板都把样本绑定到对应的图族。换成自己的数据时，分组视图替换三组样本数据，
Q-Q 面板替换 Warm hold 样本。

一维经验累计分布使用 `Plot::ecdf(samples)`，可带有限非负权重，并选择
`EcdfTail::{AtOrBelow, Above, AtOrAbove}`、`EcdfStat::{Proportion, Count, Percent}`
和明确的 `DistributionNormalization` 总体。相同值合并为一次跳跃并保留全部来源成员；
严格上尾 `X > x` 的比例为 `(W - C(x)) / D`，其中 `W` 为本组总质量，
`C(x)` 为本组小于或等于 `x` 的质量，`D` 为所选分母。其他尾部选项与结果字段见
[Python 的 ECDF 用法](#py-ecdf)。

运行 `cargo run --locked --offline -p lichtung-plot --example 18_distribution_diagnostics`。
[完整源码](examples/lichtung-plot/18_distribution_diagnostics.rs) ·
[原尺寸 SVG](gallery/distribution-diagnostics/distribution_diagnostics.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="estimate-comparisons"></a>
### 估计比较：先选问题，再选图元

[English](../en/index.html#estimate-comparisons)

![使用给定数值的 PointInterval、Coefficient、Dumbbell、Bar 与 HorizontalBar](gallery/estimate-comparisons/estimate_comparisons.svg)

每个面板比较的到底是什么量？这五个面板使用 Low carbon、Reference 和 Enriched
三种处理的给定合成摘要：

- **A - PointInterval** 显示保温后的滴度估计（42、56、68 mg/L）及其给定区间。
- **B - Coefficient** 显示相对 Reference 条件的具名加性对比：Low carbon 为 -14，
  Enriched 为 +12，Long hold 为 -6 mg/L。零线表示与参照没有差异。
- **C - Dumbbell** 用连接线把每种介质的保温前位置与保温后位置配对，直接呈现前后变化。
- **D - Bar** 用从零开始的竖向柱形展示与 A 相同的保温后绝对滴度估计及给定边界。
- **E - HorizontalBar** 展示保温后减保温前的变化量（4、2、7 mg/L）及其给定区间。
  这里的零表示没有变化，而不是浓度的物理基线。

五个面板不仅在图形方向上有别，回答的问题和展示的数量也不同。所有估计、区间端点和
配对位置都由调用者给定。绘图器既不拟合模型，也不计算这些区间，更不检验差异。

```rust
{{#include ../../../../crates/lichtung-plot/examples/19_estimate_comparisons.rs:example}}
```

换成自己的结果时，替换各面板的给定估计与边界，并让标注的单位与传入数值保持一致。

运行 `cargo run --locked --offline -p lichtung-plot --example 19_estimate_comparisons`。
[完整源码](examples/lichtung-plot/19_estimate_comparisons.rs) ·
[原尺寸 SVG](gallery/estimate-comparisons/estimate_comparisons.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="ordered-processes"></a>
### 有序过程：分组、路径、条件与累积

[English](../en/index.html#ordered-processes)

![重复轨迹、有序路径、条件剖面与瀑布图](gallery/ordered-processes/ordered_processes.svg)

什么时候顺序会改变图形的含义？这四条合成过程记录各自以不同方式利用顺序：

- **A - Trajectory** 画出四个反应器在相同六个采样时刻（0 到 30 分钟）的溶解氧。
  反应器标签是数据的一部分，因此每个反应器保留一条独立曲线，而不是把所有读数
  平均成一条线。
- **B - LinePath** 跟随一次升温又降温的循环。温度从 20 °C 升到 36 °C 再回到
  20 °C，溶解氧先下降后回升。路径按输入行顺序连接，回到先前温度时形成回环；
  若按 x 排序，这个回环就会被破坏。
- **C - Interaction** 比较低流量和高流量曝气在 Pre-pulse、Pulse、Recovery 三个
  条件下的溶解氧剖面。估计值及上下界均由调用者提供，边界只作示意，图形不执行
  交互作用检验。
- **D - Waterfall** 从显式的 140 mg 氧气总量出发，依次叠加 -38、+32、-6、+18 mg
  的有符号转移量，最终到达 146 mg。

分组标签、路径顺序、条件标签和起始总量都必须保留在输入数据中；主题和显示标签不能
替数据重新建立这些含义。单条路径用 `Plot::line_path(x, y)`，按组分别连接的路径用
`Plot::line_path_grouped(x, y, group)`；Python 的 `line_path` 可接受可选的
`group=` 绑定。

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

部分如何组成整体，与单独观测有何不同？三个面板使用合成处理过程中的溶解碳测量：

- **A - StackedBar** 展示 Inlet、Midpoint、Outlet 三个阶段的溶解碳绝对浓度
  （50、37、24 mg C/L），每根柱分成 Sugars、Amino acids、Organic acids。
  堆叠表示的是绝对量，不是百分比。
- **B - StackedHorizontalBar** 核算一个 1 L 入口等分样品中的碳去向：26 mg C
  留在系统中，24 mg C 随出水离开，合计为最初存在的 50 mg C；每项仍按同样的三种
  碳组分拆分。
- **C - Beeswarm** 在溶解碳轴上显示每个阶段各 32 个等分样品，阶段是分类行，
  点的颜色表示另一项连续测量——254 nm 吸光度（AU）。它展示堆叠总量掩盖的个体
  差异。

`Plot::stacked_bar` 和 `Plot::stacked_horizontal_bar` 除了类别列，还需要一列
组成／系列标签来区分每段。`Plot::beeswarm(category, value)` 用主题颜色画点；
`Plot::beeswarm_colored(category, value, color)` 接受固定 `Color` 或数值颜色
变量，Python 的 `color=` 可省略。连续颜色不能替代堆叠图必需的系列通道。

```rust
{{#include ../../../../crates/lichtung-plot/examples/21_composition_profiles.rs:example}}
```

这些量都是合成演示。请结合标注的轴和颜色图例，区分数值大小、处理阶段以及额外的
颜色变量。

运行 `cargo run --locked --offline -p lichtung-plot --example 21_composition_profiles`。
[完整源码](examples/lichtung-plot/21_composition_profiles.rs) ·
[原尺寸 SVG](gallery/composition-profiles/composition_profiles.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

<a id="joint-measurements"></a>
### 联合测量：关系及其边际分布

[English](../en/index.html#joint-measurements)

![带原生边际展示的成对合成实验测量](gallery/joint-measurements/joint_measurements.svg)

两个测量量怎样一起变化，各自又是怎样分布的？本例使用 96 个合成等分样品，x 轴是
酶活（U/mL），y 轴是产物滴度（mg/L），生成时带有正相关和噪声。中央散点图展示两者
的联合关系；顶部密度图沿 x 轴概括酶活分布，右侧密度图沿 y 轴概括产物滴度分布。
三个视图使用同一组成对行，因此缺少任一测量的行会同时从散点图和两个边际图中排除。
这种模式只作描述：图形本身不证明独立性、因果关系，也不给出推断结论。

```rust
{{#include ../../../../crates/lichtung-plot/examples/22_joint_measurements.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 22_joint_measurements`。
[完整源码](examples/lichtung-plot/22_joint_measurements.rs) ·
[原尺寸 SVG](gallery/joint-measurements/joint_measurements.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

#### 自定义边际区域

用 `Plot::marginal(x, y).joint(center)?.top(top)?.right(right)?` 可以替换三个默认
画法中的任意一个。按路径选区，例如
`PanelPath::root().marginal(MarginalRegion::Right)`。画法可以是适配器或核心
`PanelDraw`、普通函数，也可以按值或借用传入原生 `Plot`。

普通函数按输入顺序接收成对行，封装成 `PanelData`：

- **Joint** 接收 `X` 和 `Y`。
- **Top** 接收成对的 x 作为 `Value`，沿画面横轴绘制。
- **Right** 接收成对的 y 作为 `Value`，沿画面纵轴绘制。

在 Right 面板上，横轴（物理 X）是统计量轴，例如计数、密度，Q-Q 图中则是理论分位数；
纵轴（物理 Y）是测量值轴。用 `axis_in` 配合 `AxisRef::X` 修改统计量或参照轴，
配合 `AxisRef::Y` 修改测量轴。对 Q-Q 图来说，横轴是理论正态分位数，纵轴是观测值。
Top 面板和 Matrix 的单变量单元格则把观测值放在物理 X 轴上。

父图修改 `source_rows`、`hue` 或 `group` 时，投影函数和适配器画法会重新生成；
作为区域画法传入的独立原生 `Plot` 则保留自己的行和标识。`get_panel` 会返回
显式挂载子图的快照，其中包含它的局部编辑和回调。独立导出的 Full 配方在需要时把
`axis_order = "transposed"` 记录下来，例如 Right 直方图或 Top Q-Q 图；重新挂到
同一侧时会保留物理轴和图层。独立的投影 `xy` 或 `samples` 配方会通过
`row_slots` 记住非连续的原始行（例如排除一个成对行后得到
`row_slots = [0, 2]`），并保留原始输入列的位置和观测标识；换绑数据时仍须提供原始
长度的列，且会拒绝越界的位置。若声明无法被捕获，错误会说明实际原因。如果换了新数据后需要
重新计算哪些行构成配对，请改为导出父图。

`theme_in`、`axis_in` 和 `overlay_with` 可以接收显式的路径列表，对每个选中的
已挂载区域各编辑一次。未挂载的原生默认区域（例如内置核密度条带、中央散点或对角线
密度格）不属于这组已挂载区域：请单独选择它；如果一批请求同时混入已挂载区域和原生
默认区域，会在改动任何内容前失败。插图的批处理规则不同：同一个 `target` 批次
可以同时包含原生默认区域和已挂载画法。给 `theme_in` 传 `None` 可清除显式主题。
Full 捕获会把独立 `Plot` 记作 `draw.plot`，把绑定的 `PanelDraw::recipe` 记作
`draw.recipe`；普通函数只在当前进程内有效，所以捕获时会报告它实际所在的区域
画法路径。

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

多个具名数值变量两两之间怎样一起变化？这个合成实验在同一批 96 个等分样品上测量
四个变量：Activity（U/mL）、Titer（mg/L）、Residual glucose（g/L）和 pH（无量纲）。
Matrix 把变量同时放在两个轴上：对角线单元格显示每个变量自身的密度，非对角线单元格
显示两两散点图，并保留变量名称和单位。它不是从矩形数组推断出的热图，也不是任意
Canvas 单元格的拼贴。这里的合成关联只用于演示，不构成因果结论。

Matrix 本身就是一张完整网格图。在 Canvas 中把它作为一个图块放置；若用
`facet_series` 与其他图组合，请选择自由尺度，因为整个网格没有可共享的单一测量窗。

```rust
{{#include ../../../../crates/lichtung-plot/examples/23_multivariate_assay.rs:example}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 23_multivariate_assay`。
[完整源码](examples/lichtung-plot/23_multivariate_assay.rs) ·
[原尺寸 SVG](gallery/multivariate-assay/multivariate_assay.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)

#### 自定义矩阵单元

`Plot::matrix_pairs(x_vars, y_vars)` 按变量的原始键建立有序矩形矩阵；同一个键可
同时出现在两个轴上，1×1 的矩阵也有效。`PanelPath::root().matrix(x, y)` 按原始
变量键而不是屏幕位置寻址已占用的单元格。`corner(true)` 按位置遮罩：先去掉行
对角线右侧的单元格，再匹配键，所以被遮住的键对没有子单元格，`pair_mark` 会拒绝
它。`diagonal` 不论位置选择键相等的单元格；`upper` 和 `lower` 按键在位置
对角线上方还是下方区分不相等的键；`off_diagonal` 是其余二元单元格的通用规则。
`pair_mark(x, y, draw)` 优先于这些规则，覆盖一个已占用的原始键对；
`clear_pair_mark(x, y)` 则移除覆盖，让它重新遵循区域规则。若没有其他规则，清除
最后一个显式键对会恢复原生 Matrix Full 配方。

作为区域画法传入的独立 `Plot` 在父图修改 `source_rows`、`hue` 或 `group`
时保留各自的数据行和标识；`get_panel` 返回带局部编辑的挂载子图快照。投影
`PanelDraw::recipe` 会绑定该单元格的 `X` 与 `Y`（键相等的单元格用
`Value`），并可写入 Full 配方；普通函数只在本地渲染，捕获时会在实际的
`plot.matrix...` 画法路径失败。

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
