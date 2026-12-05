---
name: forma
description: >-
  Headless pure-Rust/WASM 3D modeling engine (`forma-3d`). ALWAYS routes FIRST into
  one of 2 strict tracks: (1) Track 1 — Engineering / CAD (calculate ALL engineering numbers
  first; monochrome neutral CAD gray only, zero textures, zero bloom/HDRI/GTAO, minimal HUD-free
  3D viewer, watertight .step/.stl/.3mf, clearance/section verification, and 100% black-and-white
  TCVN Vietnamese technical drawings with standard scales, fonts, lineweights & title block); OR
  (2) Track 2 — Game / Art Model (AAA 60/30/10 craftsmanship, PN-Triangle subdivision & 3D
  displacement, 1024px alpha-cutout cards, 2,875+ CC0 PBR textures, Khronos glTF 2.0 extensions,
  and cinematic Look-Dev Three.js viewer with GTAO & Bloom). Use whenever the user invokes
  'forma' / '/forma' or asks to create 3D models, CAD/mechanical parts, enclosures, vehicles,
  architecture, products, game assets, sculptures, environments, .step/.stl/.3mf/.glb/.obj
  exports, or dimensioned .svg blueprints (tạo mô hình 3D, vẽ chi tiết cơ khí/CAD/in 3D,
  game model/cảnh 3D/kiến trúc/sản phẩm, xuất .step/.stl/.3mf/.glb/.svg/.png).
---

# Forma — Headless 3D Modeling Skill

Forma is a lightweight pure-Rust headless 3D modeling engine (~0.8 MB WASM via `forma-3d` / ~1.7 MB native) built for AI agents. It evaluates a compact declarative pipe language (`Forma-Pipe`) into strict, watertight polyhedral solid geometry in milliseconds with zero GPU required.

## 0. MANDATORY FIRST STEP — Dual-Track Routing (Choose Before Coding)

Every `/forma` task MUST be classified into **Track 1** or **Track 2** **before** writing a single line of Forma code or running any helper script. **Never** mix Track 2 visual/PBR/cinematic effects into Track 1 CAD work. If the user's intent is genuinely ambiguous between Engineering CAD and Game/Art visualization, ask 1 short clarifying question first.

