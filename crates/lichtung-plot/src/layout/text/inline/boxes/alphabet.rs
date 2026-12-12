//! Mathematical Alphanumeric Symbols, including the holes whose characters
//! already existed in Letterlike Symbols. Never substitute a lookalike.

use super::{Alphabet, Class, FontStyle, PreparedFontEnvironment, Result, Style, TextWeight};
use crate::Error;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

// Unicode 16.0 DerivedCoreProperties.txt: Math in Greek and Coptic,
// Letterlike Symbols, Mathematical Alphanumeric Symbols and Arabic
// Mathematical Alphabetic Symbols. Include the variant pi symbol (ϖ)
// alongside the other Greek variants. Ordinary Greek letters are variables.
fn encoded_math_symbol(c: char) -> bool {
    match c {
        'ϐ'..='ϒ'
        | 'ϕ'..='ϖ'
        | 'ϰ'..='ϱ'
        | 'ϴ'..='϶'
        | 'ℂ'
        | 'ℇ'
        | 'ℊ'..='ℓ'
        | 'ℕ'
        | '℘'..='ℝ'
        | 'ℤ'
        | 'ℨ'..='℩'
        | 'ℬ'..='ℭ'
        | 'ℯ'..='ℱ'
        | 'ℳ'..='ℸ'
        | 'ℼ'..='ⅉ'
        | '⅋' => true,
        '\u{1d400}'..='\u{1d7ff}' | '\u{1ee00}'..='\u{1eeff}' => {
            c.general_category() != GeneralCategory::Unassigned
        }
        _ => false,
    }
}

fn mathematical(c: char, alphabet: Alphabet) -> Option<char> {
    use Alphabet::{
        Bold, BoldItalic, BoldSymbol, Calligraphic, DoubleStruck, Fraktur, Italic, Mono, Roman,
        Sans, Script,
    };
    let exception = match (alphabet, c) {
        (Italic, 'h') => 'ℎ',
        (Italic, 'ı') => '𝚤',
        (Italic, 'ȷ') => '𝚥',
        (DoubleStruck, 'C') => 'ℂ',
        (DoubleStruck, 'H') => 'ℍ',
        (DoubleStruck, 'N') => 'ℕ',
        (DoubleStruck, 'P') => 'ℙ',
        (DoubleStruck, 'Q') => 'ℚ',
        (DoubleStruck, 'R') => 'ℝ',
        (DoubleStruck, 'Z') => 'ℤ',
        (DoubleStruck, 'Γ') => 'ℾ',
        (DoubleStruck, 'γ') => 'ℽ',
        (DoubleStruck, 'Π') => 'ℿ',
        (DoubleStruck, 'π') => 'ℼ',
        (DoubleStruck, '∑') => '⅀',
        (Fraktur, 'C') => 'ℭ',
        (Fraktur, 'H') => 'ℌ',
        (Fraktur, 'I') => 'ℑ',
        (Fraktur, 'R') => 'ℜ',
        (Fraktur, 'Z') => 'ℨ',
        (Calligraphic | Script, 'B') => 'ℬ',
        (Calligraphic | Script, 'E') => 'ℰ',
        (Calligraphic | Script, 'F') => 'ℱ',
        (Calligraphic | Script, 'H') => 'ℋ',
        (Calligraphic | Script, 'I') => 'ℐ',
        (Calligraphic | Script, 'L') => 'ℒ',
        (Calligraphic | Script, 'M') => 'ℳ',
        (Calligraphic | Script, 'R') => 'ℛ',
        (Calligraphic | Script, 'e') => 'ℯ',
        (Calligraphic | Script, 'g') => 'ℊ',
        (Calligraphic | Script, 'o') => 'ℴ',
        _ => {
            let (latin, digits, greek) = match alphabet {
                Roman => return Some(c),
                Italic => (0x1d434, 0, 0x1d6e2),
                Bold => (0x1d400, 0x1d7ce, 0x1d6a8),
                BoldItalic | BoldSymbol => (0x1d468, 0x1d7ce, 0x1d71c),
                DoubleStruck => (0x1d538, 0x1d7d8, 0),
                Fraktur => (0x1d504, 0, 0),
                Calligraphic | Script => (0x1d49c, 0, 0),
                Sans => (0x1d5a0, 0x1d7e2, 0),
                Mono => (0x1d670, 0x1d7f6, 0),
            };
            let offset = match c {
                'A'..='Z' => latin + (c as u32 - 'A' as u32),
                'a'..='z' => latin + 26 + (c as u32 - 'a' as u32),
                '0'..='9' if digits != 0 => digits + (c as u32 - '0' as u32),
                _ if greek != 0 => {
                    let index = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡϴΣΤΥΦΧΨΩ∇αβγδεζηθικλμνξοπρςστυφχψω∂ϵϑϰϕϱϖ"
                        .chars()
                        .position(|s| s == c)?;
                    greek + u32::try_from(index).ok()?
                }
                _ => return None,
            };
            return char::from_u32(offset);
        }
    };
    Some(exception)
}

