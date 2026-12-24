//! Pure checks over already discovered scale occurrences and relationships.

use super::*;
use crate::scales::ColorDomain;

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

fn primary(channel: ScaleChannel) -> ScopedScaleKey {
    (
        crate::layout::PanelPath::root(),
        LayerSlot::Primary,
        channel,
        None,
    )
}

#[test]
fn domain_only_bridge_converts_offset_units_without_joining_the_full_mapping() -> Result<()> {
    let key = primary(ScaleChannel::PointColor);
    let scale = ContinuousColorScale::sequential(None, None)?;
    let freezing = member(0, key.clone(), (0., 5.), &scale, "°C")?;
    let middle = member(1, key.clone(), (5., 10.), &scale, "°C")?;
    let warm = member(2, key.clone(), (41., 68.), &scale, "°F")?;
    let solved = reconcile_resolved_groups(vec![
        (ScaleShare::Full, vec![freezing, middle.clone()]),
        (ScaleShare::Domain, vec![middle, warm]),
    ])?;
    assert_eq!(solved.numeric_domain(0, &key), Some((0., 20.)));
    assert_eq!(solved.numeric_domain(2, &key), Some((32., 68.)));
    assert!(!solved
        .full_groups
        .get(&2)
        .is_some_and(|keys| keys.contains_key(&key)));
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
    let trained = reconcile_resolved_groups(vec![
        (ScaleShare::Full, vec![a, b.clone()]),
        (ScaleShare::Domain, vec![b, c]),
    ])?;
    // Six observations train [5,95]; counting the common member twice gives [7,93].
    let (lo, hi) = trained.numeric_domain(0, &key).unwrap();
    assert!(
        (lo - 5.).abs() < 1e-10 && (hi - 95.).abs() < 1e-10,
        "{lo} {hi}"
    );
    Ok(())
}
