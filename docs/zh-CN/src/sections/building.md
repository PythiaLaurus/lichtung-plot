<a id="build-docs"></a>
## 运行完整示例

[English](../en/index.html#build-docs)

每篇讲解都链接完整源码，并给出运行命令。示例不会下载数据或字体。

### Rust 示例

在仓库根目录运行 Rust 示例。首次使用时缓存锁定版本的依赖：

```sh
cargo fetch --locked
cargo run --locked --offline -p lichtung-plot --example 01_quick_start
```

请选择示例所属的包：核心图库使用 `lichtung-plot`，`strided_heatmap` 使用
`lichtung-plot-ndarray`，`grouped_observations` 使用 `lichtung-plot-polars`。
所有示例都无需参数，默认将输出文件写入当前工作目录。追加 `-- <directory>`
可写入其他目录；目录不存在时会创建，相对路径以当前工作目录为基准。

### Python 示例

Python 示例需要已安装与当前版本匹配的 `lichtung-plot` 包。四条输入路线示例还需要
NumPy、pandas 及[安装](#installation)一节列出的 Polars 包；其他示例只需要标准库
和本包。请选择安装了该包的环境中的解释器，并从仓库根目录运行：

```sh
export LICHTUNG_PYTHON=/absolute/path/to/environment/bin/python
"$LICHTUNG_PYTHON" -I -B bindings/python/examples/scientific_composition.py
```

运行 `four_inputs.py` 时，把脚本路径换成
`bindings/python/examples/four_inputs.py`。不传参数时，示例会把 SVG、可选择文字
SVG 和 PNG 预览写入当前工作目录；可传入一个可选目录参数重定向输出，目录不存在时
会创建。

Rust 与 Python 示例都使用已安装的系统字体。渲染前请安装能覆盖文字所需字形的字体；
绘图器不会下载字体。可用 `lichtung-plot fonts list` 查看命令可见的字体。构建 HTML
指南站点的开发说明位于仓库的 `docs/README.md`。
