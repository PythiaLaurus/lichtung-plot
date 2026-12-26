use super::panel_selection::PanelTarget;
use super::Plot;
use crate::coordinates::AxisTickPolicy;
use crate::data::{CellBinding, CellInput, CellValueData, CellValues};
use crate::formatting::{Labels, NumericTarget};
use crate::input::PlotInput;
use crate::layers::{BarPointLayer, GuideSpec, PointLayer};
use crate::spec::{
    AxisScale, BarSpacing, CategoryOrder, HeatmapLayout, HeatmapNullRowAnnotation, HistogramBins,
    HistogramComposite, HistogramStat, InteractionStyle, LegendPolicy, LinePathStyle,
    PlotTextAnnotation, QqLine, RawOverlay, RegressionBand, WaterfallLabels,
};
use crate::stats::{Bandwidth, Kernel};
use crate::theme::Theme;
use crate::{
    data::{Bounds, DataRole, DomainSlot, EstimateStatus, EstimateStatusBinding, SourceRows},
    elements::Significance,
    AnnotationValues, BooleanValues, CategoryValues, NumericFormat, NumericValues,
};

impl PlotInput {
    pub(super) fn bind_mask(
        &self,
        values: CellInput<BooleanValues>,
    ) -> crate::Result<Option<CellBinding<BooleanValues>>> {
        let binding = values.bind(self, "display_mask", |source, indices| match source {
            CellValueData::Boolean(values) => values.select(indices),
            _ => Err(crate::Error::Data(
                "heatmap: display_mask requires boolean values".into(),
            )),
        })?;
        if let Some(values) = &binding {
            self.validate_display_mask(&values.aligned)?;
        }
        Ok(binding)
    }

    pub(super) fn bind_annotations(
        &self,
        values: CellInput<AnnotationValues>,
    ) -> crate::Result<Option<CellBinding<AnnotationValues>>> {
        let binding = values.bind(self, "annotation_values", |source, indices| match source {
            CellValueData::Numeric(values) => values.select(indices).map(AnnotationValues::Numeric),
            CellValueData::Text(values) => values.select(indices).map(AnnotationValues::Text),
            _ => Err(crate::Error::Data(
                "heatmap: annotation_values requires numbers or text".into(),
            )),
        })?;
        if let Some(values) = &binding {
            self.validate_annotation_values(&values.aligned)?;
        }
        Ok(binding)
    }

    fn validate_cell_source(
        &self,
        role: &str,
        count: usize,
        source: &crate::data::DataSourceInfo,
        identity: bool,
    ) -> crate::Result<()> {
        let Self::Heatmap { fill, .. } = self else {
            return Err(crate::Error::Data(
                format!("{role} requires a heatmap").into(),
            ));
        };
        if count != fill.len() {
            return Err(crate::Error::Data(
                format!(
                    "heatmap: {role} length {count} does not match {} fill records",
                    fill.len()
                )
                .into(),
            ));
        }
        if identity && source.selected_shape().len() == 2 {
            let square = self.confusion().map(|c| [c.result.labels().len(); 2]);
            let expected = square.as_ref().map(<[usize; 2]>::as_slice).or(self
                .grid_primary()?
                .map(|fill| fill.get_source().selected_shape()));
            let actual = source.selected_shape();
            if expected != Some(actual) {
                return Err(crate::Error::Data(
                    format!("heatmap: {role} requires cell shape {expected:?}, got {actual:?}")
                        .into(),
                ));
            }
        }
        Ok(())
    }

    fn validate_display_mask(&self, mask: &BooleanValues) -> crate::Result<()> {
        self.validate_cell_source(
            "display_mask",
            mask.len(),
            mask.get_source(),
            mask.vector_source().is_identity(),
        )?;
        for (slot, value) in mask.iter().enumerate() {
            crate::operation::check()?;
            if value.is_none() {
                return Err(crate::Error::Data(
                    format!("heatmap: display_mask contains null at slot {slot}").into(),
                ));
            }
        }
        Ok(())
    }