| Dimension | Track 1 — Kỹ thuật / CAD (Engineering & Manufacturing) | Track 2 — Game Model / Art / Look-Dev |
| :--- | :--- | :--- |
| **When to use** | Cơ khí, chi tiết máy, hộp số, bánh răng, trục, vỏ hộp/enclosure, đồ gá, kết cấu kỹ thuật, in 3D, bản vẽ chế tạo, dung sai, tỉ lệ & thông số kỹ thuật chính xác. | Game asset, prop, nhân vật, kiến trúc, nội/ngoại thất, phương tiện nghệ thuật, cây cối/thiên nhiên, sản phẩm thương mại cần render đẹp / vật liệu thật. |
| **Visuals & Effects** | **ĐƠN SẮC — KHÔNG MÀU MÈ:** Chỉ dùng sắc độ xám kỹ thuật trung tính (monochrome CAD gray, không màu sắc sặc sỡ). CẤM texture PBR (`fetch_cc0_pbr.mjs`, `pack_pbr_glb.mjs`), CẤM hiệu ứng (`UnrealBloomPass`, `GTAOPass`, HDRI, `clearcoat`, `anisotropy`, `subdivide`, `displace`). | Dùng đầy đủ pipeline Look-Dev v3.0 (Mục 6–7): `subdivide` + `displace`, alpha cards (`gen_alpha_card.mjs`), CC0 PBR (`pack_pbr_glb.mjs`), glTF 2.0 extensions, và `build_viewer.mjs` (GTAO + Bloom + HDRI). |
| **Core Priorities** | **TÍNH TOÁN TRƯỚC MỌI SỐ LIỆU:** Luôn chạy tính toán & kiểm bền/tỉ lệ/dung sai/khối lượng hoàn chỉnh TRƯỚC KHI dựng 3D (`units("mm")`). Kiểm tra kích thước bao (`bbox`/`size`), `clearance(a, b)`, `section(part, z)`, tuyệt đối `--strict` (`WT=ok NM=0 B=0`). | **Thẩm mỹ & Silhouette:** Quy luật 60/30/10, chống khối thô/Nyquist, bevel bắt sáng, UV không giãn (`avgTexelStretch <= 1.25`), ánh sáng tương phản 5:1. |
| **3D Presentation** | **Forma Studio (AutoCAD CAD Mode):** Mở trực tiếp trong `forma-studio.exe <file>` (tự động nhận diện từ dấu ấn `forma_stamp` với `track: "cad"`). Không dùng Look-Dev viewer màu mè; nếu cần chia sẻ web, chỉ dùng đơn sắc xám + nét cạnh đen, nền sáng, không HUD phức tạp. | **Forma Studio (Unreal Engine 5 Mode):** Mở trực tiếp trong `forma-studio.exe <file>` (tự động nhận diện `track: "game"` từ `pack_pbr_glb.mjs`), hoặc xuất `viewer.html` Look-Dev (`build_viewer.mjs`). |
| **Track Stamp (Dấu ấn)** | **BẮT BUỘC:** Thêm dòng `# @forma:track=cad` đầu file `.forma` và khắc dấu ấn vào `.glb` bằng `node "./skills/forma\scripts\stamp_glb.mjs" model.glb --track cad --title "..." --dwg "..." --material "..." --mass ...`. | **BẮT BUỘC:** Thêm dòng `# @forma:track=game` đầu file `.forma`. Script `pack_pbr_glb.mjs` tự động khắc `forma_stamp` (`track: "game"`) vào `.glb` đầu ra. |
| **Technical Drawings** | **Chuẩn bản vẽ Việt Nam (TCVN) & QC ISO 1101** *(BẮT BUỘC đọc [references/cad_tcvn_standards.md](./references/cad_tcvn_standards.md))*: **100% đen trắng thuần (`#000` trên `#fff`)**; chuẩn nét TCVN 8-24, font TCVN 7284, tỉ lệ TCVN 7286 (`1:1, 1:2, 1:2.5, 1:5, 2:1...`), khung tên TCVN lề trái 20 mm + chiếu góc thứ 1; đủ đặc trưng gia công (vát mép, góc lượn, rãnh thoát đá mài, ren/then), bảng thông số kiểm tra chuyên ngành, GD&T có mũi tên + tam giác Datum chuẩn ISO 1101 (cấm `Ø` trên độ đảo `↗`), định vị dọc trục & phủ 100% số vị trí BOM, tách đủ tờ chi tiết phi tiêu chuẩn. | Không bắt buộc bản vẽ TCVN (chỉ xuất `--render` kiểm định góc máy & cận cảnh). |
| **Deliverables** | Tệp tính toán kiểm nghiệm số liệu, `.step` / `.stl` / `.3mf`, `.glb` gốc siêu nhẹ đơn sắc, bản vẽ TCVN đen trắng `.svg`, ảnh `--render` đơn sắc, (tuỳ chọn) `viewer_cad.html` tối giản không màu/không HUD phức tạp. | `_pbr.glb` đã đóng gói CC0 PBR + `viewer.html` (Look-Dev) + ảnh render cận cảnh & toàn cảnh kiểm định. |
| **Quality Gate** | **Gate 8A (CAD & TCVN Gate):** (1) Đã tính toán trước 100% số liệu & tỉ lệ, (2) `WT=ok NM=0 B=0` + `clearance()` sạch, (3) 3D đơn sắc không màu/không HUD phức tạp, (4) Bản vẽ TCVN 100% đen trắng, đúng nét, đúng font, đúng tỉ lệ chuẩn. | **Gate 8B (Look-Dev 4-Gate):** Silhouette, Edges/Thin-Detail, UV & PBR, Look-Dev Lighting. |

---

## 1. Local Setup, Interface & Windows PowerShell Notes

