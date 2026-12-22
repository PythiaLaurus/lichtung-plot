//! Built-in construction data and private operation-local appearance resolution.

#![deny(missing_docs)]

use std::sync::{Arc, Mutex, OnceLock};

use sha2::{Digest, Sha256};

use super::{
    AnnotationTextRoles, AnnotationTheme, AxisSpacing, AxisTextRoles, AxisTheme,
    CompositionTextRoles, ContrastTextRoles, FrameSides, FrameTheme, GuideTextRoles, LegendTheme,
    MarkTheme, RootTextRoles, StrokeTheme, Theme, TickTheme, TypographyTheme,
};
use crate::font::canonical::PreparedFontEnvironment;
use crate::layout::text::inline::Prose;
use crate::layout::{
    PhysicalTextAlignment, ResolvedTextPlan, TextLineHeight, TextPlanInput, TextPlanProvenance,
};
use crate::style::LinePattern;
use crate::theme::{color_from_rgb, Color};
use crate::theme::{
    AccentPalette, ColorScales, DivergingGradient, OpaqueColor, QualitativePalette,
    SequentialGradient,
};
use crate::{text::TextWeight, Error};

/// Base axis tick-label font size in actual CSS pixels.
const TICK_FONT_SIZE: u32 = 16;

const MUTED_TEXT: (u8, u8, u8) = (80, 80, 80);
const SIGNIFICANCE_FONT_SIZE: u32 = 16;

/// A theme's full resolved visual specification. Layout and renderers consume
/// this value to produce concrete backend styles and layout decisions.
#[derive(Debug, Clone)]
pub(crate) struct ResolvedTheme {
    pub(crate) text_layouts: crate::text::roles::TextRoles,
    appearance: Theme,
    /// An explicit Plot inside Canvas composes over the Canvas owner's surface.
    pub(crate) canvas_surface_override: Option<Color>,
    /// Structural paper immediately below the mounted panel.
    /// A transparent override marks a placement whose underlay is unknown.
    pub(crate) panel_underlay: Option<Color>,
}

impl std::ops::Deref for ResolvedTheme {
    type Target = Theme;
    fn deref(&self) -> &Theme {
        &self.appearance
    }
}

impl std::ops::DerefMut for ResolvedTheme {
    fn deref_mut(&mut self) -> &mut Theme {
        &mut self.appearance
    }
}

#[derive(Debug, Default)]
struct TextQueryCache {
    profiles: Vec<usize>,
    entries: Vec<CachedTextQuery>,
    exact: Vec<TextQueryIndex>,
    shaping: Vec<TextQueryIndex>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct TextQueryIndex {
    fingerprint: [u8; 32],
    entry: usize,
}

impl TextQueryCache {
    fn profile_entry(&self, input: &TextPlanInput<'_>) -> Option<usize> {
        let (mut low, mut high) = (0, self.profiles.len());
        while low < high {
            let middle = low + (high - low) / 2;
            let index = self.profiles[middle];
            match self.compare_profile(index, input) {
                std::cmp::Ordering::Less => low = middle + 1,
                std::cmp::Ordering::Greater => high = middle,
                std::cmp::Ordering::Equal => {
                    if self.entries[index].appearance.stack.same(input.stack) {
                        return Some(index);
                    }
                    // Distinct literal stacks can share source/size/weight. They
                    // stay distinct; inspect only this equal-source interval.
                    for direction in [false, true] {
                        let mut position = middle;
                        loop {
                            position = if direction {
                                position + 1
                            } else {
                                let Some(previous) = position.checked_sub(1) else {
                                    break;
                                };
                                previous
                            };
                            if position == self.profiles.len() {
                                break;
                            }
                            let index = self.profiles[position];
                            if self.compare_profile(index, input) != std::cmp::Ordering::Equal {
                                break;
                            }
                            if self.entries[index].appearance.stack.same(input.stack) {
                                return Some(index);
                            }
                        }
                    }
                    return None;
                }
            }
        }
        None
    }

    fn compare_profile(&self, index: usize, input: &TextPlanInput<'_>) -> std::cmp::Ordering {
        let entry = &self.entries[index];
        let metadata = (
            entry.direction as u8,
            entry.source.len(),
            entry.appearance.font_size.to_bits(),
            entry.appearance.weight as u8,
        )
            .cmp(&(
                input.direction as u8,
                input.source.len(),
                input.font_size.to_bits(),
                input.weight as u8,
            ));
        if metadata != std::cmp::Ordering::Equal {
            return metadata;
        }
        if std::ptr::eq(entry.source.as_str(), input.source) {
            return std::cmp::Ordering::Equal;
        }
        for index in 0..input.source.len() {
            let ordering = entry.source.as_bytes()[index].cmp(&input.source.as_bytes()[index]);
            if ordering != std::cmp::Ordering::Equal {
                return ordering;
            }
        }
        std::cmp::Ordering::Equal
    }

