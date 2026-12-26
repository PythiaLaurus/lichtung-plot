use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use lichtung_plot_polars as pl;
use pl::{
    data::{BindingSelector, DataRole, ExactInteger, MemberAddress, PanelData, RawKey},
    layout::{FacetCell, FacetKey, FacetVars, PanelPath},
    AdapterError, Plot,
};
use polars_core::prelude::*;

static SEEN: AtomicUsize = AtomicUsize::new(0);

#[test]
fn map_grid_binds_chunked_fields_direct_series_members_and_rejects_errors_before_draw(
) -> Result<(), AdapterError> {
    let mut z = Series::new("z".into(), [Some(i64::MIN), Some(i64::MAX)]);
    z.append(&Series::new("z".into(), [None::<i64>])).unwrap();
    let mut v = Series::new("v".into(), [0., 2.]);
    v.append(&Series::new("v".into(), [8.])).unwrap();
    assert_eq!((z.n_chunks(), v.n_chunks()), (2, 2));
    let frame = DataFrame::new_infer_height(vec![
        Series::new("t".into(), [1., 2., 3.]).into_column(),
        Series::new("a".into(), [Some("x"), None, Some("y")]).into_column(),
        Series::new("f".into(), [Some(true), None, Some(false)]).into_column(),
        z.clone().into_column(),
        Series::new("d".into(), [10_u64, 11, 12]).into_column(),
        Series::new("r".into(), ["N", "N", "S"]).into_column(),
        Series::new("p".into(), ["A", "A", "B"]).into_column(),
        Series::new("c".into(), ["dry", "dry", "wet"]).into_column(),
        Series::new("h".into(), ["am", "am", "pm"]).into_column(),
    ])
    .unwrap();
    let rows = FacetVars::nested(["r", "p"])?;
    let cols = FacetVars::nested(["c", "h"])?;
    let draw = pl::PanelDraw::function(|p: &PanelData| {
        let (time, val) = (p.numeric("time")?, p.numeric("value")?);
        let tr = p.category("treatment")?;
        let ok = p.boolean("ok")?;
        let id = p.id("id")?;
        let rows = p.source_rows().unwrap();
        let batch = time.get_source().reference();
        let info = id.get_source();
        for s in [tr.get_source(), ok.get_source(), info, rows.get_source()] {
            assert_eq!(s.reference(), batch);
        }
        assert!(val.get_source().reference() != batch && val.get_source().selector().is_none());
        let key = info.selector().and_then(BindingSelector::get_key);
        assert_eq!(key, Some(&RawKey::from("z")));
        assert_eq!((id.name(), p.key("id")?), ("z", RawKey::from("z")));
        for (local, &slot) in p.slots().iter().enumerate() {
            let expected = [Some(i64::MIN), Some(i64::MAX), None][slot].map(ExactInteger::from);
            assert_eq!(id.get(local), Some(expected.as_ref()));
        }
        let slot = p.slots()[0];
        let linked = p.values("id")?.members(MemberAddress::Slot(0))?.unwrap();
        let linked_member = &linked.entries()[0].members().unwrap()[0];
        assert_eq!(linked_member.address(), &MemberAddress::Slot(slot));
        Ok(Plot::scatter(time, val))
    })
    .numeric("time", "t")
    .numeric("value", &v)
    .category("treatment", "a")
    .boolean("ok", "f")
    .id("id", "z")
    .source_rows("d");
    let plots = pl::Faceted::map_grid(&frame, rows, cols, draw)?;
    let key = PanelPath::root().facet(FacetCell::grid(
        FacetKey::nested([FacetKey::raw("S"), FacetKey::raw("B")])?,
        FacetKey::nested([FacetKey::raw("wet"), FacetKey::raw("pm")])?,
    ));
    let y = plots.get_panel(&key)?.data(DataRole::Y)?;
    let members = y.members(MemberAddress::RowId(12))?.unwrap();
    let entry = &members.entries()[0];
    let m = &entry.members().unwrap()[0];
    assert_eq!(entry.field_key(), Some(&RawKey::from("v")));
    assert_eq!(m.address(), &MemberAddress::Slot(2));
    assert_eq!(m.row_id(), Some(12));
    let empty = pl::PanelDraw::function(|p: &PanelData| {
        let mask = match p.slots() {
            [0, 1] => 1,
            [2] => 2,
            other => panic!("unexpected panel slots: {other:?}"),
        };
        SEEN.fetch_or(mask, Relaxed);
        let axis = |name| pl::NumericValues::new(name, [0.; 3]);
        Ok(Plot::scatter(axis("x"), axis("y")))
    });
    let _bare = pl::Faceted::map_grid(&frame, "r", "c", empty)?;
    assert_eq!(SEEN.swap(0, Relaxed), 3);
    let make = || {
        pl::PanelDraw::function(|p: &PanelData| {
            SEEN.store(1, Relaxed);
            Ok(Plot::scatter(p.numeric("t")?, p.numeric("t")?))
        })
        .numeric("t", "t")
    };
    let duplicate = make().source_rows("d").source_rows("d");
    assert!(pl::Faceted::map_grid(&frame, "r", "c", duplicate).is_err());
    assert!(pl::Faceted::map_grid(&frame, "r", "c", make().numeric("v", "missing")).is_err());
    let short = Series::new("v".into(), [1., 2.]);
    assert!(pl::Faceted::map_grid(&frame, "r", "c", make().numeric("v", &short)).is_err());
    let short_row = Series::new("r".into(), ["N", "S"]);
    assert!(pl::Faceted::map_grid(&frame, &short_row, "c", make()).is_err());
    assert_eq!(SEEN.load(Relaxed), 0);
    Ok(())
}
