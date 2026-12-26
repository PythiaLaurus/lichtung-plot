<a id="data"></a>
## 数据与表格

[English](../en/index.html#data)

lichtung-plot 使用自己的不可变类型（`NumericValues`、`CategoryValues`、
`BooleanValues`）和明确的科学输入类型，不依赖 dataframe 运行时。绑定时会把给定
数据复制为快照，所以之后再修改原数组或表格，不会影响已经创建的图形。外部容器应在
应用边界先转换或投影，再交给绘图器。

### 数值、缺失值与类别

数值保留每个原始行位置，缺失情况单独记录。缺失项和 NaN 含义不同：不可用值或非有限
值是否显示，由具体图族决定。`SourceRows` 携带原始行标识，供诊断和输出元数据使用；
这些标识不是压缩后数组中的位置。请把行位置、来源标识和原始类别标签分开保存；过滤
数据时，也要同步过滤所有关联通道。

类别默认按首次出现顺序排列。显式顺序必须恰好列出每个渲染类别一次；按数值排序时，
每个类别必须对应一个明确的值。`Labels::humanized()` 改变显示文字，
`Labels::raw()` 保留原始拼写，别名则覆盖显示标签。这些设置都不改变底层的类别键；
完整类别集合还会检查显示名称是否发生歧义。

为离散 `group` 和 `hue` 绑定数据时，空值所在的位置仍记为缺失。用元组或区间作键时，
其中每个分量都必须能标识类别。例如，`("site", 3)` 和 `("site", 3.0)` 是两个不同的键。
含 NaN 的元组不能标识分组。若要把站点未知的观测归为一组，请在绑定前给它们指定
明确的标签，例如 `"未知站点"`。

### 从表格读取测量值

仪器以毫米记录读数，报告需要用厘米显示。使用 PyArrow 22.0.0 时，把单位写在字段上，
再从表中选取该字段。第二次实验缺少读数，第三次实验仍留在原来的位置：

```python
import pyarrow as pa
import lichtung_plot as lp
from lichtung_plot.data import DataRole

field = pa.field("rise", pa.float64(), metadata={"org.lichtung.plot.unit": "v1:mm"})
schema = pa.schema([pa.field("run", pa.int32()), field])
readings = pa.Table.from_arrays([[1, 2, 3], [10., None, 25.]], schema=schema)
plot = lp.scatter(readings, x="run", y="rise").y_target_unit("cm")
y = plot.data(DataRole.Y).numeric()
assert y.unit.expression == "mm"
assert list(y.converted("cm")) == [1., None, 2.5]
plot.save_with("rise.svg", "svg")
```

读回的存储数据仍保持毫米单位（`y.unit.expression == "mm"`），
`converted("cm")` 则按显示需要换算，并把缺失项留在原位置，得到
`[1., None, 2.5]`。保存的图形以厘米显示 y 轴。

把数据保存为 Parquet 时要保留 Arrow schema；如果只传入 `readings["rise"]`，
字段元数据会丢失。自定义单位还要把 `unit.to_arrow_metadata()` 的 UTF-8 字节
写在同一个字段键（`org.lichtung.plot.unit`）下，让单位定义随字段一起保存。

也可以把 Pint 或 Astropy 量作为 `y` 传入，或选取 Pint-Pandas 列。FITS、ECSV
和 VOTable 文件请先用 Astropy 读取，再传入得到的 `Table` 或 `QTable`。例如，
`mJy` 通量列可用 `.y_target_unit("W/m^2/Hz")` 显示。Astropy 表中的 `ct`
表示计数；自行声明这个单位时请写 `count`，因为科学单位语法中的 `ct` 是克拉。
支持的数据提供库版本见
[Python 参考](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md#bind-measurements-and-arrow-columns)。

### 配方中的 CSV 与 TSV 列

无表头文件的首列是时间、末列是水深时，可以把第一行也当作数据，读取后再指定名称：

```toml
[bindings.data]
path = "readings.csv"
has_header = false
schema = [{ source = { index = 0 }, dtype = "u16" },
          { source = { index = -1 }, dtype = "f64" }]
null_values = [{ source = { index = -1 }, values = ["NA"] }]
column_units = [{ source = { index = -1 }, unit = "mm" }]
key_map = { time = { index = 0 }, depth = { index = -1 } }
```

可用 `lichtung-plot check` 验证完整示例
`crates/lichtung-plot-cli/examples/headerless/depth.toml`。位置从零开始，`-1`
随当前文件宽度指向最后一列。表头重复时按位置选择；表头唯一时，
`schema = { depth = "f64" }` 和 `null_values = { depth = ["NA"] }` 是简写。
同一个列表里可以混用 `source = "0"`（原始表头名就是 `0`）和
`source = { index = 0 }`，前提是它们指向不同列。在单个选项列表中，每个物理列
最多声明一次；字符串列表 `null_values = ["NA"]` 则对所有列生效。

Rust 中把 `BindingSelector::index(-1)` 传给 `BindingSource::schema` 和
`field_null_values`，也可与 `BindingSelector::key("time")` 混用。Python 中
`recipe.set_binding_source("data", path, has_header=False, schema={0: "u16", -1: "f64"}, null_values={-1: ["NA"]})`
只接受普通 `str` 和 `int` 键，会拒绝布尔值。直接用内存数据覆盖绑定时，文件读取
选项、文件单位和键映射都不会生效。

### 按实际剂量放置各组

4 mg 距离 2 mg 比距离 10 mg 更近。设置 `native_scale=True` 后，两个间距
之比为 1:3。2 mg 处的两次观测合并成一根均值为 2 的柱。另加的 7 mg
观测点正好落在 4 mg 和 10 mg 中间。

```python
import lichtung_plot as lp
from lichtung_plot.data import NumericValues
from lichtung_plot.stats import SummaryField

dose = NumericValues.measured([2., 2., 4., 10.], "mg")
p = lp.bar(category=dose, samples=[1., 3., 5., 7.], native_scale=True)
p.add(lp.Layer(lp.Element.point(),
               x=NumericValues.measured([7.], "mg"), y=[6.]))
assert list(p.stat_result().values(SummaryField.ESTIMATE)) == [2., 5., 7.]
svg = p.render().encode("svg")
```

```rust
use lichtung_plot::{NumericValues, Plot};

let dose = NumericValues::new("dose", [2., 2., 4., 4., 10., 10.]);
let response = NumericValues::new("response", [1., 3., 4., 6., 5., 9.]);
let boxes = Plot::boxplot(dose, response).native_scale(true).x_unit("mg")?;
assert!(boxes.get_native_scale());
```

默认各组等距。对分组图调用 `p.native_scale(False)` 可恢复等距排列。
`"001"` 等字符串始终按类别处理。要颠倒实际位置的显示方向，在对应轴上
使用 `x_reversed(True)` 或 `y_reversed(True)`。

相对宽度取各分面中不同位置的最小正间距。对数轴上，相同倍数对应相同
间距。日期按公历日定位，瞬间按实际经过的时间定位，时区偏移不同的两个
当地时间可能是同一瞬间。使用带时间类型的列可以保留纳秒精度。

### 分开显示重合的观测点

两条记录的剂量和响应值相同。为每条记录指定稳定的 ID，调换行序后，
同一条记录的水平偏移量就会保持不变。这里的水平偏移最多为 0.25 个
剂量单位，第二步将所有点向上移动 3 个 CSS 像素。

```python
import lichtung_plot as lp
from lichtung_plot.plots import Position, PositionOffset

offset = Position.jitter(x=0.25, seed=7).then(
    Position.nudge(y=PositionOffset.px(-3))
)
plot = lp.scatter(x=[10., 10., 12.], y=[2., 2., 3.])
plot.source_rows([42, 17, 9]).position(offset)
frame = plot.render_for_picking()
plot.position(None)
```

```rust
use lichtung_plot::{
    data::SourceRows, plots::{Position, PositionOffset}, NumericValues, Plot,
};

let offset = Position::jitter().x(0.25).seed(7)
    .then(Position::nudge().y(PositionOffset::Px(-3.)));
let plot = Plot::scatter(
    NumericValues::new("dose", [10., 10., 12.]),
    NumericValues::new("response", [2., 2., 3.]),
)
.source_rows(SourceRows::new([42, 17, 9])?)
.position(offset);
let frame = plot.render_for_picking()?;
let centered = plot.position(None);
```

`get_position()` 返回声明的步骤。抖动后仍可能有点重叠。在 Python 中
用 `width=0.2`，在 Rust 中用 `.width(0.2)`，可将半振幅设为最小剂量间距的
五分之一。在时间轴上，用时长指定经过的时间。点标签随点一起移动，
拾取时仍能读到原始测量值和来源 ID。

### 将各组并排放置

剂量为 10 时，两组的响应相同。沿剂量轴给各组分配不同位置。剂量为 12 时
只有 A 组，默认仍保留它在左侧的位置；设置 `compact=True` 可让它居中到 12。

```python
import lichtung_plot as lp
from lichtung_plot.data import GroupDimension
from lichtung_plot.plots import Position

offset = Position.dodge(by=[GroupDimension.GROUP], compact=True)
plot = lp.scatter(x=[10., 10., 12.], y=[2., 2., 3.])
plot.group(["A", "B", "A"]).position(offset)
frame = plot.render_for_picking()
```

```rust
use lichtung_plot::{
    data::GroupDimension, plots::Position, CategoryValues, NumericValues, Plot,
};

let offset = Position::dodge().by([GroupDimension::Group])?.compact(true);
let plot = Plot::scatter(
    NumericValues::new("dose", [10., 10., 12.]),
    NumericValues::new("response", [2., 2., 3.]),
)
.group(CategoryValues::new("arm", ["A", "B", "A"])?)
.position(offset);
let frame = plot.render_for_picking()?;
```

默认**总宽度**是最小剂量间距的 0.8 倍。这里两组的中心为 9.6 和 10.4。
若要沿响应轴按响应量指定总宽度，使用 `Position.dodge(y=0.6)` 或
`Position::dodge().y(0.6)`。可另绑 hue 指定颜色。省略 `by` 时，每个
实际出现的 group 和 hue 组合各占一个位置。`jitter_dodge` 在分配好的
位置内加入可复现的抖动；`jitter_fraction` 按所分宽度的比例指定半振幅，
默认为 0.2。

### 沿一个方向分开重叠观测而不移动另一测量

四条观测的两个坐标都相同。蜂群式位置调整在投影后沿剂量轴将它们分开，
同时保持每条观测的响应值和来源 ID 不变。`axis="y"` 沿纵向分开并保留
剂量；Rust 使用 `Position::swarm().axis(PositionAxis::Y)`。

```python
import lichtung_plot as lp
from lichtung_plot.plots import Position

plot = lp.scatter(x=[10., 10., 10., 10.], y=[2., 2., 2., 2.])
plot.source_rows([42, 17, 9, 31]).position(Position.swarm(axis="x"))
frame = plot.render_for_picking()
```

```rust
use lichtung_plot::{
    data::SourceRows, plots::Position, NumericValues, Plot,
};

let plot = Plot::scatter(
    NumericValues::new("dose", [10., 10., 10., 10.]),
    NumericValues::new("response", [2., 2., 2., 2.]),
)
.source_rows(SourceRows::new([42, 17, 9, 31])?)
.position(Position::swarm());
let frame = plot.render_for_picking()?;
```

避碰使用投影后的实际点形半径和描边，并纳入逐观测的大小、形状、描边和路径
效果覆盖。自动尺寸会在真实窗口与坐标轴投影下检查每个避碰步骤（包括对数、
反向和转置坐标轴），使用映射的大小通道，并忽略该步骤锚点在面板外的观测。
碰撞半径各 3 CSS px 的重合中心最终至少相距 6 CSS px。原本孤立的点保持原位；
碰撞组需要时整体平移、绕开固定点，并在固定面板边缘完整点形跨度可容纳时向内
展开。每个避碰步骤按包含先前位移的实际投影锚点判断窗内参与。标签、手动放置
偏移与拾取采用同一次放置，命中仍报告原测量值、ID 和分组。固定面板放不下所需
跨度时，渲染报告该面板及所需空间；请加宽图或更换位置策略，不能挤丢观测。

当位移取决于同一面板的其他观测时，可用 `Position.function`。每次调用按输入
顺序提供本板保留的标记。下面两条读数原坐标相同，按稳定 ID 的奇偶分居左右，
相距 12 CSS px。调换输入行的顺序也能保持各自的位置。

```python
import lichtung_plot as lp
from lichtung_plot.plots import Position

def split_pair(context):
    return [(-6 if item.source_rows[0] % 2 == 0 else 6, 0) for item in context.items]

plot = lp.scatter(x=[1, 1], y=[2, 2]).source_rows([42, 17])
plot.position(Position.function(split_pair, space="css_px"))
frame = plot.render_for_picking()
```

```rust
use lichtung_plot::{
    data::SourceRows, plots::{Position, PositionSpace}, NumericValues, Plot,
};

let split = Position::function(PositionSpace::CssPx, |ctx| {
    Ok(ctx.items().iter().map(|item| {
        let dx = if item.source_rows()[0] % 2 == 0 { -6. } else { 6. };
        (dx, 0.)
    }).collect::<Vec<_>>())
});
let plot = Plot::scatter(
    NumericValues::new("dose", [1., 1.]),
    NumericValues::new("response", [2., 2.]),
)
.source_rows(SourceRows::new([42, 17])?)
.position(split);
let frame = plot.render_for_picking()?;
```

没有显式 ID 时请用 `slot`，此时 `source_rows` 为空。每项都提供原坐标
`original`、组键 `group_key` 和当前锚点 `anchor`。在 `space="data"`
（`PositionSpace::Data`）下，数值位移采用原单位，调整后的位置参与轴域训练。
时间锚点给出相对精确原值经过的纳秒数；移动它时，用 `item.shift` 指定时长
偏移。在 `css_px` 下，锚点从面板左上角向右、向下计量，`ink_radius` 包含描边。
按顺序为每项返回一对有限位移，也可按任意顺序为每项返回一个带类型的 `shift`。
视图仅在回调内有效。排版时可能试算多次投影；对同一输出重新编码会保留已确定
的位置。完整配方无法存储函数。

### 样本、估计与给定几何

- `BarInput::samples` 默认显示每个单元的算术均值，并给出确定性的 95% 百分位
  bootstrap 区间（默认重采样 1,000 次、种子 0）。用
  `ErrorBar::confidence_interval()` 可选择置信水平，以及 Student-t 区间或带
  显式种子和重采样次数的确定性 bootstrap。
- 要显示中位数和观测全距，Python 可先 `from statistics import median`，再写
  `bar(category=["A"]*3, samples=[1., 7., 4.], statistic=median, error_bar=lambda g: (min(g), max(g)))`，
  得到中心 4、绝对端点 1 和 7。Rust 可搭配 `Summary::Median` 与
  `ErrorBar::function(|g| Ok(Some((quantile(g.values(), 0.)?, quantile(g.values(), 1.)?))))`
  自定义区间，`quantile` 从 `lichtung_plot::stats::distribution` 导入。用
  `Summary::function` 可自定义中心。返回 `None`（Rust 为 `Ok(None)`）表示该单元没有区间，两端相等表示零宽。
- 回调按输入顺序读取本单元的观测。Python 的 `SampleView` 是数值序列，可读
  `values`、原槽 `slots`、可选的 `row_ids` 和 `sampling_units`、类别 `category`、
  系列 `series` 及输入单位 `unit`。读取原始分面键时，行分面使用
  `dimension(GroupDimension.FACET_ROW)`，列分面和 wrap 分面使用
  `dimension(GroupDimension.FACET_COLUMN)`；缺失角色返回 `None`。区间函数还可读
  同次中心 `estimate`。需要留用的值应在本次调用中复制。bootstrap 每轮都用抽到的
  观测重新计算中心，重复抽到的行保留对应身份。自定义函数可能改变量的种类，请用
  `y_unit`（水平柱用 `x_unit`）声明输出单位。样本柱可在构造后分别替换
  `statistic` 与 `error_bar`；`get_statistic()` 和 `get_error_bar()` 可读取策略
  （包括可调用函数），无须执行函数。给定估计值和区间的柱拒绝这些仅供样本的设置，
  并将两项读回为 `None`。可移植配方只保存内置策略；`Summary::function` 与
  `ErrorBar::function` 回调须改用给定计算中心和端点后再保存。
- 若原始样本中 1 出现三次、5 出现一次，可写
  `bar(category=["A","A"], samples=[1.,5.], weights=[3,1], weight_kind="frequency", error_bar="hidden")`。
  均值是 2。`SummaryField.N` 记录两条输入行，`SummaryField.WEIGHT_SUM` 给出总频数 4。
  Rust 的 `.weights(...)` 接收 `IntegerValues::new("n", [3.into(), 1.into()])?`
  和 `WeightKind::Frequency`。ndarray 和 Polars 还可分别传列号和列名。频数请使用整数列。
- 相对权重可写 `.weights([0.75, 0.25])`。加权中位数与分位数取累计权重首次达到目标比例的值。
  加权 SD、均值 SE 和 Student-t 区间需要实际频数。频数很大时可选择解析区间或隐藏区间：
  bootstrap 允许展开的观测数上限为一百万，观测数乘以重采样次数的上限为一亿。
  Python 用 `.weights(None)`、Rust 用 `.clear_weights()?` 清除绑定。
  自定义函数可读原观测、`weights` 和 `weight_kind`。频数 bootstrap
  每次抽到一条观测，该次出现的权重为一。
- `BarInput::estimates` 每个单元接收一个估计值。使用
  `estimates_with_error_bars` 时，给定的 `Bounds` 必须包含该估计值（可等于
  端点）。
- 当区间与估计值相互独立、且不必包含估计值时，用
  `BarInput::estimates_with_intervals(mean, lower, upper)`。对五个观测
  `[0, 1, 2, 3, 94]`，均值是 20，而中央 50% 区间是 `[1, 3]`，完全位于均值
  下方。Python 可写 `bar(category=["A"], estimate=[20.], interval=([1.], [3.]))`，
  同时传入三个显式值；图形按 20 画估计值、按 1 到 3 画区间，不修改其中任何一个。
  区间端点默认继承估计值的单位，除非它们各自声明了相容的单位。
- 若要保留全部估计值、隔一个画一组误差线，Python 用
  `.interval_selection(every=2, start=1)`，Rust 用
  `.interval_selection(IntervalSelection::every(2)?.start(1))`
  （`elements::IntervalSelection`）。按输入原序从零计数，选中第 1、3、5… 槽。
  给定区间时，`mask="show"` 选中布尔列为真的记录，`source_rows=[42]` 选中
  ID 为 42 的记录。两个 Rust 适配器用 `.interval_selection_mask(...)?`
  绑定列选择器或布尔向量。
- 样本柱按汇总单元首次出现的顺序计数。例如
  `.interval_selection(cells=[("North", "A", "treated")])` 按分面、类别和系列
  的原键选中一个单元，未绑定的维度省去。按系列分别计步时加 `by="series"`。
  `center=(1., 2.)` 选择中心落在闭区间内的记录，`intersects=(1., 2.)`
  选择误差线与该区间相交的记录，均按输入单位判断。默认全部端点参与自动定域；
  加 `domain="drawn"` 可排除未绘制的端点。用 `get_interval_selection()` 读回规则，
  用 `.interval_selection(None)` 或 Rust `.clear_interval_selection()` 恢复全选。
- 有向柱区分相对高度与绝对端点。`BarInput::heights` 从解析后的基线画到
  `baseline + height`（允许负高度）；`BarInput::spans(start, end)` 直接连接有序
  两端，不接受基线。时间值轴上高度是精确时长，跨度使用相容的时间值；缺少时间
  基线会报错，绝不使用 Unix epoch。Python 可写
  `bar(df, category="x", height="h", baseline="b", native_scale=True)`、
  `bar(df, category="x", start="s", end="e")`，以及
  `bar(df, categories="cat", series_keys=keys, heights=matrix, baseline=b)`；
  `estimates=matrix` 提供绝对矩阵端点。给定 `estimates`／`samples` 仍从基线画到
  绝对数值。
- 矩阵柱的误差也按 `[类别, 系列]` 排列。Rust 用 `.matrix_offsets(minus, plus)?`
  指定距离，或用 `.matrix_bounds(lower, upper)?` 指定绝对上下限。核心接收一对
  `NdArray`，ndarray 适配器接收两个 `ArrayView2`，Polars 适配器按顺序选择列，
  例如 `.matrix_offsets(["a_minus", "b_minus"], ["a_plus", "b_plus"])?`。
- 宽度、基线、间隙与对齐是独立声明：`.bar_width(MarkWidth::slot/data/duration/px(...))`、
  `.baseline(Baseline::constant(...)/values(...))`、
  `.spacing(BarSpacing::gap_fraction/data/duration/px(...))` 与
  `.bar_align(BarAlign::{Center,Start,End})`。Python 的 `.bar_width(...)` 接收
  一个 `MarkWidth`，或从 `slot`、`data`、`duration`、`px` 中选一个参数，如
  `.bar_width(px=12)`。`.spacing(...)` 接收一条间距规则，或从 `gap`、`data`、
  `duration`、`px` 中选一个参数，如 `.spacing(gap=0.2)`。另用 `.baseline(...)`
  设置基线，`.bar_align("center")` 设置居中对齐，也可用 `"start"` 或 `"end"`。
  标量广播；逐单元向量可重复一致的值，同一
  单元内冲突的原值会报错；`CellValues.keyed` 按键表提供原始分面／位置／系列键的
  实体值。`get_bar_width()`、`get_baseline()`、`get_spacing()` 与
  `get_bar_align()` 无需准备即可读声明；`clear_bar_width()` 与
  `clear_baseline()` 恢复家族缺省。图元、误差臂／帽、附着显著性、附加点、命中与
  配方读回共用同一份实体中心和端点。配方保存 `bar_width`、`baseline`、
  `bar_align` 与 `bar_spacing`；样式配方只迁移标量宽度／间隙和对齐。
- 分组柱图在原生数值 x 轴上用 `.position(Position::dodge().x(4.0))`
  将整组跨度固定为 4 个原单位。Python 写作 `.position(Position.dodge(x=4.0))`，
  横柱改用 `y`。例如位置 10 有两个系列，`.spacing(gap=0.25)` 让两根柱的
  中心分别落在 9 和 11，柱宽均为 1.5。序位键可用槽比例，时间差用时长，
  固定屏幕跨度可用 `PositionOffset.px(40)`。缺系列时默认留槽；
  `compact=True` 在各锚点去掉空槽，`.spacing("compact")` 则去掉槽内留白。
  Python 中 `.position("identity")` 让各系列共用同一锚点，`.position(None)`
  恢复家族缺省，`get_position()` 读回声明。
- `HistogramInput` 和 `RaincloudInput` 在构造时选择原始样本或给定几何。
  `HistogramGeometry::bins(lower, upper, height, stat)` 保留给定箱高；可选的
  `.kde(...)` 和 `.rug(...)` 使用各自对齐的列，省略的组件不会补算。雨云图的
  摘要、密度和散点组件各自对齐：原始类别与 hue 键跨组件匹配，摘要顺序决定显示
  分组顺序，散点透明度则对应原始散点行。
- 样本直方图可以保留自己的分箱和 rug，同时用
  `HistogramComposite::KdeAndRug(HistogramKde::Precomputed { x, y })` 添加在别处
  计算的核密度曲线，坐标来自对齐的 `NumericValues` 列。
  `HistogramStat::Density` 选择要显示的统计量。
- `Plot::kde_overlay(KdeOverlay::MatchArea)` 将样本 KDE 或给定密度曲线缩放到
  显示直方图的面积（累计图按最高累计值），使 count、probability、percent 和
  frequency 轴共用同一坐标。`KdeOverlay::ExpectedBinMass` 对每箱积分 KDE 后
  乘总体，按显示统计量在每箱中心画出派生节点。给定的 KDE 数值原样使用，
  不重新估计。样本未另设 composite 时只拟合内部 KDE，不添加 rug；原有密度
  三联图保留自己的 rug。`get_kde_overlay()` 读回规则，
  `HistogramResult::kde_scale()` 和 `kde_raw()` 分别读回实际面积倍率和原密度。
  给定分段线性积分、期望箱缩放和面积匹配乘积保留精确运算直到最终显示值；
  显示的面积匹配密度将原密度、精确倍率与显示位置 Jacobian 合并后再舍入，
  `kde_raw` 独立舍入自然单位原列，并拒绝非零到零的换算下溢。
- `Plot::element(HistogramElement::Bars | Step | FrequencyPolygon)` 与
  `get_element()` 在柱形（默认）、共边阶梯线（相邻共边箱之间不画多余回零竖线）
  与频率多边形（连接真实箱中心、不伪造外侧观测）之间切换箱体画法。并排断开的
  子槽、单箱和 `fill` 零分母空位不会跨组连线。切换 `element` 不改变统计结果、
  观测成员、`ElementRole::Bin` 原键、alpha、手工编辑与命中，完整与样式配方均保留
  `histogram_element`。
- 箱宽是实际物理量。样本以毫米计时，`HistogramBins::Width(10.)` 表示 10 mm
  的箱宽；横轴改用厘米显示后，每个箱宽为 1 cm。把配方中的样本列替换成以厘米
  存储的读数时，配方会保留这一箱宽，`data` 读回的替换列也以厘米表示。

启用 KDE 叠层时，`HistogramResult::geometry()` 是显示读回：其中箱高为显示高度，
KDE 列则是已缩放或派生的叠层曲线，而不是原始密度。将该几何直接作为另一个直方图
的给定几何会被拒绝，不会把它当作原始密度或再次缩放。需要再次套用叠层时，请由箱列
与 `kde_raw()` 重建新的给定几何，并按需保留显式维名、decade 宽度和 rug：

```rust
let bins = result.geometry().get_bins();
let (x, raw_density) = result.kde_raw().unwrap();
let raw = lichtung_plot::plots::HistogramGeometry::bins(
    bins.bin_lower().clone(),
    bins.bin_upper().clone(),
    bins.bin_height().clone(),
    bins.bin_stat(),
)
.kde(x.clone(), raw_density.clone());
```

绘图器可以计算文档中明确约定的展示统计量，但不代为选择假设检验。调整后的 p 值应
作为 `Significance` 展示数据传入。下面的完整示例构造显式两两比较，本身不执行推断
检验；三个分组和两个 p 值都由调用者给定：

```rust
{{#include ../../../../crates/lichtung-plot/examples/03_inject_stats.rs:example}}
```

`Significance::between` 会推断使用 `Pairwise` 放置方式；附着式注释则使用另一种
类型化放置。每个图族决定它接受哪些放置方式。参见[选择图族](#families)与
[文本与注释](#text)。依赖数据的对齐、域和注释错误会尽可能在字体计算前报告。

### 多个元素共用自定义统计量

下面把四次读数（单位为毫米）按顺序分成两对。每个均值都能追溯到两条原记录。
折线和点放在同一图层里，两者共用一次计算的结果。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import Stat, StatField

position = StatField.numeric("position")
height = StatField.numeric("height", unit="mm")

def pair_means(group):
    a, b, c, d = group.values(DataRole.Y)
    return group.result(
        {position: [1, 2], height: [(a + b) / 2, (c + d) / 2]},
        members=[group.take([0, 1]), group.take([2, 3])],
    )

stat = Stat.function([position, height], pair_means)
coords = dict(x=after_stat(position), y=after_stat(height))
layer = Layer(
    [Element.line(**coords), Element.point(**coords)],
    stat=stat, y=[2, 4, 5, 9], source_rows=[10, 34, 52, 60],
)
page = Drawing(axes=("x", "y")).add(layer).render_with_results()
result = page.results[0].value
assert list(result.values(height)) == [3, 7]
assert [m.row_id for m in result.members(height)[0].entries[0].members] == [10, 34]
```

同时绑定 `group` 和 `hue` 时，`group.key.keys` 依次给出分组和色相的原键，
顺序与直方图和密度曲线一致。两个角色绑定同一个字段时只有一个键。

选取同一列时要复用原来的 `StatField`。重新声明的同名字段有独立的身份。
`group.take` 接收组内位置；已知没有成员时用 `group.take([])`，
成员未知时用 `None`。读取 `stat.outputs()` 或导出已定稿的 `page.output`
都不会调用函数。对自定义函数，`Stat.compute(layer)` 返回一个元组，每个实际组
对应一个 `StatResult`。只有一个实际组或执行排名等整板计算时，
`layer.stat_result()` 返回单个结果。若逐组计算且有多个组，用 Python 的
`layer.stat_result(group=...)` 或 Rust 的
`layer.stat_result_group(&GroupKey)` 选择原始键。`group` 参数接受
`GroupKey`、单个非 tuple 原始键，或 group 与 hue 组成的元组。单个 tuple 原键用
`GroupKey.single((g, h))`；裸元组（或 `GroupKey.tuple((g, h))`）表示独立的
有序 group+hue 组合。两适配器的 `LayerAdapter` 都转发这些结果方法。
歧义、未知或无组时不会调用函数并报错。函数只在当前进程有效，不能写入可移植配方。

### 按峰值比较信号

先从各时点的均值减去背景值 2，再除以组内扣除背景后的最大值。
两个点的绘制高度分别是 0.5 和 1，结果表保留均值 4 和 6。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import MappingExpression as Expr, after_stat
from lichtung_plot.stats import Stat, SummaryField as F

signal = after_stat(F.ESTIMATE)
excess = Expr.binary("subtract", signal, Expr.literal(2.0))
height = excess.normalize_max("group")
point = Element.point(y=height)
layer = Layer([Element.line(y=height), point], stat=Stat.summary(),
              x=[0, 0, 1, 1], y=[3, 5, 7, 5])
plot = Drawing(axes=("x", "y")).add(layer)
run = plot.render_with_results()
assert list(run.results[0].value.values(F.ESTIMATE)) == [4, 6]
assert point.get_mappings()[0].expression == height
```

用 `"panel"` 让同一面板内各组共用最大值，用 `"plot"` 让同一图的所有分面
共用最大值。也可以用 `by=[...]` 指定 `GroupDimension` 或原字段名。
最大值必须有定义且非零，所得比值的单位为 `1`。

`binary` 接受 `add`、`subtract`、`multiply` 和 `divide`。同一画法的所有
字段须在同一结果域内，常量按该域的行数重复。信号带单位时，用单位相容的
`Quantity` 表示背景。两个瞬间相减得到时长。整数加减乘在转为绘图坐标前
保留精确值。用 `get_binary()` 或 `get_normalize_max()` 读回操作数，把
`mapping.expression` 交给其他画法即可复用。完整配方保存表达式，换源后重新求峰值。

Rust 和两种适配器使用 `elements::MappingExpression` 与 `MappingOp`。
例如 `MappingExpression::binary(MappingOp::Subtract, signal,
MappingExpression::literal(2.0))?.normalize_max(DistributionScope::Group)?`
计算相同的相对高度。

### 对结果表逐行应用函数

下面用无量纲读数计算均值加一的自然对数。函数按声明顺序取得总和及精确的
观测数，结果表仍保留原总和。

```python
from math import log1p
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.elements import MappingExpression as Expr, after_stat
from lichtung_plot.stats import Stat, SummaryField as F

def log_mean(row):
    total, n = row
    return log1p(total / n)

height = Expr.function(inputs=[after_stat(F.ESTIMATE), after_stat(F.N)],
                       output=DataRole.Y, function=log_mean)
layer = Layer(Element.line(y=height), x=[1, 1, 2], y=[2, 4, 7],
              stat=Stat.summary("sum"))
run = Drawing(axes=("x", "y")).add(layer).render_with_results()
assert list(run.results[0].value.values(F.ESTIMATE)) == [6, 7]
assert height.get_function()[2] is log_mean
```

输入齐全的每一行调用一次函数，参数为一个元组。输入缺失时保留断口。
分类坐标返回原键；整数和元组仍按类别定位。
带单位的数值以统计表原单位的 `Quantity` 传入，带单位的坐标也须返回单位
相容的量。换算到显示单位在这之后进行。

Rust 使用 `MappingExpression::function(inputs, DataRole::Y, f)?`，
其中 `f: Fn(&[MappingValue]) -> Result<MappingValue>`。用 `get_function()`
可读回原输入、目标和回调。函数仅在当前进程有效。定稿可以导出，
完整配方无法保存回调。

### 在统计之后派生元素画笔

元素可以把统计输出映射为画笔颜色，并从同一份已解析的基准描边派生完整填料。
下面的线色把汇总的色相经本层类别颜色标尺映射为颜色；填料复制已解析的描边画料，
再应用自己的透明度系数，不会把渐变或纹理压成实色。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import AestheticProperty, after_scale, after_stat
from lichtung_plot.stats import Stat, SummaryField as S

band = (
    Element.ribbon(
        x=after_stat(S.X),
        lower=after_stat(S.LOWER),
        upper=after_stat(S.UPPER),
        line_color=after_stat(S.HUE),
        fill=after_scale(AestheticProperty.STROKE_PAINT).with_alpha(0.4),
    )
)
layer = Layer(
    [band],
    x=[1, 1, 2, 2, 1, 1, 2, 2],
    y=[1, 2, 3, 30, 4, 6, 8, 10],
    hue=["a", "a", "a", "a", "b", "b", "b", "b"],
    stat=Stat.summary("mean", interval="sd"),
)
Drawing(axes=("x", "y")).add(layer).render()
```

Python 的 `Element.get_mappings()` 返回由 `ElementMapping` 组成的元组。
每项的 `.expression` 是不可变的 `MappingExpression`，`.target` 对坐标返回
`DataRole`，对视觉属性返回 `AestheticProperty`。Rust 中对应的目标是
`MappingTarget::Data(DataRole)` 和 `MappingTarget::Property(AestheticProperty)`。
从图层读回的元素以
`inherited` 标出该元素实际继承的坐标、连线分组、大小、线宽和颜色映射。
例如，使用 `Stat.count_points()` 的点默认按 `CountPointsField.WEIGHT_SUM`
映射面积。显式选择同一个字段时，`inherited` 为假。已绑定的开始输入引用原列，
替换该列后要明确绑定新来源才能重用表达式。需要可移植配方时，先将开始向量绑定
到图层角色，再在 `stage` 中选择该角色。普通字符串按唯一的输入名称选择。
在表中，`col[7]` 和 `col["7"]` 选择不同类型的原键。

`after_scale(AestheticProperty)` 读取本元素实际已解析的基准属性，包括固定值、主题
和显式成员覆盖；未启用或不存在的材料会失败，不会捏造实色。
`mix(other, fraction)` 在两个可插值的实色之间混合；
`stage(start=..., after_stat=..., after_scale=...)` 记录各阶段分支，例如原表类别、
`SummaryField` 或 `IntervalField` 以及派生画笔材料；每个已声明分支都在自阶段
解析，开始输入须匹配本层原始对齐绑定，每个映射的画笔色尺都按其跨统计组的完整
实际域和确切原键训练一次。`after_stat` 分支中的 `NormalizeMax` 与 `Function`
子表达式沿用坐标映射相同的分区、回调及配方规则。明选 Group 或 Hue 的画笔按
实际映射的原键、颜色、材料和有效透明度准备自己的图例；连续画笔域使用原生连续
图例通路。完整配方保存表达式树及其字段／属性所属族。

### 汇总重复测量

第 1 天的读数是 0 和 8，中位数为 4，中间 50% 的区间是 [2, 6]，
全距对应 [0, 8]。折线每天只读一个估计值，区间带从另一张表读取每一天、
每个概率级的上下界。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import DisplayInterval, IntervalField as I, Stat, SummaryField as S

band = Element.ribbon(x=after_stat(I.X), lower=after_stat(I.LOWER),
                      upper=after_stat(I.UPPER))
trend = Element.line(x=after_stat(S.X), y=after_stat(S.ESTIMATE))
levels = DisplayInterval.levels([0.5, 1.0], method="quantile")
layer = Layer([band, trend], x=[1, 1, 2, 2], y=[0, 8, 3, 7],
              stat=Stat.summary("median", interval=levels))
run = Drawing(axes=("x", "y")).add(layer).render_with_results()
result = run.results[0].value
assert list(result.values(S.ESTIMATE)) == [4, 5]
assert list(result.values(S.N)) == [2, 2]
assert list(result.values(I.LOWER)) == [2, 4, 0, 3]
```

`Stat.summary()` 默认求均值，不计算区间。使用 `interval="sd"` 在估计值两侧各取
一个样本标准差，或用 `DisplayInterval.percentile(10, 90)` 取第 10 和第 90 百分位数。
这两种单级区间的端点用 `S.LOWER` 和 `S.UPPER` 读取。带权百分位区间端点与
`Stat.percentiles(at=...)` 共用 0–100 查找，目标质量按声明的端点百分位值除以精确 100；
无权端点保留 type-7 binary64 插值。自定义区间函数可以读取
原观测和 `g.estimate`，返回绝对端点，或返回 `None` 让该处留空。

`DisplayInterval.levels` 接受 `(0, 1]` 内互不重复的概率。普通样本用线性插值
计算分位数，带权样本用经验分布的广义逆。选择 `method="hdi"` 时，每级独立取
至少包含指定质量的最短闭区间，宽度相同时优先取下界较小的区间。这些区间
可能重叠而不嵌套。读取 `result.interval_method` 和 `result.intervals_nested`
可核实计算方法及嵌套情况。用 `result.members(I.LOWER)` 可追溯每个端点的原观测。


### 用范围条显示实测范围

范围条为每个类别占一条轨道：一条线连接实测最小值和最大值，菱形标出所选中心
（默认中位数），每个观测另画固定 6 CSS px 的短线。设置 `show_rows=False`
可隐藏逐观测短线，修改 `tick_px` 可采用其他固定宽度。

```python
import math
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

import pandas as pd
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import Path2D, after_stat
from lichtung_plot.guides import LegendEntry, LegendGroup, LegendSymbol
from lichtung_plot.recipe import Recipe
from lichtung_plot.stats import DisplayInterval, Stat, SummaryField as S
from lichtung_plot.style import PointShape, Stroke

class RangeStrip:
    def __init__(self, *, center="median", show_rows=True, tick_px=6.0, key=True):
        if not math.isfinite(tick_px) or tick_px <= 0:
            raise ValueError("tick_px must be positive and finite")
        self.center, self.show_rows, self.tick_px, self.key = (
            center, show_rows, tick_px, key
        )
        self.range_color, self.center_color = "#203F5B", "#C44E52"
        self.range_pen = Stroke(self.range_color, 1.5)
        self.center_pen = Stroke(self.center_color, 1.0)
        self.tick_shape = PointShape.path(Path2D([(-1.0, 0.0), (1.0, 0.0)]))
        self.tick_pen = Stroke(self.range_color, 1.0, cap="butt")
        self.diamond = PointShape.diamond()

    def _tick(self, *, x=None, y=None):
        mark = Element.point() if x is None else Element.point(x=x, y=y)
        return (mark.point_shape(self.tick_shape)
                    .point_radius(self.tick_px / 2.0)
                    .fill(False)
                    .point_outline(self.tick_pen))

    def raw_layer(self, data=None, *, group, value, source_rows=None):
        return Layer([self._tick()], data=data, x=group, y=value,
                     source_rows=source_rows)

    def center_name(self):
        return {"median": "Median", "mean": "Mean", "sum": "Sum"}.get(
            self.center, "Center")

    def legend_group(self, *, observations, range_label, center_label):
        entries = [
            LegendEntry(range_label, LegendSymbol.line(
                color=self.range_color, width=1.5)),
            LegendEntry(center_label, LegendSymbol.point(
                color=self.center_color, shape=self.diamond, radius=3)),
        ]
        if observations:
            entries.append(LegendEntry("Single observation", LegendSymbol.line(
                color=self.range_color, width=1.0)))
        return LegendGroup.entries(entries)

    def plot(self, data=None, *, group, value, source_rows=None, unit=None):
        raw = self.raw_layer(data, group=group, value=value,
                             source_rows=source_rows)
        gx = after_stat(S.X)
        span = Element.segment(
            x0=gx, y0=after_stat(S.LOWER), x1=gx, y1=after_stat(S.UPPER)
        ).stroke(self.range_pen)
        middle = (Element.point(x=gx, y=after_stat(S.ESTIMATE))
                  .point_shape(self.diamond)
                  .fill(self.center_color)
                  .point_outline(self.center_pen))
        summary = raw.copy().set_elements([span, middle]).stat(
            Stat.summary(self.center,
                         interval=DisplayInterval.percentile(0, 100)))
        drawing = Drawing(axes=("x", "y"))
        if unit is not None:
            drawing.y_unit(unit)
        if self.show_rows:
            drawing.add(raw, name="observations")
        drawing.add(summary, name="ranges")
        if self.key:
            drawing.component(self.legend_group(
                observations=self.show_rows,
                range_label="Observed range",
                center_label=self.center_name()), side="right")
        return drawing

    def supplied(self, summary, *, group, lower, estimate, upper,
                 unit=None, observations=None):
        span = Element.segment().stroke(self.range_pen)
        middle = (Element.point()
                  .point_shape(self.diamond)
                  .fill(self.center_color)
                  .point_outline(self.center_pen))
        layer = Layer(
            [span, middle], data=summary, x=group, y=estimate,
            x0=group, y0=lower, x1=group, y1=upper,
        )
        show_observations = self.show_rows and observations is not None
        drawing = Drawing(axes=("x", "y"))
        if unit is not None:
            drawing.y_unit(unit)
        if show_observations:
            drawing.add(observations, name="observations")
        drawing.add(layer, name="ranges")
        if self.key:
            drawing.component(self.legend_group(
                observations=show_observations,
                range_label="Supplied range",
                center_label="Center"), side="right")
        return drawing

a = pd.DataFrame({"sex": ["male", "female", "female"],
                  "bill_length_mm": [39.1, 39.5, 40.3],
                  "original_row": [1, 2, 3]})
b = pd.DataFrame({"sex": ["female", "male", "female", "male"],
                  "bill_length_mm": [36.7, 39.3, 38.9, 39.2],
                  "original_row": [5, 6, 7, 8]})
strip = RangeStrip()
plot_a = strip.plot(a, group="sex", value="bill_length_mm",
                    source_rows="original_row", unit="mm")

result = plot_a.render_with_results().results[0].value
assert list(result.values(S.LOWER)) == [39.1, 39.5]
assert list(result.values(S.ESTIMATE)) == [39.1, 39.9]
assert list(result.values(S.UPPER)) == [39.1, 40.3]

asymmetric = pd.DataFrame({"sex": ["one"] * 3,
                           "bill_length_mm": [1.0, 2.0, 100.0],
                           "original_row": [11, 12, 13]})
samples = asymmetric["bill_length_mm"].tolist()
result = strip.plot(asymmetric, group="sex", value="bill_length_mm",
                    source_rows="original_row").render_with_results().results[0].value
assert list(result.values(S.ESTIMATE)) == [median(samples)] == [2.0]
assert list(result.values(S.LOWER)) == [1.0]
assert list(result.values(S.UPPER)) == [100.0]

given = pd.DataFrame({"sex": ["male", "female"], "lo": [39.1, 39.5],
                      "mid": [39.1, 39.9], "hi": [39.1, 40.3]})
supplied = strip.supplied(given, group="sex", lower="lo", estimate="mid",
                          upper="hi", unit="mm")
assert not supplied.render_with_results().results

with TemporaryDirectory() as temp:
    path = Path(temp) / "strip.toml"
    plot_a.get_recipe().write(path)
    recipe = Recipe.read(path)
    rebuilt = recipe.build({"layer_0_data": b, "layer_1_data": b})
    result = rebuilt.render_with_results().results[0].value
    assert list(result.values(S.ESTIMATE)) == [37.8, 39.25]
```

范围线和观测短线用蓝色，中心菱形用红色。范围线和菱形读取同一次
`Stat.summary` 结果，因此端点、中心和成员关系都来自同一次统计准备；原始行
标识保留在观测层。只有一个观测时，下界、中心与上界相等。`supplied` 接收每个
类别一行以及显式的下界、中心和上界：它的图例把范围标作给定范围，把中心标作
`Center`（因为给定中心不一定是中位数），且仅在确实绘制观测时才加入
`Single observation` 图例。设置 `show_rows=False` 后，即使传入观测层也不会
绘制其中的观测。

配方保留两个输入绑定 `layer_0_data` 和 `layer_1_data`，替换两张表即可按新
数据重建样本、摘要和成员关系。Rust 中，统计映射的范围使用
`Element::segment(after_stat(SummaryField::X), after_stat(SummaryField::Lower),
after_stat(SummaryField::X), after_stat(SummaryField::Upper))`；显式坐标用
`Element::segment_xy`，内联数组用 `Element::segments`，给定范围则把
`Element::segment_template()` 与 `Layer::endpoints` 一起使用。

### 图层的精确频数与抽样单位

`weight_kind="frequency"` 表示每个观测值出现的确切次数。下面两行的
频数只差一。因为 8 比 0 多出现一次，带权中位数是 8。

```python
from lichtung_plot import Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.stats import Stat, SummaryField as F

layer = Layer(Element.point(), stat=Stat.summary("median"),
              x=[1., 1.], y=[0., 8.], weights=[2**53, 2**53 + 1],
              weight_kind="frequency")
result = layer.stat_result()
assert list(result.values(F.ESTIMATE)) == [8.]
assert list(result.values(F.WEIGHT_SUM)) == [2**54 + 1]
assert list(layer.integer(DataRole.WEIGHTS)) == [2**53, 2**53 + 1]
```

`Layer` 和 `Drawing.add` 默认使用数值型个案权重，即使输入全为整数。
按独立单位做 bootstrap 时，用 `sampling_units=` 传入受试者或站点的原键。
自定义 `Stat.function` 用 `group.values(DataRole.WEIGHTS)` 读取实际类型的
权重，用 `group.values(DataRole.SAMPLING_UNITS)` 读取抽样单位原键。
内置汇总的完整配方在换源时保留这两种绑定。

Rust 的 `Layer::weights` 接收 `IntegerValues` 频数或 `NumericValues`
个案权重，`Layer::sampling_units` 绑定抽样单位。ndarray 和 Polars
适配器分别用 `frequency_weights`、`weights` 和 `sampling_units`。
分箱和密度只接受数值权重；分箱、密度、点归约和百分位都会拒绝抽样单位。

### 组内百分位

Rust 用 `Stat::percentiles([0., 25., 50., 75., 100.])?`，Python 用
`Stat.percentiles(at=[0, 25, 50, 75, 100])` 请求 `[0, 100]` 内有限且
唯一的百分位，并保持声明顺序。`Stat::percentiles_count(5)?` /
`Stat.percentiles(count=5)` 取 `count >= 2` 个含 0 与 100 的等距百分位；
`at` 与 `count` 互斥，可用 `get_at()`／`get_count()` 读回实际声明。
Rust 构造器返回 `Result`，非法请求在计算任何观测前失败。

归约按实际面板分面、`group` 和 `hue` 进行，不要求绑定 `x`。实际取法
由声明决定，绝不把读回的 0–100 输出列再转成概率。绑定的数值 case 权重或
精确频数权重采用精确累计质量的经验分布逆 CDF：`at` 的目标质量是声明的
binary64 百分位与精确 100 的精确比例，`count` 的目标质量是精确的
`index/(count-1)`。无权显式 `at` 保持binary64 type-7 插值；无权 `count`
直接按整数 `(n-1)*index` 除以 `(count-1)` 取商余：余数为零直接取该顺序
统计量，非零时把精确余数比例交给现有数值内核插值相邻顺序统计量，不先生成
会舍入的 0–100 中间值。每个实际组只为全部请求百分位排序一次。缺失或非有限
观测及权重均报错；权重必须是无量纲、有限、非负且组内总权为正。零权观测仍保留为成员，
百分位拒绝 `sampling_units` 与 `compare_key`。输出字段为
`PercentileField::{Percentile, Y, Group, Hue}`：`Percentile` 是请求的
0–100 百分位，`Y` 继承响应单位，绑定相应角色时提供 `Group`／`Hue`。
结果行按请求百分位定键，每个派生行都保留实际的响应与权重成员，不捏造新观测 ID。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import PercentileField as P, Stat

point = Element.point(x=after_stat(P.PERCENTILE), y=after_stat(P.Y))
line = Element.line(x=after_stat(P.PERCENTILE), y=after_stat(P.Y))
layer = Layer(
    [point, line], y=[0., 8.],
    stat=Stat.percentiles(count=5),
)
run = Drawing(axes=("x", "y")).add(layer).render_with_results()
result = run.results[0].value
assert list(result.values(P.PERCENTILE)) == [0., 25., 50., 75., 100.]
assert list(result.values(P.Y)) == [0., 2., 4., 6., 8.]
```

### 按观测时间比较各组名次

第一轮 A 与 B 同分，占据第一、第二两个名次，平均名次都是 1.5。
折线与点共用同一张结果表。反转纵轴，第一名就显示在最上方。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import RankField as F, Stat

path = Element.line(x=after_stat(F.X), y=after_stat(F.RANK),
                    group=after_stat(F.GROUP))
layer = Layer([path, Element.point()], stat=Stat.rank(ties="average"),
              x=[1, 1, 1, 2, 2, 2], y=[10, 10, 8, 11, 8, 9],
              group=["A", "B", "C", "A", "B", "C"])
plot = Drawing(axes=("x", "y")).add(layer).y_reversed(True)
run = plot.render_with_results()
table = run.results[0].value
assert list(table.values(F.RANK)) == [1.5, 1.5, 3, 1, 3, 2]
assert list(table.values(F.SCORE)) == [10, 10, 8, 11, 8, 9]
```

第一轮按默认的 `ties="min"` 排名得到 1、1、3，改用 `"dense"` 得到
1、1、2。`"ordinal"` 按组在本面板中首次出现的顺序打破并列。
分数越小越好时用 `descending=False`。各面板在每个 x 处比较全部组，
单独绑定 `hue` 也不拆分比较范围。每组在每个 x 处只能有一条记录。
`missing="omit_null"` 在分数缺失处断开连线，其余分数照常排名。

Rust 导入 `lichtung_plot::elements::LineGrouping` 后可写
`Element::line().group(after_stat(RankField::Group))`。在 `Layer` 或
两种 `LayerAdapter` 上将分数列绑定到 y，用 `Stat::rank(RankTies::Average)`
计算名次。若手中已有名次，直接将它作为普通分组折线的 y 即可。

### 用模板连接相邻观测

每行对应一次采样时，`line(y=[4, 7, 5], by_row_position=True)` 取
x = 0、1、2。Rust 用 `Plot::line_indexed(y)`，其中 y 为 `NumericValues`。
行位置按输入顺序生成，缺失观测也占一行，pandas 索引不参与计算。
给同一配方换入五个样本时，新 x 从 0 排到 4。采样间隔不等时请显式给出 x。

三台传感器各测两次，把两种坐标分别排成两行三列。
`line_path(x_columns=X, y_columns=Y)` 为每台传感器连接两次读数，
`scatter(x_cells=X, y_cells=Y)` 绘出六个点。Rust 对应
`Plot::line_path_columns(x, y)?` 和 `Plot::scatter_cells(x, y)?`。
若三台传感器共用两个时刻，路径的 x 可传长度为二的向量。单列矩阵仍表示一台传感器。

两台仪器的采样次数可以不同。用 `line_path(series=[("A", xa, ya), ("B", xb, yb)])`，
Rust 用 `Plot::line_path_series([("A", xa, ya), ("B", xb, yb)])`。
同一仪器内的 x 和 y 必须等长；路径沿各自的输入顺序连接。配方换源时，
可以只加长其中一台的记录。要读回一列 x，在 `p.data_roles(role=DataRole.X)`
中按 `reference.group_key` 找到相应引用，传给 `p.data`。

要比较两台仪器的分布，把 `s = [("A", ya), ("B", yb)]` 传给
`histogram(sample_sets=s)`、`boxplot(sample_sets=s)` 或 `violin(sample_sets=s)`。
直方图默认在同一面板内共用箱边界。若需要加权计数，可再传
`weights=[("B", wb), ("A", wa)]`。权重按原键匹配，次序可以不同，
每组权重须与本组样本等长。Rust 对应 `Plot::histogram(HistogramInput::sample_sets(s)?)`、
`Plot::boxplot_sample_sets(s)?` 和 `Plot::violin_sample_sets(s)?`。

假设观测为 `x=[3, 1, 2, 4, 5]`、`y=[30, 10, None, 40, 50]`。
`line(x=x, y=y, gaps="break")` 排序后在 x = 2 断开，首点独立，
折线从 3 经 4 连到 5。选 `gaps="connect"` 则将首点连到 x = 3。
`trajectory` 在每个受试者内部独立处理。`line_path` 按原行序连接，
选 `break` 后两段分别从 3 到 1、从 4 到 5。路径也可以在缺失 x 时断开。
按 x 排序的系列要求每行都有 x。这里 NaN 与空值的处理相同，无穷值会报错。

默认 `gaps="family_default"` 要求观测完整。Rust 核心与两个适配器都用
`plots` 下的 `GapPolicy`，调用 `.gaps(GapPolicy::Break)` 或
`.gaps(GapPolicy::Connect)`。用 `.get_gaps()` 读回设置。
完整配方更换数据后仍沿用这项选择。

默认情况下，`line` 按 x 排序，`line_path` 保留输入顺序，二者都在投影后直连。
选用 `linear`、`hv`、`vh`、`mid` 或 `smoothstep` 可在投影前插值。
`smoothstep` 沿 `v = 3u² − 2u³` 连接，按屏幕上的误差自适应细分。

双列模板中，`u` 控制 x 方向的位移，`v` 控制 y 方向的位移。例如从 `(0, 0)`
到 `(4, 8)`，`(.25, .75)` 给出 `(1, 6)`。系数超出 `[0, 1]` 时会外推，
数值轴自动定界时会纳入外推顶点。系数必须有限，生成的坐标必须满足轴的定义域。
系数错误会标出所在行和轴。

曲线保留原端点，拾取时可读回原端点对及所属组，生成的顶点不增加观测。
缺失值、组界、分面和断轴会将可见路径分开。时间插值采用精确的局部差值，
分类 x 轴则按实际显示的槽位间距连接。

Python 可直接在线、路径或 Element 上设置：

```python
from lichtung_plot import line_path

plot = line_path(x=[0.0, 4.0], y=[0.0, 8.0]).connection([[0.25, 0.75]])
assert plot.get_connection() == ((0.25, 0.75),)
```

在位次图中，按队伍连接各期的名次，用颜色区分赛区：

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.data import DataRole
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import RankField as F, Stat

path = Element.line(group=after_stat(F.GROUP), line_color=after_stat(DataRole.HUE),
                    connection="smoothstep")
layer = Layer([path], stat=Stat.rank(), x=[1, 1, 1, 2, 2, 2],
              y=[10, 9, 8, 11, 8, 9], group=["A", "B", "C", "A", "B", "C"],
              hue=["East", "East", "West", "East", "East", "West"])
plot = Drawing(axes=("x", "y")).add(layer).y_reversed(True)
```

核心 Rust 共用同一几何内核：

```rust
use lichtung_plot::{plots::ConnectionTemplate, CategoryValues, NumericValues, Plot};

let path = Plot::line_path(
    NumericValues::new("x", [0., 4.]),
    NumericValues::new("y", [0., 8.]),
)
.connection(ConnectionTemplate::new([[0.25, 0.75]])?)?
.show_markers(false);
path.render()?;

let period = NumericValues::new("period", [1., 1., 2., 2.]);
let rank = NumericValues::new("rank", [1., 2., 2., 1.]);
let team = CategoryValues::new("team", ["A", "B", "A", "B"])?;
let bump = Plot::line(period, rank)
    .group(team.clone())
    .hue(team)
    .y_reversed(true)
    .connection(ConnectionTemplate::smoothstep())?;
bump.render()?;
```

**连接着色与标记选择。** Python 示例给三条连接分别指定颜色，`markers_at` 选中
第一个和第三个观测。隐藏再显示，仍只标这两点。若另加独立点层，该层会一直显示。

```python
from lichtung_plot import line_path

p = line_path(x=[0., 1., 2., 3.], y=[1., 3., 2., 4.])
p.line_color(segments=["#b63b32", "#198264", "#2359ad"]).markers_at([0, 2])
p.show_markers(False).show_markers(True)
assert p.line_segments() == ((0, 1), (1, 2), (2, 3))
p.render()
```

下面的 Rust 示例用四个顶点的数值映射颜色，每隔一个观测画一个标记。

```rust
use lichtung_plot::{elements::IntervalSelection, scales::ColorChannel, NumericValues, Plot};

let path = Plot::line_path(
    NumericValues::new("x", [0., 1., 2., 3.]),
    NumericValues::new("y", [1., 3., 2., 4.]),
)
.line_color(ColorChannel::vertices(NumericValues::new("T", [7., 4., 5., 9.])))
.markers_at(IntervalSelection::every(2)?);
path.render()?;
```

用 `vertices=` 给每个原始行赋值，节点颜色沿两侧连接延伸至中点。
用 `segments=` 时，可先读 `line_segments()`，查看分组、分面、排序和处理
缺口后实际连接的有序端点对。段色按起点的原始槽号排列。也可选表中一列，
把所有没有出段的行留空。数值与分类通道生成对应的标尺指南，直接颜色不生成指南。

`markers_at(mask=...)`、`markers_at(source_rows=...)` 和 `markers_at(every=2)`
按观测选择标记。`markers_at(distance=30.)` 将相距 30 个 CSS 像素的目标位置
吸附到最近的投影节点。路径和原始数据仍保留全部节点。调用 `markers_at()`
可恢复所有标记。

两个 Rust 适配器同样转发该设置。普通 `Scatter` 的 `x` 与 `y` 各自支持分类或显式
`RawKeyValues` 坐标，普通 `Line` 的 `x` 也支持分类或显式 `RawKeyValues`（按真实离散轴顺序
排序并保留同组唯一性与投影、拾取及配方换源原键）。离散 `group` 与 `hue` 通道除精确字符串外，
也直接接收同表的无单位有限浮点、精确整数或布尔列作为离散原键，不经字符串格式化合并，
也不放宽普通文字分类角色的类型边界：

```rust
use lichtung_plot_ndarray as nd;
use lichtung_plot_polars as pl;
use ndarray::array;
use polars_core::prelude::df;

let a = array![[0., 0.], [4., 8.]];
let path = nd::LinePath::from_data(a.view(), 0, 1)?
    .connection(nd::plots::ConnectionTemplate::new([[0.25, 0.75]])?)?;
path.render()?;
let source = array![
    [1., 1., 10., 1.],
    [1., 2., 20., 1.],
    [2., 2., 10., 1.],
    [2., 1., 20., 1.]
];
let bump = nd::Line::from_data(source.view(), 0, 1)?
    .group(2)?
    .hue(3)?
    .y_reversed(true)
    .connection(nd::plots::ConnectionTemplate::smoothstep())?;
bump.render()?;

let frame = df!("x" => [0., 4.], "y" => [0., 8.])?;
let path = pl::LinePath::from_data(&frame, "x", "y")?
    .connection(pl::plots::ConnectionTemplate::new([[0.25, 0.75]])?)?;
path.render()?;
let frame = df!("year" => [1., 1., 2., 2.], "rank" => [1., 2., 2., 1.],
                "team" => ["A", "B", "A", "B"])?;
let bump = pl::Line::from_data(&frame, "year", "rank")?
    .group("team")?
    .hue("team")?
    .y_reversed(true)
    .connection(pl::plots::ConnectionTemplate::smoothstep())?;
bump.render()?;
```

### 一元函数线与二维参数曲线

`line` 与 `line_path` 还支持直接传入数学函数，与坐标列供值模式互斥。
构造阶段不会调用函数；独立 `sample_result()` 执行一次新采样，
`render_with_results()` 在同一轮内共享本次 `SampleResult`，而回放已冻结的
`Output` 不再重复求值。

```python
import math
from lichtung_plot import line, line_path
from lichtung_plot.stats import CurveSampling, Function

parabola = line(function=lambda x: x * x, domain=(0.0, 2.0), samples=3)
sample = parabola.sample_result()
assert list(sample.x) == [0.0, 1.0, 2.0]
assert list(sample.y) == [0.0, 1.0, 4.0]

circle = line_path(
    function=Function.parametric(Function.cos(), Function.sin()),
    parameter=(0.0, math.tau),
    periodic=True,
    sampling=CurveSampling.fixed(4),
)
```

Rust 核心通过 `Plot::line_function`、`Plot::line_path_function` 以及 `stats`
下的 `CurveDomain`、`CurveSampling`、`Function`、`ParametricFunction` 和
`SampleResult` 提供同一能力：

```rust
use std::f64::consts::TAU;
use lichtung_plot::{Plot, stats::{CurveSampling, Function, ParametricFunction}};

let parabola = Plot::line_function((0.0, 2.0), |x: f64| x * x)
    .sampling(CurveSampling::fixed(3)?);
let sample = parabola.sample_result()?;

let circle = Plot::line_path_function(
    (0.0, TAU),
    ParametricFunction::components(Function::cos(), Function::sin()),
)
.periodic(true)
.sampling(CurveSampling::fixed(4)?);
```

自适应采样在每段检验 1/4、1/2、3/4 探针与弦的偏差并复用共享节点；返回
`None` 表示显式间断而不跨缺口连线，非有限值则作为 `InvalidValue` 报错。
求值始终在源物理量空间进行，随后转换至显示单位；叠加时
`domain="host_axis"`（`CurveDomain::host_axis()`）沿用宿主的独立 x 轴窗口。
固定横轴的分面共用采样窗口，自由横轴按各面板自己的窗口采样。

`parameter(...)` 会替换整个参数域，包括单位和周期设置。要反向绘制上面的圆，
Python 用 `circle.parameter((math.tau, 0.0)).periodic()`，Rust 用
`circle.parameter((TAU, 0.0)).periodic(true)`。这样只求四个不同节点的值，
闭合接缝时复用起点。

便携配方可无数据绑定重播原生 `Function` 与组合参数曲线（显式 `nodes` 可按
常规绑定替换），并明确拒绝任意闭包且指明 `function` 字段。

### 比较分箱计数与密度

第一箱有一条记录，第二箱有三条，质量分别是 2 和 4。第二箱的宽度
是第一箱的两倍，所以两箱的概率密度相等。下面用 `F.COUNT` 绘制
记录数；改用 `F.DENSITY` 可绘制每单位 x 的概率密度。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import BinField as F, Stat

point = Element.point(x=after_stat(F.CENTER), y=after_stat(F.COUNT))
layer = Layer(point, x=[0., 1., 2., 3.], weights=[2., 0., 3., 1.],
              stat=Stat.bin(bins=[0., 1., 3.]))
result = layer.stat_result()
assert list(result.values(F.COUNT)) == [1, 3]
assert list(result.values(F.MASS)) == [2., 4.]
assert list(result.values(F.DENSITY)) == [1 / 3, 1 / 3]
plot = Drawing(axes=("x", "y")).add(layer)
```

`Stat.bin` 沿用样本直方图的定箱规则。这里 1 归入第二箱，最右端
的 3 也计入。`bin_closure("right")` 将恰好位于内部箱界上的观测归入
左侧箱。跨面板共用箱界时设 `bin_scope("plot")`，共用分母时设
`normalization("pooled")`。`cumulative("reverse")` 增加从高到低
累计的字段，并保留每箱原成员。可用 `width=` 或 `edges=` 传入函数，
按各总体选择箱宽或箱界。`layer.get_stat().get_bins()` 只读回规则。


### 在指定位置求密度

下面两个观测值 1 和 3 的权重分别占总量的四分之一和四分之三。
曲线表示密度。要知道某个位置及其左侧占多少概率，可读取累计概率。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.stats import DensityField as F, Stat

curve = Element.line(x=after_stat(F.X), y=after_stat(F.DENSITY))
fit = (Stat.density(bandwidth=1.0).kernel("triangular")
       .grid([0., 1., 2., 3., 4.]).cumulative(True))
layer = Layer(curve, x=[1., 3.], weights=[1., 3.], stat=fit)
result = layer.stat_result()
assert list(result.values(F.DENSITY)) == [0., 0.25, 0., 0.75, 0.]
assert list(result.values(F.CUMULATIVE)) == [0., 0.125, 0.25, 0.625, 1.]
plot = Drawing(axes=("x", "y")).add(layer)
```

五个求值位置独立于两个观测值。`fit.grid(None)` 恢复自动网格。
对分组数据，`fit.grid_scope("plot")` 让各组共用求值位置；
`fit.normalization("pooled")` 让每组在整个分布上的密度积分等于该组的权重占比。
这些方法返回新的统计声明。用 `layer.get_stat()` 读取已绑定到图层的声明。

### 统计重合点或保留首次观测

多个观测落在同一位置时，`Stat.count_points()` 默认用点面积表示该位置的权重和。
下例改用面积表示各位置的权重占比。传给 `SizeScale.area` 的两个端点是半径，
单位为 CSS 像素。

```python
from lichtung_plot import Drawing, Element, Layer
from lichtung_plot.elements import after_stat
from lichtung_plot.scales import SizeScale
from lichtung_plot.stats import CountPointsField as F, Stat

sample = dict(x=[1, 1, 3], y=[4, 4, 7], source_rows=[41, 7, 30])
points = Element.point().point_size(
    after_stat(F.PROP), scale=SizeScale.area(0, 9, domain=(0, 1))
)
drawing = Drawing(axes=("x", "y")).add(
    points, **sample, weights=[1, 3, 2], stat=Stat.count_points()
)
result = drawing.stat_result()
assert list(result.values(F.COUNT)) == [2, 1]
assert list(result.values(F.WEIGHT_SUM)) == [4, 2]
assert list(result.values(F.PROP)) == [4 / 6, 2 / 6]

kept = Layer(Element.point(), **sample, stat=Stat.unique_rows())
unique = kept.stat_result()
assert unique.representative_slots == (0, 2)
assert unique.domains()[0].source_rows == (41, 30)
```

`count_points` 与 `unique_rows` 保持一张完整科学表；显式按组选择会报错。
每个分面内按 `group` 算分母。未指定 `group` 时按 `hue` 分别计算；两者均未指定时，
分母是全板总权重。组内不同的 `hue` 仍分成不同的点。零权重观测计入行数。
整组总权重为零时，占比没有定义，可选 `F.COUNT` 显示行数。权重必须有限且非负。
用 `missing="omit_null"` 排除测量值或权重缺失的行。

`Stat.unique_rows()` 按绑定值比较记录，每一类都保留输入顺序中的第一行。
行 ID 用于追溯。要用质控标志区分其余值相同的行，可以指定 `compare_key=flags`。
两种统计都能通过 `result.members(field)` 读取原始成员。拾取统计点后，
`source_members` 提供同一组来源关系。

### 显示给定的显著性比较

两两比较图族可以调整局部括注的排布，而不改变给定结果、原始位置、系列目标或来源
绑定：

- `SignificanceLayout::inside()`（默认）保留数据范围的自动扩展。
  `SignificanceLayout::outside()` 在数值轴增长端外侧预留实测轨带，且绝不扩大
  固定的数据窗。
- `order(SignificanceOrder::SpanAscending)` 先按实际的投影跨度打包括注，再回退
  到原锚点顺序。`hide_ns(true)` 只隐藏显示为 `ns` 的结果，仍保留它们在布局
  报告中的声明和位置。
- 可选的有限非负 `step_px` 和 `tick_height_px` 会局部覆盖面板主题。用
  `plot.significance_layout(layout)?` 应用策略，用 `get_significance_layout()`
  读取，用 `significance_layout(None)?` 清除并恢复主题几何与原锚点顺序。面板
  放不下该策略时会在预检阶段报错。

ndarray 和 Polars 适配器提供相同的构造器和读回方法；
`elements::significance_pairwise` 与 `elements::significance_pairwise_from_data`
返回 `Vec<Significance<Pairwise>>`，可直接交给 `.significance(...)`。

```rust
use lichtung_plot::{
    elements::{
        Significance, SignificanceLayout, SignificanceMark, SignificanceOrder, SignificanceTarget,
    },
    plots::BarInput,
    CategoryValues, NumericValues, Plot, Result,
};

fn main() -> Result<()> {
    let category = CategoryValues::new("group", ["A", "A", "B", "B"])?;
    let estimate = NumericValues::new("estimate", [5., 3., 4., 5.]);
    let series = CategoryValues::new("sample", ["x", "y", "x", "y"])?;
    let results = [
        Significance::between(
            SignificanceTarget::category_series("A", "x"),
            SignificanceTarget::category_series("B", "x"),
            SignificanceMark::PValue(0.02),
        ),
        Significance::between(
            SignificanceTarget::category_series("A", "y"),
            SignificanceTarget::category_series("B", "y"),
            SignificanceMark::PValue(0.004),
        ),
    ];
    let layout = SignificanceLayout::outside()
        .order(SignificanceOrder::SpanAscending)
        .hide_ns(true)
        .step_px(14.0)?
        .tick_height_px(4.0)?;
    let chart = Plot::bar(category, BarInput::estimates(estimate))
        .series(series)
        .significance(results)
        .significance_layout(layout)?;
    assert_eq!(chart.get_significance_layout(), Some(layout));
    let restored = chart.clone().significance_layout(None)?;
    assert_eq!(restored.get_significance_layout(), None);
    Ok(())
}
```

捕获的 `Layer` 快照同样提供 `get_significance_layout()` 与
`get_significance()`。在 `Output::layout_report()` 中，每个面板的
`LayoutNode::significance()` 是按原标注顺序排列的
`SignificanceComparison` 记录，包含 `source_index()`、`placement()`、
`is_hidden()`、`level()`、`line()` 和 `tips()`。隐藏项保留原位置和
放置方式，`level()`、`line()` 与 `tips()` 返回 `None`。完整配方与 Style 配方都保存
`significance_layout`；套用 Style 配方只改变呈现方式，不替换给定结果。

### 常量响应的 R²

当参与拟合的所有响应值相等时，总平方和为零，R² 没有定义。
`stats::regression::ols` 和 `ols_with_operation` 返回
`(intercept, slope, Option<f64>)`，此时 `FitDiagnostics::r_squared()` 也返回
`None`。拟合线和残差仍然可用。若预测变量为常量，斜率仍无定义，拟合会报错。

如果应用约定把完全拟合的常量响应记为 R² = 1，请在调用端显式采用这一约定：

```rust
use lichtung_plot::stats::regression::ols;

fn main() -> lichtung_plot::Result<()> {
    let (intercept, slope, r_squared) = ols(&[0., 1., 2.], &[5., 5., 5.])?;
    assert_eq!((intercept, slope, r_squared), (5., 0., None));
    let score = r_squared.unwrap_or(1.0);
    assert_eq!(score, 1.0);
    Ok(())
}
```

```python
from lichtung_plot import regression

fit = regression(x=[0., 1., 2.], y=[5., 5., 5.]).stat_result()
r2 = fit.groups()[0].diagnostics.r_squared
score = 1.0 if r2 is None else r2
```

### 小提琴侧别、内标与供值曲线

`Plot::violin` 与 `violin(...)` 默认绘制镜像琴身（`both`）、逐组峰值定宽（`width`）
与自动内箱须（`auto`）。可通过 `side("left")`、`side("right")` 或
`side("split")`（支持显式 `sides` 映射及 `spine="center"`／`"slot_edge"`）、
`position("identity")` 或 `Position::dodge()`（配合 `[0, 1)` 内的 `gap`）、
`orientation("horizontal")` 及 `inner("box" | "quartiles" | "points" | "stick" | "none")`
在同一套准备几何上组合呈现。

```python
from lichtung_plot import violin
from lichtung_plot.plots import DensityProfiles

p = (
    violin(category=["A", "A", "A", "A", "A", "A", "A", "A"],
           value=[0., 2., 4., 6., 1., 3., 5., 7.],
           series=["X", "X", "X", "X", "Y", "Y", "Y", "Y"])
    .side("split")
    .inner("quartiles")
)

profiles = DensityProfiles(["A", "A", "A"], [0., 2., 4.], [0.1, 0.5, 0.1])
profiles = profiles.observations(["A", "A", "A"], [0.5, 2.0, 3.5]).counts(["A"], [3])
supplied = violin(curves=profiles).side("left").inner("stick").normalization("count")
```

供值 `DensityProfiles` 保留原键与原曲线，不重做 KDE，也不虚构样本。摘要
（`summaries`）、真实观测（`observations`）、人数（`counts`）、均值（`means`）、
极值（`extrema`）与分位（`quantiles`）各为独立域，可分别绑定或重绑；缺少对应
真实域而请求相应内标或 `count` 归一时会直接报错。`normalization("area" | "count")`
按 `profile_scope`（默认 `"panel"`，亦可选 `"group"`、`"plot"` 或 `by=[...]`）比较。

### Boxplot 分位算法、须端、缺口、均值与供值摘要

`Plot::boxplot` 与 `boxplot(...)` 保持既有默认：Type-7 线性分位（`linear`）、
1.5 IQR 阈内最外观测须（`iqr`）、不画均值、无缺口、统一离群点（`all`）。样本箱
线图可分别选择 `quartile_method("plotly_linear" | "inclusive" | "exclusive")`、
`whiskers("theoretical_fences" | ("iqr", k) | ("percentiles", lo, hi))`、零 IQR 时的
`auto_range(True)`、渐近缺口 `notch("asymptotic")` 或显式带种子的
`notch("bootstrap", resamples=..., seed=...)`、独立均值 `show_means(True)` 与
`mean_style("point" | "line")`，以及 `show_fliers(False)` 或分级离群
`fliers("classified")`（严格区分内部围栏外与达到 3 IQR 外界的远离群，等于内部围栏
不算越界）。

```python
from lichtung_plot import boxplot
from lichtung_plot.plots import BoxSummary

sampled = (
    boxplot(category=["A"] * 5, value=[0., 1., 2., 3., 100.])
    .quartile_method("exclusive")
    .whiskers("theoretical_fences")
    .notch("asymptotic")
    .show_means(True)
    .fliers("classified")
)

summary = (
    BoxSummary(["A"], [1.0], [2.0], [3.0], [0.0], [3.0])
    .fences([-2.0], [6.0])
    .means([2.2])
    .notches([1.3], [2.7])
    .outliers(["A"], [100.0], source_rows=[517])
)
supplied = boxplot(summary=summary).show_means(True).fliers("classified")
```

供值 `BoxSummary` 保留原键、实际 `low`/`high` 须端以及独立的 `fences`、`means`、
`notches` 与 `outliers`，不从五数倒算均值或重新估计。超出 `[q1, q3]` 的给定缺口
原样保留而不夹回四分位；缺少对应真实域而请求画均值、缺口、分级离群或原始观测叠加
时会直接报错。

均值点和均值线都用 `ElementRole.MEAN` 选择。按系列编辑会同时影响多个类别；
只改其中一个箱体时，可用拾取返回的 `member_key` 选择该类别和系列。
`outliers(..., source_rows=...)` 为离群点指定独立的行号，配方换源时与离群值一起绑定。

<a id="nested-quantiles"></a>

### 深分位箱图与嵌套分位区间

深分位箱图 `boxenplot` 是独立科学图族，支持样本模式（`k_depth` 可选 `"tukey"`、
`"full"`、`"proportion"`、`"trustworthy"` 或正整数深度；`width_method` 可选
`"exponential"`、`"linear"` 或 `"area"`；`show_fliers` 控制离群点显示）和供值
`LetterValues` 模式：

```python
from lichtung_plot import boxenplot
from lichtung_plot.plots import LetterLevel, LetterValues

sampled = (
    boxenplot(category=["A"] * 256, value=list(range(256)))
    .k_depth("trustworthy", trust_alpha=0.05)
    .width_method("area")
)

lv = LetterValues.from_layers(
    center_keys=["A"],
    median=[50.0],
    layer_keys=["A", "A"],
    levels=[LetterLevel.probabilities(0.25, 0.75), LetterLevel.probabilities(0.125, 0.875)],
    lower=[25.0, 12.5],
    upper=[75.0, 87.5],
).outliers(["A"], [150.0])
supplied = boxenplot(summary=lv).width_method("linear")
```

供值 `LetterValues` 在 `DataRole.SUMMARY` 下分别保留中心域、嵌套层域及可选独立离群
域，不运行 `k_depth` 也不合成缺失源行号；交错分位层与平表重复中位冲突会被直接拒绝。

平表中同组每层都填写同一个中位数，拾取中位线时会返回这些行。要给中心指定行号，
请用 `from_layers` 传入单独的中心表。离群点的行号通过 `.outliers(..., source_rows=...)`
指定，配方换源时与离群表一起绑定。`area` 按每翼的概率质量除以显示高度来计算宽度。
例如周期转成频率时，长周期一翼的概率质量会随之移到低频一侧。
