//! Acquisition is independent of scientific preparation and layout feedback.

use crate::{
    builder::PlotDescription,
    data::{
        source::RowSourceContext, DataRole, InstanceId, PanelData, PanelDraw, PanelInputs, PlotData,
    },
    input::PlotInput,
    layout::{ComponentAddress, MarginalRegion, PanelPath},
    orchestrator::registration::{RowSelection, Scope},
    Error, Result,
};

#[derive(Clone)]
pub(crate) struct TopPanel {
    pub(crate) draw: PanelDraw,
    pub(crate) child: PlotDescription,
    pub(crate) identity: InstanceId,
}

impl TopPanel {
    pub(crate) fn bind(chart: &PlotDescription, draw: PanelDraw) -> Result<Box<Self>> {
        let path = PanelPath::root().marginal(MarginalRegion::Top);
        let panel = Self::project(chart, &draw, &path).map_err(|error| {
            let mut error = error.with_prefix("marginal.top");
            if let Error::Data(d) = &mut error {
                *d = d.clone().with_context(d.context().clone().with_panel(path));
            }
            error
        })?;
        let child = draw.generate(&panel)?.into_description();
        if !child.is_single_scientific_area() {
            return Err(Error::Data(
                "marginal.top requires a child with one measurement x axis".into(),
            ));
        }
        child
            .validate_value_alignment()
            .map_err(|e| e.with_prefix("marginal.top"))?;
        Ok(Box::new(Self {
            draw,
            child,
            identity: InstanceId::new(),
        }))
    }

    fn project(chart: &PlotDescription, draw: &PanelDraw, path: &PanelPath) -> Result<PanelData> {
        chart.validate_value_alignment()?;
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
        let mut base = PanelInputs::new().numeric(DataRole::Value, x.clone())?;
        for (role, column) in [
            (DataRole::Hue, chart.payload.hue.as_ref()),
            (DataRole::Group, chart.payload.group.as_ref()),
        ] {
            if let Some(v) = column {
                base = base.category(role, v.clone())?;
            }
        }
        if let Some(ids) = &chart.payload.source_rows {
            base = base.source_rows(ids.clone())?;
        }
        // Y participates in the proof of shared membership, but is not a
        // declared field of the univariate projection.
        let fields = draw.bind_inputs(&base)?;
        let aligned = base.numeric(DataRole::Y, y.clone())?;
        fields.project_on(&aligned, path.clone(), &slots)
    }
}
