//! One local inventory of native configuration forwarding, with original bounds.

use std::path::Path;

use super::{MatrixMark, PlotAdapter};
use crate::error::BindingResult;
use crate::input::CategoryInput;
use crate::{
    coordinates::{
        Aspect, AxisInterval, AxisScale, CategoryLabelSelection, CategoryOrder, MinorTicks,
    },
    data::EstimateStatus,
    elements::{
        BarPointLayer, GuideSpec, LayerKey, PlotTextAnnotation, PointLayer, Significance,
        SignificanceMarkStyle,
    },
    guides::{GuideTextRole, LegendComposition, LegendContent, LegendPolicy},
    kind,
    output::PngOptions,
    plots::{
        BarAlign, BarSpacing, Baseline, ConnectionTemplate, HeatmapLayout,
        HeatmapNullRowAnnotation, HistogramComposite, InteractionStyle, LinePathStyle, MarkWidth,
        QqLine, RawOverlay, WaterfallLabels,
    },
    scales::{CategoricalColorScale, ContinuousColorScale},
    stats::{Bandwidth, ErrorBar, HistogramBins, HistogramStat, Kernel, RegressionBand, Summary},
    text::{TextAlignment, TextLayout},
    NumericFormat, Output, Plot, Text, Theme,
};

macro_rules! axis_units {
    ($source:ident, $target:ident, $with:ident, $relation:ident, $get:ident, $declaration:ident, $get_target:ident, $clear:ident, $clear_target:ident, $limits:ident) => {
        impl<K: kind::Marker> PlotAdapter<'_, K> {
            /// Declare the source unit of bare values. This preserves the original magnitudes.
            pub fn $source(mut self, unit: impl crate::units::IntoUnit) -> crate::Result<Self> {
                self.plot = self.plot.$source(unit)?;
                Ok(self)
            }

            /// Set the display target. With a fixed target, subsequent bare limits use that unit.
            pub fn $target(
                mut self,
                unit: impl crate::units::IntoUnitTarget,
            ) -> crate::Result<Self> {
                self.plot = self.plot.$target(unit)?;
                Ok(self)
            }

            /// Convert to a fixed target through an explicit physical relation.
            /// Setting or clearing the ordinary target removes the relation.
            pub fn $with(
                mut self,
                target: impl crate::units::IntoUnit,
                relation: crate::units::Equivalency,
            ) -> crate::Result<Self> {
                self.plot = self.plot.$with(target, relation)?;
                Ok(self)
            }

            /// Physical relation explicitly selected for this axis.
            pub fn $relation(&self) -> Option<crate::units::Equivalency> {
                self.plot.$relation()
            }

            /// Clear the axis declaration while retaining any source column unit.
            pub fn $clear(mut self) -> crate::Result<Self> {
                self.plot = self.plot.$clear()?;
                Ok(self)
            }

            /// Clear the authored target and infer it from participating sources.
            pub fn $clear_target(mut self) -> crate::Result<Self> {
                self.plot = self.plot.$clear_target()?;
                Ok(self)
            }

            /// Read the limits and the references captured when they were set.
            pub fn $limits(&self) -> Option<[(f64, Option<&crate::units::Unit>); 2]> {
                self.plot.$limits()
            }

            /// Read the source unit, including any column declaration.
            pub fn $get(&self) -> Option<&crate::units::Unit> {
                self.plot.$get()
            }

            /// Read the original source declaration without preparing the plot.
            pub fn $declaration(&self) -> Option<&str> {
                self.plot.$declaration()
            }

            /// Read the configured target, including an automatic selection policy.
            pub fn $get_target(&self) -> Option<&crate::units::UnitTarget> {
                self.plot.$get_target()
            }
        }
    };
}
axis_units!(
    x_unit,
    x_target_unit,
    x_target_unit_with,
    get_x_equivalency,
    get_x_unit,
    get_x_unit_declaration,
    get_x_target_unit,
    clear_x_unit,
    clear_x_target_unit,
    get_x_physical_limits
);
axis_units!(
    y_unit,
    y_target_unit,
    y_target_unit_with,
    get_y_equivalency,
    get_y_unit,
    get_y_unit_declaration,
    get_y_target_unit,
    clear_y_unit,
    clear_y_target_unit,
    get_y_physical_limits
);

macro_rules! forward {
    ($name:ident($($arg:ident: $ty:ty),* $(,)?) $(=> $bound:ident)?) => {
        impl<K: kind::Marker> PlotAdapter<'_, K> {
            #[doc = concat!("Forward native [`crate::Plot::", stringify!($name), "`] configuration.")]
            #[must_use]
            pub fn $name(mut self, $($arg: $ty),*) -> Self $(where K: kind::$bound)? {
                self.plot = self.plot.$name($($arg),*);
                self
            }
        }
    };
}
forward!(alt_text(text: impl Into<Text>));
forward!(title(text: impl Into<Text>));
forward!(subtitle(text: impl Into<Text>));
forward!(caption(text: impl Into<Text>));
forward!(x_label(text: impl Into<Text>));
forward!(y_label(text: impl Into<Text>));
forward!(clear_title_style());
forward!(clear_title_layout());
forward!(clear_subtitle_style());
forward!(clear_subtitle_layout());
forward!(clear_caption_style());
forward!(clear_caption_layout());
forward!(clear_x_label_style());
forward!(clear_x_label_layout());
forward!(clear_y_label_style());
forward!(clear_y_label_layout());
forward!(clear_color_label_style() => ContinuousColor);
forward!(clear_color_label_layout() => ContinuousColor);
forward!(title_alignment(alignment: TextAlignment));
forward!(subtitle_alignment(alignment: TextAlignment));
forward!(theme(theme: impl Into<Option<Theme>>));
forward!(default_theme(theme: impl Into<Option<Theme>>));
forward!(width(width: u32));
forward!(height(height: u32));
forward!(clear_size());
forward!(max_width(maximum: u32));
forward!(size(width: u32, height: u32));
forward!(color_label(label: impl Into<Text>) => ContinuousColor);
forward!(color_label_format(format: impl Into<Option<NumericFormat>>) => ContinuousColor);
forward!(heatmap_null_row_annotation(annotation: HeatmapNullRowAnnotation) => HeatmapOptions);
forward!(estimate_labels(visible: bool) => CoefficientOptions);
forward!(estimate_label_format(format: impl Into<Option<NumericFormat>>) => CoefficientOptions);
forward!(point_alpha_label_format(format: impl Into<Option<NumericFormat>>) => PointAlpha);
forward!(line_alpha_label_format(format: impl Into<Option<NumericFormat>>) => LineAlpha);
forward!(fill_alpha_label_format(format: impl Into<Option<NumericFormat>>) => FillAlpha);
forward!(significance_mark_style(style: SignificanceMarkStyle) => SignificanceStyle);
impl<K: kind::TextAnnotation> PlotAdapter<'_, K> {
    /// Attach an explicit top-left panel identifier.
    pub fn panel_tag(mut self, text: impl Into<Text>) -> crate::Result<Self> {
        self.plot = self.plot.panel_tag(text)?;
        Ok(self)
    }
    /// Attach an explicit identifier at the requested corner and views.
    pub fn panel_tag_with(
        mut self,
        text: impl Into<Text>,
        options: crate::elements::PanelTagOptions,
    ) -> crate::Result<Self> {
        self.plot = self.plot.panel_tag_with(text, options)?;
        Ok(self)
    }
}
forward!(text_annotation(annotation: PlotTextAnnotation) => TextAnnotation);
forward!(x_category_labels(selection: CategoryLabelSelection) => CategoricalX);
forward!(y_category_labels(selection: CategoryLabelSelection) => CategoricalY);
forward!(native_scale(enabled:bool)=>NativeScale);
forward!(category_order(order: impl Into<CategoryOrder>) => CategoryOrder);
forward!(x_category_order(order: impl Into<CategoryOrder>) => CellOptions);
forward!(y_category_order(order: impl Into<CategoryOrder>) => CellOptions);
forward!(x_window(window: lichtung_plot::coordinates::AxisWindow) => NumericX);
forward!(y_window(window: lichtung_plot::coordinates::AxisWindow) => NumericY);
forward!(x_tick_generation(generation: impl Into<lichtung_plot::coordinates::AxisTickPolicy>) => NumericX);
forward!(y_tick_generation(generation: impl Into<lichtung_plot::coordinates::AxisTickPolicy>) => NumericY);
impl<K: kind::NumericX> PlotAdapter<'_, K> {
    /// Add an x difference in the current fixed target or unique source unit.
    pub fn scale_bar(
        mut self,
        length: impl Into<lichtung_plot::coordinates::AxisBound>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.scale_bar(length)?;
        Ok(self)
    }

    /// Add a measured x difference with a corner, explicit unit or facet target.
    pub fn scale_bar_with(
        mut self,
        length: impl Into<lichtung_plot::coordinates::AxisBound>,
        options: crate::elements::ScaleBarOptions,
    ) -> crate::Result<Self> {
        self.plot = self.plot.scale_bar_with(length, options)?;
        Ok(self)
    }

    /// Read the authored primary x-axis generation policy.
    #[must_use]
    pub fn get_x_tick_generation(&self) -> lichtung_plot::coordinates::AxisTickPolicy {
        self.plot.get_x_tick_generation()
    }

    /// Forward native `x_limits` configuration for numeric or temporal bounds.
    /// Bare limits capture the current fixed target, or the unique source unit.
    /// Later target changes preserve that physical window. Pass two
    /// [`crate::units::Quantity`] endpoints to specify their own references.
    #[must_use]
    pub fn x_limits<B: Into<lichtung_plot::coordinates::AxisBound>>(
        mut self,
        min: B,
        max: B,
    ) -> Self {
        self.plot = self.plot.x_limits(min, max);
        self
    }
    /// Forward native `x_ticks` configuration for numeric or temporal positions.
    #[must_use]
    pub fn x_ticks<P: Into<lichtung_plot::coordinates::AxisValue>>(
        mut self,
        ticks: Vec<impl Into<(P, Text)>>,
    ) -> Self {
        self.plot = self.plot.x_ticks(ticks);
        self
    }
}
impl<K: kind::NumericY> PlotAdapter<'_, K> {
    /// Read the authored primary y-axis generation policy.
    #[must_use]
    pub fn get_y_tick_generation(&self) -> lichtung_plot::coordinates::AxisTickPolicy {
        self.plot.get_y_tick_generation()
    }

    /// Forward native `y_limits` configuration for numeric or temporal bounds.
    /// Bare limits capture the current fixed target, or the unique source unit.
    /// Later target changes preserve that physical window. Pass two
    /// [`crate::units::Quantity`] endpoints to specify their own references.
    #[must_use]
    pub fn y_limits<B: Into<lichtung_plot::coordinates::AxisBound>>(
        mut self,
        min: B,
        max: B,
    ) -> Self {
        self.plot = self.plot.y_limits(min, max);
        self
    }
    /// Forward native `y_ticks` configuration for numeric or temporal positions.
    #[must_use]
    pub fn y_ticks<P: Into<lichtung_plot::coordinates::AxisValue>>(
        mut self,
        ticks: Vec<impl Into<(P, Text)>>,
    ) -> Self {
        self.plot = self.plot.y_ticks(ticks);
        self
    }
}
forward!(x_tick_format(format: impl Into<Option<NumericFormat>>) => NumericX);
forward!(y_tick_format(format: impl Into<Option<NumericFormat>>) => NumericY);
forward!(x_scale(scale: AxisScale) => NumericX);
forward!(y_scale(scale: AxisScale) => NumericY);
forward!(x_reversed(reversed: bool) => NumericX);
forward!(y_reversed(reversed: bool) => NumericY);
forward!(x_minor_ticks(minor: MinorTicks) => NumericX);
forward!(y_minor_ticks(minor: MinorTicks) => NumericY);
forward!(x_minor_tick_format(format: impl Into<Option<NumericFormat>>) => NumericX);
forward!(y_minor_tick_format(format: impl Into<Option<NumericFormat>>) => NumericY);
forward!(aspect(aspect: Aspect));
forward!(coordinates(coordinates: lichtung_plot::coordinates::Coordinates));
impl<K: kind::Marker> PlotAdapter<'_, K> {
    /// Forward native `secondary_axis` configuration.
    pub fn secondary_axis(
        mut self,
        axis: lichtung_plot::coordinates::SecondaryAxis,
    ) -> crate::Result<Self> {
        self.plot = self.plot.secondary_axis(axis)?;
        Ok(self)
    }

    /// Forward native `get_secondary_axis` lookup.
    pub fn get_secondary_axis(
        &self,
        reference: &lichtung_plot::coordinates::AxisRef,
    ) -> lichtung_plot::Result<&lichtung_plot::coordinates::SecondaryAxis> {
        self.plot.get_secondary_axis(reference)
    }

    /// Forward native `secondary_tick_format` configuration.
    pub fn secondary_tick_format(
        mut self,
        axis: lichtung_plot::coordinates::AxisRef,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.secondary_tick_format(axis, format)?;
        Ok(self)
    }

    /// Forward native `secondary_minor_tick_format` configuration.
    pub fn secondary_minor_tick_format(
        mut self,
        axis: lichtung_plot::coordinates::AxisRef,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.secondary_minor_tick_format(axis, format)?;
        Ok(self)
    }

    /// Forward native `get_coordinates` lookup.
    #[must_use]
    pub fn get_coordinates(&self) -> &lichtung_plot::coordinates::Coordinates {
        self.plot.get_coordinates()
    }

    /// Forward native `coordinate_grid` configuration.
    pub fn coordinate_grid(
        mut self,
        grid: lichtung_plot::coordinates::CoordinateGrid,
    ) -> crate::Result<Self> {
        self.plot = self.plot.coordinate_grid(grid)?;
        Ok(self)
    }

    /// Forward native `component` attachment.
    pub fn component(
        mut self,
        item: impl TryInto<lichtung_plot::layout::PlotComponent, Error: Into<lichtung_plot::Error>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.component(item)?;
        Ok(self)
    }

    /// Forward native `component_with` placement.
    pub fn component_with(
        mut self,
        item: impl TryInto<lichtung_plot::layout::PlotComponent, Error: Into<lichtung_plot::Error>>,
        options: impl Into<lichtung_plot::layout::ComponentSelection>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.component_with(item, options)?;
        Ok(self)
    }

    /// Forward native `inset` attachment while retaining this adapter's lookup
    /// context, binding metadata, and exact family.
    pub fn inset(
        mut self,
        child: impl Into<crate::Plot>,
        rect: impl Into<crate::layout::LayoutRect>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.inset(child, rect)?;
        Ok(self)
    }

    /// Forward native `inset_with` attachment, including source-frame and
    /// connector options, while retaining this adapter's lookup context,
    /// binding metadata, and exact family.
    pub fn inset_with(
        mut self,
        child: impl Into<crate::Plot>,
        rect: impl Into<crate::layout::LayoutRect>,
        options: lichtung_plot::InsetOptions,
    ) -> crate::Result<Self> {
        self.plot = self.plot.inset_with(child, rect, options)?;
        Ok(self)
    }

    /// Forward native `get_components` inspection.
    #[must_use]
    pub fn get_components(&self) -> lichtung_plot::layout::PlotComponents<'_> {
        self.plot.get_components()
    }

    /// Forward native `get_grid_lines` inspection.
    #[must_use]
    pub fn get_grid_lines(&self) -> &[lichtung_plot::coordinates::GridLines] {
        self.plot.get_grid_lines()
    }

    /// Forward native `floating_axis` configuration.
    pub fn floating_axis(
        mut self,
        axis: lichtung_plot::coordinates::FloatingAxis,
    ) -> crate::Result<Self> {
        self.plot = self.plot.floating_axis(axis)?;
        Ok(self)
    }

    /// Forward native `floating_tick_format` configuration.
    pub fn floating_tick_format(
        mut self,
        name: impl Into<String>,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.floating_tick_format(name, format)?;
        Ok(self)
    }

    /// Forward native `floating_minor_tick_format` configuration.
    pub fn floating_minor_tick_format(
        mut self,
        name: impl Into<String>,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.floating_minor_tick_format(name, format)?;
        Ok(self)
    }

    /// Train and label a numeric channel in the selected unit. The selector
    /// and its original column metadata stay attached to the adapter.
    pub fn scale_target_unit(
        mut self,
        scale: impl Into<crate::scales::ScaleRef>,
        target: impl crate::units::IntoUnitTarget,
    ) -> crate::Result<Self> {
        self.plot = self.plot.scale_target_unit(scale, target)?;
        Ok(self)
    }

    /// Apply one physical relation to this channel only.
    pub fn scale_target_unit_with(
        mut self,
        scale: impl Into<crate::scales::ScaleRef>,
        target: impl crate::units::IntoUnit,
        relation: crate::units::Equivalency,
    ) -> crate::Result<Self> {
        self.plot = self.plot.scale_target_unit_with(scale, target, relation)?;
        Ok(self)
    }

    /// Restore the channel's original representation.
    pub fn clear_scale_target_unit(
        mut self,
        scale: impl Into<crate::scales::ScaleRef>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.clear_scale_target_unit(scale)?;
        Ok(self)
    }

    /// Original column measurement.
    pub fn get_scale_unit(
        &self,
        scale: impl Into<crate::scales::ScaleRef>,
    ) -> crate::Result<Option<&crate::units::Unit>> {
        self.plot.get_scale_unit(scale)
    }

    /// Unresolved display policy, including automatic selection.
    pub fn get_scale_target_unit(
        &self,
        scale: impl Into<crate::scales::ScaleRef>,
    ) -> crate::Result<Option<&crate::units::UnitTarget>> {
        self.plot.get_scale_target_unit(scale)
    }

    /// Explicit relation used for a fixed scale target.
    pub fn get_scale_equivalency(
        &self,
        scale: impl Into<crate::scales::ScaleRef>,
    ) -> crate::Result<Option<crate::units::Equivalency>> {
        self.plot.get_scale_equivalency(scale)
    }

    /// Effective unit after automatic selection and sharing.
    pub fn get_effective_scale_unit(
        &self,
        scale: impl Into<crate::scales::ScaleRef>,
    ) -> crate::Result<Option<crate::units::Unit>> {
        self.plot.get_effective_scale_unit(scale)
    }

    /// Exact physical bounds with the unit captured at configuration time.
    pub fn get_scale_physical_domain(
        &self,
        scale: impl Into<crate::scales::ScaleRef>,
    ) -> crate::Result<Option<crate::scales::PhysicalDomain<'_>>> {
        self.plot.get_scale_physical_domain(scale)
    }

    /// Forward native `scale_group_with` configuration.
    pub fn scale_group_with(
        mut self,
        share: lichtung_plot::scales::ScaleShare,
        members: impl IntoIterator<Item = lichtung_plot::scales::ScaleRef>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.scale_group_with(share, members)?;
        Ok(self)
    }

    /// Forward native `clear_scale_groups`.
    #[must_use]
    pub fn clear_scale_groups(mut self) -> Self {
        self.plot = self.plot.clear_scale_groups();
        self
    }

    /// Forward native `clear_scale_group`.
    pub fn clear_scale_group(mut self, index: usize) -> crate::Result<Self> {
        self.plot = self.plot.clear_scale_group(index)?;
        Ok(self)
    }

    /// Forward native `scale_groups` inspection.
    #[must_use]
    pub fn scale_groups(&self) -> &[lichtung_plot::scales::ScaleGroup] {
        self.plot.scale_groups()
    }

    /// Forward native `get_scale` resolved domain inspection.
    #[must_use]
    pub fn get_scale(&self, reference: &lichtung_plot::scales::ScaleRef) -> Option<(f64, f64)> {
        self.plot.get_scale(reference)
    }

    /// Forward native `unproject_coordinates` inverse transform inspection.
    pub fn unproject_coordinates(
        &self,
        plane_xy: [f64; 2],
    ) -> crate::Result<lichtung_plot::coordinates::Inverse2D> {
        self.plot.unproject_coordinates(plane_xy)
    }

    /// Forward native `get_aspect` inspection.
    #[must_use]
    pub fn get_aspect(&self) -> lichtung_plot::coordinates::Aspect {
        self.plot.get_aspect()
    }

    /// Forward native `secondary_axes` inspection.
    #[must_use]
    pub fn secondary_axes(
        &self,
    ) -> Vec<(
        lichtung_plot::coordinates::AxisRef,
        &lichtung_plot::coordinates::SecondaryAxis,
    )> {
        self.plot.secondary_axes()
    }

    /// Forward native `get_coordinate_grids` inspection.
    #[must_use]
    pub fn get_coordinate_grids(&self) -> &[lichtung_plot::coordinates::CoordinateGrid] {
        self.plot.get_coordinate_grids()
    }

    /// Forward native `get_floating_axes` inspection.
    #[must_use]
    pub fn get_floating_axes(&self) -> &[lichtung_plot::coordinates::FloatingAxis] {
        self.plot.get_floating_axes()
    }

    /// Whether groups use the declared numeric or temporal positions.
    #[must_use]
    pub fn get_native_scale(&self) -> bool
    where
        K: kind::NativeScale,
    {
        self.plot.get_native_scale()
    }

    /// Forward native `get_x_scale` inspection.
    #[must_use]
    pub fn get_x_scale(&self) -> &lichtung_plot::coordinates::AxisScale
    where
        K: kind::NumericX,
    {
        self.plot.get_x_scale()
    }

    /// Forward native `is_x_reversed` inspection.
    #[must_use]
    pub fn is_x_reversed(&self) -> bool
    where
        K: kind::NumericX,
    {
        self.plot.is_x_reversed()
    }

    /// Forward native `get_x_breaks` inspection.
    #[must_use]
    pub fn get_x_breaks(&self) -> &[lichtung_plot::coordinates::AxisInterval]
    where
        K: kind::NumericX,
    {
        self.plot.get_x_breaks()
    }

    /// Forward native `get_x_minor_ticks` inspection.
    #[must_use]
    pub fn get_x_minor_ticks(&self) -> &lichtung_plot::coordinates::MinorTicks
    where
        K: kind::NumericX,
    {
        self.plot.get_x_minor_ticks()
    }

    /// Forward native `get_y_scale` inspection.
    #[must_use]
    pub fn get_y_scale(&self) -> &lichtung_plot::coordinates::AxisScale
    where
        K: kind::NumericY,
    {
        self.plot.get_y_scale()
    }

    /// Forward native `is_y_reversed` inspection.
    #[must_use]
    pub fn is_y_reversed(&self) -> bool
    where
        K: kind::NumericY,
    {
        self.plot.is_y_reversed()
    }

    /// Forward native `get_y_breaks` inspection.
    #[must_use]
    pub fn get_y_breaks(&self) -> &[lichtung_plot::coordinates::AxisInterval]
    where
        K: kind::NumericY,
    {
        self.plot.get_y_breaks()
    }

    /// Forward native `get_y_minor_ticks` inspection.
    #[must_use]
    pub fn get_y_minor_ticks(&self) -> &lichtung_plot::coordinates::MinorTicks
    where
        K: kind::NumericY,
    {
        self.plot.get_y_minor_ticks()
    }

    /// Forward native `captured_collection` inspection.
    #[must_use]
    pub fn captured_collection(&self) -> Option<crate::data::CapturedCollection<'_>> {
        self.plot.captured_collection()
    }

    /// Forward native `add_with` overlay/targeting configuration (`B04` / `01a`).
    pub fn add_with(
        mut self,
        content: impl Into<lichtung_plot::elements::ElementSnapshot>,
        options: lichtung_plot::elements::Overlay,
    ) -> crate::Result<Self> {
        self.plot = self.plot.add_with(content, options)?;
        Ok(self)
    }

    /// Forward native `overlay` (`B04`).
    pub fn overlay<L: kind::ExactFamily>(
        mut self,
        other: impl Into<lichtung_plot::Plot<L>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.overlay(other.into())?;
        Ok(self)
    }

    /// Forward native `overlay_with` (`B04` / `B08`).
    pub fn overlay_with<L: kind::ExactFamily>(
        mut self,
        other: impl Into<lichtung_plot::Plot<L>>,
        options: lichtung_plot::elements::Overlay,
    ) -> crate::Result<Self> {
        self.plot = self.plot.overlay_with(other.into(), options)?;
        Ok(self)
    }

    /// Resolve original facet keys to the current occupied panel paths.
    pub fn select_panels(
        &self,
        selection: &lichtung_plot::layout::PanelSelection,
    ) -> crate::Result<lichtung_plot::elements::ViewTarget> {
        self.plot.select_panels(selection)
    }

    /// Set or clear the complete explicit theme on selected panels.
    pub fn theme_in(
        mut self,
        target: impl Into<lichtung_plot::elements::ViewTarget>,
        theme: impl Into<Option<lichtung_plot::Theme>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.theme_in(target, theme)?;
        Ok(self)
    }

    /// Read the explicit panel slot without resolving inheritance.
    pub fn get_theme_in(
        &self,
        panel: &lichtung_plot::layout::PanelPath,
    ) -> crate::Result<Option<&lichtung_plot::Theme>> {
        self.plot.get_theme_in(panel)
    }

    /// Forward native `axis_in` per-panel local axis override (`B04` / `B08`).
    pub fn axis_in(
        mut self,
        target: lichtung_plot::elements::ViewTarget,
        axis: lichtung_plot::coordinates::AxisRef,
        edit: lichtung_plot::coordinates::AxisOptions,
    ) -> crate::Result<Self> {
        self.plot = self.plot.axis_in(target, axis, edit)?;
        Ok(self)
    }

    /// Forward native `get_secondary_axis_in` (`B08`).
    pub fn get_secondary_axis_in(
        &self,
        panel: &lichtung_plot::layout::PanelPath,
        axis: &lichtung_plot::coordinates::AxisRef,
    ) -> crate::Result<lichtung_plot::coordinates::SecondaryAxis> {
        self.plot.get_secondary_axis_in(panel, axis)
    }
}
impl PlotAdapter<'static, kind::Scatter> {
    /// Construct a scatter plot by unpacking arbitrary domain point objects into owned numeric columns.
    pub fn scatter_points<T, F>(
        points: impl IntoIterator<Item = T>,
        mut unpack: F,
    ) -> crate::Result<Self>
    where
        F: FnMut(T) -> crate::Result<(f64, f64)>,
    {
        let mut count = 0_usize;
        let plot = crate::Plot::scatter_points(points, |item| {
            let pair = unpack(item)?;
            count += 1;
            Ok(pair)
        })?;
        Ok(Self::bound(plot, None, Some(count), None))
    }
}
impl<K: kind::Positioned> PlotAdapter<'_, K> {
    /// Adjust displayed marks without changing the observations. Pass
    /// `None` to restore the default placement.
    #[must_use]
    pub fn position(mut self, position: impl Into<crate::plots::Positions>) -> Self {
        self.plot = self.plot.position(position);
        self
    }

    /// Borrow the declared steps, or `None` for default placement.
    #[must_use]
    pub fn get_position(&self) -> Option<&crate::plots::Positions> {
        self.plot.get_position()
    }
}