    fn profile_insertion_point(&self, input: &TextPlanInput<'_>) -> usize {
        let (mut low, mut high) = (0, self.profiles.len());
        while low < high {
            let middle = low + (high - low) / 2;
            if self.compare_profile(self.profiles[middle], input) == std::cmp::Ordering::Less {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    fn query_key(&self, input: &TextPlanInput<'_>, preferred_lines: Option<usize>) -> TextQueryKey {
        let shaping_entry = self.profile_entry(input);

        let shaping_state = if let Some(index) = shaping_entry {
            self.entries[index].shaping_state.clone()
        } else {
            CachedTextQuery::shaping_state(input)
        };
        TextQueryKey {
            shaping_entry,
            shaping_fingerprint: shaping_state.clone().finalize().into(),
            fingerprint: CachedTextQuery::presentation_fingerprint(
                shaping_state.clone(),
                input,
                preferred_lines,
            ),
            shaping_state,
            observed_entries: self.entries.len(),
        }
    }
    fn lower_bound(index: &[TextQueryIndex], fingerprint: [u8; 32]) -> usize {
        let (mut low, mut high) = (0, index.len());
        while low < high {
            let middle = low + (high - low) / 2;
            if index[middle].fingerprint < fingerprint {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    fn find_query(
        &self,
        index: &[TextQueryIndex],
        fingerprint: [u8; 32],
        key: (&TextPlanInput<'_>, Option<usize>),
        exact: bool,

        shaping_entry: Option<usize>,
    ) -> Option<usize> {
        let (input, preferred_lines) = key;
        let start = Self::lower_bound(index, fingerprint);
        for candidate in &index[start..] {
            if candidate.fingerprint != fingerprint {
                break;
            }
            let query = &self.entries[candidate.entry];
            if shaping_entry == Some(query.shaping_entry)
                && (!exact
                    || (query.width == input.maximum_width_quanta
                        && query.matches_presentation(input, preferred_lines)))
            {
                return Some(candidate.entry);
            }
        }
        None
    }

    fn reserve<T>(values: &mut Vec<T>) -> Result<(), Error> {
        if values.len() < values.capacity() {
            return Ok(());
        }
        let capacity = values
            .len()
            .checked_add(1)
            .and_then(|required| {
                values
                    .capacity()
                    .checked_mul(2)
                    .map(|doubled| required.max(doubled))
            })
            .ok_or_else(|| Error::Render("text query cache capacity overflow".into()))?;

        crate::operation::check()?;
        values
            .try_reserve_exact(capacity - values.len())
            .map_err(|_| Error::Render("cannot reserve text query cache".into()))
    }

    fn insertion_point(index: &[TextQueryIndex], value: TextQueryIndex) -> usize {
        let (mut low, mut high) = (0, index.len());
        while low < high {
            let middle = low + (high - low) / 2;
            if index[middle] < value {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }
}

#[derive(Debug)]
struct CachedTextQuery {
    direction: crate::text::TextDirection,
    shaping_entry: usize,
    shaping_state: Sha256,
    source: Arc<String>,
    appearance: TextTheme,
    alignment: PhysicalTextAlignment,
    owner: String,
    pair_ordinal: u32,
    exact_override: bool,
    width: i64,
    preferred_lines: Option<usize>,
    unwrapped_width: Option<i64>,
    result: CachedTextResult,
}

#[derive(Debug, Clone)]
enum CachedTextResult {
    Plan(ResolvedTextPlan),
    /// Lookup-only result: reuse analysis, never this plan's width-specific lines.
    Reflow(ResolvedTextPlan),
    PreferredWidth(i64),
}

struct TextQueryKey {
    observed_entries: usize,
    shaping_entry: Option<usize>,
    shaping_state: Sha256,
    shaping_fingerprint: [u8; 32],
    fingerprint: [u8; 32],
}

impl CachedTextQuery {
    fn shaping_state(input: &TextPlanInput<'_>) -> Sha256 {
        let mut hash = Sha256::new();
        // The complete, unnormalized source fixes paragraph bidi and scripts;
        // language and Unicode policy are fixed for this renderer. The memo is
        // shared only together with its immutable operation font environment.
        hash.update((input.source.len() as u64).to_le_bytes());
        hash.update(input.source.as_bytes());
        hash.update([input.direction as u8]);
        input.stack.hash_into(&mut hash);

        hash.update(input.font_size.to_le_bytes());
        hash.update([match input.weight {
            TextWeight::Normal => 0,
            TextWeight::Semibold => 1,
            TextWeight::Bold => 2,
        }]);
        hash
    }

    fn presentation_fingerprint(
        mut hash: Sha256,
        input: &TextPlanInput<'_>,
        preferred_lines: Option<usize>,
    ) -> [u8; 32] {
        hash.update((input.provenance.owner.len() as u64).to_le_bytes());
        hash.update(input.provenance.owner.as_bytes());
        hash.update(input.provenance.pair_ordinal.to_le_bytes());
        hash.update(input.maximum_width_quanta.to_le_bytes());
        hash.update([match input.alignment {
            PhysicalTextAlignment::Start => 0,
            PhysicalTextAlignment::Center => 1,
            PhysicalTextAlignment::End => 2,
        }]);
        match input.line_height {
            TextLineHeight::Multiplier(value) => {
                hash.update([0]);
                hash.update(value.to_bits().to_le_bytes());
            }
            TextLineHeight::ResolvedQuanta(value) => {
                hash.update([1]);
                hash.update(value.to_le_bytes());
            }
        }
        hash.update([
            input.paint.red(),
            input.paint.green(),
            input.paint.blue(),
            u8::from(input.exact_override),
        ]);
        hash.update(input.paint.get_alpha().to_bits().to_le_bytes());
        hash.update([u8::from(preferred_lines.is_some())]);
        if let Some(lines) = preferred_lines {
            hash.update((lines as u64).to_le_bytes());
        }
        hash.finalize().into()
    }

    fn matches_presentation(
        &self,
        input: &TextPlanInput<'_>,
        preferred_lines: Option<usize>,
    ) -> bool {
        self.appearance.paint == input.paint
            && input.line_height
                == TextLineHeight::Multiplier(self.appearance.line_height_multiplier)
            && self.alignment == input.alignment
            && self.pair_ordinal == input.provenance.pair_ordinal
            && self.exact_override == input.exact_override
            && self.preferred_lines == preferred_lines
            && crate::font::canonical::same_bytes(&self.owner, &input.provenance.owner)
    }

    fn matches_width(&self, width: i64) -> bool {
        self.width == width
            || self
                .unwrapped_width
                .is_some_and(|required| required <= width)
    }
}

impl PartialEq for ResolvedTheme {
    fn eq(&self, other: &Self) -> bool {
        self.non_text_eq(other)
            && self.axes == other.axes
            && self.legend == other.legend
            && self.composition == other.composition
            && self.typography == other.typography
            && self.text_layouts == other.text_layouts
    }
}

impl ResolvedTheme {
    pub(crate) fn apply_text_defaults(&mut self, kind: crate::plots::PlotKind) {
        if kind == crate::plots::PlotKind::Heatmap {
            for side in 0..2 {
                if self.text_layouts.ticks[side].is_none() {
                    self.text_layouts.ticks[side] = Some(
                        crate::text::TextLayout::default()
                            .wrapping(crate::text::TextWrapping::NoSoftWrap)
                            .overflow(crate::text::TextOverflow::ellipsis(
                                crate::text::TextEllipsis::new(crate::text::TextElision::End)
                                    .marker("...")
                                    .distinct(true),
                                crate::text::TextFailure::Error,
                            )),
                    );
                }
            }
        }
    }
    pub(crate) fn tick_text_appearance(
        &self,
        side: crate::layout::AxisSide,
    ) -> crate::text::TextAppearance<'_> {
        crate::text::TextAppearance::from(&self.typography.axes.tick_label).layout(
            self.text_layouts.ticks[usize::from(side == crate::layout::AxisSide::Left)].as_ref(),
        )
    }
    pub(crate) fn guide_text_appearance(
        &self,
        role: crate::guides::GuideTextRole,
    ) -> crate::text::TextAppearance<'_> {
        crate::text::TextAppearance::from(if role == crate::guides::GuideTextRole::Title {
            &self.typography.guides.legend_title
        } else {
            &self.typography.guides.legend_label
        })
        .layout(self.text_layouts.guide[role.index()].as_ref())
    }
    pub(crate) fn new(appearance: Theme) -> Result<Self, Error> {
        appearance.validate()?;
        Ok(Self {
            appearance,
            text_layouts: crate::text::roles::TextRoles::default(),
            canvas_surface_override: None,
            panel_underlay: None,
        })
    }

    /// Rotation changes the local slot order without authoring a palette.
    pub(crate) fn set_rotated_accents(&mut self, accents: AccentPalette) {
        self.appearance.marks.accents = accents;
    }

    fn non_text_eq(&self, other: &Self) -> bool {
        self.color_scales == other.color_scales
            && self.surfaces == other.surfaces
            && self.canvas_surface_override == other.canvas_surface_override
            && self.panel_underlay == other.panel_underlay
            && self.marks == other.marks
            && self.annotations == other.annotations
    }
}

impl ResolvedTheme {
    #[expect(
        clippy::type_complexity,
        clippy::ref_option,
        reason = "retains the original optional direction projection and comparison boundary"
    )]
    pub(crate) fn same_validated(
        &self,
        other: &Self,
        direction: &Option<(
            [(f64, f64); 2],
            crate::layout::PixelRect,
            [Option<Vec<(f64, f64)>>; 2],
            Option<String>,
        )>,
        current: Option<crate::text::orientation::TextReferenceResolver<'_, '_>>,
    ) -> Result<bool, Error> {
        if !self.axes.same_validated(&other.axes)? {
            return Ok(false);
        }
        if !self.legend.same(&other.legend) {
            return Ok(false);
        }
        if !self.composition.same(&other.composition) {
            return Ok(false);
        }
        if !self.non_text_eq(other)
            || !direction
                .as_ref()
                .zip(current)
                .is_none_or(|(saved, current)| current.matches_snapshot(saved))
            || self.text_layouts != other.text_layouts
        {
            return Ok(false);
        }
        for (left, right) in self
            .typography
            .roles()
            .into_iter()
            .zip(other.typography.roles())
        {
            if !left.same(right) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Exact opaque RGB of the painted structural panel surface, or `None`
    /// when transparency leaves the final exhibition backdrop unknown or mixed.
    pub(crate) fn known_panel_background(&self) -> Option<OpaqueColor> {
        let panel = self.surfaces.get_plot_panel();
        if panel.get_alpha() >= 1.0 {
            return Some(OpaqueColor::rgb(panel.red(), panel.green(), panel.blue()));
        }
        let canvas = self
            .panel_underlay
            .or(self.canvas_surface_override)
            .unwrap_or(self.surfaces.get_canvas_root());
        if canvas.get_alpha() < 1.0 {
            return None;
        }
        if panel.get_alpha() <= 0.0
            || (panel.red() == canvas.red()
                && panel.green() == canvas.green()
                && panel.blue() == canvas.blue())
        {
            Some(OpaqueColor::rgb(
                canvas.red(),
                canvas.green(),
                canvas.blue(),
            ))
        } else {
            None
        }
    }

    /// Exact opaque RGB of the painted structural legend backdrop, or `None`
    /// when transparency leaves the final legend surface unknown.
    pub(crate) fn known_legend_background(&self, inside: bool) -> Option<OpaqueColor> {
        let base = if inside {
            self.known_panel_background()
        } else {
            let canvas = self
                .canvas_surface_override
                .unwrap_or(self.surfaces.get_canvas_root());
            (canvas.get_alpha() >= 1.0)
                .then(|| OpaqueColor::rgb(canvas.red(), canvas.green(), canvas.blue()))
        };
        let Some(frame) = self.legend.get_frame() else {
            return base;
        };
        let fill = frame.get_fill();
        if fill.get_alpha() >= 1.0 {
            return Some(OpaqueColor::rgb(fill.red(), fill.green(), fill.blue()));
        }
        if fill.get_alpha() <= 0.0 {
            return base;
        }
        let base = base?;
        let [r, g, b] = super::contrast::Background::solid_color(Color::from(base))
            .with_cover(fill)
            .encoded_rgb8();
        Some(OpaqueColor::rgb(r, g, b))
    }

    /// Whether an inherited primary point outline matches the known opaque
    /// panel surface and resolves to a strictly sub-pixel (< 1 CSS px) stroke
    /// at `min_radius`.
    pub(crate) fn erodes_small_point_on_matching_background(
        &self,
        destination: Option<&Self>,
        min_radius: u32,
    ) -> Result<bool, Error> {
        const ONE_CSS_PX_QUANTA: i64 = 1024;
        if min_radius == 0 {
            return Ok(false);
        }
        let primary = self.marks.get_points().get_primary();
        let Some(outline) = primary.inherited_outline() else {
            return Ok(false);
        };
        let paint = primary
            .resolved_outline(true, self.known_panel_background())
            .expect("inherited outline is present")
            .color;
        if paint.get_alpha() <= 0.0 {
            return Ok(false);
        }
        let Some(bg) = destination.and_then(Self::known_panel_background) else {
            return Ok(false);
        };
        if (paint.red(), paint.green(), paint.blue()) != bg.as_rgb() {
            return Ok(false);
        }
        let width = outline.backend_style().width_for_radius(min_radius)?;
        Ok(width.units() < ONE_CSS_PX_QUANTA)
    }

    pub(crate) fn position_accent(&self, alpha: Option<f64>) -> Result<OpaqueColor, Error> {
        let original = self.marks.get_accents().seeds()[0];
        let Some(alpha) = alpha.filter(|_| self.marks.origins.accents.is_some()) else {
            return Ok(original);
        };
        match self.categorical_backgrounds() {
            Some(backgrounds) => backgrounds.surface.position_accent(original, alpha),
            None => Ok(original),
        }
    }

    /// The independent channel key is drawn outside the panel, on the canvas.
    /// A planning backdrop is not evidence for an externally composited page.
    pub(crate) fn categorical_backgrounds(&self) -> Option<super::CategoricalBackgrounds> {
        let canvas = self
            .canvas_surface_override
            .unwrap_or(self.surfaces.get_canvas_root());
        let surface =
            super::contrast::Background::known_surface(canvas, self.surfaces.get_plot_panel())?;
        let key = super::contrast::Background::known_surface(canvas, Color::TRANSPARENT);
        Some(super::CategoricalBackgrounds { surface, key })
    }

    /// Prepare complete text candidates over the owner-local panel and actual canvas.
    pub(crate) fn text_contrast(&self) -> Result<super::contrast::TextContrast<'_>, Error> {
        self.text_contrast_over(self)
    }

    /// Use this layer's text roles over the destination's structural paper.
    pub(crate) fn text_contrast_over(
        &self,
        destination: &Self,
    ) -> Result<super::contrast::TextContrast<'_>, Error> {
        super::contrast::TextContrast::new(
            self.typography.get_annotations().get_contrast(),
            destination.annotations.get_planning_backdrop(),
            destination
                .canvas_surface_override
                .unwrap_or(destination.surfaces.get_canvas_root()),
            destination.surfaces.get_plot_panel(),
        )
    }
}

/// One operation's font preparation and optional text/guide memo tables.
#[derive(Debug, Default)]
pub(crate) struct TextService {
    pub(crate) fonts: OnceLock<PreparedFontEnvironment>,
    prose: Mutex<Vec<Arc<Prose>>>,
    queries: Mutex<TextQueryCache>,
    pub(crate) guides: Mutex<crate::decorations::legend::GuideMeasurements>,
}

// Only narrow the search by the borrowed source view. The full declaration
// and resolved appearance decide identity, including equal plain/math views.
fn prose_key(text: &crate::Text) -> (&str, Option<&str>) {
    (text.as_str(), text.get_alt_text())
}

fn find_prose(
    prepared: &[Arc<Prose>],
    text: &crate::Text,
    theme: &TextTheme,
) -> Result<usize, usize> {
    let key = prose_key(text);
    let start = prepared.partition_point(|p| prose_key(p.original()) < key);
    prepared[start..]
        .iter()
        .take_while(|p| prose_key(p.original()) == key)
        .position(|p| p.matches(text, theme))
        .map(|i| start + i)
        .ok_or(start)
}

impl TextService {
    /// Initialize this operation's canonical system-font environment.
    pub(crate) fn prepare_font_environment(&self) -> Result<(), Error> {
        self.prepared_font_environment().map(|_| ())
    }

    pub(crate) fn prepare_font_environment_from_census(
        &self,
        census: &mut crate::layout::PreparedTextCensus,
        presence: Vec<u64>,
        prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
    ) -> Result<(), Error> {
        if self.fonts.get().is_none() {
            let environment = census
                .prepare_system_fonts(presence, prepared_stage)
                .map_err(|error| Error::from(error).with_prefix("font preflight"))?;
            // Compile actual mathematical components once the span pairs
            // exist, in the same open environment and declaration order.
            let prose = census
                .requirements
                .iter()
                .filter_map(|item| item.prose.as_ref().map(|p| (item, p)));
            let mut prepared = Vec::new();
            prepared_stage.reserve_prepared(
                &mut prepared,
                prose.clone().count(),
                "prepared prose",
            )?;
            for (item, prose) in prose {
                prose
                    .admit(&environment, Some(prepared_stage))
                    .map_err(|e| item.annotate(e))?;
                prepared.push(prose.clone());
            }
            // Lookup order is independent of canonical font admission order.
            crate::data::source::sort_source_by(&mut prepared, |a, b| {
                prose_key(a.original()).cmp(&prose_key(b.original()))
            })?;
            *self.prepared_prose()? = prepared;
            self.fonts
                .set(environment)
                .map_err(|_| Error::Render("font environment already prepared".into()))?;
        }
        Ok(())
    }

    pub(crate) fn prepare_font_environment_from_requirements(
        &self,
        requirements: Vec<crate::layout::PreparedTextRequirement>,
        prepared_stage: &mut crate::layout::kernel::PreparedStage<'_>,
        prefix: &str,
    ) -> Result<crate::layout::PreparedTextCensus, Error> {
        let text_topology = crate::layout::PreparedTextCensus::structural_address_count(
            &requirements,
            prepared_stage,
        )
        .map_err(|error| Error::from(error).with_prefix(prefix))?;
        let mut scalar_presence = prepared_stage.reserve_scalar_presence_map()?;
        let mut census = crate::layout::PreparedTextCensus::materialize(
            requirements,
            Some(prepared_stage),
            Some(&mut scalar_presence),
        )
        .map_err(|error| Error::from(error).with_prefix(prefix))?;
        if census.counts.structural_addresses != text_topology {
            return Err(Error::Render(
                format!(
                    "{prefix} topology counted {text_topology} addresses but materialized {}",
                    census.counts.structural_addresses
                )
                .into(),
            ));
        }
        self.prepare_font_environment_from_census(&mut census, scalar_presence, prepared_stage)?;
        Ok(census)
    }

    /// Borrow this operation's prepared canonical font environment.
    pub(crate) fn prepared_font_environment(&self) -> Result<&PreparedFontEnvironment, Error> {
        #[cfg(test)]
        if self.fonts.get().is_none() {
            let environment = PreparedFontEnvironment::discover_system()
                .map_err(|error| Error::from(error).with_prefix("font preflight"))?;
            let _ = self.fonts.set(environment);
        }
        self.fonts.get().ok_or_else(|| {
            Error::Render("font environment was requested before canonical text preparation".into())
        })
    }
}

impl TextService {
    fn prepared_prose(&self) -> Result<std::sync::MutexGuard<'_, Vec<Arc<Prose>>>, Error> {
        self.prose
            .lock()
            .map_err(|_| Error::Render("prepared prose synchronization failed".into()))
    }

    /// A reached numeric producer can supply a new tree after the census.
    /// Admit its spans and objects before even testing the candidate's labels.
    pub(crate) fn admit_explanation(
        &self,
        text: &crate::Text,
        role: &TextTheme,
    ) -> Result<(), Error> {
        let appearance = text.appearance(role);
        if appearance.hidden() {
            return Ok(());
        }
        crate::operation::check()?;
        let environment = self.prepared_font_environment()?;
        if environment.prepared_pairs_are_sealed()? {
            return Err(Error::Render(
                "numeric explanation requested after font sealing".into(),
            ));
        }
        let style = appearance.theme;
        if !text.needs_prose() {
            environment.admit_text(
                style.get_stack(),
                style.get_weight().into(),
                text.as_str(),
                None,
            )?;
            return Ok(());
        }
        let mut prepared = self.prepared_prose()?;
        if let Err(index) = find_prose(&prepared, text, style) {
            let prose = crate::data::source::source_arc(Prose::new(text, style)?)?;
            prose.admit(environment, None)?;
            crate::data::source::reserve_source(&mut prepared, 1)?;
            prepared.insert(index, prose);
        }
        Ok(())
    }
}

/// Hold the complete paragraph across a trial without borrowing the growing
/// operation table or holding its lock during layout and nested fit requests.
#[derive(Clone)]
pub(crate) enum AuthoredSource<'a> {
    Literal(&'a str),
    Inline(Arc<Prose>),
}

impl AuthoredSource<'_> {
    pub(crate) fn bind<'a, 'src>(
        &'a self,
        theme: &crate::text::TextRequestContext<'a, 'src>,
    ) -> (crate::text::TextRequestContext<'a, 'src>, &'a str) {
        let mut request = *theme;
        let (source, styles) = match self {
            Self::Literal(source) => (*source, None),
            Self::Inline(prose) => prose.display(),
        };
        request.trial.styles = styles;
        (request, source)
    }
}

impl crate::text::TextRequestContext<'_, '_> {
    pub(crate) fn authored<'a>(
        &self,
        text: &'a crate::Text,
        appearance: crate::text::TextAppearance<'_>,
    ) -> Result<AuthoredSource<'a>, Error> {
        if !text.needs_prose() || appearance.hidden() {
            return Ok(AuthoredSource::Literal(text.as_str()));
        }
        let prepared = self.text.prepared_prose()?;
        let index = find_prose(&prepared, text, appearance.theme)
            .map_err(|_| Error::Render("missing prepared prose for authored text".into()))?;
        Ok(AuthoredSource::Inline(Arc::clone(&prepared[index])))
    }

    pub(crate) fn measure_appearance_text<'a>(
        &self,
        source: &str,
        appearance: impl Into<crate::text::TextAppearance<'a>>,
        alignment: PhysicalTextAlignment,
        owner: &str,
    ) -> Result<ResolvedTextPlan, Error> {
        crate::layout::fit::measured(crate::layout::text::request::measure_quanta(
            self,
            source,
            appearance.into(),
            i64::MAX,
            alignment,
            owner,
            &crate::layout::fit::ROOT_SCOPE,
        ))
        .map_err(crate::layout::fit::PlanError::into_error)
    }
    /// Plan one foundational appearance within an exact finite pixel width.
    #[cfg(test)]
    pub(crate) fn plan_text(
        &self,
        source: &str,
        appearance: &TextTheme,
        maximum_width: f64,
        alignment: PhysicalTextAlignment,
        owner: &str,
        exact_override: bool,
    ) -> Result<ResolvedTextPlan, Error> {
        if !maximum_width.is_finite() || maximum_width <= 0.0 {
            return Err(Error::Render(
                format!("{owner} has no positive finite width available for text layout").into(),
            ));
        }
        let maximum_width_quanta = crate::layout::maximum_width_quanta(maximum_width)
            .map_err(|error| Error::from(error).with_prefix(&format!("{owner} text planning")))?;
        self.plan_text_quanta(
            source,
            appearance,
            maximum_width_quanta,
            alignment,
            owner,
            exact_override,
        )
    }