- **Installed CLI:** `forma-3d` (v0.4.5+, installed globally via `npm install -g forma-3d`; fallback: `npx -y forma-3d`).
- **Local Repo & Docs:** `.` (see `docs/reference/` for full CLI, language, and API references).
- **Forma Studio (Native Windows Desktop App):** `./apps/forma-studio/src-tauri/target/release/forma-studio.exe` — app desktop Rust + Tauri v2 gắn liền với `forma`. Tự động đọc `asset.extras.forma_stamp` (trong `.glb`) hoặc `# @forma:track=cad|game` (trong `.forma`) để mở đúng **Chế độ AutoCAD/TCVN** (xem CAD đơn sắc, cắt mặt phẳng X/Y/Z gạch 45°, ghi kích thước 2 điểm, xuất SVG/PDF/DXF/STEP) hoặc **Chế độ Unreal Engine 5** (PBR Lit/Unlit/Wireframe/Normals/UV, HDRI, GTAO, Bloom, Outliner, PNG Alpha). Mở nhanh từ CLI: `forma-studio.exe path\to\model.glb`.
- **Windows PowerShell 5.1:** Do **NOT** use bash heredocs (`<<'EOF'`). Either write a `.forma` file and pass its path (`forma-3d eval --strict --scene --out out.step --render preview.png model.forma`), or pipe a PowerShell literal here-string:
  ```powershell
  @'
  units("mm")
  flange = box(40, 20, 4) | cut(cyl(5, 10))
  '@ | forma-3d eval --strict --scene --out flange.step --render flange.png --draw flange.svg
  ```
- **Deliverables Rule:** Match the active track from **Section 0** (Track 1: `.step`/`.stl`/`.3mf` + `--draw` `.svg` + clean `--render` PNG; Track 2: PBR `.glb` + `viewer.html` + `--render` PNG). Always visually inspect `--render preview.png` with `read_file` before reporting completion, and give clickable `file:///` links to all generated files.

### Option A — CLI (`forma-3d`, ready immediately)
```powershell
forma-3d spec                                       # Print ~485-token core language reference
forma-3d spec --topic deform                        # Load advanced topic: deform | curves | uv | remesh | scene
forma-3d spec --gbnf                                # Print GBNF grammar for constrained decoding
forma-3d lint --json script.forma                   # Deterministic Layer A lint + contact graph

# Multi-part export/render: ALWAYS pass --scene to include ALL named parts!
# (Omitting --scene exports ONLY the last-modified part.)
forma-3d eval --strict --critique --scene --out scene.glb --render preview.png --draw blueprint.svg script.forma
```

### Option B — MCP Server (optional, if configured)
If the user configures `forma-3d-mcp` in MCP (`command: "npx"`, `args: ["-y", "-p", "forma-3d", "forma-3d-mcp"]` or `forma-3d-mcp` directly), it exposes 4 tools (`eval`, `inspect`, `tx`, `export`):
- `eval` — Run transactional `Forma-Pipe` code (`strict: true` auto-rolls back any non-manifold result) and return a delta-first spatial diff (`WT`, `NM`, `g`, `vol`, `bbox`, `size`). Pass `out: ["preview.png", "scene.glb"]` (plus `scene`, `size`, `view`) to build, render, and export in 1 turn.
- `inspect` — Read scene invariants, inspect a part (`part: "name"`), run craftsmanship lint + contact graph (`lint: true`), or load domain specs (`topic: "deform"|"curves"|"uv"|"remesh"|"scene"`).
- `tx` — Instant copy-on-write state control: `checkpoint`, `rollback`, `undo`, `reset`.
- `export` — Export `.glb`, `.step`, `.3mf`, `.stl`, `.obj`, `.svg`, `.png`, or `.blend`; supports `paths: [...]` batching, `scene: true`, and `view: "quad|front|back|right|left|top|iso"`.

---

## 2. Token-Efficient Modeling Workflow

