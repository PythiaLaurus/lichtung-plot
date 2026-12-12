//! Typed declaration payloads prevent invalid script arity.

use super::{math, TextRunStyle};
use crate::{operation, Error, Result};
use std::{
    fmt,
    ops::{Deref, DerefMut},
    sync::{Arc, OnceLock},
};

pub(super) fn push<T>(items: &mut Vec<T>, item: T) -> Result<()> {
    items
        .try_reserve(1)
        .map_err(|e| Error::Render(format!("text run storage: {e}").into()))?;
    items.push(item);
    Ok(())
}

/// Explicit input grammar. Ordinary strings never request a parser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSyntax {
    /// One formula body, without delimiters.
    Math,
    /// Literal text with dollar-delimited formulas.
    Mathtext,
    /// One Presentation MathML expression.
    Mathml,
    /// Static inline Markdown.
    Markdown,
    /// Static HTML fragments.
    Html,
}

impl TextSyntax {
    /// Stable diagnostic name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Math => "math",
            Self::Mathtext => "mathtext",
            Self::Mathml => "mathml",
            Self::Markdown => "markdown",
            Self::Html => "html",
        }
    }
}

/// Permitted soft breaks within a formula. Internal constructs stay together;
/// the containing paragraph chooses which opportunities to use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MathBreaks {
    /// Only explicit outer `\allowbreak` commands.
    #[default]
    Explicit,
    /// Also after outer relations.
    Relations,
    /// Also after outer binary operators.
    Binary,
    /// Also after both outer relations and binary operators.
    RelationsAndBinary,
}

/// Row direction within a formula, independent of surrounding prose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MathDirection {
    /// Lay out mathematical operands from the left.
    #[default]
    LeftToRight,
    /// Lay out mathematical operands from the right.
    RightToLeft,
}

/// Requested mathematical level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MathStyle {
    /// In a line of ordinary text.
    #[default]
    Inline,
    /// Display formula.
    Display,
    /// First-level mathematical script.
    Script,
    /// Nested mathematical script.
    ScriptScript,
}

/// A typed immutable run payload with only this node's own instructions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run<T> {
    value: Arc<Payload<T>>,
    attributes: Attributes,
}

// Put teardown on the shared payload: even a run taken out of its public
// enum by value can be the last owner. Implementing Drop on TextRun itself
// would prevent callers from moving those payloads out.
#[derive(Clone)]
struct Payload<T> {
    value: OnceLock<T>,
    release: fn(T),
}

impl<T> Drop for Payload<T> {
    fn drop(&mut self) {
        if let Some(value) = self.value.take() {
            (self.release)(value);
        }
    }
}

impl<T> Payload<T> {
    // The enclosing release loop now owns the descendants.
    fn take(mut self) -> T {
        self.value.take().expect("live run payload")
    }
}

impl<T> Deref for Payload<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.value.get().expect("live run payload")
    }
}

impl<T> DerefMut for Payload<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.value.get_mut().expect("live run payload")
    }
}

impl<T: PartialEq> PartialEq for Payload<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T: Eq> Eq for Payload<T> {}

impl<T: fmt::Debug> fmt::Debug for Payload<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.value.get() {
            Some(value) => value.fmt(f),
            None => f.write_str("<pending>"),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Attributes {
    style: Option<Arc<TextRunStyle>>,
    alt: Option<Arc<str>>,
}

impl<T> Run<T> {
    fn new(value: T, release: fn(T)) -> Self {
        Self {
            value: Arc::new(Payload {
                value: OnceLock::from(value),
                release,
            }),
            attributes: Attributes::default(),
        }
    }
}

/// The source of one independent formula declaration.
#[derive(Clone)]
pub struct MathSource {
    source: Arc<str>,
    syntax: TextSyntax,
    style: MathStyle,
    breaks: MathBreaks,
    direction: MathDirection,
    macros: Macros,
    parsed: Arc<OnceLock<math::Formula>>,
}

type Macros = Arc<[(String, String)]>;

// Parsing does not edit a declaration. A clone used by a different owner
// can populate the cache without changing equality or debug output.
impl PartialEq for MathSource {
    fn eq(&self, other: &Self) -> bool {
        self.same_appearance(other) && self.same_formula(other)
    }
}

impl Eq for MathSource {}

impl std::fmt::Debug for MathSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MathSource")
            .field("source", &self.source)
            .field("syntax", &self.syntax)
            .field("style", &self.style)
            .field("breaks", &self.breaks)
            .field("direction", &self.direction)
            .field("macros", &self.macros)
            .finish_non_exhaustive()
    }
}

