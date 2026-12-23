"""Validate the published Draft 2020-12 projection against the installed native reader.

Development-only dependencies: jsonschema and Python 3.11+ (tomllib).
The fixtures distinguish structural rejection from native reference/data checks.
"""

import json
import os
import subprocess
import sys
import sysconfig
import tempfile
import tomllib
from pathlib import Path

from jsonschema import Draft202012Validator

import lichtung_plot as lp
from lichtung_plot.recipe import Recipe


VERSION = 'recipe_version = "0.7.0"\n'
LINE = '''
[plot]
kind = "line"
input.xy = {binding="data", x="day", y="rain"}
'''
NAMED = '[bindings.data]\npath = "measurements.csv"\n'
DATE_LINE = '''
[bindings.data]
path = "clock.parquet"
[plot]
kind = "line"
input.xy = {binding="data", x="day", x_type="date", y="value"}
[plot.axes.x.time_generation]
kind = "calendar"
unit = "day"
'''


def cases():
    """(name, declaration, schema accepts, read accepts, check succeeds)."""
    point_input = NAMED + '''
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
x={binding="data",key="day"}
y={binding="data",key="rain_mm"}
source_rows={binding="data",key="id"}
'''
    counted = point_input + '''
stat={kind="count_points",missing="omit_null"}
weights={binding="data",key="rain_mm"}
elements=[{kind="point",mappings=[{target="point_size",after_stat={kind="count_points",field="prop"},scale={mode="area",range=[0.0,9.0],domain=[0.0,1.0]}}]}]
'''
    mapped = NAMED + """
[faceted]
layout="row"
[faceted.map]
rows=[{key="site",field={binding="data",key="site"}}]
shrink=false
margins=[{over=["site"]}]
[faceted.map.inputs]
binding="data"
source_rows="id"
fields=[{role="x",kind="numeric",key="day",values="day"},{role="y",kind="numeric",key="rain",values="rain_mm"}]
[faceted.map.draw]
bind={a="x",b="y"}
[faceted.map.draw.recipe]
recipe_version="0.7.0"
bindings={a={},b={}}
plot={kind="scatter",input={xy={x={binding="a"},y={binding="b"}}}}
"""
    symbol = (
        '[bindings.symbol]\n[bindings.xy]\n[plot]\nkind="scatter"\n'
        'input.xy={x={binding="xy"},y={binding="xy"}}\n'
    )
    outline = NAMED + '''
[sources.formula.plot]
kind="drawing"
input.blank={}
primary_present=false
title="O"
[plot]
kind="scatter"
input.xy={binding="data",x="day",y="rain_mm"}
point_shape_override={path={text_outline={source="formula",target="title",space="local"}}}
'''
    panel_outline = '''
[sources.sheet.canvas]
rows=1
columns=1
panels=[{row=0,column=0,name="notes",text={title="O",body="B"}}]
[plot]
kind="drawing"
input.blank={}
primary_present=false
added_layers=[{slot=1,elements=[{kind="path",path={text_outline={source="sheet",panel="notes",target="text_panel_body"}}}]}]
'''
    element_outline = outline.replace('title="O"', '''
[[sources.formula.plot.added_layers]]
slot=3
name="route"
elements=[{kind="path_text",text="O",transform="figure_px",guide={path={commands=[{op="M",x=30,y=60},{op="L",x=200,y=60}]},at={px=20}}}]
''').replace('target="title"', 'target={kind="element",selector={name="route",role="path_text",element_path=[0]}}')
    frames = (
        NAMED + LINE.replace('[plot]', '[definitions.day.plot]').replace('y="rain"', 'y="rain_mm"') +
        '[frames]\ndomains="shared"\nlayout="fixed"\ntransition="cut"\n'
        'items=[{name="1",use="day",duration="0.20s"},{name="2",use="day",duration="0.35s"}]\n'
    )
    cell = '[theme.marks.cells]\ncell_outline='
    band = '[theme.marks.fills.bands.line_band]\noutline='
    density = '[theme.marks.fills.densities.marginal_density]\noutline='
    return [
        ("outline-marker", outline, True, True, True),
        ("outline-element", element_outline, True, True, True),
        ("outline-inner-panel", element_outline.replace('selector={', 'selector={panel=[],'),
         False, False, False),
        ("outline-mixed-members", element_outline.replace('selector={', 'selector={group=[7],row_id=7,'),
         False, False, False),
        ("outline-panel", panel_outline, True, True, True),
        ("outline-wrong-owner", panel_outline.replace("text_panel_body", "title"),
         True, True, False),
        ("outline-panel-segment", panel_outline.replace('panel="notes"', 'panel=[{panel="notes",facet="a"}]'),
         False, False, False),
        ("outline-target-table-alias", outline.replace('target="title"', 'target={kind="title"}'),
         False, False, False),
        ("outline-tick", outline.replace('target="title"', 'target={kind="tick_label",axis={side="top"},index=1}'),
         True, True, False),
        ("outline-mixed-target", outline.replace('target="title"', 'target={kind="row_title",row=1,index=0}'),
         False, False, False),
        ("outline-guide-title", outline.replace('target="title"', 'target={kind="guide",section=1,role="title",index=2}'),
         False, False, False),
        ("outline-scale", outline.replace('target="title"',
         'target={kind="scale",scale={layer=2,channel="point_color",component=1},role="number",index=1}'),
         True, True, False),
        ("outline-mixed", outline.replace("text_outline=", 'binding="data",text_outline='),
         False, False, False),
        ("outline-target", outline.replace('target="title"', 'target="tick"'),
         False, False, False),
        ("outline-space", outline.replace('space="local"', 'space="data"'),
         False, False, False),
        ("outline-asset", outline.replace('source="formula"', 'source="flat"')
         + '[sources.flat]\nasset="missing.svg"\n', True, False, False),
        ("path-binding", symbol + 'point_shape_override={path={binding="symbol",key="Q"}}\n',
         True, True, False),
        ("mixed-path", symbol + 'point_shape_override={path={binding="symbol",commands=[]}}\n',
         False, False, False),
        ("style-path-binding", '[plot]\nscope="style"\nkind="scatter"\ntheme={preset="chi"}\n'
         'point_shape_override={path={binding="symbol"}}\n', False, False, False),
        ("theme-preset", '[theme]\npreset="nature"\n[theme.axes]\ngrid=false\n', True, True, True),
        ("theme-moved-band", '[theme]\npreset="nature"\nreading="paper"\n[theme.marks.fills.bands.regression_band]\nbase={preset="nature",role="line_band"}\noutline=false\n', True, True, True),
        ("theme-moved-line", '[theme.marks.data_lines.path_line]\nbase={preset="chi",role="series_line",reading="paper",size_role="path_line"}\n', True, True, True),
        ("theme-invalid-role", '[theme.marks.fills.bands.line_band]\nbase={preset="nature",role="series_line"}\n', False, False, False),
        ("theme-size-without-reading", '[theme.marks.data_lines.path_line]\nbase={preset="nature",role="series_line",size_role="path_line"}\n', False, False, False),
        ("theme-internal-source", '[theme.color_scales]\nqualitative_explicit=false\n', False, False, False),
        ("theme-pen-missing-color", cell + '{base={reading="paper"}}\n', False, False, False),
        ("theme-pen-width-only", cell + '{base={reading="paper"},width=1.2}\n', False, False, False),
        ("theme-pen-color", cell + '{base={reading="paper"},color="#18508C"}\n', True, True, True),
        ("theme-pen-color-width", cell + '{base={reading="paper"},color="#18508C",width=1.2}\n',
         True, True, True),
        ("theme-pen-missing-alpha", band + '{kind="mapped",base={reading="paper"}}\n',
         False, False, False),
        ("theme-pen-missing-kind", density + '{base={reading="paper"},alpha=0.6}\n',
         False, False, False),
        ("theme-pen-mapped-width-only", density + '{kind="mapped",base={reading="paper"},width=1.2}\n',
         False, False, False),
        ("theme-pen-mapped-alpha", band + '{kind="mapped",base={reading="paper"},alpha=0.6}\n',
         True, True, True),
        ("theme-pen-mapped-width", band + '{kind="mapped",base={reading="paper"},alpha=0.6,width=1.2}\n',
         True, True, True),
        ("theme-pen-fixed-stroke", band + '{kind="fixed",stroke={base={reading="paper"}}}\n',
         False, False, False),
        ("theme-pen-preset-color", cell + '{base={preset="nature",role="box_body",reading="paper"}}\n',
         True, True, True),
        ("theme-pen-preset-mapped", band + '{base={preset="chi",role="matrix_density",reading="paper"}}\n',
         True, True, True),
        ("theme-pen-inherited-color", '[theme.marks.cells]\nmissing_key_outline={width=1.2}\n',
         True, True, True),
        ("theme-pen-inherited-mapped", density + '{width=1.2}\n', True, True, True),
        ("theme-override", '[theme.typography.root.title]\nfont_size=19.5\n', True, True, True),
        ("typed-prose", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + r'''
title={runs=[{plain="H",style={font_style="italic",color="#18508C"}},{subscript="2"},{math='\ratio{1}{2}',macros={'\ratio'='\frac{#1}{#2}'},display=true}]}
subtitle={markup={syntax="mathtext",source="Original $a$"}}
caption={layout={}}
''', True, True, True),
        ("mixed-run-size", NAMED + LINE + 'title={runs=[{plain="x",style={font_size=10,relative_size=1}}]}\n',
         False, False, False),
        ("text-fields-headerless", '''
[bindings.data]
path = "raw.tsv"
has_header = false
key_map = {day={index=0},rain={index=-1}}
[[bindings.data.schema]]
source = {index=-1}
dtype = "f64"
[[bindings.data.null_values]]
source = {index=1}
values = ["NA"]
''' + LINE, True, True, True),
        ("text-fields-mixed", NAMED + '''
schema = [{source="day",dtype="i8"}, {source={index=-3},dtype="f64"}]
null_values = [{source={key="day"},values=[]}, {source={index=1},values=["NA"]}]
column_units = [{source={index=1},unit="mm"}]
key_map = {rain={index=-3}}
''' + LINE, True, True, True),
        ("text-fields-empty", NAMED + 'schema=[]\nnull_values=[]\nkey_map={rain="rain_mm"}\n'
         + LINE, True, True, True),
        ("text-fields-empty-map", NAMED + 'schema={}\nnull_values={}\nkey_map={rain="rain_mm"}\n'
         + LINE, True, True, True),
        ("text-fields-overlap", NAMED + '''
schema=[{source="day",dtype="i32"},{source={index=-4},dtype="i32"}]
key_map={rain="rain_mm"}
''' + LINE, True, True, False),
        ("text-fields-duplicate", NAMED + '''
null_values=[{source="day",values=[]},{source={key="day"},values=["NA"]}]
''' + LINE, True, False, False),
        ("text-fields-type-range", NAMED + '''
schema=[{source={index=-2},dtype="u8"}]
key_map={rain="id"}
''' + LINE, True, True, False),
        *[(f"text-fields-invalid-{i}", NAMED + option + "\n" + LINE, False, False, False)
          for i, option in enumerate([
              'schema=[{source={index=true},dtype="f64"}]',
              'schema=[{source={key=1},dtype="u8"}]',
              'schema=[{source={key="day",index=0},dtype="u8"}]',
              'schema=[{source={keys=["day"]},dtype="u8"}]',
              'schema=[{source={index=0}}]',
              'schema=[{source={},dtype="i8"}]',
              'null_values=[{source={indices=[0]},values=[]}]',
              'null_values=[{source={indices={start=0,stop=1}},values=[]}]',
              'null_values=[{source={numeric_only=true},values=[]}]',
              'null_values=[{source={all=true},values=[]}]',
              'null_values=[{source={index=0},values="NA"}]',
              'null_values=["NA",{source="day",values=[]}]',
              'null_values=[{source="day",values=[],extra=true}]',
          ])],
        ("short-source", '''
[bindings]
path = "measurements.csv"
schema = {id="u64"}
null_values = ["NA"]
key_map = {rain={key="rain_mm"}}
[plot]
kind = "line"
input.xy = {x="day", y="rain"}
[output]
action = "image"
image = "figure.svg"
''', True, True, True),
        ("named-source-literal-keys", '''
[bindings]
path = {path="measurements.csv"}
schema = {binding="path"}
null_values = {}
key_map = {}
[plot]
kind = "line"
input.xy = {binding="schema", x="day", y="rain_mm"}
''', True, True, True),
        ("mapped-local-bindings", mapped, True, True, True),
        ("mapped-missing-projection", mapped.replace('b="y"', 'wrong="y"'), True, False, False),
        ("mixed-source", '[bindings]\npath="measurements.csv"\nother={}\n' + LINE, False, False, False),
        ("source-cycle", '[bindings.data]\nbinding="other"\n[bindings.other]\nbinding="data"\n' + LINE,
         True, False, False),
        ("unknown-binding", LINE, True, False, False),
        ("reader-declarations", '''
[bindings]
csv = {path="a.csv", format="csv", encoding="UTF-8", has_header=true}
tsv = {path="a.tsv", delimiter="\\t"}
json = {path="a.json"}
npy = {path="a.npy"}
npz = {path="a.npz"}
parquet = {path="a.parquet"}
[theme]
preset="science"
''', True, True, True),
        ("pending-key", '''
[bindings.data]
[plot]
kind="line"
input.xy = {binding="data", x={key={}}, y={key=["station", {integer="9007199254740993"}]}}
''', True, True, False),
        ("selector-conflict", NAMED + LINE.replace('x="day"', 'x={key="day",index=0}'), False, False, False),
        ("vector-collection-conflict", NAMED + LINE.replace('x="day"', 'x={all=true}'), False, False, False),
        ("collection-discovery", '''
[bindings.data]
path="measurements.csv"
[plot]
kind="line"
input.indexed={binding="data",y={numeric_only=true}}
''', True, True, True),
        ("integer-column-selectors", '''
[bindings.data]
path="measurements.csv"
[bindings.alpha]
path="alpha.csv"
[plot]
kind="line"
input.wide={binding="data",x="day",y={indices=[2,1]}}
line_alpha={kind="keyed",binding="alpha",values="quality",keys=[{field="Variable",values="position",column_key="position"}]}
''', True, True, True),
        ("named-column-selector-namespace", '''
[bindings.data]
path="measurements.csv"
[bindings.alpha]
path="alpha.csv"
[plot]
kind="line"
input.wide={binding="data",x="day",y={indices=[2,1]}}
line_alpha={kind="keyed",binding="alpha",values="quality",keys=[{field="Variable",values="position",column_key=[{index=1,key="rain_mm"},{index=2,key="id"}]}]}
''', True, True, True),
        ("invalid-column-selector-namespace", '''
[bindings.data]
[bindings.alpha]
[plot]
kind="line"
input.wide={binding="data",x="day",y={indices=[2,1]}}
line_alpha={kind="keyed",binding="alpha",values="quality",keys=[{field="Variable",values="position",column_key=[{index=1,key="rain_mm"},{index=1,key="id"}]}]}
''', True, False, False),
        ("invalid-column-selector-kind", '''
[bindings.data]
[bindings.alpha]
[plot]
kind="line"
input.wide={binding="data",x="day",y={indices=[2,1]}}
line_alpha={kind="keyed",binding="alpha",values="quality",keys=[{field="Variable",values="position",column_key=true}]}
''', False, False, False),
        ("multiple-input-modes", NAMED + LINE + 'input.indexed={binding="data",y={all=true}}\n',
         False, False, False),
        ("family-input-conflict", NAMED + LINE.replace('kind = "line"', 'kind = "heatmap"'), False, False, False),
        ("family-axis-conflict", '''
[bindings.data]
[plot]
kind="heatmap"
input.cells={binding="data",x="x",y="y",fill="z"}
axes.x.window=[0,1]
''', False, False, False),
        ("unsupported-family-field", NAMED + LINE + 'histogram_bins={count=3}\n', False, False, False),
        ("bar-independent-interval", '''
[bindings.data]
[plot]
kind="bar"
input.estimates_with_intervals={binding="data",category="site",value="mean",lower="q1",upper="q3"}
''', True, True, False),
        ("horizontal-bar-missing-interval", '''
[bindings.data]
[plot]
kind="horizontal_bar"
input.estimates_with_intervals={binding="data",category="site",value="mean"}
''', False, False, False),
        ("bar-interval-with-reducer", '''
[bindings.data]
[plot]
kind="bar"
input.estimates_with_intervals={binding="data",category="site",value="mean",lower="q1",upper="q3",error_bar={kind="hidden"}}
''', False, False, False),
        ("reducer-bootstrap-default", '''
[bindings.data]
path="measurements.csv"
[plot]
kind="bar"
input.samples={binding="data",category="site",value="rain_mm",error_bar={kind="confidence_interval",resamples=10}}
''', True, True, True),
        ("reducer-conflict", '''
[bindings.data]
[plot]
kind="bar"
input.samples={binding="data",category="site",value="rain_mm",error_bar={kind="confidence_interval",algorithm="student_t",resamples=10}}
''', False, False, False),
        ("coefficient-estimates", '''
[bindings.data]
[plot]
kind="coefficient"
input.estimates={binding="data",term="term",estimate="estimate"}
''', True, True, False),
        ("coefficient-intervals", '''
[bindings.data]
[plot]
kind="coefficient"
input.intervals={binding="data",term="term",estimate="estimate",lower="lower",upper="upper"}
''', True, True, False),
        ("coefficient-missing-bounds", '''
[bindings.data]
[plot]
kind="coefficient"
input.intervals={binding="data",term="term",estimate="estimate"}
''', False, False, False),
        ("coefficient-estimates-with-bounds", '''
[bindings.data]
[plot]
kind="coefficient"
input.estimates={binding="data",term="term",estimate="estimate",lower="lower",upper="upper"}
''', False, False, False),
        ("style", '[plot]\nscope="style"\nkind="line"\ntheme={preset="chi"}\naxes.x.format={precision={fractional=3}}\n',
         True, True, True),
        ("style-cell-format-hidden", '[plot]\nscope="style"\nkind="heatmap"\ntheme={preset="chi"}\nheatmap_annotations=false\ncell_value_format={precision={fractional=1}}\n',
         True, True, True),
        ("style-estimate-visibility-only", '[plot]\nscope="style"\nkind="coefficient"\ntheme={preset="chi"}\nestimate_labels=true\n',
         True, True, True),
        ("legacy-coupled-cell-format", '[plot]\nscope="style"\nkind="heatmap"\ntheme={preset="chi"}\nheatmap_annotations={precision={fractional=1}}\n',
         False, False, False),
        ("style-wrong-numeric-target", '[plot]\nscope="style"\nkind="line"\ntheme={preset="chi"}\ncell_value_format={precision={fractional=1}}\n',
         False, False, False),
        ("alpha-guide-format", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + 'line_alpha_label_format={precision={fractional=1}}\n',
         True, True, True),
        ("style-alpha-guide-format", '[plot]\nscope="style"\nkind="line"\ntheme={preset="chi"}\npoint_alpha_label_format={prefix="raw:"}\n',
         True, True, True),
        ("style-wrong-alpha-target", '[plot]\nscope="style"\nkind="scatter"\ntheme={preset="chi"}\nline_alpha_label_format={precision={fractional=1}}\n',
         False, False, False),
        ("mapped-matrix-is-not-drawing-editable", NAMED + '''
[plot]
kind="matrix"
input.columns={binding="data",variables={keys=["day","rain_mm"]}}
matrix.lower.mark="blank"
drawing_editable=true
''', False, False, False),
        ("matrix-tick-formats", '''
[bindings.data]
path="measurements.csv"
[plot]
kind="matrix"
input.columns={binding="data",variables={keys=["day","rain_mm"]}}
matrix_tick_formats=[{variable="rain_mm",format={precision={fractional=1}}}]
''', True, True, True),
        ("matrix-tick-formats-typed-keys", '''
[bindings.data]
[plot]
kind="matrix"
input.columns={binding="data",variables={keys=[1,"1",["sensor",2]]}}
matrix_tick_formats=[
  {variable=1,format={prefix="i:"}},
  {variable="1",format={prefix="s:"}},
  {variable=["sensor",2],format={prefix="t:"}},
]
''', True, True, False),
        ("matrix-tick-formats-duplicate", '''
[bindings.data]
path="measurements.csv"
[plot]
kind="matrix"
input.columns={binding="data",variables={keys=["day","rain_mm"]}}
matrix_tick_formats=[
  {variable="day",format={prefix="a:"}},
  {variable="day",format={prefix="b:"}},
]
''', True, False, False),
        ("matrix-tick-formats-wrong-family", NAMED + LINE + 'matrix_tick_formats=[{variable="day",format={precision={fractional=1}}}]\n',
         False, False, False),
        ("style-matrix-tick-formats", '''
[plot]
scope="style"
kind="matrix"
theme={preset="chi"}
matrix_tick_formats=[
  {variable="rain_mm",format={precision={fractional=2}}},
  {variable=0,format={prefix="c:"}},
]
''', True, True, True),
        ("style-matrix-tick-formats-wrong-family", '[plot]\nscope="style"\nkind="line"\ntheme={preset="chi"}\nmatrix_tick_formats=[{variable="day",format={precision={fractional=1}}}]\n',
         False, False, False),
        ("style-missing-theme", '[plot]\nscope="style"\nkind="line"\n', False, False, False),
        ("style-scientific-window", '[plot]\nscope="style"\nkind="line"\ntheme={}\naxes.x.window=[0,1]\n',
         False, False, False),
        ("style-local-incomplete-theme", '[plot]\nscope="style"\nkind="line"\ntheme={}\ntitle={style={font_size=14}}\n',
         False, False, False),
        ("layout", '''
[canvas]
scope="layout"
rows=1
columns=2
theme={preset="nature"}
default_theme=false
[[canvas.panels]]
row=0
column=0
name="overview"
[[canvas.panels]]
row=0
column=1
reserve={min_width=80,min_height=60}
''', True, True, True),
        ("layout-with-content", '''
[canvas]
scope="layout"
rows=1
columns=1
[[canvas.panels]]
row=0
column=0
text={title="Title",body="Body"}
''', False, False, False),
        ("canvas-collection-full", '''
[canvas]
rows=1
columns=1
auto_panel_tags={kind="lower_alpha",prefix="(",suffix=")",start=2,direction="right_to_left",nested="restart"}
collect_axes="x"
collect_axis_titles="both"
[[canvas.panels]]
row=0
column=0
vacant=true
''', True, True, True),
        ("canvas-collection-layout", '''
[canvas]
scope="layout"
rows=1
columns=1
collect_axes="y"
collect_axis_titles="x"
[[canvas.panels]]
row=0
column=0
name="overview"
''', True, True, True),
        ("canvas-collection-invalid-policy", '''
[canvas]
rows=1
columns=1
collect_axes="diagonal"
[[canvas.panels]]
row=0
column=0
vacant=true
''', False, False, False),
        ("style-canvas-collection-policy", '''
[canvas]
scope="style"
theme={preset="chi"}
collect_axes="x"
''', False, False, False),
        ("full-vacant", '''
[canvas]
rows=1
columns=1
[[canvas.panels]]
row=0
column=0
vacant=true
''', True, True, True),
        ("full-missing-content", '''
[canvas]
rows=1
columns=1
[[canvas.panels]]
row=0
column=0
name="overview"
''', False, False, False),
        ("borrowed-slot", '''
[canvas]
rows=1
columns=1
[[canvas.panels]]
row=0
column=0
reserve={min_width=80,min_height=60}
[[canvas.panels]]
asset="asset.svg"
box={box={role="slot",row=0,column=0},inset={px=2}}
''', True, True, True),
        ("free-canvas-placement", '''
[canvas]
rows=1
columns=1
[[canvas.panels]]
asset="asset.svg"
box=[0,0,80,60]
''', True, True, True),
        ("composition", '''
[base]
asset="asset.svg"
[[placements]]
asset="asset.svg"
box=[0,0,40,30]
fit="cover"
position="25% -3px"
[output]
action="image"
image="out.png"
image_options={device="png",scale=1,region={kind="tight",pad=2}}
''', True, True, True),
        ("chained-native", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + '''
[base]
native=true
[[composition.steps]]
expand_canvas=true
placements=[{asset="asset.svg",at=[20,30],anchor="center"}]
[[composition.steps]]
placements=[]
''', True, True, True),
        ("point-box-conflict", '[base]\nasset="asset.svg"\n[[placements]]\nasset="asset.svg"\nat=[0,0]\nbox=[0,0,40,30]\n',
         False, False, False),
        ("inapplicable-placement-option", '[base]\nasset="asset.svg"\n[[placements]]\nasset="asset.svg"\nat=[0,0]\nfit="cover"\n',
         False, False, False),
        ("typed-content", '''
[bindings.native]
[base]
native={binding="native",scope=false,verbatim_label=false,value_name=false}
''', True, True, False),
        ("definitions", '''
[bindings.data]
path="measurements.csv"
[bindings.next]
binding="data"
[definitions.trend.plot]
kind="line"
input.xy={binding="data",x="day",y="rain_mm"}
[definitions.second]
use="trend"
binding_map={data="next"}
[canvas]
rows=1
columns=1
[[canvas.panels]]
row=0
column=0
use="second"
''', True, True, True),
        ("definition-cycle", '[theme]\n[definitions.a]\nuse="b"\n[definitions.b]\nuse="a"\n',
         True, False, False),
        ("definition-source-conflict", '[theme]\n[definitions.a]\nuse="b"\nasset="asset.svg"\n',
         False, False, False),
        ("timed-layout", frames +
         '[output]\naction="animation"\nanimation="run.png"\nlayout_target={frame="1"}\nanimation_options={device="apng",loop_count=3}\n',
         True, True, True),
        ("timed-archive", frames +
         '[output]\naction="animation"\nanimation="run.zip"\nanimation_options={device="zip",image={device="png",scale=1}}\n',
         True, True, True),
        ("timed-player", frames +
         '[output]\naction="animation"\nanimation="run.html"\nanimation_options={device="html",playback="video",video="webm"}\n',
         True, True, True),
        ("timed-movie", frames +
         '[output]\naction="animation"\nanimation="run.mp4"\nanimation_options={device="mp4",fps=20}\n',
         True, True, True),
        ("rational-timeline", frames.replace("0.20s", "1/30s") +
         '[output]\naction="animation"\nanimation="run.mov"\nanimation_options={device="mov",fps="30000/1001"}\n',
         True, True, True),
        ("zero-time-denominator", frames.replace("0.20s", "1/0s"), False, False, False),
        ("zero-fps-denominator", frames +
         '[output.animation_options]\ndevice="webm"\nfps="25/0"\n', False, False, False),
        ("movie-with-loop", frames + '[output.animation_options]\ndevice="webm"\nloop_count=2\n',
         False, False, False),
        ("sub-nanosecond", frames.replace("0.20s", "0.0000000001s"), False, False, False),
        ("zero-duration", frames.replace("0.20s", "0.000s"), False, False, False),
        ("repeated-frame-name", frames.replace('name="2"', 'name="1"'), True, False, False),
        ("frame-without-duration", frames.replace(',duration="0.20s"', ''), False, False, False),
        ("non-cut", frames.replace('transition="cut"', 'transition="linear"'), False, False, False),
        ("pages-layout", NAMED + LINE.replace('[plot]', '[definitions.daily.plot]').replace('y="rain"', 'y="rain_mm"') +
         '[pages]\nitems=[{name="1",use="daily"},{use="daily"}]\n[output]\naction="pages"\npages="report.pdf"\nlayout_target={page="1"}\npages_options={text="embedded"}\n',
         True, True, True),
        ("single-page-encoder", '[pages]\nitems=[{frozen={binding="p"}}]\n[output]\npages_options={device="png"}\n',
         False, False, False),
        ("boolean-page", NAMED + LINE + '[output]\nlayout_target={page=true}\n',
         False, False, False),
        ("pgf-source", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') +
         '[output]\naction="image"\nimage="line.pgf"\nimage_options={device="pgf",text="outline",graphics="vector_only"}\n',
         True, True, True),
        ("pgf-bundle", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') +
         '[output]\naction="image"\nimage="group.zip"\nimage_options={device="pgf_bundle",text="document",graphics="mixed",raster_dpi=192}\n',
         True, True, True),
        ("pgf-wrong-text", NAMED + LINE + '[output.image_options]\ndevice="pgf"\ntext="embedded"\n',
         False, False, False),
        ("pgf-bundle-strict-dpi", NAMED + LINE + '[output.image_options]\ndevice="pgf_bundle"\ngraphics="vector_only"\nraster_dpi=192\n',
         False, False, False),
        ("pgf-bundle-pages", '[pages]\nitems=[{frozen={binding="p"}}]\n[output]\npages_options={device="pgf_bundle"}\n',
         False, False, False),
        ("pictex-image", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') +
         '[output]\naction="image"\nimage="plot.tex"\nimage_options={device="pictex",mode="color_package",text="document"}\n',
         True, True, True),
        ("pictex-pages", NAMED + LINE.replace('[plot]', '[definitions.daily.plot]').replace('y="rain"', 'y="rain_mm"') +
         '[pages]\nitems=[{use="daily"},{use="daily"}]\n[output]\naction="pages"\npages="plates.tex"\npages_options={device="pictex",mode="pure",text="document"}\n',
         True, True, True),
        ("pictex-wrong-text", NAMED + LINE + '[output.image_options]\ndevice="pictex"\ntext="outline"\n',
         False, False, False),
        ("pictex-wrong-mode", NAMED + LINE + '[output.image_options]\ndevice="pictex"\nmode="rgb"\n',
         False, False, False),
        ("lossless-quality", NAMED + LINE + '[output.image_options]\ndevice="webp"\nlossless=true\nquality=80\n',
         False, False, False),
        ("jpeg-quality", NAMED + LINE + '[output.image_options]\ndevice="jpeg"\nquality=101\n',
         False, False, False),
        ("lzw-tiff", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + '[output]\naction="image"\nimage="rain.tif"\nimage_options={compression="lzw",dpi=144}\n',
         True, True, True),
        ("compressed-anchors", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + '[output]\naction="image"\nimage="chart.svg.gz"\nimage_options={compression_level=9,emit_element_ids=true}\n',
         True, True, True),
        ("plain-pixmap", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + '[output]\naction="image"\nimage="result.ppm"\nimage_options={encoding="p3",transfer="srgb",maxval=1023}\n',
         True, True, True),
        ("invalid-sgi-density", NAMED + LINE + '[output.image_options]\ndevice="sgi"\ndpi=200\n',
         False, False, False),
        ("wrong-bmp-depth", NAMED + LINE + '[output.image_options]\ndevice="bmp"\nbit_depth=16\n',
         False, False, False),
        ("pdf-properties", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + '[output]\naction="image"\nimage="result.pdf"\n[output.image_options.metadata]\ntitle="温度"\nkeywords=["first, second", "third"]\ncreation_time={timestamp="2026-01-02T03:04:05Z"}\n',
         True, True, True),
        ("mixed-pdf", NAMED + LINE.replace('y="rain"', 'y="rain_mm"') + '[output]\naction="image"\nimage="result.pdf"\nimage_options={text="embedded",graphics="mixed",raster_dpi=192}\n',
         True, True, True),
        ("strict-dpi-conflict", NAMED + LINE + '[output.image_options]\ndevice="pdf"\ngraphics="vector_only"\nraster_dpi=192\n',
         False, False, False),
        ("invalid-local-dpi", NAMED + LINE + '[output.image_options]\ndevice="svg"\nraster_dpi=0\n',
         False, False, False),
        ("raster-graphics", NAMED + LINE + '[output.image_options]\ndevice="png"\ngraphics="mixed"\n',
         False, False, False),
        ("device-conflict", NAMED + LINE + '[output.image_options]\ndevice="svg"\nscale=2\n',
         False, False, False),
        ("sampling-conflict", NAMED + LINE + '[output.image_options]\ndevice="png"\nwidth=100\nheight=100\n',
         False, False, False),
        ("padding-conflict", NAMED + LINE + '[output.image_options]\nregion={kind="tight",pad=2}\npad=4\n',
         False, False, False),
        ("relative-publication-padding", NAMED + LINE + '[output.image_options]\nregion="tight"\npad={em=1}\n',
         False, False, False),
        ("bare-publication-rectangle", NAMED + LINE + '[output.image_options]\nregion=[0,0,20,20]\n',
         False, False, False),
        ("unknown-root-field", '[theme]\n[future]\n', False, False, False),
        ("competing-roots", NAMED + LINE + '[canvas]\nrows=1\ncolumns=1\n', False, False, False),
        ("temporal-axis-calendar-ticks",
         NAMED + LINE
         + '[plot.axes.x]\nwindow = [{ date = "2024-01-01" }, { date = "2024-04-01" }]\n'
         + '[plot.axes.x.time_generation]\nkind = "calendar"\nunit = "month"\nstep = 1\nformat = "%Y-%m"\n',
         True, True, False),
        ("temporal-axis-invalid-unit",
         NAMED + LINE
         + '[plot.axes.x.time_generation]\nkind = "calendar"\nunit = "fortnight"\n',
         False, False, False),
        ("concise-calendar", DATE_LINE + '''
[plot.axes.x.time_generation.format]
kind = "concise"
locale = "fr"
show_context = true
formats = {day="j%d"}
zero_formats = {day="%d %b"}
context_formats = {day="An %Y", month=""}
''', True, True, True),
        ("concise-elapsed", '''
[bindings.data]
path = "clock.parquet"
[plot]
kind = "line"
input.xy = {binding="data", x="ts", x_type="instant", y="value"}
axes.x.time_generation = {kind="elapsed", elapsed_ns="1", zone="Asia/Shanghai", format={kind="concise", locale="zh-CN", show_context=false, formats={subsecond="%T.%f"}}}
''', True, True, True),
        ("concise-style", '''
[plot]
scope = "style"
kind = "line"
theme = {preset="chi"}
axes.x.time_generation = {format={kind="concise", formats={day="%d"}}}
''', True, True, True),
        ("concise-style-with-locator", '''
[plot]
scope = "style"
kind = "line"
theme = {preset="chi"}
axes.x.time_generation = {kind="calendar", unit="day", format={kind="concise"}}
''', False, False, False),
        ("concise-missing-kind", DATE_LINE + 'format = {locale="fr"}\n',
         False, False, False),
        ("concise-mixed-pattern", DATE_LINE + 'format = {kind="concise", pattern="%Y"}\n',
         False, False, False),
        ("concise-invalid-context-flag", DATE_LINE + 'format = {kind="concise", show_context="true"}\n',
         False, False, False),
        ("concise-invalid-slot", DATE_LINE + 'format = {kind="concise", formats={week="%d"}}\n',
         False, False, False),
        ("concise-empty-zero-format", DATE_LINE + 'format = {kind="concise", zero_formats={day=""}}\n',
         False, False, False),
        ("concise-invalid-context-format", DATE_LINE + 'format = {kind="concise", context_formats={year=1}}\n',
         False, False, False),
        ("concise-invalid-pattern", DATE_LINE + 'format = {kind="concise", formats={day="%Q"}}\n',
         True, False, False),
        ("concise-invalid-locale", DATE_LINE + 'format = {kind="concise", locale="und"}\n',
         True, False, False),
        ("concise-nontemporal-source", DATE_LINE.replace('x="day"', 'x="value"')
         + 'format = {kind="concise"}\n', True, True, False),
        ("nonlinear-scale-breaks-minor-and-guides",
         NAMED + '\n[plot]\nkind = "line"\ninput.xy = {binding="data", x="day", y="rain_mm"}\naspect = "equal"\n'
         + '[plot.axes.x]\nscale = { kind = "symlog", linthresh = 1.0, linscale = 1.0, base = 10.0 }\n'
         + 'reversed = true\nbreaks = [[1.2, 1.5]]\n'
         + 'minor_ticks = { kind = "subdivisions", count = 2, show_labels = true }\n'
         + '[[plot.guides]]\nline = { anchor = [1.0, 3.0], slope = 1.0, space = "data" }\n'
         + '[[plot.guides]]\nx_band = [1.0, 2.0]\nalpha = 0.2\n',
         True, True, True),
        ("invalid-scale-kind",
         NAMED + LINE
         + '[plot.axes.x]\nscale = { kind = "cubic" }\n',
         False, False, False),
        ("guide-conflicting-facet-and-target",
         NAMED + LINE
         + '[[plot.guides]]\nhorizontal = 3.0\nfacet = "A"\ntarget = "all"\n',
         False, False, False),
        ("secondary-axes-and-triangulated-coords",
         NAMED + '\n[plot]\nkind = "scatter"\ninput.xy = {binding="data", x="day", y="rain_mm"}\n'
         + '[[plot.secondary_axes]]\nside = "top"\nkind = "converted"\n'
         + 'transform = { kind = "affine", scale = 2.0, offset = 1.0 }\nlabel = "Top"\n'
         + '[[plot.secondary_axes]]\nside = "right"\nkind = "independent"\nindependent = {window = [0.0, 100.0]}\n'
         + '[plot.coordinates]\nkind = "triangulated"\nu = [0.0, 4.0, 4.0, 0.0]\nv = [0.0, 0.0, 6.0, 6.0]\n'
         + 'triangles = [[0, 1, 2], [0, 2, 3]]\nx = [0.0, 4.0, 4.0, 0.0]\ny = [0.0, 4.0, 10.0, 6.0]\n',
         True, True, True),
        ("invalid-secondary-axis-side",
         NAMED + LINE
         + '[[plot.secondary_axes]]\nside = "center"\nkind = "independent"\n',
         False, False, False),
        ("drawing-blank-with-axes",
         '[plot]\nkind = "drawing"\ninput.blank = {}\ndrawing_axes = ["x", "y"]\n'
         + '[plot.axes.x]\nwindow = [0.0, 10.0]\n[plot.axes.y]\nwindow = [0.0, 5.0]\n',
         True, True, True),
        ("custom-dashes-line-pattern",
         NAMED + '\n[plot]\nkind = "line"\ninput.xy = {binding="data", x="day", y="rain_mm"}\n'
         + '[[plot.guides]]\nhorizontal = 3.0\npattern = { dashes = [4.0, 2.0, 1.0], offset = -1.0, unit = "line_width" }\n',
         True, True, True),
        ("coincident-point-share", counted, True, True, True),
        ("retained-observation-key", point_input + '''
stat={kind="unique_rows"}
compare_key={binding="data",key="site"}
compare_key_type="category"
elements=[{kind="point",mappings=[{target="x",after_stat={kind="unique_rows",role="x"}}]}]
''', True, True, True),
        ("point-mapping-foreign-producer",
         counted.replace('stat={kind="count_points",missing="omit_null"}', 'stat={kind="unique_rows"}'),
         True, False, False),
        ("point-mapping-ambiguous-field",
         counted.replace('field="prop"', 'field="prop",role="x"'),
         False, False, False),
        ("authored-layer-table-bound", '''
[bindings.layer_0_data]
path="measurements.csv"
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
name="obs"
elements=[{kind="point"}]
x={binding="layer_0_data",key="day"}
y={binding="layer_0_data",key="rain_mm"}
source_rows={binding="layer_0_data",key="id"}
hue={binding="layer_0_data",key="site"}
point_color={kind="numeric",values={binding="layer_0_data",key="rain_mm"}}
point_size={values={binding="layer_0_data",key="day"},scale={mode="area",range=[2.0,8.0]}}
line_width={values={binding="layer_0_data",key="rain_mm"},scale={range=[1.0,4.0]}}
''', True, True, True),
        ("authored-layer-fixed-geometry", '''
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
elements=[
  {kind="rect",x=0.0,y=0.0,width=10.0,height=5.0},
  {kind="point",x=[1.0,2.0],y=[3.0,4.0]},
]
''', True, True, True),
        ("authored-layer-markers-bound", '''
[bindings.layer_0_data]
path="measurements.csv"
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="markers",x={binding="layer_0_data",key="day"},y={binding="layer_0_data",key="rain_mm"},source_rows={binding="layer_0_data",key="id"},symbol={kind="rect",x=-2.0,y=-2.0,width=4.0,height=4.0}}]
''', True, True, True),
        ("authored-layer-temporal-declared", '''
[bindings.layer_0_data]
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="point"}]
x={binding="layer_0_data",key="t"}
x_type="instant"
y={binding="layer_0_data",key="d"}
y_type="duration"
y_duration_unit="ms"
''', True, True, False),
        ("authored-layer-legacy-inline-rejected", '''
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="point"}]
x={kind="numeric",data={name="day",values=[1.0,2.0]}}
y={kind="numeric",data={name="rain_mm",values=[3.0,4.0]}}
''', False, False, False),
        ("authored-layer-markers-legacy-inline-rejected", '''
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="markers",x={kind="numeric",data={name="x",values=[1.0]}},y={kind="numeric",data={name="y",values=[2.0]}},symbol={kind="point"}}]
''', False, False, False),
        ("scientific-overlay-bound-split", '''
[bindings.data]
path="measurements.csv"
[bindings.layer_0_data]
path="measurements.csv"
[plot]
kind="scatter"
input.xy={binding="data",x="day",y="rain_mm"}
facet.column={binding="data",key="site"}
[[plot.added_layers]]
kind="scientific"
slot=0
split={binding="layer_0_data",key="site"}
plot={kind="scatter",input={xy={binding="layer_0_data",x="day",y="rain_mm"}}}
''', True, True, True),
        ("scientific-overlay-legacy-inline-split-rejected", '''
[bindings.data]
path="measurements.csv"
[bindings.layer_0_data]
path="measurements.csv"
[plot]
kind="scatter"
input.xy={binding="data",x="day",y="rain_mm"}
facet.column={binding="data",key="site"}
[[plot.added_layers]]
kind="scientific"
slot=0
split={name="site",keys=["A","A"]}
plot={kind="scatter",input={xy={binding="layer_0_data",x="day",y="rain_mm"}}}
''', False, False, False),
        ("authored-layer-unknown-kind-rejected", '''
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
kind="bogus"
slot=0
elements=[{kind="point"}]
''', False, False, False),
        ("authored-layer-target-split-conflict", '''
[bindings.data]
path="measurements.csv"
[plot]
kind="scatter"
input.xy={binding="data",x="day",y="rain_mm"}
facet.column={binding="data",key="site"}
[[plot.added_layers]]
slot=0
elements=[{kind="point"}]
x={binding="data",key="day"}
y={binding="data",key="rain_mm"}
facet_target={kind="each"}
split={binding="data",key="site"}
''', True, False, False),
        ("authored-layer-partial-endpoints-rejected", '''
[bindings.data]
path="measurements.csv"
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="segment"}]
x0={binding="data",key="day"}
''', True, False, False),
        ("authored-layer-duration-unit-without-duration-rejected", '''
[bindings.data]
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="point"}]
x={binding="data",key="day"}
x_type="numeric"
x_duration_unit="s"
''', True, False, False),
        ("pixel-image-scalar-valid-and-checkable", '''
[bindings.grid]
path="measurements.csv"
[plot]
kind="drawing"
input.blank={}
primary_present=false
axes.x.window=[0.0,2.0]
axes.y.window=[0.0,2.0]
[[plot.added_layers]]
slot=0
elements=[{kind="pixel_image",mode="scalar",values={binding="grid",keys=["day","rain_mm"]},extent=[0.0,2.0,0.0,2.0],origin="lower",sampling="bilinear",stage="values",missing_color="#808080ff"}]
''', True, True, True),
        ("pixel-image-scalar-cross-mode-field-rejected", '''
[bindings.grid]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="pixel_image",mode="scalar",values={binding="grid"},pixels={binding="grid"}}]
''', False, False, False),
        ("pixel-image-bad-extent-length-rejected", '''
[bindings.grid]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="pixel_image",mode="scalar",values={binding="grid"},extent=[0.0,1.0,0.0]}]
''', False, False, False),
        ("pixel-image-unknown-mode-rejected", '''
[bindings.grid]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="pixel_image",mode="indexed",values={binding="grid"}}]
''', False, False, False),
        ("pixel-image-rgba8-unbound-valid-uncheckable", '''
[bindings.pixels]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="pixel_image",mode="rgba8",pixels={binding="pixels"},extent=[0.0,2.0,0.0,2.0],sampling="bilinear"}]
''', True, True, False),
        ("pixel-image-components-valid-and-checkable", '''
[bindings.grid]
path="measurements.csv"
[plot]
kind="drawing"
input.blank={}
primary_present=false
axes.x.window=[0.0,2.0]
axes.y.window=[0.0,2.0]
[[plot.added_layers]]
slot=0
elements=[{kind="pixel_image",mode="components",components={c0={binding="grid",keys=["day","rain_mm"]},c1={binding="grid",keys=["rain_mm","day"]}},scale={kind="table",rows=2,cols=2,entries=["#000000ff","#ff0000ff","#00ff00ff","#ffff00ff"]}}]
''', True, True, True),
        ("pixel-image-components-skipped-key-rejected", '''
[bindings.grid]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="pixel_image",mode="components",components={c1={binding="grid"}},scale={kind="table",rows=2,cols=2,entries=["#000000ff","#ff0000ff","#00ff00ff","#ffff00ff"]}}]
''', True, False, False),
        ("frozen-element-binding-valid-requires-memory", '''
[bindings.kept]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="frozen",frozen={binding="kept"},opacity=0.8,blend="color_dodge",range_effect="exclude",rotation=15.0}]
''', True, True, False),
        ("frozen-element-unknown-fill-rejected", '''
[bindings.kept]
[plot]
kind="drawing"
input.blank={}
primary_present=false
[[plot.added_layers]]
slot=0
elements=[{kind="frozen",frozen={binding="kept"},fill="#ff0000ff"}]
''', False, False, False),
        ("wide-temporal-scatter-instant-valid", '''
[bindings.data]
[plot]
kind="scatter"
input.wide={binding="data",x="t",x_type="instant",y={keys=["a","b"]}}
''', True, True, False),
        ("wide-temporal-line-duration-unit-valid", '''
[bindings.data]
[plot]
kind="line"
input.wide={binding="data",x="d",x_type="duration",x_duration_unit="ms",y={keys=["a","b"]}}
''', True, True, False),
        ("wide-temporal-duration-unit-on-instant-rejected", '''
[bindings.data]
[plot]
kind="scatter"
input.wide={binding="data",x="t",x_type="instant",x_duration_unit="s",y={keys=["a","b"]}}
''', True, False, False),
        ("wide-categorical-x-rejected", '''
[bindings.data]
[plot]
kind="scatter"
input.wide={binding="data",x="site",x_type="category",y={keys=["a","b"]}}
''', False, False, False),
        ("audited-blend-range-effect-image-asset-and-temporal-secondary", '''
[bindings.img]
[plot]
kind="drawing"
input.blank={}
drawing_axes=["x","y"]
primary_present=false
axes.x.window=[{timestamp="2026-01-01T00:00:00.000000000+01:00",timezone={offset_seconds=3600},offset_seconds=3600},{timestamp="2026-01-01T00:00:01.000000000+01:00",timezone={offset_seconds=3600},offset_seconds=3600}]
axes.y.window=[0.0,10.0]
secondary_axes=[{side="top",kind="independent",independent={window=[{date="2026-01-01"},{date="2026-01-10"}],exact_ticks=[{position={date="2026-01-05"},label="mid"}],time_generation={kind="calendar",unit="day",step=2}}}]
[[plot.added_layers]]
slot=0
elements=[{kind="rect",x=0.0,y=1.0,width=2.0,height=3.0,blend="soft_light",rotation=30.0,range_effect="exclude"},{kind="image_asset",asset="asset.svg",range_effect="include"},{kind="image_asset",asset={binding="img"}}]
''', True, True, False),
    ]


