<a id="polars"></a>
## Polars：直接绘制数据列与 Series

[English](../en/index.html#polars)

![从可空 Polars 数据框转换得到的分组合成观测](gallery/polars/grouped_observations.svg)

`lichtung-plot-polars` 接受带字面字段名的 `DataFrame`，也直接接受借用的
`Series`／`Column`。`Scatter::from_data(frame, "x", "y")` 保留数据框供后续
`.hue("condition")` 等查找；`Scatter::new(&x, &y)` 直接绑定变量，不隐含数据表。
两者均返回精确图族的 `PlotAdapter`，并原样重导出原生渲染接口。适配器使用
`polars-core` 0.55.2；版本匹配的 `polars` 主包共享相同类型。核心渲染器不依赖
Polars。

### 绘制可空观测数据

本合成示例把两段响应数据追加在一起，并让其中一项响应为空。样本标识对应原始观测，
与当前槽位编号相互独立：

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:chunked-values}}
```

绑定保留全部输入槽位。原生散点图准备阶段决定哪些观测可用；适配器不过滤或重新编号。
已选值归适配器所有，但继续做源字段查找时仍借用数据框。示例转换为原生 `Plot` 释放
该上下文，在发布前丢弃数据框，并复用冻结的 `Output` 发布第二份 SVG：

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:observation-plot}}
```

### 支持的列与数值

| 输入角色或数据类型 | 语义 |
| --- | --- |
| 数值坐标、样本、估计值或上下界 | 有符号和无符号 8/16/32/64/128 位整数及 Float16/32/64；按正常规则舍入到 `f64`，不设精确表示门槛。 |
| `.hue("condition")` 等分类角色 | String、Categorical 或 Enum；解码精确字符串身份，不使用字典码。原生顺序为首次出现顺序，不继承 Enum 声明顺序。 |
| 布尔热图高亮 | 布尔真值、假值或空值，不隐式转换为数值或字符串。 |
| 未指定类型的空值列 | 按所选数值、分类或布尔角色生成逻辑长度不变的全空快照；轨迹 x 含义不明时须使用显式轴构造器。 |
| `.source_rows("sample_id")` | 整数标识先按 `usize` 精确检查，再检查原生唯一性；空值、负数、越界和非整数均报错。 |
| 热图／矩阵列选择 | 按顺序选择字面字段；`..` 表示全部字段，不是自动筛选数值列。`Matrix::numeric_from_data` 显式发现受支持的数值字段。 |
| 时间、十进制定点数、二进制、嵌套、对象和未知数据类型 | 不做隐式解释，空列也不例外。请在调用方明确单位或先显式投影。 |

转换遍历全部数据块并尊重切片的有效性偏移。重复标量列使用逻辑长度，不把单元素底层
Series 当成整列；完整物化可能分配内存并填充 Polars 内部缓存。支持类型的空列和全空值
列保持原样；有效的 NaN、无穷大和带符号零不等于空值。之后修改源值或重新分块不会改变
已返回的快照。

字段名与原始键不修剪，也不做易读化格式化。未观测到的字典级别不会变成额外行；若需要
精确类别顺序，对实际渲染类别显式使用 `CategoryOrder::explicit`。转换不排序、丢弃
行、填补、聚合、解析字符串，也不执行延迟查询或输入输出操作。错误链保留 Polars 或
原生来源；无效行标识的诊断使用逻辑槽位，不猜测原始标识。

### 选择列与变量

| 显式操作 | 含义 |
| --- | --- |
| `Line::from_data(&frame, "time", ["b", "a"])` 及 Scatter、样本分布对应形式 | 保留真实 x 或类别以及所选变量顺序；列身份提供原生分组、着色或定位系列。直接多 y 调用接受有序借用的 Series／Column 集合。 |
| `Line::indexed_from_data(&frame, ["a", "b"])` 及 Scatter 对应方法 | 显式使用行位置作 x；`indexed_numeric_from_data` 按模式顺序发现受支持的数值列。 |
| `Boxplot::columns_from_data(&frame, ["a", "b"])` 及 Violin、Raincloud 对应方法 | 列身份是类别，单元格是样本；`numeric_columns_from_data` 显式发现数值列。 |
| `Heatmap::from_data(&frame, ["a", "b"])?.row_labels("sample")?` | 矩形与独立的行显示元数据；`records_from_data` 则绑定分类坐标的单元格记录。 |
| `Matrix::from_data(&frame, ["b", "a"])?.column_labels(["B", "A"])?` | 有序散点矩阵变量与独立显示标签，不推断热图。 |