forward!(line_color(channel:lichtung_plot::scales::PathColor)=>PathStroke);
forward!(clear_line_color()=>PathStroke);
impl<K: kind::PathStroke> PlotAdapter<'_, K> {
    /// Bind numeric colors from a column or direct values; `segments=false` selects vertices.
    pub fn line_color_numeric(
        mut self,
        segments: bool,
        values: impl crate::binding::NumericInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let copies = if segments {
            1
        } else {
            self.bindings.row_copies()
        };
        let rows = !segments && self.bindings.cell_shape().is_some();
        let bound = capture.bind_scoped(values, copies, rows, |input, source| {
            input.bind_numeric_repeated(source, "line color", copies)
        })?;

        self.bindings.source_ref = capture.reference();
        let channel = lichtung_plot::scales::ColorChannel::numeric(bound);
        self.plot = self.plot.line_color(if segments {
            lichtung_plot::scales::ColorChannel::segments(channel)
        } else {
            lichtung_plot::scales::ColorChannel::vertices(channel)
        });
        Ok(self)
    }
    /// Bind categorical colors from a column or direct values; `segments=false` selects vertices.
    pub fn line_color_categorical(
        mut self,
        segments: bool,
        values: impl crate::binding::CategoryInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let copies = if segments {
            1
        } else {
            self.bindings.row_copies()
        };
        let rows = !segments && self.bindings.cell_shape().is_some();
        let bound = capture.bind_scoped(values, copies, rows, |input, source| {
            input.bind_category_repeated(source, "line color", copies)
        })?;

        self.bindings.source_ref = capture.reference();
        let channel = lichtung_plot::scales::ColorChannel::categorical(bound);
        self.plot = self.plot.line_color(if segments {
            lichtung_plot::scales::ColorChannel::segments(channel)
        } else {
            lichtung_plot::scales::ColorChannel::vertices(channel)
        });
        Ok(self)
    }
}
impl<K: kind::ObservationPoints> PlotAdapter<'_, K> {
    /// Bind original strings or typed text in observation order, before filtering.
    pub fn labels_at(
        mut self,
        values: impl crate::binding::LabelInput,
        options: crate::elements::PointLabels,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let values = capture.labels(values, self.bindings.len)?;
        self.bindings.source_ref = capture.reference();
        self.plot = self.plot.labels_at(values, options)?;
        Ok(self)
    }

    /// Bind `point_size` using native [`crate::NumericValues`] or Polars Series/column inputs.
    pub fn point_size(
        mut self,
        values: impl crate::binding::NumericInput,
        scale: lichtung_plot::scales::SizeScale,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let copies = self.bindings.row_copies();
        let rows = self.bindings.cell_shape().is_some();
        let bound = capture.bind_scoped(values, copies, rows, |input, source| {
            input.bind_numeric_repeated(source, "point size", copies)
        })?;
        self.aligned("point size", bound.name(), bound.len())?;
        self.bindings.source_ref = capture.reference();
        self.plot = self.plot.point_size(bound, scale);
        Ok(self)
    }

    /// Forward native `point_radius` fixed-radius configuration (CSS px),
    /// retiring any previously mapped `point_size` binding.
    pub fn point_radius(mut self, radius: f64) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.point_radius(radius)?;
        Ok(self)
    }

    /// Forward native `show_point_size_legend` configuration.
    #[must_use]
    pub fn show_point_size_legend(mut self, visible: bool) -> Self {
        self.plot = self.plot.show_point_size_legend(visible);
        self
    }

    /// Forward native `point_size_legend` representative-value and optional title configuration.
    pub fn point_size_legend(
        mut self,
        values: impl lichtung_plot::scales::PointSizeLegendInput,
        title: impl lichtung_plot::text::OptionalText,
    ) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.point_size_legend(values, title)?;
        Ok(self)
    }

    /// Forward native `clear_point_size_legend_values` configuration.
    #[must_use]
    pub fn clear_point_size_legend_values(mut self) -> Self {
        self.plot = self.plot.clear_point_size_legend_values();
        self
    }

    /// Forward native `point_size_label` configuration.
    #[must_use]
    pub fn point_size_label(mut self, label: impl Into<Text>) -> Self {
        self.plot = self.plot.point_size_label(label);
        self
    }

    /// Forward native `point_size_label_format` configuration.
    #[must_use]
    pub fn point_size_label_format(mut self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.plot = self.plot.point_size_label_format(format);
        self
    }

    /// Forward native `point_color` configuration.
    ///
    /// Accepts [`lichtung_plot::scales::ColorChannel`], [`lichtung_plot::Color`],
    /// `Vec<Color>`, [`lichtung_plot::NumericValues`], or [`lichtung_plot::CategoryValues`].
    #[must_use]
    pub fn point_color(mut self, channel: impl Into<lichtung_plot::scales::ColorChannel>) -> Self {
        self.plot = self.plot.point_color(channel);
        self
    }

    /// Bind numeric `point_color` channel against this adapter's DataFrame or Series input.
    pub fn point_color_numeric(
        mut self,
        values: impl crate::binding::NumericInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let copies = self.bindings.row_copies();
        let rows = self.bindings.cell_shape().is_some();
        let bound = capture.bind_scoped(values, copies, rows, |input, source| {
            input.bind_numeric_repeated(source, "point color", copies)
        })?;
        self.aligned("point color", bound.name(), bound.len())?;
        self.bindings.source_ref = capture.reference();
        self.plot = self
            .plot
            .point_color(lichtung_plot::scales::ColorChannel::numeric(bound));
        Ok(self)
    }

    /// Bind categorical `point_color` channel against this adapter's DataFrame or Series input.
    pub fn point_color_categorical(
        mut self,
        values: impl crate::binding::CategoryInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let copies = self.bindings.row_copies();
        let rows = self.bindings.cell_shape().is_some();
        let bound = capture.bind_scoped(values, copies, rows, |input, source| {
            input.bind_category_repeated(source, "point color", copies)
        })?;
        self.aligned("point color", bound.name(), bound.len())?;
        self.bindings.source_ref = capture.reference();
        self.plot = self
            .plot
            .point_color(lichtung_plot::scales::ColorChannel::categorical(bound));
        Ok(self)
    }

    /// Bind multi-component `point_color` channel (`22a`) against adapter inputs.
    pub fn point_color_components<I: crate::binding::NumericInput>(
        mut self,
        values: impl IntoIterator<Item = I>,
        scale: lichtung_plot::scales::ComponentColorScale,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let copies = self.bindings.row_copies();
        let rows = self.bindings.cell_shape().is_some();
        let mut cols = Vec::new();
        for input in values {
            let bound = capture.bind_scoped(input, copies, rows, |i, s| {
                i.bind_numeric_repeated(s, "point color", copies)
            })?;
            self.aligned("point color", bound.name(), bound.len())?;
            cols.push(bound);
        }
        self.bindings.source_ref = capture.reference();
        self.plot = self
            .plot
            .point_color(lichtung_plot::scales::ColorChannel::components(
                cols, scale,
            )?);
        Ok(self)
    }
}
impl PlotAdapter<'_, kind::Line> {
    /// Bind `line_width` using native [`crate::NumericValues`] or Polars Series/column inputs.
    pub fn line_width(
        mut self,
        values: impl crate::binding::NumericInput,
        scale: lichtung_plot::scales::WidthScale,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let copies = self.bindings.row_copies();
        let rows = self.bindings.cell_shape().is_some();
        let bound = capture.bind_scoped(values, copies, rows, |input, source| {
            input.bind_numeric_repeated(source, "line width", copies)
        })?;
        self.aligned("line width", bound.name(), bound.len())?;
        self.bindings.source_ref = capture.reference();
        self.plot = self.plot.line_width(bound, scale);
        Ok(self)
    }

    /// Forward native `line_width_legend` configuration.
    #[must_use]
    pub fn line_width_legend(mut self, visible: bool) -> Self {
        self.plot = self.plot.line_width_legend(visible);
        self
    }

    /// Forward native `line_width_label` configuration.
    #[must_use]
    pub fn line_width_label(mut self, label: impl Into<Text>) -> Self {
        self.plot = self.plot.line_width_label(label);
        self
    }

    /// Forward native `line_width_label_format` configuration.
    #[must_use]
    pub fn line_width_label_format(mut self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.plot = self.plot.line_width_label_format(format);
        self
    }
}
impl<K: kind::NumericX> PlotAdapter<'_, K> {
    /// Forward native `x_breaks` configuration.
    pub fn x_breaks(
        mut self,
        breaks: impl IntoIterator<Item = AxisInterval>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.x_breaks(breaks)?;
        Ok(self)
    }
}
impl<K: kind::NumericY> PlotAdapter<'_, K> {
    /// Forward native `y_breaks` configuration.
    pub fn y_breaks(
        mut self,
        breaks: impl IntoIterator<Item = AxisInterval>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.y_breaks(breaks)?;
        Ok(self)
    }
}
impl<K: kind::Guides> PlotAdapter<'_, K> {
    /// Inspect single-element guides, including captured scale bar units.
    pub fn get_guides(&self) -> impl Iterator<Item = &GuideSpec> {
        self.plot.get_guides()
    }

    /// Forward native `guide_line` configuration.
    pub fn guide_line(
        mut self,
        anchor: (
            impl Into<crate::coordinates::NumericCoordinate>,
            impl Into<crate::coordinates::NumericCoordinate>,
        ),
        definition: impl Into<crate::elements::InfiniteLineSpec>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.guide_line(anchor, definition)?;
        Ok(self)
    }

    /// Forward native `guide_x_band` configuration.
    pub fn guide_x_band(
        mut self,
        lower: impl Into<crate::coordinates::NumericCoordinate>,
        upper: impl Into<crate::coordinates::NumericCoordinate>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.guide_x_band(lower, upper)?;
        Ok(self)
    }

    /// Forward native `guide_y_band` configuration.
    pub fn guide_y_band(
        mut self,
        lower: impl Into<crate::coordinates::NumericCoordinate>,
        upper: impl Into<crate::coordinates::NumericCoordinate>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.guide_y_band(lower, upper)?;
        Ok(self)
    }
}
forward!(guide(guide: GuideSpec) => Guides);
forward!(categorical_color_scale(scale: impl Into<CategoricalColorScale>) => CategoricalScale);
impl<K: kind::ContinuousColor> PlotAdapter<'_, K> {
    /// Select the domain policy while keeping the continuous mapping.
    pub fn color_range(mut self, range: crate::scales::ColorRange) -> crate::Result<Self> {
        self.plot = self.plot.color_range(range)?;
        Ok(self)
    }

    /// Read the declared range policy without training a scale.
    pub fn get_color_range(&self) -> crate::scales::ColorRange {
        self.plot.get_color_range()
    }
}

forward!(continuous_color_scale(scale: impl Into<ContinuousColorScale>) => ContinuousColor);
forward!(color_by_sign() => SignedBars);
forward!(zero_line() => ZeroLine);
forward!(hide_point_outline() => PointOutline);
forward!(gaps(policy: lichtung_plot::plots::GapPolicy) => Gaps);
impl<K: kind::Gaps> PlotAdapter<'_, K> {
    /// Read the declared missing-observation policy.
    #[must_use]
    pub fn get_gaps(&self) -> lichtung_plot::plots::GapPolicy {
        self.plot.get_gaps()
    }
}
forward!(show_markers(visible: bool) => Markers);
forward!(markers_at(selection: impl Into<lichtung_plot::elements::MarkerSelection>)=>Markers);
forward!(clear_markers_at()=>Markers);
forward!(series_key(key: impl Into<LayerKey>) => SeriesKey);

impl<K: kind::SeriesKey> PlotAdapter<'_, K> {
    /// Borrow the whole-series request before guide composition.
    pub fn get_series_key(&self) -> &LayerKey {
        self.plot.get_series_key()
    }
}

forward!(legend(policy: impl Into<LegendPolicy>) => Legend);
forward!(legend_composition(composition: LegendComposition) => Legend);
forward!(legend_content(content: LegendContent) => Legend);

impl<K: kind::Legend> PlotAdapter<'_, K> {
    /// Borrow the declared native legend content plan.
    #[must_use]
    pub fn get_legend_content(&self) -> &LegendContent {
        self.plot.get_legend_content()
    }
}

forward!(raw_overlay(overlay: RawOverlay) => RawOverlay);
forward!(estimate_status(statuses: impl IntoIterator<Item = EstimateStatus>) => EstimateStatus);
forward!(x_tick_text_layout(layout: TextLayout) => XAxisText);
forward!(y_tick_text_layout(layout: TextLayout) => YAxisText);
forward!(facet_row_text_layout(layout: TextLayout) => Facet);
forward!(facet_column_text_layout(layout: TextLayout) => Facet);
forward!(estimate_detail_text_layout(layout: TextLayout) => EstimateDetailText);
forward!(significance_text_layout(layout: TextLayout) => SignificanceStyle);
forward!(guide_text_layout(role: GuideTextRole, layout: TextLayout) => Legend);

macro_rules! family_forward {
    ($kind:ident, $name:ident($($arg:ident: $ty:ty),* $(,)?)) => {
        impl PlotAdapter<'_, kind::$kind> {
            #[doc = concat!("Forward the native ", stringify!($kind), " `", stringify!($name), "` instruction.")]
            #[must_use]
            pub fn $name(mut self, $($arg: $ty),*) -> Self {
                self.plot = self.plot.$name($($arg),*);
                self
            }
        }
    };
}
family_forward!(Heatmap, layout(layout: HeatmapLayout));
family_forward!(Heatmap, annotations(visible: bool));
family_forward!(Heatmap, cell_value_format(format: impl Into<Option<NumericFormat>>));
family_forward!(Heatmap, value_text_layout(layout: TextLayout));
family_forward!(Heatmap, null_row_text_layout(layout: TextLayout));
family_forward!(Bar, spacing(spacing: BarSpacing));
family_forward!(HorizontalBar, spacing(spacing: BarSpacing));

