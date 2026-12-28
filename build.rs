fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("Failed to compile Slint UI");

    #[cfg(windows)]
    {
        if std::path::Path::new("assets/vigia.ico").exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/vigia.ico");
            res.set_manifest_file("assets/vigia.manifest");
            res.set("ProductName", "Vigía");
            res.set("FileDescription", "Vigía — Administrador de tareas y optimizador");
            let _ = res.compile();
        }
    }
}
