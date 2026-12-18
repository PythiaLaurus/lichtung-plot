<a id="text"></a>
## 文本与注释

[English](../en/index.html#text)

<a id="text-layout"></a>
### 代码讲解：固定的数据参照与可适配标题

![数据锚定注释旁是允许局部字号适配的 TextPanel 标题](gallery/text-layout/text_layout_outlined.svg)

左侧面板的注释引用数据坐标 (2,3)，不要求那里恰好有一个观测样本。参照与块锚点
相互独立：数据位置保持固定，`bottom_left` 和旋转决定文字如何围绕它绘制，
不移动科学点：

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-reference}}
```

右侧面板承担不同职责。标题克隆 Theme 中 TextPanel 标题角色的样式并采用 14.25 CSS
像素，然后明确允许在给定的两行边界内局部缩小到 10.25，必要时进行末尾省略。
这一许可不扩散到其他文字或科学内容：

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-fitting}}
```

Canvas 将 Plot 与 TextPanel 组合起来。保留文字的发布与图库中的轮廓图来自同一个冻结
场景，不是两次独立布局：

```rust
{{#include ../../../../crates/lichtung-plot/examples/12_text_layout.rs:text-publication}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 12_text_layout`。

[完整源码](examples/lichtung-plot/12_text_layout.rs) · [共享输出辅助代码](examples/lichtung-plot/support/output.rs) ·
[原尺寸 SVG](gallery/text-layout/text_layout_outlined.svg) ·
[可选择文字 SVG](gallery/text-layout/text_layout.svg) ·
[TextLayout API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.TextLayout.html) · [返回图库](#gallery)

### 逐点标签

`Scatter` 与 `elements::PointLayerAdapter` 都可用 `elements::PointLabels` 绑定
`labels_at`。ndarray 可写 `plot.labels_at((words.view(), present.view()), PointLabels::default())?`。
反向视图也按逻辑顺序读取；`false` 或 `None` 仅隐藏该标签。
Polars 可写 `plot.labels_at("equation", PointLabels::default().syntax(TextSyntax::Math))?`
将所选字符串按公式导入。省略 `syntax` 时按字面显示。借用的 Series 与 Column 在调用时即被捕获。
两适配器也接受 `data::TextValues`，已有 Text 树不会被重新解析。
从所属图层的 `data::DataRole::Labels` 读取原值。附加点层只在自己的数据源中查列并校验行数。

Full 配方保留标签设置与选择器。要换绑 Polars 表，用保留原字符串字段名的新表调用
`recipe.build_with([("data", &replacement)])?`。原生文字绑定可传 `data::TextValues`，
也可绑定 ndarray 视图，例如 `bindings.bind("labels_at", (words.view(), present.view()))?`。
文字和有效位各按自己的逻辑步长读取。Polars 字符串列提供 `category`，不能替代
`text_values`。实际绑定名以 `recipe.bindings()` 为准。附加点层的直接标签通常名为
`points_labels_at`，与 `points_x`、`points_y` 对齐，独立于主折线。

<a id="label-repel"></a>
### 自动避碰观测标签

把 `text.LabelRepel` 传给 `Scatter.labels_at(..., repel=...)`，或传给折线图的
`point_layer(..., labels_at=..., label_repel=...)`。省略它仍保持普通标签放置，
重新绑定时 `repel=None` 清除该规则。距离均以 CSS 像素计：`box_padding_px`、
`point_padding_px` 与 `min_leader_px` 必须有限且非负，`max_iterations` 为正整数，
`seed` 为精确整数。`direction` 把移动限制为 `"both"`、`"x"` 或 `"y"`。
`max_overlaps` 可抑制初始冲突数超过阈值的标签；`failure="error"|"hide"`
决定其余未解决冲突报告还是抑制。`leader=None` 时引线继承
`AnnotationTheme.label_leader`，`False` 禁用，完整 `Stroke` 则覆盖该笔；
`leader_arrow` 接收 `ArrowStyle`。`get_point_labels().repel` 读回绑定声明。

`out.layout_report().label_repels` 按原始成员顺序列出 `LabelRepelReport`，
包含实际 `reference`、`panel`、`row_slot`、`row_id`、`anchor`、可选
`box_rect`、`offset`、`leader` 路径、`hidden`、`hide_reason`
（`LabelHideReason`）及 `conflicts`。每条 `LabelConflict` 给出可定位对方的
`reference`、`obstacle_rect` 和净空包络的 `overlap`。Full 配方保留避碰规则、
原标签来源及真实绑定；Style 配方只保留其视觉请求，不携带科学值。Full 配方保留
完整 Theme 及其 `theme`、`default_theme` 双槽；Style 记录有效根 Theme。两者都
保留 `AnnotationTheme.text_frame` 与 `AnnotationTheme.label_leader` 两个角色，
引线按完整 `Stroke` 声明编码，绝不保存求解后的标签框、冲突或引线路径。不可移植的
画笔、回调或嵌套公式失败与其他描边一样在所属字段报告。
读出 `DataLabel` 子件后也可独立挂装该标签集合：它保留原锚点和成员，使用新面板，
但不安装同级数据点。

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

`Element.bracket(start, end)` 原样保留两个有类型的 `DataPosition` 端点（或坐标对），
再投影为有向页面弦线。默认是左侧花括、零偏移和 15 CSS px 括深；`bracket_shape`、
`bracket_side`、`bracket_offset_px` 与 `bracket_depth_px` 选择画法，`bracket_text` 添加可选
标签。`Element.bracket_template()`从真实 `Layer` 的
`x0`、`y0`、`x1`、`y1` 与可选 `text` 输入逐行绑定一对端点。ndarray 用逻辑列下标绑定，Polars
用原字段名，经 `LayerAdapter::from_data(...).endpoints(...).text(...)` 复用同一绑定；
不会推断或执行统计检验。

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
### 文本策略与归属

`Text` 保留原始来源，以及可选的完整 TextTheme／TextLayout 指令。用普通字符串替换
内容会保留先前指令；显式给出样式或布局则替换那一整项指令。显式默认布局恢复拥有者
默认值。标题、副标题、说明、轴标题、色标标题、Canvas 表头、TextPanel 标题／正文及
面板注释都使用这一模型。

`Text::clear_style()`／`clear_layout()` 只移除该值的对应局部指令。清除拥有者已保留的
指令，应使用 Plot／Canvas 的 `clear_title_style()`／`clear_title_layout()`，或对应的
副标题／图注、Plot x／y／色标标题、PointLayer 图例标签方法。NumericExplanation 也有
独立的 `clear_style()`／`clear_layout()`。内容及另一项指令不变；样式恢复使用有效的
Theme 角色，之后更换 Theme 仍正常继承。无布局请求仍不同于显式的
`TextLayout::default()`。无样式 Text 不携带清除命令，普通替换依旧保留省略的指令。
这些编辑不触发渲染。

手写空白和换行保持原样，包括空行；CRLF 视为一次换行。显式空的说明文字占一个空文本行。
制表符和不支持的控制符会失败。精确 AxisTick 的空标签则抑制文字但保留刻度。
自动名称通过 `Labels` 的易读化、原样保留或别名映射策略展示，不改变原始身份。

手写刻度时，把每个位置和显示文字配成一对。以范围为 0 到 2 的轴为例，
Python 的 `p.x_ticks([(0, "start"), (1, ""), (2, Text.math("x_2"))])`
保留中间的刻度但不显示文字，最后一个标签排出下标。Rust 写作
`p.x_ticks(vec![(0., Text::new("start")), (1., Text::new("")), (2., Text::math("x_2"))])`。
已有的 `AxisTick` 列表仍按字面显示。即使轴反向，位置也按数据值递增排列。

Plot 标题和副标题的对齐彼此独立，只有子图未显式指定时才采用 Canvas 面板默认值；
图注对齐也独立。标题指令中的 `Start`／`Center`／`End` 是扣除内容边距后的物理方向。
Text 的行对齐程序还区分逻辑 Start／End 与物理 Left／Right。面板指令不改变 Canvas
根文字、表头或 TextPanel 内容。

TextPanel 标题和正文可各自选择完整样式／布局；省略时使用 Canvas 的独立角色。
局部字号决定自己的内边距及间隔。轴标题样式也拥有其相对留白，包括共享分面标题。
Shared 色标标题要求完整 Text 请求相等，包括显式重置。

<a id="text-frame"></a>
### 随文字度量的背景框

`TextLayout` 可为选定的矩形文字块携带一个完整 `TextFrame`。背景框在换行、适配和锚定时
预留四条内距边，并与同一份被裁剪的文字一起冻结为矢量背景；`Text::outline()` 和
`Output::text_outline()` 仍只报告字形与数学规则线。默认是方形；`shape="round"` 必须给出
有限非负 `radius_px`（超过较短内距边一半时按该上限钳制），`shape="pill"` 直接采用该
一半短边半径。

`TextFrame` 的 `padding=None` 继承宿主角色，`fill` 与 `stroke` 区分继承（`None`）、
显式禁用（`False`）和真实填笔（`Paint`、`Color`、`OpaqueColor`、`Stroke`）。`copy_with`
保留省略字段，显式 `None` 清除内距或恢复继承；`TextLayout.copy_with(frame=None)` 移除整个
背景框。外层 `Text` 在显式替换或清除前保留其布局。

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

`TextMetrics.frame_bounds` 是局部未描边的背景路径框；`text_ink_bounds` 与
`page_text_ink_bounds` 不含背景框，而 `ink_bounds`、`page_ink_bounds` 和 `visible_bounds`
包含其填笔。主题角色 `annotations.text_frame` 是完整 `TextFrameTheme`（`padding`、可选
`fill` 和 `stroke`，以及 `copy_with`）；内置值为每边四分之一 em、白色纸面填充，以及宽度
为预设轴宽一半的实线注释前景描边。可通过 `Theme.annotations.copy_with(text_frame=...)`
或 `Theme.copy_with(annotations=...)` 设置。背景框的省略字段继承实际宿主主题角色，显式
`False` 只禁用一个填笔而不删除内距。

### 测量标签里的公式

`Text::new("$x_2$")` 会原样显示美元符号和下划线。要写两个值的均方根，用
`Text::math(r"\sqrt{\frac{a^2+b^2}{2}}")` 直接给出公式正文。要加前缀，可用
`Text::runs` 把普通的 `RMS: ` 片段和 `TextRun::Math` 片段排在一起。Python
对应的构造方法是 `Text.math`、`TextRun.math` 和 `Text.runs`。

对整个标签调用 `measure()`。分子、分母需要在基线上下留出更多空间，但标签仍是
**一行**。接着写字时看该行的 `advance`，确定实际笔迹范围时看 `ink_bounds`；
末尾空格会增加前者而不改变后者。局部坐标以 CSS 像素计，测量发生在旋转、放置和
裁剪之前。独立测量的默认样式取 Publication 主题的 TextPanel 正文。

公式默认沿用周围的字体栈。要单独选择已安装的数学字体，设置
`TextRunStyle::math_family`，Python 则给片段传 `math_family`。高根号可能要
接合多个字形。所选字体缺少必要构件时，错误会指出符号和字体面；换成能提供该构件
的数学字体后可重新测量。

若长算式只允许在第一个加号后换行，写 `Text::math(r"a+\allowbreak b+c")`。
宽度足够时，间距与 `a+b+c` 相同。要允许在**所有**外层二元运算符后换行，
用 `Text::math("a+b+c").math_breaks(MathBreaks::Binary)`，Python 写作
`Text.math("a+b+c", math_breaks="binary")`。`Relations` 允许在等号等关系
运算符后换行，`RelationsAndBinary` 同时允许这两类断点。三种策略都保留
显式断点。一元负号不会产生自动断点，分式内部和矩阵格内也不会拆行。
`NoSoftWrap` 会禁用所有可选断点。

### 让公式图片对齐基线

已知制作者给出的基线时，可用 `FormulaBox`。基线从图片顶边向下量，以 CSS 像素计。
只有 `viewBox` 时仅知道宽高比，须给 `width` 或 `height` 其中一边。图片有固有尺寸时
可省略两者。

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

图片不贡献源字符。若片段和上层节点都没有 `alt`，`semantic_text()` 会报 `DataError`，
标签仍可测量和绘制。即使 SVG 选择保留文字，图片仍以图像呈现。

要单独指定笔尖推进量和基线上下的距离，从 `lichtung_plot.layout` 导入 `Rect`，使用
`FormulaBox.with_metrics(asset, advance=20, ascent=10, descent=2,
viewport=Rect(-2, -10, 16, 12))`。图片左边比起笔位置靠左 2 px，右边与下一次起笔位置
之间留出 6 px。Rust、ndarray 和 Polars 共用 `FormulaBox::with_metrics` 和 `TextRun::formula`。

### 在配方中换绑公式

上例的 `label` 使用内存中的 SVG 字节。Full 配方要求绑定完整的 `FormulaBox`，
换绑时图片和度量一起更新。可直接传入盒，也可从集合中选取：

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

`built.get_recipe()` 保留 `index=-1`，下次仍取新列表或元组的最后一个盒。
若使用字典，改用 `full.set_selector(req.role, key="rate")` 和
`full.build({binding.name: {"rate": larger}})`。换绑后片段保留原说明和局部样式。
应用 Style 只传递外观，接收方保留自己的盒和说明。

Rust、ndarray 和 Polars 共用 `recipe::Bindings`。例如，输入名为 `data` 和 `terms`
时，按位置选择可用 `Bindings::new().bind("data", source)?.bind("terms", &boxes[..])?`；
按 `key` 选择则给 `terms` 绑定嵌套的 `&Bindings`。

### 离线制备 LaTeX 公式

普通 Python 安装已包含 `LocalLatex`。使用时需在本机备好 Tectonic 0.15.0、
缓存好公式所需的宏包和字体，并备好 Ghostscript 10。默认在 `PATH` 中查找 `tectonic`
和 `gs`，也可给 `LocalLatex` 传入 `tectonic=...` 和 `ghostscript=...` 指定可执行文件路径。

传入可信的数学正文，省略两侧的 `$`。只有 `tex.math()` 会运行工具。
下例将排好的公式按比例缩放，使标称 10 TeX pt 的 em 对应 16 个 CSS 像素。

```python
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

返回的 `FormulaBox` 持有透明 PNG 和笔尖度量，可复用于标签，也可作为配方的
`formula_box` 输入。测量、绘制和冻结重放都不需要 TeX。缺少宏包时，`math()`
会报告离线编译器给出的原因。

### 发布含分式的标题

把整个标签传给 Plot 或 Canvas 的 `title`、`subtitle` 或 `caption`。
例如，`plot.title(Text::runs(vec!["Rate ".into(),
TextRun::Math(r"\frac{12}{34}".into())]).alt_text("十二除以三十四"))`
会把分式排在单词旁。这里的说明覆盖整个标题。标签未指定块级样式时，使用标题角色的样式。

`TextPanel::new` 的标题和正文，以及 Canvas 的 `column_header`、`row_header`
和 `row_title` 都可直接接收 `Text`。跨两列的表头使用两列合计的宽度，面板正文
则在自己的格内换行。要在别处沿用正文中的公式和样式，可用 `panel.get_body()`。

轴标题可通过 `x_label`、`y_label` 或次轴、浮动轴的 `label` 方法设置。
分数线随数字一起旋转。即使标题以上标结尾，整条轴的数值说明或日期上下文仍单独排版。

要把共用倍率只写一次，可用 `NumericExplanation::text(Text::math("10^3"))`
设置数值格式的公共说明。各个数值标签仍按字面显示。整组格式化函数也可以返回
带说明的 `NumericLabels` 来替换这个说明块。倍率换算由数值策略或格式化函数负责，
只写公式不会改变数值。

颜色、点大小和线宽指南的标题分别用 `color_label`、`point_size_label` 和
`line_width_label` 设置。点图层的 `legend_label` 则设置符号旁的文字。
要共享颜色指南，可复用同一份 `Text`，包括它的说明。仅显示的字面相同不足以判定兼容。

只需渲染一次。保留文字的 SVG 分别定位分子和分母，分数线仍是图形。
若高定界符需要拼接多个字形，保留文字的导出会指出无法表示的符号。
此时可以用同一份 `Output` 导出轮廓 SVG 或 PNG。

### 定位渲染后的标题

要把批注与标题对齐，可直接查询准备发布的 `Output`。即使后来修改了图，读到的仍是
这次换行、适配和省略后选定的各行。Rust 可从核心、ndarray 或 Polars crate 导入
`text::TextTarget`，调用 `out.text_metrics(TextTarget::title())?`。Python 写法如下：

```python
from lichtung_plot.text import TextTarget

title = out.text_metrics(TextTarget.title())
for line in title.lines:
    if line.page_baseline is not None:
        (x0, y0), (x1, y1) = line.page_baseline
```

副标题和图注分别用 `subtitle()` 和 `caption()`。这三个目标默认选择根 Plot 或 Canvas。
分面图的标题属于整张图。所选对象缺少相应文字时，Python 抛出 `DataError`，
即使其他面板有同类文字。

页坐标以输出左上角为原点，向右、向下递增，单位为 CSS 像素，与导出分辨率无关。
`page_baseline` 从落笔起点延伸到行进终点，计入末尾空格。`page_logical_bounds`
包围变换后的各行逻辑框，`page_ink_bounds` 包围实际绘制的字形和线条，两者都是裁剪前的
`Rect`。`visible_bounds` 计入文字和视口的裁剪，不扣除其他对象的遮挡。
Rust 用同名方法读取这些值。

完全裁掉的文字保留各行及基线，但没有可见范围。空白行可以有逻辑框而没有墨迹。
隐藏文字的 `is_hidden` 为真，没有行和页上范围。独立 `measure()` 返回相同的
`TextMetrics` 类型，所有页坐标字段均为 `None`。

### 选择 Canvas 表头和面板文字

传入 `panel=` 可查询子图的 `title()`、`subtitle()` 和 `caption()`。
下例中 `root.panel("data")` 与 `root.panel(0, 0)` 指向同一子图。
说明面板跨两格，查询时用左上角锚点 `(1, 1)`。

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
分别与 `get_column_header`、`get_row_header` 和 `get_row_title` 使用相同的零基位置。
“Details” 从第 1 列起跨两列。第 0 列为空位，第 2 列被覆盖；这两处的 getter
都返回 `None`，查询度量则抛出 `DataError`。Python 不接受布尔值或负数索引。

`text_panel_title()` 选择“Notes”，`text_panel_body()` 选择整段正文，即使正文换行也只需
查询一次。Rust 核心、ndarray 和 Polars 都用 `out.text_metrics(TextTarget::column_header(1))?`
查询列头，用 `out.text_metrics_in(&PanelPath::root().panel(1, 1), TextTarget::text_panel_body())?`
查询正文。命名子图的路径写作 `PanelPath::root().panel_named("data")`。

### 测量轴标题、刻度标签和说明

用坐标轴引用 `AxisRef` 选择轴。下例的第一个刻度没有标签，因此 “Start”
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

Rust 核心、ndarray 和 Polars 都可用 `coordinates::AxisRef` 与
`out.text_metrics(TextTarget::tick_label(AxisRef::X, 1))?`。同一组方法也接受
Y 轴、次轴和命名浮动轴。例如，Python 的 `AxisRef.secondary("right", 1)`
选择右侧声明的第二条轴，隐藏轴也参与计数。`AxisRef.floating("fit")` 要求浮动轴
确实声明了这个名称。

精确刻度按从零开始的输入位置查询。空标签没有可查询的文字；非空标签若被可见性规则
隐藏，则返回隐藏状态的度量。自动生成的刻度按最终选定的刻度集排序，索引在标签抽稀前
确定。`minor_tick_label(axis, index)` 使用独立的次刻度集。反转轴不会改变这些索引。

`axis_explanation(axis)` 和 `minor_tick_explanation(axis)` 分别查询主、次刻度集的
数值说明，`time_context(axis)` 查询自动生成的时间上下文，例如共用年份。所查说明
必须在该轴上存在。分面共享轴标题归整张图所有，局部轴标题则用 `panel=` 指定分面路径
（Rust 用 `text_metrics_in`）。图嵌入 Canvas 时，从该图的面板锚点开始指定路径。

### 度量图例和通道标尺的文字

下例中的 “East” 出现两次：一处是图例中的系列键，另一处是点颜色标尺上的类别。
可分别读取它们在页面上的位置。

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

`guide_title(section)` 和 `guide_entry(section, entry)` 按最终图例中的分区及区内条目
从零计数。合并后的键只占一项，隐藏的标签仍占原位。局部图例用 `panel=` 选面板，
Canvas 共享图例则在根级查询。连续颜色的数值按最终数值集顺序用
`guide_number(section, index)` 选取，缺失值键单独用 `guide_missing(section)`。
透明度示例即便标的是数字，也用 `guide_entry`。独立的数值说明用
`guide_explanation(section)`。

面板的通道标尺用 `ScaleRef` 定位，不占图例分区编号。指定实际绘制标尺的图层和具体通道：
主层省略 `layer`，第一个附加层用 `layer=0`。`scale_entry(scale, index)` 按解析后的类别顺序，
`scale_number(scale, index)` 按代表值顺序，均从零计数。多分量颜色按原分量顺序将
`color.component(i)` 传给 `scale_title`、`scale_number` 和 `scale_explanation`。
组合公式则对整个标尺调用 `scale_combination(color)`。显式传入的 `panel=` 必须与引用
指向同一面板。

Rust、ndarray 和 Polars 共用 `Output` 和 `text::TextTarget`：
`out.text_metrics(TextTarget::guide_entry(0, 0))?` 和
`out.text_metrics(TextTarget::scale_entry(color, 0))?`。查询局部图例用 `text_metrics_in`。

### 按元素和面板定位标签

用生成该输出的图取得 `ElementRef`。下例中第二条观测的来源 ID 为 82。
即使分面 B 中只有这一个点，它的 ID 仍是 82，原始槽位仍是 1。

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

Rust、ndarray 和 Polars 都可用 `out.text_metrics(&reference)?` 或
`out.text_metrics(TextTarget::Element(reference))?`。要限定到一个面板，调用
`out.text_metrics_in(&panel, &reference)?`，Python 则传 `panel=panel`。
若引用已限定面板，路径必须与之相符。多个面板或多行匹配时，须进一步选定其中一处。

散点图可选 `DataLabel` 子元素或所属图层。只有图层恰好拥有一个文字声明时，才能用
图层引用简写，隐藏的声明也计数。`row_id` 选择来源 ID，`row_slot` 选择过滤前
从零开始的原始位置。普通折线图的附加点标签要在附加点层自身调用 `row_slot`。
隐藏的标签返回零行，缺失的标签没有放置记录，查询会报错。重挂图层会产生新身份，
应从接收图重新取得引用。

### 测量分面条、数值说明和单元格标签

两个面板都有单元格 `(C, A)`。选定 `west` 面板，就能测量该面板的分面条、
局部数值说明“kg” 和这个格子的数值标签。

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

单个或合并的分面条用索引 0。网格分开显示行、列分面条时，行用 0，列用 1，
即使隐藏其一也不改编号。横轴标题用 `TextTarget.axis_title(AxisRef.x())`。
Rust、ndarray 和 Polars 用 `out.text_metrics_in(&panel, TextTarget::facet_strip(0))?`
测量分面条。

三角热图即使转置，`MemberKey.cell(row, column)` 仍用原始行列键。
合并空行在 `MISSING_ROW` 上用 `MemberKey.level(row)`；瀑布图总计在 `DATA_LABEL`
上用 `level("base")` 和 `level("terminal")`。显著性标记和括号标签在 `SIGNIFICANCE`
上用 `MemberKey.index([i])`，其中 `i` 是它在 `get_significance()` 中的原始位置。

### 从右向左读公式

把公式放进从右向左书写的段落，公式内部顺序仍照常。若公式本身也要从右向左读，
用 `Text::math("12<345").math_direction(MathDirection::RightToLeft)`，Python
写作 `Text.math("12<345", math_direction="right_to_left")`。此时从左边看是
`345>12`，数字内部次序不变，`semantic_text()` 仍读出 `12<345`。导入
Presentation MathML 时也可以在根元素写 `<math dir="rtl">`。

此时数学后标排在基字左侧，矩阵第一列排在最右侧，行仍从上到下。
根式需要字体提供能向左接横线的根号字形，缺少时测量会报告缺失的构件。

### 复用图内文字声明

面板标注是真实的 `Element` 声明，不是已绘字形的快照。从它所属的附加层读回后，
`get_at()` 返回原始作者设定的 `TextPosition`（数据、面板比例或整图比例参照），
不从墨迹或包围盒猜位置；没有作者 `TextPosition` 的元素返回 `None`。标注层不添加
观测行，同次拾取也不报告来源行或成员键。

`TextTarget.panel_annotation(index)` 始终按标注声明次序编号，不按附加层槽号或当前
画序。下例在两条标注之间加入一条参考线，留下稀疏槽位；随后把第二条标注移到主层之前
改变画序，但两个编号都不变。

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
plot.guide_horizontal(3.0)  # 附加槽 1；第二条标注占槽 2
plot.text_annotation(TextPosition.corner("bottom_right"), "n = 2")
first, second = plot.element_ref(0), plot.element_ref(2)
ref = plot.element_ref(parent=first, role=ElementRole.TEXT)
note = plot.read_element(ref)
assert note.get_at() == position

plot.move_elements(second, before=plot.element_ref(LayerSlot.PRIMARY))
out = plot.render()
assert out.text_metrics(ref) == out.text_metrics(TextTarget.panel_annotation(0))
assert out.text_metrics(second) == out.text_metrics(TextTarget.panel_annotation(1))

# 重新挂接会产生新声明身份，并在新宿主中重新度量。
host = Drawing().size(480, 320).x_limits(0, 2).add(note)
moved_note = host.element_ref(parent=host.element_ref(0), role=ElementRole.TEXT)
reused = host.render()
frozen = reused.drawn_element(moved_note)  # 同次冻结裁剪墨迹，不重新度量
```

冻结后的 `Output` 保留本次度量的文字和提取的墨迹；读回或重新挂接声明不会改写
先前输出，也不会在另一宿主中复用它原来的布局。

在有分面的 Plot 上，`text_annotation` 可用 `facet=` 选择一个原始键（包括字面
`"all"`），或用 `target=` 明确广播（`"all"`）或指定板路径。预先构造的
`PlotTextAnnotation` 可在构造器或 `.facet(...)`／`.target(...)` 中携带同一目标；
用 `get_target()` 或 `layer.get_annotation_target()` 读回（`None`、`"all"`、
`FacetCell` 或 `PanelPath` 元组）。调用参数不会覆盖已声明标注的目标，分面图也
必须给出显式目标。

### 参照、锚点与局部适配

PlotTextAnnotation::new 将注释放到角落；`at` 接收类型化的 Data／Panel／Figure 参照。
TextLayout 的块锚点是另一个独立选择。数据参照由实际面板投影，不从屏幕坐标猜测。
`position()` 读取类型化参照，TextOffset 选择 Screen 或 TextLocal 的 CSS 偏移。
表头块保持在声明跨度中央，局部对齐只控制块内各行。

TextLayout 控制边界、换行、可见性、含小数的字号适配、旋转及溢出。固定角度或水平
替换与显式有序的自动刻度角度列表不同。AlignAfterRotation 对齐旋转后盒子；默认围绕
所选锚点旋转。类型化数据方向使用真实投影，而不是未缩放的数值斜率。

溢出可以拒绝、隐藏、裁剪、继续可见，或用明确标记及失败策略在 Start／Middle／End
省略。完整文本放得下时不需要标记。原始来源仍保存在不绘制的 SVG 无障碍元数据中。
Heatmap 密集标签的默认三点省略也使用同一引擎；显式默认刻度 TextLayout 恢复完整
换行，不会悄悄删除类别。

`TextFit::shrink_to` 允许局部含小数的最小字号，range 还允许有限放大。ContentFirst
优先完整内容；PreferredSizeFirst 可以在首选字号先尝试允许的省略，再缩小。
Uniform 分组只作用于实际符合条件的角色组，不联动无关轴或独立标题／正文。
可见性 every／greedy 只选择文字，不删除图元、刻度或网格。

`PlotTextAnnotation` 的标注和 `HeatmapNullRowAnnotation` 的说明都可使用 `Text`。
热图仍用原始行键选择整行。`WaterfallLabels` 分别设置起始和终止总计的名称。
块级样式作用于整个总计。若名称以下标结尾，后面的空格和格式化数值回到正文基线。
为名称提供说明时，读屏仍能读出其后的数值。

PointLayer::legend_label 的 Text／样式
独立于点注释；重复图层身份须在完整标签请求和图元键上保持一致。
这些设置都不改变科学成员关系。

[文本布局讲解](#text-layout)将数据参照与局部标题适配保持独立。
角色归属见[主题](#themes)，轮廓文字与可选择文字的差异见[输出](#output)。
