<a id="output"></a>
## 输出、字体与错误

[English](../en/index.html#output)

渲染一次会冻结一个场景。之后可以把它发布为 SVG、PNG、PDF、EPS、PGF、PiCTeX、
PSD、ZIP 图包、像素缓冲或动画，也可以换用其他尺寸或裁剪局部区域。再次发布
同一个 `Output` 时，不会重新计算统计量、查找字体、执行回调或重新布局。

### 发布冻结场景

`.svg` 会用本次渲染所用的已安装字体文件，把所有文字转成轮廓，并检查结果中不再
包含文本元素。接收方无需安装字体，但可见的字形轮廓无法选择或搜索，外观也取决于
生成时使用的字体。`.svg_preserve_text` 写出保留可选择、可搜索、可编辑文字以及
有序回退字体列表的 SVG，但不嵌入字体数据，因此查看方需要安装合适的字体。两种
形式都可以从同一个冻结的 `Output` 发布。

Plot 和 Canvas 导出时读取当前配置，不会让原对象失效：无论导出成功还是失败，之后
仍可继续编辑和导出。`preflight()` 只校验而不写出文件；`render()` 返回冻结的
`Output`，同样不写文件。连续两次直接调用导出会渲染两次；只有复用同一个
`Output` 才会沿用已冻结的场景。`Output` 可以复制，副本共享同一个不可变场景。
各发布方法返回的结果可以继续链式调用；转换或 I/O 出错时，原来的 `Output` 仍可
使用。之后再修改配置，或改变回调所依赖的外部状态，都不会影响已经冻结的场景。

PNG 会把转成轮廓的场景栅格化。`.png` 默认按 300 DPI、平衡压缩导出，并把物理
像素密度写入文件；`.png_preview` 使用图的 CSS 像素尺寸和平衡压缩，不写入密度
元数据。`.png_with_options` 可以在每次调用时分别指定 `PngSizing` 和
`PngCompression`。无论导出时请求多大的栅格尺寸，`Output::width` 和
`Output::height` 始终给出图的 CSS 尺寸。

在 Python 中，给 `svg` 传 `preserve_text=True` 可保留可选择文字。导出 PNG 时，
`dpi=300`、`width=960`、`height=480` 与 `scale=1` 是互斥的尺寸选项，只能选
一个；`compression` 关键字选择压缩预设，PNG 默认仍为 300 DPI。同一个冻结的
`Output` 可以不重新渲染，直接编码为字节、写入内存流或保存到文件：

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

px = out.pixels()                   # 源尺寸、非预乘 RGBA8
view = px.view                      # 只读 memoryview，形状 (h,w,4)
dst = bytearray(view.nbytes)
out.pixels_into(dst, width=px.width, height=px.height)
```

在 Rust 中，用 `output::Format::png().sizing(PngSizing::Width(960))` 配合
`encode`、`write_to(&mut writer, format)` 或 `save_with(path, format)`。
把显式 `PngOptions` 转换为 `Format` 时会保留全部选项。以扁平位图为基图的
`Composite` 省略 PNG 尺寸时按 1× 导出；取出它的 `Output` 后会恢复普通的
300 DPI 默认值。各个图对象的像素读取默认都按 1× 进行。

`PixelBuffer` 记录实际的像素行跨度、行序、像素格式，以及可选的请求密度；它的
视图在图对象释放后仍可使用。需要时可读取预乘通道或不透明 RGB8；若 RGB8 中仍有
透明像素，必须提供不透明底色（matte）来合成。读写已有行跨度的缓冲时，Rust 使用
`PixelTarget::rgba8(&mut dst, width, height, stride)?`；Python 接受带形状的
可写字节缓冲，也接受一维缓冲加宽度、高度和可选的有符号 stride。只有当前写入范围
内的像素字节会被修改。二进制流写入失败时，流中可能已经留下部分已写入的内容；
像素写入一旦开始，中途失败可能让活动区域处于未定状态。保留 `Output`，就可以换
一个目标重试同一张冻结图片。

### 报告、图版与独立图片

读者需要在多页之间跳转时用 PDF。在 Python 中，书签页码从 0 开始；下例的书签会
跳到第二次出现的 Spring：

```python
from lichtung_plot import line
from lichtung_plot.output import Pages

a = line(x=[1, 2, 3], y=[8, 11, 14]).title("Spring").render()
b = line(x=[1, 2, 3], y=[15, 12, 9]).title("Autumn").render()
book = Pages([a, b, a]).bookmark(2, "Spring revisited")
book.pdf("seasons.pdf", text="embedded")
```

PDF 默认把标签转为轮廓，两种文字模式下书签都可用。需要搜索和复制标签时，按上例
使用 `text="embedded"` 嵌入文字。如果字体不允许嵌入，或某段字形无法还原为
Unicode，导出会失败，并指出页码和文字。字体禁止子集化时，只有允许嵌入的独立
静态 TrueType 字体面可以整体嵌入。单张图需要轮廓文字时，可用 `a.pdf("spring.pdf")`。

嵌入文字的 PDF 会让连字保持为原词的字母组合；即使大号数学定界符由多个字形拼成，
也只在文件中记录一次。可变字体会按图中实际用到的每个字重生成静态子集；可变
TrueType 和 CFF2 字体同样如此。发布多语言报告前，建议在目标阅读器中搜索带正负号
的数值，再复制它周围的标签，因为不同阅读器选取阿拉伯文与拉丁文混排文字的方式
可能不同。

打印时用 `a.eps("spring.eps")` 导出单张轮廓图，PostScript 会保留每张图版的
尺寸。PS 文件和图片归档不能携带书签，因此应把带书签的 PDF 单独保留。若要原地
清除已有 `Pages` 集合中的书签，可调用 `book.clear_bookmarks()`。仍用
前面的 `a`、`b` 两张图，把三页导出为 PostScript 文件和两种图片归档：

```python
plates = Pages([a, b, a])
plates.ps("sheets.ps")
plates.archive("plates.zip", format="png", scale=1)
svg_zip = plates.encode("zip", image="svg", preserve_text=True)
```

两个 ZIP 中各有三张图片。按 `manifest.json` 中 `items` 的顺序读取文件名即可。
写入文件的方法用 `format=`，返回字节的编码方法用 `image=`，两者默认都是 PNG。

### 让阿拉伯语标签中的数值和单位保持完整

从右向左书写时，负号或度数符号可能跑到数字的另一侧；按从左到右阅读时，`°C`
甚至可能显示成 `C°`。这是 Unicode 双向排版造成的，在导出 PDF 之前就已经完成
排序。要让整个测量值从左到右保持一体，请用 LRI（U+2066）和 PDI（U+2069）把
符号、数字和单位一起包住；只包住 `°C` 会把负号留在隔离范围之外。

下面这个 Rust 示例需要已安装 DejaVu Sans。运行后它会打印实际使用的每个字体文件
的 SHA-256 和字体面索引；如果结果不同，可对照本机字体文件检查：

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
`−12.5 °C`，隔离控制符仍保留在源文本中。嵌入文字的 PDF 会保留逻辑拼写，包括
`dB re 20 µPa` 和 `dB re 1 µPa` 中的微符号（U+00B5）。阅读器仍可能丢弃
控制符、重排单词或连字各部分，或插入换行。例如 PDFium 126 复制示例中的温度时，
会在阿拉伯语标签后得到 `C° −12.5`，而 MuPDF 1.28.2 能搜到 `−12.5 °C`。
请在目标阅读器中同时检查显示效果以及复制、搜索的结果。

阿拉伯语单词按正常阅读顺序输入。例如即使 PDFium 126 把 `سلام` 复制成 `سالم`，
也请保留原文；MuPDF 1.28.2 可以读出原词。对于
`ضغط الصوت −12.5 dB re 20 µPa`，两个阅读器都能搜到完整的参考声压，但 MuPDF
会把负号与数字拆开。需要搜索带符号数值时，请同时用完整数值和单位测试搜索。

### 按接收方用途选择格式

网页使用 `a.svgz("spring.svgz", compression_level=6)` 导出 gzip 压缩的 SVG
（压缩级别 0–9），服务器发送时使用 `image/svg+xml` 和
`Content-Encoding: gzip`。交给图层编辑器时，
`a.save_with("spring.psd", "psd", layers="native")` 会把受支持的图层保留为
像素图层；默认会合并为一层。省略 `dpi` 保留原尺寸；指定 `dpi=300` 还会按该
分辨率重新采样。

LaTeX 中加载 `pgf` 和 `graphicx`，用
`a.pgf("spring", graphics="vector_only")` 导出后写入
`\input{spring.pgf}`。转成轮廓的文字能保留字形。图里需要外部图片时，用
`a.pgf_bundle("paper.zip", text="document", raster_dpi=192)` 连同资源一起
导出，把整个 ZIP 解压到论文所在目录，再写 `\input{figure.pgf}`。论文所用
字体会改变保存位置上的标签宽度。混合模式默认按 300 DPI 采样局部栅格内容；使用
`graphics="vector_only"` 时省略 `raster_dpi`。

PiCTeX 稿件中加载 `pictexwd`。若有一张独立的白底黑字图 `plate`，且标签只用
可打印 ASCII 字符，就用 `plate.save_with("plate.tex", "pictex")` 导出，再写
`\input{plate.tex}`。需要彩色或用白色覆盖已有内容时，还要加载 `xcolor` 并传
`mode="color_package"`。`Pages` 会依次排放各张图片，不插入分页。

### 比较不同时期的测量值

沿河五个站点的水温从一月到二月都升高了 3 °C。如果两个月各自决定纵轴范围，这个
变化可能看不出来。渲染前把两张图一起交给 `Frames`；默认它们共享坐标轴范围，并
使用固定布局，使各帧绘图区保持对齐：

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

每一对参数是图和它的显示时长（秒）。动画先显示一月 0.2 秒，随即直接切到二月并
停留 0.35 秒，一遍共 0.55 秒。动图选 APNG；需要暂停和拖动进度条的独立播放器时
选 HTML。两者默认都播放一遍；上例的 APNG 播放三遍，HTML 播放器打开时暂停，开始
后无限循环（`loop_count=0`）。需要 MP4 时用
`frames.mp4("river.mp4", codec="h264", fps=20)`，播放次数由播放器设置。

需要精确的 1/30 秒停留或分数视频帧率时，请用整数构造 `Fraction`。Python
浮点数 `1 / 30` 会舍入为 33,333,333 纳秒，APNG 无法精确保存这个时长。沿用
上面的 `jan` 和 `feb`：

```python
from fractions import Fraction

short = Frames([(jan, Fraction(1, 30)), (feb, Fraction(1, 30))])
assert short.frame(0).duration_fraction == Fraction(1, 30)
short.apng("short.apng")
short.mp4("short.mp4", fps=Fraction(30000, 1001))
```

读取这些帧的 `duration_ns` 会抛出 `DataError`。配方中写
`duration = "1/30s"`，视频重采样时写 `fps = "30000/1001"`。MP4、MOV 和 AVIF
可以保留这些精确时间间隔。WebM 和 MKV 默认要求整数毫秒；指定 `fps` 后，每个
采样边界舍入到最近的毫秒。GIF 要求整厘秒，WebP 要求整毫秒。

ZIP 中每帧对应一张 PNG，适合需要逐张图片的同事。按 `manifest.json` 中
`items` 的顺序读取文件名和 `duration_seconds`，本例分别为 `"1/5"` 和
`"7/20"` 秒。

### 导出局部区域与背景

沿用本节开头第一个 Python 示例中的冻结 `out`，它有一个名为 `survey` 的面板。
可以导出固定矩形、实际绘图区，或紧贴内容边界的裁剪区域：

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

数字 `pad` 以 CSS 像素为单位。需要分别设置四条边时，在 `Insets` 中使用
`Length.px`，因为主题里的简写长度以字号为基准。`pad="layout"` 沿用根图实际
解析出的留白。Rust 中把 `ExportRegion::rect(rect)` 或
`ExportRegion::tight().pad(insets)` 加到 `Format` 或 `PixelOptions` 上。

紧贴内容的区域不把纸面背景计入内容边界，而是使用实际冻结的图形、笔画范围、字形
轮廓、裁剪范围和图片 alpha 通道。`ExportRegion.tight().include(ref)` 把已分配
的矩形也纳入边界搜索，`.exclude(batch.reference)` 忽略已闭合批次的边界贡献，
`.within(rect)` 限定搜索范围。无法确定的效果可以给出明确矩形，或用
`ExportRegion.tight().pixel_coverage(scale=2)` 按该分辨率采样透明度边界。增加
留白不会让已经被裁剪的内容重新出现。`transparent=True` 去掉图的纸面背景（包括
固定嵌入面板内部的纸面），`matte=Color(...)` 用不透明颜色填充最终背景。这些
选择都不会改变原场景，即使指定矩形超出原视口。

WebP 和 TIFF 默认保留透明。要用米黄色背景替换纸面，可传
`transparent=True, matte=Color(255, 250, 230)`；动画 WebP 的每一帧和多页 TIFF
的每一页都会使用这个背景。需要精确保持 WebP 颜色时用 `lossless=True`。

JPEG 2000（`.jp2`）默认使用源尺寸。要把一英寸见方发布为 300 × 300 像素，可用
`out.encode("jp2", dpi=300)`，或在 Rust 中用
`Format::jp2().sizing(PngSizing::Dpi(300.))`。这样会同时记录采样分辨率和显示
分辨率。JP2 不接受无法原样保存和读回的密度；若只需要特定像素尺寸，请改选宽度、
高度或缩放比例。

### 尺寸与输出目标

Plot、Canvas 和独立的 Faceted 默认按内容决定尺寸。`width(600)` 设定精确的
外部 CSS 宽度并推导高度；`height(800)` 保留自然宽度，要求内容恰好放进
800 CSS 像素的高度；`max_width(600)` 限制自然宽度上限，不会拉伸较小的图；
`size(600, 400)` 请求精确的宽高。每次设置都会替换之前的完整请求，因此
`size(...).max_width(...)` 会清除显式高度。尺寸为 0 会在预检时报错；尺寸限制
本身不会缩小或截断文字，除非另行显式要求。嵌入到 Canvas 中的图由 Canvas 决定
尺寸。

渲染前可以用 `get_size()` 读取已设置的尺寸请求。例如调用 `height(800)` 后，
Rust 返回 `Some(layout::SizeRequest::Height(800.0))`，Python 返回
`{"height": 800.0}`。用 `clear_size()` 可恢复按内容定尺寸，此后再读取返回
`None`。配方在重新绑定数据时会保留尺寸请求。

页面单位独立于科学坐标轴单位。要指定绝对尺寸，Rust 用
`size_with_unit(210., 297., SizeUnit::Millimeter)?`（导入
`layout::SizeUnit`），Python 用 `size(210, 297, unit="mm")`。支持英寸、
厘米、毫米以及 CSS/PDF point。通过 `Output::physical_size()` 或 Python 属性
`output.physical_size` 读回原始请求。逻辑尺寸是 binary64 CSS 像素，所以 A4
会保留非整数视口，在 300 DPI 下导出为 2480 × 3508 像素。

SVG 导出在文件名末尾补上 `.svg`，PNG 补上 `.png`，除非最终文件名已经以完整
后缀结尾（按 ASCII 忽略大小写比较）。已有后缀不会被替换：`plot.v1` 变成
`plot.v1.svg`，把 `plot.png` 传给 `svg` 会得到 `plot.png.svg`，`.plot`
变成 `.plot.svg`。后缀处理不要求路径是 UTF-8，并且在格式转换之后进行。父目录
必须已经存在；目标是目录（包括指向目录的符号链接）时会失败。示例的命令行辅助
程序默认写入当前工作目录，也可以传入一个目录参数，由它创建该目录。

每个文件都先写到目标旁边的暂存路径，再原子发布。预检或格式转换失败时，已有目标
文件保持不变，暂存文件会被清理。链式调用不是所有文件共用的事务，每次发布彼此
独立。

### 投稿前检查实际印刷尺寸

`Theme.nature()`、`Theme.science()` 和 `Theme.chi()` 决定配色、字体、边框和图形
等外观，`Theme.publication()` 是中性起点；`.for_reading("paper")` 再为按最终印刷尺寸
阅读设置绝对字号、线宽、点径、刻度长度和随字号变化的间距（`"screen"`、
`"presentation"`、`"poster"` 依次适应其他阅读距离），同时保留原主题的配色、
字体、点形和线型。它不决定画幅，最好在局部尺寸微调之前调用。物理画幅另用
`.size(width, height, unit="mm")` 设置，Rust 中为
`size_with_unit(width, height, SizeUnit::Millimeter)?`。

`PublicationSpec` 只描述最终出版目标，与主题无关。用 `spec.preset`（Rust：`spec.preset()`）读取预设。`PublicationSpec.nature(1)`
和 `nature(2)` 选择 89 mm 与 183 mm 栏宽（其中 Nature 预设还给出 170 mm
的最大高度）；
给 `PublicationSpec.science` 传入 `1`、`2` 或 `3`，分别对应 57、121、184 mm。
`PublicationSpec.chi(1)` 和 `PublicationSpec.chi(2)` 使用 CHI `sigconf` 的
单栏 3.42 in（86.868 mm）和双栏 7 in（177.8 mm）。其他出版社的栏宽可用
`PublicationSpec.custom(105.0)` 按毫米指定。按最终尺寸排版时，把
`spec.width_mm` 传给 `size(..., unit="mm")`。Nature 和 Science 会按各自惯例
检查文字、面板标签、线宽、点径或栅格分辨率；CHI 和自定义宽度不设强制字号阈值。
这些预设与规则只辅助复核，不能
代替刊物当前的作者须知。

`Output.publication_report(spec)` 按目标宽度检查一个冻结的 `Output`，不会
重新排版、重新计算图形或运行回调。报告给出原始和最终尺寸、按比例换算的
`scale`、文字／线宽／点径／栅格分辨率的实测极值、字体嵌入情况和结构化发现
（`warning`、`advisory`、`limitation`）。如果图形原宽与目标宽度不同，报告会把
冻结页面整体缩放，而不会重新安排内容。直接按目标宽度排版可以避免文字和图形一起
被压小：用 `Theme.nature().for_reading("paper")` 直接排成 89 mm 和 183 mm 的
两张图，各自在原宽下最小文字都为 6.38 pt；把 183 mm 的图按 Nature 单栏 89 mm
检查时，`scale=0.486`，文字只剩 3.10 pt，低于 Nature 对普通文字 5–7 pt 的
范围。需要单栏图时，请按 89 mm 重新排版。

默认按**成品宽度**对冻结页面采样一次。Nature 主图和 CHI 默认 450 DPI，
Science 和自定义宽度默认 300 DPI。
ACM TAPS 建议高于 300 PPI，因此本库为 CHI 选择 450 DPI 采样。
Rust 中可用 `spec.dpi(300.0)?` 改变印刷密度，或用 `spec.raster_width_px(750)?`
指定设备像素宽度。`spec.without_sampling()` 跳过栅格化及相应设备限制。
用 `report.sample_width_px()` 和 `report.sample_height_px()` 读取实际像素尺寸。
例如，成品为 89 × 57 mm 时，Nature 单栏默认得到 1577 × 1010 像素；
显式指定 300 DPI 或用自定义宽度的默认设置时得到 1051 × 673 像素；若固定宽度为
1051 像素，高度按比例向上取整，得到 1051 × 674 像素。采样设置不改变
主题、导出设置或内嵌位图的有效分辨率。

`min_raster_dpi` 按最终放置尺寸计算固定位图中最低的每英寸像素数（PPI），
关闭采样时也会检查。Nature 主图低于 300 PPI 时，若为照片请核对照片最低要求；
达到 300 但不足 450 PPI 时，请核对主图导出清单。Extended Data 另有规定。
Science 低于 300 PPI 时给出警告。

CHI 要求示意图优先使用矢量格式。若只能用位图表示示意图，分辨率至少要达到
300 PPI。报告无法判断位图是否为示意图。低于 300 PPI 时，报告会在同一条建议中
说明这一条件及 ACM TAPS 的建议；等于 300 PPI 时只提示 TAPS 的建议；
高于 300 PPI 时不再提示分辨率问题。

例如，183 mm 宽的图按 450 DPI 采样为 3242 像素宽，但同宽放置的 3242 像素位图
只有约 449.9825 PPI。位图分辨率检查结果使用 `unit="ppi"`，保留原始测量值。
判定是否达到门槛时，会考虑放置计算产生的浮点舍入误差。

用 `spec.transparent(true)` 移除原生纸色，用 `spec.matte(Some(color))`
在采样图像下铺不透明底色。若仍有像素需要背景，报告会统计其数量，
并将 `max_pixel_contrast()` 留空。否则，这个比值比较整图最亮和最暗的像素。
若低于 3:1，请复核细节与背景的对比度。高比值也可能来自彼此无关的像素，
仍需结合周围内容检查文字和各个标记。

Python 中可用 `spec.copy_with(dpi=300)`，也可用
`spec.copy_with(raster_width_px=750, transparent=True, matte=color)` 设置
像素宽度和不透明底色。将返回的新规格传给 `page.publication_report`，
读取 `report.sample_width_px`、`report.sample_height_px`、
`report.non_opaque_pixel_count` 和 `report.max_pixel_contrast` 属性。
用 `spec.copy_with(dpi=None, raster_width_px=None)` 关闭采样后，这四项均为 `None`。

通过 `report.local_coverage(...)` 传入 `"text_contrast"`、`"mark_contrast"`、
`"mark_visibility"`、`"color_scale"`、`"color_separation"` 或 `"guide_match"`，
可查看已测量、部分测量、未知及未采样的实例或作用域数。局部像素发现的 `finding.site`
给出归属和代表位置（CSS 像素）；静态色标发现（`color_scale`、`color_separation`、
`guide_match`）的 `finding.scale_scope` 给出面板、图层与通道。对比值只描述采样
位置可用的轮廓或内部像素，不评价未采样部分，也不保证可读性或刊物合规。

**从命令行检查配方**

在 `crates/lichtung-plot-cli/examples/response` 或同时包含 `response.toml`
和 `response.csv` 的目录中运行以下命令。通过 Python 安装的命令使用同一原生实现。
每行独立检查整图，均不会写出 `response.svg`。

```sh
lichtung-plot publication-report response.toml --preset nature --columns 1
lichtung-plot publication-report response.toml --preset nature --columns 1 --dpi 300
lichtung-plot publication-report response.toml --width-mm 89 --no-sampling
lichtung-plot publication-report response.toml --width-mm 89 --raster-width-px 750
lichtung-plot publication-report response.toml --width-mm 89 --json > report.json
```

前两行按 Nature 主图单栏 89 mm 检查，第一行使用默认 450 DPI，第二行显式改为
300 DPI。`--width-mm 89` 按自定义宽度检查，默认 300 DPI，不应用特定期刊的阈值。
网页上的图若宽 375 CSS 像素，设备像素比为 2，可按 750 像素宽采样。加上
`--transparent --matte '#FFFFFF'` 会移除原生纸色，在白底上采样；作者指定的填色和
扁平素材的内容不变。`--dpi`、`--raster-width-px` 和 `--no-sampling` 只能选其一。
`--no-sampling` 跳过整页采样，保留静态测量，包括可证实的裁空和完全遮挡。

最后一行由 shell 将 JSON 重定向到 `report.json`。`spec.dpi`、`sample_width_px`
和 `sample_height_px` 给出选定的采样密度和实际网格；`min_raster_dpi` 衡量
内嵌位图在成品尺寸下的分辨率。退出码 0 只表示成功生成报告，还要检查
`findings` 和 `coverage`。例如，白底黑轴即可使整页对比度上界达到 21:1，
数据点仍可能难以辨认。请查看 `coverage.local_checks` 中的覆盖计数。
局部像素发现标记为 `scope="local"` 并带有 `site`，静态色标发现（`color_scale`、
`color_separation` 和 `guide_match`）标记为 `scope="static"` 并带有 `scale_scope`，
与整页上界分开。即使使用 `--no-sampling`，这三项静态色标检查仍会执行；仅逐行
`source_values` 保持 `not_performed`。
多页和动画的报告按顺序放在 `reports` 数组中，每项的 `occurrence` 给出从零开始的
索引、可选名称和帧的精确时长。文字版页号和帧号从一开始。

选好阅读尺寸后，还要对照刊物要求检查。例如，按原宽印刷时，
`Theme.science().for_reading("paper")` 的散点圆直径为 3 pt，面板编号为
8 pt，两项都会触发 Science 尺寸警告。要得到直径 6 pt 的圆，将散点半径设为
4 CSS px；要得到 10 pt 的面板编号，使用粗体大写字母，字号设为
`10 * 96 / 72` CSS px：

```python
from lichtung_plot import Text, Theme, scatter
from lichtung_plot.output import PublicationSpec

spec = PublicationSpec.science(1)
base = Theme.science().for_reading("paper")
points = base.marks.points
points = points.copy_with(radii=points.radii.copy_with(scatter=4))
theme = base.copy_with(marks=base.marks.copy_with(points=points))
tag = theme.typography.annotations.panel_tag.copy_with(
    font_size=10 * 96 / 72, weight="bold"
)
page = (
    scatter(x=[1, 2, 3], y=[1, 3, 2])
    .theme(theme)
    .panel_tag(Text("A", style=tag))
    .size(spec.width_mm, 55, unit="mm")
    .render()
)
report = page.publication_report(spec)
print(report.min_marker_pt, report.panel_tag_min_pt)
for finding in report.findings:
    print(finding.severity, finding.message)
```

要保留可选择或可编辑的文字，就选对应的发布形式：`svg(..., preserve_text=True)`
保留可编辑的 SVG 文字（查看方需要安装字体），`pdf(..., text="embedded")` 嵌入
可搜索、可复制的文字；默认的轮廓形式只保留外观，文字不可编辑。报告会统计实际
使用的本机字体面数，以及可编辑／可安装嵌入和子集化的字体标志；不能嵌入或
子集化时会给出提示。字体标志只说明技术条件，不能代替对字体许可的核实。

检查报告是人工复核的依据。测量值为 `None` 或测得的图形数量为 0 表示冻结页面上没有
可靠证据，并不代表检查通过；`findings` 为空也不证明符合出版社、排版或字体许可
要求。检查只对原生冻结图形做分类：数学文字、语义角色不明的文字、非均匀缩放或
剪切变换、被裁剪的图形、无法按普通图形分类的路径或图案、外部 SVG，以及分辨率
未知的栅格图，都会记为局限而非硬性结论。导出后还应在目标阅读器和刊物当前要求下
核对成品。

下面比较直接排成 89 mm、直接排成 183 mm，以及把 183 mm 的图按 89 mm 检查
三种情况：

```python
from lichtung_plot import Theme, scatter
from lichtung_plot.output import PublicationSpec

single = PublicationSpec.nature(1)
double = PublicationSpec.nature(2)
points = (
    scatter(x=[0.3, 0.6, 1.0, 1.3, 1.6, 2.0, 2.3, 2.5],
            y=[0.17, 0.25, 0.44, 0.49, 0.66, 0.74, 0.9, 0.95])
    .hide_point_outline()
    .x_label("Concentration (mg/L)")
    .y_label("Absorbance")
    .theme(Theme.nature().for_reading("paper"))
)
narrow = points.size(single.width_mm, 57, unit="mm").render()
wide = points.size(double.width_mm, 88, unit="mm").render()
for label, out, spec in [
    ("89 mm", narrow, single),
    ("183 mm", wide, double),
    ("183 -> 89 mm", wide, single),
]:
    report = out.publication_report(spec)
    print(label, f"scale={report.scale:.3f}",
          f"min_text={report.min_text_pt:.2f} pt",
          f"warnings={[f.check for f in report.findings if f.severity == 'warning']}")
```

Rust 中的对应调用是 `theme.for_reading(ReadingContext::Paper)?`、
`size_with_unit(spec.width_mm(), height, SizeUnit::Millimeter)?` 和
`output.publication_report(spec)?`。完整示例见
`crates/lichtung-plot/examples/reading_sizes.rs` 与
`bindings/python/examples/reading_sizes.py`。

### 字体与失败

每个实际用到的文字角色都有自己的字体栈，默认顺序为 Noto Sans、Noto Sans CJK SC、
DejaVu Sans、Liberation Sans、Arial、sans-serif。缺少可见字形，或栈中没有任何
可用候选字体时会报错，而不会换用无关字族。请在渲染前安装所需字体；替换主题的
字体栈后，没有实际绘制的文字角色不会再要求旧字体。

构造函数检查与数据无关的约束。准备阶段会尽量在字体工作之前检查科学对齐、定义域
和适用性。实际几何和文字适配使用选定的字体与约束。算术、内存分配、I/O、字体和
适配错误都会直接抛出，不会改用另一套渲染器，也不会删减内容后重试。要得到可重复
的结果，来源、配置、依赖版本和字体环境都必须一致；不要期望不同版本、操作系统或
字体安装环境生成逐字节相同的文件。

可下载[文字排版示例](#text-layout)的两种 SVG，在浏览器里对照轮廓文字和可选择
文字。
