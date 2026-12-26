<a id="ndarray"></a>
## ndarray：直接绘制数组视图

[English](../en/index.html#ndarray)

![从隔列选取的源数据生成带标签响应网格](gallery/ndarray/strided_heatmap.svg)

`lichtung-plot-ndarray` 可以直接绘制 `ndarray` 视图，不必先复制成连续数组。
如果你的数据已经在 Rust 数组中，并想直接选取隔列、反向或转置的视图，就可以使用
这个适配器。它支持全部 54 个图族。例如，`Scatter::new(x, y)` 接受两个视图，
`Scatter::from_data(view, 0, 1)` 选取矩阵的前两列。有的构造器用名称区分输入，
如 `Waffle::counts` 和 `Waffle::mass`。
适配器原样重导出原生 `Plot`、`Canvas`、策略、
`kind`、`stats`、`Error` 与 `Result`；核心渲染器不依赖 ndarray。

准备印刷版时，可用 `Theme::nature().for_reading(theme::ReadingContext::Paper)?`
设置字号和线宽，用 `size_with_unit` 指定图幅。`render()?` 返回的 `Output` 支持
`publication_report(output::PublicationSpec::nature(1)?)?`，可按 89 mm 单栏宽度
[检查成品](#output)。

### 绘制带缺失值的非连续矩阵

这个合成实验在每列响应之后插入一列质量控制值。非连续视图只选择响应列，不需要先复制
成连续数组。颜色表示以零为中点的发散色阶上的 log2 fold change。一个测量值缺失，
另外两个后期响应被手动加上边框作为高亮，并不是统计判断结果。

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-values}}
```

在 `present` 网格中，`true` 表示测量存在，因此 2 h 的 Cell cycle 响应成为缺失。
独立的 `highlights` 网格用 `true` 给单元格添加边框，不影响有效性。每个单元格还
获得 101 到 116 中精确且唯一的标识，源行的标识不会在各列中重复。给网格 ID 或
高亮传值时，也可以使用按顺序排列的源列索引集合，只要选取的行列形状与网格一致。

单元格 `(r, c)` 按逻辑行优先顺序对应 x 位置 `c` 和 y 位置 `r`，第 0 行位于
顶部。坐标轴本身与显示标签是分开的：依次调用 `x_labels`、`y_labels` 和
`row_labels` 会保留此前的设置，而 `.labels(...)` 会替换整套标签策略。

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-plot}}
```

### 选择输入方式

