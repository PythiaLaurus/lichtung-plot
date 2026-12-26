//! Authored text value and its local appearance requests.

use super::{
    markup::Markup,
    run::{push, Difference},
    validate_for, MathBreaks, MathDirection, MathStyle, TextAlignment, TextAppearance, TextLayout,
    TextRun, TextSyntax,
};
use crate::errors::TextSpan;
use std::sync::Arc;

/// Authored display text with optional complete appearance and layout instructions.
///
/// Plain strings carry no local instructions. Content validation happens
/// at the receiving constructor or preflight, without rewriting the source.
/// Clones share immutable source bytes and retain complete local instructions.
///
/// ```
/// use lichtung_plot::{
///     NumericValues,
///     Plot,
///     Text,
///     Theme,
///     coordinates::DataAreaCorner,
///     elements::PlotTextAnnotation,
///     layout::TextPanel,
///     text::{TextAlignment, TextLayout},
/// };
/// let style = Theme::publication().typography().get_composition()
///     .get_text_panel_title().clone().font_size(24.0)?;
/// let title = Text::new("Study\ncontext").style(style).alignment(TextAlignment::End);
/// let note = PlotTextAnnotation::new(DataAreaCorner::TopLeft, title.clone())?;
/// let plot = Plot::scatter(NumericValues::new("x", [0.0, 1.0]),
///     NumericValues::new("y", [1.0, 0.0]))
///     .title(title.clone()).title("Updated heading")
///     .caption(Text::new("Centered caption").alignment(TextAlignment::Center));
/// let panel = TextPanel::new(title, Text::new("Independent body")
///     .layout(TextLayout::default().alignment(TextAlignment::Start)))?;
/// assert_eq!(panel.title(), "Study\ncontext");
/// assert_eq!(note.text(), panel.title());
/// # let _ = plot;
/// # Ok::<(), lichtung_plot::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    content: Option<Arc<Content>>,
    style: Option<crate::theme::TextTheme>,
    layout: Option<TextLayout>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Content {
    parts: Vec<TextRun>,
    markup: Option<Arc<Markup>>,
    // A derived view only for trees without a single borrowable source.
    projection: Option<Arc<str>>,
    alt: Option<Arc<str>>,
}

fn validate_run(run: &TextRun, path: &mut Vec<usize>, role: &str) -> crate::Result<()> {
    let base = path.len();
    let mut pending = Vec::new();
    push(&mut pending, (run, 0))?;
    while let Some((node, next)) = pending.pop() {
        crate::operation::check()?;
        if let Some(child) = node.children().get(next) {
            push(&mut pending, (node, next + 1))?;
            push(&mut pending, (child, 0))?;
            push(path, next)?;
            continue;
        }
        if let TextRun::Math(leaf) = node {
            leaf.formula()
                .map_err(|e| e.with_prefix(&format!("{role}, text run {path:?}")))?;
        } else if node.children().is_empty() {
            if let Some(source) = node.get_source() {
                validate_for(source, role)
                    .map_err(|e| e.with_prefix(&format!("text run {path:?}")))?;
            }
        }
        if path.len() > base {
            path.pop();
        }
    }
    Ok(())
}

impl TextRun {
    /// Read the logical content of this subtree including explicit descriptions.
    /// An external graphic needs an author description on it or its enclosing subtree.
    pub fn semantic_text(&self) -> crate::Result<String> {
        validate_run(self, &mut Vec::new(), "text run semantics")?;
        read_semantics(std::slice::from_ref(self), true)?.complete(std::slice::from_ref(self))
    }
}

// Validation is in declaration order. Only this second pass uses reading
// order, and an author description replaces the entire covered subtree.
#[derive(Debug, PartialEq)]
pub(crate) struct Reading {
    pub(crate) text: String,
    pub(crate) missing: bool,
}