    fn validate_annotation_values(&self, source: &AnnotationValues) -> crate::Result<()> {
        let (info, identity) = match source {
            AnnotationValues::Numeric(v) => (v.get_source(), v.vector_source().is_identity()),
            AnnotationValues::Text(v) => {
                for text in v.iter().flatten() {
                    crate::operation::check()?;
                    text.require_literal("heatmap annotation_values")?;
                    if text.get_layout().is_some()
                        || text.get_style().is_some()
                        || text.alignment_request().is_some()
                    {
                        return Err(crate::Error::Data("heatmap annotation_values requires literal text without local formatting".into()));
                    }
                }
                (v.get_source(), v.source.is_identity())
            }
        };
        self.validate_cell_source("annotation_values", source.len(), info, identity)?;
        if let AnnotationValues::Numeric(numbers) = source {
            for (slot, value) in numbers.iter().enumerate() {
                crate::operation::check()?;
                if value.is_some_and(|v| !v.is_finite()) {
                    return Err(crate::Error::Data(
                        format!("heatmap: annotation_values must be finite or null at slot {slot}")
                            .into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn reserve_components<T>(
    components: &mut Vec<T>,
    order: &mut Vec<super::description::ComponentOrder>,
) -> crate::Result<()> {
    if components.len() == components.capacity() {
        let additional = components.capacity().max(4);
        crate::data::source::reserve_source(components, additional)?;
    }
    if order.len() == order.capacity() {
        let additional = order.capacity().max(4);
        crate::data::source::reserve_source(order, additional)?;
    }
    Ok(())
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Active numeric layer slot IDs owned by attached authored and scientific layers.
    #[doc(hidden)]
    #[must_use]
    pub fn active_added_layer_slots(&self) -> Vec<usize> {
        self.description
            .payload
            .added_layers
            .iter()
            .map(|e| e.slot)
            .collect()
    }

    /// Replace the complete format of one actual numeric consumer.
    ///
    /// Unlike the exact-family convenience methods, a dynamically selected
    /// target is checked immediately, including when clearing its override.
    /// This does not open a guide, show labels, or replace exact tick text.
    ///
    /// ```
    /// use lichtung_plot::{formatting::NumericTarget, NumericFormat, NumericValues, Plot};
    /// let format = NumericFormat::from_specifier(".1f")?;
    /// let plot = Plot::line(
    ///     NumericValues::new("time", [0., 1.]),
    ///     NumericValues::new("response", [2., 3.]),
    /// ).numeric_format(&format, NumericTarget::X_TICK)?;
    /// assert_eq!(plot.get_numeric_format(NumericTarget::X_TICK)?, Some(&format));
    /// let plot = plot.numeric_format(None, NumericTarget::X_TICK)?;
    /// assert!(plot.get_numeric_format(NumericTarget::X_TICK)?.is_none());
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    pub fn numeric_format<'f>(
        self,
        format: impl Into<Option<&'f NumericFormat>>,
        target: NumericTarget,
    ) -> crate::Result<Self> {
        self.description.validate_numeric_target(&target)?;
        let format = format.into().map(NumericFormat::try_copy).transpose()?;
        Ok(self.with_numeric_format(target, format))
    }

    /// Read the actual authored override, apart from the consumer's default.
    pub fn get_numeric_format(
        &self,
        target: impl std::borrow::Borrow<NumericTarget>,
    ) -> crate::Result<Option<&NumericFormat>> {
        let target = target.borrow();
        self.description.validate_numeric_target(target)?;
        Ok(self.description.numeric_format_spec(target))
    }

    #[expect(
        clippy::too_many_lines,
        reason = "single exhaustive NumericTarget dispatch normalizing primary and scoped color format slots"
    )]
    fn with_numeric_format(mut self, target: NumericTarget, format: Option<NumericFormat>) -> Self {
        use crate::numeric::target::Target;
        let primary_color_ch = self.description.primary_color_channel();
        if let Target::ColorLabelFor(scale_ref) = target.0 {
            let norm = self.description.normalize_color_scale_ref(&scale_ref);
            let is_root_primary_scalar = norm.panel().steps().is_empty()
                && norm.slot() == crate::elements::LayerSlot::Primary
                && norm.channel() == primary_color_ch
                && norm.component_index().is_none();
            let payload = self.description.payload_mut();
            payload.scale_color_formats.remove(&scale_ref);
            payload.scale_color_formats.remove(&norm);
            if is_root_primary_scalar {
                let alias_primary = crate::scales::ScaleRef::at(
                    crate::layout::PanelPath::root(),
                    crate::elements::LayerSlot::Primary,
                    crate::scales::ScaleChannel::Color,
                );
                payload.scale_color_formats.remove(&alias_primary);
                payload.color_label_format = format.map(std::sync::Arc::new);
            } else if let Some(format) = format {
                payload
                    .scale_color_formats
                    .insert(norm, std::sync::Arc::new(format));
            }
            return self;
        }
        let payload = self.description.payload_mut();
        let slot = match target.0 {
            Target::XTick => &mut payload.axes[0].format,
            Target::YTick => &mut payload.axes[1].format,
            Target::XMinorTick => &mut payload.axes[0].minor_ticks.format,
            Target::YMinorTick => &mut payload.axes[1].minor_ticks.format,
            Target::SecondaryTick(axis_ref) => {
                if let Some(pos) = self.description.secondary_axis_slot(&axis_ref) {
                    self.description.payload_mut().secondary_axes[pos]
                        .options_mut()
                        .format = format.map(std::sync::Arc::new);
                }
                return self;
            }
            Target::SecondaryMinorTick(axis_ref) => {
                if let Some(pos) = self.description.secondary_axis_slot(&axis_ref) {
                    self.description.payload_mut().secondary_axes[pos]
                        .options_mut()
                        .minor_ticks
                        .format = format.map(std::sync::Arc::new);
                }
                return self;
            }
            Target::FloatingTick(name) => {
                if let Some(floating) = payload
                    .floating_axes
                    .iter_mut()
                    .find(|f| f.name.as_deref() == Some(name.as_str()))
                {
                    floating.options.format = format.map(std::sync::Arc::new);
                }
                return self;
            }
            Target::FloatingMinorTick(name) => {
                if let Some(floating) = payload
                    .floating_axes
                    .iter_mut()
                    .find(|f| f.name.as_deref() == Some(name.as_str()))
                {
                    floating.options.minor_ticks.format = format.map(std::sync::Arc::new);
                }
                return self;
            }
            Target::ColorLabel => {
                let root_primary = crate::scales::ScaleRef::at(
                    crate::layout::PanelPath::root(),
                    crate::elements::LayerSlot::Primary,
                    primary_color_ch,
                );
                let alias_primary = crate::scales::ScaleRef::at(
                    crate::layout::PanelPath::root(),
                    crate::elements::LayerSlot::Primary,
                    crate::scales::ScaleChannel::Color,
                );
                payload.scale_color_formats.remove(&root_primary);
                payload.scale_color_formats.remove(&alias_primary);
                &mut payload.color_label_format
            }
            Target::ColorLabelFor(_) => unreachable!("handled above"),
            Target::PointSizeLabel => &mut payload.point_size_label_format,
            Target::LineWidthLabel => &mut payload.line_width_label_format,
            Target::ConfusionProportion => &mut payload.proportion_format,
            Target::CellValue => &mut payload.cell_value_format,
            Target::EstimateLabel => &mut payload.estimate_label_format,
            Target::BarLabel => &mut payload.bar_label_format,
            Target::Total => &mut payload.total_format,
            Target::StageValue => &mut payload.stage_value_format,
            Target::StagePercent => &mut payload.stage_percent_format,
            Target::IndicatorNumber => &mut payload.indicator.number_format,
            Target::IndicatorDelta => &mut payload.indicator.delta_format,
            Target::AlphaLabel(target) => &mut payload.alpha_label_formats[target.index()],
            Target::TableValue(key) => {
                let crate::input::PlotInput::Table(data) =
                    std::sync::Arc::make_mut(&mut payload.input)
                else {
                    unreachable!("validated table target")
                };
                if let Some(format) = format {
                    data.formats.insert(key, std::sync::Arc::new(format));
                } else {
                    data.formats.remove(&key);
                }
                return self;
            }
            Target::MatrixTick(variable) => {
                if let Some(format) = format {
                    payload
                        .matrix_tick_formats
                        .insert(variable, std::sync::Arc::new(format));
                } else {
                    payload.matrix_tick_formats.remove(&variable);
                }
                return self;
            }
        };
        *slot = format.map(std::sync::Arc::new);
        self
    }

    /// Format the original values or boundaries of numeric point-alpha mappings.
    /// None restores automatic guide presentation. The mapping is not evaluated again.
    #[must_use]
    pub fn point_alpha_label_format(self, format: impl Into<Option<NumericFormat>>) -> Self
    where
        K: crate::kind::PointAlpha,
    {
        self.with_numeric_format(NumericTarget::POINT_ALPHA_LABEL, format.into())
    }

    /// Format the original values or boundaries of numeric line-alpha mappings.
    #[must_use]
    pub fn line_alpha_label_format(self, format: impl Into<Option<NumericFormat>>) -> Self
    where
        K: crate::kind::LineAlpha,
    {
        self.with_numeric_format(NumericTarget::LINE_ALPHA_LABEL, format.into())
    }

    /// Format the original values or boundaries of numeric fill-alpha mappings.
    #[must_use]
    pub fn fill_alpha_label_format(self, format: impl Into<Option<NumericFormat>>) -> Self
    where
        K: crate::kind::FillAlpha,
    {
        self.with_numeric_format(NumericTarget::FILL_ALPHA_LABEL, format.into())
    }
}

impl<K: crate::kind::SourceRows> Plot<K> {
    /// Set original source-row identities aligned one-to-one with the chart data.
    #[must_use]
    pub fn source_rows(mut self, source_rows: SourceRows) -> Self {
        self.description
            .prune_source_row_overrides(Some(&source_rows));
        let payload = self.description.payload_mut();
        if let Some(panel) = &payload.panel_rows {
            payload.panel_rows = Some(panel.with_ids(&source_rows));
        }
        payload.source_rows = Some(source_rows);
        let domain = if self.description.input_ref().confusion().is_some() {
            DomainSlot::Cells(crate::data::DataRole::TrueLabels)
        } else {
            DomainSlot::Observations
        };
        self.description.renew_domain(domain);
        self
    }
}

impl<K: crate::kind::Hue> Plot<K> {
    /// Set categorical color identity independently of graphical grouping.
    #[must_use]
    pub fn hue(mut self, values: CategoryValues) -> Self {
        let previous = self.description.line_group_domain();
        self.description.payload_mut().hue = Some(values);
        self.description.prune_group_overrides(previous.as_deref());
        self.description.renew_role(DataRole::Hue);
        self
    }
}

impl<K: crate::kind::Group> Plot<K> {
    /// Set the graphical-group column used to partition collective marks.
    #[must_use]
    pub fn group(mut self, values: CategoryValues) -> Self {
        let previous = self.description.line_group_domain();
        if self.kind() == crate::plots::PlotKind::Horizon {
            self.description.payload_mut().facet =
                Some(crate::plots::fills::strips(values.clone()));
            self.description.renew_role(DataRole::FacetRow);
            self.description.prune_facet_occurrence_overrides();
        }
        self.description.payload_mut().group = Some(values);
        self.description.prune_group_overrides(previous.as_deref());
        self.description.renew_role(DataRole::Group);
        self
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    /// Set one positioned categorical series that owns dodge, color, legend,
    /// and significance identity where supported.
    #[must_use]
    pub fn series(mut self, values: CategoryValues) -> Self
    where
        K: crate::kind::Series,
    {
        let previous = self.description.line_group_domain();
        if matches!(
            self.description.input_ref(),
            crate::input::PlotInput::StageFunnel { .. }
        ) {
            let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
            if let crate::input::PlotInput::StageFunnel { series, .. } = input {
                *series = Some(values);
            }
        } else {
            self.description.payload_mut().series = Some(values);
        }
        self.description.prune_group_overrides(previous.as_deref());
        self.description.renew_role(DataRole::Series);
        self
    }

    /// Set the title for a numeric, categorical or component color key.
    /// Replacing an omitted (empty, hidden) title restores visibility.
    /// Other content-only replacements preserve earlier Text instructions. Shared guides
    /// require equal complete title requests, including exact style and layout presence.
    #[must_use]
    pub fn color_label(mut self, label: impl Into<crate::Text>) -> Self
    where
        K: crate::kind::ContinuousColor,
    {
        let previous = &mut self.description.payload_mut().color_label;
        let next = label.into();
        if let Some(layout) = previous.get_layout().filter(|layout| {
            layout.hidden()
                && next.get_layout().is_none()
                && previous.as_str().is_empty()
                && !previous.needs_prose()
        }) {
            let mut restored = layout.clone();
            restored.edit_instructions().visibility = None;
            if restored.get_alignment().is_none()
                && restored.instructions() == &crate::text::TextInstructions::default()
            {
                previous.edit_clear_layout();
            } else {
                previous.edit_layout(restored);
            }
        }
        previous
            .replace_from(next)
            .expect("public Text always has a source");
        self
    }

    /// Replace numeric presentation for this Plot's continuous color guide.
    /// Shared Canvas guides require identical complete effective formats before fonts.
    /// ```compile_fail
    /// use lichtung_plot::{kind, NumericFormat, Plot};
    /// fn unsupported(plot: Plot<kind::Waterfall>, format: NumericFormat) {
    ///     let _ = plot.color_label_format(format);
    /// }
    /// ```
    #[must_use]
    pub fn color_label_format(self, format: impl Into<Option<NumericFormat>>) -> Self
    where
        K: crate::kind::ContinuousColor,
    {
        self.with_numeric_format(NumericTarget::COLOR_LABEL, format.into())
    }

    /// Add caller-owned wrapped text for one fully-null Cartesian heatmap row.
    #[must_use]
    pub fn heatmap_null_row_annotation(mut self, annotation: HeatmapNullRowAnnotation) -> Self
    where
        K: crate::kind::HeatmapOptions,
    {
        self.description
            .payload_mut()
            .heatmap_null_row_annotations
            .push(annotation);
        self
    }

    /// Set a strict Boolean column whose true heatmap cells receive a prominent border.
    #[must_use]
    pub fn highlight_cells(mut self, values: BooleanValues) -> Self
    where
        K: crate::kind::CellOptions,
    {
        self.description.payload_mut().highlight_cells = Some(values);
        self.description.renew_role(DataRole::HighlightCells);
        self
    }

    /// Hide selected observations from the heatmap and its automatic color domain.
    /// Pass `None` to reveal them with their original values and highlights.
    pub fn display_mask(
        mut self,
        values: impl Into<CellInput<BooleanValues>>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::CellOptions,
    {
        let binding = self.description.input_ref().bind_mask(values.into())?;
        self.description.payload_mut().display_mask = binding;
        self.description
            .renew_domain(DomainSlot::Cells(DataRole::DisplayMask));
        self.description.renew_role(DataRole::DisplayMask);
        Ok(self)
    }

    /// Bind nullable numbers or literal strings independently of cell fill.
    /// `None` restores fill labels. Visibility and number format are unchanged.
    pub fn annotation_values(
        mut self,
        values: impl Into<CellInput<AnnotationValues>>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::HeatmapOptions,
    {
        let binding = self
            .description
            .input_ref()
            .bind_annotations(values.into())?;
        self.description.payload_mut().annotation_values = binding;
        self.description
            .renew_domain(DomainSlot::Cells(DataRole::AnnotationValues));
        self.description.renew_role(DataRole::AnnotationValues);
        Ok(self)
    }

    /// Borrow the original record-aligned display mask.
    pub fn get_display_mask(&self) -> Option<&BooleanValues>
    where
        K: crate::kind::CellOptions,
    {
        self.description
            .payload
            .display_mask
            .as_ref()
            .map(|values| &values.aligned)
    }

    /// Read the independent keyed source in auxiliary order, when provided.
    pub fn get_display_mask_table(&self) -> Option<&CellValues>
    where
        K: crate::kind::CellOptions,
    {
        self.description
            .payload
            .display_mask
            .as_ref()?
            .source
            .as_ref()
    }

    /// Borrow the independent annotation source, if configured.
    pub fn get_annotation_values(&self) -> Option<&AnnotationValues>
    where
        K: crate::kind::HeatmapOptions,
    {
        self.description
            .payload
            .annotation_values
            .as_ref()
            .map(|values| &values.aligned)
    }

    /// Read the independent keyed source in auxiliary order, when provided.
    pub fn get_annotation_values_table(&self) -> Option<&CellValues>
    where
        K: crate::kind::HeatmapOptions,
    {
        self.description
            .payload
            .annotation_values
            .as_ref()?
            .source
            .as_ref()
    }

    /// Show or hide numeric labels beside point-only Coefficient estimates.
    /// One precision is selected from every available prepared estimate in the panel.
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot};
    /// fn unsupported(plot: Plot<kind::Forest>) {
    ///     let _ = plot.estimate_labels(true);
    /// }
    /// ```
    #[must_use]
    pub fn estimate_labels(mut self, visible: bool) -> Self
    where
        K: crate::kind::CoefficientOptions,
    {
        self.description.payload_mut().estimate_labels = visible;
        self
    }

    /// Replace the estimate-label format, independently of its visibility.
    /// None restores automatic numeric presentation.
    #[must_use]
    pub fn estimate_label_format(self, format: impl Into<Option<NumericFormat>>) -> Self
    where
        K: crate::kind::CoefficientOptions,
    {
        self.with_numeric_format(NumericTarget::ESTIMATE_LABEL, format.into())
    }

    /// Configure significance typography independently of axis text.
    #[must_use]
    pub const fn significance_mark_style(
        mut self,
        style: crate::elements::SignificanceMarkStyle,
    ) -> Self
    where
        K: crate::kind::SignificanceStyle,
    {
        self.description.significance_mark_style = Some(style);
        self
    }

    /// Replace the author’s alternative description without adding visible text.
    /// The description is read in logical order and does not affect layout.
    #[must_use]
    pub fn alt_text(mut self, text: impl Into<crate::Text>) -> Self {
        self.description.alt_text = text.into();
        self
    }

    /// Borrow the complete author declaration, including an explicit empty description.
    #[must_use]
    pub fn get_alt_text(&self) -> Option<&crate::Text> {
        self.description.alt_text.provided()
    }

    /// Set the chart title.
    ///
    /// Plain strings replace content while retaining existing appearance and layout
    /// instructions. A supplied Text's present style or whole layout replaces that
    /// instruction; an explicit default layout resets it to owner defaults.
    #[must_use]
    pub fn title(mut self, title: impl Into<crate::Text>) -> Self {
        self.description
            .title
            .replace_from(title.into())
            .expect("public Text always has a source");
        self
    }

    /// Set the chart subtitle.
    /// Content and instruction replacement follow [`Self::title`].
    #[must_use]
    pub fn subtitle(mut self, subtitle: impl Into<crate::Text>) -> Self {
        self.description
            .subtitle
            .replace_from(subtitle.into())
            .expect("public Text always has a source");
        self
    }

    /// Align this Plot's title and each of its lines to a physical edge or center.
    ///
    /// Overrides the Canvas panel default and this Plot's complete theme. Repeated
    /// calls replace only this instruction; theme attachment order is independent.
    /// Start and End are physical left and right after the owning content insets.
    /// ```
    /// use lichtung_plot::{NumericValues, Plot, Theme, text::TextAlignment};
    /// let plot = Plot::scatter(
    ///     NumericValues::new("x", [1.0, 2.0]),
    ///     NumericValues::new("y", [2.0, 1.0]),
    /// ).title("Title").subtitle("Independent subtitle")
    ///  .title_alignment(TextAlignment::End)
    ///  .subtitle_alignment(TextAlignment::Start)
    ///  .theme(Theme::nature());
    /// # let _ = plot;
    /// ```
    #[must_use]
    pub const fn title_alignment(mut self, alignment: crate::text::TextAlignment) -> Self {
        self.description.title.edit_alignment(alignment);
        self
    }

    /// Align this Plot's subtitle independently of its title.
    ///
    /// Overrides the Canvas panel subtitle default, then the optional theme
    /// subtitle alignment, then the final effective title alignment. Omitting this
    /// call contributes no instruction; it does not bypass those lower owners.
    #[must_use]
    pub const fn subtitle_alignment(mut self, alignment: crate::text::TextAlignment) -> Self {
        self.description.subtitle.edit_alignment(alignment);
        self
    }

    /// Set the chart caption.
    /// Content and instruction replacement follow [`Self::title`].
    #[must_use]
    pub fn caption(mut self, caption: impl Into<crate::Text>) -> Self {
        self.description
            .payload_mut()
            .caption
            .replace_from(caption.into())
            .expect("public Text always has a source");
        self
    }

    /// Set the x-axis label.
    /// Local style and line alignment are independent of the y title. Replacement
    /// follows [`Self::title`], preserving prior instructions when omitted.
    #[must_use]
    pub fn x_label(mut self, label: impl Into<crate::Text>) -> Self {
        self.description
            .payload_mut()
            .x_label
            .replace_from(label.into())
            .expect("public Text always has a source");
        self
    }

    /// Set the y-axis label.
    /// Local line alignment applies before the existing vertical title transform.
    /// Content and instruction replacement follow [`Self::title`].
    #[must_use]
    pub fn y_label(mut self, label: impl Into<crate::Text>) -> Self {
        self.description
            .payload_mut()
            .y_label
            .replace_from(label.into())
            .expect("public Text always has a source");
        self
    }

    /// Set presentation rules for every label inferred from data identities.
    #[must_use]
    pub fn labels(mut self, labels: Labels) -> Self {
        let labels = labels.with_captured_aliases_from(self.description.get_labels());
        self.description.payload_mut().labels = labels;
        self
    }

    /// Select eligible x category labels without removing categories or ticks.
    /// ```compile_fail
    /// use lichtung_plot::{NumericValues, Plot, coordinates::CategoryLabelSelection};
    /// let _ = Plot::scatter(NumericValues::new("x",[1.0]),NumericValues::new("y",[1.0]))
    ///     .x_category_labels(CategoryLabelSelection::all());
    /// ```
    #[must_use]
    pub fn x_category_labels(mut self, value: crate::coordinates::CategoryLabelSelection) -> Self
    where
        K: crate::kind::CategoricalX,
    {
        self.description.payload_mut().axes[0].category_labels = value;
        self
    }

    /// Select eligible y category labels without removing categories or ticks.
    #[must_use]
    pub fn y_category_labels(mut self, value: crate::coordinates::CategoryLabelSelection) -> Self
    where
        K: crate::kind::CategoricalY,
    {
        self.description.payload_mut().axes[1].category_labels = value;
        self
    }

    /// Set explicit strictly ascending x-axis limits (numeric, date, instant, or duration).
    #[must_use]
    pub fn x_limits<B: Into<crate::coordinates::AxisBound>>(mut self, min: B, max: B) -> Self
    where
        K: crate::kind::NumericX,
    {
        set_axis_limits(
            &mut self.description.payload_mut().axes[0],
            min.into(),
            max.into(),
        );
        self.description.capture_axis_config(0);
        self
    }

    /// Set explicit strictly ascending y-axis limits (numeric, date, instant, or duration).
    #[must_use]
    pub fn y_limits<B: Into<crate::coordinates::AxisBound>>(mut self, min: B, max: B) -> Self
    where
        K: crate::kind::NumericY,
    {
        set_axis_limits(
            &mut self.description.payload_mut().axes[1],
            min.into(),
            max.into(),
        );
        self.description.capture_axis_config(1);
        self
    }

    /// Set a pre-validated explicit x-axis window.
    #[must_use]
    pub fn x_window(mut self, window: crate::coordinates::AxisWindow) -> Self
    where
        K: crate::kind::NumericX,
    {
        let [lower, upper] = window.into_bounds();
        set_axis_limits(&mut self.description.payload_mut().axes[0], lower, upper);
        self.description.capture_axis_config(0);
        self
    }

    /// Set a pre-validated explicit y-axis window.
    #[must_use]
    pub fn y_window(mut self, window: crate::coordinates::AxisWindow) -> Self
    where
        K: crate::kind::NumericY,
    {
        let [lower, upper] = window.into_bounds();
        set_axis_limits(&mut self.description.payload_mut().axes[1], lower, upper);
        self.description.capture_axis_config(1);
        self
    }

    /// Replace automatic x-axis ticks with caller-labeled numeric or temporal positions.
    #[must_use]
    pub fn x_ticks<P: Into<crate::coordinates::AxisValue>>(
        mut self,
        ticks: Vec<impl Into<(P, crate::Text)>>,
    ) -> Self
    where
        K: crate::kind::NumericX,
    {
        set_axis_ticks(&mut self.description.payload_mut().axes[0], ticks);
        self.description.capture_axis_config(0);
        self
    }

    /// Replace automatic y-axis ticks with caller-labeled numeric or temporal positions.
    #[must_use]
    pub fn y_ticks<P: Into<crate::coordinates::AxisValue>>(
        mut self,
        ticks: Vec<impl Into<(P, crate::Text)>>,
    ) -> Self
    where
        K: crate::kind::NumericY,
    {
        set_axis_ticks(&mut self.description.payload_mut().axes[1], ticks);
        self.description.capture_axis_config(1);
        self
    }

    /// Replace the complete generated x-tick selection.
    ///
    /// Exact [`Self::x_ticks`] take precedence in either setter order, independently
    /// of generated count limits. Targets allow nice-step deviation; maxima bound
    /// complete in-domain sources, including endpoints. Automatic resets a previous
    /// interval or count. The actual axis must be numeric; an interval must also
    /// match its linear/logarithmic scale. Mismatches reject before fonts.
    /// ```
    /// use lichtung_plot::{NumericValues, Plot, coordinates::TickGeneration};
    /// let plot = Plot::scatter(NumericValues::new("x", [0.0, 10.0]),
    ///     NumericValues::new("y", [0.0, 4.0]))
    ///     .x_tick_generation(TickGeneration::target(5)?)
    ///     .y_tick_generation(TickGeneration::maximum(4)?)
    ///     .x_tick_generation(TickGeneration::automatic());
    /// # let _ = plot;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, coordinates::TickGeneration};
    /// fn categorical(plot: Plot<kind::Bar>, generation: TickGeneration) {
    ///     let _ = plot.x_tick_generation(generation);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{Plot, coordinates::TickGeneration};
    /// fn erased(plot: Plot, generation: TickGeneration) {
    ///     let _ = plot.x_tick_generation(generation);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, coordinates::TickGeneration};
    /// fn matrix(plot: Plot<kind::Matrix>, generation: TickGeneration) {
    ///     let _ = plot.x_tick_generation(generation);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, coordinates::TickGeneration};
    /// fn heatmap(plot: Plot<kind::Heatmap>, generation: TickGeneration) {
    ///     let _ = plot.x_tick_generation(generation);
    /// }
    /// ```
    #[must_use]
    pub fn x_tick_generation(mut self, generation: impl Into<AxisTickPolicy>) -> Self
    where
        K: crate::kind::NumericX,
    {
        set_axis_generation(
            &mut self.description.payload_mut().axes[0],
            generation.into(),
        );
        self.description.capture_axis_config(0);
        self
    }

    /// Read the primary x-axis policy set by [`Self::x_tick_generation`],
    /// even when exact ticks or local overrides take precedence.
    #[must_use]
    pub fn get_x_tick_generation(&self) -> AxisTickPolicy
    where
        K: crate::kind::NumericX,
    {
        axis_generation(self.description.x_axis_spec())
    }

    /// Replace the complete generated y-tick selection, independently of x.
    ///
    /// Exact [`Self::y_ticks`] take precedence in either setter order. Only the
    /// existing sealed numeric-y families admit this instruction. Automatic resets
    /// any previous interval or count; actual categorical axes reject other choices.
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, coordinates::TickGeneration};
    /// fn categorical(plot: Plot<kind::Beeswarm>, generation: TickGeneration) {
    ///     let _ = plot.y_tick_generation(generation);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{Plot, coordinates::TickGeneration};
    /// fn erased(plot: Plot, generation: TickGeneration) {
    ///     let _ = plot.y_tick_generation(generation);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, coordinates::TickGeneration};
    /// fn matrix(plot: Plot<kind::Matrix>, generation: TickGeneration) {
    ///     let _ = plot.y_tick_generation(generation);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, coordinates::TickGeneration};
    /// fn heatmap(plot: Plot<kind::Heatmap>, generation: TickGeneration) {
    ///     let _ = plot.y_tick_generation(generation);
    /// }
    /// ```
    #[must_use]
    pub fn y_tick_generation(mut self, generation: impl Into<AxisTickPolicy>) -> Self
    where
        K: crate::kind::NumericY,
    {
        set_axis_generation(
            &mut self.description.payload_mut().axes[1],
            generation.into(),
        );
        self.description.capture_axis_config(1);
        self
    }

    /// Read the primary y-axis policy set by [`Self::y_tick_generation`],
    /// even when exact ticks or local overrides take precedence.
    #[must_use]
    pub fn get_y_tick_generation(&self) -> AxisTickPolicy
    where
        K: crate::kind::NumericY,
    {
        axis_generation(self.description.y_axis_spec())
    }

    /// Replace generated numeric x-tick presentation; exact tick text takes precedence.
    /// Forest Log10 ticks format mathematical powers, retaining exponent-space positions.
    /// An actual categorical axis rejects this instruction before fonts.
    /// ```compile_fail
    /// use lichtung_plot::{kind, NumericFormat, Plot};
    /// fn unsupported(plot: Plot<kind::Matrix>, format: NumericFormat) {
    ///     let _ = plot.x_tick_format(format);
    /// }
    /// ```
    #[must_use]
    pub fn x_tick_format(self, format: impl Into<Option<NumericFormat>>) -> Self
    where
        K: crate::kind::NumericX,
    {
        self.with_numeric_format(NumericTarget::X_TICK, format.into())
    }

    /// Replace generated numeric y-tick presentation; exact tick text takes precedence.
    /// This changes displayed numbers without changing scientific coordinates.
    /// ```compile_fail
    /// use lichtung_plot::{kind, NumericFormat, Plot};
    /// fn unsupported(plot: Plot<kind::Waterfall>, format: NumericFormat) {
    ///     let _ = plot.y_tick_format(format);
    /// }
    /// ```
    #[must_use]
    pub fn y_tick_format(self, format: impl Into<Option<NumericFormat>>) -> Self
    where
        K: crate::kind::NumericY,
    {
        self.with_numeric_format(NumericTarget::Y_TICK, format.into())
    }

    /// Append one scientific reference layer. The child of the added layer
    /// retains the original [`GuideSpec`] for [`crate::Element::get_guide`].
    /// Bands paint before lines, both above primary marks by default.
    #[must_use]
    pub fn guide(mut self, guide: GuideSpec) -> Self
    where
        K: crate::kind::Guides,
    {
        self.description.push_guide(guide);
        self
    }

    /// Place groups at their original numeric, date, instant or duration values.
    /// Text categories keep their existing slots. The default is `false`.
    #[must_use]
    pub fn native_scale(mut self, enabled: bool) -> Self
    where
        K: crate::kind::NativeScale,
    {
        self.description.payload_mut().native_scale = enabled;
        self
    }

    /// Whether the declaration requests positions on their original scale.
    #[must_use]
    pub fn get_native_scale(&self) -> bool
    where
        K: crate::kind::NativeScale,
    {
        self.description.payload.native_scale
    }

    /// Set the primary categorical display order.
    ///
    /// Passing [`crate::coordinates::ValueSort`] selects value-derived ordering after the
    /// supported plot family has prepared one scalar value per category. This
    /// option is supported by bar families and point-interval plots; heatmaps
    /// use [`Self::x_category_order`] and [`Self::y_category_order`].
    #[must_use]
    pub fn category_order(mut self, order: impl Into<CategoryOrder>) -> Self
    where
        K: crate::kind::CategoryOrder,
    {
        self.description.payload_mut().category_orders.primary = order.into();
        self
    }

    /// Set the horizontal categorical order for a heatmap.
    ///
    /// Heatmap axes accept observed or explicit ordering. Value-derived
    /// ordering is ambiguous because one axis category owns multiple cells.
    #[must_use]
    pub fn x_category_order(mut self, order: impl Into<CategoryOrder>) -> Self
    where
        K: crate::kind::CellOptions,
    {
        self.description.payload_mut().category_orders.x = order.into();
        self
    }

    /// Set the vertical categorical order for a heatmap.
    ///
    /// Heatmap axes accept observed or explicit ordering. Value-derived
    /// ordering is ambiguous because one axis category owns multiple cells.
    #[must_use]
    pub fn y_category_order(mut self, order: impl Into<CategoryOrder>) -> Self
    where
        K: crate::kind::CellOptions,
    {
        self.description.payload_mut().category_orders.y = order.into();
        self
    }

    /// Color positive and negative bars with distinct theme colors.
    #[must_use]
    pub fn color_by_sign(mut self) -> Self
    where
        K: crate::kind::SignedBars,
    {
        self.description.payload_mut().color_by_sign = true;
        self
    }

    /// Draw a reference line at zero on the continuous axis.
    #[must_use]
    pub fn zero_line(mut self) -> Self
    where
        K: crate::kind::ZeroLine,
    {
        self.description.payload_mut().zero_line = true;
        self
    }

    /// Set one typed availability value per aligned estimate row.
    #[must_use]
    pub fn estimate_status(self, statuses: impl IntoIterator<Item = EstimateStatus>) -> Self
    where
        K: crate::kind::EstimateStatus,
    {
        self.with_estimate_status(EstimateStatusBinding::new(statuses))
    }

    /// Map an original Boolean estimate availability column.
    pub fn estimate_status_boolean(self, values: BooleanValues) -> crate::Result<Self>
    where
        K: crate::kind::EstimateStatus,
    {
        Ok(self.with_estimate_status(EstimateStatusBinding::boolean(values)?))
    }

    /// Map an original categorical estimate availability column.
    pub fn estimate_status_categorical<S: AsRef<str>>(
        self,
        values: CategoryValues,
        mapping: impl IntoIterator<Item = (S, EstimateStatus)>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::EstimateStatus,
    {
        Ok(self.with_estimate_status(EstimateStatusBinding::categorical(values, mapping)?))
    }

    /// Reuse an explicit availability declaration, including its original
    /// mapping and projected observation identities.
    #[must_use]
    pub fn with_estimate_status(mut self, binding: EstimateStatusBinding) -> Self
    where
        K: crate::kind::EstimateStatus,
    {
        self.description.payload_mut().estimate_status = Some(binding);
        self.description.renew_role(DataRole::EstimateStatus);
        self
    }

    /// Inspect explicit availability and its original declaration, if bound.
    pub fn get_estimate_status(&self) -> Option<&EstimateStatusBinding> {
        self.description.payload.estimate_status.as_ref()
    }

    /// Choose how missing observations affect connectivity within each group.
    ///
    /// A null or NaN y ends a run under [`crate::plots::GapPolicy::Break`].
    /// Sorted lines and trajectories always require x so the gap can be placed.
    /// Source-ordered paths can also use a missing x as a separator.
    #[must_use]
    pub fn gaps(mut self, policy: crate::plots::GapPolicy) -> Self
    where
        K: crate::kind::Gaps,
    {
        self.description.gaps = policy;
        self
    }

    /// Read the declared missing-observation policy.
    #[must_use]
    pub fn get_gaps(&self) -> crate::plots::GapPolicy
    where
        K: crate::kind::Gaps,
    {
        self.description.gaps
    }

    /// Set whether line-like plot families draw markers at estimates.
    #[must_use]
    pub fn show_markers(mut self, visible: bool) -> Self
    where
        K: crate::kind::Markers,
    {
        self.description.set_markers_visible(visible);
        self
    }

    /// Replace the complete categorical palette/map selection for active raw identities.
    ///
    /// Accepts [`crate::scales::CategoricalColorScale`], [`crate::scales::QualitativePalette`],
    /// or [`crate::scales::CategoricalColorMap`].
    #[must_use]
    ///
    /// The retired map-only setter is unavailable:
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::CategoricalColorScale};
    /// fn old_setter(plot: Plot<kind::Scatter>, scale: CategoricalColorScale) {
    ///     let _ = plot.categorical_colors(scale);
    /// }
    /// ```
    /// This attachment is not an accent-only or erased-family capability:
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::CategoricalColorScale};
    /// fn wrong_family(plot: Plot<kind::Regression>, scale: CategoricalColorScale) {
    ///     let _ = plot.categorical_color_scale(scale);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{Plot, scales::CategoricalColorScale};
    /// fn erased(plot: Plot, scale: CategoricalColorScale) {
    ///     let _ = plot.categorical_color_scale(scale);
    /// }
    /// ```
    pub fn categorical_color_scale(
        mut self,
        scale: impl Into<crate::scales::CategoricalColorScale>,
    ) -> Self
    where
        K: crate::kind::CategoricalScale,
    {
        self.description.payload_mut().categorical_color_scale = Some(scale.into());
        self
    }

    /// Replace the complete continuous kind, optional gradient and optional exact domain.
    ///
    /// Accepts [`crate::scales::ContinuousColorScale`] or [`crate::scales::SequentialGradient`]
    /// (equivalent to `ContinuousColorScale::sequential(gradient, None)`).
    #[must_use]
    ///
    /// Exact limits belong to the complete typed selection:
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot};
    /// fn old_limits(plot: Plot<kind::Heatmap>) {
    ///     let _ = plot.color_limits(0.0, 1.0);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot};
    /// fn old_limits(plot: Plot<kind::Beeswarm>) {
    ///     let _ = plot.color_limits(0.0, 1.0);
    /// }
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, Plot, scales::ContinuousColorScale};
    /// fn old_selector(plot: Plot<kind::Heatmap>, scale: ContinuousColorScale) {
    ///     let _ = plot.x_scale(scale);
    /// }
    /// ```
    pub fn continuous_color_scale(
        mut self,
        scale: impl Into<crate::scales::ContinuousColorScale>,
    ) -> Self
    where
        K: crate::kind::ContinuousColor,
    {
        self.description.payload_mut().continuous_color_scale = Some(scale.into());
        self.description.capture_color_reference();
        self
    }

    /// Select the domain policy without replacing the current gradient,
    /// center, normalization, colorbar ticks or out-of-range colors.
    pub fn color_range(mut self, range: crate::scales::ColorRange) -> crate::Result<Self>
    where
        K: crate::kind::ContinuousColor,
    {
        let scale = self
            .description
            .payload_mut()
            .continuous_color_scale
            .take()
            .unwrap_or_else(|| {
                crate::scales::ContinuousColorScale::sequential(None, None)
                    .expect("default sequential scale")
            });
        Ok(self.continuous_color_scale(scale.color_range(range)?))
    }

    /// Return the declared color domain policy, independent of the current sample.
    pub fn get_color_range(&self) -> crate::scales::ColorRange
    where
        K: crate::kind::ContinuousColor,
    {
        self.description.continuous_color_scale_spec().map_or_else(
            crate::scales::ColorRange::auto,
            crate::scales::ContinuousColorScale::get_color_range,
        )
    }

    /// Attach an explicit top-left panel identifier, even when automatic tags are off.
    pub fn panel_tag(self, text: impl Into<crate::Text>) -> crate::Result<Self>
    where
        K: crate::kind::TextAnnotation,
    {
        self.panel_tag_with(text, crate::elements::PanelTagOptions::default())
    }

    /// Attach an explicit panel identifier to the selected corner and views.
    pub fn panel_tag_with(
        self,
        text: impl Into<crate::Text>,
        options: crate::elements::PanelTagOptions,
    ) -> crate::Result<Self>
    where
        K: crate::kind::TextAnnotation,
    {
        let mut note = PlotTextAnnotation::new(options.corner, text)?.into_panel_tag()?;
        if let Some(target) = options.target {
            note = note.target(target);
        }
        note.validate_target(&self)?;
        Ok(self.text_annotation(note))
    }

    /// Attach a single text element at its authored corner or typed coordinates.
    /// The new added layer and its text child can both be read and edited.
    #[must_use]
    pub fn text_annotation(mut self, annotation: PlotTextAnnotation) -> Self
    where
        K: crate::kind::TextAnnotation,
    {
        self.description.push_panel_annotation(annotation);
        self
    }

    /// Render scatter-like point marks without the default white outline.
    #[must_use]
    pub fn hide_point_outline(mut self) -> Self
    where
        K: crate::kind::PointOutline,
    {
        self.description
            .set_primary_point_outline(crate::style::StyleOverride::Disabled);
        self
    }

    /// Set a complete explicit Plot theme.
    ///
    /// Clearing this slot restores inheritance from a parent Canvas, or the
    /// standalone construction default, or Publication.
    #[must_use]
    pub fn theme(mut self, theme: impl Into<Option<Theme>>) -> Self {
        self.description.payload_mut().theme = theme.into().map(std::sync::Arc::new);
        self
    }

    /// Replace or clear this Plot's local construction default independently of
    /// its explicit theme. A real parent theme takes precedence over this default.
    #[must_use]
    pub fn default_theme(mut self, theme: impl Into<Option<Theme>>) -> Self {
        self.description.payload_mut().default_theme = theme.into().map(std::sync::Arc::new);
        self
    }

    /// Configure pairwise bracket packing, or restore theme defaults with `None`.
    pub fn significance_layout(
        mut self,
        layout: impl Into<Option<crate::elements::SignificanceLayout>>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::Significance<crate::elements::Pairwise>,
    {
        self.description.payload_mut().significance_layout = layout.into();
        Ok(self)
    }

    /// Append caller-owned significance annotations of one placement.
    ///
    /// Ordinary bars accept attached and pairwise annotations through separate
    /// calls. Other plot families expose only their supported placement.
    #[must_use]
    pub fn significance<P>(mut self, annotations: impl IntoIterator<Item = Significance<P>>) -> Self
    where
        K: crate::kind::Significance<P>,
    {
        self.description
            .payload_mut()
            .significance
            .extend(annotations.into_iter().map(Significance::into_annotation));
        self
    }

    /// Allocate exactly this width in CSS pixels and derive height from content.
    ///
    /// Without a sizing call, both dimensions are derived from content. This
    /// replaces the complete request, clearing any height set by [`Self::size`].
    /// Zero is rejected during preflight, without a setter panic. An embedded
    /// Plot's standalone request does not control its Canvas cell.
    ///
    /// ```no_run
    /// use lichtung_plot::{NumericValues, Plot};
    /// let output = Plot::scatter(
    ///     NumericValues::new("x", [0.0, 1.0]),
    ///     NumericValues::new("y", [1.0, 0.0]),
    /// )
    /// .size(600, 1)
    /// .width(600)
    /// .svg_preserve_text("figure")?;
    /// assert_eq!(output.width(), 600.0);
    /// assert!(output.height() > 0.0);
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    #[must_use]
    pub const fn width(mut self, width: u32) -> Self {
        self.description.root_size = crate::layout::RootRequest::width(width as f64);
        self
    }

    /// Set the exact outer height in CSS pixels at natural width.
    /// Replaces any previous size. Zero or insufficient height fails preflight.
    #[must_use]
    pub const fn height(mut self, height: u32) -> Self {
        self.description.root_size = crate::layout::RootRequest::height(height as f64);
        self
    }

    /// Read the standalone request before layout, or None for natural sizing.
    #[must_use]
    pub fn get_size(&self) -> Option<crate::layout::SizeRequest> {
        self.description.root_size.authored()
    }

    /// Restore natural width and measured height.
    #[must_use]
    pub const fn clear_size(mut self) -> Self {
        self.description.root_size = crate::layout::RootRequest::Natural;
        self
    }

    /// Cap the natural complete outer width and measure height at the selected width.
    ///
    /// This replaces any earlier sizing request. It does not fill a cap wider
    /// than natural content, enable text reduction, or change embedded Canvas
    /// assignments. Zero rejects during owning-root preflight, not in this setter.
    /// ```
    /// use lichtung_plot::{NumericValues, Plot};
    /// let plot = Plot::scatter(NumericValues::new("x", [0.0, 1.0]),
    ///                          NumericValues::new("y", [1.0, 0.0]))
    ///     .title("A width-capped scientific figure").max_width(640);
    /// # let _ = plot;
    /// ```
    #[must_use]
    pub const fn max_width(mut self, maximum: u32) -> Self {
        self.description.root_size = crate::layout::RootRequest::MaxWidth(maximum);
        self
    }

    /// Allocate exactly this width and height in CSS pixels.
    ///
    /// This replaces the complete sizing request. Content must fit without
    /// changing either dimension; zero dimensions reject during preflight.
    /// Final canonical dimensions are available on [`crate::Output`].
    #[must_use]
    pub const fn size(mut self, width: u32, height: u32) -> Self {
        self.description.root_size = crate::layout::RootRequest::size(width as f64, height as f64);
        self
    }

    /// Request an exact physical page size, using absolute publication units.
    ///
    /// Layout uses the inward spatial budget of this page. Output retains the
    /// original size and exact CSS viewport, independently of the raster DPI.
    pub fn size_with_unit(
        mut self,
        width: f64,
        height: f64,
        unit: crate::layout::SizeUnit,
    ) -> crate::Result<Self> {
        self.description.root_size = crate::layout::RootRequest::ExactSize(
            crate::layout::RootSize::with_unit(width, height, unit)?,
        );
        Ok(self)
    }

    /// Replace the whole-series legend entry for a Scatter or an ordinary Line.
    ///
    /// Accepts [`crate::elements::LayerKey`] (`Auto`, `Hidden`, `Label(...)`),
    /// [`crate::Text`], `&str`, `String`, or `&String` (converted to `LayerKey::Label(...)`).
    ///
    /// `Label` adds one key alongside mapped guides and independent point layers.
    /// `Hidden` suppresses that entry; `Auto` restores automatic guides.
    /// An explicit [`crate::elements::Overlay::key`] replaces this request on attachment.
    #[must_use]
    pub fn series_key(mut self, key: impl Into<crate::elements::LayerKey>) -> Self
    where
        K: crate::kind::SeriesKey,
    {
        self.description.payload_mut().series_key = key.into();
        self
    }

    /// Borrow the whole-series request before guide policy and composition.
    pub fn get_series_key(&self) -> &crate::elements::LayerKey
    where
        K: crate::kind::SeriesKey,
    {
        &self.description.payload.series_key
    }

    /// Set the legend visibility and placement policy.
    ///
    /// Accepts [`LegendPolicy`] (`Automatic`, `Hidden`, `Visible(...)`) or
    /// [`crate::guides::LegendPosition`] directly (equivalent to `LegendPolicy::Visible(position)`).
    ///
    /// Native Heatmap/Beeswarm keep their right guide track and Matrix its trailing
    /// grid track; Hidden suppresses their guide. Standard panels use the selected
    /// inside/outside edge. All exact families can explain declared data alpha.
    #[must_use]
    pub fn legend(mut self, policy: impl Into<LegendPolicy>) -> Self
    where
        K: crate::kind::Legend,
    {
        self.description.payload_mut().legend_policy = policy.into();
        self
    }

    /// Replace discrete guide composition; the default is Combined.
    ///
    /// This changes only section semantics, independently of theme, labels,
    /// visibility, placement and sizing. Facets use this owning Plot selection.
    /// Canvas Shared uses its own selection; PerPlot uses each Plot's value.
    /// See [`crate::guides::LegendComposition::Separate`] for truthful factorization.
    /// ```
    /// use lichtung_plot::{CategoryValues, NumericValues, Plot, guides::LegendComposition};
    /// let plot = Plot::scatter(NumericValues::new("x", [0.0, 1.0]),
    ///     NumericValues::new("y", [1.0, 0.0]))
    ///     .hue(CategoryValues::new("cohort", ["control", "treated"])?)
    ///     .legend_composition(LegendComposition::Separate);
    /// # let _ = plot;
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    /// All exact families can explain declared alpha. Erased plots do not expose this setter:
    /// ```compile_fail
    /// use lichtung_plot::{Plot, guides::LegendComposition};
    /// fn erased(plot: Plot) { let _ = plot.legend_composition(LegendComposition::Separate); }
    /// ```
    #[must_use]
    pub const fn legend_composition(mut self, composition: crate::guides::LegendComposition) -> Self
    where
        K: crate::kind::Legend,
    {
        self.description.legend_composition = composition;
        self
    }

    /// Replace this Plot's declarative legend content plan.
    ///
    /// Pass [`LegendContent::default()`](crate::guides::LegendContent::default)
    /// to restore automatic legend generation. Incremental additions/edits and
    /// whole-legend replacement are mutually exclusive; a new call replaces
    /// the previous plan. Under [`CanvasLegendPolicy::Shared`](crate::guides::CanvasLegendPolicy::Shared),
    /// participating Plots may prepend or append groups, while Plot-level
    /// replacement and local anchored edits are rejected.
    /// ```
    /// use lichtung_plot::{
    ///     Color, NumericValues, Plot,
    ///     guides::{LegendContent, LegendEntry, LegendGroup, LegendSymbol},
    /// };
    /// let note = LegendGroup::entries([LegendEntry::new(
    ///     "threshold",
    ///     LegendSymbol::line(Color::rgb(20, 40, 80)),
    /// )])?;
    /// let plot = Plot::scatter(
    ///     NumericValues::new("x", [0.0, 1.0]),
    ///     NumericValues::new("y", [1.0, 0.0]),
    /// )
    /// .legend_content(LegendContent::append(note)?);
    /// assert_eq!(plot.get_legend_content().append_groups().len(), 1);
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    /// Erased plots do not expose this setter:
    /// ```compile_fail
    /// use lichtung_plot::{Plot, guides::LegendContent};
    /// fn erased(plot: Plot) { let _ = plot.legend_content(LegendContent::default()); }
    /// ```
    #[must_use]
    pub fn legend_content(mut self, content: crate::guides::LegendContent) -> Self
    where
        K: crate::kind::Legend,
    {
        self.description.payload_mut().legend_content = content;
        self
    }

    /// Borrow this Plot's declared [`LegendContent`](crate::guides::LegendContent) plan.
    #[must_use]
    pub fn get_legend_content(&self) -> &crate::guides::LegendContent
    where
        K: crate::kind::Legend,
    {
        self.description.legend_content_spec()
    }

    /// Borrow the legend and plot style at one callback ownership path.
    #[doc(hidden)]
    #[must_use]
    pub fn mounted_guides(
        &self,
        path: &crate::layout::PanelPath,
    ) -> Option<(
        &crate::guides::LegendContent,
        crate::layout::MountedPlotStyle<'_>,
    )>
    where
        K: crate::kind::Legend,
    {
        let plot = self.description.mounted_plot(path.steps())?;
        Some((
            plot.legend_content_spec(),
            crate::layout::MountedPlotStyle(plot),
        ))
    }

    /// Select a centered or deterministic source-row-displaced raw-observation
    /// overlay for a boxplot or violin plot.
    #[must_use]
    pub const fn raw_overlay(mut self, overlay: RawOverlay) -> Self
    where
        K: crate::kind::RawOverlay,
    {
        self.description.raw_overlay = overlay;
        self
    }
}

impl Plot<crate::kind::Matrix> {
    /// Remove cells whose zero-based column exceeds their row. Pass false
    /// to restore the full grid, retaining both original variable orders.
    #[must_use]
    pub fn corner(mut self, corner: bool) -> Self {
        let PlotInput::Matrix { variables } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        else {
            unreachable!("Matrix input")
        };
        variables.set_corner(corner);
        self
    }
}

impl<K: crate::kind::MatrixFamily> Plot<K> {
    /// Replace one original variable's numeric tick presentation in both
    /// Matrix directions. `variable` selects the original typed
    /// [`crate::data::RawKey`], not a display alias or inferred position.
    /// `None` restores automatic numeric ticks after verifying that the
    /// variable exists and is unambiguous.
    ///
    /// ```
    /// use lichtung_plot::{formatting::NumericTarget, NumericFormat, NumericValues, Plot};
    /// let format = NumericFormat::from_specifier(".1f")?;
    /// let plot = Plot::matrix(vec![
    ///     NumericValues::new("rain_mm", [1., 2., 3.]),
    ///     NumericValues::new("temp_c", [10., 12., 15.]),
    /// ])
    /// .matrix_tick_format("rain_mm", format.clone())?;
    /// assert_eq!(
    ///     plot.get_numeric_format(NumericTarget::matrix_tick("rain_mm"))?,
    ///     Some(&format)
    /// );
    /// let plot = plot.matrix_tick_format("rain_mm", None)?;
    /// assert!(plot.get_numeric_format(NumericTarget::matrix_tick("rain_mm"))?.is_none());
    /// # Ok::<(), lichtung_plot::Error>(())
    /// ```
    /// ```compile_fail
    /// use lichtung_plot::{kind, NumericFormat, Plot};
    /// fn unsupported(plot: Plot<kind::Scatter>, format: NumericFormat) {
    ///     let _ = plot.matrix_tick_format("x", format);
    /// }
    /// ```
    pub fn matrix_tick_format(
        self,
        variable: impl Into<crate::data::RawKey>,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        let target = NumericTarget::matrix_tick(variable);
        self.description.validate_numeric_target(&target)?;
        Ok(self.with_numeric_format(target, format.into()))
    }
}

impl Plot<crate::kind::Heatmap> {
    /// Select Cartesian or structural triangular heatmap cells.
    #[must_use]
    pub fn layout(mut self, layout: HeatmapLayout) -> Self {
        self.description.payload_mut().heatmap_layout = layout;
        self
    }

    /// Configure optional heatmap cell-value annotations.
    #[must_use]
    pub fn annotations(mut self, visible: bool) -> Self {
        self.description.payload_mut().heatmap_annotations = visible;
        self
    }
}
impl<K: crate::kind::CellOptions> Plot<K> {
    /// Replace the cell-value format, without changing annotation visibility.
    /// None restores automatic numeric presentation.
    #[must_use]
    pub fn cell_value_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::CELL_VALUE, format.into())
    }
}

impl<K: crate::kind::NumericX> Plot<K> {
    /// Set the continuous numeric scale along the horizontal axis.
    ///
    /// On `Forest`, [`AxisScale::Log10`] retains exact base-10 exponent display rules.
    #[must_use]
    pub fn x_scale(mut self, scale: AxisScale) -> Self {
        self.description.payload_mut().axes[0].scale = scale;
        self
    }

    /// Borrow the configured horizontal axis scale.
    #[must_use]
    pub fn get_x_scale(&self) -> &AxisScale {
        &self.description.x_axis_spec().scale
    }

    /// Reverse the visual direction of the horizontal axis (`max -> min`).
    #[must_use]
    pub fn x_reversed(mut self, reversed: bool) -> Self {
        self.description.payload_mut().axes[0].reversed = reversed;
        self
    }

    /// Whether the horizontal axis is visually reversed.
    #[must_use]
    pub fn is_x_reversed(&self) -> bool {
        self.description.x_axis_spec().reversed
    }

    /// Remove disjoint open finite intervals from the horizontal axis.
    pub fn x_breaks(
        mut self,
        breaks: impl IntoIterator<Item = crate::coordinates::AxisInterval>,
    ) -> crate::Result<Self> {
        let raw: Vec<_> = breaks.into_iter().collect();
        let normalized = crate::coordinates::scale::normalize_breaks(&raw, "x-axis")?;
        let axis = &mut self.description.payload_mut().axes[0];
        axis.breaks = normalized;
        if let Some(units) = &mut axis.units {
            units.breaks = None;
            units.captured.breaks = None;
        }
        self.description.capture_axis_config(0);
        Ok(self)
    }

    /// Borrow the configured open horizontal axis breaks in ascending order.
    #[must_use]
    pub fn get_x_breaks(&self) -> &[crate::coordinates::AxisInterval] {
        &self.description.x_axis_spec().breaks
    }

    /// Configure horizontal minor ticks and optional label visibility/format.
    ///
    /// When `minor` omits an explicit format override, any existing `x_minor_tick_format`
    /// override on the plot is preserved; providing a format updates the shared slot.
    #[must_use]
    pub fn x_minor_ticks(mut self, mut minor: crate::coordinates::MinorTicks) -> Self {
        let spec = &mut self.description.payload_mut().axes[0];
        if let Some(units) = &mut spec.units {
            units.minor_ticks = None;
        }
        let slot = &mut spec.minor_ticks;
        if minor.format.is_none() {
            minor.format.clone_from(&slot.format);
        }
        *slot = minor;
        self
    }

