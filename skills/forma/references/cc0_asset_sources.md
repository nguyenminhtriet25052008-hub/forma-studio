# Infinite CC0 Photogrammetry Library & Live API Sources

To maximize material diversity without bloating disk storage, Forma uses a **3-Tier Texture Architecture** backed by `${FORMA_PBR_LIB:-./forma_pbr_library}\`.

---

## Tier 1 — Local Searchable Index (~2,875+ Real CC0 Assets Offline!)

Stored in `${FORMA_PBR_LIB:-./forma_pbr_library}\_database\`:
- `polyhaven_textures.json` — **874** real 8K-origin CC0 photogrammetry PBR texture sets (names, categories, tags, physical dimensions).
- `polyhaven_hdris.json` — **1,001** real CC0 HDRIs (studio, overcast, forest, sunset, indoor, night, pure skies).
- `ambientcg_materials.json` — **1,000** top popular CC0 materials from ambientCG's **2,047+** library (metals, fabrics, plastics, tiles, wood, stone, foliage, decals, architectural).
- `materials.json` & `lightsources.json` — Full measured `physicallybased.info` database.

Search all 2,875+ assets instantly offline (~10 ms):
```powershell
node "./skills/forma\scripts\fetch_cc0_pbr.mjs" search "brushed steel"
node "./skills/forma\scripts\fetch_cc0_pbr.mjs" search "marble" --type texture --limit 15
node "./skills/forma\scripts\fetch_cc0_pbr.mjs" search "studio softbox" --type hdri
```

---

## Tier 2 — On-Demand Auto-Cached Downloader (`scripts/fetch_cc0_pbr.mjs`)

### Source A: Poly Haven Public API v2 (Preferred for Direct glTF Packing!)
- **License:** CC0 1.0 Universal (no key required; set descriptive `User-Agent`).
- **Endpoints:**
  - Catalog: `https://api.polyhaven.com/assets?t=textures` (or `hdris`)
  - Files: `https://api.polyhaven.com/files/<slug>`
- **Why Preferred:** Serves pre-packed glTF-ready **`arm`** (`R=AO, G=Roughness, B=Metallic`), **`nor_gl`** (OpenGL `+Y` Up), and **`Diffuse`** (or `col1`/`diff`) directly at `1k`, `2k`, or `4k` in JPG or PNG — zero zip unpacking needed!
- **Command:**
  ```powershell
  node "./skills/forma\scripts\fetch_cc0_pbr.mjs" get polyhaven <slug> 1k
  node "./skills/forma\scripts\fetch_cc0_pbr.mjs" get-hdri <slug> 1k
  ```

### Source B: ambientCG API v3 (2,047+ Materials — Great for Niche Fabrics, Plastics, Sci-Fi, Decals)
- **License:** CC0 1.0 Universal (no key required).
- **Endpoint:** `https://ambientcg.com/api/v3/assets?type=material&q=<query>&include=title,maps,dimensions,downloads`
- **Download Format:** Returns `assets[].downloads[]` with ZIP links (`1K-JPG`, `2K-JPG`, `4K-PNG`) containing `Color`, `NormalGL`, `Roughness`, `AmbientOcclusion`, `Metalness`.
- **Command (downloads, extracts, and normalizes filenames automatically!):**
  ```powershell
  node "./skills/forma\scripts\fetch_cc0_pbr.mjs" get ambientcg <AssetId> 1K-JPG
  ```

Downloaded assets are automatically cached in `${FORMA_PBR_LIB:-./forma_pbr_library}\cache\<provider>\<slug>_<res>\` so future runs are instant offline.

---

## Tier 3 — Pre-Downloaded Offline Starter Pack (24 Materials + 3 HDRIs)

Ready immediately with zero network access in `${FORMA_PBR_LIB:-./forma_pbr_library}\`:

| Domain | Ready Folders (`albedo` + `normal_gl` + `arm`) |
| :--- | :--- |
| **Nature / Organic** | `01_bark_ancient` (`bark_brown_02`), `09_forest_soil_leaves` (`brown_mud_leaves_01`), `10_mossy_stone` (`mossy_rock`), `14_moss_wood` (`moss_wood`), `15_dry_fallen_leaves` (`dry_decay_leaves`), `23_sand_desert` (`sand_01`) |
| **Stone / Heritage** | `02_sandstone_carved` (`large_sandstone_blocks`), `03_weathered_rock` (`rock_face`), `04_old_red_brick` (`medieval_red_brick`), `07_terracotta_roof_tiles` (`clay_roof_tiles_02`), `08_weathered_plaster` (`clay_plaster`), `13_mossy_sandstone` (`mossy_sandstone`) |
| **Wood / Timber** | `05_aged_dark_timber` (`dark_wood`), `06_weathered_planks` (`weathered_planks`), `22_oak_wood_clean` (`oak_veneer_01`) |
| **Architecture / Interior** | `12_worn_concrete` (`concrete_floor_worn_001`), `17_marble_polished` (`marble_01`), `18_ceramic_tiles` (`floor_tiles_06`), `19_woven_fabric` (`denim_fabric`), `20_aged_leather` (`leather_red_02`), `21_asphalt_road` (`asphalt_02`) |
| **Metals / Industrial** | `11_oxidized_metal_verdigris` (`green_metal_rust`), `16_metal_plate_steel` (`blue_metal_plate`), `24_painted_metal_worn` (`rusty_metal_02`) |
| **HDRIs (`_hdri/`)** | `autumn_forest_01_1k.hdr` (moody forest), `studio_small_08_1k.hdr` (product/CAD studio), `kloofendal_48d_partly_cloudy_puresky_1k.hdr` (daylight outdoor) |

> **Pro Tip — Multiplying Diversity with `baseColorFactor` + Extensions:** A single clean scan (e.g., `17_marble_polished`, `19_woven_fabric`, `22_oak_wood_clean`, `16_metal_plate_steel`) can generate dozens of distinct realistic materials simply by combining `baseColorFactor` tint + `KHR_texture_transform` scale + `KHR_materials_clearcoat` / `sheen` / `anisotropy` in `pack_pbr_glb.mjs`!
