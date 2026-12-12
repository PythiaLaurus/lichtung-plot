use std::fs;

use super::{diagnostics, LocalLatexError, Tool};

// Write exact scaled points. Use primitive shipout so LaTeX page furniture
// and hooks cannot move the pen. The XDV one-inch offsets put the baseline
// at (72, 72) bp in the two-inch PDF coordinate frame, regardless of depth.
const DOCUMENT: &str = r"\documentclass[10pt]{article}
%PREAMBLE%
\begin{document}
\tracinglostchars=3
\newbox\LichtungBox
\setbox\LichtungBox=\hbox{$
%SOURCE%
$}
\ifnum\mag=1000\else\errmessage{Unsupported TeX magnification}\fi
\typeout{LichtungSP:\number\wd\LichtungBox,\number\ht\LichtungBox,\number\dp\LichtungBox}
\tracingoutput=1\showboxbreadth=2147483647\showboxdepth=2147483647
\hoffset=0pt\voffset=-\ht\LichtungBox
\csname tex_shipout:D\endcsname\hbox{\special{papersize=144bp,144bp}\box\LichtungBox}
\end{document}
";

pub(super) fn compile(
    tool: &Tool,
    preamble: &str,
    source: &str,
) -> Result<[f64; 3], LocalLatexError> {
    let doc = DOCUMENT
        .replacen("%SOURCE%", source.trim_matches(['\r', '\n']), 1)
        .replacen("%PREAMBLE%", preamble, 1);
    fs::write(tool.dir.join("formula.tex"), doc)?;
    let output = tool.run(&[
        "--only-cached",
        "--untrusted",
        "--color",
        "never",
        "--keep-logs",
        "--reruns",
        "0",
        "formula.tex",
    ])?;
    let raw = fs::read(tool.dir.join("formula.log"));
    let log = String::from_utf8_lossy(raw.as_deref().unwrap_or_default());
    // XeTeX sometimes reports only "halted" to stderr (e.g. missing
    // characters). Conversely xdvipdfmx may skip a special with exit code 0.
    let mut problem = log
        .lines()
        .skip_while(|line| {
            !line.starts_with('!')
                && !line.contains("Missing character:")
                && !line.contains("Warning:")
        })
        .peekable();
    if !output.status.success() || problem.peek().is_some() {
        // Include the following TeX source context (e.g. the undefined macro).
        let context = problem.take(5).collect::<Vec<_>>().join("\n");
        return Err(tool.error(format!(
            "offline TeX compilation: {}\n{context}",
            diagnostics(&output),
        )));
    }
    if let Err(err) = &raw {
        return Err(tool.error(format!("cannot read formula.log: {err}")));
    }
    validate_shipout(tool, &log, &output)?;
    metrics(tool, &log)
}

fn validate_shipout(
    tool: &Tool,
    log: &str,
    output: &std::process::Output,
) -> Result<(), LocalLatexError> {
    let pages = log
        .lines()
        .find(|line| line.starts_with("Output written on formula.xdv"));
    if !pages.is_some_and(|line| line.contains("(1 page,")) {
        return Err(tool.error(format!(
            "expected one TeX page; {}",
            pages.unwrap_or("no page record")
        )));
    }
    // A raw PDF transform or injected page dictionary could put marks
    // outside even the entire XDV coordinate domain. Audit the actual
    // shipped box, including specials introduced by packages and macros.
    let mut specials = log
        .lines()
        .filter_map(|line| line.trim_start_matches('.').strip_prefix(r"\special{"));
    if specials.next() != Some("papersize=144bp,144bp}") {
        return Err(tool.error("missing or changed shipout coordinate frame"));
    }
    if let Some(special) = specials.find(|s| !s.starts_with("color push ") && *s != "color pop}") {
        return Err(tool.error(format!(
            "unsupported special {{{special}\n{}",
            diagnostics(output)
        )));
    }
    // Tracing shipout itself produces this generic notice in Tectonic.
    // All specific engine and converter warnings are fatal.
    if String::from_utf8_lossy(&output.stderr).lines().any(|line| {
        line != "warning: warnings were issued by the TeX engine; use --print and/or --keep-logs for details."
    }) {
        return Err(tool.error(format!("TeX/PDF conversion: {}", diagnostics(output))));
    }
    Ok(())
}

fn metrics(tool: &Tool, log: &str) -> Result<[f64; 3], LocalLatexError> {
    let mut records = log
        .lines()
        .filter_map(|line| line.strip_prefix("LichtungSP:"));
    let Some(record) = records.next().filter(|_| records.next().is_none()) else {
        return Err(tool.error("missing or ambiguous TeX box metrics"));
    };
    let invalid = || tool.error(format!("invalid TeX box metrics (scaled points): {record}"));
    let mut fields = record.split(',');
    let mut metrics = [0.; 3];
    for value in &mut metrics {
        let sp = fields
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|sp| *sp < 1 << 30)
            .ok_or_else(invalid)?;
        *value = f64::from(sp) / 65_536.;
    }
    if fields.next().is_some() {
        return Err(invalid());
    }
    Ok(metrics)
}