impl Reading {
    fn complete(self, runs: &[TextRun]) -> crate::Result<String> {
        if self.missing {
            // Only locate an uncovered graphic on failure. Reading order can
            // differ from the declaration paths used to edit the original.
            let mut path = Vec::new();
            let mut pending = Vec::new();
            push(&mut pending, runs.iter().enumerate())?;
            while let Some(siblings) = pending.last_mut() {
                crate::operation::check()?;
                let Some((index, run)) = siblings.next() else {
                    pending.pop();
                    path.pop();
                    continue;
                };
                if run.get_alt_text().is_some() {
                    continue;
                }
                push(&mut path, index)?;
                if matches!(run, TextRun::Formula(_)) {
                    return Err(crate::Error::Data(format!("text run {path:?}: FormulaBox has no readable source; supply alt_text on the run or an enclosing node").into()));
                }
                push(&mut pending, run.children().iter().enumerate())?;
            }
            unreachable!("missing reading requires an uncovered FormulaBox");
        }
        Ok(self.text)
    }
}

fn read_semantics(runs: &[TextRun], descriptions: bool) -> crate::Result<Reading> {
    enum Step<'a> {
        Runs(&'a [TextRun]),
        Script(&'static str, &'a TextRun),
        Close,
    }
    use Step::{Close, Runs, Script};

    fn append(out: &mut String, value: &str) -> crate::Result<()> {
        out.try_reserve(value.len())
            .map_err(|e| crate::Error::Data(format!("text semantics: {e}").into()))?;
        out.push_str(value);
        Ok(())
    }

    let mut text = String::new();
    let mut missing = false;
    let mut pending = Vec::new();
    push(&mut pending, Runs(runs))?;
    while let Some(step) = pending.pop() {
        crate::operation::check()?;
        let run = match step {
            Close => {
                append(&mut text, ")")?;
                continue;
            }
            Script(prefix, child) => {
                append(&mut text, prefix)?;
                push(&mut pending, Close)?;
                child
            }
            Runs([]) => continue,
            Runs([first, rest @ ..]) => {
                if !rest.is_empty() {
                    push(&mut pending, Runs(rest))?;
                }
                first
            }
        };
        if let Some(alt) = run.get_alt_text().filter(|_| descriptions) {
            append(&mut text, alt)?;
            continue;
        }
        match run {
            TextRun::Plain(_) => append(&mut text, run.get_source().expect("plain source"))?,
            TextRun::Formula(_) => missing = true,
            TextRun::Math(leaf) => append(&mut text, &leaf.formula()?.linear()?)?,
            TextRun::Span(_) => push(&mut pending, Runs(run.children()))?,
            TextRun::Subscript(_) => push(&mut pending, Script("_(", &run.children()[0]))?,
            TextRun::Superscript(_) => push(&mut pending, Script("^(", &run.children()[0]))?,
            TextRun::Scripts(_) => {
                // LIFO: left lower, left upper, base, right lower, right upper.
                if let Some(child) = run.get_superscript() {
                    push(&mut pending, Script("^(", child))?;
                }
                if let Some(child) = run.get_subscript() {
                    push(&mut pending, Script("_(", child))?;
                }
                push(&mut pending, Runs(&run.children()[..1]))?;
                if let Some(child) = run.get_left_superscript() {
                    push(&mut pending, Script("left_sup(", child))?;
                }
                if let Some(child) = run.get_left_subscript() {
                    push(&mut pending, Script("left_sub(", child))?;
                }
            }
        }
    }
    Ok(Reading { text, missing })
}

impl Content {
    fn new(parts: Vec<TextRun>, markup: Option<Markup>) -> Self {
        let mut result = Self {
            parts,
            markup: markup.map(Arc::new),
            projection: None,
            alt: None,
        };
        if result.markup.is_none() {
            result.refresh_projection();
        }
        result
    }

    fn direct_source(&self) -> Option<&str> {
        match self.parts.as_slice() {
            [one] => one.get_source(),
            _ => None,
        }
    }

