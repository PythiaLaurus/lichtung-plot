"""Read native figure semantics independently of publication paint order."""

import pytest

import lichtung_plot as lp
from lichtung_plot.output import AccessibilityNode, AccessibilityReport, AccessibilitySummary


def test_frozen_description_and_publication_owners():
    plot = lp.scatter(x=[1, 2, 3], y=[2, 1, 4]).title("Rates")
    assert plot.get_alt_text() is None
    output = plot.alt_text(lp.Text("Peak α")).render()
    assert plot.get_alt_text() == lp.Text("Peak α")
    plot.alt_text("Changed")
    report = output.accessibility()
    assert isinstance(report, AccessibilityReport) and report.has_text
    root, nodes = report.root, report.nodes
    assert isinstance(root, AccessibilityNode) and isinstance(nodes, tuple)
    assert (root.role, root.label, root.alt_text) == ("figure", "Rates", "Peak α")
    assert isinstance(root.children, tuple)
    heading = nodes[root.children[0]]
    assert (heading.role, heading.parent) == ("heading", root.index)
    assert all(i == node.index for i, node in enumerate(nodes))
    assert any(n.role == "series" and n.omitted_markers == 3 for n in nodes)
    assert any(n.role == "tick" and n.axis is not None for n in nodes)
    with pytest.raises(AttributeError):
        root.label = "Edit"

    page = output.publication_page()
    owners = [page.item_node(i) for i, item in enumerate(page.items) if item.kind == "glyph_run"]
    assert heading.index in owners
    assert page.accessibility().node(heading.index).label == "Rates"
    assert page.item_node(len(page.items)) is None


def test_faceted_plot_description_belongs_to_the_group():
    plot = (lp.scatter(x=[1, 2, 3], y=[2, 1, 4]).alt_text("Two sites")
            .facet_column(["East", "West", "East"]))
    output = lp.Canvas.grid(1, 1).size(1000, 500).panel(0, 0, plot).render()
    described = [n for n in output.accessibility().nodes if n.alt_text == "Two sites"]
    assert len(described) == 1 and described[0].role == "panel"


def test_canvas_table_header_associations():
    table = lp.table(rows=[["42"]]).column_headers(["Count"]).row_headers(["East"])
    canvas = lp.Canvas.grid(1, 1).alt_text("Study").panel(0, 0, table.alt_text("Counts"))
    assert canvas.get_alt_text() == lp.Text("Study")
    report = canvas.render().accessibility()
    assert report.root.alt_text == "Study"
    nodes = report.nodes
    cell, = (n for n in nodes if n.role == "cell")
    assert (cell.row, cell.column, cell.span) == (0, 0, (1, 1))
    assert [nodes[i].label for i in report.cell_headers(cell.index)] == ["Count", "East"]
    assert nodes[nodes[cell.parent].parent].alt_text == "Counts"


def test_requested_histogram_domains():
    plot = (lp.histogram(samples=[0., 0.5, 3., 4.]).bins(count=3)
            .stat("density").composite("kde_and_rug"))
    assert all(n.summaries == () for n in plot.render().accessibility().nodes)
    rendered = plot.render_with_results()
    series = next(n for n in rendered.output.accessibility().nodes if n.role == "series")
    domains = rendered.results[0].value.domains()
    assert len(series.summaries) == len(domains) == 3
    for i, summary in enumerate(series.summaries):
        assert isinstance(summary, AccessibilitySummary)
        assert (summary.statistic, summary.bin_stat) == ("histogram", "density")
        assert (summary.result, summary.domain, summary.shape) == (0, i, domains[i].shape)


def test_tagged_cropped_figure_and_svg_share_the_frozen_description():
    from lichtung_plot.layout import Rect
    import gzip
    import xml.etree.ElementTree as ET

    plot = lp.Drawing().size(160, 120).title("Site <A>").alt_text("2 < 3 & 4 > 1")
    out = plot.render()
    plot.alt_text("newer report")
    svg = out.encode("svg", emit_element_ids=True)
    assert gzip.decompress(out.encode("svgz", emit_element_ids=True)) == svg
    root = ET.fromstring(svg)
    ids = {n.attrib["id"]: n for n in root.iter() if "id" in n.attrib}
    assert ids[root.attrib["aria-labelledby"]].text == "Site <A>"
    assert ids[root.attrib["aria-describedby"]].text == out.accessibility().root.alt_text
    raw = out.encode("pdf", tagged=True)
    assert b"/StructTreeRoot" in raw and b"/StructParents" in raw
    assert b"/StructTreeRoot" not in out.encode("pdf")
    blank = out.encode("pdf", tagged=True, region=Rect(200, 200, 40, 40))
    assert b"/StructTreeRoot" in blank and b"/MCID" not in blank
