"""Writes package/voronoi/plugin.json."""
import copy, json, os
from texts_de import DE

def sel(title, desc, mn, mx):
    return {"type": "array", "title": title, "minItems": mn, "maxItems": mx, "description": desc,
            "x-solidcraft-selection": {"version": 1, "accept": ["face"]}}

def num(title, default, mn, mx, desc, unit="mm", section=None, visible=None, integer=False):
    d = {"type": "integer" if integer else "number", "title": title, "default": default,
         "minimum": mn, "maximum": mx, "description": desc}
    if unit:
        d["unit"] = unit
    if section:
        d["x-solidcraft-section"] = section
    if visible:
        d["x-solidcraft-visible-when"] = visible
    return d

def choice(title, default, options, desc=None, section=None, visible=None):
    d = {"type": "string", "title": title, "default": default,
         "oneOf": [{"const": c, "title": t} for c, t in options]}
    if desc:
        d["description"] = desc
    if section:
        d["x-solidcraft-section"] = section
    if visible:
        d["x-solidcraft-visible-when"] = visible
    return d

custom = {"field": "preset", "eq": "custom"}
custom_look = {"field": "look", "eq": "custom"}

props = {
    "scope": choice("Apply to", "selected", [
        ("selected", "Clicked faces"),
        ("all_planar", "All planar faces of the body")],
        "All other faces stay as they are."),
    "faces": sel("Faces", "Click one or more planar faces.", 1, 8),
    "exclude_faces": dict(sel("Excluded faces", "Click the faces that should stay closed.", 0, 16),
                          **{"x-solidcraft-visible-when": {"field": "scope", "eq": "all_planar"}}),
    "preset": choice("Style", "organic", [
        ("organic", "Organic"),
        ("pebble", "Pebble – softly rounded"),
        ("light", "Light – large holes"),
        ("fine", "Filigree – delicate webs"),
        ("coarse", "Honeycomb – regular"),
        ("crystal", "Crystal – sharp edges"),
        ("custom", "Custom style")]),
    "fineness": choice("Pattern size", "medium", [
        ("coarse", "Coarse"), ("medium", "Medium"), ("fine", "Fine"), ("custom", "Custom cell size in mm")],
        "Adapts to the size of the face."),
    "cell_size": num("Cell size", 12, 2, 100, "Smaller = more cells.", visible={"field": "fineness", "eq": "custom"}),
    "seed": num("Variation", 1, 0, 9999, "Another number = another arrangement.", unit=None, integer=True),
    "web": num("Web width", 2.0, 0.6, 20, "Material left between the cells. FDM: at least 1.2 mm, better 1.6–2 mm.", visible=custom),
    "relax": num("Regularity", 3, 0, 15, "0 = wild and random, 2–4 = organic, 8+ = almost honeycomb.", unit=None, visible=custom, integer=True),
    "roundness": num("Roundness", 0.35, 0, 1, "0 = sharp corners, 1 = round pebbles.", unit=None, visible=custom),
    "min_opening": num("Smallest opening", 2.0, 0.3, 30, "Cells that would be narrower stay closed.", visible=custom),
    "gradient": choice("Gradient", "none", [
        ("none", "No gradient"),
        ("linear", "Linear (in one direction)"),
        ("radial", "Radial (from the centre)"),
        ("edge", "From the edge to the centre")],
        "The cell size changes across the face – e.g. small, sturdy cells at the edge."),
    "gradient_factor": num("Gradient strength", 2.0, 1, 5, "Ratio of the largest to the smallest cell.", unit=None,
                           visible={"field": "gradient", "in": ["linear", "radial", "edge"]}),
    "gradient_angle": num("Gradient direction", 0, 0, 360, "Direction of the linear gradient within the face.", unit="°",
                          visible={"field": "gradient", "eq": "linear"}),
    "gradient_invert": {"type": "boolean", "title": "Reverse gradient", "default": False,
                        "description": "Swap small and large cells.",
                        "x-solidcraft-visible-when": {"field": "gradient", "in": ["linear", "radial", "edge"]}},
    "margin": num("Frame width", 3.0, 0, 50, "Closed border along the outer edge of the face."),
    "protect_holes": {"type": "boolean", "title": "Protect holes", "default": True,
                      "description": "Existing holes and cut-outs get a closed ring of material."},
    "hole_margin": num("Ring around holes", 3.0, 0, 30, "Width of the ring around each hole.",
                       visible={"field": "protect_holes", "eq": True}),
    "min_face_area": num("Skip small faces", 400, 0, 100000, "Only with “All planar faces”: smaller faces stay closed.",
                         unit="mm²", visible={"field": "scope", "eq": "all_planar"}),
    "mode": choice("Type", "through", [
        ("through", "Cut through"),
        ("pocket", "Recess"),
        ("raised", "Raised")]),
    "depth": num("Depth / height", 1.2, 0.1, 50, "Ideally a multiple of the layer height.",
                 visible={"field": "mode", "in": ["pocket", "raised"]}),
    "max_cells": num("Max. cells per face", 200, 10, 220, "With more cells the cell size is increased automatically. More than about 220 cells per run are not possible.",
                     unit=None, integer=True),
    "preview_mode": choice("Preview", "auto", [
        ("auto", "Automatic"),
        ("cut", "Always cut"),
        ("lines", "Outline only (fastest)")]),
}

