<a id="polars"></a>
## Polars：直接绘制数据列与 Series

[English](../en/index.html#polars)

![从可空 Polars 数据框转换得到的分组合成观测](gallery/polars/grouped_observations.svg)

`lichtung-plot-polars` 可以直接绘制 Polars 即时 `DataFrame` 中的列，也可以使用
借用的 `Series`／`Column`。`Scatter::from_data(frame, "x", "y")` 会保留数据框，
供之后的 `.hue("condition")` 等查找使用；`Scatter::new(&x, &y)` 则直接绑定变量，
不隐含数据表。两者都返回精确图族的 `PlotAdapter`，并重导出原生渲染接口。适配器
使用 `polars-core` 0.55.2；版本匹配的 `polars` 主包与之共享类型。核心渲染器不
依赖 Polars。

准备印刷版时，可用 `Theme::nature().for_reading(theme::ReadingContext::Paper)?`
设置字号和线宽，用 `size_with_unit` 指定图幅。`render()?` 返回的 `Output` 支持
`publication_report(output::PublicationSpec::nature(1)?)?`，可按 89 mm 单栏宽度
[检查成品](#output)。

### 绘制可空观测数据

这个合成示例把两段响应数据拼成一个 12 行的数据框：其中 Baseline 和 Stimulated
各在 0.2 到 3.2 µM 浓度上各有六个样本。Baseline 有一项响应缺失。样本标识对应原始
观测，与当前所在位置无关：

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:chunked-values}}
```

散点图按条件比较响应，颜色区分 Baseline 与 Stimulated。在每个浓度下，Stimulated
响应都高于 Baseline；Baseline 缺少读数的地方留下空隙，后面的点不会向前挪位。绑定
保留全部输入行，由原生散点准备阶段决定哪些观测可以绘制；适配器不会过滤或重新编号
源数据。

绑定会把选中的列值复制进适配器，但继续使用源绑定方法时仍会借用数据框。示例用
`.into()` 转成独立的 `Plot<kind::Scatter>` 来结束这次借用，在发布前丢弃数据框，
并用同一个冻结的 `Output` 写出两份 SVG：

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:observation-plot}}
```

### 支持的列与数据类型

| 通道或数据类型 | 行为 |
| --- | --- |
| 数值坐标、样本、估计值或区间边界 | 有符号和无符号 8/16/32/64/128 位整数以及 Float16/32/64 都按普通浮点舍入转换为 `f64`，不要求能被精确表示。 |
| `.hue("condition")` 等分类角色 | String、Categorical 或 Enum，使用精确字符串标签而不是字典码。原生顺序是首次出现的顺序，不采用 Enum 声明顺序。 |
| 布尔热图高亮 | 布尔真、假或空值，不隐式转换为数值或字符串。 |
| 未指定类型的 Null | 按数值、分类或布尔角色选取时，得到与数据框等长的全空快照；轨迹的 x 列含义不明时，需要使用显式轴构造器。 |
| `.source_rows("sample_id")` | 整数标识先按 `usize` 精确检查，再检查唯一性；空值、负数、越界值或非整数都会报错。 |
| 热图／矩阵列选择 | 按顺序选择字面字段；`..` 表示全部字段，不是自动筛选数值列。`Matrix::numeric_from_data` 显式发现受支持的数值字段。 |
| 时间、十进制定点数、二进制、嵌套、对象和未知数据类型 | 不做隐式解释，空列也不例外。请在调用方显式转换或先声明单位。 |

转换会读取每个数据块，并遵守切片列的 validity 偏移。重复的标量列按数据框的逻辑
行数展开，不把只有单个元素的底层 Series 当作整列；完整物化一列可能分配内存并填充
Polars 内部缓存。受支持类型的空列和全空列保持为空或全空。明确存在的 NaN、无穷大
和带符号零都是有效值，不是空值。之后修改源数据或重新分块，不会改变已经返回的快照。

字段名与原始键不修剪，也不自动改写成易读文字。未出现的字典级别不会变成额外行；若
需要精确控制渲染顺序，请对实际出现的类别显式使用 `CategoryOrder::explicit`。转换
不做排序、删行、填补、聚合、字符串解析，也不执行延迟查询或输入输出操作。错误会
保留 Polars 或原生来源；无效样本标识会指向当前逻辑行位置，不去猜测原始标识。

### 选择列与变量

