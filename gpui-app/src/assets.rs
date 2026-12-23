use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct EmbeddedAssets;

impl AssetSource for EmbeddedAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "icons/image.svg" => Some(include_bytes!("../assets/icons/image.svg")),
            "icons/folder.svg" => Some(include_bytes!("../assets/icons/folder.svg")),
            "icons/grid.svg" => Some(include_bytes!("../assets/icons/grid.svg")),
            "icons/strip.svg" => Some(include_bytes!("../assets/icons/strip.svg")),
            "icons/zoom-in.svg" => Some(include_bytes!("../assets/icons/zoom-in.svg")),
            "icons/zoom-out.svg" => Some(include_bytes!("../assets/icons/zoom-out.svg")),
            "icons/fit.svg" => Some(include_bytes!("../assets/icons/fit.svg")),
            "icons/info.svg" => Some(include_bytes!("../assets/icons/info.svg")),
            "icons/settings.svg" => Some(include_bytes!("../assets/icons/settings.svg")),
            "icons/chevron-left.svg" => Some(include_bytes!("../assets/icons/chevron-left.svg")),
            "icons/chevron-right.svg" => Some(include_bytes!("../assets/icons/chevron-right.svg")),
            "icons/win-min.svg" => Some(include_bytes!("../assets/icons/win-min.svg")),
            "icons/win-max.svg" => Some(include_bytes!("../assets/icons/win-max.svg")),
            "icons/win-restore.svg" => Some(include_bytes!("../assets/icons/win-restore.svg")),
            "icons/win-close.svg" => Some(include_bytes!("../assets/icons/win-close.svg")),
            "icons/x.svg" => Some(include_bytes!("../assets/icons/x.svg")),
            "icons/rotate.svg" => Some(include_bytes!("../assets/icons/rotate.svg")),
            "icons/flip-h.svg" => Some(include_bytes!("../assets/icons/flip-h.svg")),
            "icons/play.svg" => Some(include_bytes!("../assets/icons/play.svg")),
            "icons/pause.svg" => Some(include_bytes!("../assets/icons/pause.svg")),
            "icons/fullscreen.svg" => Some(include_bytes!("../assets/icons/fullscreen.svg")),
            "icons/minimize.svg" => Some(include_bytes!("../assets/icons/minimize.svg")),
            "icons/crop.svg" => Some(include_bytes!("../assets/icons/crop.svg")),
            "icons/pencil.svg" => Some(include_bytes!("../assets/icons/pencil.svg")),
            "icons/eyedropper.svg" => Some(include_bytes!("../assets/icons/eyedropper.svg")),
            "icons/copy.svg" => Some(include_bytes!("../assets/icons/copy.svg")),
            "icons/trash.svg" => Some(include_bytes!("../assets/icons/trash.svg")),
            "icons/undo.svg" => Some(include_bytes!("../assets/icons/undo.svg")),
            "icons/redo.svg" => Some(include_bytes!("../assets/icons/redo.svg")),
            "icons/save.svg" => Some(include_bytes!("../assets/icons/save.svg")),
            "icons/search.svg" => Some(include_bytes!("../assets/icons/search.svg")),
            "icons/compare.svg" => Some(include_bytes!("../assets/icons/compare.svg")),
            "icons/sliders.svg" => Some(include_bytes!("../assets/icons/sliders.svg")),
            "icons/line.svg" => Some(include_bytes!("../assets/icons/line.svg")),
            "icons/arrow.svg" => Some(include_bytes!("../assets/icons/arrow.svg")),
            "icons/square.svg" => Some(include_bytes!("../assets/icons/square.svg")),
            "icons/eraser.svg" => Some(include_bytes!("../assets/icons/eraser.svg")),
            "app-icon.png" => Some(include_bytes!("../../assets/rocavisor.png")),
            "app-icon-warm.png" => Some(include_bytes!("../../assets/rocavisor-warm.png")),
            "app-icon-neon.png" => Some(include_bytes!("../../assets/rocavisor-neon.png")),
            "app-icon-crimson.png" => Some(include_bytes!("../../assets/rocavisor-crimson.png")),
            "app-icon-amethyst.png" => Some(include_bytes!("../../assets/rocavisor-amethyst.png")),
            "app-icon-gold.png" => Some(include_bytes!("../../assets/rocavisor-gold.png")),
            _ => None,
        };
        Ok(bytes.map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}
