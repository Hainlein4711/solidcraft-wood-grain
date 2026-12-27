# Wood Grain Wrap for SolidCraft

![The six types on the same handle: straight, knotty, cathedral, bark, hammered and waves](images/workshop-card.png)

Wood grain, hammered dents or waves on round parts, for [SolidCraft](https://solidcraft.io/). Pick the outside of a handle, a knob or a mug and cut the grain into it, or make a vase that has it all round. The grain is real geometry in one smooth surface, not a picture, so it prints and exports to STEP. You need no image: each number under **Variation** is another arrangement.

**Requires SolidCraft 0.70.0 or newer.** If the install fails, update SolidCraft first.

## Install

1. **SolidCraft Workshop:** Open Wood Grain Wrap on [SolidCraft Workshop](https://workshop.solidcraft.io) and click **Open in SolidCraft**.
2. **Or Install from URL:** In SolidCraft choose **Preferences › Plugins › Install from URL…** and enter:
   ```text
   Hainlein4711/solidcraft-wood-grain
   ```

The plugin requests no folder access, no command groups, and no network permissions.

## Tools

| Tool | Description |
|---|---|
| `wood-grain.wrap-face` | Cuts grain into the outside of a cylinder or cone in your design. |
| `wood-grain.grain-vase` | Makes a vase with grain all round, beside what is already there. |

### Types

| Type | Looks like | Depth | Spacing | Waviness |
|---|---|---|---|---|
| `knotty` | Wavy lines that part round knots | 0.8 mm | 7 mm | 60 % |
| `straight` | Plain, nearly parallel lines | 0.5 mm | 5 mm | 20 % |
| `cathedral` | Nested arches, like a plain-sawn board | 0.8 mm | 7 mm | 40 % |
| `bark` | Deep, uneven furrows | 1.5 mm | 8 mm | 60 % |
| `hammered` | Shallow dents, like beaten metal | 0.8 mm | 10 mm | 60 % |
| `waves` | Grooves that climb round the part | 1 mm | 10 mm | 40 % |

The dialog fills in depth, spacing and waviness for the type you choose, until you change them yourself.

### Fields of both tools

| Field | Default | Range | What it does |
|---|---|---|---|
| `grain` | `knotty` | see above | The type. |
| `depth` | by type | 0.2–3 mm | Depth of the lines, from the face inwards. The outer size stays. |
| `spacing` | by type | 3–40 mm | From line to line or dent to dent, rounded so that they go round evenly. |
| `waviness` | by type | 0–100 % | 0 gives regular lines or dents. |
| `knots` | 3 | 0–12 | For the knotty type. A face too small for all of them gets fewer. |
| `variation` | 1 | 1–999 | Another arrangement for each number. The same number always gives the same one. |
| `quality` | `standard` | `draft`, `standard`, `fine` | How closely the surface follows the lines. The preview is always a draft. |

Hammered and waves need a wider spacing on long parts. If yours is too small, the tool names the smallest one that works.

### Wrap Face

![Knotty grain cut into a handle](images/wrap-face.png)

Pick one round face. `fade` (3 mm, 0–30) lets the grain run out towards both ends; with 0 it runs to the edges.

The face has to be:

- the outside of a cylinder or cone that is round all the way, without holes, slots or flats in it,
- at least 6 mm across and 8 mm long.

At least 1.2 mm of the wall must stay below the deepest line. If something does not fit, the tool says what and changes nothing. Flat and free-form faces are not possible yet.

#### Handles, ribs and pegs

![Bark on a mug with a handle](images/mug-handle.png)

Other parts of the same body may stand on the face, such as the handle of a mug. The grain runs out around them, and the face rises there by up to 0.7 mm, so that each part keeps a firm joint. Parts like these take a little longer to compute.

### Grain Vase

![A vase with knotty grain](images/grain-vase.png)

| Field | Default | Range | What it does |
|---|---|---|---|
| `height` | 100 mm | 20–300 | |
| `bottom`, `middle`, `top` | 50, 70, 45 mm | 15–250 | The three outer diameters; the side curves smoothly through them. |
| `wall` | 2 mm | 1.2–10 | Wall thickness below the deepest line. |
| `floor` | 2.4 mm | 0.8–10 | Floor thickness. |

Printed vases are often not watertight. For fresh flowers put a glass inside or seal it.

## Good to know

- Lines thinner than your nozzle do not show. With a 0.4 mm nozzle the defaults are a good start; for a finer grain lower the spacing and the depth together.
- Print round parts standing up, so that the grain runs across the layers.
- Computing takes time: small parts a few seconds, large parts with deep grain half a minute or more. `draft` is quicker.
- The preview is computed anew after each change. On a mug with a handle, hammered dents took up to 20 seconds to show. If you change several values, switch the preview off in the dialog until you are done.
- Each run makes one timeline folder. To change a grain, undo it and run the tool again.
- The sizes have been checked as geometry in SolidCraft, but not yet in test prints.

## More plugins

- [FDM Toolkit](https://github.com/Hainlein4711/solidcraft-fdm-toolkit): checks before printing, clearances, inserts, splitting for the printer.
- [Cutters & Stencils](https://github.com/Hainlein4711/solidcraft-cutters): cookie cutters, stamps and stencils.

## Build

`./build.sh` needs Rust, `wasm-tools` and `solidcraft-cli` (set `SOLIDCRAFT_CLI` to its path). It runs the unit tests, checks the package, runs the cases in `wood-grain/tests` on the real host and packs `wood-grain.zip`.

## Licence

MIT or Apache-2.0, at your choice. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
