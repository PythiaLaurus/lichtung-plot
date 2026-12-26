//! Supplemental layers bind their own data and never inherit parent fields.
use crate::capture::Capture;
use crate::error::{length, BindingResult};
use crate::frontend::{context, Context};
use crate::{
    binding::{ArraySource, AxisInput, CategoryInput, NumericInput},
    elements::{BarPointLayer, PointLayer, ViewTarget},
    layout::{FacetBinding, FacetCell},
    text::TextLayout,
    AdapterError, CategoryValues, Color, NumericValues, Text,
};

fn split_binding(
    source: Option<&dyn ArraySource>,
    source_ref: &mut Option<crate::data::DataSourceRef>,
    field: impl CategoryInput,
    role: &'static str,
    expected: usize,
) -> std::result::Result<FacetBinding, AdapterError> {
    let capture = Capture::recapture(source, source_ref.as_ref());
    let field = capture.bind(field, 1, |input, source| input.bind_category(source, role))?;
    *source_ref = capture.reference();
    length(role, field.name(), expected, field.len())?;
    Ok(FacetBinding::Wrap(field.key_values()))
}

fn split_grid_binding(
    source: Option<&dyn ArraySource>,
    source_ref: &mut Option<crate::data::DataSourceRef>,
    row: impl CategoryInput,
    column: impl CategoryInput,
    row_role: &'static str,
    column_role: &'static str,
    expected: usize,
) -> std::result::Result<FacetBinding, AdapterError> {
    let capture = Capture::recapture(source, source_ref.as_ref());
    let row = capture.bind(row, 1, |input, source| {
        input.bind_category(source, row_role)
    })?;
    let column = capture.bind(column, 1, |input, source| {
        input.bind_category(source, column_role)
    })?;
    *source_ref = capture.reference();
    length(row_role, row.name(), expected, row.len())?;
    length(column_role, column.name(), expected, column.len())?;
    Ok(FacetBinding::Grid {
        row: row.key_values(),
        column: column.key_values(),
    })
}

