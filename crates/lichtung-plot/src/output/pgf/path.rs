use std::io::Write;

use kurbo::{Affine, PathEl, Point};

use crate::{
    output::{PublicationPath, PublicationStroke},
    style::{FillRule, LineCap},
    Color, Error, Result,
};

pub(super) const BP: f64 = 72. / 96.;

// TeX dimensions are signed fixed-point quantities. Leave room below
// \maxdimen for the margin PGF adds around a transparency group.
pub(super) fn dimension(value: f64) -> Result<f64> {
    if value.abs() > 16_000. || !value.is_finite() {
        return Err(Error::Render(
            format!("PGF dimension {value}bp outside TeX range").into(),
        ));
    }
    Ok(value)
}

pub(super) fn point(p: Point) -> Result<String> {
    let (x, y) = (dimension(p.x)?, dimension(p.y)?);
    Ok(format!(r"\pgfqpoint{{{x}bp}}{{{y}bp}}"))
}

pub(super) fn rectangle(src: &mut Vec<u8>, x: f64, y: f64, w: f64, h: f64) -> Result<()> {
    writeln!(
        src,
        r"\pgfpathrectangle{{{}}}{{{}}}%",
        point(Point::new(x, y))?,
        point(Point::new(w, h))?
    )?;
    Ok(())
}

pub(super) fn matrix(src: &mut Vec<u8>, linear: [f64; 4], origin: Point) -> Result<()> {
    let [a, b, c, d] = linear;
    for v in linear {
        dimension(v)?;
    }
    writeln!(
        src,
        r"\pgftransformcm{{{a}}}{{{b}}}{{{c}}}{{{d}}}{{{}}}%",
        point(origin)?
    )?;
    Ok(())
}

pub(super) fn contours(src: &mut Vec<u8>, path: &PublicationPath, map: Affine) -> Result<()> {
    curves(src, &path.curves(), map)
}

pub(super) fn curves(src: &mut Vec<u8>, path: &kurbo::BezPath, map: Affine) -> Result<()> {
    for el in path.iter() {
        crate::operation::check()?;
        match el {
            PathEl::MoveTo(p) => writeln!(src, r"\pgfpathmoveto{{{}}}%", point(map * p)?)?,
            PathEl::LineTo(p) => writeln!(src, r"\pgfpathlineto{{{}}}%", point(map * p)?)?,
            PathEl::QuadTo(c, p) => writeln!(
                src,
                r"\pgfpathquadraticcurveto{{{}}}{{{}}}%",
                point(map * c)?,
                point(map * p)?
            )?,
            PathEl::CurveTo(a, b, p) => writeln!(
                src,
                r"\pgfpathcurveto{{{}}}{{{}}}{{{}}}%",
                point(map * a)?,
                point(map * b)?,
                point(map * p)?
            )?,
            PathEl::ClosePath => writeln!(src, r"\pgfpathclose%")?,
        }
    }
    Ok(())
}

pub(super) fn rule(src: &mut Vec<u8>, rule: FillRule) -> Result<()> {
    match rule {
        FillRule::EvenOdd => writeln!(src, r"\pgfseteorule%")?,
        FillRule::NonZero => writeln!(src, r"\pgfsetnonzerorule%")?,
    }
    Ok(())
}

pub(super) fn color(src: &mut Vec<u8>, ink: Color, stroke: bool) -> Result<()> {
    let kind = if stroke { "stroke" } else { "fill" };
    writeln!(
        src,
        r"\definecolor{{lichtungink}}{{RGB}}{{{},{},{}}}%",
        ink.red(),
        ink.green(),
        ink.blue()
    )?;
    writeln!(src, r"\pgfset{kind}color{{lichtungink}}%")?;
    if ink.get_alpha() < 1. {
        writeln!(src, r"\pgfset{kind}opacity{{{}}}%", ink.get_alpha())?;
    }
    Ok(())
}

pub(super) fn stroke(
    src: &mut Vec<u8>,
    path: &PublicationPath,
    style: &PublicationStroke,
    map: Affine,
) -> Result<()> {
    // Synchronize with the driver so nonuniform placements transform the
    // whole pen, including caps and the phase and lengths of the dashes.
    let [a, b, c, d, tx, ty] = map.as_coeffs();
    matrix(src, [a / BP, b / BP, -c / BP, -d / BP], Point::new(tx, ty))?;
    writeln!(src, r"\pgflowlevelsynccm%")?;
    writeln!(
        src,
        r"\pgfsetlinewidth{{{}bp}}%",
        dimension(style.width * BP)?
    )?;
    writeln!(
        src,
        r"\pgfsetmiterlimit{{{}}}%",
        dimension(style.miter_limit)?
    )?;
    let cap = match style.cap {
        LineCap::Square => "rect",
        _ => style.cap.as_str(),
    };
    writeln!(src, r"\pgfset{cap}cap\pgfset{}join%", style.join.as_str())?;
    write!(src, r"\pgfsetdash{{")?;
    for dash in &style.dashes {
        write!(src, r"{{{}bp}}", dimension(dash * BP)?)?;
    }
    writeln!(src, r"}}{{{}bp}}%", dimension(style.dash_offset * BP)?)?;
    contours(src, path, Affine::scale_non_uniform(BP, -BP))?;
    writeln!(src, r"\pgfusepath{{stroke}}%")?;
    Ok(())
}