    /// Borrow the configured horizontal minor tick specification.
    #[must_use]
    pub fn get_x_minor_ticks(&self) -> &crate::coordinates::MinorTicks {
        &self.description.x_axis_spec().minor_ticks
    }

    /// Set or clear the numeric format applied to visible horizontal minor tick labels.
    #[must_use]
    pub fn x_minor_tick_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::X_MINOR_TICK, format.into())
    }
}

impl<K: crate::kind::NumericY> Plot<K> {
    /// Set the continuous numeric scale along the vertical axis.
    #[must_use]
    pub fn y_scale(mut self, scale: AxisScale) -> Self {
        self.description.payload_mut().axes[1].scale = scale;
        self
    }

    /// Borrow the configured vertical axis scale.
    #[must_use]
    pub fn get_y_scale(&self) -> &AxisScale {
        &self.description.y_axis_spec().scale
    }

    /// Reverse the visual direction of the vertical axis (`max -> min`).
    #[must_use]
    pub fn y_reversed(mut self, reversed: bool) -> Self {
        self.description.payload_mut().axes[1].reversed = reversed;
        self
    }

    /// Whether the vertical axis is visually reversed.
    #[must_use]
    pub fn is_y_reversed(&self) -> bool {
        self.description.y_axis_spec().reversed
    }

    /// Remove disjoint open finite intervals from the vertical axis.
    pub fn y_breaks(
        mut self,
        breaks: impl IntoIterator<Item = crate::coordinates::AxisInterval>,
    ) -> crate::Result<Self> {
        let raw: Vec<_> = breaks.into_iter().collect();
        let normalized = crate::coordinates::scale::normalize_breaks(&raw, "y-axis")?;
        let axis = &mut self.description.payload_mut().axes[1];
        axis.breaks = normalized;
        if let Some(units) = &mut axis.units {
            units.breaks = None;
            units.captured.breaks = None;
        }
        self.description.capture_axis_config(1);
        Ok(self)
    }

    /// Borrow the configured open vertical axis breaks in ascending order.
    #[must_use]
    pub fn get_y_breaks(&self) -> &[crate::coordinates::AxisInterval] {
        &self.description.y_axis_spec().breaks
    }

    /// Configure vertical minor ticks and optional label visibility/format.
    #[must_use]
    pub fn y_minor_ticks(mut self, mut minor: crate::coordinates::MinorTicks) -> Self {
        let spec = &mut self.description.payload_mut().axes[1];
        if let Some(units) = &mut spec.units {
            units.minor_ticks = None;
        }
        let slot = &mut spec.minor_ticks;
        if minor.format.is_none() {
            minor.format.clone_from(&slot.format);
        }
        *slot = minor;
        self
    }

    /// Borrow the configured vertical minor tick specification.
    #[must_use]
    pub fn get_y_minor_ticks(&self) -> &crate::coordinates::MinorTicks {
        &self.description.y_axis_spec().minor_ticks
    }

    /// Set or clear the numeric format applied to visible vertical minor tick labels.
    #[must_use]
    pub fn y_minor_tick_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::Y_MINOR_TICK, format.into())
    }
}

impl<K: crate::kind::Marker> Plot<K> {
    fn require_coordinate_plane(&self) -> crate::Result<()> {
        if self.kind() == crate::spec::PlotKind::Table {
            return Err(crate::Error::Data(
                "Table has no scientific axes or projection".into(),
            ));
        }
        Ok(())
    }

    /// Set the data-to-pixel aspect ratio constraint (`Auto`, `Equal`, or positive `Ratio`).
    #[must_use]
    pub fn aspect(mut self, aspect: crate::coordinates::Aspect) -> Self {
        self.description.payload_mut().aspect = aspect;
        self
    }

    /// Read the configured aspect ratio constraint.
    #[must_use]
    pub fn get_aspect(&self) -> crate::coordinates::Aspect {
        self.description.aspect_spec()
    }

    /// Append an unbounded reference line clipped dynamically against the resolved window and breaks.
    pub fn guide_line(
        self,
        anchor: (
            impl Into<crate::coordinates::NumericCoordinate>,
            impl Into<crate::coordinates::NumericCoordinate>,
        ),
        definition: impl Into<crate::elements::InfiniteLineSpec>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::Guides,
    {
        let spec = crate::elements::GuideSpec::line(anchor, definition)?;
        Ok(self.guide(spec))
    }

    /// Append a shaded vertical reference band spanning `[lower, upper]` in x.
    pub fn guide_x_band(
        self,
        lower: impl Into<crate::coordinates::NumericCoordinate>,
        upper: impl Into<crate::coordinates::NumericCoordinate>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::Guides,
    {
        let spec = crate::elements::GuideSpec::x_band(lower, upper)?;
        Ok(self.guide(spec))
    }

    /// Append a shaded horizontal reference band spanning `[lower, upper]` in y.
    pub fn guide_y_band(
        self,
        lower: impl Into<crate::coordinates::NumericCoordinate>,
        upper: impl Into<crate::coordinates::NumericCoordinate>,
    ) -> crate::Result<Self>
    where
        K: crate::kind::Guides,
    {
        let spec = crate::elements::GuideSpec::y_band(lower, upper)?;
        Ok(self.guide(spec))
    }

    /// Append a converted or independent secondary axis to any panel edge (`Top`, `Right`, `Bottom`, `Left`).
    pub fn secondary_axis(
        mut self,
        mut axis: crate::coordinates::SecondaryAxis,
    ) -> crate::Result<Self> {
        self.require_coordinate_plane()?;
        axis.validate()?;
        let side = usize::from(!axis.side().is_horizontal());
        let reference = self
            .description
            .secondary_reference(side, axis.get_transform().is_some())?;
        axis.capture_reference(reference.as_ref())
            .map_err(|e| e.with_prefix(&format!("secondary axis {:?}", axis.side())))?;
        self.description.payload_mut().secondary_axes.push(axis);
        self.description.capture_secondary_coordinates();
        Ok(self)
    }

    /// Inspect an authored secondary axis by its stable [`crate::coordinates::AxisRef`].
    pub fn get_secondary_axis(
        &self,
        reference: &crate::coordinates::AxisRef,
    ) -> crate::Result<&crate::coordinates::SecondaryAxis> {
        self.description
            .get_secondary_axis_spec(reference)
            .ok_or_else(|| {
                crate::Error::Data(
                    format!("undeclared secondary axis {reference:?} on plot").into(),
                )
            })
    }

    /// List all declared secondary axes paired with their stable `AxisRef::secondary(side, index)`.
    #[must_use]
    pub fn secondary_axes(
        &self,
    ) -> Vec<(
        crate::coordinates::AxisRef,
        &crate::coordinates::SecondaryAxis,
    )> {
        let mut counts = [0_usize; 4];
        self.description
            .secondary_axes_spec()
            .iter()
            .map(|sec| {
                let slot = match sec.side() {
                    crate::coordinates::AxisSide::Bottom => 0,
                    crate::coordinates::AxisSide::Left => 1,
                    crate::coordinates::AxisSide::Top => 2,
                    crate::coordinates::AxisSide::Right => 3,
                };
                let idx = counts[slot];
                counts[slot] += 1;
                (crate::coordinates::AxisRef::secondary(sec.side(), idx), sec)
            })
            .collect()
    }

    /// Set or clear the major tick numeric formatter of an existing secondary axis.
    pub fn secondary_tick_format(
        self,
        axis: crate::coordinates::AxisRef,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        let target = NumericTarget::secondary_tick(axis);
        self.description.validate_numeric_target(&target)?;
        Ok(self.with_numeric_format(target, format.into()))
    }

    /// Set or clear the minor tick numeric formatter of an existing secondary axis.
    pub fn secondary_minor_tick_format(
        self,
        axis: crate::coordinates::AxisRef,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        let target = NumericTarget::secondary_minor_tick(axis);
        self.description.validate_numeric_target(&target)?;
        Ok(self.with_numeric_format(target, format.into()))
    }

    /// Replace this panel's joint 2D coordinate projection without touching bound observations.
    #[must_use]
    pub fn coordinates(mut self, coordinates: crate::coordinates::Coordinates) -> Self {
        self.description.payload_mut().coordinates = coordinates;
        self
    }

    /// Borrow this panel's joint 2D coordinate projection.
    #[must_use]
    pub fn get_coordinates(&self) -> &crate::coordinates::Coordinates {
        self.description.coordinates_spec()
    }

    /// Overlay a readable coordinate grid whose output lies in the host scientific plane.
    pub fn coordinate_grid(
        mut self,
        grid: crate::coordinates::CoordinateGrid,
    ) -> crate::Result<Self> {
        self.require_coordinate_plane()?;
        if let Some(name) = &grid.name {
            if self
                .description
                .coordinate_grids_spec()
                .iter()
                .any(|g| g.name.as_deref() == Some(name.as_str()))
            {
                return Err(crate::Error::Data(
                    format!("duplicate coordinate grid name {name:?}").into(),
                ));
            }
        }
        self.description.payload_mut().coordinate_grids.push(grid);
        Ok(self)
    }

    /// Borrow overlaid coordinate grids.
    #[must_use]
    pub fn get_coordinate_grids(&self) -> &[crate::coordinates::CoordinateGrid] {
        self.description.coordinate_grids_spec()
    }

    /// Attach a plot component to its default destination.
    ///
    /// [`crate::coordinates::GridLines`] attach to the data area. A complete
    /// [`crate::composition::Placement`] with a point or box target floats
    /// over the actual plot area without adding a rail or training the axes.
    /// A floating `Legend::from_panel(PanelPath::root())` moves this Plot's
    /// effective legend. `Legend::shared()` moves the whole guide of its
    /// directly containing Shared Canvas. Each guide has one live destination.
    /// Local [`crate::Element`] rails, including owned or borrowed `Path2D`,
    /// `Polygon`, `MultiPolygon`, or `Geometry2D` declarations converted to
    /// the same real Element rail, fixed `ImageAsset`, local image path,
    /// `Output`, `Composite` or `DrawnElement` rails, [`crate::Text`],
    /// [`crate::layout::TextPanel`], Table, Cell and authored legend rails require a
    /// physical side: bare declarations are rejected here with a guiding error
    /// through [`Self::component_with`], while a view obtained from
    /// [`Self::get_components`] carries its original rail options or floating
    /// placement and may be reattached directly.
    ///
    /// An [`crate::coordinates::Axis`] or [`crate::coordinates::Ticks`] uses
    /// its own physical side and a zero gap. Use [`Self::component_with`]
    /// to set a gap or select a facet. Each host panel must have a single plot area.
    /// [`Axis::from_panel`](crate::coordinates::Axis::from_panel) borrows
    /// the selected ticks of another Plot in the enclosing Canvas, or this
    /// Plot's own axis for [`PanelPath::root()`](crate::layout::PanelPath::root).
    ///
    /// ```
    /// use lichtung_plot::{NumericValues, Plot, coordinates::{Axis, AxisSide, Ticks},
    ///                     layout::ComponentOptions};
    /// # fn main() -> lichtung_plot::Result<()> {
    /// let scale = Axis::top((0., 100.))?;
    /// let plot = Plot::scatter(NumericValues::new("x", [0., 1.]),
    ///                          NumericValues::new("y", [3., 4.]))
    ///     .component(&scale)?
    ///     .component_with(Ticks::major(&Axis::right((0., 10.))?),
    ///                     ComponentOptions::side(AxisSide::Right).gap(4.)?)?;
    /// let components = plot.get_components();
    /// assert_eq!(components.get(0).unwrap().get_axis(), Some(&scale));
    /// # Ok(())
    /// # }
    /// ```
    pub fn component(
        self,
        item: impl TryInto<crate::layout::PlotComponent, Error: Into<crate::Error>>,
    ) -> crate::Result<Self> {
        use super::description::PlotComponentKind;
        if self.kind() == crate::spec::PlotKind::Table {
            return Err(crate::Error::Data(
                "Table cannot host plot components".into(),
            ));
        }
        let component = item.try_into().map_err(Into::into)?;
        let context = match &component.kind {
            PlotComponentKind::GridLines { .. } => "GridLines",
            PlotComponentKind::Placement(_) => "Plot floating placement",
            _ => "Plot component rail",
        };
        let target = component
            .target
            .map(|target| PanelTarget::new(&self.description, target, context))
            .transpose()?;
        let connector = match &component.kind {
            PlotComponentKind::Placement(item) => item.get_connector(),
            _ => None,
        };
        if let Some(link) = connector {
            if target.is_some() {
                return Err(crate::Error::Data(
                    "connector targets belong on its two endpoints, not on the component".into(),
                ));
            }
            self.description.validate_connector_targets(link)?;
        } else if target.is_none() && !matches!(component.kind, PlotComponentKind::GridLines { .. })
        {
            self.description.validate_destination(None, context)?;
        }
        let missing_side = |name: &str| {
            let message = format!(
                "{name} components require an explicit side; use Plot::component_with(item, layout::ComponentOptions::side(...))"
            );
            crate::Error::Data(message.into())
        };
        let origin = component.origin;
        match component.kind {
            PlotComponentKind::GridLines { declaration, input } => {
                self.attach_grid_lines(declaration, input, target)
            }
            PlotComponentKind::Element {
                declaration,
                options: Some(options),
            } => self.attach_element_rail(*declaration, origin, options, target),
            PlotComponentKind::Element { options: None, .. } => Err(missing_side("Element")),
            PlotComponentKind::Placement(placement) => {
                self.attach_floating_component(*placement, target)
            }
            PlotComponentKind::Table {
                declaration,
                options,
            } => {
                let options = options.ok_or_else(|| missing_side("Table"))?;
                self.attach_table_rail(declaration, origin, options, target)
            }
            PlotComponentKind::Fixed {
                declaration,
                options: Some(options),
            } => self.attach_fixed_rail(*declaration, origin, options, target),
            PlotComponentKind::Fixed { options: None, .. } => Err(missing_side("Fixed")),
            PlotComponentKind::Text {
                declaration,
                options: Some(options),
            } => self.attach_text_rail(
                super::description::PlotTextDeclaration::Text(declaration),
                origin,
                options,
                target,
            ),
            PlotComponentKind::Text { options: None, .. } => Err(missing_side("Text")),
            PlotComponentKind::TextPanel {
                declaration,
                options: Some(options),
            } => self.attach_text_rail(
                super::description::PlotTextDeclaration::Panel(declaration),
                origin,
                options,
                target,
            ),
            PlotComponentKind::TextPanel { options: None, .. } => Err(missing_side("TextPanel")),
            PlotComponentKind::Guide {
                declaration,
                options: Some(options),
            } => self.attach_guide_rail(declaration, origin, options, target),
            PlotComponentKind::Guide { options: None, .. } => Err(missing_side("Legend")),
        }
    }

    /// Attach one component with explicit placement options.
    ///
    /// Local [`crate::Element`] rails, including owned or borrowed `Path2D`,
    /// `Polygon`, `MultiPolygon`, or `Geometry2D` declarations converted to
    /// the same real Element declarations, fixed `ImageAsset` or local image
    /// path, `Output`, `Composite` or `DrawnElement` rails, [`crate::Text`],
    /// [`crate::layout::TextPanel`] and independent authored
    /// [`crate::guides::Legend`], [`crate::guides::LegendGroup`],
    /// [`crate::guides::LegendEntry`] and [`crate::guides::LegendSymbol`]
    /// rails accept one of the four physical sides and an exact CSS-pixel gap.
    /// A [`crate::plots::Cell`] fills its own track. A native Table accepts all
    /// four sides, or top/bottom when its columns use
    /// `align_columns(PanelPath::root(), AxisRef::X, positions)` on this host.
    /// Explicit options override any side or gap carried by a reattached view.
    /// An independent [`crate::coordinates::Axis`] or [`crate::coordinates::Ticks`]
    /// rail must match its declared side. A borrowed axis or tick band can
    /// use either parallel edge (top/bottom or left/right). Its spine follows
    /// the final host plot area, retaining the supplier's axis reference.
    /// On a row-faceted Plot, select occupied cells with
    /// `ComponentOptions::side(side).target(target)` or supply the target alone
    /// for an axis using its own side. Targets use original, Plot-local keys.
    /// Gridlines accept just a target, with no side or gap. Without a target
    /// [`Self::component`] draws them on every occupied panel. Floating placements
    /// on a partition require a target and accept no side or gap.
    pub fn component_with(
        self,
        item: impl TryInto<crate::layout::PlotComponent, Error: Into<crate::Error>>,
        options: impl Into<crate::layout::ComponentSelection>,
    ) -> crate::Result<Self> {
        use super::description::PlotComponentKind;
        let mut component = item.try_into().map_err(Into::into)?;
        let selection = options.into();
        match &mut component.kind {
            PlotComponentKind::GridLines { .. } | PlotComponentKind::Placement(_) if selection.rail.is_none() => {}
            PlotComponentKind::GridLines { .. } => return Err(crate::Error::Data(
                "GridLines components do not accept side or gap options; use Plot::component(item)".into(),
            )),
            PlotComponentKind::Placement(_) => return Err(crate::Error::Data(
                "Plot floating placements do not accept side or gap options; pass Placement::at or Placement::boxed directly to Plot::component".into(),
            )),
            PlotComponentKind::Element { options, .. }
            | PlotComponentKind::Table { options, .. }
            | PlotComponentKind::Fixed { options, .. }
            | PlotComponentKind::Text { options, .. }
            | PlotComponentKind::TextPanel { options, .. }
            | PlotComponentKind::Guide { options, .. } => {
                if let Some(rail) = selection.rail {
                    *options = Some(rail);
                }
            }
        }
        component.target = selection.target.or(component.target);
        self.component(component)
    }

    fn attach_grid_lines(
        mut self,
        declaration: crate::coordinates::GridLines,
        input: Option<crate::coordinates::GridInput>,
        target: Option<PanelTarget>,
    ) -> crate::Result<Self> {
        if let Some(reference) = declaration.get_axis().borrowed_ref() {
            if let [crate::layout::PanelStep::Facet(_)] = reference.path.steps() {
                self.description.check_panel(reference.path.steps())?;
            }
        }
        let payload = self.description.payload_mut();
        let grid_lines = payload
            .grid_lines
            .get_or_insert_with(|| Box::new(super::description::PlotGridLines::default()));
        if grid_lines.declarations.len() == grid_lines.declarations.capacity() {
            let additional = grid_lines.declarations.capacity().max(4);
            crate::data::source::reserve_source(&mut grid_lines.declarations, additional)?;
        }
        let index = grid_lines.declarations.len();
        if let Some(input) = input {
            if grid_lines.inputs.len() == grid_lines.inputs.capacity() {
                let additional = grid_lines.inputs.capacity().max(4);
                crate::data::source::reserve_source(&mut grid_lines.inputs, additional)?;
            }
            grid_lines.inputs.push((index, input));
        }
        if payload.component_order.len() == payload.component_order.capacity() {
            let additional = payload.component_order.capacity().max(4);
            crate::data::source::reserve_source(&mut payload.component_order, additional)?;
        }
        crate::layout::fit::reserve_growth(&mut grid_lines.targets, 1, "GridLines targets")?;
        grid_lines.targets.push(target);
        grid_lines.declarations.push(declaration);
        payload
            .component_order
            .push(super::description::ComponentOrder::GridLines(index));
        Ok(self)
    }

    /// Attach an ordered connector to this Plot's layout. Both target paths
    /// start at this Plot, including when it is mounted inside another Plot.
    pub fn add_connector(self, link: crate::Element) -> crate::Result<Self> {
        self.component(crate::composition::Placement::connector(link)?)
    }

    fn attach_floating_component(
        mut self,
        placement: crate::composition::Placement,
        target: Option<PanelTarget>,
    ) -> crate::Result<Self> {
        self.description.validate_floating_host()?;
        let placement = placement.install_component()?;
        let payload = self.description.payload_mut();
        reserve_components(
            &mut payload.floating_components,
            &mut payload.component_order,
        )?;
        if let Some(root) = placement.component_birth() {
            payload.index_component(root)?;
        }
        let index = payload.floating_components.len();
        payload
            .floating_components
            .push(super::description::PlotFloat { target, placement });
        payload
            .component_order
            .push(super::description::ComponentOrder::Placement(index));
        Ok(self)
    }

    fn attach_element_rail(
        mut self,
        declaration: crate::Element,
        origin: Option<crate::data::DataSourceInfo>,
        options: crate::layout::ComponentOptions,
        target: Option<PanelTarget>,
    ) -> crate::Result<Self> {
        let source = crate::data::source::source_arc(
            crate::canvas::element_panel::ElementPanelSource::from_component(declaration),
        )?;
        let payload = self.description.payload_mut();
        reserve_components(
            &mut payload.element_components,
            &mut payload.component_order,
        )?;
        payload.index_component(&source.root().id)?;
        let index = payload.element_components.len();
        payload
            .element_components
            .push(super::description::PlotElementComponent {
                origin,
                source,
                target,
                side: options.get_side(),
                gap: options.get_gap(),
            });
        payload
            .component_order
            .push(super::description::ComponentOrder::Element(index));
        Ok(self)
    }

    fn attach_fixed_rail(
        mut self,
        declaration: crate::composition::PlotFixedSource,
        origin: Option<crate::data::DataSourceInfo>,
        options: crate::layout::ComponentOptions,
        target: Option<PanelTarget>,
    ) -> crate::Result<Self> {
        let payload = self.description.payload_mut();
        reserve_components(&mut payload.fixed_components, &mut payload.component_order)?;
        let index = payload.fixed_components.len();
        payload
            .fixed_components
            .push(super::description::PlotFixedComponent {
                origin,
                source: declaration,
                target,
                side: options.get_side(),
                gap: options.get_gap(),
            });
        payload
            .component_order
            .push(super::description::ComponentOrder::Fixed(index));
        Ok(self)
    }

    fn attach_table_rail(
        mut self,
        source: std::sync::Arc<Plot<crate::kind::Table>>,
        origin: Option<crate::data::DataSourceInfo>,
        options: crate::layout::ComponentOptions,
        target: Option<PanelTarget>,
    ) -> crate::Result<Self> {
        let side = options.get_side();
        if let Some((path, _, _)) = source.get_column_alignment() {
            if !path.is_root() || !side.is_horizontal() {
                return Err(crate::Error::Data(
                    "aligned Table rails require PanelPath::root() and the top or bottom side of the host Plot".into(),
                ));
            }
        }
        let payload = self.description.payload_mut();
        reserve_components(&mut payload.table_components, &mut payload.component_order)?;
        let index = payload.table_components.len();
        payload
            .table_components
            .push(super::description::PlotTableComponent {
                origin,
                source,
                target,
                side,
                gap: options.get_gap(),
            });
        payload
            .component_order
            .push(super::description::ComponentOrder::Table(index));
        Ok(self)
    }

    fn attach_text_rail(
        mut self,
        declaration: super::description::PlotTextDeclaration,
        origin: Option<crate::data::DataSourceInfo>,
        options: crate::layout::ComponentOptions,
        target: Option<PanelTarget>,
    ) -> crate::Result<Self> {
        let source =
            crate::data::source::source_arc(super::description::PlotTextSource::new(declaration))?;
        let payload = self.description.payload_mut();
        reserve_components(&mut payload.text_components, &mut payload.component_order)?;
        let index = payload.text_components.len();
        payload
            .text_components
            .push(super::description::PlotTextComponent {
                origin,
                source,
                target,
                side: options.get_side(),
                gap: options.get_gap(),
            });
        payload
            .component_order
            .push(super::description::ComponentOrder::Text(index));
        Ok(self)
    }
    fn attach_guide_rail(
        mut self,
        mut declaration: super::description::PlotGuideDeclaration,
        origin: Option<crate::data::DataSourceInfo>,
        options: crate::layout::ComponentOptions,
        target: Option<PanelTarget>,
    ) -> crate::Result<Self> {
        if let Some(axis) = declaration.axis_source_mut() {
            if let Some(reference) = axis.borrowed_ref() {
                if let [crate::layout::PanelStep::Facet(_)] = reference.path.steps() {
                    self.description.check_panel(reference.path.steps())?;
                }
            }
            let side = options.get_side();
            if axis.side != side
                && axis.is_borrowed()
                && axis.side.is_horizontal() == side.is_horizontal()
            {
                // Change only the receiving edge, never the supplier's AxisRef.
                std::sync::Arc::make_mut(axis).side = side;
            }
            if axis.side != side {
                return Err(crate::Error::Data(
                    format!(
                        "Plot component side {:?} conflicts with declared axis side {:?}",
                        options.get_side(),
                        axis.side
                    )
                    .into(),
                ));
            }
            if matches!(
                self.description.kind(),
                crate::spec::PlotKind::Matrix | crate::spec::PlotKind::Marginal
            ) {
                return Err(crate::Error::Data(
                    "Plot axis and tick rails require one plot area; Matrix and Marginal have multiple regions".into(),
                ));
            }
        }
        let source = crate::data::source::source_arc(declaration)?;
        let payload = self.description.payload_mut();
        reserve_components(&mut payload.guide_components, &mut payload.component_order)?;
        let index = payload.guide_components.len();
        payload
            .guide_components
            .push(super::description::PlotGuideComponent {
                origin,
                source,
                target,
                side: options.get_side(),
                gap: options.get_gap(),
            });
        payload
            .component_order
            .push(super::description::ComponentOrder::Guide(index));
        Ok(self)
    }

    /// Borrow attached [`crate::coordinates::GridLines`] components in declaration order.
    #[must_use]
    pub fn get_grid_lines(&self) -> &[crate::coordinates::GridLines] {
        self.description.grid_lines_spec()
    }

    /// Nonempty component lists by actual mounted occurrence.
    #[doc(hidden)]
    pub fn component_scopes(
        &self,
    ) -> crate::Result<Vec<(crate::layout::PanelPath, crate::layout::PlotComponents<'_>)>> {
        self.description.component_scopes()
    }

    /// Borrow all Plot component declarations in attachment order.
    ///
    /// Returns an O(1) borrowed [`crate::layout::PlotComponents`] view with
    /// `len`, `is_empty`, `get`, `iter` and `IntoIterator`; accessing one
    /// entry never allocates or copies declarations. Use `get(i)` rather than
    /// indexing because each returned [`crate::layout::PlotComponentRef`] is a
    /// temporary lightweight view.
    #[must_use]
    pub fn get_components(&self) -> crate::layout::PlotComponents<'_> {
        self.description.component_views()
    }

    /// Attach a floating curved axis along a constant `u` or `v` isoline.
    pub fn floating_axis(mut self, axis: crate::coordinates::FloatingAxis) -> crate::Result<Self> {
        self.require_coordinate_plane()?;
        if axis.options.edits_units() {
            return Err(crate::Error::Data(
                "a floating axis has no independent measurement unit".into(),
            ));
        }
        if let Some(name) = &axis.name {
            if self
                .description
                .floating_axes_spec()
                .iter()
                .any(|f| f.name.as_deref() == Some(name.as_str()))
            {
                return Err(crate::Error::Data(
                    format!("duplicate floating axis name {name:?}").into(),
                ));
            }
        }
        if let Some(grid) = &axis.grid {
            if !self
                .description
                .coordinate_grids_spec()
                .iter()
                .any(|g| g.name.as_deref() == Some(grid.as_str()))
            {
                return Err(crate::Error::Data(
                    format!("floating axis references unknown grid {grid:?}").into(),
                ));
            }
        }
        self.description.payload_mut().floating_axes.push(axis);
        Ok(self)
    }

    /// Borrow declared floating axes.
    #[must_use]
    pub fn get_floating_axes(&self) -> &[crate::coordinates::FloatingAxis] {
        self.description.floating_axes_spec()
    }

    /// Set or clear the major tick formatter for a named floating axis.
    pub fn floating_tick_format(
        self,
        name: impl Into<String>,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        let target = NumericTarget::floating_tick(name);
        self.description.validate_numeric_target(&target)?;
        Ok(self.with_numeric_format(target, format.into()))
    }

    /// Set or clear the minor tick formatter for a named floating axis.
    pub fn floating_minor_tick_format(
        self,
        name: impl Into<String>,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        let target = NumericTarget::floating_minor_tick(name);
        self.description.validate_numeric_target(&target)?;
        Ok(self.with_numeric_format(target, format.into()))
    }

    /// Declare an intra-plot scale sharing group across layers or channels.
    ///
    /// Atomic: rejects nonexistent panels, layers, inactive/fixed channels, invalid
    /// component indices, duplicate resolved members, incompatible `Full` output specs,
    /// conflicting units, or conflicting explicit domains without mutating `self`.
    pub fn scale_group_with(
        mut self,
        share: crate::scales::ScaleShare,
        members: impl IntoIterator<Item = crate::scales::ScaleRef>,
    ) -> crate::Result<Self> {
        let list: Vec<_> = members.into_iter().collect();
        let mut staged = self.description.payload.scale_groups.clone();
        staged.push(crate::scales::ScaleGroup {
            share,
            members: list,
        });
        self.description.payload_mut().scale_groups = staged;
        crate::scales::resolve::refresh_plot_scale_groups(&mut self.description)?;
        Ok(self)
    }

    /// Remove all declared intra-plot scale sharing groups and reset shared domains.
    #[must_use]
    pub fn clear_scale_groups(mut self) -> Self {
        let payload = self.description.payload_mut();
        payload.scale_groups.clear();
        payload.shared_channel_domains.clear();
        self
    }

    /// Remove one declared intra-plot scale sharing group by declaration index and retrain remaining groups.
    pub fn clear_scale_group(mut self, index: usize) -> crate::Result<Self> {
        if index >= self.description.payload.scale_groups.len() {
            return Err(crate::Error::Data(
                format!(
                    "scale_group index {index} out of bounds (plot has {} scale groups)",
                    self.description.payload.scale_groups.len()
                )
                .into(),
            ));
        }
        let mut staged = self.description.clone();
        staged.payload_mut().scale_groups.remove(index);
        crate::scales::resolve::refresh_plot_scale_groups(&mut staged)?;
        self.description = staged;
        Ok(self)
    }

    /// Borrow declared scale sharing groups on this plot.
    #[must_use]
    pub fn scale_groups(&self) -> &[crate::scales::ScaleGroup] {
        self.description.scale_groups_spec()
    }

    /// Query the trained or authored numeric domain for an addressed scale, or `None` if
    /// the target panel, layer slot, component, or active numeric scale does not exist.
    #[must_use]
    pub fn get_scale(&self, reference: &crate::scales::ScaleRef) -> Option<(f64, f64)> {
        let copy = self.description.measured_scale_copy().ok()?;
        copy.as_deref()
            .unwrap_or(&self.description)
            .effective_scale_domain(reference)
    }

    /// Evaluate inverse coordinate projection directly against this plot's configured [`crate::coordinates::Coordinates`].
    pub fn unproject_coordinates(
        &self,
        plane_xy: [f64; 2],
    ) -> crate::Result<crate::coordinates::Inverse2D> {
        self.require_coordinate_plane()?;
        let coords = self.description.coordinates_spec();
        let x_scale = &self.description.x_axis_spec().scale;
        let y_scale = &self.description.y_axis_spec().scale;
        let x_breaks = &self.description.x_axis_spec().breaks;
        let y_breaks = &self.description.y_axis_spec().breaks;
        let raw = coords.inverse(plane_xy)?;
        let map_cand = |[su, sv]: [f64; 2]| -> Option<[f64; 2]> {
            let u = x_scale.inverse(su).ok()?;
            let v = y_scale.inverse(sv).ok()?;
            if x_breaks.iter().any(|b| b.contains_open(u))
                || y_breaks.iter().any(|b| b.contains_open(v))
            {
                return None;
            }
            Some([u, v])
        };
        Ok(match raw {
            crate::coordinates::Inverse2D::Unique(p) => map_cand(p).map_or(
                crate::coordinates::Inverse2D::None,
                crate::coordinates::Inverse2D::Unique,
            ),
            crate::coordinates::Inverse2D::Multiple(pts) => {
                crate::coordinates::Inverse2D::many(pts.into_iter().filter_map(map_cand).collect())
            }
            other => other,
        })
    }
}

impl super::PlotDescription {
    pub(super) fn bind_point_labels(
        &mut self,
        values: impl crate::data::IntoLabelValues,
        options: crate::elements::PointLabels,
    ) -> crate::Result<()> {
        let labels = crate::elements::point_labels::BoundLabels::bind(
            values,
            options,
            self.row_count(),
            self.source_row_map(),
        )?;
        self.payload_mut().point_labels = Some(crate::data::source::source_arc(labels)?);
        self.renew_role(DataRole::Labels);
        Ok(())
    }
}

impl<K: crate::kind::Positioned> Plot<K> {
    /// Adjust displayed marks without changing the observations. Pass
    /// `None` to restore the default placement.
    #[must_use]
    pub fn position(mut self, position: impl Into<crate::plots::Positions>) -> Self {
        self.description.payload_mut().position = position.into();
        self
    }

