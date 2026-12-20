<a id="families"></a>
## 选择图族

[English](../en/index.html#families)

每张图属于一个确定的图族，各有自己的构造函数与选项。
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html)
列出签名；不适用于该图族的选项会被拒绝，而不是被忽略。选择图族时，先看手里的数据
和要表达的比较，而不只看图元外形。

下表列出全部 25 个图族，并链接到本页的图形与代码讲解：

| 构造函数 | 用途与输入区别 | 图形及源码讲解 |
| --- | --- | --- |
| `scatter` | 成对数值观测 | [酶反应](#first-plot) |
| `histogram` | 样本或调用者给定几何 | [校准残差](#calibration) |
| `density` | 平滑的样本分布 | [分布诊断](#distribution-diagnostics) |
| `qq` | 样本分位数与正态分位数比较 | [分布诊断](#distribution-diagnostics) |
| `point_interval` | 带位置的估计及区间 | [估计比较](#estimate-comparisons) |
| `line` | 普通数值线系列 | [时间响应](#time-response) |
| `trajectory` | 构造时持有分组身份的重复轨迹 | [有序过程](#ordered-processes) |
| `line_path` | 保持来源顺序的数值路径 | [有序过程](#ordered-processes) |
| `interaction` | 分类条件剖面、分组估计与边界 | [有序过程](#ordered-processes) |
| `coefficient` | 具名估计，可带状态、详情和数值标签 | [估计比较](#estimate-comparisons) |
| `forest` | 相对参考值的估计与边界，包括 Log10 展示 | [效应与区间](#effect-intervals) |
| `dumbbell` | 成对位置及连接线 | [估计比较](#estimate-comparisons) |
| `heatmap` | 分类单元坐标与构造时持有的连续颜色通道 | [响应热图](#expression-heatmap) |
| `bar` | 竖向样本或给定估计 | [估计比较](#estimate-comparisons) |
| `horizontal_bar` | 横向样本或给定估计 | [估计比较](#estimate-comparisons) |
| `stacked_bar` | 必须给出系列身份的竖向堆叠 | [组成剖面](#composition-profiles) |
| `stacked_horizontal_bar` | 必须给出系列身份的横向堆叠 | [组成剖面](#composition-profiles) |
| `boxplot` | 分组样本分布摘要 | [分布诊断](#distribution-diagnostics) |
| `violin` | 分组镜像样本密度 | [分布诊断](#distribution-diagnostics) |
| `raincloud` | 样本或完整给定的分布几何 | [不止于均值](#distributions) |
| `regression` | 数值关系与展示回归 | [校准](#calibration) |
| `marginal` | 带原生边际展示的数值关系 | [联合测量](#joint-measurements) |
| `matrix` | 具名数值变量的散点矩阵，不是任意单元矩阵 | [多变量实验](#multivariate-assay) |
| `beeswarm` | 分类行、点打包及可选颜色映射 | [组成剖面](#composition-profiles) |
| `waterfall` | 有序增量及显式起始总量 | [有序过程](#ordered-processes) |

必需通道不能由可选的 hue、group 或 color 设置替代。例如，堆叠柱形图需要同时提供
类别与系列身份，蜂群图则使用一行分类和一行数值位置。给定几何表示绘图器直接展示
这些值，不会重新分析来生成它们。

### 混用图族与排列子图

`Plot::erase()` 把精确图族转换为 `Plot<kind::Any>`，便于与其他图族一起存放。
它保留公共配置、预检和发布能力，但不会恢复图族专属设置，因此应在擦除或放入 Canvas
之前配置好精确图。`Matrix` 和 `Marginal` 在嵌套 Canvas 中或作为整图加入
`facet_series` 时保留内部区域；`facet_map` 可按分组行构造复合图。
参见[分面与 Canvas](#composition)。

[Python 接口](#python)同样以精确类提供这 25 个图族及其专属选项。可按科学问题浏览
[图库](#gallery)，找到完整图形和源码。
