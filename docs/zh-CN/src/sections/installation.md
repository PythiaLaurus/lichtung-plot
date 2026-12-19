<a id="installation"></a>
## 安装与首张图

[English](../en/index.html#installation)

本指南介绍 0.7.0 开发版的 Rust 和 Python API。Rust 使用 1.96.0。
绘图核心、[ndarray 适配器](#ndarray)、[Polars 适配器](#polars)
与 `lichtung-plot-cli` 命令分别打包。安装正式版可用
`cargo add lichtung-plot@0.6.0`
或 `python -m pip install lichtung-plot==0.6.0`。
使用本地源码时，相邻 Rust 项目可直接引用成员路径：

```toml
[dependencies]
lichtung-plot = { path = "../lichtung-plot/crates/lichtung-plot" }
```

Python 使用普通 CPython 3.10 或更新版本，并安装与操作系统、架构匹配的已构建 wheel。
扩展采用 `abi3-py310`，这不代表支持 PyPy 或自由线程 Python。例如，将下面的路径替换为
自己构建或取得的兼容 wheel：

```sh
python -m pip install --no-index --no-deps /absolute/path/to/lichtung_plot-0.7.0-cp310-abi3-linux_x86_64.whl
```

上面的文件名仅示意本地 Linux 构建，不代表便携 manylinux 发行物或平台支持承诺。
兼容 wheel 无需编译。若 pip 找不到匹配的 wheel，可能会尝试从源码构建。
Rust 包和 Python 源码包都需要 Rust 1.96 或更新版本、C11 和 C++17 编译器、
CMake 3.24+、Make 或 Ninja 等构建工具及 Perl 5。视频编码无需另装 FFmpeg。

原生 Python list／tuple 无需数据提供库；
使用 NumPy、pandas 或 eager Polars 时，再在同一环境中单独安装相应的可选依赖。
当前 Polars 桥要求 `polars==1.41.2` 和 `polars-runtime-32==1.41.2`，不要求 PyArrow。
第一张图的示例见 `bindings/python/README.md`。选取数据列和处理缺失值的方法见
`bindings/python/REFERENCE.md`。

pip 安装已包含 `lichtung-plot` 命令。只需命令时，用
`uv tool install lichtung-plot==0.6.0` 隔离安装；需要在项目中导入包时，用
`uv add lichtung-plot==0.6.0` 添加依赖，再用 `uv run lichtung-plot --help` 查看帮助。
Rust 包通过 `cargo install lichtung-plot-cli --version 0.6.0 --locked` 安装同一命令。
本地开发仓库使用 `cargo install --locked --path crates/lichtung-plot-cli`。
[发行页](https://github.com/PythiaLaurus/lichtung-plot/releases)列出实际匹配的包、
独立可执行程序、平台验收结果及制品校验值。
共用配方及成品合成命令见[组版](#composition)。

绘图器无需初始化。生成图形前，请自行安装合适的系统字体；库不会下载字体。
默认有序字体栈为 Noto Sans、Noto Sans CJK SC、DejaVu Sans、Liberation Sans、Arial、
sans-serif。选定字体栈必须真正覆盖可见文字，详见[输出与字体](#output)。

<a id="first-plot"></a>
### 代码讲解：从数值到首张图

![不同底物浓度下的合成酶反应数据](gallery/first-plot/quick_start.svg)

先准备逐行对齐的底物浓度、反应速率和酶身份。两种响应使用明确的示意饱和方程与固定
的正乘性扰动，不是实验测量，也不是拟合得到的动力学。完整示例在内存里生成这些数值，
不下载数据集：

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-values}}
```

将两个数值系列包装成具名 `NumericValues`，传入 `Plot::scatter`；`hue` 单独保留酶身份，
不改变坐标。共用图库主题只改变外观，不改变科学数据。`base_path` 是当前工作目录下
的 `quick_start`；`.svg` 补上 SVG 后缀，返回冻结的 Output，而不是一个可变后端：

```rust
{{#include ../../../../crates/lichtung-plot/examples/01_quick_start.rs:scatter-publication}}
```

示例明确请求 840 × 560 CSS 像素，让完整标签在图库中仍然可读。这是示例自己的发布
选择，不是渲染器默认值。共用主题同样通过普通公开 API 配置：

```rust
{{#include ../../../../crates/lichtung-plot/examples/support/gallery.rs:gallery-theme}}
```

可以无参数运行精确的示例源码，无需自己拼接摘录。首次使用时在工作区根目录运行 `cargo fetch --locked`
缓存离线命令所需的依赖，然后运行：

```sh
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
```

每个示例都可以无参数直接运行。此示例默认向当前工作目录写入 `quick_start.svg`，
并报告冻结后的图形尺寸。有需要时可追加 `-- <directory>` 重定向输出；该可选目录会在
不存在时创建，相对路径以当前工作目录为基准。图库构建会自动安排隔离目录，
不要求用户手动提供。

`.svg` 发布轮廓 SVG。终端渲染返回不透明的 `Output`，后续可发布其他格式而不重新渲染。
[原生数据](#data)解释构造函数所接收的数据。

[完整源码](examples/lichtung-plot/01_quick_start.rs) · [共享输出辅助代码](examples/lichtung-plot/support/output.rs) ·
[图库主题](examples/lichtung-plot/support/gallery.rs) · [合成输入](examples/lichtung-plot/support/synthetic.rs) ·
[原尺寸 SVG](gallery/first-plot/quick_start.svg) ·
[Plot API](https://docs.rs/lichtung-plot/latest/lichtung_plot/struct.Plot.html) · [返回图库](#gallery)