impl MathSource {
    fn new(source: Arc<str>, syntax: TextSyntax) -> Self {
        Self {
            source,
            syntax,
            style: MathStyle::Inline,
            breaks: MathBreaks::Explicit,
            direction: MathDirection::default(),
            macros: Arc::default(),
            parsed: Arc::default(),
        }
    }

    fn same_appearance(&self, other: &Self) -> bool {
        self.style == other.style
            && self.breaks == other.breaks
            && self.direction == other.direction
    }

    fn same_formula(&self, other: &Self) -> bool {
        self.syntax == other.syntax && self.source == other.source && self.macros == other.macros
    }
}

fn macro_scope<K: Into<String>, V: Into<String>>(
    definitions: impl IntoIterator<Item = (K, V)>,
) -> Result<Macros> {
    let mut macros = crate::data::source::collect_source(
        definitions
            .into_iter()
            .map(|(key, value)| Ok((key.into(), value.into()))),
    )?;
    macros.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Ok(macros.into())
}

impl Run<MathSource> {
    pub(crate) fn formula(&self) -> Result<&math::Formula> {
        crate::operation::check()?;
        let leaf = &self.value;
        if let Some(tree) = leaf.parsed.get() {
            return Ok(tree);
        }
        // No locks around the parser or host interrupt checks. Only a
        // complete success is shared; cancellation and errors are retryable.
        let tree = match leaf.syntax {
            TextSyntax::Math => math::parse(leaf.source.clone(), &leaf.macros)?,
            TextSyntax::Mathml => math::parse_mathml(leaf.source.clone())?,
            _ => unreachable!("only formula grammars construct MathSource"),
        };
        Ok(leaf.parsed.get_or_init(|| tree))
    }

    /// Replace this formula's local macro definitions and validate the result.
    pub fn math_macros<K: Into<String>, V: Into<String>>(
        mut self,
        definitions: impl IntoIterator<Item = (K, V)>,
    ) -> Result<Self> {
        self.bind_macros(&macro_scope(definitions)?)?;
        Ok(self)
    }

    fn bind_macros(&mut self, macros: &Macros) -> Result<bool> {
        if self.value.syntax != TextSyntax::Math {
            return Err(Error::Data("only native math accepts token macros".into()));
        }
        let changed = self.value.macros != *macros;
        if changed {
            let leaf = Arc::make_mut(&mut self.value);
            leaf.macros = macros.clone();
            leaf.parsed = Arc::default();
            self.attributes.alt = None;
        }
        self.formula()?;
        Ok(changed)
    }
}

/// A base followed by only the scripts actually supplied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scripts {
    children: Vec<TextRun>,
    slots: u8,
}

impl Run<Scripts> {
    fn with_base(base: TextRun) -> Self {
        Self::new(
            Scripts {
                children: vec![base],
                slots: 0,
            },
            |scripts| TextRun::release(scripts.children),
        )
    }
}

impl Scripts {
    fn index(&self, slot: u8) -> usize {
        1 + (self.slots & (slot - 1)).count_ones() as usize
    }
}

