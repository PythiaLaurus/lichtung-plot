<a id="installation"></a>
## 安装与首张图

[English](../en/index.html#installation)

本指南介绍 0.7.0 的 Rust 与 Python 接口。编译 Rust 包需要 Rust 1.96 或更新版本。
绘图核心、[ndarray 适配器](#ndarray)、[Polars 适配器](#polars)与
`lichtung-plot-cli` 命令分别打包；仅依赖核心不会安装适配器或命令。

Rust 项目在项目目录运行 `cargo add lichtung-plot@0.7.0`。
Python 用户在运行代码的环境中执行 `python -m pip install lichtung-plot==0.7.0`。

相邻的 Rust 项目使用本地源码时，可以直接指向工作区成员：

```toml
[dependencies]
lichtung-plot = { path = "../lichtung-plot/crates/lichtung-plot" }
```

### Python 与命令行

Python 使用启用 GIL 的标准 CPython 3.10 或更新版本。扩展采用 `abi3-py310` 稳定
ABI，安装兼容的 wheel 不需要 Rust 编译器。没有匹配的 wheel 时，pip 可能尝试从源码
构建。Rust 包和 Python 源码包需要 Rust 1.96 或更新版本、C11 和 C++17 编译器、
CMake 3.24+、Make 或 Ninja 等构建工具以及 Perl 5。视频编码不要求另装 FFmpeg；
MP4 使用由源码构建的 OpenH264。

Python list、tuple 无需额外安装数据包。使用 NumPy、pandas 或 eager Polars 时，
再在同一环境中单独安装相应依赖。Polars 桥要求 `polars==1.41.2` 与
`polars-runtime-32==1.41.2`，不要求 PyArrow。第一张图的示例见
`bindings/python/README.md`；选列、缺失值及支持的数据提供库见
`bindings/python/REFERENCE.md`。

pip 安装已经包含 `lichtung-plot` 命令。只需命令时，用
`uv tool install lichtung-plot==0.7.0` 隔离安装；在同时导入包的项目中，用
`uv add lichtung-plot==0.7.0` 添加依赖，再运行 `uv run lichtung-plot --help`。
原生 Rust 命令可用 `cargo install lichtung-plot-cli --version 0.7.0 --locked`
安装；在本仓库中也可运行 `cargo install --locked --path crates/lichtung-plot-cli`。
[发行页](https://github.com/PythiaLaurus/lichtung-plot/releases)列出已发布的包和独立命令、
平台验收结果及校验值。

绘图器不需要初始化步骤。渲染前请安装能覆盖所需文字的字体；库不会下载字体。
默认有序字体栈为 Noto Sans、Noto Sans CJK SC、DejaVu Sans、Liberation Sans、Arial、
sans-serif。字体回退与失败规则见[输出与字体](#output)，配方与成品合成见[组版](#composition)。

<a id="first-plot"></a>
### 代码讲解：从数值到首张图

![不同底物浓度下的合成酶反应数据](gallery/first-plot/quick_start.svg)

先准备逐行对齐的底物浓度、反应速率和酶身份。示例中的两条曲线由示意饱和方程与
固定的正乘性扰动生成，仅作合成演示，不是实验测量或拟合动力学。完整示例在内存里
构造这些数值，不下载数据集：

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-values}}
```

把两个数值系列包装成具名 `NumericValues`，传给 `Plot::scatter`。`hue` 通道单独
保留酶身份，不参与坐标。`base_path` 将当前工作目录与 `quick_start` 组合；
`.svg` 补上 SVG 后缀，返回冻结的 `Output`，后续发布可以复用它：

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-publication}}
```

示例请求 840 × 560 CSS 像素，使标签在图库中仍可读。这是示例自己的选择，不是绘图器
默认值。可复用主题通过普通公开接口配置：

```rust
{{#include ../../../../crates/lichtung-plot/examples/support/gallery.rs:gallery-theme}}
```

首次运行时先缓存工作区依赖，再从仓库根运行完整源码：

```sh
cargo fetch --locked
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
```

示例无须参数，默认把产物写入当前工作目录。追加 `-- <directory>` 可重定向输出；
该可选目录不存在时会自动创建，相对路径以当前工作目录为基准。本例写出
`quick_start.svg` 并报告冻结后的尺寸。

`.svg` 发布轮廓文字。渲染操作返回不透明的 `Output`，后续可在不重新渲染的情况下
发布其他格式、尺寸或区域。图构造函数接受的数据类型见[数据与表格](#data)，
发布选项见[输出](#output)。

[完整源码](examples/lichtung-plot/01_quick_start.rs) ·
[共享输出辅助代码](examples/lichtung-plot/support/output.rs) ·
[图库主题](examples/lichtung-plot/support/gallery.rs) ·
[合成输入](examples/lichtung-plot/support/synthetic.rs) ·
[原尺寸 SVG](gallery/first-plot/quick_start.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)