/// An independent native point layer with its own optional array label context.
#[derive(Clone)]
pub struct PointLayerAdapter<'source> {
    layer: PointLayer,
    source: Context<'source>,
    source_ref: Option<crate::data::DataSourceRef>,
    len: usize,
}
impl<'source> PointLayerAdapter<'source> {
    /// Snapshot coordinates independently of the parent line's record count.
    pub fn new(
        x: impl NumericInput,
        y: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind(None, x, y)
    }
    /// Bind coordinates and retain only this layer's source for later labels.
    pub fn from_data(
        source: impl ArraySource + 'source,
        x: impl NumericInput,
        y: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind(context(source)?, x, y)
    }
    fn bind(
        source: Context<'source>,
        x: impl NumericInput,
        y: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let x = capture.bind(x, 1, |input, source| {
            input.bind_numeric(source, "point layer x")
        })?;
        let y = capture.bind(y, 1, |input, source| {
            input.bind_numeric(source, "point layer y")
        })?;
        let len = x.len();
        length("point layer y", y.name(), len, y.len())?;
        let source_ref = capture.reference();
        Ok(Self {
            layer: PointLayer::new(x, y),
            source,
            source_ref,
            len,
        })
    }
    /// Replace the label slot using only this layer's source and row count.
    pub fn labels_at(
        mut self,
        values: impl crate::binding::LabelInput,
        options: crate::elements::PointLabels,
    ) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let values = capture.labels(values, Some(self.len))?;
        self.source_ref = capture.reference();
        self.layer = self.layer.labels_at(values, options)?;
        Ok(self)
    }

    /// Borrow the options of the current `labels_at` binding, if present.
    pub fn get_point_labels(&self) -> Option<&crate::elements::PointLabels> {
        self.layer.get_point_labels()
    }

    /// Bind labels against the layer's own coordinates, not the parent source.
    pub fn labels(mut self, labels: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let labels = capture.bind(labels, 1, |input, source| {
            input.bind_category(source, "point layer labels")
        })?;
        length("point layer labels", labels.name(), self.len, labels.len())?;
        self.layer = self.layer.labels(labels);
        Ok(self)
    }

    /// Route the whole layer to one original facet cell.
    #[must_use]
    pub fn facet(self, cell: impl Into<FacetCell>) -> Self {
        self.target(ViewTarget::facet(cell))
    }

    /// Route the whole layer through an explicit native target or broadcast.
    #[must_use]
    pub fn target(mut self, target: impl Into<ViewTarget>) -> Self {
        self.layer = self.layer.target(target);
        self
    }

    /// Assign each point by one categorical field from this layer's own source or direct values.
    pub fn split(mut self, field: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let binding = split_binding(
            self.source.as_deref(),
            &mut self.source_ref,
            field,
            "point layer split",
            self.len,
        )?;
        self.layer = self.layer.split(binding);
        Ok(self)
    }

    /// Assign each point by a crossed pair of categorical fields from this layer's own source or direct values.
    pub fn split_grid(
        mut self,
        row: impl CategoryInput,
        column: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let binding = split_grid_binding(
            self.source.as_deref(),
            &mut self.source_ref,
            row,
            column,
            "point layer split row",
            "point layer split column",
            self.len,
        )?;
        self.layer = self.layer.split(binding);
        Ok(self)
    }

    /// Inspect the explicit whole-layer target, if any.
    pub fn get_target(&self) -> Option<&ViewTarget> {
        self.layer.get_target()
    }

    /// Inspect the original per-observation split fields, if any.
    pub fn get_split(&self) -> Option<&FacetBinding> {
        self.layer.get_split()
    }

    /// Replace the native exact-paint override.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.layer = self.layer.color(color);
        self
    }
    /// Replace the radius, retaining the native result/error type.
    pub fn radius(mut self, radius: u32) -> crate::Result<Self> {
        self.layer = self.layer.radius(radius)?;
        Ok(self)
    }
    /// Override point/label alpha with a finite opacity coefficient.
    pub fn alpha(mut self, alpha: f64) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.alpha(alpha)?;
        Ok(self)
    }
    /// Supply a complete-layer legend identity, independently of point labels.
    #[must_use]
    pub fn legend_label(mut self, label: impl Into<Text>) -> Self {
        self.layer = self.layer.legend_label(label);
        self
    }
    /// Remove the legend label's local style through the native slot operation.
    #[must_use]
    pub fn clear_legend_label_style(mut self) -> Self {
        self.layer = self.layer.clear_legend_label_style();
        self
    }
    /// Remove the legend label's local layout through the native slot operation.
    #[must_use]
    pub fn clear_legend_label_layout(mut self) -> Self {
        self.layer = self.layer.clear_legend_label_layout();
        self
    }
    /// Replace native label layout.
    #[must_use]
    pub fn label_text_layout(mut self, layout: TextLayout) -> Self {
        self.layer = self.layer.label_text_layout(layout);
        self
    }
    /// Inspect the native paint override.
    pub fn get_color(&self) -> Option<Color> {
        self.layer.get_color()
    }
    /// Inspect the native radius override.
    pub fn get_radius(&self) -> Option<u32> {
        self.layer.get_radius()
    }
    /// Inspect the native alpha override.
    pub fn get_alpha(&self) -> Option<f64> {
        self.layer.get_alpha()
    }
}
impl From<PointLayerAdapter<'_>> for PointLayer {
    fn from(adapter: PointLayerAdapter<'_>) -> Self {
        adapter.layer
    }
}

