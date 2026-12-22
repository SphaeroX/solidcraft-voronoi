"""Packs the plugin and runs test scenarios through solidcraft-cli in a scratch plugins folder.
usage: python tests/run_scenarios.py OUTDIR [scenario ...]"""
import json, os, shutil, subprocess, sys, zipfile

CLI = r"C:\Program Files\SolidCraft\solidcraft-cli.exe"
HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PKG = os.path.join(HERE, "package", "voronoi")
out = os.path.abspath(sys.argv[1])
want = sys.argv[2:]
os.makedirs(out, exist_ok=True)

zp = os.path.join(out, "voronoi.zip")
with zipfile.ZipFile(zp, "w", zipfile.ZIP_DEFLATED) as z:
    for f in os.listdir(PKG):
        z.write(os.path.join(PKG, f), "voronoi/" + f)

chk = subprocess.run([CLI, "plugin", "check", PKG, "--json"], capture_output=True, text=True, encoding="utf-8")
approval = json.loads(chk.stdout)["approval"]

plate = [
    {"command": "solid.box", "params": {"length": 120, "width": 80, "height": 4, "body_name": "P"}},
    {"command": "solid.hole", "params": {"position": [15, 15, 4], "diameter": 6}},
    {"command": "solid.hole", "params": {"position": [105, 65, 4], "diameter": 6}},
    {"command": "solid.fillet", "params": {"edges": [[120, 80, 2], [0, 0, 2], [120, 0, 2], [0, 80, 2]], "radius": 8}},
]
bracket = [  # L-bracket: base 100x60x5, wall 100x5x50 at y 0..5
    {"command": "solid.box", "params": {"length": 100, "width": 60, "height": 5, "body_name": "L"}},
    {"command": "solid.box", "params": {"length": 100, "width": 5, "height": 50, "corner": [0, 0, 0], "body_name": "W"}},
    {"command": "solid.combine", "params": {"target": "L", "tools": ["W"], "operation": "join"}},
    {"command": "solid.hole", "params": {"position": [20, 40, 5], "diameter": 8}},
    {"command": "solid.hole", "params": {"position": [80, 40, 5], "diameter": 8}},
]
P = {"faces": [{"body": "P", "point": [60, 40, 4]}]}
S = {
    "default": (plate, P),
    "pebble_radial": (plate, {**P, "preset": "pebble", "gradient": "radial", "gradient_factor": 2.5, "seed": 7}),
    "fine": (plate, {**P, "preset": "fine", "cell_size": 6}),
    "sharp_wild": (plate, {**P, "preset": "custom", "relax": 0, "roundness": 0, "web": 1.6}),
    "pocket": (plate, {**P, "mode": "pocket", "depth": 1.2, "preset": "coarse"}),
    "raised": (plate, {**P, "mode": "raised", "depth": 1.0, "preset": "light"}),
    "bracket_all": (bracket, {"scope": "all_planar", "faces": [{"body": "L", "point": [50, 30, 5]}],
                              "exclude_faces": [{"body": "L", "point": [50, 30, 0]}], "cell_size": 10, "min_face_area": 1500}),
    "bracket_wall": (bracket, {"faces": [{"body": "L", "point": [50, 5, 30]}], "cell_size": 9, "gradient": "linear", "gradient_angle": 90}),
    "auto": (plate, {**P, "fineness": "medium"}),
    "auto_fine": (plate, {**P, "fineness": "fine", "preset": "pebble"}),
    "auto_coarse": (plate, {**P, "fineness": "coarse", "preset": "coarse"}),
    "crystal": (plate, {**P, "fineness": "medium", "preset": "crystal"}),
    "many": (plate, {**P, "cell_size": 5, "preset": "fine", "max_cells": 220}),
    "preview": (plate, {**P, "cell_size": 5, "max_cells": 220}),
}
BUNNY = os.path.join(os.path.dirname(out), "bunny.stl")
bunny = [{"command": "file.insert_mesh", "params": {"path": BUNNY, "name": "Bunny"}}]
sphere = [{"command": "solid.sphere", "params": {"center": [0, 0, 30], "radius": 30, "body_name": "K"}}]
H = {"body": [{"body": "bunny", "point": [0, 0, 42]}]}
B = {  # entry voronoi-body
    "bunny": (bunny, H),
    "bunny_fine": (bunny, {**H, "cell_size": 8, "strut": 1.6, "seed": 3}),
    "bunny_straight": (bunny, {**H, "strut_shape": "straight", "placement": "center"}),
    "ball": (sphere, {"body": [{"body": "K", "point": [0, 0, 60]}], "cell_size": 14, "strut": 2.5}),
    "bunny_preview": (bunny, H),
    "s3": (bunny, {**H, "seed": 3}),
    "s4": (bunny, {**H, "seed": 4}),
    "s6": (bunny, {**H, "seed": 6, "cell_size": 9}),
    "bunny_join": (bunny, {**H, "merge": "join"}),
    "straight_join": (bunny, {**H, "strut_shape": "straight", "placement": "center", "merge": "join"}),
    "straight_flush": (bunny, {**H, "strut_shape": "straight"}),
    "straight_s2": (bunny, {**H, "strut_shape": "straight", "placement": "center", "seed": 2}),
    "bunny_s2": (bunny, {**H, "seed": 2}),
    "bunny_s5": (bunny, {**H, "seed": 5, "cell_size": 10}),
    # organic skin (style skin)
    "o_bunny": (bunny, H),
    "o_bunny_skin": (bunny, {**H, "look": "skin", "cell_size": 10, "seed": 2}),
    "o_bunny_preview": (bunny, H),
    "o_ball": (sphere, {"body": [{"body": "K", "point": [0, 0, 60]}], "cell_size": 12, "thickness": 2}),
    "o_ball_fine": (sphere, {"body": [{"body": "K", "point": [0, 0, 60]}], "cell_size": 6, "thickness": 1.2}),
    "o_bunny_gradient": (bunny, {**H, "cell_size": 7, "gradient": "up", "gradient_factor": 2.5}),
    "o_ball_point": (sphere, {"body": [{"body": "K", "point": [0, 0, 60]}], "cell_size": 5, "thickness": 1.6,
                               "gradient": "point", "gradient_factor": 3.5, "attractor": [{"body": "K", "point": [30, 0, 30]}]}),
    "o_ball_teardrop": (sphere, {"body": [{"body": "K", "point": [0, 0, 60]}], "cell_size": 12, "thickness": 2, "overhang": True}),
    "o_bunny_keep": (bunny, {**H, "keep": [{"body": "bunny", "point": [-25, -5, 45]}], "keep_radius": 14}),
    "o_ball_robust": (sphere, {"body": [{"body": "K", "point": [0, 0, 60]}], "cell_size": 12, "thickness": 2.4, "look": "robust"}),
    "o_ball_filigree": (sphere, {"body": [{"body": "K", "point": [0, 0, 60]}], "cell_size": 10, "thickness": 1.0, "look": "filigree"}),
}
# own figures and furniture (made by make_figures.py), every style of the gallery at least once
MODELS = os.environ.get("MODELS", "")
def fig(name, big=False):
    f = os.path.join(MODELS, "big" if big else "", name + ".stl")
    return [{"command": "file.insert_mesh", "params": {"path": f, "name": name}}]
