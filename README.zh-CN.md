# lichtung-plot

**[English](README.md)**

用 Rust 或 Python 绘制科研图，按面板名称组版，再将同一定稿导出为 SVG、PNG
或 PDF。你可以把多张图合成带书签的报告，也可以为 LaTeX 论文准备插图。

你可以从 25 个科学图族中选择合适的图形，搭配绘图板和表格。保留观测数据的
原始单位，分别设置各坐标轴的显示单位。标注中可加入数学公式，换一批观测数据
后也能复用同一份绘图配方。

## 示例图库

以下示例均使用合成数据。点击图片查看大图，点击语言名称查看可运行的示例。

[![左侧为校准数据点和拟合直线，右侧为相对生成模型的残差直方图与密度曲线][calibration]][calibration]

**校准与残差。** 左图展示拟合直线，右图展示观测值相对数据生成模型的偏差分布。[Rust 示例][calibration-code]

| 响应随时间的变化 | 各组完成时间 |
| --- | --- |
| [![三条响应曲线在 24 小时内逐渐分开，阴影表示给定的上下界][time-response]][time-response] | [![雨云图同时展示三种条件下完成时间的密度、四分位数和每次观测][distributions]][distributions] |
| 曲线与区间带 · [Rust][time-response-code] | 雨云图 · [Rust][distributions-code] |

| 基因表达变化 | 不同脑区的效应 |
| --- | --- |
| [![八组响应随时间变化的热图，红色表示上调，蓝色表示下调][expression-heatmap]][expression-heatmap] | [![森林图展示七个脑区的效应估计、给定区间和零值参考线][effect-intervals]][effect-intervals] |
| 发散色阶热图 · [Rust][expression-heatmap-code] | 森林图 · [Rust][effect-intervals-code] |

[![四个面板分别展示两条趋势线、带区间的柱图、含缺失估计的森林图和突出两个单元格的热图][scientific-composition]][scientific-composition]

**一项实验的四个视图。** 左下图列出三个指标，标明其中一个无法估计。[Python 示例][scientific-composition-code]

[calibration]: docs/readme-images/calibration.svg
[calibration-code]: crates/lichtung-plot/examples/17_calibration.rs
[time-response]: docs/readme-images/time-response.svg
[time-response-code]: crates/lichtung-plot/examples/16_time_response.rs
[distributions]: docs/readme-images/distributions.svg
[distributions-code]: crates/lichtung-plot/examples/13_distributions.rs
[expression-heatmap]: docs/readme-images/expression-heatmap.svg
[expression-heatmap-code]: crates/lichtung-plot/examples/14_expression_heatmap.rs
[effect-intervals]: docs/readme-images/effect-intervals.svg
[effect-intervals-code]: crates/lichtung-plot/examples/15_effect_intervals.rs
[scientific-composition]: docs/readme-images/scientific-composition.svg
[scientific-composition-code]: bindings/python/examples/scientific_composition.py

阅读[中文指南](docs/zh-CN/src/sections)或 [English guide](docs/en/src/sections)；
指南构建说明见 [docs/README.md](docs/README.md)。

## 安装

