"""Python-binding semantic regression tests for callback GC/revocation/cancellation,
PyO3 element edit key/side mapping, raw-key and dataframe/array extraction,
1ns temporal picking, detached snapshots, and CLI recipe rebinding.
"""

from __future__ import annotations

import pathlib

import polars as pl
import pytest

import lichtung_plot as lp
from lichtung_plot import Element, Layer
from lichtung_plot.composition import Placement
from lichtung_plot.coordinates import AxisScale
from lichtung_plot.elements import ElementRole, ElementSide, LayerSlot
from lichtung_plot.layout import PanelPath
from lichtung_plot.scales import ScaleChannel, ScaleRef, SizeScale


def _svg(obj: object) -> bytes:
    return obj.render().encode("svg")  # type: ignore[attr-defined]


def _recipe_toml(rec: lp.recipe.Recipe, tmp_path: pathlib.Path, name: str = "r.toml") -> str:
    path = tmp_path / name
    rec.write(path)
    return path.read_text(encoding="utf-8")


def test_boxplot_independent_whisker_sides_geometry_width_and_frozen_extraction() -> None:
    p = lp.boxplot(
        category=["A", "A", "A", "B", "B", "B"], value=[1.0, 2.0, 3.0, 4.0, 5.0, 100.0]
    ).size(420, 300)
    prim = p.element_ref(LayerSlot.PRIMARY)
    kids = p.elements(parent=prim)
    wl = next(k for k in kids if k.role == ElementRole.WHISKER and k.side == ElementSide.LOWER)
    wu = next(k for k in kids if k.role == ElementRole.WHISKER and k.side == ElementSide.UPPER)
    body = next(k for k in kids if k.role == ElementRole.BOX_BODY)

    # Edit lower whisker and box body via PyO3 dedicated keys without cross-writing upper whisker.
    p.edit_elements(wl, line_width=8.5)
    p.edit_elements(body, body_width=0.92)
    assert p.element_properties(wl).line_width == pytest.approx(8.5)
    assert p.element_properties(wu).line_width is None
    assert p.element_properties(body).body_width == pytest.approx(0.92)

    # Width fields stay independent across PyO3 key mapping (body_width != bar_width).
    with pytest.raises(lp.DataError):
        p.edit_elements(body, bar_width=0.5)
    with pytest.raises(lp.DataError):
        _ = p.element_properties(body).bar_width
    assert p.element_properties(body).body_width == pytest.approx(0.92)

    # Single frozen render observes side isolation (lower widened vs upper untouched)
    # and widened box body geometry relative to the untouched whisker span.
    out = p.render()
    drawn_wl = out.drawn_element(wl)
    drawn_wu = out.drawn_element(wu)
    drawn_body = out.drawn_element(body)
    assert drawn_wl.ink_bounds is not None
    assert drawn_wu.ink_bounds is not None
    assert drawn_body.ink_bounds is not None
    assert drawn_wl.ink_bounds.width > drawn_wu.ink_bounds.width + 5.0
    assert drawn_body.ink_bounds.width > 1.8 * drawn_wu.ink_bounds.width

    # Clearing with None resets only the targeted controller field.
    p.edit_elements(wl, line_width=None)
    assert p.element_properties(wl).line_width is None
    assert p.element_properties(body).body_width == pytest.approx(0.92)
    p.edit_elements(body, body_width=None)
    assert p.element_properties(body).body_width is None

    # Complementary bar_width check: bar accepts bar_width, rejects body_width, and clears via None.
    bar = lp.bar(category=["A", "B"], estimate=[2.0, 4.0])
    bar_ref = bar.elements(parent=bar.element_ref(LayerSlot.PRIMARY), role=ElementRole.BAR)[0]
    bar.edit_elements(bar_ref, bar_width=0.35)
    assert bar.element_properties(bar_ref).bar_width == pytest.approx(0.35)
    with pytest.raises(lp.DataError):
        bar.edit_elements(bar_ref, body_width=0.35)
    with pytest.raises(lp.DataError):
        _ = bar.element_properties(bar_ref).body_width
    bar.edit_elements(bar_ref, bar_width=None)
    assert bar.element_properties(bar_ref).bar_width is None


def test_python_callback_gc_reentrancy_revocation_and_root_retention(
    tmp_path: pathlib.Path,
) -> None:
    import gc
    import weakref

    from lichtung_plot.coordinates import Coordinates, Domain2D
    from lichtung_plot.scales import Normalization

    # 1. Normalization.function GC cycle collection + exact exception + PyBool rejection
    class _NormBoom(RuntimeError):
        pass

    norm_ref: weakref.ReferenceType[object]
    holder: dict[str, object] = {}

    def _build_cycle() -> weakref.ReferenceType[object]:
        box: list[object] = []

        def fwd(v: float) -> float:
            _ = box
            return v * 2.0

        def inv(v: float) -> float:
            _ = box
            return v * 0.5

        n = Normalization.function(fwd, inv)
        box.append(n)
        return weakref.ref(n)

    norm_ref = _build_cycle()
    gc.collect()
    gc.collect()
    assert norm_ref() is None, "Normalization.function self-referential cycle leaked"
    del holder

    bad_exc = Normalization.function(
        lambda v: (_ for _ in ()).throw(_NormBoom("boom")),
        lambda v: v,
    )
    with pytest.raises(_NormBoom, match="boom"):
        bad_exc.forward(1.0)

    bad_bool = Normalization.function(lambda v: True, lambda v: v)  # type: ignore[arg-type,return-value]
    with pytest.raises(TypeError):
        bad_bool.forward(1.0)

    dom = Domain2D.rect((-10.0, 10.0), (-10.0, 10.0))
    bad_coord = Coordinates.curvilinear(
        domain=dom,
        forward=lambda x, y: (True, y),  # type: ignore[arg-type,return-value]
        inverse=lambda u, v: (u, v),
    )
    with pytest.raises(TypeError):
        bad_coord.forward(1.0, 2.0)

    # 2. CustomElementContext revocation after callback return
    leaked_ctx: list[object] = []

    def _capture_ctx(ctx: object) -> list[Element]:
        leaked_ctx.append(ctx)
        assert ctx.text == ("lbl",)  # type: ignore[attr-defined]
        return [Element.point()]

    p_ctx = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).size(320, 240)
    p_ctx.add(
        Layer(
            Element.custom(per="row", build=_capture_ctx),
            x=[0.5],
            y=[0.5],
            text=["lbl"],
        )
    )
    p_ctx.render()
    assert len(leaked_ctx) == 1
    with pytest.raises(RuntimeError):
        _ = leaked_ctx[0].x  # type: ignore[attr-defined]
    with pytest.raises(RuntimeError):
        _ = leaked_ctx[0].text  # type: ignore[attr-defined]

    # 3. apply_style retains x_scale, curvilinear coordinates, and custom added_layers
    p_styled = (
        lp.scatter(x=[1.0, 2.0, 3.0], y=[1.0, 4.0, 9.0])
        .x_scale(AxisScale.function(lambda v: v * 2.0, lambda v: v * 0.5))
        .coordinates(
            Coordinates.curvilinear(
                domain=dom,
                forward=lambda x, y: (x + 0.1 * y, y),
                inverse=lambda u, v: (u - 0.1 * v, v),
            )
        )
        .add(
            Layer(
                Element.custom(per="row", build=lambda ctx: Element.point()),
                x=[1.5],
                y=[2.0],
            )
        )
        .size(360, 260)
    )
    style_rec = lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]).get_recipe(scope="style")
    p_styled.apply_style(style_rec)
    gc.collect()
    assert len(p_styled.render().encode("svg")) > 100

    # Canvas.apply_style retains placed plot custom callbacks
    canvas_style_rec = (
        lp.Canvas.grid(1, 1)
        .panel(0, 0, lp.scatter(x=[0.0, 1.0], y=[0.0, 1.0]))
        .get_recipe(scope="style")
    )
    c = lp.Canvas.grid(1, 1).panel(0, 0, p_styled).size(400, 300)
    del p_styled
    gc.collect()
    c.apply_style(canvas_style_rec)
    gc.collect()
    assert len(c.render().encode("svg")) > 100

    # 4. PickFrame & Output (including save_with) retain curvilinear projection after dropping Plot
    def _make_pick_and_saved() -> tuple[object, lp.Output, lp.Output]:
        def _fwd(x: float, y: float) -> tuple[float, float]:
            return (x + 0.25 * y, y)

        def _inv(u: float, v: float) -> tuple[float, float]:
            return (u - 0.25 * v, v)

        pl_tmp = (
            lp.scatter(x=[0.0, 2.0], y=[0.0, 4.0])
            .coordinates(Coordinates.curvilinear(domain=dom, forward=_fwd, inverse=_inv))
            .size(360, 260)
        )
        pf = pl_tmp.render_for_picking()
        out = pl_tmp.render()
        saved = pl_tmp.save_with(tmp_path / "saved_proj.svg", "svg")
        return pf, out, saved

    pick_frame, out_only, saved_out = _make_pick_and_saved()
    gc.collect()
    gc.collect()
    pt = pick_frame.project(1.0, 2.0)
    assert pt is not None
    inv_res = pick_frame.unproject(pt[0], pt[1])
    assert inv_res.kind == "unique" and inv_res.point == pytest.approx((1.0, 2.0))
    comp1 = out_only.compose(
        [Placement(Element.point(x=1.0, y=2.0), box=(0, 0, 360, 260), projection_from=PanelPath.root())]
    )
    comp2 = saved_out.compose(
        [Placement(Element.point(x=1.0, y=2.0), box=(0, 0, 360, 260), projection_from=PanelPath.root())]
    )
    assert comp1.width > 0.0 and comp2.width > 0.0