| 显式操作 | 含义 |
| --- | --- |
| `Line::from_data(&frame, "time", ["b", "a"])` 及 Scatter、样本分布对应形式 | 保留真实的 x 或类别以及所选变量的顺序；列标签用于原生分组、着色或定位系列。直接多 y 调用接受有序借用的 Series／Column 集合。 |
| `LinePath::columns(x, y)` / `Scatter::cells(x, y)` | 路径逐列配对，散点逐格配对。用 `_from_data` 从表中选列。 |
| `Histogram::sample_sets(s)` / `Boxplot::sample_sets(s)` / `Violin::sample_sets(s)` | 每个 `(原键, 样本向量)` 单独保留长度。各组来自不同表时用 `sample_sets_from_data`。 |
| `LinePath::series(paths)` / `LinePath::series_from_data([("A", &a, "time", "value")])` | 每条路径按原键保留各自的坐标和行顺序。 |
| `Line::function((0., 2.), f)` / `Line::function_nodes_from_data(&frame, "t", f)` / `LinePath::function((0., TAU), g)` | 在区间或 Polars Series／DataFrame 显式求值节点上构造一元函数线与二维参数曲线，并转发 `.sampling(...)` 和 `.sample_result()`。仅 `LinePath` 接受 `.periodic(...)`。 |
| `Line::indexed(&series)` 或 `Line::indexed_from_data(&frame, "a")` | 单个响应按从零开始的行位置排列。若改选 `["a"]`，则保留列身份作为分组和颜色键。 |
| `Line::indexed_from_data(&frame, ["a", "b"])` 及 Scatter 对应方法 | 用行位置作 x；`indexed_numeric_from_data` 按模式顺序发现受支持的数值列。 |
| `Stairs::from_data(&frame, &edges, "h")?.baseline("b")?.fill(true)` / `Stairs::indexed_from_data(&frame, "h")` | 绑定 `n + 1` 条单调边界（或显式生成 `0..=n` 边）与 `n` 个数据框高度，可选共享 `.baseline(...)`。 |
| `Area::from_data(&frame, "x", "v")` / `Ribbon::from_data(&frame, "x", "lo", "hi")` / `FillBetween::from_data(&frame, "x", "a", "b")` | 从数据框（或直接通过 `new`）绑定同源填面图族，转发 `.baseline(...)`、`.where_true(...)`、`.condition(...)`、`.interpolate(...)` 与 `.orientation(...)`。 |
| `Rugplot::from_data(&frame, "value")?.side(AxisSide::Bottom)` | 从数据框列为每个原始观测绘制边缘短线，支持数值、时间与分类轴以及 `.side(...)`、`.length(...)`、`.baseline(...)`。 |
| `Eventplot::from_data(&frame, "time")?.lane("lane")?` / `Eventplot::sets(sets)?.line_offsets(&o)?.line_lengths(&l)?` | 绑定平表或异长原键事件轨（保留空轨与原键），支持独立逐轨中心 `line_offsets`、全长 `line_lengths`、`orientation` 与样式 `length`。 |
| `Dotplot::from_data(&frame, "value")` / `Dotplot::bins_from_data(&frame, "c", "n")` / `Dotplot::bin_edges(&e, &n)` / `Dotplot::quantiles_from_data(&frame, "p", "q")` | 绑定样本点图（`dotdensity`/`histodot`、`bin_scope`、`.quantiles(k)?`）、给定精确整数计数箱或给定等概率分位点，支持 `stack`/`weave`/`swarm`、`stack_direction`、`dot_size`、`stack_ratio` 与 `orientation`。 |
| `Timeline::from_data(&frame, "s", "e")?.lane("lane")?` / `Timeline::durations_from_data(&frame, "s", "dt")?.lane_extent("lo", "ht")?` | 从数据框列绑定 `start`+`end` 或 `start`+`duration` 水平时间区间，支持分类 `.lane(...)`／`.overlap(...)` 或与之互斥的成对逐段 `.lane_extent("lo", "ht")?`。 |
| `Euler::indicators_from_data(&frame, ["A", "B"])?.weights("w")?` | 沿用 UpSet 的布尔指标、`counts` 或 `mass` 入口。传入按键构造的 `Geometry2D` 测量已有边界，或用 `.mode(EulerMode::Venn)` 绘制示意图。用 `.stat_result()?` 读取实际面积和误差。 |
| `Upset::indicators_from_data(&frame, ["A", "B"])?.weights("w")?.attribute_panel(...)` | 数据框中的可空布尔指标列可绑定观测权重，并按个体行投影属性子板。给定 `counts` 或 `mass` 时，属性子板只接受独立的 `Plot`，不能再绑定观测权重。 |
| `Ohlc::from_data(&frame, "t", "o", "h", "l", "c")?.style(OhlcStyle::Ticks).bar_width((WidthUnit::Duration, "w"))?` | 从数据框列绑定开高低收蜡烛图或刻线图，按原量校验四价并支持标量或列 `bar_width`（`px`/`data`/`duration`）。 |
| `StageFunnel::from_data(&frame, "stage", "value")?.series("channel")?.encoding(StageFunnelEncoding::Area)` | 从数据框列以离散原键绑定有序阶段漏斗的 `stage` 与可选 `.series(...)`，转发 `.encoding(...)`、`.connectors(...)`、`.show_values(...)`、`.percent_labels(...)`、`.value_format(...)`、`.percent_format(...)` 与 `.stat_result()`。 |
| `Boxplot::columns_from_data(&frame, ["a", "b"])` 及 Violin、Raincloud 对应方法 | 列标签是类别，单元格是样本；`numeric_columns_from_data` 显式发现数值列。 |
| `Bar::heights_from_data(&frame, "x", "h")?.baseline("b")?.bar_width((WidthUnit::Data, "w"))?` | 按数据框字段绑定有符号高度／跨度、基线和宽／间隙控制；`heights_matrix_from_data(&frame, "cat", ["u", "v"])` 与 `estimates_matrix_from_data` 绑定有序矩阵列。 |
| `Heatmap::from_data(&frame, ["a", "b"])?.row_labels("sample")?` | 矩形数据加上独立的行显示标签；`records_from_data` 则绑定分类坐标的单元格记录。 |
| `CalendarHeatmap::from_data(&frame, "date", "value")?.week_start(WeekStart::Monday)` | 从 Polars `Date` 或带时区 `Datetime` 列与数值列构建公历日历热图，转发 `.week_start(...)`、`.month_borders(...)`、`.aggregate(...)`、`.timezone(...)`、`.locale(...)` 与 `.show_values(...)`。 |
| `Matrix::from_data(&frame, ["b", "a"])?.column_labels(["B", "A"])?` | 有序散点矩阵变量及独立显示标签，不从矩形数据推断热图。 |

