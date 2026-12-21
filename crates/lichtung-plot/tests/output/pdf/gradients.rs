use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use super::boxes;
use lichtung_plot::{
    coordinates::{Affine2D, Transform2D},
    elements::Path2D,
    errors::OperationPhase,
    operation::{CancelToken, OperationOptions},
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

fn stop_offset(index: u32, intervals: u32) -> f64 {
    let units = (u64::from(index) * 1_000_000) / u64::from(intervals);
    f64::from(u32::try_from(units).unwrap()) / 1_000_000.
}

fn dense_color(index: u32, intervals: u32, alpha: bool) -> Result<Color> {
    let color = Color::rgb(
        u8::try_from((index * 7) % 256).unwrap(),
        u8::try_from((index * 13) % 256).unwrap(),
        u8::try_from((index * 29) % 256).unwrap(),
    );
    if alpha {
        color.alpha(0.2 + 0.8 * f64::from(index) / f64::from(intervals))
    } else {
        Ok(color)
    }
}

fn dense_stops(intervals: u32, alpha: bool, jump: Option<(u32, Color)>) -> Result<Vec<ColorStop>> {
    let mut stops = Vec::new();
    for index in 0..=intervals {
        let offset = stop_offset(index, intervals);
        stops.push(ColorStop::new(
            offset,
            dense_color(index, intervals, alpha)?,
        )?);
        if let Some((_, color)) = jump.filter(|(at, _)| *at == index) {
            stops.push(ColorStop::new(offset, color)?);
        }
    }
    Ok(stops)
}

fn parts(color: Color, alpha: bool) -> Vec<f64> {
    if alpha {
        vec![color.get_alpha()]
    } else {
        vec![
            f64::from(color.red()) / 255.,
            f64::from(color.green()) / 255.,
            f64::from(color.blue()) / 255.,
        ]
    }
}

fn check_stitching(pdf: &[u8], roots: &[[f64; 2]]) {
    let text = String::from_utf8_lossy(pdf);
    for tail in text.split("/Functions [").skip(1) {
        let (inside, _) = tail.split_once(']').unwrap();
        let tokens = inside.split_whitespace().count();
        assert_eq!(tokens % 3, 0);
        assert!(tokens / 3 <= 256);
    }
    for bounds in boxes(pdf, "/Bounds") {
        assert!(bounds.len() <= 255);
        assert!(bounds.windows(2).all(|window| window[0] < window[1]));
    }
    let domains = boxes(pdf, "/Domain");
    assert!(domains.iter().all(|domain| domain.len() <= 8191));
    for values in boxes(pdf, "/C0").into_iter().chain(boxes(pdf, "/C1")) {
        assert!(values.len() <= 8191);
    }
    let encodes = boxes(pdf, "/Encode");
    let mut pairs = Vec::new();
    for encode in &encodes {
        assert!(encode.len().is_multiple_of(2) && encode.len() <= 512);
        pairs.extend(encode.chunks_exact(2).map(|pair| [pair[0], pair[1]]));
    }
    for pair in &pairs {
        let reversed = [pair[1], pair[0]];
        assert!(
            domains.iter().any(|domain| {
                domain.as_slice() == pair.as_slice() || domain.as_slice() == reversed.as_slice()
            }),
            "encode pair {pair:?} is not a raw child domain"
        );
    }
    for domain in domains
        .iter()
        .filter(|domain| domain.len() == 2 && domain.as_slice() != [0., 1.])
    {
        if roots
            .iter()
            .any(|root| root.as_slice() == domain.as_slice())
        {
            continue;
        }
        let reversed = [domain[1], domain[0]];
        assert!(
            pairs.iter().any(|pair| {
                pair.as_slice() == domain.as_slice() || pair.as_slice() == reversed.as_slice()
            }),
            "child domain {domain:?} is not encoded by a parent"
        );
    }
}

fn check_dense_jump_and_alpha() -> Result<()> {
    let intervals = 257u32;
    let boundary = stop_offset(256, intervals);
    let jump = Color::rgba(255, 0, 255, 0.9)?;
    let paint = Paint::linear(
        (0., 0.),
        (1., 0.),
        dense_stops(intervals, true, Some((256, jump)))?,
    )?;
    let pdf = encode(block(paint)?)?;
    check_stitching(&pdf, &[[0., 1.]]);
    let domains = boxes(&pdf, "/Domain");
    assert!(domains
        .iter()
        .any(|domain| domain.as_slice() == [0., boundary]));
    assert!(domains
        .iter()
        .any(|domain| domain.as_slice() == [boundary, 1.]));
    assert!(boxes(&pdf, "/Bounds").iter().any(Vec::is_empty));
    assert!(boxes(&pdf, "/Encode")
        .iter()
        .any(|encode| encode.as_slice() == [0., boundary, boundary, 1.]));
    let c0 = boxes(&pdf, "/C0");
    let c1 = boxes(&pdf, "/C1");
    let expected = usize::try_from(intervals).unwrap();
    for alpha in [false, true] {
        let channels = if alpha { 1 } else { 3 };
        assert_eq!(
            c0.iter().filter(|value| value.len() == channels).count(),
            expected
        );
        assert_eq!(
            c1.iter().filter(|value| value.len() == channels).count(),
            expected
        );
        let left = parts(dense_color(256, intervals, alpha)?, alpha);
        let right = parts(jump, alpha);
        let last = parts(dense_color(257, intervals, alpha)?, alpha);
        assert!(c1.contains(&left));
        assert!(c0.contains(&right));
        assert!(c1.contains(&last));
        assert_ne!(left, right);
    }
    Ok(())
}

fn check_dense_capacity_boundaries() -> Result<()> {
    for intervals in [4095u32, 4096] {
        let paint = Paint::linear((0., 0.), (1., 0.), dense_stops(intervals, false, None)?)?;
        let pdf = encode(block(paint)?)?;
        check_stitching(&pdf, &[[0., 1.]]);
        let c0 = boxes(&pdf, "/C0");
        let c1 = boxes(&pdf, "/C1");
        let expected = usize::try_from(intervals).unwrap();
        assert_eq!(c0.len(), expected);
        assert_eq!(c1.len(), expected);
        for index in 0..expected {
            let start = u32::try_from(index).unwrap();
            assert_eq!(
                c0[index],
                parts(dense_color(start, intervals, false)?, false)
            );
            assert_eq!(
                c1[index],
                parts(dense_color(start + 1, intervals, false)?, false)
            );
        }
    }
    Ok(())
}

fn check_dense_reflection_and_padding() -> Result<()> {
    let intervals = 300u32;
    let paint = Paint::linear((0.25, 0.), (0.5, 0.), dense_stops(intervals, false, None)?)?
        .spread(SpreadMode::Reflect)?;
    let pdf = encode(block(paint)?)?;
    check_stitching(&pdf, &[[-1., 3.], [0., 1.]]);
    let boundary = stop_offset(256, intervals);
    let encodes = boxes(&pdf, "/Encode");
    assert!(encodes
        .iter()
        .any(|encode| encode.as_slice() == [1., 0., 0., 1., 1., 0., 0., 1.]));
    assert!(encodes
        .iter()
        .any(|encode| encode.as_slice() == [0., boundary, boundary, 1.]));
    assert!(boxes(&pdf, "/Bounds")
        .iter()
        .any(|bounds| bounds.as_slice() == [0., 1., 2.]));
    assert_eq!(
        boxes(&pdf, "/C0").len(),
        usize::try_from(intervals).unwrap()
    );

    let mut stops = vec![ColorStop::new(0., RED)?, ColorStop::new(0., BLUE)?];
    for index in 1..intervals {
        stops.push(ColorStop::new(
            stop_offset(index, intervals),
            dense_color(index, intervals, false)?,
        )?);
    }
    stops.push(ColorStop::new(
        1.,
        dense_color(intervals, intervals, false)?,
    )?);
    stops.push(ColorStop::new(1., RED)?);
    let pdf = encode(block(Paint::linear((0., 0.), (1., 0.), stops)?)?)?;
    check_stitching(&pdf, &[[-1., 2.]]);
    let encodes = boxes(&pdf, "/Encode");
    let mut pairs = encodes.iter().flat_map(|encode| encode.chunks_exact(2));
    assert!(pairs.clone().any(|pair| pair[0] < 0. && pair[1] > 0.));
    assert!(pairs.any(|pair| pair[0] > -1. && pair[1] > 1.));
    assert_eq!(
        boxes(&pdf, "/C0").len(),
        usize::try_from(intervals + 2).unwrap()
    );
    Ok(())
}

fn check_dense_failure_paths() -> Result<()> {
    let unrepresentable = Paint::linear(
        (0., 0.),
        (1., 0.),
        [
            ColorStop::new(0., RED)?,
            ColorStop::new(f64::from_bits(1), BLUE)?,
            ColorStop::new(1., BLUE)?,
        ],
    )?;
    let drawing = Plot::drawing()
        .size(200, 100)
        .add(block(unrepresentable)?.transform(Transform2D::figure_px()))?;
    let mut bytes = b"before".to_vec();
    let err = drawing.write_to(&mut bytes, Format::pdf()).unwrap_err();
    assert!(
        err.to_string()
            .contains("PDF cannot represent real operand"),
        "{err}"
    );
    assert_eq!(&bytes, b"before");

    let intervals = 257u32;
    let paint = Paint::linear((0., 0.), (1., 0.), dense_stops(intervals, false, None)?)?;
    let out = Plot::drawing()
        .size(200, 100)
        .add(block(paint)?.transform(Transform2D::figure_px()))?
        .render()?;
    let calls = Arc::new(AtomicUsize::new(0));
    let hook_calls = Arc::clone(&calls);
    let options = OperationOptions::default().with_interrupt_check(move |phase| {
        if phase == OperationPhase::Write {
            hook_calls.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    });
    let mut written = Vec::new();
    out.write_to_with_operation(&mut written, Format::pdf(), &options)?;
    assert!(written.starts_with(b"%PDF-"));
    let callbacks = calls.load(Ordering::Relaxed);
    assert!(callbacks > 2 && callbacks < usize::try_from(intervals).unwrap());

    let token = CancelToken::new();
    let seen = Arc::new(AtomicUsize::new(0));
    let hook_seen = Arc::clone(&seen);
    let midpoint = callbacks / 2;
    let options = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |phase| {
            if phase == OperationPhase::Write
                && hook_seen.fetch_add(1, Ordering::Relaxed) == midpoint
            {
                token.cancel();
            }
            Ok(())
        });
    let mut bytes = b"before".to_vec();
    let err = out
        .write_to_with_operation(&mut bytes, Format::pdf(), &options)
        .unwrap_err();
    assert!(matches!(err, lichtung_plot::Error::Cancelled), "{err}");
    assert_eq!(&bytes, b"before");
    assert!(seen.load(Ordering::Relaxed) > midpoint);
    let mut retry = Vec::new();
    out.write_to(&mut retry, Format::pdf())?;
    assert!(retry.starts_with(b"%PDF-"));
    Ok(())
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
    check_dense_jump_and_alpha()?;
    check_dense_capacity_boundaries()?;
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
    check_dense_reflection_and_padding()?;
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
    check_dense_failure_paths()?;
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