    /// Borrow the declared steps, or `None` for default placement.
    #[must_use]
    pub fn get_position(&self) -> Option<&crate::plots::Positions> {
        let declaration = &self.description.payload.position;
        (!declaration.steps().is_empty()).then_some(declaration)
    }
}

impl Plot<crate::kind::Scatter> {
    /// Construct a scatter plot by unpacking arbitrary domain point objects into owned numeric columns.
    pub fn scatter_points<T, F>(
        points: impl IntoIterator<Item = T>,
        mut unpack: F,
    ) -> crate::Result<Self>
    where
        F: FnMut(T) -> crate::Result<(f64, f64)>,
    {
        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for item in points {
            let (x, y) = unpack(item)?;
            xs.push(x);
            ys.push(y);
        }
        Ok(crate::Plot::scatter(
            crate::NumericValues::new("x", xs),
            crate::NumericValues::new("y", ys),
        ))
    }
}

impl<K: crate::kind::ObservationPoints> Plot<K> {
    /// Bind labels to the original observations, before filtering or faceting.
    /// Missing labels leave the corresponding points intact.
    pub fn labels_at(
        mut self,
        values: impl crate::data::IntoLabelValues,
        options: crate::elements::PointLabels,
    ) -> crate::Result<Self> {
        self.description.bind_point_labels(values, options)?;
        Ok(self)
    }

    /// Encode point marker sizes using numeric observation values and a [`crate::scales::SizeScale`].
    #[must_use]
    pub fn point_size(
        mut self,
        values: crate::NumericValues,
        scale: crate::scales::SizeScale,
    ) -> Self {
        self.description
            .set_point_size(Some(super::description::PointSizeDeclaration::Mapped(
                values, scale,
            )));
        self
    }

    /// Set a fixed point marker radius in CSS pixels (`radius >= 0`, finite).
    ///
    /// Replaces any previously bound mapped `point_size` channel, retiring its
    /// source binding, physical scale reference, and explicit legend samples.
    /// Zero hides point ink without fabricating a size scale or legend.
    pub fn point_radius(mut self, radius: f64) -> crate::Result<Self> {
        if !radius.is_finite() || radius < 0.0 {
            return Err(crate::Error::Data(
                format!("point_radius must be finite and non-negative; got {radius}").into(),
            ));
        }
        let radius = if radius == 0.0 { 0.0 } else { radius };
        self.description
            .set_point_size(Some(super::description::PointSizeDeclaration::Fixed(
                radius,
            )));
        Ok(self)
    }

    /// Toggle whether the proportional point-size legend guide is rendered.
    #[must_use]
    pub fn show_point_size_legend(mut self, visible: bool) -> Self {
        self.description.payload_mut().point_size_legend = visible;
        self
    }

    /// Select explicit representative values (and an optional title) for the
    /// mapped point-size legend guide.
    ///
    /// Accepts arrays, slices, `&Vec<f64>`, any `IntoIterator` yielding
    /// `Borrow<f64>`, or a [`crate::NumericValues`] column (converting any
    /// attached physical unit into the active `point_size` reference). Passing
    /// `None` for `title` preserves any previously configured `point_size_label`.
    /// Requires a mapped `point_size` scale.
    pub fn point_size_legend(
        mut self,
        values: impl crate::scales::PointSizeLegendInput,
        title: impl crate::text::OptionalText,
    ) -> crate::Result<Self> {
        if self.description.point_size_spec().is_none() {
            return Err(crate::Error::Data(
                "point_size_legend requires a mapped point_size scale; bind point_size with values and a SizeScale first".into(),
            ));
        }
        let (mut samples, input_unit) = values.collect_size_legend_values()?;
        if samples.is_empty() {
            return Err(crate::Error::Data(
                "point_size_legend requires at least one finite value".into(),
            ));
        }
        let title = title.into_optional_text();
        if let Some(ref text) = title {
            text.validate_content("point-size guide title")?;
        }
        let active = self.description.point_size_scale_reference();
        let (unit, relation) = match (input_unit.as_ref(), active) {
            (Some(from_unit), Some((active_unit, active_relation))) => {
                if !from_unit.same_representation(&active_unit) {
                    let converter = from_unit
                        .converter_in(&active_unit, active_relation)
                        .map_err(|e| e.with_prefix("point_size_legend"))?;
                    for value in &mut samples {
                        crate::operation::check()?;
                        let next = converter.convert(*value)?;
                        if !next.is_finite() {
                            return Err(crate::Error::Data(
                                format!(
                                    "point_size_legend value {value} converted to non-finite {next}"
                                )
                                .into(),
                            ));
                        }
                        *value = if next == 0.0 { 0.0 } else { next };
                    }
                }
                (Some(active_unit), active_relation)
            }
            (Some(from_unit), None) => {
                return Err(crate::Error::Data(
                    format!(
                        "point_size_legend values have unit {:?}, but the bound point_size scale has no physical unit",
                        from_unit.expression()
                    )
                    .into(),
                ));
            }
            (None, Some((active_unit, active_relation))) => (Some(active_unit), active_relation),
            (None, None) => (None, None),
        };
        let payload = self.description.payload_mut();
        payload.point_size_legend_values = Some(super::description::PointSizeLegendValues {
            values: samples,
            unit,
            relation,
        });
        if let Some(text) = title {
            payload
                .point_size_label
                .replace_from(text)
                .expect("validated public Text always has a source");
        }
        Ok(self)
    }

    /// Clear explicit representative values for the point-size legend guide,
    /// returning to automatic value selection while preserving visibility and title.
    #[must_use]
    pub fn clear_point_size_legend_values(mut self) -> Self {
        self.description.payload_mut().point_size_legend_values = None;
        self
    }

    /// Set the title of the point-size legend guide.
    #[must_use]
    pub fn point_size_label(mut self, label: impl Into<crate::Text>) -> Self {
        self.description
            .payload_mut()
            .point_size_label
            .replace_from(label.into())
            .expect("public Text always has a source");
        self
    }

    /// Set or clear the numeric formatter for point-size guide representative values.
    #[must_use]
    pub fn point_size_label_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::POINT_SIZE_LABEL, format.into())
    }

    /// Encode observation point colors (`Fixed`, per-row `Literal`, `Numeric`, or `Categorical`).
    ///
    /// Accepts [`crate::scales::ColorChannel`], [`crate::Color`] (fixed paint),
    /// `Vec<Color>` (per-row literal paints), [`NumericValues`] (continuous numeric mapping),
    /// or [`CategoryValues`] (categorical mapping).
    #[must_use]
    pub fn point_color(mut self, channel: impl Into<crate::scales::ColorChannel>) -> Self {
        self.description.set_point_color(Some(channel.into()));
        self
    }
}

impl Plot<crate::kind::Strip> {
    /// Select strip orientation (`Vertical` by default, `Horizontal` swaps displayed axes).
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        if let PlotInput::Strip {
            orientation: current,
            ..
        } = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = orientation;
        }
        self
    }

    /// Read the authored strip orientation without preparing the plot.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.strip_orientation_spec()
    }
}

impl Plot<crate::kind::Line> {
    /// Encode line stroke width from numeric observation values and a [`crate::scales::WidthScale`].
    #[must_use]
    pub fn line_width(
        mut self,
        values: crate::NumericValues,
        scale: crate::scales::WidthScale,
    ) -> Self {
        self.description
            .set_line_width(Some(super::description::LineWidthDeclaration::Mapped(
                values, scale,
            )));
        self
    }

    /// Toggle whether the line-width legend guide is displayed.
    #[must_use]
    pub fn line_width_legend(mut self, visible: bool) -> Self {
        self.description.payload_mut().line_width_legend = visible;
        self
    }

    /// Set the title of the line-width legend guide.
    #[must_use]
    pub fn line_width_label(mut self, label: impl Into<crate::Text>) -> Self {
        self.description
            .payload_mut()
            .line_width_label
            .replace_from(label.into())
            .expect("public Text always has a source");
        self
    }

    /// Set or clear the numeric formatter for line-width guide representative values.
    #[must_use]
    pub fn line_width_label_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::LINE_WIDTH_LABEL, format.into())
    }
}

macro_rules! sample_weights {
    ($kind:ident) => {
        impl Plot<crate::kind::$kind> {
            /// Bind relative case weights or exact observation multiplicities.
            pub fn weights(
                mut self,
                values: impl Into<crate::stats::FitWeights>,
                kind: crate::stats::WeightKind,
            ) -> crate::Result<Self> {
                let rows = self.description.configured_source_rows()?.cloned();
                self.sample_input_mut()
                    .set_weights(Some((values.into(), kind)), rows.as_ref())?;
                self.description.renew_role(DataRole::Weights);
                Ok(self)
            }
            /// Return to unweighted sample reductions.
            pub fn clear_weights(mut self) -> crate::Result<Self> {
                self.sample_input_mut().set_weights(None, None)?;
                self.description.renew_role(DataRole::Weights);
                Ok(self)
            }
            /// Borrow the original weights without computing an estimate.
            #[must_use]
            pub fn get_weights(&self) -> Option<&crate::stats::FitWeights> {
                self.description.bar_input()?.declared_weights()
            }
            /// Interpretation of the sample weights, if present.
            #[must_use]
            pub fn get_weight_kind(&self) -> Option<crate::stats::WeightKind> {
                self.get_weights()
                    .map(crate::stats::FitWeights::sample_kind)
            }
            fn sample_input_mut(&mut self) -> &mut crate::plots::BarInput {
                let payload = self.description.payload_mut();
                let PlotInput::$kind { input, .. } = std::sync::Arc::make_mut(&mut payload.input)
                else {
                    unreachable!("ordinary bar input")
                };
                input
            }
        }
    };
}
sample_weights!(Bar);
sample_weights!(HorizontalBar);

fn bar_sample_policies(
    description: &mut super::PlotDescription,
) -> crate::Result<(&mut crate::stats::Summary, &mut crate::stats::ErrorBar)> {
    let payload = description.payload_mut();
    let input = std::sync::Arc::make_mut(&mut payload.input);
    match input {
        PlotInput::Bar { input, .. } | PlotInput::HorizontalBar { input, .. } => {
            match &mut input.source {
                crate::spec::BarSource::Samples { statistic, error_bar, .. } => Ok((statistic, error_bar)),
                crate::spec::BarSource::Estimates { .. }
                | crate::spec::BarSource::Intervals { .. }
                | crate::spec::BarSource::Heights { .. }
                | crate::spec::BarSource::Spans { .. }
                | crate::spec::BarSource::Counts { .. } => Err(crate::Error::Data(
                    "bar statistic and error_bar are sample-only; supplied values retain their supplied endpoints".into(),
                )),
            }
        }
        _ => unreachable!("bar sample policies are only available on ordinary bars"),
    }
}

fn set_bar_statistic(
    description: &mut super::PlotDescription,
    statistic: crate::stats::Summary,
) -> crate::Result<()> {
    use crate::stats::Summary;
    statistic.validate()?;
    let (current, _) = bar_sample_policies(description)?;
    let changes_quantity =
        matches!(current, Summary::Function(_)) != matches!(statistic, Summary::Function(_));
    *current = statistic;
    if changes_quantity {
        let logical = usize::from(matches!(description.input_ref(), PlotInput::Bar { .. }));
        let side = description.payload.axis_order.pair([0, 1])[logical];
        description.validate_measurement_declaration(side)?;
    }
    Ok(())
}

macro_rules! bar_extent_methods {
    ($kind:ident) => {
        impl Plot<crate::kind::$kind> {
            /// Set the full entity width in slots, original data units, exact duration or CSS pixels.
            #[must_use]
            pub fn bar_width(mut self, width: impl Into<Option<crate::plots::MarkWidth>>) -> Self {
                self.description.payload_mut().bar_width = width.into();
                self
            }

            /// Read the authored bar width declaration without preparing the plot.
            #[must_use]
            pub fn get_bar_width(&self) -> Option<&crate::plots::MarkWidth> {
                self.description.bar_width_spec()
            }

            /// Restore the family/theme width rule.
            #[must_use]
            pub fn clear_bar_width(mut self) -> Self {
                self.description.payload_mut().bar_width = None;
                self
            }

            /// Set a constant or bound signed baseline on the value axis.
            #[must_use]
            pub fn baseline(mut self, baseline: impl Into<Option<crate::plots::Baseline>>) -> Self {
                self.description.payload_mut().bar_baseline = baseline.into();
                self
            }

            /// Read the authored baseline declaration without preparing the plot.
            #[must_use]
            pub fn get_baseline(&self) -> Option<&crate::plots::Baseline> {
                self.description.bar_baseline_spec()
            }

            /// Restore the family default zero baseline where applicable.
            #[must_use]
            pub fn clear_baseline(mut self) -> Self {
                self.description.payload_mut().bar_baseline = None;
                self
            }

            /// Align the full body around its category/series anchor.
            #[must_use]
            pub fn bar_align(mut self, align: crate::plots::BarAlign) -> Self {
                self.description.payload_mut().bar_align = align;
                self
            }

            /// Read the authored body alignment.
            #[must_use]
            pub fn get_bar_align(&self) -> crate::plots::BarAlign {
                self.description.bar_align_spec()
            }

            /// Read the authored spacing policy.
            #[must_use]
            pub fn get_spacing(&self) -> &crate::plots::BarSpacing {
                self.description.bar_spacing_ref()
            }

            /// Attach value or authored text labels to prepared bar entities.
            #[must_use]
            pub fn bar_labels(
                mut self,
                labels: impl Into<Option<crate::plots::BarLabels>>,
            ) -> Self {
                self.description.payload_mut().bar_labels = labels.into();
                self
            }

            /// Read the authored bar-label configuration without preparing the plot.
            #[must_use]
            pub fn get_bar_labels(&self) -> Option<&crate::plots::BarLabels> {
                self.description.bar_labels_spec()
            }

            /// Remove attached bar labels, restoring the default unlabeled bar plot.
            #[must_use]
            pub fn clear_bar_labels(mut self) -> Self {
                self.description.payload_mut().bar_labels = None;
                self
            }

            /// Set or clear the numeric format applied to numeric bar labels.
            #[must_use]
            pub fn bar_label_format(self, format: impl Into<Option<crate::NumericFormat>>) -> Self {
                self.with_numeric_format(crate::formatting::NumericTarget::BAR_LABEL, format.into())
            }
        }
    };
}
bar_extent_methods!(Bar);
bar_extent_methods!(HorizontalBar);
bar_extent_methods!(StackedBar);
bar_extent_methods!(StackedHorizontalBar);

impl Plot<crate::kind::Bar> {
    /// Supply absolute lower and upper bounds enclosing each matrix bar's end.
    /// Both arrays must match the original `[category, series]` shape.
    pub fn matrix_bounds(
        self,
        lower: crate::data::NdArray<f64, 2>,
        upper: crate::data::NdArray<f64, 2>,
    ) -> crate::Result<Self> {
        self.matrix_errors([lower, upper], false)
    }

    /// Supply nonnegative minus and plus distances from each matrix bar's end.
    /// Both arrays must match the original `[category, series]` shape.
    pub fn matrix_offsets(
        self,
        minus: crate::data::NdArray<f64, 2>,
        plus: crate::data::NdArray<f64, 2>,
    ) -> crate::Result<Self> {
        self.matrix_errors([minus, plus], true)
    }

    fn matrix_errors(
        self,
        arrays: [crate::data::NdArray<f64, 2>; 2],
        offsets: bool,
    ) -> crate::Result<Self> {
        let [first, second] = arrays.map(|array| {
            if array.get_source().selected_shape() != array.shape() {
                return Err(crate::Error::Data(
                    "bar error matrix source shape differs from [categories, series]".into(),
                ));
            }
            NumericValues::nullable("error", array.iter().map(Option::<&f64>::copied))
                .with_source(array.get_source().clone())
        });
        self.captured_matrix_errors([first?, second?], offsets)
    }

    /// Retain measured rectangular error selections from a host adapter.
    #[doc(hidden)]
    pub fn captured_matrix_errors(
        mut self,
        columns: [NumericValues; 2],
        offsets: bool,
    ) -> crate::Result<Self> {
        let PlotInput::Bar { input, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        else {
            unreachable!("vertical bar")
        };
        input.set_matrix_errors(columns, offsets)?;
        for role in [DataRole::Lower, DataRole::Upper, DataRole::ErrorArms] {
            self.description.renew_role(role);
        }
        Ok(self)
    }

    /// Set spacing between series inside each category.
    #[must_use]
    pub fn spacing(mut self, spacing: BarSpacing) -> Self {
        self.description.payload_mut().bar_spacing = spacing;
        self
    }

    /// Select the summary statistic for raw-sample cells.
    ///
    /// Supplied estimates and intervals reject sample-only statistics.
    pub fn statistic(mut self, statistic: crate::stats::Summary) -> crate::Result<Self> {
        set_bar_statistic(&mut self.description, statistic)?;
        Ok(self)
    }

    /// Borrow the configured sample statistic without preparing the plot.
    #[must_use]
    pub fn get_statistic(&self) -> Option<&crate::stats::Summary> {
        self.description.bar_input()?.statistic()
    }

    /// Replace the error policy for raw-sample cells, keeping the estimator.
    pub fn error_bar(mut self, policy: impl Into<crate::stats::ErrorBar>) -> crate::Result<Self> {
        let (_, current) = bar_sample_policies(&mut self.description)?;
        *current = policy.into();
        Ok(self)
    }

    /// Borrow the selected error policy, or `None` for supplied estimates.
    #[must_use]
    pub fn get_error_bar(&self) -> Option<&crate::stats::ErrorBar> {
        self.description.bar_input()?.error_bar()
    }

    /// Append a strict point layer positioned at prepared bar centers.
    #[must_use]
    pub fn point_layer(mut self, mut layer: BarPointLayer) -> Self {
        layer.identity = crate::data::InstanceId::new();
        self.description.push_bar_point_layer(layer);
        self
    }
}

impl Plot<crate::kind::HorizontalBar> {
    /// Set spacing between series inside each category.
    #[must_use]
    pub fn spacing(mut self, spacing: BarSpacing) -> Self {
        self.description.payload_mut().bar_spacing = spacing;
        self
    }

    /// Select the summary statistic for raw-sample cells.
    ///
    /// Supplied estimates and intervals reject sample-only statistics.
    pub fn statistic(mut self, statistic: crate::stats::Summary) -> crate::Result<Self> {
        set_bar_statistic(&mut self.description, statistic)?;
        Ok(self)
    }

    /// Borrow the configured sample statistic without preparing the plot.
    #[must_use]
    pub fn get_statistic(&self) -> Option<&crate::stats::Summary> {
        self.description.bar_input()?.statistic()
    }

    /// Replace the error policy for raw-sample cells, keeping the estimator.
    pub fn error_bar(mut self, policy: impl Into<crate::stats::ErrorBar>) -> crate::Result<Self> {
        let (_, current) = bar_sample_policies(&mut self.description)?;
        *current = policy.into();
        Ok(self)
    }

    /// Borrow the selected error policy, or `None` for supplied estimates.
    #[must_use]
    pub fn get_error_bar(&self) -> Option<&crate::stats::ErrorBar> {
        self.description.bar_input()?.error_bar()
    }

    /// Append a strict point layer positioned at prepared bar centers.
    #[must_use]
    pub fn point_layer(mut self, mut layer: BarPointLayer) -> Self {
        layer.identity = crate::data::InstanceId::new();
        self.description.push_bar_point_layer(layer);
        self
    }
}

impl Plot<crate::kind::Raincloud> {
    /// Borrow the original supplied raincloud geometry, if present.
    pub fn get_geometry(&self) -> Option<&crate::plots::RaincloudGeometry> {
        self.description.raincloud_geometry_input()
    }
}

impl Plot<crate::kind::Histogram> {
    /// Set each sample set's mass vector, matching original keys regardless of order.
    pub fn sample_weights<K: Into<crate::data::RawKey>>(
        mut self,
        weights: impl IntoIterator<Item = (K, crate::NumericValues)>,
    ) -> crate::Result<Self> {
        let PlotInput::Histogram { input } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        else {
            unreachable!("histogram")
        };
        input.bind_sample_weights(weights)?;
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }
}

impl<K: crate::kind::DistributionSamples> Plot<K> {
    /// Choose the population whose mass normalizes probability statistics.
    #[must_use]
    pub fn normalization(mut self, policy: crate::stats::DistributionNormalization) -> Self {
        let payload = self.description.payload_mut();
        payload.distribution_normalization = policy;
        payload.density_sample_options |= super::description::SampleDensityOptions::NORMALIZATION;
        self
    }

    /// Read the denominator policy before fitting.
    #[must_use]
    pub fn get_normalization(&self) -> &crate::stats::DistributionNormalization {
        &self.description.payload.distribution_normalization
    }

    /// Assign nonnegative mass to each original observation. Histogram mass
    /// may carry an additive unit. Standalone density weights are relative.
    pub fn weights(mut self, column: crate::NumericValues) -> crate::Result<Self> {
        let rows = self.description.configured_source_rows()?.cloned();
        match std::sync::Arc::make_mut(&mut self.description.payload_mut().input) {
            PlotInput::Histogram { input } => input.bind_weights(column, rows.as_ref())?,
            PlotInput::Density {
                values, weights, ..
            } => {
                crate::stats::FitWeights::Numeric(column.clone()).validate(
                    crate::stats::WeightKind::Case,
                    values.len(),
                    rows.as_ref(),
                )?;
                *weights = Some(column);
            }
            PlotInput::DensityCurve { .. } => {
                return Err(crate::Error::Data(
                    "density_curve: supplied density curves do not accept sample weights".into(),
                ));
            }
            PlotInput::Ecdf {
                values, weights, ..
            } => {
                if column
                    .get_unit()
                    .is_some_and(|u| u.is_log_position() || u.may_be_temperature_point())
                {
                    return Err(crate::Error::Data(
                        "ecdf: weights must have additive units".into(),
                    ));
                }
                crate::stats::FitWeights::Numeric(column.clone()).validate_rows(
                    crate::stats::WeightKind::Case,
                    values.len(),
                    rows.as_ref(),
                )?;
                *weights = Some(column);
            }
            _ => unreachable!("sample distribution"),
        }
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }

    /// Restore equal mass for all observations.
    #[must_use]
    pub fn clear_weights(mut self) -> Self {
        match std::sync::Arc::make_mut(&mut self.description.payload_mut().input) {
            PlotInput::Histogram { input } => input.clear_weights(),
            PlotInput::Density { weights, .. } | PlotInput::Ecdf { weights, .. } => {
                *weights = None;
            }
            PlotInput::DensityCurve { .. } => {}
            _ => unreachable!("sample distribution"),
        }
        self.description.renew_role(DataRole::Weights);
        self
    }

    /// Borrow the original mass column, including zero weights.
    #[must_use]
    pub fn get_weights(&self) -> Option<&crate::NumericValues> {
        self.description.payload.input.distribution_weights()
    }
}

impl Plot<crate::kind::Ecdf> {
    /// Select the strict reverse tail (`X > x`) when enabled, or `X <= x` otherwise.
    #[must_use]
    pub fn complementary(mut self, enabled: bool) -> Self {
        self.description.payload_mut().ecdf_complementary = Some(enabled);
        self
    }

    /// Select the empirical tail direction explicitly.
    #[must_use]
    pub fn tail(mut self, tail: crate::spec::EcdfTail) -> Self {
        self.description.payload_mut().ecdf_tail = Some(tail);
        self
    }

    /// Choose the plotted vertical statistic.
    #[must_use]
    pub fn stat(mut self, stat: crate::spec::EcdfStat) -> Self {
        self.description.payload_mut().ecdf_stat = stat;
        self
    }

    /// Read the configured empirical tail, defaulting to ordinary `X <= x`.
    #[must_use]
    pub fn get_tail(&self) -> crate::spec::EcdfTail {
        self.description.ecdf_tail_readback()
    }

    /// Whether the configured tail is the strict complementary `X > x`.
    #[must_use]
    pub fn get_complementary(&self) -> bool {
        self.get_tail() == crate::spec::EcdfTail::Above
    }

    /// Read the configured vertical statistic.
    #[must_use]
    pub fn get_stat(&self) -> crate::spec::EcdfStat {
        self.description.ecdf_stat_spec()
    }
}

impl Plot<crate::kind::Density> {
    /// Whether this plot holds a supplied `(x, density)` curve rather than samples.
    #[doc(hidden)]
    #[must_use]
    pub fn is_supplied_density(&self) -> bool {
        self.description.is_supplied_density()
    }

    /// Choose which groups share evaluation coordinates. Each keeps its own fit.
    #[must_use]
    pub fn grid_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        let payload = self.description.payload_mut();
        payload.density_grid_scope = scope;
        payload.density_sample_options |= super::description::SampleDensityOptions::GRID_SCOPE;
        self
    }

    /// Read the coordinate sharing policy, including any authored dimensions.
    #[must_use]
    pub fn get_grid_scope(&self) -> &crate::stats::DistributionScope {
        &self.description.payload.density_grid_scope
    }

    /// Evaluate at these exact numeric points, independent of observation rows.
    pub fn grid(mut self, points: impl Into<crate::data::EvaluationGrid>) -> crate::Result<Self> {
        if self.description.is_supplied_density() {
            return Err(crate::Error::Data(
                "density_curve: supplied density curves define their own x coordinates and do not accept an evaluation grid".into(),
            ));
        }
        let grid = points.into();
        grid.validate_density()?;
        self.set_evaluation_grid(Some(grid));
        Ok(self)
    }

    /// Restore the automatic bandwidth-resolving grid.
    #[must_use]
    pub fn clear_grid(mut self) -> Self {
        if !self.description.is_supplied_density() {
            self.set_evaluation_grid(None);
        }
        self
    }

    fn set_evaluation_grid(&mut self, replacement: Option<crate::data::EvaluationGrid>) {
        let PlotInput::Density { grid, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        else {
            unreachable!("density samples")
        };
        *grid = replacement;
        self.description.renew_role(DataRole::EvaluationGrid);
        self.description.renew_domain(DomainSlot::EvaluationGrid);
    }

    /// Original supplied evaluation coordinates, before unit conversion.
    #[must_use]
    pub fn get_grid(&self) -> Option<&crate::data::EvaluationGrid> {
        match self.description.payload.input.as_ref() {
            PlotInput::Density { grid, .. } => grid.as_ref(),
            PlotInput::DensityCurve { .. } => None,
            _ => unreachable!("density plot"),
        }
    }

    /// Evaluate on a finite, increasing interval in the original measurement unit.
    #[must_use]
    pub fn support(mut self, lower: f64, upper: f64) -> Self {
        let payload = self.description.payload_mut();
        payload.density_domain.support = Some((lower, upper));
        payload.density_sample_options |= super::description::SampleDensityOptions::SUPPORT;
        self
    }

    /// Return to the natural per-group evaluation interval.
    #[must_use]
    pub fn clear_support(mut self) -> Self {
        let payload = self.description.payload_mut();
        payload.density_domain.support = None;
        payload
            .density_sample_options
            .remove(super::description::SampleDensityOptions::SUPPORT);
        self
    }

    /// Select truncation or reflection about explicit physical boundaries.
    #[must_use]
    pub fn boundary(mut self, boundary: crate::stats::DensityBoundary) -> Self {
        let payload = self.description.payload_mut();
        payload.density_domain.boundary = boundary;
        payload.density_sample_options |= super::description::SampleDensityOptions::BOUNDARY;
        self
    }

    /// Choose the mass that normalizes the density and cumulative probability.
    #[must_use]
    pub fn support_norm(mut self, norm: crate::stats::SupportNorm) -> Self {
        let payload = self.description.payload_mut();
        payload.density_domain.norm = norm;
        payload.density_sample_options |= super::description::SampleDensityOptions::SUPPORT_NORM;
        self
    }

    /// Draw the probability integral and retain its density in the result.
    #[must_use]
    pub fn cumulative(mut self, enabled: bool) -> Self {
        let payload = self.description.payload_mut();
        payload.density_domain.cumulative = enabled;
        payload.density_sample_options |= super::description::SampleDensityOptions::CUMULATIVE;
        self
    }

    /// Explicit evaluation limits, independent of the display window.
    #[must_use]
    pub fn get_support(&self) -> Option<(f64, f64)> {
        self.description.payload.density_domain.support
    }

    /// Interpretation of the evaluation interval.
    #[must_use]
    pub fn get_boundary(&self) -> crate::stats::DensityBoundary {
        self.description.payload.density_domain.boundary
    }

    /// Mass convention for the evaluated curve.
    #[must_use]
    pub fn get_support_norm(&self) -> crate::stats::SupportNorm {
        self.description.payload.density_domain.norm
    }

    /// Whether to draw and return the cumulative probability.
    #[must_use]
    pub fn get_cumulative(&self) -> bool {
        self.description.payload.density_domain.cumulative
    }
}

impl<K: crate::kind::KernelDensity> Plot<K> {
    /// Select a one-dimensional kernel or an author-supplied shape.
    #[must_use]
    pub fn kernel(mut self, kernel: impl Into<Kernel>) -> Self {
        let payload = self.description.payload_mut();
        payload.density_kernel = kernel.into();
        payload.density_sample_options |= super::description::SampleDensityOptions::KERNEL;
        self
    }