    /// Common label width from contextual legal spans and the assigned row capacity.
    #[expect(
        clippy::cast_precision_loss,
        reason = "axis label requirements are normalized layout quanta consumed by pixel adapters"
    )]
    pub(crate) fn intrinsic_tick_label_width<'a>(
        &self,
        labels: impl Iterator<Item = &'a str> + Clone,
        available_height: f64,
    ) -> Result<f64, crate::Error> {
        self.text.prepare_font_environment()?;
        let environment = self.text.prepared_font_environment()?;

        let appearance = self.typography.get_axes().get_tick_label();
        let height = crate::layout::maximum_width_quanta(available_height)
            .map_err(|error| Error::from(error).with_prefix("axis row height"))?;
        let count = i64::try_from(labels.clone().count().max(1))
            .map_err(|_| crate::Error::Render("axis row count overflowed".into()))?;
        let pitch = crate::layout::maximum_width_quanta(appearance.line_pitch_pixels())
            .map_err(|error| Error::from(error).with_prefix("axis row pitch"))?;
        if height < 0 || pitch <= 0 {
            return Err(crate::Error::Render(
                "axis row allocation requires nonnegative height and positive text pitch".into(),
            ));
        }
        let preferred_lines = usize::try_from(((height / count - 4096).max(0) / pitch).max(1))
            .map_err(|_| crate::Error::Render("axis row capacity overflowed".into()))?;
        let mut width = 1_i64;
        for source in labels {
            let mut input = crate::layout::TextPlanInput {
                frame: None,
                size_trace: None,
                direction: crate::text::TextDirection::Auto,
                source,
                stack: &appearance.stack,
                weight: appearance.weight,
                font_size: appearance.font_size,
                line_height: crate::layout::TextLineHeight::Multiplier(
                    appearance.line_height_multiplier,
                ),
                maximum_width_quanta: i64::MAX,
                alignment: PhysicalTextAlignment::End,
                paint: appearance.paint,
                provenance: crate::layout::TextPlanProvenance {
                    pair_ordinal: 0,
                    owner: "y-axis tick label".into(),
                },
                exact_override: false,
            };
            input.provenance.pair_ordinal = environment
                .admit_text(&appearance.stack, appearance.weight.into(), source, None)
                .map_err(|error| Error::from(error).with_prefix("axis intrinsic text admission"))?;

            let (cached, query_key) = self.cached_text_query(&input, Some(preferred_lines))?;
            let preferred_width = if let Some(CachedTextResult::PreferredWidth(width)) = cached {
                width
            } else {
                let analysis = if let Some(CachedTextResult::Reflow(plan)) = cached {
                    plan
                } else {
                    let plan = environment.plan_text(input.clone()).map_err(|error| {
                        Error::from(error).with_prefix("axis intrinsic text analysis")
                    })?;
                    self.cache_text_query(
                        &input,
                        appearance,
                        None,
                        CachedTextResult::Plan(plan.clone()),
                        TextQueryKey {
                            fingerprint: CachedTextQuery::presentation_fingerprint(
                                query_key.shaping_state.clone(),
                                &input,
                                None,
                            ),
                            shaping_state: query_key.shaping_state.clone(),
                            ..query_key
                        },
                    )?;
                    plan
                };
                let requirements =
                    analysis
                        .intrinsic_from_analysis(preferred_lines)
                        .map_err(|error| {
                            Error::from(error).with_prefix("axis intrinsic text requirements")
                        })?;
                self.cache_text_query(
                    &input,
                    appearance,
                    Some(preferred_lines),
                    CachedTextResult::PreferredWidth(requirements.preferred_width_quanta),
                    query_key,
                )?;
                requirements.preferred_width_quanta
            };
            width = width.max(preferred_width);
        }
        Ok(width as f64 / 1024.0)
    }

    /// Measure one foundational appearance without introducing a wrap boundary.
    pub(crate) fn measure_text(
        &self,
        source: &str,
        appearance: &TextTheme,
        alignment: PhysicalTextAlignment,
        owner: &str,
        exact_override: bool,
    ) -> Result<ResolvedTextPlan, Error> {
        self.plan_text_quanta(
            source,
            appearance,
            i64::MAX,
            alignment,
            owner,
            exact_override,
        )
    }

    fn plan_text_quanta(
        &self,
        source: &str,
        appearance: &TextTheme,
        maximum_width_quanta: i64,
        alignment: PhysicalTextAlignment,
        owner: &str,
        exact_override: bool,
    ) -> Result<ResolvedTextPlan, Error> {
        self.plan_text_quanta_scoped(
            source,
            crate::text::TextAppearance {
                theme: appearance,
                layout: None,
                exact_override,
            },
            maximum_width_quanta,
            alignment,
            owner,
            crate::text::TextDirection::Auto,
            &crate::layout::fit::ROOT_SCOPE,
        )
        .map_err(crate::layout::fit::PlanError::into_error)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the shared adapter preserves every immutable text-plan input and the consuming fit scope"
    )]
    pub(crate) fn plan_text_quanta_scoped(
        &self,
        source: &str,
        appearance: crate::text::TextAppearance<'_>,
        maximum_width_quanta: i64,
        alignment: PhysicalTextAlignment,
        owner: &str,
        direction: crate::text::TextDirection,
        scope: &crate::layout::fit::FitScope,
    ) -> Result<ResolvedTextPlan, crate::layout::fit::PlanError> {
        let frame = crate::layout::text::frame::Input::resolve(self, appearance)?;
        let maximum_width_quanta = match &frame {
            Some(frame) => maximum_width_quanta
                .saturating_sub(frame.edges.horizontal().map_err(Error::from)?)
                .max(0),
            None => maximum_width_quanta,
        };
        let exact_override = appearance.exact_override;
        let appearance = appearance.theme;
        let mut input = TextPlanInput {
            frame,
            size_trace: self.trial.size_trace.cloned(),
            direction,
            source,
            stack: appearance.get_stack(),
            weight: appearance.get_weight(),
            font_size: appearance.get_font_size(),
            line_height: TextLineHeight::Multiplier(appearance.get_line_height()),
            maximum_width_quanta,
            alignment,
            paint: appearance.get_color(),
            provenance: TextPlanProvenance {
                pair_ordinal: 0,
                owner: owner.to_owned(),
            },
            exact_override,
        };
        let environment = self.text.prepared_font_environment()?;
        if self.trial.styles.is_none() {
            input.provenance.pair_ordinal = environment
                .admit_text(
                    appearance.get_stack(),
                    appearance.get_weight().into(),
                    source,
                    None,
                )
                .map_err(|error| {
                    Error::from(error).with_prefix(&format!("{owner} text admission"))
                })?;
        }
        // Size trials release failed arrays and certificates immediately.
        // The literal cache key cannot stand in for an inline style map.
        if input.frame.is_some()
            || self.trial.size_trace.is_some()
            || self.trial.styles.is_some()
            || self.trial.paragraph_bases.is_some()
        {
            return environment
                .plan_with_styles(input, self.trial.styles, self.trial.paragraph_bases)
                .map_err(|error| match error {
                    crate::layout::TextPlanError::Fit(miss) => scope
                        .failure(
                            crate::layout::fit::FitKind::Text,
                            format!("{owner} text planning: {miss}"),
                        )
                        .into(),
                    error => crate::layout::fit::PlanError::Fatal(
                        Error::from(error).with_prefix(&format!("{owner} text planning")),
                    ),
                });
        }
        let (cached, query_key) = self.cached_text_query(&input, None)?;

        let result = match cached {
            Some(CachedTextResult::Plan(plan)) => return Ok(plan),
            Some(CachedTextResult::Reflow(plan)) => {
                let (source, stack) = plan.analysis_profile().map_err(Error::from)?;
                plan.reflow(TextPlanInput {
                    source,
                    stack,
                    ..input.clone()
                })
            }
            _ => environment.plan_text(input.clone()),
        };
        let plan = result.map_err(|error| match error {
            crate::layout::TextPlanError::Fit(miss) => scope
                .failure(
                    crate::layout::fit::FitKind::Text,
                    format!("{owner} text planning: {miss}"),
                )
                .into(),
            error => crate::layout::fit::PlanError::Fatal(
                Error::from(error).with_prefix(&format!("{owner} text planning")),
            ),
        })?;
        self.cache_text_query(
            &input,
            appearance,
            None,
            CachedTextResult::Plan(plan.clone()),
            query_key,
        )?;

        Ok(plan)
    }

    fn cached_text_query(
        &self,
        input: &TextPlanInput<'_>,
        preferred_lines: Option<usize>,
    ) -> Result<(Option<CachedTextResult>, TextQueryKey), Error> {
        let cache = self
            .text
            .queries
            .lock()
            .map_err(|_| Error::Render("text query cache lock poisoned".into()))?;
        let query_key = cache.query_key(input, preferred_lines);
        let shaping_fingerprint = query_key.shaping_fingerprint;
        let fingerprint = query_key.fingerprint;
        let key = (input, preferred_lines);
        if let Some(index) = cache.find_query(
            &cache.exact,
            fingerprint,
            key,
            true,
            query_key.shaping_entry,
        ) {
            return Ok((Some(cache.entries[index].result.clone()), query_key));
        }
        if let Some(index) = cache.find_query(
            &cache.shaping,
            shaping_fingerprint,
            key,
            false,
            query_key.shaping_entry,
        ) {
            let query = &cache.entries[index];

            if query.matches_width(input.maximum_width_quanta)
                && query.matches_presentation(input, preferred_lines)
            {
                return Ok((Some(query.result.clone()), query_key));
            }
            if let CachedTextResult::Plan(plan) = &query.result {
                return Ok((Some(CachedTextResult::Reflow(plan.clone())), query_key));
            }
        }
        Ok((None, query_key))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "key proof, storage reservation, index insertion and payload freezing stay in one cache transaction"
    )]
    fn cache_text_query(
        &self,
        input: &TextPlanInput<'_>,
        appearance: &TextTheme,
        preferred_lines: Option<usize>,
        result: CachedTextResult,
        mut query_key: TextQueryKey,
    ) -> Result<(), Error> {
        let mut cache = self
            .text
            .queries
            .lock()
            .map_err(|_| Error::Render("text query cache lock poisoned".into()))?;
        // This root-local memo is optional and bounded, never an all-width table.
        if cache.entries.len() == 256 {
            return Ok(());
        }

        if query_key.shaping_entry.is_none() && cache.entries.len() != query_key.observed_entries {
            query_key.shaping_entry = cache.profile_entry(input);
        }

        let shaping_fingerprint = query_key.shaping_fingerprint;
        let fingerprint = query_key.fingerprint;
        let key = (input, preferred_lines);
        if cache
            .find_query(
                &cache.exact,
                fingerprint,
                key,
                true,
                query_key.shaping_entry,
            )
            .is_some()
        {
            return Ok(());
        }
        let new_shaping = matches!(&result, CachedTextResult::Plan(_))
            && cache
                .find_query(
                    &cache.shaping,
                    shaping_fingerprint,
                    key,
                    false,
                    query_key.shaping_entry,
                )
                .is_none();

        TextQueryCache::reserve(&mut cache.entries)?;
        TextQueryCache::reserve(&mut cache.exact)?;
        if new_shaping {
            TextQueryCache::reserve(&mut cache.shaping)?;
            TextQueryCache::reserve(&mut cache.profiles)?;
        }
        let exact_record = TextQueryIndex {
            fingerprint,
            entry: cache.entries.len(),
        };
        let shaping_record = TextQueryIndex {
            fingerprint: shaping_fingerprint,
            entry: cache.entries.len(),
        };
        let exact_position = TextQueryCache::insertion_point(&cache.exact, exact_record);
        let shaping_position = if new_shaping {
            Some(TextQueryCache::insertion_point(
                &cache.shaping,
                shaping_record,
            ))
        } else {
            None
        };
        let profile_position = if new_shaping {
            Some(cache.profile_insertion_point(input))
        } else {
            None
        };
        let copy = |text: &str| -> Result<String, Error> {
            let mut owned = String::new();
            crate::operation::check()?;
            owned
                .try_reserve_exact(text.len())
                .map_err(|_| Error::Render("cannot reserve text query key".into()))?;
            owned.push_str(text);
            Ok(owned)
        };
        let appearance = TextTheme::new(
            appearance.get_stack().clone(),
            appearance.get_color(),
            appearance.get_font_size(),
            appearance.get_weight(),
            appearance.get_line_height(),
        )?;
        let source = if let Some(index) = query_key.shaping_entry {
            Arc::clone(&cache.entries[index].source)
        } else {
            Arc::new(copy(input.source)?)
        };
        cache.entries.push(CachedTextQuery {
            direction: input.direction,
            shaping_entry: query_key.shaping_entry.unwrap_or(exact_record.entry),
            shaping_state: query_key.shaping_state,
            unwrapped_width: match &result {
                CachedTextResult::Plan(plan) => plan
                    .unwrapped_fit_width()
                    .map_err(|error| Error::from(error).with_prefix("cached paragraph fit"))?,
                CachedTextResult::PreferredWidth(_) | CachedTextResult::Reflow(_) => None,
            },
            source,
            appearance,
            alignment: input.alignment,
            owner: copy(&input.provenance.owner)?,
            pair_ordinal: input.provenance.pair_ordinal,
            exact_override: input.exact_override,
            width: input.maximum_width_quanta,
            preferred_lines,
            result,
        });
        cache.exact.insert(exact_position, exact_record);
        if let Some(position) = shaping_position {
            cache.shaping.insert(position, shaping_record);
        }
        if let Some(position) = profile_position {
            cache.profiles.insert(position, exact_record.entry);
        }
        Ok(())
    }
}

