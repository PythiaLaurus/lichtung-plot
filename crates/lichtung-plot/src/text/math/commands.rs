//! Native command vocabulary, version 1. A control word is matched as a
//! whole token. The same scalar classification applies to literal Unicode.

use super::{Accent, Alphabet, Class, Length, Level, Limits, Overlay};

fn greek(name: &str) -> Option<char> {
    Some(match name {
        "alpha" => 'α',
        "beta" => 'β',
        "gamma" => 'γ',
        "delta" => 'δ',
        "epsilon" => 'ϵ',
        "varepsilon" => 'ε',
        "zeta" => 'ζ',
        "eta" => 'η',
        "theta" => 'θ',
        "vartheta" => 'ϑ',
        "iota" => 'ι',
        "kappa" => 'κ',
        "varkappa" => 'ϰ',
        "lambda" => 'λ',
        "mu" => 'μ',
        "nu" => 'ν',
        "xi" => 'ξ',
        "omicron" => 'ο',
        "pi" => 'π',
        "varpi" => 'ϖ',
        "rho" => 'ρ',
        "varrho" => 'ϱ',
        "sigma" => 'σ',
        "varsigma" => 'ς',
        "tau" => 'τ',
        "upsilon" => 'υ',
        "phi" => 'ϕ',
        "varphi" => 'φ',
        "chi" => 'χ',
        "psi" => 'ψ',
        "omega" => 'ω',
        "Alpha" => 'Α',
        "Beta" => 'Β',
        "Gamma" => 'Γ',
        "Delta" => 'Δ',
        "Epsilon" => 'Ε',
        "Zeta" => 'Ζ',
        "Eta" => 'Η',
        "Theta" => 'Θ',
        "Iota" => 'Ι',
        "Kappa" => 'Κ',
        "Lambda" => 'Λ',
        "Mu" => 'Μ',
        "Nu" => 'Ν',
        "Xi" => 'Ξ',
        "Omicron" => 'Ο',
        "Pi" => 'Π',
        "Rho" => 'Ρ',
        "Sigma" => 'Σ',
        "Tau" => 'Τ',
        "Upsilon" => 'Υ',
        "Phi" => 'Φ',
        "Chi" => 'Χ',
        "Psi" => 'Ψ',
        "Omega" => 'Ω',
        _ => return None,
    })
}

