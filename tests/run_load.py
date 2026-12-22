"""Tests “Load mesh file” through solidcraft-cli: file types, folders, messages, then the pattern on the loaded body.
usage: python tests/run_load.py OUTDIR FIGURE.stl (one made by make_figures.py)"""
import json, os, shutil, struct, subprocess, sys, zipfile
from concurrent.futures import ThreadPoolExecutor

CLI = r"C:\Program Files\SolidCraft\solidcraft-cli.exe"
PKG = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "package", "voronoi")
out, figure = os.path.abspath(sys.argv[1]), sys.argv[2]
os.makedirs(out, exist_ok=True)
zp = os.path.join(out, "voronoi.zip")
with zipfile.ZipFile(zp, "w", zipfile.ZIP_DEFLATED) as z:
    for f in os.listdir(PKG):
        z.write(os.path.join(PKG, f), "voronoi/" + f)
approval = json.loads(subprocess.run([CLI, "plugin", "check", PKG, "--json"], capture_output=True, text=True, encoding="utf-8").stdout)["approval"]

# make_figures.py writes text STL files: read the corners, write the other types from them
corners = [tuple(map(float, l.split()[1:4])) for l in open(figure) if l.split()[:1] == ["vertex"]]
tris = [sum(corners[i:i + 3], ()) for i in range(0, len(corners), 3)]
raw = bytes(80) + struct.pack("<I", len(tris)) + b"".join(struct.pack("<12fH", 0, 0, 0, *t, 0) for t in tris)

def write(folder, name):
    p = os.path.join(folder, name)
    if name == "text.stl":
        with open(p, "w") as f:
            f.write("solid x\n")
            for t in tris:
                f.write("facet normal 0 0 0\nouter loop\n" + "".join("vertex %r %r %r\n" % t[k:k + 3] for k in (0, 3, 6)) + "endloop\nendfacet\n")
            f.write("endsolid x\n")
    elif name.endswith(".obj"):
        with open(p, "w") as f:
            for i, t in enumerate(tris):
                f.write("".join("v %r %r %r\n" % t[k:k + 3] for k in (0, 3, 6)) + "f %d/1/1 %d//2 -1\n" % (3 * i + 1, 3 * i + 2))
    elif name == "big.stl":  # 12 copies side by side: about 160000 triangles, 8 MB
        many = [tuple(c + 200 * k * (i % 3 == 0) for i, c in enumerate(t)) for k in range(12) for t in tris]
        open(p, "wb").write(bytes(80) + struct.pack("<I", len(many)) + b"".join(struct.pack("<12fH", 0, 0, 0, *t, 0) for t in many))
    elif name == "junk.stl":
        open(p, "wb").write(b"this is no mesh")
    else:
        open(p, "wb").write(raw)

# name -> (file, choose a folder?, unit, write the file?, pattern afterwards?)
CASES = {
    "meshes_stl": ("figure one.stl", False, "mm", True, True), "folder_stl": ("figure one.stl", True, "mm", True, True),
    "folder_text": ("text.stl", True, "mm", True, True), "folder_obj": ("figure.obj", True, "mm", True, False),
    "folder_cm": ("small.STL", True, "cm", True, False),
    "meshes_big": ("big.stl", False, "mm", True, False), "folder_big": ("big.stl", True, "mm", True, False),
    "err_missing": ("nothing.stl", True, "mm", False, False), "err_missing_meshes": ("nothing.stl", False, "mm", False, False),
    "err_junk": ("junk.stl", True, "mm", True, False), "err_ending": ("figure", True, "mm", False, False),
    "err_path": ("C:\\x\\figure.stl", False, "mm", False, False),
}

def one(name):
    file, folder, unit, make, pattern = CASES[name]
    plug, meshes = os.path.join(out, "plugins_" + name), os.path.join(out, "meshes_" + name)
    for d in (plug, meshes):
        shutil.rmtree(d, ignore_errors=True)
    # without a window the chosen folder has to lie inside an approved one
    src = os.path.join(meshes, "mine") if folder else meshes
    os.makedirs(src)
    if make:
        write(src, file)
    run = lambda entry, params: {"command": "plugin.run", "params": {"path": os.path.join(plug, "voronoi"), "approval": approval, "entry": entry, "named": True, "params": params}}
    steps = [{"command": "plugin.install", "params": {"path": zp, "approve": {"command_groups": ["file", "plugin"], "fuel": 100000000000, "memory_mib": 128,
              "folders": [{"name": "meshes", "path": meshes, "read": True, "write": True}]}}},
             run("voronoi-load" + ("-de" if name.startswith("err") else ""), {"file": file, "units": unit, "choose_pattern": False, **({"folder": src} if folder else {})})]
    label = os.path.splitext(file)[0]
    if pattern:
        steps.append(run("voronoi-body", {"body": [{"type": "body", "name": label}], "look": "swirl"}))
    steps.append({"command": "inspect.measure", "params": {"summary": True}})
    sp = os.path.join(out, name + ".json")
    json.dump(steps, open(sp, "w"))
    p = subprocess.run([CLI, "run", sp, "--plugins-dir", plug, "--results", "--allow-errors", "--save", os.path.join(out, name + ".sc")], capture_output=True, text=True, encoding="utf-8", errors="replace")
    t = p.stdout
    try:
        d = json.loads(t)
        if isinstance(d, dict):
            return name, d["error"]["error"]
        lines = [json.dumps(x.get("result") or x, ensure_ascii=False)[:420] for x in d[1:-1]]
        lines.append(str([(b["name"], b["faces"], b["closed"], round(b.get("volume_mm3") or 0)) for b in d[-1].get("bodies", [])]))
        return name, "\n   ".join(lines)
    except Exception as e:
        return name, repr(e) + p.stderr[-700:] + t[-700:]

with ThreadPoolExecutor(4) as ex:
    for n, r in ex.map(one, CASES):
        print(n, "\n  ", r)
