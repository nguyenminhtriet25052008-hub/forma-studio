# Cinematic PBR Lighting & Look-Dev Presentation Guide (`build_viewer.mjs`)

Why high-detail geometry & 4K textures still look cheap under bad lighting — and the universal Look-Dev standards enforced by `scripts/build_viewer.mjs`.

---

## 1. The #1 Cause of "Flat / Plastic" 3D Renders: Ambient Flood

If ambient fill (`HemisphereLight` + `scene.environmentIntensity` + `RimLight`) approaches or exceeds your directional Key light, shadow contrast collapses and every surface bump vanishes.

### Mandatory Key-to-Fill Lighting Ratios
| Look-Dev Mood | Key Sun Intensity & Angle | Ambient / IBL Fill (`hemiI` / `envI`) | Best For |
| :--- | :--- | :--- | :--- |
| **`studio` (Studio Look-Dev)** | `2.8` at `34°` elevation (`45°` azimuth) | `hemi: 0.28`, `envI: 0.55` + crisp back rim `0.9` | CAD, mechanical parts, consumer products, sculptures, vehicles |
| **`mist` (Overcast Atmospheric)** | `2.6` at `28°` low sculpting angle | `hemi: 0.26`, `envI: 0.42` + depth `FogExp2` | Environments, ruins, architecture, nature, moody scenes |
| **`golden` (Golden Hour)** | `3.6` warm `3600K` at `18°` grazing angle | `hemi: 0.22`, `envI: 0.45` + cool sky bounce | Architectural hero shots, landscapes, automotive exteriors |
| **`night` (Dark Dramatic)** | `1.8` cool moonlight `4100K` + strong rim `1.1` | `hemi: 0.14`, `envI: 0.22` | Sci-fi, glowing emissives, lanterns, clearcoat highlights |

---

## 2. Real-Time Post-Processing & Contact Grounding

`scripts/build_viewer.mjs` renders through Three.js `EffectComposer`:
1. **`RenderPass`** — Full linear HDR scene pass with ACES Filmic tone mapping (`toneMappingExposure: 1.0–1.15`).
2. **`GTAOPass` (Ground-Truth Ambient Occlusion)** — Computes physically based real-time crevice and contact occlusion in corners, under bases, inside recessed panels, beneath eaves, and across sculpted folds. Toggleable via HUD for low-end GPUs.
3. **`UnrealBloomPass` (Selective Subtle Glow)** — High threshold (`0.92`), low strength (`0.28`) so ONLY true emissive surfaces (`emissive_strength > 1.0`) and bright metallic specular glints bloom gently without washing out the scene.
4. **`OutputPass`** — Applies ACES Filmic tone mapping & sRGB output encoding cleanly at the end of the pipeline.

---

## 3. Crisp Shadow Map Engineering

- **Tight Bounding-Sphere Frustum:** Auto-fit `sun.shadow.camera` (`left/right/top/bottom = ±radius * 1.15`, `near/far` tight around scene center) so 100% of the `2048×2048` shadow map texels cover the actual model rather than empty space.
- **Zero Shadow Acne / Zero Peter-Panning:** Use `shadow.bias = -0.0003`, `shadow.normalBias = 0.022`, and `shadow.radius = 2.2` (`PCFSoftShadowMap`).
- **HUD Look-Dev Inspection Controls:** Every generated `viewer.html` includes one-click toggles for **GTAO**, **Bloom**, **Wireframe** (instant silhouette & subdivision audit!), and **Auto-Rotate**, plus 4 auto-fitted camera angles (`Hero 3/4`, `Mặt trước`, `Mặt bên`, `Cận cảnh`) unless overridden with `--presets`.