    fn refresh_projection(&mut self) {
        self.markup = None;
        self.projection = if self.direct_source().is_some() {
            None
        } else {
            Some(Self::project(&self.parts, || Ok(())).expect("text projection allocation"))
        };
    }

    // Public value construction is infallible. A render-time composition
    // also checks cancellation and propagates storage failures to its owner.
    fn project(
        parts: &[TextRun],
        check: impl Fn() -> crate::Result<()>,
    ) -> crate::Result<Arc<str>> {
        let mut value = String::new();
        let mut pending = Vec::new();
        push(&mut pending, parts.iter())?;
        while let Some(iter) = pending.last_mut() {
            check()?;
            match iter.next() {
                None => {
                    pending.pop();
                }
                Some(run) if run.children().is_empty() => {
                    if let Some(source) = run.get_source() {
                        value.try_reserve(source.len()).map_err(|e| {
                            crate::Error::Render(format!("text projection storage: {e}").into())
                        })?;
                        value.push_str(source);
                    }
                }
                Some(run) => push(&mut pending, run.children().iter())?,
            }
        }
        Ok(value.into())
    }
}

impl Text {
    /// Retain one verbatim display source. Dollar signs are ordinary text.
    #[must_use]
    pub fn new(source: impl Into<String>) -> Self {
        Self::runs(vec![TextRun::from(source.into())])
    }

    /// Declare a single formula body, without stripping delimiters.
    pub fn math(source: impl Into<String>) -> Self {
        Self::runs(vec![TextRun::Math(source.into().into())])
    }

    /// Retain ordered declaration children. Even zero children is present content.
    pub fn runs(parts: Vec<TextRun>) -> Self {
        Self {
            content: Some(Arc::new(Content::new(parts, None))),
            ..Self::UNSET
        }
    }

    /// Explicitly import markup, retaining exact input and declaration locations.
    pub fn from_markup(source: impl Into<String>, syntax: TextSyntax) -> crate::Result<Self> {
        let (parts, markup) = super::markup::parse(source.into(), syntax)?;
        Ok(Self {
            content: Some(Arc::new(Content::new(parts, Some(markup)))),
            ..Self::UNSET
        })
    }

    /// Borrow the authoritative declaration children.
    pub fn parts(&self) -> &[TextRun] {
        self.content.as_ref().map_or(&[], |c| &c.parts)
    }

    /// Borrow the original markup only while it still describes the whole tree.
    pub fn get_markup_source(&self) -> Option<(TextSyntax, &str)> {
        let markup = self.content.as_ref()?.markup.as_ref()?;
        Some((markup.syntax, &markup.source))
    }

    /// Original markup span of a declaration, including its delimiters.
    pub fn get_markup_span(&self, path: impl AsRef<[usize]>) -> Option<TextSpan> {
        self.content.as_ref()?.markup.as_ref()?.span(path.as_ref())
    }

    /// Original markup span of a scalar starting at a UTF-8 byte offset in a leaf.
    pub fn get_character_span(&self, path: impl AsRef<[usize]>, byte: usize) -> Option<TextSpan> {
        let path = path.as_ref();
        let leaf = self.run_at(path).ok()?;
        if !leaf.children().is_empty() {
            return None;
        }
        let source = leaf.get_source()?;
        let scalar = source.get(byte..)?.chars().next()?;
        self.content
            .as_ref()?
            .markup
            .as_ref()?
            .character(path, byte, scalar.len_utf8())
    }

