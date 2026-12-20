<a id="about"></a>
## 关于本指南

[English](../en/index.html#about)

`lichtung-plot` 是面向 Rust 与 Python 的独立科学绘图器，负责展示数据快照、验证、
展示统计、文本布局，以及图像、多页文档和动画的发布。科学分析与推断由应用完成；
调用者提供推断结果、估计和区间。绘图器不访问网络，不下载字体或数据，也不代为选择
假设检验。

本页把图库与指南放在一起。[图库](#gallery)中的每张图都直接链接到本页对应讲解。
在首张图和数据基础之后，各节依次介绍[图族选择](#families)、[ndarray](#ndarray)与
[Polars](#polars)适配器、[Python 接口](#python)、测量与[坐标轴](#axes)、
[主题](#themes)、[文本与注释](#text)、[分面与 Canvas](#composition)以及
[输出文件](#output)。可用顶部目录直接跳转。

讲解使用合成数据或明确给定的示意值；每张图都会说明这一边界以及需要替换的输入。
代码摘录来自链接所指的可执行示例。请运行完整源码，而不是只复制摘录：Rust 示例可能
导入 `examples/support/` 下的辅助模块，Python 示例使用已安装的包。
[最后一节](#build-docs)列出运行完整示例所需的依赖、命令和输出位置。

精确的公开签名见 [Rust API 文档](https://docs.rs/lichtung-plot)，Python 侧见
[Python 参考](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md)
与随包类型提示。本指南侧重实际任务、完整示例和会影响结果的用法限制。
