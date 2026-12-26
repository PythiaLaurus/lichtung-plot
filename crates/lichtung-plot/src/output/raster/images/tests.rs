//! Inspect only the container fields needed to distinguish the encoded result.
use super::{avif, ffi, FrameDuration, Mode};
use crate::{
    output::{
        AvifCollectionOptions, AvifOptions, Format, Jp2Options, Pages, PixelBuffer, PixelFormat,
        RowOrder,
    },
    Drawing, Result,
};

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

#[test]
fn lossless_avif_does_not_subsample_the_color_plane() -> Result<()> {
    let bytes = Drawing::new()
        .size(3, 3)
        .encode(AvifOptions::default().lossless(true).alpha(false))?;
    // AV1 monochrome, chroma_subsampling_x and chroma_subsampling_y.
    assert_eq!(payload(properties(&bytes), *b"av1C")[2] & 0x1c, 0);
    Ok(())
}

#[test]
fn jp2_marks_straight_alpha_as_opacity_for_the_whole_image() -> Result<()> {
    let bytes = Drawing::new()
        .size(2, 1)
        .encode(Jp2Options::lossless().transparent(true))?;
    let channels = payload(payload(&bytes, *b"jp2h"), *b"cdef");
    let count = usize::from(u16::from_be_bytes(channels[..2].try_into().unwrap()));
    assert_eq!(channels.len(), 2 + 6 * count);
    // Channel 3, type 1 (straight opacity), association 0 (whole image).
    assert!(channels[2..]
        .chunks_exact(6)
        .any(|field| field == [0, 3, 0, 1, 0, 0]));
    Ok(())
}

#[test]
fn avif_cover_can_select_a_repeated_page() -> Result<()> {
    let page = Drawing::new().size(2, 2).render()?;
    let pages = Pages::new(&[&page, &page])?;
    let bytes = pages.encode(AvifCollectionOptions::default().primary(1))?;
    let meta = &payload(&bytes, *b"meta")[4..];
    let group = payload(payload(meta, *b"grpl"), *b"slid");
    let primary = u16::from_be_bytes(payload(meta, *b"pitm")[4..].try_into().unwrap());
    assert_eq!(word(&group[8..]), 2);
    assert_ne!(word(&group[12..]), word(&group[16..]));
    assert_eq!(u32::from(primary), word(&group[16..]));
    Ok(())
}

#[test]
fn avif_track_does_not_round_distinct_holds_to_the_same_millisecond() -> Result<()> {
    let pixel = PixelBuffer::new(
        vec![0; 4],
        1,
        1,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    );
    let bytes = avif(
        &[pixel.clone(), pixel],
        &Format::avif(),
        Mode::Timed {
            durations: &[
                FrameDuration::from_ratio(1, 30)?,
                FrameDuration::from_ratio(1001, 30000)?,
            ],
            loop_count: 1,
        },
    )?;
    let track = boxes(payload(&bytes, *b"moov"), *b"trak").next().unwrap();
    let media = payload(track, *b"mdia");
    let table = payload(payload(media, *b"minf"), *b"stbl");
    let times = payload(table, *b"stts");
    let rate = word(&payload(media, *b"mdhd")[20..]);
    // Both entries must be reachable, and each hold applies to one frame.
    assert_eq!(word(&times[4..]), 2);
    assert_eq!([word(&times[8..]), word(&times[16..])], [1, 1]);
    assert!(rate > 0);
    assert_eq!(u64::from(word(&times[12..])) * 30, u64::from(rate));
    assert_eq!(
        u64::from(word(&times[20..])) * 30000,
        u64::from(rate) * 1001
    );
    Ok(())
}

#[test]
fn jp2_rejects_a_short_rgba_row_before_passing_it_to_native_code() {
    let short = PixelBuffer::new(
        vec![0; 3],
        1,
        1,
        PixelFormat::Rgba8,
        RowOrder::TopDown,
        None,
    );
    assert!(ffi::jp2(&short, crate::output::format::Jp2::DEFAULT, &[]).is_err());
}
