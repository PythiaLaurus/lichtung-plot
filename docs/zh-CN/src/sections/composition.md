<a id="composition"></a>
## 分面与 Canvas

[English](../en/index.html#composition)

组版分为两层：把一张图按行、列、网格或折行拆成分面，以及在 Canvas 上排列图、
文字、表格和固定内容。面板之间可以共享坐标轴、对齐绘图区、附加边轨组件，并组合成
报告或 LaTeX 图版。

### 分面：拆分一张图

用 `FacetSpec::row`、`column`、`grid` 或 `wrap`（列数须为正）拆分同一张图
的行。图可以占用一个 Canvas 锚点；`PanelPath::from((0, 1)).facet("B")` 选中
该处原键为 `"B"` 的面板。各面板默认继承图的有效主题；
`plot.theme_in(PanelPath::root().facet("B"), Theme::science())?` 单独覆盖，
传 `None` 恢复继承。条带和绘图区使用面板主题，共享标题与板间距使用父图主题。

每一维默认按首次出现排列。用
`FacetSpec::column(stations).column_order(["B", "A"])?` 把 B 排在前面，
每个原键须恰好出现一次。网格的 `row_order` 与 `column_order` 分别控制两维；
折行布局先按 `column_order` 排好全部键，再折行。要重排已编辑的图，可克隆
`get_facet()` 声明，设置顺序后交回 `facet`；编辑会跟随原键，新声明替换整个
分组。

用 `spec.empty(FacetEmpty::Keep)` 保留缺失的观测层级交叉。例如 S 与 a 分别出现
却没有配对时，可加
`PlotTextAnnotation::at(TextPosition::axes(0.5, 0.5)?, "无样本")?.facet(("S", "a"))`
标注该交叉。它的面板与条带有主题，但没有科学轴。广播目标和 `select_panels` 仍
只访问有观测的面板。

用 `spec.axes(FacetAxes::OuterLabels)` 保留每板刻线，只在每列底部和每行左侧
标注刻度；`Outer` 同时隐藏内部刻线。独立图根用
`series.facet_axes(FacetAxes::OuterLabels)`。末行没排满时，每列最下方的占用
面板仍有标签。要按可见跨度给宽面板分配更宽空间，可组合
`spec.scales(FacetScales::FreeX).space(FacetSpace::ByXSpan)`：每列按变换后
扣除断轴区间的最大可见跨度分配；`ByYSpan` 作用于行，`ByBoth` 同时作用于
两维。布局优先为标签和最小面板尺寸留空间。

要批量编辑某个区域的普通面板，可定义
`let north = PanelSelection::new().row("N").margins(false);`，调用
`let cells = plot.select_panels(&north)?;`，再把 `cells` 传给 `theme_in` 或
`axis_in`。路径保持固定；在另一张图上复用 `north` 可选出对应站点。已挂载的
Matrix 与 Marginal 区域使用显式路径，例如
`PanelPath::root().matrix(x, y)` 或 `.marginal(MarginalRegion::Right)`，
挂在 `Faceted` 根上时加 `facet(...)` 前缀。`theme_in`、`axis_in` 与
`overlay_with` 作用于该物理子图；显式 `ViewTarget::members([...])?` 列表让每个
选中区域只编辑一次，重复路径也是如此。未挂载的原生默认区（没有挂载子图的内置核
密度、密度或散点）需单独选择；混入原生默认区和已挂载区域的批次会在改动前失败。
插图 `target` 批次采用另一规则，可同时选择两类区域。区域路径在重排和换绑后仍
跟随原变量键或区域键；整板选择器不会隐式下探到 Matrix 或 Marginal 子图。

要在 B 板按 A 板的刻度位置画网格，可用
`plot.component_with(GridLines::major(&Axis::from_panel(PanelPath::root().facet("A"), AxisRef::X)), ViewTarget::facet("B"))?`；
无目标网格线作用于所有占用面板。只想在 B 板上浮放标签而不预留空间，可用
`plot.component_with(Placement::at(Text::new("detail"), (12., 8.))?, ViewTarget::facet("B"))?`；
偏移从 B 绘图区左上角起算，`ViewTarget::Each` 为每个绘图区提供自己的原点与投影。
要编辑共享组件，可在任一板的引用上调用 `.declaration()`。要在 B 板加入细节图，
用 `plot.inset_with(&detail, rect, InsetOptions::default().facet("B"))?`；矩形
从 B 绘图区左上角起算，`.target(cells)` 接收 `select_panels` 结果，
`.target(ViewTarget::Each)` 面向所有占用面板。插图按整张图的声明次序从零编号：
若第一幅只放在 A 板，第二幅放在全部占用面板，B 板第一幅可见插图就是
`PanelPath::root().facet("B").inset(1)`。

用 `canvas.legend_policy(CanvasLegendPolicy::Shared)` 合并按行分面图与相邻图的
相容图例。要引用某板的条目，把完整路径传给 `LegendRef::owner`，例如
`PanelPath::from((0, 1)).facet("B")`；即使两板共用调色板，也只能引用该板实际
贡献的条目。

#### 分面数据、生成列与共享图例

用 `Plot::facet_map(spec, inputs, draw)?` 按每组的原始行构图。同一套画法形式也
适用于 `Faceted::map_facets` 与 `facet_margins_draw`。已有 `Plot`（按值或
引用）是独立画法：每个目标得到保留自己行、标识与回调的快照，保存为 `draw.plot`；
父图重绑 `source_rows` 不会改写它。可移植投影画法从
`PanelDraw::recipe(&pair)` 开始，绑定面板输入，例如
`.bind("x", PanelRole::X)?` 与 `.bind("y", PanelRole::Y)?`，保存为
`draw.recipe`。普通函数在挂接时构造子图，只在当前进程有效；Full 捕获会在实际
画法路径（这里是 `faceted.map.draw`）失败，不会再次调用函数。加上
`.facet_margins(["site"])?` 后，即使各站样本量不同，小计也从各站原始行重新计算。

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

Full 配方在 `faceted.map` 保存这条规则。修改
`faceted.map.inputs.fields` 中的测量列选择器，再重建可同时更新各板与小计；
重排后局部编辑仍跟随原键。函数画法可以输出成图，但 Full 配方无法保存函数本身。

已有独立图可用 `Plot::facet_series` 收为 `Faceted` 根，排序规则相同。
`series.legend_policy(CanvasLegendPolicy::Shared)` 在独立图组层级合并相容图例；
加上 `.legend_composition(LegendComposition::Separate)` 可分节显示，切回
`PerPlot` 即恢复各子图图例。

Rust 组件可用 `plot.component_with(item, ViewTarget::facet("B"))` 或
`plot.component_with(item, ViewTarget::Each)` 挂到具体分面。无目标挂接时组件
覆盖所有占用面板，但边轨、借用轴与浮放放置必须给出显式目标。Python 通过
`plot.component(item, *, side=..., gap=..., facet=..., target=...)` 及
`Placement`／`at=`／`box=` 简写沿用同一规则：`facet=` 保留一个字面原始键
（包括 `"all"` 与 tuple 地址），`target=` 接受 `"all"`、`PanelPath`、
路径序列或 `PanelSelection`。`get_components()` 通过 `get_target()` 读回，
重挂时保留目标，除非用 `facet=`／`target=` 显式替换。

### 在 Canvas 上排列面板

`Canvas::grid` 声明行优先拓扑。`panel` 接收精确 Plot 并以异构存储形式保存；
`panel_span` 拥有一个锚定在左上角的正矩形。被覆盖的槽位只是被占用，不是额外
生产者。严格插入时，无论先后顺序，Plot／TextPanel 重叠都会拒绝。

`set_panel` 与 `set_panel_span` 显式覆盖区域。所有相交的 Plot 或 TextPanel
都会被整体移除，即使只重叠其非锚单元；旧占用的全部单元都释放，包括新矩形之外的
部分。例如在 `A A B / A A C` 中替换 `(1, 1)`，结果是 `. . B / . X C`。
只接触边缘而没有共享单元不算重叠。跨度、边界与替换资源在移除前验证；网格、表头
和范围组请求不会被静默改写，新拓扑仍接受正常预检。

```rust
{{#include ../../../../crates/lichtung-plot/examples/11_canvas_spans.rs:example}}
```

跨格 Plot 有连续绘图区以及一套坐标轴、文字和图例。行标题不能切过其占用范围。
共享分类行带要求相同垂直占用范围及完整类别／选择策略；`FirstColumnPerRow` 不会
猜测不等高行带的对应关系。父级几何覆盖子图的独立尺寸请求，声明轨道仍独立定位表头。

Canvas 根依次选择显式主题、捕获的本地缺省或 Publication。没有显式主题的子图继承
根有效主题，显式子主题完整替换它。根文字、表头、TextPanel 和 Shared 图例外框
使用 Canvas 外观，科学子图图元与坐标轴使用 Plot 外观。

```rust
{{#include ../../../../crates/lichtung-plot/examples/04_canvas_themes.rs:example}}
```

Python 用 `range_group("x", ["overview", "detail"])`，Rust 用
`range_group(AxisRef::X, ["overview", "detail"])`，共享两个具名图的自动连续横轴
范围。坐标对也选择本层网格锚点，完整 `PanelPath` 在两种语言中都能穿过嵌套的
Grid、Split 与 Free 挂载指向 Plot；同一子图重复挂载时各次保持独立，除非显式
共同入组。Python `mode="ticks"`（Rust
`range_group_with(AxisRef::X, RangeShare::Ticks, panels)`）还共享主次刻度位置
与格式；默认域共享保留各板自己的刻度生成与格式化。一致的显式窗口优先，冲突窗口或
不兼容刻度声明会在回调前失败。Python `clear_range_group(axis=None)`（Rust
`clear_range_group`／`clear_range_groups`）只作用于该 Canvas 层级声明的范围组；
移除或替换被范围组依赖的挂载会原子失败。Shared 图例保留原始身份与画笔兼容要求并
使用 Canvas 组合策略；alias 或样式冲突直接报错，不做启发式合并。参见
[主题](#themes)。

按行分面时，选一个占用面板，例如 Python 的
`PanelPath.root().panel("study").facet(("N", "dry"))` 或 Rust 的
`PanelPath::from("study").facet(("N", "dry"))`。只将这块板的横轴与邻图共享时，
先在分面网格中放开横向范围（`facet_scales("free_x")` 或
`FacetScales::FreeX`）。空交叉和整组都不能代替单板轴。Full 配方换绑后按原键
重新定位。

#### 命名、预留、轨道与对齐

放置面板或用 `reserve` 预留空间时传入 `name=`。名称与其数字锚点选择同一完整
占用范围；`name_panel(row, column, name)` 给已有面板命名，`slots()` 查看
网格。替换已填槽位须显式传 `overwrite=True`。Rust 用
`panel_named(name, item)`、`set_panel_named(name, item)` 与
`reserve(row, column, (min_width, min_height))`；文字面板直接把原生
`TextPanel` 传给 `panel`。科学引用用 `PanelPath::panel_named`（Python
`PanelPath.root().panel(name)`）选择具名锚点。

```python
from lichtung_plot import Canvas, line

trend = line(x=[0, 5, 20], y=[1, 2, 3])
page = Canvas.grid(1, 2).panel(0, 0, trend, name="overview")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Retained observations.")
```

用 `layout.TrackSize` 声明 Canvas 轨道：`natural()` 跟随内容需求且不吸收余量，
`fixed(css_px)` 保持精确尺寸，`weight(w)` 保留内容偏好并只分配其他负担后的
余量，`minmax(min_px, max_px)` 约束内容轨上下界，`aspect(opposite_index,
width_per_height)` 从单一对轴轨道精确确定当前轨道（列宽为对轴行落定高度乘比例，
行高为对轴列落定宽度除比例）。只使用该单一对轴轨道，不含间隙与边槽；比例须有限
且为正，声明时校验对轴索引处于 Canvas 形状内。比例轨与固定轨一样精确，不随内容
增长也不吸收余量。声明是不可变原生值，设置与清除返回同一 Canvas。

```python
from lichtung_plot import Canvas
from lichtung_plot.layout import TrackSize

tracks = (Canvas.grid(2, 2)
    .column_track(0, TrackSize.weight(1))
    .column_track(1, TrackSize.weight(3))
    .row_track(0, TrackSize.fixed(80))
    .row_track(1, TrackSize.minmax(40, 160)))

assert tracks.get_column_track(1) == TrackSize.weight(3)
tracks.clear_row_track(0)  # restore ordinary allocation
```

Rust 使用同一套 `TrackSize` 工厂与消费式 Canvas 方法；配方捕获拒绝无法表示的
声明。

Python 用 `Canvas.align("x", ["upper", "lower"], box="plot_area", edges="both")`，
Rust 用 `Canvas::align(AxisRef::X, ["upper", "lower"])?`，对齐同一 Canvas
层级上直接兄弟 Plot 的实际科学绘图区两端。Python `edges` 还接受 `"start"`、
`"end"`、`"center"` 与 `"baseline"`；起边和末边使用物理 CSS 左／右或上／下，
不随科学轴反向改变。面板选择器接受名称、`(row, column)` 锚点或 `PanelPath`。
`alignments()` 按声明顺序读回不可变 `layout.AlignmentGroup`（`axis`、规范
`panels`、`box`、`edges`），`clear_alignments()` 与
`clear_alignment(axis)` 返回同一 Canvas。对齐只改变几何，各成员保留自己的科学域、
刻度、变换与标签，`range_group`／`scale_group` 仍执行科学检查。Python `box`
接受 `"plot_area"` 或 `"allocated"`，对应 `AlignmentBox::PlotArea` 与
`AlignmentBox::Allocated`；allocated 对齐直接已填充网格锚点或自由面板获得的框，
包括文字、元素、坐标轴、图片和嵌套 Canvas；plot_area 要求具有单一直接科学绘图区
的兄弟 Plot。非法选项、选择器、重复地址、少于两个成员、跨层目标以及非 Plot 的
plot_area 目标都会报错且不改变 Canvas。

Rust 用 `AlignmentOptions::allocated` 对齐分配给面板的框。例如，让同一 Canvas
上的文字面板与图表左右边缘一致：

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

两个面板在各自原分配范围内采用共同水平区间，文字按该宽度换行。Start 或 End 只
移动所选边缘，Center 匹配中点。可选同一 Canvas 上已填充的网格锚点或自由面板，
包括作为整体的嵌套 Canvas。`RectRef::panel` 报告结果；网格单元和手写自由矩形
保留原边界，硬最小值无法容纳时布局失败。对兄弟 Plot，`Canvas::align` 在结果
面板内对齐其科学绘图区。`group.get_box()` 报告声明目标是
`AlignmentBox::Allocated` 还是默认 `AlignmentBox::PlotArea`，Python 通过
`AlignmentGroup.box` 读回。

要对齐公式与较小标签的首行文字基线，在 Y 轴上对齐它们的首行基线：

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

`TextPanel` 有标题行时用标题首行，否则用正文首行。具有真实水平文字基线的本地
文字元素和响应组也可加入同一对齐。每个面板保留在分配宽度下选定的行；各框可从
不同高度开始，边或中心约束仍可同时生效。缺少或倾斜基线、或选定内容无法容纳在原框
时布局失败。`clear_alignment(&AxisRef::Y)` 清除所有 Y 对齐并保留 X 对齐。Python
`edges="baseline"` 映射到同一原生模式，且从不隐式改用 allocated 框：X、
`"plot_area"` 以及没有真实水平基线的成员都由原生层拒绝。

#### 板标签、重复轴收集与布局报告

`PanelTagSequence` 用 `lower_alpha`、`upper_alpha`、`decimal`、
`lower_roman` 与 `upper_roman` 工厂描述自动板标识；前缀、后缀、一基起始值、
阅读方向及嵌套策略均为不可变 Python 值。`Canvas.auto_panel_tags(sequence)`
设置规则，`get_auto_panel_tags()` 读回，传 `None` 清除。
`Canvas.collect_axes(policy)` 与 `Canvas.collect_axis_titles(policy)` 接受
`"none"`、`"x"`、`"y"`、`"both"` 或 `CollectAxes` 成员，并有对应 getter。
`LayoutReport` 通过 `LayoutNode.panel_tag` 暴露实际标签，并以 `axis`、
`kind`、`owner`、`members` 组成的 `AxisCollection` 报告实际连接的省略组。
Full 与 Layout 配方保留自动序列和收集策略；Style 不替换它们。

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

从定稿读取面板实际分配框：

```python
from lichtung_plot.layout import RectRef

out = page.render()
report = out.layout_report()
area = report.rect(RectRef.plot_area("overview"))
notes_box = report.rect(RectRef.panel("notes"))
```

报告使用输出左上原点的 CSS 像素。`grid_cells` 区分普通空格、预留、待填模板槽、
内容锚和覆盖格。`RectRef.slot(row, column, *, owner=None)` 选择未填预留或空槽的
完整占用框，默认根网格，可通过 `PanelPath`、`(row, column)` 或面板名绑定嵌套
拥有者；Rust 用 `RectRef::slot(row, column).slot_owner(owner)?`。
`paint_order` 与 `boundaries` 描述真实闭合绘制批次及稳定相邻间隙。Rust 通过
`out.layout_report()?.rect(&RectRef::plot_area("overview"))?` 读取同一几何。
读取已有报告不再执行科学准备或布局。

#### 自由、切分与嵌套 Canvas

插入前先配置精确类型的子图。Canvas 克隆共享不可变放置，直到编辑分离；未改变的
载荷仍共享，但不会与外部子图形成实时别名。需要借用式、失败安全编辑时，使用
`place_panel(row, column, row_span, column_span, item, overwrite)`；出错后
Canvas 仍可用，也不会复制未共享的不断增长的拥有者集合。导出借用配置，每次都重新
渲染。

`Canvas.split(*, x_cuts=(), y_cuts=())` 创建带显式切线的普通 Canvas 网格：
切线为有序 `Sequence`，元素是 CSS 像素数（不含 bool）或
`layout.PositionComponent` 值（`fraction(f)`、`percent(v)`、`px(v)` 或
`PositionComponent(fraction, offset)`），按声明顺序保留 CSS 像素与显式比例。
`get_x_cuts()` 与 `get_y_cuts()` 返回 `PositionComponent`，由
`get_fraction()` 与 `get_offset()` 读取声明。切分画布沿用 `Canvas.grid`
的主题、面板、复制、覆盖和间距规则；无效切线报错，不排序或忽略。Full 与 Layout
配方拒绝切分画布（包括携带切线的放置与组合计划），Style 捕获与 `apply_style`
保留已声明切线。

`Canvas.free()` 创建无网格画布。用 `canvas.panel(item, *, rect, name=None)`
按裸分数 `(left, top, width, height)`、`LayoutRect.fraction(...)` 或
`.pixels(...)` 放置，也可用
`canvas.panel(item, *, at=... | box=..., name=None)`。`at` 接受 CSS 像素点
或 `PlacePoint`；`box` 接受 CSS 像素矩形、`RectRef` 或 `BoxTarget`。
两者沿用 `Placement` 的真实参数（`fit`、`position`、`anchor`、`width`、
`height`、`boundary`、`projection_from`、`x_axis`、`y_axis` 与
`image_rendering`）。完整 `Placement` 用
`canvas.panel(placement, name=...)` 登记；`rect`、`at`、`box` 与完整
`Placement` 互斥，重复目标或冲突选项会拒绝。`free_panels()` 按当前绘制顺序
返回自由项，带规范 `PanelPath`、可选名称和可选声明 `LayoutRect`（放置自由项
为 `None`）；`get_rect(path)` 读取声明，`set_rect(path, new_rect)` 对
LayoutRect 声明返回同一画布。`move_free_panels(targets, /, *, before=None,
after=None, to=None)` 按稳定绘制顺序重排直接自由项；
`remove_free_panels(targets, /)` 原子删除且不复用规范身份；
`replace_free_panel(path, item, /)` 替换内容或完整 `Placement`，保留规范路径、
名称与声明，并使旧元素引用失效。目标可为单个 `PanelPath` 或名称，或可迭代对象；
`before`／`after` 指向自由项，`to` 为 `"above"` 或 `"below"`。三者
都返回同一画布；重复、跨层、依赖或过期失败不提交任何变更。有名与无名自由项可与
网格和切分画布并用；`Output.layout_report()` 中的 `RectRef.panel(path)` 给出
冻结实测 `Rect`，不是作者声明的矩形。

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
board.remove_free_panels("right")                # 释放 right 的回调根
```

`canvas.subgrid(row, column, child, *, row_span=1, column_span=1)` 在网格锚点
放入嵌套 Canvas 并返回原画布；`canvas.panel` 也以与 Plot 相同的网格、跨度、
按名覆盖和自由矩形形式接受子 Canvas（拒绝图片选项）。插入时捕获子画布当时的
声明、回调与投影根，不保留活别名；复制、覆盖、失败与重入编辑保持独立与原子性，
冻结输出只保留生效的自定义投影根。在 `LayoutReport.rect`、`Output.text_metrics`、
`PickFrame.project`／`unproject` 与拾取命中中使用完整带前缀的 `PanelPath`，
同级子网格可复用局部名称。嵌套预留槽或空槽用
`RectRef.slot(row, column, *, owner=None)` 绑定所属子网格（默认根网格，也接受
`PanelPath`、`(row, column)` 或面板名，包括规范自由项路径），并可直接传给
`LayoutReport.rect`、`Placement(..., slot=/box=)`、
`Canvas.panel(Placement)` 与 `Output.compose`。嵌套 Canvas 各级支持独立轴、
借用轴、Plot `GridLines` 和本地 `Element` 边轨组件、固定图像与冻结内容，沿用
同一原生管线。单步借用名称只在声明所在层级解析，绝不回退到外层 Canvas；向下跨级
借用须使用多步 `PanelPath`。嵌套固定图像与冻结内容保留自己的画框，不把内部轴或
投影变成外层 Canvas 的图层。

### 表格

手写表的 `cell(row, column)` 从零定位正文。表头只改变显示文字，列键仍是原列
序号。下面先给一个计数加底色并保留其来源，再用独立观测补上另一个缺失计数：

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

两项绑定都必须提供：`rows` 按原位置给值，`cell` 单独给 `(1, 1)` 替换值。
只改显示文字时，对已有单元用 `old.copy_with(display="pending")`；`display=None`
恢复按当前值格式化。`Table.empty(rows, columns)` 留出空位，先以 `set_cell`
放入真实单元，之后才可用 `set_cell_value` 改值。

命名表用 `columns` 选出要显示的字段。这里 `id` 只提供行身份；二月行顺序反转后，
显示覆盖仍跟随 ID 10 和原列键 `cost`，新金额保留小数末尾的零：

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

### 图片、已有定稿与合成

把固定图像与科学图排在同一 Canvas。放置本地素材时固定其资源，包括 SVG 文件实际
引用的本地绘制资源。沿用前面带 `overview` 面板的 `trend`，在当前目录准备
`sample.png`，后面的合成示例还需要 `logo.png`：

```python
from lichtung_plot.composition import ImageAsset

photo = ImageAsset.from_path("sample.png")
figure = Canvas.grid(1, 2).panel(0, 0, trend)
figure.panel(0, 1, photo, width=320, height=180,
             fit="cover", position="bottom")
# 已有 Output 也可以直接传给 panel。
```

Rust 的 `panel` 接收相同素材；从 `composition` 使用
`PanelImage::new("sample.png").size(320., 180.).fit(ObjectFit::Cover).position(ObjectPosition::bottom())`。
同时指定两边即固定画框；只指定一边按固有比例补齐另一边，两边都省略时使用实际分配。
PNG 的固有尺寸是像素尺寸，SVG `viewBox` 只给比例。320×240 图片装入 320×180 框时，
contain 将完整图片缩为 240×180 并居中；cover 配合 bottom 保持 320×240，只裁去
顶部 60 像素。其余模式为 fill、none 和 scale-down。
`image_rendering="crisp-edges"` 使直接 PNG 采样使用最近邻。

已有定稿 `Output` 保留其视口及文字几何。作为固定内容放置时（包括位于嵌套 Canvas
内），不把旧图内部轴或投影变成新 Canvas 的科学层。嵌套固定图像与冻结内容沿用相同
装框、裁剪与拾取约定。SVG 可以保留文字，轮廓 SVG 和 PNG 共用冻结字形。外来 SVG
文字实际选用的替代字体可通过 `out.image_font_substitutions()` 读回。设备无法
忠实转换的色彩或效果，在请求该输出时报告。

基图只需定稿一次，再把独立准备的内容放入预留框，或插入闭合绘制间隙：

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

同一个点在图中出现多次时，把图本身作为基图并调用 `render_for_picking()`，
就能分辨点中了哪一份。用 `frame.output` 保存所查询的同一张图版。这里把原行 904
的点另放一份在左上角：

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

基图的放置编号为 `None`。新增项按声明顺序从零编号，跨 `then` 步骤连续计数，
即使插到先前某项背后也不改编号。命中顺序取决于可见画序。整张冻结输出能遮住下层
点，但不提供原行身份；要保留某点身份，请放置它的引用或已捕获 `DrawnElement`。
Rust 使用 `plan.render_for_picking()?` 与 `hit.placement_index()`。

`Text` 和 `TextPanel` 也可直接放置，无需包装 Canvas。`Text` 只使用正文角色，
`TextPanel` 保留标题与正文。独立单段文字保留 TextPanel 自身正文内边距，不借用
Canvas 外层 `root_padding`。`box` 未显式给 `fit` 时按目标约束重排正文；
显式 `fit` 先按自然视口布局，再整体缩放。

```python
from lichtung_plot import Text
from lichtung_plot.layout import TextPanel

plate = out.compose([
    Placement(Text("Recheck 2"), at=(24, 16)),
    Placement(TextPanel("Note", "Wrapped body text"), box=(24, 44, 160, 72)),
    Placement(TextPanel("Scaled", "Body"), box=(24, 132, 80, 30), fit="contain"),
])
```

Rust 使用 `Placement::at(&Text::new("Recheck 2"), point)?` 与
`Placement::boxed(&TextPanel::new("Note", "Body")?, frame)?`；`compose` 基图也
直接接收文字。

`Placement(..., projection_from=path)` 借用链首基图上的具名冻结面板；显式传入
`projection_from=(src_out, path)`（Rust `.projection_from((&src_out, path))`）
可使用另一份 `Output` 的真实面板投影。供方的实际绘图区、方向、尺度、断区、类别与
时间映射只用于准备新增的 `Element`／`Layer` 或 `read_element` `Primary`
层，不复制旧表、不重新渲染供方，也不执行该声明的私有尺度、标题或定位器。供方与
目标面板路径独立解析，包括同名根级和子级面板。扁平 `ImageAsset` 基图可用明确
框或点接收新声明；目标 `PlacePoint.project` 和矩形引用仍只解析到链首基图。
作者声明的数据轴绑定会在准备前按供方冻结的数值、精确时间或类别轴类型及原类别键
校验：不匹配或未知的现存键在准备前拒绝，本来就缺失的观测仍可跳过，仅用一轴的角色
只校验实际使用的轴。被选供方面板所需的回调由放置或持有者保活，冻结输出和
Composite 释放未使用的外部根。固定图片、文字、Plot、Canvas 和冻结片段拒绝
`projection_from`。配方中 `projection_from = { panel = "survey" }` 借用基图
面板；借用另一份定稿时写
`projection_from = { frozen = { binding = "calibration" }, panel = "reference" }`，
重建时在 `calibration` 下提供该原生 `Output`。PNG 不能提供面板投影。

`Placement(..., x_axis=..., y_axis=...)` 以及模块 `compose`、接收者
`Output`／`Composite`／`Plot`／`Canvas`／`ImageAsset` 的
`compose`、直接 `Canvas.panel(Placement)` 和 `CompositionPlan.then` 中的
放置项，可为冻结内容供方选择实际横纵科学轴，与目标 `PlacePoint.project` 独立。
`x_axis`／`y_axis` 接受 `"x"`／`"y"` 或 `AxisRef`（如
`AxisRef.secondary("top", 0)`）；浮动轴、方向不符、非科学内容及响应组在静态
阶段拒绝。外部 `projection_from=(out, path)` 在构造放置时校验所选供方轴，本地
路径供方在组合时校验。主轴、独立次轴与转换次轴复用供方冻结范围、尺度、方向、断区、
时间／类别映射及转换回调，适用于作者声明的 `Element`／`Layer` 和
`read_element` `Primary` 层，也支持显式作者轴绑定。仅按实际生效的分量轴、
有效数据与覆盖优先级保留所需回调根；被覆盖的默认轴与未选外部供方次轴释放，原
Python 回调异常跨重试与重入组合保持原对象，冻结输出导出不再执行回调。配方把内容
`x_axis` 与 `y_axis` 保存在放置项上，与目标点轴选择分开。

独立 `coordinates.Axis` 与 `Ticks` 可直接放置，无需包装 Canvas，也可作为
`compose(axis, ...)` 的基图并进入接收者 `compose`。它们复用原生轴测量、
刻度与文字规划、独立布局反馈及冻结后的文字／度量读回；精确刻度标签保留结构化
`Text`（含公式与 `alt`）。`at`、`box` 与预留 `slot` 放置支持显式尺寸与
`fit`。捕获时快照声明及回调根：工作期间保活回调，原异常原样传播；冻结后的合成
释放定位器与格式器根，导出与读回不再运行回调。冻结基图中的借用
`Axis.from_panel(...)` 主轴、`AxisRef.secondary(side, index)` 次轴与
`Ticks.major`／`Ticks.minor` 刻度带也可进入 `compose`，按冻结刻度、标签、
说明、映射与次刻度缩放坐标在目标跨度重新测量，不重放供方回调。同侧槽位（包括
隐藏声明）、来源可见性、转换／独立轴方向与断区、精确时间值、自然／最小宽度、
`fit` 缩放及标签重叠拒绝均保留；缺失或不可投影来源报告带地址的诊断。
`GridLines`、浮动轴与独立轴放置配方仍明确拒绝。

```python
from lichtung_plot.coordinates import Axis, Ticks

axis = Axis.bottom(window=(0, 13), title="duration", major=[(0, "start"), (2, "mid"), (13, "end")])
plate = out.compose([
    Placement(axis, at=(15, 16), width=794),
    Placement(Ticks.major(axis), box=(40, 176, 620, 100)),
])
```

独立作者声明的 `Legend::groups`、`LegendGroup`（含色条）、`LegendEntry` 与
`LegendSymbol` 也可直接放置。它们复用原生指南准备、`GuidePanel` 测量、指南
字体检查、键框与透明独立底图，不添加 Canvas 外层留白或伪标题。独立来源使用
Publication；可编辑 Canvas 预留槽放置继承实际父主题。`box` 或槽位放置未显式给
`fit` 时按目标约束重排指南；显式 `fit` 先按自然视口布局再整体缩放。在冻结的
原生 `Output` 基图上，Rust 最终合成还会复制依赖拥有者的指南：
`Placement::at/boxed/in_slot(Legend::shared() | Legend::from_panel(path), ...)`
冻结最终有效图例，不保留或重跑格式器、编辑或构建回调，且不改变基图。
`Legend::shared()` 只复制根 Canvas 的有效 Shared 图例；嵌套 Canvas 的 Shared
图例留在本级。`Legend::from_panel(path)` 按完整规范 Plot 拥有者路径解析嵌套
Canvas 网格与自由面板，涵盖向下跨层路由源、重复挂载、静态插图子面板以及实际
Marginal 区域（选中其所属 Plot 的图例），拒绝非 Plot 拥有者、伪造子路径及缺失或
隐藏图例。新放置复用原生指南测量与 `fit` 重排，硬性适配失败时报错。

按行分面的 Plot 可用整图路径或任一占用分面移动或复制整份合并图例；这些路径是
别名，不能把同一份图例移到两处。热图和蜂群图每个占用分面各有图例，须指定具体
路径，例如
`Legend::from_panel(PanelPath::from("temperatures").facet(("N", "wet")))`。
空交叉不提供图例。移动插图图例时在父面板路径后追加原插图槽号，例如
`Legend::from_panel(PanelPath::from("stations").facet("B").inset(1))`；父图仍
保留自己的图例。

在可编辑 Canvas 上，用 Rust `panel_at` 或 `panel_placement`，或 Python
`Canvas.panel(Placement(...))`（`at`、`box`、预留 `slot`）及
`at=`／`box=` 简写移动整份图例。移动会释放原自动位置并保留源主题、文字角色、
回调与科学域。单图可用
`plot.component(Placement::at(Legend::from_panel(PanelPath::root()), (12., 8.))?)?`
或 Python `plot.component(Legend.from_panel(PanelPath.root()), at=(12., 8.))`
移动自己的图例；每份有效图例只能有一个可编辑目标。按原路径替换网格图会重绑
PerPlot 路由；自由项供方须随路由一起移除，单独替换或移除仍被依赖的供方会原子
失败。Shared 路由属于本级 Canvas。Python `free_panels()` 提供 `name`、
`path` 与 `rect`（浮放项为 `None`）。在冻结基图上，链式 `compose` 每次
复制图例而不重跑格式器或构建回调。扁平 `ImageAsset` 基图拒绝自动路由；配方拒绝
手写或路由图例放置。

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

`PlacePoint.axes(x, y)` 的两个分量可分别来自矩形坐标 `rect.x(f)`／
`rect.y(f)` 或有限 CSS 像素数。混合分量在同一冻结基图报告上解析后统一加一次
可选有符号 CSS 像素偏移；两个固定数等价于 `PlacePoint.xy`。
`PlacePoint.project(point, *, panel=None, x_axis=None, y_axis=None)`（Rust
`PlacePoint::project`）在两维上投影 `DataPosition` 或类型化 `(x, y)`
二元组——有限数值、`str` 类别、`date`、`Timestamp`／带时区 `datetime`
（保留纳秒与 `fold`）、`Duration`／`timedelta` 或显式 `DataCoordinate`
（布尔／整数／浮点／元组原键用 `key`，定位系列用 `key_series`／
`category_series`）——沿冻结基图实际科学面板投影解析后再加
`.offset(dx, dy)`。它也接受混合 `TextCoordinate.data`、
`data_area_fraction` 与 `figure_fraction` 的 `TextPosition`，交给原生
投影；`TextPosition.corner` 会被拒绝。`x_axis`／`y_axis` 可用
`"x"`／`"y"` 或 `AxisRef`（例如
`AxisRef.secondary("top", 0)`）选择非默认科学分量；省略时使用主轴，显式选择
须匹配分量方向且属于科学轴（浮动轴和比例分量被拒绝），只读属性
`.x_axis`／`.y_axis` 返回显式 `AxisRef` 或 `None`。投影使用冻结面板的
实际次轴独立、时间或换算映射，并在 Output 存活期间仅保活所需变换回调。歧义裸值
（布尔、元组、无时区 `datetime`／`LocalTimestamp`、`timedelta64`）抛出
`TypeError` 而不猜测。`projected_target` 返回
`(TextPosition | DataPosition, PanelPath | None)` 或 `None`，
`get_offset()` 读回 `(dx, dy)`。`BoxTarget.corners` 的两个角点走同一路径；
配方捕获保留固定 CSS 像素标量、纯固定 `xy` 点及类型化投影声明
（`project = [x, y]` 或 `project = { x = ..., y = ... }`，非默认轴或同级
`x_axis`／`y_axis` 保存）。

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

Rust 使用 `out.compose([Placement::in_slot(&photo, 0, 1)?])?` 或
`composition::compose(&out, items)?`。Python 单项也可写
`out.compose(photo, slot=(0, 1))`。默认保留原始完整画幅；
`expand_canvas=True` 时，新增可见墨迹可扩大画幅。例如在 (-20, -10) 放置不透明
20×10 图片，原图左上变为新输出中的 (20, 10)。后续放置仍以链首原图为原点，用
`base_origin_in_output` 在两个坐标框之间平移；原布局报告保持不变。

已有 `Composite` 可作为 Canvas 固定内容。要在可编辑版面借预留框浮放，用
`page.panel(Placement(photo, slot=(0, 1)))`（Rust `panel_placement`）；它
不填满预留槽。可编辑自由项也接受原生 Placement 简写
`page.panel(item, at=... | box=..., name=...)` 或完整
`page.panel(Placement(...), name=...)`；目标互斥，每项按规范自由项身份与回调
登记。定稿合成中新加入的独立 Plot 不继承冻结基图主题；编辑期借框遵守正常 Canvas
主题继承。

Composite 的 PNG 发布按链首类型选择默认值：扁平图像底图为 1×，原生基图为 300 DPI。
`comp.output` 暴露完整冻结 Output，其自身 PNG 默认值为 300 DPI。

#### 连接线、枢轴与可编辑声明

`Element.connector(start, end, *, shrink_start_px=0.0, shrink_end_px=0.0, curve=None, arrow=None, stroke=None, name=None)`
在同一布局（或同一挂载图内）的两个独立 `PlacePoint` 目标之间声明连接。端点可
包含投影面板点、矩形参照、混合轴与偏移。`curve` 是投影空间 `CurveShape`，
`arrow` 是 `ArrowStyle`，`stroke` 使用普通局部 `Stroke`／`False`／
`None` 画笔声明。`get_connector()` 返回 `ConnectorSpec`，只读属性 `start`、
`end`、`shrink_start_px`、`shrink_end_px`、`curve` 与 `arrow` 读取
作者参数。`with_endpoints(start, end)`、`with_curve(curve)` 与
`shrink_px(start, end)` 返回保留其余形状与画笔的独立新声明；`.name(...)` 或
构造时 `name=` 设置声明名称。非连接元素返回 `None` 并拒绝这些编辑；非有限或
负缩短长度及非投影曲线以原生 `DataError` 失败。

`Canvas.add_connector(link, *, name=None)` 与
`Plot.add_connector(link, *, name=None)` 把声明挂到所属布局并返回同一拥有者。
它们不占网格单元或自由面板，端点路径相对所属拥有者解析（含分面与插图路径），每个
嵌套 Canvas 保留自己的作用域。用 `elements()` 或 `element_ref()` 配合
`role=ElementRole.CONNECTOR` 和所属 `PanelPath` 查询，用 `read_element`
读取，用 `replace_element(ref, element.with_endpoints(...))` 替换端点，用
`edit_elements` 修改 `stroke`、`arrow` 与 `visible`，用
`remove_elements` 删除。连接声明没有来源行；拾取报告
`ElementRole.CONNECTOR` 且无 `source_rows`。提取出的 `DrawnElement` 仍可
作为普通冻结墨迹放置。

在冻结的原生 `Output` 或 `Composite` 上，
`out.compose(Placement.connector(link, *, boundary=None))` 或混排放置列表按
该基图的实际面板投影解析两端。`Placement.get_connector()` 返回拥有的完整
`Element`（普通放置返回 `None`），保留作者 `PlacePoint` 而非缩端后的屏幕
端点。`Placement.connector` 是专用双目标放置：非连接元素、携带连接声明的普通
`Placement(link, at=/box=/slot=...)` 及额外 transform、尺寸、fit、position、
projection 或轴选项都会拒绝。未知面板、缺失或歧义投影以及不足的缩短长度都会明确
失败。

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

直接放入 Canvas 网格单元或自由面板的 `Layer` 是实挂根，拥有自己的子件；直接
放入的 `Element` 即使来自带数据绑定的闭合 `read_element` 快照，也自身为根。
直接放入的 `Plot` 或 `Drawing` 保留科学层及其 `LayerSlot`（`PRIMARY` 或
新增槽）。Canvas 面板根和挂到 Plot 的边轨或浮放声明使用
`ElementAttachment.PANEL` 或 `ElementAttachment.COMPONENT`，都没有
`LayerSlot`：科学槽只存在于真正的 Plot 科学层。`layer_slot` 为 `None` 并不
表示只读或不可寻址；`element_ref`、`element_info`、`element_properties`、
`read_element` 与编辑入口同样处理这两类树。先用 `panel=` 选面板根，再用
`parent=` 走到子件。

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

`row_id(202)` 选择原始输入源行，而不是 `row_slot` 序号槽，所以只改这一行。
`frozen` 保留旧绘制和片段，而编辑后重新渲染页面才使用新点大小。属性编辑保持
声明身份，因此 `root`、`point` 和 `row` 仍有效。再次挂载闭合读回快照会给
所有插入节点新身份。替换或删除声明／面板会使指向被替换子树的引用失效，而冻结
`Output` 仍解析到原来的声明。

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

科学影像可以自己给出两轴范围。下例影像填满绘图区，`extent` 用数据坐标指定外缘。
第 0 行默认在上方，因此首个像素横跨 x = 11 到 14、y = 2 到 6。将中心投影到页面
即可得到实际位置：

```python
from lichtung_plot import Canvas, Element
from lichtung_plot.elements import PixelData

field = PixelData.scalar([[1., 2.], [3., 4.]], extent=(11., 17., -2., 6.))
tile = Element.image(field)
page = Canvas.grid(1, 1).size(470, 360).panel(0, 0, tile)
frame = page.render_for_picking()
center = frame.project(12.5, 4.)
```

只用 `frame.output.compose(tile, box=(10., 10., 32., 16.))` 可叠放影像。影像在
新框内仍按自身范围定域，透明像素露出底图。要借用图上的投影，请指定
`projection_from`。要放置视口固定的徽标，直接传文件路径或 `ImageAsset`。要让
影像单独成页，用 `Drawing`：

```python
from lichtung_plot import Drawing

small = Drawing().size(32, 16).add(tile).render_for_picking()
assert small.project(12.5, 4.) == (8., 4.)
```

这里影像占满 32 × 16 CSS 像素。若添加标题或侧边组件，请给页面留出空间，影像将
填满剩余绘图区。放置整个 `Drawing` 时页面背景也一同带入。

没有放置级供方选择时，新绑定 `Layer` 可用 `x_axis=`／`y_axis=`（Rust
`Layer::x_axis`／`Layer::y_axis`）选择一条数据轴：该轴借用唯一的原生供方，
另一条可独立训练的轴使用图层自己的观测域。这种单轴选择不同于
`Placement(..., projection_from=...)` 和放置级 `x_axis`／`y_axis`；后者为
被放内容从供方完整投影中选择轴，校验声明域／类别相容性，且不回退到独立训练。
外部 `projection_from=(output, path)` 使用冻结面板的实际绘图区和轴。映射新值
可调用所选变换，但不重建供方或重新生成刻度。

布局挂载与元素编辑保持分离。网格或自由项放置、替换和删除走 Canvas 的面板／自由项
操作；根面板不是自己组内的兄弟。`move_elements` 在同一实际父节点下按原相对
顺序重排兄弟声明；`before`／`after` 要求同一列表内的存活兄弟，
`below`／`above` 表示该列表首尾。成员选择不是结构目标。在 Plot 上，边轨根只能
在边轨间移动，浮件根只能在浮件间移动；两者都不能用科学层作移动锚点。移动保持身份；
替换保留槽位、名称、位置与选项并给新子树新身份；删除让所选子树退役。

#### 复用参考线声明与浮放图层

现有 `guide_horizontal`、`guide_vertical`、`guide_segment`、`guide_line`、
`guide_x_band` 与 `guide_y_band` 每次调用追加一个 Added 单元素层，叶角色为
`REFERENCE_LINE` 或 `REFERENCE_BAND`。`facet=` 保存原始类型化分面地址，
而不是行号或显示位置；单侧 tuple 原键显式使用 `FacetKey.raw(...)` 或
`FacetCell.single(...)`，避免被解释为网格。`target="all"` 显式广播，
`target=path` 或非空路径序列选择实际面板；作为原始键的字面 `"all"` 不同于
广播。参考线声明不创建观测行，拾取也不报告 `source_rows` 或成员键。非法目标在
追加前拒绝，不更改原图。

在回收率测定图中，把 90%–110% 合格区间移到样本下方。第二批样本纵轴范围更窄，
只复用 100% 目标线，由新图的轴重新定位：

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

要连位置、投影选择和已编辑行一起复用，请在编辑后取组件视图。重新附加视图会创建
新引用。它的 `get_placement()` 也能用于已定稿基图。这里 `PanelPath.root()`
选择各目标自己的轴；原浮层移除后，源行 202 的点仍保持新尺寸：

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

同一套原生配方语法服务 Rust、Python 与命令行。捕获实际输入选择与配置，再提供新
观测而不把旧行保存在 TOML 中：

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

Full 配方恢复具体图族与原输入模式；Style 配方转移适用外观而保留目标数据与文字；
Layout 配方保留真实具名槽位与网格策略供之后填充。Rust 对应接口为
`get_recipe`、`get_recipe_with_scope`、`recipe::Bindings` 与 `build_with`；
重建 Full 配方返回实际 `RecipeFigure` 变体。`CompositionPlan` 在自身原生或固定
基图上保留有序放置序列。

路径标签默认沿路径旋转刚性文字。要让轮廓本身弯曲，Python 用
`plot.pathtext(route, "North", bend=True)` 或
`Element.pathtext(route, "North", bend=True)`，Rust 在
`Element::pathtext(...)` 后加 `.bend(true)`。Python 的 `route` 可为
`Path2D` 或实时 `ElementRef`；独立表用
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`。
用 `element.get_path_text().bend` 读取设置。连续弯曲文字需要轮廓 SVG 或 PNG。

Full 配方把该选择保存为 `guide.bend`（默认 `false`），保留原 `Path2D` 或
独立图层的 `x`、`y` 选择（`PathTextCarrier::LayerXY`）；用
`recipe.bindings()` 查看 `build_with` 需要的轨道输入。下次渲染会重新度量路径，
分数站点跟随新长度。对图中已有的线，可用
`Element::pathtext(plot.element_ref("river")?, "North").gap(4.)?`；Full 配方
即使标签先绘制也会把它重新连到重建后的线上，请向重建图重新取得引用。用
`repeat_groups(true)` 标注每个原始连接组，用 `group(key)` 编辑单个标签。

要复用字形，调用 `target.apply_style(&full.style()?)?`（Rust）或
`target.apply_style(full.style())`（Python），也可直接捕获 Style。按具名图层和
组内同一位置匹配路径标签；目标保留自己的文字、路径、方向、站点、弯曲、间距和逐组
编辑，来源路径可以保持未绑定。普通文字元素不能代替路径标签。

要让声明脱离绘图程序使用，创建只含 `day,rain` 两列、数据行为 `1,2` 与
`3,5` 的 `measurements.csv`，再把下面内容存为同目录的 `trend.toml`：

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
lichtung-plot run trend.toml
lichtung-plot run trend.toml --action layout -o layout.json
lichtung-plot fonts check "Noto Sans" --json
```

用 `template line --input-mode xy` 得到带注释的起始声明。省略布局目的地时，原生
报告写入 stdout；图像或布局目的地覆盖只作用于本次调用。CSV、TSV、JSON、NPY、
NPZ 与 Parquet 由原生核心在本地读取。显式替换内存绑定会跳过默认文件及读取选项。
`check` 只验证实际科学输入，不绘图。完整配方语法见仓库
`specs/09_DATA_ADAPTERS.md`。

#### 把面板文字用作路径

下面 Full 配方在源页面位置提取字母 B 的轮廓。修改 `notes` 的正文并重建即可更新
路径：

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

`panel` 选择源页面上的拥有者；这里 `[0,0]` 与 `"notes"` 指向同一格。
图表标题用 `target="title"`，文字面板标题用 `target="text_panel_title"`。带
参数的目标写成表：`target={kind="row_title",row=1}` 选择 Canvas 本身的第二行
（省略 `panel`）；科学面板上的 `target={kind="tick_label",axis="x",index=1}`
选择原始第二个刻度槽，即使轴已反向。

路径沿用 `text_metrics` 的冻结文字与裁剪。在 `text_outline` 中使用
`space="local"` 可把首笔放在原点。目标表也覆盖分面条、注释、图例与通道标尺。
复用已有图中的单个标签时，指向标签本身。例如面板 `trend` 中有名为 `all`
的图层，其首个元素是重复路径标签：

```toml
path = {text_outline={source="sheet", panel="trend", target={kind="element", selector={name="all", role="path_text", element_path=[0], group=[7]}}}}
```

在 `text_outline` 上保留 `panel`。`element_path` 从图层开始，沿嵌套组继续；
图层只拥有一个文字声明时可只用图层名。最多选择一个原始成员：`group=[7]` 使用
数字键，区别于 `group=["7"]`。行标签用 `row_id=42` 或 `row_slot=2`；热图
标签用 `member={kind="cell",row="C",column="A"}`。隐藏标签得到空轮廓；缺失或
歧义地址报错。

#### 复用公式片段的外观

要让第二个标题中的指数着色，先给第一个标题里的公式设样式。接收标题可以有前缀和
额外下标：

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

`target.apply_style(projected)` 结果相同。Rust、ndarray 和 Polars 用
`model.get_recipe_with_scope(PlotRecipeScope::Style)?` 或
`model.get_recipe()?.style()?`，再调用
`let target = target.apply_style(&style)?;`。Style 配方把颜色记录在
`plot.title.fragments` 的 `"scripts.superscript.math"` 键下，只替换匹配公式
的局部样式，保留接收方的措辞、说明和公式来源。

每条请求路径必须在两个文本中都唯一对应一个片段，未设样式片段也计数。若两个指数
都匹配，整次编辑失败，目标保持原外观。实际内联修改会清除原块的 `markup_source`
和来源范围；应用相同内联样式或只改块布局时保留它们。

#### 复用轴文字外观，保留刻度位置

下面同一份下划线应用到目标的非空刻度 `v` 与顶部标题 `s`；位置 2 的空刻度和
顶部轴限保持不变：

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

每个主轴上的全部非空精确标签在来源中须共用一种外观，接收标签须含所需片段。样式
保留目标的刻度位置、顺序、反转与主刻度策略。浮动轴和局部轴上的独立刻度列表只接
字符串；`SecondaryAxis.ticks` 接受字符串或 `Text`（完整配方仍拒绝非字面富文本
次刻度），`SecondaryAxis.independent` 接受匹配的数值或时间 `limits` 并按原类型
读回 `.window`。轴标题接受字符串或 `Text`；`SecondaryAxis.label` 返回
`Text` 或 `None`。

次轴按侧别、该侧序号和模式（独立或转换）匹配，浮动轴按 `name` 匹配，
`axis_in` 编辑按原选择器匹配。数值说明保留措辞与字面单位；要给片段设样式，在
接收方使用 `NumericExplanation.text(...)` 提供作者文字。自动说明只接受块级外观。
这些规则同样适用于 ndarray 与 Polars 的 `apply_style` 及
`model.get_recipe().style()`。

#### 分别复用整层图例和逐点标签的外观

下划线应用到 `k`，即整个系列键；颜色和透明度应用到点标签组。目标仍把 `term`
按公式读取，并保持第二个点无标签：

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

`labels_at` 只转移组布局、颜色和透明度。接收方保留自己的字段选择器、语法、行 ID、
缺失项、富文本和单项编辑，仍可从同一张表绑定另一列。ndarray 和 Polars 的
`apply_style` 也如此。折线图上 `point_layer(legend_label=...)` 命名附加点，
`labels_at=` 绑定其行；字面 `labels=` 不能接收 `labels_at` 样式。叠加层的
`key=` 优先于继承的 `series_key`。按名称（无名时用原生槽）和类型匹配附加层，
附加点按声明顺序匹配。指南标题需要匹配的映射，例如 `point_size_label` 对应
`point_size`。

#### 按声明顺序复用面板标注样式

第二条标注获得下划线，保留接收方公式 `k` 及其左下位置。隐藏标注仍计入序号：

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

热图标注按整缺值行的原键匹配，即使声明顺序不同；瀑布图名称按 `base` 与
`terminal` 匹配，接收方用 `total_labels` 设置两个名称，名称的内联样式在格式化
数字之前结束。

#### 复用原生标注和整层标签编辑的外观

下划线应用到具名图层中的 `v` 与现有显示编辑中的 `k`。标注仍在 `(1.6, 3.5)`；
清除显示编辑后第一个点露出 `east`，第二个保留自己的编辑 `peak`：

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

原生文字按图层名（无名时用槽）和声明路径匹配，包含组下标与标记 `symbol`。替换
必需文字会更新声明。可清除单独的 `font_size` 以露出块字号，但不能清除必需文字
本身。整标签样式要求接收方存在整标签编辑；一列数据或单个已编辑行不能提供。
Full 配方保留数据方向端点；Style 保留接收方方向，包括折线点层在新
`label_layout` 会遮蔽时保留的 `label_text_layout`。

#### 直接编写的声明

直接编写的二维声明（`Drawing`、`Layer`、`Element`、`Path2D`、`Polygon`、
`MultiPolygon`、`Geometry2D`、`PixelData`、有向多圈圆弧与 `CurveShape`
连接）及适配器 `LayerAdapter` 可直接放入 `Plot::add`／`add_with`、
`Canvas::panel` 与 `Output::compose`。`Plot::overlay` 支持按原始键 `facet`、
`target="all"` 广播、仅在被叠加图自身表中解析的 `split`、`axis_in` 与独立
次轴（`y_axis="right"`）。通过 `element_ref`、`read_element`、
`element_properties`、`edit_elements` 与同帧 `render_for_picking()`
（`PickFrame`）读取和原子编辑已声明元素。通过
`output.drawn_element(ref)`（含 `row_id`、`row_slot`、`group`、
`member` 引用）或 `select_drawn(selector)`（`DrawnSelector`，在
`Output` 与 `Composite` 上均可用，支持 `panel`、`slot`、`name`、
`role`、`side`、`axis`、`element_path` 以及互斥的
`row_id`／`row_slot`／`group`／`member` 筛选）提取冻结裁剪片段
（`DrawnElement`）且不重跑回调；合成配方支持无环 `[sources.<name>]` 图、
`drawn = { source, selector }` 与直接 `frozen = { binding }` 片段绑定，导出
时拒绝不可移植回调。

在原生 Rust、ndarray 和 Polars 中，散点图与普通折线图可调用
`plot.series_key(LayerKey::Label(Text::new("Fit")))`，由
`get_series_key()` 借用设置。`host.overlay(model)` 继承；
`host.overlay_with(model, Overlay::default().key(LayerKey::Auto))` 只为该次
叠加复位。`LayerKey` 与 `Overlay` 位于 `elements`。

例如，放置 `Element::text(Text::math(r"\frac{11}{23}"))` 可在目标位置排出新
分式。要复用已渲染分式，把提取的 `DrawnElement` 传给 `Element::frozen`；即使
之后编辑源元素，片段仍保留原字形和分数线。