def F(name, **kw):
    return {"body": [{"body": name, "point": [0, 0, 50]}], "cell_size": 13, **kw}
FIG = {
    "owl_wing": ("owl", {"look": "wing", "finish": "gold"}), "owl_cushion": ("owl", {"look": "cushion", "mirror": "x"}),
    "cat_swirl": ("cat", {"look": "swirl"}), "cat_dissolve": ("cat", {"look": "dissolve", "finish": "black"}),
    "chair_roots": ("chair", {"look": "roots", "mirror": "x"}), "chair_bone": ("chair", {"look": "bone", "finish": "bronze"}),
    "chair_classic": ("chair", {}), "vase_twist": ("vase", {"look": "twist", "open_top": 4, "finish": "terracotta"}),
    "vase_sunflower": ("vase", {"look": "sunflower", "open_top": 4}), "bust_lace": ("bust", {"look": "lace"}),
    "bust_mosaic": ("bust", {"look": "mosaic"}), "ring_coral": ("torus", {"look": "coral"}), "ring_veins": ("torus", {"look": "veins"}),
    "ring_dents": ("torus", {"look": "hammered"}), "cat_foam": ("cat", {"look": "foam", "gradient": "detail"}),
    "bust_sculpture": ("bust", {"look": "marble"}), "vase_waves": ("vase", {"look": "skin", "gradient": "waves", "gradient_factor": 1.8, "cell_size": 9}),
    "owl_custom": ("owl", {"look": "custom", "web": 3, "merge_cells": 40, "lace": 40, "web_grad": 50, "flow": "vertical", "openings": "random", "relief": "hammered"}),
    "chair_fine": ("chair", {"look": "roots", "quality": "fine"}), "cat_only_relief": ("cat", {"openings": "closed", "relief": "veins", "relief_height": 1.0}),
}
if MODELS:
    for k, (m, kw) in FIG.items():
        B["o_" + k] = (fig(m), F(m, **kw))
    B["o_big_chair"] = (fig("chair", True), F("chair", look="roots"))
    B["o_big_owl"] = (fig("owl", True), F("owl", look="wing"))