    /// Borrow the intact markup or the current leaf-source projection.
    /// The projection does not encode structure, appearance or descriptions.
    /// A `FormulaBox` contributes no characters, even when it has an alt text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        let Some(c) = &self.content else { return "" };
        if let Some(markup) = &c.markup {
            return &markup.source;
        }
        c.direct_source()
            .or(c.projection.as_deref())
            .expect("every declaration has a source view")
    }

    /// Set the soft-break policy of every formula in this declaration.
    #[must_use]
    pub fn math_breaks(mut self, breaks: MathBreaks) -> Self {
        if let Some(c) = &mut self.content {
            let c = Arc::make_mut(c);
            if TextRun::set_math_breaks(&mut c.parts, breaks) {
                c.refresh_projection();
            }
        }
        self
    }

    /// Inspect the soft-break policy of a single formula.
    pub fn get_math_breaks(&self) -> Option<MathBreaks> {
        match self.parts() {
            [one] => one.get_math_breaks(),
            _ => None,
        }
    }

    /// Set the row direction of every formula in this declaration.
    #[must_use]
    pub fn math_direction(mut self, direction: MathDirection) -> Self {
        if let Some(c) = &mut self.content {
            let c = Arc::make_mut(c);
            if TextRun::set_math_direction(&mut c.parts, direction) {
                c.refresh_projection();
            }
        }
        self
    }

    /// Inspect the direction of a single formula.
    pub fn get_math_direction(&self) -> Option<MathDirection> {
        match self.parts() {
            [one] => one.get_math_direction(),
            _ => None,
        }
    }

    /// Set the formula level for the formulas in this declaration.
    #[must_use]
    pub fn math_style(mut self, style: MathStyle) -> Self {
        if let Some(c) = &mut self.content {
            let c = Arc::make_mut(c);
            if TextRun::set_math_style(&mut c.parts, style) {
                c.refresh_projection();
            }
        }
        self
    }

    /// Inspect the level of a single formula.
    pub fn get_math_style(&self) -> Option<MathStyle> {
        match self.parts() {
            [one] => one.get_math_style(),
            _ => None,
        }
    }

    /// Replace the local macro table on all native formulas in this text.
    /// Each replacement is a sequence of tokens with optional `#1` through
    /// `#9` parameters. A changed table invalidates dependent descriptions.
    ///
    /// ```
    /// # use lichtung_plot::Text;
    /// let formula = Text::math(r"\ratio{a}{b}")
    ///     .math_macros([(r"\ratio", r"\frac{#1}{#2}")])?;
    /// assert_eq!(formula.semantic_text()?, "(a)/(b)");
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    pub fn math_macros<K: Into<String>, V: Into<String>>(
        mut self,
        definitions: impl IntoIterator<Item = (K, V)>,
    ) -> crate::Result<Self> {
        let Some(content) = &mut self.content else {
            return Err(crate::Error::Data(
                "cannot set macros on absent text".into(),
            ));
        };
        let content = Arc::make_mut(content);
        if TextRun::apply_macros(&mut content.parts, definitions)? {
            content.alt = None;
            content.refresh_projection();
        }
        Ok(self)
    }

    /// Inspect the definitions of a single native formula.
    pub fn get_math_macros(&self) -> Option<&[(String, String)]> {
        match self.parts() {
            [one] => one.get_math_macros(),
            _ => None,
        }
    }

    /// Read logical content in declaration order. Descriptions supersede
    /// their covered subtree only after validating every formula.
    /// An uncovered `FormulaBox` has no readable source and returns an error.
    pub fn semantic_text(&self) -> crate::Result<String> {
        self.reading()?.complete(self.parts())
    }

    pub(crate) fn reading(&self) -> crate::Result<Reading> {
        self.validate_content("text semantics")?;
        if let Some(alt) = self.get_alt_text() {
            return Ok(Reading {
                text: crate::data::source::copy_source_string(alt)?,
                missing: false,
            });
        }
        read_semantics(self.parts(), true)
    }

    /// Compare label content independently of styling and accessibility text.
    /// Only external graphics require a description to supply readable content.
    pub(crate) fn label_content(&self) -> crate::Result<String> {
        let reading = read_semantics(self.parts(), false)?;
        if reading.missing {
            self.semantic_text()
        } else {
            Ok(reading.text)
        }
    }

    /// Supply an independent description for this complete block.
    #[must_use]
    pub fn alt_text(mut self, alt: impl Into<String>) -> Self {
        if let Some(c) = &mut self.content {
            Arc::make_mut(c).alt = Some(alt.into().into());
        }
        self
    }

    /// Borrow the author's description, including an explicit empty string.
    pub fn get_alt_text(&self) -> Option<&str> {
        self.content.as_ref()?.alt.as_deref()
    }

    /// Clear the block description only.
    #[must_use]
    pub fn clear_alt_text(mut self) -> Self {
        if let Some(c) = &mut self.content {
            Arc::make_mut(c).alt = None;
        }
        self
    }

    fn run_at(&self, path: &[usize]) -> crate::Result<&TextRun> {
        let mut runs = self.parts();
        for (depth, &index) in path.iter().enumerate() {
            let run = runs.get(index).ok_or_else(|| {
                let count = runs.len();
                crate::Error::Data(
                    format!("invalid text run path {path:?}: index {index} at depth {depth} outside {count} children").into(),
                )
            })?;
            if depth + 1 == path.len() {
                return Ok(run);
            }
            runs = run.children();
        }
        Err(crate::Error::Data(
            "invalid text run path []: expected a declaration child".into(),
        ))
    }

    /// Replace one actual declaration child, copy-on-write along its path.
    /// The typed payloads enforce arity; no edit can manufacture a missing slot.
    pub fn replace_run(
        mut self,
        path: impl AsRef<[usize]>,
        replacement: TextRun,
    ) -> crate::Result<Self> {
        let path = path.as_ref();
        let old = self.run_at(path)?;
        let difference = old.try_difference(&replacement, crate::operation::check)?;
        if difference == Difference::None {
            return Ok(self);
        }
        let mut location = Vec::new();
        crate::data::source::reserve_source(&mut location, path.len())?;
        location.extend_from_slice(path);
        validate_run(&replacement, &mut location, "replacement")?;
        let changed = difference == Difference::Meaning;
        let content = Arc::make_mut(self.content.as_mut().expect("checked path"));
        if changed {
            content.alt = None;
        }
        let mut runs = content.parts.as_mut_slice();
        let (&index, ancestors) = path.split_last().expect("nonempty path");
        for &i in ancestors {
            crate::operation::check()?;
            let ancestor = &mut runs[i];
            if changed {
                ancestor.invalidate_alt();
            }
            runs = ancestor.children_mut();
        }
        runs[index] = replacement;
        content.refresh_projection();
        Ok(self)
    }

    /// Replace the complete exact appearance.
    #[must_use]
    pub fn style(mut self, style: crate::theme::TextTheme) -> Self {
        self.style = Some(style);
        self
    }

    /// Remove local appearance without changing content or layout.
    /// The receiving owner's Theme role supplies appearance when this value is used.
    #[must_use]
    pub fn clear_style(mut self) -> Self {
        self.edit_clear_style();
        self
    }

    /// Inspect local appearance presence.
    #[must_use]
    pub const fn get_style(&self) -> Option<&crate::theme::TextTheme> {
        self.style.as_ref()
    }

    /// Supply a whole layout request, including an explicit default reset.
    #[must_use]
    pub fn layout(mut self, layout: TextLayout) -> Self {
        self.layout = Some(layout);
        self
    }

    /// Remove the local layout request, rather than attach a present default.
    /// Passing this value to an existing slot still follows omission/preserve rules.
    #[must_use]
    pub fn clear_layout(mut self) -> Self {
        self.edit_clear_layout();
        self
    }

    /// Distinguish an omitted layout from a present request.
    #[must_use]
    pub const fn get_layout(&self) -> Option<&TextLayout> {
        self.layout.as_ref()
    }

    /// Edit alignment within this text's one layout request.
    #[must_use]
    pub fn alignment(mut self, alignment: TextAlignment) -> Self {
        self.edit_alignment(alignment);
        self
    }

    pub(crate) const fn edit_alignment(&mut self, alignment: TextAlignment) {
        if self.layout.is_none() {
            // The replaced value is known None. Forget only that empty value so
            // this existing const edit does not require const Arc destruction.
            std::mem::forget(self.layout.replace(TextLayout::EMPTY));
        }
        if let Some(layout) = &mut self.layout {
            layout.alignment = Some(alignment);
        }
    }

    pub(crate) const fn alignment_request(&self) -> Option<TextAlignment> {
        match &self.layout {
            Some(layout) => layout.alignment,
            None => None,
        }
    }

    pub(crate) fn try_copy(&self) -> crate::Result<Self> {
        Ok(Self {
            content: self.content.clone(),
            style: self
                .style
                .as_ref()
                .map(crate::theme::TextTheme::try_copy)
                .transpose()?,
            layout: self.layout.clone(),
        })
    }

    pub(crate) fn try_copy_with_source(&self, source: String) -> crate::Result<Self> {
        Ok(Self {
            content: Some(crate::data::source::source_arc(Content::new(
                vec![TextRun::from(source)],
                None,
            ))?),
            style: self
                .style
                .as_ref()
                .map(crate::theme::TextTheme::try_copy)
                .transpose()?,
            layout: self.layout.clone(),
        })
    }

    /// Series and value are plain siblings. The name keeps its own
    /// description and run instructions within the original block layout.
    pub(crate) fn try_with_literals(
        &self,
        prefix: Option<&str>,
        suffix: String,
    ) -> crate::Result<Self> {
        use crate::data::source::{
            collect_source, copy_source_string, reserve_source_string, source_arc,
        };
        if !self.needs_prose() {
            let name = self.required_source("literal name")?;
            let mut literal = copy_source_string(prefix.unwrap_or_default())?;
            reserve_source_string(&mut literal, name.len())?;
            literal.push_str(name);
            reserve_source_string(&mut literal, suffix.len())?;
            literal.push_str(&suffix);
            return self.try_copy_with_source(literal);
        }
        let children = collect_source(self.parts().iter().map(|run| Ok(run.clone())))?;
        let mut name = TextRun::span(children);
        if let Some(alt) = self.get_alt_text() {
            name = name.alt_text(copy_source_string(alt)?);
        }
        let mut parts = Vec::new();
        if let Some(prefix) = prefix {
            push(&mut parts, TextRun::from(copy_source_string(prefix)?))?;
        }
        push(&mut parts, name)?;
        push(&mut parts, TextRun::from(suffix))?;
        let mut composed = self.try_copy()?;
        composed.content = Some(source_arc(Content {
            projection: Some(Content::project(&parts, crate::operation::check)?),
            parts,
            markup: None,
            alt: None,
        })?);
        Ok(composed)
    }

    pub(crate) fn appearance<'a>(
        &'a self,
        role: impl Into<TextAppearance<'a>>,
    ) -> TextAppearance<'a> {
        let role = role.into();
        TextAppearance {
            theme: self.style.as_ref().unwrap_or(role.theme),
            exact_override: self.style.is_some() || role.exact_override,
            layout: self.layout.as_ref().or(role.layout),
        }
    }

    pub(crate) fn resolved_alignment(&self, default: TextAlignment) -> TextAlignment {
        self.alignment_request().unwrap_or(default)
    }
}

