//! Acquisition is independent of scientific preparation and layout feedback.

use crate::{
    builder::PlotDescription,
    data::{source::RowSourceContext, DataRole, PanelData, PanelDraw, PanelInputs, PlotData},
    elements::ViewTarget,
    input::PlotInput,
    layout::{ComponentAddress, MarginalRegion, PanelPath},
    orchestrator::registration::{RowSelection, Scope},
    Error, Result,
};

/// The side indexes both the paired measurement and the physical axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MarginalStrip {
    Top,
    Right,
}

impl MarginalStrip {
    pub(crate) const ALL: [Self; 2] = [Self::Top, Self::Right];

    pub(crate) const fn side(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Right => 1,
        }
    }

    pub(crate) const fn measurements(self) -> &'static [usize] {
        match self {
            Self::Top => &[0],
            Self::Right => &[1],
        }
    }

    pub(crate) const fn region(self) -> MarginalRegion {
        match self {
            Self::Top => MarginalRegion::Top,
            Self::Right => MarginalRegion::Right,
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Top => "marginal.top",
            Self::Right => "marginal.right",
        }
    }

    pub(crate) fn from_region(region: MarginalRegion) -> Option<Self> {
        match region {
            MarginalRegion::Top => Some(Self::Top),
            MarginalRegion::Right => Some(Self::Right),
            MarginalRegion::Joint => None,
        }
    }

    pub(crate) fn from_path(path: &PanelPath) -> Option<Self> {
        match path.steps() {
            [crate::layout::PanelStep::Marginal(region)] => Self::from_region(*region),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct StripBinding {
    pub(crate) strip: MarginalStrip,
    pub(crate) draw: PanelDraw,
}

pub(crate) type StripPanel = crate::builder::mount::MountedPanel<StripBinding>;

impl StripPanel {
    pub(crate) fn take_recursive_contents(
        self,
        pending: &mut Vec<crate::composition::release::Pending>,
    ) {
        self.release(pending).draw.take_recursive_contents(pending);
    }

    pub(crate) fn bind(
        chart: &PlotDescription,
        strip: MarginalStrip,
        draw: PanelDraw,
    ) -> Result<Box<Self>> {
        let path = PanelPath::root().marginal(strip.region());
        let project = || {
            Self::project(chart, strip, &draw, &path).map_err(|error| {
                let mut error = error.with_prefix(strip.name());
                if let Error::Data(d) = &mut error {
                    *d = d.clone().with_context(d.context().clone().with_panel(path));
                }
                error
            })
        };
        let mut child = draw.generate(project)?.into_description();
        if !child.is_single_scientific_area() {
            return Err(Error::Data(
                format!("{} requires a child with one scientific area", strip.name()).into(),
            ));
        }
        child
            .validate_value_alignment()
            .map_err(|e| e.with_prefix(strip.name()))?;
        if strip == MarginalStrip::Right {
            child
                .transpose_primary_axes()
                .map_err(|e| e.with_prefix(strip.name()))?;
        }
        Self::acquire(
            child,
            StripBinding { strip, draw },
            chart.payload.strips[strip.side()].as_deref(),
        )
        .map(Box::new)
        .map_err(|e| e.with_prefix(strip.name()))
    }

    fn project(
        chart: &PlotDescription,
        strip: MarginalStrip,
        draw: &PanelDraw,
        path: &PanelPath,
    ) -> Result<PanelData> {
        let PlotInput::Marginal { x, y } = chart.payload.input.as_ref() else {
            return Err(Error::Data("expected a Marginal parent".into()));
        };
        let operation = crate::font::canonical::OperationContext::new();
        let scope = Scope::new(
            chart,
            &operation,
            0,
            ComponentAddress::root(),
            RowSelection::Full,
            None,
            None,
        )?;
        let source = RowSourceContext::new(chart, &scope, &operation);
        let data = PlotData::checked(chart, &scope, &source, &operation)?;
        let slots = super::paired_rows(chart, data)?.slots;
        if slots.is_empty() {
            return Err(Error::Data("no paired observations".into()));
        }
        let (other_role, other) = match strip {
            MarginalStrip::Top => (DataRole::Y, y),
            MarginalStrip::Right => (DataRole::X, x),
        };
        let base = chart.strip_inputs(strip)?;
        // The other coordinate participates in the proof of shared membership, but is not a
        // declared field of the univariate projection.
        let fields = draw.bind_inputs(&base)?;
        let aligned = base.numeric(other_role, other.clone())?;
        fields.project_on(&aligned, path.clone(), &slots)
    }
}

impl PlotDescription {
    pub(crate) fn strip_inputs(&self, strip: MarginalStrip) -> Result<PanelInputs> {
        let PlotInput::Marginal { x, y } = self.payload.input.as_ref() else {
            return Err(Error::Data("expected a Marginal parent".into()));
        };
        let value = match strip {
            MarginalStrip::Top => x,
            MarginalStrip::Right => y,
        };
        let mut base = PanelInputs::new().numeric(DataRole::Value, value.clone())?;
        for (role, column) in [
            (DataRole::Hue, self.payload.hue.as_ref()),
            (DataRole::Group, self.payload.group.as_ref()),
        ] {
            if let Some(v) = column {
                base = base.category(role, v.clone())?;
            }
        }
        if let Some(ids) = &self.payload.source_rows {
            base = base.source_rows(ids.clone())?;
        }
        Ok(base)
    }

    pub(crate) fn mounted_strip(&self, path: &PanelPath) -> Option<&StripPanel> {
        self.payload.strips[MarginalStrip::from_path(path)?.side()].as_deref()
    }

    pub(crate) fn targeted_strip_mut(
        &mut self,
        target: Option<&ViewTarget>,
    ) -> Option<&mut StripPanel> {
        let ViewTarget::Members(paths) = target? else {
            return None;
        };
        let first = paths.first()?;
        let strip = MarginalStrip::from_path(first)?;
        if !paths.iter().all(|p| p == first) || self.payload.strips[strip.side()].is_none() {
            return None;
        }
        self.payload_mut().strips[strip.side()].as_deref_mut()
    }
}
