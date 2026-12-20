# Embedded PDF reader check

Each line below is `[input, MuPDF, PDFium]`. These are extracted
strings with JSON escapes, including all spaces, CR and LF. Read the
code points from left to right. `\u00b5` is MICRO SIGN; `\u03bc` is
GREEK SMALL LETTER MU. The last two inputs are math source. The intended
visible character sequences are `(1234)` and `(12345678)`.

Tests used DejaVu Sans 2.37 for prose and DejaVu Serif 2.37 for math.
On a `Plot::drawing().size(640, 320)` with `Theme::publication()` and
the corresponding single-family stack, place `Element::text` at
`(320., 160.)` in `Transform2D::figure_px()`. Pass math through
`Text::math`. Encode with
`Format::pdf().text(PdfText::Embedded).graphics(Graphics::VectorOnly)`.
The same outputs were also encoded as `Pages` with `.tagged(true)`.

PyMuPDF 1.28.2 and pypdfium2 4.30.0 (PDFium 126.0.6462.0):

```sh
python - sample.pdf <<'PYTHON'
import json, sys, pymupdf, pypdfium2
mu = pymupdf.open(sys.argv[1])
fp = pypdfium2.PdfDocument(sys.argv[1])
for i, page in enumerate(mu):
    other = fp[i]
    text = other.get_textpage()
    print(json.dumps([page.get_text(), text.get_text_bounded()], ensure_ascii=True))
PYTHON
```

```jsonl
["\u0633\u0644\u0627\u0645", "\u0633\u0644\u0627\u0645\n", "\u0633\u0644\u0627\u0645"]
["\u0633\u064e\u0644\u064e\u0627\u0645", "\u0633\u064e\u0644\u064e\u0627\u0645\n", "\u0633\u064e\u0644\u064e\u0627\u0645"]
["ABC \u05e9\u05dc\u05d5\u05dd 123", "ABC \u05e9\u05dc\u05d5\u05dd \n123\n", "ABC\r\n\u05e9\u05dc\u05d5\u05dd 123"]
["V = 123 \u0633\u0644\u0627\u0645", "V = 123 \u0633\u0644\u0627\u0645\n", "V = 123\r\n\u0633\u0644\u0627\u0645"]
["x \u0633\u0644\u0627\u0645 123", "x \u0633\u0644\u0627\u0645 \n123\n", "x\r\n\u0633\u0644\u0627\u0645 123"]
["\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u00b0C", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \n\u221212.5\n \n\u00b0\nC\n", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u00b0C"]
["\u0633\u0644\u0627\u0645 dB re 20 \u00b5Pa", "\u0633\u0644\u0627\u0645\n dB re 20 \u00b5Pa\n", "\u0633\u0644\u0627\u0645 dB re 20 \u00b5Pa"]
["\u0633\u0644\u0627\u0645 dB re 1 \u00b5Pa", "\u0633\u0644\u0627\u0645\n dB re 1 \u00b5Pa\n", "\u0633\u0644\u0627\u0645 dB re 1 \u00b5Pa"]
["dB re 20 \u00b5Pa \u0633\u0644\u0627\u0645", "dB re 20 \u00b5Pa \u0633\u0644\u0627\u0645\n", "dB re 20 \u00b5Pa\r\n\u0633\u0644\u0627\u0645"]
["dB re 1 \u00b5Pa \u0633\u0644\u0627\u0645", "dB re 1 \u00b5Pa \u0633\u0644\u0627\u0645\n", "dB re 1 \u00b5Pa\r\n\u0633\u0644\u0627\u0645"]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u221212.5 dB re 20 \u00b5Pa", "\u0636\u063a\u0637\n \n\u0627\u0644\u0635\u0648\u062a\n \u221212.5\n \ndB re 20 \u00b5Pa\n", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u221212.5 dB re 20 \u00b5Pa"]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a +23 dB re 1 \u00b5Pa", "\u0636\u063a\u0637\n \n\u0627\u0644\u0635\u0648\u062a\n +23\n \ndB re 1 \u00b5Pa\n", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a +23 dB re 1 \u00b5Pa"]
["\u0633\u0644\u0627\u0645 \u221212.5 kg", "\u0633\u0644\u0627\u0645 \n\u221212.5\n \nkg\n", "\u0633\u0644\u0627\u0645 \u221212.5 kg"]
["ABC \u0633\u0644\u0627\u0645 123", "ABC \u0633\u0644\u0627\u0645 \n123\n", "ABC\r\n\u0633\u0644\u0627\u0645 123"]
["x\u0301 q\u0323\u0301 fi", "x\u0301 q\u0323\u0301 fi\n", "x\u0301 \r\nq\u0323\u0301 fi"]
["\\left(\\frac{\\frac{1}{2}}{\\frac{3}{4}}\\right)", "(\n1\n2\n3\n4)\n", "(\r\n1234\r\n)"]
["\\left(\\begin{matrix}1\\\\2\\\\3\\\\4\\\\5\\\\6\\\\7\\\\8\\end{matrix}\\right)", "(\n1\n2\n3\n4\n5\n6\n7\n8)\n", "(\r\n12345678\r\n)"]
```

