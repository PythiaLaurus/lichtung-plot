use super::boxes;
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    elements::Path2D,
    output::Format,
    style::{ColorStop, FillRule, LinePattern, Paint, PaintSpace, SpreadMode, Stroke},
    Color, Element, Plot, Result,
};

const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

fn encode(element: Element) -> Result<Vec<u8>> {
    let pdf = Plot::drawing()
        .size(200, 100)
        .add(element.transform(Transform2D::figure_px()))?
        .encode(Format::pdf())?;
    assert!(!String::from_utf8_lossy(&pdf).contains("/Image"));
    Ok(pdf.to_vec())
}

fn block(paint: Paint) -> Result<Element> {
    Ok(Element::path(Path2D::rect(20., 10., 160., 80.)?)
        .no_stroke()
        .fill_paint(paint))
}

#[test]
fn axial_hard_edges_keep_both_limits_and_match_the_mask_frame() -> Result<()> {
    let paint = Paint::linear(
        (0., 0.),
        (1., 0.),
        [
            ColorStop::new(0.15, RED)?,
            ColorStop::new(0.5, BLUE)?,
            ColorStop::new(0.5, RED.alpha(0.)?)?,
            ColorStop::new(0.85, BLUE)?,
        ],
    )?
    .transform(Affine2D::matrix(0., 1., -1., 0., 1., 0.)?)?;
    let path = Path2D::rect(20., 10., 160., 80.)?
        .extend_path(&Path2D::rect(85., 30., 30., 40.)?)
        .fill_rule(FillRule::EvenOdd);
    let pdf = encode(Element::path(path).no_stroke().fill_paint(paint))?;
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(text.matches("/ShadingType 2").count(), 2);
    assert_eq!(text.matches("/Luminosity").count(), 1);
    assert_eq!(boxes(&pdf, "/Bounds"), vec![vec![0.15, 0.5, 0.85]; 2]);
    assert_eq!(
        boxes(&pdf, "/Matrix"),
        [vec![0., 80., -160., 0., 180., 10.]]
    );
    assert!(text.contains("0 80 -160 0 180 10 cm") && text.contains("f*"));
    let from = boxes(&pdf, "/C0");
    let to = boxes(&pdf, "/C1");
    // RGB and alpha functions can appear in either resource order.
    let mut rgb_end = to.iter().filter(|row| row.len() == 3);
    let mut rgb_start = from.iter().filter(|row| row.len() == 3);
    let mut alpha_end = to.iter().filter(|row| row.len() == 1);
    let mut alpha_start = from.iter().filter(|row| row.len() == 1);
    assert_eq!(rgb_end.nth(1).unwrap(), &[0., 0., 1.]);
    assert_eq!(rgb_start.nth(2).unwrap(), &[1., 0., 0.]);
    assert_eq!(alpha_end.nth(1).unwrap(), &[1.]);
    assert_eq!(alpha_start.nth(2).unwrap(), &[0.]);

    // One dense hard jump crossing group boundaries keeps both RGB and
    // alpha limits on either side.
    let jump = Color::rgba(255, 0, 255, 0.9)?;
    let mut stops = Vec::new();
    for index in 0..=257_u32 {
        let units = (u64::from(index) * 1_000_000) / 257;
        let offset = f64::from(u32::try_from(units).unwrap()) / 1_000_000.;
        let color = Color::rgba(
            u8::try_from((index * 7) % 256).unwrap(),
            u8::try_from((index * 13) % 256).unwrap(),
            u8::try_from((index * 29) % 256).unwrap(),
            0.2 + 0.8 * f64::from(index) / 257.,
        )?;
        stops.push(ColorStop::new(offset, color)?);
        if index == 256 {
            stops.push(ColorStop::new(offset, jump)?);
        }
    }
    let pdf = encode(block(Paint::linear((0., 0.), (1., 0.), stops)?)?)?;
    let starts = boxes(&pdf, "/C0");
    let ends = boxes(&pdf, "/C1");
    for alpha in [false, true] {
        let channels = if alpha { 1 } else { 3 };
        let left = if alpha {
            vec![0.2 + 0.8 * 256. / 257.]
        } else {
            vec![0., 0., 0.]
        };
        let right = if alpha { vec![0.9] } else { vec![1., 0., 1.] };
        assert!(ends
            .iter()
            .any(|value| value.len() == channels && *value == left));
        assert!(starts
            .iter()
            .any(|value| value.len() == channels && *value == right));
    }
    Ok(())
}

