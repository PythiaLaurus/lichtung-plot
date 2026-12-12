//! A cut is an outer row index, not a source byte: several macro atoms can
//! have the very same spelling. Preserve the active level for a continuation.
use super::{push, Class, Formula, Id, Kind, Level, Result};
use crate::MathBreaks;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub item: usize,
    pub level: Level,
    pub right: Id,
}

/// Width attribution for the paragraph's proposals. A merged shaping group
/// can straddle explicit opportunities; only actual line ends split it.
pub(super) struct Contribution {
    pub slot: usize,
    pub piece: usize,
    pub inside: Vec<Id>,
}

// Plain bars have no separate opening and closing classes. Retire cuts
// between a matched pair, without swallowing the tail after a lone bar.
// The relation symbols ∣ and ∥ keep their parsed relation class.
fn bar(tree: &Formula, mut id: Id) -> Option<usize> {
    loop {
        match &tree.nodes[id].kind {
            Kind::Scripts { base, .. } | Kind::UnderOver { base, .. } => id = *base,
            Kind::Atom {
                text,
                class: Class::Ordinary,
            } if text == "|" => return Some(0),
            Kind::Atom {
                text,
                class: Class::Ordinary,
            } if text == "‖" => return Some(1),
            _ => return None,
        }
    }
}

fn automatic(class: Class, policy: MathBreaks, previous: Option<Class>) -> bool {
    let enabled = match policy {
        MathBreaks::Explicit => false,
        MathBreaks::Relations => class == Class::Relation,
        MathBreaks::Binary => class == Class::Binary,
        MathBreaks::RelationsAndBinary => matches!(class, Class::Binary | Class::Relation),
    };
    enabled
        && matches!(
            previous,
            Some(Class::Variable | Class::Number | Class::Text | Class::Ordinary | Class::Close)
        )
}

pub(super) fn edges(
    tree: &Formula,
    classes: &[Option<Class>],
    mut level: Level,
    policy: MathBreaks,
) -> Result<Vec<Edge>> {
    let mut edges = Vec::new();
    let Kind::Row(items) = &tree.nodes[tree.root].kind else {
        return Ok(edges);
    };
    let mut depth = 0usize;
    let mut open_bars = [None; 2];
    let mut previous = None;
    let mut pending = None;
    let mut explicit = false;
    for (i, &id) in items.iter().enumerate() {
        crate::operation::check()?;
        let kind = &tree.nodes[id].kind;
        match kind {
            Kind::AllowBreak => {
                if depth == 0 && previous.is_some() {
                    pending.get_or_insert((i + 1, level));
                    explicit = true;
                }
                continue;
            }
            Kind::Style(next) => {
                level = *next;
                continue;
            }
            Kind::Space(_) => continue,
            _ => {}
        }
        let Some(class) = classes[id] else { continue };
        if let Some((item, at_cut)) = pending.take() {
            if explicit
                || !matches!(
                    class,
                    Class::Close | Class::Punctuation | Class::Relation | Class::Binary
                )
            {
                push(
                    &mut edges,
                    Edge {
                        item,
                        level: at_cut,
                        right: id,
                    },
                )?;
            }
            explicit = false;
        }
        // Bare parentheses and brackets (including a scripted closing
        // delimiter) also protect a function's arguments. Structural
        // fences, groups, scripts and grids are already single row items.
        match class {
            Class::Open => depth += 1,
            Class::Close => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            if let Some(which) = bar(tree, id) {
                if let Some(start) = open_bars[which].take() {
                    edges.truncate(start);
                } else {
                    open_bars[which] = Some(edges.len());
                }
            } else if let Kind::Atom { text, .. } = kind {
                // The implicit opportunity is immediately after the operator
                // scalar. Never move it past an attached accent or selector.
                if automatic(class, policy, previous)
                    && text
                        .graphemes(true)
                        .next()
                        .is_some_and(|g| g.chars().nth(1).is_none())
                {
                    pending = Some((i + 1, level));
                }
            }
        }
        previous = Some(class);
    }
    retain_grapheme_edges(tree, items, &mut edges)?;
    Ok(edges)
}