macro_rules! nodes {
    ($($(#[$doc:meta])* $name:ident($value:ty)),+ $(,)?) => {
        /// Authored content. Only declaration children participate in edit paths.
        #[derive(Clone, Eq)]
        pub enum TextRun { $($(#[$doc])* $name(Run<$value>)),+ }
        /// Declaration kind, independent of shaping and visual order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum TextRunKind { $($(#[$doc])* $name),+ }
        impl TextRun {
            /// The actual declaration kind.
            pub const fn kind(&self) -> TextRunKind {
                match self {$(Self::$name(_)=>TextRunKind::$name),+}
            }
            fn shares_value(&self, other: &Self) -> bool {
                match (self, other) {
                    $((Self::$name(a), Self::$name(b)) => Arc::ptr_eq(&a.value, &b.value),)+
                    _ => false,
                }
            }
            fn attributes(&self) -> &Attributes {
                match self {$(Self::$name(r)=>&r.attributes),+}
            }
            fn attributes_mut(&mut self) -> &mut Attributes {
                match self {$(Self::$name(r)=>&mut r.attributes),+}
            }
        }
    };
}

nodes! {
    /// A verbatim literal, including an explicitly empty string.
    Plain(String),
    /// A formula body. Internal operators are not text edit paths.
    Math(MathSource),
    /// A captured graphic with its own baseline and no textual source.
    Formula(crate::FormulaBox),
    /// Ordered children with optional shared appearance.
    Span(Vec<TextRun>),
    /// One lowered child (possibly a span).
    Subscript(TextRun),
    /// One raised child (possibly a span).
    Superscript(TextRun),
    /// A base with named left and right scripts.
    Scripts(Scripts),
}

impl From<String> for Run<String> {
    fn from(source: String) -> Self {
        Self::new(source, drop)
    }
}
impl From<String> for Run<MathSource> {
    fn from(source: String) -> Self {
        Self::new(MathSource::new(source.into(), TextSyntax::Math), drop)
    }
}
impl From<TextRun> for Run<TextRun> {
    fn from(run: TextRun) -> Self {
        Self::new(run, |child| TextRun::release(vec![child]))
    }
}
impl From<String> for Run<TextRun> {
    fn from(source: String) -> Self {
        Self::from(TextRun::from(source))
    }
}
impl From<String> for TextRun {
    fn from(source: String) -> Self {
        Self::Plain(source.into())
    }
}

macro_rules! from_str {
    ($($ty:ty),+) => {$(
        impl From<&str> for $ty {
            fn from(source: &str) -> Self { source.to_owned().into() }
        }
    )+};
}
from_str!(Run<String>, Run<MathSource>, Run<TextRun>, TextRun);

macro_rules! scripts {
    ($($set:ident, $get:ident, $slot:literal);+) => {$(
        #[doc = concat!("Set the `",stringify!($set),"` child, retaining its named slot.")]
        #[must_use]
        pub fn $set(self, value: impl Into<Self>) -> Self {
            self.with_script($slot,value.into())
        }
        #[doc = concat!("Borrow the `",stringify!($set),"` child if present.")]
        pub fn $get(&self) -> Option<&Self> {
            let Self::Scripts(run) = self else {return None;};
            let scripts = &run.value;
            (scripts.slots & $slot != 0).then(|| &scripts.children[scripts.index($slot)])
        }
    )+};
}

impl TextRun {
    /// Insert one indivisible, fixed-size graphic at the current pen.
    pub fn formula(value: crate::FormulaBox) -> Self {
        Self::Formula(Run::new(value, drop))
    }

    /// Borrow the authored external formula, if present.
    pub fn get_formula(&self) -> Option<&crate::FormulaBox> {
        if let Self::Formula(run) = self {
            run.value.value.get()
        } else {
            None
        }
    }

    // A recipe blueprint owns this slot until its input is adopted. Cloning
    // the run shares just the cell, not a provisional image or invented size.
    pub(crate) fn pending_formula() -> Self {
        Self::Formula(Run {
            value: Arc::new(Payload {
                value: OnceLock::new(),
                release: drop,
            }),
            attributes: Attributes::default(),
        })
    }

    pub(crate) fn supply_formula(&self, value: crate::FormulaBox) -> Result<()> {
        let Self::Formula(run) = self else {
            unreachable!("formula declaration")
        };
        run.value
            .value
            .set(value)
            .map_err(|_| Error::Data("duplicate FormulaBox resolution".into()))
    }

    pub(super) fn import_formula(source: &str, syntax: TextSyntax) -> Result<Self> {
        let mut run = Run::new(MathSource::new(source.into(), syntax), drop);
        let tree = run.formula()?;
        let (style, direction) = (
            tree.initial_style.unwrap_or_default(),
            tree.initial_direction,
        );
        let leaf = Arc::make_mut(&mut run.value);
        leaf.style = style;
        leaf.direction = direction;
        Ok(Self::Math(run))
    }

    /// Group zero or more actual declaration children.
    pub fn span(children: Vec<Self>) -> Self {
        Self::Span(Run::new(children, Self::release))
    }

    /// Start with a base, then attach only the required named scripts.
    pub fn scripts(base: impl Into<Self>) -> Self {
        Self::Scripts(Run::with_base(base.into()))
    }

    /// Borrow the base of a `Scripts` node.
    pub fn get_base(&self) -> Option<&Self> {
        if let Self::Scripts(run) = self {
            run.value.children.first()
        } else {
            None
        }
    }

    scripts! {
        left_subscript, get_left_subscript, 1;
        left_superscript, get_left_superscript, 2;
        subscript, get_subscript, 4;
        superscript, get_superscript, 8
    }

    fn with_script(self, slot: u8, value: Self) -> Self {
        let mut run = if let Self::Scripts(run) = self {
            run
        } else {
            Run::with_base(self)
        };
        let scripts = Arc::make_mut(&mut run.value);
        let index = scripts.index(slot);
        if scripts.slots & slot == 0 {
            run.attributes.alt = None;
            scripts.children.insert(index, value);
            scripts.slots |= slot;
        } else {
            if scripts.children[index].difference(&value) == Difference::Meaning {
                run.attributes.alt = None;
            }
            scripts.children[index] = value;
        }
        Self::Scripts(run)
    }

    /// Direct declaration children, in base, left lower, left upper, right
    /// lower, right upper order for paired scripts. Missing slots are skipped.
    pub fn children(&self) -> &[Self] {
        match self {
            Self::Plain(_) | Self::Math(_) | Self::Formula(_) => &[],
            Self::Span(run) => &run.value,
            Self::Subscript(run) | Self::Superscript(run) => std::slice::from_ref(&run.value),
            Self::Scripts(run) => &run.value.children,
        }
    }

    pub(super) fn children_mut(&mut self) -> &mut [Self] {
        self.split_mut().1
    }

    fn split_mut(&mut self) -> (&mut Attributes, &mut [Self]) {
        match self {
            Self::Plain(_) | Self::Math(_) | Self::Formula(_) => (self.attributes_mut(), &mut []),
            Self::Span(run) => (
                &mut run.attributes,
                Arc::make_mut(&mut run.value).as_mut_slice(),
            ),
            Self::Subscript(run) | Self::Superscript(run) => {
                let child = Arc::make_mut(&mut run.value);
                (&mut run.attributes, std::slice::from_mut(child))
            }
            Self::Scripts(run) => (
                &mut run.attributes,
                &mut Arc::make_mut(&mut run.value).children,
            ),
        }
    }

    /// Dismantle the last owner's declaration tree iteratively, including
    /// deep chains of prescripts and spans. Shared children keep their owner.
    fn release(mut pending: Vec<Self>) {
        while let Some(node) = pending.pop() {
            match node {
                Self::Span(run) => {
                    if let Some(children) = Arc::into_inner(run.value) {
                        pending.extend(children.take());
                    }
                }
                Self::Scripts(run) => {
                    if let Some(scripts) = Arc::into_inner(run.value) {
                        pending.extend(scripts.take().children);
                    }
                }
                Self::Superscript(run) | Self::Subscript(run) => {
                    if let Some(child) = Arc::into_inner(run.value) {
                        pending.push(child.take());
                    }
                }
                Self::Math(_) | Self::Plain(_) | Self::Formula(_) => {}
            }
        }
    }

    /// Independent leaf source, also available through a single script wrapper.
    pub fn get_source(&self) -> Option<&str> {
        let mut node = self;
        loop {
            match node {
                Self::Plain(run) => return Some(&run.value),
                Self::Math(run) => return Some(&run.value.source),
                Self::Subscript(run) | Self::Superscript(run) => node = &run.value,
                Self::Formula(_) | Self::Span(_) | Self::Scripts(_) => return None,
            }
        }
    }

    /// Formula syntax, absent on non-formula nodes.
    pub fn get_syntax(&self) -> Option<TextSyntax> {
        if let Self::Math(run) = self {
            Some(run.value.syntax)
        } else {
            None
        }
    }

    /// Requested level of this formula.
    pub fn get_math_style(&self) -> Option<MathStyle> {
        if let Self::Math(run) = self {
            Some(run.value.style)
        } else {
            None
        }
    }

    /// Replace the local token macros of native formulas in this subtree.
    /// Parameters in replacement bodies are numbered `#1` through `#9`.
    pub fn math_macros<K: Into<String>, V: Into<String>>(
        mut self,
        definitions: impl IntoIterator<Item = (K, V)>,
    ) -> Result<Self> {
        Self::apply_macros(std::slice::from_mut(&mut self), definitions)?;
        Ok(self)
    }

    /// Borrow the native formula's local definitions in control-word order.
    pub fn get_math_macros(&self) -> Option<&[(String, String)]> {
        match self {
            Self::Math(run) if run.value.syntax == TextSyntax::Math => Some(&run.value.macros),
            _ => None,
        }
    }

    pub(super) fn apply_macros<K: Into<String>, V: Into<String>>(
        runs: &mut [Self],
        definitions: impl IntoIterator<Item = (K, V)>,
    ) -> Result<bool> {
        let macros = macro_scope(definitions)?;
        let mut found = false;
        let mut path = Vec::new();
        let mut parents = Vec::new();
        let mut siblings = runs.iter_mut().enumerate();
        let mut changed = false;
        loop {
            operation::check()?;
            if let Some((index, run)) = siblings.next() {
                push(&mut path, index)?;
                match run {
                    Self::Math(leaf) if leaf.value.syntax == TextSyntax::Math => {
                        found = true;
                        changed |= leaf
                            .bind_macros(&macros)
                            .map_err(|e| e.with_prefix(&format!("text run {path:?}")))?;
                    }
                    Self::Plain(_) | Self::Math(_) | Self::Formula(_) => {}
                    _ => {
                        let (attrs, children) = run.split_mut();
                        push(&mut parents, (siblings, attrs, changed))?;
                        siblings = children.iter_mut().enumerate();
                        changed = false;
                        continue;
                    }
                }
            } else if let Some((outer, attrs, prior)) = parents.pop() {
                // Only changes under this parent invalidate its description.
                if changed {
                    attrs.alt = None;
                }
                changed |= prior;
                siblings = outer;
            } else {
                break;
            }
            path.pop();
        }
        if !found {
            return Err(Error::Data(
                "math_macros requires a native math formula".into(),
            ));
        }
        Ok(changed)
    }

    /// Set the soft-break policy of all formula leaves in this subtree.
    #[must_use]
    pub fn math_breaks(mut self, breaks: MathBreaks) -> Self {
        Self::set_math_breaks(std::slice::from_mut(&mut self), breaks);
        self
    }

    /// Soft-break policy of this formula, absent on non-formula nodes.
    pub fn get_math_breaks(&self) -> Option<MathBreaks> {
        match self {
            Self::Math(run) => Some(run.value.breaks),
            _ => None,
        }
    }

    pub(super) fn set_math_breaks(runs: &mut [Self], breaks: MathBreaks) -> bool {
        Self::edit_formulas(runs, |leaf| {
            if leaf.value.breaks == breaks {
                return false;
            }
            Arc::make_mut(&mut leaf.value).breaks = breaks;
            true
        })
    }

    /// Set the row direction of all formula leaves in this subtree.
    #[must_use]
    pub fn math_direction(mut self, direction: MathDirection) -> Self {
        Self::set_math_direction(std::slice::from_mut(&mut self), direction);
        self
    }

    /// Direction of this formula, absent on non-formula nodes.
    pub fn get_math_direction(&self) -> Option<MathDirection> {
        match self {
            Self::Math(run) => Some(run.value.direction),
            _ => None,
        }
    }

    pub(super) fn set_math_direction(runs: &mut [Self], direction: MathDirection) -> bool {
        Self::edit_formulas(runs, |leaf| {
            if leaf.value.direction == direction {
                return false;
            }
            Arc::make_mut(&mut leaf.value).direction = direction;
            true
        })
    }

    /// Set the level of formula leaves in this subtree.
    #[must_use]
    pub fn math_style(mut self, style: MathStyle) -> Self {
        Self::set_math_style(std::slice::from_mut(&mut self), style);
        self
    }

    pub(super) fn set_math_style(runs: &mut [Self], style: MathStyle) -> bool {
        Self::edit_formulas(runs, |leaf| {
            if leaf.value.style == style {
                return false;
            }
            Arc::make_mut(&mut leaf.value).style = style;
            true
        })
    }

    fn edit_formulas(runs: &mut [Self], edit: impl Fn(&mut Run<MathSource>) -> bool) -> bool {
        let mut changed = false;
        let mut pending = vec![runs];
        while let Some(runs) = pending.pop() {
            let Some((run, rest)) = runs.split_first_mut() else {
                continue;
            };
            if !rest.is_empty() {
                pending.push(rest);
            }
            if let Self::Math(leaf) = run {
                changed |= edit(leaf);
            } else {
                pending.push(run.children_mut());
            }
        }
        changed
    }

    /// Author an independent description for this node.
    #[must_use]
    pub fn alt_text(mut self, alt: impl Into<String>) -> Self {
        self.attributes_mut().alt = Some(alt.into().into());
        self
    }

    /// Borrow the author's description, including an explicit empty string.
    pub fn get_alt_text(&self) -> Option<&str> {
        self.attributes().alt.as_deref()
    }

    /// Remove only this node's description.
    #[must_use]
    pub fn clear_alt_text(mut self) -> Self {
        self.invalidate_alt();
        self
    }

    pub(super) fn invalidate_alt(&mut self) {
        self.attributes_mut().alt = None;
    }

    /// Replace all explicit appearance overrides on this node.
    #[must_use]
    pub fn style(mut self, style: TextRunStyle) -> Self {
        self.attributes_mut().style = Some(Arc::new(style));
        self
    }

    /// Read only the explicitly supplied local appearance.
    pub fn get_style(&self) -> Option<&TextRunStyle> {
        self.attributes().style.as_deref()
    }

    /// Inherit appearance without changing descendants.
    #[must_use]
    pub fn clear_style(mut self) -> Self {
        self.attributes_mut().style = None;
        self
    }

    // Compare both kinds of identity in one pass. A replace can fail or be
    // cancelled, while Eq and script builders run outside operation policy.
    fn difference(&self, other: &Self) -> Difference {
        self.try_difference(other, || Ok(()))
            .expect("text comparison storage")
    }

    pub(super) fn try_difference(
        &self,
        other: &Self,
        check: impl Fn() -> Result<()>,
    ) -> Result<Difference> {
        let mut difference = Difference::None;
        let mut pending = Vec::new();
        let mut pairs = std::slice::from_ref(self)
            .iter()
            .zip(std::slice::from_ref(other));
        loop {
            check()?;
            let Some((a, b)) = pairs.next() else {
                let Some(outer) = pending.pop() else {
                    return Ok(difference);
                };
                pairs = outer;
                continue;
            };
            if a.kind() != b.kind() || a.get_alt_text() != b.get_alt_text() {
                return Ok(Difference::Meaning);
            }
            if a.get_style() != b.get_style() {
                difference = Difference::Appearance;
            }
            if a.shares_value(b) {
                continue;
            }
            match (a, b) {
                (Self::Plain(a), Self::Plain(b)) if a.value != b.value => {
                    return Ok(Difference::Meaning)
                }
                (Self::Formula(_), Self::Formula(_)) if a.get_formula() != b.get_formula() => {
                    if !a
                        .get_formula()
                        .zip(b.get_formula())
                        .is_some_and(|(a, b)| a.asset().same_asset(b.asset()))
                    {
                        return Ok(Difference::Meaning);
                    }
                    difference = Difference::Appearance;
                }
                (Self::Math(a), Self::Math(b)) => {
                    if !a.value.same_formula(&b.value) {
                        return Ok(Difference::Meaning);
                    }
                    if !a.value.same_appearance(&b.value) {
                        difference = Difference::Appearance;
                    }
                }
                (Self::Scripts(a), Self::Scripts(b)) if a.value.slots != b.value.slots => {
                    return Ok(Difference::Meaning)
                }
                _ => {}
            }
            if a.children().len() != b.children().len() {
                return Ok(Difference::Meaning);
            }
            if !a.children().is_empty() {
                if pairs.len() != 0 {
                    push(&mut pending, pairs)?;
                }
                pairs = a.children().iter().zip(b.children());
            }
        }
    }
}

#[derive(PartialEq, Eq)]
pub(super) enum Difference {
    None,
    Appearance,
    Meaning,
}

impl PartialEq for TextRun {
    fn eq(&self, other: &Self) -> bool {
        self.difference(other) == Difference::None
    }
}

impl fmt::Debug for TextRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut pending = vec![std::slice::from_ref(self).iter().enumerate()];
        while let Some(siblings) = pending.last_mut() {
            let Some((index, node)) = siblings.next() else {
                pending.pop();
                if !pending.is_empty() {
                    f.write_str("])")?;
                }
                continue;
            };
            if index != 0 {
                f.write_str(", ")?;
            }
            match node {
                Self::Plain(run) => write!(f, "Plain({run:?})")?,
                Self::Formula(run) => write!(f, "Formula({run:?})")?,
                Self::Math(run) => write!(f, "Math({run:?})")?,
                _ => {
                    write!(f, "{:?}({:?}, ", node.kind(), node.attributes())?;
                    if let Self::Scripts(run) = node {
                        write!(f, "slots: {}, ", run.value.slots)?;
                    }
                    f.write_str("[")?;
                    pending.push(node.children().iter().enumerate());
                }
            }
        }
        Ok(())
    }
}
