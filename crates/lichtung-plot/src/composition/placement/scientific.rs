//! An installed placement owns one declaration. Its training host is never a
//! supplier in the enclosing layout's projection inventory.
use super::{CompositionSource, Placement, Source, StandaloneDomain};
use crate::builder::PlotDescription;
use crate::elements::{ElementQuery, ElementSnapshot, OccurrenceIdentity};
use crate::{Error, Result};

#[derive(Clone)]
pub(crate) struct ScientificPanel {
    pub(crate) host: PlotDescription,
    pub(super) domain: StandaloneDomain,
    pub(super) supports_axes: bool,
}

impl ScientificPanel {
    fn refresh_domain(&mut self) -> Result<()> {
        let entry = self
            .host
            .added_layers_spec()
            .first()
            .ok_or_else(|| crate::recipe::codec::invalid("missing scientific declaration"))?;
        if let Some(layer) = entry.as_authored() {
            if layer
                .elements
                .iter()
                .any(crate::Element::has_component_layout_in_tree)
            {
                return Err(Error::Data(
                    "responsive Element layout requires a local panel".into(),
                ));
            }
            layer.validate_alignment()?;
            self.domain = StandaloneDomain::authored(layer)?;
            self.supports_axes =
                crate::orchestrator::elements_draw::layer_uses_data_bindings(layer);
        } else {
            self.domain = if entry
                .as_scientific()
                .is_some_and(|sci| sci.source.primary_visible_spec())
            {
                StandaloneDomain::Provider
            } else {
                StandaloneDomain::Local
            };
            self.supports_axes = true;
        }

        Ok(())
    }

    // Only for exporting a placement as standalone content again. Canvas
    // measurement and readback use the installed host directly.
    pub(crate) fn snapshot(&self) -> Result<ElementSnapshot> {
        let o = OccurrenceIdentity::root_plot(&self.host);
        let roots = crate::elements::ops::query_elements(
            &self.host,
            &o.root,
            &o.ancestors,
            &o.placement,
            &o.declaring_panel,
            &o.declaring_panel,
            &ElementQuery::root(),
        )?;
        crate::elements::ops::read_element(
            &self.host,
            &o.root,
            &o.ancestors,
            &o.placement,
            &o.declaring_panel,
            roots
                .first()
                .ok_or_else(|| Error::Data("removed scientific panel has no declaration".into()))?,
        )
    }
}

impl CompositionSource {
    pub(crate) fn from_panel_recipe(host: PlotDescription) -> Result<Self> {
        let mut panel = ScientificPanel {
            host,
            domain: StandaloneDomain::Local,
            supports_axes: false,
        };
        panel.refresh_domain()?;
        Ok(Self(Source::Panel(std::sync::Arc::new(panel)), None))
    }

