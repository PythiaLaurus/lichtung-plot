<a id="text"></a>
## 文本与注释

[English](../en/index.html#text)

文本可以是普通字符或数学公式，可以继承主题角色，也可以设置局部样式和布局，并组成面板标注、表头和公式。本节先给出一个布局示例，再说明逐点标签、注释选项、公式准备和渲染后文字测量。

<a id="text-layout"></a>
### 布局示例：固定数据参照与可适配标题

![数据锚定注释旁是允许局部字号适配的 TextPanel 标题](gallery/text-layout/text_layout_outlined.svg)

左侧面板中的标注指向数据坐标 (2, 3)，那里不要求恰好有观测样本。数据参照和块锚点各管一件事：数据位置保持固定，`bottom_left` 锚点和旋转决定文字怎样围着这个点绘制；两者都不会移动科学数据点：

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-reference}}
```

右侧面板的标题演示只对文字本身进行的适配。它从主题的 TextPanel 标题角色开始，字号为 14.25 CSS 像素，然后明确允许在两行限制内缩小到 10.25 并在末尾省略。其他文字和科学图元不获得这项许可：

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-fitting}}
```

Canvas 把 Plot 和 TextPanel 并排组合。保留文字的发布文件和图库中的轮廓图来自同一个冻结场景，而不是分别布局两次：

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-publication}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 12_text_layout`。

[完整源码](examples/lichtung-plot/12_text_layout.rs) · [共享输出辅助代码](examples/lichtung-plot/support/output.rs) ·
[原尺寸 SVG](gallery/text-layout/text_layout_outlined.svg) ·
[可选择文字 SVG](gallery/text-layout/text_layout.svg) ·
[TextLayout API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.TextLayout.html) · [返回图库](#gallery)

### 逐点标签

`Scatter` 和 `elements::PointLayerAdapter` 都用 `labels_at` 接收
`elements::PointLabels`。ndarray 视图可写
`plot.labels_at((words.view(), present.view()), PointLabels::default())?`。
反向视图也按逻辑顺序读取；`false` 或 `None` 只隐藏该点的标签。Polars 用
`plot.labels_at("equation", PointLabels::default().syntax(TextSyntax::Math))?`
把字符串按公式导入，省略 `syntax` 时保持字面文本。借用的 Series 和 Column
值在调用时立即捕获。两个适配器也接受 `data::TextValues`，已有的 `Text`
树不会被重新解析。在所属图层上用 `data::DataRole::Labels` 读取原始值。附加点图层只在自己的数据源里解析字段并核对行数。

Full 配方保留标签请求和选择器。换绑 Polars 表时，用原字符串字段名调用
`recipe.build_with([("data", &replacement)])?`。原生文字绑定可传
`data::TextValues`，也可绑定 ndarray 视图，例如
`bindings.bind("labels_at", (words.view(), present.view()))?`；两个视图各自按自己的逻辑步长读取。Polars 的字符串字段提供 `category`，不是 `text_values`。实际绑定名请查 `recipe.bindings()`：直接点图层的标签通常用
`points_labels_at`，与 `points_x`、`points_y` 对齐，与主折线独立。

<a id="label-repel"></a>
### 自动避碰观测标签

把 `text.LabelRepel` 传给 `Scatter.labels_at(..., repel=...)`，或传给折线图的
`point_layer(..., labels_at=..., label_repel=...)`。省略时保持普通标签放置；重新绑定时传 `repel=None` 可清除。距离单位为 CSS 像素：
`box_padding_px`、`point_padding_px` 和 `min_leader_px`
必须有限且非负，`max_iterations` 为正整数，`seed` 为精确整数。`direction`
把移动限制在 `"both"`、`"x"` 或 `"y"`。`max_overlaps`
可以隐藏初始冲突数超过阈值的标签；`failure="error"|"hide"`
决定其余未解决冲突是报错还是隐藏。`leader=None` 时引线继承
`AnnotationTheme.label_leader`，`False` 禁用引线，完整 `Stroke`
则覆盖样式；`leader_arrow` 接受 `ArrowStyle`。`get_point_labels().repel`
可读回绑定规则。

`out.layout_report().label_repels` 按原始成员顺序列出 `LabelRepelReport`，包含实际 `reference`、`panel`、`row_slot`、`row_id`、`anchor`、可选
`box_rect`、`offset`、`leader` 路径、`hidden`、`hide_reason`
（`LabelHideReason`）和 `conflicts`。每条 `LabelConflict`
给出可定位对方的 `reference`、障碍范围 `obstacle_rect`，以及两者必需净空区域相交的 `overlap`。Full
配方保留避碰规则、原始标签来源和真实绑定；Style 配方只保留视觉请求，不带科学值。Full 配方保存包含 `theme` 和 `default_theme` 设置的完整主题，Style
记录生效的根主题。两者都保留 `AnnotationTheme.text_frame` 和
`AnnotationTheme.label_leader`，引线编码为完整 `Stroke`
声明，不保存求解后的标签框、冲突或引线路径。不可移植的画笔、回调或嵌套公式失败时，会像其他描边一样在对应字段报错。读出 `DataLabel`
子项后，这组绑定标签也可以单独挂到别处：它保留原锚点，在新面板上按新位置绘制，但不会连同原数据点一起安装。

```python
from lichtung_plot import Color, Theme, scatter
from lichtung_plot.layout import LabelHideReason
from lichtung_plot.style import Stroke
from lichtung_plot.text import LabelRepel

