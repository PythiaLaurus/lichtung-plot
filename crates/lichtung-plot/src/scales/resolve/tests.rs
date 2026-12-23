//! Pure checks over already discovered scale occurrences and relationships.

use super::*;
use crate::{
    scales::{ColorDomain, ColorStop},
    style::OpaqueColor,
    theme::ContinuousColors,
};

type Member = (ScaleRef, (usize, ResolvedPlotScale));

fn member(
    occurrence: usize,
    key: ScopedScaleKey,
    observations: (f64, f64),
    selection: &ContinuousColorScale,
    unit: &str,
) -> Result<Member> {
    let (panel, slot, channel, component) = key.clone();
    let exact = selection.get_domain();
    Ok((
        ScaleRef::at(panel, slot, channel),
        (
            occurrence,
            ResolvedPlotScale {
                key: (slot, channel, component),
                scoped_key: key,
                descriptor: ScaleDescriptor::ContinuousColor {
                    observations: std::sync::Arc::new(crate::NumericValues::new(
                        "value",
                        [observations.0, observations.1],
                    )),
                    domain: Some(exact.map_or(observations, ColorDomain::as_pair)),
                    explicit: exact.is_some(),
                    scale: selection.clone(),
                    unit: Some(Unit::parse(unit)?),
                },
                ordered_point_use: None,
            },
        ),
    ))
}

fn key(panel: crate::layout::PanelPath, slot: LayerSlot, channel: ScaleChannel) -> ScopedScaleKey {
    (panel, slot, channel, None)
}

fn primary(channel: ScaleChannel) -> ScopedScaleKey {
    key(
        crate::layout::PanelPath::root(),
        LayerSlot::Primary,
        channel,
    )
}

fn added(panel: crate::layout::PanelPath) -> ScopedScaleKey {
    key(panel, LayerSlot::Added(0), ScaleChannel::PointColor)
}

struct ColorGraph {
    area: ContinuousColorScale,
    point: ContinuousColorScale,
    red: ContinuousColorScale,
}

impl ColorGraph {
    fn resolve(
        &self,
        mode: ScaleShare,
        receiver: &ContinuousColorScale,
        unit: &str,
        bounds: (f64, f64),
    ) -> Result<ReconciledScales> {
        let path = crate::layout::PanelPath::root();
        let a = member(
            0,
            primary(ScaleChannel::FillColor),
            (0., 5.),
            &self.area,
            "°C",
        )?;
        let b = member(
            1,
            primary(ScaleChannel::PointColor),
            (5., 10.),
            &self.point,
            "degC",
        )?;
        let c = member(1, added(path.clone()), bounds, receiver, unit)?;
        // These two have the same observations and reuse an occurrence, but
        // differ from A by channel and from C by actual panel, respectively.
        let other_a = member(
            0,
            primary(ScaleChannel::PointColor),
            (0., 5.),
            &self.red,
            "°C",
        )?;
        let other_b = member(1, added(path.facet("other")), (0., 5.), &self.red, "°C")?;
        reconcile_mounted_groups(
            vec![
                (mode, vec![b.clone(), c]),
                (ScaleShare::Full, vec![other_a, other_b]),
            ],
            vec![(ScaleShare::Full, vec![a, b])],
        )
    }
}

fn check_full_declarations(
    inherited: &ContinuousColorScale,
    explicit: &ContinuousColorScale,
    different: &ContinuousColorScale,
) -> Result<()> {
    let key = primary(ScaleChannel::PointColor);
    let read = |occurrence, selection: &ContinuousColorScale, unit| {
        member(occurrence, key.clone(), (1., 20.), selection, unit)
    };
    let inheriting = read(0, inherited, "°C")?;
    let authored = read(1, explicit, "°C")?;
    let other = read(2, different, "°C")?;
    let pair = |left, right| (ScaleShare::Full, vec![left, right]);

    let declared = reconcile_resolved_groups(vec![pair(inheriting.clone(), authored.clone())])?;
    assert_eq!(declared.numeric_domain(1, &key), Some((1., 20.)));
    assert!(declared.continuous_scales.is_empty());

    // Two authored constraints still have to agree when an inheriting
    // participant connects the declarations.
    let error = reconcile_resolved_groups(vec![
        pair(inheriting.clone(), authored.clone()),
        pair(inheriting.clone(), other),
    ])
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("requires identical continuous color scale"));

    for conflicting in [
        explicit.clone().normalization(Normalization::log(10.)?)?,
        explicit.clone().alpha_range(Some((0.5, 1.)))?,
        explicit.clone().tick_count(4)?,
        ContinuousColorScale::diverging(5., None, None)?,
    ] {
        let error =
            reconcile_resolved_groups(vec![pair(inheriting.clone(), read(1, &conflicting, "°C")?)])
                .unwrap_err();
        assert!(error
            .to_string()
            .contains("requires identical continuous color scale"));
    }
    let error =
        reconcile_resolved_groups(vec![pair(inheriting, read(1, explicit, "°F")?)]).unwrap_err();
    assert!(error.to_string().contains("conflicting units"));

    let a = inherited
        .clone()
        .domain(Some(ColorDomain::exact(1., 18.)?))?;
    let b = explicit
        .clone()
        .domain(Some(ColorDomain::exact(3., 18.)?))?;
    let error =
        reconcile_resolved_groups(vec![pair(read(0, &a, "°C")?, read(1, &b, "°C")?)]).unwrap_err();
    assert!(error.to_string().contains("conflicting explicit domains"));
    let error = reconcile_resolved_groups(vec![pair(authored.clone(), authored)]).unwrap_err();
    assert!(error.to_string().contains("repeats resolved member"));
    Ok(())
}