#[cfg(test)]
const fn pair_ordinal(weight: TextWeight) -> u32 {
    match weight {
        TextWeight::Normal => 0,
        TextWeight::Semibold => 1,
        TextWeight::Bold => 2,
    }
}

/// Paints applied to renderer-owned drawing surfaces.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceTheme {
    /// Canvas root paint.
    pub(crate) canvas_root: Color,
    /// Plot panel paint.
    pub(crate) plot_panel: Color,
}

impl SurfaceTheme {
    /// Construct complete surface paints; transparent paints are valid.
    pub fn new(canvas_root: Color, plot_panel: Color) -> Result<Self, Error> {
        Ok(Self {
            canvas_root,
            plot_panel,
        })
    }

    /// Inspect the complete Canvas root paint.
    pub fn get_canvas_root(&self) -> Color {
        self.canvas_root
    }

    /// Inspect the complete Plot panel paint.
    pub fn get_plot_panel(&self) -> Color {
        self.plot_panel
    }

    /// Replace only the Canvas root paint.
    pub fn canvas_root(self, canvas_root: Color) -> Result<Self, Error> {
        Self::new(canvas_root, self.plot_panel)
    }

    /// Replace only the Plot panel paint.
    pub fn plot_panel(self, plot_panel: Color) -> Result<Self, Error> {
        Self::new(self.canvas_root, plot_panel)
    }
}