macro_rules! bar_extent_forwarding {
    ($($kind:ident),+ $(,)?) => {$(
        impl PlotAdapter<'_, kind::$kind> {
            /// Bind or declare the full entity width in its explicit unit.
            pub fn bar_width(
                mut self,
                width: impl crate::binding::BarWidthInput,
            ) -> std::result::Result<Self, crate::AdapterError> {
                let width = crate::binding::BarWidthInput::bind_bar_width(
                    width,
                    self.source,
                    self.bindings.source_ref.as_ref(),
                    self.bindings.len,
                    "bar_width",
                )?;
                self.plot = self.plot.bar_width(width);
                Ok(self)
            }

            /// Restore the family/theme width rule.
            #[must_use]
            pub fn clear_bar_width(mut self) -> Self {
                self.plot = self.plot.clear_bar_width();
                self
            }

            /// Read the authored width declaration.
            #[must_use]
            pub fn get_bar_width(&self) -> Option<&MarkWidth> {
                self.plot.get_bar_width()
            }

            /// Bind or declare the signed value-axis baseline.
            pub fn baseline(
                mut self,
                baseline: impl crate::binding::BaselineInput,
            ) -> std::result::Result<Self, crate::AdapterError> {
                let baseline = crate::binding::BaselineInput::bind_baseline(
                    baseline,
                    self.source,
                    self.bindings.source_ref.as_ref(),
                    self.bindings.len,
                    "baseline",
                )?;
                self.plot = self.plot.baseline(baseline);
                Ok(self)
            }

            /// Restore the family default zero baseline where applicable.
            #[must_use]
            pub fn clear_baseline(mut self) -> Self {
                self.plot = self.plot.clear_baseline();
                self
            }

            /// Read the authored baseline declaration.
            #[must_use]
            pub fn get_baseline(&self) -> Option<&Baseline> {
                self.plot.get_baseline()
            }

            /// Align the body around its category/series anchor.
            #[must_use]
            pub fn bar_align(mut self, align: BarAlign) -> Self {
                self.plot = self.plot.bar_align(align);
                self
            }

            /// Read the authored body alignment.
            #[must_use]
            pub fn get_bar_align(&self) -> BarAlign {
                self.plot.get_bar_align()
            }

            /// Read the authored spacing policy.
            #[must_use]
            pub fn get_spacing(&self) -> &BarSpacing {
                self.plot.get_spacing()
            }

            /// Attach value or authored text labels to prepared bar entities.
            pub fn bar_labels(
                mut self,
                labels: impl crate::binding::BarLabelsInput,
            ) -> std::result::Result<Self, crate::AdapterError> {
                let labels = crate::binding::BarLabelsInput::bind_bar_labels(
                    labels,
                    self.source,
                    self.bindings.source_ref.as_ref(),
                )?;
                self.plot = self.plot.bar_labels(labels);
                Ok(self)
            }

            /// Read the authored bar-label configuration.
            #[must_use]
            pub fn get_bar_labels(&self) -> Option<&crate::plots::BarLabels> {
                self.plot.get_bar_labels()
            }

            /// Remove attached bar labels.
            #[must_use]
            pub fn clear_bar_labels(mut self) -> Self {
                self.plot = self.plot.clear_bar_labels();
                self
            }

            /// Set or clear the numeric format applied to numeric bar labels.
            #[must_use]
            pub fn bar_label_format(
                mut self,
                format: impl Into<Option<NumericFormat>>,
            ) -> Self {
                self.plot = self.plot.bar_label_format(format);
                self
            }
        }
    )+};
}
bar_extent_forwarding!(Bar, HorizontalBar, StackedBar, StackedHorizontalBar);
impl PlotAdapter<'_, kind::Bar> {
    /// Bind a net intra-group gap with its explicit unit.
    pub fn spacing_gap(
        mut self,
        gap: impl crate::binding::GapInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let spacing = crate::binding::GapInput::bind_gap(
            gap,
            self.source,
            self.bindings.source_ref.as_ref(),
            self.bindings.len,
            "bar_spacing",
        )?;
        self.plot = self.plot.spacing(spacing);
        Ok(self)
    }
}
impl PlotAdapter<'_, kind::HorizontalBar> {
    /// Bind a net intra-group gap with its explicit unit.
    pub fn spacing_gap(
        mut self,
        gap: impl crate::binding::GapInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let spacing = crate::binding::GapInput::bind_gap(
            gap,
            self.source,
            self.bindings.source_ref.as_ref(),
            self.bindings.len,
            "bar_spacing",
        )?;
        self.plot = self.plot.spacing(spacing);
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::Bar> {
    /// Select the summary statistic for raw-sample cells.
    pub fn statistic(mut self, statistic: Summary) -> crate::Result<Self> {
        self.plot = self.plot.statistic(statistic)?;
        Ok(self)
    }

    /// Borrow the configured sample statistic without preparing the plot.
    pub fn get_statistic(&self) -> Option<&Summary> {
        self.plot.get_statistic()
    }

    /// Replace only the sample error policy.
    pub fn error_bar(mut self, policy: impl Into<ErrorBar>) -> crate::Result<Self> {
        self.plot = self.plot.error_bar(policy)?;
        Ok(self)
    }

    /// Borrow the sample error policy without computing intervals.
    pub fn get_error_bar(&self) -> Option<&ErrorBar> {
        self.plot.get_error_bar()
    }
}

impl PlotAdapter<'_, kind::HorizontalBar> {
    /// Select the summary statistic for raw-sample cells.
    pub fn statistic(mut self, statistic: Summary) -> crate::Result<Self> {
        self.plot = self.plot.statistic(statistic)?;
        Ok(self)
    }

    /// Borrow the configured sample statistic without preparing the plot.
    pub fn get_statistic(&self) -> Option<&Summary> {
        self.plot.get_statistic()
    }

    /// Replace only the sample error policy.
    pub fn error_bar(mut self, policy: impl Into<ErrorBar>) -> crate::Result<Self> {
        self.plot = self.plot.error_bar(policy)?;
        Ok(self)
    }

    /// Borrow the sample error policy without computing intervals.
    pub fn get_error_bar(&self) -> Option<&ErrorBar> {
        self.plot.get_error_bar()
    }
}
family_forward!(Histogram, bin_closure(closure: lichtung_plot::stats::BinClosure));
family_forward!(Histogram, bin_space(space: lichtung_plot::stats::BinSpace));
family_forward!(Histogram, bin_measure(measure: lichtung_plot::stats::BinMeasure));
impl PlotAdapter<'_, kind::Histogram> {
    /// Requested scientific coordinate for binning.
    #[must_use]
    pub fn get_bin_space(&self) -> lichtung_plot::stats::BinSpace {
        self.plot.get_bin_space()
    }

    /// Width measure of rates, including widths supplied with geometry.
    #[must_use]
    pub fn get_bin_measure(&self) -> lichtung_plot::stats::BinMeasure {
        self.plot.get_bin_measure()
    }

    /// Read the tie rule for interior boundaries.
    #[must_use]
    pub fn get_bin_closure(&self) -> lichtung_plot::stats::BinClosure {
        self.plot.get_bin_closure()
    }

    /// Read the bin sharing policy.
    #[must_use]
    pub fn get_bin_scope(&self) -> &lichtung_plot::stats::DistributionScope {
        self.plot.get_bin_scope()
    }
    /// Read the normalization policy.
    #[must_use]
    pub fn get_normalization(&self) -> &lichtung_plot::stats::DistributionNormalization {
        self.plot.get_normalization()
    }

    /// Original height statistic, before accumulation.
    #[must_use]
    pub fn get_stat(&self) -> HistogramStat {
        self.plot.get_stat()
    }
    /// Inclusive accumulation direction.
    #[must_use]
    pub fn get_cumulative(&self) -> lichtung_plot::stats::Cumulative {
        self.plot.get_cumulative()
    }
    /// Borrow the declared bin-selection rule or explicit edges.
    #[must_use]
    pub fn get_bins(&self) -> &HistogramBins {
        self.plot.get_bins()
    }

    /// Read the configured KDE overlay scaling rule.
    #[must_use]
    pub fn get_kde_overlay(&self) -> Option<lichtung_plot::plots::KdeOverlay> {
        self.plot.get_kde_overlay()
    }

    /// Read the configured histogram bin rendering element.
    #[must_use]
    pub fn get_element(&self) -> lichtung_plot::plots::HistogramElement {
        self.plot.get_element()
    }
}
family_forward!(Histogram, bins(bins: impl Into<HistogramBins>));
family_forward!(Histogram, stat(stat: HistogramStat));
family_forward!(Histogram, composite(composite: HistogramComposite));
family_forward!(Histogram, kde_overlay(overlay: lichtung_plot::plots::KdeOverlay));
family_forward!(Histogram, clear_kde_overlay());
family_forward!(Histogram, element(element: lichtung_plot::plots::HistogramElement));
family_forward!(Histogram, cumulative(direction: lichtung_plot::stats::Cumulative));
family_forward!(Density, support(lower: f64, upper: f64));
family_forward!(Density, clear_support());
family_forward!(Density, boundary(boundary: lichtung_plot::stats::DensityBoundary));
family_forward!(Density, support_norm(norm: lichtung_plot::stats::SupportNorm));
family_forward!(Density, cumulative(enabled: bool));
family_forward!(Histogram, bin_scope(scope: lichtung_plot::stats::DistributionScope));
family_forward!(Histogram, normalization(policy: lichtung_plot::stats::DistributionNormalization));
family_forward!(Density, grid_scope(scope: lichtung_plot::stats::DistributionScope));
family_forward!(Density, normalization(policy: lichtung_plot::stats::DistributionNormalization));
family_forward!(Ecdf, normalization(policy: lichtung_plot::stats::DistributionNormalization));
family_forward!(Ecdf, complementary(enabled: bool));
family_forward!(Ecdf, tail(tail: lichtung_plot::stats::EcdfTail));
family_forward!(Ecdf, stat(stat: lichtung_plot::stats::EcdfStat));
family_forward!(Qq, reference_line(line: QqLine));
impl PlotAdapter<'_, kind::Stairs> {
    /// Bind or declare the signed value-axis baseline (scalar or `n`-length vector).
    pub fn baseline(
        mut self,
        baseline: impl crate::binding::BaselineInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let baseline = crate::binding::BaselineInput::bind_baseline(
            baseline,
            self.source,
            self.bindings.source_ref.as_ref(),
            self.bindings.len,
            "baseline",
        )?;
        self.plot = self.plot.baseline(baseline);
        Ok(self)
    }

    /// Remove the baseline, returning to an open contour.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.plot = self.plot.clear_baseline();
        self
    }

    /// Read the authored baseline declaration.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&Baseline> {
        self.plot.get_baseline()
    }

    /// Enable or disable filling the stepped interval region.
    #[must_use]
    pub fn fill(mut self, enabled: bool) -> Self {
        self.plot = self.plot.fill(enabled);
        self
    }

    /// Read whether filling is enabled.
    #[must_use]
    pub fn get_fill(&self) -> bool {
        self.plot.get_fill()
    }

    /// Explicitly close an open-baseline filled stairs polygon with the endpoint chord.
    #[must_use]
    pub fn close_chord(mut self, enabled: bool) -> Self {
        self.plot = self.plot.close_chord(enabled);
        self
    }

    /// Read whether explicit endpoint chord closure is enabled.
    #[must_use]
    pub fn get_close_chord(&self) -> bool {
        self.plot.get_close_chord()
    }

    /// Swap display orientation between vertical (default) and horizontal.
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.plot.get_orientation()
    }
}
family_forward!(Regression, band(band: RegressionBand));
impl PlotAdapter<'_, kind::Line> {
    /// Set the shared dual-axis geometry template between adjacent sorted observations.
    pub fn connection(mut self, template: ConnectionTemplate) -> crate::Result<Self> {
        self.plot = self.plot.connection(template)?;
        Ok(self)
    }

    /// Borrow the declared line connection template.
    #[must_use]
    pub fn get_connection(&self) -> Option<&ConnectionTemplate> {
        self.plot.get_connection()
    }
}

impl PlotAdapter<'_, kind::LinePath> {
    /// Set the shared dual-axis geometry template between adjacent source-order points.
    pub fn connection(mut self, template: ConnectionTemplate) -> crate::Result<Self> {
        self.plot = self.plot.connection(template)?;
        Ok(self)
    }

    /// Borrow the declared line path connection template.
    #[must_use]
    pub fn get_connection(&self) -> Option<&ConnectionTemplate> {
        self.plot.get_connection()
    }

    /// Attach a normal-direction error band evaluated along the source-order path
    /// in the declared metric.
    pub fn normal_band(
        mut self,
        error: impl crate::binding::NumericInput,
        metric: impl Into<Option<lichtung_plot::plots::NormalMetric>>,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let error = capture.bind(error, 1, |input, src| {
            input.bind_numeric(src, "normal_error")
        })?;
        self.aligned("normal_error", error.name(), error.len())?;
        self.plot = self.plot.normal_band(error, metric);
        Ok(self)
    }

    /// Supply explicit 2D normal vectors (`[n, 2]`) from two aligned columns
    /// (such as `["nx", "ny"]`) for an existing [`Self::normal_band`].
    pub fn normals(
        mut self,
        normals: impl crate::binding::ColumnsInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let capture = self.capture();
        let (columns, info, _units) = capture.columns(normals)?;
        if columns.len() != 2 {
            return Err(crate::error::binding(
                "normals",
                format!(
                    "expected 2 columns for normal vectors [n, 2], got {}",
                    columns.len()
                ),
            ));
        }
        let col_x = crate::numeric::values(&columns[0])?;
        let col_y = crate::numeric::values(&columns[1])?;
        if col_x.len() != col_y.len() {
            return Err(crate::error::binding(
                "normals",
                format!(
                    "normal vector columns have mismatched lengths {} and {}",
                    col_x.len(),
                    col_y.len()
                ),
            ));
        }
        let rows = col_x.len();
        let mut flat = Vec::with_capacity(rows.saturating_mul(2));
        for row in 0..rows {
            flat.push(col_x[row]);
            flat.push(col_y[row]);
        }
        let array = lichtung_plot::data::NdArray::nullable([rows, 2], flat)?.with_source(info);
        self.plot = self.plot.normals(array)?;
        Ok(self)
    }

    /// Supply explicit 2D normal vectors (`[n, 2]`) from a native [`lichtung_plot::data::NdArray`]
    /// for an existing [`Self::normal_band`].
    pub fn normals_array(
        mut self,
        normals: lichtung_plot::data::NdArray<f64, 2>,
    ) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.normals(normals)?;
        Ok(self)
    }

    /// Clear any declared normal-direction error band and supplied normals.
    #[must_use]
    pub fn clear_normal_band(mut self) -> Self {
        self.plot = self.plot.clear_normal_band();
        self
    }

    /// Clear supplied explicit normals while retaining the normal-band error and metric.
    #[must_use]
    pub fn clear_normals(mut self) -> Self {
        self.plot = self.plot.clear_normals();
        self
    }

    /// Read the declared normal-band metric, or `None` when no normal band is configured.
    #[must_use]
    pub fn get_normal_metric(&self) -> Option<lichtung_plot::plots::NormalMetric> {
        self.plot.get_normal_metric()
    }
}
family_forward!(LinePath, style(style: LinePathStyle));
family_forward!(Step, step_where(where_: lichtung_plot::plots::StepWhere));
impl PlotAdapter<'_, kind::Step> {
    /// Read the configured step transition rule.
    #[must_use]
    pub fn get_step_where(&self) -> lichtung_plot::plots::StepWhere {
        self.plot.get_step_where()
    }
}
family_forward!(Raincloud, hue_label(label: impl Into<Text>));
family_forward!(Raincloud, clear_hue_label_style());
family_forward!(Raincloud, clear_hue_label_layout());
family_forward!(Coefficient, reference_line(value: f64));
family_forward!(Interaction, connectors(visible: bool));
family_forward!(Interaction, styles(styles: impl IntoIterator<Item = InteractionStyle>));
family_forward!(Waffle,rounding(rule:crate::plots::WaffleRounding));
family_forward!(Waffle,order(order:crate::plots::WaffleOrder));
family_forward!(Waffle,start(start:crate::plots::WaffleStart));
impl PlotAdapter<'_, kind::Waffle> {
    /// Fix grid dimensions.
    pub fn grid(mut self, rows: usize, columns: usize) -> crate::Result<Self> {
        self.plot = self.plot.grid(rows, columns)?;
        Ok(self)
    }
    /// Set the grid rows.
    pub fn rows(mut self, value: usize) -> crate::Result<Self> {
        self.plot = self.plot.rows(value)?;
        Ok(self)
    }
    /// Set the grid columns.
    pub fn columns(mut self, value: usize) -> crate::Result<Self> {
        self.plot = self.plot.columns(value)?;
        Ok(self)
    }
    /// Set the grid unit value.
    pub fn unit_value(mut self, value: f64) -> crate::Result<Self> {
        self.plot = self.plot.unit_value(value)?;
        Ok(self)
    }
    /// Set the grid gap.
    pub fn gap(mut self, value: f64) -> crate::Result<Self> {
        self.plot = self.plot.gap(value)?;
        Ok(self)
    }
}
family_forward!(Waterfall, base(value: f64));
family_forward!(Waterfall, connectors(visible: bool));
family_forward!(Waterfall, terminal_total(visible: bool));
family_forward!(Waterfall, direction_cues(visible: bool));
family_forward!(Waterfall, total_format(format: impl Into<Option<NumericFormat>>));
family_forward!(Waterfall, total_labels(labels: WaterfallLabels));
family_forward!(Waterfall, total_text_layout(layout: TextLayout));
impl PlotAdapter<'_, kind::Waterfall> {
    /// Whether connector lines are shown.
    #[must_use]
    pub fn get_connectors(&self) -> bool {
        self.plot.get_connectors()
    }
    /// Whether extra terminal total annotations and reference lines are shown.
    #[must_use]
    pub fn get_terminal_total(&self) -> bool {
        self.plot.get_terminal_total()
    }
    /// Whether explicit direction cues are shown.
    #[must_use]
    pub fn get_direction_cues(&self) -> bool {
        self.plot.get_direction_cues()
    }
}
impl PlotAdapter<'_, kind::Density> {
    /// Read the grid sharing policy.
    #[must_use]
    pub fn get_grid_scope(&self) -> &lichtung_plot::stats::DistributionScope {
        self.plot.get_grid_scope()
    }
    /// Read the population used to normalize each group.
    #[must_use]
    pub fn get_normalization(&self) -> &lichtung_plot::stats::DistributionNormalization {
        self.plot.get_normalization()
    }
    /// Read the explicit evaluation interval, if any.
    #[must_use]
    pub fn get_support(&self) -> Option<(f64, f64)> {
        self.plot.get_support()
    }

    /// Read the boundary policy.
    #[must_use]
    pub fn get_boundary(&self) -> lichtung_plot::stats::DensityBoundary {
        self.plot.get_boundary()
    }

    /// Read the probability mass convention.
    #[must_use]
    pub fn get_support_norm(&self) -> lichtung_plot::stats::SupportNorm {
        self.plot.get_support_norm()
    }

    /// Whether to draw the cumulative probability.
    #[must_use]
    pub fn get_cumulative(&self) -> bool {
        self.plot.get_cumulative()
    }
}

impl PlotAdapter<'_, kind::Ecdf> {
    /// Read the configured empirical tail direction.
    #[must_use]
    pub fn get_tail(&self) -> lichtung_plot::stats::EcdfTail {
        self.plot.get_tail()
    }
    /// Whether the tail is the strict complementary `X > x`.
    #[must_use]
    pub fn get_complementary(&self) -> bool {
        self.plot.get_complementary()
    }
    /// Read the configured vertical statistic.
    #[must_use]
    pub fn get_stat(&self) -> lichtung_plot::stats::EcdfStat {
        self.plot.get_stat()
    }
    /// Read the population used to normalize the statistic.
    #[must_use]
    pub fn get_normalization(&self) -> &lichtung_plot::stats::DistributionNormalization {
        self.plot.get_normalization()
    }
}

impl PlotAdapter<'_, kind::Stem> {
    /// Bind or declare the signed value-axis baseline.
    pub fn baseline(
        mut self,
        baseline: impl crate::binding::BaselineInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let baseline = crate::binding::BaselineInput::bind_baseline(
            baseline,
            self.source,
            self.bindings.source_ref.as_ref(),
            self.bindings.len,
            "baseline",
        )?;
        self.plot = self.plot.baseline(baseline);
        Ok(self)
    }

    /// Restore the default zero baseline.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.plot = self.plot.clear_baseline();
        self
    }

    /// Read the authored baseline declaration.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&Baseline> {
        self.plot.get_baseline()
    }

    /// Select the stem endpoint head marker.
    #[must_use]
    pub fn head(mut self, head: lichtung_plot::plots::StemHead) -> Self {
        self.plot = self.plot.head(head);
        self
    }

    /// Read the authored stem head policy.
    #[must_use]
    pub fn get_head(&self) -> lichtung_plot::plots::StemHead {
        self.plot.get_head()
    }

    /// Select the stem orientation (`Vertical` or `Horizontal`).
    #[must_use]
    pub fn orientation(mut self, orientation: lichtung_plot::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the authored stem orientation.
    #[must_use]
    pub fn get_orientation(&self) -> lichtung_plot::coordinates::Orientation {
        self.plot.get_orientation()
    }
}