1. **Batch the whole part or assembly into 1–2 `eval` calls.** Define shared parameters as scalars, reuse geometry with `def name(p1, p2=default) = expr` macros and `[expr for i in range(n)]` comprehensions, and prefix temporary cutters/helpers with `_` (`_tmp = ...`) so they stay local and never pollute `scene.parts` or `--scene` exports.
2. **Set coordinates (Z-up) and unit upfront.** Numbers default to meters; for mm/in parts, start with `units("mm")` (or `forma-3d eval --unit mm`) so `.3mf`/`.step` open at the right size (`.glb` scales to metres; `.stl`/`.obj` keep model units). Primitives center at `(0, 0, 0)` unless placed with `at=(x,y,z)` or `z0=Z` (`z0=` overrides Z if both are given).
3. **Verify from returned invariants, then inspect render.** Check `WT=ok NM=0`, `bbox`/`size`, `vol`, `genus`, and geometric queries (`clearance(a, b)`, `section(part, z)`). Preview the full assembly with `--scene --render preview.png` — **never boolean-merge (`add`) separate scene parts just to export or preview them together**; `--scene` exports all named parts with their materials intact.
4. **Clean up & export.** Remove unwanted parts with `del("name")`, then export with `--scene` for multi-part assemblies.

---

## 3. Forma-Pipe Language Reference

- **Syntax:** `name = expr | op | op` (multi-line `|` supported).
- **Parametric helpers:**
  - Scalars (`m = 2.0`, `h = 8.0`)
  - Macros: `def name(p1, p2=default) = expr`
  - List comprehensions: `[expr for i in range(n)]` (`range(stop)`, `range(start, stop)`, `range(start, stop, step)`)
  - Local mesh helpers: `_tmp = ...` stays local and is excluded from exports.
  - Delete named part: `del("name")`.
- **Math:** `+ - * / sqrt sin cos tan asin acos atan atan2 abs pi`.
- **Common primitive kwargs:** `at=(x,y,z)` or `at=[(x,y,z), ...]` (batch), `z0=Z`, `rot=(rx,ry,rz)`.

### Primitives
| Primitive | Notes |
|---|---|
| `box(sx, sy, sz, at=, z0=)` | Axis-aligned box |
| `cyl(r, h, segs=32, axis=x\|y\|z, at=, z0=)` | Cylinder (`axis=x`, `y`, or `z` unquoted, default `z`; `segs=6` gives hex vertices at `k*60°`) |
| `cone(r0, r1, h)` | Frustum / cone |
| `sphere(r)` | UV sphere |
| `torus(R, r)` | Major radius `R`, tube radius `r` |
| `pipe(ro, ri, h)` | Hollow cylindrical tube |
| `gear(teeth, module=1.0, h=1.0, pressure_angle=20, bore=0)` | Involute spur gear (tooth 0 on `+X`; mesh pair at center distance `m*(z1+z2)/2` with gear 2 rotated `180/z2` deg if `z2` is even, `0` deg if `z2` is odd) |
| `extrude2d([(x,y), ...], z0, z1, holes=)` | Extrude closed 2D polygon with optional inner holes |
| `revolve([(r,z), ...], segs=32)` | Lathe profile around Z (auto-closes at `r=0`) |
| `loft([(z, [(x,y), ...]), ...], segs=24)` | Multi-section smooth loft (`segs` 8..128) |
| `thread(r0, r1, pitch, turns)` | Watertight helical screw thread |
| `arc_tube(center=(x,y,z), rx=, rz=, start=-90, end=90, r=0.08)` | Curved handle / arc sweep |
| `tube([(x,y,z), ...], r=0.08)` | Polyline pipe sweep |
| `text3d("TEXT", height=0.3, depth=0.08)` | Watertight 3D extruded vector text |
| `load("path.glb\|obj\|stl")` | Import existing `.glb`, `.obj`, or `.stl` mesh |

### Operations & Selectors
- **Booleans:** `add(b, at=)`, `cut(b, at=)`, `intersect(b)` — `at=[...]` runs fast batch CSG.
- **Features:**
  - `bevel(edges, w, segs=1)` — semantic selectors: `vertical`, `top_rim`, `bottom_rim`, `outer_rim`, `sharp`, `all` (never guess integer edge indices).
  - `shell(t, open_top=true)` — hollow solid with wall thickness `t`.
  - `subsurf(levels=1, crease=false)` — Catmull-Clark subdivision (`crease=true` preserves sharp rims).
  - `extrude(faces, d)` | `inset(faces, amt, depth=0)` — face selectors: `top`, `bottom`, `sides`, `all`.
  - `mirror(x|y|z)` | `pattern_linear(n, step=(dx,dy,dz))` / `array(n, step=)` | `pattern_radial(n, r=, axis=z)` / `radial(n, r=, axis=z)` | `decimate(ratio=0.5, faces=)`