def test_drawn_selector_submembers_layer_bindings_and_color_recipe_roundtrip() -> None:
    import datetime as dt
    import math

    from lichtung_plot.elements import DrawnSelector
    from lichtung_plot.scales import WidthScale

    # 1. DrawnSelector validation & sub-member selection on Output and Composite
    with pytest.raises(ValueError):
        DrawnSelector()
    with pytest.raises(ValueError):
        DrawnSelector(row_id=0, row_slot=0)

    df = pl.DataFrame({"x": [1.0, 2.0, 3.0], "y": [2.0, 5.0, 3.0], "w": [4.0, 8.0, 12.0]})
    p = (
        lp.scatter(df, x="x", y="y")
        .source_rows([100, 200, 300])
        .point_size("w", SizeScale.area(3.0, 10.0))
        .size(420, 320)
    )
    layer = Layer(
        Element.point().name("dot"),
        x=[1.5, 2.5],
        y=[3.5, 4.5],
        source_rows=[10, 20],
        name="authored_pts",
    )
    assert layer.set_elements([Element.point().name("dot")]) is layer
    p.add(layer)
    out = p.render()
    prim = p.element_ref(LayerSlot.PRIMARY)
    pt_ref = p.elements(parent=prim, role=ElementRole.POINT)[0]
    sub_r0 = out.drawn_element(pt_ref.row_slot(0))
    sub_r1 = out.drawn_element(pt_ref.row_slot(1))
    assert not sub_r0.is_empty and not sub_r1.is_empty
    assert sub_r0.origin != sub_r1.origin
    assert out.drawn_element(pt_ref.row_id(200)).origin == sub_r1.origin

    sel_primary = DrawnSelector(slot="primary", role=ElementRole.POINT, row_id=200)
    assert sel_primary.row_id == 200 and sel_primary.is_non_empty
    got_p = out.select_drawn(sel_primary)
    assert not got_p.is_empty and got_p.origin == sub_r1.origin

    sel_auth = DrawnSelector(slot=0, name="dot", row_id=20)
    got_a = out.select_drawn(sel_auth)
    assert not got_a.is_empty

    comp = out.compose([Placement(Element.rect(0.0, 0.0, 10.0, 10.0), at=(10.0, 10.0))])
    assert comp.select_drawn(sel_auth).origin == got_a.origin

    # Line.line_width resolves column name from source DataFrame
    ln = lp.line(df, x="x", y="y").line_width("w", WidthScale.linear(1.0, 4.0)).size(360, 260)
    assert len(ln.render().encode("svg")) > 100

    # 2. Layer NaN vs None, temporal datetime/date/timedelta, positional int column, negative source_rows
    nan_layer = Layer(Element.point(), x=[1.0, math.nan, None], y=[0.0, 1.0, 2.0])
    x_vals = nan_layer.axis(lp.data.DataRole.X)
    assert len(x_vals) == 3
    assert x_vals.is_valid(0) is True
    assert x_vals.is_valid(1) is True and x_vals.is_valid(2) is False
    # NaN preserved in numeric payload (not silently collapsed to None)
    num_x = x_vals.get_numeric()
    assert num_x is not None and math.isnan(num_x[1]) and num_x[2] is None  # type: ignore[arg-type]

    d_layer = Layer(
        Element.point(),
        x=[dt.date(2026, 1, 1), dt.date(2026, 1, 2)],
        y=[dt.timedelta(seconds=5), dt.timedelta(seconds=10)],
    )
    assert d_layer.axis(lp.data.DataRole.X).get_date() is not None
    assert d_layer.axis(lp.data.DataRole.Y).get_duration() is not None

    dt_layer = Layer(
        Element.point(),
        x=[
            dt.datetime(2026, 1, 1, 0, 0, tzinfo=dt.timezone.utc),
            dt.datetime(2026, 1, 1, 1, 0, tzinfo=dt.timezone.utc),
        ],
        y=[1.0, 2.0],
    )
    assert dt_layer.axis(lp.data.DataRole.X).get_instant() is not None

    pos_layer = Layer(Element.point(), data=[[1.0, 2.0], [3.0, 4.0]], x=0, y=1)
    assert list(pos_layer.axis(lp.data.DataRole.X)) == [1.0, 2.0]
    with pytest.raises((OverflowError, ValueError, TypeError)):
        Layer(Element.point(), x=[1.0], y=[2.0], source_rows=[-1])


def test_native_scientific_overlay_read_add_gc_split_and_member_keys() -> None:
    import gc
    import weakref

    # Detached read_element Layer allows source DataFrame GC AND still splits by its frozen bound column name.
    pd = pytest.importorskip("pandas")
    df = pd.DataFrame(
        {"x": [1.0, 2.0, 1.0, 2.0], "y": [1.0, 2.0, 3.0, 4.0], "grp": ["A", "A", "B", "B"]}
    )
    src = lp.scatter(df, x="x", y="y").hue("grp")
    snap = src.read_element(src.element_ref(LayerSlot.PRIMARY))
    ref_df = weakref.ref(df)
    del df, src
    gc.collect()
    assert ref_df() is None
    faceted_host = (
        lp.scatter(x=[1.0, 2.0, 1.0, 2.0], y=[0.5, 1.5, 2.5, 3.5])
        .facet_column(["A", "A", "B", "B"])
        .size(400, 220)
    )
    faceted_host.add(snap, split="grp", name="split_snap")
    assert _svg(faceted_host)


def _svg_texts(out: lp.Output) -> list[str]:
    from xml.etree import ElementTree as ET

    root = ET.fromstring(out.encode("svg", preserve_text=True))
    return ["".join(n.itertext()) for n in root.iter("{http://www.w3.org/2000/svg}text")]


def _point_records_by_row(frame: lp.PickFrame) -> dict[int, object]:
    return {
        e.source_rows[0]: e
        for e in frame.elements
        if e.role == ElementRole.POINT and e.source_rows and e.ink_bounds is not None
    }


def _bounds_center(rec: object) -> tuple[float, float]:
    b = rec.ink_bounds  # type: ignore[attr-defined]
    return (b.left + b.width * 0.5, b.top + b.height * 0.5)


def test_exact_temporal_overlay_date_duration_secondary_facet_canvas_and_1ns_picking() -> None:
    from lichtung_plot.data import Timestamp, TimeValues

    t0 = 1_800_000_000_000_000_000

    # 1. Host [T, T+100] ns + overlay T+50, T+75 projects at exact 50% / 75% AND picks original Timestamps for overlay too.
    host = (
        lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 100]), y=[1.0, 2.0])
        .source_rows([1, 2])
        .x_limits(Timestamp.from_unix_ns(t0), Timestamp.from_unix_ns(t0 + 100))
        .y_limits(0.0, 5.0)
        .size(850, 640)
        .legend("hidden")
    )
    ov = lp.scatter(x=TimeValues.unix_ns("t", [t0 + 50, t0 + 75]), y=[3.0, 4.0]).source_rows([17, 42])
    frame = host.overlay(ov).render_for_picking()
    recs = _point_records_by_row(frame)
    x0, x1 = _bounds_center(recs[1])[0], _bounds_center(recs[2])[0]
    assert _bounds_center(recs[17])[0] == pytest.approx(x0 + 0.5 * (x1 - x0), abs=0.002)
    assert _bounds_center(recs[42])[0] == pytest.approx(x0 + 0.75 * (x1 - x0), abs=0.002)
    for row, expected_ns in ((1, t0), (17, t0 + 50), (42, t0 + 75)):
        dp = recs[row].data_position  # type: ignore[attr-defined]
        assert dp is not None and isinstance(dp.x.value, Timestamp)
        assert dp.x.value.unix_ns == expected_ns

    # 2. 1 ns window: project / unproject exact inverse and hit_test Hit.data_position.
    p1 = (
        lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 1]), y=[1.0, 2.0])
        .source_rows([1, 2])
        .x_limits(Timestamp.from_unix_ns(t0), Timestamp.from_unix_ns(t0 + 1))
        .y_limits(0.0, 3.0)
        .size(640, 400)
        .legend("hidden")
    )
    f1 = p1.render_for_picking()
    for offset, yv in ((0, 1.0), (1, 2.0)):
        ts = Timestamp.from_unix_ns(t0 + offset)
        px, py = f1.project(ts, yv)
        inv = f1.unproject(px, py)
        assert inv.kind == "unique"
        assert isinstance(inv.point[0], Timestamp) and inv.point[0].unix_ns == t0 + offset
        assert inv.position is not None and inv.position.x.value == ts
        assert inv.point[1] == pytest.approx(yv, abs=1e-4)

    # Interior hit_test returns exact Timestamp in Hit.data_position.
    p_hit = (
        lp.scatter(x=TimeValues.unix_ns("t", [t0, t0 + 1, t0 + 2]), y=[1.0, 2.0, 3.0])
        .source_rows([1, 2, 3])
        .x_limits(Timestamp.from_unix_ns(t0), Timestamp.from_unix_ns(t0 + 2))
        .y_limits(0.0, 4.0)
        .size(640, 400)
        .legend("hidden")
    )
    f_hit = p_hit.render_for_picking()
    ts_mid = Timestamp.from_unix_ns(t0 + 1)
    hpx, hpy = f_hit.project(ts_mid, 2.0)
    hits = f_hit.hit_test(hpx, hpy)
    assert hits and hits[0].data_position is not None
    assert hits[0].data_position.x.value == ts_mid

    # Numeric inverse.point preserves tuple approx compatibility.
    fn = lp.scatter(x=[1.0, 3.0], y=[2.0, 4.0]).size(320, 220).render_for_picking()
    npx, npy = fn.project(2.0, 3.0)
    ninv = fn.unproject(npx, npy)
    assert ninv.kind == "unique" and ninv.point == pytest.approx((2.0, 3.0), abs=1e-6)