impl PlotAdapter<'_, kind::Horizon> {
    /// Bind or declare the signed value-axis baseline (default constant `0.0`).
    pub fn baseline(
        mut self,
        baseline: impl crate::binding::BaselineInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let baseline = crate::binding::BaselineInput::bind_baseline(
            baseline,
            self.source,
            self.bindings.source_ref.as_ref(),
            self.bindings.len,
            "baseline",
        )?;
        self.plot = self.plot.baseline(baseline);
        Ok(self)
    }

    /// Restore the default constant zero baseline.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.plot = self.plot.clear_baseline();
        self
    }

    /// Read the authored baseline declaration.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&Baseline> {
        self.plot.get_baseline()
    }

    /// Select how adjacent observations are joined (`Linear`, `StepPre`, `StepPost`, or `StepMid`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: lichtung_plot::plots::FillInterpolate) -> Self {
        self.plot = self.plot.interpolate(interpolate);
        self
    }

    /// Read the authored interpolation rule.
    #[must_use]
    pub fn get_interpolate(&self) -> lichtung_plot::plots::FillInterpolate {
        self.plot.get_interpolate()
    }

    /// Choose the layer count per sign.
    pub fn bands(mut self, n: usize) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.bands(n)?;
        Ok(self)
    }
    /// Set the common difference width.
    pub fn band_width(mut self, w: f64) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.band_width(w)?;
        Ok(self)
    }
    /// Restore automatic training.
    #[must_use]
    pub fn clear_band_width(mut self) -> Self {
        self.plot = self.plot.clear_band_width();
        self
    }
    /// Set negative side policy.
    #[must_use]
    pub fn negative(mut self, mode: lichtung_plot::plots::HorizonNegative) -> Self {
        self.plot = self.plot.negative(mode);
        self
    }
    /// Permit explicit saturation.
    #[must_use]
    pub fn saturate(mut self, allow: bool) -> Self {
        self.plot = self.plot.saturate(allow);
        self
    }
    /// Read the band count.
    #[must_use]
    pub fn get_bands(&self) -> usize {
        self.plot.get_bands()
    }
    /// Read the authored width.
    #[must_use]
    pub fn get_band_width(&self) -> Option<f64> {
        self.plot.get_band_width()
    }
    /// Read negative policy.
    #[must_use]
    pub fn get_negative(&self) -> lichtung_plot::plots::HorizonNegative {
        self.plot.get_negative()
    }
    /// Read saturation policy.
    #[must_use]
    pub fn get_saturate(&self) -> bool {
        self.plot.get_saturate()
    }
}
impl PlotAdapter<'_, kind::Area> {
    /// Bind or declare the signed value-axis baseline (default constant `0.0`).
    pub fn baseline(
        mut self,
        baseline: impl crate::binding::BaselineInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let baseline = crate::binding::BaselineInput::bind_baseline(
            baseline,
            self.source,
            self.bindings.source_ref.as_ref(),
            self.bindings.len,
            "baseline",
        )?;
        self.plot = self.plot.baseline(baseline);
        Ok(self)
    }

    /// Restore the default constant zero baseline.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.plot = self.plot.clear_baseline();
        self
    }

    /// Read the authored baseline declaration.
    #[must_use]
    pub fn get_baseline(&self) -> Option<&Baseline> {
        self.plot.get_baseline()
    }

    /// Select how adjacent observations are joined (`Linear`, `StepPre`, `StepPost`, or `StepMid`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: lichtung_plot::plots::FillInterpolate) -> Self {
        self.plot = self.plot.interpolate(interpolate);
        self
    }

    /// Read the authored interpolation rule.
    #[must_use]
    pub fn get_interpolate(&self) -> lichtung_plot::plots::FillInterpolate {
        self.plot.get_interpolate()
    }

    /// Select vertical (default) or horizontal display orientation without altering data roles.
    #[must_use]
    pub fn orientation(mut self, orientation: lichtung_plot::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the authored display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> lichtung_plot::coordinates::Orientation {
        self.plot.get_orientation()
    }
}

impl PlotAdapter<'_, kind::Ribbon> {
    /// Bind an observation-aligned boolean mask selecting active adjacent spans.
    pub fn where_true(
        mut self,
        mask: impl crate::binding::BooleanInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        if mask.cell_shape(self.source)?.is_some() {
            return Err(crate::error::binding(
                "where",
                "expected one Boolean variable, not a cell grid",
            ));
        }
        let capture = self.capture();
        let values = capture.bind(mask, 1, |input, source| input.bind_boolean(source, "where"))?;
        self.aligned("where", values.name(), values.len())?;
        self.plot = self.plot.where_true(values);
        Ok(self)
    }

    /// Clear any boolean mask, filling all valid adjacent spans.
    #[must_use]
    pub fn clear_where(mut self) -> Self {
        self.plot = self.plot.clear_where();
        self
    }

    /// Borrow the authored boolean mask, if set.
    #[must_use]
    pub fn get_where(&self) -> Option<&crate::BooleanValues> {
        self.plot.get_where()
    }

    /// Select how adjacent observations are joined (`Linear`, `StepPre`, `StepPost`, or `StepMid`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: lichtung_plot::plots::FillInterpolate) -> Self {
        self.plot = self.plot.interpolate(interpolate);
        self
    }

    /// Read the authored interpolation rule.
    #[must_use]
    pub fn get_interpolate(&self) -> lichtung_plot::plots::FillInterpolate {
        self.plot.get_interpolate()
    }

    /// Select vertical (default) or horizontal display orientation without altering data roles.
    #[must_use]
    pub fn orientation(mut self, orientation: lichtung_plot::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the authored display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> lichtung_plot::coordinates::Orientation {
        self.plot.get_orientation()
    }
}

impl PlotAdapter<'_, kind::FillBetween> {
    /// Select a fill condition (`Above`, `Below`, or `Mask`), or `None` to fill all valid regions.
    #[must_use]
    pub fn condition(
        mut self,
        condition: impl Into<Option<lichtung_plot::plots::FillCondition>>,
    ) -> Self {
        self.plot = self.plot.condition(condition);
        self
    }

    /// Clear any fill condition, returning to filling all valid regions between `first` and `second`.
    #[must_use]
    pub fn clear_condition(mut self) -> Self {
        self.plot = self.plot.clear_condition();
        self
    }

    /// Borrow the authored fill condition, if any.
    #[must_use]
    pub fn get_condition(&self) -> Option<&lichtung_plot::plots::FillCondition> {
        self.plot.get_condition()
    }

    /// Bind an observation-aligned boolean mask (`FillCondition::Mask`) from the source or directly.
    pub fn where_true(
        mut self,
        mask: impl crate::binding::BooleanInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        if mask.cell_shape(self.source)?.is_some() {
            return Err(crate::error::binding(
                "where",
                "expected one Boolean variable, not a cell grid",
            ));
        }
        let capture = self.capture();
        let values = capture.bind(mask, 1, |input, source| input.bind_boolean(source, "where"))?;
        self.aligned("where", values.name(), values.len())?;
        self.plot = self.plot.where_true(values);
        Ok(self)
    }

    /// Borrow the bound boolean mask when `FillCondition::Mask` is active.
    #[must_use]
    pub fn get_where(&self) -> Option<&crate::BooleanValues> {
        self.plot.get_where()
    }

    /// Select how adjacent observations are joined (`Linear`, `StepPre`, `StepPost`, or `StepMid`).
    #[must_use]
    pub fn interpolate(mut self, interpolate: lichtung_plot::plots::FillInterpolate) -> Self {
        self.plot = self.plot.interpolate(interpolate);
        self
    }

    /// Read the authored interpolation rule.
    #[must_use]
    pub fn get_interpolate(&self) -> lichtung_plot::plots::FillInterpolate {
        self.plot.get_interpolate()
    }

    /// Select vertical (default) or horizontal display orientation without altering data roles.
    #[must_use]
    pub fn orientation(mut self, orientation: lichtung_plot::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the authored display orientation.
    #[must_use]
    pub fn get_orientation(&self) -> lichtung_plot::coordinates::Orientation {
        self.plot.get_orientation()
    }
}

impl PlotAdapter<'_, kind::Errorbar> {
    /// Select the center representation (`Point`, `Line`, `LinePoints`, or `None`).
    #[must_use]
    pub fn center(mut self, center: lichtung_plot::plots::ErrorbarCenter) -> Self {
        self.plot = self.plot.center(center);
        self
    }

    /// Read the authored center representation.
    #[must_use]
    pub fn get_center(&self) -> lichtung_plot::plots::ErrorbarCenter {
        self.plot.get_center()
    }

    /// Select the cap policy (`Theme`, `None`, or `Px(width)`).
    pub fn caps(mut self, caps: lichtung_plot::plots::ErrorbarCaps) -> lichtung_plot::Result<Self> {
        self.plot = self.plot.caps(caps)?;
        Ok(self)
    }

    /// Read the authored cap policy.
    #[must_use]
    pub fn get_caps(&self) -> lichtung_plot::plots::ErrorbarCaps {
        self.plot.get_caps()
    }

    /// Control whether arms draw below or above centers.
    #[must_use]
    pub fn arm_order(mut self, order: lichtung_plot::plots::ErrorbarArmOrder) -> Self {
        self.plot = self.plot.arm_order(order);
        self
    }

    /// Read the authored arm draw order.
    #[must_use]
    pub fn get_arm_order(&self) -> lichtung_plot::plots::ErrorbarArmOrder {
        self.plot.get_arm_order()
    }

    /// Override the stroke color of error arms, caps, and limit markers.
    #[must_use]
    pub fn arm_color(mut self, color: lichtung_plot::Color) -> Self {
        self.plot = self.plot.arm_color(color);
        self
    }

    /// Restore series/theme-inherited arm color.
    #[must_use]
    pub fn clear_arm_color(mut self) -> Self {
        self.plot = self.plot.clear_arm_color();
        self
    }

    /// Read the explicit arm color override, if any.
    #[must_use]
    pub fn get_arm_color(&self) -> Option<lichtung_plot::Color> {
        self.plot.get_arm_color()
    }

    /// Override the error arm stroke width in CSS pixels.
    pub fn arm_width(mut self, width_px: f64) -> lichtung_plot::Result<Self> {
        self.plot = self.plot.arm_width(width_px)?;
        Ok(self)
    }

    /// Restore the theme arm stroke width.
    #[must_use]
    pub fn clear_arm_width(mut self) -> Self {
        self.plot = self.plot.clear_arm_width();
        self
    }

    /// Read the explicit arm stroke width override in CSS pixels, if any.
    #[must_use]
    pub fn get_arm_width(&self) -> Option<f64> {
        self.plot.get_arm_width()
    }

    /// Override the error arm dash pattern.
    #[must_use]
    pub fn arm_pattern(mut self, pattern: lichtung_plot::style::LinePattern) -> Self {
        self.plot = self.plot.arm_pattern(pattern);
        self
    }

    /// Restore the theme arm dash pattern.
    #[must_use]
    pub fn clear_arm_pattern(mut self) -> Self {
        self.plot = self.plot.clear_arm_pattern();
        self
    }

    /// Read the explicit arm dash pattern override, if any.
    #[must_use]
    pub fn get_arm_pattern(&self) -> Option<&lichtung_plot::style::LinePattern> {
        self.plot.get_arm_pattern()
    }

    /// Override the cap and limit-marker stroke width in CSS pixels.
    pub fn cap_width(mut self, width_px: f64) -> lichtung_plot::Result<Self> {
        self.plot = self.plot.cap_width(width_px)?;
        Ok(self)
    }

    /// Restore the cap stroke width to inherit the arm width.
    #[must_use]
    pub fn clear_cap_width(mut self) -> Self {
        self.plot = self.plot.clear_cap_width();
        self
    }

    /// Read the explicit cap stroke width override in CSS pixels, if any.
    #[must_use]
    pub fn get_cap_width(&self) -> Option<f64> {
        self.plot.get_cap_width()
    }

    /// Read the original composite [`lichtung_plot::data::ErrorArms`] declaration.
    #[must_use]
    pub fn get_arms(&self) -> &lichtung_plot::data::ErrorArms {
        self.plot.get_arms()
    }
}

impl PlotAdapter<'_, kind::Rugplot> {
    /// Select which panel edge hosts the rug ticks (`Bottom` by default).
    #[must_use]
    pub fn side(mut self, side: lichtung_plot::coordinates::AxisSide) -> Self {
        self.plot = self.plot.side(side);
        self
    }

    /// Read the authored rug edge.
    #[must_use]
    pub fn get_side(&self) -> lichtung_plot::coordinates::AxisSide {
        self.plot.get_side()
    }

    /// Set the tick length as a fraction of the perpendicular panel extent.
    #[must_use]
    pub fn length(
        mut self,
        length: impl Into<Option<lichtung_plot::layout::RelativeSpacing>>,
    ) -> Self {
        self.plot = self.plot.length(length);
        self
    }

    /// Read the explicit tick length fraction, or `None` for the theme default.
    #[must_use]
    pub fn get_length(&self) -> Option<&lichtung_plot::layout::RelativeSpacing> {
        self.plot.get_length()
    }

    /// Restore the theme default tick length.
    #[must_use]
    pub fn clear_length(mut self) -> Self {
        self.plot = self.plot.clear_length();
        self
    }

    /// Set the perpendicular baseline anchor (`RugBaseline::Edge` by default).
    #[must_use]
    pub fn baseline(mut self, baseline: lichtung_plot::plots::RugBaseline) -> Self {
        self.plot = self.plot.baseline(baseline);
        self
    }

    /// Read the authored rug baseline.
    #[must_use]
    pub fn get_baseline(&self) -> lichtung_plot::plots::RugBaseline {
        self.plot.get_baseline()
    }

    /// Restore the default panel-edge baseline.
    #[must_use]
    pub fn clear_baseline(mut self) -> Self {
        self.plot = self.plot.clear_baseline();
        self
    }
}

impl PlotAdapter<'_, kind::Eventplot> {
    /// Bind categorical lane identities on a flat `Eventplot::new` / `from_data` input.
    pub fn lane(mut self, lanes: impl CategoryInput) -> BindingResult<Self> {
        let lanes = self.capture().bind(lanes, 1, |input, source| {
            input.bind_category(source, "lane")
        })?;
        self.plot = self.plot.lane(lanes)?;
        Ok(self)
    }

    /// Clear the optional categorical lane column.
    #[must_use]
    pub fn clear_lane(mut self) -> Self {
        self.plot = self.plot.clear_lane();
        self
    }

    /// Bind per-lane center coordinates (`DataRole::LineOffsets`) in the lane domain.
    pub fn line_offsets(mut self, offsets: impl crate::input::AxisInput) -> BindingResult<Self> {
        let offsets = offsets.bind_axis(None, "line_offsets")?;
        self.plot = self.plot.line_offsets(offsets)?;
        Ok(self)
    }

    /// Clear per-lane center coordinates.
    #[must_use]
    pub fn clear_line_offsets(mut self) -> Self {
        self.plot = self.plot.clear_line_offsets();
        self
    }

    /// Bind per-lane full tick lengths (`DataRole::LineLengths`) in the lane domain.
    pub fn line_lengths(mut self, lengths: impl crate::input::AxisInput) -> BindingResult<Self> {
        let lengths = lengths.bind_axis(None, "line_lengths")?;
        self.plot = self.plot.line_lengths(lengths)?;
        Ok(self)
    }

    /// Clear per-lane full tick lengths.
    #[must_use]
    pub fn clear_line_lengths(mut self) -> Self {
        self.plot = self.plot.clear_line_lengths();
        self
    }

    /// Select the eventplot orientation (`Horizontal` by default).
    #[must_use]
    pub fn orientation(mut self, orientation: lichtung_plot::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the authored eventplot orientation.
    #[must_use]
    pub fn get_orientation(&self) -> lichtung_plot::coordinates::Orientation {
        self.plot.get_orientation()
    }

    /// Set the fixed style tick length fraction (`[0, 1]`).
    #[must_use]
    pub fn length(
        mut self,
        length: impl Into<Option<lichtung_plot::layout::RelativeSpacing>>,
    ) -> Self {
        self.plot = self.plot.length(length);
        self
    }

    /// Read the explicit fixed style tick length fraction, or `None` for the default.
    #[must_use]
    pub fn get_length(&self) -> Option<&lichtung_plot::layout::RelativeSpacing> {
        self.plot.get_length()
    }

    /// Restore the default style tick length.
    #[must_use]
    pub fn clear_length(mut self) -> Self {
        self.plot = self.plot.clear_length();
        self
    }
}

impl PlotAdapter<'_, kind::Dotplot> {
    /// Select the sample binning strategy (`dotdensity` by default, or `histodot`).
    #[must_use]
    pub fn binning(mut self, spec: lichtung_plot::plots::DotplotBinning) -> Self {
        self.plot = self.plot.binning(spec);
        self
    }

    /// Read the configured sample binning specification.
    #[must_use]
    pub fn get_binning(&self) -> &lichtung_plot::plots::DotplotBinning {
        self.plot.get_binning()
    }

    /// Select which observed groups share a binning scope (`Group` by default).
    #[must_use]
    pub fn bin_scope(mut self, scope: lichtung_plot::stats::DistributionScope) -> Self {
        self.plot = self.plot.bin_scope(scope);
        self
    }

    /// Read the configured binning scope.
    #[must_use]
    pub fn get_bin_scope(&self) -> &lichtung_plot::stats::DistributionScope {
        self.plot.get_bin_scope()
    }

    /// Select equal-probability quantile dot mode with `count` representative dots.
    pub fn quantiles(mut self, count: usize) -> BindingResult<Self> {
        self.plot = self.plot.quantiles(count)?;
        Ok(self)
    }

    /// Read the configured equal-probability quantile dot count, if set.
    #[must_use]
    pub fn get_quantiles(&self) -> Option<usize> {
        self.plot.get_quantiles()
    }

    /// Select the stacking layout for equal-probability quantile dotplots (`Stack` by default).
    #[must_use]
    pub fn layout(mut self, layout: lichtung_plot::plots::QuantileDotLayout) -> Self {
        self.plot = self.plot.layout(layout);
        self
    }

    /// Read the configured quantile dot layout.
    #[must_use]
    pub fn get_layout(&self) -> lichtung_plot::plots::QuantileDotLayout {
        self.plot.get_layout()
    }

    /// Select the stacking direction (`Up` by default).
    #[must_use]
    pub fn stack_direction(mut self, direction: lichtung_plot::plots::StackDirection) -> Self {
        self.plot = self.plot.stack_direction(direction);
        self
    }

    /// Read the configured stacking direction.
    #[must_use]
    pub fn get_stack_direction(&self) -> lichtung_plot::plots::StackDirection {
        self.plot.get_stack_direction()
    }

    /// Set the positive finite dot diameter scale multiplier (default `1.0`).
    pub fn dot_size(mut self, size: f64) -> BindingResult<Self> {
        self.plot = self.plot.dot_size(size)?;
        Ok(self)
    }

    /// Read the configured dot diameter scale multiplier.
    #[must_use]
    pub fn get_dot_size(&self) -> f64 {
        self.plot.get_dot_size()
    }

    /// Set the positive finite vertical spacing ratio between stacked dots (default `1.0`).
    pub fn stack_ratio(mut self, ratio: f64) -> BindingResult<Self> {
        self.plot = self.plot.stack_ratio(ratio)?;
        Ok(self)
    }

    /// Read the configured stack spacing ratio.
    #[must_use]
    pub fn get_stack_ratio(&self) -> f64 {
        self.plot.get_stack_ratio()
    }

    /// Select the dotplot orientation (`Horizontal` by default).
    #[must_use]
    pub fn orientation(mut self, orientation: lichtung_plot::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the configured dotplot orientation.
    #[must_use]
    pub fn get_orientation(&self) -> lichtung_plot::coordinates::Orientation {
        self.plot.get_orientation()
    }
}

