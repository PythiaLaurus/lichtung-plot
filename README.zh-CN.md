# lichtung-plot

**[English](README.md)**

用 Rust 或 Python 绘制科研图，按面板名称组版，再将同一定稿导出为 SVG、PNG
或 PDF。你可以把多张图合成带书签的报告，也可以为 LaTeX 论文准备插图。
各类文件的导出设置见 [Python 示例](bindings/python/REFERENCE.md)。

你可以从 25 个科学图族中选择合适的图形，搭配绘图板和表格。保留观测数据的
原始单位，分别设置各坐标轴的显示单位。标注中可加入数学公式，换一批观测数据
后也能复用同一份绘图配方。

## 示例图库

以下图形均使用合成演示数据。点击图片可查看对应的完整可运行 Rust 示例。

| 响应曲线与给定包络 | 分布、摘要与独立观测 |
| --- | --- |
| [![带给定包络的三条时间响应曲线](docs/readme-images/time-response.svg)](crates/lichtung-plot/examples/16_time_response.rs) | [![同时显示分布及每个观测值的雨云图](docs/readme-images/distributions.svg)](crates/lichtung-plot/examples/13_distributions.rs) |

[![并排显示校准关系及其残差分布](docs/readme-images/calibration.svg)](crates/lichtung-plot/examples/17_calibration.rs)

**Canvas · 校准与残差。** 在同一张图中安排各自独立的科学视图。

查看原图：[响应曲线](docs/readme-images/time-response.svg) ·
[分布](docs/readme-images/distributions.svg) ·
[校准与残差](docs/readme-images/calibration.svg)。

[中文指南](docs/zh-CN/src/sections)与 [English guide](docs/en/src/sections)
链接到指南源码。要查看带图片和代码讲解的完整图库，请[在本地构建指南](docs/README.md)。

## 安装

以下安装说明适用于 [0.7.0 版本](https://github.com/PythiaLaurus/lichtung-plot/releases/tag/v0.7.0)。
请从 [crates.io](https://crates.io/crates/lichtung-plot/0.7.0) 或
[PyPI](https://pypi.org/project/lichtung-plot/0.7.0/) 安装对应版本。
Rust 核心与两个适配器分别打包；
仅依赖核心不会引入适配器或命令包。

```sh
cargo add lichtung-plot@0.7.0
python -m pip install lichtung-plot==0.7.0
```

pip 安装已包含 `lichtung-plot` 命令。以下方式任选其一：仅需命令时用
`uv tool install`；项目还要导入 Python 包时用 `uv add`；也可用 Cargo 编译命令：

```sh
uv tool install lichtung-plot==0.7.0
# 在 uv 项目中：
uv add lichtung-plot==0.7.0
uv run lichtung-plot --help
# Rust 原生命令：
cargo install lichtung-plot-cli --version 0.7.0 --locked
```

[发行页](https://github.com/PythiaLaurus/lichtung-plot/releases)列出实际可用版本、
可独立运行的命令制品、平台验收结果及校验值。若需直接从本仓库构建命令，在根目录运行
`cargo install --locked --path crates/lichtung-plot-cli`。

Rust 使用 1.96；兼容 Python wheel 采用从 CPython 3.10 开始的稳定 ABI。
Python 列表和元组无需额外安装数据提供库。绘图生成使用已安装系统字体；
绘图器不会下载字体或数据。

**从源码构建。** Rust 包和 Python 源码包都需要 Rust 1.96 或更新版本、C11 和
C++17 编译器、CMake 3.24+、Make 或 Ninja 等构建工具及 Perl 5。
视频编码无需另装 FFmpeg。x86-64 的 OpenH264 可选用 NASM。预编译 wheel 和独立命令无需执行这些
构建步骤。MP4 使用自行编译的 OpenH264。再分发前请查阅
[构建和分发说明](docs/codec-distribution.md)，本项目不主张享有 Cisco 针对
其二进制模块所述的专利许可安排。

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

Python：为说明文字留出位置，稍后按名称填入。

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

从同一定稿改变出版尺寸、写入二进制流，或依据真实布局添加已有 SVG／PNG 素材。
复用 Output 不再进行科学准备、字体发现或布局测量。

## 换算光谱的单位

探测器按纳米记录功率密度。要和以太赫兹为横轴的光谱比较，两个轴都要换算：
波长越长，频率越低；同一份功率在频率轴上占据的区间宽度也会改变。例如，
475–525 nm 波段的平均功率密度为 0.7 W/nm，换算后该波段的总功率仍为 35 W。

[Rust](crates/lichtung-plot/examples/spectral_density.rs) 和
[Python](bindings/python/examples/scientific_units.py) 示例都演示了如何换算各个采样点和整个波段。
[单位指南](docs/zh-CN/src/sections/axes.md#measurements) 还介绍了自动选择前缀、
设置带单位的坐标范围和指定声压参考值。

## 复用声明

提取可编辑的 TOML 配方；配方文件不保存观测数据行。

```python
recipe = trend.recipe("response.toml")
next_month = recipe.build({"x": [0., 5., 20.], "y": [1.2, 2.3, 3.1]})
next_month.svg("next-month")
```

可使用完整配方、转移样式或可填充 Canvas 版式。具名绑定支持内存输入及
本地 CSV、TSV、JSON、NPY、NPZ、Parquet 来源。命令读取同一声明语法，
调用同一原生引擎：

```sh
lichtung-plot fonts list
lichtung-plot template line --input-mode xy -o trend.toml
# 在 trend.toml 中补齐标记的选择与本地数据源。
lichtung-plot check trend.toml
lichtung-plot run trend.toml --action image -o trend.svg
lichtung-plot run trend.toml --action layout
```

已有图形可通过 `lichtung-plot composite` 放置本地 SVG／PNG 素材。
[配方 Schema](specs/recipe-0.7.0.schema.json)、共用的
[适配器及配方合同](specs/09_DATA_ADAPTERS.md)与命令帮助描述实际支持的字段与模式。

## 文档与开发

- [Rust API 文档](https://docs.rs/lichtung-plot)
- [简体中文指南](docs/zh-CN/src/sections) · [English guide](docs/en/src/sections)
- [指南及图库构建说明](docs/README.md)
- [变更记录与 0.x 迁移](CHANGELOG.md)

工作区包含独立核心 `crates/lichtung-plot`、ndarray 和 Polars 适配器、
`crates/lichtung-plot-cli`、以及 `bindings/python` 中的 Python 绑定。
`specs/` 是架构的唯一事实来源。开发专用的 `docs/book-helper` 执行现有示例。

在工作区根运行。首次使用时，先用 `cargo fetch --locked` 为离线命令缓存依赖：

```sh
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
just book-check
just lint
```

`just book` 使用已安装的 mdBook 0.5.4，以及包含匹配 wheel、NumPy、pandas 和
[指定版本 Polars](docs/README.md) 的 Python 环境，
生成新图库及两种语言指南。打包和定向验证命令见 `Justfile`。1.0 前，不兼容
变更按对应 minor 版本记入变更记录，提供具体迁移方式。

绘图器负责科学准备、布局与出版。应用方决定推断分析，并明确提供结果和注释。
核心不访问网络，不依赖其他 `lichtung-*` crate。

采用 MIT OR Apache-2.0 许可证。