CAN = [{"command": "solid.cylinder", "params": {"base": [0, 0, 0], "diameter": 70, "height": 90, "body_name": "D"}},
        {"command": "solid.fillet", "params": {"edges": [[35, 0, 90]], "radius": 8}}]
BLOCK = [{"command": "solid.box", "params": {"length": 90, "width": 60, "height": 50, "body_name": "Q"}},
         {"command": "solid.fillet", "params": {"edges": [[0, 0, 25], [90, 0, 25], [90, 60, 25], [0, 60, 25]], "radius": 12}}]
BIG = [{"command": "solid.sphere", "params": {"center": [0, 0, 100], "diameter": 200, "body_name": "R"}}]
def C(body, pt, **kw):
    return {"body": [{"body": body, "point": pt}], **kw}
B["o_can_swirl"] = (CAN, C("D", [35, 0, 40], look="swirl", open_top=3, finish="terracotta"))
B["o_block_coral"] = (BLOCK, C("Q", [45, 0, 25], look="coral"))
B["o_block_no_frame"] = (BLOCK, C("Q", [45, 0, 25], edge_frame=False, gradient="up"))
B["o_block_scales"] = (BLOCK, C("Q", [45, 0, 25], look="cushion", flow="vertical", stretch=1.8))
# floor with pattern (nothing solid at the bottom) on constructed bodies, figures and reliefs
BOX = [{"command": "solid.box", "params": {"length": 80, "width": 60, "height": 40, "body_name": "Q"}}]
for k, bd, prm in [
    ("box", BOX, C("Q", [40, 0, 20])), ("box_skin", BOX, C("Q", [40, 0, 20], look="skin")),
    ("box_coral", BOX, C("Q", [40, 0, 20], look="coral", open_top=3)),
    ("box_mosaic", BOX, C("Q", [40, 0, 20], look="mosaic")), ("box_cushion", BOX, C("Q", [40, 0, 20], look="cushion")),
    ("box_no_frame", BOX, C("Q", [40, 0, 20], edge_frame=False)), ("box_teardrop", BOX, C("Q", [40, 0, 20], look="robust")),
    ("can", CAN, C("D", [35, 0, 40], look="swirl"))]:
    B["o_floor_" + k] = (bd, {**prm, "floor": "pattern"})
B["o_floor_closed_no_frame"] = (BOX, C("Q", [40, 0, 20], edge_frame=False))
B["o_floor_dents"] = (BOX, C("Q", [40, 0, 20], look="hammered", floor="pattern"))
B["o_floor_plate"] = (plate, {"body": [{"body": "P", "point": [60, 40, 4]}], "floor": "pattern"})
B["o_floor_plate_closed"] = (plate, {"body": [{"body": "P", "point": [60, 40, 4]}]})
B["o_floor_closed"] = (BOX, C("Q", [40, 0, 20]))
if MODELS:
    B["o_floor_cat"] = (fig("cat"), F("cat", floor="pattern"))
    B["o_floor_vase"] = (fig("vase"), F("vase", look="twist", open_top=4, floor="pattern"))
if MODELS:
    B["o_owl_face"] = (fig("owl"), F("owl", look="swirl", keep=[{"body": "owl", "point": [0, -22, 76]}], keep_radius=24, cell_size=11))