theme = Theme.publication()
annotations = theme.annotations.copy_with(
    label_leader=Stroke(Color.hex("#335577"), width=0.75)
)
plot = (
    scatter(x=[1.0, 1.0, 1.0], y=[1.0, 1.0, 1.0])
    .source_rows([71, 93, 4])
    .size(620, 290)
    .x_limits(0.0, 2.0)
    .y_limits(0.0, 2.0)
    .theme(theme.copy_with(annotations=annotations))
    .labels_at(
        ["a", "much longer", "cc"],
        repel=LabelRepel(direction="x", seed=42, point_padding_px=4.0),
    )
)
out = plot.render()
reports = out.layout_report().label_repels
assert [report.row_id for report in reports] == [71, 93, 4]
assert all(not report.hidden and report.leader is not None for report in reports)
assert b"#335577" in out.encode("svg", preserve_text=True).lower()

hidden = (
    scatter(x=[1.0, 1.0], y=[1.0, 1.0])
    .labels_at(
        ["first", "second"],
        repel=LabelRepel(max_overlaps=0, failure="hide"),
    )
    .render()
    .layout_report()
    .label_repels
)
assert hidden[0].hide_reason is LabelHideReason.OVERLAP_LIMIT
assert hidden[0].conflicts[0].reference is not None
```

### 两个数据端点之间的括注

`Element.bracket(start, end)` 保留两个带类型的 `DataPosition` 端点（或坐标对），再投影为页面上的有向括注。默认使用花括形、`left` 侧（从左到右的线段上方）、零偏移、15 CSS px 深度；`bracket_shape`、`bracket_side`、
`bracket_offset_px` 和 `bracket_depth_px` 改变画法，`bracket_text`
添加可选标签。

`Element.bracket_template()` 从真实 `Layer` 的 `x0`、`y0`、`x1`、`y1`
和可选 `text` 输入逐行绑定一对端点。ndarray 使用逻辑列下标，Polars
使用准确字段名，通过
`LayerAdapter::from_data(...).endpoints(...).text(...)`
复用同一绑定。它不会推断或执行任何统计检验。

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole

direct = (lp.Element.bracket((10.0, 2.0), (1000.0, 8.0))
          .bracket_shape("square").bracket_side("right")
          .bracket_text("span").bracket_depth_px(15.0).bracket_offset_px(-3.0))
spec = direct.get_bracket()
assert spec is not None and spec.endpoints is not None
assert (spec.shape, spec.side) == ("square", "right")
assert (spec.bracket_depth_px, spec.bracket_offset_px) == (15.0, -3.0)

rows = {"x0": [0.0, 1.0], "y0": [2.0, 3.0], "x1": [3.0, 4.0], "y1": [4.0, 5.0],
        "label": ["A vs B", "C vs D"], "id": [40, 11]}
plot = lp.scatter(x=[0.0, 4.0], y=[1.0, 6.0]).add(
    lp.Layer([lp.Element.bracket_template()], data=rows, x0="x0", y0="y0",
             x1="x1", y1="y1", text="label", source_rows="id"),
    name="brackets",
)
span = plot.element_ref(parent=plot.element_ref("brackets"), role=ElementRole.BRACKET)
assert span.role == ElementRole.BRACKET
plot.edit_elements(span.row_id(11), bracket_offset_px=5.0)
assert plot.element_properties(span.row_id(11)).bracket_offset_px == 5.0
assert plot.element_properties(span.row_id(40)).bracket_offset_px is None
assert plot.render().encode("svg")
```

<a id="text-options"></a>
### 文本样式、布局与替换

`Text` 保留原始文字，以及可选的完整 `TextTheme` 和 `TextLayout`
指令。把内容换成普通字符串会保留已有样式和布局；传入样式或布局则整体替换对应指令。显式传入默认布局会把对应设置恢复为该文字角色的默认值。标题、副标题、图注、轴标题、色标标题、Canvas 表头、TextPanel 标题和正文、面板标注都遵循同一规则。

`Text::clear_style()` 与 `clear_layout()`
只移除这个值自身的局部指令。要移除存在 Plot 或 Canvas
上的样式或布局，用 `clear_title_style()`／`clear_title_layout()`，或副标题、图注、轴标题、色标标题、PointLayer
图例文字对应的清除方法。`NumericExplanation` 也有自己的 `clear_style()` 和
`clear_layout()`。文字内容与另一项指令保持不变；样式会回退到当前有效主题，之后修改主题也会继续生效。没有布局指令仍不同于显式传入
`TextLayout::default()`。无样式的 `Text`
不会携带“清除旧样式”的命令：普通替换仍保留原位置未重新指定的指令。这些编辑都不会触发渲染。

手写空白和换行都会保留，包括空行；CRLF 算一次换行。显式空文本占一个空行。制表符和不支持的控制字符会报错。空的精确 `AxisTick`
则只隐藏文字，仍保留刻度。自动名称按 Labels
的易读化、原始拼写或别名显示，但不会改变原始键值。