body_props = {
    "body": {"type": "array", "title": "Body / mesh", "minItems": 1, "maxItems": 1,
             "description": "Just click the body or the mesh.",
             "x-solidcraft-selection": {"version": 1, "accept": ["body", "face"]}},
    "style": choice("Type", "skin", [
        ("skin", "Organic, fused (smooth mesh, recommended)"),
        ("tubes", "Tube struts (CAD body)")],
        "Organic gives a smooth mesh for printing, tube struts give a CAD body."),
    "look": choice("Style", "struts", [
        ("struts", "Classic – slender struts"),
        ("skin", "Skin – round holes"),
        ("bone", "Bone – strong nodes, thicker below"),
        ("roots", "Roots – long, flowing strands"),
        ("twist", "Twist – strands spiral around the body"),
        ("swirl", "Swirl – cells follow a flow"),
        ("coral", "Coral – fused, bean-shaped openings"),
        ("wing", "Dragonfly wing – main veins with a fine net"),
        ("lace", "Lace – large cells and finely filled ones"),
        ("foam", "Foam – circular holes, large and small"),
        ("sunflower", "Sunflower – cells in spiral order"),
        ("marble", "Sculpture – few large, uneven openings"),
        ("dissolve", "Dissolve – closed below, open above"),
        ("mosaic", "Mosaic – open cells and domed cushions"),
        ("cushion", "Cushion relief – no holes"),
        ("veins", "Vein relief – no holes"),
        ("hammered", "Hammered relief – no holes"),
        ("filigree", "Filigree – thin webs, thinner wall (resin)"),
        ("robust", "Robust – wide webs for FDM"),
        ("custom", "Custom style – set everything yourself")],
        "Just click through them, the preview shows each style.",
        visible={"field": "style", "eq": "skin"}),
    "fineness": choice("Pattern size", "medium", [
        ("coarse", "Coarse – few large cells"),
        ("medium", "Medium"),
        ("fine", "Fine – many small cells"),
        ("custom", "Custom cell size in mm")],
        "Adapts to the size of the body.",
        visible={"field": "style", "eq": "skin"}),
    "cell_size": num("Cell size", 12, 2, 100, "Average distance between the cells on the surface. Smaller = more cells. Styles with long or filled cells enlarge it to suit.",
                     visible={"any": [{"field": "style", "eq": "tubes"}, {"field": "fineness", "eq": "custom"}]}),
    "seed": num("Variation", 1, 0, 9999, "Another number = another arrangement in the same style.", unit=None, integer=True),
    "web_factor": num("Web thickness", 1.0, 0.4, 2.5, "1 = as the style intends, smaller = more delicate, larger = stronger.", unit=None,
                      visible={"field": "style", "eq": "skin"}),
    "thickness": num("Wall thickness", 1.6, 0.4, 20, "1.6–2.5 mm for normal 3D printing.",
                     visible={"field": "style", "eq": "skin"}),
    "web": num("Web width", 3.0, 0.6, 40, "Visible width of the webs between the openings.",
               visible={"field": "look", "eq": "custom"}),
    "roundness": num("Roundness", 0.4, 0, 1, "0 = angular openings, 1 = round holes. Corners get a true radius, the web width stays the same.", unit=None,
                     visible={"field": "look", "eq": "custom"}),
    "node_boost": num("Thicken nodes", 0.15, 0, 1, "Where three cells meet, the web gets wider (like a fillet). Makes the part stronger.", unit=None,
                      visible={"field": "look", "eq": "custom"}),
    "arrangement": choice("Arrangement", "voronoi", [
        ("voronoi", "Voronoi"),
        ("bubbles", "Round holes (foam)"),
        ("sunflower", "Spiral order (sunflower)")], visible=custom_look),
    "merge_cells": num("Merge cells", 0, 0, 100, "Share of cells that merge with a neighbour into a bean shape.", unit="%", visible=custom_look),
    "lace": num("Fine net in cells", 0, 0, 100, "Share of cells filled with a fine, slightly recessed net.", unit="%", visible=custom_look),
    "web_grad": num("Stronger webs below", 0, 0, 100, "The webs get thicker towards the bottom, as in roots and bones.", unit="%", visible=custom_look),
    "flow": choice("Cell direction", "style", [
        ("style", "As in the style"),
        ("none", "None – even cells"),
        ("vertical", "Stretched upwards"),
        ("ring", "Stretched around"),
        ("spiral", "Spiral"),
        ("swirl", "Free flow")],
        "Stretches the cells in one direction.", visible={"field": "style", "eq": "skin"}),
    "stretch": num("Stretch", 2.2, 1, 3.5, "How much longer than wide the cells get.", unit=None,
                   visible={"field": "flow", "in": ["vertical", "ring", "spiral", "swirl"]}),
    "openings": choice("Openings", "style", [
        ("style", "As in the style"),
        ("all", "All cells open"),
        ("bottom", "Closed below, open above"),
        ("top", "Closed above, open below"),
        ("random", "Some cells closed"),
        ("closed", "None – relief only")],
        "The holes get smaller gradually along the transition.", visible={"field": "style", "eq": "skin"}),
    "fade_amount": num("Closed share", 35, 5, 95, "How much of the height or of the cells is closed.", unit="%",
                       visible={"field": "openings", "in": ["bottom", "top", "random"]}),
    "relief": choice("Relief", "style", [
        ("style", "As in the style"),
        ("none", "None"),
        ("cushion", "Cushion – closed cells bulge out"),
        ("veins", "Veins – webs stand out as ridges"),
        ("hammered", "Hammered – closed cells as dents")],
        visible={"field": "style", "eq": "skin"}),
    "relief_height": num("Relief height", 0, 0, 10, "Height or depth of the relief. 0 = to suit the cell size. Automatically flatter in thin places.",
                         visible={"field": "relief", "in": ["cushion", "veins", "hammered"]}),
    "mirror": choice("Symmetry", "off", [
        ("off", "Off"),
        ("x", "Mirrored left/right (X)"),
        ("y", "Mirrored front/back (Y)")],
        "For symmetric bodies such as chairs, faces and figures.", visible={"field": "style", "eq": "skin"}),
    "open_top": num("Open top", 0, 0, 200, "Cuts the top of the body off by this amount and adds a closed ring below it – for vases and lamps. 0 = closed.",
                    visible={"field": "style", "eq": "skin"}),
    "edge_frame": {"type": "boolean", "title": "Frame edges", "default": True,
                   "description": "On modelled bodies and technical meshes a web runs along every sharp edge – the shape stays clear. No effect on figures.",
                   "x-solidcraft-visible-when": {"field": "style", "eq": "skin"}},
    "finish": choice("Colour / material", "white", [
        ("white", "Porcelain white"), ("black", "Matt black"), ("gold", "Gold"), ("bronze", "Bronze"), ("silver", "Silver"),
        ("terracotta", "Terracotta"), ("sage", "Sage green"), ("none", "Do not change")],
        "Appearance only, the shape stays the same.", visible={"field": "style", "eq": "skin"}),
    "gradient": choice("Cell size gradient", "off", [
        ("off", "Off – same cell size everywhere"),
        ("up", "Fine below, coarse above"),
        ("down", "Fine above, coarse below"),
        ("detail", "Fine on thin parts (ears, paws, legs)"),
        ("waves", "Waves – alternating fine and coarse rings"),
        ("point", "Fine at clicked points")],
        "Redistributes the cells: finer in one place, coarser in another. Their number stays about the same.", visible={"field": "style", "eq": "skin"}),
    "gradient_factor": num("Gradient strength", 2.5, 1, 8, "How much larger the coarsest cells get than the finest.", unit=None,
                           visible={"field": "gradient", "in": ["up", "down", "detail", "waves", "point"]}),
    "attractor": {"type": "array", "title": "Fine spots", "minItems": 0, "maxItems": 6,
                  "description": "Click points on the body where the cells should be finest (e.g. the face).",
                  "x-solidcraft-selection": {"version": 1, "accept": ["face", "body"]},
                  "x-solidcraft-visible-when": {"field": "gradient", "eq": "point"}},
    "strut": num("Strut thickness", 2.0, 0.4, 30, "Diameter of the struts. FDM: at least 1.6 mm, better 2–3 mm.",
                 visible={"field": "style", "eq": "tubes"}),
    "relax": num("Regularity", 3, 0, 10, "0 = wild, 2–4 = organic, 6+ = very regular.", unit=None, integer=True, visible={"any": [{"field": "style", "eq": "tubes"}, custom_look]}),
    "strut_shape": choice("Strut shape", "smooth", [
        ("smooth", "Organic curves"),
        ("straight", "Straight (nodes slightly rounded)")], visible={'field': 'style', 'eq': 'tubes'}),
    "placement": choice("Strut position", "flush", [
        ("flush", "Flush with the outer surface"),
        ("center", "Centred on the surface"),
        ("inside", "Fully inside")],
        "Flush: the lattice is as large as the original.", visible={'field': 'style', 'eq': 'tubes'}),
    "smooth_surface": num("Smooth surface", 3, 0, 20, "Smooths faceted meshes before cutting (passes). 0 = keep the exact shape.",
                          unit=None, integer=True, visible={"field": "style", "eq": "skin"}),
    "keep": {"type": "array", "title": "Click spots", "minItems": 0, "maxItems": 8,
             "description": "The body stays closed there, e.g. a face or a logo.",
             "x-solidcraft-selection": {"version": 1, "accept": ["face", "body"]},
             "x-solidcraft-visible-when": {"field": "style", "eq": "skin"}},
    "keep_radius": num("Radius around the click", 10, 0, 500, "How far it stays closed around each clicked spot.",
                       visible={"field": "style", "eq": "skin"}),
    "overhang": {"type": "boolean", "title": "Limit overhangs (teardrop shape)", "default": False,
                 "description": "Openings in steep walls get a pointed top so that their upper edge is never flatter than 45° – prints without supports. Always on with “Robust”.",
                 "x-solidcraft-visible-when": {"field": "style", "eq": "skin"}},
    "base_height": num("Solid foot", 3, 0.5, 50, "Closed band at the bottom (from the lowest point), so the part stands firmly on the print bed.", visible={"field": "floor", "eq": "closed"}),
    "floor": choice("Floor", "closed", [
        ("closed", "Closed – stands firmly"),
        ("pattern", "With pattern – open all round")],
        "Keep the underside closed or give it the pattern like every other side.", visible={"field": "style", "eq": "skin"}),
    "min_web": num("Minimum web", 1.2, 0.2, 10, "No visible web gets narrower. FDM with a 0.4 mm nozzle: 1.2 mm (3 lines).",
                   visible={"field": "style", "eq": "skin"}),
    "min_wall": num("Minimum wall", 0.8, 0.2, 10, "Only for the warning: thinner places are reported (in narrow spots such as ears the wall is reduced so it does not intersect itself).",
                    visible={"field": "style", "eq": "skin"}),
    "skin_max_cells": num("Max. cells", 500, 8, 2000, "Guards against very large meshes; above it the cell size is increased.",
                          unit=None, integer=True, visible={"field": "style", "eq": "skin"}),
    "quality": choice("Mesh quality", "standard", [
        ("draft", "Draft (fast)"),
        ("standard", "Standard"),
        ("fine", "Fine (smoother, takes longer)")],
        "Size of the triangles. The cells stay in place: “Draft” for trying things out, “Fine” for the final part.", visible={"field": "style", "eq": "skin"}),
    "hide_original": {"type": "boolean", "title": "Hide original", "default": True,
                      "description": "Hide the original body after building (it is kept)."},
    "merge": choice("Join struts", "combine", [
        ("combine", "Join into one body at the end"),
        ("join", "Join step by step"),
        ("separate", "Do not join (each strut its own body)")],
        "If joining fails: try another variation or “Do not join” – slicers merge overlapping bodies when printing.", visible={'field': 'style', 'eq': 'tubes'}),
    "max_cells": num("Max. cells", 100, 8, 115, "Each strut run is a command of its own; more than about 115 cells per run are not possible.",
                     unit=None, integer=True, visible={'field': 'style', 'eq': 'tubes'}),
    "preview_mode": choice("Preview", "lines", [
        ("lines", "Outline struts (fast)"),
        ("full", "Build tubes (slow)")], visible={'field': 'style', 'eq': 'tubes'}),
}

