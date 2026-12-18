"""Python-only connector binding boundaries.

Native geometry, layout attachment, selection, editing and picking remain
covered by core tests; these cases isolate pyclass and Python conversion
behavior added by the adapter.
"""

import pytest

from lichtung_plot import Canvas, DataError, Element, Text
from lichtung_plot.elements import ConnectorSpec, CurveShape
from lichtung_plot.layout import PanelPath, PlacePoint
from lichtung_plot.style import ArrowStyle


def test_connector_spec_readback_and_immutable_edits() -> None:
    start = PlacePoint.xy(1.0, 2.0)
    end = PlacePoint.xy(30.0, 40.0)
    curve = CurveShape(curvature=0.25)
    arrow = ArrowStyle.filled().ends("both")
    link = Element.connector(
        start,
        end,
        shrink_start_px=3.0,
        shrink_end_px=4.0,
        curve=curve,
        arrow=arrow,
    )
    spec = link.get_connector()
    assert isinstance(spec, ConnectorSpec)
    assert (spec.start, spec.end) == (start, end)
    assert (spec.shrink_start_px, spec.shrink_end_px) == (3.0, 4.0)
    assert (spec.curve, spec.arrow) == (curve, arrow)
    assert spec == link.get_connector()

    with pytest.raises(AttributeError):
        spec.shrink_start_px = 0.0  # type: ignore[misc]

    edited = link.with_endpoints(end, start).shrink_px(5.0, 6.0).with_curve(CurveShape())
    edited_spec = edited.get_connector()
    assert edited_spec is not None and edited_spec is not spec
    assert (edited_spec.start, edited_spec.end) == (end, start)
    assert (edited_spec.shrink_start_px, edited_spec.shrink_end_px) == (5.0, 6.0)
    assert (edited_spec.curve, edited_spec.arrow) == (CurveShape(), arrow)
    assert link.get_connector() == spec
    assert (spec.shrink_start_px, spec.shrink_end_px) == (3.0, 4.0)
    assert (spec.curve, spec.arrow) == (curve, arrow)


def test_connector_conversion_error_identity_and_attachment_transaction() -> None:
    page = Canvas.grid(1, 1)
    failure = LookupError("original conversion error")

    class Failing:
        def __float__(self):
            page.title("inner")
            raise failure

    start = PlacePoint.xy(0.0, 0.0)
    end = PlacePoint.xy(10.0, 0.0)
    with pytest.raises(LookupError) as caught:
        Element.connector(start, end, shrink_start_px=Failing())
    assert caught.value is failure
    assert page.get_title() == Text("inner")
    assert page.elements() == ()

    bad = Element.connector(
        PlacePoint.project((0.0, 0.0), panel=PanelPath.root().panel("missing")),
        PlacePoint.xy(10.0, 0.0),
    )
    with pytest.raises((KeyError, DataError)):
        page.add_connector(bad)
    assert page.get_title() == Text("inner")
    assert page.elements() == ()
