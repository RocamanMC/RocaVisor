#[cfg(windows)]
pub fn decode_with_wic(path: &std::path::Path) -> Result<(usize, usize, Vec<u8>), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnLoad,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };

    const GENERIC_READ_ACCESS: u32 = 0x8000_0000;

    unsafe {
        let init_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let need_uninit = init_hr.is_ok();

        let result = (|| -> Result<(usize, usize, Vec<u8>), String> {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("No se pudo inicializar WIC: {e}"))?;

            let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
            wide.push(0);

            let decoder = factory
                .CreateDecoderFromFilename(
                    PCWSTR(wide.as_ptr()),
                    None,
                    GENERIC_ACCESS_RIGHTS(GENERIC_READ_ACCESS),
                    WICDecodeMetadataCacheOnLoad,
                )
                .map_err(|e| {
                    format!(
                        "Windows WIC no pudo abrir el archivo (si es HEIC/AVIF, instala la extensión correspondiente en Microsoft Store): {e}"
                    )
                })?;

            let frame = decoder
                .GetFrame(0)
                .map_err(|e| format!("Error al leer el fotograma WIC: {e}"))?;

            let converter = factory
                .CreateFormatConverter()
                .map_err(|e| format!("Error al crear conversor WIC: {e}"))?;

            let src: IWICBitmapSource = frame.into();
            converter
                .Initialize(
                    &src,
                    &GUID_WICPixelFormat32bppRGBA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .map_err(|e| format!("Error al convertir formato a RGBA: {e}"))?;

            let mut w = 0u32;
            let mut h = 0u32;
            converter
                .GetSize(&mut w, &mut h)
                .map_err(|e| format!("Error al obtener dimensiones: {e}"))?;

            let stride = w.checked_mul(4).ok_or("Dimensiones inválidas")?;
            let total = stride.checked_mul(h).ok_or("Imagen demasiado grande")?;
            let mut buf = vec![0u8; total as usize];

            converter
                .CopyPixels(std::ptr::null(), stride, &mut buf)
                .map_err(|e| format!("Error al copiar píxeles: {e}"))?;

            Ok((w as usize, h as usize, buf))
        })();

        if need_uninit {
            CoUninitialize();
        }
        result
    }
}

#[cfg(not(windows))]
pub fn decode_with_wic(_path: &std::path::Path) -> Result<(usize, usize, Vec<u8>), String> {
    Err("Decodificador WIC solo disponible en Windows".to_string())
}
