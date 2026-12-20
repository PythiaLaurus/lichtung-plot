//! Inspect the actual containers emitted through the Rust device boundary.
use super::{avif, ffi, FrameDuration, Mode, Timing};
use crate::{
    operation::{CancelToken, OperationOptions},
    output::{
        AvifChroma, AvifCollectionOptions, AvifOptions, Format, Jp2Options, Pages, PixelBuffer,
        PixelFormat, PngSizing, RowOrder,
    },
    recipe::codec::{Codec, Encode},
    style::OpaqueColor,
    Drawing, Error, Result,
};
use std::{fs, time::Duration};
use toml_edit::{DocumentMut, Item};

fn word(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

fn boxes(mut bytes: &[u8], name: [u8; 4]) -> impl Iterator<Item = &[u8]> {
    std::iter::from_fn(move || {
        while !bytes.is_empty() {
            let size = word(bytes) as usize;
            assert!(size >= 8);
            let (child, rest) = bytes.split_at(size);
            bytes = rest;
            if child[4..8] == name {
                return Some(&child[8..]);
            }
        }
        None
    })
}

fn payload(bytes: &[u8], name: [u8; 4]) -> &[u8] {
    let mut entries = boxes(bytes, name);
    let data = entries
        .next()
        .unwrap_or_else(|| panic!("missing {}", String::from_utf8_lossy(&name)));
    assert!(entries.next().is_none());
    data
}

fn properties(bytes: &[u8]) -> &[u8] {
    payload(payload(&payload(bytes, *b"meta")[4..], *b"iprp"), *b"ipco")
}

fn profile() -> Vec<u8> {
    moxcms::ColorProfile::new_srgb().encode().unwrap()
}

#[test]
fn still_sampling_metadata_and_publication_terminals() -> Result<()> {
    let out = Drawing::new().size(65, 33).render()?;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("still");
    out.avif(&path)?;
    let default = out.encode(Format::avif())?;
    assert_eq!(
        fs::read(path.with_extension("avif")).unwrap(),
        default.as_ref()
    );
    assert_eq!(&payload(&default, *b"ftyp")[..4], *b"avif");
    let props = properties(&default);
    assert_eq!(&payload(props, *b"ispe")[4..], &[0, 0, 0, 65, 0, 0, 0, 33]);
    assert_eq!(payload(props, *b"colr"), b"nclx\0\x01\0\x0d\0\x06\x80");
    assert_eq!(payload(props, *b"av1C")[2] & 0x1c, 0x0c);
    for (chroma, bits) in [
        (AvifChroma::Yuv444, 0),
        (AvifChroma::Yuv422, 8),
        (AvifChroma::Yuv420, 12),
        (AvifChroma::Yuv400, 28),
    ] {
        let bytes = out.encode(
            AvifOptions::default()
                .quality(100)
                .speed(10)
                .alpha(false)
                .chroma(chroma)
                .full_range(false),
        )?;
        let props = properties(&bytes);
        assert_eq!(payload(props, *b"av1C")[2] & 0x1c, bits);
        assert_eq!(payload(props, *b"colr"), b"nclx\0\x01\0\x0d\0\x06\0");
    }
    let icc = profile();
    let xml = "<x:xmpmeta xmlns:x='adobe:ns:meta/'/>";
    let options = AvifOptions::default()
        .lossless(true)
        .transparent(true)
        .icc(icc.clone())
        .pasp(4, 3)
        .xmp(xml)
        .sizing(PngSizing::Dpi(96.5));
    let bytes = out.encode(options.clone())?;
    let mut stream = Vec::new();
    out.write_to(&mut stream, options.clone())?;
    assert_eq!(bytes.as_ref(), stream);
    out.avif_with_options(&path, options)?;
    assert_eq!(fs::read(path.with_extension("avif")).unwrap(), stream);
    let props = properties(&bytes);
    assert!(boxes(props, *b"colr").any(|c| c == b"nclx\0\x01\0\x0d\0\0\x80"));
    assert!(boxes(props, *b"colr").any(|c| c.strip_prefix(b"prof") == Some(icc.as_slice())));
    assert_eq!(payload(props, *b"pasp"), [0, 0, 0, 4, 0, 0, 0, 3]);
    assert!(boxes(props, *b"auxC").next().is_some());
    let data = payload(&bytes, *b"mdat");
    assert!(data.windows(xml.len()).any(|w| w == xml.as_bytes()));
    let tiff = &data[data.windows(4).position(|w| w == b"II*\0").unwrap()..][..66];
    assert_eq!(&tiff[34..44], &[0x28, 1, 3, 0, 1, 0, 0, 0, 2, 0]);
    for value in tiff[50..].chunks_exact(8) {
        assert_eq!(
            u32::from_le_bytes(value[..4].try_into().unwrap()) * 2,
            u32::from_le_bytes(value[4..].try_into().unwrap()) * 193
        );
    }
    let explicit = out.encode(AvifOptions::default().exif(tiff))?;
    assert!(payload(&explicit, *b"mdat")
        .windows(tiff.len())
        .any(|w| w == tiff));
    Ok(())
}

#[test]
fn jp2_container_color_opacity_and_wavelet() -> Result<()> {
    let out = Drawing::new().size(65, 33).render()?;
    let icc = profile();
    let options = Jp2Options::lossless().transparent(true).icc(icc.clone());
    let bytes = out.encode(options.clone())?;
    let mut writer = Vec::new();
    out.write_to(&mut writer, options.clone())?;
    assert_eq!(bytes.as_ref(), writer);
    let dir = tempfile::tempdir().unwrap();
    out.save_with(dir.path().join("sample"), options)?;
    assert_eq!(fs::read(dir.path().join("sample.jp2")).unwrap(), writer);
    assert_eq!(payload(&bytes, *b"jP  "), b"\r\n\x87\n");
    let header = payload(&bytes, *b"jp2h");
    assert_eq!(
        &payload(header, *b"ihdr")[..10],
        &[0, 0, 0, 33, 0, 0, 0, 65, 0, 4]
    );
    let color = payload(header, *b"colr");
    assert_eq!(color[0], 2);
    assert_eq!(&color[3..], icc);
    assert!(payload(header, *b"cdef").ends_with(&[0, 3, 0, 1, 0, 0]));
    let transform = |file: &[u8]| {
        let stream = payload(file, *b"jp2c");
        assert!(stream.starts_with(&[255, 79, 255, 81]));
        let cod = stream.windows(2).position(|w| w == [255, 82]).unwrap();
        stream[cod + 13]
    };
    assert_eq!(transform(&bytes), 1);
    assert!(boxes(header, *b"res ").next().is_none());
    let lossy = out.encode(
        Jp2Options::lossy_ratio(10.)?
            .alpha(false)
            .transparent(true)
            .matte(OpaqueColor::rgb(0, 0, 255)),
    )?;
    assert_eq!(transform(&lossy), 0);
    let header = payload(&lossy, *b"jp2h");
    assert_eq!(&payload(header, *b"ihdr")[8..10], &[0, 3]);
    assert!(boxes(header, *b"cdef").next().is_none());
    assert_eq!(payload(header, *b"colr"), [1, 0, 0, 0, 0, 0, 16]);
    Ok(())
}

#[test]
fn jp2_dpi_sets_sampling_and_physical_resolution() -> Result<()> {
    let out = Drawing::new().size(96, 48).render()?;
    let icc = profile();
    for (dpi, expected) in [(147.5, (148, 74)), (300., (300, 150))] {
        let options = Jp2Options::lossless()
            .icc(icc.clone())
            .sizing(PngSizing::Dpi(dpi));
        let bytes = out.encode(options)?;
        let header = payload(&bytes, *b"jp2h");
        let dims = payload(header, *b"ihdr");
        assert_eq!((word(&dims[4..]), word(dims)), expected);
        assert_eq!(&payload(header, *b"colr")[3..], icc);
        assert!(payload(header, *b"cdef").ends_with(&[0, 3, 0, 1, 0, 0]));
        let res = payload(header, *b"res ");
        for kind in [*b"resc", *b"resd"] {
            let res = payload(res, kind);
            assert_eq!(res.len(), 10);
            for axis in 0..2 {
                let pair = &res[4 * axis..];
                let n = f64::from(u16::from_be_bytes([pair[0], pair[1]]));
                let d = f64::from(u16::from_be_bytes([pair[2], pair[3]]));
                let e = i8::from_be_bytes([res[8 + axis]]);
                assert_eq!(
                    (n * 10_f64.powi(i32::from(e)) * 127.).to_bits(),
                    (dpi * d * 5000.).to_bits()
                );
            }
        }
    }
    let mut stream = Vec::new();
    assert!(out
        .write_to(
            &mut stream,
            Format::jp2().sizing(PngSizing::Dpi(300_f64.next_up()))
        )
        .is_err());
    assert!(stream.is_empty());
    Ok(())
}

// Look up dimensions through item associations in slid order. Neither
// property order nor the first physically stored item identifies the cover.
fn ordered_extents(meta: &[u8], ids: &[u32]) -> Vec<(u32, u32)> {
    let props = payload(meta, *b"iprp");
    let mut entries = payload(props, *b"ipco");
    let mut extents = vec![None];
    while !entries.is_empty() {
        let (prop, rest) = entries.split_at(word(entries) as usize);
        entries = rest;
        extents.push((&prop[4..8] == b"ispe").then(|| (word(&prop[12..]), word(&prop[16..]))));
    }
    let associations = payload(props, *b"ipma");
    let wide = associations[3] & 1 == 1;
    let mut links = &associations[8..];
    let mut items = std::collections::HashMap::new();
    for _ in 0..word(&associations[4..]) {
        let id = u32::from(u16::from_be_bytes([links[0], links[1]]));
        let count = links[2];
        links = &links[3..];
        for _ in 0..count {
            let index = if wide {
                usize::from(u16::from_be_bytes([links[0], links[1]]) & 0x7fff)
            } else {
                usize::from(links[0] & 0x7f)
            };
            links = &links[if wide { 2 } else { 1 }..];
            if let Some(size) = extents[index] {
                assert!(items.insert(id, size).is_none());
            }
        }
    }
    ids.iter().map(|id| items[id]).collect()
}

#[test]
fn collection_has_independent_ordered_occurrences_and_selected_cover() -> Result<()> {
    use crate::{coordinates::Transform2D, elements::Path2D, Color, Element};
    let page = |width, height, color: Color| {
        Drawing::new()
            .size(width, height)
            .add(
                Element::path(Path2D::rect(0., 0., f64::from(width), f64::from(height))?)
                    .transform(Transform2D::figure_px())
                    .fill_paint(color),
            )?
            .render()
    };
    let a = page(96, 48, Color::rgba(255, 0, 0, 0.5)?)?;
    let b = page(48, 96, Color::rgb(0, 0, 255))?;
    let pages = Pages::new(&[&a, &b, &a])?;
    let options = AvifCollectionOptions::default()
        .lossless(true)
        .primary(1)
        .transparent(true);
    let bytes = pages.encode(options.clone())?;
    let mut writer = Vec::new();
    pages.write_to(&mut writer, options.clone())?;
    assert_eq!(bytes.as_ref(), writer);
    let dir = tempfile::tempdir().unwrap();
    pages.avif_with_options(dir.path().join("pages"), options)?;
    assert_eq!(fs::read(dir.path().join("pages.avif")).unwrap(), writer);
    assert!(boxes(&bytes, *b"moov").next().is_none());
    assert_eq!(&payload(&bytes, *b"ftyp")[..4], *b"avif");
    let meta = &payload(&bytes, *b"meta")[4..];
    let group = payload(payload(meta, *b"grpl"), *b"slid");
    assert_eq!(word(&group[8..]), 3);
    let ids = group[12..].chunks_exact(4).map(word).collect::<Vec<_>>();
    assert_eq!(ids.len(), 3);
    assert_eq!(
        ids.iter().collect::<std::collections::HashSet<_>>().len(),
        3
    );
    let primary = u16::from_be_bytes(payload(meta, *b"pitm")[4..].try_into().unwrap());
    assert_eq!(u32::from(primary), ids[1]);
    let targets = boxes(&payload(meta, *b"iref")[4..], *b"auxl")
        .map(|link| {
            assert_eq!(&link[2..4], &[0, 1]);
            u32::from(u16::from_be_bytes(link[4..].try_into().unwrap()))
        })
        .collect::<Vec<_>>();
    assert_eq!(targets, [ids[0], ids[2]]);
    assert_eq!(ordered_extents(meta, &ids), [(96, 48), (48, 96), (96, 48)]);
    let single = Pages::new(&[&b])?.encode(Format::avif())?;
    let group = payload(
        payload(&payload(&single, *b"meta")[4..], *b"grpl"),
        *b"slid",
    );
    assert_eq!(word(&group[8..]), 1);
    Ok(())
}

fn samples() -> PixelBuffer {
    let bytes = (0..65 * 33)
        .flat_map(|i| {
            let red = if i % 2 == 0 { 255 } else { 0 };
            [red, 0, 255 - red, [0, 64, 128, 255][i % 4]]
        })
        .collect();
    PixelBuffer::new(bytes, 65, 33, PixelFormat::Rgba8, RowOrder::TopDown, None)
}

#[test]
fn timed_avif_uses_real_color_and_alpha_tracks_and_exact_durations() -> Result<()> {
    let format = Format::from(AvifOptions::default().lossless(true));
    let frames = [samples(), samples()];
    let durations =
        [Duration::from_millis(200), Duration::from_millis(350)].map(FrameDuration::from);
    for (loop_count, total) in [(1, 550), (3, 1650), (0, u64::MAX)] {
        let bytes = avif(
            &frames,
            &format,
            Mode::Timed {
                durations: &durations,
                loop_count,
            },
        )?;
        assert_eq!(&payload(&bytes, *b"ftyp")[..4], *b"avis");
        let movie = payload(&bytes, *b"moov");
        let header = payload(movie, *b"mvhd");
        assert_eq!(word(&header[20..]), 1000);
        assert_eq!(
            u64::from_be_bytes(header[24..32].try_into().unwrap()),
            total
        );
        assert_eq!(boxes(movie, *b"trak").count(), 2);
        for track in boxes(movie, *b"trak") {
            let edits = payload(payload(track, *b"edts"), *b"elst");
            assert_eq!(edits[3], u8::from(loop_count != 1));
            let table = payload(payload(payload(track, *b"mdia"), *b"minf"), *b"stbl");
            let times = payload(table, *b"stts")[4..]
                .chunks_exact(4)
                .map(word)
                .collect::<Vec<_>>();
            assert_eq!(times, [2, 1, 200, 1, 350]);
        }
    }
    let exact = Timing::new(
        &[
            FrameDuration::from_ratio(1, 30)?,
            FrameDuration::from_ratio(1001, 30000)?,
        ],
        1,
    )?;
    assert_eq!((exact.timescale, exact.ticks), (30000, vec![1000, 1001]));
    let one = avif(
        &frames[..1],
        &format,
        Mode::Timed {
            durations: &[Duration::from_nanos(1).into()],
            loop_count: 1,
        },
    )?;
    assert_eq!(
        word(&payload(payload(&one, *b"moov"), *b"mvhd")[20..]),
        1_000_000_000
    );
    assert!(Timing::new(
        &[
            Duration::from_nanos(1).into(),
            Duration::from_secs(5).into()
        ],
        1
    )
    .is_err());
    assert!(Timing::new(&[FrameDuration::ZERO], 1).is_err());
    assert!(Timing::new(&durations, u32::MAX).is_err());
    let long = Timing::new(&[Duration::from_secs(4_000_000).into(); 3], 2_000_000_000)?;
    assert_eq!(long.timescale, 1);
    assert_eq!(long.ticks, [4_000_000; 3]);
    Ok(())
}

#[test]
fn recipe_round_trips_and_rejects_incompatible_settings() -> Result<()> {
    for format in [
        Format::avif(),
        Format::jp2(),
        Format::jp2().sizing(PngSizing::Dpi(147.5)),
        Format::from(
            AvifOptions::default()
                .speed(4)
                .chroma(AvifChroma::Yuv422)
                .quality(85)
                .pasp(3, 4)
                .full_range(false)
                .alpha(false)
                .icc(profile())
                .xmp("<x/>")
                .exif(Format::avif().avif_exif(72.)?),
        ),
        Format::from(
            Jp2Options::lossy_ratio(12.5)?
                .icc(profile())
                .sizing(PngSizing::Width(12)),
        ),
    ] {
        let mut item = Item::Value(format.encode());
        assert_eq!(Format::decode(&item, None)?, format);
        item.as_table_like_mut().unwrap().remove("device");
        let inferred = Format::from_path(format!("plot{}", format.suffix().to_uppercase()))?;
        assert_eq!(Format::decode(&item, Some(inferred))?, format);
    }
    for text in [
        "device='avif'\nlossless=true\nquality=100",
        "device='avif'\nlossless=true\nchroma='400'",
        "device='avif'\nlossless=true\nfull_range=false",
        "device='avif'\nquality=101",
        "device='avif'\nspeed=11",
        "device='avif'\nprimary=0",
        "device='avif'\npasp=[1,0]",
        "device='avif'\nexif='???'",
        "device='avif'\nxmp='<'",
        "device='jp2'\nlossless=false",
        "device='jp2'\nlossless=true\nratio=10",
        "device='jp2'\ndpi=96\nscale=1",
        "device='jp2'\nquality=5",
        "device='jp2'\nicc='AAAA'",
        "device='png'\nchroma='420'",
    ] {
        assert!(
            Format::decode(text.parse::<DocumentMut>().unwrap().as_item(), None).is_err(),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn native_error_and_post_encode_cancellation_allow_retry() -> Result<()> {
    use crate::output::format::Jp2;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let pixels = samples();
    // Deliberately bypass the public ICC check to exercise the C diagnostic.
    let error = ffi::jp2(&pixels, Jp2::DEFAULT, b"bad profile").unwrap_err();
    assert!(error.to_string().contains("RGB ICC profile"));
    let calls = AtomicUsize::new(0);
    let op = OperationOptions::default().with_interrupt_check(move |_| {
        // Operation entry, then the two sides of the synchronous native call.
        if calls.fetch_add(1, Ordering::Relaxed) == 2 {
            return Err(Error::Cancelled);
        }
        Ok(())
    });
    let encode = || ffi::jp2(&pixels, Jp2::DEFAULT, &[]);
    assert!(matches!(
        crate::operation::run(&op, encode),
        Err(Error::Cancelled)
    ));
    assert_eq!(payload(&encode()?, *b"jP  "), b"\r\n\x87\n");
    Ok(())
}

#[test]
fn invalid_settings_are_reported_before_layout() -> Result<()> {
    let invalid = crate::Canvas::grid(1, 1)?.size(0, 0);
    let book = Pages::new(&[&invalid])?;
    let error = book
        .encode(AvifCollectionOptions::default().primary(1))
        .unwrap_err();
    assert!(error.to_string().contains("primary"));
    let error = book
        .bookmark(0, "title")?
        .encode(Format::avif())
        .unwrap_err();
    assert!(error.to_string().contains("bookmarks"));
    let error = invalid
        .encode(AvifOptions::default().speed(11))
        .unwrap_err();
    assert!(error.to_string().contains("speed"));
    let error = invalid
        .encode(Jp2Options::lossless().icc(vec![0; 128]))
        .unwrap_err();
    assert!(error.to_string().contains("ICC"));
    Ok(())
}

#[test]
fn preflight_and_cancellation_leave_destinations_untouched() -> Result<()> {
    let out = Drawing::new().size(32, 16).render()?;
    let pages = Pages::new(&[&out, &out, &out])?;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.avif");
    fs::write(&path, b"unchanged").unwrap();
    assert!(pages
        .avif_with_options(&path, AvifCollectionOptions::default().primary(3))
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), b"unchanged");
    let mut writer = Vec::new();
    assert!(pages
        .clone()
        .bookmark(0, "title")?
        .write_to(&mut writer, Format::avif())
        .is_err());
    assert!(pages.write_to(&mut writer, Format::jp2()).is_err());
    assert!(out
        .write_to(&mut writer, AvifCollectionOptions::default())
        .is_err());
    for format in [
        Format::from(AvifOptions::default().transparent(true).alpha(false)),
        Format::from(Jp2Options::lossless().transparent(true).alpha(false)),
        Format::from(
            AvifOptions::default()
                .exif(Format::avif().avif_exif(72.)?)
                .sizing(PngSizing::Dpi(96.)),
        ),
        Format::from(AvifOptions::default().exif(vec![0; 10])),
        Format::from(
            AvifOptions::default()
                .lossless(true)
                .chroma(AvifChroma::Yuv420),
        ),
    ] {
        assert!(out.write_to(&mut writer, format).is_err());
    }
    for ratio in [1., 0., f32::INFINITY, f32::NAN] {
        assert!(Jp2Options::lossy_ratio(ratio).is_err());
    }
    for len in [3, 5] {
        let bad = PixelBuffer::new(
            vec![0; len],
            1,
            1,
            PixelFormat::Rgba8,
            RowOrder::TopDown,
            None,
        );
        assert!(ffi::jp2(&bad, crate::output::format::Jp2::DEFAULT, &[]).is_err());
        assert!(avif(&[bad], &Format::avif(), Mode::Still).is_err());
    }
    let token = CancelToken::new();
    let op = OperationOptions::default()
        .cancellation(token.clone())
        .with_interrupt_check(move |_| {
            token.cancel();
            Ok(())
        });
    assert!(matches!(
        pages.write_to_with_operation(&mut writer, Format::avif(), &op),
        Err(Error::Cancelled)
    ));
    assert!(writer.is_empty());
    pages.write_to(&mut writer, AvifCollectionOptions::default().primary(2))?;
    assert!(!writer.is_empty());
    Ok(())
}
