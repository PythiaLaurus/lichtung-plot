# Bidirectional PDF extraction: controlled comparisons

The baseline is `9ce3221d1`. Each test has a single visible label. The
same local DejaVu Sans 2.37 file supplies the glyphs at 12 pt on a
480 × 240 pt page. The independent layouts use automatic paragraph
direction. Pango 1.52.1 + Cairo 1.18.0 has hint metrics and glyph
rounding disabled. Chromium 150.0.7871.115 prints `dir=auto` HTML with
the font embedded by `@font-face` at 16 CSS px. Its Skia PDF positions
are rounded. For the fixed-layout control, Cairo `show_text_glyphs`
receives the project's frozen glyph IDs, positions, text and clusters,
with `CAIRO_TEXT_CLUSTER_FLAG_BACKWARD` for odd levels. It uses the
same glyphs as the project, without a second shaping pass.

Reader APIs and versions are in [the extraction record](extraction.md).
Strings below retain line endings. The experiments that change PDF
operators or marked content are local diagnostic controls.

## Three distinct operations

* ISO 32000-1:2008 [§§9.2, 9.4.3, 14.8.2.3.3 and 14.9.4](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/PDF32000_2008.pdf)
  distinguish a show string, the order of show strings, and the
  replacement for a marked sequence. `ReversedChars` reverses characters
  **within each show string**. Several strings in a `TJ` array are still
  several strings; a zero adjustment does not join them.
* `ActualText` supplies a character replacement. An extractor can use
  it in place of the enclosed glyphs. For the project's logical text
  contract, a replacement for a word must preserve its source spelling.
  Per-word visual spellings in a mixed replacement are not portable.
* A reader may also infer bidi direction, word boundaries and lines from
  the glyphs. Browser copying and a direct read of a replacement string
  can therefore give different results on identical input.

## Word selection

`A −1 a b` isolates the PDFium selection problem without any RTL glyph.
In a Chromium PDF the `A` spans x = 214.22–222.24 pt and `b` spans
259.47–265.33 pt. Adding a single `/Span` with the exact logical
`/ActualText` around those same text objects moves PDFium's **reported**
`b` box to 221.23–222.24 pt, inside `A`. The rendered coordinates and
full-page text stay unchanged. The same experiment on Cairo output
split into one show per glyph moves `b` from 259.64–265.50 to
220.95–221.96 pt.

PDFium 126's [CPDF_TextPage](https://pdfium.googlesource.com/pdfium/+/refs/heads/chromium/6462/core/fpdftext/cpdf_textpage.cpp)
uses `PreMarkedContent` to skip subsequent objects under the same
replacement. `ProcessMarkedContent` subdivides one object's rectangle
by the length of the replacement. Its bidi pass then processes the
replacement characters. A phrase covering many objects exposes both
behaviours. A signed number in its own positioned array bounds the
replacement to the value.