def test_raw_key_category_union_collision_isolation_and_four_endpoints(
    tmp_path: pathlib.Path,
) -> None:
    pd = pytest.importorskip("pandas")
    from lichtung_plot.data import DataRole
    from lichtung_plot.formatting import Labels
    from lichtung_plot.recipe import Recipe

    def raw_keys(order: tuple[object, ...]) -> object:
        df = pd.DataFrame({"x": [0.0]})
        for k in order:
            df[k] = [1.0]
        return lp.line(df, x="x", y=lp.cols[order]).data(DataRole.GROUP).value

    # 1. Overlapping + non-overlapping non-string keys across distinct declared orders share exact slot center.
    a, b, c = 7, ("both", 2), 9
    host = lp.bar(category=raw_keys((a, b)), estimate=[2.0, 4.0]).source_rows([1, 2]).size(900, 520)
    other = lp.bar(category=raw_keys((c, b)), estimate=[3.0, 1.0]).source_rows([3, 4])
    comb = host.copy().overlay(other, name="ov")
    frame = comb.render_for_picking()
    txts = _svg_texts(frame.output)
    for k in (a, b, c):
        assert txts.count(str(k)) == 1, f"unexpected tick labels: {txts}"
    assert not any("__lichtung" in t or "lichtung python key" in t.lower() for t in txts)

    # Bar centers for shared tuple ('both', 2) match exactly between host Primary and overlay slot 0,
    # and PickFrame.unproject restores exact original RawKey identities with zero token leaks.
    bar_x: dict[tuple[object, object], float] = {}
    for e in frame.elements:
        if e.role == ElementRole.BAR and e.ink_bounds is not None:
            cx, cy = _bounds_center(e)
            inv_bar = frame.unproject(cx, cy)
            assert inv_bar.kind == "unique"
            bar_x[(e.layer_slot, inv_bar.point[0])] = cx
            if e.member_key is not None:
                assert "__lichtung_python_key_" not in repr(e.member_key)
    assert bar_x[(LayerSlot.PRIMARY, b)] == pytest.approx(bar_x[(0, b)], abs=0.01)
    assert bar_x[(LayerSlot.PRIMARY, a)] < bar_x[(LayerSlot.PRIMARY, b)] < bar_x[(0, c)]
    assert Labels(mode="raw").aliases is None

    # 2. Categorical point_color guide renders original non-string displays without internal tokens.
    k_hue = raw_keys((7, ("both", 2)))
    sc = lp.scatter(x=[1.0, 2.0], y=[1.0, 2.0]).point_color(categories=k_hue).size(500, 320)
    sc_txts = _svg_texts(sc.render())
    assert "7" in sc_txts and "('both', 2)" in sc_txts
    sc_svg = _svg(sc).decode("utf-8")
    assert "__lichtung_python_key_" not in sc_svg and "lichtung python key" not in sc_svg.lower()

    # 3. int 7 vs str "7" collision diagnostic has zero internal tokens and no misleading raw() hint;
    #    disambiguating "7" resolves cleanly.
    h_int = lp.bar(category=raw_keys((7, 9)), estimate=[1.0, 2.0]).size(600, 360)
    o_str = lp.bar(category=["7", "eight"], estimate=[3.0, 4.0])
    with pytest.raises((lp.DataError, lp.RenderError)) as exc_info:
        h_int.copy().overlay(o_str).render()
    err_msg = str(exc_info.value)
    assert "__lichtung" not in err_msg
    assert "does not change identical display text" in err_msg.lower()

    disamb = h_int.copy().labels(Labels(mode="raw", aliases=[("7", "str seven")])).overlay(o_str)
    d_txts = _svg_texts(disamb.render())
    assert "7" in d_txts and "str seven" in d_txts and "9" in d_txts and "eight" in d_txts

    # 4. Wide DataFrame non-string column keys recipe TOML round-trip contains zero private key tokens
    #    and preserves rendered SVG on rebind.
    df_a = pd.DataFrame({"x": [0.0, 1.0], a: [1.0, 2.0], b: [2.0, 3.0]})
    df_b = pd.DataFrame({"x": [0.0, 1.0], c: [3.0, 4.0], b: [2.5, 3.5]})
    wide_comb = (
        lp.line(df_a, x="x", y=lp.cols[a, b])
        .size(720, 420)
        .overlay(lp.line(df_b, x="x", y=lp.cols[c, b]), name="wide_ov")
    )
    rpath = tmp_path / "raw_key_union.toml"
    rec = wide_comb.get_recipe()
    rec.write(rpath)
    toml_str = rpath.read_text(encoding="utf-8")
    assert "__lichtung_python_key_" not in toml_str
    bnames = [bnd.name for bnd in rec.bindings()]
    rebuilt = Recipe.read(rpath).build({bnames[0]: df_a, bnames[1]: df_b})
    assert _svg(rebuilt) == _svg(wide_comb)

    # 5. Four endpoints: overlay, read_element -> add, Canvas.panel, Output.compose.
    snap = other.read_element(other.element_ref(LayerSlot.PRIMARY))
    via_add = host.copy().add(snap, name="via_add")
    assert _svg_texts(via_add.render()).count(str(b)) == 1
    cv = lp.Canvas.grid(1, 2).panel(0, 0, comb).panel(0, 1, via_add).size(1100, 420)
    assert b"__lichtung_python_key_" not in _svg(cv)
    base_out = comb.render()
    composed = base_out.compose([Placement(snap, box=(16, 16, 260, 180))])
    assert b"__lichtung_python_key_" not in composed.encode("svg", preserve_text=True)

    # 6. Polars wide non-string/distinct overlay categories compose cleanly.
    pl_a = pl.DataFrame({"cat": ["alpha", "beta"], "val": [1.0, 2.0]})
    pl_b = pl.DataFrame({"cat": ["gamma", "beta"], "val": [3.0, 4.0]})
    p_pl = lp.bar(pl_a, category="cat", estimate="val").overlay(
        lp.bar(pl_b, category="cat", estimate="val")
    )
    pl_txts = _svg_texts(p_pl.size(600, 360).render())
    for lbl in ("Alpha", "Beta", "Gamma"):
        assert pl_txts.count(lbl) == 1


def test_multiscale_guides_owner_layer_slot_forwarding_clear_style_and_gc() -> None:
    import gc
    import weakref

    # 1. Independent numeric color guides with real owner.layer_slot callback identity & single call pass.
    seen_primary: list[object] = []
    seen_added: list[object] = []

    def fmt_primary(ctx: object) -> str:
        seen_primary.append(ctx.set.owner.layer_slot)  # type: ignore[attr-defined]
        return f"P:{ctx.format_builtin()}"  # type: ignore[attr-defined]

    def fmt_added(ctx: object) -> str:
        seen_added.append(ctx.set.owner.layer_slot)  # type: ignore[attr-defined]
        return f"A:{ctx.format_builtin()}"  # type: ignore[attr-defined]

    h_ind = (
        lp.scatter(x=[0.0, 1.0, 2.0], y=[0.0, 1.0, 0.0])
        .point_color(numeric=[0.0, 5.0, 10.0])
        .color_label("HostMeasure")
        .color_label_format(lp.NumericFormat.value_function(fmt_primary))
        .size(1400, 900)
    )
    o_ind = (
        lp.scatter(x=[0.0, 1.0, 2.0], y=[2.0, 3.0, 2.0])
        .point_color(numeric=[100.0, 150.0, 200.0])
        .color_label("OtherMeasure")
        .color_label_format(lp.NumericFormat.value_function(fmt_added))
    )
    p_ind = h_ind.overlay(o_ind, name="other_sc")
    txts = _svg_texts(p_ind.render())
    assert "HostMeasure" in txts and "OtherMeasure" in txts
    assert any(t.startswith("P:") for t in txts) and any(t.startswith("A:") for t in txts)
    assert seen_primary and all(s == LayerSlot.PRIMARY for s in seen_primary)
    assert seen_added and all(s == 0 for s in seen_added)
    # Single pass: callback count matches bounded colorbar tick labels (not duplicated across prep stages).
    assert len(seen_added) <= 12

    # 2. Scoped ScaleRef numeric_format with ScaleChannel.COLOR alias overrides overlay guide only.
    def fmt_scoped(ctx: object) -> str:
        assert ctx.set.owner.layer_slot == 0  # type: ignore[attr-defined]
        return f"S:{ctx.format_builtin()}"  # type: ignore[attr-defined]

    ref_added_alias = ScaleRef.at(PanelPath.root(), layer=0, channel=ScaleChannel.COLOR)
    p_ind.numeric_format(
        lp.NumericFormat.value_function(fmt_scoped),
        target="color_label",
        owner=ref_added_alias,
    )
    txts_scoped = _svg_texts(p_ind.render())
    assert any(t.startswith("P:") for t in txts_scoped)
    assert any(t.startswith("S:") for t in txts_scoped)
    assert not any(t.startswith("A:") for t in txts_scoped)

    # 3. remove_elements releases BOTH attached overlay formatter closure AND host-scoped formatter closure.
    ref_added_fn = weakref.ref(fmt_added)
    ref_scoped_fn = weakref.ref(fmt_scoped)
    ov_el_ref = p_ind.element_ref("other_sc")
    p_ind.remove_elements([ov_el_ref])
    del o_ind, fmt_added, fmt_scoped
    gc.collect()
    assert ref_added_fn() is None
    assert ref_scoped_fn() is None


