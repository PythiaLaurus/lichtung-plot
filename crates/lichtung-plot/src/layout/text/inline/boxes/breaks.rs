//! A cut is an outer row index, not a source byte: several macro atoms can
//! have the very same spelling. Preserve the active level for a continuation.
use super::{push, Class, Formula, Id, Kind, Level, Result};
use crate::MathBreaks;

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
            } else if matches!(kind, Kind::Atom { .. }) && automatic(class, policy, previous) {
                pending = Some((i + 1, level));
            }
        }
        previous = Some(class);
    }
    Ok(edges)
}
