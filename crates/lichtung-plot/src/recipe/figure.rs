use std::path::Path;

use crate::{
    kind,
    operation::OperationOptions,
    output::{Format, PngOptions},
    plots::PlotKind,
    Error, Plot, Result, Theme,
};

macro_rules! families {
    ($($family:ident => $name:literal $([$mapped:ident])?),+ $(,)?) => {
        pub(crate) const FAMILIES: &[(PlotKind,&str)] = &[$((PlotKind::$family,$name),)+];
        /// A rebuilt, editable native figure retains its exact family.
        #[derive(Clone)]
        #[non_exhaustive]
        pub enum RecipeFigure {
            $(#[doc=concat!("A native ",$name," plot.")] $family(Plot<kind::$family>),)+
            $($(#[doc=concat!("A native ",$name," plot with mounted drawings.")] $mapped(Plot<kind::$mapped>),)?)+
            /// A rebuilt editable Canvas grid.
            Canvas(crate::Canvas),
            /// An ordered collection of independently editable scientific panels.
            Faceted(crate::Faceted),
            /// An independent complete theme declaration.
            Theme(Box<Theme>),
        }

        impl RecipeFigure {
            pub(crate) fn from_description(description:crate::builder::PlotDescription) -> Self {
                let mapped = description.payload.has_mounted_panels();
                match description.kind() {
                    $($(PlotKind::$family if mapped =>
                        Self::$mapped(Plot::from_recipe_description(description)),)?
                      PlotKind::$family=>Self::$family(Plot::from_recipe_description(description)),)+
                }
            }
        }

        pub(crate) fn plot_kind(name:&str)->Result<PlotKind> {
            match name {
                $($name=>Ok(PlotKind::$family),)+
                "funnel" => Err(Error::Data(
                    "ambiguous plot kind \"funnel\"; use \"stage_funnel\" for ordered stage retention and volume funnels (effect/standard-error diagnostic funnels are not provided)".into(),
                )),
                _=>Err(Error::Data(format!("unknown plot kind {name:?}").into())),
            }
        }

        families!(@dispatch $($family, $($mapped,)?)+);
    };
    (@dispatch $($family:ident,)+) => {
        impl RecipeFigure {
            pub(super) fn into_panel_plot(self) -> Result<Plot> {
                match self {
                    $(Self::$family(plot)=>Ok(plot.erase()),)+
                    _=>Err(super::codec::invalid("panel draw requires a Full Plot recipe")),
                }
            }

            /// Inspect the actual plot family, if this declaration is a plot.
            pub const fn kind(&self)->Option<PlotKind> {
                match self {
                    $(Self::$family(_)=>Some(<kind::$family as kind::ExactFamily>::KIND),)+
                    Self::Canvas(_)|Self::Faceted(_)|Self::Theme(_)=>None,
                }
            }

            pub(crate) fn check_science(&self)->Result<()> {
                match self {
                    $(Self::$family(plot)=>check_plot(plot.description()),)+
                    Self::Canvas(canvas)=>canvas.check_recipe_science(),
                    Self::Faceted(root)=>root.canvas.check_recipe_science(),
                    Self::Theme(_)=>Ok(()),
                }
            }

            /// Validate the complete rebuilt figure.
            pub fn preflight(&self)->Result<()> {
                self.preflight_with_operation(&OperationOptions::default())
            }

            /// Perform this operation using the caller's cancellation options.
            pub fn preflight_with_operation(&self,options:&OperationOptions)->Result<()> {
                match self {
                    $(Self::$family(plot)=>plot.preflight_with_operation(options),)+
                    Self::Canvas(canvas)=>canvas.preflight_with_operation(options),
                    Self::Faceted(root)=>root.preflight_with_operation(options),
                    Self::Theme(_)=>Ok(()),
                }
            }

            /// Read the accepted native layout.
            pub fn layout_report(&self)->Result<crate::layout::LayoutReport> {
                self.layout_report_with_operation(&OperationOptions::default())
            }

            /// Perform this operation using the caller's cancellation options.
            pub fn layout_report_with_operation(&self,options:&OperationOptions)->Result<crate::layout::LayoutReport> {
                match self {
                    $(Self::$family(plot)=>plot.layout_report_with_operation(options),)+
                    Self::Canvas(canvas)=>canvas.layout_report_with_operation(options),
                    Self::Faceted(root)=>root.layout_report_with_operation(options),
                    Self::Theme(_)=>Err(no_figure()),
                }
            }

            /// Freeze the figure with its same-operation scientific results.
            pub fn render_with_results(&self)->Result<crate::stats::RenderWithResults> {
                self.render_with_results_with_operation(&OperationOptions::default())
            }

            /// Perform this operation using the caller's cancellation options.
            pub fn render_with_results_with_operation(&self,options:&OperationOptions)->Result<crate::stats::RenderWithResults> {
                match self {
                    $(Self::$family(plot)=>plot.render_with_results_with_operation(options),)+
                    Self::Canvas(canvas)=>canvas.render_with_results_with_operation(options),
                    Self::Faceted(root)=>root.render_with_results_with_operation(options),
                    Self::Theme(_)=>Err(no_figure()),
                }
            }

            /// Extract the current editable declaration.
            pub fn get_recipe(&self)->Result<super::Recipe> {
                self.get_recipe_with_operation(&OperationOptions::default())
            }

            /// Perform this operation using the caller's cancellation options.
            pub fn get_recipe_with_operation(&self,options:&OperationOptions)->Result<super::Recipe> {
                match self {
                    $(Self::$family(plot)=>plot.get_recipe_with_operation(options),)+
                    Self::Canvas(canvas)=>canvas.get_recipe_with_operation(options),
                    Self::Faceted(root)=>root.get_recipe_with_operation(options),
                    Self::Theme(theme)=>theme.get_recipe_with_operation(options),
                }
            }

            /// Freeze the rebuilt figure in a native Output.
            pub fn render(&self)->Result<crate::Output> {
                self.render_with_operation(&OperationOptions::default())
            }

            /// Prepare and freeze under one cancellable operation.
            pub fn render_with_operation(&self,options:&OperationOptions)->Result<crate::Output> {
                crate::operation::run(options,||self.freeze())
            }

            pub(crate) fn freeze(&self)->Result<crate::Output> {
                match self {
                    $(Self::$family(plot)=>plot.freeze(),)+
                    Self::Canvas(canvas)=>canvas.freeze(),
                    Self::Faceted(root)=>root.canvas.freeze(),
                    Self::Theme(_)=>Err(no_figure()),
                }
            }

            /// Publish outlined SVG.
            pub fn svg(&self,path:impl AsRef<Path>)->Result<crate::Output> {
                self.svg_with_operation(path,&OperationOptions::default())
            }
            /// Publish with the caller's cancellation options.
            pub fn svg_with_operation(&self,path:impl AsRef<Path>,options:&OperationOptions)->Result<crate::Output> {
                self.save_with_operation(path,Format::svg(),options)
            }

            /// Publish SVG retaining selectable text.
            pub fn svg_preserve_text(&self,path:impl AsRef<Path>)->Result<crate::Output> {
                self.svg_preserve_text_with_operation(path,&OperationOptions::default())
            }
            /// Publish with the caller's cancellation options.
            pub fn svg_preserve_text_with_operation(&self,path:impl AsRef<Path>,options:&OperationOptions)->Result<crate::Output> {
                self.save_with_operation(path,Format::svg().preserve_text(true),options)
            }

            /// Publish the default balanced PNG.
            pub fn png(&self,path:impl AsRef<Path>)->Result<crate::Output> {
                self.png_with_operation(path,&OperationOptions::default())
            }
            /// Publish with the caller's cancellation options.
            pub fn png_with_operation(&self,path:impl AsRef<Path>,options:&OperationOptions)->Result<crate::Output> {
                self.save_with_operation(path,Format::png(),options)
            }

            /// Publish a source-sized PNG.
            pub fn png_preview(&self,path:impl AsRef<Path>)->Result<crate::Output> {
                self.png_preview_with_operation(path,&OperationOptions::default())
            }
            /// Publish with the caller's cancellation options.
            pub fn png_preview_with_operation(&self,path:impl AsRef<Path>,options:&OperationOptions)->Result<crate::Output> {
                self.save_with_operation(path,PngOptions { sizing:crate::output::PngSizing::Source,compression:crate::output::PngCompression::Balanced },options)
            }

            /// Publish a PNG with explicit device options.
            pub fn png_with_options(&self,path:impl AsRef<Path>,options:PngOptions)->Result<crate::Output> {
                self.png_with_options_with_operation(path,options,&OperationOptions::default())
            }
            /// Publish a PNG with explicit sampling and operation options.
            pub fn png_with_options_with_operation(&self,path:impl AsRef<Path>,options:PngOptions,operation:&OperationOptions)->Result<crate::Output> {
                self.save_with_operation(path,options,operation)
            }

            /// Write the current native declaration and return that same Recipe.
            pub fn recipe(&self,path:impl AsRef<Path>)->Result<super::Recipe> {
                self.recipe_with_operation(path,&OperationOptions::default())
            }
            /// Extract and write the declaration under one operation.
            pub fn recipe_with_operation(&self,path:impl AsRef<Path>,options:&OperationOptions)->Result<super::Recipe> {
                match self {
                    $(Self::$family(plot)=>plot.recipe_with_operation(path,options),)+
                    Self::Canvas(canvas)=>canvas.recipe_with_operation(path,options),
                    Self::Faceted(root)=>root.recipe_with_operation(path,options),
                    Self::Theme(theme)=>theme.recipe_with_operation(path,options),
                }
            }
        }

        impl TryFrom<&RecipeFigure> for crate::composition::CompositionSource {
            type Error=Error;
            fn try_from(figure:&RecipeFigure)->Result<Self>{
                match figure{
                    $(RecipeFigure::$family(plot)=>Ok(plot.into()),)+
                    RecipeFigure::Canvas(canvas)=>Ok(canvas.into()),
                    RecipeFigure::Faceted(root)=>Ok(root.into()),
                    RecipeFigure::Theme(_)=>Err(no_figure()),
                }
            }
        }
    }
}

fn no_figure() -> Error {
    Error::Data("independent theme has no drawable figure".into())
}

pub(crate) fn check_plot(source: &crate::builder::PlotDescription) -> Result<()> {
    check_plot_with_axes(source, &[])
}

pub(crate) fn check_plot_with_axes(
    source: &crate::builder::PlotDescription,
    axes: &[&crate::coordinates::AxisSource],
) -> Result<()> {
    crate::operation::phase(crate::errors::OperationPhase::Prepare)?;
    let measured = source.measured_scale_copy()?;
    let source = measured.as_deref().unwrap_or(source);
    source.validate_configuration(source.kind())?;
    let appearance = source.resolve_theme()?;
    if source.kind() == PlotKind::Table {
        source.configured_source_rows()?;
        if !axes.is_empty() {
            return Err(Error::Data("Table has no axes to borrow".into()));
        }
        return Ok(());
    }
    let operation = crate::font::canonical::OperationContext::new();
    let (mut registry, composition) =
        crate::plots::shared_x::prepare_plot(source, &operation, &appearance)?;
    crate::layout::interior::guide::validate_categorical_scale(&mut registry.panels, &operation)?;
    let parent_count = registry.panels.len();
    let mut insets = crate::orchestrator::insets::PreparedInsets::default();
    if source.has_scientific_children() {
        for slot in 0..parent_count {
            crate::orchestrator::insets::prepare_children(
                slot,
                &mut registry,
                &operation,
                &mut insets,
            )?;
        }
    }
    if !source.legend_content_spec().is_auto()
        || !axes.is_empty()
        || registry.panels.iter().any(|panel| {
            !panel.source.grid_lines_spec().is_empty()
                || panel.source.borrowed_rulers().next().is_some()
                || !panel.source.floating_components_spec().is_empty()
        })
    {
        // Child guides were prepared by their own owners during registration.
        let parents = &mut registry.panels[..parent_count];
        if source.has_facets() {
            crate::orchestrator::prepare_discrete_guide(source, &appearance, parents, &operation)?;
        } else {
            crate::layout::interior::guide::prepare_discrete_guides(
                source, parents, &operation, None, None,
            )?;
        }
        let mut plots = registry.finish()?;
        crate::canvas::axis::resolve_standalone_rails(&mut plots)?;
        crate::layout::panel::validate_local_grid_lines(&mut plots)?;
        let check = |axis: &crate::coordinates::AxisSource, path: &crate::layout::PanelPath| {
            let reference = axis.borrowed_ref().expect("borrowed placement axis");
            let fail = |message: &str| {
                Error::Data(
                    format!(
                        "Axis::from_panel({:?}, {:?}): {message}",
                        reference.path, reference.axis
                    )
                    .into(),
                )
            };
            let slot = crate::canvas::axis::borrowed_plot_slot(
                &plots,
                &composition,
                &insets,
                path,
                &fail,
            )?;
            let supplier = &plots[slot];
            crate::layout::panel::validate_borrowed_axis_source(
                supplier.source,
                supplier,
                &reference.axis,
                axis.minor_only.then_some("Ticks::minor"),
                &fail,
            )?;
            Ok(())
        };
        for axis in axes {
            check(
                axis,
                &axis.borrowed_ref().expect("borrowed placement axis").path,
            )?;
        }
        check_floats(&plots, check)?;
    }
    Ok(())
}

/// Check each mounted child under its real occurrence's effective theme.
/// A float borrows from the same enclosing scope as at final placement.
pub(crate) fn check_floats(
    plots: &[crate::orchestrator::registration::PlotRegistration<'_>],
    mut check: impl FnMut(&crate::coordinates::AxisSource, &crate::layout::PanelPath) -> Result<()>,
) -> Result<()> {
    for plot in plots {
        let source = plot.source;
        let facet = plot
            .scope
            .numeric_owner
            .original_facet
            .as_ref()
            .filter(|_| source.has_facets());
        for (i, float) in source.floating_components_spec().iter().enumerate() {
            crate::operation::check()?;
            if float
                .target
                .as_ref()
                .is_some_and(|target| !target.matches_plot_panel(facet))
                || float.placement.get_connector().is_some()
            {
                continue;
            }
            let placement = &float.placement;
            let result = if let Some(axis) = placement.borrowed_axis() {
                let reference = axis.borrowed_ref().expect("borrowed placement axis");
                if reference.path.is_root() {
                    crate::layout::panel::validate_borrowed_axis_source(
                        source,
                        plot,
                        &reference.axis,
                        axis.minor_only.then_some("Ticks::minor"),
                        &|message| Error::Data(message.to_owned().into()),
                    )
                    .map(|_| ())
                } else {
                    let path = crate::composition::PlotFloatingOccurrence::relative_supplier(
                        &plot.scope.occurrence.declaring_panel,
                        source.has_facets(),
                        &reference.path,
                    );
                    check(axis, &path)
                }
            } else {
                crate::builder::recipe::nested(|| {
                    placement.check_recipe_science(Some(&plot.appearance))
                })
            };
            result.map_err(|e| {
                e.with_prefix(&format!(
                    "Plot floating placement {i} at {:?}",
                    plot.scope.panel_path()
                ))
            })?;
        }
    }
    Ok(())
}

families! {
    Scatter=>"scatter", Histogram=>"histogram", Density=>"density", Ecdf=>"ecdf", Rugplot=>"rugplot", Eventplot=>"eventplot", Dotplot=>"dotplot", Timeline=>"timeline", DataEllipse=>"data_ellipse", CovarianceEllipse=>"covariance_ellipse", Ohlc=>"ohlc", Qq=>"qq",
    Stackplot=>"stackplot", Horizon=>"horizon", Area=>"area", Ribbon=>"ribbon", FillBetween=>"fill_between",
    PointInterval=>"point_interval", Errorbar=>"errorbar", Line=>"line", PartialDependence=>"partial_dependence", Step=>"step", SummaryLine=>"summary_line", Stairs=>"stairs", Trajectory=>"trajectory", LinePath=>"line_path",
    Stem=>"stem", Strip=>"strip",
    Interaction=>"interaction", Coefficient=>"coefficient", Forest=>"forest", Dumbbell=>"dumbbell",
    ConfusionMatrix=>"confusion_matrix", Heatmap=>"heatmap", CalendarHeatmap=>"calendar_heatmap", Bar=>"bar", HorizontalBar=>"horizontal_bar", StackedBar=>"stacked_bar",
    StackedHorizontalBar=>"stacked_horizontal_bar", Boxplot=>"boxplot", Boxenplot=>"boxenplot", Violin=>"violin", Ridgeline=>"ridgeline", Raincloud=>"raincloud",
    Regression=>"regression", Marginal=>"marginal" [MappedMarginal], Matrix=>"matrix" [MappedMatrix], Beeswarm=>"beeswarm", Waffle=>"waffle", Waterfall=>"waterfall", Euler=>"euler", Upset=>"upset", StageFunnel=>"stage_funnel",
    Indicator=>"indicator", Drawing=>"drawing",Table=>"table",
}
