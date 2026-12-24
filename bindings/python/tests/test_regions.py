from lichtung_plot.composition import ImageAsset, compose
from lichtung_plot.layout import Insets, Length
from lichtung_plot.output import ExportRegion


def test_tight_region_applies_the_four_insets_to_their_physical_edges():
    image = ImageAsset.from_svg_bytes(
        b'<svg xmlns="http://www.w3.org/2000/svg" width="6" height="5">'
        b'<rect x="3" y="2" width="1" height="1" fill="red"/></svg>'
    )
    edges = Insets(left=Length.px(2), right=Length.px(3), top=Length.px(1), bottom=Length.px(5))
    view = compose(image, []).pixels(region=ExportRegion.tight().pad(edges)).view
    assert view.shape == (7, 6, 4)
    assert view[1, 2, 3] == 255