fn relations(name: &str) -> Option<char> {
    Some(match name {
        "leftarrow" | "gets" => '←',
        "rightarrow" | "to" => '→',
        "leftrightarrow" => '↔',
        "Leftarrow" | "impliedby" => '⇐',
        "Rightarrow" | "implies" => '⇒',
        "Leftrightarrow" | "iff" => '⇔',
        "uparrow" => '↑',
        "downarrow" => '↓',
        "updownarrow" => '↕',
        "Uparrow" => '⇑',
        "Downarrow" => '⇓',
        "Updownarrow" => '⇕',
        "nearrow" => '↗',
        "searrow" => '↘',
        "swarrow" => '↙',
        "nwarrow" => '↖',
        "mapsto" => '↦',
        "longmapsto" => '⟼',
        "hookleftarrow" => '↩',
        "hookrightarrow" => '↪',
        "longleftarrow" => '⟵',
        "longrightarrow" => '⟶',
        "longleftrightarrow" => '⟷',
        "Longleftarrow" => '⟸',
        "Longrightarrow" => '⟹',
        "Longleftrightarrow" => '⟺',
        "leftharpoonup" => '↼',
        "leftharpoondown" => '↽',
        "rightharpoonup" => '⇀',
        "rightharpoondown" => '⇁',
        "rightleftharpoons" => '⇌',
        "leftrightharpoons" => '⇋',
        "leadsto" => '⇝',
        "forall" => '∀',
        "exists" => '∃',
        "nexists" => '∄',
        "neg" | "lnot" => '¬',
        "emptyset" | "varnothing" => '∅',
        "in" => '∈',
        "notin" => '∉',
        "ni" | "owns" => '∋',
        "subset" => '⊂',
        "supset" => '⊃',
        "subseteq" => '⊆',
        "supseteq" => '⊇',
        "nsubseteq" => '⊈',
        "nsupseteq" => '⊉',
        "subsetneq" => '⊊',
        "supsetneq" => '⊋',
        "sqsubset" => '⊏',
        "sqsupset" => '⊐',
        "sqsubseteq" => '⊑',
        "sqsupseteq" => '⊒',
        "cap" => '∩',
        "cup" => '∪',
        "sqcap" => '⊓',
        "sqcup" => '⊔',
        "uplus" => '⊎',
        "setminus" | "smallsetminus" => '∖',
        "land" | "wedge" => '∧',
        "lor" | "vee" => '∨',
        "le" | "leq" => '≤',
        "ge" | "geq" => '≥',
        "ne" | "neq" => '≠',
        "lt" => '<',
        "gt" => '>',
        "ll" => '≪',
        "gg" => '≫',
        "equiv" => '≡',
        "approx" => '≈',
        "sim" => '∼',
        "simeq" => '≃',
        "cong" => '≅',
        "asymp" => '≍',
        "propto" => '∝',
        "prec" => '≺',
        "succ" => '≻',
        "preceq" => '⪯',
        "succeq" => '⪰',
        "parallel" => '∥',
        "nparallel" => '∦',
        "perp" | "bot" => '⊥',
        "top" => '⊤',
        "mid" => '∣',
        "nmid" => '∤',
        "models" => '⊨',
        "vdash" => '⊢',
        "dashv" => '⊣',
        "doteq" => '≐',
        "triangleq" => '≜',
        "bowtie" => '⋈',
        _ => return None,
    })
}

fn operators(name: &str) -> Option<char> {
    Some(match name {
        "pm" => '±',
        "mp" => '∓',
        "times" => '×',
        "div" => '÷',
        "cdot" => '⋅',
        "circ" => '∘',
        "ast" => '∗',
        "star" => '⋆',
        "bullet" => '∙',
        "diamond" => '⋄',
        "oplus" => '⊕',
        "ominus" => '⊖',
        "otimes" => '⊗',
        "oslash" => '⊘',
        "odot" => '⊙',
        "bigcirc" => '◯',
        "wr" => '≀',
        "amalg" => '⨿',
        "triangleleft" => '◁',
        "triangleright" => '▷',
        "sum" => '∑',
        "prod" => '∏',
        "coprod" => '∐',
        "int" => '∫',
        "iint" => '∬',
        "iiint" => '∭',
        "oint" => '∮',
        "oiint" => '∯',
        "oiiint" => '∰',
        "bigcup" => '⋃',
        "bigcap" => '⋂',
        "bigvee" => '⋁',
        "bigwedge" => '⋀',
        "bigoplus" => '⨁',
        "bigotimes" => '⨂',
        "bigodot" => '⨀',
        "biguplus" => '⨄',
        "bigsqcup" => '⨆',
        _ => return None,
    })
}

