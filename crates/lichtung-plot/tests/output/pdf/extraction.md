# Embedded PDF reader check

Each row is `[input, direct logical output, MuPDF, PDFium]`. These are
JSON strings with all line breaks, spaces and direction controls intact.
There is no whitespace normalization, bidi postprocessing or substitution
of U+03BC for U+00B5. Math inputs are source markup; the direct output
is the visible sequence of symbols, with each assembled parenthesis
represented once. See [the independent comparisons](bidi.md) for the
same typeface and the effect of changing just the PDF operators.

```jsonl
["\u00b0C", "\u00b0C", "\u00b0C\n", "\u00b0C"]
["Temp \u221212.5 \u00b0C", "Temp \u221212.5 \u00b0C", "Temp \u221212.5 \u00b0C\n", "Temp \u221212.5 \u00b0C"]
["\u062d\u0631\u0627\u0631\u0629", "\u062d\u0631\u0627\u0631\u0629", "\u062d\u0631\u0627\u0631\u0629\n", "\u062d\u0631\u0627\u0631\u0629"]
["\u05e9\u05dc\u05d5\u05dd", "\u05e9\u05dc\u05d5\u05dd", "\u05e9\u05dc\u05d5\u05dd\n", "\u05e9\u05dc\u05d5\u05dd"]
["\u0633\u0644\u0627\u0645", "\u0633\u0644\u0627\u0645", "\u0633\u0644\u0627\u0645\n", "\u0633\u0627\u0644\u0645"]
["\u0633\u064e\u0644\u064e\u0627\u0645", "\u0633\u064e\u0644\u064e\u0627\u0645", "\u0633\u064e\u0644\u064e\u0627\u0645\n", "\u0627\u064e\u0644 \u0645 \u064e\u0633\u0627\u064e\u0644"]
["\u0644\u0627", "\u0644\u0627", "\u0644\u0627\n", "\u0627\u0644"]
["\u0633\u0644\u0627\u0645 \u0639\u0644\u064a\u0643\u0645", "\u0633\u0644\u0627\u0645 \u0639\u0644\u064a\u0643\u0645", "\u0633\u0644\u0627\u0645 \u0639\u0644\u064a\u0643\u0645\n", "\u0633\u0627\u0644\u0645 \u0639\u0644\u064a\u0643\u0645"]
["ABC \u05e9\u05dc\u05d5\u05dd 123", "ABC \u05e9\u05dc\u05d5\u05dd 123", "ABC \u05e9\u05dc\u05d5\u05dd \n123\n", "ABC\r\n\u05e9\u05dc\u05d5\u05dd 123"]
["V = 123 \u0633\u0644\u0627\u0645", "V = 123 \u0633\u0644\u0627\u0645", "V = 123 \u0633\u0644\u0627\u0645\n", "V = 123\r\n\u0633\u0627\u0644\u0645"]
["x \u0633\u0644\u0627\u0645 123", "x \u0633\u0644\u0627\u0645 123", "x \u0633\u0644\u0627\u0645 123\n", "x\r\n\u0633\u0627\u0644\u0645 123"]
["ABC \u0633\u0644\u0627\u0645 123", "ABC \u0633\u0644\u0627\u0645 123", "ABC \u0633\u0644\u0627\u0645 123\n", "ABC\r\n\u0633\u0627\u0644\u0645 123"]
["x \u062d\u0631\u0627\u0631\u0629 123", "x \u062d\u0631\u0627\u0631\u0629 123", "x \u062d\u0631\u0627\u0631\u0629 \n123\n", "x\r\n\u062d\u0631\u0627\u0631\u0629 123"]
["\u0633 \u00b0C", "\u0633 \u00b0C", "\u0633 \n\u00b0\nC\n", "\u0633 \u00b0C"]
["\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u00b0C", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u00b0C", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \n\u221212.5\n \n\u00b0\nC\n", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u00b0C"]
["\u0627\u0644\u0632\u0627\u0648\u064a\u0629 45\u00b0", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 45\u00b0", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \n45\u00b0\n", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 45\u00b0"]
["\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \u221245\u00b0", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \u221245\u00b0", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \n\u221245\u00b0\n", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \u221245\u00b0"]
["\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \u2066\u221245\u00b0\u2069", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \u2066\u221245\u00b0\u2069", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \u2066\n\u221245\u00b0\n\u2069\n", "\u0627\u0644\u0632\u0627\u0648\u064a\u0629 \u221245\u00b0"]
["\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u2066\u221212.5 \u00b0C\u2069", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u2066\u221212.5 \u00b0C\u2069", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u2066\n\u221212.5 \u00b0C\n\u2069\n", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 C\u00b0 \u221212.5"]
["\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u2066\u00b0C\u2069", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 \u2066\u00b0C\u2069", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \n\u221212.5\n \u2066\n\u00b0C\n\u2069\n", "\u062f\u0631\u062c\u0629 \u0627\u0644\u062d\u0631\u0627\u0631\u0629 \u221212.5 C\u00b0"]
["\u0633\u0644\u0627\u0645 dB re 20 \u00b5Pa", "\u0633\u0644\u0627\u0645 dB re 20 \u00b5Pa", "\u0633\u0644\u0627\u0645 dB re 20 \u00b5Pa\n", "dB re 20 \u00b5Pa \u0633\u0627\u0644\u0645"]
["\u0633\u0644\u0627\u0645 dB re 1 \u00b5Pa", "\u0633\u0644\u0627\u0645 dB re 1 \u00b5Pa", "\u0633\u0644\u0627\u0645 dB re 1 \u00b5Pa\n", "dB re 1 \u00b5Pa \u0633\u0627\u0644\u0645"]
["dB re 20 \u00b5Pa \u0633\u0644\u0627\u0645", "dB re 20 \u00b5Pa \u0633\u0644\u0627\u0645", "dB re 20 \u00b5Pa \u0633\u0644\u0627\u0645\n", "dB re 20 \u00b5Pa\r\n\u0633\u0627\u0644\u0645"]
["dB re 1 \u00b5Pa \u0633\u0644\u0627\u0645", "dB re 1 \u00b5Pa \u0633\u0644\u0627\u0645", "dB re 1 \u00b5Pa \u0633\u0644\u0627\u0645\n", "dB re 1 \u00b5Pa\r\n\u0633\u0627\u0644\u0645"]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a dB re 20 \u00b5Pa", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a dB re 20 \u00b5Pa", "\u0636\u063a\u0637\n \n\u0627\u0644\u0635\u0648\u062a\n dB re 20 \u00b5Pa\n", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a dB re 20 \u00b5Pa"]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a dB re 1 \u00b5Pa", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a dB re 1 \u00b5Pa", "\u0636\u063a\u0637\n \n\u0627\u0644\u0635\u0648\u062a\n dB re 1 \u00b5Pa\n", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a dB re 1 \u00b5Pa"]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u221212.5 dB re 20 \u00b5Pa", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u221212.5 dB re 20 \u00b5Pa", "\u0636\u063a\u0637\n \n\u0627\u0644\u0635\u0648\u062a\n \u2212\n12.5\n \ndB re 20 \u00b5Pa\n", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u221212.5 dB re 20 \u00b5Pa"]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a +23 dB re 1 \u00b5Pa", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a +23 dB re 1 \u00b5Pa", "\u0636\u063a\u0637\n \n\u0627\u0644\u0635\u0648\u062a\n +\n23\n \ndB re 1 \u00b5Pa\n", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a +23 dB re 1 \u00b5Pa"]
["\u0633\u0644\u0627\u0645 +23 dB re 1 \u00b5Pa", "\u0633\u0644\u0627\u0645 +23 dB re 1 \u00b5Pa", "\u0633\u0644\u0627\u0645 +23\n \ndB re 1 \u00b5Pa\n", "dB re 1 \u00b5Pa +23 \u0633\u0627\u0644\u0645"]
["\u0633\u0644\u0627\u0645 \u221212.5 dB re 20 \u00b5Pa", "\u0633\u0644\u0627\u0645 \u221212.5 dB re 20 \u00b5Pa", "\u0633\u0644\u0627\u0645 \u221212.5\n \ndB re 20 \u00b5Pa\n", "dB re 20 \u00b5Pa \u221212.5 \u0633\u0627\u0644\u0645"]
["\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u2066\u221212.5 dB re 20 \u00b5Pa\u2069", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u2066\u221212.5 dB re 20 \u00b5Pa\u2069", "\u0636\u063a\u0637 \u0627\u0644\u0635\u0648\u062a \u2066\n\u221212.5 dB re 20 \u00b5Pa\n\u2069\n", "\u221212.5 dB re 20 \u00b5Pa \u0627\u0644\u0635\u0648\u062a \u0636\u063a\u0637"]
["\u0633\u0644\u0627\u0645 \u221212.5 kg", "\u0633\u0644\u0627\u0645 \u221212.5 kg", "\u0633\u0644\u0627\u0645 \u221212.5\n \nkg\n", "\u0633\u0627\u0644\u0645 \u221212.5 kg"]
["\u0633 +1 x y", "\u0633 +1 x y", "\u0633 +\n1\n \nx y\n", "\u0633 +1 x y"]
["V = \u221212.5 m/s\u00b2 \u0633\u0644\u0627\u0645 +23 \u03bcm H\u2082O", "V = \u221212.5 m/s\u00b2 \u0633\u0644\u0627\u0645 +23 \u03bcm H\u2082O", "V = \u221212.5 m/s\u00b2 \u0633\u0644\u0627\u0645 +23\n \u03bcm H\u2082O\n", "V = \u221212.5 m/s\u00b2 +23 \u0633\u0627\u0644\u0645 \u03bcm H\u2082O"]
["x\u0301 q\u0323\u0301 fi", "x\u0301 q\u0323\u0301 fi", "x\u0301 q\u0323\u0301 fi\n", "x\u0301 \r\nq\u0323\u0301 fi"]
["\\left(\\frac{\\frac{1}{2}}{\\frac{3}{4}}\\right)", "(1234)", "(\n1\n2\n3\n4)\n", "(\r\n1234\r\n)"]
["\\left(\\begin{matrix}1\\\\2\\\\3\\\\4\\\\5\\\\6\\\\7\\\\8\\end{matrix}\\right)", "(12345678)", "(\n1\n2\n3\n4\n5\n6\n7\n8)\n", "(\r\n12345678\r\n)"]
```