精确刻度把每个位置和要显示的文字配成一对。轴范围为 0 到 2 时，Python 的
`p.x_ticks([(0, "start"), (1, ""), (2, Text.math("x_2"))])`
让中间刻度不显示文字，并给最后一个刻度排出下标；Rust 写作
`p.x_ticks(vec![(0., Text::new("start")), (1., Text::new("")), (2., Text::math("x_2"))])`。
已有的 `AxisTick`
列表仍只接受普通字符串。即使坐标轴反向，位置也要按数据值递增给出。

Plot 标题和副标题的对齐互相独立。只有子图没有显式指令时才使用 Canvas
面板默认值；图注对齐也独立处理。标题指令里的 Start、Center、End
是扣除内容内边距后的物理方向；行对齐还区分逻辑的 Start／End 与物理的
Left／Right。面板指令不会改变 Canvas 自己的文字、表头或 TextPanel
内容。TextPanel 的标题和正文可以各自选择完整样式和布局，省略时分别继承
Canvas 角色，局部字号决定各自的内边距和间距。轴标题样式控制自己的相对间距，共享分面标题也一样。要共享同一个颜色标尺标题，两边传入的完整 `Text`
请求必须相等，显式重置也算在内。

<a id="text-frame"></a>
### 文字背景框

`TextLayout` 可以为选定的矩形文字块附带一个完整 `TextFrame`。背景框在换行、适配和锚定时预留四边内边距，并在冻结输出中作为矢量背景画在同一份裁剪后的文字后面；`Text::outline()` 与 `Output::text_outline()`
仍只返回字形和数学规则线。默认是直角矩形；`shape="round"` 要求有限且非负的 `radius_px`，超过实测背景框较短边的一半时按上限计算；`shape="pill"`
直接使用该一半短边作为圆角。

在 `TextFrame` 上，`padding=None` 继承当前文字角色的内边距；`fill` 和
`stroke` 用 `None` 表示继承、`False` 表示显式禁用、实际画笔表示覆盖（`Paint`、`Color`、`OpaqueColor`、`Stroke`）。`copy_with`
保留没有传入的字段；显式传 `None`
会清除内边距或恢复继承，`TextLayout.copy_with(frame=None)`
移除整个背景框。外层 `Text` 的布局会一直保留，直到你显式替换或清除它。

```python
from lichtung_plot import Color, Text
from lichtung_plot.style import Stroke
from lichtung_plot.layout import Insets, Length
from lichtung_plot.text import TextFrame, TextLayout

frame = TextFrame(
    shape="round", radius_px=4,
    padding=Insets.symmetric(horizontal=Length.px(6), vertical=Length.px(3)),
    fill=Color(255, 255, 255, alpha=0.9),
    stroke=Stroke(Color.hex("#888888"), width=0.8),
)
badge = Text.math(r"R^2 = 0.94").copy_with(layout=TextLayout(frame=frame))
```

`TextMetrics.frame_bounds` 是局部坐标下未描边的背景路径框；`text_ink_bounds`
和 `page_text_ink_bounds` 不含背景框，`ink_bounds`、`page_ink_bounds` 和
`visible_bounds` 包含背景的填色和描边。主题角色 `annotations.text_frame`
是完整 `TextFrameTheme`（`padding`、可选 `fill` 与 `stroke`，以及
`copy_with`），内置值为每边四分之一 em 的内边距、白色纸面填充，以及与预设轴宽一半相等的实线注释前景描边。可通过
`Theme.annotations.copy_with(text_frame=...)` 或
`Theme.copy_with(annotations=...)` 修改。背景框没有写的字段继承当前实际生效的主题角色；显式 `False`
只禁用一个画笔，不会删掉内边距。

### 公式

#### 测量标签里的公式

`Text::new("$x_2$")` 会原样显示美元符号和下划线。要写两个值的均方根，用
`Text::math(r"\sqrt{\frac{a^2+b^2}{2}}")`。要加前缀，可用 `Text::runs`
把普通文字 `RMS: ` 和 `TextRun::Math` 片段排在一起。Python 的构造器是
`Text.math`、`TextRun.math` 和 `Text.runs`。

对整个标签调用 `measure()`。分子和分母会让基线上下占用更多空间，但标签仍然是**一行**。接着书写时看这一行的 `advance`；要确定实际画出的笔迹范围看
`ink_bounds`，末尾空格会增加前者而不改变后者。坐标以 CSS
像素为单位，是旋转、放置和裁剪之前的局部坐标。单独测量时默认使用
Publication 主题的 TextPanel 正文字体。

公式继承周围文字的字体栈。只想为数学内容指定另一种已安装字体时，设置
`TextRunStyle::math_family`（Python 在片段上传 `math_family`）。较高的根号可能需要拼接多个字形；如果所选字体缺少必要构件，报错会指出是哪个符号和哪个字体。换成包含该构件的数学字体后再测量。

如果长算式只允许在第一个加号后换行，可写
`Text::math(r"a+\allowbreak b+c")`。这个断行机会是可选的：一行放得下时，间距和 `a+b+c` 相同。要允许在所有外层二元运算符后换行，用
`Text::math("a+b+c").math_breaks(MathBreaks::Binary)`（Python：
`Text.math("a+b+c", math_breaks="binary")`）。`Relations`
允许在等号等关系运算符后换行，`RelationsAndBinary` 两类都允许；默认
`Explicit` 只使用显式断点。一元负号不会产生自动断点，分式和矩阵单元格内部也不会拆行。要完全禁止自动换行，可在布局上设置
`TextWrapping::NoSoftWrap`（Python：`TextLayout(wrapping="no_soft_wrap")`），这也会禁用公式里的可选断点。

