//! Root-owned categorical distribution semantics and selected display operands.

pub(crate) mod result;

use crate::data::PlotData;
use crate::decorations::legend::source::{FillRole, LineRole, PointRole};
use crate::decorations::legend::GuideSourceKey;
use crate::orchestrator::registration::{CategoricalBinding, CategoricalDomainSource};
use crate::render::backend::{Backend, FillStyle, LineStyle, Point2D, PointStyle};
use crate::theme::CategoryColors;
use crate::{plots::PlotKind, Error};

#[derive(Debug)]
pub(crate) enum PreparedDistribution {
    Boxplot(crate::plots::boxplot::PreparedBoxplot),
    Boxenplot(crate::plots::boxenplot::PreparedBoxenplot),
    Violin(crate::plots::violin::PreparedViolin),
    Supplied(crate::plots::violin::precomputed::PreparedRaincloud),
}

impl PreparedDistribution {
    pub(crate) fn positioned_groups(&self) -> Option<&[String]> {
        match self {
            Self::Boxplot(marks) => Some(&marks.sample.group_levels),
            Self::Boxenplot(marks) => Some(&marks.sample.group_levels),
            Self::Violin(marks) => Some(&marks.sample.group_levels),
            Self::Supplied(_) => None,
        }
    }
    pub(crate) fn projection_groups(
        &self,
    ) -> Option<(
        &[crate::plots::distribution_sample::DistributionGroup],
        &[String],
    )> {
        match self {
            Self::Boxplot(marks) => Some((&marks.sample.groups, &marks.sample.group_levels)),
            Self::Boxenplot(marks) => Some((&marks.sample.groups, &marks.sample.group_levels)),
            Self::Violin(marks) => Some((&marks.sample.groups, &marks.sample.group_levels)),
            Self::Supplied(_) => None,
        }
    }

    pub(crate) fn series_center(
        &self,
        chart: &crate::builder::PlotDescription,
        category: &str,
        series: &str,
    ) -> Result<f64, Error> {
        match self {
            Self::Violin(marks) if chart.kind() == PlotKind::Violin => {
                let profile = marks
                    .profiles
                    .iter()
                    .find(|p| {
                        p.category_label == category && p.series_label.as_deref() == Some(series)
                    })
                    .ok_or_else(|| {
                        Error::Data(
                            "annotation category-series pair is absent from the actual distribution"
                                .into(),
                        )
                    })?;
                let placement = crate::plots::violin::geometry::resolve_placement(chart)?;
                let body_width_override =
                    crate::elements::primary_emit::resolve_body_width_override(
                        chart,
                        crate::elements::ElementRole::ViolinBody,
                    );
                let slot = crate::plots::violin::geometry::compute_slot_geometry(
                    chart,
                    placement,
                    profile.x_index,
                    profile.series_label.as_deref(),
                    profile.full_series_index,
                    marks.sample.group_levels.len(),
                    profile.slot_series_index,
                    profile.slot_series_count,
                    body_width_override,
                );
                Ok(slot.center)
            }
            Self::Boxplot(marks) => {
                let sample = &marks.sample;
                let group = sample
                    .groups
                    .iter()
                    .find(|group| {
                        group.label == category && group.group_label.as_deref() == Some(series)
                    })
                    .ok_or_else(|| {
                        Error::Data(
                            "annotation category-series pair is absent from the actual distribution"
                                .into(),
                        )
                    })?;
                Ok(crate::plots::distribution_sample::center(
                    group,
                    sample.group_levels.len(),
                ))
            }
            Self::Boxenplot(marks) => {
                let sample = &marks.sample;
                let group = sample
                    .groups
                    .iter()
                    .find(|group| {
                        group.label == category && group.group_label.as_deref() == Some(series)
                    })
                    .ok_or_else(|| {
                        Error::Data(
                            "annotation category-series pair is absent from the actual distribution"
                                .into(),
                        )
                    })?;
                Ok(crate::plots::distribution_sample::center(
                    group,
                    sample.group_levels.len(),
                ))
            }
            Self::Violin(marks) => {
                let sample = &marks.sample;
                let group = sample
                    .groups
                    .iter()
                    .find(|group| {
                        group.label == category && group.group_label.as_deref() == Some(series)
                    })
                    .ok_or_else(|| {
                        Error::Data(
                            "annotation category-series pair is absent from the actual distribution"
                                .into(),
                        )
                    })?;
                Ok(crate::plots::distribution_sample::center(
                    group,
                    sample.group_levels.len(),
                ))
            }
            Self::Supplied(_) => Err(Error::Data(
                "supplied Raincloud has no positioned series domain".into(),
            )),
        }
    }
    pub(crate) fn alpha_guide(
        &self,
        chart: &crate::builder::PlotDescription,
        theme: &crate::theme::ResolvedTheme,
        guide: &mut crate::decorations::legend::alpha::AlphaGuideBuilder<'_>,
    ) -> crate::Result<()> {
        match self {
            Self::Boxplot(marks) => marks.alpha_guide(chart, theme, guide),
            Self::Boxenplot(marks) => marks.alpha_guide(chart, theme, guide),
            Self::Violin(marks) => marks.alpha_guide(chart, theme, guide),
            Self::Supplied(marks) => marks.alpha_guide(chart, theme, guide),
        }
    }