# ---- layout: what is always visible, then folded sections
# (only the first field of a section carries its name. The app remembers per first field whether a section
# was open, so the first fields differ from the ones version 0.7 showed open.)
def layout(p, top, sections):
    for d in p.values():
        d.pop("x-solidcraft-section", None)
    out = {k: p[k] for k in top}
    for name, keys in sections:
        out.update({k: p[k] for k in keys})
        out[keys[0]]["x-solidcraft-section"] = name
        out[keys[0]]["x-solidcraft-section-open"] = False
    assert set(out) == set(p), set(out) ^ set(p)
    return out

props = layout(props,
    ["faces", "preset", "web", "relax", "roundness", "min_opening", "fineness", "cell_size", "mode", "depth", "seed"], [
    ("Whole body", ["scope", "exclude_faces", "min_face_area"]),
    ("Edge & gradient", ["protect_holes", "hole_margin", "margin", "gradient", "gradient_factor", "gradient_angle", "gradient_invert"]),
    ("Advanced", ["max_cells", "preview_mode"]),
])
body_props = layout(body_props,
    ["body", "look", "web", "roundness", "node_boost", "arrangement", "merge_cells", "lace", "web_grad",
     "fineness", "cell_size", "strut", "thickness", "floor", "finish", "seed"], [
    ("Areas without pattern", ["keep_radius", "keep"]),
    ("Adjust style", ["web_factor", "openings", "fade_amount", "relief", "relief_height", "flow", "stretch", "mirror",
                       "gradient", "gradient_factor", "attractor"]),
    ("Shape & foot", ["open_top", "base_height", "edge_frame", "smooth_surface"]),
    ("Printing", ["min_web", "min_wall", "overhang", "quality"]),
    ("Advanced", ["style", "relax", "strut_shape", "placement", "merge", "hide_original", "skin_max_cells", "max_cells", "preview_mode"]),
])