impl PlotAdapter<'_, kind::Timeline> {
    /// Bind categorical lane identities (`DataRole::Lane`), mutually exclusive with `lane_extent`.
    pub fn lane(mut self, lanes: impl CategoryInput) -> BindingResult<Self> {
        let capture = self.capture();
        let lanes = capture.bind(lanes, 1, |input, source| {
            input.bind_category(source, "lane")
        })?;
        self.bindings.source_ref = capture.reference();
        self.plot = self.plot.lane(lanes)?;
        Ok(self)
    }

    /// Clear the optional categorical lane column.
    #[must_use]
    pub fn clear_lane(mut self) -> Self {
        self.plot = self.plot.clear_lane();
        self
    }

    /// Bind paired per-entity vertical lower bounds and positive full heights
    /// (`DataRole::LaneLower` and `DataRole::LaneHeight`).
    pub fn lane_extent(
        mut self,
        lane_lower: impl crate::input::AxisInput,
        lane_height: impl crate::input::AxisInput,
    ) -> BindingResult<Self> {
        let capture = self.capture();
        let lower = capture.bind(lane_lower, 1, |input, source| {
            input.bind_axis(source, "lane_lower")
        })?;
        let height = capture.bind(lane_height, 1, |input, source| {
            input.bind_axis(source, "lane_height")
        })?;
        self.bindings.source_ref = capture.reference();
        self.plot = self.plot.lane_extent(lower, height)?;
        Ok(self)
    }

    /// Clear per-entity `lane_lower`/`lane_height`.
    #[must_use]
    pub fn clear_lane_extent(mut self) -> Self {
        self.plot = self.plot.clear_lane_extent();
        self
    }

    /// Select categorical overlap placement (`Overlay` by default, or `Pack`).
    #[must_use]
    pub fn overlap(mut self, overlap: lichtung_plot::plots::TimelineOverlap) -> Self {
        self.plot = self.plot.overlap(overlap);
        self
    }

    /// Read the authored timeline overlap placement.
    #[must_use]
    pub fn get_overlap(&self) -> lichtung_plot::plots::TimelineOverlap {
        self.plot.get_overlap()
    }

    /// Restore the default `Overlay` overlap placement.
    #[must_use]
    pub fn clear_overlap(mut self) -> Self {
        self.plot = self.plot.clear_overlap();
        self
    }
}

impl PlotAdapter<'_, kind::Ohlc> {
    /// Select the OHLC mark style (`OhlcStyle::Candle` by default, or `OhlcStyle::Ticks`).
    #[must_use]
    pub fn style(mut self, style: lichtung_plot::plots::OhlcStyle) -> Self {
        self.plot = self.plot.style(style);
        self
    }

    /// Read the authored OHLC style without preparing the plot.
    #[must_use]
    pub fn get_style(&self) -> lichtung_plot::plots::OhlcStyle {
        self.plot.get_style()
    }

    /// Restore the default `OhlcStyle::Candle` representation.
    #[must_use]
    pub fn clear_style(mut self) -> Self {
        self.plot = self.plot.clear_style();
        self
    }

    /// Bind or declare the full OHLC entity width in its explicit unit (`px`, `data`, or `duration`).
    pub fn bar_width(
        mut self,
        width: impl crate::binding::BarWidthInput,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let width = crate::binding::BarWidthInput::bind_bar_width(
            width,
            self.source,
            self.bindings.source_ref.as_ref(),
            self.bindings.len,
            "bar_width",
        )?;
        self.plot = self.plot.bar_width(width);
        Ok(self)
    }

    /// Restore automatic local positive-spacing bar width.
    #[must_use]
    pub fn clear_bar_width(mut self) -> Self {
        self.plot = self.plot.clear_bar_width();
        self
    }

    /// Read the authored OHLC width declaration without preparing the plot.
    #[must_use]
    pub fn get_bar_width(&self) -> Option<&MarkWidth> {
        self.plot.get_bar_width()
    }
}

impl PlotAdapter<'_, kind::Indicator> {
    /// Attach an explicit scalar reference and delta calculation mode (`Absolute` or `Relative`).
    #[must_use]
    pub fn delta(
        mut self,
        reference: impl Into<lichtung_plot::plots::IndicatorScalar>,
        kind: lichtung_plot::plots::Delta,
    ) -> Self {
        self.plot = self.plot.delta(reference, kind);
        self
    }

    /// Select a delta calculation mode without supplying a separate reference.
    #[must_use]
    pub fn delta_kind(mut self, kind: lichtung_plot::plots::Delta) -> Self {
        self.plot = self.plot.delta_kind(kind);
        self
    }

    /// Bind a numeric reference column with an explicit
    /// [`lichtung_plot::plots::IndicatorReduction`] and delta calculation mode.
    pub fn delta_values(
        mut self,
        reference: impl crate::binding::NumericInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
        kind: lichtung_plot::plots::Delta,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let values = self.capture().bind(reference, 1, |input, src| {
            input.bind_numeric(src, "reference")
        })?;
        self.plot = self.plot.delta_values(values, reduction, kind);
        Ok(self)
    }

    /// Bind an exact integer reference column with an explicit
    /// [`lichtung_plot::plots::IndicatorReduction`] and delta calculation mode.
    pub fn delta_integers(
        mut self,
        reference: impl crate::binding::WeightInput,
        reduction: lichtung_plot::plots::IndicatorReduction,
        kind: lichtung_plot::plots::Delta,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let values = self.capture().bind(reference, 1, |input, source| {
            input.bind_integer(source, "reference")
        })?;
        self.plot = self.plot.delta_integers(values, reduction, kind);
        Ok(self)
    }

    /// Remove any explicit reference while retaining the selected delta mode.
    #[must_use]
    pub fn clear_reference(mut self) -> Self {
        self.plot = self.plot.clear_reference();
        self
    }

    /// Remove the delta mode and any explicit reference from a primary-value indicator.
    #[must_use]
    pub fn clear_delta(mut self) -> Self {
        self.plot = self.plot.clear_delta();
        self
    }

    /// Declare or verify the physical unit of the indicator value (or supplied delta).
    pub fn unit(
        mut self,
        unit: impl lichtung_plot::units::IntoUnit,
    ) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.unit(unit)?;
        Ok(self)
    }

    /// Clear the plot-level source unit declaration.
    #[must_use]
    pub fn clear_unit(mut self) -> Self {
        self.plot = self.plot.clear_unit();
        self
    }

    /// Declare or verify the physical unit of an explicit reference.
    pub fn reference_unit(
        mut self,
        unit: impl lichtung_plot::units::IntoUnit,
    ) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.reference_unit(unit)?;
        Ok(self)
    }

    /// Clear the plot-level reference unit declaration.
    #[must_use]
    pub fn clear_reference_unit(mut self) -> Self {
        self.plot = self.plot.clear_reference_unit();
        self
    }

    /// Select a fixed or automatic display target unit for this indicator.
    pub fn target_unit(
        mut self,
        target: impl lichtung_plot::units::IntoUnitTarget,
    ) -> std::result::Result<Self, crate::AdapterError> {
        self.plot = self.plot.target_unit(target)?;
        Ok(self)
    }

    /// Clear any display target unit, keeping the source unit.
    #[must_use]
    pub fn clear_target_unit(mut self) -> Self {
        self.plot = self.plot.clear_target_unit();
        self
    }

    /// Set or clear the numeric formatter for `ElementRole::IndicatorNumber`.
    #[must_use]
    pub fn number_format(
        mut self,
        format: impl Into<Option<lichtung_plot::NumericFormat>>,
    ) -> Self {
        self.plot = self.plot.number_format(format);
        self
    }

    /// Set or clear the numeric formatter for `ElementRole::IndicatorDelta`.
    #[must_use]
    pub fn delta_format(mut self, format: impl Into<Option<lichtung_plot::NumericFormat>>) -> Self {
        self.plot = self.plot.delta_format(format);
        self
    }

    /// Inspect the active delta calculation mode, if any.
    #[must_use]
    pub fn get_delta_kind(&self) -> Option<lichtung_plot::plots::Delta> {
        self.plot.get_delta_kind()
    }

    /// Inspect the plot-level source unit declaration, if set.
    #[must_use]
    pub fn get_unit(&self) -> Option<&lichtung_plot::units::Unit> {
        self.plot.get_unit()
    }

    /// Inspect the plot-level reference unit declaration, if set.
    #[must_use]
    pub fn get_reference_unit(&self) -> Option<&lichtung_plot::units::Unit> {
        self.plot.get_reference_unit()
    }

    /// Inspect the configured display target unit, if set.
    #[must_use]
    pub fn get_target_unit(&self) -> Option<&lichtung_plot::units::UnitTarget> {
        self.plot.get_target_unit()
    }

    /// Inspect the explicit primary-value numeric formatter, if set.
    #[must_use]
    pub fn get_number_format(&self) -> Option<&lichtung_plot::NumericFormat> {
        self.plot.get_number_format()
    }

    /// Inspect the explicit delta numeric formatter, if set.
    #[must_use]
    pub fn get_delta_format(&self) -> Option<&lichtung_plot::NumericFormat> {
        self.plot.get_delta_format()
    }

    /// Inspect the explicit column reduction on the primary value, if sourced from a column.
    #[must_use]
    pub fn get_value_reduction(&self) -> Option<&lichtung_plot::plots::IndicatorReduction> {
        self.plot.get_value_reduction()
    }

    /// Inspect the explicit column reduction on the reference, if sourced from a column.
    #[must_use]
    pub fn get_reference_reduction(&self) -> Option<&lichtung_plot::plots::IndicatorReduction> {
        self.plot.get_reference_reduction()
    }
}

impl PlotAdapter<'_, kind::Strip> {
    /// Select the strip orientation (`Vertical` or `Horizontal`).
    #[must_use]
    pub fn orientation(mut self, orientation: lichtung_plot::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }

    /// Read the authored strip orientation.
    #[must_use]
    pub fn get_orientation(&self) -> lichtung_plot::coordinates::Orientation {
        self.plot.get_orientation()
    }
}

impl PlotAdapter<'_, kind::SummaryLine> {
    /// Select the per-position summary statistic.
    pub fn statistic(mut self, statistic: lichtung_plot::stats::Summary) -> BindingResult<Self> {
        self.plot = self.plot.statistic(statistic)?;
        Ok(self)
    }

    /// Borrow the configured summary statistic.
    #[must_use]
    pub fn get_statistic(&self) -> &lichtung_plot::stats::Summary {
        self.plot.get_statistic()
    }

    /// Select the single- or multi-level interval policy.
    pub fn interval(
        mut self,
        interval: lichtung_plot::stats::DisplayInterval,
    ) -> BindingResult<Self> {
        self.plot = self.plot.interval(interval)?;
        Ok(self)
    }

    /// Borrow the configured interval policy.
    #[must_use]
    pub fn get_interval(&self) -> &lichtung_plot::stats::DisplayInterval {
        self.plot.get_interval()
    }

    /// Omit rows with null numeric inputs.
    #[must_use]
    pub fn omit_null(mut self, omit: bool) -> Self {
        self.plot = self.plot.omit_null(omit);
        self
    }

    /// Whether rows with null numeric inputs are omitted.
    #[must_use]
    pub fn get_omit_null(&self) -> bool {
        self.plot.get_omit_null()
    }

    /// Declare a custom estimator's output unit.
    pub fn output_unit(mut self, unit: impl lichtung_plot::units::IntoUnit) -> BindingResult<Self> {
        self.plot = self.plot.output_unit(unit)?;
        Ok(self)
    }

    /// Clear a previously declared custom estimator output unit.
    #[must_use]
    pub fn clear_output_unit(mut self) -> Self {
        self.plot = self.plot.clear_output_unit();
        self
    }

    /// Borrow the declared custom estimator output unit, if any.
    #[must_use]
    pub fn get_output_unit(&self) -> Option<&lichtung_plot::units::Unit> {
        self.plot.get_output_unit()
    }

    /// Bind independent sampling-unit keys for clustered bootstrap resampling.
    pub fn sampling_units(mut self, units: impl CategoryInput) -> BindingResult<Self> {
        let units = self
            .capture()
            .bind(units, 1, |u, s| u.bind_category(s, "sampling_units"))?;
        self.plot = self.plot.sampling_units(units)?;
        Ok(self)
    }

    /// Remove independent sampling-unit keys.
    #[must_use]
    pub fn clear_sampling_units(mut self) -> Self {
        self.plot = self.plot.clear_sampling_units();
        self
    }

    /// Borrow the bound independent sampling-unit keys, if any.
    #[must_use]
    pub fn get_sampling_units(&self) -> Option<&lichtung_plot::CategoryValues> {
        self.plot.get_sampling_units()
    }
}

impl<K: kind::KernelDensity> PlotAdapter<'_, K> {
    /// Select a width rule or an absolute bandwidth in the sample unit.
    #[must_use]
    pub fn bandwidth(mut self, bandwidth: Bandwidth) -> Self {
        self.plot = self.plot.bandwidth(bandwidth);
        self
    }

    /// Scale the selected bandwidth.
    #[must_use]
    pub fn adjust(mut self, adjust: f64) -> Self {
        self.plot = self.plot.adjust(adjust);
        self
    }

    /// Select the kernel for each native sample density.
    #[must_use]
    pub fn kernel(mut self, kernel: impl Into<Kernel>) -> Self {
        self.plot = self.plot.kernel(kernel);
        self
    }

    /// Read the configured density kernel.
    #[must_use]
    pub fn get_kernel(&self) -> &Kernel {
        self.plot.get_kernel()
    }

    /// Read the configured density bandwidth policy.
    #[must_use]
    pub fn get_bandwidth(&self) -> &Bandwidth {
        self.plot.get_bandwidth()
    }

    /// Read the configured density bandwidth adjustment factor.
    #[must_use]
    pub fn get_adjust(&self) -> f64 {
        self.plot.get_adjust()
    }
}

macro_rules! matrix_family_forward {
    ($name:ident($($arg:ident: $ty:ty),* $(,)?)) => {
        impl<K: kind::MatrixFamily> PlotAdapter<'_, K> {
            #[doc = concat!("Forward the native Matrix ", stringify!($name), " instruction.")]
            #[must_use]
            pub fn $name(mut self, $($arg: $ty),*) -> Self {
                self.plot = self.plot.$name($($arg),*);
                self
            }
        }
    };
}
matrix_family_forward!(matrix_row_text_layout(layout: TextLayout));
matrix_family_forward!(matrix_column_text_layout(layout: TextLayout));

macro_rules! layer_forward {
    ($family:ident, $layer:ty) => {
        impl PlotAdapter<'_, kind::$family> {
            /// Append a fully bound native or adapter layer without inheriting mappings.
            #[must_use]
            pub fn point_layer(mut self, layer: impl Into<$layer>) -> Self {
                self.plot = self.plot.point_layer(layer.into());
                self
            }
        }
    };
}
layer_forward!(Line, PointLayer);
layer_forward!(Bar, BarPointLayer);
layer_forward!(HorizontalBar, BarPointLayer);

impl<K: kind::Facet> PlotAdapter<'_, K> {
    /// Borrow the currently bound native facet.
    #[must_use]
    pub fn get_facet(&self) -> Option<&crate::layout::FacetSpec> {
        self.plot.get_facet()
    }
}

macro_rules! text_getter {
    ($name:ident) => {
        #[doc = concat!("Borrow the authored text via [`crate::Plot::", stringify!($name), "`], excluding automatic defaults.")]
        #[must_use]
        pub fn $name(&self) -> Option<&Text> {
            self.plot.$name()
        }
    };
}

impl<K: kind::ContinuousColor> PlotAdapter<'_, K> {
    text_getter!(get_color_label);
}

impl<K: kind::ObservationPoints> PlotAdapter<'_, K> {
    /// Forward native `get_point_radius`.
    #[must_use]
    pub fn get_point_radius(&self) -> Option<f64> {
        self.plot.get_point_radius()
    }

    /// Forward native `get_show_point_size_legend`.
    #[must_use]
    pub fn get_show_point_size_legend(&self) -> bool {
        self.plot.get_show_point_size_legend()
    }

    /// Forward native `get_point_size_legend_values`.
    #[must_use]
    pub fn get_point_size_legend_values(&self) -> Option<&[f64]> {
        self.plot.get_point_size_legend_values()
    }

    text_getter!(get_point_size_label);
}

impl PlotAdapter<'_, kind::Line> {
    text_getter!(get_line_width_label);
}

