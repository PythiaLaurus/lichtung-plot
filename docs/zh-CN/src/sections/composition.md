<a id="composition"></a>
## 分面与 Canvas

[English](../en/index.html#composition)

用 `FacetSpec::row`、`column`、`grid` 或 `wrap` 按行拆分同一张图。
`wrap` 的列数须为正。分面图可占用一个 Canvas 锚点；例如挂在第 0 行第 1 列时，
`PanelPath::from((0, 1)).facet("B")` 选中该处原键为 `"B"` 的板。各板默认继承这张图的有效主题。
用 `plot.theme_in(PanelPath::root().facet("B"), Theme::science())?`
单独设置 B 板主题，传入 `None` 恢复继承。条带和绘图区使用单板主题，
共享标题和板间距仍由父图决定。

要在 B 板右侧预留一条实测边轨，可向 `plot.component_with` 传入
`ComponentOptions::side(AxisSide::Right).gap(4.)?.target(ViewTarget::facet("B"))`。
轴可沿用自己的侧别。例如，
`plot.component_with(Axis::from_panel(PanelPath::root().facet("A"), AxisRef::X), ViewTarget::facet("B"))?`
在 B 板旁显示 A 板的横轴。供轴路径为根时，每块接收板都借用自己的轴。
空交叉不能提供轴，也不能挂接边轨。

要在 B 板按 A 板的刻度位置绘制网格，可用
`plot.component_with(GridLines::major(&Axis::from_panel(PanelPath::root().facet("A"), AxisRef::X)), ViewTarget::facet("B"))?`。
其他板保留各自的网格。挂接网格时省略目标，则应用到每块实板。

若只想在 B 板上浮放标签，不预留空间，可用
`plot.component_with(Placement::at(Text::new("detail"), (12., 8.))?, ViewTarget::facet("B"))?`。
偏移量从 B 板绘图区的左上角量起。用 `ViewTarget::Each` 时，各实板使用自己的原点和投影。
要编辑共享组件，先对任一板的组件引用调用 `.declaration()`。

Python 通过 `plot.component(item, *, side=..., gap=..., facet=..., target=...)` 及
`Placement`／`at=`／`box=` 快捷方式沿用同一套占用板选择：`facet=` 保留一个原始键
（包括字面 `"all"` 与 tuple 地址），`target=` 接受 `"all"`、`PanelPath`、路径序列或
`PanelSelection`。无目标 `GridLines` 仍覆盖所有占用板；`get_components()` 视图通过
`get_target()` 读回目标，重挂时保留目标，除非用 `facet=`／`target=` 显式替换。

用 `plot.inset_with(&detail, rect, InsetOptions::default().facet("B"))?`
把细节图放到 B 板。矩形从 B 板绘图区的左上角量起。要在多块板上放置，
可用 `.target(cells)` 传入 `select_panels` 选出的板，或用 `.target(ViewTarget::Each)`
选全部实板。各板的插图可独立编辑。插图按整张图的声明次序从零编号：
若第一幅只放在 A 板，第二幅放在全部实板，B 板上第一幅可见插图的路径就是
`PanelPath::root().facet("B").inset(1)`。

用 `canvas.legend_policy(CanvasLegendPolicy::Shared)` 合并按行分面图和相邻图的相容图例。
要引用某板的条目，向 `LegendRef::owner` 传入完整路径，如
`PanelPath::from((0, 1)).facet("B")`。即使两板共用调色板，也只能引用该板实际贡献的条目。

每一维默认按首次出现排列。两个站点中要把 B 排在前面，可用
`FacetSpec::column(stations).column_order(["B", "A"])?`。每个原键须恰好出现一次。
网格的 `row_order` 和 `column_order` 分别控制两侧；折行布局先按 `column_order`
排好全部键，再折行。已编辑过单板时，克隆 `get_facet()` 读到的声明，设好顺序后再交回
`facet`，编辑会跟随原键。新建声明则替换整个分组。

要批量编辑北区的普通板，可用 `let north = PanelSelection::new().row("N").margins(false);`
定义规则，再用 `let cells = plot.select_panels(&north)?;` 取出当前板的路径。
把 `cells` 交给 `theme_in` 或 `axis_in`，这些路径固定不变。另一张图的站点可能不同，
在那张图上复用 `north` 即可重新选板。

已挂载的 Matrix 与 Marginal 区域沿用同一显式路径，例如
`PanelPath::root().matrix(x, y)` 或 `.marginal(MarginalRegion::Right)`；挂在 `Faceted`
根上时加 `facet(...)` 前缀。`theme_in`、`axis_in` 与 `overlay_with` 作用于该物理子图；
显式 `ViewTarget::members([...])?` 列表让每个所选已挂载区域只编辑一次，重复路径也不会
重复应用。使用内置默认画法的区域（如 KDE 或散点）需单独选择；
混选默认区与已挂载区域会使整批编辑失败。插图的 `target` 可以同时选择这两类区域。区域路径在重排和换绑后仍跟随原变量键或原区域；
整板选择器不会隐式下探到 Matrix 或 Marginal 子图。

用 `spec.empty(FacetEmpty::Keep)` 保留网格中没有样本的交叉。例如 S 与 a 各自出现过，
但没有一起出现，可以添加
`PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "无样本")?.facet(("S", "a"))`
在板心说明。该板和条带可设主题，但没有科学轴。广播和 `select_panels` 仍只选有观测的板。

用 `spec.axes(FacetAxes::OuterLabels)` 保留每板刻线，仅在每列最下方、每行最左侧
标注刻度。`Outer` 也隐藏内部刻线。独立图组用 `series.facet_axes(FacetAxes::OuterLabels)`。
即使末行没排满，每列最下方的实有板仍有标签。

要让 x 可见范围更大的板更宽，可用
`spec.scales(FacetScales::FreeX).space(FacetSpace::ByXSpan)`。每列按变换后
最大的可见跨度分配宽度，扣除断轴区间。`ByYSpan` 同理分配行高，`ByBoth`
同时控制两维。布局优先保证文字和板的最小尺寸。

用 `Plot::facet_map(spec, inputs, draw)?` 按每组的原始行构图。同一套画法形式也适用于
`Faceted::map_facets` 与 `facet_margins_draw`。已有 `Plot`（按值或引用）是独立画法：
每个目标得到保留自己行、标识与回调的快照，保存为 `draw.plot`；父图重绑 `source_rows`
不会改写它。可移植的投影画法从 `PanelDraw::recipe(&pair)` 开始，绑定面板输入，例如
`.bind("x", PanelRole::X)?` 与 `.bind("y", PanelRole::Y)?`，保存为 `draw.recipe`。
普通函数在挂接时构造子图，只在当前进程有效。Full 捕获会在实际画法路径
（这里是 `faceted.map.draw`）失败，不会再次调用函数。加上 `.facet_margins(["site"])?`
后，即使各站样本量不同，小计也会从各站的原始行重新计算。

```rust
use lichtung_plot::{
    data::{DataRole, PanelData, PanelDraw, PanelInputs, PanelRole, SourceRows},
    layout::{FacetSpec, PanelPath},
    CategoryValues, NumericValues as N, Plot, Result,
};

fn facet_draws() -> Result<()> {
    let fit = Plot::line(N::new("x", [0., 4.]), N::new("y", [1., 5.]))
        .source_rows(SourceRows::new([70, 71])?);
    let spec = FacetSpec::column(CategoryValues::new("site", ["A", "B", "A"])?);
    let inputs = PanelInputs::new()
        .numeric(DataRole::X, N::new("x", [1., 2., 3.]))?
        .numeric(DataRole::Y, N::new("y", [3., 4., 5.]))?
        .source_rows(SourceRows::new([10, 11, 12])?)?;
    let page = Plot::facet_map(spec.clone(), inputs.clone(), &fit)?
        .source_rows(SourceRows::new([21, 22, 23])?)?;
    let a = PanelPath::root().facet("A");
    assert_eq!(
        page.get_panel(&a)?.data(DataRole::X)?.source_rows().map(SourceRows::as_slice),
        Some(&[70, 71][..])
    );

    let pair = Plot::scatter(N::new("x", [0.]), N::new("y", [0.])).get_recipe()?;
    let projected = PanelDraw::recipe(&pair)
        .bind("x", PanelRole::X)?
        .bind("y", PanelRole::Y)?;
    let _ = Plot::facet_map(spec.clone(), inputs.clone(), projected)?.get_recipe()?;

    let local = PanelDraw::function(|s: &PanelData| Ok(Plot::scatter(s.x()?, s.y()?)));
    let local_page = Plot::facet_map(spec, inputs, local)?;
    local_page.render()?;
    assert!(local_page.get_recipe().is_err());
    Ok(())
}
```

Full 配方在 `faceted.map` 保存这条规则。修改 `faceted.map.inputs.fields` 中的
测量列选择器，再重建就能同时更新各板和小计。重排后，局部编辑仍跟随原键。
函数画法可以输出成图，Full 配方无法保存函数本身。

已有独立图可用 `Plot::facet_series` 收为 `Faceted` 根，排序规则相同。
Canvas 可组合图、文字和其他组件。Matrix 和 Marginal 各有自己的科学布局。

在独立图组上，用 `series.legend_policy(CanvasLegendPolicy::Shared)` 合并相容的图例。
加上 `.legend_composition(LegendComposition::Separate)` 可以分节显示。
切回 `PerPlot` 即可恢复各子图的图例。

Canvas::grid 声明按行优先的拓扑。`panel` 消费精确 Plot，在异构存储边界擦除标记，
但不弱化验证。`panel_span(row,column,row_span,column_span,plot)` 拥有一个正矩形，
锚位于左上角。覆盖的槽位只是被占用，不是额外生产者。Plot／TextPanel 无论插入顺序
如何，严格插入遇到重叠都会失败；范围组选择本级锚位置或完整 `PanelPath` 图。

`set_panel(row,column,plot)` 和 `set_panel_span(...)` 明确覆盖区域。所有相交的 Plot／
TextPanel 都被整体移除，即使只重叠其非锚单元；旧占用的全部单元都释放，包括新矩形
之外的部分。例如布局 `A A B / A A C` 中只替换 `(1,1)`，结果为 `. . B / . X C`。
仅接触边缘而没有共享单元不算重叠。先验证跨度、边界并准备替换资源，再移除原有拥有者。
网格、表头和范围组请求不被静默改写，新的拓扑仍接受正常预检；再次导出会渲染完整组合。

```rust
{{#include ../../../../crates/lichtung-plot/examples/11_canvas_spans.rs:example}}
```

跨格 Plot 有一个连续绘图区及一套坐标轴、文字和图例。行标题不能切过其占用范围。
共享分类行带要求相同垂直占用范围及完整类别／标签选择策略；FirstColumnPerRow 不会
猜测不等高行带的对应关系。父级几何覆盖子图独立尺寸请求，声明轨道仍独立定位表头。

Canvas 根依次选择显式主题、捕获的本地缺省或 Publication。没有显式主题的子图继承
根有效主题，显式子主题完整替换它。
根文字、表头、TextPanel 和 Shared 图例外框使用 Canvas 外观，科学子图图元及坐标轴
使用 Plot 外观。

```rust
{{#include ../../../../crates/lichtung-plot/examples/04_canvas_themes.rs:example}}
```

Python 用 `range_group("x", ["overview", "detail"])`，Rust 用
`range_group(AxisRef::X, ["overview", "detail"])`，共享两个具名图的自动连续横轴范围。
坐标对同样选择本级的网格锚点，完整 `PanelPath` 在两种语言中都可穿过嵌套的
Grid／Split／Free 挂载点指向 Plot；同一子图重复挂载时各次挂载保持独立，除非显式共同入组。
Python `mode="ticks"`（Rust `range_group_with(AxisRef::X, RangeShare::Ticks, panels)`）还共享主／次刻度
位置与格式；默认域共享保留各板自己的刻度生成及格式化选择。一致的显式窗口优先，冲突的
窗口或不兼容的刻度声明在回调前报错。Python `clear_range_group(axis=None)`（Rust
`clear_range_group`／`clear_range_groups`）只作用于该 Canvas 层级声明的范围组；移除或
替换被范围组依赖的挂载会原子失败。Shared 图例保留原始身份／画笔兼容要求，使用 Canvas
的组合策略；alias 或样式冲突会报错，不作启发式合并，参见[主题](#themes)。

按行分面时，选一个实有板，例如 Python 的
`PanelPath.root().panel("study").facet(("N", "dry"))` 或 Rust 的
`PanelPath::from("study").facet(("N", "dry"))`。若只将这块板的横轴与邻图共享，
先在分面网格中放开横向范围（`facet_scales("free_x")` 或 `FacetScales::FreeX`）。
空交叉和整组都不能代替单板的轴。Full 配方换绑后按原键重新定位。

### 自动板标签与重复轴收集

`PanelTagSequence` 用 `lower_alpha`、`upper_alpha`、`decimal`、`lower_roman`
与 `upper_roman` 工厂描述自动板标识；前缀、后缀、一基起始值、阅读方向及嵌套策略均为不可变
Python 值。`Canvas.auto_panel_tags(sequence)` 设置本级规则，`get_auto_panel_tags()`
读取它，传入 `None` 可清除。`Canvas.collect_axes(policy)` 与 `Canvas.collect_axis_titles(policy)`
接受 `"none"`、`"x"`、`"y"`、`"both"` 或 `CollectAxes` 成员，并分别由
`get_collect_axes()` 与 `get_collect_axis_titles()` 读回。准备后的 `LayoutReport`
通过 `LayoutNode.panel_tag` 暴露实际标签，并以 `axis`、`kind`、`owner`、`members`
组成的真实 `AxisCollection` 报告实际连接的省略组。完整与 Layout 配方保留自动序列和收集策略；
Style 不替换它们。

```python
import lichtung_plot as lp
from lichtung_plot.layout import (
    AxisCollectionKind,
    CollectAxes,
    LayoutRole,
    PanelTagSequence,
)

def chart(y):
    return lp.scatter(x=[0.0, 1.0, 2.0], y=y).y_label("Value")

page = (
    lp.Canvas.mosaic([["left", "right"]]).size(720, 320)
    .panel("left", chart([2.0, 3.0, 4.0]))
    .panel("right", chart([1.0, 4.0, 2.0]))
    .range_group("y", ["left", "right"], mode="ticks")
    .auto_panel_tags(PanelTagSequence.lower_alpha(prefix="(", suffix=")"))
    .collect_axes("y")
    .collect_axis_titles("y")
)
assert page.get_auto_panel_tags() == PanelTagSequence.lower_alpha(prefix="(", suffix=")")
assert page.get_collect_axes() is CollectAxes.Y
assert page.get_collect_axis_titles() is CollectAxes.Y
report = page.layout_report()
tags = []
def collect(nodes):
    for node in nodes:
        if node.role is LayoutRole.PANEL_TAG and node.panel_tag is not None:
            tags.append(node.panel_tag.source)
        collect(node.children)
collect(report.nodes)
assert sorted(tags) == ["(a)", "(b)"]
assert {(group.axis.kind, group.kind) for group in report.axis_collections} == {
    ("y", AxisCollectionKind.TICKS),
    ("y", AxisCollectionKind.TITLE),
}
```

Python 用 `Canvas.align("x", ["upper", "lower"], box="plot_area", edges="both")`，
Rust 用 `Canvas::align(AxisRef::X, ["upper", "lower"])?`，对齐同一 Canvas 层级上直接
兄弟 Plot 实际科学绘图区的两端。Python 的 `edges` 还接受 `"start"`、`"end"`、`"center"`、
`"baseline"`；起边／末边采用物理 CSS 左／右或上／下，不随科学轴反向改变。面板选择器接受名称、
`(row, column)` 锚点或 `PanelPath`；`alignments()` 按声明顺序读回不可变
`layout.AlignmentGroup` 值（`axis`、规范 `panels`、`box`、`edges`），
`clear_alignments()` 与 `clear_alignment(axis)` 返回同一 `Canvas`。对齐只改变几何，
各成员保留自己的科学域、刻度、变换与标签，`range_group`／`scale_group` 仍执行各自
的科学检查。Python 的 `box` 接受 `"plot_area"` 或 `"allocated"`，分别对应
`AlignmentBox::PlotArea` 与 `AlignmentBox::Allocated`；`"allocated"` 对齐直接已填充
的网格锚点或自由面板实际获得的框，包括文字、元素、坐标轴、图片与嵌套 Canvas，而
`"plot_area"` 要求具有单一直接科学绘图区的兄弟 Plot。非法选项、选择器、重复地址、
少于两个成员、跨层级目标以及非 Plot 的 `"plot_area"` 目标都会失败且不改原 Python Canvas。

在 Rust 中可用 `AlignmentOptions::allocated` 对齐分配给面板的框。例如，让同一
Canvas 上的文字面板与图表匹配左右边缘：

```rust
use lichtung_plot::{coordinates::AxisRef, AlignmentEdges, AlignmentOptions, Canvas};

fn align_notes(page: Canvas) -> lichtung_plot::Result<Canvas> {
    page.align_with(
        AxisRef::X,
        ["notes", "chart"],
        AlignmentOptions::allocated(AlignmentEdges::Both),
    )
}
```

两个面板在各自原分配范围内采用共同的水平区间，文字按该宽度换行。`Start` 或
`End` 只移动所选边缘；`Center` 匹配中点。可选择同一 Canvas 上已填充的网格锚点或
自由面板（包括作为整体的嵌套 Canvas）。`RectRef::panel` 报告结果；网格单元和手写的
自由矩形保留原边界。硬最小值无法容纳时布局失败。对于兄弟 Plot，也可调用
`Canvas::align` 在其结果面板内对齐科学绘图区。`group.get_box()` 告知声明目标是
`AlignmentBox::Allocated` 还是默认的 `AlignmentBox::PlotArea`。Python 用相同的
`box="allocated"` 目标，并通过 `AlignmentGroup.box` 读回。

要对齐公式与较小标签的首行文字基线，在 Y 轴上对齐它们的首行文字基线。Rust 中
通过核心以及 ndarray 和 Polars 适配器均可使用：

```rust
use lichtung_plot::{coordinates::AxisRef, AlignmentOptions, Canvas, Text};

fn reading() -> lichtung_plot::Result<Canvas> {
    Canvas::grid(1, 2)?
        .size(540, 260)
        .panel(0, 0, Text::new("Reading"))?
        .panel(0, 1, Text::math(r"\frac{8}{3}"))?
        .align_with(AxisRef::Y, [(0, 0), (0, 1)], AlignmentOptions::baseline())
}
```

Python 明确使用相同的 allocated 目标：

```python
from lichtung_plot import Canvas, Text

page = (Canvas.grid(1, 2).size(540, 260)
    .panel(0, 0, Text("Reading"))
    .panel(0, 1, Text.math(r"\frac{8}{3}")))
page.align("y", [(0, 0), (0, 1)], box="allocated", edges="baseline")
```

`TextPanel` 优先使用标题的首行，没有标题行时使用正文首行。具有真实水平文字基线的
本地文字元素与响应组也可加入同一对齐。每个面板保留在分配宽度下选定的行。各面板框
的起始高度可不同，其他边或中心约束仍可同时生效。缺少或倾斜基线、或选定内容无法容纳
在原框中时布局失败。可用 `clear_alignment(&AxisRef::Y)` 清除所有 Y 对齐并保留 X
对齐。Python 的 `edges="baseline"` 直接映射到同一原生基线模式，且从不隐式改用
allocated 框：X、`"plot_area"` 及没有真实水平基线的成员都由原生层拒绝。

应在插入前配置精确类型的子图。Canvas 克隆共享不可变放置数据，编辑时分离；未改变的
原生 Plot 载荷仍共享，但不会与外部子图形成实时别名。需要借用式、失败安全编辑时，使用
`place_panel(row,column,row_span,column_span,item,overwrite)`。
出错后 Canvas 仍可用，未共享时也不复制不断增长的
拥有者集合。消费式放置构建器使用同一修改路径，导出借用配置，每次都重新渲染。

Python 中，放置面板或预留空间时可以直接传入 `name=`。已有面板也可以用
`name_panel(row, column, name)` 命名。用 `slots()` 查看网格中的槽位。
名称与数字锚点选择同一完整跨度。用 `reserve` 刻意留出空白，其最小尺寸参加网格
分配。例如，给趋势图预留一栏说明文字：

```python
from lichtung_plot import Canvas, line

trend = line(x=[0, 5, 20], y=[1, 2, 3])
page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Retained observations.")
```

按名填入会占用整个预留跨度。替换已有内容须指定 `overwrite=True`。
Rust 用 `panel_named(name,item)`、`set_panel_named(name,item)` 和
`reserve(row,column,(min_width,min_height))`；文字板直接把 `TextPanel`
传给 `panel`。科学引用可用 Rust `PanelPath::panel_named` 或 Python
`PanelPath.root().panel(name)` 选择具名锚点。

用 `layout.TrackSize` 声明真实 Canvas 轨道：`natural()` 跟随内容需求且不吸收余量，
`fixed(css_px)` 保持精确尺寸，`weight(w)` 保留内容偏好并只分其他负担后的余量，
`minmax(min_px, max_px)` 约束内容轨上下界，`aspect(opposite_index, width_per_height)`
从单一对轴轨道精确确定当前轨道：列宽为对轴行落定高度乘以比例，行高为对轴列落定宽度
除以比例。只使用该单一对轴轨道，不含间隙与边槽；比例必须有限且为正，声明挂载时校验
对轴索引是否处于 Canvas 形状内。比例轨与固定轨一样精确，不随内容偏好增长也不吸收
余量。声明是不可变原生值；设置和清除返回同一 `Canvas`：

```python
from lichtung_plot import Canvas
from lichtung_plot.layout import TrackSize

tracks = (Canvas.grid(2, 2)
    .column_track(0, TrackSize.weight(1))
    .column_track(1, TrackSize.weight(3))
    .row_track(0, TrackSize.fixed(80))
    .row_track(1, TrackSize.minmax(40, 160)))

assert tracks.get_column_track(1) == TrackSize.weight(3)
tracks.clear_row_track(0)  # 恢复普通轨道分配
```

副本在编辑分离前共享声明；非法索引、数值和切分冲突报告原生错误。Rust 使用同一套
`TrackSize` 工厂与消费式 `Canvas` 方法；配方捕获拒绝无法表示的声明。

回到上面有 `overview` 和 `notes` 两个面板的 `page`，从定稿读取实际分配框：

```python
from lichtung_plot.layout import RectRef

out = page.render()
report = out.layout_report()
area = report.rect(RectRef.plot_area("overview"))
notes_box = report.rect(RectRef.panel("notes"))
```

若要把说明换成中文，先用 `lichtung-plot fonts list` 找到覆盖所需汉字的本机字体。
例如，已安装 Microsoft YaHei 时可以这样重新绘制：

```python
from lichtung_plot import Theme

page.theme(Theme.nature().with_font_family(["Microsoft YaHei", "DejaVu Sans"]))
page.panel("notes", title="观察", body="共三个观测时间点。", overwrite=True)
page.svg("observations.svg")
```

报告使用输出左上原点的 CSS 像素。`grid_cells` 区分普通空格、预留、待填模板槽、
内容锚和覆盖格。`RectRef.slot(row, column, *, owner=None)` 选择实际预留或待填槽的完整分配框（默认根网格，可通过 `PanelPath`、`(row, column)` 或面板名绑定所属嵌套网格；Rust 用 `RectRef::slot(row, column).slot_owner(owner)?`）。`paint_order` 与
`boundaries` 保留真实的闭合绘制批次及可稳定复用的相邻间隙。Rust 用
`out.layout_report()?.rect(&RectRef::plot_area("overview"))?` 读同一几何。
读取已有定稿报告不再进行科学准备或布局。

### 换一批观测，复用同一张表

手写表的 `cell(row, column)` 从零开始定位正文。表头只改显示文字，
列键仍是原列序号。下面先给一个计数加底色，保留其来源，再用一条
独立观测补上另一个缺失计数。

```python
from lichtung_plot import Color, NumericFormat, table
from lichtung_plot.plots import CellStyle

counts = table(rows=[
    ["North", 9007199254740993, 0.125],
    ["South", None, 0.25],
]).column_headers(["Site", "Count", "Rate"])
counts.table_value_format(2, NumericFormat.from_specifier(".1%"))
north = counts.cell(0, 1)
highlight = CellStyle(fill=Color.hex("#e1f0ed"))
counts.set_cell(0, 1, north.copy_with(style=highlight))
assert counts.cell(0, 1).source == north.source
counts.set_cell_value(1, 1, 16)

recipe = counts.get_recipe()
assert {b.name for b in recipe.bindings()} == {"rows", "cell"}
updated = recipe.build({
    "rows": [["North", 11, 0.125], ["South", 14, 0.25]],
    "cell": 19,
})
assert updated.cell(0, 1).value == 11 and updated.cell(0, 1).style == highlight
assert updated.cell(1, 1).value == 19
assert north.value == 9007199254740993
assert b"12.5%" in updated.encode("svg", preserve_text=True)
```

两项绑定都要提供：`rows` 矩形按原位置供值，`cell` 单独给 `(1, 1)`
供替换值。只改显示文字时，对已有单元用 `old.copy_with(display="pending")`；
`display=None` 恢复按当前值格式化。稀疏表用 `Table.empty(rows, columns)`
留出空位，先以 `set_cell` 放入真实单元，之后才可用 `set_cell_value` 改值。

命名表用 `columns` 选出要显示的列。这里的 `id` 列只提供行身份。
二月的行顺序反转后，显示文字仍跟随行 ID 10 和原列键 `cost`，
新金额保留小数末尾的零。

```python
from decimal import Decimal
import polars as pl
from lichtung_plot import cols, table

jan = pl.DataFrame({"id": [10, 20], "cost": [Decimal("1.00"), None]})
costs = table(jan, columns=cols["cost"]).source_rows("id")
old = costs.cell_by_key(10, "cost")
costs.set_cell(0, 0, old.copy_with(display="reviewed"))

feb = pl.DataFrame({"id": [20, 10], "cost": [None, Decimal("2.50")]})
updated = costs.get_recipe().build({"data": feb})
cell = updated.cell(1, 0)
assert cell.value.as_tuple() == Decimal("2.50").as_tuple()
assert cell.display.source == "reviewed"
assert updated.table_field(0).key == "cost"
assert not updated.cell_by_key(20, "cost").is_valid
```

### 图片与已有定稿

可以直接把固定图像与科学图排在同一 Canvas。放置本地素材时固定其资源，
包括 SVG 文件实际引用的本地绘制资源。

下面的示例沿用前面的 `trend`。请在当前目录准备 `sample.png`，后面的合成示例还需要 `logo.png`。

```python
from lichtung_plot.composition import ImageAsset

photo = ImageAsset.from_path("sample.png")
figure = Canvas.grid(1, 2).panel(0, 0, trend)
figure.panel(0, 1, photo, width=320, height=180,
             fit="cover", position="bottom")
# 已有 Output 也可以直接传给 panel。
```

Rust 的 `panel` 直接收相同素材；从 `composition` 模块使用
`PanelImage::new("sample.png").size(320., 180.)
.fit(ObjectFit::Cover).position(ObjectPosition::bottom())` 描述这次装框。

指定两边即为固定装框需求；只指定一边则按固有比例补齐另一边，两边均省略时
使用实际分配框。PNG 的固有尺寸是像素尺寸，SVG viewBox 只给比例。
320×240 图片装入 320×180 框时，contain 将完整图片缩为 240×180 并居中；
cover 配合 bottom 保持 320×240，只裁去顶部 60 像素。
其余装框方式是 fill、none、scale-down。
`image_rendering="crisp-edges"` 使直接 PNG 采样使用最近邻。

已有定稿 Output 保留其真实视口及文字几何；作为固定内容放置时（包括位于嵌套
Canvas 内），不把旧图内部轴或投影变成新 Canvas 的科学层。嵌套固定图像与
冻结内容沿用同一装框、裁剪与拾取契约；共享嵌套 Canvas 契约见
`specs/05_LAYOUT_SYSTEM.md`。SVG 可以保留文字，轮廓 SVG 和 PNG 共用冻结字形。
外来 SVG 文字实际选用的替代字体可通过
`out.image_font_substitutions()` 读回。某一设备确实不能忠实转换的色彩或效果，
在请求该输出时报告。

### 定稿合成

基图只需定稿一次；将独立准备的内容放入预留框，或在真实闭合绘制间隙中插入。

```python
from lichtung_plot import compose
from lichtung_plot.composition import Placement
from lichtung_plot.layout import PlacePoint, RectRef

page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=320, min_height=240)
out = page.render()
comp = compose(out, [
    Placement(photo, slot=(0, 1)),
    Placement("logo.png", at=PlacePoint.on(
        RectRef.plot_area("overview"), "top_right"
    ), anchor="top_right", width=64),
])
comp.svg("plate")
```

同一个点在图中出现多次时，把图本身作为基图，调用 `render_for_picking()`，
就能分辨点中了哪一份。用 `frame.output` 保存所查询的同一张图版。这里把原行
904 的点另放一份在左上角：

```python
from lichtung_plot import scatter
from lichtung_plot.composition import CompositionPlan, Placement

chart = scatter(x=[1., 2., 3.], y=[1., 2., 3.]).source_rows([17, 904, 23])
point = chart.element_ref().row_id(904)
plan = CompositionPlan(chart, [Placement(point, box=(8., 8., 24., 24.))])
frame = plan.render_for_picking()
original = frame.hit_test(*frame.project(2., 2.))[0]
copy = frame.hit_test(20., 20.)[0]
assert original.source_rows == copy.source_rows == (904,)
assert original.placement_index is None and copy.placement_index == 0
```

基图的放置编号为 `None`。新增项按声明顺序从零开始编号，跨 `then` 步骤连续计数，
即使插到先前某项的背后也不改编号。命中顺序取决于实际可见的画序。整张冻结输出
能遮住下层的点，但不提供原行身份。要保留某个点的身份，请放置它的引用或已捕获的
`DrawnElement`。Rust 使用 `plan.render_for_picking()?` 和 `hit.placement_index()`。

`Text` 和 `TextPanel` 也可直接放置，无需内部包装 Canvas。
`Text` 只使用正文角色，`TextPanel` 保留标题和正文两部分。
独立的单段文字只保留 TextPanel 自身正文内边距（body padding），不借用 Canvas
外层 `root_padding`。`box` 未显式给 `fit` 时按目标约束重排正文；显式 `fit`
先按自然视口布局，再整体缩放。

```python
from lichtung_plot import Text
from lichtung_plot.layout import TextPanel

plate = out.compose([
    Placement(Text("复核 2"), at=(24, 16)),
    Placement(TextPanel("说明", "自动换行的正文"), box=(24, 44, 160, 72)),
    Placement(TextPanel("缩放", "正文"), box=(24, 132, 80, 30), fit="contain"),
])
```

Rust 使用 `Placement::at(&Text::new("复核 2"), point)?` 和
`Placement::boxed(&TextPanel::new("说明", "正文")?, frame)?`；`compose`
基图同样直接接收文字。

`Placement(..., projection_from=path)` 借链首基图上这一实际冻结板；显式给另一份
`Output` 用 `projection_from=(src_out, path)`（Rust
`.projection_from((&src_out, path))`），按该定稿自己的真实绘图区、方向、尺度、
断区、类别与时间映射独立解析投影，只准备新增的 authored `Element`／`Layer` 或
`read_element` `Primary` 层，不拷贝旧表、不重训或重绘供方，也不执行该声明的
私有尺度、标题或定位器。供方与目标的同名根级／子级面板路径各自独立解析。成品
`ImageAsset` 底图也可在明确给出目标框或点时使用明给的外源板放置新声明；目标
`PlacePoint.project` 与矩形引用仍只查链首基图。authored 数据轴绑定在准备前按
供方冻结的数值、具体时间或类别轴类型及原类别键校验：不匹配或未知的现存键在
准备前拒绝，本来就缺失的观测仍可跳过，仅用一轴的角色只校验实际使用的轴。被选
供方板的必要转换回调由 Placement 及持有者在存活期间保留，冻结后的输出与
Composite 不钉住未用外部根。固定图片、文字、Plot、Canvas 和冻结片段拒绝
`projection_from`。配方用 `projection_from = { panel = "survey" }` 借用基图的板。
要借用另一份定稿中的板，写
`projection_from = { frozen = { binding = "calibration" }, panel = "reference" }`，
重建时给 `calibration` 绑定那份原生 `Output`。PNG 无法提供板的投影。

`Placement(..., x_axis=..., y_axis=...)`（以及模块 `compose`、`Output`／`Composite`／
`Plot`／`Canvas`／`ImageAsset` 接收者 `compose`、直接 `Canvas.panel(Placement)` 与
`CompositionPlan.then` 中的放置）选择冻结内容供方的实际横纵科学轴，与目标
`PlacePoint.project` 的轴选择互相独立。`x_axis`／`y_axis` 接受 `"x"`／`"y"` 或
`AxisRef`（如 `AxisRef.secondary("top", 0)`）；浮轴、方向不符、非科学内容及响应式
组合静态拒绝。外部 `projection_from=(out, path)` 在构造放置时校验所选供方轴，本地
路径供方在组合时校验。主轴、独立次轴与转换次轴复用供方冻结范围、尺度、方向、断区、
时间／类别映射与转换回调，适用于 authored `Element`／`Layer` 和
`read_element` `Primary` 层，并支持内容显式声明的轴绑定。放置及其持有者仅按
实际生效的分量轴优先级（含嵌套混合变换与祖先／元素覆盖）、有效数据行及生效显式
绑定保留回调根；被覆盖默认轴、隐藏／空元素与未选外部供方次轴分支正常释放，回调
异常跨重试与重入组合保持原对象，冻结输出导出不会重跑回调。配方在放置项上保存
内容的 `x_axis`、`y_axis`，目标点的轴选择独立保存。

独立的 `coordinates.Axis` 与 `Ticks` 也可直接放置，无需内部包装 Canvas；
`compose(axis, ...)` 可直接以轴为基图，接收者 `compose` 也接受它们。它们复用
原生轴测量、刻度与文字规划、独立布局反馈以及冻结后的文字／度量读回；精确刻度
标签保留结构化 `Text`（含数学与 `alt`）。`at`、`box` 与预留 `slot` 放置支持
显式尺寸和 `fit`。捕获时快照声明及回调根：工作中保活回调，原异常原样传播；
冻结后的合成释放定位器／格式器根，导出与读回不会重跑回调。冻结基图中的借用
`Axis.from_panel(...)` 主轴及 `AxisRef.secondary(side, index)` 次轴与
`Ticks.major`／`Ticks.minor` 副本也可进入 `compose`，按冻结刻度、标签、解释、
映射与次刻度缩放坐标在目标跨度上重新测量，不重跑供方回调。同侧槽位（含隐藏
声明）、来源可见性、转换／独立轴方向与断隙、精确时间值、自然／最小宽度、
`fit` 缩放及标签重叠拒绝均保留；缺失或不可投影来源报告带地址的诊断。
`GridLines`、浮动轴与独立轴放置配方仍明确拒绝。

```python
from lichtung_plot.coordinates import Axis, Ticks

axis = Axis.bottom(window=(0, 13), title="时长", major=[(0, "起点"), (2, "中段"), (13, "终点")])
plate = out.compose([
    Placement(axis, at=(15, 16), width=794),
    Placement(Ticks.major(axis), box=(40, 176, 620, 100)),
])
```

独立的 `Legend::groups`、`LegendGroup`（含色条）、`LegendEntry` 和
`LegendSymbol` 也可直接放置，无需内部包装 Canvas。它们复用原生指南准备、
`GuidePanel` 测量、指南字体普查、真实键框，以及不带 Canvas 外层留白或伪标题的
透明独立底图。独立源使用 Publication；可编辑 Canvas 预留槽放置继承实际父主题。
`box` 或槽位放置未显式给 `fit` 时按目标约束重排指南；显式 `fit` 先按自然
指南视口布局，再整体缩放。在冻结的原生 `Output` 基图上，Rust 最终合成还会
复制依赖原拥有者的指南：
`Placement::at/boxed/in_slot(Legend::shared() | Legend::from_panel(path), ...)`
冻结已接受的最终有效图例，不保留或重跑格式器、编辑或构建回调，且不改变
原基图。`Legend::shared()` 只复制根 Canvas 的有效 Shared 图例；嵌套 Canvas
的 Shared 图例仍留在本级。`Legend::from_panel(path)` 按完整规范 Plot
拥有者路径解析嵌套 Canvas 网格与自由板，涵盖向下跨层路由源、重复挂载、
静态插图子面板以及实际 Marginal 区域（选中其所属 Plot 的图例），并拒绝
非 Plot 拥有者、伪造子路径以及缺失或隐藏的图例。新放置复用原生指南测量与
`fit` 重排，在硬性适配失败时报错。

按行分面的 Plot 可用整图路径或任一实板路径移位或复制整份合并图例。
这些路径是别名，不能据此将同一份图例移到两处。热图和蜂群图则每个实板
各有一份，须指定实板，例如
`Legend::from_panel(PanelPath::from("temperatures").facet(("N", "wet")))`。
空交叉不提供图例。要移动插图的图例，在父板路径后追加插图的原声明槽号，例如
`Legend::from_panel(PanelPath::from("stations").facet("B").inset(1))`。
父图仍保留自己的图例。

在可编辑 Canvas 上，用 Rust `panel_at`、`panel_placement` 或 Python
`Canvas.panel(Placement(...))`（`at`、`box`、预留 `slot`）及 `at=`／`box=`
简写移动整份图例。移动会释放原自动位置，保留源主题、文字角色、回调和科学域。
单图可用 `plot.component(Placement::at(Legend::from_panel(PanelPath::root()), (12., 8.))?)?`
或 Python `plot.component(Legend.from_panel(PanelPath.root()), at=(12., 8.))`
移动自己的图例。每份有效图例只能指定一个可编辑位置。

按原路径替换网格图会重绑 PerPlot 路由。自由板供方可随路由一起移除；
单独替换或移除仍被依赖的供方会原子失败。Shared 路由属于本级 Canvas。
Python `free_panels()` 提供 `name`、`path` 和 `rect`（浮放项为 `None`）。
在冻结基图上，链式调用 `compose` 每次都复制一份图例，不重跑格式器或构建回调。
扁平 `ImageAsset` 基图拒绝自动路由；配方拒绝手写或路由图例放置。

```python
from lichtung_plot import Color
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol

keys = LegendGroup.entries([
    LegendEntry("对照", LegendSymbol.fill(Color.hex("#3B6FB6"))),
    LegendEntry("处理", LegendSymbol.line(Color.hex("#D08042"))),
], title="分组")
plate = out.compose([
    Placement(keys, at=(24, 16)),
    Placement(Legend.groups([keys]), box=(24, 96, 160, 80)),
])
```

`PlacePoint.axes(x, y)` 的两个分量可各自取自实际矩形坐标
`rect.x(f)`／`rect.y(f)` 或有限 CSS px 数值。混合分量在同一冻结基图报告上
解析后统一加一次有符号 CSS px 偏移；双固定数值等价于 `PlacePoint.xy`。
`PlacePoint.project(point, *, panel=None, x_axis=None, y_axis=None)`（Rust
`PlacePoint::project`）在两维上接受 `DataPosition` 或类型化 `(x, y)` 二元组——
有限数值、字符串类别、`date`、`Timestamp`／带时区 `datetime`（保留纳秒与
`fold`）、`Duration`／`timedelta` 或显式 `DataCoordinate`（布尔／整数／浮点／
元组原键用 `key`，定位系列用 `key_series`／`category_series`）——沿冻结基图
实际科学面板投影解析后再加 `.offset(dx, dy)`。它也接受混合
`TextCoordinate.data`、`data_area_fraction` 与 `figure_fraction` 的
`TextPosition`，直接转交原生投影；`TextPosition.corner` 会被拒绝。
`x_axis`／`y_axis` 可用 `"x"`／`"y"` 或 `AxisRef`（例如
`AxisRef.secondary("top", 0)`）选择非默认科学分量；省略时使用主轴，显式
选择须与该分量方向匹配且属于科学轴（浮动轴及比例分量会被拒绝），只读属性
`.x_axis`／`.y_axis` 返回显式 `AxisRef` 或 `None`。投影使用冻结面板的真实次轴
独立、时间或换算映射，并在 Output 存活期间仅保活所需的冻结变换回调。歧义裸值
（布尔、元组、无时区 `datetime`／`LocalTimestamp`、`timedelta64`）抛出
`TypeError` 而不猜测。`projected_target` 返回 `(TextPosition | DataPosition,
PanelPath | None)` 或 `None`，`get_offset()` 读回 `(dx, dy)`。`BoxTarget.corners`
的两个角点走同一解析路径；配方捕获保留固定 CSS px 标量、双固定 `xy` 点及
类型化投影声明（`project = [x, y]` 或 `project = { x = ..., y = ... }`，非默认
轴以同级 `x_axis`／`y_axis` 保存）。

```python
from lichtung_plot.coordinates import DataCoordinate
from lichtung_plot.layout import PanelPath, PlacePoint
from lichtung_plot.text import TextCoordinate, TextPosition

mixed = PlacePoint.project(
    TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(10.0)),
        y=TextCoordinate.figure_fraction(0.25),  # fraction 的 y 正方向向上
    ),
    panel=PanelPath.root().panel("overview"),
).offset(6.0, -4.0)
target, panel = mixed.projected_target  # TextPosition 与同一 PanelPath
```

Rust 可用 `out.compose([Placement::in_slot(&photo,0,1)?])?` 或
`composition::compose(&out, items)?`。Python 单项也可写
`out.compose(photo, slot=(0,1))`。默认保留原始完整画幅；
`expand_canvas=True` 按新增可见墨迹扩边。例如在 (-20,-10) 放置不透明
20×10 图片，原图左上变为新输出中的 (20,10)。后续每次放置仍以链首原图为原点，
用 `base_origin_in_output` 读取两坐标框之间的平移；原布局报告保持不变。

已有 Composite 可直接作为 Canvas 固定内容。若要在可编辑版面借预留框浮放，
用 `page.panel(Placement(photo, slot=(0,1)))`（Rust `panel_placement`），
它不会填入该槽。可编辑自由项也接受原生 Placement 简写
`page.panel(item, at=… | box=…, name=…)`，或完整的
`page.panel(Placement(...), name=…)`；各目标互斥，每项按规范自由板身份与回调根登记。
定稿合成中新加入的独立 Plot 不继承定稿基图主题，编辑期借框
则遵守正常 Canvas 主题继承。

Composite 的 PNG 出版按链首类型选择默认值：扁平成品底图为 1×，原生基图为
300 DPI。`comp.output` 直接取完整定稿 Output，其自身 PNG 默认值为 300 DPI。

直接编写的二维声明（`Drawing`、`Layer`、`Element`、`Path2D`、`Polygon`、
`MultiPolygon`、`Geometry2D`、`PixelData`、有向多圈圆弧与 `CurveShape` 曲率连线）
以及两套适配器的 `LayerAdapter` 均可直接交给 `Plot::add`／`add_with`、`Canvas::panel`
与 `Output::compose`。`Plot::overlay` 支持按原始键定向 `facet`、`target="all"` 广播、
仅在被叠加图自身数据表内解析的 `split`、`axis_in` 局部轴覆写及独立次轴（`y_axis="right"`）。
通过 `element_ref`、`read_element`、`element_properties`、`edit_elements` 与同帧
`render_for_picking()`（`PickFrame`）可读取、原子批改并拾取已声明对象。通过 `output.drawn_element(ref)`（含 `row_id`、`row_slot`、`group`、`member` 子成员引用）
或 `select_drawn(selector)`（`DrawnSelector`，在 `Output` 与 `Composite` 上均转发，支持
`panel`、`slot`、`name`、`role`、`side`、`axis`、`element_path` 以及互斥的 `row_id`／`row_slot`／`group`／`member`
筛选）提取冻结裁剪片段（`DrawnElement`）不会重跑回调；合成配方
支持无环 `[sources.<name>]` 依赖图、`drawn = { source, selector }` 与直接
`frozen = { binding }` 片段绑定，导出时拒绝不可移植回调。

在原生 Rust、ndarray 和 Polars 中，散点图与普通折线图都可调用
`plot.series_key(LayerKey::Label(Text::new("Fit")))`，用 `get_series_key()` 借用该设置。
`host.overlay(model)` 继承来源设置；`host.overlay_with(model, Overlay::default().key(LayerKey::Auto))`
只为本次叠加复位。`LayerKey` 与 `Overlay` 均位于 `elements`。

例如，放置 `Element::text(Text::math(r"\frac{11}{23}"))` 时，分式在目标位置排版。
要复用已渲染的分式，可把提取的 `DrawnElement` 传给 `Element::frozen`。
即使之后编辑源图元，这份片段仍保留原来的字形和分数线。

### 双目标布局连接

`Element.connector(start, end, *, shrink_start_px=0.0, shrink_end_px=0.0, curve=None, arrow=None, stroke=None, name=None)` 在同一布局（或同一个已挂载图内）的两个独立 `PlacePoint` 目标之间声明连接。每个端点都是作者给定的 `PlacePoint`，可包含投影板点、矩形参照、混合坐标轴和偏移。`curve` 是投影空间 `CurveShape`，`arrow` 是 `ArrowStyle`，`stroke` 使用普通局部 `Stroke`／`False`／`None` 画笔声明。`get_connector()` 返回 `lichtung_plot.elements.ConnectorSpec | None`，其只读属性 `start`、`end`、`shrink_start_px`、`shrink_end_px`、`curve` 与 `arrow` 读取原始作者参数。`with_endpoints(start, end)`、`with_curve(curve)` 和 `shrink_px(start, end)` 返回保留其余形状和画笔的独立新声明；`.name(...)` 或构造时的 `name=` 设置声明名称。非连接元素返回 `None` 并拒绝这些编辑；非有限或负的缩短长度以及非投影曲线以原生 `DataError` 明确失败。

`Canvas.add_connector(link, *, name=None)` 与 `Plot.add_connector(link, *, name=None)` 将该声明挂到声明所属布局并返回同一拥有者。它们不占网格单元或自由板，端点路径相对该拥有者解析（含分面与插图路径）；每个嵌套 Canvas 保留自己的路径作用域。用该拥有者的 `elements()` 或 `element_ref()` 配合 `role=ElementRole.CONNECTOR` 和所属 `PanelPath`（外层拥有者为 `PanelPath.root()`）查询声明，用 `read_element` 读取，用 `replace_element(ref, element.with_endpoints(...))` 替换端点，用 `edit_elements` 修改 `stroke`／`arrow`／`visible`，并可用 `remove_elements` 删除。连接声明没有虚构的源行；拾取报告 `ElementRole.CONNECTOR` 且无 `source_rows`。已提取的 `DrawnElement` 仍可作为普通冻结墨迹放置。

在冻结的原生 `Output` 或 `Composite` 上，`out.compose(Placement.connector(link, *, boundary=None))` 或混排的放置列表按该基图的实际板投影解析两个端点。`Placement.get_connector()` 返回其拥有的完整 `Element`（普通放置返回 `None`），保留作者声明的 `PlacePoint` 而非缩端后的屏幕端点。`Placement.connector` 是专用的双目标放置分支：非连接元素拒绝，携带连接声明的普通 `Placement(link, at=/box=/slot=...)` 也拒绝，额外 transform、尺寸、fit、position、projection 或轴选项互斥。未知面板、缺失或歧义投影以及不足的缩短长度都会明确失败。

```python
from lichtung_plot import Canvas, Color, Element, scatter
from lichtung_plot.composition import Placement
from lichtung_plot.elements import ElementRole
from lichtung_plot.layout import PanelPath, PlacePoint
from lichtung_plot.style import Stroke

spectrum = scatter(x=[0.0, 1.0, 2.0], y=[1.0, 3.0, 2.0]).size(420, 220)
residuals = scatter(
    x=[0.0, 1.0, 2.0], y=[0.1, -0.2, 0.15]
).size(420, 140)
page = (
    Canvas.grid(2, 1).size(520, 400)
    .panel(0, 0, spectrum, name="spectrum")
    .panel(1, 0, residuals, name="residuals")
)
base = page.render()
root = PanelPath.root()
a = PlacePoint.project((1.0, 3.0), panel=root.panel("spectrum"))
b = PlacePoint.project((1.0, -0.2), panel=root.panel("residuals"))
link = Element.connector(
    a, b, shrink_start_px=4.0, shrink_end_px=4.0,
    stroke=Stroke(Color.hex("#C83344"), 1.2), name="peak_link",
)
page.add_connector(link)
ref = page.element_ref("peak_link", panel=root, role=ElementRole.CONNECTOR)
spec = page.read_element(ref).get_connector()
assert spec is not None
assert (spec.start, spec.end) == (a, b)
assert spec.shrink_start_px == 4.0 and spec.shrink_end_px == 4.0
comp = base.compose(Placement.connector(link))
assert comp.encode("svg")
```

### 编辑实挂声明

直接放进 Canvas 网格单元或自由板的 `Layer` 就是实挂根，拥有自己的实际子件；
直接放入的 `Element` 即使来自带数据绑定的闭合 `read_element` 快照，也自身为根。
直接放入的 `Plot` 或 `Drawing` 则保留科学层及其 `LayerSlot`（`PRIMARY` 或新增槽）。
Canvas 面板根和挂到 Plot 上的边轨或浮放声明
分别使用 `ElementAttachment.PANEL` 或 `ElementAttachment.COMPONENT`，都没有
`LayerSlot`：科学槽只存在于真正的 Plot 科学层。`layer_slot` 为 `None` 并不表示
只读或不可寻址；`element_ref`、`element_info`、`element_properties`、`read_element`
和编辑入口同样处理这两类树。先用 `panel=` 选面板根，再用 `parent=` 走到子件。

```python
from lichtung_plot import Canvas, Element, Layer
from lichtung_plot.elements import ElementAttachment, ElementRole
from lichtung_plot.layout import PanelPath

layer = Layer(
    [Element.point()],
    x=[1., 2., 3.],
    y=[2., 4., 3.],
    source_rows=[101, 202, 303],
)
page = Canvas.grid(1, 1).size(420, 300).panel(0, 0, layer)
path = PanelPath.root().panel(0, 0)
root = page.element_ref(panel=path)
point = page.element_ref(parent=root, role=ElementRole.POINT)
assert root.layer_slot is None and point.layer_slot is None
assert page.element_info(point).attachment == ElementAttachment.PANEL

frozen = page.render()
old_svg = frozen.encode("svg")
row = point.row_id(202)
page.edit_elements(row, point_size=9.0)
assert page.element_properties(row).point_size == 9.0
assert page.element_properties(point.row_id(101)).point_size is None
assert frozen.encode("svg") == old_svg
assert page.render().encode("svg") != old_svg
```

`row_id(202)` 选择原始输入的源行，而不是 `row_slot` 序号槽，所以只改这一行。
`frozen` 是已经渲染的 `Output`：它保留旧绘制和片段，而编辑后重新渲染页面才使用新点
大小。属性编辑保持声明身份，因此 `root`、`point` 和 `row` 仍然有效。再次挂载闭合
读回快照会给所有插入节点新的身份。替换或删除声明/面板会使指向被替换子树的引用失效，
而冻结的 `Output` 仍解析到原来的声明。

对应的 Rust 入口沿用同样的实挂查询和按行编辑：

```rust
use lichtung_plot::{
    data::SourceRows,
    elements::{Element, ElementEdit, ElementQuery, ElementRole, Layer},
    layout::PanelPath,
    output::Format,
    Canvas, NumericValues,
};

fn main() -> lichtung_plot::Result<()> {
    let layer = Layer::new([Element::point()])
        .x(NumericValues::new("x", [1., 2., 3.]))?
        .y(NumericValues::new("y", [2., 4., 3.]))?
        .source_rows(SourceRows::new([101, 202, 303])?)?;
    let page = Canvas::grid(1, 1)?.size(420, 300).panel(0, 0, layer)?;
    let root = page.element_ref(ElementQuery::root().panel(PanelPath::from((0, 0))))?;
    let point =
        page.element_ref(ElementQuery::children(&root).role(ElementRole::Point))?;
    let row = point.row_id(202);
    let frozen = page.render()?;
    let old_svg = frozen.encode(Format::svg().preserve_text(true))?;
    let page = page.edit_elements([row.clone()], [ElementEdit::point_size(9.)?])?;
    assert_eq!(page.element_properties(&row)?.point_size()?, Some(9.));
    assert_eq!(
        page.element_properties(&point.row_id(101))?.point_size()?,
        None
    );
    assert_eq!(frozen.encode(Format::svg().preserve_text(true))?, old_svg);
    assert_ne!(
        page.render()?.encode(Format::svg().preserve_text(true))?,
        old_svg
    );
    Ok(())
}
```

科学影像可以自己给出两轴的范围。下例中影像填满绘图区，`extent` 用数据坐标
指定影像外缘。第 0 行默认在上方，因此首个像素横跨 x = 11 到 14、y = 2 到 6。
将中心点投影到页面，就能得到它的实际位置：

```python
from lichtung_plot import Canvas, Element
from lichtung_plot.elements import PixelData

field = PixelData.scalar([[1., 2.], [3., 4.]], extent=(11., 17., -2., 6.))
tile = Element.image(field)
page = Canvas.grid(1, 1).size(470, 360).panel(0, 0, tile)
frame = page.render_for_picking()
center = frame.project(12.5, 4.)
```

用 `frame.output.compose(tile, box=(10., 10., 32., 16.))` 可以只叠放影像。
影像在新框内仍按自己的范围定域，透明像素会露出底图。要借用图上的投影，请指定
`projection_from`。要放置视口固定的徽标，直接传文件路径或 `ImageAsset`。

要让影像单独成页，可以使用 `Drawing`：

```python
from lichtung_plot import Drawing

small = Drawing().size(32, 16).add(tile).render_for_picking()
assert small.project(12.5, 4.) == (8., 4.)
```

这里影像占满 32 × 16 CSS 像素。若要添加标题或侧边组件，请给页面留出足够空间，
影像将填满余下的绘图区。放置整张 `Drawing` 时，页面背景也会一同带入。

没有放置级供方选择时，新绑定的 `Layer` 可用 `x_axis=`／`y_axis=` 关键字
（Rust `Layer::x_axis`／`Layer::y_axis`）选择一条数据轴：该轴借用唯一的原生供方，另一条可
独立训练的轴使用图层自己的观测域。这种单轴选择不同于 `Placement(..., projection_from=...)`
和放置级的 `x_axis`／`y_axis`：后者为被放内容从供方的完整投影中选择轴，检查声明的
域／类别相容性，且不回退到独立训练。外部 `projection_from=(output, path)` 使用该冻结
面板的真实绘图区和轴。映射新值可调用所选变换，无需重建供方或重新生成刻度。

布局挂载与元素编辑保持分离。网格或自由板的放置、替换和删除仍走 Canvas 的
面板／自由板操作；根面板不是自己组内的兄弟。`move_elements` 在同一个实际父节点下按原
相对顺序重排兄弟声明；`before`／`after` 要求同一列表内的存活兄弟，`below`／`above`
表示该列表首尾。成员选择不是结构目标。在 Plot 上，边轨根只能在边轨之间移动，浮件根只能在浮件之间移动。
两者都不能用科学层作移动锚点。移动保持身份；替换保留槽位、名称、
位置与选项并给新子树新身份；删除则让所选子树退役。

### 复用科学参考线声明

沿用现有的 `guide_horizontal`、`guide_vertical`、`guide_segment`、`guide_line`、
`guide_x_band` 和 `guide_y_band` 方法：每次调用都会追加一个 Added 单元素附层，
其叶角色为 `REFERENCE_LINE` 或 `REFERENCE_BAND`。`facet=` 保存原始有类型分面地址，
而不是行号或显示位置；单侧 tuple 原键显式使用 `FacetKey.raw(...)` 或 `FacetCell.single(...)`，避免被解释为网格。`target="all"` 明确广播，`target=path` 或非空路径序列选择实际板；作为原始键的字面 `"all"` 不同于广播。参考线声明不创建观测行，拾取也不报告 `source_rows` 或成员键。非法目标在追加前拒绝，不更改原图。

在回收率测定图中，把 90%–110% 的合格区间移到样本点下方。
第二批样本的纵轴范围更窄，只复用 100% 目标线，由新图的轴重新定位。

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole, LayerSlot

assay = lp.scatter(x=[1., 2., 3., 4.], y=[91., 98., 104., 111.]).y_limits(85., 115.)
assay.guide_y_band(90., 110., fill=lp.Color(40, 140, 100), alpha=0.18)
assay.guide_horizontal(100., color=lp.Color(180, 60, 50), width=2., pattern="solid")
band, line = assay.element_ref(0), assay.element_ref(1)
assay.move_elements(band, before=assay.element_ref(LayerSlot.PRIMARY))

ref = assay.element_ref(parent=line, role=ElementRole.REFERENCE_LINE)
target = assay.read_element(ref)
repeat = lp.scatter(x=[1., 2.], y=[96., 102.]).y_limits(94., 104.).add(target)
frame = repeat.render_for_picking()
hit = frame.hit_test(*frame.project(1.5, 100.))[0]
assert hit.element.role is ElementRole.REFERENCE_LINE and hit.source_rows is None
```

### 连同行编辑复用浮放图层

要一并保留位置、投影选择和原行编辑，请在**编辑后**取得组件视图。
重挂视图后要重新取得引用。也可用 `get_placement()` 将同一放置项交给
已定稿的底图。下面的 `PanelPath.root()` 分别取各个目标图的轴；
移除原浮件后，源行 202 的点仍保留新尺寸。

```python
from lichtung_plot import Element, Layer, scatter
from lichtung_plot.elements import ElementAttachment
from lichtung_plot.layout import PanelPath, RectRef

def axes():
    return scatter(x=[0., 4.], y=[0., 5.]).size(640, 440)

overlay = Layer(
    Element.point(), name="samples", x=[1., 2., 3.], y=[2., 4., 3.],
    source_rows=[101, 202, 303],
)
area = RectRef.plot_area(PanelPath.root())
chart = axes().component(overlay, box=area, projection_from=PanelPath.root())
root = chart.element_ref("samples")
assert chart.element_info(root).attachment == ElementAttachment.COMPONENT
chart.edit_elements(chart.element_ref(parent=root).row_id(202), point_size=9.)
view, = chart.get_components()
chart.remove_elements(root)
assert not chart.get_components()

other = axes().component(view)
point = other.element_ref(parent=other.element_ref("samples"))
assert other.element_properties(point.row_id(202)).point_size == 9.
final = axes().render().compose([view.get_placement()])
assert final.encode("svg")
```

### 复用可编辑声明

Rust、Python 和命令共用原生 Recipe 语法。提取实际输入选择及配置后，
可替换下一批观测；TOML 文件无需保存旧观测数据行：

```python
from lichtung_plot import Canvas, line
from lichtung_plot.recipe import Recipe

trend = line(x=[0., 5., 20.], y=[1., 2., 3.]).title("January")
trend.recipe("trend.toml")
next_month = Recipe.read("trend.toml").build(
    {"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]}
).title("February")
next_month.apply_style(trend.get_recipe(scope="style"))

page = Canvas.grid(1, 1).panel(0, 0, trend, name="trend")
layout = page.get_recipe(scope="layout")
filled = layout.build().panel("trend", next_month)
filled.svg("report")
```

完整配方恢复具体图族及原有输入模式。样式配方转移适用外观，保留目标数据和文字。
可填版式保留实际具名槽位及网格策略，供稍后填入内容。Rust 对应入口为
`get_recipe`、`get_recipe_with_scope`、`recipe::Bindings` 和 `build_with`；
恢复完整配方返回实际 `RecipeFigure` 分支。`CompositionPlan` 另外保留自身原生
或固定底图之上的有序真实放置步骤。

路径文字默认沿路径逐个旋转排版单元。若要让字形轮廓连续弯曲，Python 可用
`plot.pathtext(route, "北段", bend=True)` 或
`Element.pathtext(route, "北段", bend=True)`，Rust 可在 `Element::pathtext(...)`
后接 `.bend(true)`。Python 的 `route` 可传 `Path2D` 或图中的 `ElementRef`。
若路径来自独立表，用 `plot.pathtext(text="北段", data=track, x="east", y="north", bend=True)`。
从文字元素的 `element.get_path_text().bend` 读取该设置。连续弯曲的文字请用
轮廓 SVG 或 PNG 输出。

完整配方用 `guide.bend` 记录这一选择（默认 `false`），并保留原始 `Path2D`
或独立层的 `x`、`y` 选择
（`PathTextCarrier::LayerXY`）。用 `recipe.bindings()` 查看路径所需的输入，
再用 `build_with` 重绑。下次渲染会重新测量路径，按比例声明的站位随新长度变化。
若图中已有名为 `river` 的线层，可用
`Element::pathtext(plot.element_ref("river")?, "北段").gap(4.)?`。
即使标注先绘制，完整配方也会把它重新连到新图中的真实线条。请从新图查询引用。
用 `repeat_groups(true)` 为每个原始连线组标注，再用 `group(key)` 单独编辑某组。

若只复用文字外观，Rust 可用 `target.apply_style(&full.style()?)?`，
Python 可用 `target.apply_style(full.style())`，也可以直接提取样式配方。
具名层及其嵌套组中相同位置的路径文字相互匹配。目标保留自己的正文、路径、
方向、站位、弯曲设置、断笔留白和逐组编辑。提取样式时无需绑定源路径。普通文字与路径
文字不能互相替代。

若要不写绘图程序而直接运行声明，先创建 `measurements.csv`，含两列
`day,rain` 及两行 `1,2`、`3,5`；再在同一目录将下列内容保存为 `trend.toml`：

```toml
recipe_version = "0.6.0"
[bindings.data]
path = "measurements.csv"
[plot]
kind = "line"
input.xy = {binding="data", x="day", y="rain"}
[output]
action = "image"
image = "trend.svg"
```

```sh
lichtung-plot check trend.toml
lichtung-plot run trend.toml
lichtung-plot run trend.toml --action layout -o layout.json
lichtung-plot fonts check "Noto Sans" --json
```

`template line --input-mode xy` 生成带注释的起始配方。
布局没有专用去向时，将原生报告写到 stdout。临时覆盖图片或报告去向仅作用于本次调用。
CSV、TSV、JSON、NPY、NPZ 和 Parquet 均由原生核心从本地读取。
明给内存绑定会跳过该绑定的默认文件及读取选项。`check` 验证实际科学输入，
不出图。完整语法参见共用[配方合同](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/09_DATA_ADAPTERS.md)。

### 把面板文字用作路径

下面的完整配方在源页面的原位置绘制字母 B 的轮廓。修改 `notes` 面板的正文，
重新构建即可更新路径。

```toml
recipe_version = "0.6.0"
[sources.sheet.canvas]
rows = 1
columns = 1
panels = [{row=0, column=0, name="notes", text={title="Key", body="B"}}]

[plot]
kind = "drawing"
input.blank = {}
primary_present = false
[[plot.added_layers]]
slot = 0
elements = [{kind="path", transform="figure_px", path={text_outline={source="sheet", panel="notes", target="text_panel_body"}}}]
```

`panel` 选择源页面上实际拥有文字的面板。这里 `[0,0]` 与 `"notes"` 指向同一格。
图标题用 `target="title"`，文字面板的标题用 `target="text_panel_title"`。
带参数的目标写成表。例如，省略 `panel`，用 `target={kind="row_title",row=1}`
选取 Canvas 自身的第二行行标题。在科学图面板中，
`target={kind="tick_label",axis="x",index=1}` 选取原始的第二个刻度槽，
即使横轴反向也不重新编号。

路径与 `text_metrics` 取自同一份冻结文字，保留实际裁剪。在 `text_outline`
内写 `space="local"`，即可把首个落笔点放在原点。
[目标表](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/09_DATA_ADAPTERS.md#path-commands)
还列出了分面条、注释、图例和通道标尺的写法。

要复用图中的某个标签，请直接指定标签本身。例如，面板 `trend` 中有一层叫
`all`，其首个元素是按组重复的路径标签。要选取其中一组，可这样写路径字段：

```toml
path = {text_outline={source="sheet", panel="trend", target={kind="element", selector={name="all", role="path_text", element_path=[0], group=[7]}}}}
```

`panel` 只写在 `text_outline` 上。`element_path` 从图层开始，逐级进入嵌套组。
图层只有一项文字声明时，可以只用层名。原始成员最多选一种：`group=[7]`
选择数字键，与字符串键 `group=["7"]` 不同。行标签可用 `row_id=42` 或
`row_slot=2`；热图标签可用 `member={kind="cell",row="C",column="A"}`。
隐藏标签返回空轮廓，地址缺失或有歧义时报错。

### 复用公式片段的外观

要让第二个标题中的指数沿用第一个标题的颜色，可以只给上标公式设色。
目标标题可以多出前缀和下标：

```python
from lichtung_plot import Color, Text, line
from lichtung_plot.text import TextRun

blue = Color(24, 80, 140)
exponent = TextRun.math("n", color=blue)
model = line(x=[1, 2], y=[2, 4]).title(
    Text.runs([TextRun.scripts("x", superscript=exponent)])
)
target = line(x=[3, 4], y=[9, 16]).title(
    Text.runs(["Fit: ", TextRun.scripts("y", subscript="i",
                                        superscript=TextRun.math("2"))])
)
direct = model.get_recipe(scope="style")
projected = model.get_recipe().style()
target.apply_style(direct)
power = target.get_title().parts[1].superscript
assert power.source == "2" and power.style.color == blue
```

改用 `target.apply_style(projected)` 结果相同。Rust、ndarray 和 Polars 可用
`model.get_recipe_with_scope(PlotRecipeScope::Style)?` 或 `model.get_recipe()?.style()?`
取得 `style`，再执行 `let target = target.apply_style(&style)?;`。
样式配方在 `plot.title.fragments` 下用单个键 `"scripts.superscript.math"` 记录颜色。
应用时替换匹配公式的局部样式，保留目标文字、替代说明和公式源。

每条指定路径在源文字和目标文字中都必须恰好匹配一个片段，未设样式的片段也计入。
若两个指数都匹配，整次应用失败，目标保留原外观。实际改动内联样式后，整段导入的
`markup_source` 和原文跨度失效；应用相同的局部样式或仅调整整段布局时仍会保留。

### 复用轴文字外观，保留刻度位置

下例把下划线应用到目标图的非空刻度标签 `v` 和上方次轴标题 `s`。
位置 2 的空标签和上方次轴的范围都保留。

```python
from lichtung_plot import Text, scatter
from lichtung_plot.coordinates import AxisRef, SecondaryAxis
from lichtung_plot.text import TextRun

def marked(symbol):
    return Text.runs([TextRun.math(symbol, underline=True)])

model = scatter(x=[0, 1], y=[2, 3]).x_ticks([(0, marked("a")), (1, marked("b"))])
model.secondary_axis(SecondaryAxis.independent("top", limits=(0, 1), label=marked("t")))

plot = scatter(x=[2, 4], y=[1, 5]).x_ticks([(2, ""), (4, Text.math("v"))])
plot.secondary_axis(SecondaryAxis.independent("top", limits=(0, 10), label=Text.math("s")))
plot.apply_style(model.get_recipe(scope="style"))
top = plot.get_secondary_axis(AxisRef.secondary("top", 0))
assert top.label == marked("s") and top.window == (0, 10)
```

每条主轴的非空精确刻度标签在源图上须有相同的外观，目标图的每个非空标签都须能匹配
指定片段。目标图保留刻度位置、顺序、反向设置和主刻度策略。浮动轴和局部轴各自的刻度
列表只接受字面字符串；`SecondaryAxis.ticks` 接受字符串或 `Text`（完整配方对富文本
次轴刻度仍明确拒绝），`SecondaryAxis.independent` 也支持同型数值或时间 `limits` 及
原类型 `.window` 回读。轴标题可用字符串或 `Text`；`SecondaryAxis.label` 返回
`Text` 或 `None`。

次轴按所在侧、该侧内的序号和模式（独立或换算）匹配，浮动轴按 `name` 匹配，
`axis_in` 按原选择器匹配。数值说明保留目标文字和单位。要给说明中的片段设样式，
目标端须用 `NumericExplanation.text(...)` 明确提供文字；自动说明只接受整段外观。
ndarray 和 Polars 的 `apply_style` 以及 `model.get_recipe().style()` 投影遵循相同规则。

### 分别复用整层图例和逐点标签的外观

下划线应用到代表整个系列的图例文字 `k`，颜色和不透明度应用到整组逐点标签。
目标图仍按数学语法解析 `term` 列，第二个点仍无标签。

```python
import polars as pl
import lichtung_plot as lp
from lichtung_plot.data import DataRole
from lichtung_plot.text import TextRun

accent = lp.Text.runs([TextRun.math("x", underline=True)])
model = lp.scatter(x=[0, 1], y=[3, 4]).series_key(accent)
model.labels_at(["A", "B"], color=lp.Color(24, 80, 140), alpha=0.6)

data = pl.DataFrame({"time": [2, 4], "rate": [5, 1], "term": ["v_1", None]})
plot = lp.scatter(data, x="time", y="rate").series_key(lp.Text.math("k"))
plot.labels_at(lp.col["term"], syntax="math")
plot.apply_style(model.get_recipe().style())

assert plot.get_series_key() == lp.Text.runs([TextRun.math("k", underline=True)])
rows = plot.data(DataRole.LABELS)
assert rows.info.selector.key == "term" and list(rows) == ["v_1", None]
```

`labels_at` 只迁移整组的布局、颜色和不透明度。目标图保留字段选择器、语法、行 ID、
缺失值、富文本树和逐行编辑，之后仍可换绑原表的其他列。
ndarray 和 Polars 的 `apply_style` 也遵循这一规则。

在 Line 上，`point_layer(legend_label=...)` 为补充点层设置图例文字，
`labels_at=` 绑定逐点标签。字面标签 `labels=` 不能接收 `labels_at` 样式。
叠加时显式指定的 `key=` 优先于继承的 `series_key`。附层按名称（未命名时按原生槽位）
和类型匹配，层内的补充点层按声明顺序匹配。图例标题需要对应的映射，
例如 `point_size_label` 需要目标图已映射 `point_size`。

### 按声明顺序复用面板标注样式

第二条标注获得下划线，仍显示目标图的公式 `k`，位置仍在左下角。
隐藏的标注也占一个序号。

```python
import lichtung_plot as lp
from lichtung_plot.text import TextPosition, TextRun, TextTarget

chart = lp.scatter(x=[1, 2], y=[4, 3])
corner = TextPosition.corner
accent = lp.Text.runs([TextRun.math("x", underline=True)])
model = chart.copy().text_annotation(corner("top_left"), "Draft")
model.text_annotation(corner("top_right"), accent)

plot = chart.copy().text_annotation(corner("bottom_right"), "Final")
plot.text_annotation(corner("bottom_left"), lp.Text.math("k"))
plot.apply_style(model.get_recipe().style())
note = plot.render().text_metrics(TextTarget.panel_annotation(1))
assert note.visible_bounds is not None
```

热图按整行缺失的原始行键匹配标注，声明顺序可以不同。瀑布图按 `base` 和
`terminal` 分别匹配总计名称。接收图需用 `total_labels` 设置这两个名称；
名称的行内样式不延伸到后面的格式化数值。

### 复用原生标注和整层标签编辑的外观

命名层中的 `v` 和整层显示文字 `k` 都获得下划线。标注仍在 `(1.6, 3.5)`。
清除整层文字编辑后，第一个点重新显示 `east`，第二个点保留自己的编辑 `peak`。

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.text import TextRun

def chart(rows, label, note, x):
    plot = lp.scatter(x=[1, 2], y=[4, 3]).labels_at(rows)
    plot.add(lp.Element.text(note).at((x, 3.5), transform="data"), name="note")
    root = plot.element_ref(LayerSlot.PRIMARY)
    ref = plot.element_ref(parent=root, role=ElementRole.DATA_LABEL)
    plot.edit_elements(ref, text=label)
    return plot, ref

accent = lp.Text.runs([TextRun.math("x", underline=True)])
model, _ = chart(["A", "B"], accent, accent, 1.2)
plot, ref = chart(["east", "west"], lp.Text.math("k"), lp.Text.math("v"), 1.6)
plot.edit_elements(ref.row_slot(1), text="peak")
plot.apply_style(model.get_recipe(scope="style"))
assert plot.element_properties(ref).text.parts[0].style.underline
plot.edit_elements(ref, text=None)
assert plot.element_properties(ref.row_slot(1)).text == lp.Text("peak")
```

原生文字按层名（未命名时按槽位）和声明路径匹配，路径可以包含组内索引和标记原型
`symbol`。替换必填文字会更新声明。可以清除独立的 `font_size` 以恢复文字块的字号，
但不能清除必填文字本身。

整层文字编辑的样式要求接收方已有整层文字编辑，绑定列或单行编辑都不能替代它。
Full 保存数据方向的两个端点。Style 保留接收方的方向；例如给 Line 补充点层新增
`label_layout` 时，会保留原本由 `label_text_layout` 提供的方向。
