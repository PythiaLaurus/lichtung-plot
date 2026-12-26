use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use lichtung_plot_ndarray as nd;
use ndarray::{array, s};

use nd::{
    binding::{ArraySource, ColumnProjection},
    data::{BindingSelector, DataRole, ExactInteger, MemberAddress, PanelData, RawKey},
    layout::{FacetCell, FacetKey, FacetVars, PanelPath},
    AdapterError, NumericValues, Plot,
};

type Field<'a> = (usize, &'a dyn ArraySource);
static SEEN: AtomicUsize = AtomicUsize::new(0);

#[test]
fn map_grid_binds_reversed_views_roles_members_and_empty_draws() -> Result<(), AdapterError> {
    let td = array![[3.], [2.], [1.]];
    let vd = array![[0.], [2.], [8.]];
    let ad = array![[Some("x")], [None], [Some("y")]];
    let fd = array![[Some(true)], [None], [Some(false)]];
    let zd = array![[None], [Some(i64::MAX)], [Some(i64::MIN)]];
    let dd = array![[10usize], [11], [12]];
    let (tv, zv) = (td.slice(s![..;-1, ..]), zd.slice(s![..;-1, ..]));
    let (av, fv, dv, vv) = (ad.view(), fd.view(), dd.view(), vd.view());
    let fields: [Field; 6] = [(0, &dv), (1, &av), (2, &tv), (3, &fv), (4, &vv), (5, &zv)];
    let identities = [(0, "d"), (1, "a"), (2, "t"), (3, "f"), (4, "v"), (5, "z")];
    let source = ColumnProjection::new((3, 6), &fields)?.with_identities(&identities)?;
    let rr = array!["S", "N", "N"];
    let sr = array!["B", "A", "A"];
    let cr = array!["wet", "dry", "dry"];
    let hr = array!["pm", "am", "am"];
    let rows = FacetVars::nested([rr.slice(s![..;-1]), sr.slice(s![..;-1])])?;
    let cols = FacetVars::nested([cr.slice(s![..;-1]), hr.slice(s![..;-1])])?;
    let draw = nd::PanelDraw::function(|panel: &PanelData| {
        let (time, val) = (panel.numeric("time")?, panel.numeric("value")?);
        let tr = panel.category("treatment")?;
        let ok = panel.boolean("ok")?;
        let id = panel.id("id")?;
        let rows = panel.source_rows().unwrap();
        let batch = time.get_source().reference();
        let info = id.get_source();
        assert_eq!(val.get_source().reference(), batch);
        assert_eq!(tr.get_source().reference(), batch);
        assert_eq!(ok.get_source().reference(), batch);
        assert_eq!(info.reference(), batch);
        assert_eq!(rows.get_source().reference(), batch);
        assert_eq!(info.selector(), Some(&BindingSelector::Index(5)));
        assert_eq!((id.name(), panel.key("id")?), ("z", RawKey::from("z")));
        for (local, &slot) in panel.slots().iter().enumerate() {
            let expected = [Some(i64::MIN), Some(i64::MAX), None][slot].map(ExactInteger::from);
            assert_eq!(id.get(local), Some(expected.as_ref()));
        }
        let slot = panel.slots()[0];
        let value = panel.values("id")?;
        let linked = value.members(MemberAddress::Slot(0))?.unwrap();
        let linked_member = &linked.entries()[0].members().unwrap()[0];
        assert_eq!(linked_member.address(), &MemberAddress::Slot(slot));
        Ok(Plot::scatter(time, val))
    })
    .numeric("time", 2usize)
    .numeric("value", 4usize)
    .category("treatment", 1usize)
    .boolean("ok", 3usize)
    .id("id", 5usize)
    .source_rows(0usize);
    let plots = nd::Faceted::map_grid(source, rows, cols, draw)?;
    let cell = PanelPath::root().facet(FacetCell::grid(
        FacetKey::nested([FacetKey::raw("S"), FacetKey::raw("B")])?,
        FacetKey::nested([FacetKey::raw("wet"), FacetKey::raw("pm")])?,
    ));
    let y = plots.get_panel(&cell)?.data(DataRole::Y)?;
    let members = y.members(MemberAddress::RowId(12))?.unwrap();
    let entry = &members.entries()[0];
    let member = &entry.members().unwrap()[0];
    assert_eq!(entry.field_key(), Some(&RawKey::from("v")));
    assert_eq!(member.address(), &MemberAddress::Slot(2));
    assert_eq!(member.row_id(), Some(12));
    let (rv, cv) = (rr.slice(s![..;-1]), cr.slice(s![..;-1]));
    let empty = nd::PanelDraw::function(|panel: &PanelData| {
        let mask = match panel.slots() {
            [0, 1] => 1,
            [2] => 2,
            other => panic!("unexpected panel slots: {other:?}"),
        };
        SEEN.fetch_or(mask, Relaxed);
        let axis = |name| NumericValues::new(name, [0.; 3]);
        Ok(Plot::scatter(axis("x"), axis("y")))
    });
    let _bare = nd::Faceted::map_grid(tv, rv, cv, empty)?;
    assert_eq!(SEEN.swap(0, Relaxed), 3);
    let make = || {
        nd::PanelDraw::function(|panel: &PanelData| {
            SEEN.store(1, Relaxed);
            Ok(Plot::scatter(panel.numeric("t")?, panel.numeric("t")?))
        })
        .numeric("t", 0usize)
    };
    let (ids, short) = (array![10usize, 11, 12], array![1., 2.]);
    let duplicate = make().source_rows(ids.view()).source_rows(ids.view());
    assert!(nd::Faceted::map_grid(tv, rv, cv, duplicate).is_err());
    assert!(nd::Faceted::map_grid(tv, rv, cv, make().numeric("v", 5usize)).is_err());
    assert!(nd::Faceted::map_grid(tv, rv, cv, make().numeric("v", short.view())).is_err());
    assert!(nd::Faceted::map_grid(tv, rv.slice(s![..2]), cv, make()).is_err());
    assert_eq!(SEEN.load(Relaxed), 0);
    Ok(())
}
