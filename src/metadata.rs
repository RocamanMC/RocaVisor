use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

/// Máximo de bytes que se leen para extraer metadatos (suficiente para cabeceras y comentarios
/// sin ralentizar al abrir imágenes gigantes).
const MAX_SCAN_BYTES: u64 = 512 * 1024;
const MAX_ENTRIES: usize = 64;
const MAX_VALUE_LEN: usize = 240;

pub fn extract_metadata(path: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();

    if let Ok(meta) = fs::metadata(path) {
        if let Ok(modified) = meta.modified() {
            if let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) {
                let secs = dur.as_secs();
                out.push(("Modificado (Unix)".to_string(), format!("{secs}")));
            }
        }
    }

    let Ok(file) = File::open(path) else {
        return out;
    };
    let mut data = Vec::new();
    if file.take(MAX_SCAN_BYTES).read_to_end(&mut data).is_err() {
        return out;
    }

    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        extract_png(&data, &mut out);
    } else if data.starts_with(&[0xFF, 0xD8]) {
        extract_jpeg(&data, &mut out);
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        extract_gif(&data, &mut out);
    }

    // Buscar posibles pistas de comentario XMP/XML si hay espacio
    if out.len() < MAX_ENTRIES {
        if let Some(pos) = find_subslice(&data, b"<dc:description") {
            let snippet = &data[pos..(pos + 180).min(data.len())];
            let s = sanitize_text(snippet);
            if !s.is_empty() {
                push_entry(&mut out, "XMP description", s);
            }
        }
    }

    out.truncate(MAX_ENTRIES);
    out
}

fn push_entry(out: &mut Vec<(String, String)>, key: impl Into<String>, val: impl Into<String>) {
    if out.len() >= MAX_ENTRIES {
        return;
    }
    let mut v = val.into().trim().to_string();
    if v.is_empty() {
        return;
    }
    if v.chars().count() > MAX_VALUE_LEN {
        v = v.chars().take(MAX_VALUE_LEN).collect::<String>() + "…";
    }
    out.push((key.into(), v));
}