#[test]
fn continuous_graph_propagates_domains_and_mappings_by_scoped_identity() -> Result<()> {
    let theme = crate::Theme::publication();
    let default = ContinuousColorScale::sequential(None, None)?;
    let graph = ColorGraph {
        area: default.resolved_area_in(theme.color_scales())?,
        point: default.resolved_in(theme.color_scales())?,
        red: ContinuousColorScale::sequential(
            Some(crate::scales::SequentialGradient::new([
                ColorStop::new(0., OpaqueColor::rgb(100, 0, 0))?,
                ColorStop::new(1., OpaqueColor::rgb(230, 0, 0))?,
            ])?),
            None,
        )?,
    };
    let a = primary(ScaleChannel::FillColor);
    let b = primary(ScaleChannel::PointColor);
    let c = added(crate::layout::PanelPath::root());
    let unrelated = added(crate::layout::PanelPath::root().facet("other"));

    let full = graph.resolve(ScaleShare::Full, &graph.point, "°C", (5., 20.))?;
    for (occurrence, key) in [(0, &a), (1, &b), (1, &c)] {
        assert_eq!(full.numeric_domain(occurrence, key), Some((0., 20.)));
        assert_eq!(
            full.continuous_scales[&occurrence][key].as_ref(),
            &graph.point
        );
    }
    for (occurrence, key) in [(0, &b), (1, &unrelated)] {
        assert_eq!(full.numeric_domain(occurrence, key), Some((0., 5.)));
        assert_eq!(
            full.continuous_scales[&occurrence][key].as_ref(),
            &graph.red
        );
        assert_ne!(full.full_groups[&occurrence][key], full.full_groups[&1][&c]);
    }

    let explicit =
        ContinuousColorScale::sequential(graph.point.get_sequential_gradient().cloned(), None)?;
    check_full_declarations(&default, &explicit, &graph.red)?;
    let locked = graph.resolve(ScaleShare::Full, &explicit, "°C", (5., 20.))?;
    for (occurrence, key) in [(0, &a), (1, &b), (1, &c)] {
        let selected = locked.continuous_scales[&occurrence][key].as_ref();
        assert_eq!(selected, &explicit);
        assert_eq!(selected.resolved_default_role(), None);
    }

    let domain = graph.resolve(ScaleShare::Domain, &graph.red, "°F", (41., 68.))?;
    assert_eq!(domain.numeric_domain(0, &a), Some((0., 20.)));
    assert_eq!(domain.numeric_domain(1, &b), Some((0., 20.)));
    let local = domain.numeric_domain(1, &c).unwrap();
    assert_eq!(local, (32., 68.));
    assert!(!domain.continuous_scales[&1].contains_key(&c));
    let red = ContinuousColors::selected(local, &graph.red)?.color_rgba(Some(41.))?;
    assert_eq!(red, crate::Color::rgb(131, 0, 0));

    let incompatible = graph
        .resolve(ScaleShare::Full, &graph.red, "°C", (5., 20.))
        .unwrap_err();
    assert!(incompatible
        .to_string()
        .contains("incompatible continuous color mappings"));
    let incompatible = graph
        .resolve(ScaleShare::Full, &graph.point, "°F", (41., 68.))
        .unwrap_err();
    assert!(incompatible.to_string().contains("conflicting units"));

    for lo in [0., 3.] {
        let exact = graph
            .point
            .clone()
            .domain(Some(ColorDomain::exact(lo, 18.)?))?;
        let result = graph.resolve(ScaleShare::Full, &exact, "°C", (5., 20.));
        if lo == 0. {
            let solved = result?;
            assert_eq!(solved.numeric_domain(0, &a), Some((0., 18.)));
            assert_eq!(solved.numeric_domain(1, &b), Some((0., 18.)));
            assert_eq!(solved.numeric_domain(1, &c), Some((0., 18.)));
        } else {
            assert!(result.unwrap_err().to_string().contains(
                "shared continuous guide exact domain excludes an automatic contributor"
            ));
        }
    }
    Ok(())
}

#[test]
fn overlapping_range_groups_train_each_observation_once() -> Result<()> {
    use crate::scales::ColorRange;
    let key = primary(ScaleChannel::FillColor);
    let default = ContinuousColorScale::sequential(None, None)?;
    let robust = default.clone().color_range(ColorRange::robust())?;
    let a = member(0, key.clone(), (0., 100.), &robust, "g")?;
    let b = member(1, key.clone(), (50., 50.), &default, "g")?;
    let c = member(2, key.clone(), (0.05, 0.05), &default, "kg")?;
    let linked = |third| {
        reconcile_resolved_groups(vec![
            (ScaleShare::Full, vec![a.clone(), b.clone()]),
            (ScaleShare::Domain, vec![b.clone(), third]),
        ])
    };
    let trained = linked(c)?;
    for (panel, unit) in [(0, 1.), (1, 1.), (2, 1000.)] {
        let (lo, hi) = trained.numeric_domain(panel, &key).unwrap();
        assert!(
            (lo * unit - 5.).abs() < 1e-10 && (hi * unit - 95.).abs() < 1e-10,
            "{lo} {hi}"
        );
    }
    let conflicting = default.color_range(ColorRange::quantiles(0.1, 0.9)?)?;
    assert!(linked(member(2, key, (50., 50.), &conflicting, "g")?).is_err());
    Ok(())
}
