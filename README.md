# Voronoi Patterns

A shape converter for 3D printing, inside [SolidCraft](https://github.com/tangency-labs/solidcraft).
It turns figures, imported meshes and your own solids into organic, printable Voronoi parts: lamps, vases,
sculptures, furniture models, light covers. Click a body, pick a style, print it.

![Voronoi Patterns: owl, vase, bust, chair and cat with different styles](docs/cover.png)

Dialogs in **English and German**: every command is on the ribbon once in each language.

## What you can do

- **Convert any shape.** Solids and meshes, with fillets, curves and freeform surfaces. You don't have to hollow
  the body first: the plugin builds the wall.
- **Load a mesh file directly.** STL or OBJ from any folder, then the pattern dialog opens on it.
- **Pick from 20 styles.** From slender struts to bone, roots, coral, dragonfly wing, lace and reliefs without holes,
  or set up your own.
- **See it before you build it.** The preview draws the pattern on the body while you change the settings.
- **Keep areas closed.** Click a face, a logo or a grip and it stays solid.
- **Choose the floor.** Closed so it stands firmly, or with the pattern like every other side.
- **Pattern single faces.** Cut, recess or raise a pattern on planar faces. The part stays an editable CAD solid,
  and its holes are protected.

![Before and after: a plain cat and the same cat in the Swirl style](docs/before-after.png)

## Styles

![All 20 styles](docs/styles.png)

## Install

1. Make an empty folder and call it `meshes`. The plugin keeps the meshes it builds there.
2. In SolidCraft, open **File ▸ Plugins…** and install the plugin from the Workshop, or click **Install plugin…** and
   pick `voronoi-<version>.zip` from the [latest release](https://github.com/SphaeroX/solidcraft-voronoi/releases/latest).
3. Next to **meshes**, click **Browse…** and pick your folder, then approve.

**Why a folder?** A finished mesh is too big for a plugin to hand straight to SolidCraft, so it goes through this
folder. You can empty it once your part is built. The plugin uses no network.

## Use

You find the commands on the ribbon under **Voronoi**.

### Voronoi on body

1. Click a solid or a mesh.
2. Pick a style, the pattern size and a colour. Turn on the preview to see the pattern on the body.
3. Click **Create pattern**. The original is hidden, not deleted.

| Setting | What it does |
|---|---|
| **Pattern size** | Coarse, medium or fine, fitted to the size of the body, or your own cell size in mm |
| **Wall thickness** | Thickness of the shell |
| **Floor** | Closed, or with the pattern |
| **Variation** | Another number gives another arrangement; the same number always gives the same one |
| **Areas without pattern** | Click spots that stay closed |
| **Adjust style** | Thicker webs, larger openings, relief, flow, symmetry, gradients |
| **Shape & foot** | Open the top, set the height of the solid foot, frame the edges |
| **Printing** | Minimum web and wall, teardrop openings that need no supports, mesh quality |

![Floor closed or with pattern](docs/floor.png)

![A figure with its face kept closed](docs/protected-area.png)

### Load mesh file

1. Choose the folder your file is in and type the file name, e.g. `cat.stl`.
2. Click **Load mesh**. It is placed on the origin, and **Voronoi on body** opens with it.
3. Turn on the preview, choose a style and click **Apply**. If SolidCraft says that the design has changed, click it once
   more.

![A loaded mesh: preview and finished part](docs/live-preview.png)

STL and OBJ files load from any folder, up to 40 MB and 200,000 triangles. PLY, 3MF and GLB files go into the plugin's
`meshes` folder; leave **Folder** empty for those. A mesh you have already inserted into the design needs no loading,
just click it.

### Voronoi on face

Click one or more planar faces, or take the whole body, and choose **Cut through**, **Recess** or **Raised**. The
result is a CAD solid you can keep editing.

![Patterns on single faces](docs/faces.png)

## Printing

- Webs of 1.6 to 2 mm print well with a 0.4 mm nozzle. **Robust** is made for simple FDM printers.
- **Limit overhangs** gives openings in steep walls a pointed top, so they print without supports.
- After each run the plugin checks its mesh for open edges, faulty triangles and loose parts and tells you the result.
  It also names spots that are thinner than your minimum wall, such as ear tips.
- Export the result as STL or 3MF.

## Good to know

- The result of **Voronoi on body** is a mesh. For a CAD body choose **Tube struts** under **Advanced**.
- Meshes over 16,000 triangles are worked on with a simplified copy. Your original stays as it is.
- Results have roughly 60,000 to 150,000 triangles.
- The pattern runs over the surface. It does not fill the inside with a lattice.
- It is made for looks. It does not work out how strong a part is.

## Build

You need Rust with the `wasm32-unknown-unknown` target,
[wasm-tools](https://github.com/bytecodealliance/wasm-tools) and Python 3.

```sh
sh build.sh                                    # package/voronoi/voronoi.wasm and plugin.json
python tests/make_figures.py                   # own test figures, written to the current folder (needs numpy)
python tests/run_scenarios.py OUT/a            # patterns; set MODELS to the folder with the figures
python tests/run_load.py OUT/load cat.stl      # loading mesh files
```

## Licence

MIT
