//! Declaration ranges in logical UTF-8 order. Only the paragraph planner
//! decides bidi, script, shaping and line boundaries.

pub(crate) mod boxes;

use super::{
    canonical, ExactRational as Q, FontScale, FontStack, PreparedFontEnvironment, RequestedWeight,
    ResolvedFontPair, TextPlanError,
};
use crate::data::source::{
    collect_source, copy_source_string, reserve_source, reserve_source_string,
};
use crate::text::{FontStyle, TextRunSize};
use crate::{Color, Error, Text, TextRun};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Style {
    pub(crate) stack: Arc<FontStack>,
    math_stack: Option<Arc<FontStack>>,
    native_alphabet: Option<crate::text::math::Alphabet>,
    pub(crate) weight: crate::text::TextWeight,
    pub(crate) slant: FontStyle,
    pub(crate) language: Option<Arc<String>>,
    pub(crate) features: Arc<Vec<(String, u32)>>,
    // A multiple of the fitted block size or a fixed number of px.
    pub(super) size: Q,
    pub(super) fixed: bool,
    pub(crate) paint: Color,
    pub(super) underline: bool,
    pub(super) strike: bool,
    dx: Q,
    rise_px: Q,
    rise_em: Q,
}

fn number(value: f64) -> Result<Q, TextPlanError> {
    if value == 0.0 {
        return Ok(Q::ZERO);
    }
    Q::design(if value < 0.0 { -1 } else { 1 }, value.abs(), 1024)
}

impl Style {
    fn root(theme: &crate::theme::TextTheme) -> Result<Self, TextPlanError> {
        Ok(Self {
            stack: Arc::new(theme.get_stack().try_copy()?),
            math_stack: None,
            native_alphabet: None,
            weight: theme.get_weight(),
            slant: FontStyle::Normal,
            language: None,
            features: Arc::default(),
            size: Q::Small(1, 1),
            fixed: false,
            paint: theme.get_color(),
            underline: false,
            strike: false,
            dx: Q::ZERO,
            rise_px: Q::ZERO,
            rise_em: Q::ZERO,
        })
    }

    pub(crate) fn request(&self) -> RequestedWeight {
        RequestedWeight::styled(self.weight, self.slant)
    }

    fn same_shape(&self, other: &Self) -> bool {
        self.native_alphabet == other.native_alphabet
            && self.request() == other.request()
            && self.stack == other.stack
            && self.size == other.size
            && self.fixed == other.fixed
            && self.language == other.language
            && self.features == other.features
    }

    /// Convert only the final selected em, including fixed-size descendants,
    /// with the same exact factors used to place the glyphs.
    pub(crate) fn font_size(&self, block: f64) -> crate::Result<f64> {
        let (n, d) = self
            .size
            .multiply(&number(if self.fixed { 1.0 } else { block })?)?
            .parts();
        let size = crate::numeric::binary::signed_ratio(n, d.into_parts().1)?;
        if size <= 0.0 {
            return Err(TextPlanError::InvalidFontSize.into());
        }
        Ok(size)
    }

    pub(super) fn scale<'a>(&'a self, block: FontScale<'a>) -> FontScale<'a> {
        FontScale {
            factor: Some(&self.size),
            ..if self.fixed { 1.0.into() } else { block }
        }
    }

    pub(super) fn offsets(&self, block: FontScale<'_>) -> Result<(i64, i64), TextPlanError> {
        let px = Q::Small(1024, 1);
        let rise = super::scale_design(1, block, 1)?
            .multiply(&self.rise_em)?
            .add(&self.rise_px.multiply(&px)?, "baseline shift")?;
        Ok((
            self.dx.multiply(&px)?.nearest_even_i64("inline shift")?,
            rise.nearest_even_i64("baseline shift")?,
        ))
    }

