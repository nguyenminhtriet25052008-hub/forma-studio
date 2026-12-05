# Khronos glTF 2.0 PBR Materials & Extensions Reference

Authoritative reference synthesized from Khronos glTF 2.0 specifications, Poly Haven Technical Standards, Blender glTF 2.0 Exporter docs, and `physicallybased.info` (saved locally at `${FORMA_PBR_LIB:-./forma_pbr_library}\_database\materials.json`).

---

## 1. Core glTF 2.0 Metallic-Roughness Channel & Color Space Rules

| Map Slot | glTF Property | Color Space | Channel Layout | Critical Factor Rule |
| :--- | :--- | :--- | :--- | :--- |
| **Base Color / Albedo** | `pbrMetallicRoughness.baseColorTexture` | **sRGB** | `RGB` (+ optional `A` opacity) | `baseColorFactor` multiplies texture linearly — use `[1,1,1,1]` for raw scanned color, or subtle tint `[r,g,b,1]` to derive color variants from 1 scan! |
| **Normal Map** | `normalTexture` | **Linear** | Tangent-space **OpenGL `+Y` Up** (`R=+X, G=+Y, B=+Z`) | Use Poly Haven `nor_gl` or ambientCG `NormalGL` (NEVER DirectX `-Y` without inverting G!). Adjust intensity via `normalTexture.scale` (`0.5–1.5`). |
| **ORM / ARM Packed** | `pbrMetallicRoughness.metallicRoughnessTexture` + `occlusionTexture` | **Linear** | `R = AO`, `G = Roughness`, `B = Metallic` | **MUST set `roughnessFactor: 1.0` and `metallicFactor: 1.0`** when attaching an ORM/ARM texture, otherwise glTF multiplies texture × factor! Adjust AO via `occlusionTexture.strength` (`0.6–1.0`). |
| **Emissive** | `emissiveTexture` + `emissiveFactor` | **sRGB** | `RGB` | Pair with `KHR_materials_emissive_strength` (`> 1.0`) for flames, neon, glowing screens. |

> **CRITICAL Anti-Stretch, Anti-Blocky & Anti-Patchy ("Loang Lổ") Pipeline Rules (Built into `scripts/pack_pbr_glb.mjs`):**
> Forma's built-in `unwrap(angle=45)` cuts curved meshes into dozens of arbitrarily rotated jigsaw islands packed into `[0,1]^2` without real-world meter scale, and coarse CSG cages (`400–1,000` tris) look boxy up close.
> **Mandatory Pipeline Features (`materials_config.json` per-material rules):**
> 1. **Geometry Refinement (`subdivide`, `displace`, `smoothAngle`):**
>    - Set `"subdivide": 1` or `2` on coarse curved/organic meshes to run **Curved PN-Triangle / Phong Subdivision** (turning angular sweeps/lofts into silky rounded silhouettes while keeping planar CAD surfaces lightweight at `0`).
>    - Set `"displace": { "strength": 0.025, "freq": 3.5, "octaves": 4, "ridge": true }` to push vertices along smooth normals using continuous **3D world-space `(x,y,z)` coordinates** — **100% crack-free & watertight**, giving real 3D physical relief on stone, wood, bark, terrain, hammered metal, or fabric!
>    - Set `"smoothAngle": 75` (organic) or `35` (hard-surface) to recompute area-weighted smooth normals cleanly after subdivision/displacement.
> 2. **4 Smart UV Modes + Gram-Schmidt `TANGENT` (`VEC4`):**
>    - `"uvMode": "box"` (default) — meter-accurate triplanar box projection (`tileSizeM`) for walls, ground, blocks, statues, props.
>    - `"uvMode": "cylindrical"` — seamless radial projection with per-triangle `±π` seam unwrapping for columns, pipes, bottles, limbs, trunks.
>    - `"uvMode": "spherical"` — seamless spherical projection for domes, bulbs, helmets, orbs.
>    - `"uvMode": "keep"` — preserves Forma's clean `[0,1]^2` parametric `sheet()` UVs for **Alpha-Cutout Cards** (`alphaMode: "MASK"`), screens, labels, and decals!
> 3. **Alpha-Cutout & Translucent Thin Details (`alphaMode`):**
>    - Supports `"alphaMode": "MASK"` (`"alphaCutoff": 0.45`, `"doubleSided": true`) for grilles, lattices, louvers, foliage cards, feathers, and decals (`scripts/gen_alpha_card.mjs`), and `"alphaMode": "BLEND"` for semi-transparent overlays.
> 4. **Never Double-Darken Macbeth-Calibrated Scans:** Forma exports dark sRGB colors as tiny linear `baseColorFactor` values (`~0.03–0.06`). Use default `[1,1,1,1]`, explicit bright linear tints `[0.65..1.0]`, or `"tint": "hue"` (luminance-normalized tinting).
> 5. **Match Scan Scale to Geometry:** Never apply a macro multi-object photo (e.g., 50 roof tiles or 50 bricks) onto a single individually modeled 3D tile/brick — use a homogeneous material scan instead.

---

## 2. Ratified Khronos glTF 2.0 Material Extensions (Supported by `scripts/pack_pbr_glb.mjs`)

Always register used extensions in top-level `gltf.extensionsUsed`!