def test_unified_whole_owner_declarations_alpha_gc_and_stubs() -> None:
    """Whole-owner edits keep GC-safe callback roots and preserve Python extraction checks."""
    import gc
    import weakref
    from lichtung_plot.layout import Anchor
    from lichtung_plot.scales import ColorChannel, ComponentColorScale, Normalization, WidthScale

    def _pt_ref(plot: lp.Plot) -> object:
        return plot.element_ref(parent=plot.element_ref(), role=ElementRole.POINT)

    # 1. Callback GC roots retained across edit_elements, ElementProperties readback, Canvas, and retired on replace/clear.

    class _NormFn:
        def __call__(self, v: float) -> float:
            return float(v)

    lut = [
        [lp.Color(200, 20, 20), lp.Color(20, 200, 20)],
        [lp.Color(20, 20, 200), lp.Color(200, 200, 20)],
    ]
    cb1 = _NormFn()
    wr1 = weakref.ref(cb1)
    cs1 = ComponentColorScale.table(lut, normalizations=(Normalization.function(cb1, lambda x: x), None))
    ch1 = ColorChannel.components([[0.0, 1.0], [1.0, 0.0]], cs1)
    del cs1
    pg = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    rg = _pt_ref(pg)
    pg.edit_elements(rg, point_color=ch1)
    del ch1, cb1
    gc.collect()
    assert wr1() is not None
    assert pg.encode("svg")

    # Read back via ElementProperties, clear plot, verify readback ColorChannel still keeps cb1 alive!
    held_props = pg.element_properties(rg)
    held_ch = held_props.point_color
    assert held_ch is not None
    pg.edit_elements(rg, point_color=None)
    del held_props
    gc.collect()
    assert wr1() is not None
    pg2 = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    pg2.edit_elements(_pt_ref(pg2), point_color=held_ch)
    del held_ch
    gc.collect()
    assert pg2.encode("svg")
    # Replace via ordinary setter and verify cb1 is collected.
    pg2.point_color(lp.Color(10, 20, 30))
    gc.collect()
    assert wr1() is None

    # Canvas.edit_elements retains callback roots after GC.
    cb_c = _NormFn()
    wrc = weakref.ref(cb_c)
    cs_c = ComponentColorScale.table(lut, normalizations=(Normalization.function(cb_c, lambda x: x), None))
    ch_c = ColorChannel.components([[0.0, 1.0], [0.5, 0.5]], cs_c)
    del cs_c
    cv = lp.Canvas.grid(1, 1).panel(0, 0, lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0])).size(240, 180)
    cv_pt = cv.element_ref(parent=cv.element_ref(), role=ElementRole.POINT)
    cv.edit_elements(cv_pt, point_color=ch_c)
    del ch_c, cb_c
    gc.collect()
    assert wrc() is not None
    assert cv.encode("svg")

    # replace_element retires old added-layer callback roots cleanly.
    cb_l = _NormFn()
    wrl = weakref.ref(cb_l)
    cs_l = ComponentColorScale.table(lut, normalizations=(Normalization.function(cb_l, lambda x: x), None))
    ch_l = ColorChannel.components([[0.0, 1.0], [0.0, 1.0]], cs_l)
    del cs_l
    pr = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    pr.add(lp.Layer([lp.Element.point()], x=[0.0, 1.0], y=[0.5, 1.5], point_color=ch_l))
    del ch_l, cb_l
    gc.collect()
    assert wrl() is not None
    layer_ref = pr.elements()[1]
    pr.replace_element(layer_ref, lp.Layer([lp.Element.point()], x=[0.0, 1.0], y=[0.5, 1.5]))
    gc.collect()
    assert wrl() is None

    # 2. Anchor.local round-trips cleanly, NumericValues.name preserved, str path_effects rejected, invalid literals raise DataError.
    dr = lp.Drawing().size(240, 180)
    dr.add(lp.Layer([lp.Element.text("hi").anchor(Anchor.local(0.25, 0.75))]))
    t_ref = dr.element_ref(parent=dr.element_ref(), role=ElementRole.TEXT)
    assert dr.element_properties(t_ref).placement_anchor == Anchor.local(0.25, 0.75)

    p_src_nv = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).point_size(
        [2.0, 6.0], SizeScale.area(3.0, 10.0), name="mass_mg"
    )
    src_sz = p_src_nv.element_properties(_pt_ref(p_src_nv)).point_size
    assert isinstance(src_sz, tuple) and src_sz[0].name == "mass_mg"
    p_nv = lp.scatter(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    p_nv.edit_elements(_pt_ref(p_nv), point_size=src_sz)
    got_sz = p_nv.element_properties(_pt_ref(p_nv)).point_size
    assert isinstance(got_sz, tuple) and got_sz[0].name == "mass_mg"

    ln_src_nv = lp.line(x=[0.0, 1.0], y=[1.0, 2.0]).line_width(
        [1.0, 4.0], WidthScale.linear(1.0, 6.0), name="flux"
    )
    src_lw = ln_src_nv.element_properties(
        ln_src_nv.element_ref(parent=ln_src_nv.element_ref(), role=ElementRole.LINE)
    ).line_width
    assert isinstance(src_lw, tuple) and src_lw[0].name == "flux"
    ln_nv = lp.line(x=[0.0, 1.0], y=[1.0, 2.0]).size(240, 180)
    ln_ref = ln_nv.element_ref(parent=ln_nv.element_ref(), role=ElementRole.LINE)
    ln_nv.edit_elements(ln_ref, line_width=src_lw)
    got_lw = ln_nv.element_properties(ln_ref).line_width
    assert isinstance(got_lw, tuple) and got_lw[0].name == "flux"

    with pytest.raises(TypeError):
        p_nv.edit_elements(_pt_ref(p_nv), path_effects="")  # type: ignore[arg-type]
    with pytest.raises(TypeError):
        p_nv.primary_path_effects("")  # type: ignore[arg-type]
    with pytest.raises(lp.DataError):
        ln_nv.edit_elements(ln_ref, line_cap="bogus")  # type: ignore[arg-type]
    with pytest.raises(lp.DataError):
        p_nv.edit_elements(_pt_ref(p_nv), blend="bogus")  # type: ignore[arg-type]


def test_channel_and_component_color_source_identity_rebind_and_cli(tmp_path: Path) -> None:
    """22a / A10 / 36 real source selection, raw keys, conflicting snapshots, GC/CAS, Layer, and CLI."""
    import gc
    import math
    import weakref

    import numpy as np
    import pandas as pd
    import polars as pl
    from lichtung_plot import _native
    from lichtung_plot.data import BindingSelectorKind, DataRole
    from lichtung_plot.recipe import RecipeWarning
    from lichtung_plot.scales import (
        ComponentColorScale,
        Normalization,
        SizeScale,
        WidthScale,
    )

    def bi_scale() -> ComponentColorScale:
        return ComponentColorScale.table(
            [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
            sampling="bilinear",
            space="srgb",
        )

    # 1. Pandas single table: preserves raw keys, plot.rows shape, rebinds reordered columns,
    #    and supports rename_binding / set_selector / Style stripping.
    df = pd.DataFrame(
        {
            "x": [1.0, 2.0, 3.0],
            "y": [1.0, 2.0, 1.0],
            "u": [0.0, 50.0, 100.0],
            "v": [100.0, 50.0, 0.0],
            "w": [2.0, 5.0, 8.0],
            "g": ["a", "b", "a"],
        }
    )
    p = (
        lp.scatter(df, x="x", y="y")
        .point_color(components=("u", "v"), scale=bi_scale())
        .point_size("w", SizeScale.area(3.0, 9.0))
        .size(640, 420)
    )
    rec = p.get_recipe()
    bindings = rec.bindings()
    assert [b.name for b in bindings] == ["data"]
    req_map = {r.role: r for r in bindings[0].requirements}
    assert req_map["plot.point_color.values.c0"].selector.key == "u"
    assert req_map["plot.point_color.values.c1"].selector.key == "v"
    assert req_map["plot.point_size.values"].selector.key == "w"
    assert all(list(r.shape) == ["plot.rows"] for r in bindings[0].requirements)
    assert rec.build({"data": df}).encode("svg") == p.encode("svg")

    reordered = df.assign(u=[2.0, 3.0, 1.0], v=[0.0, 2.0, 3.0], w=[9.0, 4.0, 1.0])[
        ["v", "w", "x", "u", "y", "g"]
    ]
    expected = (
        lp.scatter(reordered, x="x", y="y")
        .point_color(components=("u", "v"), scale=bi_scale())
        .point_size("w", SizeScale.area(3.0, 9.0))
        .size(640, 420)
    )
    assert rec.build({"data": reordered}).encode("svg") == expected.encode("svg")
    assert p.get_recipe(scope="style").bindings() == []
    assert rec.style().bindings() == []

    # rename_binding + set_selector swap c0/c1 cleanly.
    rec_edit = p.get_recipe()
    rec_edit.rename_binding("data", "obs")
    rec_edit.set_selector("plot.point_color.values.c0", key="v")
    rec_edit.set_selector("plot.point_color.values.c1", key="u")
    swapped = (
        lp.scatter(reordered, x="x", y="y")
        .point_color(components=("v", "u"), scale=bi_scale())
        .point_size("w", SizeScale.area(3.0, 9.0))
        .size(640, 420)
    )
    assert rec_edit.build({"obs": reordered}).encode("svg") == swapped.encode("svg")

    # 2. Arbitrary portable pandas keys (int, tuple, Timestamp, Interval) without string coercion.
    ts_key = pd.Timestamp("2026-01-02T03:04:05Z")
    iv_key = pd.Interval(0, 10, closed="right")
    df_keys = pd.DataFrame(
        {
            "x": [1.0, 2.0],
            "y": [2.0, 3.0],
            7: [0.0, 50.0],
            ("met", 2): [50.0, 0.0],
            "7": [99.0, 99.0],
            ts_key: [10.0, 40.0],
            iv_key: [40.0, 10.0],
        }
    )
    pk = (
        lp.scatter(df_keys, x="x", y="y")
        .point_color(components=(lp.col[7], lp.col["met", 2]), scale=bi_scale())
        .size(560, 380)
    )
    pk_svg = pk.encode("svg", preserve_text=True)
    assert b"__lichtung_python_key_" not in pk_svg
    pk_rec = pk.get_recipe()
    assert len(pk_rec.bindings()) == 1
    pk_keys = {r.role: r.selector.key for r in pk_rec.bindings()[0].requirements}
    assert pk_keys["plot.point_color.values.c0"] == 7
    assert type(pk_keys["plot.point_color.values.c0"]) is int
    assert pk_keys["plot.point_color.values.c1"] == ("met", 2)
    assert pk_rec.build({"data": df_keys}).encode("svg") == pk.encode("svg")
    # Bare int key on pandas also selects integer key 7, not string "7" or position 7.
    pk_bare = lp.scatter(df_keys, x="x", y="y").point_color(
        components=(7, lp.col["met", 2]), scale=bi_scale()
    ).size(560, 380)
    assert pk_bare.encode("svg") == pk.encode("svg")
    # Timestamp & Interval raw column keys round-trip through recipe.
    pk_ti = lp.scatter(df_keys, x="x", y="y").point_color(
        components=(lp.col[ts_key], lp.col[iv_key]), scale=bi_scale()
    ).size(560, 380)
    assert b"__lichtung_python_key_" not in pk_ti.encode("svg", preserve_text=True)
    assert pk_ti.get_recipe().build({"data": df_keys}).encode("svg") == pk_ti.encode("svg")

    # Non-portable custom pandas key emits RecipeWarning without leaking internal token.
    class _OpaqueKey:
        def __str__(self) -> str:
            return "opaque_u"

    ok = _OpaqueKey()
    ok_ref = weakref.ref(ok)
    df_np = pd.DataFrame({"x": [1.0, 2.0], "y": [2.0, 3.0], ok: [0.0, 10.0], "v": [10.0, 0.0]})
    p_np = lp.scatter(df_np, x="x", y="y").point_color(
        components=(lp.col[ok], "v"), scale=bi_scale()
    )
    assert b"__lichtung_python_key_" not in p_np.encode("svg", preserve_text=True)
    with pytest.warns(RecipeWarning):
        np_warnings = p_np.get_recipe().warnings()
    assert any(w.field == "plot.point_color.values.c0" for w in np_warnings)
    del ok, df_np, p_np
    gc.collect()
    assert ok_ref() is None

    # 3. Polars DataFrame & NumPy 2D logical indices (positive, bare int, negative).
    pl_df = pl.DataFrame(
        {"x": [1.0, 2.0, 3.0], "y": [2.0, 1.0, 3.0], "u": [0.0, 50.0, 100.0], "v": [100.0, 50.0, 0.0]}
    )
    p_pl = lp.scatter(pl_df, x="x", y="y").point_color(components=("u", "v"), scale=bi_scale())
    pl_rec = p_pl.get_recipe()
    assert [b.name for b in pl_rec.bindings()] == ["data"]
    pl_reord = pl_df.select(["v", "x", "u", "y"])
    assert pl_rec.build({"data": pl_reord}).encode("svg") == p_pl.encode("svg")

    arr = np.array([[1.0, 2.0, 0.0, 50.0], [2.0, 3.0, 50.0, 0.0]])
    p_np2 = lp.scatter(arr, x=0, y=1).point_color(
        components=(lp.col[2], lp.col[-1]), scale=bi_scale()
    )
    np_rec = p_np2.get_recipe()
    assert [b.name for b in np_rec.bindings()] == ["data"]
    np_idx = {r.role: r.selector.index for r in np_rec.bindings()[0].requirements}
    assert np_idx["plot.point_color.values.c0"] == 2
    assert np_idx["plot.point_color.values.c1"] == -1
    assert np_rec.build({"data": arr}).encode("svg") == p_np2.encode("svg")

    # 4. Direct values stay independent WHOLE bindings (even when Series.name matches table column!).
    s_u = pd.Series([0.0, 50.0, 100.0], name="u")
    p_mix = lp.scatter(df, x="x", y="y").point_color(
        components=(s_u, "v"), scale=bi_scale()
    )
    mix_rec = p_mix.get_recipe()
    assert [b.name for b in mix_rec.bindings()] == ["data", "point_color_0"]
    mix_reqs = {r.role: (b.name, r.selector.kind) for b in mix_rec.bindings() for r in b.requirements}
    assert mix_reqs["plot.point_color.values.c0"] == ("point_color_0", BindingSelectorKind.WHOLE)
    assert mix_reqs["plot.point_color.values.c1"] == ("data", BindingSelectorKind.KEY)

    pl_s = pl.Series("u", [0.0, 50.0, 100.0])
    nv_v = lp.scatter(x=[100.0, 50.0, 0.0], y=[1.0, 2.0, 3.0]).data(DataRole.X).numeric()
    masked = np.ma.array([0.0, 50.0, 999.0], mask=[False, False, True])
    assert [
        b.name
        for b in lp.scatter(df, x="x", y="y")
        .point_color(components=(pl_s, nv_v), scale=bi_scale())
        .get_recipe()
        .bindings()
    ] == ["data", "point_color_0", "point_color_1"]
    p_ma = lp.scatter(df, x="x", y="y").point_color(
        components=(masked, [0.0, 100.0, 500.0]), scale=bi_scale()
    )
    assert len(p_ma.encode("svg")) > 100

    # 5. Strict validation, NaN vs null, atomic failure & owner reuse.
    df_nan = pd.DataFrame(
        {"x": [1.0, 2.0], "y": [1.0, 2.0], "u": [0.0, math.nan], "v": [0.0, 1.0]}
    )
    with pytest.raises(lp.DataError, match="finite"):
        lp.scatter(df_nan, x="x", y="y").point_color(
            components=("u", "v"), scale=bi_scale()
        ).render()
    reusable = lp.scatter(df, x="x", y="y").point_color(lp.Color(10, 20, 30)).size(400, 300)
    before_svg = reusable.encode("svg")
    for bad_comps in (
        "uv",
        b"uv",
        (lp.cols["u", "v"], "v"),
        (df, "v"),
        ([True, False, True], [0.0, 1.0, 2.0]),
        (None, "v"),
        ([0.0, 1.0], [0.0, 1.0]),  # length 2 != 3
    ):
        with pytest.raises((TypeError, lp.DataError)):
            reusable.point_color(components=bad_comps, scale=bi_scale())  # type: ignore[arg-type]
    assert reusable.encode("svg") == before_svg
    reusable.point_color(components=("u", "v"), scale=bi_scale())
    assert reusable.encode("svg") != before_svg

    # 6. Conflicting snapshot mutation splits into data + data_2, keeping same-call batch together.
    mut = pd.DataFrame(
        {"x": [1.0, 2.0, 3.0], "y": [1.0, 2.0, 1.0], "v": [10.0, 20.0, 30.0]}
    )
    old_mut = mut.copy()
    p_mut = lp.scatter(mut, x="x", y="y").size(480, 320)
    mut["x"] = [9.0, 8.0, 7.0]
    p_mut.point_color(components=("x", "v"), scale=bi_scale())
    mut_rec = p_mut.get_recipe()
    assert [b.name for b in mut_rec.bindings()] == ["data", "data_2"]
    assert {r.role for r in mut_rec.bindings()[1].requirements} == {
        "plot.point_color.values.c0",
        "plot.point_color.values.c1",
    }
    assert mut_rec.build({"data": old_mut, "data_2": mut}).encode("svg") == p_mut.encode("svg")

    # 7. Scalar channels (numeric, categories, point_size, line_width) & wide row-scoped channels.
    p_num = lp.scatter(df_keys, x="x", y="y").point_color(numeric=lp.col[7])
    assert [b.name for b in p_num.get_recipe().bindings()] == ["data"]
    assert p_num.get_recipe().build({"data": df_keys}).encode("svg") == p_num.encode("svg")

    df_cat = pd.DataFrame({"x": [1.0, 2.0], "y": [2.0, 3.0], 7: ["A", "B"]})
    p_cat = lp.scatter(df_cat, x="x", y="y").point_color(categories=lp.col[7])
    assert [b.name for b in p_cat.get_recipe().bindings()] == ["data"]
    assert p_cat.get_recipe().build({"data": df_cat}).encode("svg") == p_cat.encode("svg")

    ln = lp.line(df_keys, x="x", y="y").line_width(lp.col["met", 2], WidthScale.linear(1.0, 5.0))
    assert [b.name for b in ln.get_recipe().bindings()] == ["data"]
    assert ln.get_recipe().build({"data": df_keys}).encode("svg") == ln.encode("svg")

    df_wide = df.assign(y2=[2.0, 1.0, 3.0])
    p_wide = (
        lp.scatter(df_wide, x="x", y=lp.cols["y", "y2"])
        .point_color(components=("u", "v"), scale=bi_scale())
        .size(480, 320)
    )
    assert [b.name for b in p_wide.get_recipe().bindings()] == ["data"]
    assert p_wide.get_recipe().build({"data": df_wide}).encode("svg") == p_wide.encode("svg")

    # 8. Independent scientific overlay copy does NOT merge with host, and split=lp.col[7] works.
    ov_host = lp.scatter(df, x="x", y="y").point_color(components=("u", "v"), scale=bi_scale())
    ov_host.overlay(ov_host.copy())
    assert [b.name for b in ov_host.get_recipe().bindings()] == ["data", "layer_0_data"]

    f_host = lp.scatter(df, x="x", y="y").facet_column("g")
    f_ov_df = pd.DataFrame({"x": [1.5, 2.5], "y": [1.5, 2.0], 7: ["a", "b"]})
    f_host.overlay(lp.scatter(f_ov_df, x="x", y="y"), split=lp.col[7])
    assert len(f_host.encode("svg")) > 100

    # 9. Custom callback GC retention/release & CAS stale-mutation rejection.
    def _fwd(x: float) -> float:
        return x

    def _inv(y: float) -> float:
        return y

    fwd_ref = weakref.ref(_fwd)
    cb_scale = ComponentColorScale.table(
        [[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]],
        normalizations=(Normalization.function(_fwd, _inv), Normalization.linear()),
    )
    p_cb = lp.scatter(df, x="x", y="y").point_color(components=("u", "v"), scale=cb_scale)
    del _fwd, _inv, cb_scale
    gc.collect()
    assert fwd_ref() is not None
    assert len(p_cb.encode("svg")) > 100
    p_cb.point_color(lp.Color(1, 2, 3))
    gc.collect()
    assert fwd_ref() is None

    p_cas = lp.scatter(arr, x=0, y=1).size(320, 240)

    class _ReentrantIdx:
        def __index__(self) -> int:
            p_cas.title("mutated mid-prepare")
            return 2

    with pytest.raises(RuntimeError, match="plot changed during input preparation"):
        p_cas.point_color(components=(_ReentrantIdx(), 3), scale=bi_scale())
    cas_pt = p_cas.element_ref(parent=p_cas.element_ref(), role=ElementRole.POINT)
    assert p_cas.element_properties(cas_pt).point_color is None

    # 10. Python Layer with real pandas/NumPy selectors preserves nullable pd.NA and raw key lookup.
    df_layer = pd.DataFrame(
        {
            "x": [1.0, 2.0],
            7: pd.Series([10.0, None], dtype="Float64"),
            ("met", 2): [3.0, 6.0],
        }
    )
    lay = lp.Layer(
        [lp.Element.point()],
        data=df_layer,
        x="x",
        y=lp.col[7],
        point_size=(lp.col["met", 2], SizeScale.area(3.0, 8.0)),
    )
    y_num = lay.axis(DataRole.Y).get_numeric()
    assert y_num is not None and list(y_num) == [10.0, None]
    assert list(lay.numeric(DataRole.POINT_SIZE)) == [3.0, 6.0]
    assert lay.numeric(DataRole.POINT_SIZE).name == "('met', 2)"

    # 11. End-to-end CLI rebind of a Python-exported Full Recipe against a reordered CSV table.
    csv_path = tmp_path / "feb.csv"
    reordered[["v", "w", "x", "u", "y"]].to_csv(csv_path, index=False)
    toml_path = tmp_path / "py_bivariate.toml"
    cli_rec = p.get_recipe()
    cli_rec.set_binding_source("data", csv_path)
    cli_rec.write(toml_path)
    cli_svg = tmp_path / "cli_out.svg"
    assert _native._cli_main(["check", str(toml_path)]) == 0
    assert _native._cli_main(["run", str(toml_path), "--action", "image", "-o", str(cli_svg)]) == 0
    assert cli_svg.read_bytes() == expected.encode("svg")


def test_authored_layer_and_overlay_split_portable_recipes_and_temporal_rebind(
    tmp_path: Path,
) -> None:
    import datetime as dt
    import re

    import numpy as np
    import pandas as pd
    import polars as pl
    from lichtung_plot import Element, Layer, _native
    from lichtung_plot.data import DataRole, DateValues, DurationUnit, DurationValues, TimeValues
    from lichtung_plot.scales import SizeScale, WidthScale

    # 1. Authored Layer on pandas DataFrame with string + non-string RawKey selectors + source_rows
    #    + row_id edit override reorder & removal failure.
    df1 = pd.DataFrame(
        {
            "u": [1.0, 2.0, 3.0],
            7: [10.0, 20.0, 30.0],
            ("met", 2): [2.0, 4.0, 6.0],
            "id": [17, 42, 99],
            "grp": ["A", "B", "A"],
        }
    )
    lay = Layer(
        Element.point(),
        data=df1,
        x="u",
        y=lp.col[7],
        source_rows="id",
        hue="grp",
        point_size=(lp.col["met", 2], SizeScale.area(3.0, 9.0)),
    )
    dr = lp.Drawing(axes=("x", "y")).size(640, 400).add(lay, name="obs")
    r42 = dr.element_ref(parent=dr.element_ref(name="obs")).row_id(42)
    dr.edit_elements(r42, point_size=12.0)
    rec = dr.get_recipe()
    assert len(rec.bindings()) == 1
    bname = rec.bindings()[0].name
    req_keys = {r.selector.key for r in rec.bindings()[0].requirements}
    assert req_keys == {"u", 7, ("met", 2), "id", "grp"}

    df2 = pd.DataFrame(
        {
            "grp": ["B", "A", "A"],
            "id": [42, 99, 17],
            ("met", 2): [8.0, 2.0, 5.0],
            7: [200.0, 300.0, 100.0],
            "u": [20.0, 30.0, 10.0],
        }
    )
    rec_path = tmp_path / "authored_pd.toml"
    rec.write(rec_path)
    rebuilt = lp.recipe.Recipe.read(rec_path).build({bname: df2})
    fresh = (
        lp.Drawing(axes=("x", "y"))
        .size(640, 400)
        .add(
            Layer(
                Element.point(),
                data=df2,
                x="u",
                y=lp.col[7],
                source_rows="id",
                hue="grp",
                point_size=(lp.col["met", 2], SizeScale.area(3.0, 9.0)),
            ),
            name="obs",
        )
    )
    fresh.edit_elements(
        fresh.element_ref(parent=fresh.element_ref(name="obs")).row_id(42), point_size=12.0
    )
    assert rebuilt.encode("svg") == fresh.encode("svg")

    df_missing_id = df2.assign(id=[100, 99, 17])
    with pytest.raises(lp.DataError):
        rec.build({bname: df_missing_id})

    # 2. Mapping (`dict`) data source groups layer columns + add(..., split="site") into one binding.
    host_df = pd.DataFrame({"x": [0.0, 10.0], "y": [0.0, 10.0], "site": ["A", "B"]})
    dict_src = {"u": [2.0, 8.0], "v": [3.0, 7.0], "id": [17, 42], "site": ["A", "B"]}
    d_host = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 400)
    d_lay = Layer(Element.point(), data=dict_src, x="u", y="v", source_rows="id")
    d_host.add(d_lay, split="site", name="dict_obs")
    d_rec = d_host.get_recipe()
    assert [b.name for b in d_rec.bindings()] == ["data", "layer_0_data"]
    assert {r.selector.key for r in d_rec.bindings()[1].requirements} == {"u", "v", "id", "site"}
    d_swapped = {"u": [2.0, 8.0], "v": [3.0, 7.0], "id": [17, 42], "site": ["B", "A"]}
    d_rebuilt = d_rec.build({"data": host_df, "layer_0_data": d_swapped})
    d_expected = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 400)
    d_expected.add(
        Layer(Element.point(), data=d_swapped, x="u", y="v", source_rows="id"),
        split="site",
        name="dict_obs",
    )
    def _norm_svg(raw: bytes) -> str:
        return re.sub(r"__lichtung_(recipe|python)_key_\d+", "__key__", raw.decode("utf-8"))

    assert _norm_svg(d_rebuilt.encode("svg")) == _norm_svg(d_expected.encode("svg"))
    assert d_rebuilt.encode("png") == d_expected.encode("png")
    assert d_rebuilt.encode("png") != d_host.encode("png")
    d_out = d_rebuilt.render()
    dict_pts = d_rebuilt.element_ref(parent=d_rebuilt.element_ref(name="dict_obs"))
    # Swapped sites put row 42 in left panel A and row 17 in right panel B.
    assert (
        d_out.drawn_element(dict_pts.row_id(42)).origin[0]
        < d_out.drawn_element(dict_pts.row_id(17)).origin[0]
    )

    # 3. Direct TimeValues / DateValues / DurationValues / 1D NumPy timedelta64 & fixed geometry.
    t_base = 1_800_000_000_000_000_000
    tv1 = TimeValues.unix_ns("t", [t_base, t_base + 1])
    dv1 = DurationValues("d", [5, 9], unit=DurationUnit.MILLISECOND)
    direct_plot = (
        lp.Drawing(axes=("x", "y"))
        .size(640, 400)
        .add(Layer(Element.point(), x=tv1, y=dv1), name="dt_direct")
    )
    dt_rec = direct_plot.get_recipe()
    assert [b.name for b in dt_rec.bindings()] == ["layer_0_x", "layer_0_y"]
    tv2 = TimeValues.unix_ns("t", [t_base + 500, t_base + 501])
    td_arr = np.array([15_000_000, 25_000_000], dtype="timedelta64[ns]")
    dt_rebuilt = dt_rec.build({"layer_0_x": tv2, "layer_0_y": td_arr})
    snap_dt = dt_rebuilt.read_element(dt_rebuilt.element_ref(name="dt_direct"))
    got_t = snap_dt.axis(DataRole.X).get_instant()
    assert [v.unix_ns for v in got_t] == [t_base + 500, t_base + 501]

    date_v1 = DateValues("day", [dt.date(2025, 1, 1), dt.date(2025, 1, 2)])
    date_v2 = DateValues("day", [dt.date(2026, 6, 1), dt.date(2026, 6, 15)])
    date_plot = lp.Drawing(axes=("x", "y")).add(Layer(Element.point(), x=date_v1, y=[1.0, 2.0]))
    date_rec = date_plot.get_recipe()
    assert len(date_rec.build({"layer_0_x": date_v2, "layer_0_y": [3.0, 4.0]}).encode("svg")) > 100

    fixed_plot = lp.Drawing(axes=("x", "y")).add(
        Layer([Element.rect(0.0, 0.0, 5.0, 4.0), Element.point(x=[1.0, 2.0], y=[2.0, 3.0])])
    )
    assert fixed_plot.get_recipe().bindings() == []

    # 4. Polars DataFrame & Series temporal (Date, Datetime ns UTC exact +1ns, Duration ms) + CLI Parquet rebind.
    pl_df1 = pl.DataFrame(
        {
            "t": pl.Series("t", [t_base, t_base + 1]).cast(pl.Datetime("ns", "UTC")),
            "y": [1.0, 5.0],
            "day": [dt.date(2025, 3, 1), dt.date(2025, 3, 2)],
            "dur": pl.Series("dur", [100, 250]).cast(pl.Duration("ms")),
        }
    )
    pl_plot = (
        lp.Drawing(axes=("x", "y"))
        .size(720, 420)
        .add(Layer(Element.point(), data=pl_df1, x="t", y="y"), name="pl_obs")
    )
    pl_rec = pl_plot.get_recipe()
    assert len(pl_rec.bindings()) == 1
    assert {r.selector.key for r in pl_rec.bindings()[0].requirements} == {"t", "y"}
    pl_df2 = pl.DataFrame(
        {
            "y": [8.0, 2.0],
            "t": pl.Series("t", [t_base + 7_000, t_base + 7_001]).cast(pl.Datetime("ns", "UTC")),
            "day": [dt.date(2025, 4, 1), dt.date(2025, 4, 2)],
            "dur": pl.Series("dur", [400, 900]).cast(pl.Duration("ms")),
        }
    )
    pl_rebuilt = pl_rec.build({pl_rec.bindings()[0].name: pl_df2})
    pl_snap = pl_rebuilt.read_element(pl_rebuilt.element_ref(name="pl_obs"))
    assert [v.unix_ns for v in pl_snap.axis(DataRole.X).get_instant()] == [
        t_base + 7_000,
        t_base + 7_001,
    ]
    pl_series_plot = lp.Drawing(axes=("x", "y")).add(
        Layer(Element.point(), x=pl_df1["day"], y=pl_df1["dur"])
    )
    ps_rec = pl_series_plot.get_recipe()
    assert len(ps_rec.build({"layer_0_x": pl_df2["day"], "layer_0_y": pl_df2["dur"]}).encode("svg")) > 100

    # End-to-end CLI Parquet rebind preserving exact 1ns UTC timestamps.
    pq_path = tmp_path / "temporal.parquet"
    pl_df2.write_parquet(pq_path, compression="uncompressed")
    pq_toml = tmp_path / "temporal.toml"
    pl_cli_rec = pl_plot.get_recipe()
    pl_cli_rec.set_binding_source(pl_cli_rec.bindings()[0].name, pq_path)
    pl_cli_rec.write(pq_toml)
    pq_svg = tmp_path / "temporal.svg"
    assert _native._cli_main(["check", str(pq_toml)]) == 0
    assert _native._cli_main(["run", str(pq_toml), "--action", "image", "-o", str(pq_svg)]) == 0
    assert pq_svg.read_bytes() == pl_rebuilt.encode("svg")

    # 5. Wide overlay `split="site"` preserves row scope and routes reversed sites cleanly.
    wide_ov_df1 = pd.DataFrame({"x": [1.0, 2.0], "c1": [2.0, 4.0], "c2": [3.0, 5.0], "site": ["A", "B"]})
    w_host = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 420)
    w_host.overlay(lp.line(wide_ov_df1, x="x", y=lp.cols["c1", "c2"]), split="site")
    w_rec = w_host.get_recipe()
    assert [b.name for b in w_rec.bindings()] == ["data", "layer_0_data"]
    w_path = tmp_path / "wide_split.toml"
    w_rec.write(w_path)
    assert 'scope = "rows"' in w_path.read_text(encoding="utf-8")
    wide_ov_df2 = pd.DataFrame({"x": [1.0, 2.0], "c1": [2.0, 4.0], "c2": [3.0, 5.0], "site": ["B", "A"]})
    w_rebuilt = w_rec.build({"data": host_df, "layer_0_data": wide_ov_df2})
    w_expected = lp.scatter(host_df, x="x", y="y").facet_column("site").size(800, 420)
    w_expected.overlay(lp.line(wide_ov_df2, x="x", y=lp.cols["c1", "c2"]), split="site")
    assert _norm_svg(w_rebuilt.encode("svg")) == _norm_svg(w_expected.encode("svg"))
    assert w_rebuilt.encode("png") == w_expected.encode("png")
    assert w_rebuilt.encode("png") != w_host.encode("png")

    # 6. Crossed split_row / split_column shares one staged batch even when DataFrame was mutated.
    grid_host_df = pd.DataFrame(
        {"x": [1.0, 2.0, 1.0, 2.0], "y": [1.0, 2.0, 3.0, 4.0], "r": ["R1", "R1", "R2", "R2"], "c": ["C1", "C2", "C1", "C2"]}
    )
    g_ov_df = pd.DataFrame({"x": [1.5, 1.5], "y": [1.5, 3.5], "r": ["R1", "R2"], "c": ["C1", "C2"]})
    g_ov = lp.scatter(g_ov_df, x="x", y="y")
    g_ov_df["extra"] = [9, 10]  # Mutate shape after plot creation!
    g_host = lp.scatter(grid_host_df, x="x", y="y").facet_grid(row="r", column="c").size(800, 600)
    g_host.overlay(g_ov, split_row="r", split_column="c")
    g_rec = g_host.get_recipe()
    # Both split_row and split_column must share ONE new batch (`layer_0_data_2`), not two separate bindings.
    assert [b.name for b in g_rec.bindings()] == ["data", "layer_0_data", "layer_0_data_2"]
    assert {r.selector.key for r in g_rec.bindings()[2].requirements} == {"r", "c"}

    # 7. Element.markers rebind, non-portable callback rejection, Canvas panel Layer, style preserves data.
    m_el = Element.markers(tv1, [1.0, 2.0], Element.rect(-1.0, -1.0, 2.0, 2.0), source_rows=[7, 8])
    m_plot = lp.scatter(x=tv1, y=[1.0, 2.0]).size(640, 400).add(Layer(m_el), name="mk")
    m_rec = m_plot.get_recipe()
    assert [b.name for b in m_rec.bindings()] == [
        "x",
        "y",
        "layer_0_x",
        "layer_0_y",
        "layer_0_source_rows",
    ]
    m_rebuilt = m_rec.build(
        {
            "x": tv2,
            "y": [5.0, 6.0],
            "layer_0_x": tv2,
            "layer_0_y": [5.0, 6.0],
            "layer_0_source_rows": [8, 7],
        }
    )
    m_expected = lp.scatter(x=tv2, y=[5.0, 6.0]).size(640, 400).add(
        Layer(Element.markers(tv2, [5.0, 6.0], Element.rect(-1.0, -1.0, 2.0, 2.0), source_rows=[8, 7])),
        name="mk",
    )
    assert m_rebuilt.encode("svg") == m_expected.encode("svg")

    custom_plot = lp.Drawing(axes=("x", "y")).add(
        Layer(Element.custom(per="row", build=lambda ctx: Element.point()), data=df1, x="u", y=lp.col[7])
    )
    with pytest.raises(lp.DataError, match="non-portable"):
        custom_plot.get_recipe()

    cv = lp.Canvas.grid(1, 1).panel(0, 0, lay)
    cv_rec = cv.get_recipe()
    assert len(cv_rec.bindings()) == 1
    assert len(cv_rec.build({cv_rec.bindings()[0].name: df2}).encode("svg")) > 100

    style = d_host.get_recipe(scope="style")
    styled = d_rebuilt.copy().apply_style(style)
    assert styled.encode("svg") == d_rebuilt.encode("svg")

    # 8. Unknown new split key rejected and line_width tuple binds cleanly to same table.
    with pytest.raises(KeyError):
        w_rec.build({"data": host_df, "layer_0_data": wide_ov_df2.assign(site=["Z", "A"])})

    lw_layer = Layer(
        Element.line(),
        data=df1,
        x="u",
        y=lp.col[7],
        line_width=(lp.col["met", 2], WidthScale.linear(1.0, 4.0)),
    )
    lw_rec = lp.Drawing(axes=("x", "y")).add(lw_layer).get_recipe()
    assert len(lw_rec.bindings()) == 1
    assert {r.selector.key for r in lw_rec.bindings()[0].requirements} == {"u", 7, ("met", 2)}


