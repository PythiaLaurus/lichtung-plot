//! Pre-backend chart configuration validation.

use std::collections::HashSet;

use crate::Error;

use crate::builder::PlotDescription;
use crate::data::{strict_source_normalized_strings, strict_source_strings};
use crate::spec::{
    CategoryOrder, HeatmapLayout, HistogramBins, HistogramComposite, HistogramStat, LinePathStyle,
    PlotKind, RegressionBand,
};

impl PlotDescription {
    pub(crate) fn validate_floating_host(&self) -> Result<(), Error> {
        if !self.has_facets() && !self.is_single_scientific_area() {
            return Err(Error::Data(
                "Plot floating placements require a scientific area, not Matrix or Marginal".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn is_single_scientific_area(&self) -> bool {
        !self.has_facets()
            && !matches!(
                self.kind(),
                PlotKind::Matrix | PlotKind::Marginal | PlotKind::Upset
            )
    }

    pub(crate) fn validate_inset_window_options(
        &self,
        source_window: Option<&crate::coordinates::AxisWindow2D>,
    ) -> Result<(), Error> {
        let Some(window) = source_window else {
            return Ok(());
        };
        if !self.coordinates_spec().is_cartesian() {
            return Err(Error::Data(
                "inset source_window cannot project through a custom 2D coordinate transform"
                    .into(),
            ));
        }
        for side in 0..2 {
            let (axis, spec, window) = if side == 0 {
                ("x-axis", self.x_axis_spec(), window.get_x())
            } else {
                ("y-axis", self.y_axis_spec(), window.get_y())
            };
            if spec.scale.is_function() {
                return Err(Error::Data(
                    format!(
                        "{axis}: inset source_window cannot be projected through a custom function scale without rerunning parent callbacks"
                    )
                    .into(),
                ));
            }
            if self.categorical_axis(side) {
                return Err(Error::Data(
                    format!("{axis}: inset source_window cannot address a categorical parent axis")
                        .into(),
                ));
            }
            let bounds = [window.lower(), window.upper()];
            if let Some(kind) = self.temporal_axis_kind(side == 0) {
                if bounds
                    .iter()
                    .any(|bound| bound.temporal_kind() != Some(kind))
                {
                    return Err(Error::Data(
                        format!(
                            "{axis}: inset source_window bounds must match the parent {} axis",
                            kind.label()
                        )
                        .into(),
                    ));
                }
            } else {
                let (Some(lower), Some(upper)) = (bounds[0].as_numeric(), bounds[1].as_numeric())
                else {
                    return Err(Error::Data(
                        format!(
                            "{axis}: inset source_window requires numeric bounds for the parent numeric axis"
                        )
                        .into(),
                    ));
                };
                for value in [lower, upper] {
                    if spec.breaks.iter().any(|b| b.contains_open(value)) {
                        return Err(Error::Data(
                            format!(
                                "{axis}: inset source_window coordinate {value} lies inside an open axis break"
                            )
                            .into(),
                        ));
                    }
                    let projected = spec.scale.forward(value).map_err(|error| {
                        Error::Data(
                            format!(
                                "{axis}: inset source_window coordinate {value} cannot be projected: {error}"
                            )
                            .into(),
                        )
                    })?;
                    if !projected.is_finite() {
                        return Err(Error::Data(
                            format!(
                                "{axis}: inset source_window coordinate {value} projected to a non-finite parent coordinate"
                            )
                            .into(),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn validate_configuration(&self, kind: PlotKind) -> Result<(), Error> {
        self.validate_mounted_configuration(kind, None)
    }

    pub(crate) fn validate_mounted_configuration<'a>(
        &'a self,
        kind: PlotKind,
        mounted: Option<&crate::layout::FacetCell>,
    ) -> Result<(), Error> {
        self.validate_own_configuration(kind, mounted)?;
        if !self.has_scientific_children() {
            return Ok(());
        }
        let mut stack = Vec::new();
        crate::data::source::reserve_source(&mut stack, 1)?;
        stack.push(self);
        while let Some(plot) = stack.pop() {
            let mut visit = |child: &'a Self| {
                crate::operation::check()?;
                child.validate_own_configuration(child.kind(), None)?;
                if child.has_scientific_children() {
                    crate::layout::fit::reserve_growth(&mut stack, 1, "scientific children")?;
                    stack.push(child);
                }
                Ok::<_, Error>(())
            };
            if let Some(regions) = &plot.payload.matrix_regions {
                let vars = plot.matrix_variables().expect("Matrix").variables();
                for (&(y, x), cell) in &regions.cells {
                    visit(&cell.child).map_err(|e| {
                        e.with_prefix(&format!("matrix({:?},{:?})", vars[x].key, vars[y].key))
                    })?;
                }
            }
            for panel in plot.payload.strips.iter().flatten() {
                visit(&panel.child).map_err(|e| e.with_prefix(panel.binding.strip.name()))?;
            }
            for inset in plot.insets_spec() {
                if !plot.validate_inset(inset)? {
                    continue;
                }
                for child in std::iter::once(&inset.child).chain(inset.edits.values()) {
                    visit(child)?;
                }
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "single preflight validation sequence across plot configuration"
    )]
    fn validate_own_configuration(
        &self,
        kind: PlotKind,
        mounted: Option<&crate::layout::FacetCell>,
    ) -> Result<(), Error> {
        self.validate_display_text()?;
        self.legend_content_spec().validate()?;
        self.x_axis_spec().validate("x-axis")?;
        self.y_axis_spec().validate("y-axis")?;
        self.x_axis_spec().scale.validate()?;
        self.y_axis_spec().scale.validate()?;
        let _ = crate::coordinates::scale::normalize_breaks(&self.x_axis_spec().breaks, "x-axis")?;
        let _ = crate::coordinates::scale::normalize_breaks(&self.y_axis_spec().breaks, "y-axis")?;
        if self.temporal_axis_kind(true).is_some() && self.x_axis_spec().scale.is_nonlinear() {
            return Err(Error::Data(
                "x-axis: nonlinear numeric AxisScale cannot be applied to a temporal axis".into(),
            ));
        }
        if self.temporal_axis_kind(false).is_some() && self.y_axis_spec().scale.is_nonlinear() {
            return Err(Error::Data(
                "y-axis: nonlinear numeric AxisScale cannot be applied to a temporal axis".into(),
            ));
        }
        if matches!(kind, PlotKind::Scatter | PlotKind::Line) {
            for (is_x, role, axis) in [
                (true, "x", self.x_axis_spec()),
                (false, "y", self.y_axis_spec()),
            ] {
                if axis.scale.is_nonlinear()
                    && (self.automatic_axis_category_values(kind, is_x).is_some()
                        || self.automatic_axis_raw_keys(is_x).is_some())
                {
                    return Err(Error::Data(format!("{role}-axis: nonlinear numeric AxisScale cannot be applied to a categorical axis").into()));
                }
            }
        }
        if kind == PlotKind::Forest
            && !matches!(
                self.axis_scale_spec(),
                crate::spec::AxisScale::Linear | crate::spec::AxisScale::Log10
            )
        {
            // Other nonlinear scales project through Projection while Forest's log10 keeps exact exponent rules.
            self.axis_scale_spec().validate()?;
        }
        if !self.scale_groups_spec().is_empty() {
            let _ =
                crate::scales::resolve::reconcile_scale_groups(self.scale_groups_spec(), |sref| {
                    crate::scales::resolve::resolve_plot_scale(self, sref).map(|r| (0, r))
                })?;
        }
        if !self.significance_annotations().is_empty() && !kind.supports_significance_annotations()
        {
            return Err(Error::Data(format!(
                "significance annotations are not supported for {kind:?}; use a supported categorical family or remove the annotations"
            ).into()));
        }
        if kind != PlotKind::Heatmap && self.heatmap_layout_spec() != HeatmapLayout::Cartesian {
            return Err(Error::Data(
                format!(
                    "{kind:?}: non-Cartesian HeatmapLayout is supported only by PlotKind::Heatmap"
                )
                .into(),
            ));
        }
        if kind != PlotKind::Heatmap && !self.heatmap_null_row_annotations_spec().is_empty() {
            return Err(Error::Data(format!(
                "{kind:?}: fully-null heatmap row annotations are supported only by PlotKind::Heatmap"
            ).into()));
        }
        if self.raincloud_geometry_input().is_some() && self.group_col().is_some() {
            return Err(Error::Data(
                "raincloud: Plot::series requires RaincloudInput::samples; remove .series(...) or construct the raincloud from samples"
                    .into(),
            ));
        }
        if let Some(option) = self.payload.invalid_function_option {
            return Err(Error::Data(
                format!(
                    "{}: {option} applies only to function-backed curves, not supplied coordinates",
                    kind.name()
                )
                .into(),
            ));
        }
        if self.is_function_curve() {
            if self.payload.source_rows.is_some() {
                return Err(Error::Data(
                    format!(
                        "{}: function curves have no observation records and do not accept source_rows",
                        kind.name()
                    )
                    .into(),
                ));
            }
            if self.payload.hue.is_some()
                || self.payload.group.is_some()
                || self.payload.series.is_some()
            {
                return Err(Error::Data(
                    format!(
                        "{}: function curves do not accept row-aligned hue, group, or series columns",
                        kind.name()
                    )
                    .into(),
                ));
            }
            if self.has_facets() {
                return Err(Error::Data(
                    format!(
                        "{}: function curves have no observation rows for faceting; use facet_series to group separate function plots",
                        kind.name()
                    )
                    .into(),
                ));
            }
            if self.payload.line_band.is_some() {
                return Err(Error::Data(
                    "line: function curves do not accept observation-aligned bands; supply sampled coordinates or overlay a ribbon".into(),
                ));
            }
            if self
                .payload
                .line_width
                .as_ref()
                .is_some_and(|w| w.mapped().is_some())
            {
                return Err(Error::Data(
                    "line: function curves accept fixed line_width, not observation-mapped line widths".into(),
                ));
            }
            for target in [
                crate::alpha::AlphaTarget::Point,
                crate::alpha::AlphaTarget::Line,
                crate::alpha::AlphaTarget::Fill,
            ] {
                if self.payload.alpha.get(target).values().is_some() {
                    return Err(Error::Data(
                        format!(
                            "{}: function curves accept fixed alpha, not observation-mapped alpha values",
                            kind.name()
                        )
                        .into(),
                    ));
                }
            }
            if let Some(input) = self.line_function_input() {
                if input.domain.is_periodic() {
                    return Err(Error::Data(
                        "line: periodic closure is only supported for 2D parametric curves (line_path)".into(),
                    ));
                }
            }
            if let Some(input) = self.line_path_function_input() {
                if input.domain.is_host_axis() {
                    return Err(Error::Data(
                        "line_path: parametric function curves require an explicit parameter interval or nodes, not HostAxis".into(),
                    ));
                }
            }
        }
        if self.has_raw_key_axis() {
            return Err(Error::Data(
                "direct raw-key coordinate input requires a categorical key axis".into(),
            ));
        }
        self.validate_value_alignment()?;
        self.prepared_temporal_axis(0)?;
        self.prepared_temporal_axis(1)?;
        if matches!(
            kind,
            PlotKind::Stackplot
                | PlotKind::Line
                | PlotKind::Step
                | PlotKind::Trajectory
                | PlotKind::LinePath
        ) {
            if let Some(crate::data::DataColumn::Category(values)) =
                self.y_col().and_then(|col| self.data_column(col))
            {
                return Err(Error::Data(
                    format!(
                        "{kind:?}: y-axis value {:?} must be numeric or temporal, not categorical",
                        values.name()
                    )
                    .into(),
                ));
            }
            if matches!(kind, PlotKind::Stackplot | PlotKind::LinePath) {
                if let Some(crate::data::DataColumn::Category(values)) =
                    self.x_col().and_then(|col| self.data_column(col))
                {
                    return Err(Error::Data(
                        format!(
                            "{kind:?}: x-axis value {:?} must be numeric or temporal, not categorical",
                            values.name()
                        )
                        .into(),
                    ));
                }
            }
        }
        if kind == PlotKind::Trajectory && self.automatic_axis_category_values(kind, true).is_some()
        {
            let condition = self
                .x_col()
                .ok_or_else(|| Error::Data("trajectory: condition column not set".into()))?;
            let crate::data::DataColumn::Category(values) =
                self.data_column(condition).ok_or_else(|| {
                    Error::Data(format!("unknown semantic value {condition:?}").into())
                })?
            else {
                return Err(Error::Data(
                    format!(
                        "trajectory: value {:?} must be categorical",
                        self.data_column(condition)
                            .expect("resolved condition")
                            .name()
                    )
                    .into(),
                ));
            };
            strict_source_normalized_strings(values, None, "trajectory", "condition")?;
        }
        self.validate_category_order_configuration(kind)?;
        self.validate_channel_configuration(kind)?;
        self.validate_interval_configuration(kind)?;
        self.validate_facet_configuration(mounted)?;
        self.validate_supplemental_configuration(kind, mounted)?;
        for &entry in self.component_order_spec() {
            use crate::builder::description::ComponentOrder;
            match entry {
                ComponentOrder::GridLines(index) => {
                    if let Some(target) = self.grid_target(index) {
                        self.validate_component_target(target.declaration(), "GridLines")?;
                    }
                }
                ComponentOrder::Placement(index)
                    if self.floating_components_spec()[index]
                        .placement
                        .get_connector()
                        .is_some() => {}
                ComponentOrder::Placement(_) => self.validate_destination(
                    self.component_target(entry),
                    "Plot floating placement",
                )?,
                _ => {
                    self.validate_destination(self.component_target(entry), "Plot component rail")?;
                }
            }
        }
        if !self.floating_components_spec().is_empty() {
            self.validate_floating_host()?;
        }
        if !self.grid_lines_spec().is_empty() {
            if !self.coordinates_spec().is_cartesian() {
                return Err(Error::Data(
                    format!(
                        "GridLines components require an ordinary Cartesian Plot, not {} coordinates",
                        self.coordinates_spec().kind_name()
                    )
                    .into(),
                ));
            }
            if !crate::layout::interior::InteriorRoute::classify(kind)
                .supports_primary_axis_components()
            {
                return Err(Error::Data(
                    format!("GridLines components require Cartesian panel axes, not {kind:?}")
                        .into(),
                ));
            }
        }
        crate::layout::interior::InteriorRoute::classify(kind).validate(self)
    }

    pub(crate) fn validate_category_order_configuration(
        &self,
        kind: PlotKind,
    ) -> Result<(), Error> {
        if self.native_positions().is_some()
            && !matches!(self.category_order_spec(), CategoryOrder::Observed)
        {
            return Err(Error::Data(
                "category_order cannot reorder native positions; reverse the axis instead".into(),
            ));
        }
        if !matches!(self.category_order_spec(), CategoryOrder::Observed)
            && !matches!(
                kind,
                PlotKind::PointInterval
                    | PlotKind::Heatmap
                    | PlotKind::ConfusionMatrix
                    | PlotKind::Bar
                    | PlotKind::HorizontalBar
                    | PlotKind::StackedBar
                    | PlotKind::StackedHorizontalBar
                    | PlotKind::Dumbbell
                    | PlotKind::StageFunnel
            )
        {
            return Err(Error::Data(
                format!("{kind:?}: primary category ordering is not supported").into(),
            ));
        }
        if !kind.uses_heatmap()
            && (!matches!(self.x_category_order_spec(), CategoryOrder::Observed)
                || !matches!(self.y_category_order_spec(), CategoryOrder::Observed))
        {
            return Err(Error::Data(
                format!(
                    "{kind:?}: x_category_order and y_category_order are supported only by Heatmap"
                )
                .into(),
            ));
        }
        if self.has_facets() && matches!(self.category_order_spec(), CategoryOrder::Value(_)) {
            return Err(Error::Data(
                "value-derived category order is not supported with faceting; each panel can prepare a different value for the same category, so supply an explicit order"
                    .into(),
            ));
        }
        if self.has_facets() {
            self.validate_faceted_explicit_category_orders(kind)?;
        }
        Ok(())
    }

    fn validate_faceted_explicit_category_orders(&self, kind: PlotKind) -> Result<(), Error> {
        let configured_source_rows = self.configured_source_rows()?;
        match kind {
            PlotKind::Bar
            | PlotKind::HorizontalBar
            | PlotKind::StackedBar
            | PlotKind::StackedHorizontalBar => {
                let column = self
                    .x_col()
                    .ok_or_else(|| Error::Data("bar: category column not set".into()))?;
                let crate::data::DataColumn::Category(values) =
                    self.data_column(column).ok_or_else(|| {
                        Error::Data(format!("unknown semantic value {column:?}").into())
                    })?
                else {
                    return Err(Error::Data(
                        format!(
                            "faceted bar category order: value {:?} must be categorical",
                            self.data_column(column).expect("resolved category").name()
                        )
                        .into(),
                    ));
                };
                let observed = crate::data::stable_levels(&strict_source_strings(
                    values,
                    configured_source_rows,
                    "faceted bar category order",
                )?);
                validate_full_explicit_order(
                    self.category_order_spec(),
                    &observed,
                    "bar category order",
                    false,
                )?;
            }
            PlotKind::PointInterval => {
                let column = self
                    .y_col()
                    .ok_or_else(|| Error::Data("point_interval: category column not set".into()))?;
                let crate::data::DataColumn::Category(values) =
                    self.data_column(column).ok_or_else(|| {
                        Error::Data(format!("unknown semantic value {column:?}").into())
                    })?
                else {
                    return Err(Error::Data(
                        format!(
                            "faceted point_interval category order: value {:?} must be categorical",
                            self.data_column(column).expect("resolved category").name()
                        )
                        .into(),
                    ));
                };
                let observed = crate::data::stable_levels(&strict_source_normalized_strings(
                    values,
                    configured_source_rows,
                    "faceted point_interval category order",
                    "category",
                )?);
                validate_full_explicit_order(
                    self.category_order_spec(),
                    &observed,
                    "point_interval category order",
                    true,
                )?;
            }
            PlotKind::StageFunnel => {
                let crate::input::PlotInput::StageFunnel { stage, .. } = self.input_ref() else {
                    return Ok(());
                };
                let observed = crate::data::stable_levels(&strict_source_strings(
                    stage,
                    configured_source_rows,
                    "faceted stage_funnel category order",
                )?);
                validate_full_explicit_order(
                    self.category_order_spec(),
                    &observed,
                    "stage_funnel category order",
                    false,
                )?;
            }
            PlotKind::Heatmap | PlotKind::ConfusionMatrix => {
                self.validate_faceted_heatmap_category_orders(configured_source_rows)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_faceted_heatmap_category_orders(
        &self,
        rows: Option<&crate::data::SourceRows>,
    ) -> Result<(), Error> {
        let x_column = self
            .x_col()
            .ok_or_else(|| Error::Data("heatmap: x category column not set".into()))?;
        let y_column = self
            .y_col()
            .ok_or_else(|| Error::Data("heatmap: y category column not set".into()))?;
        let crate::data::DataColumn::Category(x_values) = self
            .data_column(x_column)
            .ok_or_else(|| Error::Data(format!("unknown semantic value {x_column:?}").into()))?
        else {
            return Err(Error::Data(
                format!(
                    "faceted heatmap category order: value {:?} must be categorical",
                    self.data_column(x_column).expect("resolved x").name()
                )
                .into(),
            ));
        };
        let x_observed = crate::data::stable_levels(&strict_source_normalized_strings(
            x_values,
            rows,
            "faceted heatmap category order",
            "x",
        )?);
        let crate::data::DataColumn::Category(y_values) = self
            .data_column(y_column)
            .ok_or_else(|| Error::Data(format!("unknown semantic value {y_column:?}").into()))?
        else {
            return Err(Error::Data(
                format!(
                    "faceted heatmap category order: value {:?} must be categorical",
                    self.data_column(y_column).expect("resolved y").name()
                )
                .into(),
            ));
        };
        let y_observed = crate::data::stable_levels(&strict_source_normalized_strings(
            y_values,
            rows,
            "faceted heatmap category order",
            "y",
        )?);
        let family = (self.heatmap_layout_spec() != HeatmapLayout::Cartesian).then(|| {
            let mut family = x_observed.clone();
            for level in &y_observed {
                if !family.contains(level) {
                    family.push(level.clone());
                }
            }
            family
        });
        for (axis, observed, order) in [
            (
                "x",
                family.as_deref().unwrap_or(&x_observed),
                self.x_category_order_spec(),
            ),
            (
                "y",
                family.as_deref().unwrap_or(&y_observed),
                self.y_category_order_spec(),
            ),
        ] {
            validate_full_explicit_order(
                order,
                observed,
                &format!("heatmap {axis} category order"),
                true,
            )?;
        }
        if self.heatmap_layout_spec() != HeatmapLayout::Cartesian {
            validate_matching_triangular_orders(
                self.x_category_order_spec(),
                self.y_category_order_spec(),
            )?;
        }
        Ok(())
    }

    pub(crate) fn validate_value_alignment(&self) -> Result<(), Error> {
        use crate::errors::{Diagnostic, DiagnosticKind, ErrorContext, OperationPhase};
        let expected = self.row_count();
        let mismatch = |actual, message, context: ErrorContext| {
            Error::Data(
                Diagnostic::new(
                    DiagnosticKind::ShapeMismatch {
                        expected: vec![expected],
                        actual: vec![actual],
                    },
                    message,
                )
                .with_context(context.with_operation(OperationPhase::Prepare)),
            )
        };
        // Grouping must succeed before the optional column lookups used by marks.
        if let Some((positions, _)) = self.input_ref().positions() {
            positions.groups(self.payload.native_scale)?;
        }
        for values in self.aligned_columns()? {
            if values.len() != expected {
                let key = match values {
                    crate::data::DataColumn::Numeric(values) => values.field_key(),
                    crate::data::DataColumn::Category(values) => values.field_key(),
                    crate::data::DataColumn::Boolean(values) => values.field_key(),
                    crate::data::DataColumn::Date(v) => v.field_key(),
                    crate::data::DataColumn::Instant(v) => v.field_key(),
                    crate::data::DataColumn::Duration(v) => v.field_key(),
                };
                return Err(mismatch(
                    values.len(),
                    format!(
                        "plot value {:?} has length {}, expected {expected}",
                        values.name(),
                        values.len()
                    ),
                    ErrorContext::new().with_binding(
                        key.cloned()
                            .unwrap_or_else(|| crate::data::RawKey::from(values.name())),
                    ),
                ));
            }
        }
        if matches!(self.kind(), PlotKind::Scatter | PlotKind::Line) {
            for (is_x, role) in [(true, "x"), (false, "y")] {
                if let Some(keys) = self.automatic_axis_raw_keys(is_x) {
                    if keys.len() != expected {
                        return Err(mismatch(
                            keys.len(),
                            format!(
                                "plot value {:?} has length {}, expected {expected}",
                                keys.name(),
                                keys.len()
                            ),
                            ErrorContext::new()
                                .with_binding(crate::data::RawKey::from(keys.name())),
                        ));
                    }
                    keys.validate_discrete_keys(role)?;
                } else if let Some(values) = self.automatic_axis_category_values(self.kind(), is_x)
                {
                    values.validate_discrete_keys(role)?;
                }
            }
        }
        if let Some(statuses) = self.estimate_status_values() {
            if statuses.len() != expected {
                return Err(mismatch(
                    statuses.len(),
                    format!(
                        "plot estimate status values have length {}, expected {expected}",
                        statuses.len()
                    ),
                    ErrorContext::new().with_role(crate::data::DataRole::EstimateStatus),
                ));
            }
        }
        if let Some(rows) = self.source_row_map() {
            if rows.len() != expected {
                return Err(mismatch(
                    rows.len(),
                    format!(
                        "plot source-row map has length {}, expected {expected}",
                        rows.len()
                    ),
                    ErrorContext::new(),
                ));
            }
        }
        Ok(())
    }

    fn validate_facet_configuration(
        &self,
        mounted: Option<&crate::layout::FacetCell>,
    ) -> Result<(), Error> {
        if self.has_facets() {
            crate::layout::interior::validate_facet_child(self)?;
            // Replacing the split may have retired a previously valid member.
            for (target, _, _) in self.local_axis_overrides_spec() {
                self.validate_axis_target(target)?;
            }
        }
        for entry in self.added_layers_spec() {
            entry
                .content
                .validate_note(self, mounted)
                .map_err(|error| error.with_prefix(&format!("added layer {}", entry.slot)))?;
        }
        for annotation in self.significance_annotations() {
            annotation.validate()?;
        }
        if !self.has_facets()
            && self
                .significance_annotations()
                .iter()
                .any(|annotation| annotation.facet_cell().is_some())
        {
            return Err(Error::Render(
                "facet-owned significance annotations require Plot::facet; ownership is never ignored on an unfaceted chart".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn validate_interval_configuration(&self, kind: PlotKind) -> Result<(), Error> {
        if self.line_band_configured() && kind != PlotKind::Line {
            return Err(Error::Data(
                format!("{kind:?}: band is supported only by Line").into(),
            ));
        }
        if let Some(band) = self.normal_band_spec() {
            if kind != PlotKind::LinePath {
                return Err(Error::Data(
                    format!("{kind:?}: normal_band is supported only by LinePath").into(),
                ));
            }
            if matches!(
                self.input_ref(),
                crate::input::PlotInput::LinePathFunction(_)
            ) {
                return Err(Error::Data(
                    "line path: normal_band is supported only for data-backed line_path, not parametric function curves"
                        .into(),
                ));
            }
            let expected = self.row_count();
            if band.error.len() != expected {
                return Err(Error::Data(
                    format!(
                        "line path normal_band: normal_error length {} does not match path row count {expected} under metric {}",
                        band.error.len(),
                        band.metric
                    )
                    .into(),
                ));
            }
            if let Some(normals) = &band.normals {
                let [rows, cols] = normals.shape();
                if cols != 2 || rows != expected {
                    return Err(Error::Data(
                        format!(
                            "line path normal_band: normals shape [{rows}, {cols}] does not match expected [{expected}, 2] under metric {}",
                            band.metric
                        )
                        .into(),
                    ));
                }
            }
        }
        if matches!(kind, PlotKind::Bar | PlotKind::HorizontalBar) {
            if self.interval_bound_cols().is_some() {
                return Err(Error::Data(format!(
                    "{kind:?} does not consume line bands; use BarInput::estimates_with_error_bars for precomputed bar bounds"
                ).into()));
            }
            return crate::plots::bar_data::validate_cells(self);
        }
        if matches!(kind, PlotKind::StackedBar | PlotKind::StackedHorizontalBar)
            && self.interval_bound_cols().is_some()
        {
            return Err(Error::Data(
                format!("line bands are not consumed by {kind:?}").into(),
            ));
        }
        if kind != PlotKind::Regression
            && self.regression_band_spec() != RegressionBand::PointwiseMean95
        {
            return Err(Error::Data(
                format!("RegressionBand is supported only by Regression, not {kind:?}").into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn validate_supplied_density_options(&self) -> Result<(), Error> {
        if self.is_supplied_density() && !self.payload.density_sample_options.is_empty() {
            return Err(Error::Data(
                format!(
                    "density_curve: supplied density curves do not accept sample option(s): {}",
                    self.payload.density_sample_options.names()
                )
                .into(),
            ));
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one exhaustive pre-backend validator covers every typed chart channel"
    )]
    pub(crate) fn validate_channel_configuration(&self, kind: PlotKind) -> Result<(), Error> {
        if self.input_ref().required_group().is_some() && self.payload.group.is_some() {
            return Err(Error::Data("the input already defines its groups".into()));
        }
        let kde_overlay = self.histogram_kde_overlay_spec();
        if kde_overlay.is_some() && kind != PlotKind::Histogram {
            return Err(Error::Data(
                format!("plot kind {kind:?}: kde_overlay is supported only by Histogram").into(),
            ));
        }
        if self.histogram_element_spec() != crate::spec::HistogramElement::Bars
            && kind != PlotKind::Histogram
        {
            return Err(Error::Data(
                format!("plot kind {kind:?}: HistogramElement is supported only by Histogram")
                    .into(),
            ));
        }
        if self.has_panel_annotations() && kind == PlotKind::Matrix {
            return Err(Error::Data(
                "matrix: panel text annotations require one standard chart panel".into(),
            ));
        }
        if (self.histogram_geometry_input().is_some()
            || self.raincloud_geometry_input().is_some()
            || matches!(
                self.histogram_composite_spec(),
                HistogramComposite::KdeAndRug(crate::spec::HistogramKde::Precomputed { .. })
            ))
            && (self.density_kernel_spec() != &crate::stats::Kernel::Gaussian
                || self.density_bandwidth_spec() != &crate::stats::Bandwidth::Scott
                || self.density_adjust_spec().to_bits() != 1_f64.to_bits())
        {
            return Err(Error::Data(format!("{kind:?}: supplied geometry cannot be combined with sample kernel or bandwidth options").into()));
        }
        if self.boxplot_summary_input().is_some()
            && self.boxplot_spec().has_sample_estimation_options()
        {
            return Err(Error::Data(
                "boxplot summary: supplied BoxSummary cannot be combined with sample quartile_method, whiskers, or auto_range"
                    .into(),
            ));
        }
        if self.boxenplot_summary_input().is_some()
            && self.boxenplot_spec().has_sample_estimation_options()
        {
            return Err(Error::Data(
                "boxenplot summary: supplied LetterValues cannot be combined with sample k_depth"
                    .into(),
            ));
        }
        if kind == PlotKind::Ecdf {
            let _ = self.ecdf_tail_spec()?;
        }
        if kind == PlotKind::Histogram {
            self.validate_bin_space()?;
            self.validate_bin_placement()?;
        }
        if matches!(kind, PlotKind::Bar | PlotKind::HorizontalBar) {
            self.validate_bar_placement()?;
        }
        if kind == PlotKind::Density {
            self.validate_supplied_density_options()?;
            self.density_placement()?;
        }
        if self.payload.histogram_cumulative != crate::stats::Cumulative::Off
            && kde_overlay.is_none()
            && (self.histogram_composite_spec().is_enabled()
                || self
                    .histogram_geometry_input()
                    .is_some_and(|g| g.get_kde().is_some()))
        {
            return Err(Error::Data(
                "histogram: a density curve cannot share a cumulative axis".into(),
            ));
        }
        if let Some(geometry) = self.histogram_geometry_input() {
            geometry.validate_resupply()?;
            if kind != PlotKind::Histogram {
                return Err(Error::Data(format!(
                    "plot kind {kind:?}: precomputed histogram composite geometry is supported only by Histogram"
                ).into()));
            }
            if self.has_facets() {
                return Err(Error::Data(
                    "histogram: precomputed composite geometry is not supported with faceting"
                        .into(),
                ));
            }
            if self
                .histogram_sample_stat()
                .is_some_and(|stat| stat != geometry.get_bins().bin_stat())
            {
                return Err(Error::Data(
                    "histogram: supplied bin heights cannot change their declared statistic".into(),
                ));
            }
            if kde_overlay.is_some() && geometry.get_kde().is_none() {
                return Err(Error::Data(
                    "histogram: kde_overlay requires a supplied KDE curve on geometry".into(),
                ));
            }
            if kde_overlay.is_none()
                && geometry.get_kde().is_some()
                && geometry.get_bins().bin_stat() != HistogramStat::Density
            {
                return Err(Error::Data(
                    "histogram: a supplied KDE density curve requires density bin heights".into(),
                ));
            }
            if self.payload.histogram_bin_scope != crate::stats::DistributionScope::Panel
                || self.payload.distribution_normalization
                    != crate::stats::DistributionNormalization::WithinGroup
            {
                return Err(Error::Data(
                    "histogram: pooling requires sample observations".into(),
                ));
            }
            if self.payload.histogram_bin_closure != crate::stats::BinClosure::Left
                || self.histogram_bins_spec() != &HistogramBins::Auto
                || self.histogram_composite_spec() != &HistogramComposite::HistogramOnly
            {
                return Err(Error::Data(
                    "histogram: precomputed composite geometry cannot be combined with sample-derived HistogramBins or HistogramComposite options"
                        .into(),
                ));
            }
            if self.x_col().is_some()
                || self.y_col().is_some()
                || self.hue_col().is_some()
                || self.group_col().is_some()
            {
                return Err(Error::Data(
                    "histogram: precomputed composite geometry is self-contained and does not accept x, y, hue, or group data channels"
                        .into(),
                ));
            }
            if self.source_row_map().is_some() {
                return Err(Error::Data(
                    "histogram: precomputed composite geometry does not accept source-row inputs"
                        .into(),
                ));
            }
        }
        if self.raincloud_geometry_input().is_some() {
            if kind != PlotKind::Raincloud {
                return Err(Error::Data(format!(
                    "plot kind {kind:?}: precomputed raincloud geometry is supported only by Raincloud"
                ).into()));
            }
            if self.has_facets() {
                return Err(Error::Data(
                    "raincloud: precomputed geometry is not supported with faceting".into(),
                ));
            }
            if self.x_col().is_some()
                || self.y_col().is_some()
                || self.hue_col().is_some()
                || self.group_col().is_some()
            {
                return Err(Error::Data(
                    "raincloud: precomputed geometry is self-contained and does not accept external sample data channels"
                        .into(),
                ));
            }
            if self.source_row_map().is_some() {
                return Err(Error::Data(
                    "raincloud: precomputed geometry does not accept source-row inputs".into(),
                ));
            }
            if !self.significance_annotations().is_empty() {
                return Err(Error::Data(
                    "raincloud: precomputed geometry does not support significance annotations"
                        .into(),
                ));
            }
        }
        if self.histogram_composite_spec().is_enabled() {
            if kind != PlotKind::Histogram {
                return Err(Error::Data(
                    format!(
                        "plot kind {kind:?}: HistogramComposite is supported only by Histogram"
                    )
                    .into(),
                ));
            }
            if kde_overlay.is_none() && self.histogram_stat_spec() != HistogramStat::Density {
                return Err(Error::Data(
                    "histogram: HistogramComposite::KdeAndRug requires HistogramStat::Density so bars and curve share one density axis"
                        .into(),
                ));
            }
        }
        if self.raw_overlay_spec().is_visible()
            && !matches!(kind, PlotKind::Boxplot | PlotKind::Violin)
        {
            return Err(Error::Data(
                format!(
                "plot kind {kind:?}: visible RawOverlay is supported only by Boxplot and Violin"
            )
                .into(),
            ));
        }
        if kind == PlotKind::Trajectory {
            if self.group_col().is_none() {
                return Err(Error::Data(
                    "line trajectory: an explicit graphical group column is required; hue is color-only".into(),
                ));
            }
            self.validate_trajectory_x_axis()?;
        }
        if kind == PlotKind::Step {
            if self.step_where_spec() == crate::spec::StepWhere::Mid
                && matches!(
                    self.x_col().and_then(|col| self.data_column(col)),
                    Some(crate::data::DataColumn::Category(_))
                )
            {
                return Err(Error::Data(
                    "step: where=\"mid\" requires a numeric or temporal x-axis that supports midpoints; use \"pre\" or \"post\" on a categorical axis"
                        .into(),
                ));
            }
            if self.line_connection.is_some() {
                return Err(Error::Data(
                    "step: arbitrary connection templates are not supported; use step_where".into(),
                ));
            }
        }
        if self.step_where_spec() != crate::spec::StepWhere::Post && kind != PlotKind::Step {
            return Err(Error::Data(
                format!("plot kind {kind:?}: StepWhere is supported only by Step").into(),
            ));
        }
        if kind == PlotKind::LinePath {
            self.validate_path_x_axis()?;
        }
        if self.line_path_style_spec() != LinePathStyle::Neutral {
            if kind != PlotKind::LinePath {
                return Err(Error::Data(
                    format!("plot kind {kind:?}: LinePathStyle::Hue is supported only by LinePath")
                        .into(),
                ));
            }
            if self.hue_col().is_none() {
                return Err(Error::Data(
                    "line path: LinePathStyle::Hue requires a categorical hue column".into(),
                ));
            }
        }
        let supports_hue = matches!(
            kind,
            PlotKind::Scatter
                | PlotKind::Histogram
                | PlotKind::Density
                | PlotKind::Ecdf
                | PlotKind::Rugplot
                | PlotKind::Eventplot
                | PlotKind::Dotplot
                | PlotKind::Timeline
                | PlotKind::DataEllipse
                | PlotKind::CovarianceEllipse
                | PlotKind::Ohlc
                | PlotKind::Line
                | PlotKind::Step
                | PlotKind::PartialDependence
                | PlotKind::SummaryLine
                | PlotKind::Trajectory
                | PlotKind::Stackplot
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
                | PlotKind::LinePath
                | PlotKind::Stem
                | PlotKind::Errorbar
                | PlotKind::Strip
                | PlotKind::Interaction
                | PlotKind::Bar
                | PlotKind::HorizontalBar
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar
                | PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Raincloud
                | PlotKind::Waterfall
                | PlotKind::StageFunnel
                | PlotKind::Marginal
                | PlotKind::Matrix
        );
        if let Some(column) = self.hue_name().filter(|_| !supports_hue) {
            return Err(Error::Data(
                format!("plot kind {kind:?}: hue column {column:?} is not supported").into(),
            ));
        }
        if let Some(hue) = &self.payload.hue {
            hue.validate_discrete_keys("hue")?;
        }
        let supports_group = matches!(
            kind,
            PlotKind::Scatter
                | PlotKind::Line
                | PlotKind::Step
                | PlotKind::PartialDependence
                | PlotKind::SummaryLine
                | PlotKind::Trajectory
                | PlotKind::Stackplot
                | PlotKind::Horizon
                | PlotKind::Area
                | PlotKind::Ribbon
                | PlotKind::FillBetween
                | PlotKind::LinePath
                | PlotKind::Stem
                | PlotKind::Errorbar
                | PlotKind::Strip
                | PlotKind::Interaction
                | PlotKind::Histogram
                | PlotKind::Density
                | PlotKind::Ecdf
                | PlotKind::Rugplot
                | PlotKind::Eventplot
                | PlotKind::Dotplot
                | PlotKind::Timeline
                | PlotKind::DataEllipse
                | PlotKind::CovarianceEllipse
                | PlotKind::Ohlc
                | PlotKind::Marginal
                | PlotKind::Matrix
                | PlotKind::Bar
                | PlotKind::HorizontalBar
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar
                | PlotKind::Boxplot
                | PlotKind::Boxenplot
                | PlotKind::Violin
                | PlotKind::Ridgeline
                | PlotKind::Raincloud
                | PlotKind::Waterfall
                | PlotKind::StageFunnel
                | PlotKind::Dumbbell
        );
        if let Some(column) = self.group_col().filter(|_| !supports_group) {
            return Err(Error::Data(
                format!("plot kind {kind:?}: graphical group column {column:?} is not supported")
                    .into(),
            ));
        }
        if let Some(group) = self.group_values() {
            group.validate_discrete_keys("group")?;
        }
        if matches!(
            kind,
            PlotKind::Trajectory
                | PlotKind::Interaction
                | PlotKind::StackedBar
                | PlotKind::StackedHorizontalBar
        ) && self.group_col().is_none()
        {
            return Err(Error::Data(
                format!("plot kind {kind:?}: an explicit graphical group column is required")
                    .into(),
            ));
        }
        if self.interaction_styles_spec().is_some() {
            if kind != PlotKind::Interaction {
                return Err(Error::Data(
                    format!(
                        "plot kind {kind:?}: interaction styles are supported only by Interaction"
                    )
                    .into(),
                ));
            }
            if !self.markers_visible() {
                return Err(Error::Data(
                    "interaction: configured styles require visible markers".into(),
                ));
            }
        }
        if let Some(connectors) = self.interaction_connectors_spec() {
            if kind != PlotKind::Interaction {
                return Err(Error::Data(
                    format!("plot kind {kind:?}: connectors is supported only by Interaction")
                        .into(),
                ));
            }
            if !connectors && self.interaction_styles_spec().is_some() {
                return Err(Error::Data(
                    "interaction: connectors(false) is incompatible with configured styles".into(),
                ));
            }
        }
        if kind == PlotKind::Interaction
            && !self.markers_visible()
            && !self.interaction_connectors_visible()
        {
            return Err(Error::Data(
                "interaction: markers and connectors cannot both be hidden".into(),
            ));
        }
        if matches!(
            kind,
            PlotKind::Boxplot | PlotKind::Boxenplot | PlotKind::Violin | PlotKind::Ridgeline
        ) && self
            .hue_col()
            .is_some_and(|column| Some(column) == self.x_col())
        {
            return Err(Error::Data(format!(
                "plot kind {kind:?}: hue must use a different column from the x category; a redundant hue channel is not silently ignored"
            ).into()));
        }

        let supports_color = kind.has_colorbar_track();
        if let Some(column) = self.color_col().filter(|_| !supports_color) {
            return Err(Error::Data(
                format!("plot kind {kind:?}: continuous color column {column:?} is not supported")
                    .into(),
            ));
        }
        if self.payload.path_color.is_some() {
            self.path_color_indices()?;
        }
        if self.payload.markers_at.is_some()
            && !self.is_function_curve()
            && kind != PlotKind::SummaryLine
        {
            self.marker_plan(None)?;
        }
        let has_numeric_color = self.scalar_color().is_some();
        let has_numeric_color_labels = has_numeric_color
            || matches!(
                self.primary_color_spec(),
                Some(crate::scales::ColorChannel::Components { .. })
            );
        let has_color_titles = has_numeric_color_labels
            || matches!(
                self.primary_color_spec(),
                Some(crate::scales::ColorChannel::Categorical(_))
            );
        if (self.color_label_spec().is_provided() && !has_color_titles)
            || (self.color_label_format_spec().is_some() && !has_numeric_color_labels)
        {
            return Err(Error::Data(
                format!(
                    "plot kind {kind:?}: a continuous color label requires a numeric color binding"
                )
                .into(),
            ));
        }
        if self.point_size_legend_values_spec().is_some() && self.point_size_spec().is_none() {
            return Err(Error::Data(
                format!(
                    "plot kind {kind:?}: point_size_legend values require a mapped point_size scale"
                )
                .into(),
            ));
        }
        if self.continuous_color_scale_spec().is_some() && !has_numeric_color {
            return Err(Error::Data(
                format!(
                    "plot kind {kind:?}: a continuous color scale requires a numeric color binding"
                )
                .into(),
            ));
        }
        if self.highlight_cells_col().is_some() && !kind.uses_heatmap() {
            return Err(Error::Data(
                format!("plot kind {kind:?}: a heatmap highlight column is not supported").into(),
            ));
        }
        if (self.display_mask_col().is_some() || self.annotation_values_spec().is_some())
            && !kind.uses_heatmap()
        {
            return Err(Error::Data(
                format!("plot kind {kind:?}: a heatmap display mask or annotation source is not supported")
                    .into(),
            ));
        }
        if (self.estimate_labels_spec() || self.estimate_label_format_spec().is_some())
            && kind != PlotKind::Coefficient
        {
            return Err(Error::Data(
                format!(
                    "plot kind {kind:?}: numeric estimate labels are supported only by Coefficient"
                )
                .into(),
            ));
        }
        if (self.bar_labels_spec().is_some() || self.bar_label_format_spec().is_some())
            && !matches!(
                kind,
                PlotKind::Bar
                    | PlotKind::HorizontalBar
                    | PlotKind::StackedBar
                    | PlotKind::StackedHorizontalBar
            )
        {
            return Err(Error::Data(
                format!(
                    "plot kind {kind:?}: bar labels are supported only by Bar, HorizontalBar, StackedBar, and StackedHorizontalBar"
                )
                .into(),
            ));
        }
        if self.coefficient_reference_line_value().is_some() && kind != PlotKind::Coefficient {
            return Err(Error::Data(format!(
                "plot kind {kind:?}: reference_line is supported only by Coefficient; Forest receives its reference in Plot::forest"
            ).into()));
        }
        if self.estimate_status_values().is_some()
            && !matches!(
                kind,
                PlotKind::PointInterval | PlotKind::Coefficient | PlotKind::Forest
            )
        {
            return Err(Error::Data(format!(
                "plot kind {kind:?}: estimate status is supported only by PointInterval, Coefficient, and Forest"
            ).into()));
        }
        let supports_bounds = matches!(
            kind,
            PlotKind::PointInterval
                | PlotKind::Line
                | PlotKind::Interaction
                | PlotKind::Coefficient
                | PlotKind::Forest
        );
        if self.interval_bound_cols().is_some() && !supports_bounds {
            return Err(Error::Data(
                format!("plot kind {kind:?}: interval bound columns are not supported").into(),
            ));
        }
        if self.waterfall_labels_spec().is_some() && kind != PlotKind::Waterfall {
            return Err(Error::Data(
                format!(
                "plot kind {kind:?}: waterfall annotation labels are supported only by Waterfall"
            )
                .into(),
            ));
        }
        if kind == PlotKind::Waterfall {
            if self.payload.waterfall_invalid_base_column {
                return Err(Error::Data(
                    "waterfall: per-row base_values requires waterfall_stages; legacy delta waterfall accepts only a scalar base"
                        .into(),
                ));
            }
            if let Some(crate::input::WaterfallInput::Deltas { .. }) = self.waterfall_input() {
                if self.series_values().is_some() {
                    return Err(Error::Data(
                        "waterfall: series grouping requires waterfall_stages; legacy waterfall(category, delta, base) is single-series"
                            .into(),
                    ));
                }
            }
        }
        if kind == PlotKind::Matrix {
            self.validate_matrix_variables()?;
        } else if self
            .matrix_variables()
            .is_some_and(|variables| !variables.is_empty())
        {
            return Err(Error::Data(
                format!("plot kind {kind:?}: matrix variables are not supported").into(),
            ));
        } else if !self.matrix_tick_formats().is_empty() {
            return Err(Error::Data(
                format!("plot kind {kind:?}: matrix tick formats are supported only by Matrix")
                    .into(),
            ));
        }
        Ok(())
    }

    fn validate_matrix_variables(&self) -> Result<(), Error> {
        if self.x_col().is_some() || self.y_col().is_some() {
            return Err(Error::Data(
                "matrix: x and y channels are not supported; configure only the ordered matrix variable list"
                    .into(),
            ));
        }
        let variables = self.matrix_variables().expect("matrix plot owns variables");
        variables.validate()?;
        // A later corner selection can retire a previously valid target.
        for entry in self.added_layers_spec() {
            if let Some(target) = entry.content.facet_target() {
                crate::elements::overlay::validate_view_target_against_host_plot(
                    self,
                    target,
                    "matrix layer",
                )?;
            }
        }
        let mut seen = HashSet::new();
        for variable in variables.columns() {
            let variable = variable.raw_name();
            if variable.trim().is_empty() {
                return Err(Error::Data(
                    "matrix: variable names must be nonempty".into(),
                ));
            }
            if !seen.insert(variable) {
                return Err(Error::Data(
                    format!("matrix: duplicate variable name {variable:?}").into(),
                ));
            }
        }
        for key in self.matrix_tick_formats().keys() {
            variables.get(key)?;
        }
        Ok(())
    }

    fn validate_trajectory_x_axis(&self) -> Result<(), Error> {
        let Some(x_column) = self.x_col() else {
            return Ok(());
        };
        let source = self
            .data_column(x_column)
            .ok_or_else(|| Error::Data(format!("unknown semantic value {x_column:?}").into()))
            .map_err(|error| {
                Error::Data(format!("trajectory: column {x_column:?}: {error}").into())
            })?;
        if source.is_numeric() || source.is_temporal() {
            return Ok(());
        }
        if self.x_axis_spec().window.is_some() {
            return Err(Error::Data(
                "trajectory: categorical condition x does not support numeric x limits".into(),
            ));
        }
        Ok(())
    }

    fn validate_path_x_axis(&self) -> Result<(), Error> {
        let Some(x_column) = self.x_col() else {
            return Ok(());
        };
        let source = self
            .data_column(x_column)
            .ok_or_else(|| Error::Data(format!("unknown semantic value {x_column:?}").into()))
            .map_err(|error| {
                Error::Data(format!("line path: column {x_column:?}: {error}").into())
            })?;
        if source.is_numeric() || source.is_temporal() {
            Ok(())
        } else {
            Err(Error::Data(
                "line path: x must be numeric or temporal so source-ordered path geometry remains explicit"
                    .into(),
            ))
        }
    }
}

fn validate_full_explicit_order(
    order: &CategoryOrder,
    observed: &[String],
    context: &str,
    normalize: bool,
) -> Result<(), Error> {
    let CategoryOrder::Explicit(requested) = order else {
        return Ok(());
    };
    let requested = if normalize {
        requested
            .iter()
            .map(|level| crate::data::collapse_whitespace(level))
            .collect::<Vec<_>>()
    } else {
        requested.clone()
    };
    crate::data::explicit_category_order(observed, &requested, context, false)?;
    Ok(())
}

fn validate_matching_triangular_orders(x: &CategoryOrder, y: &CategoryOrder) -> Result<(), Error> {
    let (CategoryOrder::Explicit(x), CategoryOrder::Explicit(y)) = (x, y) else {
        return Ok(());
    };
    let normalized = |levels: &[String]| {
        levels
            .iter()
            .map(|level| crate::data::collapse_whitespace(level))
            .collect::<Vec<_>>()
    };
    if normalized(x) != normalized(y) {
        return Err(Error::Data(
            "heatmap: triangular x and y category orders must resolve to the same family order"
                .into(),
        ));
    }
    Ok(())
}
