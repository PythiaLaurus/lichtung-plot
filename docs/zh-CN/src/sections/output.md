<a id="output"></a>
## 输出、字体与错误

[English](../en/index.html#output)

### 一次渲染，多次发布

`.svg` 使用本次操作持有的已安装字体字节，将所有文字转为轮廓并检查不再有 text 元素。
接收者不需要字体，但可见字形路径不是可选择、可搜索的文本，且依赖生成环境字体。
`.svg_preserve_text` 发布包含可选择、可搜索、可编辑文字及有序回退声明的规范 SVG，
不嵌入字体数据，查看者需要合适字体。两种形式来自同一个冻结 Output；再次发布不会
重复统计、字体发现、回调或布局。

Plot／Canvas 导出借用配置，成功或失败后仍可继续编辑和使用。`preflight()` 预检而不发布，
`render()` 冻结成 Output 而不写文件。重复直接调用导出会进行两次新
渲染，只有显式复用 Output 才重放冻结结果。Output 可以克隆，各句柄共享同一个不可变
场景；发布方法借用句柄并返回共享句柄以便链式调用，转换或 I/O 失败不消费原句柄。
之后修改配置或回调外部状态都不会改变已经冻结的场景。

PNG 将轮廓场景栅格化。`.png` 默认使用 300 DPI／平衡压缩，并写入物理密度元数据；
`.png_preview` 使用规范 CSS 像素尺寸、平衡压缩，不写密度元数据。
`.png_with_options` 在每次调用独立选择精确的 PngSizing／PngCompression。
无论栅格尺寸如何，Output::width／height 始终报告规范 CSS 尺寸。

Python 使用 `svg(path, preserve_text=True)` 保留可选择文字，并通过
`png(path, dpi=300)`、`png(path, width=960)`、`png(path, height=480)` 或
`png(path, scale=1)` 选择互斥的栅格尺寸策略；可选 `compression` 指定压缩预设。
缺省仍为 300 DPI。

同一个冻结 Output 可独立选择格式和目的地：

```python
import io
attachment = out.encode("png", width=960)
stream = io.BytesIO()
out.write_to(stream, "png", width=960)
out.save_with("plot", "png", width=960)
assert attachment == stream.getvalue()

px = out.pixels()                   # 源尺寸、直通 RGBA8
view = px.view                      # 只读 memoryview，形状 (h,w,4)
dst = bytearray(view.nbytes)
out.pixels_into(dst, width=px.width, height=px.height)
```

Rust 使用 `output::Format::png().sizing(PngSizing::Width(960))`，
交给 `encode`、`write_to(&mut writer, format)` 或
`save_with(path, format)`。明确的 `PngOptions` 转为同一个 Format，
保留其全部选项。扁平底图 Composite 的 PNG 省略尺寸时为 1×；
取得其 Output 后恢复普通300 DPI 缺省。各接收者的像素读取默认均为1×。

PixelBuffer 保留实际行跨度、行向、像素格式及可选请求密度，视图可独立于原图存在。
可选择预乘通道或不透明 RGB8；RGB8 有残余透明时须给不透明 matte。
Rust 用 `PixelTarget::rgba8(&mut dst, width, height, stride)?`
填写已有行跨度的缓冲；Python 接可写、有形状的字节缓冲，或给一维缓冲的宽高及
可选有符号 stride。只修改活动像素字节。流失败可能留下已确认的前缀，
像素写入开始后的失败可能使活动区域结果未定。保留 Output，即可换目标重试同次画面。

### 出版区域与背景

各出版终端都可选当前输出的矩形、真实版面引用，或实际紧边：

```python
from lichtung_plot.layout import Rect, RectRef, Insets, Length
from lichtung_plot.output import ExportRegion

out.png("detail", region=Rect(10, 20, 40, 20), scale=2)
out.svg("data-area", region=RectRef.plot_area("survey"))  # Canvas 具名面板
out.png("paper", region="tight", pad=Insets(
    left=Length.px(2), right=Length.px(3),
    top=Length.px(1), bottom=Length.px(4),
))
px = out.pixels(region="tight", pad=0, transparent=True)
```

数字 `pad` 以 CSS 像素计；四边 `Insets` 使用 `Length.px`，普通主题中的
数字简写仍以字体 em 为单位。`pad="layout"` 使用同次原生根已实际解析的内距。
Rust 在 `Format` 或 `PixelOptions` 上附 `ExportRegion::rect(rect)` 或
`ExportRegion::tight().pad(insets)`。

紧边计算不让结构纸面撑边，使用已冻结的数据标记、笔画、字形轮廓、裁剪及图片
alpha。可用 `ExportRegion.tight().include(ref)` 保留实际分配框，
`.exclude(batch.reference)` 排除某个闭合绘制批次对边界的贡献，
`.within(rect)` 限定求边范围。无法可靠确定的效果可改用明确矩形，或显式选择
`ExportRegion.tight().pixel_coverage(scale=2)`，后者使用该分辨率的实际像素
alpha 边界。留白不会重新露出已裁内容。`transparent=True` 移除真正的原生结构
纸面，包括固定原生面板内的纸面；`matte=Color(...)` 给最终画面提供不透明底色。
这些选择均不改原定稿，指定矩形也可以越出原视口。
### 尺寸与目的地

Plot／Canvas 默认按内容推导尺寸。`width(600)` 指定完整外部 CSS 宽度并推导高度；
`max_width(600)` 限制完整自然宽度，不拉伸较小图形。`size(600,400)` 请求精确尺寸对。
每次都替换完整的旧请求，因此 size(...).max_width(...) 会清除显式高度。
零尺寸在预检时拒绝，尺寸约束不启用未请求的文本缩小或省略。嵌入图的尺寸属于 Canvas。

绝对出版画幅可在 Rust 使用
`size_with_unit(210., 297., SizeUnit::Millimeter)?`（导入 `layout::SizeUnit`），
Python 使用 `size(210, 297, unit="mm")`。支持英寸、厘米、毫米及 CSS/PDF point；
通过 `Output::physical_size()` 或 Python `output.physical_size` 读取原请求。
逻辑尺寸为 binary64 CSS 像素，A4 保留非整数视口，300 DPI 输出 2480 × 3508 像素。

SVG 调用追加 `.svg`，PNG 调用追加 `.png`；只有原生最终文件名已经以完整后缀结尾
（ASCII 大小写不敏感）时才不追加。已有文字不被替换：`plot.v1` 变为 `plot.v1.svg`，
传给 svg 的 `plot.png` 变为 `plot.png.svg`，`.plot` 变为 `.plot.svg`。
后缀补全不要求 UTF-8，发生在转换完成之后。父目录必须已存在；目录目的地，包括指向
目录的符号链接，都会失败。示例命令行程序默认使用当前工作目录；若另行指定可选输出目录，
辅助代码会为方便使用而创建该目录。

每个文件都先在相邻暂存路径完成，再原子发布。预检／转换失败会保留已有目的文件，
并清理暂存残留。链式调用不是多个文件的统一事务，各次发布彼此独立。

### 字体策略与失败

每个使用中的文本角色有独立的类型化字体栈。默认顺序为 Noto Sans、Noto Sans CJK SC、
DejaVu Sans、Liberation Sans、Arial、sans-serif。缺少可见字形或匹配候选集为空会报错，
不能据此选择无关字体。工具不会下载或捆绑字体；被替换且未使用的旧角色不会要求旧字体。

构造函数验证与数据无关的不变量；准备阶段尽可能在字体工作前检查科学对齐、域及
适用性。实际几何与文本适配使用选定字体和约束。算术、分配、I/O、字体及适配错误
向外传播，不会转到另一个绘图器或减少内容重试。确定性依赖相同来源、配置、依赖版本
和字体环境，不保证跨版本、操作系统或字体安装的字节一致性。

PDF 及报告生成仍由应用负责。[图库](#gallery)会在适用时链接同一示例的轮廓和保留
文字输出，不维护完整图形的黄金哈希或自动面板坐标。