/// Complete text appearance for one semantic typography role.
#[derive(Debug, Clone, PartialEq)]
pub struct TextTheme {
    /// Ordered literal named and host-generic family preferences.
    pub(crate) stack: crate::font::canonical::FontStack,
    /// Text paint.
    pub(crate) paint: Color,
    /// Font size in actual CSS pixels.
    pub(crate) font_size: f64,
    /// Closed renderer-owned font weight.
    pub(crate) weight: TextWeight,
    /// Finite positive multiple of the font size used for line pitch.
    pub(crate) line_height_multiplier: f64,
}

// Public construction/edits admit only finite positive leading, so complete
// field equality is reflexive and has no signed-zero normalization ambiguity.
impl Eq for TextTheme {}

impl TextTheme {
    /// Construct one complete text role, using actual CSS pixels and a multiplier.
    pub fn new(
        stack: crate::font::canonical::FontStack,
        color: Color,
        font_size: f64,
        weight: TextWeight,
        line_height: f64,
    ) -> Result<Self, Error> {
        let value = Self {
            stack,
            paint: color,
            font_size,
            weight,
            line_height_multiplier: line_height,
        };
        value.validate()?;
        Ok(value)
    }

    pub(crate) fn validate(&self) -> Result<(), Error> {
        if !self.font_size.is_finite() || self.font_size <= 0.0 {
            return Err(Error::Data(
                "text font size must be positive CSS pixels".into(),
            ));
        }
        if !self.line_height_multiplier.is_finite() || self.line_height_multiplier <= 0.0 {
            return Err(Error::Data(
                "text line height must be a finite positive multiplier".into(),
            ));
        }
        Ok(())
    }