    pub(crate) fn resolved_colors(
        &self,
        chart: &crate::builder::PlotDescription,
        axes: &crate::orchestrator::registration::PreparedAxesOwner,
        binding: &CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        resources: &crate::font::canonical::OperationContext,
        facet_categories: bool,
    ) -> Result<std::sync::Arc<CategoryColors>, Error> {
        if binding.local_len() != 0 {
            return binding.resolve(binding.values(), theme, resources);
        }
        if matches!(
            binding.local,
            CategoricalDomainSource::DistributionFacetCategories
        ) && facet_categories
            && !matches!(self, Self::Supplied(_))
        {
            // A category keyed by its position must not be recolored when an
            // earlier observed category is absent from a particular facet.
            let column = chart.x_col().ok_or_else(|| {
                Error::Render("distribution category color source is missing".into())
            })?;
            let source = chart
                .data_column(column)
                .ok_or_else(|| Error::Data(format!("unknown semantic value {column:?}").into()))?;
            let crate::data::DataColumn::Category(values) = source else {
                return Err(Error::Data(
                    format!(
                        "distribution color domain: value {:?} must be categorical",
                        source.name()
                    )
                    .into(),
                ));
            };
            let raw =
                crate::data::strict_source_strings(values, None, "distribution color domain")?;
            let parent = crate::data::source::source_levels(&raw)?;
            return binding.resolve(parent.iter().map(String::as_str), theme, resources);
        }
        let keys = binding.axis_categories(axes).unwrap_or_else(|| {
            let cat_axis = usize::from(
                chart.kind() == PlotKind::Violin
                    && chart.violin_orientation() == crate::coordinates::Orientation::Horizontal,
            );
            &axes
                .groups(cat_axis)
                .expect("prepared distribution categories")
                .raw
        });
        let has_added = !chart.added_layers_spec().is_empty();
        binding.resolve(
            keys.iter()
                .map(String::as_str)
                .filter(|c| !has_added || binding.has_source_level(c)),
            theme,
            resources,
        )
    }

    pub(crate) fn primary_mark_count(&self) -> u128 {
        match self {
            Self::Boxplot(prepared) => prepared.sample.groups.len() as u128,
            Self::Boxenplot(prepared) => prepared.sample.groups.len() as u128,
            Self::Violin(prepared) => prepared.sample.groups.len() as u128,
            Self::Supplied(prepared) => prepared.primary_mark_count(),
        }
    }