    /// Select the bandwidth rule or an explicit bandwidth in source units.
    #[must_use]
    pub fn bandwidth(mut self, bandwidth: Bandwidth) -> Self {
        let payload = self.description.payload_mut();
        payload.density_bandwidth = bandwidth;
        payload.density_sample_options |= super::description::SampleDensityOptions::BANDWIDTH;
        self
    }

    /// Scale the selected bandwidth by a positive finite factor before fitting.
    #[must_use]
    pub fn adjust(mut self, adjust: f64) -> Self {
        let payload = self.description.payload_mut();
        payload.density_adjust = adjust;
        payload.density_sample_options |= super::description::SampleDensityOptions::ADJUST;
        self
    }

    /// Read the configured density kernel.
    #[must_use]
    pub fn get_kernel(&self) -> &Kernel {
        self.description.density_kernel_spec()
    }

    /// Read the configured bandwidth policy.
    #[must_use]
    pub fn get_bandwidth(&self) -> &Bandwidth {
        self.description.density_bandwidth_spec()
    }

    /// Read the configured bandwidth adjustment factor.
    #[must_use]
    pub fn get_adjust(&self) -> f64 {
        self.description.density_adjust_spec()
    }
}

impl Plot<crate::kind::Histogram> {
    /// Train bin boundaries in this coordinate, independently of the display scale.
    /// Fixed explicit edges always refer to the original measurement.
    #[must_use]
    pub fn bin_space(mut self, space: crate::stats::BinSpace) -> Self {
        self.description.payload_mut().histogram_space = space;
        self
    }

    /// Requested scientific coordinate for binning.
    #[must_use]
    pub fn get_bin_space(&self) -> crate::stats::BinSpace {
        self.description.payload.histogram_space
    }

    /// Choose the width used to compute density and frequency.
    #[must_use]
    pub fn bin_measure(mut self, measure: crate::stats::BinMeasure) -> Self {
        self.description.payload_mut().histogram_measure = measure;
        self
    }

    /// Width measure of rates, including widths supplied with geometry.
    #[must_use]
    pub fn get_bin_measure(&self) -> crate::stats::BinMeasure {
        self.description.histogram_bin_measure()
    }

    /// Select which adjacent bin owns exact ties at an interior boundary.
    #[must_use]
    pub fn bin_closure(mut self, closure: crate::stats::BinClosure) -> Self {
        self.description.payload_mut().histogram_bin_closure = closure;
        self
    }

    /// Read the declared tie rule in original sample order.
    #[must_use]
    pub fn get_bin_closure(&self) -> crate::stats::BinClosure {
        self.description.payload.histogram_bin_closure
    }

    /// Choose which observed groups share bin boundaries.
    #[must_use]
    pub fn bin_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.description.payload_mut().histogram_bin_scope = scope;
        self
    }

    /// Read the bin sharing scope, independent of the normalization.
    #[must_use]
    pub fn get_bin_scope(&self) -> &crate::stats::DistributionScope {
        &self.description.payload.histogram_bin_scope
    }

    /// Set the histogram bin-selection strategy.
    #[must_use]
    pub fn bins(mut self, bins: impl Into<HistogramBins>) -> Self {
        self.description.payload_mut().histogram_bins = bins.into();
        self
    }

    /// Borrow the requested strategy without estimating automatic edges.
    #[must_use]
    pub fn get_bins(&self) -> &HistogramBins {
        self.description.histogram_bins_spec()
    }

    /// Set sample-derived histogram normalization. Supplied heights retain
    /// their declared statistic; a conflicting request fails at preparation.
    #[must_use]
    pub fn stat(mut self, stat: HistogramStat) -> Self {
        self.description.payload_mut().histogram_stat = Some(stat);
        self
    }

    /// Original statistic, before any accumulation.
    #[must_use]
    pub fn get_stat(&self) -> HistogramStat {
        self.description.histogram_stat_spec()
    }

    /// Accumulate from either end, including the current bin. Frequency
    /// and density are integrated using each bin's scientific width.
    #[must_use]
    pub fn cumulative(mut self, direction: crate::stats::Cumulative) -> Self {
        self.description.payload_mut().histogram_cumulative = direction;
        self
    }

    /// Declared accumulation direction, independent of axis orientation.
    #[must_use]
    pub fn get_cumulative(&self) -> crate::stats::Cumulative {
        self.description.payload.histogram_cumulative
    }

    /// Add a KDE density curve and a rug of all admitted samples.
    #[must_use]
    pub fn composite(mut self, composite: HistogramComposite) -> Self {
        self.description.payload_mut().histogram_composite = std::sync::Arc::new(composite);
        self.description.renew_role(DataRole::Kde);
        self.description.renew_domain(DomainSlot::HistogramKde);
        self
    }

    /// Scale the KDE overlay to the displayed histogram axes.
    ///
    /// A sample histogram without an explicit composite fits its internal KDE
    /// for the overlay without adding a rug. Supplied geometry uses its own
    /// supplied KDE and never re-estimates it. Result geometry with an active
    /// overlay is display readback and is rejected as direct raw-density input;
    /// rebuild fresh supplied geometry from the result's `kde_raw` columns.
    #[must_use]
    pub fn kde_overlay(mut self, overlay: crate::plots::KdeOverlay) -> Self {
        self.description.payload_mut().histogram_kde_overlay = Some(overlay);
        self.description.renew_role(DataRole::Kde);
        self.description.renew_domain(DomainSlot::HistogramKde);
        self
    }

    /// Restore the legacy unscaled KDE composite or supplied curve, if any.
    #[must_use]
    pub fn clear_kde_overlay(mut self) -> Self {
        self.description.payload_mut().histogram_kde_overlay = None;
        self.description.renew_role(DataRole::Kde);
        self.description.renew_domain(DomainSlot::HistogramKde);
        self
    }

    /// Borrow the configured KDE overlay scaling rule.
    #[must_use]
    pub fn get_kde_overlay(&self) -> Option<crate::plots::KdeOverlay> {
        self.description.histogram_kde_overlay_spec()
    }

    /// Choose how histogram bins are rendered (`bars`, `step`, or `frequency_polygon`)
    /// without altering bin edges, statistics, or observation membership.
    #[must_use]
    pub fn element(mut self, element: crate::plots::HistogramElement) -> Self {
        self.description.payload_mut().histogram_element = element;
        self
    }

    /// Read the configured histogram bin rendering element.
    #[must_use]
    pub fn get_element(&self) -> crate::plots::HistogramElement {
        self.description.histogram_element_spec()
    }

    /// Borrow the original geometry, if this histogram uses supplied bins.
    pub fn get_geometry(&self) -> Option<&crate::plots::HistogramGeometry> {
        self.description.histogram_geometry_input()
    }

    fn geometry_mut(&mut self) -> Result<&mut crate::plots::HistogramGeometry, crate::Error> {
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        let PlotInput::Histogram { input } = input else {
            unreachable!("the exact Histogram marker owns a histogram input");
        };
        input.geometry_mut().ok_or_else(|| {
            crate::Error::Data("histogram: supplied components require supplied bins".into())
        })
    }

    /// Bind the integration widths of a supplied per-decade rate column.
    pub fn decade_widths(mut self, widths: NumericValues) -> Result<Self, crate::Error> {
        self.geometry_mut()?.set_decade_widths(widths);
        self.description.renew_role(DataRole::Geometry);
        self.description.renew_domain(DomainSlot::HistogramBins);
        Ok(self)
    }

    /// Add or replace the supplied KDE without changing bins, rug or plot configuration.
    pub fn kde(mut self, x: NumericValues, density: NumericValues) -> Result<Self, crate::Error> {
        self.geometry_mut()?.set_kde(x, density);
        self.description.renew_role(DataRole::Geometry);
        self.description.renew_domain(DomainSlot::HistogramKde);
        Ok(self)
    }

    /// Add or replace supplied rug segments independently of the other components.
    pub fn rug(
        mut self,
        x: NumericValues,
        baseline: NumericValues,
        top: NumericValues,
    ) -> Result<Self, crate::Error> {
        self.geometry_mut()?.set_rug(x, baseline, top);
        self.description.renew_role(DataRole::Geometry);
        self.description.renew_domain(DomainSlot::HistogramRug);
        Ok(self)
    }

    /// Set the scientific value dimension of supplied geometry.
    pub fn value_dimension(mut self, name: impl Into<String>) -> Result<Self, crate::Error> {
        self.geometry_mut()?.set_value_dimension(name.into());
        self.description.renew_role(DataRole::Geometry);
        Ok(self)
    }

    /// Set the scientific height dimension of supplied geometry.
    pub fn height_dimension(mut self, name: impl Into<String>) -> Result<Self, crate::Error> {
        self.geometry_mut()?.set_height_dimension(name.into());
        self.description.renew_role(DataRole::Geometry);
        Ok(self)
    }
}

impl Plot<crate::kind::Raincloud> {
    /// Set the discrete hue-guide title for supplied Raincloud geometry.
    ///
    /// Content is verbatim; plain strings retain earlier Text instructions.
    /// Empty text remains present. Samples, geometry without hue, and hidden
    /// legends retain but do not consume this title.
    #[must_use]
    pub fn hue_label(mut self, label: impl Into<crate::Text>) -> Self {
        self.description
            .payload_mut()
            .raincloud_hue_label
            .replace_from(label.into())
            .expect("public Text always has a source");
        self
    }
}

impl Plot<crate::kind::Qq> {
    /// Set the normal Q-Q reference-line policy.
    #[must_use]
    pub fn reference_line(mut self, line: QqLine) -> Self {
        self.description.payload_mut().qq_line = line;
        self
    }
}

impl Plot<crate::kind::Line> {
    /// Append an independently owned supplemental point layer.
    ///
    /// Layers accept arbitrary coordinates independent from the primary line
    /// input. Per-point labels annotate coordinates, while a layer legend label
    /// identifies the complete layer once.
    #[must_use]
    pub fn point_layer(mut self, mut layer: PointLayer) -> Self {
        layer.identity = crate::data::InstanceId::new();
        self.description.push_point_layer(layer);
        self
    }

    /// Set single bounds for the line, replacing any previous band.
    #[must_use]
    pub fn band(mut self, bounds: Bounds) -> Self {
        self.description.payload_mut().line_band =
            Some(crate::input::SuppliedIntervals::Single(bounds));
        self.description.renew_role(DataRole::Lower);
        self.description.renew_role(DataRole::Upper);
        self
    }

    /// Attach supplied multi-level interval bands to the line series.
    ///
    /// Fails if the line already has a single [`Bounds`] band.
    pub fn band_levels(mut self, bands: crate::data::IntervalBands) -> crate::Result<Self> {
        if matches!(
            self.description.payload.line_band,
            Some(crate::input::SuppliedIntervals::Single(_))
        ) {
            return Err(crate::Error::Data(
                "line: band_levels conflicts with an existing single band; use either band() or band_levels()"
                    .into(),
            ));
        }
        if bands.has_long_center_keys() {
            let keys = self.description.supplied_interval_center_keys()?;
            let axes: Vec<crate::data::AxisValues> = keys.into_iter().map(|(_, ax)| ax).collect();
            bands.validate_center_keys(&axes)?;
        }
        self.description.payload_mut().line_band =
            Some(crate::input::SuppliedIntervals::Levels(bands));
        self.description.renew_role(DataRole::Intervals);
        Ok(self)
    }

    /// Join independent interval records to this line's current primary observations.
    /// Supply key columns in predictor, group, hue, facet row, facet column, facet wrap
    /// order, omitting roles absent from the line. The table may be shuffled or sparse.
    pub fn band_levels_long(
        self,
        keys: Vec<crate::data::AxisValues>,
        levels: crate::NumericValues,
        lower: crate::NumericValues,
        upper: crate::NumericValues,
    ) -> crate::Result<Self> {
        let centers = self.description.supplied_interval_center_keys()?;
        let axes =
            crate::data::source::collect_source(centers.into_iter().map(|(_, axis)| Ok(axis)))?;
        self.band_levels(crate::data::IntervalBands::join_long_table(
            &axes, keys, levels, lower, upper,
        )?)
    }

    /// Borrow the supplied multi-level interval bands, if attached.
    #[must_use]
    pub fn get_band_levels(&self) -> Option<&crate::data::IntervalBands> {
        self.description.line_band_levels()
    }
}

impl Plot<crate::kind::Regression> {
    /// Select the generated confidence-band policy.
    #[must_use]
    pub const fn band(mut self, band: RegressionBand) -> Self {
        self.description.regression_band = band;
        self
    }
}

impl Plot<crate::kind::Line> {
    /// Set the dual-axis geometry template used between adjacent sorted observations.
    ///
    /// Without an explicit template the ordinary line keeps its straight projected
    /// segment contract. Calling this method does not reorder or add observations.
    pub fn connection(mut self, template: crate::plots::ConnectionTemplate) -> crate::Result<Self> {
        self.description.line_connection = Some(Box::new(template));
        Ok(self)
    }

    /// Borrow the declared dual-axis connection template.
    #[must_use]
    pub fn get_connection(&self) -> Option<&crate::plots::ConnectionTemplate> {
        self.description.line_connection_spec()
    }

    /// Configure the curve sampling policy for a function-backed line (`§19`).
    ///
    /// Does not invoke the function. Calling this on a supplied `(x, y)` line
    /// is rejected during preparation.
    #[must_use]
    pub fn sampling(mut self, sampling: crate::stats::CurveSampling) -> Self {
        if let PlotInput::LineFunction(input) =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            input.sampling = sampling;
        } else {
            self.description.payload_mut().invalid_function_option = Some("sampling");
        }
        self
    }

    /// Replace the evaluation domain or explicit nodes for a function-backed line.
    ///
    /// Does not invoke the function or mutate any previously frozen output.
    #[must_use]
    pub fn domain(mut self, domain: impl Into<crate::stats::CurveDomain>) -> Self {
        let domain = domain.into();
        if let PlotInput::LineFunction(input) =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            input.domain = domain;
            self.description
                .renew_role(crate::data::DataRole::EvaluationGrid);
            self.description
                .renew_domain(crate::data::DomainSlot::EvaluationGrid);
        } else {
            self.description.payload_mut().invalid_function_option = Some("domain");
        }
        self
    }

    /// Read the declared curve domain without evaluating the function.
    #[must_use]
    pub fn get_domain(&self) -> Option<&crate::stats::CurveDomain> {
        self.description
            .line_function_input()
            .map(|input| &input.domain)
    }

    /// Read the declared curve sampling policy without evaluating the function.
    #[must_use]
    pub fn get_sampling(&self) -> Option<&crate::stats::CurveSampling> {
        self.description
            .line_function_input()
            .map(|input| &input.sampling)
    }

    /// Read the declared univariate function without evaluating it.
    #[must_use]
    pub fn get_function(&self) -> Option<&crate::stats::Function> {
        self.description
            .line_function_input()
            .map(|input| &input.function)
    }
}

impl Plot<crate::kind::Step> {
    /// Choose where vertical transitions occur between adjacent observations
    /// (`Pre`, `Post`, or `Mid`). Defaults to [`crate::plots::StepWhere::Post`].
    #[must_use]
    pub fn step_where(mut self, where_: crate::plots::StepWhere) -> Self {
        self.description.step_where = where_;
        self
    }

    /// Read the configured step transition rule.
    #[must_use]
    pub fn get_step_where(&self) -> crate::plots::StepWhere {
        self.description.step_where_spec()
    }
}

impl Plot<crate::kind::Stairs> {
    /// Set a constant scalar or per-interval (`n`-length) baseline on the value axis.
    #[must_use]
    pub fn baseline(mut self, baseline: impl Into<Option<crate::plots::Baseline>>) -> Self {
        self.description.payload_mut().bar_baseline = baseline.into();
        self
    }

    /// Read the authored baseline declaration without preparing the plot.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&crate::plots::Baseline> {
        self.description.bar_baseline_spec()
    }

    /// Remove the baseline, returning to an open contour.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.description.payload_mut().bar_baseline = None;
        self
    }

    /// Enable or disable filling the stepped interval region.
    #[must_use]
    pub fn fill(mut self, enabled: bool) -> Self {
        self.description.payload_mut().stairs_fill = enabled;
        self
    }

    /// Read whether filling is enabled.
    #[must_use]
    pub fn get_fill(&self) -> bool {
        self.description.stairs_fill_spec()
    }

    /// Explicitly close an open-baseline filled stairs polygon with the chord between endpoints.
    #[must_use]
    pub fn close_chord(mut self, enabled: bool) -> Self {
        self.description.payload_mut().stairs_close_chord = enabled;
        self
    }

    /// Read whether explicit endpoint chord closure is enabled.
    #[must_use]
    pub fn get_close_chord(&self) -> bool {
        self.description.stairs_close_chord_spec()
    }

    /// Swap display orientation between vertical (default) and horizontal without altering data roles.
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.description.payload_mut().stairs_orientation = orientation;
        self
    }

    /// Read the display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.stairs_orientation_spec()
    }
}

impl Plot<crate::kind::SummaryLine> {
    /// Select the per-position summary statistic.
    pub fn statistic(mut self, statistic: crate::stats::Summary) -> crate::Result<Self> {
        statistic.validate()?;
        let spec = &mut self.description.payload_mut().summary_line_spec;
        if !matches!(statistic, crate::stats::Summary::Function(_)) {
            spec.output_unit = None;
        }
        spec.statistic = statistic;
        Ok(self)
    }

    /// Borrow the configured summary statistic.
    #[must_use]
    pub fn get_statistic(&self) -> &crate::stats::Summary {
        &self.description.payload.summary_line_spec.statistic
    }

    /// Select the single- or multi-level interval policy.
    pub fn interval(mut self, interval: crate::stats::DisplayInterval) -> crate::Result<Self> {
        interval.validate()?;
        self.description.payload_mut().summary_line_spec.interval = interval;
        Ok(self)
    }

    /// Borrow the configured interval policy.
    #[must_use]
    pub fn get_interval(&self) -> &crate::stats::DisplayInterval {
        &self.description.payload.summary_line_spec.interval
    }

    /// Omit rows with null numeric inputs (`value`, `weights`, or numeric/temporal `x`).
    /// Non-finite values remain errors.
    #[must_use]
    pub fn omit_null(mut self, omit: bool) -> Self {
        self.description.payload_mut().summary_line_spec.omit_null = omit;
        self
    }

    /// Whether rows with null numeric inputs are omitted.
    #[must_use]
    pub fn get_omit_null(&self) -> bool {
        self.description.payload.summary_line_spec.omit_null
    }

    /// Declare a custom estimator's output unit. Built-in estimators retain the sample unit.
    pub fn output_unit(mut self, unit: impl crate::units::IntoUnit) -> crate::Result<Self> {
        if !matches!(
            self.description.payload.summary_line_spec.statistic,
            crate::stats::Summary::Function(_)
        ) {
            return Err(crate::Error::Data(
                "only a custom summary requires a declared output unit".into(),
            ));
        }
        let unit = unit.into_unit()?;
        self.description.payload_mut().summary_line_spec.output_unit = Some(unit);
        Ok(self)
    }

    /// Clear a previously declared custom estimator output unit.
    #[must_use]
    pub fn clear_output_unit(mut self) -> Self {
        self.description.payload_mut().summary_line_spec.output_unit = None;
        self
    }

    /// Borrow the declared custom estimator output unit, if any.
    #[must_use]
    pub fn get_output_unit(&self) -> Option<&crate::units::Unit> {
        self.description
            .payload
            .summary_line_spec
            .output_unit
            .as_ref()
    }

    /// Bind relative case weights or exact integer observation frequencies.
    pub fn weights(
        mut self,
        values: impl Into<crate::stats::FitWeights>,
        kind: crate::stats::WeightKind,
    ) -> crate::Result<Self> {
        if kind == crate::stats::WeightKind::Precision {
            return Err(crate::Error::Data(
                "summary_line weights support Case or Frequency, not Precision".into(),
            ));
        }
        let weights = values.into();
        if matches!(weights, crate::stats::FitWeights::Frequency(_))
            != (kind == crate::stats::WeightKind::Frequency)
        {
            return Err(crate::Error::Data(
                format!(
                    "weights: {kind:?} requires {}",
                    if kind == crate::stats::WeightKind::Frequency {
                        "exact IntegerValues"
                    } else {
                        "NumericValues"
                    }
                )
                .into(),
            ));
        }
        if weights
            .get_numeric()
            .is_some_and(|v| v.get_unit().is_some())
        {
            return Err(crate::Error::Data(
                "summary weights must be dimensionless".into(),
            ));
        }
        let payload = self.description.payload_mut();
        let PlotInput::SummaryLine {
            value,
            weights: slot,
            ..
        } = std::sync::Arc::make_mut(&mut payload.input)
        else {
            unreachable!("summary line input")
        };
        if weights.len() != value.len() {
            return Err(crate::Error::Data(
                format!(
                    "weights: expected {} values, got {}",
                    value.len(),
                    weights.len()
                )
                .into(),
            ));
        }
        *slot = Some(weights);
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }

    /// Return to unweighted sample reductions.
    pub fn clear_weights(mut self) -> crate::Result<Self> {
        let payload = self.description.payload_mut();
        let PlotInput::SummaryLine { weights, .. } = std::sync::Arc::make_mut(&mut payload.input)
        else {
            unreachable!("summary line input")
        };
        *weights = None;
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }

    /// Borrow the bound weights without computing any estimates.
    #[must_use]
    pub fn get_weights(&self) -> Option<&crate::stats::FitWeights> {
        match self.description.payload.input.as_ref() {
            PlotInput::SummaryLine { weights, .. } => weights.as_ref(),
            _ => None,
        }
    }

    /// Interpretation of the bound weights, if present.
    #[must_use]
    pub fn get_weight_kind(&self) -> Option<crate::stats::WeightKind> {
        self.get_weights()
            .map(crate::stats::FitWeights::sample_kind)
    }

    /// Bind independent sampling-unit keys for clustered bootstrap resampling.
    pub fn sampling_units(mut self, units: crate::CategoryValues) -> crate::Result<Self> {
        let payload = self.description.payload_mut();
        let PlotInput::SummaryLine {
            value,
            sampling_units,
            ..
        } = std::sync::Arc::make_mut(&mut payload.input)
        else {
            unreachable!("summary line input")
        };
        if units.len() != value.len() {
            return Err(crate::Error::Data(
                format!(
                    "sampling_units: expected {} values, got {}",
                    value.len(),
                    units.len()
                )
                .into(),
            ));
        }
        *sampling_units = Some(units);
        self.description.renew_role(DataRole::SamplingUnits);
        Ok(self)
    }

    /// Remove independent sampling-unit keys.
    #[must_use]
    pub fn clear_sampling_units(mut self) -> Self {
        let payload = self.description.payload_mut();
        let PlotInput::SummaryLine { sampling_units, .. } =
            std::sync::Arc::make_mut(&mut payload.input)
        else {
            unreachable!("summary line input")
        };
        *sampling_units = None;
        self.description.renew_role(DataRole::SamplingUnits);
        self
    }

    /// Borrow the bound independent sampling-unit keys, if any.
    #[must_use]
    pub fn get_sampling_units(&self) -> Option<&crate::CategoryValues> {
        match self.description.payload.input.as_ref() {
            PlotInput::SummaryLine { sampling_units, .. } => sampling_units.as_ref(),
            _ => None,
        }
    }
}

impl Plot<crate::kind::LinePath> {
    /// Set the dual-axis geometry template used between adjacent source-order observations.
    ///
    /// Without an explicit template the path keeps its straight projected segment
    /// contract. Calling this method preserves source order and creates no observations.
    pub fn connection(mut self, template: crate::plots::ConnectionTemplate) -> crate::Result<Self> {
        self.description.line_connection = Some(Box::new(template));
        Ok(self)
    }

    /// Attach a normal-direction error band evaluated along the source-order path
    /// in the declared metric.
    ///
    /// Replacing an existing normal band replaces its error column and metric while
    /// clearing any previously supplied explicit normals.
    #[must_use]
    pub fn normal_band(
        mut self,
        error: NumericValues,
        metric: impl Into<Option<crate::plots::NormalMetric>>,
    ) -> Self {
        let metric = metric.into().unwrap_or_default();
        self.description.payload_mut().normal_band = Some(crate::input::NormalBandInput {
            error,
            metric,
            normals: None,
        });
        self.description.renew_role(DataRole::NormalError);
        self.description.renew_role(DataRole::Normals);
        self
    }

    /// Supply explicit 2D normal vectors (`[n, 2]`) for an existing [`Self::normal_band`].
    ///
    /// Supplied vectors are normalized in the declared metric and bypass finite-difference
    /// tangent estimation, allowing coincident path points.
    pub fn normals(mut self, normals: crate::data::NdArray<f64, 2>) -> crate::Result<Self> {
        let [rows, cols] = normals.shape();
        if cols != 2 {
            return Err(crate::Error::Data(
                format!("line path normals: expected shape [n, 2], got [{rows}, {cols}]").into(),
            ));
        }
        let expected = self.description.row_count();
        if expected > 0 && rows != expected {
            return Err(crate::Error::Data(
                format!(
                    "line path normals: row count {rows} does not match path row count {expected}"
                )
                .into(),
            ));
        }
        let Some(band) = self.description.payload_mut().normal_band.as_mut() else {
            return Err(crate::Error::Data(
                "line path normals: call normal_band(error, metric) before supplying normals"
                    .into(),
            ));
        };
        band.normals = Some(normals);
        self.description.renew_role(DataRole::Normals);
        Ok(self)
    }

    /// Clear any declared normal-direction error band and supplied normals.
    #[must_use]
    pub fn clear_normal_band(mut self) -> Self {
        self.description.payload_mut().normal_band = None;
        self.description.renew_role(DataRole::NormalError);
        self.description.renew_role(DataRole::Normals);
        self
    }

    /// Clear supplied explicit normals while retaining the normal-band error and metric.
    #[must_use]
    pub fn clear_normals(mut self) -> Self {
        if let Some(band) = self.description.payload_mut().normal_band.as_mut() {
            band.normals = None;
        }
        self.description.renew_role(DataRole::Normals);
        self
    }

    /// Read the declared normal-band metric, or `None` when no normal band is configured.
    #[must_use]
    pub fn get_normal_metric(&self) -> Option<crate::plots::NormalMetric> {
        self.description.normal_metric_spec()
    }

    /// Borrow the declared dual-axis connection template.
    #[must_use]
    pub fn get_connection(&self) -> Option<&crate::plots::ConnectionTemplate> {
        self.description.line_connection_spec()
    }
    /// Select the complete-path color and legend policy.
    #[must_use]
    pub fn style(mut self, style: LinePathStyle) -> Self {
        if self.description.line_path_style != style {
            let previous = self.description.line_group_domain();
            self.description.line_path_style = style;
            self.description.prune_group_overrides(previous.as_deref());
        }
        self
    }

    /// Configure the curve sampling policy for a parametric function path (`§19`).
    ///
    /// Does not invoke the function. Calling this on a supplied coordinate path
    /// is rejected during preparation.
    #[must_use]
    pub fn sampling(mut self, sampling: crate::stats::CurveSampling) -> Self {
        if let PlotInput::LinePathFunction(input) =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            input.sampling = sampling;
        } else {
            self.description.payload_mut().invalid_function_option = Some("sampling");
        }
        self
    }

    /// Replace the parameter interval or explicit parameter nodes for a parametric curve.
    #[must_use]
    pub fn parameter(mut self, domain: impl Into<crate::stats::CurveDomain>) -> Self {
        let domain = domain.into();
        if let PlotInput::LinePathFunction(input) =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            input.domain = domain;
            self.description
                .renew_role(crate::data::DataRole::EvaluationGrid);
            self.description
                .renew_domain(crate::data::DomainSlot::EvaluationGrid);
        } else {
            self.description.payload_mut().invalid_function_option = Some("parameter");
        }
        self
    }

    /// Enable or disable periodic half-open sampling and seam closure on a parametric curve.
    #[must_use]
    pub fn periodic(mut self, enabled: bool) -> Self {
        if let PlotInput::LinePathFunction(input) =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            input.domain = input.domain.clone().periodic(enabled);
        } else {
            self.description.payload_mut().invalid_function_option = Some("periodic");
        }
        self
    }

    /// Declare the physical unit of the parameter `t` in source space.
    pub fn parameter_unit(mut self, unit: impl crate::units::IntoUnit) -> crate::Result<Self> {
        let unit = unit.into_unit()?;
        if let PlotInput::LinePathFunction(input) =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            input.domain = input.domain.clone().with_unit(unit)?;
            Ok(self)
        } else {
            Err(crate::Error::Data(
                "line_path: parameter_unit applies only to parametric function curves".into(),
            ))
        }
    }

    /// Read the declared parameter domain without evaluating the function.
    #[must_use]
    pub fn get_domain(&self) -> Option<&crate::stats::CurveDomain> {
        self.description
            .line_path_function_input()
            .map(|input| &input.domain)
    }

    /// Read the declared curve sampling policy without evaluating the function.
    #[must_use]
    pub fn get_sampling(&self) -> Option<&crate::stats::CurveSampling> {
        self.description
            .line_path_function_input()
            .map(|input| &input.sampling)
    }

    /// Read the declared 2D parametric function without evaluating it.
    #[must_use]
    pub fn get_function(&self) -> Option<&crate::stats::ParametricFunction> {
        self.description
            .line_path_function_input()
            .map(|input| &input.function)
    }

    /// Whether periodic half-open sampling and seam closure is enabled.
    #[must_use]
    pub fn get_periodic(&self) -> Option<bool> {
        self.description
            .line_path_function_input()
            .map(|input| input.domain.is_periodic())
    }
}