#### 让公式图片对齐基线

当制作者能给出基线位置时使用 `FormulaBox`。基线从图片顶边向下量，单位为
CSS 像素。只有 `viewBox` 时只能得到宽高比，必须给出 `width` 或
`height`；图片有固有尺寸时两者都可省略。

```python
from lichtung_plot import Text, scatter
from lichtung_plot.composition import ImageAsset
from lichtung_plot.text import FormulaBox, TextRun, TextTarget

asset = ImageAsset.from_svg_bytes(
    b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 12">'
    b'<path d="M1 4h14M1 8h14" stroke="black" stroke-width="2"/></svg>'
)
box = FormulaBox.from_asset(asset, width=16, baseline=10)
label = Text.runs([TextRun.formula(box, alt="equals")])
assert label.parts[0].formula_box == box
assert label.source == "" and label.semantic_text() == "equals"
out = scatter(x=[0, 1], y=[1, 2]).title(label).render()
assert out.text_metrics(TextTarget.title()).lines[0].advance == 16
```

图片本身不贡献源字符。若片段和上层节点都没有 `alt`，`semantic_text()` 会抛出
`DataError`，但标签仍可正常测量和绘制。即使输出保留文字的 SVG，公式图片仍以图像形式出现。

需要单独指定笔尖前进量和基线上下距离时，从 `lichtung_plot.layout` 导入
`Rect`，调用
`FormulaBox.with_metrics(asset, advance=20, ascent=10, descent=2, viewport=Rect(-2, -10, 16, 12))`。
这里图片左边缘在笔尖左侧 2 px，右边缘距下一次起笔位置还有 6 px。Rust、ndarray 和 Polars 共用 `FormulaBox::with_metrics` 和
`TextRun::formula`。

#### 在配方中换绑公式

上面的 `label` 使用内存中的 SVG 字节。它的 Full 配方要求传入完整
`FormulaBox`，所以替换时会同时更新图片和度量。可以直接传一个盒，也可以从集合中选择：

```python
from lichtung_plot import Drawing

full = Drawing().title(label).get_recipe()
binding, = full.bindings()
req, = binding.requirements
assert req.value_type == "formula_box"
full.check({binding.name: box})

larger = FormulaBox.from_asset(asset, width=24, baseline=15)
full.set_selector(req.role, index=-1)
built = full.build({binding.name: [box, larger]})
assert isinstance(built, Drawing)
title = built.get_title()
assert title is not None and title.parts[0].formula_box == larger
assert built.render().text_metrics(TextTarget.title()).lines[0].advance == 24
assert not full.style().bindings()
```

`built.get_recipe()` 会保留 `index=-1`，下次仍取新列表或元组的最后一个盒。使用字典时写 `full.set_selector(req.role, key="rate")` 和 `full.build({binding.name: {"rate": larger}})`。换绑后片段保留原说明和局部样式。应用 Style 只传递外观，接收方保留自己的盒和说明。Rust、ndarray 和 Polars 共用同一套 `recipe::Bindings`：输入名为 `data` 和 `terms`
时，按位置选择可用
`Bindings::new().bind("data", source)?.bind("terms", &boxes[..])?`；按
`key` 选择则给 `terms` 绑定嵌套的 `&Bindings`。

#### 离线制备 LaTeX 公式

标准 Python 包包含 `LocalLatex`。这一步是可选的，只在本机使用外部工具：需要预先安装 Tectonic 0.15.0，并缓存公式依赖的宏包和字体，同时安装
Ghostscript 10。默认从 `PATH` 查找 `tectonic` 和 `gs`，也可用
`tectonic=...` 与 `ghostscript=...` 指定其他可执行文件。本章其他示例不需要
TeX 或 Ghostscript。

传入可信的数学正文，不要带两侧的 `$`。正文必须能放在一页内，并且只使用颜色栈特殊指令；多遍引用或其他页面级特殊指令需要另行准备素材。只有
`tex.math()` 会调用外部工具。下例把排好的 10 TeX pt em 缩放到 16 CSS 像素：

```python
# 可选：需要本机安装 Tectonic 0.15.0 和 Ghostscript 10。
from lichtung_plot import Text, scatter
from lichtung_plot.text import LocalLatex, TextRun

tex = LocalLatex(preamble=r"\usepackage{amsmath}")
box = tex.math(r"x_i=\frac{\alpha}{\sqrt{1+t^2}}", size_px=16)
caption = Text.runs([TextRun.formula(
    box, alt="x 下标 i 等于阿尔法除以一加 t 平方的平方根",
)])
out = scatter(x=[0, 1], y=[1, 2]).caption(caption).render()
assert b"data:image/png;" in out.encode("svg", preserve_text=True)
```

得到的 `FormulaBox` 内含透明 PNG 和笔尖度量，可继续用于其他标签，也可作为配方的 `formula_box` 输入。测量、绘制和冻结重放都不需要安装 TeX。缺少宏包时，`math()` 会把离线编译器的报错原因带出来。

#### 发布含分式的标题

