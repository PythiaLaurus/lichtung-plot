<a id="gallery-recipes"></a>
## 科学绘图案例

[English](../en/index.html#gallery-recipes)

本图库用图形展示科研问题和相应的读图方式。所有数值都是合成数据或调用者给定的
示意值，不是研究结果。每篇讲解说明图形展示什么、各面板怎么看、输入该怎样替换，并
链接到完整可运行的源码。示例共用可复用的
[图库主题](examples/lichtung-plot/support/gallery.rs)和
[输出辅助代码](examples/lichtung-plot/support/output.rs)；需要生成变化的示例还使用
[合成输入](examples/lichtung-plot/support/synthetic.rs)。

<a id="distributions"></a>
### 雨云图：不要只看均值

![样本分布、统计摘要与逐个观测值](gallery/distributions/distributions.svg)

三组数据的分布除了均值，还在哪些方面不同？雨云图为每组同时画出平滑密度、统计摘要
和每一个观测。这个合成示例每组有 80 个固定样本：Baseline 中心约为 620 ms，
Practice 为 485 ms，Transfer 为 535 ms，三组离散程度不同，并且带有右偏成分。
图形只作描述，不执行显著性检验。

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-values}}
```

把原始样本传给 `RaincloudInput::samples`，不需要预计算四分位数。每个条件名就是
类别标签，因此无需另设 hue 通道。绘图器根据样本绘制展示摘要，示例不作推断结论。
三组共用一条完成时间轴，便于直接比较中心位置、离散程度和尾部。换成自己的数据时，
替换图中的条件配置，或直接把自己的类别和完成时间数组传给 `RaincloudInput::samples`。

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-plot}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 13_distributions`。
[完整源码](examples/lichtung-plot/13_distributions.rs) · [原尺寸 SVG](gallery/distributions/distributions.svg) ·
[RaincloudInput API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.RaincloudInput.html) · [返回图库](#gallery)

<a id="expression-heatmap"></a>
### 热图：观察响应随时间的协同变化

![有序矩阵中的合成表达模式](gallery/expression-heatmap/expression_heatmap.svg)

八个响应程序在八个时间点怎样变化？这张热图以程序为行，以刺激后的时间（0、1、2、3、
4、6、8、12 小时）为列，颜色表示 log2 fold change。沿着每行可以看出早期诱导、
短暂抑制和后期恢复，不必把每个单元拆成一张小图。行标签和时间标签按给定顺序排列；
绘图器不推断聚类或生物学含义。各列按类别等距排布，间距不与实际经过的时间成比例。

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-values}}
```

显式发散色阶把零放在中性色，并把整个色域固定为 [-2, 2]。蓝色表示负的
log2 fold change，近白色表示零，红色表示正值，因此正向诱导和负向抑制在整个矩阵中
可以直接比较。给每个单元印上数字是可选项。换成自己的矩阵时，替换数值并让行列标签
与顺序保持一致；如果数值超出 [-2, 2]，请相应调整固定色域。

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-plot}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 14_expression_heatmap`。
[完整源码](examples/lichtung-plot/14_expression_heatmap.rs) · [原尺寸 SVG](gallery/expression-heatmap/expression_heatmap.svg) ·
[ContinuousColorScale API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.ContinuousColorScale.html) · [返回图库](#gallery)

<a id="effect-intervals"></a>
### 森林图：把估计放回不确定性中

![围绕零参照的给定效应估计及区间](gallery/effect-intervals/effect_intervals.svg)

哪些脑区的给定效应与无效应参照分开了？完整区间同时显示点估计和不确定性。本例展示
七个具名合成标准化效应（单位 a.u.），下界和上界均由调用者提供。完全位于零线一侧
的区间在图上与参照线分开：这里 Prefrontal、Parietal、Temporal 和 Hippocampus
位于正值一侧，Occipital、Insula 和 Cerebellum 的区间则跨过零。这只是一种视觉
描述，不是显著性结论；这些估计也不是临床研究结果、计算得到的置信区间或假设检验
输出。

```rust
{{#include ../../../../crates/lichtung-plot/examples/15_effect_intervals.rs:effect-plot}}
```

换成自己的数据时，为每个具名行提供估计值和上下界；除非另行配置，参照线仍位于零。

运行 `cargo run --locked --offline -p lichtung-plot --example 15_effect_intervals`。
[完整源码](examples/lichtung-plot/15_effect_intervals.rs) · [原尺寸 SVG](gallery/effect-intervals/effect_intervals.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [返回图库](#gallery)

<a id="time-response"></a>
### 折线与带：响应如何随时间展开

![带有给定包络的三种响应动力学](gallery/time-response/time_response.svg)

三条响应曲线在速度和幅度上怎样不同？三条曲线在第 0 小时都从相对响应 1.0 出发，在
24 小时内下降。Compound A 下降最快、幅度最大，Compound B 的速度和幅度居中，
Control 只有轻微变化。阴影包络是给定的示意边界，不是拟合得到的置信区间；每条曲线
的上下界都与它的数据行逐一对齐。

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-values}}
```

`hue` 把三种处理分成不同颜色的系列，`band` 用对齐的下界和上界画出阴影包络。
这里关闭点标记，让完整轨迹及包络成为重点，而不是逐个抽样观测。

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-plot}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 16_time_response`。
[完整源码](examples/lichtung-plot/16_time_response.rs) · [原尺寸 SVG](gallery/time-response/time_response.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [返回图库](#gallery)

<a id="calibration"></a>
### Canvas：校准关系与残差结构

![校准关系旁的残差分布](gallery/calibration/calibration.svg)

校准关系成立得怎么样？左图显示 96 个合成样本的检测器信号随浓度变化，并叠加一条
描述性拟合直线；右图显示这些样本相对于已知生成直线的误差分布。这些误差来自
`signal = 2 + 3.2 * concentration` 的偏差，不是左侧普通最小二乘拟合直线的残差。
明确区分两者，可以避免把方便的合成示例误解为统计分析。

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-values}}
```

回归图只作描述性展示，并显式关闭区间带。直方图使用密度归一化、14 个分箱、内部
核密度曲线，以及保留原始生成模型残差的 rug 标记。

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-panels}}
```

两个面板继承同一完整 Canvas 主题，在统一出版框架中组合，但浓度轴和残差轴仍是两条
不同含义、彼此独立的横轴，并未被当作共享轴。

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-canvas}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 17_calibration`。
[完整源码](examples/lichtung-plot/17_calibration.rs) · [原尺寸 SVG](gallery/calibration/calibration.svg) ·
[Canvas API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Canvas.html) · [返回图库](#gallery)
