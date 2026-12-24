//! Supplied raincloud widths describe normalized geometry. Reverse the nodes
//! within each group when required, keeping observations in source order.
use crate::{
    builder::PlotDescription, data::source::collect_source, geometry::RaincloudData,
    plots::RaincloudGeometry, units::Unit, Error, Result,
};

pub(super) fn supplied_geometry(
    chart: &PlotDescription,
) -> Result<(Box<RaincloudGeometry>, Option<Vec<usize>>)> {
    let mut geometry = Box::new(
        chart
            .raincloud_geometry_input()
            .ok_or_else(|| Error::Render("raincloud requires supplied geometry".into()))?
            .clone(),
    );
    let Some(position) = chart.distribution_position(1)? else {
        if [
            geometry.q1(),
            geometry.median(),
            geometry.q3(),
            geometry.point_y(),
        ]
        .iter()
        .any(|v| v.get_unit().is_some())
        {
            return Err(Error::Data(
                "raincloud support requires a measurement unit".into(),
            ));
        }
        if geometry.normalized_width().get_unit().is_some()
            || geometry.normalized_strip().get_unit().is_some()
        {
            normalize_fractions(std::sync::Arc::make_mut(&mut geometry.data))?;
        }
        return Ok((geometry, None));
    };
    let data = std::sync::Arc::make_mut(&mut geometry.data);
    normalize_fractions(data)?;
    // Compare supplied support and quartiles in one author reference first.
    for column in [
        &mut data.q1,
        &mut data.median,
        &mut data.q3,
        &mut data.density_y,
        &mut data.point_y,
    ] {
        *column = column.convert_measurements(
            column.get_unit().unwrap_or(position.source()),
            position.source(),
        )?;
    }
    let mut permutation = None;
    if position.is_decreasing() {
        let membership = geometry.membership(
            chart.payload.native_scale,
            chart.source_unit(chart.payload.axis_order.pair([0, 1])[0]),
        )?;
        let data = std::sync::Arc::make_mut(&mut geometry.data);
        let mut order = collect_source((0..data.density_y.len()).map(Ok))?;
        for rows in membership.groups {
            for (&dest, &source) in rows.density.iter().zip(rows.density.iter().rev()) {
                crate::operation::check()?;
                order[dest] = source;
            }
        }
        data.density_y = data.density_y.select(&order)?;
        data.normalized_width = data.normalized_width.select(&order)?;
        data.density_category = data.density_category.select(&order)?;
        data.density_hue = data
            .density_hue
            .as_ref()
            .map(|h| h.select(&order))
            .transpose()?;
        std::mem::swap(&mut data.q1, &mut data.q3);
        permutation = Some(order);
    }
    let data = std::sync::Arc::make_mut(&mut geometry.data);
    let side = chart.payload.axis_order.pair([0, 1])[1];
    for column in [
        &mut data.q1,
        &mut data.median,
        &mut data.q3,
        &mut data.density_y,
        &mut data.point_y,
    ] {
        *column = column.convert_in(
            position.source(),
            position.target(),
            chart.axis_equivalency(side),
        )?;
    }
    Ok((geometry, permutation))
}

fn normalize_fractions(data: &mut RaincloudData) -> Result<()> {
    let fraction = Unit::parse("1")?;
    for column in [&mut data.normalized_width, &mut data.normalized_strip] {
        *column = column.convert_measurements(column.get_unit().unwrap_or(&fraction), &fraction)?;
    }
    Ok(())
}