- **Transforms & Relational Placement:**
  - `move(x, y, z)` | `rot(rx, ry, rz)` (degrees) | `scale(sx, sy, sz)`
  - `on(base)` (rests cleanly on top of `base`) | `align(x|y|z, min|center|max, val)` | `align_z0(z)`
- **Materials, State & Spatial Queries:**
  - `mat("name", color=(r,g,b[,a]), metallic=0.0, roughness=0.5, alpha=1.0, emissive=(r,g,b), emissive_strength=1.0, transmission=0.0, ior=1.5, double_sided=false, faces=)` | `color(r,g,b[,a], alpha=)`
  - `del("name")` — remove a named part from the scene.
  - `section(part, z)` — returns 2D cross-section loop count & area at plane `Z`.
  - `clearance(a, b)` — returns exact minimum 3D distance between parts `a` and `b`.
- **Advanced Topics (`forma-3d spec --topic <name>`):** `deform`, `curves`, `uv`, `remesh`, `scene`.

---

## 4. Verified Recipes

### Meshing Spur Gears
```forma
units("mm")
m = 2.0
z1 = 12
z2 = 24
h = 8.0
cd = m * (z1 + z2) / 2

def ring(n, r, z=0) = [(r * cos(2 * pi * i / n), r * sin(2 * pi * i / n), z) for i in range(n)]

_hole = cyl(2.5, h + 4)
pinion = gear(z1, module=m, h=h, bore=3, z0=0)
  | mat("steel", color=(0.62, 0.68, 0.76), metallic=0.9, roughness=0.25)
wheel = gear(z2, module=m, h=h, bore=4, z0=0)
  | cut(_hole, at=ring(6, 13, h / 2))
  | rot(0, 0, 180 / z2)
  | move(cd, 0, 0)
  | mat("brass", color=(0.82, 0.66, 0.28), metallic=0.88, roughness=0.28)
```

### Brushed-Steel 5-Hole Mounting Flange
```forma
flange = box(4, 2, 0.4)
  | mat("brushed_steel", color=(0.55, 0.68, 0.85), metallic=0.9, roughness=0.25)
  | cut(cyl(0.5, 1.0))
  | cut(cyl(0.25, 1.0), at=[(-1.4,-0.5,0), (-1.4,0.5,0), (1.4,-0.5,0), (1.4,0.5,0)])
section(flange, 0.0)
```

### Beveled Hollow Enclosure
```forma
enclosure = box(3.0, 2.0, 1.0, z0=0)
  | bevel(vertical, 0.2, segs=3)
  | shell(0.15, open_top=true)
  | mat("anodized_teal", color=(0.18, 0.56, 0.60), metallic=0.7, roughness=0.35)
```

---

## 5. Best Practices & Gotchas

- **Through-cuts:** Always make cutting solids taller than the target solid (e.g., cut a `0.4`-thick plate with a `1.0`-tall cylinder) to avoid coplanar ambiguity.
- **Overlapping joins:** Overlap joined solids slightly (`0.02` units) with `add()` instead of kissing at a zero-thickness plane.
- **Bevel order:** Apply `bevel(vertical, w)` *before* `shell(t)` so inner and outer walls stay uniform.
- **Batch cuts:** Pass `at=[...]` to `cut()` rather than chaining multiple `cut()` calls.
- **3D-print readiness:** Start with `units("mm")`, use higher segment counts (`segs=64`) on measured bores, and never deliver a mesh that fails `--strict` (`WT=ok NM=0`).

---

## 6. [TRACK 2 — GAME / ART ONLY] AAA Geometry Craftsmanship (`Forma-Pipe` v3.0)

