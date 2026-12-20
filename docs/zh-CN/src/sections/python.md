<a id="python"></a>
## Python：普通输入、精确图族与可复用输出

[English](../en/index.html#python)

从一组测量值、一个 NumPy 数组或一张数据表开始。在[25 个图族](#families)中
选择合适的图形，加上标签，再导出图片。同一段代码既能生成预览，也能输出定稿。
使用 CPython 3.10 或更新版本，详见[安装](#installation)。

面板命名、坐标轴格式和图例摆放的示例见 `bindings/python/REFERENCE.md`。
编辑器会根据当前图形的类型提示可用选项。

先用三次观测画一条折线。将以下代码保存为 `trend.py`，在安装包的环境中运行
`python trend.py`，然后用浏览器打开当前目录中的 `trend.svg`。

```python
from lichtung_plot import line

trend = line(x=[0, 5, 20], y=[1, 2, 3]).title("Response over time")
out = trend.svg("trend.svg")
out.pdf("trend.pdf")
```

在 uv 项目中用 `uv run python trend.py`。PDF 复用 SVG 导出时返回的定稿。
更多格式和动画示例见[输出](#output)。

### 选择变量

可以使用 Python 原生 list／tuple、NumPy 数组（含 MaskedArray）、
pandas DataFrame／Series 和 eager Polars DataFrame／Series。Pint、Astropy、
Pint-Pandas 及 PyArrow 用法见[从表格读取测量值](#data)。这些库均为可选依赖。
使用 Polars 无需安装 PyArrow。在构造函数及独立来源加变量的调用中，`data` 是唯一位置参数，
科学字段使用关键字；直接变量与来源选择器可以混用。

`col[key]` 选择一个变量；`cols[...]` 选择非空有序集合，即使集合只有一列也仍是集合。
裸 list／tuple 一律表示数据，不表示选择器集合。NumPy 来源的整数表示位置；
pandas 使用完整、精确的原始标签，包括合法的非字符串键，整数键不会被重新解释为位置。
带符号步长切片按逻辑列位置选择，越界边界报错而不是裁剪。
展示标签和别名不会替换查询身份或科学成员关系。

支持的原始数值类型保留 null 槽位；bool 不是数值观测。NumPy MaskedArray 的 true mask
表示缺失。pandas object 列只允许字符串／null 分类，不是任意对象转换通道。
日期、带时区的 datetime 与时长作为精确时间坐标绑定；无时区 datetime（包括 NumPy
`datetime64`）会被拒绝，不会被指派时区。decimal 或嵌套值须先在上游显式投影。
表中未绑定的字段不会仅因存在于来源中就被导入。

每次绑定都会快照其所绑定的槽位。保留的主 `data` 可供后续 `.hue("condition")` 等显式编辑
重新查询，但不会刷新旧坐标。直接 Series 不会隐式安装父表；
独立 `data=None` 只允许直接输入，绝不回退到主来源。

### 拥有者、配置值与渲染操作

Plot 和 Canvas 的配置方法修改并返回同一个拥有者。`.copy()` 得到独立配置，
不是重新读取观测。Canvas 插入时捕获 Plot 当时的原生配置及回调根引用，
不保留外部 Python Plot 对象；随后修改该 Plot 不影响已插入面板。

`Canvas.split(*, x_cuts=(), y_cuts=())` 创建带显式分轴切线的普通 `Canvas` 网格：
切线为有序 `Sequence`，元素是 CSS 像素数（不含 bool）或 `layout.PositionComponent`
值（`fraction(f)`、`percent(v)`、`px(v)` 或 `PositionComponent(fraction, offset)`），
并保留声明顺序中的 CSS 像素与显式比例。`get_x_cuts()`／`get_y_cuts()` 返回
`PositionComponent`，由 `get_fraction()`／`get_offset()` 读取声明。split canvas
的默认主题、面板、copy、overwrite 及网格间距规则与 `Canvas.grid` 相同；无效切线
直接失败，不会被排序或忽略。与普通 grid 不同，Full 与 Layout 配方捕获拒绝 split
canvas（包括携带切线的 placement 与 composition plan）；Style 捕获与 `apply_style`
则保留已声明的切线。

`Canvas.free()` 创建无网格画布；用 `canvas.panel(item, *, rect, name=None)`
放置面板，`rect` 可为父内容框比例四元组或 `layout.LayoutRect.fraction(...)`／
`.pixels(...)`，也可使用原生 `Placement` 简写
`canvas.panel(item, *, at=… | box=…, name=None)`。`at` 接裸 CSS 像素点或
`PlacePoint`；`box` 接 CSS 像素 `(left, top, width, height)` 矩形、`RectRef` 或
`BoxTarget`。两者沿用 `Placement` 的真实放置参数（`fit`、`position`、`anchor`、
`width`、`height`、`boundary`、`projection_from`、`x_axis`、`y_axis` 与
`image_rendering`）。完整 `Placement` 用 `canvas.panel(placement, name=...)` 登记；
`rect`、`at`、`box` 与完整 `Placement` 四者互斥，重复目标或冲突选项即使显式给出
默认值也会拒绝。`free_panels()` 按当前绘制顺序返回带有真实 `PanelPath`、可选名称和可选声明
`LayoutRect`（placement 自由项为 `None`）的自由项；`get_rect(path)` 读取声明，`set_rect(path, new_rect)` 对 LayoutRect 声明返回原
Canvas。`move_free_panels(targets, /, *, before=None, after=None, to=None)` 按稳定
绘制顺序重排直接自由板，`remove_free_panels(targets, /)` 原子删除直接自由板且
不复用规范身份，`replace_free_panel(path, item, /)` 替换单个自由板内容或完整
`Placement` 声明但保留规范路径、名称与声明，并使旧元素引用失效。目标可为单个
`PanelPath`／名称或可迭代对象；`before`／`after` 指向自由板，`to` 为
`"above"`／`"below"`。三者均返回原 Canvas；重复、跨层级、依赖或过期失败不提交
任何变更，回调根按规范拥有者路径同步：受影响根立即释放，未触及兄弟与保留快照继续存活。
有名与无名自由板可与 grid／split 同画面使用；`Output.layout_report()` 中
`RectRef.panel(path)` 给出冻结实测的 `Rect`，区别于作者声明的矩形。原网格面板调用、
具名模板和图片选项保持不变，混用或非法输入会明确报错。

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
board.replace_free_panel("left", updated_plot)  # 保留路径、名称和声明矩形
board.replace_free_panel("mark", Placement(badge, at=(20, 20)))
board.remove_free_panels("right")                # 释放 right 的回调根
```

`canvas.subgrid(row, column, child, *, row_span=1, column_span=1)` 在网格锚点
放入嵌套 `Canvas` 并返回原画布；`canvas.panel` 也以与 `Plot` 相同的网格、跨度、
按名覆盖和自由 `rect` 形式接受子 `Canvas`（拒绝图片选项）。插入时捕获子画布
当时的真实声明、回调根与 projection roots，不保留活别名；复制、覆盖释放、GC、
重入与失败均保持独立与原子性，冻结输出只保留生效的自定义 projection roots。
在 `LayoutReport.rect`、`Output.text_metrics`、`PickFrame.project`／
`unproject` 与拾取命中中使用完整带前缀的 `PanelPath`，同级子网格可复用相同
局部名称。嵌套预留槽或待填槽使用 `RectRef.slot(row, column, *, owner=None)`
绑定所属子网格（默认根网格，支持 `PanelPath`、`(row, column)` 或面板名，
含规范自由板路径），并可直接传入 `LayoutReport.rect`、
`Placement(..., slot=/box=)`、`Canvas.panel(Placement)` 与 `Output.compose`。
嵌套 Canvas 各级支持独立轴、借用轴、Plot `GridLines` 与本地 `Element` 边轨组件、
固定图像与冻结内容，沿用同一原生管线。单步借用名称只在声明所在层级解析，绝不回退到外层
Canvas；向下跨级借用须使用多步 `PanelPath`。嵌套固定图像与冻结内容保留
自身画框，不把旧图内部轴或投影变成外层 Canvas 的图层。共享嵌套 Canvas
契约与其余明确拒绝项见 `specs/05_LAYOUT_SYSTEM.md`。

`plot.inset(child, *, rect, facet=None, target=None, connectors=False, source_window=None)` 将子图 `Plot` 快照到本图最终科学绘图区内，并返回原父 `Plot`。裸 `(left, top, width, height)` 四元组为父绘图区比例；固定 CSS 像素须传 `layout.LayoutRect.pixels(...)`（也可用 `LayoutRect.fraction(...)`）。分面父图必须显式传 `facet`（一个字面原始或交叉分面键；`facet="all"` 只匹配名为 `"all"` 的字面键，绝不广播）或 `target`（`"all"` 广播、单个 `PanelPath`、`PanelSelection` 或 `PanelPath` 序列）；两关键字互斥，显式目标须指向真实占用面板，配方导出尚不支持插图。Matrix 和 Marginal 可作为插图子图。要在复合图内部放置插图，给 `target` 传一个或多个实际区域路径，例如 `PanelPath.root().marginal(MarginalRegion.RIGHT)`。各区域使用自己的最终绘图区和同一个原始插图槽号。`connectors=True` 将源区域边框连到插图；省略 `source_window` 时，仅在父子两轴确实对应的情况下由原生基础从子图当次实际窗推断父图标框。传入 `coordinates.AxisWindow2D(x=(lo, hi), y=(lo, hi))` 作为 `source_window`，在父图数据坐标中标出明确区域且不改子图窗口；其数值／日期／时刻／时长端点的有类型解析、只读 `x`/`y` 回读与校验复用原生轴值逻辑（保留纳秒、时区元数据与 fold）。每个被选中的子图位于 `PanelPath.root().facet(key).inset(index)`（单面板父图为 `PanelPath.root().inset(index)`），递归嵌套按声明顺序追加 `.inset(...)`；广播在每个占用面板挂载独立实例，`PanelPath.inset(index)` 按现有非负整数协议接受 `SupportsIndex`。子图文字度量／轮廓、元素发现／读回／编辑、投影、拾取、嵌套与重复挂载均通过各自真实 `PanelPath` 解析。插入时先在任意 rect／target 转换与 `PanelSelection` 解析（可能重入并编辑父图）之前快照接收图，并快照子图配置及回调／投影根而不保留外部子 `Plot` 对象；各板编辑与 GC 只回收自身实例根，替换分面布局时从保留的基础子图根重建并释放旧编辑根，仅重排显示顺序时保留现有编辑，嵌套 Canvas 与重复挂载分别克隆带前缀的独立根，过期提交原子失败，原 Python 异常原样传播，冻结输出只保留生效自定义投影根。

分面地址使用 `layout` 中共享的仅层级模型：`FacetKey.raw(key)` 把完整原始键（包括元组）保留为单个层级，`FacetKey.nested(*levels)` 组合至少两个原始或总计层级，`FacetMargin.total()` 选择与字面值 `"all"` 不同的汇总总计。`FacetCell.single(level)` 与 `FacetCell.grid(row, column)` 构造地址；`.single_level`／`.grid_levels` 读取 `FacetKey` 值，回调短借 `FacetCellView` 返回同型键。相等与哈希按原生类型保留 `True`、`1`、`1.0`、`-0.0` 与 `0.0` 的区别。`PanelPath.facet` 接受单个键、`FacetKey` 或 `FacetCell`、显式行列实参（位置或 `row=`／`column=` 关键字），或运行时一元／二元地址元组；二元元组是网格地址，单侧原 tuple 键须用 `FacetCell.single(...)`／`FacetKey.raw(...)`。overlay、`source_view`、参考线、显著性与路径共用该校验；字面 `"all"` 仍是原始键，`target="all"` 才是广播。旧的 `FacetCell.get_single()`／`get_grid()` 读取方法已移除。

用 `p.facet_grid("site", "season").facet_empty("keep")` 保留已有层级之间的空交叉，
例如用 `p.text_annotation(TextPosition.axes(0.5, 0.5), "无样本", facet=("S", "dry"))`
在板心标注。比例坐标从左下角起算。空板可以设主题、明确放置相对文字，但没有数据轴。
默认策略为 `"drop"`；`Plot` 与 `Faceted` 均以 `get_facet_empty()` 读回该策略，
独立根通过 `Faceted.facet_empty("drop" | "keep")` 设置并返回同一接收者。

### 按分面观测作图

`facet_map` 从表或数组构造 `Faceted`。用局部名称到来源选择器的映射声明函数需要的列。
例如，按站点绘制质量与时间的关系，再按地区汇总：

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

每个实板接收只读的 `data.PanelData`。`s.data` 只提供明选字段（`numeric`、`category`、
`boolean`、`id`）；`s.slots` 是母观测槽，`s.source_rows` 是已绑定的观测标识。直接向构造
函数传入原生列可以保留这层关系。重绑标识会重建有关子图，出图和重排不会重启画法。

`page.map_facets(draw, target=selection, mode="overlay")` 追加层，`"replace"` 替换子图。
一批中途失败时，先前的子图仍可用。`facet_margins(over=..., mode="independent", draw=...)`
只合并点名的维度，默认 `"nested"` 同时合并其内层维度。`facet_shrink(False)` 将相同科学量
的原始测量值纳入位置域训练。函数画法仅在当前进程内使用。

图已按行分面时，`plot.map_facets(lp.scatter)` 可直接用已绑定的 X、Y 角色
生成新的分面根。传入 `draw_options={"y": "mass"}` 时，只从表中读取新选的
列。函数画法可用 `s.x` 和 `s.y` 读取原角色。原图和它的图层独立保留。

直接用原生构造函数时，把子图参数放进 `draw_options`。例如
`lp.facet_map(table, row="site", draw=lp.scatter, draw_options={"x": "time", "y": "mass"})`
为各组散点只取这两列坐标。`map_facets` 和 `facet_margins` 同样适用。面板自动提供
所选字段，省略 `data`。这种画法能保存进完整配方。Python 函数则通过
`PanelDraw.function` 声明所需字段。

要复用完整 Plot 配方，可将它交给 `PanelDraw.recipe`。例如 `pair.toml`
从名为 `data` 的绑定中选择 `time` 和 `mass`，可写作
`draw=PanelDraw.recipe(Recipe.read("pair.toml"), bind={"data": PanelRole.DATA})`。
从 `lichtung_plot.recipe` 导入 `Recipe`，从 `lichtung_plot.data` 导入 `PanelRole`。
画法保存声明快照，只从传入的表中取这两列，不读取子配方的默认文件。
`PanelRole.X`、`Y`、`VALUE` 要求母图具有实际角色，列名 `"x"` 不会创建角色。

已有 `Plot` 可直接作为 `draw=` 传给 `facet_map`、`map_facets` 或 `facet_margins`。
每个目标得到保留自己行、标识、轴与回调根的独立快照，因此父图修改 `source_rows`／`hue`／
`group` 不会改写它，之后修改源 Plot 也不会影响已挂载副本。Full 捕获把它保存为
`draw.plot`。投影 `PanelDraw.recipe` 保存为 `draw.recipe`；函数只在当前进程有效，
Full 捕获会报告实际画法路径（此处为 `faceted.map.draw`），不会再次运行函数。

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

### Matrix 与 Marginal 区域画法

`lp.marginal(data, x=..., y=..., joint=..., top=..., right=...)` 在
`PanelPath.root().marginal(region)` 挂载区域画法。`region` 取 `MarginalRegion.JOINT`、
`MarginalRegion.TOP` 或 `MarginalRegion.RIGHT`。
Joint 接收成对 X／Y；Top 取成对 x 作为 `Value`，Right 取成对 y 作为 `Value`。
函数通过 `s.x`／`s.y` 或 `s.value` 读取该投影；已有 `Plot` 保留自己的行。Right 的物理 X 是
统计量轴，因此对 `right=lp.qq`，`axis_in("x", target=right, ...)` 编辑理论正态分位数轴。
观测值在 Right 沿纵轴排列，在 Top 和 Matrix 单变量格沿横轴排列。`get_panel(path)` 返回
已采用物理轴的独立快照。独立 Full 配方仅在转轴时记录 `axis_order = "transposed"`，
例如 Right 直方图或 Top Q-Q 图。同侧重挂保留物理轴和图层。独立捕获的投影
`xy`／`samples` 配方保留非连续 `row_slots` 与原始列槽／标识（`row_slots` 仍要求原始长度
的列）；回调格式器等无法移植的声明会按实际原因拒绝捕获。若要让新数据重新计算成对成员，
请导出父图。`theme_in(None, target=path)` 清除显式槽位。

`lp.matrix(data, x_vars=cols[...], y_vars=cols[...], corner=True)` 选择有序原键矩形。
`PanelPath.root().matrix(x, y)` 与 `pair_mark(x, y, ...)` 按原键寻址，而 `corner` 在匹配键
之前按位置遮罩（行对角线右侧的列），因此被遮罩的键对会拒绝 `pair_mark`。`pair_mark`
覆盖一个已占用键对，`clear_pair_mark` 恢复 `diagonal`／`off_diagonal`／`lower`／`upper`；
没有其他规则时清除最后一个键对会恢复原生 Matrix 配方。`theme_in`／`axis_in` 接受显式
区域路径或 `target=[...]` 列表来编辑已挂载子图；未挂载的原生默认区（没有挂载子图的内置
KDE／密度／散点）需单独选择，混入原生默认区与已挂载区域的控制批次会原子失败；inset 的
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

### 并排查看完整信号与峰值细节

`Canvas.facet_zoom` 把同一张图的两份可编辑快照放在 `context` 和 `zoom` 板上。
可指定 `x_limits`、`y_limits` 或两者。细节板使用全部观测，未指定的轴跟随全貌板
当次的有效范围，包括自动范围。下例首次渲染时两板的 y 范围相同；随后为峰值单独
设置 y 窗口，并在全貌板上标出稍宽的区间。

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

`source_window` 只改全貌板上的标框。省略它时，参照带和两条连线跟随细节板的实际窗口。
用 `show_region` 和 `connectors` 分别控制显隐。`side` 可选 `left`、`right`（默认）、
`top` 或 `bottom`，`zoom_ratio` 设置细节板相对全貌板的轨道权重。

`get_panel` 返回独立的 Plot。要让画布中的细节板按自己的数据自动定范围，调用
`page.axis_in("zoom", "y", window="auto")`。要重新跟随全貌板，调用
`page.set_zoom_region(ZoomRegion("context", "zoom", inherit_axes=("y",)))`。
`page.remove_zoom_region("context", "zoom")` 解除关系后仍保留两板。

### 独立异类分面根

`facet_series(panels, *, layout=...)` 接收有序的 `(原键, Plot)` 可迭代对象，返回
独立 `Faceted`，它不是 `Plot` 或 `Canvas`。`layout.FacetLayout.row()`、`.column()`、
`.grid()` 与 `.wrap(columns=...)` 选择摆放：row／column／wrap 用单键，grid 用交叉单元；
单个 tuple 原键显式使用 `FacetCell.single(...)`，`True` 与 `1` 仍是不同原键。每项在迭代
时取得独立快照，保留已绑定选择、显式与缺省主题槽及回调根，不保活 Python Plot 或来源表。
重复、错维、空集和非 Plot 输入早拒并停止迭代，转换异常原样传播。

`Faceted` 支持 `copy`、`size`、`theme`／`default_theme` 及配对 getter、
`theme_in(theme, facet=... | target=...)`、`facet_scales("fixed" | "free_x" |
"free_y" | "free")`、`facet_order(*, rows=None, columns=None)`、`preflight`、
`layout_report`、`render`、`render_for_picking`、`render_with_results`、标准文件／
字节／流／像素出版方法、`compose`，以及 Full `get_recipe`／`recipe`。
`facet_order` 接收每侧完整原键顺序并对双侧原子提交，错键或重入编辑失败均保留原对象；
`facet_scales` 不丢顺序与板主题。`get_panel(PanelPath)` 返回根上最新独立精确族 Plot，
保留自己的回调与双主题；`replace_panel(path, plot)` 仅替换该原键、成功返回原
`Faceted`，旧快照与回调根保持隔离。Full 配方按收取顺序保存，`Recipe.build` 经原生
`RecipeFigure::Faceted` 路由返回 `Faceted`。共享尺度冲突在准备时检查；先选 `free_y`
再重试即可只共享相容轴。

用 `series.legend_policy("shared").legend_composition("separate")` 将各独立板
相容的图例合并并分节显示。`"hidden"` 隐藏图例，`"per_plot"` 恢复各图本身的设置。
`get_panel` 取出的独立图仍使用自己的图例。

`Canvas.grid` 与 `Canvas.free` 按正常原生面板接收 `Faceted`，支持嵌套 Canvas 及同一根
同时多次挂载；各挂载保每板所需回调／GC 根的快照，不保活源 Plot 或来源表。
`CompositionPlan(faceted, ...)`、`compose(faceted, ...)` 与 `faceted.compose(...)` 以
`Faceted` 为基图，保留回调根，并经原生组合配方以 `Recipe.build`／`Recipe.composition`
真实回读。`Faceted` 不是带类型的 `Placement` 内容；未开放的嵌入式挂载／放置配方按核心
明确报错。

按行分面 Plot 通过 `theme_in(theme, facet=... | target=...)`、`axis_in(...)` 与
`get_theme_in(path)` 操作原生板主题槽和局部轴覆盖。只保存显式主题槽：根自身主题／
缺省及继承后的有效主题不会成为板槽，`target="all"` 会为所有占用板写入显式槽；
`theme_in(None, ...)` 清除所选项。`axis_in` 沿用 Plot 的选项与局部次轴，保活回调／
GC 根，并以固定接收者基线原子校验。Plot 与 `Faceted` 均提供
`select_panels(*, row=None, column=None, margins=True)`，创建时在接收者上按原键规则
校验存在并返回可复用的 `layout.PanelSelection`，不保活拥有者。把它作为 `target=`
传入时，每次 `theme_in`／`axis_in` 都按当前接收者快照重新解析；显式 `PanelPath`／
路径序列与 `target="all"` 保持原语义。`Plot.component(...)` 对边轨、GridLines、借用轴
与浮放组件沿用同一套 `facet=`／`target=` 解析（包括 `PanelSelection`）；无目标的
GridLines 仍广播到所有占用板，其余分面组件必须显式选择占用板。`Faceted` 同样支持
`theme_in` 规则目标与 `axis_in`；`replace_panel` 后父级覆盖与回调继续生效并重挂，
`get_panel` 只返回子图自身的覆盖与回调。

Plot／`Faceted` 的 `facet_space("equal" | "by_x_span" | "by_y_span" | "by_both")`、
`get_facet_space()` 与 `facet_axes(mode, labels=None)` 选择并读回原生轨道空间分配与
主轴刻度显示。`facet_space` 更新同一 `FacetSpec`，保留顺序、尺度、主题、轴与其他
局部控制并返回同一接收者，getter 返回当前模式字符串。`Plot.facet_shrink(bool)`
独立选择输出／几何或原始样本的位置训练策略，只接受严格 Python `bool`（整数、`None`、
字符串和任意真值对象均报 `TypeError` 且不改状态）；`get_facet_shrink()` 在未声明时
读回 `None`，之后为 `True` 或 `False`。`facet_axes` 将 `mode`／`labels`（`None`
跟随 `mode`）映射为 `All`、`OuterLabels` 或 `Outer`，并拒绝
`mode="outer", labels="all"`。`Faceted` 也提供整根
`elements`／`element_ref`／`element_info`／`element_properties`／`read_element`、
核心支持的 `edit_elements`／`replace_element`／`move_elements`／`remove_elements`、
`data_roles` 与 `data`，沿用 Plot/Canvas 的查询与编辑实参、真实引用、异常与 GC 根；
`replace_panel` 仅淘汰被替换子图。父级 `text_annotation` 与六种 `guide_*`
逐目标早验、整批原子、换板重挂，且不出现在 `get_panel` 中；省略目标会拒绝。
Plot 与 `Faceted` 的上述方法 `target=` 均接受 `layout.PanelSelection`，
按当前接收者快照重新解析；独立 `elements.PlotTextAnnotation` 不持有接收者，
应用时解析规则。`facet=`／`target=` 仍互斥，字面 `facet="all"` 不广播，
Python 参数转换前先固定接收者基线，重入编辑过期失败而原异常原样传播。

`Element.group(children).layout(layout)` 可为 Canvas 网格、分割或自由板中的独立局部组合，也可为作为 Plot 组件边轨附加的根 `Element.group` 附加响应组件布局：既可使用内置 `layout.BadgeLayout()`，也可传入任意满足 `layout.ComponentLayout` 类型 `Protocol` 的用户自定义实现。`intrinsic(ctx)` 通过 `ctx.child(i)` 读取子项并返回 `layout.Requirements(hard, preferred, width_dependent)`；`measure(ctx, constraints)` 接收 `layout.Constraints(min_width=0.0, max_width=None, min_height=0.0, max_height=None)`，通过 `ctx.child(i)`、`measure_child(i, constraints)`、`place(i, (x, y))`、`finish(size, placements)` 或 `miss`／`miss_child` 返回原生 `layout.ComponentPlan`（保留 `size`、`baseline`、`ink`、`clips`）或带真实地址的 `layout.ComponentFitMiss`。`ctx.check_size(size)` 可在消费放置项前检查尺寸约束。
上下文仅在当前同步调用与所属线程有效；过期上下文、跨宿主或跨轮次的计划与 placement 会明确拒绝，原始 Python 异常原样传播，复制与替换各自释放回调根，冻结后的 `Output`／`PickFrame` 不保活也不重跑布局。
响应组可直接嵌套响应组。要让文字随可用宽度换行，直接将文字交给布局。要让图标和标签保持相对位置，可先把它们放进普通组；布局按该组的视口或可见墨迹框整体摆放。
沿曲线排字时，用 `Element.pathtext(path, "北", transform="local")` 指定一条独立的 `Path2D`。换行时曲线和字形一起移动，也可以把这类标签直接放在 Plot 边轨上。
普通组内不能再嵌入响应组。Plot 图层／叠加、`LegendSymbol.build` 与配方不支持响应布局。

`coordinates.Ticks.major(axis)` 与 `Ticks.minor(axis)` 捕获可单独放入 Canvas
面板的主／次刻度带（可用 `show_labels(bool)` 控制标签）。
`coordinates.Axis.from_panel(path, axis)` 借用已放置 Plot 的主数值／类别／时间轴，
或数值／时间次轴（`AxisRef.secondary(side, index)`），路径可为锚点名、
`(row, column)` 或 `PanelPath`，轴可为 `AxisRef` 或 `"x"`／`"y"`（时间轴无
minor 刻度带或次网格线）；`get_source()` 读回精确来源（独立轴为 `None`），
Canvas 每次布局重新解析，供方回调仍只由原锚保活，已冻结输出保持不变。
`coordinates.SecondaryAxis.independent(side, limits=...)` 支持同型数值或
`date`／`Timestamp`／带时区 `datetime`／`Duration`／`timedelta` 显式范围并按原类型
回读 `.window`，`SecondaryAxis.ticks(...)` 接受数值或精确时间位置的
`(position, str | Text)` 序列（完整配方对富文本次轴刻度仍明确拒绝；浮动轴不变）。
独立 `Axis` 与 `Ticks` 也可直接传入 `compose(base, ...)`、接收者 `compose(...)`
与 `Placement`，支持 `at`、`box` 和预留 `slot` 目标。它们保留结构化精确文字，
捕获时快照并在工作中保活回调根，原异常原样传播；冻结后释放定位器／格式器根，
读回和导出不会重跑回调。冻结基图中的借用 `Axis.from_panel(...)` 主轴及
`AxisRef.secondary(side, index)` 次轴与 `Ticks.major`／`Ticks.minor` 副本也可
传入 `compose`，对首张冻结基图重新测量且不重跑供方回调，保留同侧槽位、
可见性、富标签、解释、方向、断隙、时间纳秒、`fit` 与缩放重排；`GridLines`
与独立轴放置配方仍明确拒绝（共享契约见 `specs/05_LAYOUT_SYSTEM.md`）。
`coordinates.GridLines.major(axis)` 与 `GridLines.minor(axis)` 从独立轴或借用轴捕获
Plot 网格线（`get_axis()` 以相同泛型类型返回原声明，`is_minor` 只读）。用
`plot.component(component)` 附加（返回同一 Plot），再通过 `plot.get_grid_lines()`
按声明顺序读回存活组件。主网格可用数值、时间和类别轴。例如
`plot.component(GridLines.major(Axis.bottom(values=dates)))` 用日期自身的范围
定位，不改原图的 x 窗。类别轴在每个类别带中心画线，即使只显示部分标签。
次网格要求数值轴已启用次刻度。网格线走原生通路：不支持的目标与类型报告原生错误，
回调由真实 Plot／Canvas／读回根保活，且不调用刻度格式器。
按行分面时，`GridLines.major(Axis.from_panel(PanelPath.root(), "x"))` 使用每个实有板
自己的 x 刻度，挂入 Canvas 后亦然。自借网格只用根路径；传 `facet=` 或 `target=` 可将
声明限制到选中的占用板。若在 `compose` 中复制某板冻结的轴，用含原分面键的完整
`PanelPath`。

要让备注栏的横线对准瀑布图的各个阶段，先借用阶段中心，再纵向对齐两个绘图区。
只借轴时，中心位置会按备注栏自身的高度换算。

```python
from lichtung_plot import Canvas, Drawing, waterfall
from lichtung_plot.coordinates import Axis, GridLines

stages = waterfall(category=["A", "B", "A"], delta=[3., -1., 2.], base=4.)
rows = Axis.from_panel("stages", "y")
notes = Drawing().component(GridLines.major(rows))
page = (Canvas.grid(1, 2).size(1200, 500)
        .panel(0, 0, stages).name_panel(0, 0, "stages")
        .panel(0, 1, notes).align("y", ["stages", (0, 1)]))
out = page.render()
```

备注栏有三条横线：每笔增减各占一行，两次 A 分列两行。起始值和最终合计不占行。
换成蜂群图，两次 A 观测共用一个类别带。热图则提供各格的实测中心，即使格子大小不同。
空白 `Drawing` 可以像这样接收网格。要让其他板借用它自己的主轴，须先声明轴
（例如 `.axes(["y"])`），再给出范围或数据。

`plot.component(item, *, side=None, gap=None, facet=None, target=None)` 也可附加受支持的
本地 `Element`、`Text`、`TextPanel` 边轨（静态几何、本地文字或根响应组），并返回同一
Plot。`facet=` 选择一个原始键或有类型交叉地址（包括字面 `"all"` 与 tuple 地址；
单个 tuple 原键须用 `FacetCell.single(("N", "all"))` 或 `FacetKey.raw(...)`），而
`target=` 接受广播用 `"all"`、一个 `PanelPath`、路径序列或按当前接收者快照解析的
可复用 `PanelSelection`。分面 Plot 上除无目标 GridLines 外的每条边轨、借用轴、GridLines
声明与浮放组件都必须显式选择占用板；无目标 GridLines 仍覆盖所有占用板。无效目标与
过期的接收者编辑不会改动已有组件与根。它也直接接受 `elements.Path2D`、`Polygon`、
`MultiPolygon` 与 `Geometry2D`，经几何快照转换为同一个真实 `Element` 边轨声明；
转换错误原样传播，`get_element()` 仍返回 `Element`，不引入独立的几何组件类型。独立手写 `guides.Legend`（`Legend.groups`）、
`LegendGroup`、`LegendEntry` 与 `LegendSymbol` 声明（包括色条、alpha 和
`LegendSymbol.build`）沿用同一原生边轨校验与 side／gap 选项。固定
`composition.ImageAsset`、冻结 `Output`、`composition.Composite` 与
`elements.DrawnElement` 声明沿用同一 side／gap 选项与原生固定边轨通路，不重渲染、
不拷贝大载荷；读回通过 `get_image_asset()`、`get_output()`、`get_composite()` 或
`get_drawn_element()` 只返回所选精确来源（仅对应 getter 为 `Some`），重新附加保留
来源类型、side 与 gap。本地图片路径（`str` 或 `os.PathLike[str]`，裸字符串始终
表示文件）也走同一 side／gap 选项，经现有 `ImageAsset` 路径读取器读取一次并读回为
`ImageAsset`，渲染、读回与重挂均不重读；`__fspath__` 在接收者快照后仅转换一次，
保留原始异常与内部重入编辑，并拒绝过期外层附加。独立 `coordinates.Axis` 与
`Ticks.major`／`Ticks.minor` 边轨默认使用声明物理侧与零 gap；只给 `gap` 保留该声明侧，
同侧边轨可并存，显式冲突的 `side` 即使重挂视图也拒绝。借用 `Axis.from_panel` 轴及其
刻度带也走同一 Python 通路与原生借用边轨契约：根自借、本级、嵌套／inset 与重复挂载均在
准备阶段解析，缺失或不合格供方此时才失败而非附加时，接受两条平行边并拒绝垂直边。
分面 Plot 上借用轴或刻度带可只传 `facet=`／`target=` 并沿用其声明侧。读回以
`get_axis()` 保留原声明（包括 `get_source()` 与声明 `side`），与挂接有效
`view.side`／`view.gap` 分开。裸的非轴边轨必须明给 `side`（`"bottom"`、
`"left"`、`"top"` 或 `"right"`），可选 `gap` 为有限非负 CSS 像素净空（默认 0）；
显式选项沿用原生 `ComponentOptions` 语义，GridLines 拒绝 `side`／`gap`，不支持的元素、
目标、路由图例边轨或固定媒体校验报告原生错误。Python 也可通过
`plot.component(item, *, at=... | box=..., anchor=..., width=..., height=...,
fit=..., position=..., projection_from=..., x_axis=..., y_axis=...,
image_rendering=..., facet=None, target=None)` 或
`plot.component(Placement(...), facet=None, target=None)`
浮放组件。`at`／`box` 构造一条真实 `composition.Placement` 并进入原生放置通路；
`at`／`box` 彼此及与 `side`／`gap` 互斥，完整 `Placement` 除 `facet=`／`target=`
外不再接受其他放置参数。原生校验拒绝保留槽目标、非空边界、`ElementRef` 简写、缺少
显式目标的分面宿主、Matrix／Marginal 宿主与不支持的声明，并保持原错误。放置声明、内容投影与生效外部投影供方回调根分别保活，
随宿主、副本、读回视图、`get_placement()` 快照与重挂传递，GC 遍历清理且失败附加原子。
附加时经原生 `Plot::component`／`component_with` 快照声明与真实回调根（包括根组上
自定义 `layout.ComponentLayout`、手写指南回调与固定 Output／Composite 投影回调），
不另建 Python 影子布局；失败附加保持已有组件与根不变。`plot.get_components()` 按声明
顺序读回 `layout.PlotComponent` 快照视图，只读属性 `side`、`gap`、返回
`None`／`"all"`／`FacetCell`／`PanelPath` 元组的 `get_target()` 与 `get_axis()`、
`get_ticks()`、`get_element()`、`get_placement()`、`get_image_asset()`、
`get_output()`、`get_composite()`、`get_drawn_element()`、`get_text()`、
`get_text_panel()`、`get_legend()`、`get_legend_group()`、`get_legend_entry()`、
`get_legend_symbol()`、`get_table()`、`get_grid_lines()` 分别读取对应声明，其中 `get_axis()` 与
`get_ticks()` 只返回匹配的选中声明快照，`get_placement()` 返回隔离的浮放
`Placement` 快照或 `None`；把视图再传给 `plot.component(view)` 会保留边轨的
side／gap、目标、GridLines 断轴与浮放声明；显式 `facet=` 或 `target=` 只替换携带的
目标，只给 `side` 或只给 `gap` 时保留另一项携带的选项，同时给两项才同时覆盖；槽位、
回调根与投影根均跟随原挂载。`plot.get_grid_lines()` 仍只按序返回网格线声明。
固定 Output／Composite 读回只保留所选声明的投影根，来源释放后仍可实际再用（包括
其投影回调）；宿主渲染冻结结果只保留自身有效投影根。已绘文字／指南边轨报告
`LayoutRole.COMPONENT_RAIL` 及各自 `PanelPath`，在同次操作中按精确路径读取
`TextTarget`。回调根由真实 Plot／Canvas、副本、读回视图与快照访问器保活，选中视图
只保活自身根，随 GC 释放，并保持原生重入与原始 Python 异常语义。可移植配方捕获拒绝
浮放组件。

```python
from lichtung_plot import Element, scatter
from lichtung_plot.layout import BadgeLayout

rail = Element.group([Element.rect(0.0, 0.0, 12.0, 8.0)]).layout(BadgeLayout())
plot = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).component(rail, side="right", gap=4.0)
view = plot.get_components()[0]
assert view.side == "right" and view.gap == 4.0
copy = scatter(x=[0.0, 1.0], y=[0.0, 1.0]).component(view)
```

原生 `Table` 声明与独立 `Cell` 值沿同一 `plot.component(..., side=..., gap=..., facet=...)`
边轨通路附加；独立单元使用原生带权重轨道的单个单元独立表。挂载表保留其
精确单元值、来源、显示覆盖、跨度、表头、轨道、数值格式及显式或构造默认主题。
`plot.get_components()[i].get_table()` 返回隔离的 `Table` 快照（其他类型返回
`None`），把组件视图重新附加会保留 side、gap、目标与主题而不会替换来源表。
表的回调根由拥有者、副本、读回快照与重挂保活，并随 GC 释放。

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
table_rail, cell_rail = host.get_components()
assert (table_rail.side, table_rail.gap) == ("bottom", 6.0)
readback = table_rail.get_table()
assert isinstance(readback, Table) and readback.table_shape() == (2, 2)
assert readback.column_header(0).value == "site"
assert readback.cell(0, 1).value == 3
assert readback.cell(0, 1).source == table.cell(0, 1).source
assert cell_rail.get_table().cell(0, 0).display == Text("All sites")
copy = scatter(x=[0.0, 1.0], y=[1.0, 2.0]).component(table_rail)
assert copy.get_components()[0].get_table().cell(0, 1).value == 3
out = host.render()
assert "All sites" in out.encode("svg", preserve_text=True).decode()
```

`guides.Legend.groups([...])`
将多个独立 `LegendGroup` 区段叠放在同一面板。
`plot.legend_content(prepend=..., append=..., edit=...)`／`canvas.legend_content(...)`
在自动图例前后添加有序 `LegendGroup` 区段，并对未编辑基线声明有序增量 `LegendEdit`
操作（每个增量关键字可给单个值或有序序列）；`replace=` 以非空单组／引用或序列替换图例，
并与显式增量关键字互斥；无参数恢复自动生成。Canvas 内容作用于 `Shared` 图例，在
`per_plot`／`hidden` 下保持休眠。`get_legend_content()` 返回只读 `guides.LegendContent`，
读取 `is_auto`、`is_replace`、`prepend_groups`、`append_groups`、`edits` 与
`replace_groups`（非替换为 `None`）；返回的组、编辑与编辑条目各自仅保活自身回调根，
直接声明的原生引用仍为实际 `LegendRef`。`guides.LegendRef.group(kind, *, field=None,
fields=None, channel=None, target=None, unit=None, domain=None, owner=None)` 在 `replace=` 与
`edit=` 方案中引用原生图例组或成员：`kind` 为 `"entries"`、`"swatches"`、`"colorbar"`
或 `"alpha"`，原始 `field` 与有序 `fields` 互斥，`channel` 为原有 `scales.ScaleChannel`；
alpha 限定 `target` 为 `"point"`、`"line"` 或 `"fill"`，`unit` 为 `"observation"`、
`"series"`、`"aggregate"`、`"bin"` 或 `"single"`；`domain` 仅接受有限有序 `(min, max)`
二元 `tuple`（沿用 Python 数值协议并拒绝非元组与布尔值），用于 `"colorbar"`（`min <= max`）
或连续 `"alpha"`（`min < max`，不可与 `.alpha_interval` 组合），例如
`LegendRef.group("alpha", field="score", target="fill", unit="bin", domain=(0.0, 10.0))`
或 `LegendRef.group("colorbar", field="temp", domain=(1.0, 9.0))`。`owner` 沿用
`Legend.from_panel` 的面板选择器：面板名、`(row, column)` 或原生 `PanelPath`
（保留规范自由板与 facet 路径；`None` 不加限定），例如
`LegendRef.group("entries", field="group", owner="left")`。用 `.entry(value)`、
`.entry_pair(pairs)`、`.alpha_sample(raw)` 或 `.alpha_interval(lo, hi)` 选择成员；只读
属性 `kind`、`field_key`、`fields_keys`、`channel_value`、`target_value`、`unit_value`、
`domain_bounds`、`owner_path`、`entry_value`、`entry_pairs`、`alpha_sample_value` 与
`alpha_interval_bounds` 对应同域原生声明，并按现有 `RawKey`
规则保留布尔／整数／字符串／元组身份及有序字段／键配对。`replace=` 接受 `LegendRef`
与 `LegendGroup` 混排，`LegendGroup.entries(...)` 接受 `LegendEntry` 与条目 `LegendRef`
混排。`guides.LegendAnchor.before(reference)`／`.after(reference)`（只读 `reference`、
`is_before`、`is_after`）配合 `guides.LegendEdit.insert(anchor, items)`、
`.remove(target)`、`.move_to(target, anchor)`、`.update(target, *, label=None,
symbol=None)` 与 `.replace(target, item)` 沿用同一原生声明与验证，通过只读 `kind`、
`target`、`anchor`、`items`、`item`、`label`（保留结构化 `Text`）与 `symbol` 回读真实声明。
引用依赖所属拥有者的自动基线：独立组、面板、`Legend.groups` 与 `prepend=`／`append=`
增量添加均拒绝原生引用，隐藏或休眠拥有者只做结构校验而不解析目标。
`Canvas.panel` 也可直接接受单个 `guides.LegendEntry` 或裸 `guides.LegendSymbol`，
沿原生单条目／无标签符号指南面板放置，不构造伪组或隐式标签，并拒绝图片选项。
`composition.Placement` 与 `compose` 同样直接接受 `Legend`、
`LegendGroup`（含色条）、`LegendEntry` 与 `LegendSymbol`，独立手写组支持
Canvas 预留槽放置。可编辑 Canvas 上的自动路由（`Legend.shared()` 与
`Legend.from_panel(path)`）通过 `Canvas.panel(Placement(...))`（含 `at`、`box`
与预留 `slot`）及 `at=`／`box=` 简写移动整份有效实时图例，释放原自动位置并
保留真实主题、文字角色、科学域与回调根；重复声明在科学准备前失败。对于
PerPlot `Legend.from_panel(path)` 路由，在同一仍可解析的锚点用
`panel(name, replacement, overwrite=True)` 替换网格供方会把路由重绑到新
Plot，并只呈现其新指南一次；通过 `replace_free_panel`／`remove_free_panels`
替换或移除路由依赖的 Free 供方会原子拒绝，同时移除路由与供方则成功。
`Legend.shared()` 属于 Canvas 层级而非绑定单个供方，因此替换参与贡献的网格
面板会重新计算 Shared 图例。替换或移除目标会恢复自动放置。`Legend.source`
返回该 Legend 声明自身的原始选择器（含名字，不一定是规范路径）；`free_panels()`
只暴露 `FreePanel(name, path, rect)`，浮放项的 `rect` 为 `None`，不能读回路由
或 `Placement` 声明。冻结基图上的 `Placement`、`compose`、`Output.compose`
与 `Composite.compose` 按原生规范拥有者、根 Shared 限定、Marginal／插图、
重排与回调释放规则复制基图冻结后的有效图例；链式复制按有效图例累积（如
2→3→4），且不重跑回调。扁平 `ImageAsset` 基图仍拒绝自动路由；配方拒绝手写
或路由图例放置。
`guides.LegendSymbol.image(asset, *, fit="contain", position="center",
key_size="native")` 直接接收 `composition.ImageAsset`，不构造中间图也不隐式读取路径。
`fit` 与 `position` 沿用固定图片的 `ObjectFit`／`PositionInput` 规则；`key_size`
可为 "native"、"intrinsic"（要求完整固有 CSS 尺寸）或正有限 CSS 像素
(width, height) 二元组，拒绝布尔值、非有限值、错误维数及字符串冒充序列。
图片可见墨迹返回 kind == "image" 的 `GuideHit`，带真实 `section`、`index`、`part`，
颜色、轮廓及其他不适用字段为 None。
`guides.LegendSymbol.build(callback, *, fit="contain", position="center",
key_size="native")` 由无参数且返回 `Element` 的回调构造单个本地键；每次有效操作按声明身份
只调用一次，保留原 Python 异常并允许重试，可见墨迹报告 kind == "custom" 及真实
`section`、`index`、`part`，颜色与轮廓为 None。
`guides.LegendGroup.colorbar(scale, *,
domain=None, title=None, format=None, orientation="vertical")` 可为无数据的自动
色标传入 `domain=ColorDomain(...)`；原 scale 保持不变。已有域只能省略或传入完全
相等的 `ColorDomain`（仅核对并复用，不重复执行归一化回调），矛盾时立即抛出
`DataError`；仅无域 scale 才执行原生 `domain(Some(...))` 校验与回调操作帧。
`scales.AlphaMapping.linear/log10/categorical/threshold` 与
`continuous(domain, evaluated_or_mapper, *, samples=())` 构建经校验的独立透明度
声明：表形式不插值，可调用形式对域代表值与样本并集按数值升序去重求值一次且不保留
mapper。`guides.LegendGroup.alpha(mapping, symbol, *, component=None, title=None,
examples=None, format=None)` 解释该声明，显式多部件符号需给出 `component`；格式器
回调保活且仅在真实准备时执行。

Theme、Text、数值策略等配置值不可变。用关键字形式的 `.copy_with(...)` 派生新值，
再替换完整父值，不修改嵌套句柄。省略保留原字段；只有接口允许清除时 `None` 才表示清除，
它不是通用重置。接收文本的拥有者方法中，省略 `style`／`layout` 保留指令；
显式 `None` 清除对应局部指令，使拥有者／Theme 默认值重新生效。

Plot／Canvas 的每次终端调用都启动新的渲染操作，成功或失败均不消耗配置。
`Output` 则共享一个不可变的冻结场景，再次发布不会重复回调、统计或布局。
下方示例先发布轮廓 SVG，再从同一 Output 发布保留文字 SVG 和 PNG 预览。
[字体、错误及发布规则](#output)不变；绑定和图库都不下载字体。

外部查询和 Python 回调在拥有者借用之外执行。待返回的原始 Python 异常不会被后来的
原生错误或 stale 候选错误替换；准备成功也不能覆盖重入 Python 已做的编辑。
这些生命周期规则不构成对自由线程解释器的支持承诺。

### 数值策略与回调槽位

使用完整的 `NumericFormat`、`NumericPrecision`、单位／区域／因子策略和
`TickGeneration` 定位器，而不是把坐标先转成格式化字符串。
`NumericFormat.from_specifier(...)` 编译的是展示策略，不是数据变换。
Theme 和 Text 遵循[主题](#themes)与[文本](#text)章节所述的原生外观及指令所有权。

持久回调附加在相互独立的槽位上。`numeric_format(format, target=...)` 覆盖 x／y
主次刻度、次轴与浮动轴刻度、Matrix 变量刻度、颜色／尺寸／线宽／alpha 指南标签、
Heatmap 数值、Coefficient 估计标签及 Waterfall 合计；专用设置方法使用同一槽位。
刻度生成回调附加在 x／y 轴上，`TimeTicks` 回调附加在时间轴上。
回调上下文及嵌套视图仅在本次回调内有效。复制保留未编辑的回调身份；
新终端操作可能再次调用回调，冻结 Output 的发布不会。

### Alpha、独立观测与给定结果

Alpha 是有限的 `[0,1]` 不透明度系数。原生 list／tuple 和外部数值变量均采用同一尺度，
拒绝 bool、缺值和非法系数。固定画笔用 `point_alpha(fixed=0.5)`，逐条观测用
`point_alpha(values)`，真实单项绑定广播用 `single=`，重置用 `point_alpha(None)`。
线和填充使用各自 setter。展开格用 `Wide.cells(values)`，生成列身份用于类别／系列／分面时
用 `Wide.columns()`。独立 alpha 键表、生成列或箱用 `Alpha.keyed/columns/bins`。
映射只选 `linear`、`log10`、`threshold`、`continuous`、`categories` 之一。
语义键使用原始身份，不使用展示别名。
Alpha mapper 在绑定时、外部借用结束后执行，不作为持久回调存储。
Alpha 不过滤观测、不改数值，也不改变科学成员关系，见[覆盖度示例](#python-alpha)。

散点图和普通折线图可用 `series_key` 为整个系列命名。例如 `model.series_key("Fit")`
在映射图例之外新增一项，`model.get_series_key()` 读回 `Text("Fit")`。
传入原生 `Text` 时保留完整文字树。`False` 隐藏该系列项，`None` 恢复自动策略，
读回值分别为 `False` 和 `None`。

`host.overlay(model)` 继承来源设置；`host.overlay(model, key=None)` 仅为本次叠加清除名称。
`key=False` 抑制所附主层的自动图例项，`key="Prediction"` 则替换该层的离散项。
对从图中读出的图层，`host.add(layer)` 遵循同一规则。独立附加点层仍使用自己的图例标签。

散点图可用 `plot.labels_at(col["equation"], syntax="math")` 将字符串列按公式导入。
省略 `syntax` 时按字面显示。也可传入 `[Text.math("x_1"), "control", None]`，
依次表示公式、字面文字和没有标签的点。每条原始观测对应一项。
`plot.data(DataRole.LABELS).value` 读取绑定时的列：纯字符串列保留原字符串，
混合列表则返回逐项为 Text 或 `None` 的 `TextValues`。

折线图的 `line.point_layer(samples, x="t", y="v", labels_at=col["eq"],
label_syntax="math", label_alpha=0.8)` 仅使用 `samples` 的行和字段。
`label_layout`、`label_color` 和 `label_alpha` 可单独覆盖标签外观，不改点的绘制。
如需原来的字面类别绑定，单独传 `labels=`。用 `line.read_element(line.element_ref(0))`
读取首个附加层，在该层调用 `values(DataRole.LABELS)` 读取输入，调用
`get_point_labels()` 读取显式选项。

Full 配方保存标签设置和选择器。换绑时，标签要按新坐标和行 ID 的顺序提供，
缺失项也要占位。例如，把原行 904 移到首位，再复用重建后的原生文字列：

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

用 `recipe.bindings()` 查看绑定名和各项要求的 `value_type`。`category` 接收
原字符串，只有配方明确指定 `syntax` 才会解析。若选取的是表字段，换入的新表应保留
原字段键。`text_values` 接收 `TextValues` 或至少含一个 `Text` 的列表或元组。
这类替换序列里的字符串按字面转为 `Text`，需显式导入时用 `Text.from_markup`。
配方不会重新解析原生树或将其转换为类别。折线图附加点层若直接绑定向量，
应一起提供 `points_labels_at`、`points_x` 和 `points_y`。

Line 的 `point_layer(data=None, *, x, y, ...)` 独立绑定观测点，可附标签、Color、
半径、alpha 系数 及整层 legend Text 指令。可选 `None` 表示未设置，
但显式 legend style／layout `None` 会清除相应指令；无 legend label 却给指令是不完整形式。
Bar／HorizontalBar 则要求 category／value，可选完整 Color、正半径和定位系列；
没有点标签、legend、layout 或独立 alpha 参数。图层的记录数和来源不继承主图。
省略柱点颜色／半径时由有效主题决定。数值参考线的 color／width／pattern 也可独立省略；
有限窗外几何只裁剪，不扩大数据窗。

在有分面的宿主上，`point_layer` 接受与 overlay 相同的互斥路由关键字：
`facet=` 选择一个原始板或有类型交叉地址（单侧 tuple 键用 `FacetKey.raw(...)`／
`FacetCell.single(...)`），`target="all"` 明确广播，`target=path` 或非空路径序列
选择实际板。`split="site"` 从本点层自己的源列逐点绑定，`split=["A", "B", "A"]`
直接给键；`split_row=` 与 `split_column=` 必须成对，使用交叉形式。split 绝不查询宿主图的字段。
`facet`／`target`、`split` 与成对的 `split_row`／`split_column` 互斥。绑定时会在追加前用
原生验证检查宿主路由；错键、错维、错行数、空值和空交集都不会更改原图。
`layer.get_point_target()` 读回 `None`、`"all"`、`FacetCell` 或 `PanelPath` 元组，
`layer.get_point_split()` 复用 `FacetBinding.get_wrap()`／`get_grid()`；
`DataRole.SPLIT`／`FACET_COLUMN` 暴露同一原始来源，Full 配方会为点层自己的
目标与 split 字段换绑。

在有分面的 Plot 或 `Faceted` 根上，
`text_annotation(position, text, *, facet=None, target=None, ...)` 与六种数值
`guide_*` 方法沿用同一套路由关键字：`facet=` 选择一个原始键（包括字面
`"all"`），`target="all"` 明确广播，`target=path` 或非空路径序列选择实际板，
`target=layout.PanelSelection` 则按当前接收者快照重新解析规则。
`PlotTextAnnotation(position, text, facet=..., target=...)`
（或 `.facet(...)`／`.target(...)`）声明可复用的标注目标；独立声明携带
`PanelSelection` 时不持有拥有者，应用时再解析。`get_target()` 与
`layer.get_annotation_target()` 读回 `None`、`"all"`、`FacetCell`、`PanelPath`
元组或 `PanelSelection`。已声明的 `PlotTextAnnotation` 再传 `facet` 或 `target`
会被拒绝，不会暗改其目标。每次追加前都由原生标注或参考线校验检查目标，因此错键、
错维、非板路径以及分面图缺省目标都会报错且不更改原图；`Faceted` 安装整批前逐目标
校验，父级标注在 `replace_panel` 后保留，且不出现在 `get_panel` 中。数值或路径
迭代中的 Python 转换若重入，内部改动保留，原始异常原样传播，被拒的外层编辑不会提交。

[分布单位示例](#distribution-units)演示怎样用 `x_unit` 声明样本或箱界的单位，
再按目标单位读取 `stat_result()`。已有的 `NumericValues` 可直接作为 `samples`、
`value` 或给定几何的数值列传入，列上的单位会随数据保留。

给定直方图使用 `histogram(data, bin_lower=..., bin_upper=..., bin_height=...,
bin_stat="density")`。可选的 KDE／rug 列分别用自己的 `kde_data`／`rug_data`
绑定，省略辅助源时只接直接值。`get_geometry()` 读取原箱高、统计口径、科学维名
及实际提供的辅助组件。

Attached 结果适用于 Bar、HorizontalBar、Coefficient；pairwise 适用于 Bar、
HorizontalBar、StackedBar、StackedHorizontalBar、Boxplot、Violin、Raincloud。
统一使用 `significance_attached` 或 `significance_pairwise`。可选 `data` 可作第一实参
或关键字；省略查保留的主源，给独立表只查询该表，显式 `None` 仅接直接值。
目标可以是普通分类变量、可选 category／series 对，或显式
`target_value`／`left_value`／`right_value` 字面值。只有显式字面分支设置 scalar 标记；
普通长度为一的 target 仍是向量。`facet` 表示实际原始板键或网格二元组；
`split` 逐结果绑定分面键，或同时给 `split_row` 与 `split_column` 绑定网格两维。
这三种作用域形式互斥。

Marks 有三种形式：数值 `marks` 且省略 mapping；分类 `marks` 加显式 `mapping`；
或字面 `mark` 且另外两项均省略。字面 mark 是 p 值、`ns` 或一到四个星号。
`mapping=None` 无效；有序 mapping 中的重复 pair 会保留，交原生逻辑检查实际消费的键。
目标／分面值是原始层级，不是语义字段查询键或展示别名。结果具有独立记录数；
原生 producer 保留绑定、广播及预检验证的阶段。检验和调整由调用者完成，渲染器不计算。

`elements.SignificanceLayout` 是已给定 pairwise 比较的局部不可变策略，用关键字参数
构造：`placement`（`"inside"` 默认或 `"outside"`）、`order`（`"anchor"` 默认或
`"span_ascending"`）、`hide_ns=False`，以及可选有限非负 CSS 像素
`step_px`／`tick_height_px`（`None` 继承面板主题）。`copy_with(...)` 派生新值，
`get_placement()/get_order()/get_hide_ns()/get_step_px()/get_tick_height_px()`
只读所声明的覆盖，不计算实际层位。pairwise 家族（Bar、HorizontalBar、StackedBar、
StackedHorizontalBar、Boxplot、Violin 与 Raincloud）接受
`plot.significance_layout(layout)`，将值复制到其拥有主层；`None` 清除局部策略，
恢复主题与原锚次序。其他家族在精确类声明与原生能力边界都拒绝该编辑。
`plot.get_significance_layout()` 读取该声明或 `None`，而 `read_element(...)`
取得的 `Layer` 快照同时暴露 `get_significance_layout()` 与原始
`get_significance()`。`"outside"` 在值轴增长端外按实测保留外侧轨带，不扩大
固定数据窗；`"inside"` 保留自动数据范围扩展。`order="span_ascending"` 先按实际
投影跨度、再按原回退次序打包；`hide_ns=True` 只隐藏显示为 `ns` 的已给定结果，
不移除其声明、批、槽或分面身份。调用者提供的结果值、系列目标与来源绑定保持不变。

`Output.layout_report()` 的每个 `LayoutNode.significance` 是按原标注顺序排列的
不可变 `SignificanceComparison` 元组：`source_index` 为原槽（含隐藏项），
`placement` 为 `"inside"` 或 `"outside"`，`is_hidden` 报告隐藏，
`level` 为距数据最近的零基层号，`line`／`tips` 为按顶到底 CSS 像素的两个
规范端点（隐藏时为 `None`）。Full 与 Style 配方都保留 `significance_layout`；
套用 Style 配方会替换局部呈现策略，但不替换已给定结果或来源绑定。

```python
from lichtung_plot.elements import SignificanceLayout

p.significance_pairwise(pairs, left="a", right="b", left_series="sa",
                        right_series="sb", marks="p_adj").significance_layout(
    SignificanceLayout(placement="outside", order="span_ascending",
                       hide_ns=True, step_px=14, tick_height_px=4)
)
p.significance_layout(None)  # 恢复主题几何与原锚次序
```

### 完整 Python 参考程序

这些示例通过四条受支持的输入路线使用同一个原生绘图器，不是另一套绘图后端。
按[构建说明](#build-docs)选好已安装
解释器后，例如从工作区根目录运行
`"$LICHTUNG_PYTHON" -I -B bindings/python/examples/scientific_composition.py`。
无参数时写入当前工作目录，一个可选目录参数可重定向输出。下方完整源码包含输入构造、
组合及三次发布。

<a id="python-inputs"></a>
### 四条输入路线中的同一实验

[English](../en/index.html#python-inputs)

![通过原生 Python、NumPy、pandas 和 eager Polars 展示相同的合成实验](gallery/python-inputs/four_inputs.svg)

四个面板绑定相同的时间、响应和队列值。NumPy 路线按位置选择列，pandas 和 Polars
按名称选择字段。未绑定的 pandas Decimal 列与 Polars Struct 列说明：绑定选定变量
不会转换整张表。这是一次输入传递方式的比较，不是图族与提供库的交叉矩阵。
每个面板都标出相同单位。

```python
{{#include ../../../../bindings/python/examples/four_inputs.py:example}}
```

[完整源码](examples/lichtung-plot-python/four_inputs.py) ·
[原尺寸 SVG](gallery/python-inputs/four_inputs.svg) ·
[可选文字 SVG](gallery/python-inputs/four_inputs_text.svg) ·
[PNG 预览](gallery/python-inputs/four_inputs.png) · [Python 接口](#python)

<a id="python-figures"></a>
### 科学组合图：四种不同输入契约

[English](../en/index.html#python-figures)

![Python Line、Bar 区间、不可用 Forest 估计及带注释 Heatmap](gallery/python-figures/scientific-composition.svg)

多列 Line 保留真实时间坐标及独立系列。Bar 使用给定示意边界，不从样本计算置信区间；
Forest 通过显式状态标记不可用估计，不从 null 推断；Heatmap 高亮是独立布尔数据，
不是单元过滤器。四个面板均使用合成值，并标明各自变量。

```python
{{#include ../../../../bindings/python/examples/scientific_composition.py:example}}
```

[完整源码](examples/lichtung-plot-python/scientific_composition.py) ·
[原尺寸 SVG](gallery/python-figures/scientific-composition.svg) ·
[可选文字 SVG](gallery/python-figures/scientific-composition-text.svg) ·
[PNG 预览](gallery/python-figures/scientific-composition-preview.png) · [Python 接口](#python)

<a id="python-alpha"></a>
### Alpha 映射：给定覆盖度不等于置信度

[English](../en/index.html#python-alpha)

![Python 分类观测 alpha 与数值 Heatmap 单元 alpha](gallery/python-alpha/alpha-mappings.svg)

Scatter mapper 将给定覆盖类别转成alpha 系数；Heatmap 用原生线性映射处理给定覆盖比例。
信号数值和颜色仍与覆盖度分开。两种表达都不声称统计置信度，不删除观测，也不改变数值。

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

四个给定趋势位置及其带，与六个独立观测和一个整层图例身份共存。
Bar 有三个给定区间、六个独立点和两项给定比较。字面 `left_value="Control"`
显式广播到两个右侧结果，不是猜测长度为一的变量。边界和展示 p 值均为示意：
渲染器没有拟合趋势、计算检验或调整 p 值。

```python
{{#include ../../../../bindings/python/examples/supplied_results.py:example}}
```

[完整源码](examples/lichtung-plot-python/supplied_results.py) ·
[原尺寸 SVG](gallery/python-results/supplied-results.svg) ·
[可选文字 SVG](gallery/python-results/supplied-results-text.svg) ·
[PNG 预览](gallery/python-results/supplied-results-preview.png) ·
[Python 接口](#python) · [返回图库](#gallery)
