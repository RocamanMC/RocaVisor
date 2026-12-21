fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/rocavisor.ico");
        res.set("ProductName", "RocaVisor");
        res.set("FileDescription", "Visor de imágenes ultrarrápido y ligero para Windows");
        let _ = res.compile();
    }
}
