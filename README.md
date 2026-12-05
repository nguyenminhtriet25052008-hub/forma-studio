# Forma Studio

> **[English](README.md)** · **[Tiếng Việt](README.vi.md)**

**Forma Studio** is a complete open-source **3D-to-Manufacturing CAD & Game Look-Dev Desktop Suite** built in **Rust + Tauri v2 + TypeScript + Three.js** on top of the pure-Rust [Forma](https://github.com/wrong-nebula/forma) polyhedral modeling kernel.

It combines:
1. **`forma-studio` Desktop App** (`apps/forma-studio`) — An AutoCAD-inspired Engineering CAD/TCVN workspace + an Unreal Engine 5-inspired PBR Look-Dev inspector, automatically switched via embedded `forma_stamp` metadata inside `.glb` or `.forma` files, with instant **`EN | VI` bilingual UI and drawing sheet generation**.
2. **`forma-drawing` Pure-Rust CAD Drafting & QC Kernel** (`crates/forma-drawing`) — Exact 1st-angle 3-view projections, spatial-grid Hidden-Line Removal, dynamic X/Y/Z cross-section slicing with clipped 45°/135° hatching, ISO 1101 / TCVN 5906 GD&T validation, DFM callouts, BOM-to-Balloon parity audit, isolated detail part sheets, and 100% pure monochrome SVG / exact-mm PDF / layered AutoCAD DXF + batch export.
3. **Full `Forma` Headless Engine & Agent Skill** (`crates/forma-*`, `skills/forma/`) — The complete pure-Rust `Forma-Pipe` engine (`CLI`, `WASM`, `MCP`, `STEP`/`GLB`/`3MF`/`STL`/`OBJ`), plus dual-track engineering/game AI agent skills and scripts.

---

## Dual-Mode Architecture (`forma_stamp` Routing)

Models carry an embedded glTF `asset.extras.forma_stamp` JSON block (or `# @forma:track=cad|game` header in `.forma` scripts). Dropping any `.glb`, `.forma`, `.stl`, or `.obj` into **Forma Studio** automatically activates the appropriate workspace:

### Mode 1: Engineering / CAD (`AutoCAD + ISO 1101 / TCVN`)
- **Neutral Monochrome 3D Viewport:** Shaded + crisp crease edges, pure monochrome, wireframe, dark/light background, camera presets (`Front`, `Top`, `Side`, `Iso`), live 3D `X / Y / Z` section plane slider, and part outliner visibility toggles.
- **2D Technical Drawing Sheet (`SVG / PDF / DXF`):**
  - Strictly `#000000` on `#ffffff` vector output (no web colors, no HUD clutter).
  - First-angle 3-view orthographic projection (`Front`, `Side`, `Top`) + dynamic `Section A-A` or `Isometric` view.
  - **Per-Part Isolation & Multi-Sheet Batch Export:** Isolate any custom part from an assembly into its own standalone detail drawing sheet (`Sheet k/N`), or 1-click **Batch Export (`SVG` / `PDF`)** to generate `01_ASSEMBLY` + every custom detail part (`02_<part>`..`N`), filtering out repeated standard fasteners.
  - **Metrology-Valid ISO 1101 / TCVN 5906 QC Auditor:** Interactive tools for 2-point snapped dimensions, filled-triangle **Datum** anchors (`▼─[A]`), **GD&T** frames with mandatory leader arrows, **DFM / `Ra`** callouts (`C×45°`, `R`, `DIN 509`, `M×depth`, `Ra`), and **BOM Position Balloons**. Live QC automatically flags missing Datums, un-ballooned BOM rows, and **auto-strips illegal `Ø` prefixes** from Runout (`↗`, `↗↗`), Circularity (`○`), Cylindricity (`⌭`), and Flatness (`▱`).
  - **Shop-Floor Inspection Tables (`SpecTable`):** Built-in pure B&W presets for Gear Manufacturing/QC (`m, Z, α, x, Wk/M, ISO 1328`), Shaft/Keyway (`DIN 6885`, `DIN 509`), and Heat Treatment, or loaded directly from `forma_stamp.spec_tables`.
  - **Real-Time `EN | VI` Switch:** Toggles UI and exported SVG/PDF/DXF labels between **English** (`FRONT VIEW`, `SECTION A-A`, `Item`, `Material`, `Scale`, `Sheet`) and **Vietnamese TCVN** (`HINH CHIEU DUNG`, `MAT CAT A-A`, `TT`, `Vat lieu`, `Ti le`, `To`).
- **3D CAD Export:** Faceted ISO 10303-21 `.step` export directly from the active tab.

### Mode 2: Game Art Look-Dev (`Unreal Engine 5` Inspector)
- **Viewport Shaders:** Instant switching between `Lit` (ACES Filmic + PMREM IBL), `Unlit`, `Wireframe`, `Normals`, and `UV Checker`.
- **Lighting & Post-Processing:** Local HDRI environment loading (`FORMA_PBR_LIB/_hdri`), mood presets (`Studio`, `Overcast`, `Golden`, `Night`), `GTAO`, `UnrealBloomPass`, turntable spin, and transparent-background `PNG Alpha` capture.
- **Asset Diagnostics:** Mesh Outliner, triangle/vertex counts, bounding box extents, and active glTF 2.0 extensions (`KHR_materials_*`).

---

## Repository Structure

```text
forma-studio/
├── apps/forma-studio/        # Tauri v2 + React + TypeScript + Three.js desktop app
│   ├── src/                  # Bilingual EN/VI UI, CAD 3D/2D viewports, UE5 Look-Dev viewport
│   └── src-tauri/            # Native Rust backend (direct forma-core / forma-lang / forma-drawing link)
├── crates/
│   ├── forma-drawing/        # Pure-Rust 3D->2D CAD composer, sectioner, ISO 1101 QC, SVG/PDF/DXF
│   ├── forma-core/           # Pure-Rust polyhedral CSG kernel
│   ├── forma-lang/           # Declarative Forma-Pipe / DSL parser & evaluator
│   ├── forma-cli/            # `forma` CLI tool
│   ├── forma-mcp/            # MCP stdio server
│   ├── forma-wasm/           # Zero-import WebAssembly core
│   ├── forma-server/         # Optional headless HTTP worker
│   └── forma-print/          # 3D printing DFM crate
├── skills/forma/             # Portable AI Agent skill (Dual-Track CAD vs Game + TCVN/ISO QC gates + PBR scripts)
├── bin/forma-studio.cmd      # Windows quick launcher
├── docs/                     # Core Forma documentation & benchmarks
└── LICENSE                   # GNU GPL v3.0 or later
```

---

## Quickstart & Build

### Prerequisites
- **Rust** (`>= 1.82`)
- **Node.js** (`>= 18`) & `npm`
- **Windows / Linux / macOS** Tauri v2 system prerequisites (on Windows: Microsoft Edge WebView2 Runtime, built into Windows 10/11).

### 1. Run Pure-Rust Kernel & Drawing Tests
```bash
cargo test --release -p forma-drawing
```

### 2. Build & Run Forma Studio Desktop App
```bash
cd apps/forma-studio
npm install
npx tauri dev        # development mode
# or build standalone native binary:
npx tauri build --no-bundle
```
The compiled executable on Windows is output to:
`apps/forma-studio/src-tauri/target/release/forma-studio.exe` (keep `WebView2Loader.dll` beside it when copying).

Launch directly with a file from CLI or drag-and-drop into the window:
```bash
forma-studio.exe path/to/assembly.glb
```

### 3. Stamp Existing Models for Auto Mode Detection
Use Node.js with the included helper script:
```bash
node skills/forma/scripts/stamp_glb.mjs model.glb --track cad --title "PLANETARY GEARBOX" --dwg "PG-00-01" --material "18CrNiMo7-6" --mass 12.5
node skills/forma/scripts/stamp_glb.mjs prop.glb --track game --mood studio
```

---

## Author & Contact

- **Author:** **Nguyễn Minh Triết** (`@nguyenminhtriet25052008-hub`)
- **Affiliation:** Student (Cohort 2026), Faculty of Electrical and Electronics Engineering, Ho Chi Minh City University of Technology (**HCMUT**, VNU-HCM)
- **Email:** [nguyenminhtriet25052008@gmail.com](mailto:nguyenminhtriet25052008@gmail.com)
- **GitHub:** [https://github.com/nguyenminhtriet25052008-hub](https://github.com/nguyenminhtriet25052008-hub)
- **Issues / Feedback:** Open an [Issue](https://github.com/nguyenminhtriet25052008-hub/forma-studio/issues) on this repository for bug reports, TCVN / ISO 1101 drafting feedback, or collaboration.

---

## Upstream Attribution & Licensing

Built upon [Forma](https://github.com/wrong-nebula/forma) (`GPL-3.0-or-later`) with original upstream engine crates (`forma-core`, `forma-lang`, `forma-cli`, `forma-mcp`, `forma-wasm`, `forma-server`, `forma-print`) preserved and extended with `crates/forma-drawing`, `apps/forma-studio`, and `skills/forma`.

- **Project & Combined Distributions (`LICENSE`):** GNU General Public License v3.0 or later (**`GPL-3.0-or-later`**), governing all Rust crates linked against `Forma` and compiled binaries.
- **Standalone Frontend UI & Skill Pack (`LICENSE-MIT`):** Newly authored frontend React/TypeScript UI code (`apps/forma-studio/src/`) and standalone AI agent skill scripts (`skills/forma/`) are additionally licensed under the **MIT License** (`LICENSE-MIT`).