/// Independent observations positioned at prepared native ordinary-bar centers.
#[derive(Clone)]
pub struct BarPointLayerAdapter<'source> {
    layer: BarPointLayer,
    source: Context<'source>,
    source_ref: Option<crate::data::DataSourceRef>,
}
impl<'source> BarPointLayerAdapter<'source> {
    /// Bind direct categories and values.
    pub fn new(
        category: impl AxisInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind(None, category, value)
    }
    /// Bind this layer's own source, independently of parent bar observations.
    pub fn from_data(
        source: impl ArraySource + 'source,
        category: impl AxisInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind(context(source)?, category, value)
    }
    fn bind(
        source: Context<'source>,
        category: impl AxisInput,
        value: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |input, source| {
            input.bind_axis(source, "bar point layer category")
        })?;
        let value = capture.bind(value, 1, |input, source| {
            input.bind_numeric(source, "bar point layer value")
        })?;
        length(
            "bar point layer value",
            value.name(),
            category.len(),
            value.len(),
        )?;
        let source_ref = capture.reference();
        Ok(Self {
            layer: BarPointLayer::new(category, value),
            source,
            source_ref,
        })
    }
    /// Bind positioned series in this layer's own source.
    pub fn series(mut self, series: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let capture = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let series = capture.bind(series, 1, |input, source| {
            input.bind_category(source, "bar point layer series")
        })?;
        length(
            "bar point layer series",
            series.name(),
            self.layer.values().len(),
            series.len(),
        )?;
        self.layer = self.layer.series(series);
        Ok(self)
    }

    /// Route the whole layer to one original facet cell.
    #[must_use]
    pub fn facet(self, cell: impl Into<FacetCell>) -> Self {
        self.target(ViewTarget::facet(cell))
    }

    /// Route the whole layer through an explicit native target or broadcast.
    #[must_use]
    pub fn target(mut self, target: impl Into<ViewTarget>) -> Self {
        self.layer = self.layer.target(target);
        self
    }

    /// Assign each bar point by one categorical field from this layer's own source or direct values.
    pub fn split(mut self, field: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let binding = split_binding(
            self.source.as_deref(),
            &mut self.source_ref,
            field,
            "bar point layer split",
            self.layer.values().len(),
        )?;
        self.layer = self.layer.split(binding);
        Ok(self)
    }

    /// Assign each bar point by a crossed pair of categorical fields from this layer's own source or direct values.
    pub fn split_grid(
        mut self,
        row: impl CategoryInput,
        column: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let binding = split_grid_binding(
            self.source.as_deref(),
            &mut self.source_ref,
            row,
            column,
            "bar point layer split row",
            "bar point layer split column",
            self.layer.values().len(),
        )?;
        self.layer = self.layer.split(binding);
        Ok(self)
    }

    /// Inspect the explicit whole-layer target, if any.
    pub fn get_target(&self) -> Option<&ViewTarget> {
        self.layer.get_target()
    }

    /// Inspect the original per-observation split fields, if any.
    pub fn get_split(&self) -> Option<&FacetBinding> {
        self.layer.get_split()
    }
    /// Inspect native categories.
    pub fn category_values(&self) -> &crate::data::AxisValues {
        self.layer.category_values()
    }
    /// Inspect optional native positioned-series values.
    pub fn series_values(&self) -> Option<&CategoryValues> {
        self.layer.series_values()
    }
    /// Inspect owned numeric values.
    pub fn values(&self) -> &NumericValues {
        self.layer.values()
    }
    /// Override the complete fixed paint of this layer.
    #[must_use]
    pub fn color(mut self, color: Color) -> Self {
        self.layer = self.layer.color(color);
        self
    }
    /// Override the positive point radius.
    pub fn radius(mut self, radius: u32) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.radius(radius)?;
        Ok(self)
    }
    /// Read the explicit paint, if supplied.
    pub fn get_color(&self) -> Option<Color> {
        self.layer.get_color()
    }
    /// Read the explicit radius, if supplied.
    pub fn get_radius(&self) -> Option<u32> {
        self.layer.get_radius()
    }
}
impl From<BarPointLayerAdapter<'_>> for BarPointLayer {
    fn from(adapter: BarPointLayerAdapter<'_>) -> Self {
        adapter.layer
    }
}