pkg = os.path.join(os.path.dirname(os.path.abspath(__file__)), "package", "voronoi")
def pictures(field, key, prefix):
    for o in field["oneOf"]:
        f = prefix + o["const"] + ".png"
        if os.path.exists(os.path.join(pkg, f)):
            o[key] = f
pictures(body_props["look"], "x-solidcraft-image", "style-")
pictures(props["preset"], "x-solidcraft-image", "face-")
pictures(body_props["finish"], "x-solidcraft-swatch", "color-")

def german(x):
    """the same dialog with German texts"""
    if isinstance(x, list):
        return [german(v) for v in x]
    if not isinstance(x, dict):
        return x
    text = ("title", "description", "label", "x-solidcraft-section", "x-solidcraft-submit-label")
    return {k: DE[v] if k in text and isinstance(v, str) else german(v) for k, v in x.items()}

load_props = {
    "folder": {"type": "string", "title": "Folder", "format": "directory", "x-solidcraft-grant": "read",
               "description": "Folder with your STL or OBJ file. Leave empty to use the plugin's “meshes” folder, which also takes PLY, 3MF and GLB."},
    "file": {"type": "string", "title": "File name", "minLength": 1, "maxLength": 200, "description": "With its ending, e.g. cat.stl."},
    "units": choice("Unit of the file", "mm", [("mm", "Millimetres"), ("cm", "Centimetres"), ("m", "Metres"), ("in", "Inches")],
                    "STL and OBJ files do not say which unit they use. Millimetres are usual."),
    "choose_pattern": {"type": "boolean", "title": "Choose the pattern next", "default": True,
                       "description": "Opens “Voronoi on body” with the loaded mesh."},
}

