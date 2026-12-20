<a id="themes"></a>
## 主题与色标

[English](../en/index.html#themes)

主题是包含表面、文字排版、坐标轴、图例、组合、图元、注释与色标设置的完整不可变值。
`publication`、`nature`、`science` 与 `chi` 都是普通的完整构造函数。
Plot 和 Canvas 分别保存显式 `theme` 与本地 `default_theme` 槽。本地显式主题优先于
父级有效主题，后者优先于本地缺省，最后是 Publication。`theme_in` 覆盖按行派生的
分面板继承主题；从 `Faceted` 取回独立 Plot 时，它仍保留自己的两个槽。两槽都可用
`None` 清除，`get_theme()` 与 `get_default_theme()` 读取原声明。

### 应用主题与自定义组件

```rust
{{#include ../../../../crates/lichtung-plot/examples/02_themes.rs:example}}
```

Rust 用 `paper.with_context(|| ...)` 在同步闭包内设置构造缺省；Python 用
`with Theme.context(paper): ...`，遵循 `ContextVar` 的任务传播。新拥有者只捕获
一次缺省值；复制或渲染已有配置不会重新读取当前作用域。

`Theme::new` 接收全部组件；`customize` 创建工作副本，`ThemeBuilder::new`
接收完整基值。组件 `property(value)` 编辑会验证完整值，配对读取器使用
`get_property()`；只读组件保留 `typography()` 等名称。`build()` 只做验证，
不查找字体。

十八个文字角色都独立持有字体栈、RGBA 颜色、正的可含小数 CSS 字号、字重与行高。
`FontFamily::named` 是单个字面身份，不是 CSS 字体栈表达式；`GenericFontFamily`
显式选择 Serif、SansSerif 或 Monospace。`FontStack` 保留非空有序条目，包括重复
项。可用性在渲染实际消费角色时检查，不在主题构造时检查。`ThemeBuilder::font_stack`
一次编辑全部角色，之后的局部替换按通常规则优先。`RelativeSpacing::new` 保留精确
二进制有理数，`ratio(u32, u32)` 保留约分后的数学比值；间距相对拥有它的文字角色
解析，不依赖根尺寸或近似 `as_f64` 查看值。Shared 图例外框使用 Canvas，来源图元
外观仍由 Plot 拥有。

`AnnotationTheme.text_frame` 是完整 `TextFrameTheme`，包含内距、可选填充与描边
及 `copy_with`，用于解析随文字度量背景框的继承字段。`AnnotationTheme.label_leader`
是独立完整 `Stroke`，各预设按自身注释前景以 0.75 CSS 像素初始化，只供继承画笔的
避碰引线使用。可通过 `Theme.annotations.copy_with(label_leader=...)` 修改；
显式引线画笔不继承它。

内置图例默认无外框，热图值格及已标注的整缺值行默认无普通描边。要显式恢复 0.1.0
外观：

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

### 颜色、渐变与色标

数据映射使用不透明 `OpaqueColor`；精确与角色画笔使用带独立 alpha 的 RGBA
`Color`。固定 `QualitativePalette` 必须覆盖原始域；可扩展色板保留前缀并确定性
扩展，不循环复用。`CategoricalColorMap` 使用唯一、已去首尾空白且无控制符的原始
键，不使用别名。未使用条目和重复颜色合法，但缺少实际使用的键即使隐藏图例也失败。
`CategoricalColorScale` 选择完整色板或映射。

Heatmap、Beeswarm 和数值型 Scatter 的 `point_color` 共用
`ContinuousColorScale`（`sequential`、`diverging`、`cyclic`、`binned`），
可带匹配梯度、精确 `ColorDomain`、标量 `Normalization`（`linear`、`log`、
`symlog`、`asinh`、`power`、`two_slope`、`control_points`、`cyclic`、
`binned` 或不可移植 `function`）及 `ColorExtremes`（`under`、`over`、
`missing`）。`log` 下的非正值明确失败，不会伪装成 `under`。省略梯度时使用
主题，省略域时使用准备后的数据。常数域合法；发散域必须包含中心，中性节点位于其
精确归一物理位置。色标节点严格有序且端点精确为 0 与 1，发散色标还需要 0.5 中性
节点。内置顺序梯度为 `#F7FBFF → #08306B`。

正值色标可用 Rust 的 `Normalization::log(0.5)?` 或 Python 的
`Normalization.log(0.5)`，声明的底数会被保留。色域从 0.25 到 4 时，底数取 0.5
或 2 都把 1 映到中点。交换端点颜色可反转梯度。含正负值时使用 `symlog`，底数须
有限且大于 1，`linthresh` 与 `linscale` 均为有限正数。中心线性段在
±`linthresh` 处达到 ±`linscale`；底数取 0.5 会使外侧分支折返，因此拒绝。

静态命名色必须带显式命名空间（`OpaqueColor::named`／`Color::named`）：
`css:`（148 项 CSS Color 4）、`xkcd:`（949 项 CC0）与 `crayon:`（120 项
Seaborn BSD-3-Clause），绝不跨目录回退。工作空间转换、预乘 RGBA `mix`、
`desaturate`、`saturate`、色板生成（`hls`、`husl`、`named`、`sample`）
与梯度工具（`light`、`dark`、`blend`、`cubehelix`、`from_hues`、`at`、
`reversed`、保留内部节点的 `truncated`、`concat`）支持 `srgb`、
`srgb_linear`、`hsl`、`hsv`、`hsluv`、`oklab`、`oklch`、D50
`cielab`／`cielch` 与 `display_p3`，并提供 `reduce_chroma`、
`clip_rgb` 或 `error` 色域策略。

非 sRGB 与复合（`truncated`／`concat`）梯度在 SVG 色条中按不超过
`0.5/255` RGB8 误差生成自适应节点。`binned` 色标在 Heatmap、Beeswarm 和
Scatter 上绘制离散色块、完整分箱边界刻度及 `under`／`over` 端帽。多分量
`ComponentColorScale`（`table` 消费 `[ny, nx, 3|4]` 查表，支持 `cells` 或
无中间 RGB8 量化的单遍工作空间 `bilinear` 采样及方形／圆形径向钳制；`combine`
按 `srgb_add`／`srgb_sub` 与精确浮点 alpha 乘积组合）驱动
`ColorChannel::components`（在可移植配方中以内联表
`values = { c0 = ..., c1 = ... }` 绑定列引用）和 `PixelData::components`，
按联合有效元组自动定域，并渲染二维色键或多分尺指南。

精确元素样式只覆盖自己拥有的字段。PointLayer 的颜色、半径与 alpha 相互独立；
单独设置的 alpha 在任一 setter 顺序下都替换完整颜色的 alpha 系数。补充图层、轮廓
和文字不继承科学数据的 alpha 指令。

### 检查读者实际看到的颜色

给五个类别配色，就取五个色样。下面用 Python 模拟色觉缺陷，找出在这种条件下最难
区分的一对颜色：

```python
from lichtung_plot.scales import CvdSpec, QualitativePalette

sample = QualitativePalette.named("tableau10").sample(5)
view = CvdSpec.deutan(0.5)
preview = sample.simulate_cvd(view)
distance, i, j = sample.min_perceptual_distance(cvd=view)
```

`i` 和 `j` 是从零开始的索引，分别在 `sample.colors` 与 `preview.colors`
中查看同一对颜色。模拟不改变原色板。也可换成 `"okabe_ito"` 或
`"seaborn:colorblind"`，保持类别数相同再比较。要按需生成指定数量的颜色，可用
`QualitativePalette.husl(5)` 或 `QualitativePalette.hls(5)`，两者都默认
`hue=0.0`、`saturation=0.7`、`lightness=0.55`。

在 Rust 中检查梯度时，`let view = CvdSpec::deutan(0.5)?;` 指定观察模式，
`let sample = gradient.sample(9)?;` 取得九个固定色样。
`sample.simulate_cvd(view)?` 保留色样顺序；
`sample.min_perceptual_distance(Some(view))?` 给出最近一对的 OKLab 色差和从零开始
的原索引。传 `None` 可比较原色。`CvdSpec` 与 `contrast_ratio` 均从
`lichtung_plot::scales` 导入。

检查整张定稿时，用
`out.simulate_cvd_with_options(view, PixelOptions::default().matte(white))?`
指定实际纸色，先合成再模拟。两色对比可用 `contrast_ratio(fg, bg)?` 测量；背景
半透明时用 `contrast_ratio_with_backdrop(fg, bg, white)?` 明确观察底色。对仍然
难以辨认的类别，可另加线型或文字标签。

### 数据透明度与图例解释

`point_alpha`、`line_alpha` 和 `fill_alpha` 在支持的精确图族上接受固定比例
或完整 `AlphaEncoding`，返回 `Result`。观测按完整原始槽位对齐，包括不可用或
被过滤的行；`SourceRows` ID 是诊断身份，不是下标。给定 Raincloud 点使用原始
组与点顺序。`single` 显式广播一个值。集合式系列与聚合必须提供完整唯一的原始键
元组；Histogram 分箱使用精确有限的 lower < upper 区间，可附带所属分面键。不会推断
mean、first、last 缩减或逐行相等规则。

`AlphaValues::new` 拥有 [0, 1] 内的有限比例但不提供解释。Linear 与 Log10 显式
声明有限递增域；常数数据以及递增、递减、常数比例范围都合法。域外有限值截断到边界，
非法、null 或非有限输入按来源下标报错；Log10 还要求正值及可区分的变换端点。
[0, 1] 上的四分位点直接保留 [0, 0.25, 0.5, 0.75, 1]，不提前量化。连续函数按数值
顺序对不同的必需来源或示例各计算一次；分类函数按首次观察键计算。回调不保留。
Threshold 等于边界时归右区间，`select` 保留完整合并声明以供 Shared 兼容。

零 alpha 不删除科学成员、几何或统计。数据 alpha 替换而非乘以已解析比例。重复
setter 替换完整指令，`AlphaEncoding::theme()` 重置它。声明的 Point、Line 和
Fill 解释段位于已有图例内容之后。连续 alpha 使用至多五个显式原始域示例，不推断
逆向色带。上下文键将数据 alpha 中和为 1；未声明比例不会凭空产生解释。Shared 兼容
要求完整配方一致，不只是比例一致；Hidden 不跳过绑定验证。

```rust
{{#include ../../../../crates/lichtung-plot/examples/08_data_alpha.rs:example}}
```

`LegendComposition::Combined` 保留完整的实际观察键。Separate 在同一外框与放置
拥有者内，按组样式、联合、hue 颜色、字面及补充系列顺序解释，再接连续颜色和声明
alpha。密集的五组／四色 Interaction 可以展示 20 个观察键或 5+4 个边际键；稀疏
输入不保证 Separate 更小。两者都不创造未观察到的组合。

独立的 Interaction 组样式与 hue 映射可以拆段；同字段映射保持联合，不支持的独立组合
在字体计算前失败。Shared 使用 Canvas 的组合策略和外框，以及来源 Plot 的图元几何；
PerPlot 保留各子图选择。重复身份必须有相同标签、样式和完整键；显式子图图例位置与
Shared 仍不兼容。Hidden 只省略解释语义，不跳过科学色标。Heatmap、Beeswarm 和
Matrix 保留各自唯一的原生图例轨道。

```rust
{{#include ../../../../crates/lichtung-plot/examples/06_legend_sections.rs:example}}
```

### 保存并复用完整主题

完整 `Theme` 可作为独立原生声明共享，不需查找字体或渲染：

```python
from lichtung_plot import Theme
from lichtung_plot.recipe import Recipe

paper = Theme.nature()
saved = paper.recipe("paper.toml")
same = saved.theme()
another = Recipe.read("paper.toml").theme()
```

Rust 使用 `theme.recipe(path)?` 与 `recipe::Recipe::read(path)?.theme()?`；
`get_recipe()` 在内存中取得同一声明。内置及自定义组件、精确长度、颜色、alpha 与
有序字体选择可往返，不受读取者当前构造作用域影响。例如：

```toml
recipe_version = "0.7.0"

[theme]
preset = "nature"

[theme.typography.root.title]
font_size = 18.5
color = { rgb = "#198264", alpha = 0.5 }
```

排版带主题的面板见[分面与 Canvas](#composition)；度量文字样式与背景框见
[文本与注释](#text)。