def succeeds(action):
    try:
        action()
    except (lp.DataError, lp.RenderError, OSError, KeyError):
        return False
    return True


def verify(schema_path: Path, cli: Path):
    published = schema_path.read_text(encoding="utf-8")
    assert Recipe.schema() + "\n" == published
    schema = json.loads(published)
    Draft202012Validator.check_schema(schema)
    validator = Draft202012Validator(schema)

    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        clock = Path(__file__).resolve().parents[3] / "crates/lichtung-plot-cli/tests/fixtures/clock.parquet"
        (root / "clock.parquet").write_bytes(clock.read_bytes())
        (root / "measurements.csv").write_text(
            "day,rain_mm,id,site\n1,3,9007199254740993,A\n2,4,9007199254740994,A\n",
            encoding="utf-8",
        )
        (root / "raw.tsv").write_text("1\tNA\t3.5\n2\tA\t4.5\n", encoding="utf-8")
        (root / "alpha.csv").write_text("position,quality\n1,0.25\n2,0.75\n",encoding="utf-8")
        (root / "asset.svg").write_text(
            '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="60">'
            '<rect width="80" height="60" fill="red"/></svg>',
            encoding="utf-8",
        )
        fixtures = cases()
        for name, body, structural, readable, checkable in fixtures:
            text = VERSION + body
            path = root / f"{name}.toml"
            path.write_text(text, encoding="utf-8")
            value = tomllib.loads(text)
            actual = validator.is_valid(value)
            assert actual == structural, (name, actual, structural)
            assert succeeds(lambda: Recipe.read(path)) == readable, name
            assert succeeds(lambda: Recipe.read(path).check()) == checkable, name
            result = subprocess.run([str(cli), "check", str(path)], capture_output=True)
            assert (result.returncode == 0) == checkable, (name, result.stderr)
            assert not result.stdout
        print(f"{len(fixtures)} shared native and JSON Schema fixtures passed")
        templates = 0
        for task in Recipe.template_tasks():
            modes = Recipe.template_modes(task)
            assert succeeds(lambda: Recipe.template(task)) == (len(modes) <= 1), task
            for mode in modes or [None]:
                text = Recipe.template(task, input_mode=mode)
                command = [str(cli), "template", task]
                if mode is not None:
                    command.extend(["--input-mode", mode])
                result = subprocess.run(command, capture_output=True, check=True)
                assert result.stdout.decode("utf-8") == text
                assert validator.is_valid(tomllib.loads(text)), (task, mode)
                path = root / "template.toml"
                path.write_text(text, encoding="utf-8")
                Recipe.read(path)
                templates += 1
        print(f"{templates} templates match the published schema and native reader")


if __name__ == "__main__":
    name = "lichtung-plot.exe" if os.name == "nt" else "lichtung-plot"
    cli = Path(sys.argv[2]) if len(sys.argv) > 2 else Path(sysconfig.get_path("scripts")) / name
    verify(Path(sys.argv[1]),cli)