## Content stream inspection

Read each `Tj` or string in `TJ` through its active font's `ToUnicode`
CMap. Follow `Do` into Form XObjects in place. The examples below show
the intermediate data before the reader applies bidirectional ordering.

* `سلام`: the three CIDs map to `0645 | 0627 0644 | 0633` in a
  `ReversedChars` span. Reversing the four scalars gives
  `0633 0644 0627 0645`. The middle CID represents the lam–alef ligature.
* `ABC שלום 123`: the Form supplies `ABC `, followed by
  `05DD 05D5 05DC 05E9` in `ReversedChars`, then ` 123`. No replacement
  text is needed. The two readers infer different line boundaries.
* `سلام dB re 20 µPa`: the positioned array maps to
  `0645 0627 0644 0633` followed by ` dB re 20 µPa`. The reader applies
  bidi to recover the logical RTL word. No phrase-wide
  `ActualText` is present. The 1 µPa variant retains the same U+00B5.
* `سلام −12.5 kg`: the visual numeric glyphs map to `12.5−`. Their
  `ActualText` is `−12.5` (U+2212 first). In longer mixed phrases such
  as `ضغط الصوت −12.5 dB re 20 µPa`, the replacement covers the phrase.
  It contains RTL letters in visual order within each word, followed
  by the signed value and reference in source order. Concatenating raw
  CMap entries or reading the replacement without bidi gives different
  text from the reader output.
* Both math inputs map each parenthesis once. Each construction's
  `ActualText` is the single original parenthesis, and only its first
  part has an independent Unicode mapping.

## Reader differences

For 45 individual pages and the same 45 pages in a tagged document,
full-page extraction and full-page selection preserved every non-space
character in order in both engines. The two math inputs were compared
with their visible characters. Line breaks are shown above, without
normalization. PDFium previously returned `123 שלום ABC`, `سلام 123 = V`
and `123 سلام x` for the three short mixed examples; each now starts
with the LTR prefix. All 13 Arabic reference-level cases matched a
search for the complete `dB re 20 µPa` or `dB re 1 µPa` in both readers.

For tighter selection, the probe passed each MuPDF word rectangle,
expanded by 0.2 pt, to both engines (converting the PDFium y axis).
PDFium returned the individual words for the short mixed examples and
both orders of `سلام` with each reference. These cases still differed:

* PDFium can select a whole replacement from a single word box and
  return nothing from the adjacent boxes. This affected `سلام −12.5 m/s² +23 μm`,
  `السرعة −12.5 m/s²`, the `سلام +23` portion of
  `V = −12.5 m/s² سلام +23 μm H₂O`, and both `سلام` and `ضغط الصوت`
  followed by `−12.5 dB re 20 µPa` or `+23 dB re 1 µPa`.
  Searching the individual terms succeeded.
* For `سَلَام`, the MuPDF word box ends at x = 242.36 pt, short of
  the initial U+0633 at x = 246.83–251.42 pt in PDFium. Passing that
  rectangle to PDFium omits the first letter. Selecting the visible
  ink instead recovers the whole word including both marks.
* MuPDF split `°C` at a line boundary after `درجة الحرارة` with either
  `−12.5` or `12`. Its search for the contiguous unit failed. PDFium
  returned `°C` and found it in both examples.

As a separate selection check, use the bounding rectangle of the
corresponding outline rendering at 4× (gray < 200, 0.2 pt padding).
PDFium preserved all non-space characters in 90 of 90 rectangles.
MuPDF missed the final `i` of the `fi` ligature for `x́ q̣́ fi` in both
the single page and the book. Full-page selection preserved it.

As a third check, PDF.js 5.4.296 `getTextContent({disableNormalization:true})`
returned `["ABC","שלום","123"]` for the Hebrew example. It reported
`12.5−` for some signed values and extra control characters for assembly
parts. The two primary readers supplied the math results above.