## How to repeat the check

Use DejaVu Sans 2.37 for prose and DejaVu Serif 2.37 for math. The
probe compared the bytes of **every** retained publication face to
the installed Linux files. SHA-256, face index 0:

* `DejaVuSans.ttf`: `ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280`
* `DejaVuSerif.ttf`: `8f2c103bfa3fd5de71f1b92b18f21906b5a26871fb7e19a9a4c9af539c3cc7ab`

Copy the Rust and Python blocks below to `driver.rs` and `decode.py`
in a fresh directory. Set `lab` to its absolute path. From the workspace
root, using the same font configuration for the build and the driver:

```sh
python - "$lab" <<'PYTHON'
import json, pathlib, sys
record = pathlib.Path("crates/lichtung-plot/tests/output/pdf/extraction.md")
data = record.read_text().split("```jsonl\n")[1].split("```")[0]
inputs = [json.loads(line)[0] for line in data.splitlines()]
(pathlib.Path(sys.argv[1]) / "inputs.txt").write_text("\n".join(inputs) + "\n")
PYTHON
cargo build --locked --offline -p lichtung-plot
rustc --edition=2021 "$lab/driver.rs" -Ldependency=target/debug/deps \
  --extern lichtung_plot=target/debug/liblichtung_plot.rlib -o "$lab/driver"
(cd "$lab" && ./driver && python decode.py book.pdf)
```

