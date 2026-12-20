//! Acquisition is independent of scientific preparation and layout feedback.

use crate::{
    builder::PlotDescription,
    coordinates::Orientation,
    data::{source::RowSourceContext, DataRole, PanelData, PanelDraw, PanelInputs, PlotData},
    input::PlotInput,
    layout::{ComponentAddress, MarginalRegion, PanelPath},
    orchestrator::registration::{RowSelection, Scope},
    Error, Result,
};

/// The first two slots index the native density tracks and their measurement axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum MarginalStrip {
    Top,
    Right,
    Joint,
}

impl MarginalStrip {
    pub(crate) const ALL: [Self; 3] = [Self::Top, Self::Right, Self::Joint];
    pub(crate) const DENSITIES: [Self; 2] = [Self::Top, Self::Right];

    pub(crate) const fn slot(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Right => 1,
            Self::Joint => 2,
        }
    }

    pub(crate) const fn measurements(self) -> &'static [usize] {
        match self {
            Self::Top => &[0],
            Self::Right => &[1],
            Self::Joint => &[0, 1],
        }
    }

    pub(crate) const fn region(self) -> MarginalRegion {
        match self {
            Self::Top => MarginalRegion::Top,
            Self::Right => MarginalRegion::Right,
            Self::Joint => MarginalRegion::Joint,
        }
    }

    pub(crate) const fn field(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Right => "right",
            Self::Joint => "joint",
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Top => "marginal.top",
            Self::Right => "marginal.right",
            Self::Joint => "marginal.joint",
        }
    }

    pub(crate) const fn from_region(region: MarginalRegion) -> Self {
        match region {
            MarginalRegion::Top => Self::Top,
            MarginalRegion::Right => Self::Right,
            MarginalRegion::Joint => Self::Joint,
        }
    }

    pub(crate) fn from_path(path: &PanelPath) -> Option<Self> {
        match path.steps() {
            [crate::layout::PanelStep::Marginal(region)] => Some(Self::from_region(*region)),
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
        let child = draw.generate(project)?.into_description();
        if !child.is_single_scientific_area() {
            return Err(Error::Data(
                format!("{} requires a child with one scientific area", strip.name()).into(),
            ));
        }
        let measurement = match strip {
            MarginalStrip::Top => Some(Orientation::Horizontal),
            MarginalStrip::Right => Some(Orientation::Vertical),
            MarginalStrip::Joint => None,
        };
        let previous = chart.payload.strips[strip.slot()].as_deref();
        let same_recipe = draw.kind() == crate::data::PanelDrawKind::Recipe
            && previous.is_some_and(|p| p.binding.draw.same_declaration(&draw));
        let mut panel = Self::acquire(
            child,
            StripBinding { strip, draw },
            measurement,
            previous,
            same_recipe,
        )
        .map_err(|e| e.with_prefix(strip.name()))?;
        chart.install_region_insets(
            &PanelPath::root().marginal(strip.region()),
            &mut panel.child,
        )?;
        Ok(Box::new(panel))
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
        let base = chart.strip_inputs(strip)?;
        // The other coordinate participates in the proof of shared membership, but is not a
        // declared field of the univariate projection.
        let fields = draw.bind_inputs(&base)?;
        let aligned = match strip {
            MarginalStrip::Top => base.numeric(DataRole::Y, y.clone())?,
            MarginalStrip::Right => base.numeric(DataRole::X, x.clone())?,
            MarginalStrip::Joint => base,
        };
        fields.project_on(&aligned, path.clone(), &slots)
    }
}

impl PlotDescription {
    pub(crate) fn strip_inputs(&self, strip: MarginalStrip) -> Result<PanelInputs> {
        let PlotInput::Marginal { x, y } = self.payload.input.as_ref() else {
            return Err(Error::Data("expected a Marginal parent".into()));
        };
        let [x, y] = [0, 1].map(|side| {
            let v = [x, y][side];
            self.source_unit(side)
                .map_or_else(|| v.clone(), |unit| v.with_default_unit(unit))
        });
        let mut base = match strip {
            MarginalStrip::Top => PanelInputs::new().numeric(DataRole::Value, x)?,
            MarginalStrip::Right => PanelInputs::new().numeric(DataRole::Value, y)?,
            MarginalStrip::Joint => PanelInputs::new()
                .numeric(DataRole::X, x)?
                .numeric(DataRole::Y, y)?,
        };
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
        self.payload.strips[MarginalStrip::from_path(path)?.slot()].as_deref()
    }
}