impl PlotAdapter<'_, kind::Raincloud> {
    text_getter!(get_hue_label);
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    text_getter!(get_alt_text);
    text_getter!(get_title);
    text_getter!(get_subtitle);
    text_getter!(get_caption);
    text_getter!(get_x_label);
    text_getter!(get_y_label);

    /// Borrow the explicitly selected local theme.
    pub fn get_theme(&self) -> Option<&Theme> {
        self.plot.get_theme()
    }

    /// Borrow the retained construction default.
    pub fn get_default_theme(&self) -> Option<&Theme> {
        self.plot.get_default_theme()
    }

    /// Inspect the authored point alpha encoding without ending source lookup.
    pub fn get_point_alpha(&self) -> &crate::scales::AlphaEncoding {
        self.plot.get_point_alpha()
    }

    /// Inspect the authored line alpha encoding without ending source lookup.
    pub fn get_line_alpha(&self) -> &crate::scales::AlphaEncoding {
        self.plot.get_line_alpha()
    }

    /// Inspect the authored fill alpha encoding without ending source lookup.
    pub fn get_fill_alpha(&self) -> &crate::scales::AlphaEncoding {
        self.plot.get_fill_alpha()
    }

    /// Borrow the native authored label policy.
    #[must_use]
    pub fn get_labels(&self) -> &crate::formatting::Labels {
        self.plot.get_labels()
    }

    /// Inspect the authored standalone page request.
    #[must_use]
    pub fn get_size(&self) -> Option<crate::layout::SizeRequest> {
        self.plot.get_size()
    }

    /// Request an exact physical size, retaining the native source lookup.
    pub fn size_with_unit(
        mut self,
        width: f64,
        height: f64,
        unit: crate::layout::SizeUnit,
    ) -> crate::Result<Self> {
        self.plot = self.plot.size_with_unit(width, height, unit)?;
        Ok(self)
    }

    /// Validate the chart without publishing or releasing source lookup.
    pub fn preflight(&self) -> crate::Result<()> {
        self.plot.preflight()
    }

    /// Use the native per-call options without releasing source lookup.
    pub fn preflight_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<()> {
        self.plot.preflight_with_operation(options)
    }

    /// Prepare the native layout without releasing source lookup.
    pub fn layout_report(&self) -> crate::Result<crate::layout::LayoutReport> {
        self.plot.layout_report()
    }

    /// Prepare the layout using the native per-call operation options.
    pub fn layout_report_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::layout::LayoutReport> {
        self.plot.layout_report_with_operation(options)
    }

    /// Publish with the selected native device.
    pub fn save_with<'device>(
        &self,
        path: impl AsRef<Path>,
        format: impl Into<crate::output::Publication<'device>>,
    ) -> crate::Result<Output> {
        self.plot.save_with(path, format)
    }

    /// Publish using this call's cancellation and interrupt options.
    pub fn save_with_operation<'device>(
        &self,
        path: impl AsRef<Path>,
        format: impl Into<crate::output::Publication<'device>>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.save_with_operation(path, format, options)
    }

    /// Encode the complete native artifact in owned memory.
    pub fn encode<'device>(
        &self,
        format: impl Into<crate::output::Publication<'device>>,
    ) -> crate::Result<std::sync::Arc<[u8]>> {
        self.plot.encode(format)
    }

    /// Encode under this call's operation options.
    pub fn encode_with_operation<'device>(
        &self,
        format: impl Into<crate::output::Publication<'device>>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<std::sync::Arc<[u8]>> {
        self.plot.encode_with_operation(format, options)
    }

    /// Write one complete artifact to the caller's stream.
    pub fn write_to<'device>(
        &self,
        writer: &mut dyn std::io::Write,
        format: impl Into<crate::output::Publication<'device>>,
    ) -> crate::Result<Output> {
        self.plot.write_to(writer, format)
    }

    /// Write a stream under this call's operation options.
    pub fn write_to_with_operation<'device>(
        &self,
        writer: &mut dyn std::io::Write,
        format: impl Into<crate::output::Publication<'device>>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.write_to_with_operation(writer, format, options)
    }

    /// Draw on a device bound to a host-owned surface.
    pub fn draw_to(
        &self,
        device: &mut dyn crate::output::PublicationDevice,
    ) -> crate::Result<Output> {
        self.draw_to_with_operation(device, &crate::operation::OperationOptions::default())
    }

    /// Draw under one cancellation scope.
    pub fn draw_to_with_operation(
        &self,
        device: &mut dyn crate::output::PublicationDevice,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.draw_to_with_operation(device, options)
    }

    /// Read source-sized straight RGBA8 samples.
    pub fn pixels(&self) -> crate::Result<crate::output::PixelBuffer> {
        self.plot.pixels()
    }

    /// Read immutable samples with explicit options.
    pub fn pixels_with_options(
        &self,
        options: crate::output::PixelOptions,
    ) -> crate::Result<crate::output::PixelBuffer> {
        self.plot.pixels_with_options(options)
    }

    /// Read immutable samples under this call's operation options.
    pub fn pixels_with_options_with_operation(
        &self,
        options: crate::output::PixelOptions,
        operation: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::output::PixelBuffer> {
        self.plot
            .pixels_with_options_with_operation(options, operation)
    }

    /// Fill a caller-owned pixel target without releasing source lookup.
    pub fn pixels_into(&self, target: crate::output::PixelTarget<'_>) -> crate::Result<()> {
        self.plot.pixels_into(target)
    }

    /// Fill a pixel target using explicit native sampling and representation.
    pub fn pixels_into_with_options(
        &self,
        target: crate::output::PixelTarget<'_>,
        options: crate::output::PixelOptions,
    ) -> crate::Result<()> {
        self.plot.pixels_into_with_options(target, options)
    }

    /// Fill a pixel target under this call's operation options.
    pub fn pixels_into_with_options_with_operation(
        &self,
        target: crate::output::PixelTarget<'_>,
        options: crate::output::PixelOptions,
        operation: &crate::operation::OperationOptions,
    ) -> crate::Result<()> {
        self.plot
            .pixels_into_with_options_with_operation(target, options, operation)
    }
    /// Compose independently prepared items on this native adapter snapshot.
    pub fn compose(
        &self,
        items: impl IntoIterator<Item = crate::composition::Placement>,
    ) -> crate::Result<crate::composition::Composite> {
        self.plot.compose(items)
    }
    /// Compose with an explicit viewport expansion policy.
    pub fn compose_with_options(
        &self,
        items: impl IntoIterator<Item = crate::composition::Placement>,
        options: crate::composition::ComposeOptions,
    ) -> crate::Result<crate::composition::Composite> {
        self.plot.compose_with_options(items, options)
    }
    /// Compose with this call's operation and viewport options.
    pub fn compose_with_operation(
        &self,
        items: impl IntoIterator<Item = crate::composition::Placement>,
        options: crate::composition::ComposeOptions,
        operation: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::composition::Composite> {
        self.plot.compose_with_operation(items, options, operation)
    }
    /// Freeze one reusable output without publishing or releasing source lookup.
    pub fn render(&self) -> crate::Result<Output> {
        self.plot.render()
    }

    /// Use the native per-call options without releasing source lookup.
    pub fn render_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.render_with_operation(options)
    }

    /// Freeze one output and the scientific values from that same native preparation.
    pub fn render_with_results(&self) -> crate::Result<crate::stats::RenderWithResults> {
        self.plot.render_with_results()
    }

    /// Use explicit options for the same-preparation result operation.
    pub fn render_with_results_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::stats::RenderWithResults> {
        self.plot.render_with_results_with_operation(options)
    }

    /// Configure pairwise bracket packing on this plot.
    pub fn significance_layout(
        mut self,
        layout: impl Into<Option<crate::elements::SignificanceLayout>>,
    ) -> crate::Result<Self>
    where
        K: kind::Significance<crate::elements::Pairwise>,
    {
        self.plot = self.plot.significance_layout(layout)?;
        Ok(self)
    }

    /// Inspect the local pairwise bracket configuration.
    pub fn get_significance_layout(&self) -> Option<crate::elements::SignificanceLayout> {
        self.plot.get_significance_layout()
    }

    /// Append caller-owned native significance annotations of an admitted placement.
    #[must_use]
    pub fn significance<P>(mut self, annotations: impl IntoIterator<Item = Significance<P>>) -> Self
    where
        K: kind::Significance<P>,
    {
        self.plot = self.plot.significance(annotations);
        self
    }

    /// Publish a gzip-compressed outlined SVG and return the frozen figure.
    pub fn svgz(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.svgz(path)
    }

    /// Publish JPEG and return the frozen scene.
    pub fn jpeg(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.jpeg(path)
    }

    /// Publish JPEG with explicit device options.
    pub fn jpeg_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::JpegOptions,
    ) -> crate::Result<Output> {
        self.plot.jpeg_with_options(path, options)
    }

    /// Publish WebP and return the frozen scene.
    pub fn webp(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.webp(path)
    }

    /// Publish WebP with explicit device options.
    pub fn webp_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::WebpOptions,
    ) -> crate::Result<Output> {
        self.plot.webp_with_options(path, options)
    }

    /// Publish TIFF and return the frozen scene.
    pub fn tiff(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.tiff(path)
    }

    /// Publish TIFF with explicit device options.
    pub fn tiff_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::TiffOptions,
    ) -> crate::Result<Output> {
        self.plot.tiff_with_options(path, options)
    }

    /// Render a static GIF and return the frozen figure.
    pub fn gif(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.gif(path)
    }

    /// Publish a static GIF with explicit sampling and palette options.
    pub fn gif_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::GifOptions,
    ) -> crate::Result<Output> {
        self.plot.gif_with_options(path, options)
    }

    /// Write a PostScript figure with outlined text.
    pub fn ps(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.ps(path)
    }

    /// Write a PostScript figure with explicit print options.
    pub fn ps_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PrintOptions,
    ) -> crate::Result<Output> {
        self.plot.ps_with_options(path, options)
    }

    /// Write a single-page EPS figure with outlined text.
    pub fn eps(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.eps(path)
    }

    /// Write a single-page EPS figure with explicit print options.
    pub fn eps_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PrintOptions,
    ) -> crate::Result<Output> {
        self.plot.eps_with_options(path, options)
    }

    /// Publish AVIF and return the frozen figure.
    pub fn avif(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.avif(path)
    }

    /// Publish AVIF with explicit sampling and encoder options.
    pub fn avif_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::AvifOptions,
    ) -> crate::Result<Output> {
        self.plot.avif_with_options(path, options)
    }

    /// Publish a PGF picture with frozen glyph outlines.
    pub fn pgf(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.pgf(path)
    }

    /// Publish a PGF picture with explicit text and graphics options.
    pub fn pgf_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PgfOptions,
    ) -> crate::Result<Output> {
        self.plot.pgf_with_options(path, options)
    }

    /// Publish a ZIP with the PGF picture and its relative resources.
    pub fn pgf_bundle(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.pgf_bundle(path)
    }

    /// Publish a PGF resource bundle with explicit text and graphics options.
    pub fn pgf_bundle_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PgfOptions,
    ) -> crate::Result<Output> {
        self.plot.pgf_bundle_with_options(path, options)
    }

    /// Render an outlined PDF and return the frozen figure.
    pub fn pdf(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.pdf(path)
    }

    /// Publish a PDF with explicit document and graphics options.
    pub fn pdf_with_options(
        &self,
        path: impl AsRef<Path>,
        options: crate::output::PdfOptions,
    ) -> crate::Result<Output> {
        self.plot.pdf_with_options(path, options)
    }

    /// Render and publish SVG; return the original native result and reusable Output.
    pub fn svg(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.svg(path)
    }

    /// Render and publish using the native operation options.
    pub fn svg_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.svg_with_operation(path, options)
    }
    /// Render and publish SVG retaining selectable text.
    pub fn svg_preserve_text(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.svg_preserve_text(path)
    }

    /// Render and publish using the native operation options.
    pub fn svg_preserve_text_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.svg_preserve_text_with_operation(path, options)
    }
    /// Render and publish a 300-DPI PNG.
    pub fn png(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.png(path)
    }

    /// Render and publish using the native operation options.
    pub fn png_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.png_with_operation(path, options)
    }
    /// Render and publish a source-sized PNG.
    pub fn png_preview(&self, path: impl AsRef<Path>) -> crate::Result<Output> {
        self.plot.png_preview(path)
    }

    /// Render and publish using the native operation options.
    pub fn png_preview_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot.png_preview_with_operation(path, options)
    }
    /// Render and publish a PNG using caller-owned native sizing/encoding options.
    pub fn png_with_options(
        &self,
        path: impl AsRef<Path>,
        options: PngOptions,
    ) -> crate::Result<Output> {
        self.plot.png_with_options(path, options)
    }

    /// Render and publish using native device and operation options.
    pub fn png_with_options_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: PngOptions,
        operation: &crate::operation::OperationOptions,
    ) -> crate::Result<Output> {
        self.plot
            .png_with_options_with_operation(path, options, operation)
    }
}

// Original role and declaration queries forward the same owning native values.
impl<K: crate::kind::Marker> PlotAdapter<'_, K> {
    /// Discover actual original inputs in the native plot.
    pub fn data_roles(
        &self,
    ) -> std::result::Result<Vec<crate::data::DataRoleInfo>, crate::AdapterError> {
        Ok(self.plot.data_roles()?)
    }

    /// Inspect original inputs of an actual declaration.
    pub fn data_roles_at(
        &self,
        target: &crate::elements::ElementRef,
    ) -> std::result::Result<Vec<crate::data::DataRoleInfo>, crate::AdapterError> {
        Ok(self.plot.data_roles_at(target)?)
    }

    /// Inspect original inputs of actual declarations in a panel.
    pub fn data_roles_in(
        &self,
        panel: &crate::layout::PanelPath,
    ) -> std::result::Result<Vec<crate::data::DataRoleInfo>, crate::AdapterError> {
        Ok(self.plot.data_roles_in(panel)?)
    }

    /// Read an actual original input, without source lookup.
    pub fn data(
        &self,
        selector: impl Into<crate::data::DataSelector>,
    ) -> std::result::Result<crate::data::DataValue, crate::AdapterError> {
        Ok(self.plot.data(selector)?)
    }

    /// Discover actual native scientific layer declarations.
    pub fn elements(
        &self,
        query: crate::elements::ElementQuery,
    ) -> std::result::Result<Vec<crate::elements::ElementRef>, crate::AdapterError> {
        Ok(self.plot.elements(query)?)
    }

    /// Find an actual native declaration.
    pub fn element_ref(
        &self,
        query: impl Into<crate::elements::ElementQuery>,
    ) -> std::result::Result<crate::elements::ElementRef, crate::AdapterError> {
        Ok(self.plot.element_ref(query)?)
    }

    /// Read an owning native declaration snapshot.
    pub fn read_element(
        &self,
        reference: &crate::elements::ElementRef,
    ) -> std::result::Result<crate::elements::ElementSnapshot, crate::AdapterError> {
        Ok(self.plot.read_element(reference)?)
    }
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    /// Read actual supplied significance annotations.
    pub fn get_significance(&self) -> Option<&[crate::elements::SignificanceAnnotation]> {
        self.plot.get_significance()
    }
}

macro_rules! stat_result {
    ($kind:ident, $result:ty) => {
        impl PlotAdapter<'_, kind::$kind> {
            /// Prepare actual scientific values without rendering.
            pub fn stat_result(&self) -> crate::Result<$result> {
                self.plot.stat_result()
            }
            /// Prepare with native operation options.
            pub fn stat_result_with_operation(
                &self,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<$result> {
                self.plot.stat_result_with_operation(options)
            }
            /// Prepare actual values for the selected scientific panel.
            pub fn stat_result_in(
                &self,
                panel: &crate::layout::PanelPath,
            ) -> crate::Result<$result> {
                self.plot.stat_result_in(panel)
            }
            /// Prepare the selected panel with explicit operation options.
            pub fn stat_result_in_with_operation(
                &self,
                panel: &crate::layout::PanelPath,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<$result> {
                self.plot.stat_result_in_with_operation(panel, options)
            }
        }
    };
}
stat_result!(Drawing, crate::stats::StatResult);
stat_result!(Histogram, crate::plots::HistogramResult);
stat_result!(Density, crate::plots::DensityResult);
stat_result!(Ecdf, crate::plots::EcdfResult);
stat_result!(PartialDependence, crate::plots::DependenceResult);
stat_result!(SummaryLine, lichtung_plot::stats::StatResult);
stat_result!(Qq, crate::plots::ProbabilityPlotResult);
stat_result!(Regression, crate::stats::FitResult);
stat_result!(Bar, crate::stats::StatResult);
stat_result!(HorizontalBar, crate::stats::StatResult);
stat_result!(StackedBar, crate::stats::StatResult);
stat_result!(StackedHorizontalBar, crate::stats::StatResult);
stat_result!(Interaction, crate::stats::StatResult);
stat_result!(Waffle, crate::plots::WaffleResult);
stat_result!(Waterfall, crate::stats::StatResult);
stat_result!(StageFunnel, crate::plots::StageFunnelResult);

impl PlotAdapter<'_, kind::StageFunnel> {
    /// Select the geometric stage encoding (`Width` by default, or `Area`).
    #[must_use]
    pub fn encoding(mut self, encoding: lichtung_plot::plots::StageFunnelEncoding) -> Self {
        self.plot = self.plot.encoding(encoding);
        self
    }

    /// Return the configured geometric stage encoding.
    #[must_use]
    pub fn get_encoding(&self) -> lichtung_plot::plots::StageFunnelEncoding {
        self.plot.get_encoding()
    }

    /// Show or hide connector bridges between adjacent stages of each series.
    #[must_use]
    pub fn connectors(mut self, visible: bool) -> Self {
        self.plot = self.plot.connectors(visible);
        self
    }

    /// Whether connector bridges between adjacent stages are shown.
    #[must_use]
    pub fn get_connectors(&self) -> bool {
        self.plot.get_connectors()
    }

    /// Show or hide stage quantity labels.
    #[must_use]
    pub fn show_values(mut self, visible: bool) -> Self {
        self.plot = self.plot.show_values(visible);
        self
    }

    /// Whether stage quantity labels are shown.
    #[must_use]
    pub fn get_show_values(&self) -> bool {
        self.plot.get_show_values()
    }

    /// Select per-series percentage denominators to display on stage labels.
    #[must_use]
    pub fn percent_labels(
        mut self,
        denominators: impl IntoIterator<Item = lichtung_plot::plots::StageFunnelDenominator>,
    ) -> Self {
        self.plot = self.plot.percent_labels(denominators);
        self
    }

    /// Return the configured per-series percentage denominators for stage labels.
    #[must_use]
    pub fn get_percent_labels(&self) -> &[lichtung_plot::plots::StageFunnelDenominator] {
        self.plot.get_percent_labels()
    }

    /// Replace numeric presentation for stage funnel quantity labels.
    #[must_use]
    pub fn value_format(mut self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.plot = self.plot.value_format(format);
        self
    }

    /// Replace numeric presentation for stage funnel percentage labels.
    #[must_use]
    pub fn percent_format(mut self, format: impl Into<Option<NumericFormat>>) -> Self {
        self.plot = self.plot.percent_format(format);
        self
    }
}
stat_result!(Indicator, crate::plots::IndicatorResult);
stat_result!(Boxplot, crate::plots::BoxSummary);
stat_result!(Boxenplot, crate::plots::LetterValues);
stat_result!(Violin, crate::plots::DensityProfiles);
stat_result!(Ridgeline, crate::plots::DensityProfiles);

macro_rules! sample_result {
    ($kind:ident) => {
        impl PlotAdapter<'_, kind::$kind> {
            /// Sample the declared function curve without rendering.
            pub fn sample_result(&self) -> crate::Result<crate::stats::SampleResult> {
                self.plot.sample_result()
            }
            /// Sample the declared function curve with native operation options.
            pub fn sample_result_with_operation(
                &self,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<crate::stats::SampleResult> {
                self.plot.sample_result_with_operation(options)
            }
            /// Sample the declared function curve in the selected panel.
            pub fn sample_result_in(
                &self,
                panel: &crate::layout::PanelPath,
            ) -> crate::Result<crate::stats::SampleResult> {
                self.plot.sample_result_in(panel)
            }
            /// Sample the selected panel with explicit operation options.
            pub fn sample_result_in_with_operation(
                &self,
                panel: &crate::layout::PanelPath,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<crate::stats::SampleResult> {
                self.plot.sample_result_in_with_operation(panel, options)
            }
        }
    };
}
sample_result!(Line);
sample_result!(LinePath);

impl PlotAdapter<'_, kind::Line> {
    /// Configure the curve sampling policy for a function-backed line.
    #[must_use]
    pub fn sampling(mut self, sampling: crate::stats::CurveSampling) -> Self {
        self.plot = self.plot.sampling(sampling);
        self
    }
    /// Replace the evaluation domain or explicit nodes for a function-backed line.
    #[must_use]
    pub fn domain(mut self, domain: impl Into<crate::stats::CurveDomain>) -> Self {
        self.plot = self.plot.domain(domain);
        self
    }
    /// Read the declared curve domain without evaluating the function.
    #[must_use]
    pub fn get_domain(&self) -> Option<&crate::stats::CurveDomain> {
        self.plot.get_domain()
    }
    /// Read the declared curve sampling policy without evaluating the function.
    #[must_use]
    pub fn get_sampling(&self) -> Option<&crate::stats::CurveSampling> {
        self.plot.get_sampling()
    }
    /// Read the declared univariate function without evaluating it.
    #[must_use]
    pub fn get_function(&self) -> Option<&crate::stats::Function> {
        self.plot.get_function()
    }
}

impl PlotAdapter<'_, kind::LinePath> {
    /// Configure the curve sampling policy for a parametric function path.
    #[must_use]
    pub fn sampling(mut self, sampling: crate::stats::CurveSampling) -> Self {
        self.plot = self.plot.sampling(sampling);
        self
    }
    /// Replace the parameter interval or explicit parameter nodes.
    #[must_use]
    pub fn parameter(mut self, domain: impl Into<crate::stats::CurveDomain>) -> Self {
        self.plot = self.plot.parameter(domain);
        self
    }
    /// Enable or disable periodic half-open sampling and seam closure.
    #[must_use]
    pub fn periodic(mut self, enabled: bool) -> Self {
        self.plot = self.plot.periodic(enabled);
        self
    }
    /// Declare the physical unit of the parameter `t` in source space.
    pub fn parameter_unit(mut self, unit: impl crate::units::IntoUnit) -> crate::Result<Self> {
        self.plot = self.plot.parameter_unit(unit)?;
        Ok(self)
    }
    /// Read the declared parameter domain without evaluating the function.
    #[must_use]
    pub fn get_domain(&self) -> Option<&crate::stats::CurveDomain> {
        self.plot.get_domain()
    }
    /// Read the declared curve sampling policy without evaluating the function.
    #[must_use]
    pub fn get_sampling(&self) -> Option<&crate::stats::CurveSampling> {
        self.plot.get_sampling()
    }
    /// Read the declared 2D parametric function without evaluating it.
    #[must_use]
    pub fn get_function(&self) -> Option<&crate::stats::ParametricFunction> {
        self.plot.get_function()
    }
    /// Whether periodic half-open sampling and seam closure is enabled.
    #[must_use]
    pub fn get_periodic(&self) -> Option<bool> {
        self.plot.get_periodic()
    }
}

