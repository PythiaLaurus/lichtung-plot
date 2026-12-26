<a id="installation"></a>
## 安装与首张图

[English](../en/index.html#installation)

本指南介绍**本地 0.8.0 开发树**中的 Rust 与 Python 接口。请用这份源码运行书中示例，
包括新增图族的示例。编译 Rust 包需要 Rust 1.96 或更新版本。
绘图核心、[ndarray 适配器](#ndarray)、[Polars 适配器](#polars)与
`lichtung-plot-cli` 命令分别打包；仅依赖核心不会安装适配器或命令。

相邻的 Rust 项目可以直接依赖工作区成员，按本地源码位置调整相对路径：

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
[Python README](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/README.md)；
选列、缺失值及支持的数据提供库见
[Python 参考](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md)。

要安装开发版，请先激活 Python 虚拟环境，在仓库根目录运行
`python -m pip install ./bindings/python`。这会编译扩展并安装 `lichtung-plot` 命令。
如只需原生 Rust 命令，可在同一目录运行 `cargo install --locked --path crates/lichtung-plot-cli`。

### 已发布的包（0.7.0）

下列命令安装的是 **0.7.0**。使用新增接口的示例需要上面的本地开发树。

- Rust 库：`cargo add lichtung-plot@0.7.0`。
- Python 包及命令行：`python -m pip install lichtung-plot==0.7.0`。
- uv 项目：先运行 `uv add lichtung-plot==0.7.0`，再运行 `uv run lichtung-plot --help`。
- 独立命令：`uv tool install lichtung-plot==0.7.0` 或
  `cargo install lichtung-plot-cli --version 0.7.0 --locked`。

[发行页](https://github.com/PythiaLaurus/lichtung-plot/releases)列出已发布的包和独立命令、
平台验收结果及校验值。

绘图器不需要初始化步骤。渲染前请安装能覆盖所需文字的字体；库不会下载字体。
默认有序字体栈为 Noto Sans、Noto Sans CJK SC、DejaVu Sans、Liberation Sans、Arial、
sans-serif。字体回退与失败规则见[输出与字体](#output)，配方与成品合成见[组版](#composition)。

<a id="first-plot"></a>
### 代码讲解：从数值到首张图

![不同底物浓度下的合成酶反应数据](gallery/first-plot/quick_start.svg)

每个点表示某一底物浓度下的反应速率。沿横轴比较两种颜色的点：低浓度时，两组的
速率都随浓度迅速上升；浓度升高后，野生型酶的反应速率更高。示例用饱和方程为
每种酶生成 72 个点，并加入少量可复现的波动。这些合成数据用来展示变化趋势，
示例没有拟合动力学模型。

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-values}}
```

把底物浓度和反应速率分别写成带名称的 `NumericValues`，传给 `Plot::scatter`。
这两个名称会显示在横轴和纵轴上。`hue` 为每种酶分配一种颜色，并生成图例。
示例把 `base_path` 设为 `directory.join("quick_start")`，最后一行写出
`quick_start.svg`：

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-publication}}
```

这张图的尺寸是 840 × 560 CSS 像素，可以用 `.size(...)` 调整。若要让一组图沿用
相同的配色和字号，可以给每张图设置同一个主题：

```rust
{{#include ../../../../crates/lichtung-plot/examples/support/gallery.rs:gallery-theme}}
```

首次运行时先下载项目依赖，再从仓库根运行完整源码：

```sh
cargo fetch --locked
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
```

示例无须参数，默认把产物写入当前工作目录。追加 `-- <directory>` 可重定向输出；
该可选目录不存在时会自动创建，相对路径以当前工作目录为基准。本例写出
`quick_start.svg` 并打印图片尺寸。

默认 SVG 将文字保存为轮廓。`.svg(...)` 返回的 `Output` 记录了这张图的布局，
还可以用它导出 PDF、不同分辨率的 PNG 或局部图。输入类型见[数据与表格](#data)，
导出选项见[输出](#output)。

[完整源码](examples/lichtung-plot/01_quick_start.rs) ·
[共享输出辅助代码](examples/lichtung-plot/support/output.rs) ·
[图库主题](examples/lichtung-plot/support/gallery.rs) ·
[合成输入](examples/lichtung-plot/support/synthetic.rs) ·
[原尺寸 SVG](gallery/first-plot/quick_start.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)