impl Plot<crate::kind::Stem> {
    /// Set a constant or per-point baseline on the value axis.
    #[must_use]
    pub fn baseline(mut self, baseline: impl Into<Option<crate::plots::Baseline>>) -> Self {
        self.description.payload_mut().bar_baseline = baseline.into();
        self
    }

    /// Read the authored baseline declaration without preparing the plot.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&crate::plots::Baseline> {
        self.description.bar_baseline_spec()
    }

    /// Restore the default zero baseline.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.description.payload_mut().bar_baseline = None;
        self
    }

    /// Select the stem endpoint head marker (`Circle` by default, `None` for stems only).
    #[must_use]
    pub fn head(mut self, head: crate::plots::StemHead) -> Self {
        self.description.payload_mut().stem_head = head;
        self
    }

    /// Read the authored stem head policy without preparing the plot.
    #[must_use]
    pub fn get_head(&self) -> crate::plots::StemHead {
        self.description.stem_head_spec()
    }

    /// Select stem orientation (`Vertical` by default, `Horizontal` swaps displayed axes).
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        if let PlotInput::Stem {
            orientation: current,
            ..
        } = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = orientation;
        }
        self
    }

    /// Read the authored stem orientation without preparing the plot.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.stem_orientation_spec()
    }
}

impl Plot<crate::kind::Rugplot> {
    /// Select which panel edge hosts the rug ticks (`Bottom` by default).
    #[must_use]
    pub fn side(mut self, side: crate::coordinates::AxisSide) -> Self {
        if let PlotInput::Rugplot { side: current, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = side;
        }
        self
    }

    /// Read the authored rug edge without preparing the plot.
    #[must_use]
    pub fn get_side(&self) -> crate::coordinates::AxisSide {
        self.description.rug_side_spec()
    }

    /// Set the tick length as a fraction of the perpendicular panel extent.
    ///
    /// Pass `None` (or call [`Self::clear_length`]) to use the active theme's
    /// `marks.extents.sampled_rug_height` fraction.
    #[must_use]
    pub fn length(mut self, length: impl Into<Option<crate::theme::RelativeSpacing>>) -> Self {
        self.description.payload_mut().rug_length = length.into();
        self
    }

    /// Read the explicit tick length fraction, or `None` when using the theme default.
    #[must_use]
    pub fn get_length(&self) -> Option<&crate::theme::RelativeSpacing> {
        self.description.rug_length_spec()
    }

    /// Restore the theme default tick length (`marks.extents.sampled_rug_height`).
    #[must_use]
    pub fn clear_length(mut self) -> Self {
        self.description.payload_mut().rug_length = None;
        self
    }

    /// Set the perpendicular baseline anchor (`RugBaseline::Edge` by default).
    #[must_use]
    pub fn baseline(mut self, baseline: crate::plots::RugBaseline) -> Self {
        self.description.payload_mut().rug_baseline = baseline;
        self
    }

    /// Read the authored rug baseline without preparing the plot.
    #[must_use]
    pub fn get_baseline(&self) -> crate::plots::RugBaseline {
        self.description.rug_baseline_spec()
    }

    /// Restore the default panel-edge baseline (`RugBaseline::Edge`).
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.description.payload_mut().rug_baseline = crate::plots::RugBaseline::Edge;
        self
    }
}

impl Plot<crate::kind::Errorbar> {
    /// Select how observation centers are rendered (`Point` by default).
    #[must_use]
    pub fn center(mut self, center: crate::plots::ErrorbarCenter) -> Self {
        self.description.payload_mut().errorbar.center = center;
        self
    }

    /// Read the declared center rendering mode.
    #[must_use]
    pub fn get_center(&self) -> crate::plots::ErrorbarCenter {
        self.description.payload.errorbar.center
    }

    /// Configure endpoint caps for normal (non-limit) error arms (`Theme` by default).
    pub fn caps(mut self, caps: crate::plots::ErrorbarCaps) -> crate::Result<Self> {
        caps.validate()?;
        self.description.payload_mut().errorbar.caps = caps;
        Ok(self)
    }

    /// Read the declared endpoint cap policy.
    #[must_use]
    pub fn get_caps(&self) -> crate::plots::ErrorbarCaps {
        self.description.payload.errorbar.caps
    }

    /// Set whether error arms and caps are drawn below or above center marks.
    #[must_use]
    pub fn arm_order(mut self, order: crate::plots::ErrorbarArmOrder) -> Self {
        self.description.payload_mut().errorbar.arm_order = order;
        self
    }

    /// Read the declared draw order of error arms relative to center marks.
    #[must_use]
    pub fn get_arm_order(&self) -> crate::plots::ErrorbarArmOrder {
        self.description.payload.errorbar.arm_order
    }

    /// Set an explicit stroke color for error arms, caps, and limit markers.
    #[must_use]
    pub fn arm_color(mut self, color: crate::Color) -> Self {
        self.description.payload_mut().errorbar.arm_color = Some(color);
        self
    }

    /// Restore theme/group-derived stroke color for error arms.
    #[must_use]
    pub fn clear_arm_color(mut self) -> Self {
        self.description.payload_mut().errorbar.arm_color = None;
        self
    }

    /// Read the explicit error arm color override, if configured.
    #[must_use]
    pub fn get_arm_color(&self) -> Option<crate::Color> {
        self.description.payload.errorbar.arm_color
    }

    /// Set an explicit error arm stroke width in CSS pixels.
    pub fn arm_width(mut self, width_px: f64) -> crate::Result<Self> {
        let width = crate::spec::ErrorbarSpec::validate_stroke_width("arm_width", width_px)?;
        self.description.payload_mut().errorbar.arm_width = Some(width);
        Ok(self)
    }

    /// Restore the theme error arm stroke width.
    #[must_use]
    pub fn clear_arm_width(mut self) -> Self {
        self.description.payload_mut().errorbar.arm_width = None;
        self
    }

    /// Read the explicit error arm stroke width in CSS pixels, if configured.
    #[must_use]
    pub fn get_arm_width(&self) -> Option<f64> {
        self.description.payload.errorbar.arm_width
    }

    /// Set an explicit dash pattern for error arm strokes.
    #[must_use]
    pub fn arm_pattern(mut self, pattern: crate::style::LinePattern) -> Self {
        self.description.payload_mut().errorbar.arm_pattern = Some(pattern);
        self
    }

    /// Restore the theme stroke pattern for error arms.
    #[must_use]
    pub fn clear_arm_pattern(mut self) -> Self {
        self.description.payload_mut().errorbar.arm_pattern = None;
        self
    }

    /// Read the explicit error arm dash pattern, if configured.
    #[must_use]
    pub fn get_arm_pattern(&self) -> Option<&crate::style::LinePattern> {
        self.description.payload.errorbar.arm_pattern.as_ref()
    }

    /// Set an explicit stroke width in CSS pixels for endpoint caps and limit markers.
    pub fn cap_width(mut self, width_px: f64) -> crate::Result<Self> {
        let width = crate::spec::ErrorbarSpec::validate_stroke_width("cap_width", width_px)?;
        self.description.payload_mut().errorbar.cap_width = Some(width);
        Ok(self)
    }

    /// Restore cap stroke width to inherit the arm stroke width.
    #[must_use]
    pub fn clear_cap_width(mut self) -> Self {
        self.description.payload_mut().errorbar.cap_width = None;
        self
    }

    /// Read the explicit cap stroke width in CSS pixels, if configured.
    #[must_use]
    pub fn get_cap_width(&self) -> Option<f64> {
        self.description.payload.errorbar.cap_width
    }

    /// Read the authored reusable [`crate::data::ErrorArms`] declaration.
    #[must_use]
    pub fn get_arms(&self) -> &crate::data::ErrorArms {
        match self.description.input_ref() {
            PlotInput::Errorbar { arms, .. } => arms,
            _ => unreachable!("Errorbar marker guarantees Errorbar input"),
        }
    }
}

impl Plot<crate::kind::Eventplot> {
    /// Bind categorical lane identities on a flat `Plot::eventplot(time)` input.
    ///
    /// Rejects `Plot::eventplot_sets(...)`, which already carries independent lanes.
    pub fn lane(mut self, lanes: CategoryValues) -> crate::Result<Self> {
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        let PlotInput::Eventplot {
            times,
            layout,
            line_offsets,
            line_lengths,
            ..
        } = input
        else {
            unreachable!("Eventplot marker guarantees Eventplot input");
        };
        let crate::input::events::EventLayout::Rows { lanes: slot } = layout else {
            return Err(crate::Error::Data(
                "eventplot_sets already defines its own lanes; do not also call .lane(...)".into(),
            ));
        };
        if lanes.len() != times.len() {
            return Err(crate::Error::Data(
                format!(
                    "eventplot lane has {} rows for {} events",
                    lanes.len(),
                    times.len()
                )
                .into(),
            ));
        }
        let next_layout = crate::input::events::EventLayout::Rows {
            lanes: Some(lanes.clone()),
        };
        let expected_lanes = next_layout.lane_count()?;
        if let Some(offsets) = line_offsets {
            crate::input::events::validate_line_offsets(offsets, expected_lanes)?;
        }
        if let Some(lengths) = line_lengths {
            crate::input::events::validate_line_lengths(lengths, expected_lanes)?;
        }
        *slot = Some(lanes);
        Ok(self)
    }

    /// Clear the optional categorical lane column on a flat `Plot::eventplot(time)` input.
    #[must_use]
    pub fn clear_lane(mut self) -> Self {
        if let PlotInput::Eventplot {
            layout: crate::input::events::EventLayout::Rows { lanes },
            ..
        } = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *lanes = None;
        }
        self
    }

    /// Set per-lane center coordinates (`DataRole::LineOffsets`), aligned to the lane domain.
    pub fn line_offsets(
        mut self,
        offsets: impl Into<crate::input::AxisValues>,
    ) -> crate::Result<Self> {
        let offsets = offsets.into();
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        let PlotInput::Eventplot {
            layout,
            line_offsets,
            ..
        } = input
        else {
            unreachable!("Eventplot marker guarantees Eventplot input");
        };
        let expected_lanes = layout.lane_count()?;
        crate::input::events::validate_line_offsets(&offsets, expected_lanes)?;
        *line_offsets = Some(offsets);
        Ok(self)
    }

    /// Clear per-lane center coordinates, restoring categorical/default lane placement.
    #[must_use]
    pub fn clear_line_offsets(mut self) -> Self {
        if let PlotInput::Eventplot { line_offsets, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *line_offsets = None;
        }
        self
    }

    /// Set per-lane full tick lengths (`DataRole::LineLengths`), aligned to the lane domain.
    pub fn line_lengths(
        mut self,
        lengths: impl Into<crate::input::AxisValues>,
    ) -> crate::Result<Self> {
        let lengths = lengths.into();
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        let PlotInput::Eventplot {
            layout,
            line_lengths,
            ..
        } = input
        else {
            unreachable!("Eventplot marker guarantees Eventplot input");
        };
        let expected_lanes = layout.lane_count()?;
        crate::input::events::validate_line_lengths(&lengths, expected_lanes)?;
        *line_lengths = Some(lengths);
        Ok(self)
    }

    /// Clear per-lane full tick lengths, restoring fixed style length.
    #[must_use]
    pub fn clear_line_lengths(mut self) -> Self {
        if let PlotInput::Eventplot { line_lengths, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *line_lengths = None;
        }
        self
    }

    /// Select the eventplot orientation (`Horizontal` by default: time on X, lanes on Y).
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        if let PlotInput::Eventplot {
            orientation: current,
            ..
        } = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = orientation;
        }
        self
    }

    /// Read the authored eventplot orientation without preparing the plot.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.event_orientation_spec()
    }

    /// Set the fixed style tick length fraction (`[0, 1]`), used when `line_lengths` is not set.
    #[must_use]
    pub fn length(mut self, length: impl Into<Option<crate::theme::RelativeSpacing>>) -> Self {
        self.description.payload_mut().event_length = length.into();
        self
    }

    /// Read the explicit fixed style tick length fraction, or `None` when using the default.
    #[must_use]
    pub fn get_length(&self) -> Option<&crate::theme::RelativeSpacing> {
        self.description.event_length_spec()
    }

    /// Restore the default style tick length.
    #[must_use]
    pub fn clear_length(mut self) -> Self {
        self.description.payload_mut().event_length = None;
        self
    }
}

impl Plot<crate::kind::Dotplot> {
    /// Select the sample binning strategy (`dotdensity` by default, or `histodot`).
    #[must_use]
    pub fn binning(mut self, spec: crate::plots::DotplotBinning) -> Self {
        let dotplot = &mut self.description.payload_mut().dotplot;
        dotplot.binning = spec;
        dotplot.explicit_binning = true;
        self
    }

    /// Read the configured sample binning specification.
    #[must_use]
    pub fn get_binning(&self) -> &crate::plots::DotplotBinning {
        &self.description.payload.dotplot.binning
    }

    /// Select which observed groups share a binning scope (`Group` by default).
    #[must_use]
    pub fn bin_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        let dotplot = &mut self.description.payload_mut().dotplot;
        dotplot.bin_scope = scope;
        dotplot.explicit_bin_scope = true;
        self
    }

    /// Read the configured binning scope.
    #[must_use]
    pub fn get_bin_scope(&self) -> &crate::stats::DistributionScope {
        &self.description.payload.dotplot.bin_scope
    }

    /// Select equal-probability quantile dot mode with `count` representative dots
    /// at `(i + 0.5) / count`. Mutually exclusive with explicit binning and supplied bins/quantiles.
    pub fn quantiles(mut self, count: usize) -> crate::Result<Self> {
        crate::input::dotplot::validate_quantile_count(count)?;
        if !matches!(
            self.description.input_ref(),
            PlotInput::Dotplot(crate::input::dotplot::DotplotInput::Samples { .. })
        ) {
            return Err(crate::Error::Data(
                "dotplot: quantiles(k) applies only to sample observations, not supplied bins or supplied quantiles"
                    .into(),
            ));
        }
        if self.description.payload.dotplot.explicit_binning {
            return Err(crate::Error::Data(
                "dotplot: quantiles(k) is mutually exclusive with explicit binning (dotdensity/histodot/bin_width)"
                    .into(),
            ));
        }
        if self.description.payload.dotplot.explicit_bin_scope {
            return Err(crate::Error::Data(
                "dotplot: quantiles(k) is mutually exclusive with bin_scope".into(),
            ));
        }
        self.description.payload_mut().dotplot.quantiles = Some(count);
        Ok(self)
    }

    /// Read the configured equal-probability quantile dot count, if in sample quantile mode.
    #[must_use]
    pub fn get_quantiles(&self) -> Option<usize> {
        self.description.payload.dotplot.quantiles
    }

    /// Select the stacking layout for equal-probability quantile dotplots (`Stack` by default).
    #[must_use]
    pub fn layout(mut self, layout: crate::plots::QuantileDotLayout) -> Self {
        let dotplot = &mut self.description.payload_mut().dotplot;
        dotplot.layout = layout;
        dotplot.explicit_layout = true;
        self
    }

    /// Read the configured quantile dot layout.
    #[must_use]
    pub fn get_layout(&self) -> crate::plots::QuantileDotLayout {
        self.description.payload.dotplot.layout
    }

    /// Select the stacking direction (`Up` by default).
    #[must_use]
    pub fn stack_direction(mut self, direction: crate::plots::StackDirection) -> Self {
        self.description.payload_mut().dotplot.stack_direction = direction;
        self
    }

    /// Read the configured stacking direction.
    #[must_use]
    pub fn get_stack_direction(&self) -> crate::plots::StackDirection {
        self.description.payload.dotplot.stack_direction
    }

    /// Set the positive finite dot diameter scale multiplier (default `1.0`).
    pub fn dot_size(mut self, size: f64) -> crate::Result<Self> {
        crate::input::dotplot::validate_positive_finite(size, "dotplot dot_size")?;
        self.description.payload_mut().dotplot.dot_size = size;
        Ok(self)
    }

    /// Read the configured dot diameter scale multiplier.
    #[must_use]
    pub fn get_dot_size(&self) -> f64 {
        self.description.payload.dotplot.dot_size
    }

    /// Set the positive finite vertical spacing ratio between stacked dots (default `1.0`).
    pub fn stack_ratio(mut self, ratio: f64) -> crate::Result<Self> {
        crate::input::dotplot::validate_positive_finite(ratio, "dotplot stack_ratio")?;
        self.description.payload_mut().dotplot.stack_ratio = ratio;
        Ok(self)
    }

    /// Read the configured stack spacing ratio.
    #[must_use]
    pub fn get_stack_ratio(&self) -> f64 {
        self.description.payload.dotplot.stack_ratio
    }

    /// Select the dotplot orientation (`Horizontal` by default: value on X, stack on Y).
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.description.payload_mut().dotplot.orientation = orientation;
        self
    }

    /// Read the configured dotplot orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.payload.dotplot.orientation
    }

    /// Bind exact integer frequencies (for binned or quantile dotplots) or nonnegative case mass weights
    /// (for equal-probability quantile dotplots; binned dotplots require exact nonnegative integer values).
    pub fn weights(
        mut self,
        values: impl Into<crate::stats::FitWeights>,
        kind: crate::stats::WeightKind,
    ) -> crate::Result<Self> {
        let rows = self.description.configured_source_rows()?.cloned();
        let quantile_mode = self.description.payload.dotplot.quantiles.is_some();
        let payload = self.description.payload_mut();
        let PlotInput::Dotplot(input) = std::sync::Arc::make_mut(&mut payload.input) else {
            unreachable!("dotplot input")
        };
        input.set_weights(Some((values.into(), kind)), rows.as_ref(), quantile_mode)?;
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }

    /// Clear bound sample weights, returning to unweighted observations.
    pub fn clear_weights(mut self) -> crate::Result<Self> {
        let payload = self.description.payload_mut();
        let PlotInput::Dotplot(input) = std::sync::Arc::make_mut(&mut payload.input) else {
            unreachable!("dotplot input")
        };
        input.set_weights(None, None, true)?;
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }

    /// Read bound sample weights, if any.
    #[must_use]
    pub fn get_weights(&self) -> Option<&crate::stats::FitWeights> {
        let PlotInput::Dotplot(input) = self.description.input_ref() else {
            return None;
        };
        input.weights()
    }

    /// Interpretation of the bound sample weights, if any.
    #[must_use]
    pub fn get_weight_kind(&self) -> Option<crate::stats::WeightKind> {
        self.get_weights()
            .map(crate::stats::FitWeights::sample_kind)
    }
}

impl Plot<crate::kind::CalendarHeatmap> {
    /// Set the starting weekday for each year's Gregorian calendar grid (`Monday` or `Sunday`).
    #[must_use]
    pub fn week_start(mut self, week_start: crate::spec::WeekStart) -> Self {
        self.description.payload_mut().calendar_week_start = week_start;
        self
    }

    /// Borrow the configured starting weekday (default: `WeekStart::Monday`).
    #[must_use]
    pub fn get_week_start(&self) -> crate::spec::WeekStart {
        self.description.calendar_week_start_spec()
    }

    /// Reset the starting weekday to `WeekStart::Monday`.
    #[must_use]
    pub fn clear_week_start(mut self) -> Self {
        self.description.payload_mut().calendar_week_start = crate::spec::WeekStart::default();
        self
    }

    /// Enable or disable stepped Gregorian month-boundary lines along cell edges (default: `true`).
    #[must_use]
    pub fn month_borders(mut self, enabled: bool) -> Self {
        self.description.payload_mut().calendar_month_borders = enabled;
        self
    }

    /// Whether stepped month borders are enabled.
    #[must_use]
    pub fn get_month_borders(&self) -> bool {
        self.description.calendar_month_borders_spec()
    }

    /// Reset month borders to the default (`true`).
    #[must_use]
    pub fn clear_month_borders(mut self) -> Self {
        self.description.payload_mut().calendar_month_borders = true;
        self
    }

    /// Set the daily aggregation rule when multiple observations fall on the same date.
    ///
    /// Without an explicit rule, duplicate dates fail with `Error::Data`.
    #[must_use]
    pub fn aggregate(mut self, aggregate: crate::spec::CalendarAggregate) -> Self {
        self.description.payload_mut().calendar_aggregate = Some(aggregate);
        self
    }

    /// Borrow the configured daily aggregation rule.
    #[must_use]
    pub fn get_aggregate(&self) -> Option<crate::spec::CalendarAggregate> {
        self.description.calendar_aggregate_spec()
    }

    /// Clear daily aggregation so duplicate dates are rejected.
    #[must_use]
    pub fn clear_aggregate(mut self) -> Self {
        self.description.payload_mut().calendar_aggregate = None;
        self
    }

    /// Set the timezone used to resolve `TimeValues` (instants) into local Gregorian calendar dates.
    #[must_use]
    pub fn timezone(mut self, timezone: crate::data::TimeZone) -> Self {
        self.description.payload_mut().calendar_timezone = Some(timezone);
        self
    }

    /// Borrow the configured timezone override.
    #[must_use]
    pub fn get_timezone(&self) -> Option<&crate::data::TimeZone> {
        self.description.calendar_timezone_spec()
    }

    /// Clear the timezone override (falls back to `TimeValues::default_display_zone()`).
    #[must_use]
    pub fn clear_timezone(mut self) -> Self {
        self.description.payload_mut().calendar_timezone = None;
        self
    }

    /// Set the BCP-47 locale used to format localized Gregorian month and weekday labels.
    pub fn locale(mut self, locale: impl Into<String>) -> crate::Result<Self> {
        let locale = locale.into();
        let normalized = crate::coordinates::time::concise::validate_bcp47_locale(&locale)?;
        self.description.payload_mut().calendar_locale = Some(normalized);
        Ok(self)
    }

    /// Borrow the configured BCP-47 locale tag, if any.
    #[must_use]
    pub fn get_locale(&self) -> Option<&str> {
        self.description.calendar_locale_spec()
    }

    /// Clear the locale override (reverts to default English Gregorian labels).
    #[must_use]
    pub fn clear_locale(mut self) -> Self {
        self.description.payload_mut().calendar_locale = None;
        self
    }

    /// Enable or disable per-cell numeric value labels (`ElementRole::DataLabel`, default: `false`).
    #[must_use]
    pub fn show_values(mut self, enabled: bool) -> Self {
        self.description.payload_mut().calendar_show_values = enabled;
        self
    }

    /// Whether per-cell numeric value labels are enabled.
    #[must_use]
    pub fn get_show_values(&self) -> bool {
        self.description.calendar_show_values_spec()
    }

    /// Reset per-cell numeric value labels to the default (`false`).
    #[must_use]
    pub fn clear_show_values(mut self) -> Self {
        self.description.payload_mut().calendar_show_values = false;
        self
    }
}

impl Plot<crate::kind::Timeline> {
    /// Bind categorical lane identities (`DataRole::Lane`), mutually exclusive with `lane_extent`.
    pub fn lane(mut self, lanes: CategoryValues) -> crate::Result<Self> {
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        let PlotInput::Timeline {
            start,
            lanes: slot,
            lane_extent,
            overlap,
            ..
        } = input
        else {
            unreachable!("Timeline marker guarantees Timeline input");
        };
        crate::input::timeline::validate_lane_placement(
            start.len(),
            Some(&lanes),
            lane_extent.as_ref(),
            *overlap,
        )?;
        *slot = Some(lanes);
        Ok(self)
    }

    /// Clear the optional categorical lane column, returning to a single implicit lane.
    #[must_use]
    pub fn clear_lane(mut self) -> Self {
        if let PlotInput::Timeline { lanes, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *lanes = None;
        }
        self
    }

    /// Bind paired per-entity vertical lower bounds and positive full heights
    /// (`DataRole::LaneLower` and `DataRole::LaneHeight`), mutually exclusive with
    /// categorical `.lane(...)` and `TimelineOverlap::Pack`.
    pub fn lane_extent(
        mut self,
        lane_lower: impl Into<crate::input::AxisValues>,
        lane_height: impl Into<crate::input::AxisValues>,
    ) -> crate::Result<Self> {
        let extent = crate::input::timeline::TimelineLaneExtent {
            lower: lane_lower.into(),
            height: lane_height.into(),
        };
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        let PlotInput::Timeline {
            start,
            lanes,
            lane_extent,
            overlap,
            ..
        } = input
        else {
            unreachable!("Timeline marker guarantees Timeline input");
        };
        crate::input::timeline::validate_lane_placement(
            start.len(),
            lanes.as_ref(),
            Some(&extent),
            *overlap,
        )?;
        *lane_extent = Some(extent);
        Ok(self)
    }

    /// Clear per-entity `lane_lower`/`lane_height`, returning to categorical lane placement.
    #[must_use]
    pub fn clear_lane_extent(mut self) -> Self {
        if let PlotInput::Timeline { lane_extent, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *lane_extent = None;
        }
        self
    }

    /// Select categorical overlap placement (`TimelineOverlap::Overlay` by default, or `Pack`).
    ///
    /// Packing applies only to categorical lanes and is rejected during preflight if paired with
    /// per-entity `lane_extent`.
    #[must_use]
    pub fn overlap(mut self, overlap: crate::plots::TimelineOverlap) -> Self {
        if let PlotInput::Timeline {
            overlap: current, ..
        } = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = overlap;
        }
        self
    }

    /// Read the authored timeline overlap policy without preparing the plot.
    #[must_use]
    pub fn get_overlap(&self) -> crate::plots::TimelineOverlap {
        self.description.timeline_overlap_spec()
    }

    /// Restore the default `TimelineOverlap::Overlay` placement policy.
    #[must_use]
    pub fn clear_overlap(self) -> Self {
        self.overlap(crate::plots::TimelineOverlap::Overlay)
    }
}

impl Plot<crate::kind::Upset> {
    /// Attach nonnegative observation weights to an indicator-mode UpSet plot.
    ///
    /// Preserves the weights' physical unit in `EulerResult::region_mass`. Rejected
    /// for supplied counts or supplied mass.
    pub fn weights(mut self, weights: NumericValues) -> crate::Result<Self> {
        {
            let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
            if let PlotInput::Upset {
                membership,
                weights: slot,
                ..
            } = input
            {
                if membership.kind() != crate::data::SetMembershipKind::Indicators {
                    return Err(crate::Error::Data(
                        "upset.weights() is only valid for indicator-mode SetMembership; supplied counts and mass cannot attach observation weights".into(),
                    ));
                }
                let expected = membership.observation_count().unwrap_or(0);
                if weights.len() != expected {
                    return Err(crate::Error::Data(
                        format!(
                            "upset.weights() length {} does not match {expected} indicator observations",
                            weights.len()
                        )
                        .into(),
                    ));
                }
                *slot = Some(weights);
            }
        }
        self.description.renew_role(DataRole::Weights);
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Borrow the authored indicator weights, when present.
    #[must_use]
    pub fn get_weights(&self) -> Option<&NumericValues> {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { weights, .. } => weights.as_ref(),
            _ => None,
        }
    }