```rust
use lichtung_plot::{
    coordinates::Transform2D,
    output::{Format, Graphics, PageSource, Pages, PdfText},
    text::{FontFamily, FontStack},
    Element, Plot, Result, Text, Theme,
};

fn main() -> Result<()> {
    let mut pages = Vec::new();
    let format = Format::pdf().text(PdfText::Embedded).graphics(Graphics::VectorOnly);
    for (i, input) in include_str!("inputs.txt").lines().enumerate() {
        let (family, text) = if input.starts_with('\\') {
            ("DejaVu Serif", Text::math(input))
        } else {
            ("DejaVu Sans", Text::from(input))
        };
        let theme = Theme::publication().customize()
            .font_stack(FontStack::new([FontFamily::named(family)?])?)?.build()?;
        let out = Plot::drawing().size(640, 320).theme(theme)
            .add(Element::text(text).at((320., 160.), Transform2D::figure_px())?)?
            .render()?;
        out.save_with(format!("label-{i}.pdf"), format.clone())?;
        pages.push(out);
    }
    let refs = pages.iter().map(|p| p as &dyn PageSource).collect::<Vec<_>>();
    Pages::new(&refs)?.save_with("book.pdf", format.tagged(true))?;
    Ok(())
}
```

The decoder below is specific to these files: Identity-H, two-byte
CIDs, `bfchar` mappings and inline marked-content properties. It follows
Forms at `Do`, uses the current `Tf` even after a replacement, reverses
only the codes of an individual marked string and emits each `ActualText`
exactly once. It never infers order from coordinates. The two reader
columns use independent APIs. Versions: pypdf 6.5.0, PyMuPDF 1.28.2,
pypdfium2 4.30.0 (PDFium 126.0.6462.0).