空选择、重复选择和缺失字段在绑定时报错；选择全部列不会静默排除元数据。数值发现排除
未指定类型的空值列，显式数值选择则按数值解释空值列。真实源名保留为身份；直接集合
条目按局部序号区分，提供的名称作为显示元数据；重复显示名仍由原生碰撞检查处理，不会
静默合并或改名。

宽表和网格按逻辑行优先展开。普通 hue、group、series、分面和观测透明度绑定按源行重复
取值；以 `_cells` 结尾的方法即使长度碰巧相同，也显式绑定展开槽位。生成列的角色与
分面方法显式选择列维度，不依赖魔法保留字段名。单元格唯一标识不由重复行标识生成。
网格高亮和标识矩形必须逐维匹配；`highlight_cells` 与 `source_rows_cells` 也接受
显式扁平向量。高亮真值只添加边框，与空值有效性独立。多 y 折线的上下界要求匹配的
列集合。显示标签调用相互保留，`.labels(...)` 替换完整原生策略，不会复活旧别名。

### 单位与给定分布

用 `binding::with_unit` 给所选列声明单位，例如
`Histogram::from_data(&frame, with_unit("period", "s")?)?`。给定箱界、箱高和独立
曲线列也可分别包装。[换单位后的分布](#distribution-units)介绍目标单位、箱宽、密度
与换算后的几何。

Histogram 的 `geometry(lower, upper, height, stat)` 只接收给定分箱；
`geometry_from_data(source, lower, upper, height, stat)` 绑定源表列。可按需直接
添加 `kde(x, density)` 与 `rug(x, baseline, top)`，或用 `kde_from_data`、
`rug_from_data` 并把自己的源作为第一个参数。辅助源不会回退到分箱源。
`value_dimension` 和 `height_dimension` 可分别覆盖推断出的科学维名。

Raincloud 的 `geometry` 依次绑定摘要（`category`、`q1`、`median`、`q3`）、
密度（`category`、`y`、`width`）和散点（`category`、`y`、`strip`），
最后给类别与数值维名；`geometry_with_hue` 在每个类别后加入 hue，并在末尾加入
hue 维名。源形式先传摘要主源，再传两个可选辅助源。各域独立对齐，只有主源供后续
查找；原始键跨独立域匹配，摘要顺序控制分组，散点透明度对应原始散点行。科学维名与
显示标题彼此独立。

样本 Histogram 的 `composite_precomputed_kde(x, y)` 绑定直接核密度列；
`composite_precomputed_kde_from_data(frame, x, y)` 使用独立数据框并在快照后释放。
样本、分箱、统计量和主表查找均保持不变，仍需显式选择 `Density`。

### 透明度、显著性与附加图层

状态方法显式映射布尔或分类可估计性；缺失估计值不会自动推断状态。透明度接受 [0, 1]
内的有限非空数值系数、显式 `Single` 值、原生数值或分类映射，以及实际键控或分箱
单位。`_map` 回调接收适配器准备的原生值，只物化一次，按行展开时保留声明。生成列
透明度以原始源名为键，直接列集合则使用从零开始的局部序号。独立键控或分箱
`_from_data` 表在调用时解析，不替换主源，也不保留结果表借用。

`significance_pairwise_from_data` 与 `significance_attached_from_data` 绑定
独立结果表。目标可为类别绑定、类别／系列对或原生目标；标记可为已提供的 p 值、原生
标记或显式分类映射。原生标量显式广播，其余输入按结果数量对齐，不受观测行数限制；
单维与网格分面形式保留精确归属。根级准备函数返回可复用的原生标注，
`.significance(...)` 原样追加。不执行假设检验或 p 值校正。手写图层与多分量像素
网格使用 `elements::LayerAdapter` 与 `elements::pixel_data_components`
（`[height, width]` 行主序网格）；`PlotAdapter` 通过 `point_size`、
`line_width`、`point_color_numeric`、`point_color_categorical` 与
`point_color_components` 绑定 DataFrame 列。

独立 `PointLayerAdapter` 与 `BarPointLayerAdapter` 使用自己的源与数量，拟合线
和区间不会继承观测层的标签、着色或分面。它们提供 `.facet(cell)` 或
`.target(target)` 整层路由，`.split(field)` 或 `.split_grid(row, column)`
从本点层自己的源或直接值分配逐点原始键，并可用 `get_target()`／
`get_split()` 读回；适配器检查自己的长度，保留字段与来源身份。

### 分面、边际图与矩阵

`Plot::facet_series([("A", &a), ("B", &b)], layout)` 为两张同族图取快照。
图族不同时使用 `&dyn layout::FacetPlotSource`。返回的 `Faceted` 独立保留
每张图的所选字段；`replace_panel` 可在同一原键上换入另一已绑定适配器。

Polars 的 `Marginal` 值提供 `.joint(draw)?`、`.top(draw)?` 与
`.right(draw)?`，接受适配器或核心 `PanelDraw`、普通函数，或按值／借用传入的
原生 `Plot`。Joint 接收 X 与 Y；Top 和 Right 接收成对 x 与 y 作为 `Value`，
Right 挂载在物理 `(statistic, value)` 轴上。修改 `source_rows`、`hue` 或
`group` 时重建投影画法，已有 `Plot` 保留自己的行。`panel_draw(region)` 读取
声明，`get_panel` 快照已挂载子图。

Polars 的 `Matrix` 与 `MappedMatrix` 适配器同样支持区域分派：
`diagonal(mark)?`、`off_diagonal(mark)?`、`lower(mark)?`、`upper(mark)?`
与 `pair_mark(x, y, mark)?` 按原始类型化键寻址；`MappedMatrix` 另提供可失败的
`corner(bool)?`、`clear_pair_mark(x, y)?`、`panel_draw(&path)` 与
`get_panel(&path)`。标记接受本适配器的 `MatrixMark`（`Blank`、`Pair` 或
`Draw`）、`PanelDraw`、普通函数、原生或适配器图，或核心 `MatrixMark`。
适配器 `PanelDraw` 的附列（如 `.numeric(alias, "field")`）在 Matrix 观测域上
只绑定一次；观测标识只由母图提供。修改 `source_rows`、`hue` 或 `group` 会
重建投影子图，独立图保留自己的行；Full 捕获保留规则、附列和选择器，函数标记会在
对应规则路径捕获失败。

原生 Canvas 组合先显式转换为精确原生 `Plot`。解析到同一个兼容核心包时，本适配器
和 ndarray 适配器的原生类型完全相同，两个适配器互不依赖。绑定错误使用
`AdapterError`，输出保留原生 `Error` 与 `Result`，组合工作流可通过无损转换
使用 `?`。`PlotAdapter::inset` 与
`PlotAdapter::inset_with(child, rect, InsetOptions)` 快照拥有或借用的精确图族
子图，同时保留父适配器的图族、DataFrame 查找与绑定元数据；核心 `InsetOptions`
在适配器根导出，`coordinates::AxisWindow2D` 提供有类型源窗口。

运行 `cargo run --locked --offline -p lichtung-plot-polars --example grouped_observations`。
无需输出参数；可用一个可选目录重定向 SVG，目录不存在时会创建。

[可选择文字 SVG](gallery/polars/grouped_observations_text.svg) ·
[完整源码](examples/lichtung-plot-polars/grouped_observations.rs) ·
[绘图接口文档](https://docs.rs/lichtung-plot-polars/latest/lichtung_plot_polars/index.html) ·
[返回数据与表格](#data)