| 输入操作 | 适用情况 |
| --- | --- |
| `Scatter::new(x.view(), y.view())` | 直接传入一维变量；数值基本类型及其 `Option` 形式会转换为 `f64`。 |
| `Scatter::from_data(table.view(), 0, 2)` | 行是观测，`usize` 选择器指向逻辑列；一次调用可以混用选择器和直接视图。 |
| `Line::from_data(table.view(), 0, [2, 1])` | 一列真实 x 与按顺序排列的多列 y；保留不等间距的 x 坐标，不用行号替代。直接多 y 输入也可以是二维视图。 |
| `LinePath::columns(x, y)` / `Scatter::cells(x, y)` | 路径逐列配对，散点逐格配对。用 `_from_data` 从表中选列。 |
| `Histogram::sample_sets(s)` / `Boxplot::sample_sets(s)` / `Violin::sample_sets(s)` | 每个 `(原键, 样本向量)` 单独保留长度。各组来自不同表时用 `sample_sets_from_data`。 |
| `LinePath::series(paths)` / `LinePath::series_from_data([("A", a.view(), 0, 1)])` | 每条路径按原键保留各自的坐标和行顺序。 |
| `Line::function((0., 2.), f)` / `Line::function_nodes_from_data(a.view(), 0, f)` / `LinePath::function((0., TAU), g)` | 在区间或 ndarray 显式求值节点上构造一元函数线与二维参数曲线，并转发 `.sampling(...)` 和 `.sample_result()`。仅 `LinePath` 接受 `.periodic(...)`。 |
| 一维 `Line::indexed(v.view())` 或 `Line::indexed_from_data(a.view(), 1)` | 每个值配原行位置。若改选 `[1]`，则保留列身份作为分组和颜色键。 |
| `Line::indexed(view2)` 及 Scatter 对应方法 | 显式使用从零开始的行位置作 x；源绑定形式可选择索引或 `..`。 |
| `Stairs::new(edges.view(), values.view())` / `Stairs::indexed(values.view())` | 绑定 `n + 1` 条单调边界与 `n` 个高度（或显式生成 `0..=n` 边）；`from_data`／`indexed_from_data` 保留源表以支持 `.baseline(...)`。 |
| `Area::new(x, v)` / `Ribbon::new(x, lo, hi)` / `FillBetween::new(x, a, b)` | 直接或通过 `from_data` 绑定同源填面图族，转发 `.baseline(...)`、`.where_true(...)`、`.condition(...)`、`.interpolate(...)` 与 `.orientation(...)`（含 `get_*`／`clear_*` 读写）。 |
| `Rugplot::new(values.view())` / `Rugplot::from_data(view, 0usize)` | 每个原始观测对应一条边缘短线，支持数值、时间与分类轴及 `.side(...)`、`.length(...)`、`.baseline(...)` 读写。 |
| `Eventplot::new(times.view())` / `Eventplot::from_data(view, 0usize)?.lane(1usize)?` / `Eventplot::sets(sets)?.line_offsets(o.view())?.line_lengths(l.view())?` | 绑定平表或异长原键事件轨（保留空轨与原键），支持独立逐轨中心 `line_offsets`、全长 `line_lengths`、`orientation` 与样式 `length`。 |
| `Dotplot::new(values.view())` / `Dotplot::bins(c.view(), n.view())` / `Dotplot::bin_edges(e.view(), n.view())` / `Dotplot::quantile_dots(p.view(), q.view())` | 绑定样本点图（`dotdensity`/`histodot`、`bin_scope`、`.quantiles(k)?`）、给定精确整数计数箱或给定等概率分位点，支持 `stack`/`weave`/`swarm`、`stack_direction`、`dot_size`、`stack_ratio` 与 `orientation`。 |
| `Timeline::new(s.view(), e.view())` / `Timeline::durations_from_data(a.view(), 0, 1)?.lane_extent(2, 3)?` | 绑定 `start`+`end` 或 `start`+`duration` 水平时间区间，支持可选分类 `.lane(...)`／`.overlap(...)`，或与之互斥的成对逐段 `.lane_extent(lo, ht)?`。 |
| `Euler::indicators(["A", "B"], flags.view())?.boundaries(g)?` | 沿用 UpSet 的布尔指标、`counts` 或 `mass` 入口。传入按键构造的 `Geometry2D` 测量已有边界，或用 `.mode(EulerMode::Venn)` 绘制示意图。用 `.stat_result()?` 读取实际面积和误差。 |
| `Upset::indicators(keys, flags.view())` / `Upset::indicators_from_data(view, [0, 1])` / `Upset::counts(...)` / `Upset::mass(...)` | 可空布尔指标输入支持 `.missing(...)`、`.weights(...)` 和按个体行投影的 `.attribute_panel(...)`。给定 `counts` 或 `mass` 时，属性子板只接受独立的 `Plot`，不能再绑定观测权重。用 `.intersection_mode(...)`、`.sort_by(...)`、`.min_intersection(...)` 和 `.max_intersections(...)` 控制展示。 |
| `Ohlc::new(t.view(), o.view(), h.view(), l.view(), c.view())` / `Ohlc::from_data(a.view(), 0, 1, 2, 3, 4)?.style(OhlcStyle::Ticks).bar_width((WidthUnit::Data, 5))?` | 在连续或时间轴上绑定开高低收蜡烛图或刻线图，按原量校验四价并支持标量或列 `bar_width`（`px`/`data`/`duration`）。 |
| `StageFunnel::new(stages.view(), values.view())` / `StageFunnel::from_data(a.view(), 0, 1)?.series(s.view())?.encoding(StageFunnelEncoding::Area)` | 以离散原键绑定有序阶段漏斗的 `stage` 与可选 `.series(...)`，转发 `.encoding(...)`、`.connectors(...)`、`.show_values(...)`、`.percent_labels(...)`、`.value_format(...)`、`.percent_format(...)` 与 `.stat_result()`。 |
| `Boxplot::columns(view2)` 及 Violin、Raincloud 对应方法 | 列名是类别，单元格是样本；普通的类别／多 y 构造器则把各列当作定位系列。 |
| `Bar::heights_from_data(view, 0usize, 1usize)?.baseline(2usize)?.bar_width((WidthUnit::Data, 3usize))?` | 按逻辑列绑定有符号高度／跨度记录、基线和宽／间隙控制；另有 `heights_from_data`、`spans_from_data`、误差／偏移形式以及 `heights_matrix`／`estimates_matrix`。 |
| `Heatmap::new(view2)` 或 `records(x, y, fill)` | 明确表示矩形或分类坐标的单元格记录，不隐式分箱。 |
| `CalendarHeatmap::new(dates, values.view())` / `CalendarHeatmap::from_data(a.view(), dates, 0usize)` | 绑定精确公历 `DateValues` 或 `TimeValues` 与数值 `values`，转发 `.week_start(...)`、`.month_borders(...)`、`.aggregate(...)`、`.timezone(...)`、`.locale(...)` 与 `.show_values(...)`。 |
| `Matrix::new(view2)` | 列是散点矩阵变量，不是热图单元；`column_labels` 只改变显示文字。 |

