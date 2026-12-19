<a id="about"></a>
## 关于本指南

[English](../en/index.html#about)

`lichtung-plot` 是面向自有、不可变展示数据的独立科学绘图器，负责展示统计、
验证、文本、布局，以及图像、多页文档和动画的导出。应用负责科学分析和推断决策。
绘图器不访问网络、不配置字体资源，不包含应用运行时。

从[安装与首张图](#installation)开始，然后了解[原生数据](#data)、
[图族选择](#families)、[Python](#python)、[数值呈现](#axes)、[外观](#themes)、[文本](#text)、
[组合](#composition)及[输出](#output)。[图库](#gallery)中的图片直接链接到本页的代码
讲解，不再经过独立案例页面。

中文与英文是地位相同、范围等价的两套指南，没有原版、翻译待办版或回退版之分。
两者共享主题锚点和示例引用；文字审阅关注语义一致，而不是逐句对应。

指南解释使用方法；[Rust 接口文档](https://docs.rs/lichtung-plot)提供精确公开签名，
工作区中的[规范](https://github.com/PythiaLaurus/lichtung-plot/tree/main/specs)
定义架构及契约。Python 用法另指向持续维护的绑定 README 和随包类型声明，
不在本指南另造一份 API 规范。图库中的代码摘录直接来自所属包的可执行示例，不是另一套绘图实现；
请运行链接所指的完整示例，不要将上下文中的摘录当作文档中的独立测试程序。

要运行图库里的 Rust 示例，请在仓库根目录执行图下方的 `cargo run` 命令。
“完整源码”链接打开示例主文件；若其中引用了 `support/` 下的模块，单独下载
这个文件还不够。Python 示例的运行方式见[四种输入方式](#python-inputs)上方的说明。
