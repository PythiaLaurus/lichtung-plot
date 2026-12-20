<a id="themes"></a>
## 主题、字体与色标

[English](../en/index.html#themes)

Theme 是包含八个组件的完整不可变值：SurfaceTheme、TypographyTheme、AxisTheme、
LegendTheme、CompositionTheme、MarkTheme、AnnotationTheme、ColorScales。
`publication`、`nature`、`science`、`chi` 都是普通完整构造函数。
Plot 和 Canvas 分别保存显式 `theme` 与本地 `default_theme`。优先顺序为本地显式主题、
实际父级的有效主题、本地缺省、Publication。按行派生的分面可以用 `theme_in` 覆盖继承的主题。
从 `Faceted` 取回独立子图时，它仍保留自己的两个主题槽。
两槽各可用 `None` 清除，`get_theme()` 和 `get_default_theme()` 读取原声明。

`AnnotationTheme.text_frame` 是完整 `TextFrameTheme`，包含内距、可选填充与描边以及
`copy_with`。它解析随文字度量背景框的继承字段；Python 入口随随文字度量一节说明。
`AnnotationTheme.label_leader` 是独立完整 `Stroke`，各预设用其注释前景以 0.75 CSS px
初始化，只供继承画笔的避碰引线使用。可通过 `Theme.annotations.copy_with(label_leader=...)`
修改；显式引线画笔不继承它。

Rust 通过 `paper.with_context(|| ...)` 为同步闭包中新建的图设置构造缺省；
Python 通过 `with Theme.context(paper): ...`，遵循 ContextVar 的任务传播规则。
新对象捕获一次主题，复制或渲染已有配置不读取当前作用域。

`Theme::new` 接收全部组件；`customize` 创建工作副本，ThemeBuilder::new 接收完整基值。
组件的 `property(value)` 消费式编辑会验证完整值，配对读取器使用 `get_property()`。
Theme 的只读组件保留 `typography()` 这样的名称。`build()` 验证但不发现字体。

```rust
{{#include ../../../../crates/lichtung-plot/examples/02_themes.rs:example}}
```

十八个文本角色都独立持有字体栈、RGBA 颜色、正的可含小数 CSS 字号、字重和行高。
FontFamily::named 表示单个字面字体身份，不是 CSS 字体栈表达式；GenericFontFamily
显式选择 Serif／SansSerif／Monospace。FontStack 保留非空有序条目，包括重复项。
可用性在渲染实际消费角色时检查，不在主题构造时检查。
ThemeBuilder::font_stack 一次编辑全部角色，之后的局部替换按通常优先级生效。

RelativeSpacing::new 保留精确二进制有理数，`ratio(u32,u32)` 保留约分后的数学比值。
间距相对自己的文本角色解析，不依赖根尺寸或近似 `as_f64` 查看值。
Shared 图例外框使用 Canvas，来源图元外观仍由 Plot 拥有。

内置主题默认无图例外框，热图值格及已标注的整缺值行默认无普通描边。
可显式恢复 0.1.0 的外观：

```rust
use lichtung_plot::{Color, Theme, layout::RelativeSpacing, theme::{LegendFrameTheme, OutlineTheme}};
let base = Theme::publication();
let frame = LegendFrameTheme::new(
    Color::rgba(255, 255, 255, 0.8)?,
    Some(OutlineTheme::new(Color::rgb(200, 200, 200), 1.0)?),
    RelativeSpacing::ratio(2, 11)?,
)?;
let outline = OutlineTheme::new(Color::rgb(255, 255, 255), 0.5)?;
let cells = base.marks().get_cells().clone()
    .cell_outline(Some(outline.clone()))?.missing_row_outline(Some(outline))?;
let theme = base.customize()
    .legend(base.legend().clone().frame(Some(frame))?)
    .marks(base.marks().clone().cells(cells)?)
    .build()?;
```

### 颜色映射与精确画笔

数据映射使用不透明的 OpaqueColor；精确／角色画笔使用带独立 alpha 的 RGBA Color。
固定 QualitativePalette 必须覆盖原始域；可扩展色板保留前缀并确定性扩展，不循环复用。
CategoricalColorMap 使用唯一、已去首尾空白且无控制符的原始键，而不是 alias。
未使用条目和重复颜色合法；缺少实际使用的键即使在 Hidden 图例下也失败。

CategoricalColorScale 选择完整色板或映射。Heatmap、Beeswarm 与数值型 Scatter
`point_color` 共用 `ContinuousColorScale`（`sequential`、`diverging`、`cyclic`、
`binned`），可带匹配的梯度、精确 `ColorDomain`、标量 `Normalization`（`linear`、
`log`、`symlog`、`asinh`、`power`、`two_slope`、`control_points`、`cyclic`、
`binned` 或不可移植 `function`）及 `ColorExtremes`（`under`、`over`、`missing`）。
`log` 下的非正数直接报定义域错，不会伪装成 `under`。省略梯度使用 Theme，省略域使用
准备后的数据。常数域合法；发散域必须包含中心，中性节点固定在实际归一物理位置。
色标节点严格有序且端点精确为 0／1，发散色标还需 0.5 中性节点。
内置顺序梯度使用 `#F7FBFF → #08306B`。

正值色标可用 Rust 的 `Normalization::log(0.5)?` 或 Python 的
`Normalization.log(0.5)`，声明的底数会保留。色域从 0.25 到 4 时，底数取 0.5
或 2 都把 1 映到中点。要交换两端的颜色，可反转梯度。含正负值时可用
`symlog`，底数须有限且大于 1，`linthresh` 和 `linscale` 均须为有限正数。
中心线性段在 ±`linthresh` 处达到 ±`linscale`。若底数取 0.5，外侧对数段
会折返，因此拒绝该设置。

静态命名色必须带显式命名空间（`OpaqueColor::named`／`Color::named`），涵盖
`css:`（148 项 CSS Color 4）、`xkcd:`（949 项 CC0）与 `crayon:`（120 项 Seaborn
BSD-3-Clause），绝不跨目录回退。工作空间转换、预乘 alpha 的 RGBA `mix`、
`desaturate`／`saturate`、色板生成（`hls`、`husl`、`named`、`sample`）与梯度工具
（`light`、`dark`、`blend`、`cubehelix`、`from_hues`、`at`、`reversed`、保留内部节点的
`truncated`、`concat`）支持 `srgb`、`srgb_linear`、`hsl`、`hsv`、`hsluv`、`oklab`、
`oklch`、D50 `cielab`／`cielch` 与 `display_p3`，并提供 `reduce_chroma`、`clip_rgb`
或 `error` 色域策略。非 sRGB 与复合（`truncated`／`concat`）梯度在 SVG 色条中按
不超过 `0.5/255` RGB8 误差自适应细分节点；`binned` 标尺在 `Heatmap`、`Beeswarm`
与 `Scatter` 上绘制离散色块、完整分箱边界刻度及 `under`／`over` 端帽。多分量 `ComponentColorScale`（`table` 消费 `[ny, nx, 3|4]`
查表，支持 `cells` 或无中间 RGB8 量化的单遍工作空间 `bilinear` 采样及方形／圆形径向钳制；`combine` 按 `srgb_add`／`srgb_sub`
与精确浮点 alpha 乘积组合）驱动 `ColorChannel::components`（在可移植配方中以内联表
`values = { c0 = ..., c1 = ... }` 绑定列引用）和 `PixelData::components`，
按联合有效元组自动定域并渲染二维色键或多分尺公式指南。

精确元素样式只覆盖自己拥有的字段。PointLayer 的颜色、半径和 alpha 独立；单独设置
的 alpha 在任意 setter 顺序下都替换完整颜色的 alpha 系数。补充图层、轮廓和文字不
继承科学数据的 alpha 指令。

### 检查读者实际看到的颜色

给五个类别配色，就取五个色样。下面用 Python 模拟色觉缺陷（CVD），
找出在这种条件下最难区分的一对颜色：

```python
from lichtung_plot.scales import CvdSpec, QualitativePalette

sample = QualitativePalette.named("tableau10").sample(5)
view = CvdSpec.deutan(0.5)
preview = sample.simulate_cvd(view)
distance, i, j = sample.min_perceptual_distance(cvd=view)
```

`i` 和 `j` 是从零开始的索引，分别在 `sample.colors` 和 `preview.colors`
中查看同一对颜色即可。模拟不会改变原色板。也可以换成 `"okabe_ito"` 或
`"seaborn:colorblind"`，保持类别数相同再比较。要按需生成指定数量的颜色，
可用 `QualitativePalette.husl(5)` 或 `QualitativePalette.hls(5)`，两者都默认
使用 `hue=0.0`、`saturation=0.7` 和 `lightness=0.55`。

在 Rust 中检查梯度时，`let view = CvdSpec::deutan(0.5)?;`
指定观察模式，`let sample = gradient.sample(9)?;` 取得九个固定色样。
`sample.simulate_cvd(view)?` 保留色样顺序；
`sample.min_perceptual_distance(Some(view))?` 给出最近一对的 OKLab 色差和
从零开始的原索引。传 `None` 可比较原色。`CvdSpec` 和 `contrast_ratio`
均从 `lichtung_plot::scales` 导入。

检查整张定稿时，用 `out.simulate_cvd_with_options(view,
PixelOptions::default().matte(white))?` 指定实际纸色，先合成再模拟。
两色的对比可用 `contrast_ratio(fg, bg)?` 测量；背景半透明时，使用
`contrast_ratio_with_backdrop(fg, bg, white)?` 明确观察底色。
对仍然难以辨认的类别，可另加线型或文字标签。

### 数据 alpha 与解释

`point_alpha`、`line_alpha`、`fill_alpha` 在支持的精确图族上接受固定比例或完整 AlphaEncoding，返回 Result。
观测按完整原始槽位对齐，包括不可用或过滤的行；SourceRows ID 不是下标。给定 Raincloud
点使用原始组／点顺序。`single` 显式广播一个值。集合式系列／聚合必须提供完整且唯一
的原始键元组；Histogram 分箱使用精确的有限 lower<upper 区间，可附带所属分面键。
不会推断 mean／first／last 缩减或逐行相等规则。

AlphaValues::new 拥有有限的 [0,1] 比例但不提供解释。Linear／Log10 显式声明有限递增域；
常数数据以及递增、递减、常数比例范围都合法。域外有限值截断到边界，非法、null 或
非有限输入按来源下标报错；Log10 还要求正值及可区分的变换端点。四分位点在 [0,1] 上直接保留 [0,0.25,0.5,0.75,1]，不提前量化。
连续函数按数值顺序对不同必需来源／示例各计算一次；分类函数按首次观察顺序计算。
回调不保留。Threshold 等于边界时归右区间，select 保留完整合并声明以供 Shared 兼容。

零 alpha 不删除科学成员、几何或统计。数据 alpha 替换而非乘以已解析比例。
重复 setter 替换完整指令，`AlphaEncoding::theme()` 重置指令。声明的 Point／Line／Fill
解释段位于已有图例内容之后。连续 alpha 使用至多五个显式原始域示例，不推断逆向色带。
上下文键将数据 alpha 中和为 1；未声明比例不会凭空产生解释。Shared 兼容要求完整
配方一致，而不只是比例一致；Hidden 不跳过绑定验证。

```rust
{{#include ../../../../crates/lichtung-plot/examples/08_data_alpha.rs:example}}
```

LegendComposition::Combined 保留完整的实际观察键；Separate 按组样式、联合、hue
颜色、字面及补充系列顺序解释，再接连续颜色和声明 alpha，始终只有一个外框及放置
拥有者。密集的五组／四色 Interaction 可以展示 20 个组合键或 5+4 个边际键；稀疏输入
不保证 Separate 更小。两者都不会创造未观察到的组合。

独立的 Interaction 组样式／hue 可以拆段；同字段保持联合，不支持的独立组合在字体前
失败。Shared 使用 Canvas 的组合策略和外框，以及来源 Plot 的图元几何；PerPlot 保留
各子图选择。重复身份必须有相同的标签、样式和完整键；显式子图图例位置与 Shared
仍不兼容。Hidden 只省略解释语义，不跳过科学色标。Heatmap／Beeswarm 和 Matrix
保留各自唯一的原生图例轨道。

```rust
{{#include ../../../../crates/lichtung-plot/examples/06_legend_sections.rs:example}}
```

### 复用完整主题

完整 Theme 可作为独立原生声明共享，不需查字体或渲染：

```python
from lichtung_plot import Theme
from lichtung_plot.recipe import Recipe

paper = Theme.nature()
saved = paper.recipe("paper.toml")
same = saved.theme()
another = Recipe.read("paper.toml").theme()
```

Rust 使用 `theme.recipe(path)?` 及 `recipe::Recipe::read(path)?.theme()?`。
`get_recipe()` 在内存中取得同一声明。内置及自定义组件、精确长度、颜色、alpha
和有序字体选择可往返，不受读取者当前构造作用域影响。例如：

```toml
recipe_version = "0.7.0"

[theme]
preset = "nature"

[theme.typography.root.title]
font_size = 18.5
color = { rgb = "#198264", alpha = 0.5 }
```
参见[组合](#composition)、[文本](#text)及
[外观属性归属规范](https://github.com/PythiaLaurus/lichtung-plot/blob/main/specs/04_VISUAL_PROPERTY_OWNERSHIP.md)。