fn extract_png(data: &[u8], out: &mut Vec<(String, String)>) {
    let mut pos = 8usize;
    while pos + 8 <= data.len() {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];
        pos += 8;
        if pos + len > data.len() {
            break;
        }
        let payload = &data[pos..pos + len];
        pos += len + 4; // + CRC

        match ctype {
            b"tEXt" => {
                if let Some(nul) = payload.iter().position(|&b| b == 0) {
                    let key = sanitize_text(&payload[..nul]);
                    let val = sanitize_text(&payload[nul + 1..]);
                    push_entry(out, format!("PNG tEXt: {key}"), val);
                }
            }
            b"iTXt" => {
                if let Some(nul1) = payload.iter().position(|&b| b == 0) {
                    let key = sanitize_text(&payload[..nul1]);
                    let rest = &payload[nul1 + 1..];
                    if rest.len() >= 2 {
                        let comp_flag = rest[0];
                        let after_flags = &rest[2..];
                        if let Some(nul2) = after_flags.iter().position(|&b| b == 0) {
                            let after_lang = &after_flags[nul2 + 1..];
                            if let Some(nul3) = after_lang.iter().position(|&b| b == 0) {
                                let text_bytes = &after_lang[nul3 + 1..];
                                if comp_flag == 0 {
                                    push_entry(out, format!("PNG iTXt: {key}"), sanitize_text(text_bytes));
                                } else {
                                    push_entry(
                                        out,
                                        format!("PNG iTXt (comprimido): {key}"),
                                        format!("{} bytes", text_bytes.len()),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            b"zTXt" => {
                if let Some(nul) = payload.iter().position(|&b| b == 0) {
                    let key = sanitize_text(&payload[..nul]);
                    push_entry(
                        out,
                        format!("PNG zTXt (comprimido): {key}"),
                        format!("{} bytes", payload.len().saturating_sub(nul + 2)),
                    );
                }
            }
            b"tIME" if payload.len() == 7 => {
                let year = u16::from_be_bytes([payload[0], payload[1]]);
                let val = format!(
                    "{year:04}-{:02}-{:02} {:02}:{:02}:{:02}",
                    payload[2], payload[3], payload[4], payload[5], payload[6]
                );
                push_entry(out, "PNG Fecha (tIME)", val);
            }
            b"eXIf" => {
                parse_tiff_exif(payload, out);
            }
            b"IEND" => break,
            _ => {}
        }
    }
}

fn extract_jpeg(data: &[u8], out: &mut Vec<(String, String)>) {
    let mut pos = 2usize;
    while pos + 4 <= data.len() {
        if data[pos] != 0xFF {
            pos += 1;
            continue;
        }
        let marker = data[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            break; // Start of Scan / End of Image
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            pos += 2;
            continue;
        }
        if pos + 4 > data.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([data[pos + 2], data[pos + 3]]) as usize;
        if seg_len < 2 || pos + 2 + seg_len > data.len() {
            break;
        }
        let payload = &data[pos + 4..pos + 2 + seg_len];
        pos += 2 + seg_len;

        match marker {
            0xFE => {
                // Comentario JPEG (clásico en concursos/CTFs)
                push_entry(out, "JPEG Comentario (COM)", sanitize_text(payload));
            }
            0xE1 => {
                if let Some(exif) = payload.strip_prefix(b"Exif\0\0") {
                    parse_tiff_exif(exif, out);
                } else if payload.starts_with(b"http://ns.adobe.com/xap/1.0/\0") {
                    push_entry(out, "JPEG XMP", format!("{} bytes presentes", payload.len()));
                }
            }
            _ => {}
        }
    }
}

fn extract_gif(data: &[u8], out: &mut Vec<(String, String)>) {
    // Escaneo simple de bloques de comentario GIF (0x21 0xFE)
    let mut pos = 0usize;
    while pos + 3 < data.len() {
        if data[pos] == 0x21 && data[pos + 1] == 0xFE {
            pos += 2;
            let mut comment = Vec::new();
            while pos < data.len() {
                let sz = data[pos] as usize;
                pos += 1;
                if sz == 0 || pos + sz > data.len() {
                    break;
                }
                comment.extend_from_slice(&data[pos..pos + sz]);
                pos += sz;
            }
            push_entry(out, "GIF Comentario", sanitize_text(&comment));
        } else {
            pos += 1;
        }
    }
}

fn parse_tiff_exif(tiff: &[u8], out: &mut Vec<(String, String)>) {
    if tiff.len() < 8 {
        return;
    }
    let little = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return,
    };
    let read_u16 = |off: usize| -> Option<u16> {
        let s = tiff.get(off..off + 2)?;
        Some(if little {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    };
    let read_u32 = |off: usize| -> Option<u32> {
        let s = tiff.get(off..off + 4)?;
        Some(if little {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    };

    if read_u16(2) != Some(42) {
        return;
    }
    let Some(ifd0_off) = read_u32(4).map(|v| v as usize) else {
        return;
    };
    parse_ifd(tiff, ifd0_off, little, out, 0);
}

fn parse_ifd(
    tiff: &[u8],
    ifd_off: usize,
    little: bool,
    out: &mut Vec<(String, String)>,
    depth: u8,
) {
    if depth > 2 || ifd_off + 2 > tiff.len() {
        return;
    }
    let read_u16 = |off: usize| -> Option<u16> {
        let s = tiff.get(off..off + 2)?;
        Some(if little {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    };
    let read_u32 = |off: usize| -> Option<u32> {
        let s = tiff.get(off..off + 4)?;
        Some(if little {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    };

    let Some(count) = read_u16(ifd_off).map(|v| v as usize) else {
        return;
    };
    let count = count.min(128);

    for i in 0..count {
        let entry = ifd_off + 2 + i * 12;
        let (Some(tag), Some(field_type), Some(val_count), Some(val_off_raw)) = (
            read_u16(entry),
            read_u16(entry + 2),
            read_u32(entry + 4),
            read_u32(entry + 8),
        ) else {
            break;
        };

        // Sub-IFD EXIF / GPS
        if tag == 0x8769 {
            parse_ifd(tiff, val_off_raw as usize, little, out, depth + 1);
            continue;
        }
        if tag == 0x8825 {
            push_entry(out, "EXIF GPS", "Contiene datos de ubicación GPS");
            continue;
        }

        let name = match tag {
            0x010E => "Descripción",
            0x010F => "Fabricante cámara",
            0x0110 => "Modelo cámara",
            0x0112 => "Orientación",
            0x0131 => "Software",
            0x0132 => "Fecha",
            0x013B => "Autor",
            0x8298 => "Copyright",
            0x9003 => "Fecha captura",
            0x9286 => "Comentario EXIF",
            0x8827 => "ISO",
            0xA434 => "Objetivo",
            _ => continue,
        };

        // ASCII (tipo 2)
        if field_type == 2 {
            let n = val_count as usize;
            let bytes = if n <= 4 {
                &tiff[entry + 8..entry + 8 + n.min(4)]
            } else {
                let start = val_off_raw as usize;
                if start + n <= tiff.len() {
                    &tiff[start..start + n]
                } else {
                    continue;
                }
            };
            push_entry(out, name, sanitize_text(bytes));
        } else if field_type == 3 && val_count == 1 {
            // SHORT (ej. ISO / Orientación)
            if let Some(v) = read_u16(entry + 8) {
                push_entry(out, name, format!("{v}"));
            }
        } else if field_type == 7 && tag == 0x9286 {
            // UNDEFINED UserComment (otro clásico de CTFs)
            let n = val_count as usize;
            let start = val_off_raw as usize;
            if n > 8 && start + n <= tiff.len() {
                let body = &tiff[start + 8..start + n];
                push_entry(out, name, sanitize_text(body));
            }
        }
    }
}

fn sanitize_text(bytes: &[u8]) -> String {
    let trimmed = bytes
        .iter()
        .copied()
        .take_while(|&b| b != 0)
        .filter(|&b| b == b'\n' || b == b'\r' || b == b'\t' || (0x20..0x7F).contains(&b) || b >= 0xC0)
        .collect::<Vec<u8>>();
    String::from_utf8_lossy(&trimmed)
        .replace(['\r', '\n'], " ")
        .trim()
        .to_string()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}
