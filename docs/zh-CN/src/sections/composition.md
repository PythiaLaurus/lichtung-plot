<a id="composition"></a>
## 分面与 Canvas

[English](../en/index.html#composition)

组版有两种方式：把一张图拆成按行、列、网格或折行排列的分面，或者在 Canvas 上组合图、文字、表格和固定内容。面板之间可以共享坐标轴、对齐绘图区、添加边栏组件，并组合成报告或 LaTeX 图版。

### 分面：拆分一张图

用 `FacetSpec::row`、`column`、`grid` 或 `wrap`（列数须为正）把一张图拆成多面板。图放在 Canvas 单元中时，`PanelPath::from((0, 1)).facet("B")` 指向该单元内原键为 `"B"` 的面板。面板默认继承父图的有效主题；用
`plot.theme_in(PanelPath::root().facet("B"), Theme::science())?` 单独设置某个面板，传 `None` 恢复继承。条带和绘图区采用面板主题，共享标题和面板间距采用父图主题。

默认按层级首次出现的顺序排列。用
`FacetSpec::column(stations).column_order(["B", "A"])?` 可以把 B 放在前面，每个原键必须恰好列出一次。网格中 `row_order` 与 `column_order` 分别控制行和列；折行布局先按 `column_order` 排序，再换行排列。修改已经编辑过的图的分面顺序时，可克隆 `get_facet()` 声明，改好顺序后交回 `facet`。编辑会跟随原键保留，新声明会替换原来的分面设置。

用 `spec.empty(FacetEmpty::Keep)` 保留观测层级中未出现的组合。例如 S 和 a 分别出现却从未配对时，可以添加
`PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "No sample")?.facet(("S", "a"))`。空面板有条带和主题，但没有坐标轴或数据；广播目标和 `select_panels` 仍然只访问有观测的面板。

用 `spec.axes(FacetAxes::OuterLabels)` 保留每个面板的刻度线，只在每列底部和每行左侧显示刻度标签；`Outer` 还会隐藏内部刻度线。独立图根用
`series.facet_axes(FacetAxes::OuterLabels)`。最后一行未排满时，每列仍由最下方有内容的面板显示标签。自由 x 轴的各列可见跨度不同时，可组合
`spec.scales(FacetScales::FreeX).space(FacetSpace::ByXSpan)`，让每列宽度按断轴区间之外的最大可见跨度分配；`ByYSpan` 对应行，`ByBoth` 同时作用于两维。分配时先为标签和面板最小尺寸留出空间。

要按区域批量修改普通面板，可以定义可复用的 `PanelSelection`，例如
`let north = PanelSelection::new().row("N").margins(false);`，用
`let cells = plot.select_panels(&north)?;` 在当前图中得到面板路径，再传给 `theme_in` 或 `axis_in`。解析出的路径固定不变，因此 `north` 可以直接复用到另一张图，选中对应站点。已挂载的 Matrix 与 Marginal 子区域使用显式路径，例如
`PanelPath::root().matrix(x, y)` 或 `.marginal(MarginalRegion::Right)`；位于 `Faceted` 根下时加 `facet(...)` 前缀。`theme_in`、`axis_in` 和 `overlay_with` 作用于该实际子区域；`ViewTarget::members([...])?` 列表里的重复路径也只修改一次。没有挂载子图的内置区域（例如默认核密度、密度或散点面板）需要单独选择；把两类区域混在同一批修改中会在改动前失败。插图的 `target` 选择规则不同，可以同时包含两类区域。重排或换绑后，区域路径仍跟随原始变量键或区域键；整板选择器不会自动进入 Matrix 或 Marginal 子区域。

要在 B 面板按 A 面板的刻度位置画网格线，用
`plot.component_with(GridLines::major(&Axis::from_panel(PanelPath::root().facet("A"), AxisRef::X)), ViewTarget::facet("B"))?`。
不指定目标的网格线作用于所有有内容的面板。若只想在 B 上浮放说明文字而不占布局空间，用
`plot.component_with(Placement::at(Text::new("detail"), (12., 8.))?, ViewTarget::facet("B"))?`；偏移从 B 绘图区左上角起算，`ViewTarget::Each` 让每个绘图区使用自己的原点和投影。编辑共享组件时，可在任一引用上调用 `.declaration()`。在 B 上添加局部放大图用
`plot.inset_with(&detail, rect, InsetOptions::default().facet("B"))?`；矩形从 B 绘图区左上角量起，`.target(cells)` 接收 `select_panels` 的结果，`.target(ViewTarget::Each)` 面向所有有内容的面板。插图按整张图的声明顺序从零编号：若第一幅只给 A，第二幅给所有面板，B 上第一幅可见插图就是
`PanelPath::root().facet("B").inset(1)`。

用 `canvas.legend_policy(CanvasLegendPolicy::Shared)` 合并按行分面图与相邻图的兼容图例。要指定某个面板贡献的图例项，把该面板的完整路径传给
`LegendRef::owner`，例如 `PanelPath::from((0, 1)).facet("B")`。该面板必须确实贡献这一项，即使别的面板用了相同调色板也不能代替。

#### 分面数据、映射画法与共享图例

用 `Plot::facet_map(spec, inputs, draw)?` 按每组的原始行分别构建面板；`Faceted::map_facets` 与
`facet_margins_draw` 使用同样的画法形式。传入已有 `Plot`（按值或引用）时，每个面板都得到独立快照，各自保留行、来源 ID 和回调，记录为 `draw.plot`；之后在外层图重绑 `source_rows` 不会改写它。能保存到配方的投影画法从
`PanelDraw::recipe(&pair)` 开始，再绑定面板输入，例如
`.bind("x", PanelRole::X)?` 与 `.bind("y", PanelRole::Y)?`，配方中记为 `draw.recipe`。普通函数会在挂接时逐个构建子图，但只适用于当前进程；保存 Full 配方时会在实际画法路径（这里是 `faceted.map.draw`）报错，不会再次调用函数。加上 `.facet_margins(["site"])?` 后，小计汇总各站的全部原始行，即使各站行数不同也一样。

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

Full 配方把画法规则保存在 `faceted.map` 下。修改
`faceted.map.inputs.fields` 中的测量列选择器并重建，可同时更新各面板和小计；重排后局部编辑仍跟随原键。函数画法可以正常出图，但 Full 配方无法保存函数本身。

已有独立图可用 `Plot::facet_series` 收成一个 `Faceted` 根，排序规则与单图分面相同。
`series.legend_policy(CanvasLegendPolicy::Shared)` 在独立图组所在层级合并兼容图例；加上 `.legend_composition(LegendComposition::Separate)` 可分节显示，切回
`PerPlot` 即恢复各子图自己的图例。

Rust 中把组件挂到指定分面用
`plot.component_with(item, ViewTarget::facet("B"))` 或
`plot.component_with(item, ViewTarget::Each)`。不指定目标的组件覆盖所有有内容的面板，但边栏组件、借用坐标轴和浮放内容必须显式指定目标。Python 用
`plot.component(item, *, side=..., gap=..., facet=..., target=...)` 或
`Placement`／`at=`／`box=` 简写：`facet=` 只接受一个字面原始键（包括
`"all"` 和 tuple 键），`target=` 接受 `"all"`、`PanelPath`、路径序列或
`PanelSelection`。用 `get_components()` 取回视图后，可用 `get_target()`
读取目标；重新挂接时会保留目标，除非显式传入新的 `facet=` 或 `target=`。

### 在 Canvas 上排列面板

`Canvas::grid` 声明一个按行优先的网格。`panel` 把单个内容（图、文字、元素、嵌套 Canvas 或固定内容）放入指定单元；`panel_span`
则把内容放在以左上角为锚点的正矩形范围内。被跨度覆盖的单元属于这一范围，不会再产生额外面板。严格插入时，无论先放哪个，`Plot` 或
`TextPanel` 只要重叠就会被拒绝。

`set_panel` 与 `set_panel_span` 会显式覆盖区域。任何与之相交的 `Plot` 或
`TextPanel` 都整块移除，即使只碰到被覆盖的非锚点单元；它原先占用的全部单元都会释放，包括落在新矩形之外的部分。例如在
`A A B / A A C` 中替换 `(1, 1)`，结果是 `. . B / . X C`。只接触边界、不共享单元不算重叠。跨度、边界和替换内容会先检查，确认后才移除旧内容。已有表头和范围组不会自动改写，而会针对新网格重新检查，必要时拒绝这次修改。

```rust
{{#include ../../../../crates/lichtung-plot/examples/11_canvas_spans.rs:example}}
```

跨格 Plot 绘制为一个连续绘图区，共用一套坐标轴、文字和图例。行标题不能穿过它。共享分类行带要求各行垂直范围一致，并采用完整的类别／选择策略；高度不等时 `FirstColumnPerRow` 不会猜测如何对应。父级几何会覆盖子图自身的尺寸请求，但声明的轨道仍独立定位表头，不受面板矩形影响。

Canvas 的主题依次取显式设置的主题、创建时生效的默认主题，最后是
Publication。未显式设置主题的子面板继承根的有效主题；子面板一旦显式设置主题，就整体替换继承值。Canvas 外观作用于根文字、表头、TextPanel 和 Shared 图例外框；科学子图的图元和坐标轴仍使用 Plot 外观。

```rust
{{#include ../../../../crates/lichtung-plot/examples/04_canvas_themes.rs:example}}
```

Python 用 `range_group("x", ["overview", "detail"])`，Rust 用
`range_group(AxisRef::X, ["overview", "detail"])`，可以让两个具名图共享自动连续横轴范围。两种语言也都接受 `(row, column)` 网格锚点，以及穿过嵌套 Grid、Split 与 Free 挂载的完整 `PanelPath`；同一子图重复挂载时各份保持独立，除非显式放进同一组。Python `mode="ticks"`（Rust
`range_group_with(AxisRef::X, RangeShare::Ticks, panels)`）还会共享主、次刻度的位置和格式；默认的域共享模式保留各面板自己的刻度生成和格式。一致的显式窗口优先；窗口冲突或刻度声明不兼容时，在调用回调前直接报错。Python `clear_range_group(axis=None)`（Rust `clear_range_group`／`clear_range_groups`）只清除该 Canvas 层级声明的范围组；删除或替换被范围组依赖的挂载会原子失败，不留下部分修改。共享图例按原始键以及画笔是否兼容来匹配图例项，并使用 Canvas 主题；别名或样式冲突时直接报错，不做启发式合并。参见[主题](#themes)。

按行分面时，先用 `PanelPath.root().panel("study").facet(("N", "dry"))`（Python）或
`PanelPath::from("study").facet(("N", "dry"))`（Rust）选中一个有内容的面板。若只想把它和相邻面板的横轴共享，先在分面网格中放开该方向，例如 `facet_scales("free_x")` 或 `FacetScales::FreeX`。空交叉和整个分面网格都不能当作单个轴。Full 配方换绑数据后会按原键重新定位。

#### 命名、预留、轨道与对齐

放置面板或用 `reserve` 预留空间时传入 `name=`。名称和数字锚点指向同一块完整范围；`name_panel(row, column, name)` 给已有面板命名，`slots()` 列出已声明的网格锚点。替换已占用的空间要显式传 `overwrite=True`。Rust 对应 `panel_named(name, item)`、`set_panel_named(name, item)` 和
`reserve(row, column, (min_width, min_height))`；文字面板直接把原生
`TextPanel` 传给 `panel`。科学引用通过 `PanelPath::panel_named`（Python
`PanelPath.root().panel(name)`）选择具名锚点。

```python
from lichtung_plot import Canvas, line

trend = line(x=[0, 5, 20], y=[1, 2, 3])
page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Retained observations.")
```

`layout.TrackSize` 控制 Canvas 行、列的尺寸分配：

- `natural()` 跟随内容，但不吸收剩余空间；
- `fixed(css_px)` 固定为精确尺寸；
- `weight(w)` 保留内容偏好，只在满足其他需求后分配剩余空间；
- `minmax(min_px, max_px)` 给内容尺寸设置上下界；
- `aspect(opposite_index, width_per_height)` 从唯一一条对轴轨道精确推导尺寸：列宽等于对轴行最终高度乘比例，行高等于对轴列最终宽度除比例。

只有指定的那一条对轴轨道参与计算，网格间隙和轨道间距不计入；比例必须是有限正数，索引必须在 Canvas 范围内。比例轨与固定轨一样精确，不随内容增长，也不分配剩余空间。轨道声明是不可变值，设置和清除方法都返回同一个 Canvas。

```python
from lichtung_plot import Canvas
from lichtung_plot.layout import TrackSize

tracks = (Canvas.grid(2, 2)
    .column_track(0, TrackSize.weight(1))
    .column_track(1, TrackSize.weight(3))
    .row_track(0, TrackSize.fixed(80))
    .row_track(1, TrackSize.minmax(40, 160)))

assert tracks.get_column_track(1) == TrackSize.weight(3)
tracks.clear_row_track(0)  # 恢复普通尺寸分配
```

Rust 使用相同的 `TrackSize` 工厂和链式 Canvas 方法；配方会拒绝无法表示的轨道声明。

Python 用 `Canvas.align("x", ["upper", "lower"], box="plot_area", edges="both")`，
Rust 用 `Canvas::align(AxisRef::X, ["upper", "lower"])?`，可对齐同一 Canvas 层级上直接兄弟 Plot 的实际绘图区。Python 的
`edges` 还接受 `"start"`、`"end"`、`"center"` 和 `"baseline"`；start／end 指物理 CSS 左、右或上、下边，不随坐标轴反向而改变。面板选择器可用名称、`(row, column)` 锚点或 `PanelPath`。`alignments()` 按声明顺序返回不可变的
`layout.AlignmentGroup`（包含 `axis`、解析后的 `panels`、`box` 和
`edges`）；`clear_alignments()` 与 `clear_alignment(axis)` 返回同一个
Canvas。对齐只改变几何，各成员的科学域、刻度、变换和标签保持不变，`range_group`／`scale_group` 仍会执行科学一致性检查。

`box="allocated"` 对齐直接已填充网格锚点或自由面板分到的外框，可作用于文字、元素、坐标轴、图片和嵌套 Canvas；`plot_area` 则要求对象是只有一个直接科学绘图区的兄弟 Plot。非法选项、选择器、重复面板、少于两个成员、跨层目标和带 `plot_area` 的非 Plot 对象都会报错且不修改
Canvas。Python 的 `box` 取值为 `"plot_area"` 或 `"allocated"`，对应
`AlignmentBox::PlotArea` 和 `AlignmentBox::Allocated`。Rust 用 `AlignmentOptions::allocated(edges)` 或 `AlignmentOptions::edges(edges)`，用 `group.get_box()`（Python 的 `AlignmentGroup.box`）读回 `AlignmentBox::PlotArea` 或 `AlignmentBox::Allocated`。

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

两个面板在各自原分配范围内取公共水平区间，文字按这个宽度换行。Start 或
End 只移动所选边缘，Center 匹配中点。参与对齐的可以是同一 Canvas 上已填充的网格锚点或自由面板，也可以把嵌套 Canvas 当作一个整体。`RectRef::panel`
报告最终分配框；网格单元和手写的自由矩形仍保留原始边界。硬性最小尺寸放不下时布局失败。对兄弟 Plot，默认的 `Canvas::align` 对齐实际绘图区，`AlignmentOptions::allocated` 对齐面板外框；Python 通过 `AlignmentGroup.box` 读取所用框类型。

要对齐公式和较小的文字，可对齐它们的首行基线：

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

```python
from lichtung_plot import Canvas, Text

page = (Canvas.grid(1, 2).size(540, 260)
    .panel(0, 0, Text("Reading"))
    .panel(0, 1, Text.math(r"\frac{8}{3}")))
page.align("y", [(0, 0), (0, 1)], box="allocated", edges="baseline")
```

`TextPanel` 取标题的首行；没有标题时取正文首行。具有实测水平文字基线的独立文字元素和响应式文字组件也可以参与同一对齐。每个面板先按分到的宽度确定行，再对齐基线；各面板的框起点可以不同，同时仍可叠加边或中心约束。缺少基线、基线倾斜，或选定内容放不进原框时布局失败。`clear_alignment(&AxisRef::Y)` 清除所有 Y 轴对齐，保留 X 轴对齐。Python 的
`edges="baseline"` 必须同时指定 `box="allocated"`，不会自动切换框；X 轴、`"plot_area"` 或没有真实水平基线的成员都会在底层被拒绝。

#### 面板编号、合并共享轴与布局报告

`PanelTagSequence` 用 `lower_alpha`、`upper_alpha`、`decimal`、
`lower_roman` 和 `upper_roman` 工厂生成自动面板编号。Python 工厂接受
`prefix`、`suffix`、`start`（默认 1，罗马数字上限 3999）、`direction`
（`left_to_right` 或 `right_to_left`）和 `nested`（`flatten` 或
`restart`）。用 `Canvas.auto_panel_tags(sequence)` 设置规则，
`get_auto_panel_tags()` 读回，传 `None` 清除。编号按网格行顺序访问有内容的
Plot，跳过空格、预留格、纯文字面板和空分面交叉；`right_to_left` 反转每行内的列顺序；`flatten` 让嵌套组共用计数，`restart` 让每组从起始值重新编号。
`Canvas.collect_axes(policy)` 与 `Canvas.collect_axis_titles(policy)` 接受
`"none"`、`"x"`、`"y"`、`"both"` 或 `CollectAxes` 成员，并有同名 getter。
`LayoutReport` 通过 `LayoutNode.panel_tag` 提供选中的编号，并把实际只显示一次的坐标轴记录为 `AxisCollection`，包含 `axis`、`kind`、最终保留显示的
`owner` 和参与面板 `members`。Full 与 Layout 配方保留自动编号和坐标轴合并策略；Style 不会替换它们。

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

渲染后，可以用 `out.layout_report()` 查看面板实际边界：

```python
from lichtung_plot.layout import RectRef

out = page.render()
report = out.layout_report()
area = report.rect(RectRef.plot_area("left"))
right_box = report.rect(RectRef.panel("right"))
```

报告坐标以输出左上角为原点，单位为 CSS 像素。`grid_cells` 按行优先列出声明的网格单元，并区分空格、已填充、预留、待填和被他面板覆盖的单元。
`RectRef.slot(row, column, *, owner=None)` 选择未填预留或待填单元的完整范围，默认使用根网格；把 `PanelPath`、`(row, column)` 锚点或面板名传给
`owner`，即可定位嵌套网格中的单元（Rust 用
`RectRef::slot(row, column).slot_owner(owner)?`）。`paint_order` 按从底到顶列出闭合的绘制批次，`boundaries` 标出相邻批次之间稳定的分界。Rust 用
`out.layout_report()?.rect(&RectRef::plot_area("left"))?` 读取相同几何。读取已有报告不会重新准备科学数据或重新布局。

#### 自由布局、切分与嵌套 Canvas

插入前先配置好每个子项。Canvas 的副本彼此独立，修改一份不会影响之前复制出的其他
Canvas。Rust 中
`place_panel(row, column, row_span, column_span, item, overwrite)`
直接修改当前 Canvas，出错后 Canvas 仍可继续使用。每次导出都会按当前配置重新渲染。

`Canvas.split(*, x_cuts=(), y_cuts=())`（Rust `Canvas::split(x_cuts, y_cuts)?`）
创建带显式切线的普通 Canvas 网格。切线是按声明顺序排列的 CSS 像素数（布尔值会被拒绝）或 `layout.PositionComponent` 值（`fraction(f)`、`percent(v)`、`px(v)` 或 `PositionComponent(fraction, offset)`），CSS 像素和显式比例都按原顺序保留。`get_x_cuts()` 与 `get_y_cuts()` 返回 `PositionComponent`，可用 `get_fraction()` 和 `get_offset()` 读取。切分画布沿用 `Canvas.grid`
的主题、面板、复制、覆盖和间距规则；无效切线直接报错，不会被排序或忽略。Full 与 Layout 配方拒绝切分画布，也会拒绝携带切线的放置和合成计划；Style 捕获与 `apply_style` 会保留已声明的切线。

`Canvas.free()` 创建无网格画布。可以用 `canvas.panel(item, *, rect, name=None)`
按分数 `(left, top, width, height)`、`LayoutRect.fraction(...)` 或 `.pixels(...)`
放置，也可以用 `canvas.panel(item, *, at=... | box=..., name=None)`：`at`
接受 CSS 像素点或 `PlacePoint`，`box` 接受 CSS 像素矩形、`RectRef` 或
`BoxTarget`。两者都可使用 `Placement` 的通用选项（`fit`、`position`、`anchor`、`width`、`height`、`boundary`、`projection_from`、`x_axis`、`y_axis` 和 `image_rendering`）。完整
`Placement` 用 `canvas.panel(placement, name=...)` 登记；`rect`、`at`、`box` 与完整 `Placement` 只能选一种，重复目标或冲突选项会报错。`free_panels()`
按当前绘制顺序返回已声明的自由面板，包含完整的 `PanelPath`、可选名称和声明的
`LayoutRect`（用 `Placement` 放置的面板为 `None`）；`get_rect(path)` 读取声明，`set_rect(path, new_rect)` 修改 `LayoutRect` 并返回同一 Canvas。Python 中
`move_free_panels(targets, /, *, before=None, after=None, to=None)` 按稳定绘制顺序重排直接自由面板，`before`、`after` 和 `to="above"|"below"`（移到绘制顺序最上或最下）必须且只能给一个；`remove_free_panels(targets, /)`
原子删除面板且不复用原标识；`replace_free_panel(path, item, /)` 替换内容或完整
`Placement`，保留原路径、名称和声明，并使旧元素引用失效。目标可以是单个
`PanelPath`、名称或可迭代对象。三者的修改都返回同一 Canvas；重复、跨层、依赖未解除或过期引用都会使操作整体失败，不提交任何修改。有名和无名的自由面板可以与网格面板、切分面板一起使用；`Output.layout_report()` 中的 `RectRef.panel(path)` 报告冻结后的实测 `Rect`，不是手写矩形。

```python
from lichtung_plot import Canvas, Text, line
from lichtung_plot.composition import Placement
from lichtung_plot.layout import LayoutRect, PlacePoint, RectRef

left = line(x=[1, 2, 3], y=[2, 4, 3])
right = line(x=[1, 2, 3], y=[3, 5, 4])
updated_plot = left.copy().title("Spring")
badge = Text("A")
board = (Canvas.free().size(1280, 720)
    .panel(left, rect=LayoutRect.fraction(0.0, 0.0, 0.55, 1.0), name="left")
    .panel(right, rect=LayoutRect.fraction(0.55, 0.0, 0.45, 1.0), name="right")
    .panel(badge, at=PlacePoint.on(RectRef.viewport(), "top_left"), anchor="top_left", name="mark"))
assert board.move_free_panels("right", before="left") is board
board.replace_free_panel("left", updated_plot)  # 保留路径、名称与矩形
board.replace_free_panel("mark", Placement(badge, at=(20, 20)))
board.remove_free_panels("right")                # 移除右侧面板
```

`canvas.subgrid(row, column, child, *, row_span=1, column_span=1)` 把嵌套 Canvas
放入网格锚点并返回原 Canvas；`canvas.panel` 也接受子 Canvas，并沿用与 Plot
相同的网格、跨度、按名覆盖和自由矩形形式（不接受图片选项）。插入时会复制子
Canvas 当时的配置，之后修改父 Canvas 或子 Canvas 都不会影响对方，失败的编辑也不会留下半成品。嵌套面板用带完整前缀的 `PanelPath` 寻址，因此同级子网格可以复用局部名称；这同样适用于 `LayoutReport.rect`、`Output.text_metrics`、`PickFrame.project`／`unproject` 和拾取命中。嵌套预留格或待填格用
`RectRef.slot(row, column, *, owner=None)` 绑定（默认根网格，`owner` 可以是
`PanelPath`、`(row, column)` 锚点或面板名，也支持自由面板的完整路径），然后传给
`LayoutReport.rect`、`Placement(..., slot=/box=)`、`Canvas.panel(Placement)` 和
`Output.compose`。嵌套 Canvas 层级同样支持独立坐标轴、借用坐标轴、Plot 的
`GridLines`、本地 `Element` 边栏组件、固定图片和冻结内容。单步借用名称只在声明它的层级内解析，不会回退到外层 Canvas；要从外层向下借用，应使用多步
`PanelPath`。嵌套的固定图片和冻结内容保留自己的画框，不把内部坐标轴或投影暴露为外层 Canvas 的图层。

### 表格

手写表中，`cell(row, column)` 从零开始定位正文。表头只改变显示，列键仍是原始列下标。下例先给一个计数加底色而不改来源值，然后用另一条观测替换缺失的计数：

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

两项绑定都必须提供：`rows` 按原位置给值，`cell` 单独给出 `(1, 1)` 的替换值。只改显示文字时，对已有单元格用 `old.copy_with(display="pending")`；`display=None` 恢复按当前值格式化。`Table.empty(rows, columns)` 会留下空单元格，要先调用 `set_cell` 放入真实单元格，才能使用 `set_cell_value`。

对于具名表，用 `columns` 选择显示哪些字段。这里 `id` 提供行标识但不显示在表里。二月的数据行顺序相反时，显示覆盖仍跟随 ID 10 和原始列键 `cost`，新的十进制数值保留末尾的零：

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

### 图片、冻结输出与合成

固定图片可以和科学图并排显示。放置本地图片时，图片文件会被捕获，SVG 引用的本地绘图资源也会一并捕获。下面的代码会在当前目录生成两个小 SVG 文件，并复用前面具名面板示例中的 `trend`，不依赖外部素材：

```python
from pathlib import Path
from lichtung_plot.composition import ImageAsset

Path("sample.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="240">'
    '<rect width="320" height="240" fill="#d9e8f5"/>'
    '<circle cx="160" cy="120" r="72" fill="#3b6fb6"/></svg>'
)
Path("logo.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="48">'
    '<rect width="96" height="48" rx="8" fill="#d08042"/></svg>'
)
photo = ImageAsset.from_path("sample.svg")
figure = Canvas.grid(1, 2).panel(0, 0, trend)
figure.panel(0, 1, photo, width=320, height=180,
             fit="cover", position="bottom")
# 已有的 Output 也可以直接传给 panel。
```

Rust 的 `panel` 接受同样的图片来源；可以用 `composition` 中的
`PanelImage::new("sample.svg").size(320., 180.).fit(ObjectFit::Cover).position(ObjectPosition::bottom())`
描述画框。同时给出宽高会固定画框；只给一边会按宽高比推算另一边；两者都省略时使用分配到的空间。PNG 的固有尺寸是像素尺寸；SVG 的 `viewBox`
只给出比例，只有显式写上 `width`/`height` 才有固有尺寸。320×240 的图片放进
320×180 画框时，`contain` 会把整张图缩成 240×180 居中显示；`cover` 配合底部对齐会保留 320×240 并裁掉顶部 60 像素。其余模式是 `fill`、`none`
和 `scale-down`。需要最近邻 PNG 采样时设置 `image_rendering="crisp-edges"`。

冻结的 `Output` 保留自己的视口和文字几何。作为固定内容放入 Canvas（包括嵌套
Canvas）时，它原有的内部坐标轴或投影不会变成新 Canvas 的科学图层。嵌套的固定图片和冻结内容沿用相同的画框、裁剪和拾取规则。保留文字的 SVG 仍可显示文字，PNG 和轮廓 SVG 使用同一套冻结字形。若 SVG 中包含文字，可用
`out.image_font_substitutions()` 查看宿主实际使用的替代字体。请求的输出无法忠实转换设备相关的颜色或效果时会直接报告错误。

只需把基图冻结一次，再把独立准备的内容放进预留空间或叠加到冻结页面上：

```python
from lichtung_plot import compose
from lichtung_plot.composition import Placement
from lichtung_plot.layout import PlacePoint, RectRef

page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=320, min_height=240)
out = page.render()
comp = compose(out, [
    Placement(photo, slot=(0, 1)),
    Placement("logo.svg", at=PlacePoint.on(
        RectRef.plot_area("overview"), "top_right"
    ), anchor="top_right", width=64),
])
comp.svg("plate")
```

同一观测点在图中出现多次时，点中哪一份需要靠 `CompositionPlan` 区分。把图本身作为基图并调用 `render_for_picking()`，再用 `frame.output` 保存查询到的同一张图。下面把原始行 904 的观测点也复制到左上角：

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

基图没有放置编号。新增项按声明顺序跨所有 `then` 步骤从零编号，即使插到较早项目后面也不改变编号。命中顺序遵循可见绘制顺序。整张冻结输出可以盖住某个点，但不会提供观测标识；要保留点的标识，请放置它的引用或已捕获的
`DrawnElement`。Rust 使用 `plan.render_for_picking()?` 和
`hit.placement_index()`。

`Text` 和 `TextPanel` 可以直接放置，不需要额外包一层 Canvas。`Text` 只使用正文角色，`TextPanel` 保留标题和正文。独立文字沿用 TextPanel 正文内边距，但不会加上 Canvas 的外层 `root_padding`。用 `box`
放置且未指定 `fit` 时，文字按目标约束重新换行；显式指定 `fit` 时先按自然视口布局，再整体缩放。

```python
from lichtung_plot import Text
from lichtung_plot.layout import TextPanel

plate = out.compose([
    Placement(Text("Recheck 2"), at=(24, 16)),
    Placement(TextPanel("Note", "Wrapped body text"), box=(24, 44, 240, 120)),
    Placement(TextPanel("Scaled", "Body"), box=(24, 180, 80, 30), fit="contain"),
])
```

Rust 写作 `Placement::at(&Text::new("Recheck 2"), point)?` 和
`Placement::boxed(&TextPanel::new("Note", "Body")?, frame)?`；`compose` 的基图也可以直接接收文字。

`Placement(..., projection_from=path)` 借用组合首张基图上的具名冻结面板；传入 `projection_from=(src_out, path)`（Rust
`.projection_from((&src_out, path))`）则从另一份冻结 `Output` 借用实际面板投影。供方面板的绘图区、方向、尺度、断轴、类别和时间映射只用于准备新放置的
`Element`／`Layer` 或 `read_element` `Primary` 图层，不会复制原数据表，也不会重新渲染供方或运行它自己的刻度、标题和定位逻辑。供方面板路径与目标面板路径分别解析，可以出现同名根面板和子面板。扁平 `ImageAsset` 基图也可以用显式框或点接收这类新声明；目标的
`PlacePoint.project` 和矩形引用仍然只相对首张基图解析。准备前会按供方冻结的轴类型（数值、精确时间或类别）和原始类别键检查作者的数据轴绑定：不匹配或使用了不存在的键会失败，本来缺失的观测仍可跳过，只使用一条轴的声明只检查该轴。放置会保留所选供方面板需要的回调；导出冻结输出或合成时不会重跑这些回调。固定图片、文字、Plot、Canvas
和冻结片段不接受 `projection_from`。配方中用
`projection_from = { panel = "survey" }` 借用基图面板；借用单独输出时写
`projection_from = { frozen = { binding = "calibration" }, panel = "reference" }`，
重建时在 `calibration` 处提供对应的原生 `Output`。PNG 不能作为面板投影供方。

`Placement(..., x_axis=..., y_axis=...)` 以及模块级 `compose`、`Output`／`Composite`／`Plot`／`Canvas`／`ImageAsset`
的 `compose`、直接调用 `Canvas.panel(Placement)` 和 `CompositionPlan.then`
中的放置项，可独立于目标 `PlacePoint.project`，选择冻结内容供方的实际横、纵科学轴。`x_axis`／`y_axis` 接受 `"x"`／`"y"` 或 `AxisRef`（例如
`AxisRef.secondary("top", 0)`）。浮动轴、方向不符、非科学内容和响应式组会立即被拒绝。外部 `projection_from=(out, path)` 在构造放置时检查供方轴，本地路径供方在组合时检查。主轴、独立次轴和转换次轴都会复用供方冻结的范围、尺度、方向、断轴、时间／类别映射和转换回调，适用于作者声明的 `Element`／`Layer` 以及 `read_element` `Primary` 图层；显式的作者轴绑定仍然可用。内容不会被重新训练，也不会逐点切换轴。实际生效的内容轴所需回调保持可用；冻结导出和读回不会重跑回调，原始 Python 回调异常在重试和重入组合中仍保持原对象。配方把内容的 `x_axis`、`y_axis` 存放在放置项上，与目标点的轴选择分开。

独立声明的 `coordinates.Axis` 和 `Ticks` 可以直接放置，无需包装 Canvas，也可以作为 `compose(axis, ...)` 的基图和接收者 `compose` 的输入。它们复用常规坐标轴测量、刻度和文字布局，以及冻结后的文字／度量读取；精确刻度标签保留结构化 `Text`（包括公式和 `alt`）。`at`、`box` 和预留 `slot` 放置支持显式尺寸和 `fit`。编辑期间回调保持可用，异常原样传播；冻结后的导出和读回不再运行它们。冻结基图中借用的
`Axis.from_panel(...)` 主轴、`AxisRef.secondary(side, index)` 次轴副本及其
`Ticks.major`／`Ticks.minor` 刻度带也可以传给 `compose`，并会在目标跨度上根据冻结的刻度、标签、说明、映射和次刻度缩放位置重新测量，不重放供方回调。同侧的轴编号（包括隐藏声明）、来源可见性、转换／独立轴的方向和断轴、精确时间值、自然／最小宽度、`fit` 缩放以及标签重叠拒绝都会保留；来源缺失或不可投影时会给出带地址的错误。`GridLines`、浮动轴和独立轴放置配方仍会被拒绝。

```python
from lichtung_plot.coordinates import Axis, Ticks

axis = Axis.bottom(window=(0, 13), title="duration", major=[(0, "start"), (2, "mid"), (13, "end")])
plate = out.compose([
    Placement(axis, at=(15, 16), width=794),
    Placement(Ticks.major(axis), box=(40, 176, 620, 100)),
])
```

独立声明的 `Legend::groups`、`LegendGroup`（包括色条）、`LegendEntry` 和
`LegendSymbol` 也可以直接放置，无需包装 Canvas。它们沿用与图中图例相同的布局、字体测量和色键框，底纸透明，不添加 Canvas 外边距，也不会虚构标题。直接来源使用 Publication 主题；放到可编辑 Canvas 的预留位置时继承实际父主题。用 `box` 或预留位置放置且没有显式 `fit` 时，图例会按目标约束重新布局；显式 `fit` 先按自然视口布局再整体缩放。

在冻结的原生 `Output` 上，Rust 的合成还可以复制图中已有图例。
`Placement::at/boxed/in_slot(Legend::shared() | Legend::from_panel(path), ...)`
会冻结最终采用的图例，不重跑格式器、编辑或构建回调，也不修改基图。
`Legend::shared()` 只复制根 Canvas 的 Shared 图例；嵌套 Canvas 的 Shared
图例仍留在各自层级。`Legend::from_panel(path)` 接受指向 Plot 的完整解析路径，支持嵌套 Canvas 网格、自由面板、向下跨层的图例路径、重复挂载、静态插图子面板以及实际 Marginal 区域（选中其对应 Plot 的图例）；非 Plot 路径、伪造的子路径、缺失或隐藏的图例都会被拒绝。新放置会按常规图例测量和 `fit` 重新布局，硬性适配失败时报错。

按行分面的 Plot 可以用整图路径或任意有内容的分面来移动或复制整份合并图例。这些路径互为别名，同一图例只能有一个可编辑目标。Heatmap 和 Beeswarm
每个有内容的分面各有图例，必须指定确切路径，例如
`Legend::from_panel(PanelPath::from("temperatures").facet(("N", "wet")))`。
空交叉不提供图例。移动局部放大图的图例时，在父路径后加上原插图编号，例如
`Legend::from_panel(PanelPath::from("stations").facet("B").inset(1))`；父图仍保留自己的图例。

在可编辑 Canvas 上移动整份图例，Rust 用 `panel_at` 或 `panel_placement`，Python 用 `Canvas.panel(Placement(...))`（支持 `at`、`box` 或预留
`slot`）以及 `at=`／`box=` 简写。移动后原自动位置被释放，源主题、文字角色、回调和科学域都会保留。Plot 可以用
`plot.component(Placement::at(Legend::from_panel(PanelPath::root()), (12., 8.))?)?`
（Python：`plot.component(Legend.from_panel(PanelPath.root()), at=(12., 8.))`）
移动自己的图例。每份最终图例只能有一个可编辑目标。在同一路径替换网格面板会重新绑定它的 PerPlot 图例。若某个自由面板仍提供图例，移除它时要连同对应图例一起移除；单独替换或删除该面板会原子失败。Shared 图例属于声明它的那个 Canvas 层级。Python `free_panels()`
提供 `name`、`path` 和 `rect`（浮放项为 `None`）。在冻结基图上连续调用
`compose` 时，每次都会复制图例，但不重跑格式器或构建回调。扁平
`ImageAsset` 基图拒绝自动图例路由；配方拒绝手写声明和自动路由的图例放置。

```python
from lichtung_plot import Color
from lichtung_plot.guides import Legend, LegendEntry, LegendGroup, LegendSymbol

keys = LegendGroup.entries([
    LegendEntry("Control", LegendSymbol.fill(Color.hex("#3B6FB6"))),
    LegendEntry("Treatment", LegendSymbol.line(Color.hex("#D08042"))),
], title="Groups")
plate = out.compose([
    Placement(keys, at=(24, 16)),
    Placement(Legend.groups([keys]), box=(24, 96, 220, 120)),
])
```

`PlacePoint.axes(x, y)` 的横、纵分量各自来自矩形坐标 `rect.x(f)`／`rect.y(f)`，或一个有限 CSS 像素数。混合分量在同一份冻结基图的布局上解析，之后统一加一次可选的有符号 CSS 像素偏移；两个固定数等价于 `PlacePoint.xy`。

`PlacePoint.project(point, *, panel=None, x_axis=None, y_axis=None)`（Rust
`PlacePoint::project`）沿冻结基图实际生效的科学面板投影，投影一个
`DataPosition` 或类型化 `(x, y)` 坐标对，再加 `.offset(dx, dy)`。`point`
可以是有限数值、`str` 类别、`date`、`Timestamp` 或带时区的 `datetime`
（保留纳秒和 `fold`）、`Duration`／`timedelta`，或显式 `DataCoordinate`
（布尔、整数、浮点、tuple 原始键用 `key`，带位置系列的索引用 `key_series`／
`category_series`）。它也接受混用 `TextCoordinate.data`、
`data_area_fraction` 和 `figure_fraction` 的 `TextPosition`，但拒绝
`TextPosition.corner`。`x_axis`／`y_axis` 可用 `"x"`／`"y"` 或 `AxisRef`
（例如 `AxisRef.secondary("top", 0)`）选择非默认科学分量；省略时使用主轴。显式选择必须方向匹配且属于科学轴，浮动轴和比例分量会被拒绝。只读属性
`.x_axis`／`.y_axis` 返回显式 `AxisRef` 或 `None`。投影使用冻结面板实际的次轴独立、时间或换算映射。可能产生歧义的裸值（布尔、tuple、无时区
`datetime`／`LocalTimestamp`、`timedelta64`）会抛出 `TypeError`，不会猜测。
`projected_target` 返回
`(TextPosition | DataPosition, PanelPath | None)` 或 `None`，
`get_offset()` 返回 `(dx, dy)`。`BoxTarget.corners` 的两个角点使用同一套解析；配方捕获保留固定 CSS 像素标量、纯固定 `xy` 点和类型化投影声明
（`project = [x, y]` 或 `project = { x = ..., y = ... }`，非默认轴时按原结构保留同级 `x_axis`／`y_axis`）。

```python
from lichtung_plot.coordinates import DataCoordinate
from lichtung_plot.layout import PanelPath, PlacePoint
from lichtung_plot.text import TextCoordinate, TextPosition

mixed = PlacePoint.project(
    TextPosition.coordinates(
        x=TextCoordinate.data(DataCoordinate.numeric(10.0)),
        y=TextCoordinate.figure_fraction(0.25),  # 比例坐标的 y 轴向上为正
    ),
    panel=PanelPath.root().panel("overview"),
).offset(6.0, -4.0)
target, panel = mixed.projected_target  # TextPosition 与同一 PanelPath
```

Rust 用 `out.compose([Placement::in_slot(&photo, 0, 1)?])?` 或
`composition::compose(&out, items)?`。Python 单项也可以写成
`out.compose(photo, slot=(0, 1))`。默认情况下输出保留基图的完整画幅；设置
`expand_canvas=True` 后，新增的可见墨迹可以扩大画幅。例如在 (-20, -10)
放置一张不透明的 20×10 图片，新输出的左上角会变成 (20, 10)。之后所有放置仍以首张基图的原点为坐标系；可用 `base_origin_in_output` 在两种坐标之间换算。原布局报告保持冻结，不随扩展改变。

已有的 `Composite` 可以作为固定内容放进 Canvas 面板。若要在可编辑版面中把内容浮放在预留区域内而不是填满它，用
`page.panel(Placement(photo, slot=(0, 1)))`（Rust `panel_placement`）。
可编辑自由面板也接受 `page.panel(item, at=... | box=..., name=...)` 或完整的
`page.panel(Placement(...), name=...)`；目标形式彼此互斥，每个放置都会成为具有稳定标识的自由面板。在冻结基图上合成新的独立 Plot
不会继承基图主题；借用可编辑网格位置时仍按 Canvas 正常继承主题。

Composite 的 PNG 发布默认值取决于基图：扁平图片基图为 1×，原生基图为 300
DPI。`comp.output` 返回完整的冻结 `Output`，它自己的 PNG 默认值为 300 DPI。

#### 连接线与可编辑声明

`Element.connector(start, end, *, shrink_start_px=0.0, shrink_end_px=0.0, curve=None, arrow=None, stroke=None, name=None)`
在同一布局或同一挂载 Plot 内连接两个独立的 `PlacePoint` 目标。端点可以是投影后的面板点、矩形引用、混合轴和偏移。`curve` 使用已投影的
`CurveShape`，`arrow` 使用 `ArrowStyle`，`stroke` 用普通局部
`Stroke`／`False`／`None` 设置。`get_connector()` 返回 `ConnectorSpec`，只读属性包括 `start`、`end`、`shrink_start_px`、`shrink_end_px`、`curve`
和 `arrow`。`with_endpoints(start, end)`、`with_curve(curve)` 和
`shrink_px(start, end)` 返回新的独立元素，保留其余参数和画笔；`.name(...)` 或构造时传 `name=` 设置声明名称。对非连接元素调用会返回 `None` 并拒绝修改；缩短长度为非有限值或负数、或曲线未经投影时，按原生 `DataError` 报错。

`Canvas.add_connector(link, *, name=None)` 与
`Plot.add_connector(link, *, name=None)` 把连接线挂到当前布局并返回同一个 Canvas 或 Plot。连接线不占网格单元或自由面板；端点路径相对挂接的布局解析，支持分面和插图路径，嵌套 Canvas 各自使用自己的作用域。用 `elements()` 或
`element_ref()` 配合 `role=ElementRole.CONNECTOR` 和声明所在 `PanelPath`
查询，用 `read_element` 读取；用
`replace_element(ref, element.with_endpoints(...))` 替换端点，用
`edit_elements` 修改 `stroke`、`arrow` 和 `visible`，用 `remove_elements`
删除。连接线没有来源行，拾取结果的 `role` 为 `ElementRole.CONNECTOR`，
`source_rows` 为空。提取出的 `DrawnElement` 仍可作为普通冻结墨迹放置。

在冻结的原生 `Output` 或 `Composite` 上，
`out.compose(Placement.connector(link, *, boundary=None))` 或混在列表中的连接线会按基图的实际面板投影解析两端。`Placement.get_connector()` 返回连接线的
`Element`（普通放置返回 `None`），其中保留作者写的 `PlacePoint`，而不是实际绘制时缩短后的屏幕端点。`Placement.connector` 是专用的双端点放置方式：传入非连接元素、用普通 `Placement(link, at=/box=/slot=...)` 放连接线，或同时指定变换、尺寸、`fit`、方向、投影、轴等选项都会被拒绝。面板不存在、投影缺失或有歧义、缩短长度耗尽时都会明确报错。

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

直接放进 Canvas 网格单元或自由面板的 `Layer` 是该面板的根，子元素在它下面；直接放入的 `Element` 也自成一个根，即使它是带数据绑定的闭合 `read_element`
快照。直接放入的 `Plot` 或 `Drawing` 保留自己的科学图层和 `LayerSlot`
（`PRIMARY` 或新增图层）。Canvas 面板根以及作为边栏或浮放组件挂到 Plot 的声明，其挂接类型为 `ElementAttachment.PANEL` 或 `ElementAttachment.COMPONENT`，没有 `LayerSlot`；只有真正的 Plot 科学图层才有该值。`layer_slot` 为 `None`
并不表示只读或无法寻址：`element_ref`、`element_info`、
`element_properties`、`read_element` 和编辑操作对两类树都适用。先用
`panel=` 选择面板根，再用 `parent=` 逐层查找子项。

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

`row_id(202)` 选择最初提供的原始数据行，而不是 `row_slot` 序号，因此只修改这一行。`frozen` 保留旧绘制结果和片段，之后重新渲染页面才会使用新的点大小。属性编辑保持声明标识不变，所以 `root`、`point`、`row` 仍然可用。再次挂载闭合读回的快照时，每个插入节点都会获得新的标识。替换或删除声明、面板会使旧子树中的引用失效，而冻结的 `Output`
仍能解析到原来的声明。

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

科学图像也可以自带坐标轴范围。下例中的场图填满绘图区，`extent`
用数据坐标给出外边界。默认第 0 行在最上方，所以第一个像素覆盖 x = 11 到 14、y = 2 到 6。把它的中心投影到页面即可确定位置：

```python
from lichtung_plot import Canvas, Element
from lichtung_plot.elements import PixelData

field = PixelData.scalar([[1., 2.], [3., 4.]], extent=(11., 17., -2., 6.))
tile = Element.image(field)
page = Canvas.grid(1, 1).size(470, 360).panel(0, 0, tile)
frame = page.render_for_picking()
center = frame.project(12.5, 4.)
```

要只叠加这块场图，用
`frame.output.compose(tile, box=(10., 10., 32., 16.))`。场图在新框中仍按自己的范围映射，透明像素会露出下面的图。要借用图上的投影，设置
`projection_from`。放置视口固定的徽标时，用文件路径或 `ImageAsset`。要让图像单独成页，用 `Drawing`：

```python
from lichtung_plot import Drawing

small = Drawing().size(32, 16).add(tile).render_for_picking()
assert small.project(12.5, 4.) == (8., 4.)
```

这里图像占满 32 × 16 CSS 像素。如果添加标题或边栏组件，要给页面留出空间，图像会填满剩余的绘图区。放置整个 `Drawing`
时，页面背景也会一起带入。

没有在放置项上指定供方时，新绑定的 `Layer` 可以用 Python 的
`x_axis=`／`y_axis=`（Rust `Layer::x_axis`／`Layer::y_axis`）借用一条数据轴。该轴使用唯一的原生供方；如果另一条轴可以独立确定，则按该图层自己的观测范围在冻结绘图区内建立尺度。这和 `Placement(..., projection_from=...)` 以及放置级的
`x_axis`／`y_axis` 不同：后者始终为被放内容请求供方坐标轴，检查声明的域／类别兼容性，并且不会回退到独立训练。外部
`projection_from=(output, path)` 使用该冻结面板的实际绘图区和坐标轴。映射新值可以调用所选变换，但不会重建供方或重新生成它的刻度。

布局放置和元素编辑是两套操作。网格或自由面板的放置、替换和删除走 Canvas
的面板操作；根面板不是自己子树里的兄弟项。`move_elements`
在同一实际父节点下重排兄弟声明，并保持它们的相对顺序；`before`／`after`
必须是同一列表里现存的兄弟项，`below`／`above` 表示移到列表开头或末尾。成员选择不是结构重排目标。在 Plot 上，边栏根只能在边栏之间移动，浮放元素只能在浮放元素之间移动，两类元素都不能拿科学图层当移动锚点。移动保持标识；替换保留网格位置、名称、位置和选项，但给新子树新的标识；删除会让所选子树退役。

#### 复用参考线声明与浮放图层

现有 `guide_horizontal`、`guide_vertical`、`guide_segment`、`guide_line`、
`guide_x_band` 与 `guide_y_band` 每次调用会新增一个单元素图层，叶角色为
`REFERENCE_LINE` 或 `REFERENCE_BAND`。`facet=` 保存原始类型化分面地址，而不是行号或当前显示位置；若单个键本身是 tuple，需用
`FacetKey.raw(...)` 或 `FacetCell.single(...)`，以免被解释为网格坐标。
`target="all"` 显式广播到所有有内容的面板，`target=path` 或非空路径序列选择具体面板；作为原始键的字面 `"all"` 与广播不同。参考线声明不会创建观测行，拾取结果也没有 `source_rows` 或成员键。非法目标会在追加前被拒绝，原图保持不变。

在下面的回收率实验示例中，把 90%–110% 的合格区间移到样本点下方。第二批数据的纵轴范围更窄，只复用 100% 目标线，由新坐标轴决定线的位置：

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

要同时复用位置、投影选择和编辑过的行，可在编辑后取一个组件视图。把视图重新挂到别处会生成新引用；它的 `get_placement()` 也能用于已冻结的基图。下例中 `PanelPath.root()` 让每个目标使用自己的坐标轴；移除原浮层后，原始行 202 的点仍保持修改后的尺寸：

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

### 配方、路径文字与外观复用

Rust、Python 和命令行工具使用同一套配方格式。捕获输入选择和配置后，只需提供新观测，不必把旧数据行写进 TOML：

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

Full 配方恢复具体图族和原始输入模式；Style 配方转移适用的外观，同时保留目标的数据和文字；Layout 配方保留具名面板和网格布局，供之后填充。Rust 对应 `get_recipe`、`get_recipe_with_scope`、`recipe::Bindings` 和 `build_with`；重建 Full 配方会返回实际的 `RecipeFigure` 变体。`CompositionPlan` 也在自己的原生或固定基图上保存有序的放置列表。

路径标签默认沿路径旋转刚性文字，不改变字形轮廓。要让字形轮廓本身随路径弯曲，Python 用
`plot.pathtext(route, "North", bend=True)` 或
`Element.pathtext(route, "North", bend=True)`，Rust 在
`Element::pathtext(...)` 后加 `.bend(true)`。Python 的 `route` 可以是
`Path2D` 或仍在编辑中的 `ElementRef`；独立数据表可用
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`。
用 `element.get_path_text().bend` 读取设置。连续弯曲的文字需要输出轮廓 SVG 或
PNG。

Full 配方把该选项记录为 `guide.bend`（默认 `false`），并保留原 `Path2D`
或独立图层的 `x`、`y` 选择（`PathTextCarrier::LayerXY`）；用
`recipe.bindings()` 查看 `build_with` 需要哪些数据输入。下次渲染会重新测量路径，因此分数站点会跟着新长度移动。对画在已有折线上的标签，可用
`Element::pathtext(plot.element_ref("river")?, "North").gap(4.)?`；即使标签先绘制，Full 配方也会把它重新连接到重建后的折线。修改后请向重建图重新获取引用。用 `repeat_groups(true)` 给每个原始连接组都加标签，用 `group(key)`
单独编辑某个标签。

复用文字外观时，Rust 调用 `target.apply_style(&full.style()?)?`，Python 调用
`target.apply_style(full.style())`，也可以直接捕获 Style 配方。路径标签按具名图层和组内同一位置匹配。接收方保留自己的文字、路径、方向、站点、弯曲、间距和逐组编辑，来源路径可以保持未绑定。普通文字元素不能代替路径标签。

若要在不运行绘图程序的情况下使用声明，先创建含 `day,rain` 两列、数据为
`1,2` 和 `3,5` 的 `measurements.csv`，再把下面内容保存为同目录的
`trend.toml`：

```toml
recipe_version = "0.7.0"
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
lichtung-plot publication-report trend.toml --preset science --columns 1
lichtung-plot run trend.toml
lichtung-plot run trend.toml --action layout -o layout.json
lichtung-plot fonts check "Noto Sans" --json
```

用 `template line --input-mode xy` 可以得到带注释的起始配方。省略布局输出位置时，
布局报告写到标准输出；图像或布局输出位置覆盖只对本次调用有效。CSV、TSV、JSON、
NPY、NPZ 和 Parquet 都由核心在本地读取。显式传入内存绑定时，会跳过默认文件及
对应读取选项。`check` 校验配方与必需输入，不发布文件；已绘元素选择器和文字轮廓
可能需要渲染源图。校验成功不保证后续布局或编码成功。参见
[数据与配方约定](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/09_DATA_ADAPTERS.md)。

#### 把面板文字用作路径

下面这个 Full 配方提取面板 `notes` 中字母 B 的轮廓，并按它在源页面上的位置绘制成路径。修改 `notes` 的正文并重建，就能更新路径：

```toml
recipe_version = "0.7.0"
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

`panel` 选择要取文字的源面板；这里 `[0,0]` 和 `"notes"` 指向同一个单元。Plot 标题用 `target="title"`，文字面板标题用
`target="text_panel_title"`。带参数的目标写成表：
`target={kind="row_title",row=1}` 选择 Canvas 本身的第二行（不写
`panel`）；科学面板上的
`target={kind="tick_label",axis="x",index=1}` 选择原始第二个刻度位置，即使坐标轴已经反向。

路径使用与 `text_metrics` 相同的冻结文字和裁剪。在 `text_outline` 中加
`space="local"`，可把起笔位置移到原点。目标表也适用于分面条、注释、图例和通道标尺。要复用已有图中的单个标签，直接指向该标签。例如，若面板
`trend` 中名为 `all` 的图层首个元素是重复路径标签，可写：

```toml
path = {text_outline={source="sheet", panel="trend", target={kind="element", selector={name="all", role="path_text", element_path=[0], group=[7]}}}}
```

`panel` 要保留在 `text_outline` 上。`element_path` 从图层开始，逐级进入嵌套组；如果图层只包含一个文字声明，可以省略路径，只写图层名。一次最多选择一个原始成员：`group=[7]` 是数字键，和 `group=["7"]` 不同。行标签用 `row_id=42` 或 `row_slot=2`；热图标签用
`member={kind="cell",row="C",column="A"}`。隐藏标签得到空轮廓；目标缺失或有歧义时报错。

#### 复用公式片段的外观

要让第二个标题的指数使用第一种样式，先给第一个标题里的公式片段设样式。接收标题可以有前缀和额外下标：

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

`target.apply_style(projected)` 的结果相同。Rust、ndarray 和 Polars 可用
`model.get_recipe_with_scope(PlotRecipeScope::Style)?` 或
`model.get_recipe()?.style()?`，再调用 `target.apply_style(&style)?`。Style
配方把颜色记在 `plot.title.fragments` 的 `"scripts.superscript.math"`
键下，只替换匹配公式的局部样式，接收方的措辞、说明和公式内容保持不变。

每条请求路径必须在两边文字中都唯一对应一个片段，未设样式的片段也计入。若两个指数都匹配，整个编辑失败，目标保持原外观。实际修改内联内容会清除原块的 `markup_source` 和来源范围；只套用相同内联样式或只改块级布局则保留它们。

#### 复用轴文字外观，保留刻度位置

下面的下划线同时应用到接收图表的非空刻度 `v` 和顶部标题 `s`；位置 2 的空刻度和顶部轴限保持不变：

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

主轴上的所有非空精确刻度标签在来源图中必须使用同一种外观，接收图的对应标签必须包含要设置的片段。样式只改变外观，保留目标的刻度位置、顺序、反向和主刻度策略。浮动轴和局部轴的独立刻度列表只接受字符串；`SecondaryAxis.ticks`
接受字符串或 `Text`（完整配方仍拒绝非字面富文本次刻度），`SecondaryAxis.independent` 接受匹配的数值或时间 `limits`，并按原类型通过 `.window` 读回。轴标题接受字符串或 `Text`，`SecondaryAxis.label` 返回 `Text`
或 `None`。

次轴按侧边、该侧序号和模式（独立或转换）匹配；浮动轴按 `name` 匹配；
`axis_in` 编辑按原选择器匹配。数值说明保留措辞和字面单位；要设置片段样式，在接收方用 `NumericExplanation.text(...)` 提供作者文字。自动生成的说明只接受块级外观。这些规则同样适用于 ndarray 和 Polars 的 `apply_style` 以及
`model.get_recipe().style()`。

#### 分别复用整层图例和逐点标签的外观

下划线应用到整个系列的键 `k`；颜色和透明度应用到点标签组。接收图仍把
`term` 按公式解析，并保留第二个点无标签：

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

`labels_at` 只转移组级布局、颜色和透明度。接收方保留自己的字段选择器、语法、行 ID、缺失项、富文本和单项编辑，也仍可从同一张表换绑另一列。ndarray 和 Polars 的 `apply_style` 同样如此。折线图上，`point_layer(legend_label=...)` 给附加点图层设置图例名，`labels_at=` 绑定其标签行；字面 `labels=` 不能接收 `labels_at` 样式。叠加层的 `key=` 优先于继承的 `series_key`。附加层按名称（无名时按默认图层位置）和类型匹配，附加点按声明顺序匹配。图例标题需要对应映射，例如 `point_size_label` 对应 `point_size`。

#### 按声明顺序复用面板标注样式

第二条面板标注获得下划线，同时保留接收方的公式 `k` 和左下角位置。隐藏的标注也计入序号：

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

热图标注按整行缺失的原始行键匹配，即使声明顺序不同也一样。瀑布图名称按
`base` 和 `terminal` 匹配；在接收方用 `total_labels` 设置两端名称，名称的内联样式在格式化数字之前结束。

#### 复用生成的标注和整层标签编辑的外观

下划线应用到具名图层中的 `v` 和已有显示编辑中的 `k`；面板标注仍位于
`(1.6, 3.5)`。清除显示编辑后，第一个点显示 `east`，第二个点保留自己的编辑
`peak`：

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

Plot 生成的文字按图层名（无名时按默认图层位置）和声明路径匹配，路径包括组下标和标记的 `symbol`。更新必需的文字会改变声明。可以清除单独的
`font_size` 来露出块级字号，但不能清除必需的文字本身。整标签样式要求接收方存在整标签编辑；只来自一列或单个已编辑行的样式不能代替。Full 配方保留数据方向端点；Style 配方保留接收方原有方向，例如折线附加点层在新
`label_layout` 会遮蔽时仍保留 `label_text_layout`。

#### 直接编写的声明

直接编写的二维声明（`Drawing`、`Layer`、`Element`、`Path2D`、`Polygon`、
`MultiPolygon`、`Geometry2D`、`PixelData`、有向多圈圆弧和 `CurveShape`
连接）以及适配器 `LayerAdapter`，都可以直接放进
`Plot::add`／`add_with`、`Canvas::panel` 和 `Output::compose`。`Plot::overlay`
支持原始键 `facet`、`target="all"` 广播、只从被叠加图自己的表解析的
`split`、`axis_in` 和独立次轴（`y_axis="right"`）。用 `element_ref`、
`read_element`、`element_properties`、`edit_elements` 读取和原子编辑已声明元素，用同帧 `render_for_picking()`（`PickFrame`）拾取。用
`output.drawn_element(ref)`（支持 `row_id`、`row_slot`、`group`、`member`
引用）或 `select_drawn(selector)`（`DrawnSelector` 可用于 `Output` 和
`Composite`，支持 `panel`、`slot`、`name`、`role`、`side`、`axis`、
`element_path`，以及互斥的 `row_id`／`row_slot`／`group`／`member`
筛选）提取冻结后的裁剪片段（`DrawnElement`），无需重跑回调。合成配方支持无环的 `[sources.<name>]` 来源图、`drawn = { source, selector }` 和直接 `frozen = { binding }` 片段绑定；导出时会拒绝不可移植的回调。

在原生 Rust、ndarray 和 Polars 中，Scatter 与普通 Line 可用
`plot.series_key(LayerKey::Label(Text::new("Fit")))` 设置整体系列键，
`get_series_key()` 读回该设置；`host.overlay(model)` 会继承它，
`host.overlay_with(model, Overlay::default().key(LayerKey::Auto))`
只为这次叠加重置。`LayerKey` 和 `Overlay` 都在 `elements` 中。

例如，放置 `Element::text(Text::math(r"\frac{11}{23}"))`
会在目标位置重新排版一个新分式。若要复用已经渲染过的分式，把它的
`DrawnElement` 传给 `Element::frozen`；即使之后编辑源元素，片段仍保留原来的字形和分数线。

#### 给定盒界与中线的 Crossbar

`Element::crossbar(x, lower, middle, upper)` 直接绘制给定的盒界（`BoxBody`）
与中线（`MiddleLine`），不估计中位数，也不生成箱须或离群点。可直接传入数值，
也可像下面的 Python 示例一样选列：

```python
import pandas as pd
from lichtung_plot import Drawing, Element

d = pd.DataFrame({"x": [1, 2], "lo": [2, 4], "mid": [3, 6], "hi": [5, 7]})
area = Drawing(axes=("x", "y"))
area.add([Element.crossbar(x="x", lower="lo", middle="mid", upper="hi")], data=d)
area.render()
```

ndarray 和 Polars 用 `LayerAdapter` 的 `x`、`lower`、`middle`、`upper` 和
`notches` 方法选列，也可承接统计层的 `after_stat(...)` 输出。
用 `.notches(nlo, nhi)` 添加成对缺口，用 `notch_width_ratio` 设置宽度比例。
通过 `notches_enabled` 禁用缺口时仍保留中线。配方保留原单位、行键和
`body_width(MarkWidth)`、`Position::dodge()` 并排、水平横置等设置。
中线落在轴窗外时不绘制。