def test_round7_pixel_data_scalar_rgba8_components_and_limits(tmp_path):
    import numpy as np
    import pandas as pd
    import polars as pl
    from lichtung_plot.elements import PixelData
    from lichtung_plot.scales import ColorDomain, ComponentColorScale, ContinuousColorScale, Normalization

    # 1. Scalar NumPy MaskedArray (masked NaN allowed; unmasked NaN rejected) & nullable DataFrame rebind.
    masked = np.ma.array([[0.0, np.nan], [2.0, 3.0]], mask=[[False, True], [False, False]])
    sc = ContinuousColorScale.sequential(
        domain=ColorDomain(0.0, 3.0),
        normalization=Normalization.power(0.75),
    )
    make_scalar = lambda arr: (
        lp.Drawing(axes=("x", "y"))
        .size(160, 110)
        .x_limits(0, 4)
        .y_limits(1, 5)
        .add(
            Element.image(
                PixelData.scalar(
                    arr,
                    extent=(0, 4, 1, 5),
                    origin="lower",
                    sampling="bilinear",
                    stage="values",
                    color_scale=sc,
                    missing_color=lp.Color(80, 90, 100),
                )
            )
        )
    )
    p = make_scalar(masked)
    rec = p.get_recipe()
    assert len(rec.bindings()) == 1
    name = rec.bindings()[0].name
    assert rec.build({name: masked}).encode("png") == p.encode("png")
    df_new = pd.DataFrame(
        {"c0": pd.Series([3.0, None], dtype="Float64"), "c1": pd.Series([1.0, 0.0], dtype="Float64")}
    )
    rebuilt_df = rec.build({name: df_new}).encode("png")
    assert rebuilt_df == make_scalar(df_new).encode("png")
    assert rebuilt_df != p.encode("png")
    pl_new = pl.DataFrame({"c0": [3.0, None], "c1": [1.0, 0.0]})
    assert rec.build({name: pl_new}).encode("png") == rebuilt_df

    # Unmasked IEEE NaN (including pandas default float64 None->NaN) remains strictly rejected.
    with pytest.raises(lp.DataError):
        rec.build({name: np.array([[0.0, np.nan], [1.0, 2.0]])})
    with pytest.raises(lp.DataError):
        rec.build({name: pd.DataFrame({"c0": [3.0, None], "c1": [1.0, 0.0]})})

    # Style protects target scientific pixel source.
    style = p.get_recipe(scope="style")
    target = make_scalar(df_new)
    target_before = target.encode("png")
    assert target.copy().apply_style(style).encode("png") == target_before

    # Non-portable Normalization.function callback rejected explicitly.
    cb_scale = ContinuousColorScale.sequential(
        normalization=Normalization.function(lambda x: x, lambda t: t)
    )
    cb_plot = lp.Drawing().size(80, 60).x_limits(0, 2).y_limits(0, 2).add(
        Element.image(PixelData.scalar([[0.0, 1.0], [2.0, 3.0]], color_scale=cb_scale))
    )
    with pytest.raises(lp.DataError, match="non-portable|callback|normalization"):
        cb_plot.get_recipe()

    # 2. RGBA8 ndarray, nested 3D list, PixelBuffer, NPY file, and bad channel/dtype rejection.
    rgba = np.array(
        [[[255, 0, 0, 255], [0, 255, 0, 128]], [[0, 0, 255, 255], [255, 255, 0, 255]]],
        dtype=np.uint8,
    )
    rp = lp.Drawing().size(100, 80).x_limits(0, 2).y_limits(0, 2).add(
        Element.image(PixelData.rgba8(rgba, extent=(0, 2, 0, 2), sampling="nearest"))
    )
    r_rec = rp.get_recipe()
    rb = r_rec.bindings()[0]
    assert rb.requirements[0].value_type == "rgba8"
    assert r_rec.build({rb.name: rgba}).encode("png") == rp.encode("png")
    assert r_rec.build({rb.name: rgba.tolist()}).encode("png") == rp.encode("png")
    pbuf = lp.Drawing().size(64, 48).add(Element.rect(0, 0, 64, 48).fill(lp.Color(10, 20, 30))).pixels(pixel_format="rgb8")
    assert len(r_rec.build({rb.name: pbuf}).encode("png")) > 50
    npy_path = tmp_path / "pix.npy"
    np.save(npy_path, rgba)
    r_file = r_rec.set_binding_source(rb.name, npy_path)
    assert r_file.build().encode("png") == rp.encode("png")
    with pytest.raises(lp.DataError):
        r_rec.build({rb.name: np.zeros((2, 2, 3), dtype=np.uint8)})
    with pytest.raises((lp.DataError, TypeError)):
        r_rec.build({rb.name: np.zeros((2, 2, 4), dtype=np.float32)})

    # 3. Components ordered aligned grids + shape mismatch rejection.
    bi = ComponentColorScale.table([[(0, 0, 0), (255, 0, 0)], [(0, 255, 0), (255, 255, 0)]])
    c0 = np.array([[0.0, 0.5, 1.0], [0.2, 0.7, 0.9]])
    c1 = np.array([[1.0, 0.5, 0.0], [0.8, 0.3, 0.1]])
    cp = lp.Drawing().size(120, 80).x_limits(0, 3).y_limits(0, 2).add(
        Element.image(PixelData.components([c0, c1], bi, extent=(0, 3, 0, 2)))
    )
    c_rec = cp.get_recipe()
    b0, b1 = [b.name for b in c_rec.bindings()]
    assert c_rec.build({b0: c0, b1: c1}).encode("png") == cp.encode("png")
    with pytest.raises(lp.DataError):
        c_rec.build({b0: c0, b1: c1.T})