    fn child(&self, run: &TextRun) -> Result<Self, TextPlanError> {
        let mut style = self.clone();
        // Prose scripts default to 71% em with a shift relative to the
        // immediate parent. Explicit size replaces the script's default.
        if matches!(run, TextRun::Subscript(_) | TextRun::Superscript(_)) {
            let shift = if matches!(run, TextRun::Subscript(_)) {
                -1
            } else {
                2
            };
            let rise = if style.fixed {
                &mut style.rise_px
            } else {
                &mut style.rise_em
            };
            *rise = rise.add(&style.size.multiply(&Q::Small(shift, 5))?, "script shift")?;
            style.size = style.size.multiply(&Q::Small(71, 100))?;
        }
        if let Some(local) = run.get_style() {
            if let Some(stack) = local.family_ref() {
                style.stack = Arc::new(stack.try_copy()?);
            }
            if let Some(stack) = local.math_family_ref() {
                style.math_stack = Some(Arc::new(stack.try_copy()?));
            }
            style.weight = local.get_weight().unwrap_or(style.weight);
            style.slant = local.get_font_style().unwrap_or(style.slant);
            style.paint = local.get_color().unwrap_or(style.paint);
            style.underline = local.get_underline().unwrap_or(style.underline);
            style.strike = local.get_strikethrough().unwrap_or(style.strike);
            match local.get_font_size() {
                Some(TextRunSize::Px(px)) => {
                    style.size = number(px)?;
                    style.fixed = true;
                }
                Some(TextRunSize::Em(em)) => style.size = self.size.multiply(&number(em)?)?,
                None => {}
            }
            if let Some((x, y)) = local.get_offset() {
                style.dx = style.dx.add(&number(x)?, "inline offset")?;
                style.rise_px = style.rise_px.add(&number(y)?, "baseline offset")?;
            }
            if let Some(language) = local.get_language() {
                style.language = if language.eq_ignore_ascii_case("und") {
                    None
                } else {
                    let mut language = copy_source_string(language)?;
                    language.make_ascii_lowercase();
                    Some(Arc::new(language))
                };
            }
            if let Some(features) = local.get_features() {
                style.features = Arc::new(collect_source(
                    features
                        .iter()
                        .map(|(tag, value)| Ok((copy_source_string(tag)?, *value))),
                )?);
            }
        }
        Ok(style)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Span {
    end: usize,
    style: Arc<Style>,
    shape: usize,
    first_piece: usize,
    object: Option<Arc<boxes::Object>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Styles {
    root: Arc<Style>,
    spans: Arc<Vec<Span>>,
    original: Option<Arc<Text>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Prose {
    theme: crate::theme::TextTheme,
    source: String,
    styles: Option<Styles>,
}

impl Prose {
    pub(crate) fn new(text: &Text, theme: &crate::theme::TextTheme) -> crate::Result<Self> {
        text.validate_content("text measurement")?;
        let root = Arc::new(Style::root(theme)?);
        let mut source = String::new();
        let mut spans = Vec::new();
        for run in text.parts() {
            append(run, &root, &mut source, &mut spans, true)?;
        }
        // Uniform and alt-only trees still own their source and semantics.
        let styles = if text.needs_prose() {
            let mut styles = Styles::new(root, spans, &source)?;
            styles.original = Some(Arc::new(text.try_copy()?));
            Some(styles)
        } else {
            None
        };
        Ok(Self {
            source,
            styles,
            theme: theme.try_copy()?,
        })
    }

    pub(crate) fn original(&self) -> &Text {
        self.styles
            .as_ref()
            .and_then(|s| s.original.as_deref())
            .expect("prepared authored prose")
    }

    pub(crate) fn matches(&self, text: &Text, theme: &crate::theme::TextTheme) -> bool {
        &self.theme == theme && self.original() == text
    }

    pub(crate) fn requirements(&self) -> impl Iterator<Item = (&str, &FontStack, RequestedWeight)> {
        self.styles
            .as_ref()
            .expect("authored prose")
            .requests(&self.source)
            .map(|(value, span)| (value, span.style.stack.as_ref(), span.style.request()))
    }

    /// Shape a metric in the first consumed run, including its font pair
    /// and size. A fully overridden block need not have a usable root face.
    pub(crate) fn metric_styles(&self, metric: &str) -> crate::Result<Styles> {
        let styles = self.styles.as_ref().expect("authored prose");
        let style = styles.style(0).clone();
        let mut spans = Vec::new();
        push(&mut spans, metric.len(), style.clone(), None)?;
        Styles::new(style, spans, metric)
    }

    pub(crate) fn display(&self) -> (&str, Option<&Styles>) {
        (&self.source, self.styles.as_ref())
    }

    pub(crate) fn admit(
        &self,
        environment: &PreparedFontEnvironment,
        stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
    ) -> crate::Result<()> {
        if let Some(styles) = &self.styles {
            styles.admit(&self.source, environment, stage, true)?;
        } else {
            environment.admit_text(
                self.theme.get_stack(),
                self.theme.get_weight().into(),
                &self.source,
                stage,
            )?;
        }
        Ok(())
    }

    /// Keep the range map inseparable from its display bytes when entering
    /// the ordinary width, fitting and abbreviation program.
    pub(crate) fn measure(
        &self,
        context: &crate::text::TextRequestContext<'_, '_>,
        appearance: crate::text::TextAppearance<'_>,
        width: i64,
        alignment: super::PhysicalTextAlignment,
        owner: &str,
        scope: &crate::layout::fit::FitScope,
    ) -> crate::Result<crate::layout::fit::FitOutcome<super::ResolvedTextPlan>> {
        let mut request = *context;
        request.trial.styles = self.styles.as_ref();
        super::request::measure_quanta(
            &request,
            &self.source,
            appearance,
            width,
            alignment,
            owner,
            scope,
        )
    }
}

pub(super) const OBJECT: char = '\u{fffc}';

fn append(
    run: &TextRun,
    parent: &Style,
    source: &mut String,
    spans: &mut Vec<Span>,
    outer: bool,
) -> crate::Result<()> {
    let mut pending = Vec::new();
    reserve_source(&mut pending, 1)?;
    pending.push((run, parent.clone()));
    while let Some((run, parent)) = pending.pop() {
        crate::operation::check()?;
        let child = parent.child(run)?;
        match run {
            TextRun::Plain(_) => {
                let child = Style {
                    math_stack: None,
                    ..child
                };
                let s = run.get_source().expect("literal leaf");
                reserve_source_string(source, s.len())?;
                source.push_str(s);
                if !s.is_empty() || spans.is_empty() {
                    push(spans, source.len(), Arc::new(child), None)?;
                }
            }
            TextRun::Formula(_) | TextRun::Math(_) | TextRun::Scripts(_) => {
                // One neutral U+FFFC per indivisible piece for UAX #14,
                // one shape span for the entire formula for UAX #9. A line
                // takes a contiguous subrange before visual reordering.
                let reference = Arc::new(child.math_reference());
                let object = Arc::new(boxes::Object::new(run.clone(), child, outer)?);
                let count = object.pieces();
                reserve_source_string(
                    source,
                    count
                        .checked_mul(OBJECT.len_utf8())
                        .ok_or(TextPlanError::SourceTooLong)?,
                )?;
                source.extend(std::iter::repeat_n(OBJECT, count));
                push(spans, source.len(), reference, Some(object))?;
            }
            _ => {
                reserve_source(&mut pending, run.children().len())?;
                pending.extend(
                    run.children()
                        .iter()
                        .rev()
                        .map(|nested| (nested, child.clone())),
                );
            }
        }
    }
    Ok(())
}

fn push(
    spans: &mut Vec<Span>,
    end: usize,
    style: Arc<Style>,
    object: Option<Arc<boxes::Object>>,
) -> crate::Result<()> {
    if spans.last().is_some_and(|span| span.end == 0) {
        spans.pop();
    }
    let mut shape = spans.len();
    if let Some(prev) = spans
        .last_mut()
        .filter(|s| s.object.is_none() && object.is_none())
    {
        if prev.style == style {
            prev.end = end;
            return Ok(());
        }
        if prev.style.same_shape(&style) {
            shape = prev.shape;
        }
    }
    reserve_source(spans, 1)?;
    spans.push(Span {
        end,
        style,
        shape,
        first_piece: 0,
        object,
    });
    Ok(())
}

impl Styles {
    fn new(root: Arc<Style>, mut spans: Vec<Span>, source: &str) -> crate::Result<Self> {
        if spans.is_empty() {
            push(&mut spans, 0, root.clone(), None)?;
        }
        let mut index = 0;
        for (start, grapheme) in source.grapheme_indices(true) {
            crate::operation::check()?;
            let end = start + grapheme.len();
            if spans[index].end < end {
                if grapheme != "\r\n" {
                    return Err(conflict(source, start, end, "grapheme"));
                }
                // One nonpainting separator, even across two declarations.
                spans[index].end = end;
            }
            while index < spans.len() && spans[index].end == end {
                index += 1;
            }
        }
        spans.dedup_by_key(|s| s.end);
        Ok(Self {
            root,
            spans: Arc::new(spans),
            original: None,
        })
    }

    fn index(&self, byte: usize) -> usize {
        self.spans
            .partition_point(|span| span.end <= byte)
            .min(self.spans.len() - 1)
    }
    pub(super) fn has_objects(&self) -> bool {
        self.spans.iter().any(|span| span.object.is_some())
    }

    pub(super) fn object(&self, byte: usize) -> Option<&Arc<boxes::Object>> {
        self.spans[self.index(byte)].object.as_ref()
    }
    fn piece(&self, byte: usize) -> usize {
        self.spans[self.index(byte)].first_piece + (byte - self.start(byte)) / OBJECT.len_utf8()
    }
    pub(super) fn interval(
        &self,
        span: super::TextSourceSpan,
    ) -> Option<(&boxes::Object, std::ops::Range<usize>)> {
        let range = span.range();
        let object = self.object(range.start)?;
        let start = self.piece(range.start);
        Some((object, start..start + range.len() / OBJECT.len_utf8()))
    }
    pub(super) fn style(&self, byte: usize) -> &Arc<Style> {
        &self.spans[self.index(byte)].style
    }
    pub(super) fn shape(&self, byte: usize) -> usize {
        self.spans[self.index(byte)].shape
    }
    pub(super) fn start(&self, byte: usize) -> usize {
        self.index(byte)
            .checked_sub(1)
            .map_or(0, |i| self.spans[i].end)
    }
    pub(super) fn end(&self, byte: usize) -> usize {
        self.spans[self.index(byte)].end
    }

    /// Synthetic markers inherit the block, not an omitted font or script.
    pub(super) fn view(&self, source: &str, map: &[super::DisplayFragment]) -> crate::Result<Self> {
        let mut spans = Vec::new();
        for part in map.iter().filter(|part| !part.display.is_empty()) {
            if let Some(range) = &part.original {
                let mut at = range.start;
                while at < range.end {
                    let end = self.end(at).min(range.end);
                    push(
                        &mut spans,
                        part.display.start + (end - range.start),
                        self.style(at).clone(),
                        self.object(at).cloned(),
                    )?;
                    if self.object(at).is_some() {
                        spans.last_mut().expect("retained object").first_piece = self.piece(at);
                    }
                    at = end;
                }
            } else {
                push(&mut spans, part.display.end, self.root.clone(), None)?;
            }
        }
        let mut view = Self::new(self.root.clone(), spans, source)?;
        view.original.clone_from(&self.original);
        Ok(view)
    }

    // Keep contiguous selection units together across paint changes.
    // Objects only register their reference pair, never the placeholder.
    fn requests<'a>(&'a self, source: &'a str) -> impl Iterator<Item = (&'a str, &'a Span)> {
        let mut start = 0;
        self.spans
            .iter()
            .enumerate()
            .filter_map(move |(index, span)| {
                if self.spans.get(index + 1).is_some_and(|next| {
                    span.object.is_none()
                        && next.object.is_none()
                        && next.style.stack == span.style.stack
                        && next.style.request() == span.style.request()
                }) {
                    return None;
                }
                let value = if span.object.is_some() {
                    ""
                } else {
                    &source[start..span.end]
                };
                start = span.end;
                Some((value, span))
            })
    }

    fn admit(
        &self,
        source: &str,
        environment: &PreparedFontEnvironment,
        mut stage: Option<&mut crate::layout::kernel::PreparedStage<'_>>,
        prepare_objects: bool,
    ) -> Result<(), TextPlanError> {
        for (value, span) in self.requests(source) {
            environment.admit_text(
                &span.style.stack,
                span.style.request(),
                value,
                stage.as_deref_mut(),
            )?;
            if let Some(object) = span.object.as_ref().filter(|_| prepare_objects) {
                object.prepare(environment)?;
            }
        }
        Ok(())
    }
}

/// Acquire one completed selection per used pair after admitting all ranges.
pub(super) struct Pairs {
    pairs: Vec<ResolvedFontPair>,
    indices: Vec<usize>,
}

impl Pairs {
    pub(super) fn new(
        environment: &PreparedFontEnvironment,
        input: &super::TextPlanInput<'_>,
        styles: Option<&Styles>,
    ) -> Result<Self, TextPlanError> {
        if let Some(styles) = styles {
            styles.admit(input.source, environment, None, true)?;
            return Self::admitted(environment, styles);
        }
        environment.admit_text(input.stack, input.weight.into(), input.source, None)?;
        let mut pairs = Vec::new();
        reserve_source(&mut pairs, 1)?;
        pairs.push(
            environment
                .prepared_pair(input.stack, input.weight.into())?
                .ok_or(TextPlanError::MissingPreparedPair)?,
        );
        Ok(Self {
            pairs,
            indices: Vec::new(),
        })
    }

    fn admitted(
        environment: &PreparedFontEnvironment,
        styles: &Styles,
    ) -> Result<Self, TextPlanError> {
        let mut pairs = Vec::new();
        let mut indices = Vec::new();
        let select = |stack: &FontStack, weight: RequestedWeight| {
            environment
                .prepared_pair(stack, weight)?
                .ok_or(TextPlanError::MissingPreparedPair)
        };
        reserve_source(&mut indices, styles.spans.len())?;
        let mut keys: Vec<&Style> = Vec::new();
        for span in styles.spans.iter() {
            let style = &span.style;
            let prior = keys
                .iter()
                .position(|s| s.request() == style.request() && s.stack == style.stack);
            let index = if let Some(prior) = prior {
                prior
            } else {
                reserve_source(&mut keys, 1)?;
                reserve_source(&mut pairs, 1)?;
                keys.push(style);
                pairs.push(select(&style.stack, style.request())?);
                pairs.len() - 1
            };
            indices.push(index);
        }
        Ok(Self { pairs, indices })
    }

    pub(super) fn at(&self, styles: Option<&Styles>, byte: usize) -> &ResolvedFontPair {
        &self.pairs[styles.map_or(0, |s| self.indices[s.index(byte)])]
    }

    pub(super) fn finish(
        self,
        styles: Option<&Styles>,
    ) -> crate::Result<(canonical::PairProvenance, Option<Arc<Coverage>>)> {
        let mut pairs = self.pairs.into_iter();
        let first = pairs.next().expect("at least one pair").provenance;
        let coverage = if let Some(styles) = styles {
            let remaining = collect_source(pairs.map(|pair| Ok(pair.provenance)))?;
            Some(Arc::new(Coverage {
                styles: styles.clone(),
                indices: self.indices,
                remaining,
            }))
        } else {
            None
        };
        Ok((first, coverage))
    }
}

/// Retain the exact request and candidate identities for every display span,
/// including nonpainting separators and empty lines. Pair zero in this local
/// table lives in the common content, independently of its operation ordinal.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Coverage {
    styles: Styles,
    indices: Vec<usize>,
    remaining: Vec<canonical::PairProvenance>,
}

impl Coverage {
    pub(crate) fn original(&self) -> Option<&Text> {
        self.styles.original.as_deref()
    }
    pub(crate) fn pair<'a>(
        &'a self,
        primary: &'a canonical::PairProvenance,
        byte: usize,
    ) -> &'a canonical::PairProvenance {
        let index = self.indices[self.styles.index(byte)];
        index.checked_sub(1).map_or(primary, |i| &self.remaining[i])
    }

    pub(crate) fn segments<'a>(
        &'a self,
        primary: &'a canonical::PairProvenance,
    ) -> impl Iterator<
        Item = (
            std::ops::Range<usize>,
            &'a FontStack,
            &'a canonical::PairProvenance,
        ),
    > {
        let mut start = 0;
        self.styles
            .spans
            .iter()
            .zip(&self.indices)
            .map(move |(span, &index)| {
                let pair = index.checked_sub(1).map_or(primary, |i| &self.remaining[i]);
                // The neutral U+FFFC represents no cmap request. Its actual
                // shaped sources and their pairs are retained in the box.
                let range = start..if span.object.is_some() {
                    start
                } else {
                    span.end
                };
                start = span.end;
                (range, span.style.stack.as_ref(), pair)
            })
    }
}

pub(super) fn conflict(source: &str, start: usize, end: usize, unit: &str) -> Error {
    Error::Data(format!(
        "incompatible text styles in indivisible {unit} {:?} at display bytes {start}..{end}; style the complete cluster",
        &source[start..end]
    ).into())
}