> **Track 1 (Kỹ thuật / CAD) Notice:** SKIP organic subdivision, 3D noise displacement, and alpha-cutout cards. For Track 1, keep exact nominal CAD dimensions, engineering chamfers/fillets, and follow only the **Engine Gotchas** below (and `Forma-Pipe` precision rules in Section 5).

For **Track 2** non-trivial models (game assets, hard-surface/sci-fi, architecture, consumer products, sculptures, or nature), read [references/geometry_craftsmanship.md](./references/geometry_craftsmanship.md):
- **60 / 30 / 10 Form Hierarchy:** Never stop at primary blockout (`box`/`cyl`/`sweep`). Build secondary structural transitions (bevels, flanges, recesses, collars, mouldings) and tertiary accents (fasteners, seams, grilles, wear, folds).
- **Anti-Blocky Silhouettes:** Use `>= 16–32` radial profile vertices for hero curved/organic parts (`>= 32–64` for turned precision cylinders), ban Nyquist zigzag profiles (`cos((N/2)t)`), bevel visible 90° hard-surface edges (`bevel(..., segs=2..3)`), and refine curved coarse meshes in `pack_pbr_glb.mjs` (`subdivide: 1..2` + watertight 3D `displace`).
- **No Giant 3×3 Triangle Blobs for Thin Details:** For foliage, hex grilles, ornamental lattices, vents, feathers, or decals, use `5×5+` curved `sheet()` meshes OR arched `4×4` `sheet()` cards (`uvMode: "keep"`) paired with `scripts/gen_alpha_card.mjs` (`alphaMode: "MASK"`, `doubleSided: true`).
- **Engine Gotchas (Applies to BOTH Tracks):** `inst()` is a statement (pipe `smooth`/`unwrap`/`mat` onto `_prototype` *before* `inst()`); `rot()` pivots around world origin (always `prim | rot() | move()`); annular `revolve()` must repeat its first `(r, z)` point at the end to close hollow genus-1 profiles cleanly; stay under the `2048` global macro-call cap; avoid `remesh()` on fine faces/carvings; always inspect isolated close-ups with `read_file`.

---

## 7. [TRACK 2 — GAME / ART ONLY] CC0 PBR & Look-Dev Viewer Pipeline

> **STOP if on Track 1 (Kỹ thuật / CAD):** **SKIP THIS ENTIRE SECTION.** Do NOT run `fetch_cc0_pbr.mjs`, `gen_alpha_card.mjs`, `pack_pbr_glb.mjs`, or `build_viewer.mjs` for technical CAD/engineering models.

For **Track 2** models, upgrade Forma's clean watertight `.glb` to production Look-Dev quality using the 4 zero-dependency scripts below (see [references/pbr_gltf_materials.md](./references/pbr_gltf_materials.md), [references/cc0_asset_sources.md](./references/cc0_asset_sources.md), and [references/lighting_and_presentation.md](./references/lighting_and_presentation.md)):