    /// Borrow the authored [`crate::data::SetMembership`] declaration.
    #[must_use]
    pub fn get_set_membership(&self) -> Option<&crate::data::SetMembership> {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { membership, .. } => Some(membership),
            _ => None,
        }
    }

    /// Select exclusive (default) or inclusive intersection display semantics.
    pub fn intersection_mode(
        mut self,
        mode: crate::plots::IntersectionMode,
    ) -> crate::Result<Self> {
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.intersection_mode = mode;
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Read the authored intersection display mode.
    #[must_use]
    pub fn get_intersection_mode(&self) -> crate::plots::IntersectionMode {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { spec, .. } => spec.intersection_mode,
            _ => crate::plots::IntersectionMode::Exclusive,
        }
    }

    /// Select ordering of intersections (`Cardinality`, `Degree`, or `Input`).
    pub fn sort_by(mut self, sort: crate::plots::IntersectionSort) -> crate::Result<Self> {
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.sort_by = sort;
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Read the authored intersection sort rule.
    #[must_use]
    pub fn get_sort_by(&self) -> crate::plots::IntersectionSort {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { spec, .. } => spec.sort_by,
            _ => crate::plots::IntersectionSort::Cardinality,
        }
    }

    /// Filter displayed intersections to those with count/mass at least `threshold`.
    /// Does not alter full set totals, union, or population.
    pub fn min_intersection(
        mut self,
        threshold: impl Into<crate::plots::SetThreshold>,
    ) -> crate::Result<Self> {
        let threshold = threshold.into();
        threshold.validate()?;
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.min_intersection = Some(threshold);
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Clear any `min_intersection` display filter.
    pub fn clear_min_intersection(mut self) -> crate::Result<Self> {
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.min_intersection = None;
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Read the authored `min_intersection` display filter, when set.
    #[must_use]
    pub fn get_min_intersection(&self) -> Option<&crate::plots::SetThreshold> {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { spec, .. } => spec.min_intersection.as_ref(),
            _ => None,
        }
    }

    /// Limit the number of displayed intersections (must be positive, or `None` for unlimited).
    /// Does not alter full set totals, union, or population.
    pub fn max_intersections(mut self, limit: Option<usize>) -> crate::Result<Self> {
        if limit == Some(0) {
            return Err(crate::Error::Data(
                "upset.max_intersections() must be positive (at least 1)".into(),
            ));
        }
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.max_intersections = limit;
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Read the authored `max_intersections` display cap.
    #[must_use]
    pub fn get_max_intersections(&self) -> Option<usize> {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { spec, .. } => spec.max_intersections,
            _ => None,
        }
    }

    /// Show or hide the empty/outside (`()`) combination (default `false`).
    ///
    /// Rejected during preparation when the outside total is unknown (inclusive
    /// supplied counts/mass without an explicit `()` population entry).
    pub fn include_outside(mut self, include: bool) -> crate::Result<Self> {
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.include_outside = include;
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Read whether the outside (`()`) combination is included.
    #[must_use]
    pub fn get_include_outside(&self) -> bool {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { spec, .. } => spec.include_outside,
            _ => false,
        }
    }

    /// Show or hide zero-valued non-empty set combinations (default `false`).
    pub fn include_empty_subsets(mut self, include: bool) -> crate::Result<Self> {
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.include_empty_subsets = include;
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Read whether zero-valued non-empty subsets are materialized for display.
    #[must_use]
    pub fn get_include_empty_subsets(&self) -> bool {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { spec, .. } => spec.include_empty_subsets,
            _ => false,
        }
    }

    /// Configure how null boolean indicators (and null weights) are handled.
    pub fn missing(mut self, policy: crate::plots::SetMissingPolicy) -> crate::Result<Self> {
        if let PlotInput::Upset { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.missing = policy;
        }
        self.description.refresh_upset_attributes()?;
        Ok(self)
    }

    /// Read the authored null-handling policy.
    #[must_use]
    pub fn get_missing(&self) -> crate::plots::SetMissingPolicy {
        match self.description.payload.input.as_ref() {
            PlotInput::Upset { spec, .. } => spec.missing,
            _ => crate::plots::SetMissingPolicy::Reject,
        }
    }

    /// Mount an attribute sub-panel aligned with the displayed intersections.
    ///
    /// For indicator-mode inputs, `draw` may be a [`crate::data::PanelDraw`]
    /// function or recipe receiving `s.category("intersection")` and any attached
    /// attribute columns, or an independent [`Plot`]. For supplied counts/mass,
    /// projected callbacks/recipes are rejected (counts cannot be expanded into
    /// fake individuals); pass an independent [`Plot`] instead.
    pub fn attribute_panel(mut self, draw: impl crate::data::IntoPanelDraw) -> crate::Result<Self> {
        self.description.validate_mapping()?;
        let index = self.description.payload.upset_attributes.len();
        let panel = crate::plots::upset::mount::UpsetAttributePanel::bind(
            &self.description,
            index,
            draw.into_panel_draw(),
        )?;
        self.description.payload_mut().upset_attributes.push(panel);
        Ok(self)
    }

    /// Borrow the mounted attribute panel draw declarations in attachment order.
    #[must_use]
    pub fn attribute_panels(&self) -> Vec<&crate::data::PanelDraw> {
        self.description
            .payload
            .upset_attributes
            .iter()
            .map(|p| &p.binding.draw)
            .collect()
    }

    /// Borrow the underlying [`crate::data::SetMembership`] input.
    #[must_use]
    pub fn membership(&self) -> &crate::data::SetMembership {
        let crate::input::PlotInput::Upset { membership, .. } =
            self.description.payload.input.as_ref()
        else {
            unreachable!("Upset plot always stores Upset input");
        };
        membership
    }

    /// Snapshot an independently owned mounted attribute sub-panel without rerunning its draw.
    pub fn get_panel(&self, panel: &crate::layout::PanelPath) -> crate::Result<Plot> {
        let mounted = self
            .description
            .mounted_upset_attribute(panel)
            .ok_or_else(|| {
                crate::Error::Data(format!("no mounted UpSet attribute panel at {panel:?}").into())
            })?;
        Ok(Plot {
            description: mounted.child.clone(),
            marker: std::marker::PhantomData,
        })
    }
}

impl Plot<crate::kind::DataEllipse> {
    /// Bind nonnegative weights to the original paired observations.
    #[must_use]
    pub fn weights(mut self, values: crate::NumericValues) -> Self {
        if let PlotInput::EllipseSamples { weights, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *weights = Some(values);
        }
        self.description.renew_role(DataRole::Weights);
        self
    }
}
impl Plot<crate::kind::CovarianceEllipse> {
    /// Bind nonnegative reliability weights to paired samples.
    #[must_use]
    pub fn weights(mut self, values: crate::NumericValues) -> Self {
        match std::sync::Arc::make_mut(&mut self.description.payload_mut().input) {
            PlotInput::EllipseSamples { weights, .. }
            | PlotInput::SuppliedEllipse { weights, .. } => *weights = Some(values),
            _ => unreachable!(),
        }
        self.description.renew_role(DataRole::Weights);
        self
    }
}

impl Plot<crate::kind::Ohlc> {
    /// Select the OHLC mark style (`OhlcStyle::Candle` by default, or `OhlcStyle::Ticks`).
    #[must_use]
    pub fn style(mut self, style: crate::plots::OhlcStyle) -> Self {
        if let PlotInput::Ohlc { style: current, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = style;
        }
        self
    }

    /// Read the authored OHLC style without preparing the plot.
    #[must_use]
    pub fn get_style(&self) -> crate::plots::OhlcStyle {
        self.description.ohlc_style_spec()
    }

    /// Restore the default `OhlcStyle::Candle` representation.
    #[must_use]
    pub fn clear_style(self) -> Self {
        self.style(crate::plots::OhlcStyle::Candle)
    }

    /// Set the full entity width in original data units, exact duration, or CSS pixels.
    #[must_use]
    pub fn bar_width(mut self, width: impl Into<Option<crate::plots::MarkWidth>>) -> Self {
        self.description.payload_mut().bar_width = width.into();
        self
    }

    /// Read the authored OHLC bar width declaration without preparing the plot.
    #[must_use]
    pub fn get_bar_width(&self) -> Option<&crate::plots::MarkWidth> {
        self.description.bar_width_spec()
    }

    /// Restore automatic local positive-spacing bar width.
    #[must_use]
    pub fn clear_bar_width(mut self) -> Self {
        self.description.payload_mut().bar_width = None;
        self
    }
}

impl Plot<crate::kind::Indicator> {
    /// Attach an explicit scalar reference and delta calculation mode (`Absolute` or `Relative`).
    #[must_use]
    pub fn delta(
        mut self,
        reference: impl Into<crate::plots::IndicatorScalar>,
        kind: crate::plots::Delta,
    ) -> Self {
        match std::sync::Arc::make_mut(&mut self.description.payload_mut().input) {
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::Value {
                reference: ref_slot,
                delta: delta_slot,
                ..
            }) => {
                *ref_slot = Some(crate::input::indicator::IndicatorSource::Scalar(
                    reference.into(),
                ));
                *delta_slot = Some(kind);
            }
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::DeltaValue {
                invalid_delta_edit,
                ..
            }) => {
                *invalid_delta_edit = true;
            }
            _ => {}
        }
        self.description.renew_role(DataRole::Reference);
        self.description
            .renew_domain(DomainSlot::IndicatorReference);
        self
    }

    /// Select a delta calculation mode (`Absolute` or `Relative`) without changing the reference.
    ///
    /// When no explicit reference is attached, this preparation uses the current
    /// preparation's resolved primary value as its reference (never any previous render or frame).
    #[must_use]
    pub fn delta_kind(mut self, kind: crate::plots::Delta) -> Self {
        match std::sync::Arc::make_mut(&mut self.description.payload_mut().input) {
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::Value {
                delta: delta_slot,
                ..
            }) => {
                *delta_slot = Some(kind);
            }
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::DeltaValue {
                invalid_delta_edit,
                ..
            }) => {
                *invalid_delta_edit = true;
            }
            _ => {}
        }
        self
    }

    /// Attach a numeric reference column with an explicit [`crate::plots::IndicatorReduction`]
    /// and delta calculation mode.
    #[must_use]
    pub fn delta_values(
        mut self,
        reference: NumericValues,
        reduction: crate::plots::IndicatorReduction,
        kind: crate::plots::Delta,
    ) -> Self {
        match std::sync::Arc::make_mut(&mut self.description.payload_mut().input) {
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::Value {
                reference: ref_slot,
                delta: delta_slot,
                ..
            }) => {
                *ref_slot = Some(crate::input::indicator::IndicatorSource::NumericColumn {
                    values: reference,
                    reduction,
                });
                *delta_slot = Some(kind);
            }
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::DeltaValue {
                invalid_delta_edit,
                ..
            }) => {
                *invalid_delta_edit = true;
            }
            _ => {}
        }
        self.description.renew_role(DataRole::Reference);
        self.description
            .renew_domain(DomainSlot::IndicatorReference);
        self
    }

    /// Attach an exact integer reference column with an explicit
    /// [`crate::plots::IndicatorReduction`] and delta calculation mode.
    #[must_use]
    pub fn delta_integers(
        mut self,
        reference: crate::data::IntegerValues,
        reduction: crate::plots::IndicatorReduction,
        kind: crate::plots::Delta,
    ) -> Self {
        match std::sync::Arc::make_mut(&mut self.description.payload_mut().input) {
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::Value {
                reference: ref_slot,
                delta: delta_slot,
                ..
            }) => {
                *ref_slot = Some(crate::input::indicator::IndicatorSource::IntegerColumn {
                    values: reference,
                    reduction,
                });
                *delta_slot = Some(kind);
            }
            PlotInput::Indicator(crate::input::indicator::IndicatorInput::DeltaValue {
                invalid_delta_edit,
                ..
            }) => {
                *invalid_delta_edit = true;
            }
            _ => {}
        }
        self.description.renew_role(DataRole::Reference);
        self.description
            .renew_domain(DomainSlot::IndicatorReference);
        self
    }

    /// Remove any explicit reference while retaining the selected delta mode.
    #[must_use]
    pub fn clear_reference(mut self) -> Self {
        if let PlotInput::Indicator(crate::input::indicator::IndicatorInput::Value {
            reference,
            ..
        }) = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *reference = None;
        }
        self.description.payload_mut().indicator.reference_unit = None;
        self.description.renew_role(DataRole::Reference);
        self.description
            .renew_domain(DomainSlot::IndicatorReference);
        self
    }

    /// Remove the delta mode and any explicit reference from a primary-value indicator.
    #[must_use]
    pub fn clear_delta(mut self) -> Self {
        if let PlotInput::Indicator(crate::input::indicator::IndicatorInput::Value {
            reference,
            delta,
            ..
        }) = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *reference = None;
            *delta = None;
        }
        self.description.payload_mut().indicator.reference_unit = None;
        self.description.renew_role(DataRole::Reference);
        self.description
            .renew_domain(DomainSlot::IndicatorReference);
        self
    }

    /// Declare or verify the physical unit of the indicator value (or supplied delta).
    pub fn unit(mut self, unit: impl crate::units::IntoUnit) -> crate::Result<Self> {
        let unit = unit.into_unit()?;
        self.description.payload_mut().indicator.unit = Some(unit);
        Ok(self)
    }

    /// Clear the plot-level source unit declaration.
    #[must_use]
    pub fn clear_unit(mut self) -> Self {
        self.description.payload_mut().indicator.unit = None;
        self
    }

    /// Declare or verify the physical unit of an explicit reference.
    pub fn reference_unit(mut self, unit: impl crate::units::IntoUnit) -> crate::Result<Self> {
        let unit = unit.into_unit()?;
        self.description.payload_mut().indicator.reference_unit = Some(unit);
        Ok(self)
    }

    /// Clear the plot-level reference unit declaration.
    #[must_use]
    pub fn clear_reference_unit(mut self) -> Self {
        self.description.payload_mut().indicator.reference_unit = None;
        self
    }

    /// Select a fixed or automatic display target unit for this indicator.
    pub fn target_unit(mut self, target: impl crate::units::IntoUnitTarget) -> crate::Result<Self> {
        let target = target.into_unit_target()?;
        self.description.payload_mut().indicator.target_unit = Some(target);
        Ok(self)
    }

    /// Clear any display target unit, keeping the source unit.
    #[must_use]
    pub fn clear_target_unit(mut self) -> Self {
        self.description.payload_mut().indicator.target_unit = None;
        self
    }

    /// Set or clear the numeric formatter for `ElementRole::IndicatorNumber`.
    #[must_use]
    pub fn number_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::INDICATOR_NUMBER, format.into())
    }

    /// Set or clear the numeric formatter for `ElementRole::IndicatorDelta`.
    #[must_use]
    pub fn delta_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::INDICATOR_DELTA, format.into())
    }

    /// Inspect the active delta calculation mode, if any.
    #[must_use]
    pub fn get_delta_kind(&self) -> Option<crate::plots::Delta> {
        self.description
            .indicator_input()
            .and_then(crate::input::indicator::IndicatorInput::delta_kind)
    }

    /// Inspect the plot-level source unit declaration, if set.
    #[must_use]
    pub fn get_unit(&self) -> Option<&crate::units::Unit> {
        self.description.indicator_spec().unit.as_ref()
    }

    /// Inspect the plot-level reference unit declaration, if set.
    #[must_use]
    pub fn get_reference_unit(&self) -> Option<&crate::units::Unit> {
        self.description.indicator_spec().reference_unit.as_ref()
    }

    /// Inspect the configured display target unit, if set.
    #[must_use]
    pub fn get_target_unit(&self) -> Option<&crate::units::UnitTarget> {
        self.description.indicator_spec().target_unit.as_ref()
    }

    /// Inspect the explicit primary-value numeric formatter, if set.
    #[must_use]
    pub fn get_number_format(&self) -> Option<&NumericFormat> {
        self.description
            .indicator_number_format_spec()
            .map(std::sync::Arc::as_ref)
    }

    /// Inspect the explicit delta numeric formatter, if set.
    #[must_use]
    pub fn get_delta_format(&self) -> Option<&NumericFormat> {
        self.description
            .indicator_delta_format_spec()
            .map(std::sync::Arc::as_ref)
    }

    /// Inspect the explicit column reduction on the primary value, if sourced from a column.
    #[must_use]
    pub fn get_value_reduction(&self) -> Option<&crate::plots::IndicatorReduction> {
        match self.description.indicator_input()? {
            crate::input::indicator::IndicatorInput::Value { value, .. } => value.reduction(),
            crate::input::indicator::IndicatorInput::DeltaValue { .. } => None,
        }
    }

    /// Inspect the explicit column reduction on the reference, if sourced from a column.
    #[must_use]
    pub fn get_reference_reduction(&self) -> Option<&crate::plots::IndicatorReduction> {
        match self.description.indicator_input()? {
            crate::input::indicator::IndicatorInput::Value {
                reference: Some(reference),
                ..
            } => reference.reduction(),
            _ => None,
        }
    }
}

impl Plot<crate::kind::Coefficient> {
    /// Set the scientific reference/null line.
    #[must_use]
    pub fn reference_line(mut self, value: f64) -> Self {
        self.description.payload_mut().coefficient_reference_line = Some(value);
        self
    }
}

impl Plot<crate::kind::Interaction> {
    /// Set whether connectors are drawn between category estimates.
    #[must_use]
    pub fn connectors(mut self, visible: bool) -> Self {
        self.description.set_interaction_connectors(visible);
        self
    }

    /// Set exactly one typed point-and-connector style per interaction group.
    #[must_use]
    pub fn styles(mut self, styles: impl IntoIterator<Item = InteractionStyle>) -> Self {
        self.description.payload_mut().interaction_styles = Some(styles.into_iter().collect());
        self
    }
}

impl Plot<crate::kind::Waffle> {
    /// Set the number of grid rows.
    pub fn rows(mut self, rows: usize) -> crate::Result<Self> {
        crate::input::waffle::check_dimension(rows)?;
        self.description.payload_mut().waffle.rows = Some(rows);
        Ok(self)
    }
    /// Set the number of grid columns.
    pub fn columns(mut self, columns: usize) -> crate::Result<Self> {
        crate::input::waffle::check_dimension(columns)?;
        self.description.payload_mut().waffle.columns = Some(columns);
        Ok(self)
    }
    /// Supply a fixed grid. Without a unit value, mass fills this capacity.
    pub fn grid(self, rows: usize, columns: usize) -> crate::Result<Self> {
        crate::input::waffle::capacity(rows, columns)?;
        self.rows(rows)?.columns(columns)
    }
    /// Declare mass per block in the supplied mass column's unit.
    pub fn unit_value(mut self, value: f64) -> crate::Result<Self> {
        if !value.is_finite() || value <= 0. {
            return Err(crate::Error::Data(
                "waffle: unit_value must be finite and positive".into(),
            ));
        }
        let crate::input::PlotInput::Waffle(crate::plots::WaffleInput::Mass { mass, .. }) =
            self.description.input_ref()
        else {
            return Err(crate::Error::Data(
                "waffle: unit_value requires mass".into(),
            ));
        };
        let unit = mass.get_unit().cloned();
        let spec = &mut self.description.payload_mut().waffle;
        spec.unit_value = Some(value);
        spec.unit = unit;
        Ok(self)
    }
    /// Select mass apportionment policy.
    #[must_use]
    pub fn rounding(mut self, rule: crate::plots::WaffleRounding) -> Self {
        let spec = &mut self.description.payload_mut().waffle;
        spec.rounding = rule;
        spec.explicit_rounding = true;
        self
    }
    /// Select traversal order.
    #[must_use]
    pub fn order(mut self, order: crate::plots::WaffleOrder) -> Self {
        self.description.payload_mut().waffle.order = order;
        self
    }
    /// Select the first corner.
    #[must_use]
    pub fn start(mut self, start: crate::plots::WaffleStart) -> Self {
        self.description.payload_mut().waffle.start = start;
        self
    }
    /// Fraction of the grid pitch reserved for space between cells.
    pub fn gap(mut self, gap: f64) -> crate::Result<Self> {
        if !(0.0..1.0).contains(&gap) {
            return Err(crate::Error::Data("waffle: gap must be in [0,1)".into()));
        }
        self.description.payload_mut().waffle.gap = gap;
        Ok(self)
    }
}
impl Plot<crate::kind::Waterfall> {
    /// Set a uniform scalar baseline for all waterfall groups.
    #[must_use]
    pub fn base(mut self, value: f64) -> Self {
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        if let crate::input::PlotInput::Waterfall { input } = input {
            match input {
                crate::input::WaterfallInput::Deltas { base, .. } => *base = value,
                crate::input::WaterfallInput::Stages { base, .. } => {
                    *base = crate::input::WaterfallBase::Scalar(value);
                }
            }
        }
        self.description.renew_role(DataRole::Baseline);
        self
    }

    /// Bind a per-row real baseline column for staged waterfall plots.
    ///
    /// Every row belonging to the same series group (within a panel) must share one
    /// unique finite baseline; different groups may carry different baselines.
    #[must_use]
    pub fn base_values(mut self, values: NumericValues) -> Self {
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        if let crate::input::PlotInput::Waterfall {
            input: crate::input::WaterfallInput::Stages { base, .. },
        } = input
        {
            *base = crate::input::WaterfallBase::Column(values);
        } else {
            self.description.payload_mut().waterfall_invalid_base_column = true;
        }
        self.description.renew_role(DataRole::Baseline);
        self
    }

    /// Attach the original bound column provenance for staged waterfall measures.
    #[doc(hidden)]
    #[must_use]
    pub fn with_measure_source(mut self, source: CategoryValues) -> Self {
        let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
        if let crate::input::PlotInput::Waterfall {
            input: crate::input::WaterfallInput::Stages { measure_source, .. },
        } = input
        {
            *measure_source = Some(source);
        }
        self
    }

    /// Show or hide connector lines between consecutive stages of each series.
    #[must_use]
    pub fn connectors(mut self, visible: bool) -> Self {
        self.description.payload_mut().waterfall_display.connectors = Some(visible);
        self
    }

    /// Show or hide extra terminal total annotations and reference lines.
    ///
    /// Legacy `waterfall(category, delta, base)` defaults to `true`; staged
    /// `waterfall_stages(...)` defaults to `false`.
    #[must_use]
    pub fn terminal_total(mut self, visible: bool) -> Self {
        self.description
            .payload_mut()
            .waterfall_display
            .terminal_total = Some(visible);
        self
    }

    /// Show or hide explicit direction cues on waterfall bars.
    ///
    /// Single-series waterfalls default to `true`; multi-series staged waterfalls
    /// encode series in bar color and default direction cues to `false`.
    #[must_use]
    pub fn direction_cues(mut self, visible: bool) -> Self {
        self.description
            .payload_mut()
            .waterfall_display
            .direction_cues = Some(visible);
        self
    }

    /// Whether connector lines are shown.
    #[must_use]
    pub fn get_connectors(&self) -> bool {
        self.description.waterfall_connectors()
    }

    /// Whether extra terminal total annotations and reference lines are shown.
    #[must_use]
    pub fn get_terminal_total(&self) -> bool {
        self.description.waterfall_terminal_total()
    }

    /// Whether explicit direction cues are shown.
    #[must_use]
    pub fn get_direction_cues(&self) -> bool {
        self.description.waterfall_direction_cues()
    }

    /// Replace numeric presentation for window-eligible base and terminal totals.
    /// Verbatim names from [`Self::total_labels`] join the formatted number with one space.
    /// ```compile_fail
    /// use lichtung_plot::{kind, NumericFormat, Plot};
    /// fn unsupported(plot: Plot<kind::HorizontalBar>, format: NumericFormat) {
    ///     let _ = plot.total_format(format);
    /// }
    /// ```
    #[must_use]
    pub fn total_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::TOTAL, format.into())
    }

    /// Set caller-owned labels for base and terminal annotations.
    #[must_use]
    pub fn total_labels(mut self, labels: WaterfallLabels) -> Self {
        self.description.payload_mut().waterfall_labels = Some(labels);
        self
    }
}

impl Plot<crate::kind::StageFunnel> {
    /// Select the geometric stage encoding (`Width` by default, or `Area`).
    #[must_use]
    pub fn encoding(mut self, encoding: crate::plots::StageFunnelEncoding) -> Self {
        self.description.payload_mut().stage_funnel_display.encoding = encoding;
        self
    }

    /// Return the configured geometric stage encoding.
    #[must_use]
    pub fn get_encoding(&self) -> crate::plots::StageFunnelEncoding {
        self.description.stage_funnel_encoding()
    }

    /// Show or hide connector bridges between adjacent stages of each series.
    #[must_use]
    pub fn connectors(mut self, visible: bool) -> Self {
        self.description
            .payload_mut()
            .stage_funnel_display
            .connectors = visible;
        self
    }

    /// Whether connector bridges between adjacent stages are shown.
    #[must_use]
    pub fn get_connectors(&self) -> bool {
        self.description.stage_funnel_connectors()
    }

    /// Show or hide stage quantity labels.
    #[must_use]
    pub fn show_values(mut self, visible: bool) -> Self {
        self.description
            .payload_mut()
            .stage_funnel_display
            .show_values = visible;
        self
    }

    /// Whether stage quantity labels are shown.
    #[must_use]
    pub fn get_show_values(&self) -> bool {
        self.description.stage_funnel_show_values()
    }

    /// Select per-series percentage denominators to display on stage labels.
    ///
    /// Duplicates are removed while preserving first-seen order; passing an empty
    /// sequence disables percentage labels.
    #[must_use]
    pub fn percent_labels(
        mut self,
        denominators: impl IntoIterator<Item = crate::plots::StageFunnelDenominator>,
    ) -> Self {
        let mut unique = Vec::new();
        for denom in denominators {
            if !unique.contains(&denom) {
                unique.push(denom);
            }
        }
        self.description
            .payload_mut()
            .stage_funnel_display
            .percent_labels = unique;
        self
    }

    /// Return the configured per-series percentage denominators for stage labels.
    #[must_use]
    pub fn get_percent_labels(&self) -> &[crate::plots::StageFunnelDenominator] {
        self.description.stage_funnel_percent_labels()
    }

    /// Replace numeric presentation for stage funnel quantity labels.
    #[must_use]
    pub fn value_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::STAGE_VALUE, format.into())
    }

    /// Replace numeric presentation for stage funnel percentage labels.
    #[must_use]
    pub fn percent_format(self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.with_numeric_format(NumericTarget::STAGE_PERCENT, format.into())
    }
}

fn set_axis_limits(
    axis: &mut crate::layout::AuthoredAxisSpec,
    min: crate::coordinates::AxisBound,
    max: crate::coordinates::AxisBound,
) {
    use crate::coordinates::{time::TemporalWindow, AxisValue};
    if min.1.is_some() || max.1.is_some() || axis.units.is_some() {
        let state = axis.units_mut();
        state.window = [min.1, max.1];
        state.captured.window = state.equivalency;
    }
    axis.window = None;
    axis.temporal_window = None;
    axis.window_type_error = None;
    match (min.0, max.0) {
        (AxisValue::Numeric(lo), AxisValue::Numeric(hi)) => {
            axis.window = Some(crate::layout::RawWindow::from_pair((lo, hi)));
        }
        (AxisValue::Date(lo), AxisValue::Date(hi)) => {
            axis.temporal_window = Some(TemporalWindow::Date(lo, hi));
        }
        (AxisValue::Instant(lo), AxisValue::Instant(hi)) => {
            axis.temporal_window = Some(TemporalWindow::Instant(lo, hi));
        }
        (AxisValue::Duration(lo), AxisValue::Duration(hi)) => {
            axis.temporal_window = Some(TemporalWindow::Duration(lo, hi));
        }
        (lo, hi) => {
            axis.window_type_error = Some(format!(
                "axis limits must have matching types; got {} and {}",
                lo.type_name(),
                hi.type_name()
            ));
        }
    }
}

pub(super) fn set_axis_ticks<P: Into<crate::coordinates::AxisValue>>(
    axis: &mut crate::layout::AuthoredAxisSpec,
    ticks: Vec<impl Into<(P, crate::Text)>>,
) {
    crate::coordinates::MajorTicks::exact(ticks).apply_to(axis);
}

fn axis_generation(axis: &crate::layout::AuthoredAxisSpec) -> AxisTickPolicy {
    match &axis.time_generation {
        Some(time) => AxisTickPolicy::Time(time.clone()),
        None => AxisTickPolicy::Numeric(axis.generation.clone()),
    }
}

fn set_axis_generation(axis: &mut crate::layout::AuthoredAxisSpec, policy: AxisTickPolicy) {
    if let Some(units) = &mut axis.units {
        units.generation = None;
        units.captured.generation = None;
    }
    match policy {
        AxisTickPolicy::Numeric(generation) => {
            axis.generation = generation;
            axis.time_generation = None;
        }
        AxisTickPolicy::Time(time) => {
            axis.generation = crate::coordinates::TickGeneration::automatic();
            axis.time_generation = Some(time);
        }
    }
}

macro_rules! stack_normalization {
    ($kind:ident) => {
        impl Plot<crate::kind::$kind> {
            /// Set the stack normalization.
            #[must_use]
            pub fn normalization(mut self, value: crate::plots::StackNorm) -> Self {
                self.description.stack.normalization = value;
                self
            }
            /// Declared stack normalization.
            pub fn get_normalization(&self) -> crate::plots::StackNorm {
                self.description.stack.normalization
            }
        }
    };
}
stack_normalization!(Stackplot);
stack_normalization!(StackedBar);
stack_normalization!(StackedHorizontalBar);

impl Plot<crate::kind::Stackplot> {
    /// Set the stack alignment.
    #[must_use]
    pub fn alignment(mut self, value: crate::plots::StackAlignment) -> Self {
        self.description.stack.alignment = value;
        self
    }
    /// Declared stack alignment.
    pub fn get_alignment(&self) -> crate::plots::StackAlignment {
        self.description.stack.alignment
    }
    /// Set the stack baseline.
    #[must_use]
    pub fn baseline(mut self, value: crate::plots::StackBaseline) -> Self {
        self.description.stack.baseline = value;
        self
    }
    /// Declared stack baseline.
    pub fn get_baseline(&self) -> crate::plots::StackBaseline {
        self.description.stack.baseline
    }
}

impl Plot<crate::kind::Horizon> {
    /// Set a constant scalar or per-observation baseline on the value axis (default constant `0.0`).
    #[must_use]
    pub fn baseline(mut self, baseline: impl Into<Option<crate::plots::Baseline>>) -> Self {
        self.description.payload_mut().bar_baseline = baseline.into();
        self.description.capture_area_baseline_pending();
        self.description.renew_role(DataRole::Baseline);
        self
    }

    /// Read the authored baseline declaration without preparing the plot.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&crate::plots::Baseline> {
        self.description.bar_baseline_spec()
    }

    /// Restore the default constant zero baseline.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.description.payload_mut().bar_baseline = None;
        self.description.renew_role(DataRole::Baseline);
        self
    }

    /// Choose how adjacent observations are joined along the predictor axis (default `Linear`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: crate::plots::FillInterpolate) -> Self {
        self.description.payload_mut().fill_interpolate = interpolate;
        self
    }

    /// Read the authored interpolation rule without preparing the plot.
    #[must_use]
    pub fn get_interpolate(&self) -> crate::plots::FillInterpolate {
        self.description.fill_interpolate_spec()
    }

    /// Number of equal layers per sign.
    pub fn bands(mut self, count: usize) -> crate::Result<Self> {
        self.description.payload_mut().horizon.bands = count;
        self.description.payload.horizon.validate()?;
        self.description.prune_horizon_levels(false);
        Ok(self)
    }
    /// Read the requested number of layers per sign.
    #[must_use]
    pub fn get_bands(&self) -> usize {
        self.description.payload.horizon.bands
    }
    /// Fix the width in differences of the current value unit.
    pub fn band_width(mut self, width: f64) -> crate::Result<Self> {
        let unit = self.description.area_configuration_unit().cloned();
        let spec = &mut self.description.payload_mut().horizon;
        let reset = spec
            .unit
            .as_ref()
            .zip(unit.as_ref())
            .is_some_and(|(a, b)| !a.same_representation(b))
            || spec.unit.is_some() != unit.is_some();
        spec.width = Some(width);
        spec.unit = unit;
        spec.validate()?;
        self.description.prune_horizon_levels(reset);
        Ok(self)
    }
    /// Restore common automatic training over all observations.
    #[must_use]
    pub fn clear_band_width(mut self) -> Self {
        let spec = &mut self.description.payload_mut().horizon;
        spec.width = None;
        spec.unit = None;
        self.description.prune_horizon_levels(true);
        self
    }
    /// Authored width, absent for automatic training.
    #[must_use]
    pub fn get_band_width(&self) -> Option<f64> {
        self.description.payload.horizon.width
    }
    /// Choose the displayed side for negative deviations.
    #[must_use]
    pub fn negative(mut self, mode: crate::plots::HorizonNegative) -> Self {
        self.description.payload_mut().horizon.negative = mode;
        self
    }
    /// Negative side policy.
    #[must_use]
    pub fn get_negative(&self) -> crate::plots::HorizonNegative {
        self.description.payload.horizon.negative
    }
    /// Allow and indicate deviations beyond the supplied coverage.
    #[must_use]
    pub fn saturate(mut self, allow: bool) -> Self {
        self.description.payload_mut().horizon.saturate = allow;
        self
    }
    /// Whether saturation is permitted.
    #[must_use]
    pub fn get_saturate(&self) -> bool {
        self.description.payload.horizon.saturate
    }
}
impl Plot<crate::kind::Area> {
    /// Set a constant scalar or per-observation baseline on the value axis (default constant `0.0`).
    #[must_use]
    pub fn baseline(mut self, baseline: impl Into<Option<crate::plots::Baseline>>) -> Self {
        self.description.payload_mut().bar_baseline = baseline.into();
        self.description.capture_area_baseline_pending();
        self.description.renew_role(DataRole::Baseline);
        self
    }