#[test]
fn radial_stroke_uses_unstroked_box_and_one_constant_alpha() -> Result<()> {
    let mut paint = Paint::radial(
        (0.5, 0.5),
        0.5,
        [
            ColorStop::new(0., RED.alpha(0.5)?)?,
            ColorStop::new(1., BLUE.alpha(0.5)?)?,
        ],
    )?;
    if let Paint::Radial(gradient) = &mut paint {
        gradient.focal = Some((0.25, 0.5));
    }
    let pen = Stroke::new(paint, 12.)?.pattern(LinePattern::dashes([30., 10.], 0.)?);
    let pdf = encode(
        Element::path(Path2D::rect(20., 10., 160., 80.)?)
            .stroke(pen)
            .no_fill(),
    )?;
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("/ShadingType 3") && text.contains("/Pattern CS"));
    assert!(text.contains("[30 10] 0 d") && text.contains("12 w"));
    assert!(text.contains("/ca 0.5") && !text.contains("/SMask"));
    assert_eq!(boxes(&pdf, "/Coords"), [vec![0.25, 0.5, 0., 0.5, 0.5, 0.5]]);
    assert_eq!(boxes(&pdf, "/Matrix"), [vec![160., 0., 0., 80., 20., 10.]]);
    Ok(())
}

#[test]
fn axial_padding_keeps_endpoint_jumps_and_reflection_reverses_negative_periods() -> Result<()> {
    let paint = Paint::linear(
        (0.25, 0.),
        (0.75, 0.),
        [
            ColorStop::new(0., RED)?,
            ColorStop::new(0., BLUE)?,
            ColorStop::new(1., RED)?,
            ColorStop::new(1., BLUE)?,
        ],
    )?;
    let pdf = encode(block(paint)?)?;
    assert_eq!(boxes(&pdf, "/Bounds"), [vec![0., 1.]]);
    assert_eq!(boxes(&pdf, "/Coords"), [vec![-0.25, 0., 1.25, 0.]]);
    let ends = [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?];
    let reflected = Paint::linear((0.25, 0.), (0.5, 0.), ends)?.spread(SpreadMode::Reflect)?;
    let pdf = encode(block(reflected)?)?;
    assert_eq!(boxes(&pdf, "/Bounds"), [vec![0., 1., 2.]]);
    assert_eq!(
        boxes(&pdf, "/Encode"),
        [vec![1., 0., 0., 1., 1., 0., 0., 1.]]
    );
    let repeated = Paint::radial((0.5, 0.5), 0.2, ends)?.spread(SpreadMode::Repeat)?;
    let pdf = encode(block(repeated)?)?;
    assert_eq!(boxes(&pdf, "/Bounds"), [vec![1., 2., 3.]]);
    // A quarter-turn puts the sector join on the vertical diameter.
    // The inverse in the matrix keeps the centre at (100, 50) and the
    // outer radii at (128, 64) in the original page coordinates.
    assert_eq!(
        boxes(&pdf, "/Coords"),
        [vec![-0.5, 0.5, 0., -0.5, 0.5, 0.8]]
    );
    assert_eq!(boxes(&pdf, "/Matrix"), [vec![0., -80., 160., 0., 20., 10.]]);
    Ok(())
}

#[test]
fn zero_height_object_only_suppresses_object_relative_gradient() -> Result<()> {
    let paint = Paint::linear(
        (20., 50.),
        (180., 50.),
        [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?],
    )?;
    let draw = |paint| -> Result<_> {
        let line = Path2D::new().move_to(20., 50.)?.line_to(180., 50.)?;
        encode(
            Element::path(line)
                .no_fill()
                .stroke(Stroke::new(paint, 12.)?),
        )
    };
    assert!(boxes(&draw(paint.clone())?, "/Coords").is_empty());
    let user = paint.space(PaintSpace::Coordinates(Box::new(Transform2D::figure_px())))?;
    assert_eq!(boxes(&draw(user)?, "/Coords"), [vec![20., 50., 180., 50.]]);
    Ok(())
}

#[test]
fn excessive_repetition_fails_before_any_page_is_written() -> Result<()> {
    let paint = Paint::linear(
        (0., 0.),
        (0.0001, 0.),
        [ColorStop::new(0., RED)?, ColorStop::new(1., BLUE)?],
    )?
    .spread(SpreadMode::Repeat)?;
    let drawing = Plot::drawing()
        .size(200, 100)
        .add(block(paint)?.transform(Transform2D::figure_px()))?;
    let mut bytes = b"before".to_vec();
    let err = drawing.write_to(&mut bytes, Format::pdf()).unwrap_err();
    assert!(err.to_string().contains("spread periods"), "{err}");
    assert_eq!(&bytes, b"before");
    Ok(())
}

#[test]
fn constant_gradients_use_the_terminal_colour_without_a_shading() -> Result<()> {
    let blue = ColorStop::new(1., BLUE.alpha(0.25)?)?;
    for paint in [
        Paint::radial((0.5, 0.5), 0.5, [blue])?,
        Paint::linear((0.5, 0.), (0.5, 0.), [ColorStop::new(0., RED)?, blue])?,
    ] {
        let pdf = encode(block(paint)?)?;
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("0 0 1 rg") && text.contains("/ca 0.25"));
        assert!(!text.contains("/ShadingType"));
    }
    Ok(())
}