    pub(crate) fn guide_entries(
        &self,
        chart: &crate::builder::PlotDescription,
        axes: &crate::orchestrator::registration::PreparedAxesOwner,
        binding: &CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,
        operation: &crate::font::canonical::OperationContext,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        // Guide construction used the without-facets base carrier. Its
        // canonical source may still own authored facets, but that is not the
        // color reader's original projection.
        let colors = self.resolved_colors(chart, axes, binding, theme, operation, false)?;
        self.guide_entries_with_colors(chart, binding, theme, &colors)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "dispatches guide entry roles across boxplot, violin, and raincloud families"
    )]
    pub(crate) fn guide_entries_with_colors(
        &self,
        chart: &crate::builder::PlotDescription,
        binding: &CategoricalBinding,
        theme: &crate::theme::ResolvedTheme,

        colors: &CategoryColors,
    ) -> Result<Vec<GuideSourceKey>, Error> {
        let (sample, boxplot) = match self {
            Self::Boxplot(prepared) => (&prepared.sample, true),
            Self::Boxenplot(prepared) => (&prepared.sample, true),
            Self::Violin(prepared) => (&prepared.sample, false),
            Self::Supplied(_) => {
                return crate::plots::violin::precomputed::guide_entries(
                    chart, binding, theme, colors,
                )
            }
        };
        let mut entries = Vec::new();
        crate::data::source::reserve_source(&mut entries, binding.local_len())?;
        if let Some((series_keys, group_levels)) = match self {
            Self::Boxplot(prepared) => Some((&prepared.series_keys, &prepared.sample.group_levels)),
            Self::Boxenplot(prepared) => {
                Some((&prepared.series_keys, &prepared.sample.group_levels))
            }
            _ => None,
        } {
            if !series_keys.is_empty() && series_keys.len() == group_levels.len() {
                let field_name = chart.hue_dimension_key().unwrap_or("series");
                let field = crate::data::category::RawField::new(field_name)?;
                for (key, label) in series_keys.iter().zip(group_levels) {
                    let color = if colors.index_of_key(key).is_some() {
                        colors.color_key(key)?
                    } else {
                        colors.color(label)?
                    };
                    let identity = crate::decorations::legend::GuideEntryIdentity::Category {
                        field: field.clone(),
                        value: crate::data::category::RawCategory::from_key(
                            crate::data::category::shared_text(label)?,
                            key.clone(),
                        ),
                    };
                    let entry = GuideSourceKey::hue_only(identity)?
                        .with_role_line(
                            theme
                                .marks
                                .get_strokes()
                                .get_summaries()
                                .get_summary()
                                .backend_style(),
                            LineRole::SummaryStroke,
                        )
                        .with_fill(
                            theme.marks.get_fills().get_bodies().get_box_body(),
                            color,
                            FillRole::BoxBody,
                        );
                    entries.push(entry);
                }
                return Ok(entries);
            }
        }
        if let Self::Violin(prepared) = self {
            if !prepared.series_keys.is_empty()
                && prepared.series_keys.len() == prepared.sample.group_levels.len()
            {
                let field_name = chart.hue_dimension_key().unwrap_or("series");
                let field = crate::data::category::RawField::new(field_name)?;
                for (key, label) in prepared
                    .series_keys
                    .iter()
                    .zip(&prepared.sample.group_levels)
                {
                    let color = if colors.index_of_key(key).is_some() {
                        colors.color_key(key)?
                    } else {
                        colors.color(label)?
                    };
                    let identity = crate::decorations::legend::GuideEntryIdentity::Category {
                        field: field.clone(),
                        value: crate::data::category::RawCategory::from_key(
                            crate::data::category::shared_text(label)?,
                            key.clone(),
                        ),
                    };
                    let entry = GuideSourceKey::hue_only(identity)?.with_fill(
                        theme.marks.get_fills().get_bodies().get_violin_body(),
                        color,
                        FillRole::ViolinBody,
                    );
                    entries.push(entry);
                }
                return Ok(entries);
            }
        }
        for label in sample.observed_hue_levels(binding.local_values()) {
            let color = colors.color(label)?;
            let key = GuideSourceKey::hue_only(chart.point_legend_identity(label)?)?;
            let key = if boxplot {
                key.with_role_line(
                    theme
                        .marks
                        .get_strokes()
                        .get_summaries()
                        .get_summary()
                        .backend_style(),
                    LineRole::SummaryStroke,
                )
                .with_fill(
                    theme.marks.get_fills().get_bodies().get_box_body(),
                    color,
                    FillRole::BoxBody,
                )
            } else {
                let key = key.with_fill(
                    theme.marks.get_fills().get_bodies().get_violin_body(),
                    color,
                    FillRole::ViolinBody,
                );
                if chart.kind() == PlotKind::Violin {
                    key
                } else {
                    key.with_point(
                        chart.legend_distribution_point_style(
                            theme,
                            theme.marks.get_points().get_mandatory_strip(),
                            color,
                        ),
                        PointRole::MandatoryStrip,
                    )
                }
            };
            entries.push(key);
        }
        Ok(entries)
    }

    pub(crate) fn observed_hue_levels<'a>(
        &'a self,
        hues: impl Iterator<Item = &'a str> + 'a,
    ) -> impl Iterator<Item = &'a str> {
        hues.filter(|hue| match self {
            Self::Boxplot(prepared) => prepared.sample.observes_hue(hue),
            Self::Boxenplot(prepared) => prepared.sample.observes_hue(hue),
            Self::Violin(prepared) => prepared.sample.observes_hue(hue),
            Self::Supplied(_) => true,
        })
    }
    pub(crate) fn new(
        chart: &crate::builder::PlotDescription,
        data: PlotData<'_, '_>,
        facet: Option<crate::data::FacetAxisSources<'_>>,
    ) -> Result<(Self, Vec<String>, Vec<String>), Error> {
        data.validate_row_source()?;
        let (prepared, categories, hues) = match chart.kind() {
            PlotKind::Boxplot => {
                let (marks, categories, hues) = crate::plots::boxplot::prepare(chart, data, facet)?;
                Ok((Self::Boxplot(marks), categories, hues))
            }
            PlotKind::Boxenplot => {
                let (marks, categories, hues) =
                    crate::plots::boxenplot::prepare(chart, data, facet)?;
                Ok((Self::Boxenplot(marks), categories, hues))
            }
            PlotKind::Raincloud if chart.raincloud_geometry_input().is_some() => {
                let (marks, categories, hues) = crate::plots::violin::precomputed::prepare(chart)?;
                Ok((Self::Supplied(marks), categories, hues))
            }
            PlotKind::Violin if chart.violin_curves_input().is_some() => {
                let profiles = chart
                    .violin_curves_input()
                    .expect("checked supplied violin curves");
                let (marks, categories, hues) =
                    crate::plots::violin::curves::prepare_curves(chart, profiles, data, facet)?;
                Ok((Self::Violin(marks), categories, hues))
            }
            PlotKind::Violin | PlotKind::Raincloud => {
                let (marks, categories, hues) = crate::plots::violin::prepare(chart, data, facet)?;
                Ok((Self::Violin(marks), categories, hues))
            }
            _ => Err(Error::Render(
                "categorical distribution preparation requires its family".into(),
            )),
        }?;
        let keys = if hues.is_empty() { &categories } else { &hues };
        chart.validate_categorical_colors(keys.iter().map(String::as_str))?;
        Ok((prepared, categories, hues))
    }

    pub(crate) const fn range(&self) -> (f64, f64) {
        match self {
            Self::Boxplot(marks) => marks.range,
            Self::Boxenplot(marks) => marks.range,
            Self::Violin(marks) => marks.support_range,
            Self::Supplied(marks) => marks.range,
        }
    }
}

