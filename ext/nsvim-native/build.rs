fn main() {
    // Embed the Panda Note Windows icon into nsvim.exe / nsvim-tui.exe (Explorer, taskbar, Alt+Tab).
    #[cfg(target_os = "windows")]
    {
        let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/app-icon.ico");
        let icon = icon.canonicalize().unwrap_or(icon);
        println!("cargo:rerun-if-changed={}", icon.display());
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon.to_str().expect("icon path is UTF-8"));
        if let Err(error) = res.compile() {
            println!("cargo:warning=could not embed app-icon.ico: {error}");
        }
    }
}
