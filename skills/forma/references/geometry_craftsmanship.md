# Universal 3D Geometry Craftsmanship Guide (`Forma-Pipe` v3.0)

Domain-agnostic modeling laws for **all 3D genres**: Mechanical/CAD, Hard-Surface/Sci-Fi (vehicles, robotics, enclosures, weapons), Architecture/Interior, Consumer Products, Sculptures/Characters, and Organic Nature.

---

## 1. The 60 / 30 / 10 Form Hierarchy Law

Never ship a model that stops at Primary blockout primitives (`box`, `cyl`, `sphere`, `sweep`). Every hero model must balance three readable layers of form:
1. **Primary Forms (60% — Macro Silhouette):** Overall proportions, stance, gesture, aerodynamic/architectural massing. Must read cleanly as a pure black silhouette from every angle.
2. **Secondary Forms (30% — Structural Transitions):** Chamfers/bevels, structural ribs, collars/flanges where limbs or beams join, recessed openings (windows, screens, cavities), stepped plinths, mouldings, handles, joints, and tapered curves.
3. **Tertiary Details (10% — Surface & Craftsmanship Accents):** Fasteners/bolts (`inst()`), panel-line seams (`cut()`), cooling grilles/louvers (alpha cards or arrayed cutouts), trim rings, wear chips, veins, drapery folds, hardware bezels.

---

## 2. Curve & Profile Resolution Standards (Anti-Blocky Silhouettes)

| Surface Class | Minimum Radial / Curve Segments | Post-Process Refinement (`pack_pbr_glb.mjs`) |
| :--- | :--- | :--- |
| **Hero Organic / Curved** (limbs, trunks, sculpted torsos, car fenders, ergonomic grips) | `>= 16–24` vertices per profile, `>= 4` Bezier/NURBS control points | `subdivide: 1..2` (Curved PN-Triangle) + `smoothAngle: 75..85` + optional `displace` |
| **Turned / Precision Cylinders** (bottles, lenses, bearings, columns, bowls, wheels) | `segs=32..64` on `cyl()` / `revolve()` | `smoothAngle: 45` (keep crisp rim chamfers) |
| **Hard-Surface / Architecture** (enclosures, furniture, walls, frames, chassis) | Exact orthogonal/extruded profiles + `bevel(..., segs=2..3)` on every visible 90° edge | `subdivide: 0` (preserve sharp planar faces), `smoothAngle: 35` |
| **Thin Complex Silhouettes** (foliage sprays, hex grilles, ornamental lattices, vents, feathers, lace) | **NEVER** use giant `3×3` diamond/triangle blobs! Use `5×5+` curved `sheet()` OR curved `4×4` `sheet()` + `alphaMode: "MASK"` cutout cards (`gen_alpha_card.mjs`) | `uvMode: "keep"`, `doubleSided: true`, `alphaMode: "MASK"` |

### Anti-Nyquist Profile Rule (Critical!)
- Never put alternating high-frequency spikes `cos((N/2) * 2*pi*i/N)` on a low-vertex profile (e.g., `cos(5*t)` on 10 vertices produces a sharp flat-faceted star prism that breaks smooth normals!).
- For organic cross-sections, use `N >= 16..24` vertices with low-frequency smooth harmonics (`a1*cos(2t + p1) + a2*cos(3t + p2)` with `a <= 0.12*r`) and let `pack_pbr_glb.mjs` add high-frequency 3D detail via `subdivide` + watertight 3D `displace`.

---

## 3. Domain Playbooks

### A. Hard-Surface, Mechanical, Vehicles & Consumer Products
- **Edge Catch-Lights:** Real manufactured parts never have razor-zero 90° edges. Apply `bevel(all|vertical|top_rim, w, segs=2..3)` before `shell(t)` so rim highlights trace physical edges.
- **Panel Lines & Recesses:** Cut thin recessed seams (`0.002–0.005` scale) between body panels, bezels, buttons, and lenses. Separate glass (`KHR_materials_transmission` + `ior: 1.5`), brushed metal (`anisotropy`), painted shells (`clearcoat`), and rubber grips (high roughness `0.75–0.90`).
- **Modular Hardware via `inst()`:** Array screws, vents, treads, rivets, and LEDs using `inst()` so memory stays `O(1)` and glTF deduplicates meshes cleanly.

### B. Architecture, Interiors & Props
- **True Depth, Never Flat Stickers:** Always recess doorways, windows, alcoves, and door panels with `cut()` + frame stiles/rails + interior backing behind openings.
- **Tectonic Hierarchy:** Separate structural base/plinth, load-bearing columns/walls, beams/lintels, and roof/cornice with distinct material tags and slight physical overhangs (`0.02–0.15 m`) that cast real contact shadows.
- **Modular Surfaces:** Build individual curved roof tiles, balusters, bricks, or slats via `inst()`, and pair them with homogeneous material scans (never paste a 50-brick macro photo onto a single 3D brick!).

### C. Sculptures, Characters & Figurative Assets
- **Continuous Volumes:** Build torsos, draped robes, helmets, and limbs from smoothly interpolated convex `loft()` profiles + tapered `sweep()` forms, never disconnected ball-joint spheres.
- **Crisp Anatomical Landmarks:** Split hero sculpts into clean sibling parts (e.g., `base`, `body`, `head`, `accessories`) to avoid boolean sliver failures and speed up evaluation. Prefer watertight CSG + `smooth(angle=55)` or `subdivide: 1` over coarse `remesh()` on fine faces.

### D. Organic Nature & Environments
- **Structural Transitions:** Where limbs, roots, or branches meet a main body, flare the base (e.g., tall fin-shaped buttress cross-sections for tree roots, swollen collar knots at branch forks) and taper smoothly across multi-point S-curves.
- **Botanical Foliage & Ground Cover:** Pair arched `4×4` `sheet()` fronds with `scripts/gen_alpha_card.mjs` (`foliage:broadleaf|fern|pine`) + `alphaMode: "MASK"` rather than geometric triangles/spheres.
- **Real 3D Terrain/Rock Roughness:** Use `subdivide: 1..2` + watertight 3D `displace` in `pack_pbr_glb.mjs` so cliffs, stones, bark, and terrain have genuine craggy silhouettes.

---

## 4. `Forma-Pipe` v0.4.5 Engine Gotchas

1. **`inst(...)` is a statement, not an expression:** Pipe `| smooth(...) | unwrap(...) | mat(...)` onto the `_prototype` *before* calling `inst()`.
2. **`rot(rx, ry, rz)` rotates around the world origin (Euler XYZ):** Always `prim | rot(...) | move(x, y, z)`, never `prim(..., at=...) | rot(...)`.
3. **Global Macro Call Cap (`2048`):** Inside 100+ instance arrays, collapse nested coordinate macros into a single inline-arithmetic tuple macro `def pt(a, b) = (x, y, z)`.
4. **Arithmetic:** Supported: `+ - * / sqrt sin cos tan asin acos atan atan2 abs deg rad pi`. No `%` or `floor()` — use `sin(i)` / `cos(i)` for deterministic variation.
5. **Non-Manifold Prevention:**
   - Keep `loft()` rings convex when booleaned with tubes/cylinders.
   - Never touch two mirrored `bezier()` tubes at identical endpoint coordinates — merge into one continuous path.
   - Use `>= 3` control points for `bezier()`; use `cone()`/`cyl()` for straight segments.
   - Make `cut()` cutters strictly protrude past target walls; overlap `add()` unions solidly (`>= 0.005–0.02` of part scale).
6. **Isolated Close-Up Inspection:** Always inspect zoomed-in close-up renders of hero assemblies with `read_file` before final packaging.