```python
import json, re, sys, pymupdf, pypdfium2, pypdf
from pypdf.generic import ContentStream

def logical(pdf, stream, resources):
    result, stack = [], []
    for args, op in stream.operations:
        if op in (b"BMC", b"BDC"):
            value = args[1].get("/ActualText") if op == b"BDC" else None
            if value is not None:
                assert "replace" not in stack
                result.append(str(value))
            stack.append("replace" if value is not None else args[0])
        elif op == b"EMC":
            stack.pop()
        elif "replace" in stack and op != b"Tf":
            continue
        elif op == b"Do":
            obj = resources["/XObject"][args[0]]
            assert obj["/Subtype"] == "/Form"
            result.append(logical(pdf, ContentStream(obj, pdf), obj["/Resources"]))
        elif op == b"Tf":
            font = resources["/Font"][args[0]]
            assert font["/Encoding"] == "/Identity-H"
            cmap = font["/ToUnicode"].get_data().split(b"endcodespacerange")[1]
            assert b"beginbfrange" not in cmap
            mapping = {bytes.fromhex(a): bytes.fromhex(b).decode("utf-16-be")
                       for a,b in re.findall(r"<(\w{4})> <(\w+)>", cmap.decode())}
        elif op in (b"Tj", b"TJ"):
            for obj in (args if op == b"Tj" else args[0]):
                if not isinstance(obj, (str, bytes)):
                    continue
                data = obj.original_bytes
                assert len(data) % 2 == 0
                codes = [data[j:j+2] for j in range(0, len(data), 2)]
                if "/ReversedChars" in stack:
                    assert all(len(mapping[c]) == 1 for c in codes)
                    codes.reverse()
                result.extend(mapping[c] for c in codes)
    assert not stack
    return "".join(result)

def extract(path):
    pdf = pypdf.PdfReader(path)
    mu = pymupdf.open(path)
    fp = pypdfium2.PdfDocument(path)
    for i, page in enumerate(pdf.pages):
        other = fp[i]
        text = other.get_textpage()
        yield [logical(pdf, page.get_contents(), page["/Resources"]),
               mu[i].get_text(), text.get_text_bounded()]

if __name__ == "__main__":
    for row in extract(sys.argv[1]):
        print(json.dumps(row, ensure_ascii=True))
```

## Stream inspection and reader limits

* `ABC שלום 123`: the prefix Form supplies `ABC `. One `Tj` under
  `ReversedChars` has four codes mapping to `05DD 05D5 05DC 05E9`.
  Reversing that string gives `05E9 05DC 05D5 05DD`; ` 123` is outside
  the tag. At `9ce3221d1`, four separately shown strings instead gave
  `ABC םולש 123` to a direct consumer. The readers add line breaks at
  different boundaries. Both readers find `ABC`, `שלום` and `123`
  individually. The same holds for `x`, `حرارة` and `123` in the
  shorter Arabic example.
* `سلام`: three individually positioned codes map to `0633 | 0644 0627 | 0645`. The lam–alef CID owns two source scalars. No replacement is
  necessary. A single reversed display string with that logical ligature
  mapping produced `سالم` in both readers. Explicit cluster positioning
  restores `سلام` in MuPDF. PDFium still reverses the ligature, even for
  `لا` alone. At `9ce3221d1` direct decoding gave `مالس`. For `سَلَام`
  the only replacements are `0633 064E` and `0644 064E 0627`.
* `ضغط الصوت −12.5 dB re 20 µPa`: one positioned `TJ` has two complete
  RTL word strings and separate single-code strings for everything else.
  The reference contains `00B5`, as does `dB re 1 µPa`. No phrase
  replacement. Previously the replacement itself read
  `طغض توصلا −12.5 dB re 20 µPa`. Selecting `dB` in PDFium returned the
  whole label and selecting `µPa` returned nothing. Now the individual
  words are selectable. MuPDF inserts a line break after `−`, so a
  search for `−12.5` fails; PDFium finds it. The smaller `س +1 x y`
  shows the same effect. Giving `+1` its own replacement fixes MuPDF
  search but PDFium then returns `x y +1 س`. In the `سلام` variants,
  the complex word needs individual positions and PDFium can move the
  reference ahead of the label.