def test_round7_frozen_drawn_element_detached_gc_and_zero_callbacks():
    import gc
    import pandas as pd

    calls = 0

    def build_once():
        def cb(ctx):
            nonlocal calls
            calls += 1
            return Element.rect(10, 20, 30, 40).fill(lp.Color(200, 0, 0)).transform("figure_px")

        df = pd.DataFrame({"x": [1.0]})
        src = lp.Drawing().size(100, 80).add(
            Layer(Element.custom(per="row", build=cb), data=df, x="x", y="x"),
            name="box",
        )
        out = src.render()
        return out.drawn_element(src.element_ref("box"))

    piece = build_once()
    calls_after_freeze = calls
    assert calls_after_freeze >= 1
    gc.collect()

    piece_b_src = lp.Drawing().size(100, 80).add(
        Element.rect(5, 5, 50, 50).fill(lp.Color(0, 120, 220)).transform("figure_px"),
        name="b",
    )
    full_out = piece_b_src.render()
    piece_b = full_out.drawn_element(piece_b_src.element_ref("b"))

    # Direct add, Layer/Group placement, Canvas, and compose.
    q = lp.Drawing().size(160, 120).add(piece)
    base_png = q.encode("png")
    r = q.get_recipe()
    r = r.rename_binding(r.bindings()[0].name, "kept")
    assert r.bindings()[0].requirements[0].value_type == "frozen"
    assert r.build({"kept": piece}).encode("png") == base_png
    assert r.build({"kept": piece_b}).encode("png") != base_png
    assert calls == calls_after_freeze

    # Reject full Output, Composite, DataFrame for fragment binding.
    with pytest.raises(lp.DataError):
        r.build({"kept": full_out})
    with pytest.raises(lp.DataError):
        r.build({"kept": lp.compose(full_out, [])})
    with pytest.raises(lp.DataError):
        r.build({"kept": pd.DataFrame({"x": [1.0]})})

    # Group + Element.frozen placement options.
    from lichtung_plot.composition import CompositionPlan, Placement

    gq = lp.Drawing().size(160, 120).add(
        Layer(Element.group([Element.frozen(piece).at((50, 40), transform="figure_px").anchor("center").offset(4, -3).opacity(0.7)]))
    )
    grec = gq.get_recipe()
    assert grec.build({grec.bindings()[0].name: piece}).encode("png") == gq.encode("png")

    # Canvas and compose entrances.
    cv = lp.Canvas.grid(1, 1).panel(0, 0, piece)
    cv_rec = cv.get_recipe()
    assert cv_rec.build({cv_rec.bindings()[0].name: piece}).encode("png") == cv.encode("png")
    plan = CompositionPlan(lp.Drawing().size(160, 120), [Placement(piece, box=(10, 10, 80, 60))])
    comp_rec = plan.get_recipe()
    assert comp_rec.composition({comp_rec.bindings()[0].name: piece}).compose().encode("png") == plan.compose().encode("png")
    assert calls == calls_after_freeze


