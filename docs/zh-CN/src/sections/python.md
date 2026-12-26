<a id="python"></a>
## Python：输入、绘图与可复用输出

[English](../en/index.html#python)

可以从一组测量值、NumPy 数组或数据表开始，在[54 个图族](#families)中选择图形，
添加标签后导出。同一张图既可以先快速预览，也可以作为最终图稿。
CPython 3.10 或更新版本以及可选数据包的安装见[安装](#installation)。

面板命名、坐标轴格式和图例摆放的示例见 `bindings/python/REFERENCE.md`；
编辑器也可以借助随包安装的类型提示，显示每个精确图类可用的选项。

### 绘制第一张图

把下面代码保存为 `trend.py`，在安装该包的环境中运行 `python trend.py`，
然后用浏览器打开 `trend.svg`：

```python
from lichtung_plot import line

trend = line(x=[0, 5, 20], y=[1, 2, 3]).title("Response over time")
out = trend.svg("trend.svg")
out.pdf("trend.pdf")
```

在 uv 项目中用 `uv run python trend.py` 运行。PDF 导出沿用 SVG 导出返回的
冻结 `Output`，不会重新计算统计量、布局或调用回调。更多格式、尺寸和动画见
[输出文件](#output)。

### 选择数据与变量

可以直接传入 Python 列表和元组、NumPy 数组（包括 `MaskedArray`），以及 pandas
或 eager Polars 的 DataFrame／Series。Pint、Astropy、Pint-Pandas 和 PyArrow
的用法见[从表格读取测量值](#data)；这些都是可选的数据提供库，使用 Polars
不需要 PyArrow。在构造函数和“来源加变量”调用中，`data` 是唯一的位置参数，
科学字段都通过关键字传入；同一次调用可以混用直接变量和来源选择器。Arrow C Data
和 C Stream 用于已支持的数据提供库；任意对象仅实现这些协议并不足以成为受支持的来源。
请先将其他来源转换为上述类型之一。

`col[key]` 选择一个变量，`cols[...]` 选择一个非空且有序的变量集合，即使
其中只有一列也仍是集合。裸 list／tuple 始终表示数据，不表示选择器集合。
对 NumPy 来源，整数表示列位置；对 pandas，键是完整的原始标签，包括合法的
非字符串键，因此整数键不会被重新解释成位置。对按位置选择的情况，带正负步长的
切片按逻辑列顺序选择，越界时直接报错，不会裁剪。显示标签和别名不会改变按列名
查找的方式，也不会改变观测所属的系列。

数值输入保留缺失项，`bool` 不算数值观测。NumPy `MaskedArray` 中被掩码的位置
视为缺失。pandas 的 object 列只接受字符串或空值作为分类，不能用来转换任意对象。
日期、带时区的 datetime 和时长会按精确时间坐标绑定。无时区 datetime 会被拒绝，
不会被擅自指定时区；NumPy `datetime64[D]` 和 `datetime64[W]` 数组提供日历
日期，而精度低于天的 `datetime64` 数组不带时区，不能表示时刻。Decimal、嵌套值
和 NumPy object 数组需要先在上游显式转换。表中有某列，并不代表它会被读取或转换；
只有实际绑定的列才会进入绘图。

每次绑定都会复制它用到的值。如果图保留了主数据表作为来源，之后显式执行
`.hue("condition")` 或 `.source_rows(...)` 时，会从这张当前表中重新查找列，
但不会刷新此前已经绑定好的值。单独传入一个 Series 时，无法通过它访问原表。
`data=None` 只接受直接传入的值，绝不会回退到主来源。

### Plot 与 Canvas 对象

Plot 和 Canvas 的配置方法会原地修改对象并返回它，方便连续调用。需要一份独立配置时
用 `.copy()`，它不会重新读取观测数据。把 Plot 放进 Canvas 时，会记录当时的配置、
回调和投影来源；之后修改原 Plot 不会影响已经放入的面板。

`Theme`、`Text` 和数值策略等不可变设置通过仅限关键字参数的 `.copy_with(...)`
生成新值。省略的字段保持不变；只有接口允许时，`None` 才会清除字段。设置文字的
方法在省略 `style` 和 `layout` 时保留现有设置；显式传 `None` 会清除这一层设置，
让它重新采用父级设置或主题默认值。

对 Plot 或 Canvas 调用任何最终的渲染或导出方法，都会开始一次新的渲染；无论成功
还是失败，对象之后仍可继续使用。`Output` 保存一个不可变的冻结场景，再次发布
不会重新执行回调、统计或布局。Python 回调在准备和渲染阶段运行，发布冻结的
`Output` 时不会再次运行。如果准备过程中 Python 回调抛出异常，会原样抛出该异常，
不会被后续的低层错误替换。

### 标签、单位与给定结果

Scatter 图和 Line 的附加点层都接受 `labels_at`。传入字符串显示字面文字，传入
`Text` 显示公式或富文本。在 Scatter 图上，
`plot.labels_at(col["equation"], syntax="math")` 会把选中的字符串列解析为公式；
省略 `syntax` 时按字面字符串显示。像
`[Text.math("x_1"), "control", None]` 这样的列表依次表示公式、普通标签和无标签项，
每项对应一条原始观测。可用 `plot.data(DataRole.LABELS).value` 查看捕获到的值。

在 Line 上，
`line.point_layer(samples, x="t", y="v", labels_at=col["eq"], label_syntax="math", label_alpha=0.8)`
只读取 `samples` 的行和字段。`label_layout`、`label_color` 和 `label_alpha`
只覆盖标签外观，不改变点的绘制。原来的字面类别绑定仍单独使用 `labels=`。用
`line.read_element(line.element_ref(0))` 读取第一个附加层；其中
`values(DataRole.LABELS)` 返回输入的标签，`get_point_labels()` 返回显式设置的
选项。Full 配方会保存标签请求和选择器。重建配方时，要按新坐标和行 ID 的顺序提供
替换标签，缺失标签用 `None` 占位：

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

用 `recipe.bindings()` 查看绑定名称，以及每项要求的 `value_type`。`category`
绑定接收原始字符串，只按保存的 `syntax` 解析。绑定选中某个表字段时，
替换数据要使用相同的字段键。`text_values` 绑定接受 `TextValues`，或至少包含一个
`Text` 的 list／tuple；这类替换中的字符串会变成字面 `Text`（需要标记时用
`Text.from_markup`）。Line 的直接附加点层会把 `points_labels_at` 与
`points_x`、`points_y` 一起绑定。

Line 的附加点层 `point_layer(data=None, *, x, y, ...)` 绑定独立的点，可带标签、
`Color`、半径、透明度和整层共用的图例标签。设置图例样式或布局时必须提供
`legend_label`；把其中任一项显式设为 `None` 会清除该项设置。
`Bar` 和 `HorizontalBar` 则必须提供 `category` 与 `value`，可选 `Color`、
正半径和定位系列；它们不接受点的标签、图例设置或单独的透明度。每个附加层都有
自己的行数和来源。数值参考线也可以单独指定颜色、线宽和线型；视口之外的有限几何
只会被裁剪，不会改变数据范围。

在分面图上，`point_layer` 使用与叠加相同的互斥路由参数。`facet=` 选择一个
原始面板或有类型的交叉地址（单个 tuple 键请用 `FacetKey.raw(...)` 或
`FacetCell.single(...)`）；`target="all"` 广播到所有占用面板；`target=path`
或非空路径序列选择实际面板。`split="site"` 从本层自己的来源列给每个点分配
分面，`split=["A", "B", "A"]` 直接给出键，`split_row=` 与 `split_column=`
一起使用交叉形式。split 绝不会读取宿主图的字段。`facet`／`target`、`split`
以及成对的 `split_row`／`split_column` 互斥。添加图层前会先验证这些路由，
因此键、维度、长度、空值或交集有误时，原图不会被修改。可用
`layer.get_point_target()` 读回路由（`None`、`"all"`、`FacetCell` 或
`PanelPath` 元组），用 `layer.get_point_split()` 读回
`FacetBinding.get_wrap()` 或 `get_grid()`；`DataRole.SPLIT` 与
`FACET_COLUMN` 提供相同的来源，Full 配方会为点层自己的目标和 split 字段换绑。

用 `x_unit`、`y_unit` 和目标单位方法处理带单位的测量值；
[换单位后的分布](#distribution-units)展示了样本与分箱边界的单位，以及如何通过
`stat_result()` 读回。已有的 `NumericValues` 可以直接作为 `samples`、
`value` 或给定几何的数值列传入，并保留原有单位。

样本直方图的 `.bins(edges=[0., 1., 4.])` 按 `[0, 1)` 和 `[1, 4]` 分箱。
对 `[-1., 0., 1., 2., 4., 5.]`，两箱计数分别为 1 和 3。
选择 `.stat("density")` 时两箱高度均为 0.25。内部 KDE 和 rug
只使用入箱的四个样本。若要保留所有样本并放大局部，可设置坐标轴显示窗。
`get_bins()` 读回原声明，`.bins()` 恢复自动分箱。

沿用上述箱界时，`.bin_closure("right")` 得到 `[0, 1]` 和 `(1, 4]`，各有两个观测。
整数样本可用 `.bins(discrete=True)`，范围内每个整数各为一箱的中心。
要在偶数处设箱界，可选 `.bins(width=2., center=1.)` 或 `.bins(width=2., boundary=0.)`。

若要按样本量选择箱宽，可用 `.bins(width=lambda s: 0.5 if len(s) >= 100 else 1.0)`。
每个需要分箱的 `bin_scope` 总体对应一次调用，参数为 `SampleView`。
用 `.bins(edges=f)` 可让 `f` 按原单位选择箱界。各组共用分母时，
每组也只计入自身箱界内的观测。`get_bins()` 返回原函数。
要保存完整配方，须先将函数替换为固定规则。

回到最初的左闭分箱 `[0, 1)` 和 `[1, 4]`，给上面六个样本加上
`weights=[100., 1., 2., 1., 2., 100.]`。
两箱质量变为 1 和 5。`.stat("density")` 给出高度 1/6 和 5/18，
两箱面积之和为 1。`.stat("frequency")` 给出每单位测量值上的质量 1 和 5/3。
用 `.stat("percent")` 可按百分数显示份额。`BinField.COUNT` 仍为 1 和 3，
`BinField.MASS` 读回 1 和 5。

两箱质量为 1 和 5 时，`.stat("density").cumulative("reverse")` 给出
`[1., 5/6]`，最右箱包含自身的质量。改用 `.cumulative(True)`，高度为
`[1/6, 1.]`。两个方向都按实际箱宽积分，`.cumulative(False)` 恢复密度高度。

比较各处理组的贡献时，可用
`histogram(data, samples="rain", hue="arm").stat("probability").normalization("within_panel")`。
每种颜色表示该处理组在各箱中占面板全部观测的比例。
`.stat_result(group="X")` 读取 X 组的箱表。若 `group` 和 `hue` 来自不同字段，
使用 `GroupKey.tuple((group, hue))` 选择。

用 `position="fill"` 比较每箱内各组的份额：

```python
import lichtung_plot as lp

p = lp.histogram(
    samples=[0.2, 0.3, 1.2, 1.3], weights=[2., 6., 2., 6.],
    hue=["X", "Y", "X", "Y"], position="fill",
).bins(edges=[0., 1., 2.])
counts = p.render()
probabilities = p.stat("probability").render()
```

每箱总权重为 8，X 贡献 2，所以第一幅图中 X 占 1/4。
各处理组都把自身一半的权重分配到每箱。改用组内概率后，
两组箱高相同，X 占每根柱的一半。`.position("stack")` 将各组箱高相加，
`.position("dodge")` 将各组柱子并排放置。板内各组须使用相同的箱界。
`.position(None)` 恢复默认的重叠绘制。

分面时，`.bin_scope("plot")` 让各面板共用箱界；默认的 `.bin_scope("panel")`
在各面板单独定箱。`.bin_scope(by=["site"]).normalization(by=["period"])`
按站点共用箱界，按采样时段的总质量计算份额。两项设置相互独立。

用 `.bin_space("log10", reference=1.).bins(width=1., boundary=0.)`
可按 10 的幂对正值分箱，参考值使用样本原单位。
加上 `.stat("density").bin_measure("transformed")` 可得到每个数量级的概率密度。
统计字段给出对数坐标，`result.geometry.get_bins()` 给出实际显示的箱界和高度。

给定直方图使用
`histogram(data, bin_lower=..., bin_upper=..., bin_height=..., bin_stat="density")`。
给定每个数量级的密度时，在同表传入 `decade_widths`。例如高度 0.4、0.3，
宽度 1、2，积分得到两箱的概率分别为 0.4、0.6。
可选的核密度和 rug 组件分别使用自己的 `kde_data` 与 `rug_data` 来源；不提供
来源时只接受直接值。`get_geometry()` 返回原始分箱值、统计量、科学维名称以及
提供的辅助组件。

用 `kde_overlay="match_area"` 或 `kde_overlay="expected_bin_mass"` 为直方图
叠加同量纲的 KDE 曲线。样本直方图用入箱的正质量观测拟合内部 KDE。
若要同时显示未缩放的密度曲线和边缘短线，省略叠层参数并调用
`.stat("density").composite("kde_and_rug")`。给定的 `kde_x` 和 `kde_y`
直接定义曲线。`match_area` 对非累计曲线乘
`sum(height * width)`，累计曲线按最高累计值缩放；例如等宽 2、总数 10 的
count 柱得到 `20 f(x)`。

`expected_bin_mass` 对每箱内的 KDE 积分，再用总体量乘以所得概率。
叠层沿用柱子的统计量、分母和单位。累计直方图按选定方向累加期望增量，
包含当前箱。给定曲线的分段线性积分、期望箱值的缩放和面积匹配乘积
保留精确运算直到最终显示值。`get_kde_overlay()` 读回规则，
`.kde_overlay(None)` 清除规则。结果提供 `.kde_overlay`、`.kde_scale`
和未缩放原密度 `.kde_raw`，`.geometry.get_kde()` 保存实际显示的叠层曲线。
该结果几何是显示读回而非原始密度输入；直接作为 `geometry=...` 传入会被拒绝，
不会再次缩放。需要再次套用规则时，由箱列和 `.kde_raw` 重建给定几何：

```python
import lichtung_plot as lp

plot = lp.histogram(
    samples=[0., 1., 2., 3.], kde_overlay="match_area",
).bins(edges=[0., 1., 3.])
result = plot.stat_result()
assert result.kde_raw is not None
bins = result.geometry.get_bins()
x, raw_density = result.kde_raw
raw_plot = lp.histogram(
    bin_lower=bins.bin_lower,
    bin_upper=bins.bin_upper,
    bin_height=bins.bin_height,
    bin_stat=bins.bin_stat,
    value_dimension=result.geometry.value_dimension,
    height_dimension=result.geometry.height_dimension,
    kde_x=x,
    kde_y=raw_density,
    kde_overlay="match_area",
)
raw_plot.render()
```

在 `histogram(...)` 中传入 `element="bars"`（默认）、`"step"` 或
`"frequency_polygon"`，或链式调用 `.element(...)`（`.get_element()` 读回），
即可切换箱体画法而不改变统计结果、成员或叠层。`"step"` 沿共边箱连续绘制，
不在相邻箱之间画多余回零竖线；`"frequency_polygon"` 连接真实箱中心，并保持
断开的并排子槽与 `fill` 零分母箱独立不跨组连线。完整配方与样式配方均保留
`histogram_element`。

样本 `density` 还接受可选的 `kernel`、`bandwidth` 与 `adjust` 参数，并提供同名
链式方法及 `get_kernel()`、`get_bandwidth()`、`get_adjust()` 读回。`kernel`
取 `"gaussian"`、`"epanechnikov"`、`"triangular"` 或 `"uniform"`；`bandwidth`
取 `"scott"`、`"silverman"`、按源单位给出的正绝对宽度或
`Bandwidth.absolute(h)`。显式绝对带宽允许单点或常数样本组；`stat_result()` 和
冻结结果报告实际使用的核与带宽。

`from lichtung_plot.stats import Kernel` 后，可用
`k = Kernel.function(lambda u: 1 - abs(u), support=(-1., 1.))` 定义三角核。
`density(value=[0.], kernel=k, bandwidth=2.)` 在 `x=0` 处的密度为 0.5。
`get_kernel()` 读回声明及其 `shape` 函数，结果的 `kernel` 为 `Kernel.FUNCTION`。

`violin`、`raincloud`、`histogram`、`matrix` 和 `marginal` 也接受上述三项设置。
例如 `histogram(samples=[1., 2., 4.], kernel=k, bandwidth=1.).stat("density").composite("kde_and_rug")`
按直方图网格拟合三角核密度。自动网格在常规节点对每个拟合带宽仍提供
至少四个区间时保留这些节点；否则在样本附近按带宽加密网格，保留互不
重复的精确端点，并只在空隙两端的核值均已降为零时跳过空隙。若网格在
2,048 个节点内仍无法提供该分辨率，或支撑无法表示，准备会失败。类别
样本的带宽函数可读 `g.category` 和 `g.series`。给定的曲线与另行挂载的
面板保留自己的数值和设置。

`density(value=[0.], bandwidth=lambda g: 2.0)` 的函数按输入单位给出绝对带宽。
样本有变异时，用 `Bandwidth.factor_function(lambda g: 0.5)` 取样本标准差的一半。
函数能读取组内正质量观测的原值以及对齐的 `slots`、`row_ids` 和 `weights`。
用 `get_bandwidth().callback` 读回函数。要保存可移植配方，请选用内置规则。

例如 `density(value=[0.], kernel="triangular", bandwidth=2.,
support=(-1., 1.), cumulative=True)` 保留全分布口径，
`DensityField.CUMULATIVE` 从 0.125 到 0.875。设置
`support_norm="within_support"` 后，条件累计概率从 0 到 1。
当所有正质量样本位于给定的物理边界内时，可用 `boundary="reflect"` 做边界修正。
`.support(None)` 恢复自动评估域。

`density(value=[2., 6.], weights=[1., 3.])` 在平滑前把四分之三的质量分给
第二条观测。Scott 带宽使用有效样本数 1.6 和加权样本方差 8。
`.get_weights()` 读回原权重列，`.weights(None)` 恢复等权。

`density(value=[0.], kernel="triangular", bandwidth=2.,
grid=[-1., 0., 1.], cumulative=True)` 在给定三点的密度是 `[.25, .5, .25]`，
累计概率是 `[.125, .5, .875]`。`.get_grid()` 读回原始坐标，`.grid(None)` 恢复自动布点。

比较各组在不同测量位置的份额时，先让各组在相同坐标上求值。
这里两组分布相同，质量比为 1:3。A 组占下方四分之一。
如果改用默认的组内分母，两组将各占一半。

```python
import lichtung_plot as lp

profiles = lp.density(
    value=[0., 0.], hue=["A", "B"], weights=[1., 3.],
    bandwidth=1., grid_scope="panel",
    normalization="within_panel", position="fill",
)
output = profiles.render()
```

用 `.position("stack")` 查看各组高度之和，或用 `.position(None)` 恢复重叠。
总和为零处的份额曲线断开。`.stat_result(group="A")` 保留 A 组自己的密度值。

对于已计算好的密度曲线，使用 `lp.density_curve(x=..., density=...)`，支持
`hue`、`group`、`position`、分面与物理单位。每组按原顺序保留所供 `(x, density)`
节点且不重新估计，`stat_result()` 返回 `kernel is None`、`bandwidth is None`、
`denominator is None` 及逐节点原始成员。

按站点和时段分面、用颜色区分实验臂时，`.grid_scope(by=["site"])` 让同站各
实验臂、各时段共用评估点。`.normalization(by=["site", "arm"])` 以同站同臂
所有时段的总质量为分母。用 `.get_grid_scope()` 和 `.get_normalization()` 读回
规则。整个样本共用分母时，用 `.normalization("pooled")`。

<a id="py-ecdf"></a>

`ecdf(samples=v)` 绘制经验累计分布。相同值经稳定排序后合并为一次跳跃；
`tail="at_or_below"`（默认）表示 `X <= x`，`tail="above"` 或
`complementary=True` 表示 `X > x`，`tail="at_or_above"` 表示 `X >= x`。
`stat="proportion"`（默认）、`"count"` 和 `"percent"` 选择纵轴统计量；
无权时 `count` 保留精确整数。用 `.weights(w)` 提供非负质量，并用
`.normalization("within_group" | "within_panel" | "pooled")` 明确选择分母。

计算比例时，记本组总质量为 `W`，所选分母为 `D`，本组小于或等于 `x` 的质量为
`C(x)`。上述三种尾部分别给出 `C(x) / D`、`(W - C(x)) / D` 和
`(W - C(x⁻)) / D`，其中 `C(x⁻)` 只计严格小于 `x` 的质量。
共用分母时，用 1 减去本组累计比例会把其他组也算进去。

`result.x`、`result.mass`、`result.values`、
`result.tail`、`result.stat`、`result.denominator`、`result.members(...)` 和
`result.fields` 返回实际跳跃、来源成员与字段；`EcdfField` 提供 `X`、
`MASS`、`VALUES`，分组和着色曲线还提供 `GROUP` 与 `HUE`。曲线使用原 x 单位并可转换显示目标；`y_unit` 与
`y_target_unit` 按统计量使用质量或无量纲概率单位，目标转换只在最终 binary64
值上对精确质量比舍入（包括严格尾基线和加权 count）。按原坐标升序，
`at_or_below` 和 `above` 右连续，`at_or_above` 左连续。严格递减的单位换算
会反转显示的跳点顺序并交换左右连续性，原比较关系和成员不变。
曲线不添加抖动。`complementary` 与 `tail` 不能同时声明。
非缺省分母范围会写入自动统计轴标题，显式 `y_label` 优先。

<a id="py-rugplot"></a>

`rugplot(data=None, *, value=..., side="bottom", length=None, baseline="edge", hue=None, group=None)`
在每个原始观测位置（`DataRole.VALUE`）绘制一条边缘短线（`ElementRole.RUG`），
不聚合、不抖动并保留重复观测与原行号。`value` 接受数值、时间、分类或原键列；
`side`（`"bottom"`、`"top"`、`"left"`、`"right"`）决定承载边缘与值轴方向，
`length` 为主题默认 `sampled_rug_height`（`None`/`"theme"`）或 `[0, 1]` 区间内
的显式相对长度（独立于线宽 `line_width`），`baseline` 取 `"edge"` 或另一轴上的有限坐标。
把 `lp.rugplot(value=x)` 叠加到散点图上，y 轴范围保持不变。短线在底边或顶边时，
数值基线使用 y 轴的单位和刻度变换。
可通过 `.get_side()`、`.get_length()` 与 `.get_baseline()` 读回配置。

<a id="py-eventplot"></a>

`eventplot(data=None, *, time=None, lane=None, event_sets=None, line_offsets=None, line_lengths=None, orientation="horizontal", length=None, hue=None, group=None)`
按原始观测时刻绘制事件刻痕（`ElementRole.EVENT`），保留重复时刻、空轨、原始键与逐轨
`DataRole.TIME` 独立域；单轨 `eventplot(time=...)` 不添加伪 `DataRole.LANE` 列。
`orientation` 默认 `"horizontal"`（时间在 X、轨在 Y），也支持 `"vertical"`；
固定 `length` 仅作样式，而 `line_offsets`（`DataRole.LINE_OFFSETS`）与
`line_lengths`（`DataRole.LINE_LENGTHS`）为独立逐轨原量（位置与差量单位），
先求端点 `[center - length/2, center + length/2]` 再转换到显示单位。

`dotplot(data=None, *, value=None, centers=None, edges=None, counts=None, quantile_values=None, quantile_probabilities=None, binning=None, bin_width=None, bin_edges=None, bin_closure=None, bin_scope=None, quantiles=None, layout=None, stack_direction=None, dot_size=None, stack_ratio=None, orientation=None, weights=None, weight_kind=None, hue=None, group=None)`
构造独立 `Dotplot` 图族（`ElementRole.POINT`），四种互斥输入模式覆盖分箱点图与
等概率分位点图：样本分箱点图（`value=...`，默认按组 `dotdensity` 向上堆叠，支持
固定边 `histodot`、`bin_closure`、共享 `bin_scope`、独立 `position` 及精确非负整数
频数权重），给定箱计数点图（`centers=..., counts=...` 或 `edges=..., counts=...`，
不伪造边/中心/观测行，使用 `MemberKey.repeat(...)`），样本等概率分位点图
（`value=..., quantiles=k`，与分箱选项互斥，复用既有无权 type-7 或加权质量广义逆，
支持 `layout="stack" | "weave" | "swarm"` 与 `MemberKey.level(p)`），以及给定等概率
中点集（`quantile_values=..., quantile_probabilities=...`）。只有一个结果时，
用 `p.render_with_results().results[0].value` 读取 `DotplotResult` 或
`QuantileDotResult`。有多个条目时，先按 `panel` 和 `group` 选择，再读 `value`。

```python
import lichtung_plot as lp

p = lp.dotplot(value=[0.2, 0.9, 1.1], bin_width=1.0)
result = p.render_with_results().results[0].value
assert list(result.counts) == [3]
```

<a id="py-timeline"></a>

`timeline(data=None, *, start, end=None, duration=None, lane=None, lane_lower=None, lane_height=None, overlap="overlay", hue=None, group=None)`
按互斥的 `end`（`DataRole.END`）或非负 `duration`（`DataRole.DURATION`，不捏造
`End`）绘制水平区间（`ElementRole.TIMELINE_SPAN`）。零时长保留为可见可拾取的瞬时
刻线，负值或反向区间报原始行号。省略 `lane` 时所有区间位于单轨；`overlap="pack"`
只在各自类别轨内按稳定顺序无重叠分配子行，不修改时间也不影响其他轨。成对逐段的
`lane_lower` 与正值 `lane_height`（`DataRole.LANE_LOWER`、`DataRole.LANE_HEIGHT`）
按实际纵域 `[lo, lo + ht]` 绘制横道，与分类 `lane` 及 `pack` 互斥，其纵轴单位来自
纵向定位而非时间轴。

<a id="set-diagrams"></a>
`euler` 和 `upset` 采用相同的指标列、布尔阵、计数或质量输入。`euler` 默认按互斥区域拟合面积。
例如 B 的 20 个成员全在 A 内，只有 A 的区域计数为 10：

```python
from lichtung_plot import euler

p = euler(set_keys=["A", "B"], count_mode="inclusive",
          intersections={("A",): 30, ("B",): 20, ("A", "B"): 20})
r = p.stat_result()
print(dict(zip(r.region_keys, r.region_counts)), r.diag_error)
p.boundaries(r.boundaries)
```

用 `shape="ellipse"` 允许两条半轴不等。已知边界可传入
`Geometry2D.keyed_ellipses(keys, centers, semi_axes, rotation_deg, unit="mm")`
或 `Geometry2D.keyed_polygons(keys, polygons)`。边界键顺序可以和集合顺序不同。
`r.areas` 以平面单位的平方计，`r.boundaries.get_keyed_ellipses()` 可读回原参数。
若未达到 `area_tolerance=0.01`，显式设置 `allow_approximate=True`
可绘制标有实际最大份额误差的图。另可查 `r.status`、`r.iterations` 和数值误差
`r.geometry_error`。

`mode="venn"` 表示面积仅作示意，零量也有独立区域和标签。可选至多三个圆、
四个椭圆，或给定覆盖全部组合的边界。用 `region_labels=False` 隐藏数值。

<a id="py-upset"></a>

`upset(data=None, *, membership=None, sets=None, set_keys=None, flags=None, intersections=None, intersection_mass=None, count_mode=None, unit=None, weights=None, source_rows=None)`
基于 `SetMembership`、表选布尔指标列（`sets=cols[...]`）、直接二维布尔矩阵、精确
任意精度整数计数或非负带单位质量，绘制包含交集柱、左侧边际集合柱、成员点阵与竖向
连接线及可选属性子板的 UpSet 图。集合键严格保持输入顺序与同名异型身份（如 `1` 与
`"1"`）；给定完整 `inclusive` 域要求覆盖全部非空子集（空键 `()` 表示总体）并经精确
超集 Möbius 反演核验。显示过滤（`.min_intersection(...)`、`.max_intersections(...)`、
`.sort_by(...)`、`.intersection_mode(...)`）只影响展示，不改变 `UpsetResult` 中的
全集边际、并集与总体统计。指标模式支持 `.attribute_panel(...)` 投影
`s.category("intersection")` 与附加列；给定计数／质量拒绝展开为虚假个体，只接受独立
`Plot`。

<a id="py-ohlc"></a>

`ohlc(data=None, *, time, open, high, low, close, style="candle", bar_width=None)`
在真实连续数值或精确时刻（`DataRole.TIME`）上绘制蜡烛图（`style="candle"`，
`ElementRole.WICK` 与 `ElementRole.CANDLE_BODY`）或传统刻线图（`style="ticks"`，
`ElementRole.WICK`、`ElementRole.OPEN_TICK` 与 `ElementRole.CLOSE_TICK`），保留
`DataRole.OPEN`/`HIGH`/`LOW`/`CLOSE` 及绑列宽度 `DataRole.BAR_WIDTH`。四价先在
原量单位校验 `low <= min(open, close) <= max(open, close) <= high`，错序、缺值或
非有限值报原始行号；开收相等保留可见十字，窗裁切与断轴处不造端帽。可在返回的
`Ohlc` 所有者上调用 `.style(...)`、`.get_style()`、`.clear_style()`、
`.bar_width(px=...|duration=...|data=...)`、`.get_bar_width()` 与 `.clear_bar_width()`。

<a id="py-calendar-heatmap"></a>

`calendar_heatmap(data=None, *, dates, values, week_start="monday", month_borders=True, aggregate=None, timezone=None, locale=None, show_values=False)`
按精确公历日期（`DateValues`／`datetime.date`）或带时区时刻（`TimeValues`／
`datetime.datetime`，按显式 `timezone` 或原默认显示时区换算本地公历日期）与数值
`values`（`DataRole.TIME`、`DataRole.VALUE`）绘制年度周历热图
（`PlotKind.CALENDAR_HEATMAP`）。各年分板以 1 月 1 日之前含当天的最近周首为格原点，
明确区分非活动补位格、年内未观测日、观测缺测（`None`）、真零值与空年。默认拒绝
重复本地日期，显式指定 `aggregate="sum" | "mean" | "min" | "max" | "count"`
按当地日期在原量域逐日聚合。求和要求单位可加，计数没有测量单位。
`CalendarResult.valid_counts` 记录各日有效读数个数，`members(i)` 包含缺测行。
当天只有缺测行时计数为零，没有观测行时没有值。色标单位在聚合后换算。
切换周首时，单元格（`ElementRole.CELL`）与数值标签（`ElementRole.DATA_LABEL`）
保持 `(year, date)` 原键，阶梯月界（`ElementRole.PATH`）沿新的格边绘制。
用 `stat_result()` 读取 `CalendarResult`，或读取 `render_with_results().results` 中对应条目的 `value`。

`stage_funnel(data=None, *, stage, value, series=None, encoding="width", connectors=False, show_values=False, percent_labels=None)`
绘制独立的有序阶段留存／体量漏斗（`plots.StageFunnel`、`PlotKind.STAGE_FUNNEL`，
产出 `ElementRole.FUNNEL_STAGE` 及按需启用的 `ElementRole.CONNECTOR` 与
`ElementRole.DATA_LABEL`），在 `stage` 与可选 `series` 上保留离散原键
（`DataRole.STAGE`、`DataRole.VALUE`、`DataRole.SERIES`），不按显示文本合并。
`encoding` 支持 `"width"`／`StageFunnelEncoding.WIDTH`（真实横宽成比）与
`"area"`／`StageFunnelEncoding.AREA`（真实二维多边形面积成比，支持零量、回升与
大数精确归一）。可在返回的 `StageFunnel` 所有者上调用 `.series(...)`、
`.encoding(...)`、`.connectors(...)`、`.show_values(...)`、`.percent_labels(...)`
（按同系列 `"initial"`、`"previous"`、`"total"` 计算，首段或前段为 0 时 `"previous"`
缺值）、`.value_format(...)`（`"stage_value"`）与 `.percent_format(...)`
（`"stage_percent"`）。用 `.stat_result()` 读取 `StageFunnelResult`，或读取
`render_with_results().results` 中对应条目的 `value`。

<a id="py-stem"></a>

`stem(data=None, *, position=..., value=..., baseline=None, head="circle", orientation="vertical", hue=None, group=None)`
绘制二维针状／棒棒糖图，保留真实的 `DataRole.POSITION`、`DataRole.VALUE` 及
逐点 `DataRole.BASELINE` 数据角色。`position` 接受分类、原键、数值、日期、时刻
或时长位置，并保留重复记录不聚合。`baseline` 默认使用值轴原单位下的真实零点
（随目标单位换算），也接受 `Baseline.constant(...)` 或 `Baseline.values(...)`；
对数等非线性值轴必须显式指定域内基线。`head="none"` 仅绘制杆段（`ElementRole.STEM`）
而不生成 `ElementRole.STEM_HEAD`；`orientation="horizontal"` 交换显示轴方向。
可通过 `.get_baseline()`、`.get_head()` 与 `.get_orientation()` 读回配置。

<a id="py-errorbar"></a>

`errorbar(data=None, *, x=..., y=..., arms=None, xerr=None, x_minus=None, x_plus=None, x_lower=None, x_upper=None, x_lower_only=None, x_upper_only=None, x_error_unit=None, yerr=None, y_minus=None, y_plus=None, y_lower=None, y_upper=None, y_lower_only=None, y_upper_only=None, y_error_unit=None, hue=None, group=None, center="point", caps="theme", arm_order="below_center", arm_color=None, arm_width=None, arm_pattern=None, cap_width=None)`
绘制独立的二维直角坐标误差棒图，暴露 `DataRole.X`、`DataRole.Y` 与单个复合
`DataRole.ERROR_ARMS`（`ErrorArms` / `RangeErrors` / `BooleanBinding`）。每轴在对称
（`*err`）、非对称偏移（`*_minus` + `*_plus`）与显式端点（`*_lower` + `*_upper`）
之间三选一，且至少声明一轴；只有显式标量大小才广播，长度为 1 的序列仍按观测数校验。
时间偏移采用 `Duration`，端点采用日期、时刻或时长；数值偏移先在原单位下求端点
（区分绝对量与温度差量单位），再做目标单位换算与非线性刻度变换。
`.interval_selection(..., axis=...)` 支持整图或 X/Y 独立逐轴区间选择（区分
`domain="full"` 与 `"drawn"`），并在选择前校验全部源行。窗口与断轴裁切只绘制可见段，
绝不伪造中心点、假帽或限界箭头；`ElementRole.POINT`、`LINE`、`ERROR_BAR`、`ERROR_CAP`
与 `LIMIT_MARKER` 在检查、编辑与拾取中区分所属轴与上下侧。
共用的 `center` 或 `intersects` 范围只约束带误差臂的轴。配方换绑数据列时，
各轴分别保留选择范围的原单位。

<a id="py-strip"></a>

`strip(data=None, *, category=..., value=..., position=None, orientation="vertical", native_scale=False, hue=None, group=None)`
绘制分类轴或原尺度轴上的单个原始观测点，保留 `DataRole.CATEGORY`、`DataRole.VALUE`
角色与原始行 ID（`source_rows`）。`position` 默认为 `identity`（`None`），
支持通用 `Position` 声明或 `"identity"`、`"jitter"`、`"dodge"`、`"jitter_dodge"`
简写，直接复用公共位置与散点投影、颜色、点大小、标签、编辑（`ElementRole.POINT`）
与拾取通道。`orientation="horizontal"` 仅交换显示的类别轴与量值轴，不改变数据含义；
默认 jitter 与 dodge 沿类别轴位移。可用 `.get_position()`、`.get_orientation()`、
`.get_native_scale()` 读回声明。

<a id="py-ridgeline"></a>

`ridgeline(category=..., value=...)` 沿 x 轴绘制各组的密度。
设置 `native_scale=True` 后，剂量 2、4、10 对应的相邻基线间距之比为 1:3。
最高山脊的高度等于最小正间距除以 `1 - overlap`。默认 `overlap=0.5`，
峰高为该间距的两倍。调整重叠比例不会改变密度或网格。窗口或任一轴的开区间
断轴将山脊切成多片时，各片的 `ElementRole.DENSITY_FILL` 都保留原组和来源行。

`violin` 和 `ridgeline` 共用 KDE 网格设置 `grid_scope` 与密度归一范围
`profile_scope`。山脊图默认采用 `normalization="area"`。可用
`ridgeline(curves=profiles)` 重用 `DensityProfiles` 结果，或用
`ridgeline(data, category="dose", coordinate="x", density="f")` 直接绑定表。
按人数归一时，用 `profiles.counts(...)` 提供各组实际样本数。
用 `profiles.observations(..., source_rows=...)` 单独标识观测行，与曲线节点分开。

供值小提琴图中，`inner="points"` 和 `inner="stick"` 分别使用
`INNER_POINT` 和 `INNER_STICK`，行 ID 来自观测表。独立叠加的原始点使用
`RAW_POINT`，均值标记使用 `MEAN`。用 `MemberKey.level(p).group(key)`
选择指定组的分位线。辅助列可以使用兼容单位。例如，曲线坐标以毫秒计时，
观测可以用秒；未单独注明单位的均值 1000 在目标单位为秒时显示为 1。

`DataRole.CURVES` 分别列出曲线节点表和各张已提供的辅助表的成员域。
配方用 `category_dimension` 保存原类别维度，用有序的 `group_columns` 保存
其余维度及列类型。例如，`dimension="hue"` 指名为 hue 的变量，
`dimension={role="hue"}` 指分组角色。

<a id="step-and-stairs"></a>

观测值用 `step`，区间高度用 `stairs`。`step` 默认采用 `where="post"`，
首个读数 3 从时刻 0 保持到时刻 2，末次读数 4 位于时刻 5。
`stairs` 的三个边界划出两个区间，高度分别为 3 和 7，默认 `fill=False`。

```python
import lichtung_plot as lp

readings = lp.step(x=[0, 2, 5], y=[3, 7, 4])
intervals = lp.stairs(edges=[0, 2, 5], values=[3, 7])
readings.render()
intervals.render()
```

<a id="py-filled-regions"></a>

`area(data=None, *, x=..., value=..., baseline=None, interpolate="linear", orientation="vertical", hue=None, group=None)`、
`ribbon(data=None, *, x=..., lower=..., upper=..., where=None, interpolate="linear", orientation="vertical", hue=None, group=None)`
与 `fill_between(data=None, *, x=..., first=..., second=..., condition=None, where=None, interpolate="linear", orientation="vertical", hue=None, group=None)`
共享同一套原生填面准备与几何引擎，支持数值、时间与分类／原键 `x`。`area`
在 `value` 与常量或逐行 `baseline` 之间填面（默认常量 `0.0`，对数等非线性值轴须
显式指定域内基线），产出 `ElementRole.AREA`；`ribbon` 绘制无中心线的有序区间带
（原单位下强制 `lower <= upper`，产出 `ElementRole.BAND`），可选布尔掩码 `where`
决定相邻两端有效；`fill_between` 在两条可交叉曲线间填面（产出 `ElementRole.AREA`），
默认全部填面，也可选互斥的 `condition="above"`／`"below"` 或 `where=...` 掩码。
线性交点与 `step_mid` 中点均先在原量空间精确求值后再转换到显示单位与投影；
`step_mid` 在分类轴报错，拒收 `±inf`，缺值分段不插值，提供 `.get_baseline()`、
`.get_where()`、`.get_condition()`、`.get_interpolate()` 与 `.get_orientation()` 读回。

<a id="py-summary-line"></a>

`summary_line(data, x=..., value=...)` 复用 `Stat.summary` 的归约与区间引擎，
在每个实际 `(group, hue, x)` 单元处汇总重复观测，不改变普通 `line` 的唯一 x
契约。默认计算均值且不绘制区间带；传入
`interval=DisplayInterval.levels([0.5, 0.8, 0.95], method="quantile")`（或
`method="hdi"`）即可由样本直接推导多级区间带，按宽级在下、窄级在上的顺序绘制，
保留非嵌套 HDI 的真实重叠，并可通过 `MemberKey.level(...)` 选定单个级别。
可选的 `weights`（普通权重或 `weight_kind="frequency"` 精确整数频数）、
`units`（独立抽样单位）、`missing` 与 `output_unit` 均沿用 `Stat.summary`。
单组时，`plot.stat_result()` 返回的 `StatResult` 包含中心字段（`SummaryField`）
和多级区间端点（`IntervalField`）。要读取图中实际使用的结果，可按面板和组
选取本次渲染的条目，再读其 `value`：

```python
import pandas as pd
from lichtung_plot import summary_line
from lichtung_plot.stats import DisplayInterval, SummaryField

draws = pd.DataFrame({
    "day": [1, 1, 1, 2, 2, 2, 3, 3, 3],
    "pred": [1., 2., 3., 2., 4., 6., 3., 5., 7.],
    "arm": ["A"] * 9,
})
plot = summary_line(
    draws, x="day", value="pred", hue="arm",
    statistic="median",
    interval=DisplayInterval.levels([0.5, 0.8, 0.95], method="quantile"),
)
run = plot.render_with_results()
result = run.results[0].value
assert list(result.values(SummaryField.ESTIMATE)) == [2., 4., 5.]
```

已有多级区间时，将 `(0, 1]` 内互不重复的概率依次传给 `IntervalBands`。
上下界矩阵的每一行对应一个概率，每一列对应一条原始观测。将一对端点
同时设为 `None`，即可略去该区间。折线只在这一级断开，中心和其他级别仍保留。

`line(...).band_levels(bands)` 和 `point_interval(..., intervals=bands)`
先绘制概率较大的区间，保留非嵌套的真实边界。通过 `DataRole.INTERVALS`
读回供值，用 `MemberKey.level(...)` 拾取或编辑指定级别：

```python
from lichtung_plot import IntervalBands, line, point_interval

bands = IntervalBands(
    [0.5, 0.95],
    [[1.5, 2.4, 3.2], [1.0, 1.8, 2.5]],
    [[2.5, 3.6, 4.8], [3.0, 4.2, 5.5]],
)
p_line = line(x=[1.0, 2.0, 3.0], y=[2.0, 3.0, 4.0]).band_levels(bands)
p_est = point_interval(category=["A", "B", "C"], estimate=[2.0, 3.0, 4.0], intervals=bands)
```

附着结果可用于 `Bar`、`HorizontalBar` 和 `Coefficient`；两两比较结果可用于
`Bar`、`HorizontalBar`、`StackedBar`、`StackedHorizontalBar`、`Boxplot`、
`Violin` 和 `Raincloud`。调用 `significance_attached` 或
`significance_pairwise` 时，可省略 `data` 参数（也可以位置参数或关键字传入）：
省略时使用主数据源，传入表时读取该表的列，显式传 `None` 则只接受直接值。
目标可以是普通分类变量、可选的类别／系列组合，或显式的 `target_value`、
`left_value`、`right_value` 字面量。只有显式的
`target_value`／`left_value`／`right_value`、`mark` 和 `facet` 参数会触发
标量广播；长度为 1 的普通变量仍按向量处理。`facet` 选择一个原始字面层级或
网格单元；`split` 为每条结果绑定分面变量；`split_row` 和 `split_column`
绑定网格的两维。以上作用域形式只能提供一种。

`marks` 可以是省略 `mapping` 的数值、带显式 `mapping` 的分类值，或者同时
省略二者的字面 `mark`。字面 `mark` 可以是展示用 p 值、`"ns"` 或一到四颗星。
大于等于 0.05 的数值显示为 `"ns"`，更小的数值使用常规的一到四星阈值。
`mapping=None` 无效。有序 mapping 中重复的对应关系会保留，供渲染器检查实际
使用的键。目标和分面值都使用原始层级，不是语义字段键或显示别名。检验和多重比较
调整由调用者提供，渲染器不负责计算。

`elements.SignificanceLayout` 是控制已给定两两比较的不可变局部策略。构造参数
仅限关键字：`placement`（默认 `"inside"`，也可用 `"outside"`）、`order`
（默认 `"anchor"`，也可用 `"span_ascending"`）、`hide_ns=False`，以及可选的
有限非负 CSS 像素值 `step_px` 和 `tick_height_px`（`None` 表示沿用面板主题）。
`copy_with(...)` 生成新值；对应的 getter 只返回声明的覆盖值，不计算括号位置。
两两比较图族接受 `plot.significance_layout(layout)`，并把设置复制到主图层。
传 `None` 会清除局部策略，恢复主题间距和锚点顺序；其他图族会拒绝这个调用。
`plot.get_significance_layout()` 返回当前声明或 `None`；通过 `read_element(...)`
取得的 `Layer` 快照同时提供 `get_significance_layout()` 和
`get_significance()`。使用 `"outside"` 时，图会在数值增大方向的外侧预留一段
实测宽度的区域，但不会扩大固定的数据范围；`"inside"` 则允许自动扩展数据范围。
`order="span_ascending"` 先按括号实际投影跨度排列，再按默认顺序排列。
`hide_ns=True` 只隐藏显示为 `"ns"` 的已给定结果；这些结果的声明、批次、
原始位置和分面归属都会保留。给定的数值、系列目标和来源绑定不会改变。

`Output.layout_report()` 会把每个 `LayoutNode.significance` 读成按原标注顺序
排列的不可变 `SignificanceComparison` 元组：`source_index` 是原始输入位置
（包括被隐藏的项）；`placement` 为 `"inside"` 或 `"outside"`；`is_hidden`
表示是否被隐藏；`level` 是从 0 开始、离数据最近的括号层号；`line` 和 `tips`
各包含两个以输出左上角为原点、以 CSS 像素计的 `(x, y)` 端点，隐藏时为
`None`。Full 和 Style 配方都会保留 `significance_layout`；套用 Style 配方时
只替换局部呈现策略，不会替换已给定的结果或绑定。

```python
from lichtung_plot import bar
from lichtung_plot.elements import SignificanceLayout

p = bar(category=["Control", "Treated", "High"], estimate=[1.0, 1.6, 2.1])
p.significance_pairwise(left_value="Control", right=["Treated", "High"],
                        marks=[0.04, 0.20])
p.significance_layout(
    SignificanceLayout(placement="outside", order="span_ascending",
                       hide_ns=True, step_px=14, tick_height_px=4)
)
p.encode("svg")
p.significance_layout(None)  # 恢复主题间距和锚点顺序
```

### 柱实体范围与有向记录

除样本与绝对估计值外，`bar` 还接受 `height`、`start`／`end` 以及矩阵
`heights`／`estimates` 形式。`height` 是相对 `baseline` 的有符号增量；
`start`／`end` 是有向绝对端点，不接受基线。链式 `.bar_width(...)`、
`.baseline(...)`、`.spacing(...)` 与 `.bar_align(...)` 分别声明实体全宽、基线、
组内间隙和对齐；可用 `.get_bar_width()`、`.get_baseline()`、`.get_spacing()`
与 `.get_bar_align()` 读回，用 `.clear_bar_width()` 或 `.clear_baseline()`
恢复缺省。`.spacing(gap=...)` 声明子槽比例；`data=`、`duration=`、`px=` 声明
原量、精确时长或 CSS 像素净隙。同时明给宽和净隙时，每组按逐项全宽与两侧各自
半留白围绕原锚分配。绑定向量、矩阵和 `CellValues.keyed` 按键匹配原实体。误差臂、
附着显著性标签、附加柱点、命中与配方读回共用同一份准备好的中心和端点。

矩阵按 `categories` 的顺序逐行排列，列序由 `series_keys` 指定。`minus` 与
`plus` 分别给出从柱端向下、向上的非负距离。下面第一根柱的端值是 7，
因此误差下限为 6，上限为 9。

```python
import lichtung_plot as lp

plot = lp.bar(
    categories=["Control", "Treated"], series_keys=["A", "B"], baseline=10.,
    heights=[[-3., 2.], [4., 5.]],
    minus=[[1., 1.], [2., 3.]], plus=[[2., 1.], [1., 4.]],
)
plot.encode("svg")
```

已有绝对上下限时，改传同形的 `lower` 和 `upper` 矩阵，每对上下限须包含
对应柱端。使用 `estimates` 时，矩阵直接给出柱端，即使基线非零也无需再加基线。

使用 `start`/`end` 记录或 `estimates` 矩阵时，先在原始柱端减去 `minus`、加上
`plus`，再转换两个界限。例如周期为 3 s，两侧距离为 1 s、3 s，区间为 2–6 s。
换成频率显示时，下限为 1/6 Hz，上限为 1/2 Hz。若轴的源单位为秒，即使柱端列
用毫秒，未标单位的距离也按秒解释。有符号高度要求仿射转换。

### 透明度、系列名称与数值策略

透明度是 0 到 1 之间的有限不透明度系数。list、tuple 和外部数值数组都使用同一
范围；布尔值和缺失值会被拒绝。用 `point_alpha(fixed=0.5)` 设置固定透明度，
用 `point_alpha(values)` 为每条观测设置一个值，用 `single=` 广播单个已绑定
的值，或用 `point_alpha(None)` 重置。线和填充有对应的设置方法。对宽表数据，
`Wide.cells(values)` 指向展开后的单元格，`Wide.columns()` 使用生成的列键
表示类别、系列或分面；`Alpha.keyed`、`.columns` 和 `.bins` 用于独立的键或
分箱映射。映射必须且只能从 `linear`、`log10`、`threshold`、`continuous` 或
`categories` 中选一个。键匹配原始值，不匹配显示别名。映射函数在绑定值时运行，
不会作为持久回调保存。透明度不会筛选观测、改变数值，也不会改变观测属于哪个系列。
示例见[透明度映射](#python-alpha)。

用 `series_key` 可以为整个 Scatter 图或普通 Line 命名。例如
`model.series_key("Fit")` 会在模型已有的映射键之外增加一个图例项；
`model.get_series_key()` 返回 `Text("Fit")`，传入 `Text` 时会保留完整内容
和样式。传 `False` 隐藏该系列项，传 `None` 恢复自动策略，读回时也会得到这两个
值。`host.overlay(model)` 继承这个设置；`host.overlay(model, key=None)` 只在
这次叠加时去掉名称。`key=False` 会抑制所附着主图的自动键，`key="Prediction"`
则替换它的离散项。对从图中读出的图层调用 `host.add(layer)` 时也遵循同一规则。
独立附加点层的图例项保留自己的标签。

`NumericFormat`、`NumericPrecision`、单位／区域／因子策略以及
`TickGeneration` 定位器描述的是显示方式，不会把坐标变成格式化字符串。
`NumericFormat.from_specifier(...)` 编译的是显示策略，不做数据变换。主题和文字
的规则见[主题](#themes)与[文本与注释](#text)。持久回调按各自的目标分别保存：
`numeric_format(format, target=...)` 可用于 x／y 主次刻度、次轴与浮动轴刻度、
Matrix 变量刻度、颜色／尺寸／线宽／透明度图例标签、Heatmap 数值、Coefficient
估计标签和 Waterfall 合计；专用设置方法使用相同的目标。刻度生成回调挂在 x／y
轴上，`TimeTicks` 回调挂在时间轴上。回调上下文和嵌套视图只在本次调用期间有效。
副本会保留未编辑的回调；再次渲染或导出时可能重新调用回调，发布冻结的
`Output` 则不会。

### 用 Canvas 排列面板

用 `Canvas.grid(rows, columns)` 创建网格，或用 `Canvas.mosaic(...)` 创建拼块
画布。用 `page.panel(row, column, item, name=...)` 放置内容，用
`page.reserve(row, column, min_width=..., min_height=..., name=...)` 有意预留
空白。预留空间会参与网格尺寸分配；把内容填入具名预留区时，会占满整个预留范围。
`name_panel(row, column, name)` 给已有面板命名，`slots()` 列出网格的单元、
跨度与预留情况，`overwrite=True` 会替换已有内容。跨格用 `column_span=` 和
`row_span=` 指定。

`Canvas.free()` 创建无网格画布。可以用比例 `(left, top, width, height)` 元组，
或 `LayoutRect.fraction(...)`／`LayoutRect.pixels(...)` 作为 `rect=` 放置；
也可以用 CSS 像素、`PlacePoint`、`RectRef` 或 `BoxTarget` 配合
`at=`／`box=`，或直接传入完整的 `Placement`。这些放置形式互斥。
`free_panels()` 按当前绘制顺序列出自由项。`get_rect(path)` 和
`set_rect(path, rect)` 读写 `LayoutRect` 声明（`at`／`box` 项调用
`get_rect` 返回 `None`）。`move_free_panels(...)`、
`remove_free_panels(...)` 和 `replace_free_panel(path, item)` 管理自由项，
并且不会复用原有路径。移动、删除或替换失败时不会改动画布。替换内容后，旧的
元素引用会失效，但面板的路径、名称、顺序和位置声明保持不变。
`Output.layout_report().rect(RectRef.panel(path))` 报告的是冻结后实测的矩形，
不是最初声明的矩形。

`Canvas.split(*, x_cuts=(), y_cuts=())` 用显式的 CSS 像素或比例切线创建普通
Canvas 网格。切线必须在范围内且有序；无效切线会直接报错，不会被排序或忽略。
Full 和 Layout 配方都会保存切线，Style 捕获和 `apply_style` 也会保留它们。
`canvas.subgrid(row, column, child, ...)` 在网格位置放入嵌套 Canvas；
`canvas.panel` 也接受子 Canvas，网格、跨度、按名覆盖和自由矩形形式与 Plot 相同。
嵌套面板使用带完整前缀的 `PanelPath` 寻址；嵌套的预留位置或空位用
`RectRef.slot(row, column, *, owner=...)` 绑定（默认是根网格，也可以指定所属
嵌套 Canvas）。嵌套的固定图片和冻结内容保留自己的画框，不会把内部坐标轴变成外层
Canvas 的图层。

用 `layout.TrackSize` 声明轨道尺寸：`natural()`、`fixed(px)`、`weight(w)`、
`minmax(min_px, max_px)` 和 `aspect(opposite_index, width_per_height)`。
比例轨道只参照另一方向的一条轨道（不含间隙与边带），要求宽高比有限且为正，
`opposite_index` 指向有效轨道，并且不随内容增大。用 `Canvas.align(axis, panels, box=..., edges=...)`
对齐相邻 Plot 的绘图区或整块面板框。`box="plot_area"` 要求每个成员都是只有
一个直接科学绘图区的 Plot；`"allocated"` 则把文字、元素、坐标轴、图片和嵌套
Canvas 都当作完整面板来对齐。选择器无效、成员少于两个、跨层目标，或
`plot_area` 目标不是 Plot 时都会报错，且不会改动画布。对齐只改变几何位置，
各成员保留自己的数据范围、刻度和标签。`range_group` 与 `scale_group` 按
[分面与 Canvas](#composition)中的规则共享科学坐标轴而不改变几何；数据范围冲突
或不兼容的刻度策略会在执行回调前报错。

`plot.component(item, *, side=None, gap=None, facet=None, target=None)` 可以在
绘图区旁添加本地 `Element`、`Text`、`TextPanel` 边栏，`GridLines`，借用的
`Axis` 与 `Ticks`，手写图例、表格或固定媒体内容。在分面 Plot 上，除未指定目标
的 `GridLines` 外，每个边栏组件、借用轴、`GridLines` 或浮动组件都必须明确指定
一个占用面板；未指定目标的 `GridLines` 会覆盖所有占用面板。`facet=` 指定一个
原始字面键（如果确有名为 `"all"` 的键，也可以这样指定），或有类型的交叉地址。
`target=` 接受 `"all"`、`PanelPath`、路径序列或可复用的 `PanelSelection`。
目标无效时，现有组件保持不变。`get_components()` 按顺序返回 `PlotComponent`
快照，包含 `side`、`gap`、`get_target()` 以及读取所附内容的 getter；把快照
重新附回图中时，除非显式覆盖，否则会保留原来的边、间距、目标、网格断轴和放置
位置。浮动组件使用 `plot.component(item, at=..., box=..., ...)` 或
`plot.component(Placement(...))`。Full 配方会保存浮动组件和插图。用
`GridLines.major(axis)`／`GridLines.minor(axis)` 和
`Axis.from_panel(path, axis)` 可以借用刻度位置。`Axis.from_panel(...)` 以及
独立的 `Axis`、`Ticks` 也可用于 `compose` 和 `Placement`，Full 配方会保留
坐标轴和刻度放置。`GridLines` 不能直接放进 `Placement`，而要调用不带
side、gap 的 `plot.component(item)` 附加到 Plot；Full 配方会保留
`GridLines` 组件。

`Element.group(children).layout(BadgeLayout())` 或自定义
`layout.ComponentLayout` 可以为独立分组或 Plot 的组件边栏添加响应式布局。布局
协议实现 `intrinsic(ctx)` 和 `measure(ctx, constraints)`，返回
`ComponentPlan` 或 `ComponentFitMiss`，并使用真实尺寸、基线、墨迹范围和裁剪
测量。上下文只在发起线程的本次同步调用期间有效；过期的上下文、来自其他宿主的
布局计划或放置会被拒绝，Python 异常原样传播，冻结输出不会重新运行布局。响应式
分组可以包含其他响应式分组；普通分组可以把图标和标签作为一个整体放置。Plot
图层、叠加层、`LegendSymbol.build` 和配方都不支持响应式布局。沿曲线弯曲文字
时，用 `Path2D` 调用 `Element.pathtext(path, "North", transform="local")`。

`guides.Legend` 声明、`Legend.groups([...])`、`LegendGroup`、
`LegendEntry` 和 `LegendSymbol` 都可以直接附加或放置。
`plot.legend_content(prepend=..., append=..., edit=..., replace=...)` 及 Canvas
上的对应方法会在未编辑的自动图例基础上做修改；`replace=` 不能与增量关键字同时
使用，不传参数则会恢复自动生成。`get_legend_content()` 返回只读的
`LegendContent` 快照。`LegendRef.group(...)`、`LegendEdit` 和
`LegendAnchor` 可以定位自动图例中的分组和条目，用于替换、插入、删除、移动或
更新；引用要求图仍保留自动图例。`Legend.shared()` 和
`Legend.from_panel(path)` 可以通过 `Canvas.panel(Placement(...))` 或浮动的
`plot.component(...)` 移动当前生效的整份图例。每份图例只能有一个可编辑的
放置目标，而且共享图例或来自其他面板的图例不能作为侧边图例栏附加。Full 配方会
保存手写图例、图例编辑和通过面板引用移动的图例。`LegendSymbol.image(asset, ...)`
直接包装 `ImageAsset`，不会再次读取路径。`LegendSymbol.build(callback, ...)`
在每次有效操作中通过回调生成一次图例键，异常会原样传播，之后可以重试。
`LegendGroup.colorbar(scale, ..., domain=...)` 和 `AlphaMapping` 用于构造
独立的色条或透明度声明；定义域冲突会立即报错，没有定义域的色标会在准备阶段
校验。

### 分面：拆分单图与共享轴

用 `facet_row`、`facet_column`、`facet_grid` 或 `facet_wrap` 拆分一张图
（Rust 中对应的 `FacetSpec` 见[分面与 Canvas](#composition)）。图放进 Canvas
后，每个分面面板各自保留一个路径，例如
`PanelPath.root().panel(name).facet(("N", "dry"))`，Rust 中则是
`PanelPath::from((0, 1)).facet("B")`。分面地址沿用 `layout` 中只按层级区分的
模型：`FacetKey.raw(key)` 把 tuple 或其他原始键保留为一个层级，
`FacetKey.nested(*levels)` 组合两个或更多层级，`FacetMargin.total()` 选择
一个不同于字面 `"all"` 的总计。`FacetCell.single(level)` 和
`FacetCell.grid(row, column)` 用于构造地址；单个 tuple 键要使用
`FacetCell.single(...)`，因为二元组地址表示网格单元。相等与哈希会区分那些按
Python 相等比较会合并的值，例如 `True`、`1` 和 `1.0`，以及 `-0.0` 和
`0.0`。字面 `"all"` 仍是原始键；`target="all"` 才会广播。

用 `p.facet_empty("keep")` 显示已有层级之间缺失的组合。可用
`p.text_annotation(TextPosition.axes(0.5, 0.5), "No sample", facet=("S", "dry"))`
添加说明。比例从左下角起算；空面板可以设置主题和显式相对位置的文字，但没有数据
坐标轴。默认是 `"drop"`；`Plot` 和 `Faceted` 都用 `get_facet_empty()`
读取该策略，独立根用 `Faceted.facet_empty(...)` 设置。

`theme_in(theme, facet=... | target=...)`、`axis_in(...)` 和
`get_theme_in(path)` 用于设置或读取局部的主题和坐标轴覆盖。只保存显式的主题
覆盖：根图主题或默认主题以及继承来的主题不会变成逐面板设置；`target="all"`
会为每个占用面板写入显式覆盖。`theme_in(None, ...)` 清除覆盖。`axis_in`
接受与 Plot 相同的选项和局部次轴，并根据调用时接收图的状态整体校验，失败时
不做任何改动。`Plot` 和 `Faceted` 都提供
`select_panels(*, row=None, column=None, margins=True)`，它会立即检查原始键
规则，返回可复用的 `layout.PanelSelection`，不保留对原图的引用。把它作为
`target=` 传入时，会针对当前接收图重新解析。`Plot.component(...)` 的边栏、
`GridLines`、借用轴和浮动放置也使用同一套 `facet=`／`target=` 解析规则，
包括 `PanelSelection`。

`facet_space("equal" | "by_x_span" | "by_y_span" | "by_both")` 和
`get_facet_space()` 设置和读取面板轨道的尺寸分配。`facet_axes(mode, labels=None)`
控制主轴刻度标签，并拒绝 `mode="outer", labels="all"`。`facet_shrink(bool)`
决定位置按最终绘制几何（`True`）还是原始样本（`False`）训练，只接受
Python `bool`；`get_facet_shrink()` 在设置前返回 `None`。
`facet_scales("fixed" | "free_x" | "free_y" | "free")` 和
`facet_order(*, rows=None, columns=None)` 会原子地更新分面根，输入有误时顺序、
主题和尺度都保持不变。`get_panel(PanelPath)` 返回同图族的独立 Plot，带有自己
的回调和主题设置；`replace_panel(path, plot)` 替换一个原始键，旧的快照仍然
独立。Full 配方保留取得面板时的顺序，并通过 `RecipeFigure::Faceted` 重建；
共享尺度的冲突会在准备阶段检查，可改用 `free_y` 或其他相容设置重试。

独立的 Plot 通过 `facet_series(panels, *, layout=...)` 组成 `Faceted` 根。
`panels` 是按顺序排列的 `(原始键, Plot)` 对，`layout.FacetLayout` 选择按行、
按列、网格或折行排列。迭代时每一项都会保存为快照，不保留外部 Python Plot 或
来源表；重复键、维度错误、空输入或非 Plot 项会尽早报错。`Faceted` 支持
`copy`、尺寸设置、主题与图例策略、`source_rows`、`theme_in`、
`select_panels`、`facet_scales`、`facet_order`、`facet_axes`、`preflight`、
`layout_report`、渲染和拾取、常规发布方法、`compose`，以及 Full 的
`get_recipe`／`recipe`。它还提供 `elements`、`element_ref`、
`element_info`、`element_properties`、`read_element` 和受支持的元素编辑方法，
以及 `data_roles`、`data`，参数、引用和错误都与 `Plot`／`Canvas` 相同。
用 `series.legend_policy("shared").legend_composition("separate")` 可以把各
独立面板中相容的键合并成一份带分节的图例；`"hidden"` 隐藏图例，
`"per_plot"` 恢复各图自己的设置。共享尺度冲突会在准备阶段检查；
`get_panel` 仍返回各面板自己的本地图例。

### 从表或数组按组绘图

`facet_map` 从表或数组构造 `Faceted`。把局部名称映射到来源选择器，即可声明
绘图函数会读取哪些列。例如，按站点绘制质量随时间的变化，再按地区汇总：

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

每个占用面板都会收到只读的 `data.PanelData`。`s.data` 只包含通过
`numeric`、`category`、`boolean` 或 `id` 声明的字段；`s.slots` 给出它在
父数据中的行位置，`s.source_rows` 给出绑定的行 ID。直接传入原生列可以保留
这层行对应关系。重新绑定 ID 会重新运行受影响的绘图；渲染和重排不会。

`page.map_facets(draw, target=selection, mode="overlay")` 添加图层；默认的
`mode="replace"` 替换子图，也可以用 `facet=` 指定单个分面。一批操作失败时，
之前的子图仍保留。`facet_margins(over=..., mode="independent", draw=...)`
只按点名字段汇总；默认的 `"nested"` 还会汇总内层字段。`facet_shrink(False)` 会让位置训练也纳入
对应的原始测量。函数绘图只在当前进程内有效。

如果图已经按行分面，`plot.map_facets(lp.scatter)` 会用已捕获的 X、Y 列构造
新的根图。传入 `draw_options={"y": "mass"}` 可以额外使用一列；只有新选的列
会从表中读取。函数绘图可以通过 `s.x` 和 `s.y` 读取原有的 X、Y 角色。原图及其图层
与新根图相互独立。使用原生构造函数时，把参数放进 `draw_options`，例如
`lp.facet_map(table, row="site", draw=lp.scatter, draw_options={"x": "time", "y": "mass"})`；
`map_facets` 和 `facet_margins` 也支持同样的写法。构造函数会自动收到面板
字段，所以不需要再传 `data`。这些绘图可以保存进 Full 配方。

完整的 Plot 配方也可以经由 `PanelDraw.recipe` 复用，例如
`draw=PanelDraw.recipe(Recipe.read("pair.toml"), bind={"data": PanelRole.DATA})`。
`Recipe` 从 `lichtung_plot.recipe` 导入，`PanelRole` 从
`lichtung_plot.data` 导入。该绘图会保存配方声明，并且只从传入表中读取你绑定的
字段，绝不会读取子配方默认的文件。`PanelRole.X`、`Y` 和 `VALUE` 要求父面板
确实有对应角色；仅有一列名为 `"x"` 并不会创建角色。

把已有的 `Plot` 作为 `draw=` 传给 `facet_map`、`map_facets` 或
`facet_margins` 时，每个目标都会得到独立的快照，各自拥有行、ID、坐标轴和回调。
在父图上修改 `source_rows`、`hue` 或 `group` 不会改写它，之后修改源 Plot 也
不会影响已挂载的副本。Full 捕获会把它保存为 `draw.plot`；投影的
`PanelDraw.recipe` 保存为 `draw.recipe`；函数绘图只在当前进程有效，Full 捕获
会报告实际的绘图路径（这里是 `faceted.map.draw`），不会再次运行函数。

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

`lp.marginal(data, x=..., y=..., joint=..., top=..., right=...)` 会在
`PanelPath.root().marginal(region)` 挂载各区域的图。
`MarginalRegion.JOINT`、`MarginalRegion.TOP` 和 `MarginalRegion.RIGHT`
选择区域。Joint 接收成对的 X、Y 值；Top 接收成对的 x 作为 `Value`，Right
接收成对的 y 作为 `Value`。函数绘图通过 `s.x`／`s.y` 或 `s.value` 读取
投影结果；已有的 `Plot` 保留自己的行。Right 的物理 X 轴是统计量轴，所以对
`right=lp.qq` 来说，`axis_in("x", target=right, ...)` 修改的是理论正态分位数
轴。观测在 Right 中纵向排列，在 Top 和单变量 Matrix 单元格中横向排列。
`get_panel(path)` 返回采用物理坐标轴的独立快照。需要时，它的 Full 配方会记录
`axis_order = "transposed"`，例如 Right 直方图或 Top Q-Q 图；挂回同一侧时
坐标轴和图层都会保留。独立捕获的投影 `xy`／`samples` 配方会保留不连续的
`row_slots`，以及原始列位置和 ID（`row_slots` 仍要求列长度为原始长度）；
回调格式器等无法移植的声明会在捕获时报出实际原因。如果希望新数据重新计算成对
归属，请导出父图。`theme_in(None, target=path)` 会清除显式覆盖。

`lp.matrix(data, x_vars=cols[...], y_vars=cols[...], corner=True)` 选择由原始
键组成的有序矩形。`PanelPath.root().matrix(x, y)` 和 `pair_mark(x, y, ...)`
按原始键寻址；`corner` 会在匹配键之前按位置遮罩（行对角线右侧的列），因此被
遮罩的键对不能再使用 `pair_mark`。`pair_mark` 覆盖一个已占用的键对，
`clear_pair_mark` 则恢复 `diagonal`／`off_diagonal`／`lower`／`upper`
规则；如果没有其他规则，清除最后一个键对会恢复原生 Matrix 配方。
`theme_in` 和 `axis_in` 接受显式区域路径，或用 `target=[...]` 列表选择
已挂载的图。未挂载的原生默认区域（没有挂载子图的内置核密度、密度或散点）
必须单独选择，因此混有原生默认区域和已挂载区域的批量操作会整体失败，不做部分
修改。插图的 `target` 批量规则不同，可以同时选择两类区域。按行分面的图也
接受 `facet=`。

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
把子 Plot 保存为快照，放入父图最终的科学绘图区，并返回原父图。裸
`(left, top, width, height)` 元组按父图最终绘图区的比例计算；固定 CSS 像素用
`LayoutRect.pixels(...)`，也可以用 `LayoutRect.fraction(...)`。分面父图必须
给出 `facet`（一个字面原始分面键或交叉键；`facet="all"` 只匹配名为 `"all"`
的字面键，绝不表示广播）或 `target`（`"all"` 广播；`PanelPath`、
`PanelSelection` 或路径序列用于选择面板）。这两个关键字互斥，显式目标必须
指向占用面板。Matrix 和 Marginal 都可以作为插图的子图。要在复合图内部放置插图，
给 `target` 传一个或多个显式区域路径，例如
`PanelPath.root().marginal(MarginalRegion.RIGHT)`；各区域使用自己的最终绘图区
和同一个原始插图编号。

`connectors=True` 会把源区域的框连到插图。没有 `source_window` 时，子图坐标轴
必须与父图对应，渲染器才能根据子图实际最终窗口推断父图区域框。传入
`AxisWindow2D(x=(lo, hi), y=(lo, hi))` 作为 `source_window`，可以在父图数据
坐标中标出一个明确区域，而不改变子图窗口；其类型化的数值、日期、时刻和时长
边界及校验会保留纳秒、时区元数据和 fold 读回。每个选中的子图位于
`PanelPath.root().facet(key).inset(index)`（单面板父图为
`PanelPath.root().inset(index)`），嵌套时按声明顺序追加 `.inset(...)`。
广播会在每个占用面板挂载相互独立的实例。`PanelPath.inset(index)` 按非负
整数协议接受 `SupportsIndex`。子图的文字度量、轮廓、元素、编辑、投影、拾取、
嵌套插图和多次 Canvas 挂载，都通过各自实际的 `PanelPath` 解析。附加时会在
rect／target 转换和 `PanelSelection` 解析之前先快照接收图，并快照子图的配置与
回调，不保留子 Plot 的引用。如果转换期间父图发生变化，插入会失败且不做任何改动；
Python 异常会原样传播。Full 配方会保存插图和子图绑定。

`Canvas.facet_zoom` 挂载两个可编辑面板，分别名为 `context` 和 `zoom`。
可以只给 `x_limits`、只给 `y_limits`，或两者都给；细节图使用相同观测，未指定
的坐标轴跟随全貌图，包括自动范围。只给 x 范围时，第一次渲染会共享 y 范围。
下面示例再为峰值单独设置 y 窗口，并在全貌图上标出稍宽的区间：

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

`source_window` 只改变全貌图上的标记。省略它时，参照带和两条连线会跟随细节图
的实际窗口。用 `show_region` 和 `connectors` 分别控制它们的显隐。`side` 把
细节图放在 `left`、`right`（默认）、`top` 或 `bottom`；`zoom_ratio`
设置它的相对轨道权重。`get_panel` 返回独立的 Plot。修改挂载的细节图时，可以用
`page.axis_in("zoom", "y", window="auto")`，或用
`page.set_zoom_region(ZoomRegion("context", "zoom", inherit_axes=("y",)))`
让它重新跟随全貌图。`page.remove_zoom_region("context", "zoom")` 会解除两者
的关系，但保留两个面板。

### 表格与可复用配方

`Table` 声明和独立的 `Cell` 通过同一个
`plot.component(..., side=..., gap=..., facet=...)` 边栏接口附加。挂载后的表格
会保留单元格值、来源、显示覆盖、跨度、表头、轨道、数值格式，以及显式设置或
构造时默认的主题；`get_components()[i].get_table()` 返回隔离的 `Table` 快照
（其他类型返回 `None`）。重新附加这个视图时，side、gap、目标和主题保持不变，
不会替换来源表。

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

配方会保存实际使用的输入选择和配置，因此以后只需提供新的观测值，不必把旧数据
写进 TOML。用 `get_recipe()`／`recipe(path)` 取得 Full 配方；用
`get_recipe(scope="style")` 和 `apply_style(...)` 迁移相容的外观，同时保留
目标图的数据和文字。在 Canvas 上，`get_recipe(scope="layout")` 会保留具名网格
位置和布局策略，供之后填入内容。用 `recipe.build(...)` 重建 Full 配方，先用
`recipe.bindings()` 查看绑定名称和各项要求的类型。Full 配方会重建出具体的图或
图族对象。函数、进程内回调和不可移植的声明会在捕获时报出具体原因，不会被静默
替换。`CompositionPlan` 在自身的原生图或固定图片基图之上保存有序的放置列表。
Rust 中对应的接口是 `get_recipe`、`get_recipe_with_scope`、
`recipe::Bindings` 和 `build_with`；重建 Full 配方会返回实际的
`RecipeFigure` 变体。

要让文字沿路径弯曲，用 `plot.pathtext(route, "North", bend=True)` 或
`Element.pathtext(route, "North", bend=True)`，其中 `route` 可以是 `Path2D`
或实时 `ElementRef`。独立表可用
`plot.pathtext(text="North", data=track, x="east", y="north", bend=True)`。
用 `element.get_path_text().bend` 读取该设置。连续弯曲的文字需要导出为轮廓
SVG 或 PNG。Full 配方会保存 `guide.bend`，以及原 `Path2D` 或独立图层的
`x`／`y` 选择；重建后要向新图重新取得引用。用 `repeat_groups(true)` 为每个
原始连接组加标签，用 `group(key)` 修改单个标签。Style 配方按具名图层及其分组
中相同的位置匹配路径标签，保留目标的文字、路径、方向、站点、弯曲、间距和逐组
编辑；普通文字元素不能代替路径标签。

### 完整 Python 参考程序

下面四个示例使用受支持的输入方式和同一个原生渲染器。按[运行完整示例](#build-docs)
选择 Python 环境后，从仓库根目录运行其中一个，例如：

```sh
"$LICHTUNG_PYTHON" -I -B bindings/python/examples/scientific_composition.py
```

不传参数时，示例会把结果写入当前工作目录；传一个可选目录参数可重定向输出。
每份完整源码都包含输入构造、图组编排和三种发布方式。

<a id="python-inputs"></a>
### 同一份实验数据的四种输入方式

[English](../en/index.html#python-inputs)

![用原生 Python、NumPy、pandas 和 eager Polars 展示同一份合成实验数据](gallery/python-inputs/four_inputs.svg)

四个面板绑定相同的时间、响应和分组。NumPy 按位置选择列，pandas 和 Polars
按名称选择字段。表中未使用的 pandas Decimal 列与 Polars Struct 列说明：只绑定
所选变量不会转换整张表。四个面板都标注了相同的物理量和单位。

```python
{{#include ../../../../bindings/python/examples/four_inputs.py:example}}
```

[完整源码](examples/lichtung-plot-python/four_inputs.py) ·
[原尺寸 SVG](gallery/python-inputs/four_inputs.svg) ·
[可选择文字 SVG](gallery/python-inputs/four_inputs_text.svg) ·
[PNG 预览](gallery/python-inputs/four_inputs.png) · [Python 接口](#python)

<a id="python-figures"></a>
### 科学组合图：四种不同的输入形式

[English](../en/index.html#python-figures)

![Python Line、Bar 区间、不可用 Forest 估计及带注释 Heatmap](gallery/python-figures/scientific-composition.svg)

Line 面板使用宽表形式的 y 数据，保留真实时间坐标，并分别绘制两个系列。
Bar 使用给定的示意边界，不从样本计算置信区间。Forest 用显式状态标出不可用
估计，而不是根据空值推断。Heatmap 上的黑色轮廓标出人工选中的示例单元格；
这个布尔掩码只是显示选择，不是统计标记，也不会筛选数值。四个面板都使用合成
数据，并标注各自的物理量。

```python
{{#include ../../../../bindings/python/examples/scientific_composition.py:example}}
```

[完整源码](examples/lichtung-plot-python/scientific_composition.py) ·
[原尺寸 SVG](gallery/python-figures/scientific-composition.svg) ·
[可选择文字 SVG](gallery/python-figures/scientific-composition-text.svg) ·
[PNG 预览](gallery/python-figures/scientific-composition-preview.png) · [Python 接口](#python)

<a id="python-alpha"></a>
### 透明度映射：给定覆盖度不等于置信度

[English](../en/index.html#python-alpha)

![Python 分类观测透明度与数值 Heatmap 单元格透明度](gallery/python-alpha/alpha-mappings.svg)

Scatter 映射把给定的覆盖类别转换为不透明度值；Heatmap 对给定的覆盖比例使用
线性透明度映射。信号数值和颜色仍与覆盖度分开。两种映射都不表示统计置信度，
透明度也绝不会筛选观测或改变其数值。

```python
{{#include ../../../../bindings/python/examples/alpha_mappings.py:example}}
```

[完整源码](examples/lichtung-plot-python/alpha_mappings.py) ·
[原尺寸 SVG](gallery/python-alpha/alpha-mappings.svg) ·
[可选择文字 SVG](gallery/python-alpha/alpha-mappings-text.svg) ·
[PNG 预览](gallery/python-alpha/alpha-mappings-preview.png) · [Python 接口](#python)

<a id="python-results"></a>
### 独立观测与给定比较

[English](../en/index.html#python-results)

![Python 给定趋势和区间带，以及带观测与比较括号的 Bar](gallery/python-results/supplied-results.svg)

Line 显示四个给定的趋势位置及其区间带，同时叠加六个独立观测，并为整个点层
增加一个图例项。Bar 有三个给定区间、六个独立点和两项给定比较。字面值
`left_value="Control"` 会同时用于两个右侧比较，不会把长度为 1 的变量猜测为
广播。区间边界和展示用 p 值都是示意值：渲染器不拟合趋势、不计算检验，也不
调整 p 值。

```python
{{#include ../../../../bindings/python/examples/supplied_results.py:example}}
```

[完整源码](examples/lichtung-plot-python/supplied_results.py) ·
[原尺寸 SVG](gallery/python-results/supplied-results.svg) ·
[可选择文字 SVG](gallery/python-results/supplied-results-text.svg) ·
[PNG 预览](gallery/python-results/supplied-results-preview.png) ·
[Python 接口](#python) · [返回图库](#gallery)
