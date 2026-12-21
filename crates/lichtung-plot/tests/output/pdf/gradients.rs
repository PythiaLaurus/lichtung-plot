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
#[expect(
    clippy::too_many_lines,
    reason = "dense grouping, precision, jump, alpha and cancellation checks share the PDF function parser"
)]
fn axial_hard_edges_keep_both_limits_and_match_the_mask_frame() -> Result<()> {
    use std::collections::{HashMap, HashSet};

    struct Parsed {
        id: i64,
        kind: i32,
        domain: Vec<f64>,
        bounds: Vec<f64>,
        encode: Vec<f64>,
        functions: Vec<i64>,
        c0: Vec<f64>,
        c1: Vec<f64>,
    }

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

    // Dense stops keep every interval and jump. Groups stay within PDF
    // arrays and reader limits, and each outer /Encode maps to the inner
    // raw domain coordinates at binary64 precision.
    let stop_offset = |index: u32, intervals: u32| -> f64 {
        let units = (u64::from(index) * 1_000_000) / u64::from(intervals);
        f64::from(u32::try_from(units).unwrap()) / 1_000_000.
    };
    let dense_color = |index: u32, intervals: u32, alpha: bool| -> Result<Color> {
        let red = u8::try_from((index * 7) % 256).unwrap();
        let green = u8::try_from((index * 13) % 256).unwrap();
        let blue = u8::try_from((index * 29) % 256).unwrap();
        let color = Color::rgb(red, green, blue);
        if alpha {
            color.alpha(0.2 + 0.8 * f64::from(index) / f64::from(intervals))
        } else {
            Ok(color)
        }
    };
    let dense_stops =
        |intervals: u32, alpha: bool, jump: Option<(u32, Color)>| -> Result<Vec<ColorStop>> {
            let mut stops = Vec::new();
            for index in 0..=intervals {
                let offset = stop_offset(index, intervals);
                stops.push(ColorStop::new(
                    offset,
                    dense_color(index, intervals, alpha)?,
                )?);
                if let Some((at, color)) = jump {
                    if index == at {
                        stops.push(ColorStop::new(offset, color)?);
                    }
                }
            }
            Ok(stops)
        };
    let rgb_components = |color: Color| -> Vec<f64> {
        vec![
            f64::from(color.red()) / 255.,
            f64::from(color.green()) / 255.,
            f64::from(color.blue()) / 255.,
        ]
    };
    let alpha_components = |color: Color| -> Vec<f64> { vec![color.get_alpha()] };
    let parse_functions = |bytes: &[u8]| -> Vec<Parsed> {
        let text = String::from_utf8_lossy(bytes);
        let mut rest: &str = text.as_ref();
        let mut parsed = Vec::new();
        while let Some((before, after)) = rest.split_once(" 0 obj\n") {
            let id: i64 = before
                .split_whitespace()
                .last()
                .expect("object id")
                .parse()
                .expect("numeric object id");
            let (body, tail) = after.split_once("endobj").expect("terminated object");
            if let Some((_, head)) = body.split_once("/FunctionType ") {
                let kind: i32 = head
                    .split_whitespace()
                    .next()
                    .expect("function type")
                    .parse()
                    .expect("numeric function type");
                let array = |key: &str| -> Option<Vec<f64>> {
                    let (_, tail) = body.split_once(key)?;
                    let (_, tail) = tail.split_once('[')?;
                    let (inside, _) = tail.split_once(']')?;
                    Some(
                        inside
                            .split_whitespace()
                            .map(|s| s.parse().expect("real operand"))
                            .collect(),
                    )
                };
                let functions = if kind == 3 {
                    let tail = body
                        .split_once("/Functions [")
                        .expect("stitching functions")
                        .1;
                    let inside = tail.split_once(']').expect("closed functions").0;
                    let tokens = inside.split_whitespace().collect::<Vec<_>>();
                    assert_eq!(tokens.len() % 3, 0);
                    tokens
                        .chunks_exact(3)
                        .map(|row| {
                            assert_eq!(row[1], "0");
                            assert_eq!(row[2], "R");
                            row[0].parse().expect("function ref")
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                parsed.push(Parsed {
                    id,
                    kind,
                    domain: array("/Domain ").expect("domain"),
                    bounds: array("/Bounds ").unwrap_or_default(),
                    encode: array("/Encode ").unwrap_or_default(),
                    functions,
                    c0: array("/C0 ").unwrap_or_default(),
                    c1: array("/C1 ").unwrap_or_default(),
                });
            }
            rest = tail;
        }
        parsed
    };
    let check_limits = |parsed: &[Parsed]| {
        for function in parsed {
            assert!(function.domain.len() <= 8191);
            assert!(function.bounds.len() <= 8191);
            assert!(function.encode.len() <= 8191);
            assert!(function.functions.len() <= 8191);
            assert!(function.c0.len() <= 8191 && function.c1.len() <= 8191);
            if function.kind == 3 {
                assert!(
                    function.functions.len() <= 256,
                    "{} sub-functions",
                    function.functions.len()
                );
            }
        }
    };

    let jump = Color::rgba(255, 0, 255, 0.9)?;
    let tail_intervals = 257u32;
    let offsets = (0..=tail_intervals)
        .map(|index| stop_offset(index, tail_intervals))
        .collect::<Vec<_>>();
    let paint = Paint::linear(
        (0., 0.),
        (1., 0.),
        dense_stops(tail_intervals, true, Some((256, jump)))?,
    )?;
    let pdf = encode(block(paint)?)?;
    let parsed = parse_functions(&pdf);
    check_limits(&parsed);
    let ramps = parsed
        .iter()
        .filter(|function| function.kind == 2)
        .collect::<Vec<_>>();
    assert_eq!(ramps.len(), 2 * usize::try_from(tail_intervals).unwrap());
    assert_eq!(
        ramps
            .iter()
            .filter(|function| function.c0.len() == 3)
            .count(),
        usize::try_from(tail_intervals).unwrap()
    );
    assert_eq!(
        ramps
            .iter()
            .filter(|function| function.c0.len() == 1)
            .count(),
        usize::try_from(tail_intervals).unwrap()
    );
    let stitches = parsed
        .iter()
        .filter(|function| function.kind == 3)
        .collect::<Vec<_>>();
    assert_eq!(stitches.len(), 6);
    let by_id = parsed
        .iter()
        .enumerate()
        .map(|(index, function)| (function.id, index))
        .collect::<HashMap<_, _>>();
    let outers = stitches
        .iter()
        .filter(|function| function.domain == [0., 1.] && function.functions.len() == 2)
        .collect::<Vec<_>>();
    assert_eq!(outers.len(), 2);
    for outer in &outers {
        let boundary = offsets[256];
        assert_eq!(outer.bounds, vec![boundary]);
        assert_eq!(outer.encode, vec![0., boundary, boundary, 1.]);
        let first = &parsed[by_id[&outer.functions[0]]];
        let tail = &parsed[by_id[&outer.functions[1]]];
        assert_eq!(first.domain, vec![0., boundary]);
        assert_eq!(first.bounds.as_slice(), &offsets[1..=255]);
        assert_eq!(first.functions.len(), 256);
        assert_eq!(first.encode.len(), 512);
        assert!(first.encode.chunks_exact(2).all(|pair| pair == [0., 1.]));
        assert_eq!(tail.domain, vec![boundary, 1.]);
        assert!(tail.bounds.is_empty());
        assert_eq!(tail.encode, vec![0., 1.]);
        assert_eq!(tail.functions.len(), 1);
        let last_id = *first.functions.last().unwrap();
        let left = &parsed[by_id[&last_id]];
        let right = &parsed[by_id[&tail.functions[0]]];
        let alpha = left.c1.len() == 1;
        let left_color = dense_color(256, tail_intervals, alpha)?;
        let left_expected = if alpha {
            alpha_components(left_color)
        } else {
            rgb_components(left_color)
        };
        let right_expected = if alpha {
            alpha_components(jump)
        } else {
            rgb_components(jump)
        };
        assert_eq!(left.c1, left_expected);
        assert_eq!(right.c0, right_expected);
        assert_ne!(left_expected, right_expected);
        let last_expected = if alpha {
            alpha_components(dense_color(257, tail_intervals, alpha)?)
        } else {
            rgb_components(dense_color(257, tail_intervals, alpha)?)
        };
        assert_eq!(right.c1, last_expected);
    }
    let type2_ids = parsed
        .iter()
        .filter(|function| function.kind == 2)
        .map(|function| function.id)
        .collect::<HashSet<_>>();
    let mut referenced = HashSet::new();
    for function in &stitches {
        for reference in &function.functions {
            if type2_ids.contains(reference) {
                assert!(referenced.insert(*reference));
            }
        }
    }
    assert_eq!(referenced, type2_ids);

    for intervals in [4095u32, 4096u32] {
        let offsets = (0..=intervals)
            .map(|index| stop_offset(index, intervals))
            .collect::<Vec<_>>();
        let paint = Paint::linear((0., 0.), (1., 0.), dense_stops(intervals, false, None)?)?;
        let pdf = encode(block(paint)?)?;
        let parsed = parse_functions(&pdf);
        check_limits(&parsed);
        let expected_ramps = usize::try_from(intervals).unwrap();
        let ramps = parsed
            .iter()
            .filter(|function| function.kind == 2)
            .collect::<Vec<_>>();
        assert_eq!(ramps.len(), expected_ramps);
        assert!(ramps.iter().all(|function| function.c0.len() == 3));
        let stitches = parsed
            .iter()
            .filter(|function| function.kind == 3)
            .collect::<Vec<_>>();
        assert_eq!(stitches.len(), 17);
        let outers = stitches
            .iter()
            .filter(|function| function.domain == [0., 1.])
            .collect::<Vec<_>>();
        assert_eq!(outers.len(), 1);
        let outer = outers[0];
        assert_eq!(outer.functions.len(), 16);
        let chunk_bounds = (1..16)
            .map(|chunk| offsets[chunk * 256])
            .collect::<Vec<_>>();
        assert_eq!(outer.bounds, chunk_bounds);
        let mut expected_encode = Vec::new();
        for chunk in 0..16 {
            expected_encode.push(offsets[chunk * 256]);
            expected_encode.push(offsets[(chunk * 256 + 256).min(expected_ramps)]);
        }
        assert_eq!(outer.encode, expected_encode);
        let by_id = parsed
            .iter()
            .enumerate()
            .map(|(index, function)| (function.id, index))
            .collect::<HashMap<_, _>>();
        let type2_ids = parsed
            .iter()
            .filter(|function| function.kind == 2)
            .map(|function| function.id)
            .collect::<HashSet<_>>();
        let mut referenced = HashSet::new();
        let mut previous_last: Option<Vec<f64>> = None;
        for (chunk, reference) in outer.functions.iter().enumerate() {
            let start = chunk * 256;
            let end = (start + 256).min(expected_ramps);
            let function = &parsed[by_id[reference]];
            assert_eq!(function.domain, vec![offsets[start], offsets[end]]);
            assert_eq!(function.functions.len(), end - start);
            assert_eq!(function.bounds.as_slice(), &offsets[start + 1..end]);
            assert_eq!(function.encode.len(), 2 * (end - start));
            assert!(function.encode.chunks_exact(2).all(|pair| pair == [0., 1.]));
            let first = &parsed[by_id[&function.functions[0]]];
            let last = &parsed[by_id[function.functions.last().unwrap()]];
            let start_color = rgb_components(dense_color(
                u32::try_from(start).unwrap(),
                intervals,
                false,
            )?);
            let end_color =
                rgb_components(dense_color(u32::try_from(end).unwrap(), intervals, false)?);
            assert_eq!(first.c0, start_color);
            assert_eq!(last.c1, end_color);
            if let Some(previous) = &previous_last {
                assert_eq!(first.c0, *previous);
            }
            previous_last = Some(last.c1.clone());
            for &ramp in &function.functions {
                assert!(type2_ids.contains(&ramp) && referenced.insert(ramp));
            }
        }
        assert_eq!(referenced, type2_ids);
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
#[expect(
    clippy::too_many_lines,
    reason = "dense reflection and padded endpoint groups extend the axial period contract"
)]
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

    let stop_offset = |index: u32, intervals: u32| -> f64 {
        let units = (u64::from(index) * 1_000_000) / u64::from(intervals);
        f64::from(u32::try_from(units).unwrap()) / 1_000_000.
    };
    let dense_rgb = |index: u32| -> Color {
        Color::rgb(
            u8::try_from((index * 7) % 256).unwrap(),
            u8::try_from((index * 13) % 256).unwrap(),
            u8::try_from((index * 29) % 256).unwrap(),
        )
    };
    let dense_intervals = 300u32;
    let dense = (0..=dense_intervals)
        .map(|index| ColorStop::new(stop_offset(index, dense_intervals), dense_rgb(index)))
        .collect::<Result<Vec<_>>>()?;
    let paint = Paint::linear((0.25, 0.), (0.5, 0.), dense)?.spread(SpreadMode::Reflect)?;
    let pdf = encode(block(paint)?)?;
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(
        text.matches("/FunctionType 2").count(),
        usize::try_from(dense_intervals).unwrap()
    );
    assert_eq!(text.matches("/FunctionType 3").count(), 4);
    for tail in text.split("/Functions ").skip(1) {
        let inside = tail.trim_start_matches('[').split_once(']').unwrap().0;
        let tokens = inside.split_whitespace().count();
        assert_eq!(tokens % 3, 0);
        assert!(tokens / 3 <= 256);
    }
    let boundary = stop_offset(256, dense_intervals);
    let domains = boxes(&pdf, "/Domain");
    assert!(domains.iter().any(|domain| domain.as_slice() == [0., 1.]));
    assert!(domains
        .iter()
        .any(|domain| domain.as_slice() == [0., boundary]));
    assert!(domains
        .iter()
        .any(|domain| domain.as_slice() == [boundary, 1.]));
    assert!(domains.iter().any(|domain| domain.as_slice() == [-1., 3.]));
    let encodes = boxes(&pdf, "/Encode");
    assert_eq!(
        encodes
            .iter()
            .filter(|encode| encode.as_slice() == [1., 0., 0., 1., 1., 0., 0., 1.])
            .count(),
        1
    );
    assert_eq!(
        encodes
            .iter()
            .filter(|encode| encode.as_slice() == [0., boundary, boundary, 1.])
            .count(),
        1
    );
    let bounds = boxes(&pdf, "/Bounds");
    assert!(bounds
        .iter()
        .any(|bounds| bounds.as_slice() == [0., 1., 2.]));
    assert!(bounds.iter().any(|bounds| bounds.as_slice() == [boundary]));

    let mut pad_stops = vec![ColorStop::new(0., RED)?, ColorStop::new(0., BLUE)?];
    for index in 1..dense_intervals {
        pad_stops.push(ColorStop::new(
            stop_offset(index, dense_intervals),
            dense_rgb(index),
        )?);
    }
    pad_stops.push(ColorStop::new(1., dense_rgb(dense_intervals))?);
    pad_stops.push(ColorStop::new(1., RED)?);
    let paint = Paint::linear((0., 0.), (1., 0.), pad_stops)?;
    let pdf = encode(block(paint)?)?;
    let text = String::from_utf8_lossy(&pdf);
    assert_eq!(text.matches("/FunctionType 2").count(), 302);
    assert_eq!(text.matches("/FunctionType 3").count(), 3);
    for tail in text.split("/Functions ").skip(1) {
        let inside = tail.trim_start_matches('[').split_once(']').unwrap().0;
        let tokens = inside.split_whitespace().count();
        assert_eq!(tokens % 3, 0);
        assert!(tokens / 3 <= 256);
    }
    let boundary = stop_offset(255, dense_intervals);
    let domains = boxes(&pdf, "/Domain");
    assert!(domains.iter().any(|domain| domain.as_slice() == [-1., 2.]));
    assert!(domains
        .iter()
        .any(|domain| domain.as_slice() == [-1., boundary]));
    assert!(domains
        .iter()
        .any(|domain| domain.as_slice() == [boundary, 2.]));
    let encodes = boxes(&pdf, "/Encode");
    assert_eq!(
        encodes
            .iter()
            .filter(|encode| encode.as_slice() == [-1., boundary, boundary, 2.])
            .count(),
        1
    );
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
    use lichtung_plot::{
        errors::OperationPhase,
        operation::{CancelToken, OperationOptions},
    };
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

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
    let stops = (0..=intervals)
        .map(|index| {
            let units = (u64::from(index) * 1_000_000) / u64::from(intervals);
            let offset = f64::from(u32::try_from(units).unwrap()) / 1_000_000.;
            ColorStop::new(
                offset,
                Color::rgb(
                    u8::try_from((index * 7) % 256).unwrap(),
                    u8::try_from((index * 13) % 256).unwrap(),
                    u8::try_from((index * 29) % 256).unwrap(),
                ),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let paint = Paint::linear((0., 0.), (1., 0.), stops)?;
    let out = Plot::drawing()
        .size(200, 100)
        .add(block(paint)?.transform(Transform2D::figure_px()))?
        .render()?;
    let token = CancelToken::new();
    let ticks = Arc::new(AtomicUsize::new(0));
    let hook_ticks = Arc::clone(&ticks);
    let options = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |phase| {
            if phase == OperationPhase::Write && hook_ticks.fetch_add(1, Ordering::Relaxed) == 400 {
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
    assert!(ticks.load(Ordering::Relaxed) > 400);
    let mut bytes = Vec::new();
    out.write_to(&mut bytes, Format::pdf())?;
    assert!(bytes.starts_with(b"%PDF-"));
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
