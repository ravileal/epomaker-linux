//! Tela e imagem: monitores do sistema e redução de um buffer de pixels ao
//! frame de cor de tela `0x1400`.
//!
//! Os dois métodos daqui são **somente leitura**: `screen.list` lê os
//! conectores DRM de `/sys/class/drm`, e `screen.render` reduz um buffer
//! RGBA/RGB em memória à cor média, ao mosaico 21×6 e ao report de 64/65
//! bytes do vendor. Nenhum byte é enviado a placa: o frame volta em hex e o
//! chamador decide o que fazer com ele.
//!
//! Os limites são explícitos e testados nos extremos (0, 1, máximo e
//! máximo+1): dimensão até 8192 px por eixo e 8.000.000 de pixels por imagem.

use std::path::{Path, PathBuf};

use epomaker_screen::{ChecksumMode, Frame, Rgb, ScreenFrame, TransportKind};
use serde_json::{json, Value};

use crate::rpc::RpcError;

/// Maior lado aceito, em pixels.
pub const MAX_DIMENSION: u32 = 8192;
/// Maior área aceita, em pixels (8192 × 976 ≈ 8 M).
pub const MAX_PIXELS: u64 = 8_000_000;

/// Recorte aplicado antes da redução.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Pedido de `screen.render`, já validado e tipado.
pub struct RenderRequest {
    pub width: u32,
    pub height: u32,
    pub format: &'static str,
    pub pixels: Vec<u8>,
    pub crop: Option<Crop>,
    pub transport: TransportKind,
    pub checksum: ChecksumMode,
}

// =============================================================== monitores

/// `screen.list`: conectores DRM conectados, lidos de `/sys/class/drm`.
///
/// A lista é a do kernel, não a do servidor gráfico: `name` é o conector
/// (`card0-DP-1`, `card0-eDP-1`), `width`/`height` vêm do primeiro modo
/// listado e `primary` fica `null` porque o sysfs não diz qual é o primário —
/// inventar `false` seria mentira, e `None` é a resposta honesta.
pub fn list_monitors() -> Result<Value, RpcError> {
    let root = Path::new("/sys/class/drm");
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(json!({
                "count": 0,
                "screens": [],
                "source": "sysfs:/sys/class/drm",
                "note": "/sys/class/drm não existe neste sistema; nenhum conector DRM",
            }))
        }
        Err(error) => {
            return Err(RpcError::io(format!(
                "não consigo ler /sys/class/drm: {error}"
            )))
        }
    };

    let mut screens = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_connector(&name) {
            continue;
        }
        let base = entry.path();
        let status = read_trimmed(&base.join("status")).unwrap_or_else(|| "unknown".to_string());
        if status != "connected" {
            continue;
        }
        let modes = read_trimmed(&base.join("modes")).unwrap_or_default();
        let (width, height) = modes
            .lines()
            .next()
            .and_then(parse_mode)
            .map(|(w, h)| (json!(w), json!(h)))
            .unwrap_or((Value::Null, Value::Null));
        screens.push(json!({
            "id": name,
            "name": name,
            "width": width,
            "height": height,
            "primary": Value::Null,
            "connected": true,
            "builtin": name.contains("eDP") || name.contains("LVDS") || name.contains("DSI"),
            "status": status,
        }));
    }
    screens.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let count = screens.len();
    Ok(json!({
        "count": count,
        "screens": screens,
        "source": "sysfs:/sys/class/drm",
        "primary_source": "unknown",
    }))
}

fn is_connector(name: &str) -> bool {
    // `card0`, `renderD128` e `version` não são conectores; `card0-DP-1` é.
    name.starts_with("card") && name.contains('-')
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
}

/// `1920x1080` → `(1920, 1080)`.
fn parse_mode(line: &str) -> Option<(u32, u32)> {
    let (width, height) = line.split_once('x')?;
    Some((width.trim().parse().ok()?, height.trim().parse().ok()?))
}

// ================================================================== render