可从 [crates.io](https://crates.io/crates/lichtung-plot)
或 [PyPI](https://pypi.org/project/lichtung-plot/) 安装 0.7.0 版软件包：

```sh
cargo add lichtung-plot@0.7.0
python -m pip install lichtung-plot==0.7.0
```

绘图核心与 ndarray、Polars 适配器分别打包；仅依赖核心不会安装适配器。
pip 安装同时包含 `lichtung-plot` 命令。可按需要选择其他安装方式：

```sh
uv tool install lichtung-plot==0.7.0
# 在 uv 项目中导入包并运行命令：
uv add lichtung-plot==0.7.0
uv run lichtung-plot --help
# Rust 原生命令：
cargo install lichtung-plot-cli --version 0.7.0 --locked
```

[发行页](https://github.com/PythiaLaurus/lichtung-plot/releases)列出已发布制品、
平台验收结果及校验值。若要从本仓库构建命令，在根目录运行
`cargo install --locked --path crates/lichtung-plot-cli`。

Rust 需要 1.96 或更新版本。Python 使用启用 GIL 的标准 CPython 3.10 或更新版本；
兼容的 wheel 采用稳定 ABI。
Python list、tuple 无需额外安装数据包；使用 NumPy、pandas 或 eager Polars 时
再单独安装。Polars 桥要求 `polars==1.41.2` 与 `polars-runtime-32==1.41.2`。
绘图使用已安装的系统字体，绘图器不会下载字体或数据。

**从源码构建。** Rust 包和 Python 源码包需要 Rust 1.96 或更新版本、C11 和
C++17 编译器、CMake 3.24+、Make 或 Ninja 等构建工具及 Perl 5。视频编码无需
另装 FFmpeg；MP4 使用源码构建的 OpenH264。预编译 wheel 和独立命令无需执行这些
步骤。再分发前请阅读[构建与分发说明](docs/codec-distribution.md)；本项目不主张
享有 Cisco 针对其二进制模块的专利许可安排。

## 绘制一张图

Rust：

```rust
use lichtung_plot::{NumericValues, Plot};

fn main() -> lichtung_plot::Result<()> {
    Plot::line(
        NumericValues::new("Time (h)", [0., 5., 20.]),
        NumericValues::new("Response", [1., 2., 3.]),
    )
    .title("Response over time")
    .svg("response")?;
    Ok(())
}
```

Python：为说明文字预留空间，稍后按名称填入：

```python
from lichtung_plot import Canvas, line
from lichtung_plot.layout import RectRef

trend = line(x=[0., 5., 20.], y=[1., 2., 3.]).title("Response")
page = Canvas.grid(1, 2).panel(0, 0, trend, name="trend")
page.reserve(0, 1, min_width=160, min_height=96, name="notes")
page.panel("notes", title="Observations", body="Three measurement times.")

out = page.render()
area = out.layout_report().rect(RectRef.plot_area("trend"))
out.svg("response")
attachment = out.encode("png", width=1200)
```

调用 `render()` 或像 Rust 示例一样直接从图形导出，都会渲染并返回冻结的
`Output`。用该输出换尺寸发布、编码成字节或写入流时，不会重复科学准备、
字体发现或布局。可参考布局报告，在图中放置已有 SVG／PNG 素材。

## 换算光谱的单位

探测器按纳米记录功率密度。要和以太赫兹为横轴的光谱比较，两个轴都要换算：
波长越长，频率越低；同一份功率在频率轴上占据的区间宽度也会改变。例如，
475–525 nm 波段的平均功率密度为 0.7 W/nm，换算后该波段的总功率仍为 35 W。

[Rust](crates/lichtung-plot/examples/spectral_density.rs) 和
[Python](bindings/python/examples/scientific_units.py) 示例演示如何换算单个采样点
和整个波段。[单位指南](docs/zh-CN/src/sections/axes.md#measurements)还介绍自动
前缀、物理限制和声压参考值；[English guide](docs/en/src/sections/axes.md#measurements)
提供对应内容。

## 复用声明

提取可编辑的 TOML 配方；配方文件不保存观测数据行：

```python
recipe = trend.recipe("response.toml")
next_month = recipe.build({"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]})
next_month.svg("next-month")
```

配方可以是完整图形、仅样式转移，或可填充的 Canvas 版式。具名绑定支持内存输入及
本地 CSV、TSV、JSON、NPY、NPZ、Parquet 来源。命令使用同一声明语法和原生引擎：

```sh
lichtung-plot fonts list
lichtung-plot template line --input-mode xy -o trend.toml
# 在 trend.toml 中补齐标记的选择与本地数据源。
lichtung-plot check trend.toml
lichtung-plot run trend.toml --action image -o trend.svg
lichtung-plot run trend.toml --action layout
```

已有图形可通过 `lichtung-plot composite` 放置本地 SVG 或 PNG 素材。
支持的字段与格式见 [CLI README](crates/lichtung-plot-cli/README.md)、
[Python 参考](bindings/python/REFERENCE.md)、
[配方 Schema](specs/recipe-0.7.0.schema.json)与
[数据及配方约定](specs/09_DATA_ADAPTERS.md)。

## 文档

- [Rust API 文档](https://docs.rs/lichtung-plot)
- [简体中文指南](docs/zh-CN/src/sections) · [English guide](docs/en/src/sections)
- [Python 参考](bindings/python/REFERENCE.md)
- [变更记录与 0.x 迁移](CHANGELOG.md)
- [指南构建说明](docs/README.md)

科学分析与推断由应用完成，推断结果和注释由应用提供。绘图器负责准备、布局与
发布，离线工作，不依赖其他 `lichtung-*` crate。

采用 MIT OR Apache-2.0 许可证。