pub(super) fn symbol(name: &str) -> Option<char> {
    Some(match name {
        "vert" | "lvert" | "rvert" => '|',
        "infty" => '∞',
        "partial" => '∂',
        "nabla" => '∇',
        "hbar" => 'ℏ',
        "ell" => 'ℓ',
        "wp" => '℘',
        "Re" => 'ℜ',
        "Im" => 'ℑ',
        "aleph" => 'ℵ',
        "beth" => 'ℶ',
        "gimel" => 'ℷ',
        "daleth" => 'ℸ',
        "imath" => 'ı',
        "jmath" => 'ȷ',
        "prime" => '′',
        "angle" => '∠',
        "measuredangle" => '∡',
        "triangle" => '△',
        "square" | "Box" => '□',
        "Diamond" => '◇',
        "therefore" => '∴',
        "because" => '∵',
        "degree" => '°',
        "dagger" => '†',
        "ddagger" => '‡',
        "ldots" | "dots" => '…',
        "cdots" => '⋯',
        "vdots" => '⋮',
        "ddots" => '⋱',
        "colon" => ':',
        "flat" => '♭',
        "natural" => '♮',
        "sharp" => '♯',
        "langle" => '⟨',
        "rangle" => '⟩',
        "lbrace" | "{" => '{',
        "rbrace" | "}" => '}',
        "lbrack" => '[',
        "rbrack" => ']',
        "lparen" => '(',
        "rparen" => ')',
        "lfloor" => '⌊',
        "rfloor" => '⌋',
        "lceil" => '⌈',
        "rceil" => '⌉',
        "|" | "Vert" | "lVert" | "rVert" => '‖',
        "backslash" => '\\',
        "%" => '%',
        "$" => '$',
        "&" => '&',
        "#" => '#',
        "_" => '_',
        _ => {
            return greek(name)
                .or_else(|| relations(name))
                .or_else(|| operators(name))
        }
    })
}

pub(super) fn delimiter(token: &str) -> Option<char> {
    let c = if let Some(name) = token.strip_prefix('\\') {
        symbol(name)?
    } else {
        token.chars().next()?
    };
    Some(match c {
        '<' => '⟨',
        '>' => '⟩',
        '(' | ')' | '[' | ']' | '{' | '}' | '⟨' | '⟩' | '⌊' | '⌋' | '⌈' | '⌉' | '|' | '‖' | '∥'
        | '∣' | '/' | '\\' | '↑' | '↓' | '↕' | '⇑' | '⇓' | '⇕' => c,
        _ => return None,
    })
}

pub(super) fn classify(c: char, prefix: bool) -> Class {
    match c {
        '∫' | '∬' | '∭' | '∮' | '∯' | '∰' => Class::Operator(Limits::Side),
        '∑' | '∏' | '∐' | '⋃' | '⋂' | '⋁' | '⋀' | '⨁' | '⨂' | '⨀' | '⨄' | '⨆' => {
            Class::Operator(Limits::Display)
        }
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => Class::Open,
        ')' | ']' | '}' | '⟩' | '⌋' | '⌉' => Class::Close,
        ',' | ';' | ':' => Class::Punctuation,
        '+' | '−' | '-' | '±' | '∓' if prefix => Class::Unary,
        '+' | '−' | '-' | '±' | '∓' | '*' | '/' | '×' | '÷' | '⋅' | '∘' | '∗' | '⋆' | '∙' | '⋄'
        | '⊕' | '⊖' | '⊗' | '⊘' | '⊙' | '◯' | '≀' | '⨿' | '◁' | '▷' | '∩' | '∪' | '⊓' | '⊔'
        | '⊎' | '∖' | '∧' | '∨' => Class::Binary,
        '='
        | '<'
        | '>'
        | '←'..='⇿'
        | '⟵'..='⟿'
        | '∈'
        | '∉'
        | '∋'
        | '⊂'..='⊋'
        | '⊏'..='⊒'
        | '≤'
        | '≥'
        | '≠'
        | '≪'
        | '≫'
        | '≡'
        | '≈'
        | '∼'
        | '≃'
        | '≅'
        | '≍'
        | '∝'
        | '≺'
        | '≻'
        | '⪯'
        | '⪰'
        | '∥'
        | '∦'
        | '⊥'
        | '∣'
        | '∤'
        | '⊨'
        | '⊢'
        | '⊣'
        | '≐'
        | '≜'
        | '⋈' => Class::Relation,
        _ if c.is_numeric() => Class::Number,
        _ if c.is_alphabetic() => Class::Variable,
        _ => Class::Ordinary,
    }
}