def entry(name, label, required, properties, submit="Create pattern"):
    return {
        "name": name,
        "effect": "edit",
        "slots": [{"kind": "ribbon", "name": "Model", "label": label}],
        "input_schema": {
            "title": label,
            "x-solidcraft-submit-label": submit,
            "type": "object",
            "x-solidcraft-field-order": "declared",
            "x-solidcraft-sections": "collapsible",
            "required": [required],
            "properties": properties,
        },
    }

# SolidCraft has no translations for plugin dialogs, so each command exists once per language. The "-de"
# entries speak German (src/lib.rs, GERMAN), the others English.
english = [entry("voronoi-face", "Voronoi on face", "faces", props), entry("voronoi-body", "Voronoi on body", "body", body_props),
           entry("voronoi-load", "Load mesh file", "file", load_props, "Load mesh")]
# (no permission to read files in a preview: nothing to show)
english[2]["input_schema"]["x-solidcraft-preview"] = False
entries = english + [{**e, "name": e["name"] + "-de"} for e in german(copy.deepcopy(english))]

manifest = {
    "id": "voronoi",
    "name": "Voronoi Patterns",
    "version": "1.0.0",
    "description": "Shape converter for 3D printing: turns figures, meshes and solids into organic Voronoi parts. 20 styles, live preview, closed areas, floor with or without pattern, loads STL and OBJ. English and German.",
    "capabilities": ["commands@0.2", "folders@0.1", "forms@0.1"],
    "runtime": {
        "module": "voronoi.wasm",
        "permissions": {"command_groups": ["file", "plugin"], "files": [{"name": "meshes", "read": True, "write": True}]},
        "commands": [
            "inspect.classify_points", "inspect.measure", "model.faces",
            "sketch.create", "sketch.project", "sketch.inspect",
            "sketch.line", "sketch.spline.control_point", "sketch.finish",
            "solid.extrude", "plugin.preview",
            "model.mesh", "mesh.reduce", "timeline.delete",
            "sketch.create3d", "sketch.spline3d", "sketch.line3d",
            "solid.pipe", "solid.combine", "browser.visibility",
            "file.insert_mesh", "file.export_stl", "component.delete", "body.rename", "surface.patch", "plugin.grants",
            "component.insert_design", "component.list", "body.edge_lines", "appearance.assign",
        ],
        "entries": entries,
        "ribbon_groups": [{"label": "Voronoi", "icon": "icon-body.svg",
                           "entries": ["voronoi-face", "voronoi-body", "voronoi-load", "-", "voronoi-face-de", "voronoi-body-de", "voronoi-load-de"]}],
        "limits": {"fuel": 100000000000, "memory_mib": 128, "deadline_ms": 30000},
    },
}

out = os.path.join(os.path.dirname(__file__), "package", "voronoi")
os.makedirs(out, exist_ok=True)
with open(os.path.join(out, "plugin.json"), "w", encoding="utf-8") as f:
    json.dump(manifest, f, ensure_ascii=False, indent=2)
print("ok")