// Bind geometry and all subsequent layer edits to the same source identity.
macro_rules! shapes {
    ($factory:ident, $from:ident, $bind:ident, $($field:ident),+) => {
        impl<'source> LayerAdapter<'source> {
            #[doc=concat!("Capture direct ",stringify!($factory)," coordinates as one geometry role.")]
            pub fn $factory($($field:impl AxisInput),+)->BindingResult<Self> {
                Self::$bind(None,$($field),+)
            }

            #[doc=concat!("Resolve ",stringify!($factory)," coordinates against the original table.")]
            pub fn $from(source:impl ArraySource + 'source,$($field:impl AxisInput),+)->BindingResult<Self>{
                Self::$bind(context(source)?,$($field),+)
            }

            fn $bind(source:Context<'source>,$($field:impl AxisInput),+)->BindingResult<Self>{
                let cap=Capture::new(source.as_deref());
                $(let $field=cap.bind($field,1,|value,s|value.bind_axis(s,stringify!($field)))?;)+
                let shapes=crate::elements::Geometry2D::$factory($($field),+)?;
                let layer=crate::Layer::geometry(shapes)?;
                let source_ref=cap.reference();
                Ok(Self{layer,source,source_ref})
            }
        }

        impl<'source> crate::PlotAdapter<'source,crate::kind::Drawing>{
            #[doc=concat!("Draw independent ",stringify!($factory)," from direct coordinates.")]
            pub fn $factory($($field:impl AxisInput),+)->BindingResult<Self>{
                LayerAdapter::$factory($($field),+)?.into_geometry()
            }

            #[doc=concat!("Draw independent ",stringify!($factory)," from selected or direct coordinates.")]
            pub fn $from(source:impl ArraySource + 'source,$($field:impl AxisInput),+)->BindingResult<Self>{
                LayerAdapter::$from(source,$($field),+)?.into_geometry()
            }
        }
    }
}

shapes!(points, points_from_data, bind_points, x, y);
shapes!(segments, segments_from_data, bind_segments, x0, y0, x1, y1);
shapes!(rects, rects_from_data, bind_rects, x0, x1, y0, y1);

impl<'source> LayerAdapter<'source> {
    /// Bind a complete, already owned native geometry.
    pub fn geometry(shapes: crate::elements::Geometry2D) -> BindingResult<Self> {
        Ok(Self::new(crate::Layer::geometry(shapes)?))
    }

    /// Mount this layer on two trainable axes and retain its source context.
    pub fn into_geometry(self) -> BindingResult<crate::Geometry<'source>> {
        use crate::coordinates::AxisRef;
        let plot = crate::Plot::drawing()
            .axes([AxisRef::X, AxisRef::Y])?
            .add(self.layer)?;
        Ok(crate::Geometry::bound(
            plot,
            self.source,
            None,
            self.source_ref,
        ))
    }
}

impl crate::PlotAdapter<'static, crate::kind::Drawing> {
    /// Draw a supplied native geometry as the first authored layer.
    pub fn new(shapes: crate::elements::Geometry2D) -> BindingResult<Self> {
        Ok(Self::bound(
            crate::Plot::geometry(shapes)?,
            None,
            None,
            None,
        ))
    }
}

/// An authored native [`crate::Layer`] bound to an optional borrowed ndarray lookup source (`01`).
///
/// Converting via `From<LayerAdapter<'_>> for Layer` (or `ElementSnapshot`)
/// hands off the owned native layer and ends the source borrow.
#[derive(Clone)]
pub struct LayerAdapter<'source> {
    layer: crate::Layer,
    source: Context<'source>,
    source_ref: Option<crate::data::DataSourceRef>,
}

impl<'source> LayerAdapter<'source> {
    /// Wrap an authored native [`crate::Layer`] without retaining a table lookup source.
    #[must_use]
    pub fn new(layer: crate::Layer) -> Self {
        Self {
            layer,
            source: None,
            source_ref: None,
        }
    }

    /// Borrow `source` so subsequent setters may resolve logical column indices against it.
    pub fn from_data(
        source: impl ArraySource + 'source,
        layer: crate::Layer,
    ) -> std::result::Result<Self, AdapterError> {
        let ctx = context(source)?;
        let cap = Capture::new(ctx.as_deref());
        let source_ref = cap.reference();
        Ok(Self {
            layer,
            source: ctx,
            source_ref,
        })
    }