impl Text {
    pub(crate) const UNSET: Self = Self {
        content: None,
        style: None,
        layout: None,
    };

    pub(crate) fn appearance_only(&self) -> Self {
        Self {
            content: None,
            style: self.style.clone(),
            layout: self.layout.clone(),
        }
    }

    pub(crate) fn apply_appearance(&mut self, appearance: Self) {
        self.style = appearance.style;
        self.layout = appearance.layout;
    }

    pub(crate) const fn is_provided(&self) -> bool {
        self.content.is_some()
    }

    pub(crate) const fn provided(&self) -> Option<&Self> {
        if self.is_provided() {
            Some(self)
        } else {
            None
        }
    }

    pub(crate) fn validate_plain_content(text: &str, role: &str) -> crate::Result<()> {
        validate_for(text, role)
    }

    pub(crate) fn validate_content(&self, role: &str) -> crate::Result<()> {
        if !self.is_provided() {
            return Err(crate::Error::Render(
                format!("{role}: required text source is unset").into(),
            ));
        }
        if let [TextRun::Plain(_)] = self.parts() {
            if self.get_markup_source().is_none() {
                return validate_for(self.as_str(), role);
            }
        }
        let mut path = Vec::new();
        for (index, run) in self.parts().iter().enumerate() {
            push(&mut path, index)?;
            validate_run(run, &mut path, role)?;
            path.pop();
        }
        Ok(())
    }