B["o_giant"] = (BIG, C("R", [0, 0, 200]))
B["o_giant_wing"] = (BIG, C("R", [0, 0, 200], look="wing", fineness="coarse"))
if MODELS:
    for m, l, x in [("owl", "dissolve", "coarse"), ("vase", "filigree", "medium"), ("bust", "skin", "fine"), ("cat", "robust", "medium"), ("chair", "coral", "medium")]:
        B["o_auto_" + m] = (fig(m), {"body": [{"body": m, "point": [0, 0, 50]}], "look": l, "fineness": x, "mirror": "x"})
for k, (b, prm) in list(B.items()):
    if not k.startswith("o_"):
        B[k] = (b, {"style": "tubes", **prm})
for k, v in S.items():
    if "cell_size" in v[1]:
        v[1].setdefault("fineness", "custom")
tile = [{"command": "solid.box", "params": {"length": 64, "width": 64, "height": 5, "body_name": "P"}},
        {"command": "solid.fillet", "params": {"edges": [[0, 0, 2.5], [64, 0, 2.5], [64, 64, 2.5], [0, 64, 2.5]], "radius": 8}}]
for k in ("organic", "pebble", "light", "fine", "coarse", "crystal"):
    S["tile_" + k] = (tile, {"faces": [{"body": "P", "point": [32, 32, 5]}], "preset": k, "fineness": "custom", "cell_size": 14, "seed": 3})
for k, v in B.items():
    if k.startswith("o_") and "cell_size" in v[1]:
        v[1].setdefault("fineness", "custom")
    S[k] = v
res = {}
def one(name):
    base, params = S[name]
    plug = os.path.join(out, "plugins_" + name)
    shutil.rmtree(plug, ignore_errors=True)
    nz = os.path.join(out, "meshes_" + name)
    os.makedirs(nz, exist_ok=True)
    steps = [{"command": "plugin.install", "params": {"path": zp, "approve": {"fuel": 100000000000, "memory_mib": 128} if os.environ.get("NOGRANT") else {"command_groups": ["file", "plugin"], "fuel": 100000000000, "memory_mib": 128,
                                                                         "folders": [{"name": "meshes", "path": nz, "read": True, "write": True}]}}}]
    steps += base
    entry = ("voronoi-body" if name in B else "voronoi-face") + os.environ.get("LANG_ENTRY", "-de")
    run = {"path": os.path.join(plug, "voronoi"), "approval": approval, "entry": entry, "named": True, "params": params}
    if os.environ.get("ONLYPREV"):
        run["preview"] = True
    if name in ("preview", "bunny_preview", "o_bunny_preview"):
        run["preview"] = True
    if name.startswith("o_") and name != "o_bunny_preview" and not os.environ.get("NOPREV"):
        steps.append({"command": "plugin.run", "params": {**run, "preview": True}})
        steps.append({"command": "edit.undo", "params": {}})
    steps.append({"command": "plugin.run", "params": run})
    steps.append({"command": "inspect.measure", "params": {"summary": True}})
    sp = os.path.join(out, name + ".json")
    json.dump(steps, open(sp, "w"), indent=1)
    sc = os.path.join(out, name + ".sc")
    p = subprocess.run([CLI, "run", sp, "--plugins-dir", plug, "--results", "--timings", "--save", sc, "--allow-errors"],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    t = p.stdout
    try:
        d = json.loads(t[t.find("{"): t.rfind("}") + 1])
        r = d["results"][-2]
        m = d["results"][-1]
        ms = [x["ms"] for x in d["timings"] if x["command"] == "plugin.run"][::-1]
        res[name] = {"ok": True, "ms": round(ms[0]) if ms else None, "pms": round(ms[1]) if len(ms) > 1 else None,
                     "pfuel": max([(x.get("usage") or {}).get("fuel_consumed") or 0 for x in d["results"] if isinstance(x, dict)]), "result": r.get("result"), "calls": r.get("usage", {}).get("host_calls"),
                     "fuel": r.get("usage", {}).get("fuel_consumed"),
                     "bodies": [(b["name"], round(b.get("volume_mm3") or 0, 1), b["faces"], b["closed"]) for b in m.get("bodies", [])]}
    except Exception as e:
        res[name] = {"ok": False, "err": repr(e) + (p.stderr or "")[-1500:] + t[-1500:]}
from concurrent.futures import ThreadPoolExecutor
with ThreadPoolExecutor(int(os.environ.get("J", "4"))) as ex:
    list(ex.map(one, [n for n in S if not want or n in want]))
print(json.dumps(res, indent=1, ensure_ascii=False))