把完整标签传给 Plot 或 Canvas 的 `title`、`subtitle` 或 `caption`。例如
`plot.title(Text::runs(vec!["Rate ".into(), TextRun::Math(r"\frac{12}{34}".into())]).alt_text("twelve over thirty-four"))`
会把分式排在单词旁，说明覆盖整个标题。标签本身没有指定样式时使用标题角色的基础样式。

`TextPanel::new` 的标题和正文、Canvas 的 `column_header`、`row_header` 和
`row_title` 也都可以直接接收 `Text`。跨两列的表头按两列合计宽度排版，TextPanel 正文在自己的单元格里换行。用 `panel.get_body()`
可取出正文，在别处继续使用其中的公式和样式。

轴标题用 `x_label`、`y_label` 或次轴、浮动轴的 `label`
方法设置。分数线会随标题数字一起旋转。整条轴共用的数值说明或日期上下文仍与标题分开排版，即使标题以上标结尾也一样。

要把公共倍率只写一次，可把 `Text::math("10^3")` 这样的标签传给数值格式的
`NumericExplanation::text`。各数值标签仍按字面显示。整组格式化函数也可以返回带说明的 `NumericLabels` 来替换公共说明块。倍率换算本身由数值策略或格式化函数负责；只写公式不会改变数值。

用 `color_label`、`point_size_label` 和 `line_width_label` 分别设置颜色、点大小和线宽图例的标题。
颜色图例默认显示字段名和单位，例如 `Dose (Gy)`。字段名保留原拼写，设置了 `Labels`
别名时显示别名。没有字段名时只显示单位；两者都没有时省略标题。直接传入矩阵时，
热力图不会把默认的 `Value` 当作标题。可以用别名为它命名。

在已绑定映射 `point_size` 标尺的 `Scatter` 和 `Strip` 图上，可用
`point_size_legend(values, title)` 指定点大小图例的示例数值和可选标题，而不改变标尺训练或数据点半径。
省略标题（传 `None`）会保留已有的 `point_size_label`；未指定标题时，具名列按 `Labels`
（及声明单位）显示，匿名且无单位的输入只显示示例圆与数值。用
`show_point_size_legend(false)` 隐藏图例，传 `true` 恢复显示（Python 分别用
`False` 和 `True`）。用
`clear_point_size_legend_values()`（Python 也可传 `point_size_legend(values=None)`）恢复自动示例值，
用 `get_point_size_legend_values()` 读回当前显式示例列表。若需固定点半径而非映射标尺，
在 Rust 中调用 `point_radius(radius)`、在 Python 中调用 `point_size(radius=...)`（有限非负 CSS px，
用 `get_point_radius()` 读回）；该操作会清除原有的点大小映射且不生成点大小图例。

Python 的 `.color_label(None)` 移除标题并释放该行，`.color_label("")` 则保留空行。
随后调用 `.color_label("Dose (Gy)")` 或传入带样式的 `Text` 可重新显示标题。
Rust 中用 `Text::new("").layout(TextLayout::default().visibility(TextVisibility::hidden()))`
省略标题。自定义标题会替换多分量色键中各分量的标题。若想分别命名，请设置各分量的标签。

点图层的 `legend_label` 设置图例符号旁的文字。要共享颜色标尺，请复用同一个 `Text`，
包括它的说明。仅凭显示文字相同不能判定为可共享。

只需渲染一次。保留文字的 SVG 会把分子、分母分别定位为文字，并把分数线保留为图形。若高定界符需要拼接多个字形，保留文字导出会指出无法表示的符号；此时可用同一份 `Output` 导出轮廓 SVG 或 PNG。

#### 从右向左读公式

把公式放进从右向左的段落时，公式内部顺序不会跟着反转。要让公式本身从右向左读，用
`Text::math("12<345").math_direction(MathDirection::RightToLeft)`（Python：`Text.math("12<345", math_direction="right_to_left")`）。从左向右看，显示顺序是 `345>12`；数字本身保持顺序，`semantic_text()` 仍读作 `12<345`。导入 Presentation MathML 时，可在根元素写 `<math dir="rtl">` 指定同一方向。

从右向左的公式中，附着在基字后的数学上下标放到基字左侧；普通 `TextRun::scripts` 仍按具名侧别摆放。矩阵各列及其分隔符从起始边排列，行顺序保持不变。根号需要字体提供向左连接横线的根号字形；字体缺少这种字形时，测量会报告缺失构件。

### 度量渲染后的文字

查询针对准备发布的冻结 `Output`，报告的是经过换行、字号适配和省略之后最终选中的行，即使之后又修改图也不会改变。页面坐标以输出左上角为原点，向右、向下递增，单位为
CSS 像素，与导出分辨率无关。`page_baseline`
从落笔起点延伸到前进终点，包含末尾空格。`page_logical_bounds`
包围变换后的逻辑文字块；`page_text_ink_bounds`
包围实际绘制的字形和规则线（不含背景框），`page_ink_bounds`
则包含背景框的填色和描边。这些值在裁剪前测得；`visible_bounds`
则会计入文字自身的裁剪和视口裁剪，但不扣除其他对象后续的遮挡。被完全裁掉的文字仍保留行和基线，但没有可见范围。空白行可以有逻辑范围却没有墨迹。隐藏文字的
`is_hidden` 为真，没有行和页面范围。独立调用 `measure()` 返回同一个
`TextMetrics` 类型，所有页面字段为 `None`。

