//! Supplemental layers bind their own data and never inherit parent fields.
use crate::capture::Capture;
use crate::error::{length, BindingResult};
use crate::frontend::{context, Context};
use crate::{
    binding::{ArraySource, CategoryInput, NumericInput},
    elements::{BarPointLayer, PointLayer},
    text::TextLayout,
    AdapterError, CategoryValues, Color, NumericValues, Text,
};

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
        category: impl CategoryInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind(None, category, value)
    }
    /// Bind this layer's own source, independently of parent bar observations.
    pub fn from_data(
        source: impl ArraySource + 'source,
        category: impl CategoryInput,
        value: impl NumericInput,
    ) -> std::result::Result<Self, AdapterError> {
        Self::bind(context(source)?, category, value)
    }
    fn bind(
        source: Context<'source>,
        category: impl CategoryInput,
        value: impl NumericInput,
    ) -> BindingResult<Self> {
        let capture = Capture::new(source.as_deref());
        let category = capture.bind(category, 1, |input, source| {
            input.bind_category(source, "bar point layer category")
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
    /// Inspect native categories.
    pub fn category_values(&self) -> &CategoryValues {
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

    /// Bind categorical hue keys.
    pub fn hue(mut self, input: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_category(s, "layer hue"))?;
        self.source_ref = cap.reference();
        self.layer = self.layer.hue(vals)?;
        Ok(self)
    }

    /// Bind graphical group keys.
    pub fn group(mut self, input: impl CategoryInput) -> std::result::Result<Self, AdapterError> {
        let cap = Capture::recapture(self.source.as_deref(), self.source_ref.as_ref());
        let vals = cap.bind(input, 1, |i, s| i.bind_category(s, "layer group"))?;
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

    /// Bind paired endpoints `(x0, y0, x1, y1)` for segments or `27cb` curves.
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

    /// Bind per-row text labels.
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
    pub fn x_axis(
        mut self,
        axis: crate::coordinates::AxisRef,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.x_axis(axis)?;
        Ok(self)
    }

    /// Bind vertical target axis reference.
    pub fn y_axis(
        mut self,
        axis: crate::coordinates::AxisRef,
    ) -> std::result::Result<Self, AdapterError> {
        self.layer = self.layer.y_axis(axis)?;
        Ok(self)
    }

    /// Set layer-level point color channel.
    pub fn point_color(
        mut self,
        channel: crate::scales::ColorChannel,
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
    pub fn get_elements(&self) -> Option<&[crate::Element]> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use ndarray::array;

    #[test]
    fn bar_point_layer_keeps_optional_style_and_independent_lookup() {
        let values = array![[1.25], [2.25]];
        let category = array!["A", "B"];
        let series = array!["S2", "S1"];
        let layer =
            BarPointLayerAdapter::from_data(values.view(), category.view(), 0usize).unwrap();
        assert!(layer.get_color().is_none() && layer.get_radius().is_none());
        let fixed = Color::rgba(23, 34, 45, 0.).unwrap();
        let layer = layer
            .color(fixed)
            .radius(6)
            .unwrap()
            .series(series.view())
            .unwrap();
        assert_eq!(layer.get_color(), Some(fixed));
        assert_eq!(layer.get_radius(), Some(6));
        let native: BarPointLayer = layer.into();
        assert_eq!(native.series_values().unwrap().get(0), Some(Some("S2")));
        assert_eq!(native.values().get(1), Some(Some(2.25)));
    }

    #[test]
    fn layer_adapter_binds_authored_elements_into_drawing() {
        let coords = array![[10.0, 20.0], [30.0, 40.0]];
        let rows = array![101i64, 102i64];
        let layer =
            LayerAdapter::from_data(coords.view(), crate::Layer::new([crate::Element::point()]))
                .unwrap()
                .name("raw")
                .unwrap()
                .x(0usize)
                .unwrap()
                .y(1usize)
                .unwrap()
                .source_rows(rows.view())
                .unwrap();
        let drawing = crate::Drawing::new()
            .axes([
                crate::coordinates::AxisRef::X,
                crate::coordinates::AxisRef::Y,
            ])
            .unwrap()
            .add(layer)
            .unwrap();
        let out = drawing.render().unwrap();
        let path = std::env::temp_dir().join("lichtung_nd_layer_adapter_test.svg");
        out.svg(&path).unwrap();
        let svg = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(svg.contains("<path"));

        // Direct placement into Canvas::panel and Output::compose without manual `.into()` (`01a`).
        let direct =
            LayerAdapter::from_data(coords.view(), crate::Layer::new([crate::Element::point()]))
                .unwrap()
                .x(0usize)
                .unwrap()
                .y(1usize)
                .unwrap()
                .source_rows(rows.view())
                .unwrap();
        let sheet = lichtung_plot::Canvas::grid(1, 1)
            .unwrap()
            .panel(0, 0, direct.clone())
            .unwrap();
        let sheet_out = sheet.render().unwrap();
        assert!(sheet_out.width() > 0.0);
        let comp = out
            .compose([lichtung_plot::composition::Placement::boxed(
                direct,
                lichtung_plot::layout::Rect::new(24.0, 12.0, 120.0, 60.0).unwrap(),
            )
            .unwrap()])
            .unwrap();
        assert!(comp.width() > 0.0);
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "verifies normalized/component color scales alongside LayerAdapter and PlotAdapter parity"
    )]
    fn heatmap_and_scatter_consume_normalized_and_component_color_scales() {
        use lichtung_plot::scales::{
            ColorChannel, ColorDomain, ColorExtremes, ColorLut, ColorSpace, ColorStop,
            ComponentColorScale, ContinuousColorScale, GamutPolicy, HueDirection, Normalization,
            SequentialGradient, TableSampling,
        };
        use lichtung_plot::style::OpaqueColor;

        let bw = SequentialGradient::with_options(
            [
                ColorStop::new(0.0, OpaqueColor::rgb(0, 0, 0)).unwrap(),
                ColorStop::new(1.0, OpaqueColor::rgb(255, 255, 255)).unwrap(),
            ],
            ColorSpace::Srgb,
            HueDirection::default(),
            GamutPolicy::default(),
            false,
        )
        .unwrap();
        let ext = ColorExtremes::with(
            Some(Color::rgb(0, 255, 255)),
            Some(Color::rgb(255, 255, 0)),
            Some(Color::rgb(255, 0, 255)),
        );
        let log_sc = ContinuousColorScale::sequential(
            Some(bw),
            Some(ColorDomain::exact(1.0, 100.0).unwrap()),
        )
        .unwrap()
        .normalization(Normalization::log(10.0).unwrap())
        .unwrap()
        .extremes(ext);
        let values = ndarray::array![[1.0_f64, 10.0], [20.0, 100.0]];
        let present = ndarray::array![[true, true], [false, true]];
        let hm = crate::Heatmap::new((values.view(), present.view()))
            .unwrap()
            .size(420, 320)
            .continuous_color_scale(log_sc.clone());
        assert!(hm.render().unwrap().width() > 0.0);

        let bad = ndarray::array![[0.0_f64, 10.0], [20.0, 100.0]];
        assert!(crate::Heatmap::new(bad.view())
            .unwrap()
            .continuous_color_scale(log_sc)
            .render()
            .is_err());

        // Bivariate LUT on Scatter
        let lut = ColorLut::from_opaque(
            2,
            3,
            [
                OpaqueColor::rgb(0, 0, 0),
                OpaqueColor::rgb(255, 0, 0),
                OpaqueColor::rgb(255, 255, 0),
                OpaqueColor::rgb(0, 0, 255),
                OpaqueColor::rgb(255, 0, 255),
                OpaqueColor::rgb(255, 255, 255),
            ],
        )
        .unwrap();
        let bi = ComponentColorScale::table(lut)
            .unwrap()
            .sampling(TableSampling::Cells)
            .unwrap();
        let x = ndarray::array![1.0_f64, 2.0, 3.0];
        let y = ndarray::array![2.0_f64, 4.0, 6.0];
        let ch = ColorChannel::components(
            [
                NumericValues::nullable("temp", [Some(0.0), Some(1.0), Some(999.0)]),
                NumericValues::nullable("rh", [Some(0.0), Some(1.0), None]),
            ],
            bi,
        )
        .unwrap();
        let sc = crate::Scatter::new(x.view(), y.view())
            .unwrap()
            .point_color(ch);
        assert!(sc.render().unwrap().width() > 0.0);

        // Adapter parity checks: LayerAdapter re-export in elements, forwarded getters, distinct arc_stop cx/cy,
        // PlotAdapter foreign column binding for point_size/point_color_numeric/line_width, scale_groups slice,
        // scatter_points, and elements::pixel_data_components.
        let mat = ndarray::array![[1.0_f64, 2.0, 3.0], [4.0, 5.0, 6.0]];
        let la: crate::elements::LayerAdapter<'_> = crate::elements::LayerAdapter::from_data(
            mat.view(),
            crate::Layer::new([crate::Element::point()]),
        )
        .unwrap()
        .name("nd_parity")
        .unwrap()
        .x(0usize)
        .unwrap()
        .y(1usize)
        .unwrap()
        .point_color_numeric(2usize)
        .unwrap()
        .point_size(2usize, lichtung_plot::scales::SizeScale::default())
        .unwrap()
        .x_axis(crate::coordinates::AxisRef::X)
        .unwrap()
        .y_axis(crate::coordinates::AxisRef::Y)
        .unwrap()
        .include_in_domain(true)
        .unwrap()
        .visible(true)
        .unwrap();
        assert_eq!(la.get_name(), Some("nd_parity"));
        assert_eq!(la.get_elements().map(<[_]>::len), Some(1));
        assert!(la.numeric(crate::data::DataRole::PointSize).is_ok());
        assert!(!la.data_roles().is_empty());

        let sc_tbl = crate::Scatter::from_data(mat.view(), 0usize, 1usize)
            .unwrap()
            .point_size(2usize, lichtung_plot::scales::SizeScale::default())
            .unwrap()
            .point_color_numeric(2usize)
            .unwrap();
        let _: &[lichtung_plot::scales::ScaleGroup] = sc_tbl.scale_groups();
        assert!(!sc_tbl.is_x_reversed() && !sc_tbl.is_y_reversed());
        assert!(sc_tbl.get_point_shape().is_none());
        let sc_pts = crate::Scatter::scatter_points([(0.0, 1.0), (2.0, 3.0)], Ok).unwrap();
        assert!(sc_pts.render().unwrap().width() > 0.0);
        let ln_tbl = crate::Line::from_data(mat.view(), 0usize, 1usize)
            .unwrap()
            .line_width(2usize, lichtung_plot::scales::WidthScale::default())
            .unwrap();
        assert!(ln_tbl.render().unwrap().width() > 0.0);

        let g0 = ndarray::array![[0.0_f64, 0.5, 1.0], [0.25, 0.5, 0.75]];
        let g1 = ndarray::array![[1.0_f64, 0.5, 0.0], [0.2, 0.4, 0.8]];
        let lut2 = ColorLut::from_opaque(
            2,
            2,
            [
                OpaqueColor::rgb(0, 0, 0),
                OpaqueColor::rgb(255, 0, 0),
                OpaqueColor::rgb(0, 255, 0),
                OpaqueColor::rgb(255, 255, 0),
            ],
        )
        .unwrap();
        let px = crate::elements::pixel_data_components(
            [g0.view(), g1.view()],
            ComponentColorScale::table(lut2).unwrap(),
        )
        .unwrap();
        assert!(matches!(
            px,
            crate::elements::PixelData::Components {
                width: 3,
                height: 2,
                ..
            }
        ));
    }
}