def test_round7_wide_temporal_scatter_line_and_parquet(tmp_path):
    import re
    import pandas as pd
    from lichtung_plot.data import TimeValues

    t = 1_800_000_000_000_000_000
    df = pd.DataFrame(
        {
            "t": pd.to_datetime([t, t + 1], unit="ns", utc=True),
            "d": pd.to_timedelta([10, 25], unit="ms").astype("timedelta64[ms]"),
            "a": [1.0, 2.0],
            "b": [3.0, 4.0],
            "site": ["S1", "S2"],
        }
    )
    df_new = pd.DataFrame(
        {
            "b": [6.0, 5.0],
            "site": ["S2", "S1"],
            "d": pd.to_timedelta([30, 50], unit="ms").astype("timedelta64[ms]"),
            "t": pd.to_datetime([t + 100, t + 101], unit="ns", utc=True),
            "a": [2.5, 4.5],
        }
    )

    # Multi-column pandas UTC ns + facet + Full/Style projection.
    p = lp.scatter(df, x="t", y=lp.cols["a", "b"]).facet_column("site").size(1200, 480)
    rec = p.get_recipe()
    assert len(rec.bindings()) == 1
    bn = rec.bindings()[0].name
    norm_svg = lambda raw: re.sub(rb"__lichtung_(?:python|recipe)_key_\d+", b"__key__", raw)
    assert norm_svg(rec.build({bn: df}).encode("svg")) == norm_svg(p.encode("svg"))
    expected_new = lp.scatter(df_new, x="t", y=lp.cols["a", "b"]).facet_column("site").size(1200, 480)
    assert norm_svg(rec.build({bn: df_new}).encode("svg")) == norm_svg(expected_new.encode("svg"))
    style_proj = rec.style()
    assert _recipe_toml(style_proj, tmp_path, "sp.toml") == _recipe_toml(
        p.get_recipe(scope="style"), tmp_path, "sd.toml"
    )
    assert expected_new.copy().apply_style(style_proj).encode("svg") == expected_new.encode("svg")

    # 1-column wide temporal (copies == 1) and pandas timedelta64[ms].
    p1 = lp.scatter(df, x="d", y=lp.cols["a"]).size(640, 380)
    r1 = p1.get_recipe()
    r1_toml = _recipe_toml(r1, tmp_path, "r1.toml")
    assert 'x_type = "duration"' in r1_toml
    assert 'x_duration_unit = "ms"' in r1_toml
    assert r1.build({r1.bindings()[0].name: df_new}).encode("svg") == lp.scatter(df_new, x="d", y=lp.cols["a"]).size(640, 380).encode("svg")

    # Direct TimeValues x with wide columns.
    tv1 = TimeValues.unix_ns("t", [t, t + 1])
    tv2 = TimeValues.unix_ns("t", [t + 20, t + 21])
    pd_direct = lp.scatter(df, x=tv1, y=lp.cols["a", "b"]).size(640, 380)
    rd = pd_direct.get_recipe()
    assert {b.name for b in rd.bindings()} == {"x", "data"}
    assert rd.build({"x": tv2, "data": df_new}).encode("svg") == lp.scatter(df_new, x=tv2, y=lp.cols["a", "b"]).size(640, 380).encode("svg")

    # Uncompressed Parquet disk source rebind with Polars tz-aware Datetime.
    pq_path = tmp_path / "wide_temporal.parquet"
    pl_df = pl.DataFrame(
        {
            "t": pl.Series([t + 500, t + 501], dtype=pl.Datetime("ns", "UTC")),
            "a": [1.5, 2.5],
            "b": [3.5, 4.5],
        }
    )
    pl_df.write_parquet(pq_path, compression="uncompressed")
    p_pq = lp.line(pl_df, x="t", y=lp.cols["a", "b"]).size(640, 380)
    r_pq = p_pq.get_recipe()
    pq_b = r_pq.bindings()[0].name
    assert r_pq.build({pq_b: pl_df}).encode("svg") == p_pq.encode("svg")
    r_pq = r_pq.set_binding_source(pq_b, pq_path)
    assert r_pq.build().encode("svg") == p_pq.encode("svg")