#### 定位渲染后的标题

Rust 中从核心、ndarray 或 Polars crate 导入 `text::TextTarget`，调用
`out.text_metrics(TextTarget::title())?`。Python 写法如下：

```python
from lichtung_plot import scatter
from lichtung_plot.text import TextTarget

out = scatter(x=[1, 2], y=[3, 4]).title("Readings").render()
title = out.text_metrics(TextTarget.title())
for line in title.lines:
    if line.page_baseline is not None:
        (x0, y0), (x1, y1) = line.page_baseline
```

副标题和图注分别用 `subtitle()` 和 `caption()`。三者默认指向根 Plot 或
Canvas；分面图的标题属于整张图。所选对象没有这类文字时，Python 抛出
`DataError`，即使其他面板有也不回退。Rust 方法同名。

#### 选择 Canvas 表头和面板文字

传入 `panel=` 可读取子图 Plot 的 `title()`、`subtitle()` 或 `caption()`。下例中 `root.panel("data")` 和 `root.panel(0, 0)` 指向同一个
Plot。说明面板占两格，用左上角锚点 `(1, 1)` 定位：

```python
from lichtung_plot import Canvas, scatter
from lichtung_plot.layout import PanelPath, TextPanel
from lichtung_plot.text import TextTarget

plot = scatter(x=[1, 2], y=[3, 4]).title("Readings")
canvas = Canvas.grid(2, 3).panel(0, 0, plot).name_panel(0, 0, "data")
canvas.panel(1, 1, TextPanel("Notes", "Two readings"), column_span=2)
canvas.column_header(1, 2, "Details").row_header(0, 2, "Sample").row_title(1, "Series")
out = canvas.render()

root = PanelPath.root()
heading = out.text_metrics(TextTarget.title(), panel=root.panel("data"))
header = out.text_metrics(TextTarget.column_header(1))
body = out.text_metrics(TextTarget.text_panel_body(), panel=root.panel(1, 1))
```

`column_header(start_column)`、`row_header(start_row)` 和 `row_title(row)`
与 `get_column_header`、`get_row_header`、`get_row_title`
使用相同的零基位置，而且只有跨度的起始位置能选中这个表头。“Details” 从第 1
列开始；第 0 列是空位，第 2
列被它覆盖，所以这两个位置的 getter 返回 `None`，测量查询会抛出
`DataError`。Python 拒绝布尔值和负索引。`text_panel_title()`
选择 “Notes”，`text_panel_body()` 选择整段正文，即使正文换了多行也只需一次查询；直接放置的 `Text` 没有标题角色。Rust 核心、ndarray 和 Polars 用
`out.text_metrics(TextTarget::column_header(1))?` 查询列头，用
`out.text_metrics_in(&PanelPath::root().panel(1, 1), TextTarget::text_panel_body())?`
查询正文；具名面板路径用 `PanelPath::root().panel_named("data")`。

#### 测量轴标题、刻度标签和说明

用坐标轴引用 `AxisRef` 选择轴。下例中第一个刻度没有标签，所以 “Start”
仍按原始索引 1 查询：

```python
from lichtung_plot import scatter
from lichtung_plot.coordinates import AxisRef
from lichtung_plot.text import TextTarget

plot = scatter(x=[0, 1, 2], y=[1, 3, 2]).x_label("Time")
plot.x_ticks([(0, ""), (1, "Start"), (2, "End")])
out = plot.render()
x = AxisRef.x()
title = out.text_metrics(TextTarget.axis_title(x))
start = out.text_metrics(TextTarget.tick_label(x, 1))
```

Rust 核心、ndarray 和 Polars 用 `coordinates::AxisRef` 和
`out.text_metrics(TextTarget::tick_label(AxisRef::X, 1))?`。同一组工厂也接受
Y、次轴或具名浮动轴。例如 Python 的
`AxisRef.secondary("right", 1)`
选择右侧声明的第二条轴，隐藏轴也计数；`AxisRef.floating("fit")`
则要求确实声明过名为 `fit` 的浮动轴。

精确刻度按从零开始的输入位置查询。空标签没有文字可查；非空标签若被可见性规则隐藏，返回隐藏度量。自动生成的刻度按实际采用的刻度集顺序编号（刻度选择和断轴处理之后、标签抽稀之前）。`minor_tick_label(axis, index)`
使用单独的次刻度集。坐标轴反向不会改变这些索引。

`axis_explanation(axis)` 查询主刻度集的数值说明，`minor_tick_explanation(axis)`
查询次刻度集的说明，`time_context(axis)`
查询自动生成的时间上下文，例如共享年份。所查说明必须确实存在于该轴上。分面共享轴标题属于整张图；局部标题用 `panel=`
传入分面路径（Rust 用 `text_metrics_in`）。图在 Canvas
中时，从它所在面板的锚点开始写路径。

#### 度量图例和通道标尺的文字

下面的例子中 “East” 出现两次：一次是图例里的系列键，一次是点颜色标尺的类别。两者在页面上的位置分别可查：