`Line::connection` 与 `LinePath::connection` 转发核心共用的
`plots::ConnectionTemplate`，例如
`Line::from_data(a.view(), 0, 1)?.connection(ConnectionTemplate::smoothstep())?`
或显式 `ConnectionTemplate::new([[0.25, 0.75]])?`。`Step::new` 与
`Step::from_data` 绑定有序观测阶跃系列，并通过 `.step_where(...)` 和
`.get_step_where()` 配置及读取 `Pre`、`Post` 或 `Mid`（默认 `Post`）。适配器不重排、筛选或增加行；
排序与原序合同仍由原生渲染器负责。

空选择、重复选择和越界选择会在绑定时报错。`..` 表示全部列；同质数组源需要
自动发现数值列时，请使用 `indexed_numeric_from_data` 这类具名方法。单个
ndarray 只有一种元素类型，所以数值列不会自动变成分类色；请为 `.hue(...)`、
`.group(...)`、`.series(...)` 或分面另外传入字符串视图。字符串保留原始键，
布尔值也不会被当作数值 0/1。

有效性数组与数据每一维的形状必须一致，但步长可以不同。`false` 有效性和
`Option::None` 都表示该位置缺失；明确存在的 NaN 或无穷大不会被改成缺失值。
转置、反向、Fortran 顺序存储和调用方创建的广播都按逻辑索引顺序读取。适配器不会
额外排序、过滤、填补、把数值转成字符串或在通道之间广播；科学数据验证仍由原生
渲染器完成。

### 宽表选择与源数据

宽表展开后，普通的类别、分面和观测透明度绑定按源行重复。以 `_cells` 结尾的方法
显式绑定展开后的单元格；`hue_columns`、`group_columns`、`series_columns` 和
按列生成的分面方法选择生成出的列维度。适配器不会仅凭长度相同就猜测一个向量是
按行还是按列使用。多 y `Line` 的上下界必须是匹配的列集合或矩阵，单对上下界不会
自动复用。

每次绑定只把自己用到的输入复制进快照。使用 `from_data` 时，后续选择器仍可从
借用的只读源数组中查找列；直接视图在绑定时复制，调用结束后不必继续存在。调用
`.into()` 可转换为不再借用源数据的 `Plot<kind::Family>`，之后可以修改源数组或
把图放入 Canvas。冻结的 `Output` 不会再读取源数据。绑定错误使用
`AdapterError`；终端方法返回原生错误，在组合的 `?` 工作流中可自动转换为
`AdapterError`。

### 按实测位置排列各组

用实测剂量确定每个箱体的位置。剂量列和响应列按观测行对齐。

```rust
use lichtung_plot_ndarray::Boxplot;

let boxes = Boxplot::from_data(a.view(), 0usize, 1usize)?
    .native_scale(true)
    .x_unit("mg")?;
```

### 给数组视图声明单位