### A. `KHR_texture_transform` (UV Tiling, Aspect Correction & Rotation)
Attached inside any `textureInfo` (`baseColorTexture`, `normalTexture`, `metallicRoughnessTexture`, `occlusionTexture`). **Requires sampler `wrapS: 10497, wrapT: 10497` (`REPEAT`).**
```json
"extensions": {
  "KHR_texture_transform": {
    "offset": [0.0, 0.0],
    "rotation": 0.0,
    "scale": [3.0, 3.0]
  }
}
```
- **When to use:** Large meshes (trunks, terrain, walls, roofs) whose LSCM UV islands cover multiple meters — set `scale: [3, 3]` or `[6, 6]` so a 1K/2K seamless scan renders razor-sharp without stretching! For non-square scans (`2:1`), adjust `scale` to `[2, 1]` or `[1, 2]`.

### B. `KHR_materials_clearcoat` (Wet Surfaces, Varnish, Lacquer, Glaze, Car Paint)
```json
"KHR_materials_clearcoat": {
  "clearcoatFactor": 0.65,
  "clearcoatRoughnessFactor": 0.12
}
```
- **Use for:** Rain-dampened stone/bark (`factor: 0.25–0.45, roughness: 0.22–0.35`), lacquered wood/ceramics (`0.8–1.0, 0.05–0.12`), automotive clearcoat (`1.0, 0.04`).

### C. `KHR_materials_sheen` (Velvet Moss, Fabric, Cloth, Fuzzy Organic Surfaces)
```json
"KHR_materials_sheen": {
  "sheenColorFactor": [0.35, 0.45, 0.24],
  "sheenRoughnessFactor": 0.65
}
```
- **Use for:** Velvety moss cushions, linen, velvet, woven robes, dusty foliage fuzz at grazing angles.

### D. `KHR_materials_ior` & `KHR_materials_specular` (Accurate Dielectric Reflections)
```json
"KHR_materials_ior": { "ior": 1.333 },
"KHR_materials_specular": {
  "specularFactor": 0.7,
  "specularColorFactor": [1.0, 1.0, 1.0]
}
```
- Default glTF IOR is `1.5` (`F0 = 0.04`). Lower `specularFactor` (`0.25–0.5`) on ultra-matte dusty plaster/soil/ash; raise IOR for quartz (`1.54`), jade/pearl (`1.68`), sapphire (`1.77`), or lower for water (`1.333`) / ice (`1.31`).

### E. `KHR_materials_transmission` & `KHR_materials_volume` (Glass, Water, Jade, Lantern Panes)
```json
"KHR_materials_transmission": { "transmissionFactor": 0.92 },
"KHR_materials_ior": { "ior": 1.50 },
"KHR_materials_volume": {
  "thicknessFactor": 0.02,
  "attenuationDistance": 0.5,
  "attenuationColor": [0.88, 0.96, 0.92]
}
```

### F. `KHR_materials_anisotropy` (Brushed Metal, Machined Aluminum/Steel, Silk)
```json
"KHR_materials_anisotropy": {
  "anisotropyStrength": 0.7,
  "anisotropyRotation": 0.0
}
```

---

## 3. Physically Measured Reference Values (`physicallybased.info` Cheat Sheet)

*(Linear RGB baseColor values — never use pure `#000000` or `#FFFFFF` on real materials!)*

| Material | Linear RGB Albedo | Metallic | Typical Roughness | IOR |
| :--- | :--- | :--- | :--- | :--- |
| **Charcoal / Soot** | `(0.020, 0.020, 0.020)` | `0.0` | `0.90 – 0.98` | `1.50` |
| **Wet Asphalt** | `(0.043, 0.041, 0.040)` | `0.0` | `0.25 – 0.55` (+ clearcoat) | `1.60` |
| **Foliage / Grass** | `(0.105, 0.133, 0.041)` | `0.0` | `0.45 – 0.68` | `1.50` |
| **Old Brick** | `(0.262, 0.095, 0.061)` | `0.0` | `0.82 – 0.94` | `1.50` |
| **Terracotta / Clay** | `(0.555, 0.212, 0.110)` | `0.0` | `0.72 – 0.88` | `1.50` |
| **Sand / Sandstone** | `(0.440, 0.386, 0.231)` | `0.0` | `0.78 – 0.92` | `1.50` |
| **Concrete / Mortar** | `(0.510, 0.510, 0.510)` | `0.0` | `0.80 – 0.94` | `1.50` |
| **Marble / Porcelain** | `(0.79, 0.76, 0.73)` | `0.0` | `0.10 – 0.35` (+ clearcoat) | `1.50` |
| **Rust (Dielectric!)** | `(0.181, 0.057, 0.017)` | `0.0` | `0.78 – 0.94` | `1.50` |
| **Cast Iron** | `(0.530, 0.513, 0.494)` | `1.0` | `0.45 – 0.68` | — |
| **Stainless Steel** | `(0.669, 0.639, 0.598)` | `1.0` | `0.15 – 0.38` | — |
| **Brass / Antique Bronze** | `(0.910, 0.778, 0.423)` | `1.0` | `0.22 – 0.50` | — |
| **Copper** | `(0.932, 0.623, 0.522)` | `1.0` | `0.18 – 0.45` | — |
| **Gold** | `(1.000, 0.773, 0.307)` | `1.0` | `0.10 – 0.30` | — |

### Calibrated Light Source Temperatures (`lightsources.json`)
- **Candle / Oil Lamp:** `1850 K` (warm amber `#FF9238`)
- **Incandescent Bulb:** `2700 K`
- **Moonlight:** `4100 K`
- **Direct Sunlight:** `5778 K`
- **Overcast / Open Sky:** `6500 – 10000 K` (cool misty blue-gray)
