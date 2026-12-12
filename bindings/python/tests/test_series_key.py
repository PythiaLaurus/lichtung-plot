"""Python key presence, exact scalar conversion and attachment transactions."""

from xml.etree import ElementTree

import numpy as np
import pytest

import lichtung_plot as lp
from lichtung_plot.layout import PanelPath


@pytest.mark.parametrize("make", [lp.scatter, lp.line])
def test_series_key_reads_native_text_or_exact_policy_and_rejects_truthiness(make):
    plot = make(x=[1., 2.], y=[3., 1.])
    label = lp.Text.math("x_1", alt="first")
    assert plot.series_key(label) is plot
    copy = plot.copy()
    assert copy.series_key(False).get_series_key() is False
    assert copy.series_key(None).get_series_key() is None
    for invalid, error in [(True, ValueError), (0, TypeError), (np.bool_(False), TypeError)]:
        with pytest.raises(error):
            plot.series_key(invalid)
        with pytest.raises(error):
            plot.overlay(copy, key=invalid)
    assert plot.get_series_key() == label and len(plot.elements()) == 1


def test_attachment_omission_inherits_but_none_restores_automatic_keys():
    def source(name):
        return lp.scatter(x=[1., 2.], y=[3., 1.]).series_key(name)

    host = lp.line(x=[1., 2.], y=[1., 3.])
    host.overlay(source("Inherited"))
    host.overlay(source("Cleared").hue(["Mapped"] * 2), key=None)
    host.overlay(source("Hidden").hue(["Suppressed"] * 2), key=False)
    replaced = source("Original")
    host.overlay(replaced, key=lp.Text("Override"))
    assert replaced.get_series_key() == lp.Text("Original")
    added, reset = source("Added"), source("Reset")
    host.add(added.read_element(added.element_ref()))
    host.add(reset.read_element(reset.element_ref()), key=None)

    svg = host.render().encode("svg", preserve_text=True)
    labels = {node.text for node in ElementTree.fromstring(svg).iterfind(".//{*}text")}
    assert {"Inherited", "Mapped", "Override", "Added"} <= labels
    assert labels.isdisjoint({"Cleared", "Hidden", "Suppressed", "Original", "Reset"})


@pytest.mark.parametrize("edit_source", [False, True])
def test_overlay_rejects_stale_key_when_target_iteration_edits_an_owner(edit_source):
    host = lp.line(x=[1., 2.], y=[1., 3.])
    source = lp.scatter(x=[1., 2.], y=[3., 1.]).series_key("old")
    owner = source if edit_source else host

    def target():
        owner.series_key("inner")
        yield PanelPath.root()

    with pytest.raises(RuntimeError, match="stale"):
        host.overlay(source, target=target())
    assert owner.get_series_key() == lp.Text("inner")
    assert len(host.elements()) == 1
