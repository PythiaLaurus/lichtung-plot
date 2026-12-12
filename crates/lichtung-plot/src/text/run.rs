//! Typed declaration payloads prevent invalid script arity.

use super::{math, TextRunStyle};
use crate::{Error, Result};
use std::sync::{Arc, OnceLock};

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
    value: Arc<T>,
    attributes: Attributes,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Attributes {
    style: Option<Arc<TextRunStyle>>,
    alt: Option<Arc<str>>,
}

impl<T> Run<T> {
    fn new(value: T) -> Self {
        Self {
            value: Arc::new(value),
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
    macros: Macros,
    parsed: Arc<OnceLock<math::Formula>>,
}

type Macros = Arc<[(String, String)]>;

// Parsing does not edit a declaration. A clone used by a different owner
// can populate the cache without changing equality or debug output.
impl PartialEq for MathSource {
    fn eq(&self, other: &Self) -> bool {
        self.style == other.style && self.same_formula(other)
    }
}

impl Eq for MathSource {}

impl std::fmt::Debug for MathSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MathSource")
            .field("source", &self.source)
            .field("syntax", &self.syntax)
            .field("style", &self.style)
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
            macros: Arc::default(),
            parsed: Arc::default(),
        }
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

impl Scripts {
    fn index(&self, slot: u8) -> usize {
        1 + (self.slots & (slot - 1)).count_ones() as usize
    }
}

macro_rules! nodes {
    ($($(#[$doc:meta])* $name:ident($value:ty)),+ $(,)?) => {
        /// Authored content. Only declaration children participate in edit paths.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum TextRun { $($(#[$doc])* $name(Run<$value>)),+ }
        /// Declaration kind, independent of shaping and visual order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum TextRunKind { $($(#[$doc])* $name),+ }
        impl TextRun {
            /// The actual declaration kind.
            pub const fn kind(&self) -> TextRunKind {
                match self {$(Self::$name(_)=>TextRunKind::$name),+}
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
        Self::new(source)
    }
}
impl From<String> for Run<MathSource> {
    fn from(source: String) -> Self {
        Self::new(MathSource::new(source.into(), TextSyntax::Math))
    }
}
impl From<TextRun> for Run<TextRun> {
    fn from(run: TextRun) -> Self {
        Self::new(run)
    }
}
impl From<String> for Run<TextRun> {
    fn from(source: String) -> Self {
        Self::new(source.into())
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
    pub(super) fn import_formula(source: &str, syntax: TextSyntax) -> Result<Self> {
        let mut run = Run::new(MathSource::new(source.into(), syntax));
        if let Some(style) = run.formula()?.initial_style {
            Arc::make_mut(&mut run.value).style = style;
        }
        Ok(Self::Math(run))
    }

    /// Group zero or more actual declaration children.
    pub fn span(children: Vec<Self>) -> Self {
        Self::Span(Run::new(children))
    }

    /// Start with a base, then attach only the required named scripts.
    pub fn scripts(base: impl Into<Self>) -> Self {
        Self::Scripts(Run::new(Scripts {
            children: vec![base.into()],
            slots: 0,
        }))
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
            Run::new(Scripts {
                children: vec![self],
                slots: 0,
            })
        };
        let scripts = Arc::make_mut(&mut run.value);
        let index = scripts.index(slot);
        if scripts.slots & slot == 0 {
            run.attributes.alt = None;
            scripts.children.insert(index, value);
            scripts.slots |= slot;
        } else {
            if !scripts.children[index].same_meaning(&value) {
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
            Self::Plain(_) | Self::Math(_) => &[],
            Self::Span(run) => &run.value,
            Self::Subscript(run) | Self::Superscript(run) => std::slice::from_ref(&run.value),
            Self::Scripts(run) => &run.value.children,
        }
    }

    pub(super) fn children_mut(&mut self) -> &mut [Self] {
        match self {
            Self::Plain(_) | Self::Math(_) => &mut [],
            Self::Span(run) => Arc::make_mut(&mut run.value).as_mut_slice(),
            Self::Subscript(run) | Self::Superscript(run) => {
                std::slice::from_mut(Arc::make_mut(&mut run.value))
            }
            Self::Scripts(run) => &mut Arc::make_mut(&mut run.value).children,
        }
    }

    /// Dismantle the last owner's declaration tree iteratively, including
    /// deep chains of prescripts and spans. Shared children keep their owner.
    pub(super) fn release(mut pending: Vec<Self>) {
        while let Some(node) = pending.pop() {
            match node {
                Self::Span(run) => {
                    if let Some(children) = Arc::into_inner(run.value) {
                        pending.extend(children);
                    }
                }
                Self::Scripts(run) => {
                    if let Some(scripts) = Arc::into_inner(run.value) {
                        pending.extend(scripts.children);
                    }
                }
                Self::Superscript(run) | Self::Subscript(run) => {
                    if let Some(child) = Arc::into_inner(run.value) {
                        pending.push(child);
                    }
                }
                Self::Math(_) | Self::Plain(_) => {}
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
                Self::Span(_) | Self::Scripts(_) => return None,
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
        let changed = Self::bind_macros(runs, &macros, &mut Vec::new(), &mut found)?;
        if !found {
            return Err(Error::Data(
                "math_macros requires a native math formula".into(),
            ));
        }
        Ok(changed)
    }

    fn bind_macros(
        runs: &mut [Self],
        macros: &Macros,
        path: &mut Vec<usize>,
        found: &mut bool,
    ) -> Result<bool> {
        let mut changed = false;
        for (index, run) in runs.iter_mut().enumerate() {
            path.push(index);
            if let Self::Math(leaf) = run {
                if leaf.value.syntax == TextSyntax::Math {
                    *found = true;
                    changed |= leaf
                        .bind_macros(macros)
                        .map_err(|e| e.with_prefix(&format!("text run {path:?}")))?;
                }
            } else if Self::bind_macros(run.children_mut(), macros, path, found)? {
                run.invalidate_alt();
                changed = true;
            }
            path.pop();
        }
        Ok(changed)
    }

    /// Set the level of formula leaves in this subtree.
    #[must_use]
    pub fn math_style(mut self, style: MathStyle) -> Self {
        self.set_math_style(style);
        self
    }

    pub(super) fn set_math_style(&mut self, style: MathStyle) {
        if let Self::Math(run) = self {
            Arc::make_mut(&mut run.value).style = style;
        } else {
            for child in self.children_mut() {
                child.set_math_style(style);
            }
        }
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

    pub(super) fn same_meaning(&self, other: &Self) -> bool {
        if self.get_alt_text() != other.get_alt_text() {
            return false;
        }
        match (self, other) {
            (Self::Plain(a), Self::Plain(b)) => return a.value == b.value,
            (Self::Math(a), Self::Math(b)) => return a.value.same_formula(&b.value),
            (Self::Scripts(a), Self::Scripts(b)) if a.value.slots != b.value.slots => return false,
            _ if self.kind() != other.kind() => return false,
            _ => {}
        }
        self.children().len() == other.children().len()
            && self
                .children()
                .iter()
                .zip(other.children())
                .all(|(a, b)| a.same_meaning(b))
    }
}