```python
from lichtung_plot import scatter
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ScaleChannel, ScaleRef
from lichtung_plot.text import TextTarget

plot = scatter(x=[1, 2], y=[3, 4]).series_key("East")
plot.point_color(categories=["East", "West"])
out = plot.render()
color = ScaleRef.at(PanelPath.root(), channel=ScaleChannel.POINT_COLOR)
series = out.text_metrics(TextTarget.guide_entry(0, 0))
category = out.text_metrics(TextTarget.scale_entry(color, 0))
```

`guide_title(section)` 和 `guide_entry(section, entry)` 在最终合并后的图例中从零计数，条目的合并和分节都已完成。合并后的键只算一项；隐藏标签仍占原位置。局部图例用 `panel=` 选面板，Canvas 共享图例在根上查询。连续颜色用 `guide_number(section, index)` 按最终数值顺序选取，缺失值键用 `guide_missing(section)`。透明度示例即使标签是数字也用 `guide_entry`。独立数值说明用 `guide_explanation(section)`。

面板通道标尺用 `ScaleRef` 定位，不占图例分区编号。要指定实际绘制标尺的图层和通道：主层省略 `layer`，第一个附加图层用 `layer=0`。`scale_entry(scale, index)` 按解析后的类别顺序，`scale_number(scale, index)` 按代表值顺序，都从零开始。多分量颜色按原分量顺序把 `color.component(i)` 传给 `scale_title`、`scale_number` 和 `scale_explanation`；整个标尺的组合公式用 `scale_combination(color)`。显式 `panel=` 必须与引用指向同一个面板。Rust、ndarray 和 Polars 共用 `Output` 和 `text::TextTarget`；局部图例用 `text_metrics_in`。

#### 按元素和面板定位标签

用生成该输出的图取得 `ElementRef`。下例第二条观测的来源 ID 是 82；即使它是分面 B 中唯一的点，ID 仍为 82，原始行位置仍为 1：

```python
from lichtung_plot import scatter
from lichtung_plot.layout import PanelPath
from lichtung_plot.text import TextTarget

plot = scatter(x=[2, 0], y=[1, 3]).source_rows([74, 82])
plot.labels_at(["a", "b"]).facet_column(["A", "B"])
ref = plot.element_ref().row_id(82)
panel = PanelPath.root().facet("B")
out = plot.render()
label = out.text_metrics(ref, panel=panel)
assert label == out.text_metrics(TextTarget.element(ref))
```

Rust、ndarray 和 Polars 用 `out.text_metrics(&reference)?` 或
`out.text_metrics(TextTarget::Element(reference))?`。限定到某个面板时用
`out.text_metrics_in(&panel, &reference)?`（Python 传 `panel=panel`）。路径必须和引用中已经选择的面板一致；如果匹配到多个面板或多行，要继续缩小到唯一一处。

对 Scatter，选择 `DataLabel` 子元素或其所属图层。只有当某个图层只包含一个文字声明时，才能直接用图层引用，隐藏的声明也计入数量。`row_id`
选择来源 ID，`row_slot` 选择过滤前从零开始的行位置。折线图的附加点标签要在附加点图层自身调用 `row_slot`。隐藏标签返回零行；缺失的标签没有放置记录，查询会报错。重新挂接图层会生成新的标识，因此要从接收图重新取得引用。

#### 测量分面条、数值说明和单元格标签

两个面板都有单元格 `(C, A)`。选中 west
面板后，可以测量它的分面条、局部数值说明 “kg” 以及该格的值标签：

```python
import lichtung_plot as lp
from lichtung_plot.elements import ElementRole, MemberKey
from lichtung_plot.formatting import NumericExplanation
from lichtung_plot.layout import PanelPath
from lichtung_plot.text import TextTarget

heat = lp.heatmap(x=["A", "A"], y=["C", "C"], fill=[1., 2.])
heat.facet_column(["east", "west"]).annotations(True)
heat.cell_value_format(lp.NumericFormat(explanation=NumericExplanation.text("kg")))
values = heat.element_ref(parent=heat.element_ref(), role=ElementRole.DATA_LABEL)
cell = values.member(MemberKey.cell("C", "A"))
panel = PanelPath.root().facet("west")
out = heat.size(980, 420).render()
strip = out.text_metrics(TextTarget.facet_strip(0), panel=panel)
unit = out.text_metrics(TextTarget.value_explanation(), panel=panel)
assert out.text_metrics(cell, panel=panel) == out.text_metrics(values.row_slot(1))
```

单个或合并后的分面条用索引 0。分开显示行列条的网格中，行条用 0、列条用
1，即使其中一个被隐藏也不改变编号。横轴标题用
`TextTarget.axis_title(AxisRef.x())`。Rust、ndarray 和 Polars 用
`out.text_metrics_in(&panel, TextTarget::facet_strip(0))?` 测量分面条。

三角热图即使转置，`MemberKey.cell(row, column)`
仍使用原始行列键。合并后的空行用 `MISSING_ROW` 上的
`MemberKey.level(row)`；瀑布图总计用 `DATA_LABEL` 上的
`level("base")` 和 `level("terminal")`。显著性标记或括注用
`SIGNIFICANCE` 上的 `MemberKey.index([i])`，`i`
是它在 `get_significance()` 中的原始位置。

### 复用与调整文字声明

面板标注是真正的 `Element` 声明，不是绘好的字形快照。从附加图层读回后，`get_at()`
返回作者最初设置的 `TextPosition`（数据、面板比例或整图比例参照），不会从墨迹或包围盒反推位置；没有作者 `TextPosition` 的元素返回
`None`。标注图层不产生观测行，所以同帧拾取不会报告来源行或成员键。