impl PlotAdapter<'_, kind::Boxplot> {
    /// Select the sample quartile estimation algorithm.
    #[must_use]
    pub fn quartile_method(mut self, method: crate::plots::QuartileMethod) -> Self {
        self.plot = self.plot.quartile_method(method);
        self
    }
    /// Inspect the effective sample quartile estimation algorithm.
    #[must_use]
    pub fn get_quartile_method(&self) -> crate::plots::QuartileMethod {
        self.plot.get_quartile_method()
    }
    /// Configure the whisker extent policy for sampled boxplots.
    pub fn whiskers(mut self, whiskers: crate::plots::BoxWhiskers) -> crate::Result<Self> {
        self.plot = self.plot.whiskers(whiskers)?;
        Ok(self)
    }
    /// Inspect the effective whisker extent policy.
    #[must_use]
    pub fn get_whiskers(&self) -> crate::plots::BoxWhiskers {
        self.plot.get_whiskers()
    }
    /// Extend observed IQR whiskers across the full data range when `IQR == 0`.
    #[must_use]
    pub fn auto_range(mut self, enabled: bool) -> Self {
        self.plot = self.plot.auto_range(enabled);
        self
    }
    /// Inspect whether zero-IQR `auto_range` is enabled.
    #[must_use]
    pub fn get_auto_range(&self) -> bool {
        self.plot.get_auto_range()
    }
    /// Configure the median confidence-interval notch policy.
    pub fn notch(mut self, notch: crate::plots::BoxNotch) -> crate::Result<Self> {
        self.plot = self.plot.notch(notch)?;
        Ok(self)
    }
    /// Inspect the effective notch policy.
    #[must_use]
    pub fn get_notch(&self) -> crate::plots::BoxNotch {
        self.plot.get_notch()
    }
    /// Toggle the independent group mean mark.
    #[must_use]
    pub fn show_means(mut self, enabled: bool) -> Self {
        self.plot = self.plot.show_means(enabled);
        self
    }
    /// Inspect whether the independent group mean mark is enabled.
    #[must_use]
    pub fn get_show_means(&self) -> bool {
        self.plot.get_show_means()
    }
    /// Select whether the independent group mean mark is rendered as a point or a line.
    #[must_use]
    pub fn mean_style(mut self, style: crate::plots::BoxMeanStyle) -> Self {
        self.plot = self.plot.mean_style(style);
        self
    }
    /// Inspect the independent group mean mark style.
    #[must_use]
    pub fn get_mean_style(&self) -> crate::plots::BoxMeanStyle {
        self.plot.get_mean_style()
    }
    /// Toggle display of outlier markers independently of `raw_overlay`.
    #[must_use]
    pub fn show_fliers(mut self, enabled: bool) -> Self {
        self.plot = self.plot.show_fliers(enabled);
        self
    }
    /// Inspect whether outlier markers are displayed.
    #[must_use]
    pub fn get_show_fliers(&self) -> bool {
        self.plot.get_show_fliers()
    }
    /// Configure outlier display and severity classification.
    #[must_use]
    pub fn fliers(mut self, fliers: crate::plots::BoxFliers) -> Self {
        self.plot = self.plot.fliers(fliers);
        self
    }
    /// Inspect the declared outlier display and severity classification mode.
    #[must_use]
    pub fn get_fliers(&self) -> crate::plots::BoxFliers {
        self.plot.get_fliers()
    }
    /// Borrow the caller-supplied box summary when constructed via `Boxplot::summary`.
    #[must_use]
    pub fn get_summary(&self) -> Option<&crate::plots::BoxSummary> {
        self.plot.get_summary()
    }
    /// Replace the caller-supplied box summary on a supplied-summary boxplot.
    pub fn with_summary(mut self, summary: crate::plots::BoxSummary) -> crate::Result<Self> {
        self.plot = self.plot.with_summary(summary)?;
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::Boxenplot> {
    /// Select the sample letter-value depth rule for sampled boxenplots.
    pub fn k_depth(mut self, k_depth: crate::plots::KDepth) -> crate::Result<Self> {
        self.plot = self.plot.k_depth(k_depth)?;
        Ok(self)
    }
    /// Inspect the effective sample letter-value depth rule.
    #[must_use]
    pub fn get_k_depth(&self) -> crate::plots::KDepth {
        self.plot.get_k_depth()
    }
    /// Select the nested box width scaling rule.
    #[must_use]
    pub fn width_method(mut self, method: crate::plots::BoxenWidthMethod) -> Self {
        self.plot = self.plot.width_method(method);
        self
    }
    /// Inspect the active nested box width scaling rule.
    #[must_use]
    pub fn get_width_method(&self) -> crate::plots::BoxenWidthMethod {
        self.plot.get_width_method()
    }
    /// Show or hide outlier markers outside the outermost letter-value layer.
    #[must_use]
    pub fn show_fliers(mut self, show: bool) -> Self {
        self.plot = self.plot.show_fliers(show);
        self
    }
    /// Inspect whether outlier markers are displayed.
    #[must_use]
    pub fn get_show_fliers(&self) -> bool {
        self.plot.get_show_fliers()
    }
    /// Borrow the caller-supplied letter values when constructed via `Boxenplot::summary`.
    #[must_use]
    pub fn get_summary(&self) -> Option<&crate::plots::LetterValues> {
        self.plot.get_summary()
    }
    /// Replace the caller-supplied letter values on a supplied-summary boxenplot.
    pub fn with_summary(mut self, summary: crate::plots::LetterValues) -> crate::Result<Self> {
        self.plot = self.plot.with_summary(summary)?;
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::Ridgeline> {
    /// Set the vertical overlap fraction between adjacent ridgeline baselines (`0 <= overlap < 1`).
    pub fn overlap(mut self, overlap: f64) -> crate::Result<Self> {
        self.plot = self.plot.overlap(overlap)?;
        Ok(self)
    }
    /// Inspect the declared vertical overlap fraction.
    #[must_use]
    pub fn get_overlap(&self) -> f64 {
        self.plot.get_overlap()
    }
    /// Select profile height scaling (`area`, `width`, or `count`). Defaults to `area`.
    #[must_use]
    pub fn normalization(mut self, normalization: crate::plots::ViolinNormalization) -> Self {
        self.plot = self.plot.normalization(normalization);
        self
    }
    /// Inspect the declared ridgeline normalization mode.
    #[must_use]
    pub fn get_normalization(&self) -> crate::plots::ViolinNormalization {
        self.plot.get_normalization()
    }
    /// Select the comparison scope for `area` and `count` normalization.
    #[must_use]
    pub fn profile_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.plot = self.plot.profile_scope(scope);
        self
    }
    /// Inspect the declared profile comparison scope.
    #[must_use]
    pub fn get_profile_scope(&self) -> &crate::stats::DistributionScope {
        self.plot.get_profile_scope()
    }
    /// Select the shared KDE evaluation-grid scope for sampled ridgeline plots.
    #[must_use]
    pub fn grid_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.plot = self.plot.grid_scope(scope);
        self
    }
    /// Clear an explicit `grid_scope` and restore the default panel-shared KDE grid.
    #[must_use]
    pub fn clear_grid_scope(mut self) -> Self {
        self.plot = self.plot.clear_grid_scope();
        self
    }
    /// Inspect the explicitly configured `grid_scope`, if any.
    #[must_use]
    pub fn get_grid_scope(&self) -> Option<&crate::stats::DistributionScope> {
        self.plot.get_grid_scope()
    }
    /// Set an explicit full series order used for color and rendering order.
    pub fn series_order(
        mut self,
        order: impl IntoIterator<Item = impl Into<String>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.series_order(order)?;
        Ok(self)
    }
    /// Clear an explicit series order and restore first-seen order.
    #[must_use]
    pub fn clear_series_order(mut self) -> Self {
        self.plot = self.plot.clear_series_order();
        self
    }
    /// Inspect the explicit series order, if any.
    #[must_use]
    pub fn get_series_order(&self) -> Option<&[String]> {
        self.plot.get_series_order()
    }
    /// Borrow the caller-supplied density profiles when constructed in supplied-curves mode.
    #[must_use]
    pub fn get_profiles(&self) -> Option<&crate::plots::DensityProfiles> {
        self.plot.get_profiles()
    }
    /// Replace the caller-supplied density profiles on a curves ridgeline plot.
    pub fn with_profiles(mut self, profiles: crate::plots::DensityProfiles) -> crate::Result<Self> {
        self.plot = self.plot.with_profiles(profiles)?;
        Ok(self)
    }
}

impl PlotAdapter<'_, kind::Violin> {
    /// Select whether violins are painted mirrored, on one center-spined half, or split across series.
    #[must_use]
    pub fn side(mut self, side: crate::plots::ViolinSide) -> Self {
        self.plot = self.plot.side(side);
        self
    }
    /// Inspect the declared violin side mode.
    #[must_use]
    pub fn get_side(&self) -> &crate::plots::ViolinSide {
        self.plot.get_side()
    }
    /// Select the inner summary or observation representation drawn inside each violin.
    #[must_use]
    pub fn inner(mut self, inner: crate::plots::ViolinInner) -> Self {
        self.plot = self.plot.inner(inner);
        self
    }
    /// Inspect the declared inner representation.
    #[must_use]
    pub fn get_inner(&self) -> crate::plots::ViolinInner {
        self.plot.get_inner()
    }
    /// Select how profile widths are scaled (`width`, `area`, or `count`).
    #[must_use]
    pub fn normalization(mut self, normalization: crate::plots::ViolinNormalization) -> Self {
        self.plot = self.plot.normalization(normalization);
        self
    }
    /// Inspect the declared profile width normalization rule.
    #[must_use]
    pub fn get_normalization(&self) -> crate::plots::ViolinNormalization {
        self.plot.get_normalization()
    }
    /// Select the comparison scope for `area` and `count` normalization.
    #[must_use]
    pub fn profile_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.plot = self.plot.profile_scope(scope);
        self
    }
    /// Inspect the declared profile comparison scope.
    #[must_use]
    pub fn get_profile_scope(&self) -> &crate::stats::DistributionScope {
        self.plot.get_profile_scope()
    }
    /// Select the KDE evaluation grid scope for sampled violins.
    #[must_use]
    pub fn grid_scope(mut self, scope: crate::stats::DistributionScope) -> Self {
        self.plot = self.plot.grid_scope(scope);
        self
    }
    /// Inspect the declared KDE evaluation grid scope.
    #[must_use]
    pub fn get_grid_scope(&self) -> &crate::stats::DistributionScope {
        self.plot.get_grid_scope()
    }
    /// Set the fractional gap inside each allocated subslot in `[0, 1)`.
    pub fn gap(mut self, gap: f64) -> crate::Result<Self> {
        self.plot = self.plot.gap(gap)?;
        Ok(self)
    }
    /// Inspect the declared fractional subslot gap.
    #[must_use]
    pub fn get_gap(&self) -> f64 {
        self.plot.get_gap()
    }
    /// Select vertical or horizontal violin orientation.
    #[must_use]
    pub fn orientation(mut self, orientation: crate::coordinates::Orientation) -> Self {
        self.plot = self.plot.orientation(orientation);
        self
    }
    /// Inspect the declared violin orientation.
    #[must_use]
    pub fn get_orientation(&self) -> crate::coordinates::Orientation {
        self.plot.get_orientation()
    }
    /// Set an explicit full series order used for slot allocation and split alternation.
    pub fn series_order(
        mut self,
        order: impl IntoIterator<Item = impl Into<String>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.series_order(order)?;
        Ok(self)
    }
    /// Clear an explicit series order.
    #[must_use]
    pub fn clear_series_order(mut self) -> Self {
        self.plot = self.plot.clear_series_order();
        self
    }
    /// Inspect the explicit series order, if any.
    #[must_use]
    pub fn get_series_order(&self) -> Option<&[String]> {
        self.plot.get_series_order()
    }
    /// Toggle independent mean cues per violin.
    #[must_use]
    pub fn show_means(mut self, enabled: bool) -> Self {
        self.plot = self.plot.show_means(enabled);
        self
    }
    /// Inspect whether independent mean cues are enabled.
    #[must_use]
    pub fn get_show_means(&self) -> bool {
        self.plot.get_show_means()
    }
    /// Toggle independent extrema cues per violin.
    #[must_use]
    pub fn show_extrema(mut self, enabled: bool) -> Self {
        self.plot = self.plot.show_extrema(enabled);
        self
    }
    /// Inspect whether independent extrema cues are enabled.
    #[must_use]
    pub fn get_show_extrema(&self) -> bool {
        self.plot.get_show_extrema()
    }
    /// Toggle independent median cues per violin.
    #[must_use]
    pub fn show_medians(mut self, enabled: bool) -> Self {
        self.plot = self.plot.show_medians(enabled);
        self
    }
    /// Inspect whether independent median cues are enabled.
    #[must_use]
    pub fn get_show_medians(&self) -> bool {
        self.plot.get_show_medians()
    }
    /// Set arbitrary quantile probabilities in `[0, 1]` to draw across each violin profile.
    pub fn quantiles(
        mut self,
        probabilities: impl IntoIterator<Item = f64>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.quantiles(probabilities)?;
        Ok(self)
    }
    /// Inspect the declared quantile probabilities.
    #[must_use]
    pub fn get_quantiles(&self) -> &[f64] {
        self.plot.get_quantiles()
    }
    /// Borrow the caller-supplied density profiles when constructed via curves.
    #[must_use]
    pub fn get_profiles(&self) -> Option<&crate::plots::DensityProfiles> {
        self.plot.get_profiles()
    }
}
stat_result!(Raincloud, crate::plots::RaincloudGeometry);
stat_result!(PointInterval, crate::stats::StatResult);
stat_result!(Forest, crate::stats::StatResult);
stat_result!(Coefficient, crate::stats::StatResult);

macro_rules! distribution_group_result {
    ($kind:ident, $result:ident) => {
        impl PlotAdapter<'_, kind::$kind> {
            /// Prepare the actual selected original group of a distribution panel.
            pub fn stat_result_group(
                &self,
                panel: &crate::layout::PanelPath,
                group: &crate::data::GroupKey,
            ) -> crate::Result<crate::plots::$result> {
                self.plot.stat_result_group(panel, group)
            }

            /// Prepare an original group with per-call resource options.
            pub fn stat_result_group_with_operation(
                &self,
                panel: &crate::layout::PanelPath,
                group: &crate::data::GroupKey,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<crate::plots::$result> {
                self.plot
                    .stat_result_group_with_operation(panel, group, options)
            }
        }
    };
}
distribution_group_result!(Density, DensityResult);
distribution_group_result!(Marginal, DensityResult);
distribution_group_result!(Matrix, DensityResult);
distribution_group_result!(MappedMatrix, DensityResult);
distribution_group_result!(MappedMarginal, DensityResult);
distribution_group_result!(Histogram, HistogramResult);
distribution_group_result!(Ecdf, EcdfResult);
impl PlotAdapter<'_, kind::SummaryLine> {
    /// Compute the summary result for one actual group in the selected panel.
    pub fn stat_result_group(
        &self,
        panel: &lichtung_plot::layout::PanelPath,
        group: &lichtung_plot::data::GroupKey,
    ) -> lichtung_plot::Result<lichtung_plot::stats::StatResult> {
        self.plot.stat_result_group(panel, group)
    }

    /// Compute one group's summary result with explicit operation options.
    pub fn stat_result_group_with_operation(
        &self,
        panel: &lichtung_plot::layout::PanelPath,
        group: &lichtung_plot::data::GroupKey,
        options: &lichtung_plot::operation::OperationOptions,
    ) -> lichtung_plot::Result<lichtung_plot::stats::StatResult> {
        self.plot
            .stat_result_group_with_operation(panel, group, options)
    }
}

macro_rules! regional_density_result {
    ($kind:ident) => {
        impl PlotAdapter<'_, kind::$kind> {
            /// Prepare actual density values for the selected scientific region.
            pub fn stat_result_in(
                &self,
                panel: &crate::layout::PanelPath,
            ) -> crate::Result<crate::plots::DensityResult> {
                self.plot.stat_result_in(panel)
            }

            /// Prepare the selected region with operation options.
            pub fn stat_result_in_with_operation(
                &self,
                panel: &crate::layout::PanelPath,
                options: &crate::operation::OperationOptions,
            ) -> crate::Result<crate::plots::DensityResult> {
                self.plot.stat_result_in_with_operation(panel, options)
            }
        }
    };
}
regional_density_result!(Marginal);
regional_density_result!(Matrix);
regional_density_result!(MappedMatrix);
regional_density_result!(MappedMarginal);

impl PlotAdapter<'_, kind::Matrix> {
    /// Remove cells whose zero-based column exceeds their row, or restore them.
    #[must_use]
    pub fn corner(mut self, corner: bool) -> Self {
        self.plot = self.plot.corner(corner);
        self
    }
}

impl<K: kind::MatrixFamily> PlotAdapter<'_, K> {
    /// Declare the original measurement of a variable on both Matrix axes.
    pub fn matrix_unit(
        mut self,
        variable: impl Into<crate::data::RawKey>,
        unit: impl crate::units::IntoUnit,
    ) -> crate::Result<Self> {
        self.plot = self.plot.matrix_unit(variable, unit)?;
        Ok(self)
    }

    /// Set the display policy on both axes of this original variable.
    pub fn matrix_target_unit(
        mut self,
        variable: impl Into<crate::data::RawKey>,
        target: impl crate::units::IntoUnitTarget,
    ) -> crate::Result<Self> {
        self.plot = self.plot.matrix_target_unit(variable, target)?;
        Ok(self)
    }

    /// Use an explicit physical relation for a fixed display target.
    pub fn matrix_target_unit_with(
        mut self,
        variable: impl Into<crate::data::RawKey>,
        target: impl crate::units::IntoUnit,
        relation: crate::units::Equivalency,
    ) -> crate::Result<Self> {
        self.plot = self
            .plot
            .matrix_target_unit_with(variable, target, relation)?;
        Ok(self)
    }

    /// Read the resolved source, including the column's original metadata.
    pub fn get_matrix_unit(
        &self,
        variable: impl Into<crate::data::RawKey>,
    ) -> crate::Result<Option<&crate::units::Unit>> {
        self.plot.get_matrix_unit(variable)
    }

    /// Original spelling of the resolved source.
    pub fn get_matrix_unit_declaration(
        &self,
        variable: impl Into<crate::data::RawKey>,
    ) -> crate::Result<Option<&str>> {
        self.plot.get_matrix_unit_declaration(variable)
    }

    /// Display policy before training.
    pub fn get_matrix_target_unit(
        &self,
        variable: impl Into<crate::data::RawKey>,
    ) -> crate::Result<Option<&crate::units::UnitTarget>> {
        self.plot.get_matrix_target_unit(variable)
    }

    /// Physical relation selected for this original variable.
    pub fn get_matrix_equivalency(
        &self,
        variable: impl Into<crate::data::RawKey>,
    ) -> crate::Result<Option<crate::units::Equivalency>> {
        self.plot.get_matrix_equivalency(variable)
    }

    /// Remove the variable declaration, preserving any column metadata.
    pub fn clear_matrix_unit(
        mut self,
        variable: impl Into<crate::data::RawKey>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.clear_matrix_unit(variable)?;
        Ok(self)
    }

    /// Clear this variable's target and explicit physical relation.
    pub fn clear_matrix_target_unit(
        mut self,
        variable: impl Into<crate::data::RawKey>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.clear_matrix_target_unit(variable)?;
        Ok(self)
    }

    /// Forward the original variable's numeric tick format to both Matrix axes.
    pub fn matrix_tick_format(
        mut self,
        variable: impl Into<crate::data::RawKey>,
        format: impl Into<Option<NumericFormat>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.matrix_tick_format(variable, format)?;
        Ok(self)
    }
}

impl<'source, K: kind::MatrixFamily> PlotAdapter<'source, K> {
    fn region(
        self,
        mark: impl Into<MatrixMark>,
        apply: impl FnOnce(Plot<K>, crate::plots::MatrixMark) -> crate::Result<Plot<kind::MappedMatrix>>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMatrix>, crate::AdapterError> {
        let mark = match mark.into() {
            MatrixMark::Blank => crate::plots::MatrixMark::Blank,
            MatrixMark::Pair => crate::plots::MatrixMark::Pair,
            MatrixMark::Draw(draw) => {
                crate::plots::MatrixMark::Draw(self.bind_regional_draw(draw)?)
            }
        };
        self.with_plot_kind(|plot| apply(plot, mark))
    }

    /// Replace the univariate drawing at occupied equal-key pairs.
    pub fn diagonal(
        self,
        mark: impl Into<MatrixMark>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMatrix>, crate::AdapterError> {
        self.region(mark, Plot::diagonal)
    }

    /// Replace the default bivariate drawing, including unequal keys at equal positions.
    pub fn off_diagonal(
        self,
        mark: impl Into<MatrixMark>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMatrix>, crate::AdapterError> {
        self.region(mark, Plot::off_diagonal)
    }

    /// Replace unequal-key pairs strictly below the positional diagonal.
    pub fn lower(
        self,
        mark: impl Into<MatrixMark>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMatrix>, crate::AdapterError> {
        self.region(mark, Plot::lower)
    }

    /// Replace unequal-key pairs strictly above the positional diagonal.
    pub fn upper(
        self,
        mark: impl Into<MatrixMark>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMatrix>, crate::AdapterError> {
        self.region(mark, Plot::upper)
    }

    /// Replace one occupied cell by original keys, ahead of every regional rule.
    pub fn pair_mark(
        self,
        x: impl Into<crate::data::RawKey>,
        y: impl Into<crate::data::RawKey>,
        mark: impl Into<MatrixMark>,
    ) -> std::result::Result<PlotAdapter<'source, kind::MappedMatrix>, crate::AdapterError> {
        let x = x.into();
        let y = y.into();
        self.region(mark, |plot, mark| plot.pair_mark(x, y, mark))
    }
}

impl PlotAdapter<'_, kind::MappedMatrix> {
    /// Resume the effective regional rule at an occupied pair.
    pub fn clear_pair_mark(
        mut self,
        x: impl Into<crate::data::RawKey>,
        y: impl Into<crate::data::RawKey>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.clear_pair_mark(x, y)?;
        Ok(self)
    }

    /// Effective original draw before local edits, if the selected cell has one.
    pub fn panel_draw(
        &self,
        panel: &crate::layout::PanelPath,
    ) -> crate::Result<Option<&crate::data::PanelDraw>> {
        self.plot.panel_draw(panel)
    }

    /// Snapshot the bound child at a Matrix path.
    pub fn get_panel(&self, panel: &crate::layout::PanelPath) -> crate::Result<Plot> {
        self.plot.get_panel(panel)
    }

    /// Change occupancy by position, binding only newly occupied children.
    pub fn corner(mut self, corner: bool) -> crate::Result<Self> {
        self.plot = self.plot.corner(corner)?;
        Ok(self)
    }
}

impl<K: kind::Marker> PlotAdapter<'_, K> {
    /// Replace one actual numeric consumer's format without changing data lookup.
    pub fn numeric_format<'f>(
        mut self,
        format: impl Into<Option<&'f NumericFormat>>,
        target: crate::formatting::NumericTarget,
    ) -> crate::Result<Self> {
        self.plot = self.plot.numeric_format(format, target)?;
        Ok(self)
    }

    /// Read the actual original authored numeric format.
    pub fn get_numeric_format(
        &self,
        target: impl std::borrow::Borrow<crate::formatting::NumericTarget>,
    ) -> crate::Result<Option<&NumericFormat>> {
        self.plot.get_numeric_format(target)
    }

    /// Capture the actual native declaration and its input requirements.
    pub fn get_recipe(&self) -> crate::Result<crate::recipe::Recipe> {
        self.plot.get_recipe()
    }

    /// Write this native declaration and return the same Recipe.
    pub fn recipe(&self, path: impl AsRef<Path>) -> crate::Result<crate::recipe::Recipe> {
        self.plot.recipe(path)
    }
    /// Capture the selected full or visual native declaration.
    pub fn get_recipe_with_scope(
        &self,
        scope: crate::recipe::PlotRecipeScope,
    ) -> crate::Result<crate::recipe::Recipe> {
        self.plot.get_recipe_with_scope(scope)
    }

    /// Write the selected native declaration and return that same Recipe.
    pub fn recipe_with_scope(
        &self,
        path: impl AsRef<Path>,
        scope: crate::recipe::PlotRecipeScope,
    ) -> crate::Result<crate::recipe::Recipe> {
        self.plot.recipe_with_scope(path, scope)
    }

    /// Apply visual requests to this native plot, preserving its source context.
    pub fn apply_style<'a>(
        mut self,
        source: impl Into<crate::recipe::StyleSource<'a>>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.apply_style(source)?;
        Ok(self)
    }

