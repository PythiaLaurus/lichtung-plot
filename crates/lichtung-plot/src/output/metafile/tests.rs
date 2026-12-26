//! Device limits that would silently change a drawing or corrupt its destination.
use crate::{
    coordinates::Transform2D,
    output::{Format, Graphics},
    recipe::codec::Codec,
    style::Stroke,
    Color, Drawing, Element, Result,
};
use emfsdk::{emf::EmfRecordData as Emr, Metafile};

#[test]
fn emf_fractional_miter_is_outlined_instead_of_rounded_to_a_native_pen() -> Result<()> {
    let border = Element::rect(8., 8., 48., 32.)?
        .transform(Transform2D::figure_px())
        .no_fill()
        .stroke(Stroke::new(Color::rgb(20, 20, 20), 2.)?.miter_limit(1.5)?);
    let bytes = Drawing::new().size(64, 48).add(border)?.encode(
        Format::emf()
            .graphics(Graphics::VectorOnly)
            .transparent(true),
    )?;
    let Metafile::Emf(file) = Metafile::from_bytes_strict(&bytes).unwrap() else {
        panic!("expected EMF");
    };
    let records = file
        .records
        .iter()
        .map(|r| r.parse_data().unwrap())
        .collect::<Vec<_>>();
    assert!(!records.iter().any(|r| matches!(r, Emr::ExtCreatePen(_))));
    assert!(records.iter().any(|r| matches!(r, Emr::FillPath(_))));
    Ok(())
}

#[test]
fn wmf_rejects_a_page_beyond_its_signed_grid_before_writing() -> Result<()> {
    // 2185 CSS px at 1440 units per inch take 32775 WMF units.
    let sheet = Drawing::new().size(2185, 96).render()?;
    let mut bytes = b"prefix".to_vec();
    let err = sheet.write_to(&mut bytes, Format::wmf()).unwrap_err();
    assert!(err.to_string().contains("units_per_inch"), "{err}");
    assert_eq!(bytes, b"prefix");
    // At 480 units per inch the same page spans 10925 units.
    let compact = sheet.encode(crate::output::WmfOptions::default().units_per_inch(480))?;
    assert_eq!(
        i16::from_le_bytes(compact[10..12].try_into().unwrap()),
        10925
    );
    assert_eq!(u16::from_le_bytes(compact[14..16].try_into().unwrap()), 480);
    Ok(())
}

#[test]
fn inferred_emf_rejects_a_wmf_resolution_setting() {
    let item = "units_per_inch=480"
        .parse::<toml_edit::DocumentMut>()
        .unwrap();
    assert!(Format::decode(item.as_item(), Some(Format::emf())).is_err());
}