`Line::connection` 与 `LinePath::connection` 转发核心共用的
`plots::ConnectionTemplate`；例如
`Line::from_data(&frame, "year", "rank")?.group("team")?.hue("team")?.connection(ConnectionTemplate::smoothstep())?`
在各队内按年份排序后，用平滑模板连接相邻观测。显式双列模板使用
`ConnectionTemplate::new`。`Step::new` 与 `Step::from_data` 绑定有序观测阶跃系列，
并通过 `.step_where(...)` 和 `.get_step_where()` 配置及读取 `Pre`、`Post` 或
`Mid`（默认 `Post`）。适配器不重排、丢弃或增加行，排序和原序规则由原生核心负责。

空选择、重复选择和缺失列在绑定时报错；用 `..` 选择全部字段不会悄悄跳过元数据。
自动发现数值列时跳过未指定类型的 Null 列，显式按数值选择时则把它读成全空值。
源字段名始终代表数据本身；直接集合中的条目按局部位置区分，提供的名称只作为显示
标签；重复显示名仍由原生碰撞检查处理，不会悄悄合并或改名。

宽表和网格按逻辑行优先展开。普通 hue、group、series、分面和观测透明度绑定按源行
重复取值；以 `_cells` 结尾的方法即使长度碰巧相同，也显式绑定展开后的单元格。
生成列的角色和分面方法显式选择生成出的列维度，不依赖某个魔法保留字段名。单元格的
唯一标识不能靠重复行标识得到。网格高亮和标识输入必须逐维匹配；如果数据已经
展平，可直接传入原生 `BooleanValues` 或 `SourceRows`。高亮真值只添加边框，与
空值有效性互相独立。多 y 折线的上下界需要匹配的列集合。分别设置 x、y 与
行标签时会保留先前设置；`.labels(...)` 替换完整原生标签策略，不会恢复旧别名。

### 按实测位置排列各组

用实测剂量确定每个箱体的位置。剂量列和响应列按观测行对齐。

```rust
use lichtung_plot_polars::Boxplot;

let boxes = Boxplot::from_data(&df, "dose", "response")?
    .native_scale(true)
    .x_unit("mg")?;
```

### 单位与给定分布