`TextTarget.panel_annotation(index)`
始终按面板标注的声明顺序编号，不按附加图层下标或当前绘制顺序。下例在两条标注之间插入一条参考线，使图层下标出现空缺；随后把第二条标注移到主层之前改变绘制顺序，但两个编号对应的文字都不变：

```python
from lichtung_plot import Drawing, scatter
from lichtung_plot.coordinates import DataCoordinate
from lichtung_plot.elements import ElementRole, LayerSlot
from lichtung_plot.text import TextCoordinate, TextPosition, TextTarget

position = TextPosition.coordinates(
    x=TextCoordinate.data(DataCoordinate.numeric(1.5)),
    y=TextCoordinate.data_area_fraction(0.75),
)
plot = scatter(x=[1, 2], y=[3, 4]).size(480, 320).text_annotation(position, "release")
plot.guide_horizontal(3.0)  # 新增图层 1；第二条标注是图层 2
plot.text_annotation(TextPosition.corner("bottom_right"), "n = 2")
first, second = plot.element_ref(0), plot.element_ref(2)
ref = plot.element_ref(parent=first, role=ElementRole.TEXT)
note = plot.read_element(ref)
assert note.get_at() == position

plot.move_elements(second, before=plot.element_ref(LayerSlot.PRIMARY))
out = plot.render()
assert out.text_metrics(ref) == out.text_metrics(TextTarget.panel_annotation(0))
assert out.text_metrics(second) == out.text_metrics(TextTarget.panel_annotation(1))

# 重新挂接会生成新的声明标识，并在新宿主中重新度量。
host = Drawing().size(480, 320).x_limits(0, 2).add(note)
moved_note = host.element_ref(parent=host.element_ref(0), role=ElementRole.TEXT)
reused = host.render()
frozen = reused.drawn_element(moved_note)  # 取本次渲染的冻结裁剪墨迹，不重新度量
```

冻结的 `Output`
会保留当时的测量结果和提取出的墨迹；读回或重新挂接声明不会改写之前的输出，也不会把旧布局复用到新宿主。在分面 Plot 上调用 `text_annotation`
时，用 `facet=` 指定一个原始键（包括字面 `"all"`），或用 `target=`
显式广播（`"all"`）或给出面板路径。预先构造的 `PlotTextAnnotation`
可在构造器或 `.facet(...)`／`.target(...)` 中携带同一目标；`get_target()`
读取声明的目标（也可以是 `PanelSelection`），挂载后用 `layer.get_annotation_target()` 读取，返回 `None`、`"all"`、`FacetCell` 或 `PanelPath` 元组。调用参数不会覆盖预先声明标注自己的目标，有分面的图必须显式指定目标。

### 参照、锚点与局部适配

`PlotTextAnnotation::new` 把标注放在角落。`at` 则接受类型化的 Data、Panel
或 Figure 参照；`TextLayout` 的块锚点是另一个独立设置。数据参照由实际面板投影得到，不从屏幕坐标猜测。`position()` 读取类型化参照。`TextOffset`
选择 Screen 或 TextLocal CSS 偏移。表头块始终在声明的跨度内居中，局部对齐只控制块内每一行。

`TextLayout`
控制边界、换行、可见性、含小数的字号适配、旋转和溢出。固定角度或水平方向与按顺序尝试的自动刻度角度列表不同。`AlignAfterRotation`
对齐旋转后的框，默认则绕所选锚点旋转。类型化数据方向按实际投影计算，而不是用未缩放的数值斜率。

遇到溢出时可以报错、隐藏、裁剪、保持可见，或按配置的省略标记和失败策略从开头、中间或末尾省略。完整文字放得下时不会添加标记。原始文本仍保留在不着色的
SVG 无障碍元数据中。热图密集标签默认的三点省略也使用这套机制；给刻度角色显式传入 `TextLayout::default()`
就会恢复普通换行，不会悄悄删掉类别。

`TextFit::shrink_to` 允许设置局部的分数最小字号，`TextFit::range`
还允许有限放大。`ContentFirst` 优先保留完整内容；`PreferredSizeFirst`
可以先在首选字号尝试允许的省略，再缩小。`Uniform`
分组只在符合条件的同一角色组内生效，不会联动无关坐标轴或独立的标题、正文。`every`、`greedy`
等可见性策略只决定哪些文字显示，不删除图元、刻度或网格。

`PlotTextAnnotation` 和 `HeatmapNullRowAnnotation` 的说明都可以接收
`Text`；后者仍用原始行键选择整行。`WaterfallLabels`
分别为起始总计和终止总计设置名称，块级样式同时作用于名称和数值。若名称以下标结尾，后面的空格和格式化数值会回到正文基线；给名称加上无障碍说明时，读屏器仍会读出后面的数字。`PointLayer::legend_label`
为图层设置图例文字和样式，独立于点标签注释；多个图层若共享同一图例标识，必须给出完全相同的标签请求和图元键。这些设置都不会改变科学成员关系。

文本布局讲解见[文本布局示例](#text-layout)，主题角色和继承见[主题](#themes)，轮廓文字与可选择文字的差异见[输出](#output)。