    /// Borrow this role's complete ordered font preferences.
    pub fn get_stack(&self) -> &crate::font::canonical::FontStack {
        &self.stack
    }

    /// Inspect the complete text paint.
    pub fn get_color(&self) -> Color {
        self.paint
    }

    /// Inspect the positive font size in actual CSS pixels.
    pub fn get_font_size(&self) -> f64 {
        self.font_size
    }

    /// Inspect the closed font weight.
    pub fn get_weight(&self) -> TextWeight {
        self.weight
    }

    /// Inspect the retained multiplier, without multiplying by the font size.
    pub fn get_line_height(&self) -> f64 {
        self.line_height_multiplier
    }

    /// Replace only the complete font stack.
    pub fn stack(self, stack: crate::font::canonical::FontStack) -> Result<Self, Error> {
        Self::new(
            stack,
            self.paint,
            self.font_size,
            self.weight,
            self.line_height_multiplier,
        )
    }

    /// Replace only the complete text paint.
    pub fn color(self, color: Color) -> Result<Self, Error> {
        Self::new(
            self.stack,
            color,
            self.font_size,
            self.weight,
            self.line_height_multiplier,
        )
    }

    /// Replace only the positive CSS font size.
    pub fn font_size(self, font_size: f64) -> Result<Self, Error> {
        Self::new(
            self.stack,
            self.paint,
            font_size,
            self.weight,
            self.line_height_multiplier,
        )
    }

    /// Replace only the font weight.
    pub fn weight(self, weight: TextWeight) -> Result<Self, Error> {
        Self::new(
            self.stack,
            self.paint,
            self.font_size,
            weight,
            self.line_height_multiplier,
        )
    }

    /// Replace only the finite positive line-height multiplier.
    pub fn line_height(self, line_height: f64) -> Result<Self, Error> {
        Self::new(
            self.stack,
            self.paint,
            self.font_size,
            self.weight,
            line_height,
        )
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        self.font_size.to_bits() == other.font_size.to_bits()
            && self.weight == other.weight
            && self.paint == other.paint
            && self.line_height_multiplier.to_bits() == other.line_height_multiplier.to_bits()
            && self.stack.same(&other.stack)
    }

    pub(crate) fn try_copy(&self) -> Result<Self, Error> {
        Self::new(
            self.stack.try_copy().map_err(Error::from)?,
            self.get_color(),
            self.get_font_size(),
            self.get_weight(),
            self.get_line_height(),
        )
    }
    /// Resolve this role's current line pitch in pixels.
    pub(crate) fn line_pitch_pixels(&self) -> f64 {
        self.font_size * self.line_height_multiplier
    }
}

#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "construct the complete common appearance from the preset metrics"
)]
fn resolved_theme(
    colors: &[(u8, u8, u8)],
    foreground: (u8, u8, u8),
    axis_width: f32,
    bracket_width: f32,
    title_font_size: u32,
    subtitle_font_size: u32,
    caption_font_size: u32,
    axis_title_font_size: u32,
    grid: Option<((u8, u8, u8), LinePattern)>,
) -> Result<Theme, Error> {
    let stack = crate::font::canonical::builtin_font_stack();
    let foreground_paint = color_from_rgb(foreground);
    let muted_paint = color_from_rgb(MUTED_TEXT);
    let opaque = |&(r, g, b): &(u8, u8, u8)| OpaqueColor::rgb(r, g, b);
    let color_scales = ColorScales::new(
        QualitativePalette::extendable(colors.iter().map(opaque))?,
        SequentialGradient::new(crate::theme::HEATMAP_SEQUENTIAL_STOPS)?,
        DivergingGradient::new(crate::theme::HEATMAP_DIVERGING_STOPS)?,
    )?;
    let accents = AccentPalette::new(colors.iter().map(opaque))?;
    let stroke = |width, pattern| StrokeTheme::new(foreground_paint, width, pattern);
    let text = |paint, font_size: u32, line_height| {
        TextTheme::new(
            stack.clone(),
            paint,
            f64::from(font_size),
            TextWeight::Normal,
            line_height,
        )
    };

    let value = Theme {
        preset: super::origin::Preset::Publication,
        reading: None,
        color_scales,
        surfaces: SurfaceTheme::new(Color::rgb(255, 255, 255), Color::rgb(255, 255, 255))?,
        typography: TypographyTheme::new(
            RootTextRoles::new(
                text(
                    foreground_paint,
                    title_font_size,
                    plus_six_line_height(title_font_size),
                )?,
                text(
                    muted_paint,
                    subtitle_font_size,
                    plus_six_line_height(subtitle_font_size),
                )?,
                text(
                    muted_paint,
                    caption_font_size,
                    plus_six_line_height(caption_font_size),
                )?,
            )?,
            AxisTextRoles::new(
                text(foreground_paint, axis_title_font_size, 1.2)?,
                text(foreground_paint, TICK_FONT_SIZE, 1.2)?,
            )?,
            GuideTextRoles::new(
                text(Color::rgb(60, 60, 60), 12, 1.2)?,
                text(Color::rgb(40, 40, 40), 11, 1.2)?,
            )?,
            CompositionTextRoles::new(
                text(foreground_paint, subtitle_font_size, 1.2)?,
                text(foreground_paint, title_font_size, 1.2)?,
                text(foreground_paint, title_font_size, 1.2)?,
                text(foreground_paint, axis_title_font_size, 1.2)?,
            )?,
            AnnotationTextRoles::new(
                text(foreground_paint, SIGNIFICANCE_FONT_SIZE, 1.2)?,
                text(foreground_paint, 14, 1.2)?,
                text(foreground_paint, 14, 1.2)?,
                text(foreground_paint, 10, 1.2)?,
                text(foreground_paint, 14, 1.2)?,
                ContrastTextRoles::new(
                    text(Color::rgb(255, 255, 255), 11, 1.2)?,
                    text(Color::rgb(0, 0, 0), 11, 1.2)?,
                )?,
            )?,
        )?,
        legend: LegendTheme::builtin()?,
        axes: AxisTheme::new(
            Some(FrameTheme::new(
                FrameSides::new(true, true, true, true)?,
                stroke(axis_width, LinePattern::Solid)?,
            )?),
            Some(FrameTheme::new(
                FrameSides::new(false, false, true, true)?,
                stroke(axis_width, LinePattern::Solid)?,
            )?),
            Some(TickTheme::new(stroke(axis_width, LinePattern::Solid)?, 5)?),
            grid.map(|(color, pattern)| StrokeTheme::new(color_from_rgb(color), 0.5, pattern))
                .transpose()?,
            AxisSpacing::new(
                super::RelativeSpacing::ratio(8, 16)?,
                super::RelativeSpacing::ratio(6, 16)?,
                super::RelativeSpacing::ratio(8, axis_title_font_size)?,
                super::RelativeSpacing::ratio(16, axis_title_font_size)?,
                super::RelativeSpacing::ratio(16, axis_title_font_size)?,
                super::RelativeSpacing::ratio(12, axis_title_font_size)?,
            )?,
        )?,
        marks: MarkTheme::builtin(accents, opaque(&foreground), axis_width)?,
        annotations: AnnotationTheme::builtin(foreground_paint, bracket_width, axis_width)?,
        composition: super::CompositionTheme::builtin(
            title_font_size,
            subtitle_font_size,
            caption_font_size,
            axis_title_font_size,
        )?,
    };
    value.validate()?;
    Ok(value)
}