用 `binding::with_unit` 给选中的列声明单位，例如
`Histogram::from_data(&frame, with_unit("period", "s")?)?`。给定的箱界、箱高和
独立曲线列也可分别包装。[换单位后的分布](#distribution-units)介绍目标单位、箱宽、
密度与换算后的几何。

样本直方图的 `.bins(...)` 接受 `HistogramBins::width_function` 或
`HistogramBins::edges_function`。每个 `bin_scope` 对应的 `SampleView`
保留原槽位及已绑定的行 ID 和权重。`get_bins()` 只读回规则，不调用函数。

Histogram 的 `geometry(lower, upper, height, stat)` 直接接收给定分箱，
`geometry_from_data(source, lower, upper, height, stat)` 则从源列选择它们。可按需
添加直接传入的 `kde(x, density)` 与 `rug(x, baseline, top)`，或用
`kde_from_data`、`rug_from_data` 并把自己的源作为第一个参数。辅助源不会回退
到分箱源。`value_dimension` 和 `height_dimension` 分别覆盖推断出的科学维名。

Raincloud 的 `geometry` 接收摘要（`category`、`q1`、`median`、`q3`）、
密度（`category`、`y`、`width`）和散点（`category`、`y`、`strip`）
列，再给出类别和数值维名。`geometry_with_hue` 在每个 category 角色后加入 hue 列，
并在末尾加入 hue 维名。对应的 `_from_data` 形式先传摘要主源，再传最多两个可选的
密度与散点源。三个组件各自对齐；原始键跨组件匹配，摘要顺序决定绘制出的分组顺序，
散点透明度对应原始散点行。只有摘要主源会保留给后续查找。科学维名与显示标题彼此
独立。

样本 Histogram 的 `composite_precomputed_kde(x, y)` 绑定直接核密度列，
`composite_precomputed_kde_from_data(frame, x, y)` 则使用独立数据框并在快照后
释放。样本、分箱、统计量以及主表查找保持不变，仍需显式选择 `Density`。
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

用 `.grid(&nodes)?` 直接传评估点，或用 `.grid_from_data(&g, "position")?` 从另一张表取列。
样本分面时，各面板共用这些评估坐标。

按站点分行时，用 `.grid_scope(DistributionScope::by(["site"])?)`
让同站各面板共享坐标。`.normalization(DistributionNormalization::WithinPanel)`
按各自面板计算分母。

用 `.weights("mass")?` 绑定与样本对齐的非负概率质量，
`.get_weights()` 读取原权重列，`.clear_weights()` 恢复等权。

### 透明度、显著性与附加图层

状态方法显式映射布尔或分类可用性；缺失的估计值不会自动推断状态。透明度接受
[0, 1] 内的有限非空数值系数、显式 `Single` 值、原生数值或分类映射，以及实际
键控或分箱单位。`_map` 回调接收适配器准备的原生值，只运行一次，按行展开时保留
原声明。生成列的透明度以原始源名作键，直接列集合则用从零开始的局部序号。独立的
键控或分箱 `_from_data` 表在调用时解析，不替换主源，也不保留对该结果表的借用。

`elements::significance_pairwise_from_data` 与
`elements::significance_attached_from_data` 绑定独立的结果表。目标可以是类别
绑定、类别／系列对或类型化原生目标；标记可以是给定 p 值、原生标记或显式映射的
类别。原生标量会显式广播，其余输入按结果数量对齐，不受观测行数限制。分面和网格分面变体分别把结果留在各自对应的面板或单元格上。顶层辅助函数返回可复用的原生标注，
`.significance(...)` 原样追加。绘图器不执行假设检验，也不校正 p 值。手写图层和
多分量像素网格使用 `elements::LayerAdapter` 与
`elements::pixel_data_components`（`[height, width]` 行主序网格）；
`PlotAdapter` 通过 `point_size`、`line_width`、
`point_color_numeric`、`point_color_categorical` 与
`point_color_components` 绑定 DataFrame 列。

独立的 `PointLayerAdapter` 与 `BarPointLayerAdapter` 使用各自的源和数量，
因此附加点层的标签、颜色和分面去向都不会继承主观测层。它们提供 `.facet(cell)` 或
`.target(target)` 指定整层去向，`.split(field)` 或
`.split_grid(row, column)` 从本层自己的源或直接值分配逐点原始键，并用
`get_target()`／`get_split()` 读回。适配器按本层记录数检查长度，并保留原来的
字段与来源绑定。

自定义统计量的输入列用
`LayerAdapter::from_data(&df, layer)?.x("day")?.y("reading")?.stat(stat)?`
绑定。`layer` 内各个元素用 `after_stat` 选输出字段。用 `get_stat()` 查看声明，
用 `stat_result()` 单独计算；要读取图中实际使用的值，把绑定后的 `bound` 传给
`drawing.add(bound)?.render_with_results()`。

用 `.weights("mass")?.stat(Stat::count_points())?` 统计重合点的权重。
按坐标和质控标志共同去重时用 `.compare_key("qc")?.stat(Stat::unique_rows())?`。
代表行的槽号按输入的逻辑行序确定。数值 `.weights(...)` 仍表示 case 质量；精确
频数用 `.frequency_weights("w")?`，它在任何浮点转换前选择整数列。独立重抽样键
用 `.sampling_units("unit")?` 绑定；`get_weights()`、`get_weight_kind()` 与
`get_sampling_units()` 读取原绑定。自定义 `Stat::function` 通过
`group.integer(DataRole::Weights)` 读取精确频数，通过
`group.axis(DataRole::SamplingUnits)` 读取键。

`Stat::percentiles([0., 50., 100.])?` 与 `Stat::percentiles_count(5)?` 采用同一绑定：用
`.y("v")` 绑定观测列，可选用 `.weights("mass")` 绑定数值质量或用
`.frequency_weights("n")` 绑定精确频数，还可选 `.hue("g")`／`.group(...)`，
不要求绑定 `x`。再用 `after_stat` 选择 `PercentileField::Percentile`／
`PercentileField::Y`。百分位拒绝 `sampling_units` 与 `compare_key`。

### 分面、边际图与矩阵

`Plot::facet_series([("A", &a), ("B", &b)], layout)` 为两张同族图取快照；
图族不同时使用 `&dyn layout::FacetPlotSource`。返回的 `Faceted` 分别保留每张图
选中的字段；`replace_panel` 可在同一位置换入另一个已绑定的适配器。

Polars 的 `Marginal` 图接受 `.joint(draw)?`、`.top(draw)?` 与
`.right(draw)?`，可传入适配器或核心 `PanelDraw`、普通函数，或按值／借用传入的
原生 `Plot`。Joint 接收 X 和 Y；Top 接收成对的 x 作为 `Value`；Right 接收成对
的 y 作为 `Value`，绘制时统计量在物理 X 轴、测量值在物理 Y 轴。修改
`source_rows`、`hue` 或 `group` 会重新生成投影画法，已有的 `Plot` 则保留
自己的行。`panel_draw(region)` 读取声明，`get_panel` 返回已挂载子图的快照。

Polars 的 `Matrix` 与 `MappedMatrix` 适配器同样支持按区域设置不同画法：
`diagonal(mark)?`、`off_diagonal(mark)?`、`lower(mark)?`、`upper(mark)?`
和 `pair_mark(x, y, mark)?` 按原始类型化键寻址；`MappedMatrix` 另外提供可报错的
`corner(bool)?`、`clear_pair_mark(x, y)?`、`panel_draw(&path)` 与
`get_panel(&path)`。标记可以是本适配器的 `MatrixMark`（`Blank`、`Pair`
或 `Draw`）、`PanelDraw`、普通函数、原生或适配器图，或核心 `MatrixMark`。
适配器 `PanelDraw` 的附加字段（如 `.numeric(alias, "field")`）只在 Matrix 观测
域上绑定一次；观测标识只由父图提供。修改 `source_rows`、`hue` 或 `group`
时重算投影子图，独立图保留各自的数据行；Full 捕获记录规则、附加字段和选择器，
函数标记会在对应规则路径处捕获失败。

要和原生 Canvas 或其他原生图组合，请用 `.into()` 转成独立的
`Plot<kind::Family>`，这也会结束对 DataFrame 的借用。如果本适配器与 ndarray
适配器解析到同一个兼容的 `lichtung-plot` 核心，它们重导出的原生类型完全相同；
两个适配器互不依赖。绑定错误使用 `AdapterError`，输出保留原生 `Error` 与
`Result`，并可通过转换在同一个 `?` 工作流里一起处理。
`PlotAdapter::inset` 与 `PlotAdapter::inset_with(child, rect, InsetOptions)`
可复制按值或引用传入的精确图族子图，同时保留父适配器的图族、DataFrame 查找与
绑定元数据。核心 `InsetOptions` 在适配器根导出，`coordinates::AxisWindow2D` 提供有
类型的源窗口。

运行 `cargo run --locked --offline -p lichtung-plot-polars --example grouped_observations`。
无需输出参数；可用一个可选目录重定向两份 SVG，目录不存在时会自动创建。

[可选择文字 SVG](gallery/polars/grouped_observations_text.svg) ·
[完整源码](examples/lichtung-plot-polars/grouped_observations.rs) ·
[绘图接口文档](https://docs.rs/lichtung-plot-polars/latest/lichtung_plot_polars/index.html) ·
[返回数据与表格](#data)
