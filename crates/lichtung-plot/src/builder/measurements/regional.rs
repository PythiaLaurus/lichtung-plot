//! A regional child shares only the measurement directions of its actual
//! mount. Univariate statistic axes keep the child's own configuration.
use super::{Equivalency, PlotDescription, Unit, UnitTarget};
use crate::{
    builder::AddedLayerContent,
    data::NamedNumericValues,
    elements::ViewTarget,
    layout::{MarginalRegion, PanelStep},
    plots::{marginal::MarginalStrip, matrix::regions::Input, PlotKind},
    Error, Result,
};

#[derive(Clone, Default, PartialEq)]
struct Reference {
    source: Option<Unit>,
    display: Option<Unit>,
    explicit: bool,
    relation: Option<Equivalency>,
}

impl Reference {
    fn matrix(plot: &PlotDescription, v: &NamedNumericValues) -> Self {
        Self {
            source: plot.matrix_source(v).cloned(),
            relation: plot.matrix_equivalency(&v.key),
            display: plot.matrix_display(v).cloned(),
            explicit: plot
                .payload
                .matrix_units
                .get(&v.key)
                .is_some_and(|u| u.target.is_some()),
        }
    }

    fn marginal(plot: &PlotDescription, side: usize) -> Self {
        Self {
            source: plot.source_unit(side).cloned(),
            relation: plot.axis_equivalency(side),
            display: plot.payload.axes[side].effective_unit().cloned(),
            explicit: plot.target_unit(side).is_some(),
        }
    }

    fn density(&self) -> Result<Self> {
        let reciprocal = |unit: &Unit| unit.interval_unit()?.pow(-1);
        Ok(Self {
            source: self.source.as_ref().map(reciprocal).transpose()?,
            display: self.display.as_ref().map(reciprocal).transpose()?,
            explicit: self.explicit,
            relation: None,
        })
    }
}

type Links = [Option<Reference>; 2];

fn prepare_child(child: &mut PlotDescription, axes: &Links) -> Result<()> {
    for (side, reference) in axes.iter().enumerate() {
        let Some(reference) = reference else { continue };
        let Some(target) = &reference.display else {
            if child.source_unit(side).is_some() || child.target_unit(side).is_some() {
                return Err(Error::Data(
                    "cannot link a measured child to an axis without a source unit".into(),
                ));
            }
            continue;
        };
        if let Some(request) = child.target_unit(side).and_then(UnitTarget::fixed_unit) {
            if !request.same_representation(target) {
                return Err(Error::Data(
                    format!(
                        "linked axis target {} conflicts with {}",
                        request.expression(),
                        target.expression()
                    )
                    .into(),
                ));
            }
        }
        if let Some(relation) = reference.relation {
            if child
                .axis_equivalency(side)
                .is_some_and(|own| own != relation)
            {
                return Err(Error::Data(
                    "conflicting physical relations on a linked axis".into(),
                ));
            }
            child.payload_mut().axes[side].units_mut().equivalency = Some(relation);
        }
        if let Some(source) = child.source_unit(side) {
            if !reference.explicit && !source.same_representation(target) {
                return Err(Error::Data(
                    format!(
                        "linked axis mixes {} and {}; set a common target",
                        source.expression(),
                        target.expression()
                    )
                    .into(),
                ));
            }
            source.converter_in(target, child.axis_equivalency(side))?;
        } else {
            child.payload_mut().axes[side]
                .units_mut()
                .source
                .clone_from(&reference.source);
        }
    }
    let targets = axes.each_ref().map(|link| link.as_ref()?.display.as_ref());
    if let Some(copy) = child.measured_copy_with(targets)? {
        *child = *copy;
    }
    Ok(())
}

impl PlotDescription {
    /// A mounted pair may extend a variable's training range with observations
    /// of its own. Its statistic axis (e.g. the count of a histogram) never
    /// contributes to the variable's choice of prefix.
    pub(crate) fn matrix_training_maximum(
        &self,
        variable: &NamedNumericValues,
        source: &Unit,
        policy: &UnitTarget,
    ) -> Result<f64> {
        let mut maximum = 0_f64;
        let mut visible = None::<f64>;
        for value in variable.values.iter().flatten().filter(|v| v.is_finite()) {
            crate::operation::check()?;
            maximum = maximum.max(value.abs());
        }
        let Some(regions) = &self.payload.matrix_regions else {
            return Ok(maximum);
        };
        let vars = self.matrix_variables().expect("Matrix").variables();
        for (&(y, x), cell) in &regions.cells {
            crate::operation::check()?;
            for (side, slot) in [x, y].into_iter().enumerate() {
                if vars[slot].key != variable.key || (side == 1 && cell.binding == Input::Value) {
                    continue;
                }
                let child = &cell.child;
                if policy.target_domain() == Some(crate::units::UnitTargetDomain::Visible)
                    && child.payload.axes[side].window.is_some()
                {
                    let mut axis = child.payload.axes[side].clone();
                    axis.capture_pending(child.configuration_unit(side).unwrap_or(source));
                    axis.convert_axis(source)?;
                    let (low, high) = axis.window.expect("configured window").pair();
                    visible = Some(visible.unwrap_or_default().max(low.abs()).max(high.abs()));
                    continue;
                }
                child.visit_measurements(side, None, child.source_unit(side), |unit, column| {
                    let convert = unit.unwrap_or(source).converter_to(source)?;
                    for value in column.iter().flatten().filter(|v| v.is_finite()) {
                        crate::operation::check()?;
                        maximum = maximum.max(convert.convert(value)?.abs());
                    }
                    Ok(())
                })?;
            }
        }
        Ok(visible.unwrap_or(maximum))
    }