1. **Search 2,875+ real CC0 textures & HDRIs offline (~10 ms) & cache any needed scan on demand** (`${FORMA_PBR_LIB:-./forma_pbr_library}\` — 24 starter scans + 3 HDRIs + `physicallybased.info` DB):
   ```powershell
   node "./skills/forma\scripts\fetch_cc0_pbr.mjs" search "brushed metal"
   node "./skills/forma\scripts\fetch_cc0_pbr.mjs" get polyhaven <slug> 1k
   node "./skills/forma\scripts\fetch_cc0_pbr.mjs" get ambientcg <AssetId> 1K-JPG
   node "./skills/forma\scripts\fetch_cc0_pbr.mjs" get-hdri <slug> 1k
   node "./skills/forma\scripts\fetch_cc0_pbr.mjs" lookup-mat "brass"
   ```
2. **Generate 1024px RGBA Alpha-Cutout PBR Cards when needed** (`grille:hex`, `grille:lattice`, `vent:louvers`, `foliage:broadleaf|fern|pine`, `decal:crack|grime`):
   ```powershell
   node "./skills/forma\scripts\gen_alpha_card.mjs" grille:hex ./cards/hex_grille
   ```
3. **Refine geometry + inject PBR maps, World-UVs, `TANGENT` & Khronos glTF 2.0 Extensions:**
   ```powershell
   node "./skills/forma\scripts\pack_pbr_glb.mjs" raw.glb final_pbr.glb materials_config.json
   ```
   Per-material JSON options: `subdivide` (`0|1|2` Curved PN-Triangle), `displace` (watertight 3D world-space relief), `smoothAngle`, `uvMode` (`box|cylindrical|spherical|keep`), `tileSizeM`, `alphaMode` (`OPAQUE|MASK|BLEND`), `tint` (`[r,g,b,1]` or `"hue"`), and extensions (`KHR_texture_transform`, `clearcoat`, `sheen`, `ior`, `specular`, `transmission`, `volume`, `anisotropy`).
4. **Package a 1-click Cinematic Look-Dev Viewer (`viewer.html`) with 5:1 contrast, `GTAOPass`, `UnrealBloomPass` & Wireframe toggle:**
   ```powershell
   node "./skills/forma\scripts\build_viewer.mjs" final_pbr.glb viewer.html --title "My 3D Asset" --mood studio --hdri "${FORMA_PBR_LIB:-./forma_pbr_library}\_hdri\studio_small_08_1k.hdr"
   ```

---

## 8. Mandatory Quality Audit (Run ONLY the Gate Matching Your Track)

### 8A. Track 1 — CAD & TCVN Engineering Gate (Kỹ thuật / Chế tạo)
1. **Calculate-First & Envelope Gate:** ALL engineering numbers (ratios, stresses, bearings, tolerances, mass, stackup) computed and verified via script *before* 3D modeling; every `bbox`/`size` matches spec in `units("mm")`.
2. **Watertight & Clearance Gate:** Every solid passes `--strict` (`WT=ok NM=0 B=0`), and mating parts / gear meshes pass `clearance(a, b)` / `section(part, z)` with zero unintended interference.
3. **Monochrome 3D & Clean Viewer Gate:** 3D model uses monochrome neutral CAD gray only (no color accents, no PBR textures, no bloom/GTAO/HDRI); if an HTML 3D viewer is included, it uses a light neutral CAD background, monochrome gray + dark edge lines, and minimal controls (NO complex HUD).
4. **TCVN & ISO 1101 Manufacturing QC Gate** (per [references/cad_tcvn_standards.md](./references/cad_tcvn_standards.md)): Drawings are **100% pure black-and-white (`#000` on `#fff`)** with TCVN 8-24 lineweights, TCVN 7284 font, TCVN 7286 standard scales, and TCVN title block (left margin 20 mm, first-angle symbol); detail sheets include machining features (chamfers, fillets, grinding undercuts at `Ra ≤ 0.8`, threads/keyways) and domain inspection tables (e.g. gear $x, W_k/M$); every GD&T frame is arrow-anchored with matching Datum triangles and valid ISO 1101 `Ø` rules (never `Ø` on runout `↗`); assembly shows axial retention and 100% BOM-to-balloon coverage; custom-part sheet coverage is complete (or missing parts explicitly declared).

### 8B. Track 2 — Game / Art Look-Dev Gate (Game Model & Visualization)
1. **Silhouette Gate:** No curved/organic limb, body, or dome looks blocky/polygonal (verified via `>= 16–32` profile verts or `subdivide` + `displace`).
2. **Edges & Thin-Detail Gate:** Hard-surface edges are beveled; thin cutouts (grilles, vents, leaves, lattices) use `5×5+` `sheet()` or RGBA `alphaMode: "MASK"` cards — never giant `3×3` triangles.
3. **UV & PBR Gate:** Confirm `avgTexelStretch <= 1.25`, `TANGENT` generated on all textured primitives, `roughnessFactor=1.0` with ARM/ORM, and no dark-crushed scanned albedo.
4. **Look-Dev Lighting Gate:** Deliver with `build_viewer.mjs` (`GTAOPass` + 5:1 key/fill contrast + genre-matched `--mood` & HDRI).