* A standalone `−12.5` after an RTL label has `ActualText` = `−12.5`
  over its `12.5−` glyphs. For `الزاوية −45°` the glyphs are `°45−`
  and only that value gets `ActualText` = `−45°`. Both readers find
  `−45°`. Neither PDF metadata nor copy order changes the printed label.
* On each math page the only two replacements are `(` and `)`. The
  first part of each assembly has the corresponding `ToUnicode` mapping,
  with no independent character for each extender. Neither reader
  reproduces the two-dimensional math layout as linear text. Both find
  each parenthesis, the first digit and the last digit separately.

## What is actually printed

The table lists selected glyph origins from left to right, in points
on the frozen 480 × 240 pt page. `LRI…PDI` represents the literal
isolate characters in the JSON rows. In the Arabic context, European
digits following Arabic letters resolve to Arabic numbers (UAX #9 W2).
The adjacent degree sign need not share the digits' level.

| Source after the Arabic label | Selected x origins (pt) |
|---|---|
| `−45°` | ° 206.165, 4 212.165, − 227.435 |
| `LRI−45°PDI` | − 206.101, 4 216.155, ° 231.425 |
| `−12.5 °C` | C 177.826, ° 186.205, 1 196.020, − 222.738 |
| `LRI−12.5 °CPDI` | − 177.527, 1 187.582, ° 218.115, C 224.115 |

In the temperature case MuPDF cannot find contiguous `°C` without
isolation; PDFium can. With the whole value isolated, MuPDF finds
`−12.5 °C`, while PDFium drops the controls and reports `C° −12.5`.
Isolating only the unit still leaves the minus sign to the right of
the digits. The English and Chinese output guides include the runnable
whole-value example.

## Batch and visual verification

The 37 rows above are a reproducible subset of 67 pages (65 prose cases,
two formulas). All 67 direct results equalled the source or visible math
sequence, including in a tagged book and separately tagged pages. The
three encodings agreed on each reader's raw output. At `9ce3221d1`,
49 of those prose cases differed on direct decoding. The reader columns
are observations, not expected spellings to reproduce in the writer.

* With both readers, `search_for` / `search(term).get_next()` found
  all 13 complete `dB re 20 µPa` or `dB re 1 µPa` references on the
  single pages and in the book. For the signed examples, pass the MuPDF
  word rectangle expanded by 0.2 pt to PDFium `get_text_bounded`, with
  y converted to PDF coordinates. Each of 24 reference word boxes per
  encoding selected the intended word, allowing boundary spaces. This
  check concerns selection only; the transcripts retain those readers'
  original full-page output.
* The publication glyph IDs and coordinates were identical before and
  after the change. Replaying `cm`, `Do`, `Tm`, `Tf`, `Tj`, `TJ` and
  the embedded `/W` advances gave **zero** origin difference from the
  831 frozen glyphs, for both independent files and the book. Each
  subset outline matched the original glyph with fontTools
  `DecomposingRecordingPen`. There were no extra glyphs.
* Rasterization can differ when a reader accumulates widths within a
  string. For example, the first advance in `درجة` is 536.1328125
  thousandths of an em. At 12 pt the next origin is 254.16796875 pt;
  MuPDF reports 254.16637 pt, consistent with using 536. The maximum
  MuPDF trace difference from frozen coordinates was 0.01655 pt or
  less in both versions. At 4×, gray < 200, ink boundaries agreed
  with outline mode to within one pixel in both readers. Compared to
  `9ce3221d1`, the boundaries were identical in MuPDF; in PDFium four
  pages differed by one pixel. Raster samples were not bit-identical.
* PDF.js 5.4.296 `getTextContent({disableNormalization:true})` gave
  `["ABC","שלום","123"]`, `["س","ال","م"]` for `سلام`, and
  `["درجة","الحرارة","−12.5 °C"]` for the isolated temperature.
  It reported extra control characters for unmapped assembly parts,
  e.g. `["(","\u0002","1","","2","","3","","4",")","\b"]`.