/// `screen.render`: valida o buffer, reduz e monta o frame. Não abre HID.
pub fn render(params: &Value) -> Result<Value, RpcError> {
    let request = parse_render(params)?;
    let image = build_frame(&request)?;
    let average = image.average_color();
    let mosaic = image.mosaic_21x6();
    let report = Frame::build(average, request.transport, request.checksum);
    let cells: Vec<Value> = mosaic
        .cells()
        .iter()
        .map(|column| {
            json!(column
                .iter()
                .map(|cell| json!([cell.r, cell.g, cell.b]))
                .collect::<Vec<_>>())
        })
        .collect();
    let checksum = if request.checksum == ChecksumMode::Bit7 {
        "bit7"
    } else {
        "bit8"
    };
    Ok(json!({
        "width": request.width,
        "height": request.height,
        "format": request.format,
        "bytes_input": request.pixels.len(),
        "pixels_sha256": epomaker_backup::hash::sha256_hex(&request.pixels),
        "crop": request.crop.map(|crop| json!({
            "x": crop.x, "y": crop.y, "width": crop.width, "height": crop.height,
        })),
        "average": {
            "rgb": [average.r, average.g, average.b],
            "hex": average.to_hex(),
        },
        "mosaic": {
            "cols": epomaker_screen::Mosaic::COLS,
            "rows": epomaker_screen::Mosaic::ROWS,
            "used_by_current_frame": epomaker_screen::Mosaic::USED_BY_CURRENT_FRAME,
            "cells": cells,
        },
        "frame": {
            "opcode": format!("{:#06x}", epomaker_screen::frame::CMD_SCREEN_COLOR),
            "wire_word": format!("{:#06x}", report.command_word()),
            "length": report.len(),
            "checksum_index": report.checksum_index(),
            "checksum": format!("{:#04x}", report.checksum()),
            "transport": match request.transport {
                TransportKind::Legacy => "feature",
                TransportKind::Kind2 => "write",
            },
            "report_id": request.transport.report_id(),
            "checksum_mode": checksum,
            "hex": report.to_hex(),
        },
        "limits": { "max_dimension": MAX_DIMENSION, "max_pixels": MAX_PIXELS },
        "written": false,
        "note": "frame montado em memória; nenhum byte foi enviado à placa",
    }))
}

fn parse_render(params: &Value) -> Result<RenderRequest, RpcError> {
    let width = dimension(params, "width")?;
    let height = dimension(params, "height")?;
    let area = u64::from(width) * u64::from(height);
    if area > MAX_PIXELS {
        return Err(RpcError::invalid_params(format!(
            "imagem de {width}x{height} = {area} pixels passa do limite de {MAX_PIXELS}"
        )));
    }
    let format = match params.get("format").and_then(Value::as_str) {
        None => "rgba",
        Some(text) => match text.to_ascii_lowercase().as_str() {
            "rgba" => "rgba",
            "rgb" => "rgb",
            "bgra" => "bgra",
            "bgrx" => "bgrx",
            "rgbx" => "rgbx",
            other => {
                return Err(RpcError::invalid_params(format!(
                    "format `{other}` desconhecido; use rgba, rgb, bgra, bgrx ou rgbx"
                )))
            }
        },
    };
    let bpp = if format == "rgb" { 3 } else { 4 };
    let expected = area as usize * bpp;
    let text = params
        .get("pixels")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("campo `pixels` obrigatório (hex)"))?;
    let pixels = parse_hex(text, "pixels")?;
    if pixels.len() != expected {
        return Err(RpcError::invalid_params(format!(
            "pixels tem {} byte(s); {width}x{height} em {format} pede exatamente {expected}",
            pixels.len()
        )));
    }
    let crop = match params.get("crop") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_crop(value, width, height)?),
    };
    let transport = match params.get("transport").and_then(Value::as_str) {
        None | Some("feature") => TransportKind::Legacy,
        Some("write") => TransportKind::Kind2,
        Some(other) => {
            return Err(RpcError::invalid_params(format!(
                "transport `{other}` desconhecido; use feature ou write"
            )))
        }
    };
    let checksum = match params.get("checksum").and_then(Value::as_str) {
        None | Some("bit7") => ChecksumMode::Bit7,
        Some("bit8") => ChecksumMode::Bit8,
        Some(other) => {
            return Err(RpcError::invalid_params(format!(
                "checksum `{other}` desconhecido; use bit7 ou bit8"
            )))
        }
    };
    let format: &'static str = format;
    Ok(RenderRequest {
        width,
        height,
        format,
        pixels,
        crop,
        transport,
        checksum,
    })
}

fn dimension(params: &Value, name: &str) -> Result<u32, RpcError> {
    let value = params
        .get(name)
        .and_then(Value::as_u64)
        .ok_or_else(|| RpcError::invalid_params(format!("campo `{name}` obrigatório")))?;
    if value == 0 {
        return Err(RpcError::invalid_params(format!("`{name}` tem de ser > 0")));
    }
    if value > u64::from(MAX_DIMENSION) {
        return Err(RpcError::invalid_params(format!(
            "`{name}` = {value} passa do limite de {MAX_DIMENSION} px"
        )));
    }
    Ok(value as u32)
}

