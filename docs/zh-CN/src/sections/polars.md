<a id="polars"></a>
## Polars：直接使用字段与列变量

[English](../en/index.html#polars)

![从可空 Polars 数据框转换得到的分组合成观测](gallery/polars/grouped_observations.svg)

`lichtung-plot-polars` 直接接受数据框加字面字段名，或借用的 `Series`／`Column`。
`Scatter::from_data(frame, "x", "y")` 保留该数据框供后续 `.hue("condition")`
查找字段；`Scatter::new(&x, &y)` 直接绑定变量，不制造隐式表。两者均返回精确图族
的 `PlotAdapter`，原生渲染器 API 也通过适配器原样重导出。适配器直接依赖
`polars-core` 0.55.2，匹配版本的主包重导出相同 Polars 类型；核心渲染器不依赖这些外部框架。

本合成示例将两个响应数据块追加在一起，并保留一个空响应。样本标识对应原始
观测，与当前槽位编号相互独立：

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:chunked-values}}
```

绑定保留全部输入槽位。原生散点图准备阶段决定哪些观测适用，适配器不过滤或
重编号。已选数据由原生值持有，但后续字段查找仍借用数据框；示例显式转换为原生
Plot 以释放该上下文，再于发布前释放数据框，复用冻结的输出对象发布第二份 SVG：

```rust
{{#include ../../../../crates/lichtung-plot-polars/examples/grouped_observations.rs:observation-plot}}
```

| 输入角色／数据类型 | 语义 |
| --- | --- |
| 数值坐标、样本、估计值或上下界 | 有符号／无符号 8/16/32/64/128 位整数及 16/32/64 位浮点数；正常舍入到 `f64`，不设精确表示门槛。 |
| `.hue("condition")` 等分类角色 | 字符串、分类或枚举类型，解码精确字符串身份，不使用字典码。原生顺序取首次出现顺序，不继承枚举的声明顺序。 |
| 布尔热图高亮 | 布尔真值、假值或空值，不隐式转成数值或字符串。 |
| 未指定类型的空值列 | 数值／分类／布尔角色决定目标通道，得到逻辑长度不变的全空快照；轨迹 x 含义不明时须使用显式轴构造器。 |
| `.source_rows("sample_id")` | 整数行标识精确检查 `usize` 范围，再检查原生唯一性；空值、负数、越界及非整数均报错。 |
| 热图／散点矩阵列选择 | 按顺序选择字面字段；`..` 表示全部字段而非自动筛选数值列。`Matrix::numeric_from_data` 显式发现支持的数值字段。 |
| 时间、十进制定点数、二进制、嵌套、对象和未知数据类型 | 不做隐式解释，空列也不例外；调用方先明确单位或显式投影。 |

转换遍历全部数据块并尊重切片有效性偏移。重复标量列使用逻辑长度，不把
单元素底层序列当成整列；完整物化可能分配内存并填充 Polars 内部缓存。支持类型
的空列和全空值列保持原样，有效的 `NaN`、无穷大和带符号零不等于空值。后续修改源值
或重新分块不会改变返回的快照。

不修剪名字或原始键，不进行人类化格式化。未观测的字典级别不变成额外行；如需精确
类别顺序，对实际渲染类别显式设置原生 `CategoryOrder::explicit`。转换不排序、丢行、
填补、聚合、解析字符串，也不执行延迟查询或输入输出操作。错误链保留 Polars／原生来源；
无效行标识的诊断使用逻辑槽位，不猜测原始标识。

25 个图族均支持直接／源绑定、显式区间、独立的柱图样本／估计模式和平铺预供几何。
独立 `PointLayerAdapter` 和 `BarPointLayerAdapter` 使用自己的源与数量，拟合线／区间
不会继承观测层的标签、着色或分面；它们提供 `.facet(cell)`／`.target(target)` 整层路由、
`.split(field)` 或 `.split_grid(row, column)` 从点层自己的源或直接值分配原始键，
以及 `get_target()`／`get_split()` 读回，在本地检查长度并保留字段与来源身份。

用 `binding::with_unit` 给所选列声明单位，例如
`Histogram::from_data(&frame, with_unit("period", "s")?)?`。也可以分别标记给定箱界、箱高和独立曲线的列。
[分布单位示例](#distribution-units)展示如何设置目标单位、读取箱宽和密度。

Histogram 的 `geometry(lower, upper, height, stat)` 只要求给定箱。
使用 `geometry_from_data(source, lower, upper, height, stat)` 绑定箱表；
需要时再用直接变量 `kde(x, density)`、`rug(x, baseline, top)`，
或以独立源为第一个参数的 `kde_from_data`、`rug_from_data`。辅助源不回退到箱表。
`value_dimension` 和 `height_dimension` 可独立覆盖推断的科学维名。

Raincloud 的 `geometry` 绑定摘要（category／q1／median／q3）、
密度（category／y／width）、散点（category／y／strip），最后指定 category／value 维名；
`geometry_with_hue` 在各 category 后加入 hue，末尾加 hue 维名。Raincloud 的对应源形式
先传摘要主源与两个独立可选辅助源。各域独立对齐，只有主源供后续查找；辅助源不相互回退。
原键跨独立域匹配，摘要顺序控制分组，散点透明度对应原始散点行；科学维名与显示标题独立。

样本 Histogram 的 `composite_precomputed_kde(x, y)` 绑定直接 KDE 列，
`composite_precomputed_kde_from_data(frame, x, y)` 使用独立表并在快照后释放借用。
样本、分箱、统计量和主表查找均保持不变，仍须显式选择 Density。

| 显式操作 | 语义 |
| --- | --- |
| `Line::from_data(&frame, "time", ["b", "a"])` 及 Scatter／样本分布对应形式 | 保留真实 x／类别和选择顺序，列身份提供原生分组／着色或定位系列；直接多 y 接受有序借用的 Series／Column 集合。 |
| `Line::indexed_from_data(&frame, ["a", "b"])` 及 Scatter 对应方法 | 显式以行位置作 x；`indexed_numeric_from_data` 按模式顺序发现支持的数值列。 |
| `Boxplot::columns_from_data(&frame, ["a", "b"])` 及 Violin／Raincloud 对应方法 | 列身份是类别，单元格是样本；`numeric_columns_from_data` 显式发现数值列。 |
| `Heatmap::from_data(&frame, ["a", "b"])?.row_labels("sample")?` | 矩形与独立的行显示元数据；`records_from_data` 则绑定分类坐标的单元格记录。 |
| `Matrix::from_data(&frame, ["b", "a"])?.column_labels(["B", "A"])?` | 有序散点矩阵变量与独立显示标签，不推断热图。 |

空选择、重复和缺失字段在绑定时报错，选择全部不会静默排除元数据。数值发现排除
未指定类型的空值列，显式数值选择则按数值解释它。真实源名保留为身份，直接集合按局部
序号区分，各自名字作为显示元数据；重复显示名仍由原生碰撞验证处理，不静默合并或改名。

宽表／网格按逻辑行优先展开。普通着色／分组／系列、分面和观测透明度绑定按源行重复，
`_cells` 明确绑定展开槽位，即使长度碰巧相同也不猜作用域。列维度角色和分面方法显式选择
生成维度，不使用魔法保留字段名。单元格唯一标识绝不由重复行标识生成。网格高亮／标识矩形
必须逐维匹配；`highlight_cells` 和 `source_rows_cells` 也接受显式扁平向量。
高亮真值只添加边框，与空值有效性无关。多 y 的 Line 上下界要求匹配列集合。
显示标签调用相互保留，`.labels(...)` 替换完整原生策略，后续操作不会复活被替换的旧别名。

状态方法显式映射布尔或分类可估计性，缺失估计值不会自动推断状态。透明度使用非缺失有限 [0,1] 数值变量、固定比例、显式单值、原生数值／分类映射和实际键控／分箱单位，不任意归约观测。
`_map` 回调接收适配器准备的原生值，只物化一次，按行展开时保留映射声明。
生成列透明度以原始源名为键，直接列集合则使用从零开始的局部序号。独立键控／分箱
`_from_data` 表在调用时解析，不替换主源，也不保留结果表借用。

`significance_pairwise_from_data`／`significance_attached_from_data` 绑定独立结果表。
目标可为类别绑定、类别／系列对或原生目标；标记可为已提供的 p 值、原生标记或显式分类
映射。原生标量明确广播，其余输入按结果数量对齐，不受观测行数限制；单维／网格分面形式
保留精确归属。根级准备函数返回可复用的原生标注，普通 `.significance(...)` 原样追加。
不执行假设检验或 p 值校正。手写图层与多分量像素网格使用 `elements::LayerAdapter` 与
`elements::pixel_data_components`（`[height, width]` 行主序网格）；`PlotAdapter`
支持通过 `point_size`、`line_width`、`point_color_numeric`、`point_color_categorical`
与 `point_color_components` 绑定 DataFrame 列。

`Plot::facet_series([("A", &a), ("B", &b)], layout)` 为两张同族图取快照。
图族不同时使用 `&dyn layout::FacetPlotSource`。返回的 `Faceted` 独立保留各图所选字段，
可用 `replace_panel` 在同一原键上换入另一已绑定的适配器。

Polars 的 `Marginal` 值提供 `.joint(draw)?`、`.top(draw)?` 与 `.right(draw)?`，接受适配器
或核心 `PanelDraw`、裸函数，或按值／借用传入的原生 `Plot`。Joint 接收 X／Y，Top 与 Right
分别取成对 x／y 作为 `Value`；Right 挂载在物理 `(statistic, value)` 轴上。投影画法在
修改 `source_rows`／`hue`／`group` 时重建，已有 `Plot` 保留自己的行。`panel_draw(region)`
读回声明，`get_panel` 快照已挂载子图。

Polars 的 `Matrix` 与 `MappedMatrix` 适配器同样支持科学区域分派：`diagonal(mark)?`、
`off_diagonal(mark)?`、`lower(mark)?`、`upper(mark)?` 与 `pair_mark(x, y, mark)?`
按原始类型化键寻址，`MappedMatrix` 另提供可失败的 `corner(bool)?`、
`clear_pair_mark(x, y)?`、`panel_draw(&path)` 与 `get_panel(&path)`。标记接受本适配器的
`MatrixMark`（`Blank`、`Pair` 或 `Draw`）、`PanelDraw`、裸函数、原生或适配器图，或核心
`MatrixMark`。适配器 `PanelDraw` 的附列（如 `.numeric(alias, "field")`）在 Matrix 观测域
上只绑定一次；观测标识只由母图提供。修改 `source_rows`／`hue`／`group` 会重建投影子图，
独立图保留自己的行；Full 捕获保留区域规则、附列与选择器，函数标记会在对应规则路径捕获
失败。

原生 Canvas 组合先显式标准转换为精确原生 Plot。解析到同一个兼容核心包时，本适配器和
ndarray 适配器的原生类型完全相同，两个适配器互不依赖。绑定错误使用 `AdapterError`，
输出保留原生 `Error`／`Result`，组合工作流可通过无损转换使用 `?`，无需公开转换函数
目录或额外适配器结果别名。`PlotAdapter::inset` 与
`PlotAdapter::inset_with(child, rect, InsetOptions)` 可快照拥有或借用的同精确族子图，
同时保留父适配器的图族、DataFrame 查找与绑定元数据；核心 `InsetOptions` 在适配器根导出，
`coordinates::AxisWindow2D` 提供有类型源窗口。

运行 `cargo run --locked --offline -p lichtung-plot-polars --example grouped_observations`。
无需输出参数；可用一个目录重定向 SVG，目录不存在时由示例创建。适配器不启用
主包的输入输出或延迟查询功能，但上游 `polars-core` 仍包含 Tokio 和异步支持依赖，不能宣称依赖图
不含运行时。
[可选择文字的 SVG](gallery/polars/grouped_observations_text.svg) ·
[完整源码](examples/lichtung-plot-polars/grouped_observations.rs) ·
[绘图接口文档](https://docs.rs/lichtung-plot-polars/latest/lichtung_plot_polars/index.html) ·
[返回原生数据](#data)