    pub(super) fn regional_measurements(&self, copy: &mut Option<Box<Self>>) -> Result<()> {
        let matrix = self.matrix_variables();
        if self.kind() != PlotKind::Marginal && matrix.is_none() {
            return Ok(());
        }
        if let Some(grid) = matrix.filter(|_| !self.payload.matrix_units.is_empty()) {
            let plot = copy.get_or_insert_with(|| Box::new(self.clone()));
            for (i, variable) in grid.variables().iter().enumerate() {
                if grid.directions(i) != [false; 2] {
                    if let Some(units) = plot.payload_mut().matrix_units.get_mut(&variable.key) {
                        units.effective = self.resolve_matrix_display(variable)?;
                    }
                }
            }
        }
        if self.payload.matrix_regions.is_none()
            && self.payload.strips.iter().all(Option::is_none)
            && self.payload.added_layers.is_empty()
        {
            return Ok(());
        }
        if copy.is_none()
            && !matrix.is_some_and(|grid| grid.columns().any(|v| v.get_unit().is_some()))
        {
            let mut children =
                self.payload
                    .matrix_regions
                    .iter()
                    .flat_map(|r| r.cells.values().map(|cell| &cell.child))
                    .chain(
                        self.payload
                            .strips
                            .iter()
                            .flatten()
                            .map(|panel| &panel.child),
                    )
                    .chain(self.payload.added_layers.iter().filter_map(
                        |entry| match &entry.content {
                            AddedLayerContent::Scientific(layer) => Some(&layer.source),
                            AddedLayerContent::Authored(_) => None,
                        },
                    ));
            if !children.any(|p| p.has_measured_axes() || p.payload.has_recursive_contents()) {
                return Ok(());
            }
        }
        let plot = copy.get_or_insert_with(|| Box::new(self.clone()));
        let parent = plot.clone();
        let payload = plot.payload_mut();
        if let (Some(grid), Some(regions)) = (matrix, &mut payload.matrix_regions) {
            for (&(y, x), cell) in &mut regions.cells {
                crate::operation::check()?;
                let [a, b] = [x, y].map(|i| &grid.variables()[i]);
                let axes = [
                    Some(Reference::matrix(&parent, a)),
                    (cell.binding != Input::Value).then(|| Reference::matrix(&parent, b)),
                ];
                prepare_child(&mut cell.child, &axes)
                    .map_err(|e| e.with_prefix(&format!("Matrix ({:?}, {:?})", a.key, b.key)))?;
            }
        }
        for strip in payload.strips.iter_mut().flatten() {
            let owner = strip.binding.strip;
            prepare_child(&mut strip.child, &parent.strip_links(owner))
                .map_err(|e| e.with_prefix(owner.name()))?;
        }
        for entry in &mut payload.added_layers {
            if let AddedLayerContent::Scientific(layer) = &mut entry.content {
                let axes = parent.overlay_links(layer.facet_target.as_ref())?;
                prepare_child(&mut layer.source, &axes)?;
            }
        }
        Ok(())
    }

    fn strip_links(&self, strip: MarginalStrip) -> Links {
        [0, 1].map(|side| {
            strip
                .measurements()
                .contains(&side)
                .then(|| Reference::marginal(self, side))
        })
    }

    fn overlay_links(&self, target: Option<&ViewTarget>) -> Result<Links> {
        let mut axes = None;
        let mut add = |pair: Links| -> Result<()> {
            if axes.as_ref().is_some_and(|prior| *prior != pair) {
                return Err(Error::Data(
                    "regional overlay needs a single physical axis pair; select individual regions"
                        .into(),
                ));
            }
            axes = Some(pair);
            Ok(())
        };
        let matrix = |x: usize, y: usize| -> Result<Links> {
            let vars = self.matrix_variables().expect("Matrix").variables();
            let horizontal = Reference::matrix(self, &vars[x]);
            let vertical = if x == y && self.matrix_density(x) {
                horizontal.density()?
            } else {
                Reference::matrix(self, &vars[y])
            };
            Ok([Some(horizontal), Some(vertical)])
        };
        if let Some(ViewTarget::Members(paths)) = target {
            for path in paths {
                match path.steps() {
                    [PanelStep::Matrix(x, y)] => {
                        let (x, y) = self.matrix_variables().expect("Matrix").cell(x, y)?;
                        add(matrix(x, y)?)?;
                    }
                    [PanelStep::Marginal(region)] => add(self.native_strip_links(*region))?,
                    _ => {}
                }
            }
        } else if let Some(grid) = self.matrix_variables() {
            for (row, &y) in grid.rows().iter().enumerate() {
                for x in 0..grid.row_width(row) {
                    crate::operation::check()?;
                    add(matrix(x, y)?)?;
                }
            }
        } else {
            for strip in MarginalStrip::ALL {
                add(self.native_strip_links(strip.region()))?;
            }
        }
        Ok(axes.unwrap_or_default())
    }

    fn native_strip_links(&self, region: MarginalRegion) -> Links {
        self.strip_links(MarginalStrip::from_region(region))
            .map(|axis| Some(axis.unwrap_or_default()))
    }
}
