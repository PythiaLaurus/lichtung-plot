<a id="ndarray"></a>
## ndarray：直接绘制数组视图

[English](../en/index.html#ndarray)

![从隔列选取的源数据生成带标签响应网格](gallery/ndarray/strided_heatmap.svg)

`lichtung-plot-ndarray` 直接绘制 `ndarray` 视图，无需先复制成连续数组。
25 个图族都提供直接视图构造器 `new(...)` 和按源列绑定的
`from_data(view, ...)`。适配器原样重导出原生 `Plot`、`Canvas`、策略、
`kind`、`stats`、`Error` 与 `Result`；核心渲染器不依赖 ndarray。

### 绘制带缺失值的非连续矩阵

本合成实验在每列响应之后插入一列质量控制值。非连续视图选择响应列；独立布局的
布尔网格标出一个缺失测量，另一份网格高亮两个后期响应。在有效性网格中 `true`
表示存在，在高亮网格中 `true` 表示添加边框。单元格标识保持精确且唯一，不把同一
个源行标识重复到各列：

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-values}}
```

网格标识与高亮也可绑定有序的源列索引集合，前提是所选行列形状与网格完全一致。
单元格 `(r, c)` 按逻辑行优先顺序映射到 x 位置 `c`、y 位置 `r`，第 0 行在顶部。
轴身份独立于显示标签：连续的 x、y 和行标签调用相互保留，`.labels(...)` 则替换
完整标签策略。

```rust
{{#include ../../../../crates/lichtung-plot-ndarray/examples/strided_heatmap.rs:strided-plot}}
```

### 选择输入方式

| 输入操作 | 含义 |
| --- | --- |
| `Scatter::new(x.view(), y.view())` | 直接一维变量；数值基本类型及其 `Option` 形式按正常规则归一为 `f64`。 |
| `Scatter::from_data(table.view(), 0, 2)` | 行是观测，`usize` 选择器指向逻辑列；同一次调用可混用选择器与直接视图。 |
| `Line::from_data(table.view(), 0, [2, 1])` | 一个真实 x 与有序多列 y；保留不等间距坐标，不用行位置替代。直接 y 可为二维视图。 |
| `Line::indexed(view2)` 及 Scatter 对应方法 | 显式使用从零开始的行位置作 x；源绑定形式选择索引或 `..`。 |
| `Boxplot::columns(view2)` 及 Violin、Raincloud 对应方法 | 列身份是类别，单元格是样本；普通类别多 y 构造器则使用定位系列。 |
| `Heatmap::new(view2)` 或 `records(x, y, fill)` | 明确区分矩形与分类坐标的单元格记录，不隐式分箱。 |
| `Matrix::new(view2)` | 列是散点矩阵变量，不是热图单元；`column_labels` 只改变显示元数据。 |

空选择、重复选择和越界选择在绑定时报错。`..` 表示全部列；数值发现若需自动筛选，
应使用 `indexed_numeric_from_data` 等显式名称。数组只有一种元素类型，数值列不会
自动成为分类色；`.hue(...)`、`.group(...)`、`.series(...)` 或分面需要另传
字符串视图。字符串保留原始键，布尔值不会被当作数值 0/1。

有效性数组与数据每一维形状必须一致，但步长可以不同。`false` 有效性和
`Option::None` 保留空槽；有效的 NaN 或无穷大不会变成空值。转置、反向、Fortran
存储和调用方创建的广播都按逻辑顺序读取。适配器不新增排序、过滤、填补、数值转字符串
或跨通道广播；科学验证仍由原生实现完成。

### 宽表选择与数据归属

宽表展开后，普通类别、分面和观测透明度绑定按源行重复。以 `_cells` 结尾的方法
显式绑定展开后的槽位；`hue_columns`、`group_columns`、`series_columns` 与
按列生成的分面方法选择生成维度。不会根据长度猜测作用域。多 y 折线的上下界必须是
匹配的列集合或矩阵，不能复用单对上下界。

每次绑定只快照本次输入。`from_data` 为后续选择器保留只读源借用；直接视图则被复制
后释放。调用 `.into()` 可得到 `Plot<kind::Family>` 并结束源查找，随后可放入
Canvas 或修改源数组。冻结的 `Output` 不会重新打开源。绑定错误使用
`AdapterError`；终端方法返回原生错误，并能在组合的 `?` 工作流中转换为
`AdapterError`。

### 给数组视图声明单位

用 `binding::with_unit` 给视图声明单位，例如
`Histogram::new(with_unit(periods.view(), "s")?)?`。给定的箱界、箱高和独立曲线
列也可分别包装。[换单位后的分布](#distribution-units)介绍如何选择目标单位，并读取
箱宽、密度和换算后的几何。

### 给定分布与摘要

Histogram 的 `geometry(lower, upper, height, stat)` 只接收给定分箱。
`geometry_from_data(source, lower, upper, height, stat)` 则绑定源表列。可选的
`kde(x, density)` 与 `rug(x, baseline, top)` 接收直接变量，
`kde_from_data` 与 `rug_from_data` 以独立源为第一个参数。辅助源不会回退到分箱
源。`value_dimension` 和 `height_dimension` 可分别覆盖推断出的科学维名。

Raincloud 的 `geometry` 依次绑定摘要（`category`、`q1`、`median`、`q3`）、
密度（`category`、`y`、`width`）和散点（`category`、`y`、`strip`），
最后给类别与数值维名；`geometry_with_hue` 在每个类别后加入 hue，并在末尾加入
hue 维名。对应的源形式先传摘要主源，再传两个可选辅助源。各域独立对齐，只有主源
供后续查找。原始键跨独立域匹配；摘要顺序控制分组，散点透明度对应原始散点行。

样本 Histogram 的 `composite_precomputed_kde(x, y)` 快照直接列；
`composite_precomputed_kde_from_data(source, x, y)` 快照独立表。两者都不改变
样本、分箱、统计量或主源，仍需显式选择 `Density`。

### 透明度、显著性与适配器图层

`estimate_status_boolean` 与 `estimate_status_categorical` 显式指定可估计性。
透明度接受 [0, 1] 内的有限非空数值系数、显式 `Single` 值、固定系数
（`0.5_f64`，不同于选择器 `0usize`）、原生映射及键控或分箱单位。数值与分类
`_map` 回调接收适配器准备的原生值；行映射在展开前只物化一次，并保留声明。
生成列的透明度键使用从零开始的源索引（直接矩阵则用局部列序号），不是显示标签。
独立 `_from_data` 选择器与结果源在调用时解析，不会与主图联接。

`significance_pairwise` 与 `significance_attached` 绑定已提供的 p 值或原生标记。
类别／系列目标对可包含嵌套的 `(values, present)`。分面与网格形式保留精确归属；
原生目标或标记标量会显式广播，其余输入按结果数量对齐，不受观测行数限制。根级复用
函数返回原生标注集合，不计算检验或 p 值校正。独立 `PointLayerAdapter` 与
`BarPointLayerAdapter` 只绑定自身的源和记录数量，提供 `.facet(cell)` 或
`.target(target)` 指定整层目标，`.split(field)` 或
`.split_grid(row, column)` 从本层源或直接值分配逐点原始键，并可用
`get_target()`／`get_split()` 读回。手写矢量与光栅声明使用
`elements::LayerAdapter` 与 `elements::pixel_data_components`
（`[height, width]` 行主序网格）；`PlotAdapter` 通过 `point_size`、
`line_width`、`point_color_numeric`、`point_color_categorical` 和
`point_color_components` 绑定通道输入。

### 分面、边际图、矩阵与插图

已绑定的适配器可直接交给 `Plot::facet_series(panels, layout)`。图族不同时，
例如两个站点，可用 `[(&str, &dyn layout::FacetPlotSource); 2]`。返回的
`Faceted` 按逻辑视图顺序持有已选值，原数组离开作用域后仍可使用。

`Marginal::new(x, y)` 与 `Marginal::from_data(source, x, y)` 接受
`.joint(draw)?`、`.top(draw)?` 与 `.right(draw)?`，可传入适配器或核心
`PanelDraw`、普通函数，或按值／借用传入的原生 `Plot`。Joint 接收 X 与 Y；
Top 和 Right 接收成对的 x 与 y 作为 `Value`，Right 挂载在物理
`(statistic, value)` 轴上。修改 `source_rows`、`hue` 或 `group` 时重建
投影画法，已有 `Plot` 保留自己的行。`panel_draw(region)` 读取生效声明，
`get_panel(&PanelPath::root().marginal(MarginalRegion::Right))?` 快照已挂载子图。

`Matrix` 与 `MappedMatrix` 适配器也可绑定科学区域：`diagonal(mark)?`、
`off_diagonal(mark)?`、`lower(mark)?`、`upper(mark)?` 与
`pair_mark(x, y, mark)?` 使用原始类型化 `RawKey`；`MappedMatrix` 另提供
可失败的 `corner(bool)?`、`clear_pair_mark(x, y)?`、`panel_draw(&path)` 与
`get_panel(&path)`。标记可接受本适配器的 `MatrixMark`（`Blank`、`Pair`
或 `Draw`）、`PanelDraw`、普通函数、原生或适配器图，或核心 `MatrixMark`。
适配器 `PanelDraw` 的附列（如 `.numeric(alias, column)`）在 Matrix 观测域上
只绑定一次；观测标识只由母图提供。修改 `source_rows`、`hue` 或 `group` 时
重建投影子图，独立图保留自己的行；Full 捕获保留规则、附列和原始选择器。函数标记
会在对应规则路径捕获失败。

`PlotAdapter::inset` 与 `PlotAdapter::inset_with(child, rect, InsetOptions)`
快照拥有或借用的精确图族子图，同时保留父适配器的图族、查找上下文与绑定元数据。
核心 `InsetOptions` 在适配器根导出，`coordinates::AxisWindow2D` 提供有类型源窗口。

### 读取有类型的 SI 量

为 `lichtung-plot-ndarray` 启用 `uom` 特性，并添加 `uom` 0.38.0。
`binding::uom_values` 按存储单位读取其全部 117 种具名 SI 量，支持 `f32`、
`f64` 及可空值。例如，`uom` 用字节保存信息量；转换快照或在图上设置目标单位，
即可按位显示。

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
示例无需输出参数；可用一个可选目录重定向 SVG，目录不存在时会创建。两份 SVG 发布
复用同一个冻结的原生 `Output`。

[可选择文字 SVG](gallery/ndarray/strided_heatmap_text.svg) ·
[完整源码](examples/lichtung-plot-ndarray/strided_heatmap.rs) ·
[绘图接口文档](https://docs.rs/lichtung-plot-ndarray/latest/lichtung_plot_ndarray/index.html) ·
[返回数据与表格](#data)