fn parse_crop(value: &Value, width: u32, height: u32) -> Result<Crop, RpcError> {
    let crop = Crop {
        x: value
            .get("x")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u64::from(u32::MAX)) as u32,
        y: value
            .get("y")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            .min(u64::from(u32::MAX)) as u32,
        width: value
            .get("width")
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::invalid_params("crop.width obrigatório"))?
            .min(u64::from(u32::MAX)) as u32,
        height: value
            .get("height")
            .and_then(Value::as_u64)
            .ok_or_else(|| RpcError::invalid_params("crop.height obrigatório"))?
            .min(u64::from(u32::MAX)) as u32,
    };
    if crop.width == 0 || crop.height == 0 {
        return Err(RpcError::invalid_params(
            "crop.width e crop.height têm de ser > 0",
        ));
    }
    if crop
        .x
        .checked_add(crop.width)
        .is_none_or(|right| right > width)
        || crop
            .y
            .checked_add(crop.height)
            .is_none_or(|bottom| bottom > height)
    {
        return Err(RpcError::invalid_params(format!(
            "crop {}x{}+{}+{} não cabe na imagem {width}x{height}",
            crop.width, crop.height, crop.x, crop.y
        )));
    }
    Ok(crop)
}

/// Hex com separadores (`20 40 80`, `20,40,80`, `0x20 0x40`) ou contínuo.
fn parse_hex(text: &str, what: &str) -> Result<Vec<u8>, RpcError> {
    let text = text.replace("0x", "").replace("0X", "");
    let mut cleaned = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_ascii_hexdigit() {
            cleaned.push(character);
        } else if matches!(character, ' ' | '\n' | '\r' | '\t' | ',' | ':' | '-') {
            continue;
        } else {
            return Err(RpcError::invalid_params(format!(
                "{what}: caractere inválido `{character}`"
            )));
        }
    }
    if cleaned.len() % 2 != 0 {
        return Err(RpcError::invalid_params(format!(
            "{what}: número ímpar de dígitos hex"
        )));
    }
    (0..cleaned.len() / 2)
        .map(|index| {
            u8::from_str_radix(&cleaned[index * 2..index * 2 + 2], 16)
                .map_err(|_| RpcError::invalid_params(format!("{what}: hex inválido")))
        })
        .collect()
}

fn build_frame(request: &RenderRequest) -> Result<ScreenFrame, RpcError> {
    let data = to_rgba(&request.pixels, request.format);
    let full = ScreenFrame::from_rgba(request.width, request.height, data)
        .map_err(|error| RpcError::invalid_params(format!("frame: {error}")))?;
    match request.crop {
        None => Ok(full),
        Some(crop) => crop_frame(&full, crop),
    }
}

fn to_rgba(bytes: &[u8], format: &str) -> Vec<u8> {
    if format == "rgba" {
        return bytes.to_vec();
    }
    if format == "rgb" {
        let mut out = Vec::with_capacity(bytes.len() / 3 * 4);
        for pixel in bytes.chunks_exact(3) {
            out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 0xFF]);
        }
        return out;
    }
    let mut out = Vec::with_capacity(bytes.len());
    for pixel in bytes.chunks_exact(4) {
        match format {
            "bgra" => out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]),
            "bgrx" => out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 0xFF]),
            // `rgbx` já é RGB com um byte ignorado.
            _ => out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 0xFF]),
        }
    }
    out
}

fn crop_frame(frame: &ScreenFrame, crop: Crop) -> Result<ScreenFrame, RpcError> {
    let row_bytes = crop.width as usize * 4;
    let mut data = Vec::with_capacity(row_bytes * crop.height as usize);
    for y in crop.y..crop.y + crop.height {
        let start = y as usize * frame.stride() + crop.x as usize * 4;
        data.extend_from_slice(&frame.data()[start..start + row_bytes]);
    }
    ScreenFrame::from_rgba(crop.width, crop.height, data)
        .map_err(|error| RpcError::invalid_params(format!("crop: {error}")))
}

/// O frame `0x1400` para uma cor — reexportado para o teste de unidade.
pub fn color_frame(rgb: Rgb) -> Frame {
    Frame::from_color(rgb)
}