fn plus_six_line_height(font_size: u32) -> f64 {
    (f64::from(font_size) + 6.0) / f64::from(font_size)
}

pub(super) fn publication_theme() -> Result<Theme, Error> {
    // Preserve the Okabe–Ito sequence, including category identities across plots.
    let mut theme = resolved_theme(
        &[
            (0, 114, 178),
            (213, 94, 0),
            (0, 158, 115),
            (204, 121, 167),
            (86, 180, 233),
            (230, 159, 0),
            (240, 228, 66),
            (0, 0, 0),
        ],
        (0, 0, 0),
        0.8,
        1.,
        20,
        15,
        15,
        17,
        Some(((218, 224, 229), LinePattern::MediumDash)),
    )?;
    theme.typography.guides.legend_title.font_size = 14.;
    theme.typography.guides.legend_label.font_size = 13.;
    theme.typography.annotations.panel_tag.weight = TextWeight::Bold;
    theme.typography.annotations.panel_tag.font_size = 18.;
    theme.validate()?;
    Ok(theme)
}

// Ordinary frames omit the upper and right edges. Cell frames continue to
// use their independently constructed sides. No changes to authored tag text.
fn open_axes(mut theme: Theme, sizes: &super::reading::Sizes) -> Result<Theme, Error> {
    if let Some(frame) = &mut theme.axes.frame {
        frame.sides = FrameSides::new(false, false, true, true)?;
    }
    theme.typography.annotations.panel_tag.weight = TextWeight::Bold;
    theme.apply_sizes(sizes)?;
    Ok(theme)
}

pub(super) fn nature_theme() -> Result<Theme, Error> {
    let base = resolved_theme(
        &[
            (40, 86, 130),
            (194, 79, 18),
            (0, 133, 117),
            (135, 45, 73),
            (21, 21, 21),
        ],
        (40, 40, 40),
        0.8,
        0.8,
        13,
        12,
        11,
        13,
        None,
    )?;
    open_axes(
        base,
        &super::reading::Sizes {
            heading: 13.,
            tick: 12.,
            small: 11.,
            axis: 13.,
            tag: 15.25,
            pen: 0.8,
            radius: 3,
            tick_length: 4,
        },
    )
}

pub(super) fn science_theme() -> Result<Theme, Error> {
    let mut base = resolved_theme(
        &[
            (193, 67, 0),
            (24, 67, 153),
            (0, 128, 103),
            (140, 104, 191),
            (23, 23, 23),
        ],
        (0, 0, 0),
        1.,
        1.,
        16,
        14,
        13,
        14,
        None,
    )?;
    let points = base.marks.get_points();
    let primary = points.get_primary().clone().fill_alpha(1.)?.outline(None)?;
    base.marks = base
        .marks
        .clone()
        .points(points.clone().primary(primary)?)?;
    open_axes(
        base,
        &super::reading::Sizes {
            heading: 16.,
            tick: 14.,
            small: 13.,
            axis: 14.,
            tag: 20.,
            pen: 1.,
            radius: 6,
            tick_length: 4,
        },
    )
}

