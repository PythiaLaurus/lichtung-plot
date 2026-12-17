//! An installed placement owns one declaration. Its training host is never a
//! supplier in the enclosing layout's projection inventory.
use super::{CompositionSource, Placement, Source, StandaloneDomain};
use crate::builder::PlotDescription;
use crate::elements::{ElementQuery, ElementSnapshot, OccurrenceIdentity};
use crate::Result;

#[derive(Clone)]
pub(crate) struct ScientificPanel {
    pub(crate) host: PlotDescription,
    pub(super) domain: StandaloneDomain,
    pub(super) supports_axes: bool,
}

impl ScientificPanel {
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
            &roots[0],
        )
    }
}

impl CompositionSource {
    pub(super) fn install_scientific(&mut self) -> Result<()> {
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
        let host = match crate::canvas::panel_host((**snapshot).clone(), None) {
            Ok(host) => host,
            Err(crate::Error::Data(_)) => return Ok(()),
            Err(error) => return Err(error),
        };
        self.0 = Source::Panel(std::sync::Arc::new(ScientificPanel {
            host,
            domain,
            supports_axes: self.supports_content_axes(),
        }));
        Ok(())
    }
}

impl Placement {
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
            .expect("installed scientific placement");
        let projection = self
            .source
            .content_projection(self.projection_from.as_ref(), &self.content_axes)?;
        let target = self.native_target(resolve, base, origin)?;
        let constraint = target.request();
        let capture = PanelCapture {
            host,
            owner,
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
        )? {
            StandaloneOutput::Mounted(frame) => Ok(Some(frame)),
            StandaloneOutput::Empty => Ok(None),
            StandaloneOutput::Frozen(_) => unreachable!("installed scientific placement"),
        }
    }
}
