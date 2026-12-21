fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/rocavisor.ico");
        res.set("ProductName", "RocaVisor");
        res.set("FileDescription", "Visor de imágenes ultrarrápido para Windows");
        let _ = res.compile();
    }
}
