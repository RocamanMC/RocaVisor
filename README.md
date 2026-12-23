<div align="center">
  <img src="assets/rocavisor.png" alt="RocaView Icon" width="92" />
  <h1>RocaView</h1>
  <p><strong>Visor de imágenes ultrarrápido y ligero para Windows</strong><br/>Diseñado en Rust para abrir carpetas con miles de fotos al instante, sin bloqueos ni consumo excesivo.</p>

  <p>
    <img src="https://img.shields.io/badge/Windows-10%20%2F%2011-0078D4?style=flat-square&logo=windows" alt="Windows 10/11" />
    <img src="https://img.shields.io/badge/Rust-Native-dea584?style=flat-square&logo=rust" alt="Rust" />
    <img src="https://img.shields.io/badge/Ediciones-Principal%20(GPUI)%20%2B%20Lite%20(egui)-1ef09a?style=flat-square" alt="Ediciones" />
  </p>
</div>

---

## Descarga (elige tu edición)

Ambas ediciones pertenecen a **RocaView** y comparten casi todas las funciones. Elige la que mejor encaje contigo en la sección de **[Releases](https://github.com/RocamanMC/RocaVisor/releases/latest)**:

| Edición | Archivo | Tamaño | Motor UI | Recomendada para |
| :--- | :--- | :---: | :--- | :--- |
| **Principal (Recomendada)** | [**`RocaView.exe`**](https://github.com/RocamanMC/RocaVisor/releases/latest/download/RocaView.exe) | ~18 MB | **GPUI** (Direct3D 11) | Mejor estética nativa, barra unificada, 33 iconos SVG nítidos y menor RAM activa |
| **Ligera (Lite)** | [**`RocaView-Lite.exe`**](https://github.com/RocamanMC/RocaVisor/releases/latest/download/RocaView-Lite.exe) | ~10,3 MB | **egui** (OpenGL) | Ocupar lo mínimo en disco y usar botones laterales del ratón o doble clic para pantalla completa |

---

## Capturas

<p align="center">
  <img src="docs/screenshots/rocaview-viewer.png" alt="RocaView - Vista de visor con tira de miniaturas" width="92%" />
</p>
<p align="center">
  <img src="docs/screenshots/rocaview-home.png" alt="RocaView - Pantalla inicial" width="92%" />
</p>

---

## Qué incluye

- **Navegación sin bloqueos**: escaneo asíncrono de carpetas, orden natural estilo Windows (`img2` < `img10`), precarga inteligente en RAM de fotos adyacentes y tira de miniaturas (`T`).
- **Formatos soportados**: `PNG`, `JPG/JPEG`, `WEBP`, `GIF` (incluyendo animación), `BMP`, `ICO`, `TIFF`, `TGA`, `QOI`, **`SVG`**, y **`HEIC / HEIF / AVIF`** (vía Windows WIC), respetando orientación EXIF.
- **Zoom y navegación**: zoom centrado en el cursor, paneo arrastrando, minimapa al hacer zoom, rotación (`R`/`L`), flechas laterales discretas, Drag & Drop y pantalla completa (`F11` / ocultar barras con `H`).
- **Herramientas rápidas integradas**:
  - **Recorte interactivo (`K`)**: 8 tiradores, proporciones (`Libre`, `1:1`, `16:9`, `4:3`, `9:16`), deshacer (`Ctrl+Z`), copiar al portapapeles o guardar.
  - **Pincel y formas (`M`)**: lápiz, línea, flecha, rectángulo, goma, paleta de color, grosor con vista previa y trazos guardados por foto.
  - **Cuentagotas en vivo (`Q`)**: lectura instantánea `#HEX` / `rgb(...)` al pasar el cursor.
  - **Editor rápido (`E`)**: brillo, contraste, saturación y espejo H/V en tiempo real en memoria.
  - **Comparador lado a lado (`V`)**: compara dos fotos con zoom y paneo sincronizados opcionales.
- **Galería (`G`)**: cuadrícula de miniaturas con buscador por nombre y ordenación por nombre, fecha o tamaño.
- **Metadatos ocultos (`I`)**: inspector de tags **EXIF**, comentarios **JPEG/GIF** y bloques **PNG** (`tEXt`, `iTXt`, `zTXt`, `tIME`) con copia rápida.
- **Gestión directa de archivos**: copiar/pegar imagen (`Ctrl+Shift+C` / `Ctrl+V`), copiar ruta/nombre, renombrar (`F2`), mover/copiar a carpeta, mostrar en Explorador y enviar a la papelera (`Supr`).
- **6 Temas con icono dinámico**: **Esmeralda** (por defecto), **Ámbar**, **Neón**, **Carmesí**, **Amatista** y **Oro** intercambiables en vivo desde **Ajustes (`S`)**, adaptando también el icono de la ventana y barra de tareas.

---

## Atajos principales

| Atajo | Acción | Atajo | Acción |
| :--- | :--- | :--- | :--- |
| `←` / `→` / `A` / `D` / `Espacio` | Foto anterior / siguiente | `K` | Recortar imagen |
| `Rueda` | Zoom al cursor (o cambiar foto en miniaturas) | `M` | Pincel / formas / goma |
| `F` / `0` / `1` | Ajustar a ventana / Tamaño real `1:1` | `Q` | Cuentagotas (`#HEX`) |
| `R` / `L` | Rotar 90° derecha / izquierda | `E` | Editor rápido |
| `G` / `T` | Galería / Tira de miniaturas | `V` | Comparador lado a lado |
| `I` / `S` | Información y metadatos / Ajustes | `F2` / `Supr` | Renombrar / Papelera |
| `P` / `F5` | Presentación automática | `F11` / `H` | Pantalla completa / Ocultar barras |

---

## Integración en Windows ("Abrir con...")

Puedes añadir RocaView al menú contextual **"Abrir con..."** del Explorador sin permisos de administrador ejecutando:

```powershell
.\scripts\register_windows.ps1 -ExePath .\gpui-app\target\release\RocaView.exe
```

---

## Compilar desde el código

Requiere **Rust** (`stable-x86_64-pc-windows-msvc`):

```powershell
# Edición Principal (GPUI -> gpui-app\target\release\RocaView.exe)
cargo build --manifest-path gpui-app\Cargo.toml --release

# Edición Ligera (egui -> target\release\RocaView-Lite.exe)
cargo build --release
```