pub(crate) fn retained(
    family: Option<crate::orchestrator::registration::FamilyRef<'_>>,
) -> Result<&PreparedDistribution, Error> {
    family
        .and_then(|family| match family {
            crate::orchestrator::registration::FamilyRef::Distribution { marks, .. } => Some(marks),
            _ => None,
        })
        .ok_or_else(|| {
            Error::Render(
                "categorical distribution measurement requires root-prepared semantics".into(),
            )
        })
}

/// Resolve the installed summary once per occurrence, shared by the
/// aggregate marks and the independently indexed outlier points.
pub(crate) fn picked_summary(
    context: &crate::spec::PlotMeasureContext<'_, '_>,
) -> crate::Result<Option<crate::data::DataValue>> {
    let registered = context.registered;
    if context.operation.pick_collector.is_none() || !registered.source.primary_present_spec() {
        return Ok(None);
    }
    let owner = crate::orchestrator::science::primary(registered, &registered.scope.panel_path())?;
    let inputs = registered.source.primary_layer_data(&owner.declaration());
    crate::data::select_value(&inputs, crate::data::DataRole::Summary.into()).map(Some)
}

#[derive(Debug)]
pub(crate) enum Mark {
    Polygon(Vec<Point2D>, FillStyle),
    Line(Vec<Point2D>, LineStyle),
    Scatter(Vec<Point2D>, PointStyle),
}