// Paragraph analysis only sees U+FFFC pieces. Intersect cuts with UAX #29
// before creating those pieces, on the expanded row without layout commands.
// Keep the entire scalar context (e.g. RI parity, Indic linkers, emoji ZWJ).
fn retain_grapheme_edges(tree: &Formula, items: &[Id], edges: &mut Vec<Edge>) -> Result<()> {
    if edges.is_empty() {
        return Ok(());
    }
    let mut display = String::new();
    let mut offsets = Vec::new();
    let mut work = Vec::new();
    for (i, &item) in items.iter().enumerate() {
        push(&mut work, item)?;
        while let Some(id) = work.pop() {
            crate::operation::check()?;
            let value = match &tree.nodes[id].kind {
                Kind::Atom { text, .. } => text.as_str(),
                Kind::Style(_) | Kind::AllowBreak | Kind::Space(_) => continue,
                Kind::Row(children) => {
                    for &child in children.iter().rev() {
                        push(&mut work, child)?;
                    }
                    continue;
                }
                Kind::Alphabet { body, .. }
                | Kind::Scripts { base: body, .. }
                | Kind::UnderOver { base: body, .. } => {
                    push(&mut work, *body)?;
                    continue;
                }
                // A two-dimensional box is one base in the surrounding row.
                _ => "\u{fffc}",
            };
            display
                .try_reserve(value.len())
                .map_err(|_| super::TextPlanError::Allocation("math grapheme context"))?;
            display.push_str(value);
        }
        if edges
            .get(offsets.len())
            .is_some_and(|edge| edge.item == i + 1)
        {
            push(&mut offsets, display.len())?;
        }
    }

    // Both inputs are ordered. A single forward segmentation pass also
    // avoids re-scanning arbitrarily long prefixes at successive cuts.
    let mut boundaries = display
        .grapheme_indices(true)
        .map(|(start, _)| start)
        .peekable();
    let mut kept = 0;
    for (i, offset) in offsets.into_iter().enumerate() {
        crate::operation::check()?;
        while boundaries.next_if(|&b| b < offset).is_some() {
            crate::operation::check()?;
        }
        if offset != 0 && boundaries.peek() == Some(&offset) {
            edges[kept] = edges[i];
            kept += 1;
        }
    }
    edges.truncate(kept);
    Ok(())
}

#[test]
fn outer_cuts_use_full_unicode_context_without_needing_font_coverage() -> Result<()> {
    for (source, expected) in [
        ("🇦\\allowbreak 🇧", 0),
        ("🇦🇧\\allowbreak 🇨", 1),
        ("👩\u{200d}\\allowbreak 🔬", 0),
        ("👩\\allowbreak 🏽", 0),
        ("ᄀ\\allowbreak ᅡ", 0),
        ("क्\\allowbreak क", 0),
        ("1\\allowbreak\\scriptstyle \u{301}2", 0),
        ("1\\allowbreak {\\allowbreak \u{301}}2", 0),
        ("1\\allowbreak \\mathrm{\u{fe00}}2", 0),
        ("1\\allowbreak \u{200c}2", 0),
        ("1\\allowbreak \u{200d}2", 0),
        ("1+\\allowbreak \u{fe00}2", 0),
        ("1+\u{fe00}\\allowbreak 2", 1),
        ("1+\u{0301}2=\u{0308}3", 0),
        ("1+\\allowbreak \u{200d}2=3", 1),
        (r"f\allowbreak i", 1),
    ] {
        let tree = crate::text::math::parse(source, &[])?;
        let classes = super::prepare::classify(&tree)?;
        let cuts = edges(
            &tree,
            &classes,
            Level::Inline,
            MathBreaks::RelationsAndBinary,
        )?;
        assert_eq!(cuts.len(), expected, "{source:?}");
    }
    Ok(())
}