    pub(super) fn install_scientific(&mut self, component: bool) -> Result<()> {
        // Reattaching a Placement preserves its original domain policy, unlike
        // converting it to a read_element snapshot (which borrows a provider).
        if let Source::Panel(panel) = &mut self.0 {
            let host = &mut std::sync::Arc::make_mut(panel).host;
            host.refresh_placement_identity()?;
            return host.set_placement_mount(component);
        }
        let Source::Element(snapshot) = &self.0 else {
            return Ok(());
        };
        // Placement historically admits declarations whose closed environment,
        // alignment or domain is diagnosed only when the source is prepared.
        // Leave such declarations on that path, including its original errors.
        let domain = match StandaloneDomain::declaration(snapshot) {
            Ok(domain) => domain,
            Err(crate::Error::Data(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        let mut host = match crate::canvas::panel_host((**snapshot).clone(), false) {
            Ok(host) => host,
            Err(crate::Error::Data(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        host.set_placement_mount(component)?;
        self.0 = Source::Panel(std::sync::Arc::new(ScientificPanel {
            host,
            domain,
            supports_axes: self.supports_content_axes(),
        }));
        Ok(())
    }
}

impl super::PlotFloatingOccurrence<'_> {
    /// Check just the surviving edited installations in the final transaction.
    /// A component may occur several times under different local suppliers.
    pub(crate) fn validate_edited<'a, 'b>(
        references: impl IntoIterator<Item = &'a crate::elements::ElementRef>,
        resolve: impl Fn(&crate::layout::PanelPath) -> Result<Option<&'b PlotDescription>>,
    ) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for reference in references {
            let Some(id) = reference.component_root() else {
                continue;
            };
            let panel = reference.declaring_panel();
            if !seen.insert((panel, id)) {
                continue;
            }
            crate::operation::check()?;
            let Some(plot) = resolve(panel)? else {
                continue;
            };
            let Some((_, float)) = plot.floating_component(id) else {
                continue;
            };
            if let Some(link) = float.get_connector() {
                plot.validate_connector_targets(link)?;
                continue;
            }
            if float.scientific_host().is_none() {
                continue;
            }
            let provider = match float.projection_from_path() {
                Some(path) if !path.is_root() => {
                    let canvas = Self::prefix(panel);
                    let prefix =
                        Self::supplier_prefix(&canvas, plot.has_facets().then_some(panel), path);
                    let Some(provider) = resolve(&prefix.prefixed(path))? else {
                        continue;
                    };
                    provider
                }
                Some(_) => plot,
                None if float.content_borrows_unique_base_projection()? => plot,
                None => continue,
            };
            float.validate_live_axes(provider)?;
        }
        Ok(())
    }
}

impl Placement {
    pub(crate) fn empty_scientific_panel(&self) -> bool {
        self.scientific_host()
            .is_some_and(|host| host.added_layers_spec().is_empty())
    }

    /// Edit a staged Canvas or Plot placement. The placement retains its
    /// target and axes; the new declaration determines the training policy.
    pub(crate) fn edit_scientific<T>(
        &mut self,
        edit: impl FnOnce(&mut PlotDescription) -> Result<T>,
    ) -> Result<T> {
        let Source::Panel(panel) = &mut self.source.0 else {
            return Err(Error::Data(
                "placement has no scientific declaration".into(),
            ));
        };
        let panel = std::sync::Arc::make_mut(panel);
        let component = panel.host.component_birth().is_some();
        let result = edit(&mut panel.host)?;
        if component {
            if panel.host.added_layers_spec().is_empty() {
                // The Plot transaction drops this placement by its original
                // birth when it compacts the complete component list.
                return Ok(result);
            }
            // Whole-root replacement installs a fresh direct declaration.
            // In-place edits already retained the component address.
            if panel.host.component_birth().is_none() {
                panel.host.set_placement_mount(true)?;
            }
        }
        if panel.host.added_layers_spec().is_empty() {
            // Removing the declaration releases its scientific dependencies.
            // The empty mount retains its settings for replace_free_panel.
            let root = panel.host.panel_root.take();
            panel.host = PlotDescription::training_host();
            panel.host.panel_root = root;
            panel.domain = StandaloneDomain::Local;
            return Ok(result);
        }
        panel.refresh_domain()?;
        self.validate()?;
        self.validate_external_content()?;
        Ok(result)
    }

    pub(crate) fn validate_live_axes(&self, provider: &PlotDescription) -> Result<()> {
        let Source::Panel(panel) = &self.source.0 else {
            return Ok(());
        };
        let projection = self
            .source
            .content_projection(self.projection_from.as_ref(), &self.content_axes)?;
        crate::orchestrator::elements_draw::validate_live_placement_axes(
            &panel.host,
            provider,
            projection.domain,
            projection.axes,
        )
    }

    fn validate_external_content(&self) -> Result<()> {
        let Some(projection) = self.projection_from.as_ref().filter(|p| p.is_external()) else {
            return Ok(());
        };
        let captured = projection.captured_panel()?;
        let selected =
            captured.select_axes(self.content_axes.x.as_ref(), self.content_axes.y.as_ref())?;
        let host = self.scientific_host().expect("edited scientific placement");
        let entry = &host.added_layers_spec()[0];
        if let Some(layer) = entry.as_authored() {
            crate::orchestrator::elements_draw::validate_authored_projected_content(
                layer, captured, &selected,
            )?;
        } else if let Some(sci) = entry.as_scientific() {
            crate::orchestrator::elements_draw::validate_projected_axis_domains(
                &sci.source,
                &selected,
            )?;
        }
        Ok(())
    }

    pub(crate) fn scientific_host(&self) -> Option<&PlotDescription> {
        match &self.source.0 {
            Source::Panel(panel) => Some(&panel.host),
            _ => None,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the owner supplies the declaration, supplier scope and reserved paint position"
    )]
    pub(crate) fn place_scientific(
        &self,
        owner: OccurrenceIdentity,
        active_panel: &crate::layout::PanelPath,
        operation: &crate::font::canonical::OperationContext,
        theme: &crate::Theme,
        resolve: impl Fn(&crate::layout::RectRef) -> Result<crate::layout::Rect>,
        base: &dyn crate::elements::drawn::PlacementBase,
        origin: (f64, f64),
        backend: &mut dyn crate::render::backend::Backend,
        token: usize,
    ) -> Result<Option<crate::layout::Rect>> {
        use crate::orchestrator::elements_draw::{PanelCapture, StandaloneInput, StandaloneOutput};
        let host = self
            .scientific_host()
            .ok_or_else(|| Error::Render("missing installed scientific placement".into()))?;
        if host.added_layers_spec().is_empty() {
            return Ok(None);
        }
        let projection = self
            .source
            .content_projection(self.projection_from.as_ref(), &self.content_axes)?;
        let target = self.native_target(resolve, base, origin)?;
        let constraint = target.request();
        let capture = PanelCapture {
            host,
            owner,
            active_panel,
            parent: operation,
            target,
            backend,
            token,
        };
        match CompositionSource::prepare_content(
            StandaloneInput::Mounted(capture),
            projection,
            Some(base),
            constraint,
            Some(theme),
            None,
        )? {
            StandaloneOutput::Mounted(frame) => Ok(Some(frame)),
            StandaloneOutput::Empty => Ok(None),
            StandaloneOutput::Frozen(_) => Err(crate::Error::Render(
                "mounted scientific placement returned detached paint".into(),
            )),
        }
    }
}