def test_round9_fresh_native_text_compose_plan_recipe_callbacks_and_readback() -> None:
    from lichtung_plot.errors import CancelledError
    from lichtung_plot.operation import CancelToken
    from lichtung_plot.theme import TextTheme

    base = lp.Drawing().size(230, 140).render()
    blank_png = base.encode("png", scale=1)
    serif_theme = TextTheme(
        family="serif",
        font_size=14.0,
        color=lp.Color(20, 40, 60),
        weight="normal",
        line_height=1.2,
    )

    # Element.custom (per="row" and per="group") producing native text: once per unit,
    # zero on subsequent encodes, exact exception propagation, and CancelToken support.
    row_calls: list[tuple[int, ...]] = []

    def row_label(ctx):
        row_calls.append(ctx.row_slots)
        return (
            Element.text(lp.Text(f"Row {ctx.row_slots[0]}", style=serif_theme))
            .transform("figure_px")
            .offset(30, 25 + 30 * ctx.row_slots[0])
        )

    row_layer = Layer(Element.custom(per="row", build=row_label), x=[1.0, 2.0], y=[3.0, 4.0])
    assert row_calls == []
    comp_rows = base.compose(row_layer, at=(10, 10))
    assert set(_svg_texts(comp_rows)) >= {"Row 0", "Row 1"}
    assert row_calls == [(0,), (1,)]
    assert comp_rows.encode("png", scale=1) != blank_png
    assert b"<text" not in comp_rows.encode("svg", preserve_text=False)
    _ = comp_rows.encode("svg", preserve_text=True)
    assert row_calls == [(0,), (1,)]

    grp_calls: list[object] = []

    def grp_label(ctx):
        grp_calls.append(ctx.group)
        return Element.text(f"Group {ctx.group}").transform("figure_px").offset(50, 40)

    grp_layer = Layer(
        Element.custom(per="group", build=grp_label),
        x=[1.0, 2.0, 3.0],
        y=[4.0, 5.0, 6.0],
        group=["male", "female", "female"],
    )
    comp_grp = base.compose(grp_layer, at=(0, 0))
    assert grp_calls == ["male", "female"]
    assert set(_svg_texts(comp_grp)) >= {"Group male", "Group female"}
    _ = comp_grp.encode("png", scale=1)
    assert grp_calls == ["male", "female"]

    def boom(ctx):
        raise RuntimeError("custom text boom")

    with pytest.raises(RuntimeError, match="custom text boom"):
        base.compose(Layer(Element.custom(per="row", build=boom), x=[1.0], y=[2.0]), at=(0, 0))

    token = CancelToken()
    mid_calls: list[tuple[int, ...]] = []

    def cancel_after_first(ctx):
        mid_calls.append(ctx.row_slots)
        token.cancel()
        return Element.text(f"Row {ctx.row_slots[0]}")

    with pytest.raises(CancelledError):
        base.compose(
            Layer(Element.custom(per="row", build=cancel_after_first), x=[1.0, 2.0], y=[3.0, 4.0]),
            at=(0, 0),
            cancel=token,
        )
    assert mid_calls == [(0,)]
