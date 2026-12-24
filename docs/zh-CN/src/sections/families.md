<a id="families"></a>
## 选择图族

[English](../en/index.html#families)

每张图都属于一个确定的图族，各有自己的构造函数和选项。
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
列出可用签名；不适用于某个图族的选项会被拒绝，而不会悄悄忽略。选图族时，先看手里
的数据和要表达的比较，而不只看图元外形。

下表列出全部 26 个图族，并链接到本指南中对应的图形与代码讲解：

| 构造函数 | 用途与必需输入 | 图形及源码讲解 |
| --- | --- | --- |
| `scatter` | 在 x、y 上成对出现的数值观测 | [酶反应](#first-plot) |
| `histogram` | 原始样本或调用者给定的箱高 | [校准残差](#calibration) |
| `density` | 平滑后的样本分布 | [分布诊断](#distribution-diagnostics) |
| `ecdf` | 经验累计分布，可带权重与尾部方向 | [分布诊断](#distribution-diagnostics) |
| `qq` | 样本分位数与正态参照的比较 | [分布诊断](#distribution-diagnostics) |
| `point_interval` | 带区间边界的估计值 | [估计比较](#estimate-comparisons) |
| `line` | 普通数值折线系列，可附带区间带 | [时间响应](#time-response) |
| `trajectory` | 按显式分组保持分离的重复轨迹 | [有序过程](#ordered-processes) |
| `line_path` | 按输入顺序连接的数值路径 | [有序过程](#ordered-processes) |
| `interaction` | 分类条件上的剖面，以及分组估计和边界 | [有序过程](#ordered-processes) |
| `coefficient` | 具名加性对比或估计，可带可用性状态、详情和数值标签 | [估计比较](#estimate-comparisons) |
| `forest` | 相对参照值的估计与区间，可按 Log10 显示 | [效应与区间](#effect-intervals) |
| `dumbbell` | 用连接线配对的成对位置 | [估计比较](#estimate-comparisons) |
| `heatmap` | 用连续数值着色的分类行列网格 | [响应热图](#expression-heatmap) |
| `bar` | 竖向样本或给定估计 | [估计比较](#estimate-comparisons) |
| `horizontal_bar` | 横向样本或给定估计 | [估计比较](#estimate-comparisons) |
| `stacked_bar` | 带显式类别与系列／组成标签的竖向堆叠 | [组成剖面](#composition-profiles) |
| `stacked_horizontal_bar` | 带显式类别与系列／组成标签的横向堆叠 | [组成剖面](#composition-profiles) |
| `boxplot` | 分组样本的四分位摘要 | [分布诊断](#distribution-diagnostics) |
| `violin` | 分组的镜像样本密度估计 | [分布诊断](#distribution-diagnostics) |
| `raincloud` | 带密度、摘要和散点的分组样本，或完整给定的几何 | [不止于均值](#distributions) |
| `regression` | 数值关系与展示用拟合回归线 | [校准](#calibration) |
| `marginal` | 两个数值变量的联合视图与边际分布 | [联合测量](#joint-measurements) |
| `matrix` | 具名数值变量的散点矩阵，不是任意单元矩阵 | [多变量实验](#multivariate-assay) |
| `beeswarm` | 分类行上打包排列的散点，可用固定颜色或数值变量着色 | [组成剖面](#composition-profiles) |
| `waterfall` | 从显式起始总量开始累积的有序正负增量 | [有序过程](#ordered-processes) |

每个图族都规定了必需的数据通道；可选的 hue、group 或 color 设置不能替代它们。
例如，堆叠柱形图需要类别和组成／系列标签，蜂群图则需要分类行和数值位置。给定箱高
或雨云摘要等几何时，绘图器直接展示这些值，不会重新分析来生成它们。

### 混用图族与排列子图

`Plot::erase()` 把精确图族转换为 `Plot<kind::Any>`，便于与其他图族放在一起。
它保留公共配置、预检和发布能力，但之后不能再用图族专属的设置方法，因此应先配置好
精确图，再擦除或放入 Canvas。`Matrix` 和 `Marginal` 嵌套在 Canvas 中，或作为
整图加入 `facet_series` 时，会保留各自的内部区域；`facet_map` 可按分组行构造
复合图。参见[分面与 Canvas](#composition)。

[Python 接口](#python)同样以精确类提供这 26 个图族及各自的选项。可按科学问题浏览
[图库](#gallery)，找到完整图形和源码。