pub(super) fn select(
    env: &PreparedFontEnvironment,
    parent: &Style,
    class: Class,
    alphabet: Option<Alphabet>,
    c: char,
) -> Result<(char, Style)> {
    let mut style = parent.math_reference();
    if class == Class::Text && alphabet.is_none() {
        return Ok((c, parent.clone()));
    }
    // The scalar itself already specifies the glyph. Do not apply the
    // implicit variable italic (including a second Unicode mapping).
    if alphabet.is_none() && encoded_math_symbol(c) {
        return Ok((c, style));
    }
    let default = match (class, parent.weight, parent.slant) {
        (Class::Variable, TextWeight::Bold, _) => Alphabet::BoldItalic,
        (Class::Variable, _, _) => Alphabet::Italic,
        (Class::Number, TextWeight::Bold, _) => Alphabet::Bold,
        _ => Alphabet::Roman,
    };
    let explicit = alphabet.is_some();
    let alphabet = alphabet.unwrap_or(default);
    if alphabet == Alphabet::Roman {
        return Ok((c, style));
    }
    if let Some(mapped) = mathematical(c, alphabet) {
        if !matches!(
            alphabet,
            Alphabet::Italic | Alphabet::Bold | Alphabet::BoldItalic | Alphabet::BoldSymbol
        ) {
            return Ok((mapped, style));
        }
        // Select the Unicode spelling if the actual admitted stack has it.
        // Otherwise a genuine native slant/weight is a faithful alternative.
        let pair = env
            .prepared_pair(&style.stack, style.request())?
            .ok_or(super::TextPlanError::MissingPreparedPair)?;
        for face in pair.provenance.candidates {
            if env.inspect_face(face, |font| {
                font.glyph_index(mapped).is_some_and(|gid| gid.0 != 0)
            })? {
                return Ok((mapped, style));
            }
        }
    } else if matches!(
        alphabet,
        Alphabet::DoubleStruck
            | Alphabet::Fraktur
            | Alphabet::Script
            | Alphabet::Calligraphic
            | Alphabet::Mono
            | Alphabet::Sans
    ) && c.is_alphanumeric()
    {
        return Err(Error::Render(
            format!("no {alphabet:?} mathematical character for {c:?}").into(),
        )
        .into());
    } else if alphabet == Alphabet::BoldSymbol && !c.is_alphanumeric() && !c.is_whitespace() {
        style.weight = TextWeight::Bold;
        style.native_alphabet = Some(alphabet);
        return Ok((c, style));
    } else if !c.is_alphabetic() || encoded_math_symbol(c) {
        return Ok((c, style));
    }
    if matches!(
        alphabet,
        Alphabet::Italic | Alphabet::BoldItalic | Alphabet::BoldSymbol
    ) && !c.is_numeric()
    {
        style.slant = if parent.slant == FontStyle::Oblique {
            FontStyle::Oblique
        } else {
            FontStyle::Italic
        };
    }
    if matches!(
        alphabet,
        Alphabet::Bold | Alphabet::BoldItalic | Alphabet::BoldSymbol
    ) {
        style.weight = TextWeight::Bold;
        style.native_alphabet = explicit.then_some(alphabet);
    }
    Ok((c, style))
}