用 `binding::with_unit` 给直接视图或选中的列声明单位，例如
`Histogram::new(with_unit(periods.view(), "s")?)?`。给定的箱界、箱高和独立曲线列
也可分别包装。[换单位后的分布](#distribution-units)介绍如何选择目标单位，并读取
箱宽、密度和换算后的几何。

### 给定分布与摘要

样本直方图的 `.bins(...)` 接受 `HistogramBins::width_function` 或
`HistogramBins::edges_function`。每个 `bin_scope` 对应的 `SampleView`
保留原槽位及已绑定的行 ID 和权重。`get_bins()` 只读回规则，不调用函数。

Histogram 的 `geometry(lower, upper, height, stat)` 不需要样本，直接接收给定
分箱。`geometry_from_data(source, lower, upper, height, stat)` 则从源列选择它们。
可选的 `kde(x, density)` 与 `rug(x, baseline, top)` 接收直接变量，
`kde_from_data` 与 `rug_from_data` 则把自己的源作为第一个参数；辅助输入不会
回退到分箱源。`value_dimension` 和 `height_dimension` 可分别覆盖推断出的科学
维名。

Raincloud 的 `geometry` 接收摘要（`category`、`q1`、`median`、`q3`）、
密度（`category`、`y`、`width`）和散点（`category`、`y`、`strip`）
三组给定数据，最后给出类别和数值维名。`geometry_with_hue` 在每个 category
角色后加入 hue 列，并在末尾加入 hue 维名。对应的 `_from_data` 形式先传摘要
主源，再传最多两个可选的密度与散点源。三个组件各自对齐；原始键跨组件匹配，摘要
顺序控制绘制出的分组顺序，散点透明度对应原始散点行。只有主源会保留下来供后续
查找。

样本 Histogram 的 `composite_precomputed_kde(x, y)` 快照直接传入的核密度列；
`composite_precomputed_kde_from_data(source, x, y)` 使用独立源并在快照后释放
借用。两者都不改变样本、分箱、统计量或主源，仍需显式选择 `Density`。
`Histogram::kde_overlay(KdeOverlay::MatchArea)` 和
`Histogram::kde_overlay(KdeOverlay::ExpectedBinMass)` 将样本或给定 KDE 叠层
缩放到显示直方图单位，不重新估计给定曲线；`get_kde_overlay()` 与
`clear_kde_overlay()` 读回或恢复原有密度三联图行为。未设 composite 的样本
叠层只拟合内部 KDE，不添加 rug；给定几何保留自己的可选 rug。带叠层的结果几何
属于显示读回，会被拒绝作为原始密度输入；请用其箱列与 `kde_raw` 列重建给定几何。
`Histogram::element(HistogramElement)` 与 `get_element()` 可在 `Bars`（默认）、
`Step` 与 `FrequencyPolygon` 之间切换箱体画法，不改变统计、观测成员或叠层。

样本 `Density` 转发 `.kernel(Kernel)`、`.bandwidth(Bandwidth)` 与 `.adjust(f64)`，
并提供 `get_kernel()`、`get_bandwidth()`、`get_adjust()` 读回。内置核为
Gaussian、Epanechnikov、Triangular 和 Uniform；带宽策略为 Scott、Silverman 及按源
单位给出的 `Absolute(h)`。

样本 Violin 和 Raincloud、Histogram 内部 KDE、Matrix 和 Marginal 原生密度
也提供 `.kernel(...)`、`.bandwidth(...)` 与 `.adjust(...)`。带宽回调按
各变量的原单位接收样本。自动网格在常规节点对每个拟合带宽仍提供至少
四个区间时保留这些节点；否则在样本附近按带宽加密网格，保留精确端点，
并只在空隙两端的核值均已降为零时跳过空隙。若网格在 2,048 个节点内仍无法
提供该分辨率，或支撑无法表示，准备会失败。

用 `.kernel(Kernel::function(|u| Ok(1. - u.abs())).support((-1., 1.)))`
传入自定义三角核。`get_kernel()` 借用原声明。

用 `.bandwidth(Bandwidth::function(|_| Ok(2.0)))` 按输入单位指定带宽。
函数接收与核心相同的 `SampleView`。

可在适配器上调用 `.support(lo, hi)`、`.boundary(DensityBoundary::Reflect)`、
`.support_norm(SupportNorm::WithinSupport)` 和 `.cumulative(true)`，
通过 `get_support()`、`get_boundary()`、`get_support_norm()` 和
`get_cumulative()` 在拟合前读取配置。

用 `.grid(nodes.view())?` 直接传评估点，或用 `.grid_from_data(g.view(), 0usize)?` 从另一张表取列。
样本分面时，各面板共用这些评估坐标。

按站点分行时，用 `.grid_scope(DistributionScope::by([GroupDimension::FacetRow])?)`
让同站各面板共享坐标。`.normalization(DistributionNormalization::WithinPanel)`
按各自面板计算分母。

用 `.weights(mass.view())?` 绑定与样本对齐的非负概率质量，
`.get_weights()` 读取原权重列，`.clear_weights()` 恢复等权。

### 透明度、显著性与附加图层

`estimate_status_boolean` 与 `estimate_status_categorical` 明确声明哪些估计
可用。透明度接受 [0, 1] 内的有限非空数值系数、显式 `Single` 值、固定系数
（`0.5_f64`，不同于选择器 `0usize`）、原生映射以及键控或分箱单位。数值与分类
`_map` 回调接收适配器准备的原生值；行映射在展开前只运行一次，并保留原声明。
生成列的透明度键是从零开始的源索引（直接矩阵则为局部序号），不是显示标签。独立的
`_from_data` 选择器源和结果源在调用时解析，不会与主图合并。

`elements::significance_pairwise` 与 `elements::significance_attached`（以及各
自的 `_from_data` 形式，还有 `_in_facet`、`_in_grid` 变体）绑定给定的 p 值
或类型化标记。类别／系列目标对可以包含嵌套的 `(values, present)` 输入。分面
和网格形式让每个结果留在它实际对应的面板或单元格上；原生目标或标记标量会显式
广播，其余输入按结果数量对齐，不受观测行数限制。这些辅助函数返回可复用的原生
标注；绘图器不执行检验，也不校正 p 值。

独立的 `PointLayerAdapter` 与 `BarPointLayerAdapter` 只绑定各自的源和记录数量。
用 `.facet(cell)` 或 `.target(target)` 指定整层去向，用 `.split(field)` 或
`.split_grid(row, column)` 从本层自己的源或直接值分配逐点的原始键，再用
`get_target()` 或 `get_split()` 读回设置。手写矢量与光栅声明使用
`elements::LayerAdapter` 与 `elements::pixel_data_components`
（`[height, width]` 行主序网格）；`PlotAdapter` 则通过 `point_size`、
`line_width`、`point_color_numeric`、`point_color_categorical` 与
`point_color_components` 绑定通道数据。

自定义统计量的输入列用
`LayerAdapter::from_data(a.view(), layer)?.x(0usize)?.y(1usize)?.stat(stat)?`
绑定。`layer` 内各个元素用 `after_stat` 选输出字段。用 `get_stat()` 查看声明，
用 `stat_result()` 单独计算；要读取图中实际使用的值，把绑定后的 `bound` 传给
`drawing.add(bound)?.render_with_results()`。

用 `.weights(2usize)?.stat(Stat::count_points())?` 统计重合点的权重。
按坐标和质控标志共同去重时用 `.compare_key((qc.view(), present.view()))?.stat(Stat::unique_rows())?`。
代表行的槽号按输入的逻辑行序确定。数值 `.weights(...)` 仍表示 case 质量；精确
频数用 `.frequency_weights(2usize)?`，它在任何浮点转换前选择整数列。独立重抽样
键用 `.sampling_units(3usize)?` 绑定；`get_weights()`、`get_weight_kind()` 与
`get_sampling_units()` 读取原绑定。自定义 `Stat::function` 通过
`group.integer(DataRole::Weights)` 读取精确频数，通过
`group.axis(DataRole::SamplingUnits)` 读取键。

`Stat::percentiles([0., 50., 100.])?` 与 `Stat::percentiles_count(5)?` 采用同一绑定：用
`.y(1usize)` 绑定观测列，可选用 `.weights(2usize)` 绑定数值质量或用
`.frequency_weights(2usize)` 绑定精确频数，还可选 `.hue(...)`／`.group(...)`，
不要求绑定 `x`。再用 `after_stat` 选择 `PercentileField::Percentile`／
`PercentileField::Y`。百分位拒绝 `sampling_units` 与 `compare_key`。

### 分面、边际图、矩阵与插图

把绑定后的适配器直接传给 `Plot::facet_series(panels, layout)`。需要混用图族时，
使用 `[(&str, &dyn layout::FacetPlotSource); 2]`，例如并排显示两个站点。返回的
`Faceted` 会按逻辑视图顺序复制选中的值，所以原数组离开作用域后仍然可以绘图。

`Marginal::new(x, y)` 与 `Marginal::from_data(source, x, y)` 接受
`.joint(draw)?`、`.top(draw)?` 与 `.right(draw)?`，可传入适配器或核心
`PanelDraw`、普通函数，或按值／借用传入的原生 `Plot`。Joint 接收 X 和 Y；
Top 接收成对的 x 作为 `Value`；Right 接收成对的 y 作为 `Value`，绘制时统计量
在物理 X 轴、测量值在物理 Y 轴。修改 `source_rows`、`hue` 或 `group` 会
重新生成投影画法，而已有的 `Plot` 保留自己的行。`panel_draw(region)` 读取
生效的声明，`get_panel(&PanelPath::root().marginal(MarginalRegion::Right))?`
则返回已挂载子图的快照。

`Matrix` 与 `MappedMatrix` 适配器也可绑定科学区域：`diagonal(mark)?`、
`off_diagonal(mark)?`、`lower(mark)?`、`upper(mark)?` 与
`pair_mark(x, y, mark)?` 使用原始类型化 `RawKey`；`MappedMatrix` 还提供可
报错的 `corner(bool)?`、`clear_pair_mark(x, y)?`、`panel_draw(&path)` 与
`get_panel(&path)`。标记可以是本适配器的 `MatrixMark`（`Blank`、`Pair`
或 `Draw`）、`PanelDraw`、普通函数、原生或适配器图，或核心 `MatrixMark`。
适配器 `PanelDraw` 上的附加字段（如 `.numeric(alias, column)`）只在 Matrix
观测域上绑定一次；观测标识只由父图提供。修改 `source_rows`、`hue` 或
`group` 时只重算受影响的投影子图，独立图保留自己的行。Full 捕获会记录规则、
附加字段和原始选择器；函数标记会在对应的规则路径处捕获失败。

`PlotAdapter::inset` 与 `PlotAdapter::inset_with(child, rect, InsetOptions)`
可复制按值或引用传入的精确图族子图，同时保留父适配器的图族、查找上下文与绑定
元数据。
核心 `InsetOptions` 在适配器根导出，`coordinates::AxisWindow2D` 提供有类型的
源窗口。

### 读取有类型的 SI 量

为 `lichtung-plot-ndarray` 启用 `uom` 特性，并在应用中添加同一版本的 `uom`
0.38.0。`binding::uom_values` 可以读取 uom 全部 117 种具名 SI 量，包括
`f32`／`f64`、非连续视图和可空元素，并按原存储单位保存为快照。例如，uom
用字节保存信息量；转换快照或在图上设置目标单位，就能按位显示。

```rust
use lichtung_plot_ndarray::{binding::uom_values, Result};
use uom::si::{f32::Information, information::bit};

fn main() -> Result<()> {
    let sizes = [Information::new::<bit>(12.), Information::new::<bit>(24.)];
    let bytes = uom_values("payload", &sizes)?;
    assert_eq!(bytes.get(0), Some(Some(1.5)));
    assert_eq!(bytes.converted("bit")?.get(0), Some(Some(12.)));
    Ok(())
}
```

运行 `cargo run --locked --offline -p lichtung-plot-ndarray --example strided_heatmap`。
示例无需输出参数；可用一个可选目录重定向两份 SVG，目录不存在时会自动创建。两份
SVG 都来自同一个冻结的原生 `Output`。

[可选择文字 SVG](gallery/ndarray/strided_heatmap_text.svg) ·
[完整源码](examples/lichtung-plot-ndarray/strided_heatmap.rs) ·
[绘图接口文档](https://docs.rs/lichtung-plot-ndarray/latest/lichtung_plot_ndarray/index.html) ·
[返回数据与表格](#data)
