<a id="themes"></a>
## 主题与色标

[English](../en/index.html#themes)

先选配色、边框和网格，再按阅读距离设置字号、线宽和点径，最后确定画幅。
例如，同一张图用于论文和报告幻灯片时，可以沿用配色，分别调整文字和线条。

| 预设 | 外观 |
| --- | --- |
| `publication`（默认） | 四边框、浅色虚线网格、Okabe–Ito 八色 |
| `nature` | 文字紧凑，保留左、下坐标轴，省略背景网格 |
| `science` | 较大的实心点，保留左、下坐标轴，省略背景网格 |
| `chi` | 深色分类色板、粗体主标题和图例标题、浅色实线网格 |

这些预设提供制图起点。投稿前请按最新要求核对成品字号、文件格式和无障碍说明。
用同一批观测值比较四套预设：

```rust
{{#include ../../../../crates/lichtung-plot/examples/02_themes.rs:example}}
```

### 按阅读距离调整大小

`for_reading` 一起调整字号、线宽、点径、刻度线长度和随字号变化的间距，
保留原有配色、字体、点形和线型。画幅另行设置。下面先按 89 mm 栏宽排版，
再用同一组数据制作投影用图。

```python
import lichtung_plot as lp

base = lp.Theme.nature()
plot = lp.scatter(x=[0.2, 0.5, 0.9, 1.2], y=[0.1, 0.24, 0.42, 0.58])
plot.x_label("Concentration (mg/L)").y_label("Absorbance")
plot.theme(base.for_reading("paper")).size(89, 58, unit="mm").svg("paper.svg")
plot.theme(base.for_reading("presentation")).size(1200, 675).svg("slides.svg")
```

Rust 从 `lichtung_plot::theme` 导入 `ReadingContext`，
调用 `theme.for_reading(ReadingContext::Paper)?`。建议先选阅读场景，再微调
各项尺寸。重复选择同一场景会把尺寸重置为该场景的设定值。

| Python | Rust | 刻度标签字号 | 图例条目字号 | 散点半径 |
| --- | --- | ---: | ---: | ---: |
| `paper` | `Paper` | 8.5 | 7.5 | 2 |
| `screen` | `Screen` | 16 | 14 | 3 |
| `presentation` | `Presentation` | 24 | 22 | 5 |
| `poster` | `Poster` | 36 | 32 | 8 |

表中单位均为 CSS 像素。按原尺寸打印，8.5 CSS px 约为 6.4 pt。
若把整图缩到一半宽，文字也会缩小一半。缩小后难以阅读时，请按目标画幅重新排版。

### 修改整图或单个面板

在 Canvas 上设置主题，各子图便能共用同一套外观。单独设过 `theme` 的子图会
沿用自己的主题。可用 `theme_in` 改某个分面，传 `None` 恢复继承。若没有可继承的
主题，子图使用自己的 `default_theme`，最后回退到 Publication。
`get_theme()` 和 `get_default_theme()` 可查看在该图上做过的设置。

要让一批新图使用同一套默认主题，Rust 用 `paper.with_context(|| ...)`，
Python 用 `with Theme.context(paper): ...`。已有图及其副本保留原来的设置。

森林图和系数图的参考线默认使用中性灰（`#808080`）虚线（`medium_dash`）。
Nature 预设线宽为 0.8 CSS px，Publication、Science 和 CHI 为 1 CSS px。
`for_reading` 会按阅读场景调整线宽。要修改共享样式，可编辑主题中的
`marks.strokes.references.estimate_reference`；要只修改单幅图，可编辑其
`reference_line` 元素，显式设置的颜色、线宽和线型都会保留。柱形图零线、瀑布图
参照线和点区间参照线等其他参照角色仍各自独立。

单图和子图的标题、副标题默认相对坐标框居中。侧边有图例时，标题仍对准数据区域。
长标题会在可用范围内调整位置，整张 Canvas 的总标题则相对整体内容居中。

局部修改时，Rust 用 `customize()` 与 `build()`，Python 用 `copy_with`。
柱形图、直方图、瀑布图及其图例色块默认省略描边。相邻的直方柱等高时，可为
`histogram_bin` 设置描边来区分分箱。瀑布图用 `waterfall_bar` 单独设置。
下面为普通柱、分组柱和堆叠柱加一道深色边，误差棒、直方图和瀑布图保持原样：

```python
from lichtung_plot import Color, Theme, bar
from lichtung_plot.theme import DataOutlineTheme, OutlineTheme

base = Theme.publication()
fills = base.marks.fills
edge = DataOutlineTheme.fixed(OutlineTheme(color=Color(35, 45, 55), width=0.8))
body = fills.bodies.bar_body.copy_with(outline=edge)
fills = fills.copy_with(bodies=fills.bodies.copy_with(bar_body=body))
outlined = base.copy_with(marks=base.marks.copy_with(fills=fills))
bar(category=["A", "B"], estimate=[3.0, 5.0]).theme(outlined).svg("bars.svg")
```

各类文字都可以单独指定字体列表、字号、字重、行距与颜色。例如，
`typography.annotations.panel_tag` 控制粗体面板编号，`panel_text` 控制角注。
使用自动编号时，可自行选择大小写和编号方式。`ThemeBuilder::font_stack` 可一次
更改所有文字的字体。`FontFamily::named` 指定一个已安装的字体家族，
`GenericFontFamily` 指定通用字体类别。绘图时会按 `FontStack` 中的顺序依次尝试。
若希望间距始终为相应文字字号的一半，可用 `RelativeSpacing::ratio(1, 2)?`。

`annotations.text_frame` 控制文字背景框的内距、填充与描边。
`annotations.label_leader` 设置避让标签后连接标签与数据点的默认引线，
也可以单独为某个标签指定线条。图例默认无外框，热图单元格和合并的缺失行
默认无描边。用 `highlight_cells` 选中的格子沿内侧画框，保持邻格的颜色和边界。
格子很窄时，框线可能盖住整个格子，可放大图幅或减小线宽。
下面给图例加框，并用细线分隔热图单元格：

```rust
use lichtung_plot::{
    layout::RelativeSpacing,
    theme::{LegendFrameTheme, OutlineTheme},
    CategoryValues, Color, NumericValues, Plot, Theme,
};

fn main() -> lichtung_plot::Result<()> {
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
    Plot::heatmap(
        CategoryValues::new("Sample", ["A", "B", "A", "B"])?,
        CategoryValues::new("Time", ["Before", "Before", "After", "After"])?,
        NumericValues::new("Response", [0.4, 0.6, 0.8, 0.7]),
    ).theme(theme).svg("response-grid.svg")?;
    Ok(())
}
```

要按响应值着色、在格内标出样本数，可按原观测顺序提供 `annotation_values`。
`display_mask` 中的 `True` 会隐藏对应的格子，并让该格退出自动色域计算。

```python
import lichtung_plot as lp

response = [[0, 1, 2], [3, 1000, None]]
count = [[10, 20, 30], [40, 50, 60]]
hide = [[False, False, False], [False, True, False]]
grid = (lp.heatmap(grid=response).x_labels(["u", "v", "w"]).y_labels(["A", "B"])
        .color_range("robust").annotation_values(count).annotations(True)
        .display_mask(hide).size(780, 550))
grid.svg("response.svg")
```

可见响应值给出的色域为 0.06 到 2.94。右下格响应缺失，不显示样本数。
`grid.display_mask(None)` 恢复响应值 1000 的格子及样本数 50。
`grid.annotation_values(None)` 让格内重新显示响应值。
`"001"` 等原文保持原样，`cell_value_format` 只作用于数字。
Rust 可用 `NumericValues` 或 `TextValues` 设置注释，用 `BooleanValues` 设置掩码。

如果另一张表的行序不同，可从 `lichtung_plot.data` 导入 `CellValues`，
用 `CellValues.keyed(table, keys=["site", "channel"], values="count")`
按原始行键、列键匹配，把结果交给 `annotation_values`。掩码则选布尔列，
把结果交给 `display_mask`。每条记录都要有唯一的键对，矩形输入的行列位置
从零计数。`get_annotation_values_table()` 保留辅助表原序，
`get_annotation_values()` 按热图输入顺序读回注释。

Rust 可用 `CellValues::keyed(group_keys, values)?`。ndarray 用
`binding::cell_values(rows.view(), columns.view(), counts.view())?`
读取三个一维视图；Polars 用
`binding::cell_values(&table, ["site", "channel"], "count")?`。

### 颜色、渐变与色标

要让同一处理组在多幅图中保持同样的颜色，可用 `CategoricalColorMap` 按组名指定
颜色。即使图例显示别名，也要使用数据中的原名。每个名称只能出现一次，须去掉首尾
空白，不能含控制字符。隐藏图例时也要列出数据中所有组。不同组可以共用颜色，
某些组在一幅图中没有观测值也没关系。

也可给 `CategoricalColorScale` 指定一套 `QualitativePalette`。固定色板至少要为
每类提供一种颜色。可扩展色板保留已有颜色，按固定顺序补充新颜色。数据映射用
不透明的 `OpaqueColor`，单个图形和主题设置可用带透明度的 RGBA `Color`。

Heatmap、Beeswarm 和数值型 Scatter 的 `point_color` 共用
`ContinuousColorScale`（`sequential`、`diverging`、`cyclic`、`binned`），
可带匹配梯度、精确 `ColorDomain`、标量 `Normalization`（`linear`、`log`、
`symlog`、`asinh`、`power`、`two_slope`、`control_points`、`cyclic`、
`binned` 或不可移植 `function`）及 `ColorExtremes`（`under`、`over`、
`missing`）。`log` 下的非正值明确失败，不会伪装成 `under`。省略梯度时使用
主题，省略域时使用准备后的数据。在 `ColorScales` 上设置顺序或发散梯度，或在
`copy_with` 中传入该字段，都会把对应角色标记为显式设置；省略字段保留原角色设置。
常数域合法；发散域必须包含中心，中性节点位于其
精确归一物理位置。色标节点严格有序且端点精确为 0 与 1，发散色标还需要 0.5 中性
节点。内置 `ColorScales` 顺序梯度为 `#F7FBFF → #08306B`，发散梯度为
`#3182BD → #F7F7F7 → #DE2D26`。

少数极端值挤占色阶时，Python 用 `plot.color_range("robust")`，Rust 用
`plot.color_range(ColorRange::robust())?`，以第 2 和第 98 百分位数作为候选端点。
要把下界固定为零，可用 `plot.color_range("robust", lower=0)` 或
`plot.color_range(ColorRange::robust().lower(0.)?)?`。原始数据保持不变。
自选分位数用 `"quantiles", quantiles=(0.05, 0.95)` 或
`ColorRange::quantiles(0.05, 0.95)?`。`scale_group` 先汇集各成员的观测再算分位数。
`get_color_range()` 读取规则。Python 中，向 `get_scale()` 传入标尺通道或标尺引用即可读取训练后的范围。

自动连续色标与分类色标按实际挂载的角色和解析后的面板底色（浅底或深底、点／线
或面积、或混合共享作用域）统一选择。顺序、发散与周期色标的内置 OKLab 插值候选
综合核对表面对比度、灰度区分及红、绿、蓝三类色觉缺陷模拟，同时在独立热力图上保留
完整面积跨度、在发散色标的 `0.5` 位置保持精确中性色。普通点默认使用 80% 的
不透明度，分布图旁的原始观测点使用 65%，重叠处颜色更深。`Publication`、
`Nature` 和 `CHI` 用面板底色给圆点加上细边，`Science` 的主点没有描边。
分类图例沿用点的不透明度，数值色标保留原有 RGB 颜色，便于对照色条读数。
可以单独指定点的不透明度、描边或 RGBA 颜色。

当分类图形在灰度或色觉模拟下颜色相近，且对应通道未被 `point_size`、显式点形／
线型或 `group` 占用时，自动分配未占用的辅助编码：散点按 11 种交错内置点形循环
（`circle`、`plus`、`square`、`cross`、`triangle_up`、`hollow_circle`、
`diamond`、`asterisk`、`hollow_square`、`hollow_triangle_up`、`hollow_diamond`；
含 `triangle_down` 共 12 种内置命名点形，另支持自定义路径），曲线循环 4 种线型，
分类 `bar`、`horizontal_bar`、`stacked_bar` 与 `stacked_horizontal_bar` 循环
6 种低频填充纹（`Solid`、`DiagonalUp`、`DiagonalDown`、`Horizontal`、
`Vertical`、`WideDiagonal`），配以经对比度校验的同色相纹线及 `0.8 px` 内缩底色
分隔边（当 `bar_body` 外框沿用默认 `None` 时，多分类堆叠柱之间也会自动添加该分隔
边）。在高基数下辅助槽位重复时，自动分类色板会在同一辅助槽位内做明度分层。曲线加
误差带成对选择以保持可见对比；单系列位置编码柱图使用单一强调色而非循环无关分类色。
显式设置的渐变、色板和局部覆盖始终优先，并在共享色标的各图之间保持一致。相近数值
或大量分类在纯灰度下仍可能难以区分；改变背景、透明度或色板后，请结合
`publication_report` 和 `simulate_cvd` 检查实际成品。

若想让点使用热力图的渐变，可以直接把它传给色标，也可以在主题的 `ColorScales`
中明确指定。Python 的 `copy_with` 会保留省略字段原有的设置。线条可用线宽
（`line_width` 配合 `WidthScale`）或透明度（`line_alpha`）表示数值。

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
Scatter 上绘制离散色块，在各分箱边界标出数值，并可添加 `under`／`over` 端帽。
色条刻线默认朝外。图例的 `colorbar_tick_direction` 可设为 `inward`（朝内）、
`both`（双向）或 `outward`（朝外），设为 `None` 只保留数字。热力图和独立色条使用自动数字格式时，
刻度密度随可用长度调整。指定数字格式、控制点或自定义归一化函数时，刻度集合
保持稳定。紧凑的通道图例默认标出两端和范围内的中心值。指定位置可用 Rust `scale.tick_positions([1., 10., 100.])?`
或 Python `scale.with_ticks([1., 10., 100.])`。`tick_count(5)?` 或
`with_ticks(count=5)` 在数据范围内等距取五个值（包括两端），再按颜色归一化
规则确定它们在色条上的位置。

单幅热力图的竖向色带默认与单元格阵列等高。标题、端点文字和缺失值键另留空间。
`GradientLengths` 的 `heatmap_fraction` 设为 `0.75` 可将色带缩至矩阵高度的
四分之三并居中，设为 `None` 使用紧凑长度。若指定的比例太小，色带会加长以容纳
必需的刻度标签。共享图例和多分区图例使用紧凑长度。`thickness` 接受以标签字号
为单位的 `RelativeSpacing`，默认 1 em，独立于普通图例的符号宽度。

自动确定尺寸时，热力图按各列自己的标签宽度留出空间。若需固定在较窄的版面，
可以减少显示的标签或旋转标签，确保各列仍能区分。

若要用一种颜色同时表达多个测量值，可把 `ComponentColorScale` 用于图形标记
（`ColorChannel::components`）或网格（`PixelData::components`）。自动计算范围时，
只纳入各分量都有效的观测。

- 两个测量值可以用 `table` 查表，颜色数组形状为 `[ny, nx, 3]` 或 `[ny, nx, 4]`。
  选 `cells` 使用离散颜色，选 `bilinear` 在指定颜色空间内做双线性插值。
  色键可用方形或圆形。
- 若各分量有自己的色标，用 `combine` 的 `srgb_add` 或 `srgb_sub` 混色，
  各分量的不透明度相乘。两个分量共用二维色键，三个及以上分量各用一条色带。
  分箱色标保留实际箱宽，窄区间也会显示。减少刻度标签不会改变分箱边界。

在配方中按分量顺序列出各列，例如 `values = { c0 = ..., c1 = ... }`。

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

可以用 `point_alpha`、`line_alpha` 或 `fill_alpha` 表达另一个变量。
例如，可靠性越低的观测点可以画得越淡。0 表示完全透明，1 表示完全不透明。
透明点仍参与统计。最后一次设置的值会覆盖先前设置和主题中的不透明度。
用 `AlphaEncoding::theme()` 恢复主题设置。

先确定数值与图形的对应方式：

- 每行观测对应一个值时，按原始行序提供，缺失行和被筛掉的行也要保留位置。
  来源行 ID 便于查错。若直接提供雨云图中的散点，保持原来的分组和点序。
- 所有图形共用一个值时，使用 `single`。
- 如果一个值对应整个系列或一项汇总结果，请为每种分组键组合明确给出一个值。
  直方图按分箱的实际下界和上界匹配，必要时还要给出分面键。如需平均，请先自行计算。

`AlphaValues::new` 接受 0 到 1 之间的有限数。若图例还需说明这些深浅对应的
原始读数，请使用映射。Linear 和 Log10 的输入范围由两个递增的有限值确定。
Log10 还要求两端都为正数，且取对数后仍能区分。即使全部观测值相同，
也可以设定递增、递减或恒定的不透明度。超出范围的有限值采用最近端点的设置；
缺失值和非有限值会报错并指出位置。使用阈值时，等于阈值的读数归入右侧区间。

连续映射函数按数值顺序处理观测值和图例示例值，每个不同的值只计算一次；
分类映射函数按类别首次出现的顺序处理。映射保存计算结果。通过 `select`
选取子集时，可以沿用完整映射，便于共用图例。

下例比较按观测点和按系列设置不透明度的效果。连续映射的图例最多列出五个代表值。
一般系列的图例符号保持清晰，表示不透明度的示例则保留实际深浅。
仅指定固定不透明度时，不会额外生成图例分区。

```rust
{{#include ../../../../crates/lichtung-plot/examples/08_data_alpha.rs:example}}
```

### 合并或拆分图例条目

若点形表示组别，颜色表示另一个变量，读者既可以逐个查找组合，也可以分别查找点形
和颜色。五组、四色在 `LegendComposition::Combined` 下最多有 20 项；用
`Separate` 可以分成五个点形和四个色块。组合稀疏时，合并图例可能更短，
因为它只列出实际出现的组合。分开显示时，颜色图例统一用圆形，每种颜色都可以与
任一组的点形搭配。同一变量的多种样式仍放在一起。

图例符号对齐标签首行的中心。默认线段长约为条目字号的两倍，便于比较虚线。
标题默认在各自分区内居中。若要左对齐，Python 可用
`plot.guide_text_layout("title", TextLayout(alignment="start"))`，Rust 可用
`plot.guide_text_layout(GuideTextRole::Title, TextLayout::default().alignment(TextAlignment::Start))`。
分类色键的标题和多分量色键中各分量的标题也遵循这项设置。标题比条目更宽时，
下方条目按指定方式与标题对齐。颜色图例默认显示字段名和单位。在 Python 中，
`color_label(None)` 移除标题并释放该行。传入字符串或 `Text` 可重新指定标题。

`LegendSpacing.section_gap` 默认为条目字号的 1.5 倍，
也适用于同列的大小和颜色图例。`title_gap` 控制标题与本区条目之间的距离。
横排时，符号和标签之间的 `key_label_gap` 默认为 0.4 em，列间距默认为 1.6 em。
用不透明度编码数据时，分类符号保持不透明，透明度图例显示映射后的深浅。
自动图例用空方框标出
完全透明的样例所在的位置，这个框只在图例中出现。

多幅图共用图例时选择 `Shared`。Canvas 决定图例布局和边框，各图提供符号。
重复类别的文字、样式必须一致，各图的不透明度映射也要一致。先取消子图单独设置的
图例位置。若需各图分别显示图例，选 `PerPlot`。`Hidden` 隐藏图例，图中使用的
数据仍须与标尺匹配。热图、蜂群图和矩阵图各有一个专用图例区域。

下例中，G1–G5 依次用圆形、方形、菱形、上三角和下三角，并辅以线型。
H1–H4 的颜色由深到浅。沿着菱形标记就能比较 G3 在四种条件下的变化。
Python 可给 `InteractionStyle` 传 `point_shape="diamond"`，需要点形对象时
使用 `PointShape.diamond()`。

```rust
{{#include ../../../../crates/lichtung-plot/examples/06_legend_sections.rs:example}}
```

### 保存并复用完整主题

把主题保存为 TOML 文件，合作者就能读入同样的设置。保存时无需绘图或安装相同字体：

```python
from lichtung_plot import Theme
from lichtung_plot.recipe import Recipe

paper = Theme.nature().for_reading("paper")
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
