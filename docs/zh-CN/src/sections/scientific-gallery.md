<a id="gallery-recipes"></a>
## 科学绘图案例

[English](../en/index.html#gallery-recipes)

本图库展示不同科学问题及适合回答它们的图形。所有数值都是合成数据或调用者给定的
示意值，不是研究结果。每篇讲解说明图形表达什么、怎样替换输入，并链接到完整可运行
源码。示例共用可复用的[图库主题](examples/lichtung-plot/support/gallery.rs)与
[输出辅助代码](examples/lichtung-plot/support/output.rs)；需要生成扰动的示例还使用
[合成输入](examples/lichtung-plot/support/synthetic.rs)。

<a id="distributions"></a>
### 雨云图：不要只看均值

![样本分布、统计摘要与逐个观测值](gallery/distributions/distributions.svg)

两组数据除了均值，还在哪些方面不同？雨云图同时显示每组的密度、摘要和每个观测值。
这里每种条件有 80 个固定合成样本，中心与离散程度不同，并带有少量右偏贡献；示例
没有执行显著性检验。

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-values}}
```

把原始样本传给 `RaincloudInput::samples`，不需要预计算四分位数。组名本身就是类别
身份，因此无需另设 hue 通道。绘图器根据样本绘制展示摘要，示例不作推断结论。
换成自己的数据时，只需替换两个数组中的样本值。

```rust
{{#include ../../../../crates/lichtung-plot/examples/13_distributions.rs:distribution-plot}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 13_distributions`。
[完整源码](examples/lichtung-plot/13_distributions.rs) · [原尺寸 SVG](gallery/distributions/distributions.svg) ·
[RaincloudInput API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.RaincloudInput.html) · [返回图库](#gallery)

<a id="expression-heatmap"></a>
### 热图：观察随时间协同变化的响应

![有序矩阵中的合成表达模式](gallery/expression-heatmap/expression_heatmap.svg)

八个响应程序在八个时间点如何变化？一张矩阵就能展示早期诱导、短暂抑制和后期恢复，
不必把每个单元拆成一张小图。行与时间标签按预期顺序提供，绘图器不推断聚类或生物学
含义。列间距按类别等距排列，不与经过的时间成正比。

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-values}}
```

显式发散色阶把零映射为中性色，并把完整域固定为 [-2, 2]。统一参照让正负响应可以直接
比较，给每个单元标数字只是可选项。换成自己的矩阵时，替换数值并保持行列标签与顺序
对应即可。

```rust
{{#include ../../../../crates/lichtung-plot/examples/14_expression_heatmap.rs:expression-plot}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 14_expression_heatmap`。
[完整源码](examples/lichtung-plot/14_expression_heatmap.rs) · [原尺寸 SVG](gallery/expression-heatmap/expression_heatmap.svg) ·
[ContinuousColorScale API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.ContinuousColorScale.html) · [返回图库](#gallery)

<a id="effect-intervals"></a>
### 森林图：把估计放回不确定性中

![围绕零参照的给定效应估计及区间](gallery/effect-intervals/effect_intervals.svg)

哪些效应与无效应参照明显分开？完整区间同时显示点估计与不确定性。本例所有端点都由
调用者给定；它们不是临床研究结果、计算得到的置信区间，也不代表自动作出的显著性判断。

```rust
{{#include ../../../../crates/lichtung-plot/examples/15_effect_intervals.rs:effect-plot}}
```

换成自己的数据时，为每个具名行提供估计值和上下界；除非另行配置，参照线位于零。

运行 `cargo run --locked --offline -p lichtung-plot --example 15_effect_intervals`。
[完整源码](examples/lichtung-plot/15_effect_intervals.rs) · [原尺寸 SVG](gallery/effect-intervals/effect_intervals.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [返回图库](#gallery)

<a id="time-response"></a>
### 折线与带：响应如何随时间展开

![带有给定包络的三种响应动力学](gallery/time-response/time_response.svg)

多条响应曲线在速度和幅度上如何不同？这三条合成曲线二者都不同，阴影包络是给定的
示意边界，不是拟合得到的置信区间。上下界与各曲线保留相同的逐行对应关系。

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-values}}
```

`hue` 区分三个系列，`band` 使用对齐的下界和上界。这里关闭点标记，因为图形要展示
完整轨迹及包络，而不是逐个抽样观测。

```rust
{{#include ../../../../crates/lichtung-plot/examples/16_time_response.rs:response-plot}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 16_time_response`。
[完整源码](examples/lichtung-plot/16_time_response.rs) · [原尺寸 SVG](gallery/time-response/time_response.svg) ·
[Bounds API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Bounds.html) · [返回图库](#gallery)

<a id="calibration"></a>
### Canvas：校准关系与残差结构

![校准关系旁的残差分布](gallery/calibration/calibration.svg)

校准关系成立得怎么样？左图显示信号随浓度的变化及一条描述性直线；右图显示相对于
已知生成直线的误差分布。这些误差不是图中普通最小二乘拟合的残差。明确区分两者，
可以避免把方便的合成示例误解为统计分析。

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-values}}
```

回归图只作描述性展示，并显式关闭区间带。直方图使用密度归一化、核密度曲线及保留
原始残差的 rug 标记。

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-panels}}
```

两个面板继承同一完整 Canvas 主题，在统一出版框架中组合，但不把含义不同的两个横轴
当作共享轴。

```rust
{{#include ../../../../crates/lichtung-plot/examples/17_calibration.rs:calibration-canvas}}
```

运行 `cargo run --locked --offline -p lichtung-plot --example 17_calibration`。
[完整源码](examples/lichtung-plot/17_calibration.rs) · [原尺寸 SVG](gallery/calibration/calibration.svg) ·
[Canvas API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Canvas.html) · [返回图库](#gallery)
