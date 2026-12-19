//! Typeset the displayed fragments of frozen runs. Never copy an authored
//! formula, macro, alternative description, layer name or path into TeX.
use std::io::Write;

use kurbo::{Affine, Point};

use super::path::{dimension, matrix, BP};
use crate::{output::PublicationGlyph, Error, Result};

pub(super) fn document(
    src: &mut Vec<u8>,
    map: Affine,
    first: &PublicationGlyph,
    run: &str,
    font_size: f64,
    math: bool,
) -> Result<()> {
    let [a, b, ..] = first.transform.coeffs();
    let scale = a.hypot(b) * BP;
    let [a, b, c, d, tx, ty] = (map * Affine::new(first.transform.coeffs())).as_coeffs();
    matrix(
        src,
        [a / scale, b / scale, c / scale, d / scale],
        Point::new(tx, ty),
    )?;
    let size = dimension(font_size * BP)?;
    write!(
        src,
        r"\pgftext[left,base]{{\color{{lichtungink}}\fontsize{{{size}bp}}{{{size}bp}}\selectfont "
    )?;
    if math {
        write!(src, r"\ensuremath{{")?;
    }
    for ch in run.chars() {
        crate::operation::check()?;
        if math {
            symbol(src, ch)?;
        } else {
            literal(src, ch)?;
        }
    }
    if math {
        write!(src, "}}")?;
    }
    writeln!(src, "}}%")?;
    Ok(())
}

fn literal(src: &mut Vec<u8>, ch: char) -> Result<()> {
    match ch {
        '\\' => write!(src, r"\textbackslash{{}}")?,
        '^' => write!(src, r"\textasciicircum{{}}")?,
        '~' => write!(src, r"\textasciitilde{{}}")?,
        '<' => write!(src, r"\textless{{}}")?,
        '>' => write!(src, r"\textgreater{{}}")?,
        '|' => write!(src, r"\textbar{{}}")?,
        '%' | '#' | '&' | '$' | '_' | '{' | '}' => write!(src, r"\{ch}")?,
        ' ' | '\t' => write!(src, r"\space{{}}")?,
        c if c.is_control() => {
            return Err(Error::Render(
                "text=document cannot represent a control character; use text=outline".into(),
            ))
        }
        _ => write!(src, "{ch}")?,
    }
    Ok(())
}

// The native math shaper can select Unicode Mathematical Italic. Convert
// those variables to the corresponding TeX atoms. Rules and script offsets
// are separate page marks, so the document never lays out the formula anew.
fn symbol(src: &mut Vec<u8>, ch: char) -> Result<()> {
    let offset = |first: char| (u32::from(ch) - u32::from(first)) as usize;
    let ch = match ch {
        '𝐴'..='𝑍' => char::from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZ"[offset('𝐴')]),
        '𝑎'..='𝑧' => char::from(b"abcdefghijklmnopqrstuvwxyz"[offset('𝑎')]),
        'ℎ' => 'h',
        '𝛢'..='𝛺' => "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ"
            .chars()
            .nth(offset('𝛢'))
            .unwrap_or(ch),
        '𝛼'..='𝜔' => "αβγδεζηθικλμνξοπρςστυφχψω"
            .chars()
            .nth(offset('𝛼'))
            .unwrap_or(ch),
        _ => ch,
    };
    let command = match ch {
        'α' => "alpha",
        'β' => "beta",
        'γ' => "gamma",
        'δ' => "delta",
        'ε' => "varepsilon",
        'ϵ' => "epsilon",
        'ζ' => "zeta",
        'η' => "eta",
        'θ' => "theta",
        'ι' => "iota",
        'κ' => "kappa",
        'λ' => "lambda",
        'μ' => "mu",
        'ν' => "nu",
        'ξ' => "xi",
        'π' => "pi",
        'ρ' => "rho",
        'σ' => "sigma",
        'ς' => "varsigma",
        'τ' => "tau",
        'υ' => "upsilon",
        'φ' => "varphi",
        'ϕ' => "phi",
        'χ' => "chi",
        'ψ' => "psi",
        'ω' => "omega",
        'Γ' => "Gamma",
        'Δ' => "Delta",
        'Θ' => "Theta",
        'Λ' => "Lambda",
        'Ξ' => "Xi",
        'Π' => "Pi",
        'Σ' => "Sigma",
        'Υ' => "Upsilon",
        'Φ' => "Phi",
        'Ψ' => "Psi",
        'Ω' => "Omega",
        '∞' => "infty",
        '∑' => "sum",
        '∏' => "prod",
        '∫' => "int",
        '≤' => "leq",
        '≥' => "geq",
        '≠' => "neq",
        '±' => "pm",
        '×' => "times",
        '⋅' => "cdot",
        '÷' => "div",
        '∂' => "partial",
        '∇' => "nabla",
        '→' => "to",
        '≈' => "approx",
        '−' => {
            write!(src, "-")?;
            return Ok(());
        }
        c if c.is_ascii_alphanumeric() || "+-=()[],./:;!<>|".contains(c) => {
            write!(src, "{ch}")?;
            return Ok(());
        }
        _ => {
            write!(src, r"\hbox{{")?;
            literal(src, ch)?;
            write!(src, "}}")?;
            return Ok(());
        }
    };
    write!(src, r"\{command}{{}}")?;
    Ok(())
}