    /// Attach a native producer without interpreting its field names as source selectors.
    pub fn stat(
        mut self,
        stat: impl Into<crate::stats::Stat>,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.stat(stat)?;
        Ok(self)
    }

    /// Inspect the declared output schema through the same native producer.
    pub fn get_stat(&self) -> Option<&crate::stats::Stat> {
        self.layer.get_stat()
    }

    /// Compute this independently bound layer's unique observed group.
    pub fn stat_result(&self) -> std::result::Result<crate::stats::StatResult, AdapterError> {
        Ok(self.layer.stat_result()?)
    }

    /// Compute the unique group with explicit native operation options.
    pub fn stat_result_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> std::result::Result<crate::stats::StatResult, AdapterError> {
        Ok(self.layer.stat_result_with_operation(options)?)
    }

    /// Compute one explicitly selected original group of this layer.
    pub fn stat_result_group(
        &self,
        group: &crate::data::GroupKey,
    ) -> std::result::Result<crate::stats::StatResult, AdapterError> {
        Ok(self.layer.stat_result_group(group)?)
    }

    /// Compute one explicitly selected group with native operation options.
    pub fn stat_result_group_with_operation(
        &self,
        group: &crate::data::GroupKey,
        options: &crate::operation::OperationOptions,
    ) -> std::result::Result<crate::stats::StatResult, AdapterError> {
        Ok(self
            .layer
            .stat_result_group_with_operation(group, options)?)
    }

    /// Replace the ordered element templates without rebinding columns.
    pub fn set_elements(
        mut self,
        elements: impl IntoIterator<Item = crate::Element>,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.set_elements(elements)?;
        Ok(self)
    }

