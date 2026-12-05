# Forma Studio (Tiếng Việt)

> **[English](README.md)** · **[Tiếng Việt](README.vi.md)**

**Forma Studio** là bộ công cụ mã nguồn mở **xem mô hình 3D & xuất hồ sơ bản vẽ chế tạo CAD TCVN / ISO 1101 + kiểm định Game PBR**, xây dựng thuần bằng **Rust + Tauri v2 + TypeScript + Three.js** trên nền lõi hình học [Forma](https://github.com/wrong-nebula/forma).

Bao gồm trọn bộ:
1. **Ứng dụng Desktop `Forma Studio`** (`apps/forma-studio`) — Kết hợp không gian **Kỹ thuật CAD (phong cách AutoCAD + TCVN/ISO)** và không gian **Game Model Look-Dev (phong cách Unreal Engine 5)**, tự động chuyển chế độ qua dấu ấn `forma_stamp` nhúng trong `.glb` hoặc `.forma`, hỗ trợ chuyển đổi trực tiếp **2 ngôn ngữ `EN | VI`**.
2. **Lõi chuyển đổi 3D → Bản vẽ kỹ thuật `forma-drawing`** (`crates/forma-drawing`) — Chiếu góc thứ nhất 3 hình chiếu, khử nét khuất theo lưới không gian, mặt cắt động X/Y/Z gạch 45°/135° gọn trong thành đặc, kiểm lỗi ISO 1101 / TCVN 5906 tự động, tách từng chi tiết gia công và xuất hàng loạt `SVG` / `PDF` chuẩn mm / `DXF` phân lớp AutoCAD.
3. **Trọn bộ lõi `Forma` & Skill `/forma`** (`crates/forma-*`, `skills/forma/`) — CLI, WASM, MCP server và bộ skill hai hướng (`Track 1 CAD/TCVN` vs `Track 2 Game PBR`).

---

## Hai chế độ làm việc (Nhận diện tự động qua `forma_stamp`)

### 1. Chế độ Kỹ thuật / CAD (`AutoCAD + TCVN / ISO 1101`)
- **Viewport 3D đơn sắc trung tinh:** `Shaded + Nét`, `Đơn sắc`, `Khung dây`, nền sáng/tối, góc chiếu chuẩn (`Đứng`, `Bằng`, `Cạnh`, `Trục đo`), thanh trượt cắt mặt phẳng X/Y/Z và cây ẩn/hiện từng chi tiết.
- **Tờ bản vẽ 2D chuẩn TCVN (100% đen `#000000` trên trắng `#ffffff`):**
  - Tự động chiếu 3 hình chiếu góc thứ nhất + mặt cắt `A-A` hoặc hình chiếu trục đo `ISO`.
  - **Tách chi tiết & Xuất trọn bộ (Batch Export):** Cô lập từng chi tiết ra tờ chế tạo riêng (`Tờ k/N`), hoặc xuất 1 lần toàn bộ `01_ASSEMBLY` + tất cả tờ chi tiết gia công riêng (`SVG` / `PDF` / `DXF`), tự lọc bỏ bu-lông tiêu chuẩn lặp lại.
  - **Bộ kiểm tra QC ISO 1101 & BOM trực tiếp:** Đặt thước 2 điểm bắt dính, chuẩn **Datum (`▼─[A]`)**, khung **GD&T** có mũi tên chỉ bề mặt, ký hiệu **gia công / độ nhám (`Ra`, vát mép `C`, `DIN 509`, lỗ ren)** và **Số vị trí BOM**. Tự động cảnh báo thiếu Datum, thiếu đánh số BOM và **tự gỡ ký hiệu `Ø` sai chuẩn** trên độ đảo (`↗`, `↗↗`), độ tròn (`○`), độ trụ (`⌭`), độ phẳng (`▱`).
  - **Bảng thông số kiểm tra chế tạo (`SpecTable`):** Chèn nhanh bảng thông số bánh răng (`m, Z, α, x, Wk/M, cấp ISO 1328`), trục/then, nhiệt luyện hoặc đọc tự động từ `forma_stamp`.
  - **Xuất CAD 3D:** Xuất `.step` (ISO 10303-21) trực tiếp.

### 2. Chế độ Game Model (`Unreal Engine 5 Look-Dev`)
- Đổi chế độ hiển thị: `Lit`, `Unlit`, `Wireframe`, `Normals`, `UV Checker`.
- Nạp HDRI offline (`FORMA_PBR_LIB/_hdri`), ánh sáng `Studio / Overcast / Golden / Night`, hiệu ứng `GTAO`, `Bloom`, xoay bàn xoay, chụp `PNG` & `PNG Alpha` nền trong suốt, Outliner và thống kê lưới / glTF extensions.

---

## Biên dịch & Chạy

```bash
# 1. Chạy test lõi bản vẽ & QC ISO 1101
cargo test --release -p forma-drawing

# 2. Chạy hoặc đóng gói ứng dụng Forma Studio
cd apps/forma-studio
npm install
npx tauri dev
npx tauri build --no-bundle
```

File thực thi trên Windows nằm tại `apps/forma-studio/src-tauri/target/release/forma-studio.exe` (giữ kèm `WebView2Loader.dll` cùng thư mục khi chép đi nơi khác).

---

## Bản quyền & Nguồn gốc

Phát triển mở rộng từ dự án [Forma](https://github.com/wrong-nebula/forma) theo giấy phép **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** — xem chi tiết trong [`LICENSE`](LICENSE).