#[derive(Debug)]
pub(crate) struct DistributionPayload {
    member: Option<crate::elements::MemberKey>,
    aggregate: Option<std::sync::Arc<crate::data::SourceMembers>>,
    outlier_domain: Option<std::sync::Arc<crate::data::DataDomainInfo>>,
    clip: crate::layout::PixelRect,
    pub(crate) marks: Vec<Mark>,
    mark_tags: Vec<Option<crate::elements::primary_emit::PrimaryMarkTag>>,
    scatter_metas: Vec<Option<Vec<crate::elements::drawn_store::ScatterPointMeta>>>,
    pub(crate) domain_expansions: [Option<crate::layout::interior::DomainExpansion>; 2],
}

impl DistributionPayload {
    pub(crate) fn new(clip: crate::layout::PixelRect) -> Self {
        Self {
            clip,
            marks: Vec::new(),
            mark_tags: Vec::new(),
            member: None,
            aggregate: None,
            outlier_domain: None,
            scatter_metas: Vec::new(),
            domain_expansions: [None; 2],
        }
    }

    /// A series can occur in several categories. Its color and group selector
    /// stay shared, but each aggregate owns exactly one observed pair.
    pub(crate) fn aggregate(
        &mut self,
        chart: &crate::builder::PlotDescription,
        sources: Option<&crate::input::samples::SampleSources>,
        observations: &[crate::plots::distribution_sample::DistributionObservation],
    ) -> crate::Result<()> {
        let first = observations
            .first()
            .ok_or_else(|| Error::Render("missing distribution observation".into()))?;
        self.aggregate_key(chart, first.alpha.slot)?;
        self.aggregate = sources
            .map(|s| s.shared(observations.iter().map(|o| o.alpha.slot)))
            .transpose()?;
        Ok(())
    }

    fn aggregate_key(
        &mut self,
        chart: &crate::builder::PlotDescription,
        slot: usize,
    ) -> crate::Result<()> {
        let key = chart
            .distribution_aggregate_key(slot)
            .ok_or_else(|| Error::Render("missing distribution category or series".into()))?;
        self.member = Some(crate::elements::MemberKey::aggregate(key)?);
        Ok(())
    }

    pub(crate) fn supplied_aggregate(
        &mut self,
        chart: &crate::builder::PlotDescription,
        slot: usize,
        input: Option<&crate::data::DataValue>,
    ) -> crate::Result<()> {
        self.aggregate_key(chart, slot)?;
        if let Some(value) = input {
            let domain = value
                .info()
                .domains()
                .first()
                .ok_or_else(|| Error::Render("missing box summary domain".into()))?;
            self.aggregate = Some(crate::data::source::source_arc(
                crate::data::SourceMembers::from_domains(&[domain], [slot])?,
            )?);
        }
        Ok(())
    }

    pub(crate) fn outlier_domain(
        &mut self,
        domain: &crate::data::DataDomainInfo,
    ) -> crate::Result<()> {
        self.outlier_domain = Some(crate::data::source::source_arc(domain.clone())?);
        Ok(())
    }

    pub(crate) fn aggregate_point(
        &mut self,
        point: Point2D,
        style: PointStyle,
        tag: crate::elements::primary_emit::PrimaryMarkTag,
    ) -> crate::Result<()> {
        crate::data::source::reserve_source(&mut self.marks, 1)?;
        self.marks.push(Mark::Scatter(vec![point], style));
        self.mark_tags.push(Some(self.attach_group(tag)));
        self.scatter_metas.push(None);
        Ok(())
    }

    fn attach_group(
        &self,
        mut tag: crate::elements::primary_emit::PrimaryMarkTag,
    ) -> crate::elements::primary_emit::PrimaryMarkTag {
        if tag.row_slot.is_none() && tag.member_key.is_none() {
            tag.member_key.clone_from(&self.member);
        }
        if tag.row_slot.is_none() && tag.source_members.is_none() {
            tag.source_members.clone_from(&self.aggregate);
        }
        tag
    }

