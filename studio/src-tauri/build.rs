fn main() {
    let profile = std::env::var("PROFILE").unwrap_or_default();
    if profile == "release" {
        let has_custom_protocol = std::env::var_os("CARGO_FEATURE_CUSTOM_PROTOCOL").is_some();
        assert!(
            has_custom_protocol,
            "Release build of forma-studio MUST enable `custom-protocol` (otherwise the .exe tries to connect to localhost:1420!)."
        );
        let dist_index = std::path::Path::new("../dist/index.html");
        assert!(
            dist_index.is_file(),
            "Missing ../dist/index.html for release build! Run `npm run build` in C:\\FormaStudio\\studio first."
        );
    }
    tauri_build::build()
}