    /// Read the authored baseline declaration without preparing the plot.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&crate::plots::Baseline> {
        self.description.bar_baseline_spec()
    }

    /// Restore the default constant zero baseline.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.description.payload_mut().bar_baseline = None;
        self.description.renew_role(DataRole::Baseline);
        self
    }

    /// Choose how adjacent observations are joined along the predictor axis (default `Linear`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: crate::plots::FillInterpolate) -> Self {
        self.description.payload_mut().fill_interpolate = interpolate;
        self
    }

    /// Read the authored interpolation rule without preparing the plot.
    #[must_use]
    pub fn get_interpolate(&self) -> crate::plots::FillInterpolate {
        self.description.fill_interpolate_spec()
    }

    /// Select vertical (default) or horizontal display orientation without altering data roles.
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.description.payload_mut().fill_orientation = orientation;
        self.description.capture_area_baseline_pending();
        self
    }

    /// Read the authored display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.fill_orientation_spec()
    }
}

impl Plot<crate::kind::Ribbon> {
    /// Bind an observation-aligned boolean mask selecting active adjacent spans (no zero-crossing extrapolation).
    #[must_use]
    pub fn where_true(mut self, mask: impl Into<Option<BooleanValues>>) -> Self {
        if let PlotInput::Ribbon { mask: current, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = mask.into();
        }
        self.description.renew_role(DataRole::Where);
        self
    }

    /// Borrow the authored boolean mask, if set.
    #[must_use]
    pub fn get_where(&self) -> Option<&BooleanValues> {
        match self.description.input_ref() {
            PlotInput::Ribbon { mask, .. } => mask.as_ref(),
            _ => None,
        }
    }

    /// Clear any boolean mask, filling all valid adjacent spans.
    #[must_use]
    pub fn clear_where(self) -> Self {
        self.where_true(None)
    }

    /// Choose how adjacent observations are joined along the predictor axis (default `Linear`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: crate::plots::FillInterpolate) -> Self {
        self.description.payload_mut().fill_interpolate = interpolate;
        self
    }

    /// Read the authored interpolation rule without preparing the plot.
    #[must_use]
    pub fn get_interpolate(&self) -> crate::plots::FillInterpolate {
        self.description.fill_interpolate_spec()
    }

    /// Select vertical (default) or horizontal display orientation without altering data roles.
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.description.payload_mut().fill_orientation = orientation;
        self
    }

    /// Read the authored display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.fill_orientation_spec()
    }
}

impl Plot<crate::kind::FillBetween> {
    /// Select a fill condition (`Above`, `Below`, or `Mask`), or `None` to fill all valid regions.
    #[must_use]
    pub fn condition(mut self, condition: impl Into<Option<crate::plots::FillCondition>>) -> Self {
        if let PlotInput::FillBetween {
            condition: current, ..
        } = std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            *current = condition.into();
        }
        self.description.renew_role(DataRole::Where);
        self
    }

    /// Borrow the authored fill condition, if any (`None` means fill everywhere both curves are valid).
    #[must_use]
    pub fn get_condition(&self) -> Option<&crate::plots::FillCondition> {
        match self.description.input_ref() {
            PlotInput::FillBetween { condition, .. } => condition.as_ref(),
            _ => None,
        }
    }

    /// Clear any fill condition, returning to filling all valid regions between `first` and `second`.
    #[must_use]
    pub fn clear_condition(self) -> Self {
        self.condition(None)
    }

    /// Bind an observation-aligned boolean mask (`FillCondition::Mask`), or `None` to clear.
    #[must_use]
    pub fn where_true(self, mask: impl Into<Option<BooleanValues>>) -> Self {
        self.condition(mask.into().map(crate::plots::FillCondition::Mask))
    }

    /// Borrow the bound boolean mask when `FillCondition::Mask` is active.
    #[must_use]
    pub fn get_where(&self) -> Option<&BooleanValues> {
        self.get_condition()
            .and_then(crate::plots::FillCondition::mask)
    }

    /// Choose how adjacent observations are joined along the predictor axis (default `Linear`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: crate::plots::FillInterpolate) -> Self {
        self.description.payload_mut().fill_interpolate = interpolate;
        self
    }

    /// Read the authored interpolation rule without preparing the plot.
    #[must_use]
    pub fn get_interpolate(&self) -> crate::plots::FillInterpolate {
        self.description.fill_interpolate_spec()
    }

    /// Select vertical (default) or horizontal display orientation without altering data roles.
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.description.payload_mut().fill_orientation = orientation;
        self
    }

    /// Read the authored display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.fill_orientation_spec()
    }
}

impl Plot<crate::kind::Violin> {
    /// Select whether violins are painted mirrored, on one center-spined half, or split across series.
    #[must_use]
    pub fn side(mut self, side: crate::plots::ViolinSide) -> Self {
        self.description.payload_mut().violin.side = side;
        self
    }

    /// Inspect the declared violin side mode.
    #[must_use]
    pub fn get_side(&self) -> &crate::plots::ViolinSide {
        &self.description.payload.violin.side
    }

    /// Select the inner summary or observation representation drawn inside each violin.
    #[must_use]
    pub fn inner(mut self, inner: crate::plots::ViolinInner) -> Self {
        self.description.payload_mut().violin.inner = inner;
        self
    }

    /// Inspect the declared inner representation.
    #[must_use]
    pub fn get_inner(&self) -> crate::plots::ViolinInner {
        self.description.payload.violin.inner
    }

    /// Select how profile widths are scaled across the comparison set (`width`, `area`, or `count`).
    #[must_use]
    pub fn normalization(mut self, normalization: crate::plots::ViolinNormalization) -> Self {
        self.description.payload_mut().violin.normalization = normalization;
        self
    }

    /// Inspect the declared profile width normalization rule.
    #[must_use]
    pub fn get_normalization(&self) -> crate::plots::ViolinNormalization {
        self.description.payload.violin.normalization
    }

    /// Select the comparison scope for `area` and `count` normalization (defaults to `panel`).
    #[must_use]
    pub fn profile_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.description.payload_mut().violin.profile_scope = scope;
        self
    }

    /// Inspect the declared profile comparison scope.
    #[must_use]
    pub fn get_profile_scope(&self) -> &crate::stats::DistributionScope {
        &self.description.payload.violin.profile_scope
    }

    /// Select the evaluation grid scope for sampled violin KDEs (defaults to `panel`).
    #[must_use]
    pub fn grid_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.description.payload_mut().violin.grid_scope = Some(scope);
        self
    }

    /// Inspect the declared KDE evaluation grid scope.
    #[must_use]
    pub fn get_grid_scope(&self) -> &crate::stats::DistributionScope {
        self.description.payload.violin.effective_grid_scope()
    }

    /// Set the fractional gap inside each allocated subslot in `[0, 1)`.
    pub fn gap(mut self, gap: f64) -> crate::Result<Self> {
        if !gap.is_finite() || !(0.0..1.0).contains(&gap) {
            return Err(crate::Error::Data(
                format!("violin gap must be finite and in [0, 1); got {gap}").into(),
            ));
        }
        self.description.payload_mut().violin.gap = gap;
        Ok(self)
    }

    /// Inspect the declared fractional subslot gap.
    #[must_use]
    pub fn get_gap(&self) -> f64 {
        self.description.payload.violin.gap
    }

    /// Select vertical (categories on x) or horizontal (categories on y) violin orientation.
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.description.payload_mut().violin.orientation = orientation;
        self
    }

    /// Inspect the declared violin orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.description.payload.violin.orientation
    }

    /// Set an explicit full series order used for slot allocation and split alternation.
    pub fn series_order(
        mut self,
        order: impl IntoIterator<Item = impl Into<String>>,
    ) -> crate::Result<Self> {
        let mut levels = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for level in order {
            let level = level.into();
            if !seen.insert(level.clone()) {
                return Err(crate::Error::Data(
                    format!("violin series_order: duplicate series level {level:?}").into(),
                ));
            }
            levels.push(level);
        }
        if levels.is_empty() {
            return Err(crate::Error::Data(
                "violin series_order requires at least one level".into(),
            ));
        }
        self.description.payload_mut().violin.series_order = Some(levels);
        Ok(self)
    }

    /// Clear an explicit series order and restore first-seen order.
    #[must_use]
    pub fn clear_series_order(mut self) -> Self {
        self.description.payload_mut().violin.series_order = None;
        self
    }

    /// Inspect the explicit series order, if any.
    #[must_use]
    pub fn get_series_order(&self) -> Option<&[String]> {
        self.description.payload.violin.series_order.as_deref()
    }

    /// Toggle drawing an independent mean cue per violin.
    #[must_use]
    pub fn show_means(mut self, enabled: bool) -> Self {
        self.description.payload_mut().violin.show_means = enabled;
        self
    }

    /// Inspect whether independent mean cues are enabled.
    #[must_use]
    pub fn get_show_means(&self) -> bool {
        self.description.payload.violin.show_means
    }

    /// Toggle drawing independent extrema cues (min/max) per violin.
    #[must_use]
    pub fn show_extrema(mut self, enabled: bool) -> Self {
        self.description.payload_mut().violin.show_extrema = enabled;
        self
    }

    /// Inspect whether independent extrema cues are enabled.
    #[must_use]
    pub fn get_show_extrema(&self) -> bool {
        self.description.payload.violin.show_extrema
    }

    /// Toggle drawing an independent median cue per violin.
    #[must_use]
    pub fn show_medians(mut self, enabled: bool) -> Self {
        self.description.payload_mut().violin.show_medians = enabled;
        self
    }

    /// Inspect whether independent median cues are enabled.
    #[must_use]
    pub fn get_show_medians(&self) -> bool {
        self.description.payload.violin.show_medians
    }

    /// Set arbitrary quantile probabilities in `[0, 1]` to draw across each violin profile.
    pub fn quantiles(
        mut self,
        probabilities: impl IntoIterator<Item = f64>,
    ) -> crate::Result<Self> {
        let probs = crate::spec::ViolinSpec::quantile_levels(probabilities)?;
        self.description.payload_mut().violin.quantiles = probs;
        Ok(self)
    }

    /// Inspect the declared quantile probabilities.
    #[must_use]
    pub fn get_quantiles(&self) -> &[f64] {
        &self.description.payload.violin.quantiles
    }

    /// Borrow the caller-supplied density profiles when constructed via [`Plot::violin_curves`].
    #[must_use]
    pub fn get_profiles(&self) -> Option<&crate::plots::DensityProfiles> {
        self.description.violin_curves_input()
    }

    /// Replace the caller-supplied density profiles on a curves violin plot.
    pub fn with_profiles(mut self, profiles: crate::plots::DensityProfiles) -> crate::Result<Self> {
        if self.description.violin_curves_input().is_none() {
            return Err(crate::Error::Data(
                "violin: with_profiles requires a supplied-curves violin plot".into(),
            ));
        }
        self.description.payload_mut().input =
            std::sync::Arc::new(crate::input::PlotInput::violin_curves(profiles));
        Ok(self)
    }
}

impl Plot<crate::kind::Ridgeline> {
    /// Set the vertical overlap fraction between adjacent ridgeline baselines (`0 <= overlap < 1`).
    ///
    /// Preserves `baseline_spacing / peak_height == 1 - overlap` without altering densities,
    /// evaluation grids, normalization divisors, or observation counts.
    pub fn overlap(mut self, overlap: f64) -> crate::Result<Self> {
        let overlap = crate::spec::ridgeline::validate_overlap(overlap)?;
        self.description.payload_mut().ridgeline.overlap = overlap;
        Ok(self)
    }

    /// Inspect the declared vertical overlap fraction.
    #[must_use]
    pub fn get_overlap(&self) -> f64 {
        self.description.payload.ridgeline.overlap
    }

    /// Select profile height scaling (`area`, `width`, or `count`). Defaults to `area`.
    #[must_use]
    pub fn normalization(mut self, normalization: crate::plots::ViolinNormalization) -> Self {
        self.description.payload_mut().ridgeline.normalization = normalization;
        self
    }

    /// Inspect the declared ridgeline normalization mode.
    #[must_use]
    pub fn get_normalization(&self) -> crate::plots::ViolinNormalization {
        self.description.payload.ridgeline.normalization
    }

    /// Select the comparison scope for `area` and `count` normalization.
    #[must_use]
    pub fn profile_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.description.payload_mut().ridgeline.profile_scope = scope;
        self
    }

    /// Inspect the declared profile comparison scope.
    #[must_use]
    pub fn get_profile_scope(&self) -> &crate::stats::DistributionScope {
        &self.description.payload.ridgeline.profile_scope
    }

    /// Select the shared KDE evaluation-grid scope for sampled ridgeline plots.
    #[must_use]
    pub fn grid_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.description.payload_mut().ridgeline.grid_scope = Some(scope);
        self
    }

    /// Clear an explicit `grid_scope` and restore the default panel-shared KDE grid.
    #[must_use]
    pub fn clear_grid_scope(mut self) -> Self {
        self.description.payload_mut().ridgeline.grid_scope = None;
        self
    }

    /// Inspect the explicitly configured `grid_scope`, if any.
    #[must_use]
    pub fn get_grid_scope(&self) -> Option<&crate::stats::DistributionScope> {
        self.description.payload.ridgeline.grid_scope.as_ref()
    }

    /// Set an explicit full series order used for color and rendering order.
    pub fn series_order(
        mut self,
        order: impl IntoIterator<Item = impl Into<String>>,
    ) -> crate::Result<Self> {
        let mut levels = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for level in order {
            let level = level.into();
            if !seen.insert(level.clone()) {
                return Err(crate::Error::Data(
                    format!("ridgeline series_order: duplicate series level {level:?}").into(),
                ));
            }
            levels.push(level);
        }
        if levels.is_empty() {
            return Err(crate::Error::Data(
                "ridgeline series_order requires at least one level".into(),
            ));
        }
        self.description.payload_mut().ridgeline.series_order = Some(levels);
        Ok(self)
    }

    /// Clear an explicit series order and restore first-seen order.
    #[must_use]
    pub fn clear_series_order(mut self) -> Self {
        self.description.payload_mut().ridgeline.series_order = None;
        self
    }

    /// Inspect the explicit series order, if any.
    #[must_use]
    pub fn get_series_order(&self) -> Option<&[String]> {
        self.description.payload.ridgeline.series_order.as_deref()
    }

    /// Borrow the caller-supplied density profiles when constructed via [`Plot::ridgeline_curves`].
    #[must_use]
    pub fn get_profiles(&self) -> Option<&crate::plots::DensityProfiles> {
        self.description.ridgeline_curves_input()
    }

    /// Replace the caller-supplied density profiles on a curves ridgeline plot.
    pub fn with_profiles(mut self, profiles: crate::plots::DensityProfiles) -> crate::Result<Self> {
        if self.description.ridgeline_curves_input().is_none() {
            return Err(crate::Error::Data(
                "ridgeline: with_profiles requires a supplied-curves ridgeline plot".into(),
            ));
        }
        self.description.payload_mut().input =
            std::sync::Arc::new(crate::input::PlotInput::ridgeline_curves(profiles));
        Ok(self)
    }
}

impl Plot<crate::kind::Boxplot> {
    /// Select the sample quartile estimation algorithm.
    #[must_use]
    pub fn quartile_method(mut self, method: crate::plots::QuartileMethod) -> Self {
        self.description.payload_mut().boxplot.quartile_method = Some(method);
        self
    }

    /// Inspect the effective sample quartile estimation algorithm.
    #[must_use]
    pub fn get_quartile_method(&self) -> crate::plots::QuartileMethod {
        self.description.payload.boxplot.effective_quartile_method()
    }

    /// Configure the whisker extent policy for sampled boxplots.
    pub fn whiskers(mut self, whiskers: crate::plots::BoxWhiskers) -> crate::Result<Self> {
        whiskers.validate()?;
        self.description.payload_mut().boxplot.whiskers = Some(whiskers);
        Ok(self)
    }

    /// Inspect the effective whisker extent policy.
    #[must_use]
    pub fn get_whiskers(&self) -> crate::plots::BoxWhiskers {
        self.description.payload.boxplot.effective_whiskers()
    }

    /// Extend observed IQR whiskers across the full data range when `IQR == 0`.
    #[must_use]
    pub fn auto_range(mut self, enabled: bool) -> Self {
        self.description.payload_mut().boxplot.auto_range = Some(enabled);
        self
    }

    /// Inspect whether zero-IQR `auto_range` is enabled.
    #[must_use]
    pub fn get_auto_range(&self) -> bool {
        self.description.payload.boxplot.effective_auto_range()
    }

    /// Configure the median confidence-interval notch policy.
    pub fn notch(mut self, notch: crate::plots::BoxNotch) -> crate::Result<Self> {
        notch.validate()?;
        self.description.payload_mut().boxplot.notch = Some(notch);
        Ok(self)
    }

    /// Inspect the effective notch policy.
    #[must_use]
    pub fn get_notch(&self) -> crate::plots::BoxNotch {
        self.description.payload.boxplot.notch.unwrap_or_else(|| {
            if self
                .description
                .boxplot_summary_input()
                .is_some_and(|s| s.get_notches().is_some())
            {
                crate::plots::BoxNotch::Supplied
            } else {
                crate::plots::BoxNotch::None
            }
        })
    }

    /// Toggle the independent group mean mark.
    #[must_use]
    pub fn show_means(mut self, show: bool) -> Self {
        self.description.payload_mut().boxplot.show_means = show;
        self
    }

    /// Inspect whether the independent group mean mark is enabled.
    #[must_use]
    pub fn get_show_means(&self) -> bool {
        self.description.payload.boxplot.show_means
    }

    /// Select whether the independent group mean mark is rendered as a point or a line.
    #[must_use]
    pub fn mean_style(mut self, style: crate::plots::BoxMeanStyle) -> Self {
        self.description.payload_mut().boxplot.mean_style = style;
        self
    }

    /// Inspect the independent group mean mark style.
    #[must_use]
    pub fn get_mean_style(&self) -> crate::plots::BoxMeanStyle {
        self.description.payload.boxplot.mean_style
    }

    /// Toggle display of outlier markers independently of `raw_overlay`.
    #[must_use]
    pub fn show_fliers(mut self, show: bool) -> Self {
        let fliers = &mut self.description.payload_mut().boxplot.fliers;
        if !show {
            *fliers = crate::plots::BoxFliers::None;
        } else if matches!(*fliers, crate::plots::BoxFliers::None) {
            *fliers = crate::plots::BoxFliers::All;
        }
        self
    }

    /// Inspect whether outlier markers are displayed.
    #[must_use]
    pub fn get_show_fliers(&self) -> bool {
        self.description.payload.boxplot.show_fliers()
    }

    /// Configure outlier display and severity classification.
    #[must_use]
    pub fn fliers(mut self, fliers: crate::plots::BoxFliers) -> Self {
        self.description.payload_mut().boxplot.fliers = fliers;
        self
    }

    /// Inspect the declared outlier display and severity classification mode.
    #[must_use]
    pub fn get_fliers(&self) -> crate::plots::BoxFliers {
        self.description.payload.boxplot.fliers
    }

    /// Borrow the caller-supplied box summary when constructed via [`Plot::boxplot_summary`].
    #[must_use]
    pub fn get_summary(&self) -> Option<&crate::plots::BoxSummary> {
        self.description.boxplot_summary_input()
    }

    /// Replace the caller-supplied box summary on a supplied-summary boxplot.
    pub fn with_summary(mut self, summary: crate::plots::BoxSummary) -> crate::Result<Self> {
        if self.description.boxplot_summary_input().is_none() {
            return Err(crate::Error::Data(
                "boxplot: with_summary requires a supplied-summary boxplot".into(),
            ));
        }
        self.description.payload_mut().input =
            std::sync::Arc::new(crate::input::PlotInput::boxplot_summary(summary));
        self.description
            .renew_domain(crate::data::DomainSlot::BoxSummary);
        self.description
            .renew_domain(crate::data::DomainSlot::BoxSummaryOutliers);
        Ok(self)
    }
}

impl Plot<crate::kind::Boxenplot> {
    /// Select the sample letter-value depth rule for sampled boxenplots.
    pub fn k_depth(mut self, k_depth: crate::plots::KDepth) -> crate::Result<Self> {
        k_depth.validate()?;
        self.description.payload_mut().boxenplot.k_depth = Some(k_depth);
        Ok(self)
    }

    /// Inspect the effective sample letter-value depth rule.
    #[must_use]
    pub fn get_k_depth(&self) -> crate::plots::KDepth {
        self.description.payload.boxenplot.effective_k_depth()
    }

    /// Select the nested box width scaling rule.
    #[must_use]
    pub fn width_method(mut self, method: crate::plots::BoxenWidthMethod) -> Self {
        self.description.payload_mut().boxenplot.width_method = method;
        self
    }

    /// Inspect the active nested box width scaling rule.
    #[must_use]
    pub fn get_width_method(&self) -> crate::plots::BoxenWidthMethod {
        self.description.payload.boxenplot.width_method
    }

    /// Show or hide outlier markers outside the outermost letter-value layer.
    #[must_use]
    pub fn show_fliers(mut self, show: bool) -> Self {
        self.description.payload_mut().boxenplot.show_fliers = show;
        self
    }

    /// Whether outlier markers are drawn outside the outermost letter-value layer.
    #[must_use]
    pub fn get_show_fliers(&self) -> bool {
        self.description.payload.boxenplot.show_fliers
    }

    /// Borrow the caller-supplied letter values when constructed via [`Plot::boxenplot_summary`].
    #[must_use]
    pub fn get_summary(&self) -> Option<&crate::plots::LetterValues> {
        self.description.boxenplot_summary_input()
    }

    /// Replace the caller-supplied letter values on a supplied-summary boxenplot.
    pub fn with_summary(mut self, summary: crate::plots::LetterValues) -> crate::Result<Self> {
        if self.description.boxenplot_summary_input().is_none() {
            return Err(crate::Error::Data(
                "boxenplot: with_summary requires a supplied-summary boxenplot".into(),
            ));
        }
        self.description.payload_mut().input =
            std::sync::Arc::new(crate::input::PlotInput::boxenplot_summary(summary));
        self.description.renew_role(crate::data::DataRole::Summary);
        self.description
            .renew_domain(crate::data::DomainSlot::LetterValueCenters);
        self.description
            .renew_domain(crate::data::DomainSlot::LetterValueLayers);
        self.description
            .renew_domain(crate::data::DomainSlot::LetterValueOutliers);
        Ok(self)
    }
}

impl Plot<crate::kind::Euler> {
    /// Attach nonnegative observation weights to an indicator-mode Euler plot.
    ///
    /// Preserves the weights' physical unit and switches the plot into mass mode
    /// (`intersection_mass`/`set_mass`/`population_mass`/`union_mass`). Rejected
    /// for supplied counts or supplied mass.
    pub fn weights(mut self, weights: NumericValues) -> crate::Result<Self> {
        {
            let input = std::sync::Arc::make_mut(&mut self.description.payload_mut().input);
            if let PlotInput::Euler {
                membership,
                weights: slot,
                ..
            } = input
            {
                if membership.kind() != crate::data::SetMembershipKind::Indicators {
                    return Err(crate::Error::Data(
                        "euler.weights() is only valid for indicator-mode SetMembership; supplied counts and mass cannot attach observation weights".into(),
                    ));
                }
                let expected = membership.observation_count().unwrap_or(0);
                if weights.len() != expected {
                    return Err(crate::Error::Data(
                        format!(
                            "euler.weights() length {} does not match {expected} indicator observations",
                            weights.len()
                        )
                        .into(),
                    ));
                }
                *slot = Some(weights);
            }
        }
        self.description.renew_role(DataRole::Weights);
        Ok(self)
    }

    /// Borrow the authored indicator weights, when present.
    #[must_use]
    pub fn get_weights(&self) -> Option<&NumericValues> {
        match self.description.payload.input.as_ref() {
            PlotInput::Euler { weights, .. } => weights.as_ref(),
            _ => None,
        }
    }

    /// Borrow the authored [`crate::data::SetMembership`] declaration.
    #[must_use]
    pub fn get_set_membership(&self) -> Option<&crate::data::SetMembership> {
        match self.description.payload.input.as_ref() {
            PlotInput::Euler { membership, .. } => Some(membership),
            _ => None,
        }
    }

    /// Configure how null boolean indicators (and null weights) are handled.
    pub fn missing(mut self, policy: crate::plots::SetMissingPolicy) -> crate::Result<Self> {
        if let PlotInput::Euler { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        {
            spec.missing = policy;
        }
        Ok(self)
    }

    /// Read the authored null-handling policy.
    #[must_use]
    pub fn get_missing(&self) -> crate::plots::SetMissingPolicy {
        match self.description.payload.input.as_ref() {
            PlotInput::Euler { spec, .. } => spec.missing,
            _ => crate::plots::SetMissingPolicy::Reject,
        }
    }

    fn euler_spec(&self) -> &crate::plots::euler::EulerSpec {
        let PlotInput::Euler { spec, .. } = self.description.payload.input.as_ref() else {
            unreachable!()
        };
        spec
    }
    fn euler_spec_mut(&mut self) -> &mut crate::plots::euler::EulerSpec {
        let PlotInput::Euler { spec, .. } =
            std::sync::Arc::make_mut(&mut self.description.payload_mut().input)
        else {
            unreachable!()
        };
        spec
    }
    /// Use supplied keyed polygon or analytic boundaries without fitting.
    pub fn boundaries(mut self, geometry: crate::elements::Geometry2D) -> crate::Result<Self> {
        crate::plots::euler::validate_keys(self.get_set_membership().expect("Euler"), &geometry)?;
        self.euler_spec_mut().boundaries = Some(geometry);
        self.description.renew_role(DataRole::Geometry);
        self.description
            .renew_domain(crate::data::DomainSlot::BoundaryKeys);
        Ok(self)
    }
    /// Original supplied boundaries. Fitted shapes are in the result.
    #[must_use]
    pub fn get_boundaries(&self) -> Option<&crate::elements::Geometry2D> {
        self.euler_spec().boundaries.as_ref()
    }
    /// Set the family of generated boundaries.
    #[must_use]
    pub fn shape(mut self, value: crate::plots::EulerShape) -> Self {
        self.euler_spec_mut().shape = value;
        self
    }
    /// Read the family of generated boundaries.
    #[must_use]
    pub fn get_shape(&self) -> crate::plots::EulerShape {
        self.euler_spec().shape
    }
    /// Set the area-fitting or schematic interpretation.
    #[must_use]
    pub fn mode(mut self, value: crate::plots::EulerMode) -> Self {
        self.euler_spec_mut().mode = value;
        self
    }
    /// Read the area-fitting or schematic interpretation.
    #[must_use]
    pub fn get_mode(&self) -> crate::plots::EulerMode {
        self.euler_spec().mode
    }
    /// Set the deterministic solver seed.
    #[must_use]
    pub fn seed(mut self, value: u64) -> Self {
        self.euler_spec_mut().seed = value;
        self
    }
    /// Read the deterministic solver seed.
    #[must_use]
    pub fn get_seed(&self) -> u64 {
        self.euler_spec().seed
    }
    /// Set the region quantity label visibility.
    #[must_use]
    pub fn region_labels(mut self, value: bool) -> Self {
        self.euler_spec_mut().region_labels = value;
        self
    }
    /// Read the region quantity label visibility.
    #[must_use]
    pub fn get_region_labels(&self) -> bool {
        self.euler_spec().region_labels
    }
    /// Set the permission to display a solution outside tolerance.
    #[must_use]
    pub fn allow_approximate(mut self, value: bool) -> Self {
        self.euler_spec_mut().allow_approximate = value;
        self
    }
    /// Read the permission to display a solution outside tolerance.
    #[must_use]
    pub fn get_allow_approximate(&self) -> bool {
        self.euler_spec().allow_approximate
    }
    /// Set the positive iteration budget.
    pub fn max_iterations(mut self, value: usize) -> crate::Result<Self> {
        if value == 0 {
            return Err(crate::Error::Data(
                "euler requires a positive iteration budget".into(),
            ));
        }
        self.euler_spec_mut().max_iterations = value;
        Ok(self)
    }
    /// Read the positive iteration budget.
    #[must_use]
    pub fn get_max_iterations(&self) -> usize {
        self.euler_spec().max_iterations
    }
    /// Set the positive finite tolerance on region share differences.
    pub fn area_tolerance(mut self, value: f64) -> crate::Result<Self> {
        if !value.is_finite() || value <= 0. {
            return Err(crate::Error::Data(
                "euler requires a positive finite tolerance on region share differences".into(),
            ));
        }
        self.euler_spec_mut().area_tolerance = value;
        Ok(self)
    }
    /// Read the positive finite tolerance on region share differences.
    #[must_use]
    pub fn get_area_tolerance(&self) -> f64 {
        self.euler_spec().area_tolerance
    }
}