    /// A string-only consumer must not discard any part of the declaration.
    pub(crate) fn needs_prose(&self) -> bool {
        self.is_provided()
            && (self.get_alt_text().is_some()
                || self.get_markup_source().is_some()
                || !matches!(self.parts(), [run @ TextRun::Plain(_)] if run.get_style().is_none() && run.get_alt_text().is_none()))
    }

    pub(crate) fn require_literal(&self, role: &str) -> crate::Result<()> {
        if self.needs_prose() {
            self.validate_content(role)?;
            return Err(crate::Error::Data(
                format!("{role}: a literal string cannot represent this rich text declaration")
                    .into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn required_source(&self, role: &str) -> crate::Result<&str> {
        self.validate_content(role)?;
        self.require_literal(role)?;
        Ok(self.as_str())
    }

    pub(crate) fn edit_style(&mut self, style: crate::theme::TextTheme) {
        self.style = Some(style);
    }
    pub(crate) fn edit_layout(&mut self, layout: TextLayout) {
        self.layout = Some(layout);
    }
    pub(crate) fn edit_clear_style(&mut self) {
        self.style = None;
    }
    pub(crate) fn edit_clear_layout(&mut self) {
        self.layout = None;
    }
    pub(crate) fn resolve_source(&self, source: String) -> crate::Result<Text> {
        if self.is_provided() {
            self.try_copy()
        } else {
            self.try_copy_with_source(source)
        }
    }
    pub(crate) fn resolve_generated(&self, mut generated: Text) -> crate::Result<Text> {
        if self.is_provided() {
            return self.try_copy();
        }
        generated.style = self
            .style
            .as_ref()
            .map(crate::theme::TextTheme::try_copy)
            .transpose()?;
        generated.layout.clone_from(&self.layout);
        Ok(generated)
    }
    pub(crate) fn observe_feedback(
        &self,
        round: &mut crate::layout::kernel::FeedbackRound,
    ) -> crate::Result<()> {
        round.observe_count(usize::from(self.is_provided()))?;
        round.observe_authored_text(self)
    }

    pub(crate) fn replace_from(&mut self, incoming: Text) -> crate::Result<()> {
        if !incoming.is_provided() {
            return Err(crate::Error::Render(
                "text replacement: required text source is unset".into(),
            ));
        }
        self.content = incoming.content;
        if incoming.style.is_some() {
            self.style = incoming.style;
        }
        if incoming.layout.is_some() {
            self.layout = incoming.layout;
        }
        Ok(())
    }
}

impl From<String> for Text {
    fn from(source: String) -> Self {
        Self::new(source)
    }
}

impl From<&str> for Text {
    fn from(source: &str) -> Self {
        Self::new(source)
    }
}

impl From<&String> for Text {
    fn from(source: &String) -> Self {
        Self::new(source)
    }
}
