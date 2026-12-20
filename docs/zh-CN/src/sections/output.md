<a id="output"></a>
## 输出、字体与错误

[English](../en/index.html#output)

一次渲染冻结一个场景，随后可发布为 SVG、PNG、PDF、EPS、PGF、PiCTeX、PSD、
ZIP 图包、像素缓冲或动画，也可换尺寸和区域发布。复用同一 `Output` 不会重复统计、
字体发现、回调或布局。

### 发布冻结场景

`.svg` 使用本次操作持有的已安装字体字节，把所有文字转为轮廓并检查不再有 text
元素。接收者不需要字体，但可见字形路径不是可选择、可搜索的文本，且依赖生成环境
字体。`.svg_preserve_text` 发布包含可选择、可搜索、可编辑文字及有序回退声明的
规范 SVG，不嵌入字体数据，查看者需要合适字体。两种形式来自同一个冻结 `Output`。

Plot 与 Canvas 导出借用配置，成功或失败后仍可继续编辑和使用。`preflight()` 只
预检不发布，`render()` 冻结成 `Output` 而不写文件。重复直接调用导出会执行两次
新渲染；只有显式复用 `Output` 才重放冻结结果。`Output` 可克隆，各句柄共享同一个
不可变场景；发布方法借用句柄并返回共享句柄以便链式调用，转换或 I/O 失败不会消费
原句柄。之后修改配置或回调外部状态都不会改变已冻结场景。

PNG 栅格化轮廓场景。`.png` 默认使用 300 DPI、平衡压缩并写入物理密度元数据；
`.png_preview` 使用规范 CSS 像素尺寸、平衡压缩，不写密度元数据。
`.png_with_options` 在每次调用独立选择精确 `PngSizing` 与
`PngCompression`。无论栅格尺寸如何，`Output::width`／`height` 始终报告规范
CSS 尺寸。

Python 用 `svg(path, preserve_text=True)` 保留可选择文字，并通过
`png(path, dpi=300)`、`png(path, width=960)`、`png(path, height=480)` 或
`png(path, scale=1)` 选择互斥的栅格尺寸策略；可选 `compression` 指定压缩
预设，默认仍为 300 DPI。同一冻结 `Output` 可独立选择格式和目的地：

```python
import io
from lichtung_plot import Canvas, line

trend = line(x=[1, 2, 3], y=[8, 11, 14])
out = Canvas.grid(1, 1).panel(0, 0, trend, name="survey").render()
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

Rust 使用 `output::Format::png().sizing(PngSizing::Width(960))`，交给
`encode`、`write_to(&mut writer, format)` 或 `save_with(path, format)`。
明确 `PngOptions` 会转换为同一个 `Format` 并保留全部选项。扁平底图
`Composite` 的 PNG 省略尺寸时为 1×；取得其 `Output` 后恢复普通 300 DPI 缺省。
各接收者的像素读取默认均为 1×。

`PixelBuffer` 保留实际行跨度、行序、像素格式及可选请求密度，其视图可在原图之后
继续存在。需要时可选择预乘通道或不透明 RGB8；RGB8 有残余透明时须提供不透明
matte。已有带行跨度缓冲时，Rust 用
`PixelTarget::rgba8(&mut dst, width, height, stride)?`；Python 接受可写的带形状
字节缓冲，或给一维缓冲的宽高及可选有符号 stride。只修改活动像素字节。二进制流
失败可能留下已确认的前缀，像素写入开始后的失败可能使活动区域结果未定。保留
`Output`，即可换目标重试同一冻结画面。

### 报告、图版与独立图片

读者需要在多页之间跳转时导出 PDF。Python 中书签指向从零开始的页序号；同一张图
可多次出现，这里的书签跳到第二次出现的春季图：

```python
from lichtung_plot import line
from lichtung_plot.output import Pages

a = line(x=[1, 2, 3], y=[8, 11, 14]).title("Spring").render()
b = line(x=[1, 2, 3], y=[15, 12, 9]).title("Autumn").render()
book = Pages([a, b, a]).bookmark(2, "Spring revisited")
book.pdf("seasons.pdf", text="embedded")
```

PDF 默认把文字转为轮廓，两种文字模式都能使用书签。需要搜索和复制标签时像上例
嵌入字体。若字体禁止嵌入，或字形序列无法还原为 Unicode，导出会报错并指出页和
文字。单独导出轮廓版春季图可用 `a.pdf("spring.pdf")`。

嵌字 PDF 保留连字对应原文；即使一个大括号由多个字形拼成，复制也只出现一次。
字体字重可变时，导出按图中实际使用的字重分别生成静态字体子集，适用于可变
TrueType 和 CFF2 字体。发布多语言报告前，建议在读者使用的阅读器中搜索带正负号的
数值，再复制所在标签；不同阅读器对阿拉伯文与拉丁字母混排的选区处理可能不同。

印刷时 `a.eps("spring.eps")` 导出单图，PostScript 保留每页各自尺寸。PS 和独立
图片都不接受书签；为保留 PDF 导航，可另建一组图。Python 的
`book.clear_bookmarks()` 会清除原集合中的全部书签：

```python
plates = Pages([a, b, a])
plates.ps("sheets.ps")
plates.archive("plates.zip", format="png", scale=1)
svg_zip = plates.encode("zip", image="svg", preserve_text=True)
```

两个 ZIP 各含三张图。按 `manifest.json` 中 `items` 的顺序读取文件名即可。
文件辅助方法用 `format=`，ZIP 编码用 `image=`，两者默认导出 PNG。

### 在阿拉伯语标签中让数值和单位保持整体

从右向左的文字中，负号或度号可能出现在数字另一侧；按从左到右看，`°C` 甚至会
显示为 `C°`。这是导出 PDF 之前的 Unicode 双向排版结果。要让整个测量值从左向右
显示，用 LRI（U+2066）和 PDI（U+2069）一起包住符号、数值和单位；只包住 `°C`
会把负号留在外面。

安装 DejaVu Sans 后可运行下面 Rust 示例。程序打印每个实际使用字体文件的 SHA-256
和字体索引；结果不同时可据此核对本机字体：

```rust
use lichtung_plot::{
    coordinates::Transform2D,
    output::{Format, PdfText},
    text::{FontFamily, FontStack},
    Element, Plot, Result, Theme,
};

fn main() -> Result<()> {
    let theme = Theme::publication()
        .customize()
        .font_stack(FontStack::new([FontFamily::named("DejaVu Sans")?])?)?
        .build()?;
    for (file, label) in [
        ("angle.pdf", "الزاوية \u{2066}−45°\u{2069}"),
        ("temperature.pdf", "درجة الحرارة \u{2066}−12.5 °C\u{2069}"),
    ] {
        let out = Plot::drawing()
            .size(640, 320)
            .theme(theme.clone())
            .add(Element::text(label).at((320., 160.), Transform2D::figure_px())?)?
            .render()?;
        for face in out.publication_page()?.fonts() {
            println!("{file}: {:02x?} #{}", face.file_digest(), face.face_index());
        }
        out.save_with(file, Format::pdf().text(PdfText::Embedded))?;
    }
    Ok(())
}
```

使用 DejaVu Sans 2.37 时，两个测量值从左到右分别显示为 `−45°` 和
`−12.5 °C`。隔离符属于源字符串。嵌入字体的 PDF 保留逻辑拼写，包括
`dB re 20 µPa` 与 `dB re 1 µPa` 中的微符号（U+00B5）。阅读器仍可能丢弃
隔离符、重排单词或连字中的字符，或另加换行。例如 PDFium 126 复制示例温度时，在
阿拉伯语标签后给出 `C° −12.5`；MuPDF 1.28.2 可搜到 `−12.5 °C`。请在目标
阅读器中同时核对显示、复制和搜索结果。

请按阅读顺序输入阿拉伯语。例如即使 PDFium 126 把 `سلام` 复制成 `سالم`，
也应保留原文；MuPDF 1.28.2 能读出正确拼写。对于
`ضغط الصوت −12.5 dB re 20 µPa`，两个阅读器都能搜到完整参考声压，但 MuPDF
会把负号和数字分行。需要搜索带符号数值时，请同时试搜完整数值和单位。

### 按接收方用途选择格式

网页用 `a.svgz("spring.svgz", compression_level=6)` 将 SVG 压缩成 gzip，
级别 0–9。服务器应发送 `image/svg+xml` 和 `Content-Encoding: gzip`。交给
设计师时，`a.save_with("spring.psd", "psd", layers="native")` 把支持的图层
保存为像素层；默认合并成一层。省略 `dpi` 保留原尺寸，指定 `dpi=300` 还会
按该密度重新采样。

LaTeX 中加载 `pgf` 和 `graphicx`，用
`a.pgf("spring", graphics="vector_only")` 导出后写 `\input{spring.pgf}`；
轮廓保留字形。需要外部图片时，用
`a.pgf_bundle("paper.zip", text="document", raster_dpi=192)` 导出含资源的单张
图；解压整个 ZIP 到论文旁，再写 `\input{figure.pgf}`。论文字体会改变保存位置
上的标签宽度。混合模式默认以 300 DPI 采样局部栅格内容；纯矢量模式须省略
`raster_dpi`。

PiCTeX 稿件加载 `pictexwd`。另备一张白纸黑墨、标签只用可打印 ASCII 的图
`plate`，用 `plate.save_with("plate.tex", "pictex")` 导出后写
`\input{plate.tex}`。彩色或用白色覆盖已有内容时，还需加载 `xcolor` 并传
`mode="color_package"`。`Pages` 依次排放图片，不插入分页。

### 比较不同时期的观测值

沿河五个站点的水温从一月到二月都升高了 3 °C。每月单独确定纵轴范围可能掩盖这个
变化。把两张图直接交给 `Frames` 一起渲染；默认各帧共享坐标轴范围并采用固定布局，
切换时绘图区保持对齐：

```python
from lichtung_plot import line
from lichtung_plot.animation import Frames

sites = [1, 2, 3, 4, 5]
jan = line(x=sites, y=[2, 4, 3, 6, 4]).title("January").size(480, 320)
feb = line(x=sites, y=[5, 7, 6, 9, 7]).title("February").size(480, 320)
frames = Frames([(jan, 0.2), (feb, 0.35)])

frames.apng("river.apng", loop_count=3)
frames.html("river.html", playback="frames", loop_count=0)
frames.archive("river.zip", format="png", scale=1)
```

每一对参数给出图和停留秒数。动画在 0.2 秒后直接从一月切到二月，二月停留 0.35 秒，
一遍共 0.55 秒。动图选 APNG；需要暂停和拖动进度条时选带播放器的独立 HTML。两者
默认播放一遍；上例 APNG 播放三遍，HTML 打开时暂停，开始后无限循环
（`loop_count=0`）。需要 MP4 时用
`frames.mp4("river.mp4", codec="h264", fps=20)`，播放次数由播放器设置。

精确 1/30 秒停留或分数帧率请用整数构造 `Fraction`。Python 浮点数 `1 / 30`
舍入为 33,333,333 纳秒，APNG 无法精确保存：

```python
from fractions import Fraction

short = Frames([(jan, Fraction(1, 30)), (feb, Fraction(1, 30))])
assert short.frame(0).duration_fraction == Fraction(1, 30)
short.apng("short.apng")
short.mp4("short.mp4", fps=Fraction(30000, 1001))
```

这些帧的时长不是整数纳秒，读取 `duration_ns` 会抛出 `DataError`。配方写
`duration = "1/30s"`，视频重采样时加 `fps = "30000/1001"`。MP4、MOV 和 AVIF
可精确记录这些时间间隔；WebM 和 MKV 默认要求整数毫秒，指定 `fps` 后每个采样
边界舍入到最近毫秒。GIF 要求整厘秒，WebP 要求整毫秒。

若同事需要逐张图片，ZIP 每帧对应一张 PNG。按 `manifest.json` 中 `items` 的
顺序读取文件名和每帧 `duration_seconds`，本例分别为 `"1/5"` 与 `"7/20"` 秒。

### 出版区域与背景

沿用本节开头带 `survey` 面板的 Python 示例中的 `out`。可以按矩形、实际绘图区
或紧贴内容边界导出：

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

数字 `pad` 以 CSS 像素计；逐边设置用 `Insets` 中的 `Length.px`，因为普通
主题简写以字体 em 为单位。`pad="layout"` 复用同次根实际解析的内距。Rust 在
`Format` 或 `PixelOptions` 上附 `ExportRegion::rect(rect)` 或
`ExportRegion::tight().pad(insets)`。

紧边求界不让结构纸面撑边，使用实际冻结图元、笔画支撑、字形轮廓、裁剪与图片 alpha。
可用 `ExportRegion.tight().include(ref)`、`.exclude(batch.reference)` 或
`.within(rect)` 保留实际分配矩形、排除已闭合批次对边界的贡献或限定搜索范围。
无法确定的效果可改用明确矩形，或用
`ExportRegion.tight().pixel_coverage(scale=2)` 按该分辨率的实际像素 alpha
求界。留白不会重新露出已裁剪内容。`transparent=True` 移除原生结构纸面（包括
固定原生面板内）；`matte=Color(...)` 给最终画面提供不透明底色。这些选择都不改
原定稿，指定矩形可越出原视口。

WebP 和 TIFF 默认保留透明度。用
`transparent=True, matte=Color(255, 250, 230)` 可把纸面换成米黄色；动画 WebP
每帧和多页 TIFF 每页使用同一底色。需要精确保留 WebP 颜色时用 `lossless=True`。

JPEG 2000（`.jp2`）默认使用源尺寸。用 `out.encode("jp2", dpi=300)` 或
`Format::jp2().sizing(PngSizing::Dpi(300.))` 可把一英寸见方发布为 300 × 300
像素，记录采样和显示分辨率。JP2 字段无法还原请求密度时报错；只需像素尺寸时选择
宽度、高度或缩放比例。

### 尺寸与目的地

Plot、Canvas 和独立分面根默认按内容定尺寸。`width(600)` 设置精确外部 CSS 宽度
并推导高度；`height(800)` 保留自然宽度，要求内容恰好放入 800 CSS 像素高度；
`max_width(600)` 限制完整自然宽度而不拉伸较小图；`size(600, 400)` 请求精确
尺寸对。每次调用替换完整旧请求，因此 `size(...).max_width(...)` 会清除显式高度。
零尺寸在预检时拒绝，尺寸约束不会启用未请求的缩小或省略。嵌入图尺寸属于 Canvas。

渲染前用 `get_size()` 读取请求。例如调用 `height(800)` 后，Rust 返回
`Some(layout::SizeRequest::Height(800.0))`，Python 返回
`{"height": 800.0}`。用 `clear_size()` 恢复自然尺寸并返回 `None`。配方
重绑数据时保留尺寸请求。

纸幅单位独立于科学坐标轴单位。绝对出版尺寸在 Rust 用
`size_with_unit(210., 297., SizeUnit::Millimeter)?`（导入
`layout::SizeUnit`），Python 用 `size(210, 297, unit="mm")`。支持英寸、
厘米、毫米及 CSS/PDF point；通过 `Output::physical_size()` 或 Python
`output.physical_size` 读取原请求。逻辑尺寸为 binary64 CSS 像素，A4 保留
非整数视口，300 DPI 导出 2480 × 3508 像素。

SVG 调用追加 `.svg`，PNG 调用追加 `.png`；只有最终原生文件名已以完整后缀结尾
（ASCII 大小写不敏感）时才不追加。已有文字不被替换：`plot.v1` 变成
`plot.v1.svg`，传给 svg 的 `plot.png` 变成 `plot.png.svg`，`.plot` 变成
`.plot.svg`。后缀补全不要求 UTF-8，发生在转换之后。父目录必须已存在；目录目的地
（包括指向目录的符号链接）失败。示例命令行辅助程序默认使用当前工作目录，并会为
方便创建显式请求的可选目录。

每个文件先在相邻暂存路径完成，再原子发布。预检或转换失败保留已有目的文件并清理
暂存残留。链式调用不是所有文件的统一事务，各次发布彼此独立。

### 字体与失败

每个使用中的文字角色有独立的类型化字体栈。默认顺序为 Noto Sans、Noto Sans CJK SC、
DejaVu Sans、Liberation Sans、Arial、sans-serif。缺少可见字形或匹配候选集为空会
报错，不能据此替换成无关字体。请在渲染前安装所需字体；被替换且未使用的旧角色不会
要求旧字体。

构造函数验证与数据无关的不变量；准备阶段尽可能在字体工作前检查科学对齐、域和
适用性。实际几何与文字适配使用选定字体和约束。算术、分配、I/O、字体及适配错误
向外传播，没有另一个渲染器或减少内容的重试。确定性要求相同来源、配置、依赖版本
和字体环境，不保证跨版本、操作系统或字体安装的字节一致性。

可下载[文字排版示例](#text-layout)的两份 SVG，在浏览器中比较轮廓文字与可选择文字。