    /// Capture the actual native declaration with explicit operation options.
    pub fn get_recipe_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::recipe::Recipe> {
        self.plot.get_recipe_with_operation(options)
    }

    /// Write this native declaration and return the same Recipe with explicit operation options.
    pub fn recipe_with_operation(
        &self,
        path: impl AsRef<Path>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::recipe::Recipe> {
        self.plot.recipe_with_operation(path, options)
    }

    /// Capture the selected full or visual native declaration with explicit operation options.
    pub fn get_recipe_with_scope_and_operation(
        &self,
        scope: crate::recipe::PlotRecipeScope,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::recipe::Recipe> {
        self.plot
            .get_recipe_with_scope_and_operation(scope, options)
    }

    /// Write the selected native declaration with explicit operation options.
    pub fn recipe_with_scope_and_operation(
        &self,
        path: impl AsRef<Path>,
        scope: crate::recipe::PlotRecipeScope,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::recipe::Recipe> {
        self.plot
            .recipe_with_scope_and_operation(path, scope, options)
    }

    /// Apply visual requests to this native plot using explicit operation options.
    pub fn apply_style_with_operation<'a>(
        mut self,
        source: impl Into<crate::recipe::StyleSource<'a>>,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<Self> {
        self.plot = self.plot.apply_style_with_operation(source, options)?;
        Ok(self)
    }

    /// Clear any explicit primary point shape override.
    #[must_use]
    pub fn clear_point_shape(mut self) -> Self {
        self.plot = self.plot.clear_point_shape();
        self
    }

    /// Inspect explicit primary point shape override, if set.
    #[must_use]
    pub fn get_point_shape(&self) -> Option<&crate::style::PointShape> {
        self.plot.get_point_shape()
    }

    /// Inspect explicit primary point outline stroke override.
    #[must_use]
    pub fn get_point_outline_stroke(&self) -> &crate::style::StyleOverride<crate::style::Stroke> {
        self.plot.get_point_outline_stroke()
    }

    /// Inspect ordered pass-major `PathEffect` passes on the primary layer.
    #[must_use]
    pub fn get_primary_path_effects(&self) -> &[crate::style::PathEffect] {
        self.plot.get_primary_path_effects()
    }

    /// Attach a native element, layer, geometry, or [`crate::LayerAdapter`].
    #[allow(
        clippy::should_implement_trait,
        reason = "forwards DF16 public builder method Plot::add"
    )]
    pub fn add(
        mut self,
        content: impl Into<crate::elements::ElementSnapshot>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.add(content)?;
        Ok(self)
    }

    /// Attach a named native element, layer, geometry, or [`crate::LayerAdapter`].
    pub fn add_named(
        mut self,
        content: impl Into<crate::elements::ElementSnapshot>,
        name: impl Into<String>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.add_named(content, name)?;
        Ok(self)
    }

    /// Place one shaped line along a native [`crate::elements::Path2D`], a live native
    /// path, or a primary or installed Line or LinePath route, preserving this adapter's
    /// exact family and source-binding context.
    ///
    /// Pass a live [`crate::elements::ElementRef`] from [`Self::element_ref`] (with
    /// [`crate::elements::ElementRef::group`] to disambiguate routes), or attach a
    /// configured [`crate::Element::pathtext`] via [`Self::add`] or [`Self::add_with`].
    pub fn pathtext(
        mut self,
        carrier: impl Into<crate::elements::PathTextCarrier>,
        text: impl Into<Text>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.pathtext(carrier, text)?;
        Ok(self)
    }

    /// Place one shaped line along independent `track` coordinates (`x`, `y`) without
    /// drawing a visible line or modifying this plot's main lookup source.
    ///
    /// Resolves `x` and `y` against `track` via [`crate::LayerAdapter::from_data`] and
    /// [`crate::elements::PathTextCarrier::LayerXY`], closing the layer snapshot on
    /// attachment so `track`'s borrow does not outlive this call while preserving this
    /// adapter's exact family and main-source binding context. Use
    /// [`crate::LayerAdapter`] with [`crate::Element::pathtext`] for custom station,
    /// part, alignment, or transform options.
    pub fn pathtext_from_data(
        self,
        track: &polars_core::prelude::DataFrame,
        x: impl crate::binding::AxisInput,
        y: impl crate::binding::AxisInput,
        label: impl Into<Text>,
    ) -> std::result::Result<Self, crate::AdapterError> {
        let layer = crate::LayerAdapter::from_data(
            track,
            crate::Layer::new([crate::Element::pathtext(
                crate::elements::PathTextCarrier::LayerXY,
                label,
            )
            .into()]),
        )?
        .x(x)?
        .y(y)?;
        Ok(self.add(layer)?)
    }

    /// Override primary marker shape (including `PointShape::path`).
    #[must_use]
    pub fn point_shape(mut self, shape: crate::style::PointShape) -> Self {
        self.plot = self.plot.point_shape(shape);
        self
    }

    /// Override primary point outline with a complete vector [`crate::style::Stroke`].
    #[must_use]
    pub fn point_outline_stroke(
        mut self,
        stroke: impl Into<crate::style::StyleOverride<crate::style::Stroke>>,
    ) -> Self {
        self.plot = self.plot.point_outline_stroke(stroke);
        self
    }

    /// Set ordered pass-major [`crate::style::PathEffect`] passes on the primary layer.
    #[must_use]
    pub fn primary_path_effects(
        mut self,
        effects: impl IntoIterator<Item = crate::style::PathEffect>,
    ) -> Self {
        self.plot = self.plot.primary_path_effects(effects);
        self
    }

    /// Convert this adapted plot into a mutable-structure [`crate::Drawing`] preserving its primary layer.
    #[must_use]
    pub fn into_drawing(self) -> crate::Drawing
    where
        K: kind::IntoDrawing,
    {
        self.plot.into_drawing()
    }

    /// Inspect metadata for one live declaration or member-selected reference (`02`).
    pub fn element_info(
        &self,
        reference: &crate::elements::ElementRef,
    ) -> crate::Result<crate::elements::ElementInfo> {
        self.plot.element_info(reference)
    }

    /// Inspect immutable local property directives for one live declaration or member (`02`).
    pub fn element_properties(
        &self,
        reference: &crate::elements::ElementRef,
    ) -> crate::Result<crate::elements::ElementProperties> {
        self.plot.element_properties(reference)
    }

    /// Atomically apply typed property edits to one or more references (`02`).
    pub fn edit_elements(
        mut self,
        references: impl IntoIterator<Item = crate::elements::ElementRef>,
        edits: impl IntoIterator<Item = crate::elements::ElementEdit>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.edit_elements(references, edits)?;
        Ok(self)
    }

    /// Atomically replace one declaration root or child element (`02`).
    pub fn replace_element(
        mut self,
        reference: &crate::elements::ElementRef,
        replacement: impl Into<crate::elements::ElementSnapshot>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.replace_element(reference, replacement)?;
        Ok(self)
    }

    /// Atomically reorder sibling declarations under the same immediate parent (`02`).
    pub fn move_elements(
        mut self,
        references: impl IntoIterator<Item = crate::elements::ElementRef>,
        order: crate::elements::LayerOrder,
    ) -> crate::Result<Self> {
        self.plot = self.plot.move_elements(references, order)?;
        Ok(self)
    }

    /// Atomically remove one or more declaration-level layers or child elements (`02`).
    pub fn remove_elements(
        mut self,
        references: impl IntoIterator<Item = crate::elements::ElementRef>,
    ) -> crate::Result<Self> {
        self.plot = self.plot.remove_elements(references)?;
        Ok(self)
    }

    /// Prepare and freeze one scene with exact same-frame semantic picking (`02`).
    pub fn render_for_picking(&self) -> crate::Result<crate::elements::PickFrame> {
        self.plot.render_for_picking()
    }

    /// Prepare and freeze one scene with semantic picking using explicit operation options (`02`).
    pub fn render_for_picking_with_operation(
        &self,
        options: &crate::operation::OperationOptions,
    ) -> crate::Result<crate::elements::PickFrame> {
        self.plot.render_for_picking_with_operation(options)
    }
}

stat_result!(Horizon, crate::plots::HorizonResult);
stat_result!(Stackplot, crate::plots::StackplotResult);
family_forward!(Stackplot,alignment(mode:crate::plots::StackAlignment));
impl PlotAdapter<'_, kind::Stackplot> {
    /// Read the declared stack alignment.
    pub fn get_alignment(&self) -> crate::plots::StackAlignment {
        self.plot.get_alignment()
    }
}
macro_rules! stack_normalization {
    ($kind:ident) => {
family_forward!($kind,normalization(mode:crate::plots::StackNorm));
impl PlotAdapter<'_, kind::$kind> {
    /// Read the declared stack normalization.
    pub fn get_normalization(&self) -> crate::plots::StackNorm {
        self.plot.get_normalization()
    }
}
    };
}
stack_normalization!(Stackplot);
stack_normalization!(StackedBar);
stack_normalization!(StackedHorizontalBar);
family_forward!(Stackplot,baseline(mode:crate::plots::StackBaseline));
impl PlotAdapter<'_, kind::Stackplot> {
    /// Read the declared stack baseline.
    pub fn get_baseline(&self) -> crate::plots::StackBaseline {
        self.plot.get_baseline()
    }
}

stat_result!(Upset, crate::plots::UpsetResult);
impl PlotAdapter<'_, kind::Upset> {
    /// Select exclusive or inclusive intersection display semantics.
    pub fn intersection_mode(
        mut self,
        mode: crate::plots::IntersectionMode,
    ) -> BindingResult<Self> {
        self.plot = self.plot.intersection_mode(mode)?;
        Ok(self)
    }

    /// Select ordering of intersections (`Cardinality`, `Degree`, or `Input`).
    pub fn sort_by(mut self, sort: crate::plots::IntersectionSort) -> BindingResult<Self> {
        self.plot = self.plot.sort_by(sort)?;
        Ok(self)
    }

    /// Show or hide the empty/outside (`()`) combination.
    pub fn include_outside(mut self, include: bool) -> BindingResult<Self> {
        self.plot = self.plot.include_outside(include)?;
        Ok(self)
    }

    /// Show or hide zero-valued non-empty set combinations.
    pub fn include_empty_subsets(mut self, include: bool) -> BindingResult<Self> {
        self.plot = self.plot.include_empty_subsets(include)?;
        Ok(self)
    }

    /// Configure how null boolean indicators and weights are handled.
    pub fn missing(mut self, policy: crate::plots::SetMissingPolicy) -> BindingResult<Self> {
        self.plot = self.plot.missing(policy)?;
        Ok(self)
    }

    /// Attach nonnegative observation weights from the bound DataFrame or a direct Series/Column.
    pub fn weights(mut self, values: impl crate::binding::NumericInput) -> BindingResult<Self> {
        let capture = self.capture();
        let weights = capture.bind(values, 1, |input, s| input.bind_numeric(s, "weights"))?;
        self.plot = self.plot.weights(weights)?;
        Ok(self)
    }

    /// Filter displayed intersections to those with count/mass at least `threshold`.
    pub fn min_intersection(
        mut self,
        threshold: impl Into<crate::plots::SetThreshold>,
    ) -> BindingResult<Self> {
        self.plot = self.plot.min_intersection(threshold)?;
        Ok(self)
    }

    /// Clear any `min_intersection` display filter.
    pub fn clear_min_intersection(mut self) -> BindingResult<Self> {
        self.plot = self.plot.clear_min_intersection()?;
        Ok(self)
    }

    /// Limit the number of displayed intersections (positive or `None`).
    pub fn max_intersections(mut self, limit: Option<usize>) -> BindingResult<Self> {
        self.plot = self.plot.max_intersections(limit)?;
        Ok(self)
    }

    /// Mount an attribute sub-panel, resolving Polars fields against this plot's DataFrame.
    pub fn attribute_panel(mut self, draw: impl Into<super::PanelDraw>) -> BindingResult<Self> {
        let draw = self.bind_regional_draw(draw.into())?;
        self.plot = self.plot.attribute_panel(draw)?;
        Ok(self)
    }

    /// Read the authored intersection display mode.
    #[must_use]
    pub fn get_intersection_mode(&self) -> crate::plots::IntersectionMode {
        self.plot.get_intersection_mode()
    }

    /// Read the authored intersection sort rule.
    #[must_use]
    pub fn get_sort_by(&self) -> crate::plots::IntersectionSort {
        self.plot.get_sort_by()
    }

    /// Read the authored `min_intersection` display filter.
    #[must_use]
    pub fn get_min_intersection(&self) -> Option<&crate::plots::SetThreshold> {
        self.plot.get_min_intersection()
    }

    /// Read the authored `max_intersections` display cap.
    #[must_use]
    pub fn get_max_intersections(&self) -> Option<usize> {
        self.plot.get_max_intersections()
    }

    /// Read whether the outside (`()`) combination is included.
    #[must_use]
    pub fn get_include_outside(&self) -> bool {
        self.plot.get_include_outside()
    }

    /// Read whether zero-valued non-empty subsets are included.
    #[must_use]
    pub fn get_include_empty_subsets(&self) -> bool {
        self.plot.get_include_empty_subsets()
    }

    /// Read the authored missing-indicator policy.
    #[must_use]
    pub fn get_missing(&self) -> crate::plots::SetMissingPolicy {
        self.plot.get_missing()
    }
}

stat_result!(Euler, crate::plots::EulerResult);
impl PlotAdapter<'_, kind::Euler> {
    /// Configure how null boolean indicators and weights are handled.
    pub fn missing(mut self, policy: crate::plots::SetMissingPolicy) -> BindingResult<Self> {
        self.plot = self.plot.missing(policy)?;
        Ok(self)
    }

    /// Attach nonnegative observation weights from the bound DataFrame or a direct Series/Column.
    pub fn weights(mut self, values: impl crate::binding::NumericInput) -> BindingResult<Self> {
        let capture = self.capture();
        let weights = capture.bind(values, 1, |input, s| input.bind_numeric(s, "weights"))?;
        self.plot = self.plot.weights(weights)?;
        Ok(self)
    }

    /// Read the authored missing-indicator policy.
    #[must_use]
    pub fn get_missing(&self) -> crate::plots::SetMissingPolicy {
        self.plot.get_missing()
    }
    /// Configure `mode` on the native diagram.
    #[must_use]
    pub fn mode(mut self, value: crate::plots::EulerMode) -> Self {
        self.plot = self.plot.mode(value);
        self
    }
    /// Original `mode` setting.
    #[must_use]
    pub fn get_mode(&self) -> crate::plots::EulerMode {
        self.plot.get_mode()
    }
    /// Configure `shape` on the native diagram.
    #[must_use]
    pub fn shape(mut self, value: crate::plots::EulerShape) -> Self {
        self.plot = self.plot.shape(value);
        self
    }
    /// Original `shape` setting.
    #[must_use]
    pub fn get_shape(&self) -> crate::plots::EulerShape {
        self.plot.get_shape()
    }
    /// Configure `seed` on the native diagram.
    #[must_use]
    pub fn seed(mut self, value: u64) -> Self {
        self.plot = self.plot.seed(value);
        self
    }
    /// Original `seed` setting.
    #[must_use]
    pub fn get_seed(&self) -> u64 {
        self.plot.get_seed()
    }
    /// Configure `region_labels` on the native diagram.
    #[must_use]
    pub fn region_labels(mut self, value: bool) -> Self {
        self.plot = self.plot.region_labels(value);
        self
    }
    /// Original `region_labels` setting.
    #[must_use]
    pub fn get_region_labels(&self) -> bool {
        self.plot.get_region_labels()
    }
    /// Configure `allow_approximate` on the native diagram.
    #[must_use]
    pub fn allow_approximate(mut self, value: bool) -> Self {
        self.plot = self.plot.allow_approximate(value);
        self
    }
    /// Original `allow_approximate` setting.
    #[must_use]
    pub fn get_allow_approximate(&self) -> bool {
        self.plot.get_allow_approximate()
    }
    /// Configure `area_tolerance` on the native diagram.
    pub fn area_tolerance(mut self, value: f64) -> BindingResult<Self> {
        self.plot = self.plot.area_tolerance(value)?;
        Ok(self)
    }
    /// Original `area_tolerance` setting.
    #[must_use]
    pub fn get_area_tolerance(&self) -> f64 {
        self.plot.get_area_tolerance()
    }
    /// Configure `max_iterations` on the native diagram.
    pub fn max_iterations(mut self, value: usize) -> BindingResult<Self> {
        self.plot = self.plot.max_iterations(value)?;
        Ok(self)
    }
    /// Original `max_iterations` setting.
    #[must_use]
    pub fn get_max_iterations(&self) -> usize {
        self.plot.get_max_iterations()
    }
    /// Configure `boundaries` on the native diagram.
    pub fn boundaries(mut self, value: lichtung_plot::elements::Geometry2D) -> BindingResult<Self> {
        self.plot = self.plot.boundaries(value)?;
        Ok(self)
    }
    /// Original `boundaries` setting.
    #[must_use]
    pub fn get_boundaries(&self) -> Option<&lichtung_plot::elements::Geometry2D> {
        self.plot.get_boundaries()
    }
}
stat_result!(CalendarHeatmap, crate::plots::CalendarResult);
family_forward!(CalendarHeatmap, week_start(week_start: crate::plots::WeekStart));
family_forward!(CalendarHeatmap, clear_week_start());
family_forward!(CalendarHeatmap, month_borders(enabled: bool));
family_forward!(CalendarHeatmap, clear_month_borders());
family_forward!(CalendarHeatmap, aggregate(aggregate: crate::plots::CalendarAggregate));
family_forward!(CalendarHeatmap, clear_aggregate());
family_forward!(CalendarHeatmap, timezone(timezone: crate::data::TimeZone));
family_forward!(CalendarHeatmap, clear_timezone());
family_forward!(CalendarHeatmap, clear_locale());
family_forward!(CalendarHeatmap, show_values(enabled: bool));
family_forward!(CalendarHeatmap, clear_show_values());
impl PlotAdapter<'_, kind::CalendarHeatmap> {
    /// Read the configured starting weekday.
    #[must_use]
    pub fn get_week_start(&self) -> crate::plots::WeekStart {
        self.plot.get_week_start()
    }

    /// Read whether stepped month borders are enabled.
    #[must_use]
    pub fn get_month_borders(&self) -> bool {
        self.plot.get_month_borders()
    }

    /// Read the configured daily aggregation rule.
    #[must_use]
    pub fn get_aggregate(&self) -> Option<crate::plots::CalendarAggregate> {
        self.plot.get_aggregate()
    }

    /// Read the configured timezone override.
    #[must_use]
    pub fn get_timezone(&self) -> Option<&crate::data::TimeZone> {
        self.plot.get_timezone()
    }

    /// Set the BCP-47 locale used to format localized Gregorian month and weekday labels.
    pub fn locale(mut self, locale: impl Into<String>) -> crate::Result<Self> {
        self.plot = self.plot.locale(locale)?;
        Ok(self)
    }

    /// Read the configured BCP-47 locale tag, if any.
    #[must_use]
    pub fn get_locale(&self) -> Option<&str> {
        self.plot.get_locale()
    }

    /// Read whether per-cell numeric value labels are enabled.
    #[must_use]
    pub fn get_show_values(&self) -> bool {
        self.plot.get_show_values()
    }
}
family_forward!(ConfusionMatrix, cell_value_format(format: impl Into<Option<NumericFormat>>));
family_forward!(ConfusionMatrix, proportion_format(format: impl Into<Option<NumericFormat>>));
family_forward!(ConfusionMatrix,value_text_layout(layout:TextLayout));
family_forward!(ConfusionMatrix,highlight_diagonal(enabled:bool));