/// Caminho de um nó para diagnóstico (usado só em teste).
pub fn drm_root() -> PathBuf {
    PathBuf::from("/sys/class/drm")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, rgb: [u8; 3]) -> String {
        vec![rgb; (width * height) as usize]
            .iter()
            .map(|pixel| format!("{:02x}{:02x}{:02x}ff", pixel[0], pixel[1], pixel[2]))
            .collect()
    }

    #[test]
    fn renders_a_solid_red_two_by_two() {
        let value = render(&json!({
            "width": 2,
            "height": 2,
            "pixels": solid(2, 2, [255, 0, 0]),
        }))
        .expect("render");
        assert_eq!(value["average"]["hex"], json!("#FF0000"));
        assert_eq!(value["frame"]["length"], json!(64));
        assert_eq!(value["frame"]["wire_word"], json!("0x0114"));
        assert!(value["frame"]["hex"].as_str().unwrap().starts_with("14 01 FF 00 00"));
        assert_eq!(value["written"], json!(false));
        assert_eq!(
            value["mosaic"]["cells"].as_array().unwrap().len(),
            epomaker_screen::Mosaic::COLS
        );
    }

    #[test]
    fn checksum_and_transport_change_the_length() {
        let value = render(&json!({
            "width": 1,
            "height": 1,
            "pixels": "00 00 00 ff",
            "transport": "write",
            "checksum": "bit8",
        }))
        .expect("render");
        assert_eq!(value["frame"]["length"], json!(65));
        assert_eq!(value["frame"]["checksum_index"], json!(9));
        assert!(value["frame"]["hex"].as_str().unwrap().starts_with("55 14 01"));
    }

    #[test]
    fn rgb_format_expands_to_rgba() {
        let value = render(&json!({
            "width": 2,
            "height": 1,
            "format": "rgb",
            "pixels": "102030 405060",
        }))
        .expect("render");
        assert_eq!(value["average"]["rgb"], json!([40, 56, 72]));
        assert_eq!(value["bytes_input"], json!(6));
    }

    #[test]
    fn crop_reduces_before_the_average() {
        let value = render(&json!({
            "width": 2,
            "height": 2,
            "pixels": "ff0000ff 00ff00ff 0000ffff ffffffff",
            "crop": { "x": 1, "y": 0, "width": 1, "height": 1 },
        }))
        .expect("render");
        assert_eq!(value["average"]["hex"], json!("#00FF00"));
        assert_eq!(value["width"], json!(2));
    }

    #[test]
    fn zero_one_max_and_max_plus_one() {
        // 1×1 é o menor caso válido.
        assert!(render(&json!({ "width": 1, "height": 1, "pixels": "00000000" })).is_ok());
        // 0 é recusado.
        assert_eq!(
            render(&json!({ "width": 0, "height": 1, "pixels": "" })).unwrap_err().code,
            -32602
        );
        // Máximo de lado é aceito (1 linha de 8192 px = 32 KiB de hex).
        let row = "00".repeat(MAX_DIMENSION as usize * 4);
        assert!(render(&json!({ "width": MAX_DIMENSION, "height": 1, "pixels": row })).is_ok());
        // Máximo + 1 é recusado antes de alocar.
        assert_eq!(
            render(&json!({ "width": MAX_DIMENSION + 1, "height": 1, "pixels": "" }))
                .unwrap_err()
                .code,
            -32602
        );
    }

    #[test]
    fn area_limit_is_enforced() {
        // 8192 × 977 = 8.003.584 > 8.000.000, mas cada lado cabe no teto.
        let error = render(&json!({ "width": 8192, "height": 977, "pixels": "" })).unwrap_err();
        assert_eq!(error.code, -32602);
        assert!(error.message.contains("8000000"), "{}", error.message);
    }

    #[test]
    fn buffer_length_must_match_exactly() {
        for pixels in ["", "00", "000000", "0000000000"] {
            let error = render(&json!({ "width": 2, "height": 2, "pixels": pixels })).unwrap_err();
            assert_eq!(error.code, -32602, "{pixels}");
        }
    }

    #[test]
    fn crop_outside_the_image_is_a_parameter_error() {
        let error = render(&json!({
            "width": 2, "height": 2, "pixels": "00000000".repeat(4),
            "crop": { "x": 1, "y": 1, "width": 2, "height": 1 },
        }))
        .unwrap_err();
        assert_eq!(error.code, -32602);
    }

    #[test]
    fn mode_parser_reads_the_kernel_format() {
        assert_eq!(parse_mode("1920x1080"), Some((1920, 1080)));
        let modes = "2560x1440\n1920x1080";
        assert_eq!(
            modes.lines().next().and_then(parse_mode),
            Some((2560, 1440))
        );
        assert_eq!(parse_mode("modo inválido"), None);
    }

    #[test]
    fn color_frame_helpers_agree_with_the_crate() {
        let frame = color_frame(Rgb::new(1, 2, 3));
        assert_eq!(frame.rgb(), Rgb::new(1, 2, 3));
        assert_eq!(frame.len(), 64);
    }

    #[test]
    fn drm_root_points_at_sysfs() {
        assert_eq!(drm_root(), PathBuf::from("/sys/class/drm"));
    }
}