pub(super) fn function(name: &str) -> Option<Limits> {
    Some(match name {
        "lim" | "liminf" | "limsup" | "sup" | "inf" | "max" | "min" | "det" | "gcd" | "Pr"
        | "argmin" | "argmax" => Limits::Display,
        "arccos" | "arcsin" | "arctan" | "arg" | "cos" | "cosh" | "cot" | "coth" | "csc"
        | "deg" | "dim" | "exp" | "hom" | "ker" | "lg" | "ln" | "log" | "sec" | "sin" | "sinh"
        | "tan" | "tanh" | "mod" | "sgn" | "erf" => Limits::Side,
        _ => return None,
    })
}

pub(super) fn alphabet(name: &str) -> Option<Alphabet> {
    Some(match name {
        "mathrm" => Alphabet::Roman,
        "mathit" => Alphabet::Italic,
        "mathbf" => Alphabet::Bold,
        "boldsymbol" => Alphabet::BoldSymbol,
        "mathbfit" => Alphabet::BoldItalic,
        "mathsf" => Alphabet::Sans,
        "mathtt" => Alphabet::Mono,
        "mathcal" => Alphabet::Calligraphic,
        "mathscr" => Alphabet::Script,
        "mathbb" => Alphabet::DoubleStruck,
        "mathfrak" => Alphabet::Fraktur,
        _ => return None,
    })
}

pub(super) fn level(name: &str) -> Option<Level> {
    Some(match name {
        "displaystyle" => Level::Display,
        "textstyle" => Level::Inline,
        "scriptstyle" => Level::Script,
        "scriptscriptstyle" => Level::ScriptScript,
        _ => return None,
    })
}

pub(super) fn space(name: &str) -> Option<Length> {
    Some(match name {
        "," | "thinspace" => Length::Mu(3.),
        ":" | ">" | "medspace" => Length::Mu(4.),
        ";" | "thickspace" => Length::Mu(5.),
        "!" | "negthinspace" => Length::Mu(-3.),
        " " => Length::Mu(6.),
        "enspace" => Length::Em(0.5),
        "quad" => Length::Em(1.),
        "qquad" => Length::Em(2.),
        _ => return None,
    })
}

pub(super) fn length(text: &str, signed: bool) -> Option<Length> {
    let text = text.trim();
    let split = text.find(char::is_alphabetic).unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let n: f64 = number.trim_end().parse().ok()?;
    if !n.is_finite() || (!signed && n < 0.) {
        return None;
    }
    Some(match unit {
        "" | "em" => Length::Em(n),
        "mu" => Length::Mu(n),
        "pt" => Length::Pt(n),
        "bp" => Length::Bp(n),
        _ => return None,
    })
}

pub(super) fn accent(name: &str) -> Option<Accent> {
    Some(match name {
        "hat" | "^" => Accent::Short('ˆ'),
        "tilde" | "~" => Accent::Short('˜'),
        "bar" => Accent::Short('¯'),
        "vec" => Accent::Short('→'),
        "acute" | "'" => Accent::Short('´'),
        "grave" | "`" => Accent::Short('`'),
        "dot" | "." => Accent::Short('˙'),
        "ddot" | "\"" => Accent::Short('¨'),
        "dddot" => Accent::Short('\u{20db}'),
        "ddddot" => Accent::Short('\u{20dc}'),
        "breve" => Accent::Short('˘'),
        "check" => Accent::Short('ˇ'),
        "mathring" | "ring" => Accent::Short('˚'),
        "widehat" => Accent::Wide('ˆ'),
        "widetilde" => Accent::Wide('˜'),
        "widebar" => Accent::Wide('¯'),
        "overrightarrow" | "widevec" => Accent::Wide('→'),
        "overleftarrow" => Accent::Wide('←'),
        "overleftrightarrow" => Accent::Wide('↔'),
        "overline" => Accent::Overline,
        "underline" => Accent::Underline,
        "overbrace" => Accent::Overbrace,
        "underbrace" => Accent::Underbrace,
        _ => return None,
    })
}

pub(super) fn overlay(name: &str) -> Option<Overlay> {
    Some(match name {
        "phantom" => Overlay::Phantom,
        "llap" => Overlay::LeftLap,
        "rlap" => Overlay::RightLap,
        _ => return None,
    })
}
