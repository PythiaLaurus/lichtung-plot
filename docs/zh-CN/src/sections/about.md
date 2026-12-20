<a id="about"></a>
## 关于本指南

[English](../en/index.html#about)

用 Rust 或 Python 将观测值、估计值和区间绘成图，制作多页报告或动画。
请根据研究问题自行选择分析方法，并提供统计检验的结果。
使用本地数据和已安装的字体即可离线绘图。

可以从[首张图](#first-plot)开始，也可以在[图库](#gallery)中选一幅图，
查看它的绘制过程。示例使用合成数据。换成自己的读数后，请核对单位、区间含义
和标签，再将图用于报告。

每幅图旁都附有完整示例的链接。部分 Rust 片段会用到 `examples/support/` 下的
辅助代码，运行命令和输出位置见[运行完整示例](#build-docs)。
参数与返回值见 [Rust API](https://docs.rs/lichtung-plot) 和
[Python 参考](https://github.com/PythiaLaurus/lichtung-plot/blob/main/bindings/python/REFERENCE.md)。
Python 包还提供类型提示。