pub(super) fn chi_theme() -> Result<Theme, Error> {
    let mut base = resolved_theme(
        &[
            (0, 54, 116),
            (178, 67, 0),
            (0, 119, 96),
            (143, 88, 172),
            (17, 17, 17),
        ],
        (32, 38, 46),
        1.,
        1.,
        20,
        16,
        14,
        17,
        Some(((206, 214, 222), LinePattern::Solid)),
    )?;
    base.typography.root.title.weight = TextWeight::Bold;
    base.typography.guides.legend_title.weight = TextWeight::Bold;
    open_axes(base, &super::ReadingContext::Screen.sizes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_palettes_keep_primary_points_distinct_on_white() -> crate::Result<()> {
        use crate::scales::{contrast_ratio, CvdSpec};
        for build in [Theme::nature, Theme::science, Theme::chi] {
            let theme = build();
            let colors = theme.color_scales().get_qualitative().colors();
            assert_eq!(theme.marks().get_accents().seeds(), colors);
            let opacity = theme.marks().get_points().get_primary().get_fill_alpha();
            // Match an sRGB preview over white, including the point's own alpha.
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a rounded convex combination of two byte channels fits a byte"
            )]
            let blend = |c: u8| (255. - (255. - f64::from(c)) * opacity).round() as u8;
            let points = QualitativePalette::fixed(
                colors
                    .iter()
                    .map(|c| OpaqueColor::rgb(blend(c.red()), blend(c.green()), blend(c.blue()))),
            )?;
            for point in points.colors() {
                assert!(contrast_ratio(*point, Color::rgb(255, 255, 255))? >= 3.);
            }
            for vision in [
                CvdSpec::protan(1.)?,
                CvdSpec::deutan(1.)?,
                CvdSpec::tritan(1.)?,
            ] {
                // Regression guard against near duplicates, not a visibility guarantee.
                assert!(points.min_perceptual_distance(Some(vision))?.unwrap().0 > 0.05);
            }
        }
        Ok(())
    }

    fn indexed_query_input<'a>(
        source: &'a str,
        appearance: &'a TextTheme,
        owner: &str,
    ) -> TextPlanInput<'a> {
        TextPlanInput {
            frame: None,
            size_trace: None,
            direction: crate::text::TextDirection::Auto,
            source,
            stack: &appearance.stack,
            weight: appearance.weight,
            font_size: appearance.font_size,
            line_height: TextLineHeight::Multiplier(appearance.line_height_multiplier),
            maximum_width_quanta: 100 * 1024,
            alignment: PhysicalTextAlignment::Start,
            paint: appearance.paint,
            provenance: TextPlanProvenance {
                pair_ordinal: pair_ordinal(appearance.weight),
                owner: owner.into(),
            },
            exact_override: false,
        }
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one root verifies indexed lookup, stable collision order, and complete matching"
    )]
    fn indexed_text_queries_preserve_matching_and_collision_order() {
        let root = Theme::publication().resolve().unwrap();
        let text = TextService::default();
        let root = crate::text::TextRequestContext::new(&root, &text);
        root.text
            .fonts
            .set(PreparedFontEnvironment::synthetic())
            .unwrap();
        let environment = root.text.prepared_font_environment().unwrap();
        let resources = environment.operation().unwrap();
        environment.validate_operation(&resources).unwrap();
        let mut appearance = root.typography.root.caption.clone();
        appearance.stack = crate::font::canonical::named_stack(&["Test Sans"]);
        appearance.font_size = 10.0;
        let mut first = None;
        for index in 0..128 {
            let plan = root
                .plan_text(
                    "A",
                    &appearance,
                    100.0,
                    PhysicalTextAlignment::Start,
                    &format!("owner {index:03}"),
                    false,
                )
                .unwrap();
            if index == 0 {
                first = Some(plan);
            }
        }
        {
            let cache = root.text.queries.lock().unwrap();
            assert_eq!(cache.entries.len(), 128);
            assert_eq!(cache.exact.len(), 128);
            assert_eq!(
                cache.shaping.len(),
                1,
                "one analysis representative per compatible font/source profile"
            );
            assert!(cache.exact.windows(2).all(|pair| pair[0] < pair[1]));
        }

        let hit = root
            .plan_text(
                "A",
                &appearance,
                100.0,
                PhysicalTextAlignment::Start,
                "owner 000",
                false,
            )
            .unwrap();
        assert!(first.unwrap().shares_payload(&hit));

        root.plan_text(
            "AA",
            &appearance,
            100.0,
            PhysicalTextAlignment::Start,
            "collision",
            false,
        )
        .unwrap();
        let collision = indexed_query_input("AA", &appearance, "collision");
        let mut cache = root.text.queries.lock().unwrap();
        let expected = cache.entries.len() - 1;
        let TextQueryCache { exact, shaping, .. } = &mut *cache;
        for index in [exact, shaping] {
            for entry in index.iter_mut() {
                entry.fingerprint = [0; 32];
            }
            index.sort_unstable();
        }

        assert_eq!(
            cache.find_query(
                &cache.exact,
                [0; 32],
                (&collision, None),
                true,
                Some(expected)
            ),
            Some(expected)
        );

        assert_eq!(
            cache.find_query(
                &cache.shaping,
                [0; 32],
                (&collision, None),
                false,
                Some(expected)
            ),
            Some(expected)
        );

        let mut wrong_provenance = collision.clone();
        wrong_provenance.provenance.pair_ordinal += 1;
        assert!(cache
            .find_query(
                &cache.exact,
                [0; 32],
                (&wrong_provenance, None),
                true,
                Some(expected)
            )
            .is_none());
        assert_eq!(
            cache.find_query(
                &cache.shaping,
                [0; 32],
                (&wrong_provenance, None),
                false,
                Some(expected)
            ),
            Some(expected)
        );
    }

    #[test]
    fn later_font_admissions_preserve_cached_shapes_and_complete_request_payloads() {
        let theme = Theme::publication().resolve().unwrap();
        let text = TextService::default();
        let theme = crate::text::TextRequestContext::new(&theme, &text);
        theme
            .text
            .fonts
            .set(PreparedFontEnvironment::synthetic_faces(&[
                ("Base", &['A']),
                ("Complete", &['A', '\u{301}']),
            ]))
            .unwrap();
        let appearance = TextTheme {
            stack: crate::font::canonical::named_stack(&["Base", "Complete"]),
            ..theme.typography.root.caption.clone()
        };
        let measure = |source| {
            theme
                .measure_text(
                    source,
                    &appearance,
                    PhysicalTextAlignment::Start,
                    "actual source",
                    true,
                )
                .unwrap()
        };
        let first = measure("A");
        let marked = measure("A\u{301}");
        assert_ne!(first.lines[0].runs[0].face, marked.lines[0].runs[0].face);
        let counts = crate::font::canonical::planning_counts();
        assert!(first.shares_payload(&measure("A")));
        assert!(marked.shares_payload(&measure("A\u{301}")));
        assert_eq!(crate::font::canonical::planning_counts(), counts);
        theme
            .text
            .prepared_font_environment()
            .unwrap()
            .operation()
            .unwrap()
            .seal_fonts()
            .unwrap();
        let counts = crate::font::canonical::planning_counts();
        assert!(first.shares_payload(&measure("A")));
        assert!(marked.shares_payload(&measure("A\u{301}")));
        assert_eq!(crate::font::canonical::planning_counts(), counts);
        assert_eq!(theme.text.queries.lock().unwrap().entries.len(), 2);
    }

    fn with_primary_outline(
        base: &Theme,
        outline: Option<crate::theme::PointOutlineTheme>,
    ) -> crate::Result<ResolvedTheme> {
        let marks = base.marks();
        let points = marks.get_points();
        let primary = points.get_primary().clone().outline(outline)?;
        base.clone()
            .customize()
            .marks(marks.clone().points(points.clone().primary(primary)?)?)
            .build()?
            .resolve()
    }

    fn with_surfaces(base: &Theme, surfaces: SurfaceTheme) -> crate::Result<ResolvedTheme> {
        base.clone()
            .customize()
            .surfaces(surfaces)
            .build()?
            .resolve()
    }

    #[test]
    fn small_point_outline_omission_checks_provenance_surface_and_stroke_width() -> crate::Result<()>
    {
        let base = Theme::publication();
        let resolved = base.resolve()?;
        assert!(resolved.erodes_small_point_on_matching_background(Some(&resolved), 3)?);
        assert!(!resolved.erodes_small_point_on_matching_background(Some(&resolved), 10)?);
        let science = Theme::science().resolve()?;
        assert!(!science.erodes_small_point_on_matching_background(Some(&science), 3)?);

        // Authored same-value outline presence or leaves block omission.
        let same_outline = base
            .marks()
            .get_points()
            .get_primary()
            .get_outline()
            .unwrap()
            .clone();
        for outline in [
            same_outline.clone(),
            same_outline.clone().color(same_outline.get_color())?,
            same_outline
                .clone()
                .width_ratio(same_outline.get_width_ratio().clone())?,
        ] {
            let authored = with_primary_outline(&base, Some(outline))?;
            assert!(!authored.erodes_small_point_on_matching_background(Some(&authored), 3)?);
        }

        // Known opaque (dark, off-white) surfaces adapt the inherited outline to
        // match their panel backdrop; unknown (transparent/translucent) surfaces keep
        // the white fallback and do not omit the outline.
        let dark = Color::rgb(23, 32, 43);
        let off_white = Color::rgb(250, 250, 247);
        for surfaces in [
            SurfaceTheme::new(dark, dark)?,
            SurfaceTheme::new(off_white, off_white)?,
        ] {
            let mounted = with_surfaces(&base, surfaces)?;
            assert!(mounted.erodes_small_point_on_matching_background(Some(&mounted), 3)?);
            assert!(!mounted.erodes_small_point_on_matching_background(Some(&mounted), 10)?);
        }
        for surfaces in [
            SurfaceTheme::new(Color::TRANSPARENT, Color::TRANSPARENT)?,
            SurfaceTheme::new(Color::rgb(255, 255, 255), Color::rgba(23, 32, 43, 0.5)?)?,
        ] {
            let mounted = with_surfaces(&base, surfaces)?;
            assert!(!mounted.erodes_small_point_on_matching_background(Some(&mounted), 3)?);
        }
        let dark_host = with_surfaces(&base, SurfaceTheme::new(dark, dark)?)?;
        assert!(!resolved.erodes_small_point_on_matching_background(Some(&dark_host), 3)?);

        // Transparent panel inherits opaque canvas surface (including override).
        let mut transparent_panel = with_surfaces(
            &base,
            SurfaceTheme::new(Color::rgb(255, 255, 255), Color::TRANSPARENT)?,
        )?;
        assert!(transparent_panel
            .erodes_small_point_on_matching_background(Some(&transparent_panel), 3)?);
        transparent_panel.panel_underlay = Some(Color::TRANSPARENT);
        assert!(!transparent_panel
            .erodes_small_point_on_matching_background(Some(&transparent_panel), 3)?);
        transparent_panel.panel_underlay = None;
        transparent_panel.canvas_surface_override = Some(dark);
        assert!(transparent_panel
            .erodes_small_point_on_matching_background(Some(&transparent_panel), 3)?);
        assert!(!transparent_panel.erodes_small_point_on_matching_background(Some(&resolved), 3)?);
        Ok(())
    }

    #[test]
    fn inherited_point_outline_adapts_to_backdrop_while_authored_outline_keeps_exact_color(
    ) -> crate::Result<()> {
        use crate::theme::{LegendFrameTheme, PointOutlineTheme, RelativeSpacing};

        let white = Color::rgb(255, 255, 255);
        let dark = Color::rgb(20, 32, 51);
        let base = Theme::publication();
        let primary_outline_color = |resolved: &ResolvedTheme| {
            resolved
                .marks
                .get_points()
                .get_primary()
                .backend_style((0, 114, 178), 3, true, resolved.known_panel_background())
                .outline
                .unwrap()
                .color
        };

        assert_eq!(primary_outline_color(&base.resolve()?), white);
        let dark_theme = base
            .clone()
            .customize()
            .surfaces(SurfaceTheme::new(dark, dark)?)
            .build()?;
        let dark_resolved = dark_theme.resolve()?;
        assert_eq!(primary_outline_color(&dark_resolved), dark);

        // Transparent/unknown panel falls back to white.
        let transparent_resolved = with_surfaces(
            &base,
            SurfaceTheme::new(Color::TRANSPARENT, Color::TRANSPARENT)?,
        )?;
        assert_eq!(primary_outline_color(&transparent_resolved), white);

        // Explicitly authored white outline retains white even on a dark panel.
        let authored_white = PointOutlineTheme::new(white, RelativeSpacing::new(0.1)?)?;
        let authored_dark_resolved = with_primary_outline(&dark_theme, Some(authored_white))?;
        assert_eq!(primary_outline_color(&authored_dark_resolved), white);

        // outline_visible = false suppresses the outline completely.
        assert!(dark_resolved
            .marks
            .get_points()
            .get_primary()
            .backend_style(
                (0, 114, 178),
                3,
                false,
                dark_resolved.known_panel_background()
            )
            .outline
            .is_none());

        // Legend backdrop uses canvas surface outside, panel inside, and frame fill when present.
        let split_resolved = with_surfaces(&base, SurfaceTheme::new(white, dark)?)?;
        assert_eq!(
            split_resolved.known_legend_background(false),
            Some(OpaqueColor::rgb(255, 255, 255))
        );
        assert_eq!(
            split_resolved.known_legend_background(true),
            Some(OpaqueColor::rgb(20, 32, 51))
        );
        let framed = dark_theme
            .customize()
            .legend(
                dark_resolved
                    .legend
                    .clone()
                    .frame(Some(LegendFrameTheme::new(
                        white,
                        None,
                        RelativeSpacing::new(0.2)?,
                    )?))?,
            )
            .build()?
            .resolve()?;
        assert_eq!(
            framed.known_legend_background(false),
            Some(OpaqueColor::rgb(255, 255, 255))
        );
        assert_eq!(
            framed.known_legend_background(true),
            Some(OpaqueColor::rgb(255, 255, 255))
        );
        Ok(())
    }
}
