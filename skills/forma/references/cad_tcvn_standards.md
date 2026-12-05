# Track 1 — Universal Manufacturing CAD, TCVN & ISO 1101 QC Standards

Authoritative reference for **Track 1 (Kỹ thuật / CAD & Chế tạo)** in `/forma`. Read this before creating any mechanical assembly, detail drawing, or manufacturing dossier. Every rule below applies universally across mechanical parts (gears, shafts, housings, brackets, hydraulic manifolds, fixtures, enclosures, etc.).

---

## 1. Manufacturing Feature Completeness (DFM / Machining Features)

Never deliver a detail drawing that only shows outer bounding dimensions (`L × W × H`) and main fits. Every machined part drawing MUST include:
1. **Edge Breaks & Stress Relief:** Explicit chamfers (`C1×45°`, `C1.5×45°` for bearing/seal lead-ins) and transition fillets (`R1.5`, `R2`, `R3`) at stepped shoulders to prevent stress concentration.
2. **Grinding Relief Grooves (Rãnh thoát đá mài):** Whenever a cylindrical journal or shoulder face requires precision grinding (`Ra ≤ 0.8 µm`, especially `Ra 0.2–0.4 µm` bearing/seal seats), specify a standard grinding undercut (`DIN 509 Form E / F` or `TCVN` equivalent) at the shoulder corner so the grinding wheel clears cleanly.
3. **Fastener, Thread & Locating Geometry:** Full thread callout + depth (`6× M10–6H sâu 20`, pitch if fine), dowel pin hole fit + depth (`2× Ø10 H7 sâu 16`), keyway dimensions per `DIN 6885` (`b × h × L` + tolerance `N9/JS9`), and bolt circle pitch diameter (`PCD Ø...` + angular spacing).
4. **Surface Roughness (TCVN 2511 / ISO 1302):** Attach checkmark roughness symbols directly to functional surfaces (and state general untouched/machined roughness in top-right corner, e.g. `Ra 3.2 (Ra 0.4, Ra 0.8)`).

---

## 2. Domain-Specific Shop-Floor Inspection Tables (Bảng Thông Số Đo Kiểm)

Whenever a part contains **standardized functional geometry** that cannot be inspected by simple calipers alone, its detail drawing MUST include a clean black-and-white **Inspection / Manufacturing Table**:

| Part / Feature Class | Mandatory Inspection Table Parameters |
| :--- | :--- |
| **Spur / Helical / Internal Gears** | Module $m$, Teeth $Z$, Pressure angle $\alpha$, Helix angle $\beta$, Profile shift coefficient $x$, Pitch/Tip/Root diameters ($d, d_a, d_f$), **Span measurement / Base tangent length $W_k$ (over $k$ teeth) OR Measurement over/between pins $M$ (with pin diameter $d_M$)**, ISO 1328 accuracy grade (e.g. Q5/Q6), pitch/profile tolerance, Heat-treatment case depth & hardness (HRC/HV). |
| **Splined Shafts / Hubs** | Standard (`DIN 5480 / ISO 4156`), Module, Teeth $Z$, Profile shift, Tolerance class, Measurement over/between pins $M$ ($d_M$). |
| **Precision Springs** | Wire diameter $d$, Mean coil diameter $D$, Active/Total coils ($n / n_t$), Free length $L_0$, Working loads & heights ($F_1/L_1, F_2/L_2$), Spring rate $k$, Material & shot-peening. |
| **Hydraulic / Pneumatic Manifolds** | Port thread standards (`G3/8" BSPP`, `M16×1.5`), Counterbore sealing face Ø & `Ra 1.6`, Hydrostatic proof pressure (bar) & hold time, Cleanliness class (`ISO 4406`). |
| **Sheet Metal / Weldments** | Material thickness $t$, Bend radius $R$, K-factor / Flat pattern size, Weld symbols (`ISO 2553` fillet throat `a`, intermittent pitch). |

In `Forma Studio`, embed these tables via `FormaStamp.spec_tables` (or the **Bảng thông số kiểm tra** panel in `Layout (TCVN)`).

---

## 3. Metrology-Valid GD&T & Datums (ISO 1101 / TCVN 5906)

A GD&T frame that QC cannot fixture or measure is invalid. Enforce these 4 hard rules:
1. **No Floating Frames:** Every Feature Control Frame MUST have a leader line + arrowhead pointing directly to the controlled surface, extension line, or axis dimension.
2. **Every Referenced Datum Must Exist on the Geometry:** If any GD&T frame references Datum `A`, `B`, or `C`, there MUST be a corresponding ISO 1101 **filled black triangle + boxed letter (`▼─[A]`)** anchored directly onto that physical datum surface or axis dimension on the drawing.
3. **Strict `Ø` Diameter Prefix Rule (Zero Tolerance-Zone Errors!):**
   - **NEVER use `Ø` on:** Circular Runout (`↗`), Total Runout (`↗↗`), Circularity/Roundness (`○`), Cylindricity (`⌭`), Flatness (`▱`), Straightness of a surface (`—`), Profile (`⌒`/`⌓`), or Symmetry (`⌯`).
   - **Use `Ø` ONLY on:** Cylindrical tolerance zones — Position of a hole/pin axis (`⌖`), Coaxiality/Concentricity of an axis (`⌾`), and Perpendicularity/Parallelism of an axis (`⊥`/`∥` relative to a plane/axis).
4. **Datum Priority Order:** List Datums in physical fixturing order (`Primary | Secondary | Tertiary` — e.g., primary mounting face or main bearing axis first, clocking dowel last).

---

## 4. Assembly Realism, Axial Retention & 100% BOM-to-Balloon Parity

1. **No Schematic "Floating" Parts:** Every rotating or loaded component (bearings, gears, clutch hubs, seals, spacers) on an Assembly Drawing MUST show real radial and axial locating hardware: stepped shaft shoulders, circlips/retaining rings (`DIN 471 / 472`), locknuts & lockwashers (`KM/MB`), spacer sleeves, preload shims/adjusting covers (especially for angular-contact or tapered roller bearing pairs!), keys/splines, and locating dowel pins (`DIN 6325`).
2. **100% BOM-to-Balloon Traceability:** Every single line item `1..N` in the Assembly BOM MUST have at least one matching numbered leader/balloon callout pointing to it on the Assembly Drawing views. Zero orphan BOM items.

---

## 5. Multi-Sheet Manufacturing Package Coverage

- **Production Release Standard:** Every **custom-manufactured (non-standard) part** in the assembly BOM requires its own standalone detail drawing sheet (`Tờ k / N`) — including housings (with internal oil/coolant channels), input/output shafts, carriers, pins, gears, clutch components, and custom covers. Standard off-the-shelf items (SKF bearings, DIN bolts, O-rings, FKM seals, circlips) are specified in the Assembly BOM only.
- **Honest Scope Disclosure:** If a user requests a quick concept or representative subset rather than a full production drawing pack, explicitly state which custom parts have detail sheets completed and which remain pending for full manufacturing release — never present a 4-part subset as a complete manufacturing package.
- **In `Forma Studio`:** Use the **Phạm vi tờ vẽ (Toàn cụm / Từng chi tiết)** selector and **Xuất trọn bộ chi tiết (Batch)** to isolate and export individual detail sheets for every custom part directly from the 3D assembly.
