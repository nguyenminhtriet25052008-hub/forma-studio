use forma_drawing::{
    BomBalloon, DatumMarker, DrawingConfig, FeatureCallout, GdtCallout, GdtSymbol, PaperSize,
    SectionAxis, SpecTable, TrackMode, export_tcvn::compose_sheet, export_tcvn_dxf,
    export_tcvn_pdf, export_tcvn_svg, read_glb_parts_and_stats, read_glb_stamp,
};
use std::path::Path;

#[test]
fn e2e_real_gearbox_tcvn_svg_pdf_dxf() {
    let glb_path = Path::new(
        r"c:\Users\GIGABYTE\.gemini\antigravity\scratch\planetary_gearbox_3stage_cad\hop_so_full.glb",
    );
    if !glb_path.exists() {
        return;
    }
    let bytes = std::fs::read(glb_path).expect("read gearbox glb");
    let stamp = read_glb_stamp(&bytes).expect("gearbox must have forma_stamp");
    assert_eq!(stamp.track, TrackMode::Cad);
    assert_eq!(stamp.drawing_no, "HSHT30-00-00");

    let (parts, stats) = read_glb_parts_and_stats(&bytes, true).expect("parse gearbox parts");
    assert!(parts.len() >= 40, "expected multi-part gearbox, got {}", parts.len());
    assert!(stats.total_triangles > 40_000);

    let cfg = DrawingConfig {
        paper: PaperSize::A2,
        scale: "auto".to_owned(),
        show_hidden: false, // fast crisp silhouette+crease test
        show_iso: false,
        section_enabled: true,
        section_axis: SectionAxis::Y,
        section_ratio: 0.5,
        show_bom: true,
        title: stamp.title.clone(),
        drawing_no: stamp.drawing_no.clone(),
        material: stamp.material.clone(),
        mass_text: format!("{:.1} kg", stamp.mass_kg.unwrap_or(127.2)),
        designer: "Ky su TK".to_owned(),
        bom: parts
            .iter()
            .take(10)
            .enumerate()
            .map(|(i, (n, _))| forma_drawing::BomItem {
                id: (i + 1) as u32,
                name: n.clone(),
                qty: 1,
                material: "Thep / Gang".to_owned(),
                note: String::new(),
            })
            .collect(),
        balloons: (1..=10)
            .map(|i| BomBalloon {
                item_id: i,
                tx: 60.0 + f64::from(i) * 14.0,
                ty: 110.0,
                lx: 55.0 + f64::from(i) * 14.0,
                ly: 28.0,
            })
            .collect(),
        ..DrawingConfig::default()
    };

    let sheet = compose_sheet(&parts, &cfg);
    assert_eq!(sheet.qc.bom_covered, 10);
    assert!(sheet.qc.missing_bom_ids.is_empty());
    let svg = export_tcvn_svg(&sheet);
    let pdf = export_tcvn_pdf(&sheet);
    let dxf = export_tcvn_dxf(&sheet);

    assert!(svg.contains("<svg") && svg.contains("HSHT30-00-00"));
    assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
    assert!(dxf.contains("OUTLINE") && dxf.contains("HATCH") && dxf.contains("EOF"));

    let out_dir = Path::new(
        r"c:\Users\GIGABYTE\.gemini\antigravity\scratch\planetary_gearbox_3stage_cad\forma_studio_qa",
    );
    std::fs::create_dir_all(out_dir).expect("mkdir qa");
    std::fs::write(out_dir.join("qa_gearbox_tcvn.svg"), svg.as_bytes()).expect("write svg");
    std::fs::write(out_dir.join("qa_gearbox_tcvn.pdf"), &pdf).expect("write pdf");
    std::fs::write(out_dir.join("qa_gearbox_tcvn.dxf"), dxf.as_bytes()).expect("write dxf");

    // Isolated Manufacturing Detail Sheet (e.g. Stage-3 Sun Gear) with ISO 1101 Datum, anchored GD&T, Ra & Gear Inspection Table
    if let Some((sun_name, _)) = parts.iter().find(|(n, _)| n.contains("s3_sun") || n.contains("sun")) {
        let mut detail_cfg = DrawingConfig {
            paper: PaperSize::A3,
            scale: "auto".to_owned(),
            show_hidden: false,
            show_iso: true,
            section_enabled: true,
            section_axis: SectionAxis::Y,
            section_ratio: 0.5,
            show_bom: false,
            part_filter: Some(sun_name.clone()),
            sheet_label: "2/12".to_owned(),
            title: format!("BANH RANG MAT TROI ({})", sun_name.to_uppercase()),
            drawing_no: "HSHT30-03-01".to_owned(),
            material: "18CrNiMo7-6 (58-62 HRC)".to_owned(),
            mass_text: "2.4 kg".to_owned(),
            designer: "Ky su TK".to_owned(),
            spec_tables: vec![SpecTable {
                title: "THONG SO CHE TAO & KIEM TRA BANH RANG".to_owned(),
                rows: vec![
                    ("Mo-dun phap tuyen m".to_owned(), "3.5 mm".to_owned()),
                    ("So rang Z / Goc ap luc alpha".to_owned(), "20 / 20 deg".to_owned()),
                    ("He so dich chinh x".to_owned(), "+0.25".to_owned()),
                    ("Phap tuyen chung W3".to_owned(), "27.42 ±0.03 mm".to_owned()),
                    ("Cap chinh xac ISO 1328".to_owned(), "Cap 6 (Mai rang)".to_owned()),
                    ("Nhiet luyen tham cacbon".to_owned(), "58-62 HRC, sau 0.8-1.1".to_owned()),
                ],
            }],
            ..DrawingConfig::default()
        };
        // First pass to locate real snap points on the isolated front view
        let probe = compose_sheet(&parts, &detail_cfg);
        let front_snaps: Vec<_> = probe.snaps.iter().filter(|s| s.view == "front").collect();
        let (ax, ay) = front_snaps.first().map(|s| (s.sx, s.sy)).unwrap_or((90.0, 95.0));
        let (bx, by) = front_snaps.get(2).map(|s| (s.sx, s.sy)).unwrap_or((125.0, 75.0));
        let (cx, cy) = front_snaps.get(4).map(|s| (s.sx, s.sy)).unwrap_or((110.0, 120.0));

        detail_cfg.datums.push(DatumMarker {
            label: "A".to_owned(),
            tx: ax,
            ty: ay,
            bx: ax,
            by: ay + 14.0,
        });
        detail_cfg.gdts.push(GdtCallout {
            symbol: GdtSymbol::Runout,
            tolerance: "0.012".to_owned(),
            use_diameter: false,
            datums: vec!["A".to_owned()],
            tx: bx,
            ty: by,
            lx: bx + 20.0,
            ly: (by - 14.0).max(16.0),
        });
        detail_cfg.features.push(FeatureCallout {
            kind: "roughness".to_owned(),
            text: "Ra 0.4".to_owned(),
            tx: cx,
            ty: cy,
            lx: cx + 18.0,
            ly: cy + 12.0,
        });
        detail_cfg.features.push(FeatureCallout {
            kind: "chamfer".to_owned(),
            text: "C1.5x45° / DIN 509 E".to_owned(),
            tx: ax + 12.0,
            ty: by,
            lx: ax + 24.0,
            ly: (by - 16.0).max(16.0),
        });

        let detail_sheet = compose_sheet(&parts, &detail_cfg);
        assert!(detail_sheet.qc.warnings.is_empty(), "Detail sheet QC warnings: {:?}", detail_sheet.qc.warnings);
        let detail_svg = export_tcvn_svg(&detail_sheet);
        for (i, _) in detail_svg.match_indices('#') {
            let hex = detail_svg.get(i..i + 7).unwrap_or("");
            assert!(hex == "#000000" || hex == "#ffffff", "Non-TCVN color found: {hex}");
        }
        std::fs::write(out_dir.join("qa_detail_s3_sun_tcvn.svg"), detail_svg.as_bytes()).expect("write detail svg");
    }
}
