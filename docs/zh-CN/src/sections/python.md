<a id="python"></a>
## Python：输入、绘图与可复用输出

[English](../en/index.html#python)

从一组测量值、NumPy 数组或数据表开始。在[25 个图族](#families)中挑选图形，
添加标签并导出。同一张图既可用于快速预览，也可直接作为定稿。
CPython 3.10 或更新版本及可选数据包的安装见[安装](#installation)。

面板命名、坐标轴格式和图例摆放的示例见 `bindings/python/REFERENCE.md`。
编辑器也可通过随包类型提示显示各精确图类可用的选项。

### 绘制第一张图

把以下代码保存为 `trend.py`，在安装包的环境中运行 `python trend.py`，
然后用浏览器打开 `trend.svg`：

```python
from lichtung_plot import line

trend = line(x=[0, 5, 20], y=[1, 2, 3]).title("Response over time")
out = trend.svg("trend.svg")
out.pdf("trend.pdf")
```

在 uv 项目中用 `uv run python trend.py` 运行。PDF 复用 SVG 导出返回的冻结
`Output`，不会重复统计、布局或调用回调。更多格式、尺寸和动画见
[输出文件](#output)。

### 选择数据与变量

支持 Python 原生 list／tuple、NumPy 数组（含 `MaskedArray`）、pandas 和 eager
Polars DataFrame／Series。Pint、Astropy、Pint-Pandas 与 PyArrow 的用法见
[从表格读取测量值](#data)；这些提供库都是可选的，使用 Polars 不要求 PyArrow。
在构造函数及“来源加变量”调用中，`data` 是唯一位置参数，科学字段使用关键字；
直接变量与来源选择器可以混用。

用 `col[key]` 选择一个变量，用 `cols[...]` 选择非空有序集合，即使只有一列也仍是
集合。裸 list／tuple 一律表示数据，不表示选择器集合。NumPy 来源的整数表示位置；
pandas 使用完整精确的原始标签，包括合法的非字符串键，整数键不会被重新解释为位置。
带符号步长的切片按逻辑列位置选择，越界边界报错而不是裁剪。显示标签和别名不会替换
查找身份或科学成员关系。

数值输入保留空槽；`bool` 不是数值观测。NumPy `MaskedArray` 的真值掩码表示缺失。
pandas object 列只允许作为字符串／空值分类，不是任意对象的转换通道。日期、带时区的
datetime 与时长按精确时间坐标绑定；无时区 datetime（包括 NumPy `datetime64`）
会被拒绝，而不会被指派时区。Decimal 与嵌套值须先在上游显式投影。表中未绑定的字段
不会仅因存在于表中就被导入。

每次绑定都对其所绑定的槽位取快照。保留的主 `data` 可供后续 `.hue("condition")`
等显式编辑重新查询，但不会刷新旧坐标。直接 Series 不会成为隐式父表；
独立 `data=None` 只接受直接输入，绝不回退到主来源。

### Plot 与 Canvas 对象

Plot 和 Canvas 的配置方法修改并返回同一个拥有者。调用 `.copy()` 可得到独立配置，
不会重新读取观测。把 Plot 插入 Canvas 时，会捕获它当前的配置、回调与投影根，
因此之后修改外部 Python Plot 不会影响已插入面板。

`Theme`、`Text` 和数值策略等不可变配置值通过仅限关键字参数的 `.copy_with(...)`
派生新值。省略字段保持不变；只有接口允许清除时，`None` 才清除字段。对于接收文字的
方法，省略 `style` 和 `layout` 会保留已有指令；显式 `None` 则清除对应局部指令，
恢复拥有者或主题默认值。

Plot／Canvas 的每次终端调用都启动一次新的渲染，成功或失败后配置仍可继续使用。
`Output` 共享一个不可变冻结场景，再次发布不会重复回调、统计或布局。Python 回调
在准备和渲染阶段执行，冻结输出发布时不会重跑。准备期间抛出的 Python 异常会原样
传播，不会被后续原生错误替换。

### 标签、单位与给定结果

Scatter 和折线附加点层接受 `labels_at`。传入字符串显示字面文字，传入 `Text`
显示公式或富文本。在散点图上，`plot.labels_at(col["equation"], syntax="math")`
把所选字符串列解析为公式；省略 `syntax` 时保持字面。列表如
`[Text.math("x_1"), "control", None]` 依次给出公式、普通文字和无标签项，每项对应
一条原始观测。用 `plot.data(DataRole.LABELS).value` 查看捕获的值。

在折线图上，
`line.point_layer(samples, x="t", y="v", labels_at=col["eq"], label_syntax="math", label_alpha=0.8)`
只使用 `samples` 的行与字段。`label_layout`、`label_color` 和 `label_alpha`
独立覆盖标签外观，不改变点的绘制。原来的字面类别绑定单独用 `labels=`。
用 `line.read_element(line.element_ref(0))` 读取第一个附加层；在该层调用
`values(DataRole.LABELS)` 读取输入，`get_point_labels()` 读取显式选项。Full
配方保留标签请求和选择器；换绑时，标签按新坐标与行 ID 的顺序提供，缺失项也要占位：

```python
from lichtung_plot import Text, scatter
from lichtung_plot.data import DataRole

plot = scatter(x=[0, 1], y=[2, 3]).source_rows([19, 904])
plot.labels_at([Text.math("x_1"), None])
recipe = plot.get_recipe()
rows = {"x": [1, 0], "y": [3, 2], "source_rows": [904, 19]}
updated = recipe.build({**rows, "labels_at": [None, Text.math("x_2")]})
trees = updated.data(DataRole.LABELS).value
again = recipe.build({**rows, "labels_at": trees})
```

通过 `recipe.bindings()` 查看绑定名与各项要求的 `value_type`。`category`
绑定接收原始字符串，只在保存的 `syntax` 为公式时解析。选取表字段时，替换表须保留
原字段键。`text_values` 绑定接收 `TextValues` 或至少含一个 `Text` 的列表／元组；
这类替换中的字符串会成为字面 `Text`（需要显式标记时用 `Text.from_markup`）。折线
直接附加点层把 `points_labels_at` 与 `points_x`、`points_y` 一起绑定。

Line 的 `point_layer(data=None, *, x, y, ...)` 独立绑定观测点，可带标签、`Color`、
半径、透明度和整层图例 `Text` 指令。可选 `None` 表示未设置，但显式图例样式／布局
`None` 会清除对应指令；没有图例标签却提供指令是不完整的。Bar 和 HorizontalBar 则
要求类别／数值，可带完整 `Color`、正半径和定位系列；不接受点标签、图例布局或独立
alpha 参数。附加层有自己的记录数与来源。数值参考线也接受独立的可选颜色、线宽和线型
覆盖；视窗外的有限几何只被裁剪，不改变数据窗。

在分面宿主上，`point_layer` 接受与叠加相同的互斥路由关键字：`facet=` 选择一个
原始面板或有类型交叉地址（单个 tuple 键用 `FacetKey.raw(...)` 或
`FacetCell.single(...)`），`target="all"` 显式广播，`target=path` 或非空路径
序列选择实际面板。`split="site"` 从本层自己的源列绑定每个点，
`split=["A", "B", "A"]` 直接给键，`split_row=` 与 `split_column=` 成对使用
交叉形式。split 绝不读取宿主图的字段。`facet`／`target`、`split` 和成对的
`split_row`／`split_column` 互斥。绑定时会在追加前验证路由，因此错误键、维度、
长度、空值或空交集都不会改动原图。用 `layer.get_point_target()` 读回 `None`、
`"all"`、`FacetCell` 或 `PanelPath` 元组，用 `layer.get_point_split()` 读回
`FacetBinding.get_wrap()` 或 `get_grid()`；`DataRole.SPLIT` 与
`FACET_COLUMN` 暴露相同来源，Full 配方会为点层自己的目标和 split 字段换绑。

用 `x_unit`、`y_unit` 与目标单位方法处理有单位的测量值；
[换单位后的分布](#distribution-units)展示样本与箱界单位以及 `stat_result()` 读回。
已有 `NumericValues` 可直接作为 `samples`、`value` 或给定几何的数值列传入，
并保留其单位。

给定直方图使用
`histogram(data, bin_lower=..., bin_upper=..., bin_height=..., bin_stat="density")`。
可选的核密度与 rug 列分别使用 `kde_data` 和 `rug_data` 来源；省略来源时只接
直接值。`get_geometry()` 读取原始箱值、统计量、科学维名以及实际提供的辅助组件。

附着结果适用于 Bar、HorizontalBar 和 Coefficient；两两比较结果适用于 Bar、
HorizontalBar、StackedBar、StackedHorizontalBar、Boxplot、Violin 和 Raincloud。
使用 `significance_attached` 或 `significance_pairwise`，可选 `data` 参数（位置
或关键字）：省略时使用主来源，传入表时只查该表的列，显式 `None` 只接受直接值。
目标可以是普通分类变量、可选类别／系列对，或显式 `target_value`／`left_value`／
`right_value` 字面值。只有显式字面分支设置标量标记；普通长度为一的目标仍是向量。
`facet` 选择原始字面层级或网格对；`split` 为每条结果绑定分面变量；
`split_row` 与 `split_column` 绑定网格两维。只能提供一种作用域形式。

标记有三种形式：数值 `marks` 且省略 mapping；分类 `marks` 加显式 `mapping`；
或字面 `mark` 且两者都省略。字面标记为 p 值或 `ns` 到四颗星。`mapping=None`
无效；有序 mapping 中的重复对会保留，由原生逻辑检查实际使用的键。目标与分面值是
原始层级，不是语义字段键或显示别名。检验与调整由调用者完成，渲染器都不计算。

`elements.SignificanceLayout` 是已给定两两比较的不可变局部策略。构造参数仅限
关键字：`placement`（默认 `"inside"`，或 `"outside"`）、`order`（默认
`"anchor"`，或 `"span_ascending"`）、`hide_ns=False`，以及可选有限非负
CSS 像素 `step_px`／`tick_height_px`（`None` 继承面板主题）。`copy_with(...)`
派生新值，对应 getter 只读声明的覆盖值，不计算实际层位。两两比较图族接受
`plot.significance_layout(layout)` 并把值复制到主层；`None` 清除局部策略并恢复
主题几何与原锚点顺序。其他图族拒绝此编辑。`plot.get_significance_layout()` 读取
声明或 `None`；`read_element(...)` 取得的 `Layer` 快照同时暴露
`get_significance_layout()` 和 `get_significance()`。`"outside"` 在值轴增长
端外预留实测轨带，但不扩大固定数据窗；`"inside"` 保留自动数据范围扩展。
`order="span_ascending"` 先按实际投影跨度、再按回退次序打包；`hide_ns=True`
只隐藏显示为 `ns` 的已给定结果，不移除其声明、批、槽位或分面身份。调用者给定的值、
系列目标和来源绑定保持不变。

`Output.layout_report()` 把每个 `LayoutNode.significance` 读成按原标注顺序排列的
不可变 `SignificanceComparison` 元组：`source_index` 是包含隐藏项在内的原槽，
`placement` 为 `"inside"` 或 `"outside"`，`is_hidden` 报告是否隐藏，
`level` 是距数据最近的零基层号，`line`／`tips` 给出按顶到底的两个规范 CSS
像素端点，隐藏时为 `None`。Full 与 Style 配方都保留 `significance_layout`；
套用 Style 配方只替换局部呈现策略，不替换已给定结果或来源绑定。

```python
from lichtung_plot.elements import SignificanceLayout

p.significance_pairwise(pairs, left="a", right="b", left_series="sa",
                        right_series="sb", marks="p_adj").significance_layout(
    SignificanceLayout(placement="outside", order="span_ascending",
                       hide_ns=True, step_px=14, tick_height_px=4)
)
p.significance_layout(None)  # restore theme geometry and anchor order
```

### 透明度、系列名称与数值策略

透明度是 [0, 1] 内的有限不透明度系数。原生 list／tuple 成员与外部数值变量都使用
同一范围，拒绝布尔值和缺失值。固定画笔用 `point_alpha(fixed=0.5)`，逐观测用
`point_alpha(values)`，广播单个绑定值用 `single=`，重置用
`point_alpha(None)`。线与填充使用对应设置方法。展开单元格用
`Wide.cells(values)`，生成列身份用于类别／系列／分面时用 `Wide.columns()`；
独立透明度绑定用 `Alpha.keyed`／`columns`／`bins`。映射必须且只能选
`linear`、`log10`、`threshold`、`continuous` 或 `categories` 之一。
键使用原始身份，不使用显示别名。映射在绑定时执行，不保存为持久回调。透明度不会
过滤观测、改变数值或改变科学成员关系。见[透明度映射示例](#python-alpha)。

用 `series_key` 为整个 Scatter 或普通 Line 命名。例如 `model.series_key("Fit")`
在模型映射键之外新增一个图例项，`model.get_series_key()` 返回 `Text("Fit")`；
传入原生 `Text` 时保留完整文字树。`False` 隐藏系列项，`None` 恢复自动策略，
读回分别返回这两个值。`host.overlay(model)` 继承该设置；
`host.overlay(model, key=None)` 仅为本次叠加清除名称。`key=False` 抑制所附着
主层的自动键，`key="Prediction"` 替换其离散项。对从图中读出的图层，
`host.add(layer)` 遵循同一规则。独立附加点层保留自己的标签。

完整的 `NumericFormat`、`NumericPrecision`、单位／区域／因子策略与
`TickGeneration` 定位器表达展示规则，而不是把坐标转成格式化字符串。
`NumericFormat.from_specifier(...)` 编译展示策略，不做数据变换。主题和文本遵循
[主题](#themes)与[文本与注释](#text)的规则。持久回调挂在相互独立的槽位上：
`numeric_format(format, target=...)` 覆盖 x／y 主次刻度、次轴与浮动轴刻度、
Matrix 变量刻度、颜色／尺寸／线宽／透明度指南标签、Heatmap 数值、Coefficient
估计标签和 Waterfall 合计；专用设置函数使用同一槽位。刻度生成回调挂在 x／y 轴，
`TimeTicks` 回调挂在时间轴。回调上下文与嵌套视图仅在本次回调内有效。副本保留未
编辑的回调身份；新的终端调用可能再次执行回调，冻结 `Output` 的发布不会。

### 用 Canvas 排列面板

用 `Canvas.grid(rows, columns)` 创建网格，或用 `Canvas.mosaic(...)` 创建拼块
画布。用 `page.panel(row, column, item, name=...)` 放置内容，用
`page.reserve(row, column, min_width=..., min_height=..., name=...)` 有意预留
空白。预留空间参与网格分配；按名填入时占用整个预留跨度。用
`name_panel(row, column, name)` 给已有面板命名，用 `slots()` 查看网格，
用 `overwrite=True` 替换已填内容。跨格使用 `column_span=`／`row_span=` 等参数。

`Canvas.free()` 创建无网格画布。可用分数 `(left, top, width, height)` 元组或
`LayoutRect.fraction(...)`／`LayoutRect.pixels(...)` 作为 `rect=` 放置，
也可用 `at=`／`box=` 配合 CSS 像素、`PlacePoint`、`RectRef` 或
`BoxTarget`，或传入完整 `Placement`。`rect`、`at`、`box` 与完整
`Placement` 互斥。`free_panels()` 按当前绘制顺序返回自由项；`get_rect(path)`、
`set_rect(path, rect)`、`move_free_panels(...)`、`remove_free_panels(...)`
与 `replace_free_panel(path, item)` 管理它们，且不复用规范路径。移动、删除或替换
失败时不会提交部分改动；替换会让旧元素引用失效，但保留面板路径、名称与声明。
定稿 `Output` 通过 `layout_report().rect(RectRef.panel(path))` 报告冻结实测的
矩形，而不是作者声明的矩形。

`Canvas.split(*, x_cuts=(), y_cuts=())` 创建带显式 CSS 像素或比例切线的普通
Canvas 网格；无效切线直接报错，不会被排序或忽略。Full 与 Layout 配方拒绝切分画布，
Style 捕获与 `apply_style` 则保留切线。
`canvas.subgrid(row, column, child, ...)` 在网格锚点放入嵌套 Canvas；
`canvas.panel` 也以与 Plot 相同的网格、跨度、按名覆盖和自由矩形形式接受子 Canvas。
嵌套面板用完整带前缀的 `PanelPath` 寻址；嵌套预留槽或空槽用
`RectRef.slot(row, column, *, owner=...)` 绑定。嵌套固定图片和冻结内容保留自己
的画框，不把内部轴或投影变成外层 Canvas 的图层。

用 `layout.TrackSize` 声明轨道尺寸：`natural()`、`fixed(px)`、`weight(w)`、
`minmax(min_px, max_px)` 和 `aspect(opposite_index, width_per_height)`。
比例轨道只使用单一对轴轨道（不含间隙与边槽），要求有限正比例和范围内的对轴索引，
不随内容增长。用 `Canvas.align(axis, panels, box=..., edges=...)` 对齐兄弟 Plot
的科学绘图区或已分配面板框：`box="plot_area"` 要求具有单一直接科学绘图区的兄弟
Plot，`"allocated"` 可对齐文字、元素、坐标轴、图片与嵌套 Canvas 等作为整体的面板。
无效选择器、少于两个成员、跨层目标或非 Plot 的 plot-area 目标都会报错且不改变
Canvas。对齐只改变几何，各成员保留自己的域、刻度和标签；`range_group`／
`scale_group` 的显式共享规则见[分面与 Canvas](#composition)，冲突窗口或不兼容
刻度策略会在回调前失败。

`plot.component(item, *, side=None, gap=None, facet=None, target=None)` 附加本地
`Element`、`Text`、`TextPanel` 边轨、`GridLines`、借用的 `Axis` 与
`Ticks`、手写图例、表格和固定媒体。在分面 Plot 上，除无目标 GridLines 外的每条
边轨、借用轴、GridLines 声明或浮放组件都必须显式选择占用面板；无目标 GridLines
覆盖所有占用面板。`facet=` 选择一个字面原始键或有类型交叉地址，`target=` 接受
`"all"`、一个 `PanelPath`、路径序列或可复用 `PanelSelection`。无效目标不会
改变已有组件。`get_components()` 按顺序返回 `PlotComponent` 快照，提供
`side`、`gap`、`get_target()` 和对应来源 getter；重新附加视图会保留 side、
gap、目标、网格断轴与放置，除非显式覆盖。浮放组件通过
`plot.component(item, at=..., box=..., ...)` 或
`plot.component(Placement(...))` 添加；Full 配方拒绝浮放组件。用
`GridLines.major(axis)`／`GridLines.minor(axis)` 与
`Axis.from_panel(path, axis)` 借用刻度位置，并可在 `compose` 与 `Placement`
中直接使用 `Axis.from_panel(...)`、独立 `Axis` 与 `Ticks`；`GridLines`
和浮动轴仍被放置配方拒绝。

`Element.group(children).layout(BadgeLayout())` 或自定义
`layout.ComponentLayout` 为独立组或 Plot 组件边轨添加响应式布局。布局协议通过
`intrinsic(ctx)` 与 `measure(ctx, constraints)` 返回 `ComponentPlan` 或
`ComponentFitMiss`，保留真实尺寸、基线、墨迹与裁剪测量。上下文只在当前同步调用与
所属线程有效；过期上下文、跨宿主计划与放置都会拒绝，原 Python 异常原样传播，冻结
输出不会重跑布局。响应组可以嵌套响应组；普通组可让图标与标签作为一个整体移动。
Plot 图层、叠加、`LegendSymbol.build` 与配方不支持响应式布局。沿曲线排字使用
`Element.pathtext(path, "North", transform="local")` 配合 `Path2D`。

`guides.Legend` 声明、`Legend.groups([...])`、`LegendGroup`、`LegendEntry`
与 `LegendSymbol` 都可直接附加或放置。
`plot.legend_content(prepend=..., append=..., edit=..., replace=...)` 及
Canvas 对应方法在未编辑基线上修改自动图例；`replace=` 与增量关键字互斥，无参数则
恢复自动生成。`get_legend_content()` 返回只读 `LegendContent` 快照。
`LegendRef.group(...)`、`LegendEdit` 与 `LegendAnchor` 可用于替换或增量插入、
删除、移动和更新原生组与成员；引用要求拥有者具有自动基线。
`Legend.shared()` 与 `Legend.from_panel(path)` 可通过
`Canvas.panel(Placement(...))` 或 `plot.component(...)` 移动整份有效图例；每份
图例只能有一个可编辑目标。配方拒绝手写或路由图例放置。
`LegendSymbol.image(asset, ...)` 直接包装 `ImageAsset`，不重新读取路径；
`LegendSymbol.build(callback, ...)` 按声明身份在每次有效操作中调用一次回调，
传播异常并允许重试。`LegendGroup.colorbar(scale, ..., domain=...)` 与
`AlphaMapping` 构造独立色条或透明度声明；冲突域立即失败，无域色标在准备时校验。

### 分面：拆分单图与共享轴

用 `facet_grid`、`facet_column` 或 `facet_wrap` 按行或列拆分一张图
（Rust 对应 `FacetSpec` 的用法见[分面与 Canvas](#composition)）。图放入 Canvas 后，
每个分面板有不同的路径，例如 `PanelPath.root().panel(name).facet(("N", "dry"))`，
Rust 中为 `PanelPath::from((0, 1)).facet("B")`。分面地址沿用 `layout` 的
仅层级模型：`FacetKey.raw(key)` 把 tuple 等原始键保留为一个层级，
`FacetKey.nested(*levels)` 组合至少两个层级，`FacetMargin.total()` 选择不同于
字面 `"all"` 的汇总总计。`FacetCell.single(level)` 与
`FacetCell.grid(row, column)` 构造地址；单项 tuple 键须用
`FacetCell.single(...)`，二元组地址则是网格。相等与哈希保留 Python 中 `True`、
`1`、`1.0`、`-0.0` 与 `0.0` 的区别。字面 `"all"` 仍是原始键；
`target="all"` 才广播。

用 `p.facet_empty("keep")` 显示观测层级之间缺失的交叉。可用
`p.text_annotation(TextPosition.axes(0.5, 0.5), "无样本", facet=("S", "dry"))`
添加说明。比例从左下角起算；空面板可以设置主题与显式相对文字，但没有数据轴。
默认策略为 `"drop"`；`Plot` 与 `Faceted` 都用 `get_facet_empty()` 读取，
独立根用 `Faceted.facet_empty(...)` 设置。

`theme_in(theme, facet=... | target=...)`、`axis_in(...)` 与
`get_theme_in(path)` 操作局部主题槽与轴覆盖。只保存显式主题槽：根自身主题／缺省及
继承后的有效主题不会成为面板槽；`target="all"` 为所有占用面板写入显式槽。
`theme_in(None, ...)` 清除槽位。`axis_in` 接受与 Plot 相同的选项和局部次轴，
并以固定接收者基线做原子校验。Plot 与 `Faceted` 都提供
`select_panels(*, row=None, column=None, margins=True)`，立即按原键规则校验并
返回可复用的 `layout.PanelSelection`，不保留拥有者；把它作为 `target=` 传入时，
会在当前接收者快照上重新解析。`Plot.component(...)` 对边轨、GridLines、借用轴与
浮放组件沿用相同的 `facet=`／`target=` 解析，包括 `PanelSelection`。

`facet_space("equal" | "by_x_span" | "by_y_span" | "by_both")` 与
`get_facet_space()` 选择和读回轨道空间分配；`facet_axes(mode, labels=None)`
选择主轴刻度显示，并拒绝 `mode="outer", labels="all"`。
`facet_shrink(bool)` 选择输出／几何或原始样本的位置训练，只接受严格 Python
`bool`；`get_facet_shrink()` 未声明时返回 `None`。
`facet_scales("fixed" | "free_x" | "free_y" | "free")` 与
`facet_order(*, rows=None, columns=None)` 原子更新分面根，错误输入时不改变顺序、
主题和尺度。`get_panel(PanelPath)` 返回带独立回调与双主题的精确图族 Plot；
`replace_panel(path, plot)` 替换一个原键并隔离旧快照。Full 配方按取得顺序保存，
并通过 `RecipeFigure::Faceted` 重建；共享尺度冲突在准备时检查，因此可改用
`free_y` 等相容组合重试。

独立 Plot 通过 `facet_series(panels, *, layout=...)` 组成 `Faceted` 根，
其中 `panels` 是有序的 `(原键, Plot)` 对，`layout.FacetLayout` 选择行、列、
网格或折行布局。每一项在迭代时被快照，不保留外部 Python Plot 或来源表；重复键、
错误维度、空输入和非 Plot 项会尽早拒绝。`Faceted` 支持 `copy`、`size`、
主题与配对 getter、`theme_in`、`facet_scales`、`facet_order`、
`facet_axes`、`preflight`、`layout_report`、渲染与拾取、标准发布方法、
`compose` 及 Full `get_recipe`／`recipe`；它也提供
`elements`／`element_ref`／`element_info`／`element_properties`／
`read_element` 及受支持的元素编辑方法、`data_roles` 与 `data`，参数、引用
和错误与 Plot／Canvas 相同。用
`series.legend_policy("shared").legend_composition("separate")` 将各独立面板
相容的键合并成一份带分节的图例；`"hidden"` 隐藏图例，`"per_plot"` 恢复各图
自己的设置。共享尺度冲突在准备时检查；`get_panel` 仍返回各面板本地图例。

### 从表或数组按组绘图

`facet_map` 从表或数组构造 `Faceted`。通过局部名称到来源选择器的映射声明函数
读取的列。例如，按站点绘制质量与时间的关系，再按地区汇总：

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import PanelDraw
from lichtung_plot.layout import FacetVars

table = pd.DataFrame({"region": ["N", "N", "N"], "site": ["A", "B", "A"],
                      "time": [1., 2., 3.], "mass": [3., 4., 5.], "id": [10, 11, 12]})
points = PanelDraw.function(
    lambda s: lp.scatter(x=s.numeric("t"), y=s.numeric("m")),
    numeric={"t": "time", "m": "mass"},
)
page = lp.facet_map(table, row=FacetVars.nested("region", "site"), draw=points)
page.source_rows("id").facet_margins(over=["site"])
```

每个占用面板收到只读的 `data.PanelData`。`s.data` 只暴露已声明字段
（`numeric`、`category`、`boolean`、`id`）；`s.slots` 给出母观测位置，
`s.source_rows` 给出已绑定标识。直接传入原生列可以保留这层关系。重绑标识会重跑
受影响画法；渲染与重排不会。

`page.map_facets(draw, target=selection, mode="overlay")` 追加图层，
`"replace"` 替换子图；一批失败时保留先前的子图。
`facet_margins(over=..., mode="independent", draw=...)` 只合并点名字段；默认
`"nested"` 也合并其内层字段。`facet_shrink(False)` 将相同科学量的原始测量纳入
位置域训练。函数画法只在当前进程内有效。

图已按行分面时，`plot.map_facets(lp.scatter)` 用已捕获的 X、Y 角色构造新根。
传入 `draw_options={"y": "mass"}` 时只从表中读取新选列。函数画法可用 `s.x`
和 `s.y` 读取原角色。原图及其图层与新根保持独立。直接使用原生构造函数时，把参数
放进 `draw_options`，例如
`lp.facet_map(table, row="site", draw=lp.scatter, draw_options={"x": "time", "y": "mass"})`；
`map_facets` 和 `facet_margins` 同样适用。面板自动提供字段，因此省略 `data`。
这些画法可以保存进 Full 配方。

完整 Plot 配方也可通过 `PanelDraw.recipe` 复用，例如
`draw=PanelDraw.recipe(Recipe.read("pair.toml"), bind={"data": PanelRole.DATA})`。
从 `lichtung_plot.recipe` 导入 `Recipe`，从 `lichtung_plot.data` 导入
`PanelRole`。画法快照声明，只从传入的表取这两个字段，不读取子配方的默认文件。
`PanelRole.X`、`Y`、`VALUE` 要求母图具有真实角色；名为 `"x"` 的列不会创建
角色。

把已有 `Plot` 作为 `draw=` 传给 `facet_map`、`map_facets` 或
`facet_margins` 时，每个目标得到拥有自己行、标识、轴与回调的独立快照。父图修改
`source_rows`／`hue`／`group` 不会改写它，之后修改源 Plot 也不会影响已挂载
副本。Full 捕获把它保存为 `draw.plot`；投影 `PanelDraw.recipe` 保存为
`draw.recipe`；函数只在当前进程有效，Full 捕获会报告实际画法路径（此处为
`faceted.map.draw`），不会再次运行函数。

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import DataRole, PanelDraw, PanelRole
from lichtung_plot.layout import PanelPath

table = pd.DataFrame({"group": ["A", "B", "A"], "x": [1., 2., 3.], "y": [4., 5., 6.]})
fit = lp.line(x=[0., 4.], y=[1., 5.]).source_rows([70, 71])
page = lp.facet_map(table, row="group", draw=fit).source_rows([20, 21, 22])
assert page.get_panel(PanelPath.root().facet("A")).data(DataRole.X).source_rows == (70, 71)

inner = lp.scatter(pd.DataFrame({"x": [0.], "y": [0.]}), x="x", y="y").get_recipe()
projected = PanelDraw.recipe(inner, bind={"data": PanelRole.DATA})
assert lp.facet_map(table, row="group", draw=projected).get_recipe().bindings()

local = PanelDraw.function(
    lambda s: lp.scatter(x=s.numeric("x"), y=s.numeric("y")),
    numeric={"x": "x", "y": "y"},
)
local_page = lp.facet_map(table, row="group", draw=local)
local_page.encode("svg")
try:
    local_page.get_recipe()
except lp.DataError as error:
    assert "faceted.map.draw" in str(error)
```

### 边际图、矩阵、插图与局部放大

`lp.marginal(data, x=..., y=..., joint=..., top=..., right=...)` 在
`PanelPath.root().marginal(region)` 挂载区域画法。`MarginalRegion.JOINT`、
`MarginalRegion.TOP` 与 `MarginalRegion.RIGHT` 选择区域。Joint 接收成对 X／Y；
Top 取成对 x 作为 `Value`，Right 取成对 y 作为 `Value`。函数通过 `s.x`／
`s.y` 或 `s.value` 读取投影；已有 `Plot` 保留自己的行。Right 的物理 X 是
统计量轴，因此对 `right=lp.qq`，`axis_in("x", target=right, ...)` 编辑理论正态
分位数轴。观测在 Right 沿纵向排列，在 Top 和 Matrix 单变量格沿横向排列。
`get_panel(path)` 返回采用物理轴的独立快照。其 Full 配方只在需要时记录
`axis_order = "transposed"`，例如 Right 直方图或 Top Q-Q 图；同侧重挂保留物理轴
与图层。独立捕获的投影 `xy`／`samples` 配方保留非连续 `row_slots` 及原始
列槽与标识（`row_slots` 仍要求原始长度的列）；回调格式器等无法移植的声明会按实际
原因拒绝捕获。若希望新数据重新计算成对成员，请导出父图。
`theme_in(None, target=path)` 清除显式槽位。

`lp.matrix(data, x_vars=cols[...], y_vars=cols[...], corner=True)` 选择有序原键
矩形。`PanelPath.root().matrix(x, y)` 与 `pair_mark(x, y, ...)` 按原键寻址，
而 `corner` 在匹配键前按位置遮罩（行对角线右侧的列），因此被遮罩的键对会拒绝
`pair_mark`。`pair_mark` 覆盖一个已占用键对，`clear_pair_mark` 恢复
`diagonal`／`off_diagonal`／`lower`／`upper`；没有其他规则时清除最后一个
键对会恢复原生 Matrix 配方。`theme_in`／`axis_in` 接受显式区域路径或
`target=[...]` 列表编辑已挂载画法；未挂载的原生默认区（没有挂载子图的内置核密度、
密度或散点）需单独选择，混入原生默认区和已挂载区域的批次会原子失败。插图
`target` 批次不同，可同时选择两者。按行分面的图也接受 `facet=`。

```python
import pandas as pd
import lichtung_plot as lp
from lichtung_plot.data import DataRole, PanelData
from lichtung_plot.layout import MarginalRegion, PanelPath

right = PanelPath.root().marginal(MarginalRegion.RIGHT)
top = PanelPath.root().marginal(MarginalRegion.TOP)
def counts(s: PanelData):
    return lp.histogram(samples=s.value).bins(count=5)
chart = (lp.marginal(x=[1., 3., 0., 2.], y=[1., 4., 2., 3.], top=counts, right=counts)
         .source_rows([10, 11, 12, 13])
         .theme_in(lp.Theme.science(), target=[top, right])
         .axis_in("x", target=right, title="count"))
assert chart.get_panel(right).data(DataRole.SAMPLES).source_rows == (10, 11, 12, 13)
chart.theme_in(None, target=right)

frame = pd.DataFrame({"t": [0., 2., 1.], "v": [2., 1., 4.], "w": [1., 3., 2.]})
fit = lp.line(x=[0., 4.], y=[1., 5.]).source_rows([70, 71])
grid = lp.matrix(frame, x_vars=lp.cols["t", "v"], y_vars=lp.cols["v", "w"],
                 corner=True, lower=fit).source_rows([10, 11, 12])
cell = PanelPath.root().matrix("t", "w")
assert grid.get_panel(cell).data(DataRole.X).source_rows == (70, 71)
grid.pair_mark("t", "w", "blank").clear_pair_mark("t", "w")
grid.encode("svg")
```

`plot.inset(child, *, rect, facet=None, target=None, connectors=False, source_window=None)`
把子图 Plot 快照到父图最终科学绘图区，并返回原父图。裸
`(left, top, width, height)` 四元组是父绘图区比例；固定 CSS 像素使用
`LayoutRect.pixels(...)`，也可用 `LayoutRect.fraction(...)`。分面父图必须给出
`facet`（一个字面原始或交叉分面键；`facet="all"` 只匹配名为 `"all"` 的
字面键，绝不广播）或 `target`（`"all"` 广播、单个 `PanelPath`、
`PanelSelection` 或路径序列）；两关键字互斥，显式目标须指向占用面板。Matrix 和
Marginal 可作为插图子图。要在复合图内部放置插图，给 `target` 传一个或多个实际
区域路径，例如 `PanelPath.root().marginal(MarginalRegion.RIGHT)`；各区域使用自己的
最终绘图区和同一个原始插图槽。

`connectors=True` 将源区域边框连到插图。省略 `source_window` 时，只有父子两轴
确实对应，原生基础才会从子图实际最终窗口推断父图标框。传入
`AxisWindow2D(x=(lo, hi), y=(lo, hi))` 作为 `source_window`，可在父图数据坐标中
标出明确区域而不改子图窗口；其有类型数值、日期、时刻与时长端点及校验保留纳秒、
时区元数据与 fold 读回。每个选中子图位于
`PanelPath.root().facet(key).inset(index)`（单面板父图为
`PanelPath.root().inset(index)`），嵌套按声明顺序追加 `.inset(...)`。广播在
每个占用面板挂载独立实例；`PanelPath.inset(index)` 沿用非负整数协议接受
`SupportsIndex`。子图文字度量、轮廓、元素、编辑、投影、拾取、嵌套插图与重复
Canvas 挂载都通过各自实际 `PanelPath` 解析。插入时先在 rect／target 转换与
`PanelSelection` 解析前快照接收图，并快照子图配置与回调而不保留外部子 Plot；
过期提交原子失败，原 Python 异常原样传播；配方导出拒绝插图。

`Canvas.facet_zoom` 挂载名为 `context` 与 `zoom` 的两份可编辑快照。可指定
`x_limits`、`y_limits` 或两者；细节图使用相同观测，未指定的轴跟随全貌图，
包括自动范围。只指定 x 范围时，第一次渲染共享 y。随后为峰值单独设置 y 窗口，
并在全貌图上标出稍宽的区间：

```python
from lichtung_plot import Canvas, line
from lichtung_plot.coordinates import AxisWindow2D
from lichtung_plot.layout import ZoomRegion

signal = line(x=[0., 12., 13., 14.5, 30.], y=[0., 2., 8., 3., 1.]).x_limits(0., 30.)
page = Canvas.facet_zoom(signal, x_limits=(12., 14.5), zoom_ratio=1.5).size(960, 400)
overview = page.render()
page.axis_in("zoom", "y", window=(1., 9.))
marker = AxisWindow2D(x=(11., 15.), y=(0., 9.))
page.set_zoom_region(ZoomRegion("context", "zoom", source_window=marker))
assert page.get_zoom_regions()[0].source_window == marker
detail = page.get_panel("zoom").title("Peak")
assert page.render().encode("svg") and detail.render().encode("svg")
```

`source_window` 只改全貌图标框。省略它时，参照带与两条连线跟随细节图的实际窗口；
用 `show_region` 与 `connectors` 分别控制显隐。`side` 将细节图放在 `left`、
`right`（默认）、`top` 或 `bottom`，`zoom_ratio` 设置相对轨道权重。
`get_panel` 返回独立 Plot。可用
`page.axis_in("zoom", "y", window="auto")` 让挂载细节图自动定范围，或用
`page.set_zoom_region(ZoomRegion("context", "zoom", inherit_axes=("y",)))`
重新跟随全貌图；`page.remove_zoom_region("context", "zoom")` 解除关系后仍保留
两板。

### 表格与可复用配方

`Table` 声明和独立 `Cell` 通过同一 `plot.component(..., side=..., gap=..., facet=...)`
边轨路径附加。挂载表保留单元值、来源、显示覆盖、跨度、表头、轨道、数值格式以及
显式或构造默认主题；`get_components()[i].get_table()` 返回隔离的 `Table` 快照
（其他类型返回 `None`），重新附加视图会保留 side、gap、目标和主题，不替换来源表。

```python
from lichtung_plot import NumericFormat, Text, scatter
from lichtung_plot.plots import Cell, Table

table = (
    Table.empty(2, 2)
    .set_cell(0, 0, "A")
    .set_cell(0, 1, 3)
    .set_cell(1, 0, "B")
    .set_cell(1, 1, 5)
    .column_headers(["site", "n"])
    .table_value_format(1, NumericFormat.from_specifier(".1f"))
)
cell = Cell("total", display=Text("All sites"), column_span=2)
host = (
    scatter(x=[0.0, 1.0], y=[1.0, 2.0])
    .size(640, 420)
    .component(table, side="bottom", gap=6.0)
    .component(cell, side="right", gap=4.0)
)
host.encode("svg")
```

配方捕获实际输入选择与配置，便于以后只提供新观测而不把旧数据写进 TOML。用
`get_recipe()`／`recipe(path)` 取得完整配方；用 `get_recipe(scope="style")` 与
`apply_style(...)` 只转移适用外观，保留目标数据与文字；用 `scope="layout"`
保留具名 Canvas 槽位与网格策略供之后填充。用 `recipe.build(...)` 换绑新观测；
先查看 `recipe.bindings()` 中的绑定名与要求类型。完整配方会返回具体图或图族对象。
函数、进程内回调和不可移植声明会在捕获时报出实际原因，不会被静默替换。
`CompositionPlan` 在自身原生或固定基图上保留有序放置序列。Rust 对应接口为
`get_recipe`、`get_recipe_with_scope`、`recipe::Bindings` 和 `build_with`；
重建完整配方返回实际的 `RecipeFigure` 变体。

要让路径文字轮廓弯曲，使用 `plot.pathtext(route, "North", bend=True)` 或
`Element.pathtext(route, "North", bend=True)`，其中 `route` 可为 `Path2D` 或
实时 `ElementRef`；独立表可用
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`。
用 `element.get_path_text().bend` 读取设置。连续弯曲文字需要轮廓 SVG 或 PNG。
Full 配方保存 `guide.bend` 以及原 `Path2D` 或独立图层的 `x`／`y` 选择；
请向重建后的图重新取得引用。用 `repeat_groups(true)` 标注每个原始连接组，
用 `group(key)` 修改单个标签。Style 配方按具名图层和组内同一位置匹配路径标签，
保留目标的文字、路径、方向、站点、弯曲、间距和逐组编辑；普通文字元素不能代替路径
标签。

### 完整 Python 参考程序

下面四个示例使用受支持的输入路线和同一个原生渲染器。按[运行完整示例](#build-docs)
选择好安装环境后，从仓库根目录运行，例如：

```sh
"$LICHTUNG_PYTHON" -I -B bindings/python/examples/scientific_composition.py
```

不传参数时示例写入当前工作目录；可传一个可选目录参数重定向输出。每份完整源码都
包含输入构造、组合及三次发布。

<a id="python-inputs"></a>
### 四条输入路线中的同一实验

[English](../en/index.html#python-inputs)

![通过原生 Python、NumPy、pandas 和 eager Polars 展示相同的合成实验](gallery/python-inputs/four_inputs.svg)

四个面板绑定相同的时间、响应和队列值。NumPy 按位置选择列，pandas 和 Polars 按
名称选择字段。未绑定的 pandas Decimal 列与 Polars Struct 列说明：绑定所选变量不会
转换整张表。这是同一实验经四条输入路线的展示，每个面板都标注相同单位。

```python
{{#include ../../../../bindings/python/examples/four_inputs.py:example}}
```

[完整源码](examples/lichtung-plot-python/four_inputs.py) ·
[原尺寸 SVG](gallery/python-inputs/four_inputs.svg) ·
[可选文字 SVG](gallery/python-inputs/four_inputs_text.svg) ·
[PNG 预览](gallery/python-inputs/four_inputs.png) · [Python 接口](#python)

<a id="python-figures"></a>
### 科学组合图：四种不同的输入约定

[English](../en/index.html#python-figures)

![Python Line、Bar 区间、不可用 Forest 估计及带注释 Heatmap](gallery/python-figures/scientific-composition.svg)

多列 Line 保留真实时间坐标和独立系列。Bar 使用给定示意边界，不从样本计算置信
区间；Forest 通过显式状态标记不可用估计，不从空值推断；Heatmap 高亮是独立布尔
数据，不是单元过滤器。四个面板都使用合成值，并标明各自变量。

```python
{{#include ../../../../bindings/python/examples/scientific_composition.py:example}}
```

[完整源码](examples/lichtung-plot-python/scientific_composition.py) ·
[原尺寸 SVG](gallery/python-figures/scientific-composition.svg) ·
[可选文字 SVG](gallery/python-figures/scientific-composition-text.svg) ·
[PNG 预览](gallery/python-figures/scientific-composition-preview.png) · [Python 接口](#python)

<a id="python-alpha"></a>
### 透明度映射：给定覆盖度不等于置信度

[English](../en/index.html#python-alpha)

![Python 分类观测透明度与数值 Heatmap 单元透明度](gallery/python-alpha/alpha-mappings.svg)

Scatter 映射把给定覆盖类别转换为不透明度系数；Heatmap 用原生线性映射处理给定
覆盖比例。信号数值和颜色仍与覆盖度分开。两种表达都不声称统计置信度，不删除观测，
也不改变数值。

```python
{{#include ../../../../bindings/python/examples/alpha_mappings.py:example}}
```

[完整源码](examples/lichtung-plot-python/alpha_mappings.py) ·
[原尺寸 SVG](gallery/python-alpha/alpha-mappings.svg) ·
[可选文字 SVG](gallery/python-alpha/alpha-mappings-text.svg) ·
[PNG 预览](gallery/python-alpha/alpha-mappings-preview.png) · [Python 接口](#python)

<a id="python-results"></a>
### 独立观测与给定展示比较

[English](../en/index.html#python-results)

![Python 给定趋势与带，以及 Bar 区间、观测和比较括号](gallery/python-results/supplied-results.svg)

四个给定趋势位置及其带与六个独立观测、一个整层图例身份并存。Bar 有三个给定
区间、六个独立点和两项给定比较。字面 `left_value="Control"` 显式广播到两个
右侧结果，不是猜测长度为一的变量。边界和展示 p 值为示意：渲染器不拟合趋势、
不计算检验，也不调整 p 值。

```python
{{#include ../../../../bindings/python/examples/supplied_results.py:example}}
```

[完整源码](examples/lichtung-plot-python/supplied_results.py) ·
[原尺寸 SVG](gallery/python-results/supplied-results.svg) ·
[可选文字 SVG](gallery/python-results/supplied-results-text.svg) ·
[PNG 预览](gallery/python-results/supplied-results-preview.png) ·
[Python 接口](#python) · [返回图库](#gallery)