    /// Assign an authored sibling name.
    pub fn name(mut self, name: impl Into<String>) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.name(name)?;
        Ok(self)
    }

    /// Bind horizontal coordinates (`x`).
    pub fn x(
        mut self,
        input: impl crate::binding::AxisInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_axis(s, "layer x"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.x(vals)?;
        Ok(self)
    }

    /// Bind vertical coordinates (`y`).
    pub fn y(
        mut self,
        input: impl crate::binding::AxisInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_axis(s, "layer y"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.y(vals)?;
        Ok(self)
    }

    /// Bind an extra column for exact row comparisons.
    pub fn compare_key(
        mut self,
        input: impl crate::binding::AxisInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_axis(s, "layer compare_key"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.compare_key(vals)?;
        Ok(self)
    }

    /// Bind the numeric mass contribution of each observation.
    pub fn weights(mut self, input: impl NumericInput) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_numeric(s, "layer weights"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.weights(vals)?;
        Ok(self)
    }

    /// Bind exact integer frequency counts before any floating-point conversion.
    pub fn frequency_weights(
        mut self,
        input: impl crate::binding::WeightInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| {
            crate::binding::WeightInput::frequency(i, s)
        })?;
        self.source_ref = cap.reference();
        self.layer = self.layer.weights(vals)?;
        Ok(self)
    }

    /// Bind aligned independent sampling-unit keys.
    pub fn sampling_units(
        mut self,
        input: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_category(s, "layer sampling_units"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.sampling_units(vals)?;
        Ok(self)
    }

    /// Borrow the bound weight column, if any.
    #[must_use]
    pub fn get_weights(&self) -> Option<&crate::stats::FitWeights> {
        self.layer.get_weights()
    }

    /// Interpretation of the bound weights, if any.
    #[must_use]
    pub fn get_weight_kind(&self) -> Option<crate::stats::WeightKind> {
        self.layer.get_weight_kind()
    }

    /// Borrow the aligned sampling-unit keys, if any.
    #[must_use]
    pub fn get_sampling_units(&self) -> Option<&crate::CategoryValues> {
        self.layer.get_sampling_units()
    }

    /// Bind discrete hue keys.
    pub fn hue(
        mut self,
        input: impl crate::binding::DiscreteKeyInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_discrete_key(s, "layer hue"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.hue(vals)?;
        Ok(self)
    }

    /// Bind discrete graphical group keys.
    pub fn group(
        mut self,
        input: impl crate::binding::DiscreteKeyInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_discrete_key(s, "layer group"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.group(vals)?;
        Ok(self)
    }

    /// Bind unique aligned source-row identities, retaining source capture provenance.
    pub fn source_rows(
        mut self,
        input: impl crate::binding::SourceRowsInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let rows = cap.bind(input, 1, |i, s| i.bind_source_rows(s, "layer source_rows"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.source_rows(rows)?;
        Ok(self)
    }

    /// Bind paired endpoints `(x0, y0, x1, y1)` for segments, `27bm` brackets or `27cb` curves.
    pub fn endpoints(
        mut self,
        x0: impl crate::binding::AxisInput,
        y0: impl crate::binding::AxisInput,
        x1: impl crate::binding::AxisInput,
        y1: impl crate::binding::AxisInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let ax = cap.bind(x0, 1, |i, s| i.bind_axis(s, "layer x0"))?;
        let ay = cap.bind(y0, 1, |i, s| i.bind_axis(s, "layer y0"))?;
        let bx = cap.bind(x1, 1, |i, s| i.bind_axis(s, "layer x1"))?;
        let by = cap.bind(y1, 1, |i, s| i.bind_axis(s, "layer y1"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.endpoints(ax, ay, bx, by)?;
        Ok(self)
    }

    /// Bind lower ribbon/interval values.
    pub fn lower(mut self, input: impl NumericInput) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_numeric(s, "layer lower"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.lower(vals)?;
        Ok(self)
    }

    /// Bind upper ribbon/interval values.
    pub fn upper(mut self, input: impl NumericInput) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_numeric(s, "layer upper"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.upper(vals)?;
        Ok(self)
    }

    /// Bind crossbar middle values.
    pub fn middle(mut self, input: impl NumericInput) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_numeric(s, "layer middle"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.middle(vals)?;
        Ok(self)
    }

    /// Atomically bind crossbar `(notch_lower, notch_upper)` values.
    pub fn notches(
        mut self,
        lower: impl NumericInput,
        upper: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let lo = cap.bind(lower, 1, |i, s| i.bind_numeric(s, "layer notch_lower"))?;
        let hi = cap.bind(upper, 1, |i, s| i.bind_numeric(s, "layer notch_upper"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.notches(lo, hi)?;
        Ok(self)
    }

    /// Set the explicit full body width (`MarkWidth`) for crossbar elements in this layer.
    pub fn body_width(
        mut self,
        width: crate::plots::MarkWidth,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.body_width(width)?;
        Ok(self)
    }

    /// Attach a position adjustment (such as `Position::dodge()`) to this layer.
    pub fn position(
        mut self,
        position: impl Into<crate::plots::Positions>,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.position(position)?;
        Ok(self)
    }

    /// Bind per-row text labels for path labels or `27bm` brackets.
    pub fn text(mut self, input: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_category(s, "layer text"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.text(vals)?;
        Ok(self)
    }

    /// Bind per-row directed arc columns using unwrapped `stop` angles (`27bk`).
    pub fn arc_stop<CX: crate::binding::AxisInput, CY: crate::binding::AxisInput>(
        mut self,
        center: (CX, CY),
        radius: impl NumericInput,
        start: impl NumericInput,
        stop: impl NumericInput,
        unit: crate::elements::AngleUnit,
    ) -> std::result::Result<Self, AdapterError> {
        let (cx, cy) = center;
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let cx = cap.bind(cx, 1, |i, s| i.bind_axis(s, "arc cx"))?;
        let cy = cap.bind(cy, 1, |i, s| i.bind_axis(s, "arc cy"))?;
        let r = cap.bind(radius, 1, |i, s| i.bind_numeric(s, "arc radius"))?;
        let st = cap.bind(start, 1, |i, s| i.bind_numeric(s, "arc start"))?;
        let en = cap.bind(stop, 1, |i, s| i.bind_numeric(s, "arc stop"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.arc_stop(cx, cy, r, st, en, unit)?;
        Ok(self)
    }

    /// Bind per-row directed arc columns using signed unwrapped `sweep` angles (`27bk`).
    pub fn arc_sweep<CX: crate::binding::AxisInput, CY: crate::binding::AxisInput>(
        mut self,
        center: (CX, CY),
        radius: impl NumericInput,
        start: impl NumericInput,
        sweep: impl NumericInput,
        unit: crate::elements::AngleUnit,
    ) -> std::result::Result<Self, AdapterError> {
        let (cx, cy) = center;
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let cx = cap.bind(cx, 1, |i, s| i.bind_axis(s, "arc cx"))?;
        let cy = cap.bind(cy, 1, |i, s| i.bind_axis(s, "arc cy"))?;
        let r = cap.bind(radius, 1, |i, s| i.bind_numeric(s, "arc radius"))?;
        let st = cap.bind(start, 1, |i, s| i.bind_numeric(s, "arc start"))?;
        let en = cap.bind(sweep, 1, |i, s| i.bind_numeric(s, "arc sweep"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.arc_sweep(cx, cy, r, st, en, unit)?;
        Ok(self)
    }

    /// Set the visual clipping region.
    pub fn clip(
        mut self,
        clip: crate::coordinates::DataClip,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.clip(clip)?;
        Ok(self)
    }

    /// Set the coordinate transform.
    pub fn transform(
        mut self,
        transform: crate::coordinates::Transform2D,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.transform(transform)?;
        Ok(self)
    }

    /// Bind horizontal target axis reference.
    ///
    /// Accepts [`crate::coordinates::AxisRef`] or [`crate::coordinates::AxisSide`].
    pub fn x_axis(
        mut self,
        axis: impl Into<crate::coordinates::AxisRef>,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.x_axis(axis)?;
        Ok(self)
    }

    /// Bind vertical target axis reference.
    ///
    /// Accepts [`crate::coordinates::AxisRef`] or [`crate::coordinates::AxisSide`].
    pub fn y_axis(
        mut self,
        axis: impl Into<crate::coordinates::AxisRef>,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.y_axis(axis)?;
        Ok(self)
    }

    /// Set layer-level point color channel.
    ///
    /// Accepts [`crate::scales::ColorChannel`], [`crate::Color`], `Vec<Color>`,
    /// [`crate::NumericValues`], or [`crate::CategoryValues`].
    pub fn point_color(
        mut self,
        channel: impl Into<crate::scales::ColorChannel>,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.point_color(channel)?;
        Ok(self)
    }

    /// Bind layer-level numeric `point_color` channel against this adapter's source or direct ndarray input.
    pub fn point_color_numeric(
        mut self,
        input: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_numeric(s, "layer point_color"))?;
        self.source_ref = cap.reference();
        self.layer = self
            .layer
            .point_color(crate::scales::ColorChannel::numeric(vals))?;
        Ok(self)
    }

    /// Bind layer-level categorical `point_color` channel against this adapter's source or direct ndarray input.
    pub fn point_color_categorical(
        mut self,
        input: impl CategoryInput,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_category(s, "layer point_color"))?;
        self.source_ref = cap.reference();
        self.layer = self
            .layer
            .point_color(crate::scales::ColorChannel::categorical(vals))?;
        Ok(self)
    }

    /// Bind layer-level multi-component `point_color` channel (`22a`) against adapter inputs.
    pub fn point_color_components<I: NumericInput>(
        mut self,
        inputs: impl IntoIterator<Item = I>,
        scale: crate::scales::ComponentColorScale,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let mut cols = Vec::new();
        for input in inputs {
            cols.push(cap.bind(input, 1, |i, s| i.bind_numeric(s, "layer point_color"))?);
        }
        self.source_ref = cap.reference();
        self.layer = self
            .layer
            .point_color(crate::scales::ColorChannel::components(cols, scale)?)?;
        Ok(self)
    }

    /// Set layer-level point size scale using native or adapter numeric input.
    pub fn point_size(
        mut self,
        values: impl NumericInput,
        scale: crate::scales::SizeScale,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(values, 1, |i, s| i.bind_numeric(s, "layer point_size"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.point_size(vals, scale)?;
        Ok(self)
    }

    /// Set layer-level line width scale using native or adapter numeric input.
    pub fn line_width(
        mut self,
        values: impl NumericInput,
        scale: crate::scales::WidthScale,
    ) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(values, 1, |i, s| i.bind_numeric(s, "layer line_width"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.line_width(vals, scale)?;
        Ok(self)
    }

    /// Include or exclude this authored layer from automatic host domain bounds.
    pub fn include_in_domain(mut self, include: bool) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.include_in_domain(include)?;
        Ok(self)
    }

    /// Set authored layer visibility.
    pub fn visible(mut self, visible: bool) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.visible(visible)?;
        Ok(self)
    }

    /// Inspect optional authored sibling name.
    #[must_use]
    pub fn get_name(&self) -> Option<&str> {
        self.layer.get_name()
    }

    /// Inspect ordered element templates when backed by an authored layer.
    #[must_use]
    pub fn get_elements(&self) -> Option<Vec<crate::Element>> {
        self.layer.get_elements()
    }

    /// Inspect significance annotations when backed by a primary layer.
    #[must_use]
    pub fn get_significance(&self) -> Option<&[crate::elements::SignificanceAnnotation]> {
        self.layer.get_significance()
    }

    /// Borrow the layer's opaque [`crate::elements::ElementRef`].
    #[must_use]
    pub fn reference(&self) -> &crate::elements::ElementRef {
        self.layer.reference()
    }

    /// Inspect current layer properties.
    #[must_use]
    pub fn properties(&self) -> crate::elements::ElementProperties {
        self.layer.properties()
    }

    /// List bound scientific data roles on this layer.
    #[must_use]
    pub fn data_roles(&self) -> Vec<crate::data::DataRoleInfo> {
        self.layer.data_roles()
    }

    /// Read a bound data role value by selector.
    pub fn values(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> crate::Result<crate::data::DataValue> {
        self.layer.values(selector)
    }

    /// Read a bound numeric role column by selector.
    pub fn numeric(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> crate::Result<NumericValues> {
        self.layer.numeric(selector)
    }

    /// Read a bound exact integer role column by selector.
    pub fn integer(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> crate::Result<crate::data::IntegerValues> {
        self.layer.integer(selector)
    }

    /// Read a bound category role column by selector.
    pub fn category(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> crate::Result<CategoryValues> {
        self.layer.category(selector)
    }

    /// Read a bound boolean role column by selector.
    pub fn boolean(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> crate::Result<crate::BooleanValues> {
        self.layer.boolean(selector)
    }

    /// Read a bound axis role column by selector.
    pub fn axis(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> crate::Result<crate::data::AxisValues> {
        self.layer.axis(selector)
    }
}

impl From<LayerAdapter<'_>> for crate::Layer {
    fn from(adapter: LayerAdapter<'_>) -> Self {
        adapter.layer
    }
}

impl From<LayerAdapter<'_>> for crate::elements::ElementSnapshot {
    fn from(adapter: LayerAdapter<'_>) -> Self {
        Self::Layer(adapter.layer)
    }
}

impl TryFrom<LayerAdapter<'_>> for lichtung_plot::layout::PanelContent {
    type Error = lichtung_plot::Error;
    fn try_from(adapter: LayerAdapter<'_>) -> lichtung_plot::Result<Self> {
        Self::try_from(adapter.layer)
    }
}

impl TryFrom<&LayerAdapter<'_>> for lichtung_plot::layout::PanelContent {
    type Error = lichtung_plot::Error;
    fn try_from(adapter: &LayerAdapter<'_>) -> lichtung_plot::Result<Self> {
        Self::try_from(adapter.layer.clone())
    }
}

impl From<LayerAdapter<'_>> for lichtung_plot::composition::CompositionSource {
    fn from(adapter: LayerAdapter<'_>) -> Self {
        Self::from(adapter.layer)
    }
}

impl From<&LayerAdapter<'_>> for lichtung_plot::composition::CompositionSource {
    fn from(adapter: &LayerAdapter<'_>) -> Self {
        Self::from(adapter.layer.clone())
    }
}