    pub(crate) fn polygon_tagged(
        &mut self,
        points: Vec<Point2D>,
        style: FillStyle,
        tag: crate::elements::primary_emit::PrimaryMarkTag,
    ) -> Result<(), Error> {
        crate::data::source::reserve_source(&mut self.marks, 1)?;
        self.marks.push(Mark::Polygon(points, style));
        self.mark_tags.push(Some(self.attach_group(tag)));
        self.scatter_metas.push(None);
        Ok(())
    }

    pub(crate) fn line_tagged(
        &mut self,
        points: &[Point2D],
        style: &LineStyle,
        tag: crate::elements::primary_emit::PrimaryMarkTag,
    ) -> Result<(), Error> {
        let points = crate::data::source::collect_source(points.iter().copied().map(Ok))?;
        crate::data::source::reserve_source(&mut self.marks, 1)?;
        self.marks.push(Mark::Line(points, style.clone()));
        self.mark_tags.push(Some(self.attach_group(tag)));
        self.scatter_metas.push(None);
        Ok(())
    }

    #[allow(
        clippy::needless_pass_by_value,
        reason = "ergonomic builder-style tag argument cloned per emitted point batch"
    )]
    pub(crate) fn scatter_tagged(
        &mut self,
        points: Vec<Point2D>,
        style: &PointStyle,
        alphas: impl ExactSizeIterator<Item = crate::alpha::marks::ObservationAlpha>,
        base_tag: crate::elements::primary_emit::PrimaryMarkTag,
        source_rows: Option<&crate::values::SourceRows>,
        _per_point: bool,
    ) -> Result<(), Error> {
        crate::alpha::marks::require_aligned_points(points.len(), alphas.len())?;
        let mut batches: Vec<(Vec<Point2D>, PointStyle)> = Vec::new();
        let mut metas: Vec<Vec<crate::elements::drawn_store::ScatterPointMeta>> = Vec::new();
        for (point, alpha) in points.into_iter().zip(alphas) {
            let row = alpha.slot;
            let rid = source_rows.and_then(|sr| sr.get(alpha.slot));
            let m = crate::elements::drawn_store::ScatterPointMeta::row(row, rid)
                .with_group(base_tag.group_key.clone())
                .with_member(base_tag.member_key.clone());
            let prev = batches.len();
            crate::alpha::marks::push_point(&mut batches, point, alpha.point(style.clone()))?;
            if batches.len() > prev {
                metas.push(vec![m]);
            } else if let Some(last) = metas.last_mut() {
                last.push(m);
            }
        }
        crate::data::source::reserve_source(&mut self.marks, batches.len())?;
        for ((pts, st), meta) in batches.into_iter().zip(metas) {
            self.marks.push(Mark::Scatter(pts, st));
            let mut tag = base_tag.clone();
            if tag.role == crate::elements::ElementRole::Outlier {
                tag.point_domain.clone_from(&self.outlier_domain);
            }
            self.mark_tags.push(Some(tag));
            self.scatter_metas.push(Some(meta));
        }
        Ok(())
    }

    #[allow(
        dead_code,
        reason = "untagged helper retained for callers without custom tag"
    )]
    pub(crate) fn polygon(&mut self, points: Vec<Point2D>, style: FillStyle) -> Result<(), Error> {
        crate::data::source::reserve_source(&mut self.marks, 1)?;
        self.marks.push(Mark::Polygon(points, style));
        self.mark_tags.push(None);
        self.scatter_metas.push(None);
        Ok(())
    }

    #[allow(
        dead_code,
        reason = "untagged helper retained for callers without custom tag"
    )]
    pub(crate) fn line(&mut self, points: &[Point2D], style: &LineStyle) -> Result<(), Error> {
        let points = crate::data::source::collect_source(points.iter().copied().map(Ok))?;
        crate::data::source::reserve_source(&mut self.marks, 1)?;
        self.marks.push(Mark::Line(points, style.clone()));
        self.mark_tags.push(None);
        self.scatter_metas.push(None);
        Ok(())
    }

    #[allow(
        dead_code,
        reason = "untagged helper retained for callers without custom tag"
    )]
    pub(crate) fn scatter(
        &mut self,
        points: Vec<Point2D>,
        style: &PointStyle,
        alphas: impl ExactSizeIterator<Item = crate::alpha::marks::ObservationAlpha>,
    ) -> Result<(), Error> {
        crate::alpha::marks::require_aligned_points(points.len(), alphas.len())?;
        let mut batches = Vec::new();
        for (point, alpha) in points.into_iter().zip(alphas) {
            crate::alpha::marks::push_point(&mut batches, point, alpha.point(style.clone()))?;
        }
        crate::data::source::reserve_source(&mut self.marks, batches.len())?;
        for (points, style) in batches {
            self.marks.push(Mark::Scatter(points, style));
            self.mark_tags.push(None);
            self.scatter_metas.push(None);
        }
        Ok(())
    }

    pub(crate) fn draw(&self, backend: &mut dyn Backend) -> Result<(), Error> {
        crate::render::backend::with_clip(backend, self.clip, |backend| {
            for (idx, mark) in self.marks.iter().enumerate() {
                let tag = self.mark_tags.get(idx).and_then(Option::as_ref);
                let meta = self.scatter_metas.get(idx).and_then(Option::as_ref);
                if let Some(t) = tag {
                    backend.begin_mark_tag(t);
                }
                let res = match mark {
                    Mark::Polygon(points, style) => backend.draw_polygon(points, style),
                    Mark::Line(points, style) => backend.draw_line(points, style),
                    Mark::Scatter(points, style) => {
                        if let Some(m) = meta {
                            backend.draw_scatter_tagged(points, style, m)
                        } else {
                            backend.draw_scatter(points, style)
                        }
                    }
                };
                if tag.is_some() {
                    backend.end_mark_tag();
                }
                res?;
            }
            Ok(())
        })
    }

    pub(crate) fn retain(
        mut self,
        layout: &crate::layout::Layout,
        context: &crate::spec::PlotMeasureContext<'_, '_>,
    ) -> Result<crate::layout::interior::MeasuredCoordinateMarks, crate::layout::fit::PlanError>
    {
        let mut geometry = crate::render::geometry::GeometrySnapshot::new();
        let clip = crate::render::backend::validate_clip_region(self.clip)?.panel();
        for mark in &self.marks {
            match mark {
                Mark::Polygon(points, style) => geometry.polygon(points, style, Some(clip))?,
                Mark::Line(points, style) => geometry.line(points, style, Some(clip))?,
                Mark::Scatter(points, style) => geometry.scatter(points, style, clip)?,
            }
        }
        let mut full = crate::render::geometry::GeometrySnapshot::new();

        for mark in &self.marks {
            match mark {
                Mark::Polygon(points, style) => full.polygon(points, style, None)?,
                Mark::Line(points, style) => full.line(points, style, None)?,
                Mark::Scatter(points, style) => full.scatter_with_clip(points, style, None)?,
            }
        }
        if let Some(bounds) = full
            .bounds()
            .iter()
            .copied()
            .reduce(crate::render::geometry::GeometryBox::union)
        {
            if context.registered.axes.categories(0).is_some()
                && context.registered.raw_windows()[0].is_none()
                && (bounds.left < clip.x0 || bounds.right > clip.x1)
            {
                return Err(context
                    .fit_scope()
                    .failure(
                        crate::layout::fit::FitKind::SpecializedGeometry,
                        "categorical distribution painted ink exceeds its assigned category panel",
                    )
                    .into());
            }
            let automatic = [
                context.registered.position_can_expand(0),
                context.registered.raw_windows()[1].is_none(),
            ];
            self.domain_expansions = crate::layout::interior::automatic_absolute_ink_expansions(
                [
                    layout.projection.x_range(),
                    retained(Some(context.family()?))?.range(),
                ],
                &layout.projection,
                bounds,
                automatic,
                context.fit_scope(),
            )?;
        }
        Ok(crate::layout::interior::MeasuredCoordinateMarks::new(
            crate::data::source::source_arc(crate::layout::interior::SelectedMarkPlan {
                payload: crate::layout::interior::MarkPayload::Distribution(self),
                geometry,
            })?,
        ))
    }
}