[CFX_BidiString](https://pdfium.googlesource.com/pdfium/+/refs/heads/chromium/6462/core/fxcrt/fx_bidi.cpp)
counts strong RTL and LTR segments to choose the line direction.
`CloseTempLine` then reverses each RTL segment, including both scalars
from a single lam–alef CID. PDFium also sorts separate text objects
by x on a common baseline. That explains how adding a second Latin
word to `س +1 a` can move the label to the end in the separate-object
control (`a b +1 س` for `س +1 a b`).

## Temperature

U+00B0 is a European terminator (ET), U+0043 is L. In `س °C` the
degree sign becomes neutral and resolves to the RTL paragraph direction.
[UAX #9, W6, N2 and L2](https://www.unicode.org/reports/tr9/) place
`C` physically to the left of `°`. This happens before PDF encoding.
For plain `12 °C`, all three independent layouts place the degree
sign first.

[MuPDF 1.28.2, `fz_add_stext_char_imp`](https://github.com/ArtifexSoftware/mupdf/blob/1.28.2/source/fitz/stext-device.c)
compares the next origin with the previous pen.
[The PDF interpreter](https://github.com/ArtifexSoftware/mupdf/blob/1.28.2/source/pdf/pdf-op-run.c)
assigns both ET and L to level zero in `guess_bidi_level`. A backward jump beyond
0.8 em between LTR or neutral characters starts a new line. With
DejaVu Sans the advance of `°` is 0.5 em and that of `C` is about
0.698 em. Emitting `°` then `C` at the original RTL positions gives
a jump of −1.198 em. Changing the physical layout would affect the
frozen page. As an independent control, Chromium's explicit HTML
`<bdi dir=ltr>°C</bdi>` makes MuPDF find `°C` but PDFium extract `C°`
in this context.

## A ligature with a logical replacement

`سلام` is `0633 0644 0627 0645`. Chromium and Pango/Cairo both give
the lam–alef glyph `/ActualText` = `0644 0627`. With the original
Chromium output, both readers return `0633 0627 0644 0645` (`سالم`).
Changing just that replacement to `0627 0644` makes both return `سلام`
but leaves an incorrect literal replacement for any direct consumer.
On Pango/Cairo, MuPDF returns `م الس\n` and PDFium returns `سالم`.
This control demonstrates why successful copy in two readers alone
cannot validate the source mapping.

## Independent outputs

For each line the fields are `[input, Pango/Cairo, Chromium/Skia,
Cairo replay]`. Each output pair is `[MuPDF, PDFium]`. Replay used
`show_text_glyphs` in source run order. Rounded PDF widths introduce
small differences even with identical inputs: on `سلام` the maximum
origin difference from the baseline PDF was 0.0022 pt; on the longer
temperature and sound pressure examples it was 0.0211 and 0.0115 pt.
All three replay ink boxes coincided with the baseline at 4× in MuPDF.

```jsonl
["\u00b0C", ["\u00b0C\n", "\u00b0C"], ["\u00b0C\n", "\u00b0C"], ["\u00b0C\n", "\u00b0C"]]
["\u062d\u0631\u0627\u0631\u0629", ["\u062d\u0631\u0627\u0631\u0629\n", "\u0629\u0631\u0627\u0631\u062d"], ["\u062d\u0631\u0627\u0631\u0629\n", "\u062d\u0631\u0627\u0631\u0629"], ["\u062d\u0631\u0627\u0631\u0629\n", "\u0629\u0631\u0627\u0631\u062d"]]
["\u0633\u0644\u0627\u0645", ["\u0645 \u0627\u0644\u0633\n", "\u0633\u0627\u0644\u0645"], ["\u0633\u0627\u0644\u0645\n", "\u0633\u0627\u0644\u0645"], ["\u0645 \u0627\u0644\u0633\n", "\u0633\u0627\u0644\u0645"]]
["\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u00b0C", ["C \n\u00b0 12.5\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u2212\n", "\u0629\u062c\u0631\u062f \u0629\u0631\u0627\u0631\u062d\u0644\u0627 12.5\u2212 \u00b0 C"], ["C\u00b0 12.5\u2212 \u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629\n", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 12.5\u2212 \u00b0C"], ["\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u2212\n12.5\n \n\u00b0\nC\n", "\u0629\u062c\u0631\u062f \u0629\u0631\u0627\u0631\u062d\u0644\u0627 \u2212 C\u00b0 12.5"]]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u221212.5 dB re 20 \u00b5Pa", ["dB re 20 \u00b5Pa 12.5\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u2212\n", "dB re 20 \u00b5Pa 12.5\u2212 \u062a\u0648\u0635\u0644\u0627 \u0637\u063a\u0636"], ["dB re 20 \u00b5Pa 12.5\u2212 \u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a\n", "dB re 20 \u00b5Pa 12.5\u2212 \u0627\u0644\u0635\u0648\u062a \u0636\u063a\u0637"], ["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u2212\n12.5\n \ndB re 20 \u00b5Pa\n", "dB re 20 \u00b5Pa 12.5 \u2212 \u062a\u0648\u0635\u0644\u0627 \u0637\u063a\u0636"]]
["ABC \u05e9\u05dc\u05d5\u05dd 123", ["ABC 123\u05e9\u05dc\u05d5\u05dd \n", "\u05dd\u05d5\u05dc\u05e9 123 ABC"], ["ABC 123 \u05e9\u05dc\u05d5\u05dd\n", "\u05e9\u05dc\u05d5\u05dd 123 ABC"], ["ABC \u05e9\u05dc\u05d5\u05dd 123\n", "\u05dd\u05d5\u05dc\u05e9 123 ABC"]]
["\u0633 \u00b0C", ["C\u0633 \u00b0\n", "\u0633 \u00b0 C"], ["C\u00b0 \u0633\n", "\u0633 \u00b0C"], ["\u0633 \u00b0\nC\n", "\u0633 C\u00b0 "]]
["\u05e9\u05dc\u05d5\u05dd", ["\u05e9\u05dc\u05d5\u05dd\n", "\u05dd\u05d5\u05dc\u05e9"], ["\u05e9\u05dc\u05d5\u05dd\n", "\u05e9\u05dc\u05d5\u05dd"], ["\u05e9\u05dc\u05d5\u05dd\n", "\u05dd\u05d5\u05dc\u05e9"]]
```

Reproduction parameters: for Pango use `pango_cairo_create_layout`,
`pango_context_set_round_glyph_positions(context, false)`, absolute
size `12 * PANGO_SCALE`, Cairo hint metrics off, no hinting. Center the
layout on x = 240 pt with baseline y = 123 pt. For Chromium use a
640 × 320 CSS px page, zero margins, one centered `div` per page with
`white-space: pre; line-height: 320px`, and Playwright
`page.pdf(prefer_css_page_size=True, tagged=True)`. For replay, pass
each `PublicationItem::GlyphRun` as `(glyph_id, x * .75, y * .75)`
tuples, with byte and glyph counts for each source cluster in logical
order. All samples are local. The two independent layout engines also
agree on the direction of the degree sign with and without isolates:

| Input (Arabic label omitted) | Pango/Cairo origins, pt | Chromium/Skia origins, pt |
|---|---|---|
| `−45°` | ° 206.172, 4 212.172, − 227.448 | ° 206.625, 4 212.625, − 227.625 |
| `LRI −45° PDI` | − 206.172, 4 216.228, ° 231.492 | − 206.625, 4 216.375, ° 231.375 |
| `LRI −12.5 °C PDI` | − 177.820, ° 218.404, C 224.404 | − 178.500, ° 218.250, C 224.250 |

`LRI` and `PDI` denote U+2066 and U+2069 immediately around the value.
The adjacent spaces in this notation are for readability.

A separate test put only the explicitly isolated LTR measurement in a
Form XObject, with the same positions. For the temperature example this
made PDFium find `−12.5 °C` but moved the measurement before the Arabic
label (`−12.5 °C\r\nدرجة الحرارة`). The same happened for `−45°`.
This would trade correct label order for a unit search in one reader.
The writer leaves the author's isolates and frozen coordinates intact.
