/// 100% własny silnik parsowania i renderowania HTML w Ruście (zero Chrome, zero WebKit).
use crate::grst_gfx::{Canvas, Rect};
use crate::grst_http::{proxy_get, url_decode, url_encode};
use crate::grst_media::generate_n9000_status_bmp;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;

#[derive(Clone, Debug)]
pub struct RenderedLinkZone {
    pub rect: Rect,
    pub href: String,
}

#[derive(Clone, Debug)]
pub struct RenderedImageZone {
    pub rect: Rect,
    pub src: String,
}

#[derive(Clone, Debug)]
pub struct RenderedTextZone {
    pub rect: Rect,
    pub start: usize,
    pub end: usize,
}

pub struct HtmlRenderResult {
    pub links: Vec<RenderedLinkZone>,
    pub images: Vec<RenderedImageZone>,
    pub text_zones: Vec<RenderedTextZone>,
    pub plain_text: String,
    pub total_height: i32,
}

#[derive(Clone, Debug)]
enum HtmlBlock {
    Line {
        spans: Vec<TextSpan>,
        boxed: bool,
        inverted: bool,
        img_src: Option<String>,
        img_alt: Option<String>,
    },
}

#[derive(Clone, Debug)]
struct TextSpan {
    text: String,
    bold: bool,
    href: Option<String>,
}

enum ImageCacheEntry {
    Loading,
    Ready(Option<Vec<u8>>),
}

static IMAGE_CACHE: OnceLock<Mutex<HashMap<String, ImageCacheEntry>>> = OnceLock::new();
static IMAGE_FETCHES_IN_PROGRESS: AtomicUsize = AtomicUsize::new(0);
const MAX_IMAGE_FETCHES_IN_PROGRESS: usize = 4;

fn get_cached_bmp_for_src(src: &str) -> Option<Vec<u8>> {
    if let Some(b64) = src.strip_prefix("data:image/bmp;base64,") {
        return decode_base64(b64);
    }
    if let Some(path) = src.strip_prefix("file://") {
        let decoded_path = url_decode(path);
        let path = Path::new(&decoded_path);
        if let Ok(bytes) = fs::read(path) {
            if is_24_bit_bmp(&bytes) {
                return Some(bytes);
            }
        }
        for program in ["magick", "convert"] {
            let result = Command::new(program)
                .arg(path)
                .args(["-alpha", "remove", "-type", "TrueColor", "bmp3:-"])
                .output();
            if let Ok(result) = result {
                if result.status.success() && is_24_bit_bmp(&result.stdout) {
                    return Some(result.stdout);
                }
            }
        }
        return None;
    }
    let lower = src.to_ascii_lowercase();
    let is_data_svg =
        lower.starts_with("data:image/svg+xml,") || lower.starts_with("data:image/svg+xml;");
    if !(src.starts_with("http://") || src.starts_with("https://") || is_data_svg) {
        return None;
    }

    let cache = IMAGE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    {
        let mut guard = cache.lock().ok()?;
        if let Some(found) = guard.get(src) {
            return match found {
                ImageCacheEntry::Loading => None,
                ImageCacheEntry::Ready(result) => result.clone(),
            };
        }
        if IMAGE_FETCHES_IN_PROGRESS.load(Ordering::Relaxed) >= MAX_IMAGE_FETCHES_IN_PROGRESS {
            return None;
        }
        IMAGE_FETCHES_IN_PROGRESS.fetch_add(1, Ordering::Relaxed);
        guard.insert(src.to_string(), ImageCacheEntry::Loading);
    }

    let cache_key = src.to_string();
    let worker_cache_key = cache_key.clone();
    let worker_cache = cache;
    let spawned = thread::Builder::new()
        .name("grst-image-fetch".to_string())
        .spawn(move || {
            let query = format!("/fetch?url={}&bmp=1", url_encode(&worker_cache_key));
            let fetched = match proxy_get("127.0.0.1:8080", &query) {
                Ok((200, _, body)) if body.len() >= 54 && &body[0..2] == b"BM" => Some(body),
                _ => None,
            };

            if let Ok(mut guard) = worker_cache.lock() {
                guard.insert(worker_cache_key, ImageCacheEntry::Ready(fetched));
            }
            IMAGE_FETCHES_IN_PROGRESS.fetch_sub(1, Ordering::Relaxed);
        });
    if spawned.is_err() {
        if let Ok(mut guard) = cache.lock() {
            guard.insert(cache_key, ImageCacheEntry::Ready(None));
        }
        IMAGE_FETCHES_IN_PROGRESS.fetch_sub(1, Ordering::Relaxed);
    }
    None
}

fn image_fetch_is_loading(src: &str) -> bool {
    IMAGE_CACHE
        .get()
        .and_then(|cache| cache.lock().ok())
        .and_then(|guard| {
            guard
                .get(src)
                .map(|entry| matches!(entry, ImageCacheEntry::Loading))
        })
        .unwrap_or(false)
}

fn is_24_bit_bmp(bytes: &[u8]) -> bool {
    bytes.len() >= 54 && &bytes[0..2] == b"BM" && u16::from_le_bytes([bytes[28], bytes[29]]) == 24
}

fn local_file_uri(path: &Path) -> String {
    let encoded_path = path
        .to_string_lossy()
        .split('/')
        .map(url_encode)
        .collect::<Vec<_>>()
        .join("/");
    format!("file://{encoded_path}")
}

pub fn decode_html_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';') {
            let entity = &after[..semi];
            let replaced = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with('#') => {
                    let num_str = &entity[1..];
                    let code = if let Some(hex) = num_str
                        .strip_prefix('x')
                        .or_else(|| num_str.strip_prefix('X'))
                    {
                        u32::from_str_radix(hex, 16).ok()
                    } else {
                        num_str.parse::<u32>().ok()
                    };
                    code.and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = replaced {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

fn extract_attr(tag_inside: &str, attr_name: &str) -> Option<String> {
    let low = tag_inside.to_ascii_lowercase();
    let needle = format!("{attr_name}=");
    let pos = low.find(&needle)?;
    let val_part = tag_inside[pos + needle.len()..].trim_start();
    if let Some(stripped) = val_part.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(decode_html_entities(&stripped[..end]))
    } else if let Some(stripped) = val_part.strip_prefix('\'') {
        let end = stripped.find('\'')?;
        Some(decode_html_entities(&stripped[..end]))
    } else {
        let end = val_part.find(char::is_whitespace).unwrap_or(val_part.len());
        Some(decode_html_entities(&val_part[..end]))
    }
}

fn parse_html_blocks(html: &str) -> Vec<HtmlBlock> {
    let body_slice = if let Some(b_start) = html.to_ascii_lowercase().find("<body") {
        let after_tag = &html[b_start..];
        if let Some(gt) = after_tag.find('>') {
            let content_start = &after_tag[gt + 1..];
            if let Some(b_end) = content_start.to_ascii_lowercase().find("</body>") {
                &content_start[..b_end]
            } else {
                content_start
            }
        } else {
            html
        }
    } else {
        html
    };

    let mut blocks: Vec<HtmlBlock> = Vec::new();
    let mut cur_spans: Vec<TextSpan> = Vec::new();
    let mut cur_boxed = false;
    let mut cur_inverted = false;
    let mut cur_img_src: Option<String> = None;
    let mut cur_img_alt: Option<String> = None;

    let mut in_head_or_style = false;
    let mut bold = false;
    let mut active_href: Option<String> = None;

    let mut rest = body_slice;
    while !rest.is_empty() {
        if let Some(lt) = rest.find('<') {
            let text_chunk = &rest[..lt];
            if !in_head_or_style && !text_chunk.is_empty() {
                let decoded = decode_html_entities(text_chunk);
                let normalized: String = decoded
                    .chars()
                    .map(|c| {
                        if c == '\n' || c == '\r' || c == '\t' {
                            ' '
                        } else {
                            c
                        }
                    })
                    .collect();
                if !normalized.trim().is_empty() || !cur_spans.is_empty() {
                    cur_spans.push(TextSpan {
                        text: normalized,
                        bold,
                        href: active_href.clone(),
                    });
                }
            }

            let after_lt = &rest[lt + 1..];
            let Some(gt) = after_lt.find('>') else {
                break;
            };
            let tag_raw = after_lt[..gt].trim();
            rest = &after_lt[gt + 1..];

            let is_closing = tag_raw.starts_with('/');
            let tag_clean = tag_raw.trim_start_matches('/').trim_end_matches('/').trim();
            let tag_name = tag_clean
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();

            match tag_name.as_str() {
                "style" | "script" | "head" => {
                    in_head_or_style = !is_closing;
                }
                "b" | "strong" => {
                    bold = !is_closing;
                }
                "a" => {
                    if is_closing {
                        active_href = None;
                    } else {
                        active_href = extract_attr(tag_clean, "href");
                    }
                }
                "img" if !is_closing => {
                    if let Some(src) = extract_attr(tag_clean, "src") {
                        blocks.push(HtmlBlock::Line {
                            spans: std::mem::take(&mut cur_spans),
                            boxed: false,
                            inverted: false,
                            img_src: Some(src),
                            img_alt: extract_attr(tag_clean, "alt"),
                        });
                    }
                }
                "br" => {
                    blocks.push(HtmlBlock::Line {
                        spans: std::mem::take(&mut cur_spans),
                        boxed: cur_boxed,
                        inverted: cur_inverted,
                        img_src: cur_img_src.take(),
                        img_alt: cur_img_alt.take(),
                    });
                }
                "div" | "p" | "h1" | "h2" | "h3" | "li" => {
                    if !cur_spans.is_empty() || cur_img_src.is_some() {
                        blocks.push(HtmlBlock::Line {
                            spans: std::mem::take(&mut cur_spans),
                            boxed: cur_boxed,
                            inverted: cur_inverted,
                            img_src: cur_img_src.take(),
                            img_alt: cur_img_alt.take(),
                        });
                    }
                    if is_closing {
                        cur_boxed = false;
                        cur_inverted = false;
                        cur_img_src = None;
                        cur_img_alt = None;
                    } else {
                        if let Some(cls) = extract_attr(tag_clean, "class") {
                            if cls.contains("n9k-dialog-title") {
                                cur_inverted = true;
                                cur_boxed = false;
                            } else if cls.contains("media-box") || cls.contains("stat-card") {
                                cur_boxed = true;
                                cur_inverted = false;
                            }
                        }
                        cur_img_src = extract_attr(tag_clean, "data-img");
                        cur_img_alt = extract_attr(tag_clean, "data-alt");
                    }
                }
                _ => {}
            }
        } else {
            if !in_head_or_style {
                let decoded = decode_html_entities(rest);
                if !decoded.trim().is_empty() {
                    cur_spans.push(TextSpan {
                        text: decoded,
                        bold,
                        href: active_href.clone(),
                    });
                }
            }
            break;
        }
    }

    if !cur_spans.is_empty() || cur_img_src.is_some() {
        blocks.push(HtmlBlock::Line {
            spans: cur_spans,
            boxed: cur_boxed,
            inverted: cur_inverted,
            img_src: cur_img_src,
            img_alt: cur_img_alt,
        });
    }

    blocks
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }

    let clean: Vec<u8> = input
        .bytes()
        .filter(|&b| !b.is_ascii_whitespace() && b != b'=')
        .collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    let mut i = 0;
    while i + 1 < clean.len() {
        let a = val(clean[i])?;
        let b = val(clean[i + 1])?;
        out.push((a << 2) | (b >> 4));
        if i + 2 < clean.len() {
            let c = val(clean[i + 2])?;
            out.push(((b & 0x0F) << 4) | (c >> 2));
            if i + 3 < clean.len() {
                let d = val(clean[i + 3])?;
                out.push(((c & 0x03) << 6) | d);
            }
        }
        i += 4;
    }
    Some(out)
}

fn blit_24bit_bmp(
    c: &mut Canvas,
    clip: Option<Rect>,
    x: i32,
    y: i32,
    max_w: i32,
    max_h: i32,
    bmp_bytes: &[u8],
    c_light: u32,
    c_mid: u32,
    c_dark: u32,
) -> Option<(i32, i32)> {
    blit_24bit_bmp_with_mode(
        c, clip, x, y, max_w, max_h, bmp_bytes, c_light, c_mid, c_dark, false, false,
    )
}

fn blit_24bit_bmp_grayscale(
    c: &mut Canvas,
    clip: Option<Rect>,
    x: i32,
    y: i32,
    max_w: i32,
    max_h: i32,
    bmp_bytes: &[u8],
    allow_upscaling: bool,
) -> Option<(i32, i32)> {
    blit_24bit_bmp_with_mode(
        c,
        clip,
        x,
        y,
        max_w,
        max_h,
        bmp_bytes,
        0,
        0,
        0,
        allow_upscaling,
        true,
    )
}

fn blit_24bit_bmp_with_mode(
    c: &mut Canvas,
    clip: Option<Rect>,
    x: i32,
    y: i32,
    max_w: i32,
    max_h: i32,
    bmp_bytes: &[u8],
    c_light: u32,
    c_mid: u32,
    c_dark: u32,
    allow_upscaling: bool,
    grayscale: bool,
) -> Option<(i32, i32)> {
    if bmp_bytes.len() < 54 || &bmp_bytes[0..2] != b"BM" {
        return None;
    }
    let data_offset =
        u32::from_le_bytes([bmp_bytes[10], bmp_bytes[11], bmp_bytes[12], bmp_bytes[13]]) as usize;
    let w = i32::from_le_bytes([bmp_bytes[18], bmp_bytes[19], bmp_bytes[20], bmp_bytes[21]]);
    let h = i32::from_le_bytes([bmp_bytes[22], bmp_bytes[23], bmp_bytes[24], bmp_bytes[25]]);
    let bpp = u16::from_le_bytes([bmp_bytes[28], bmp_bytes[29]]);

    if w <= 0 || h == 0 || bpp != 24 {
        return None;
    }

    let abs_h = h.checked_abs()?;
    let top_down = h < 0;
    let row_stride = ((w as usize * 3 + 3) / 4) * 4;
    let mut scale = (max_w as f64 / w as f64).min(max_h as f64 / abs_h as f64);
    if !allow_upscaling {
        scale = scale.min(1.0);
    }
    let draw_w = ((w as f64 * scale).round() as i32).max(1);
    let draw_h = ((abs_h as f64 * scale).round() as i32).max(1);

    for py in 0..draw_h {
        let sy = y + py;
        if let Some(vp) = clip {
            if sy < vp.y || sy >= vp.y + vp.h {
                continue;
            }
        }
        for px in 0..draw_w {
            let luma = if grayscale {
                let source_x =
                    ((px as f64 + 0.5) * w as f64 / draw_w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
                let source_y = ((py as f64 + 0.5) * abs_h as f64 / draw_h as f64 - 0.5)
                    .clamp(0.0, (abs_h - 1) as f64);
                sample_bmp_luma_bilinear(
                    bmp_bytes,
                    data_offset,
                    row_stride,
                    w,
                    abs_h,
                    top_down,
                    source_x,
                    source_y,
                )
            } else {
                let scaled_x = px * w / draw_w;
                let scaled_y = py * abs_h / draw_h;
                sample_bmp_luma(
                    bmp_bytes,
                    data_offset,
                    row_stride,
                    w,
                    abs_h,
                    top_down,
                    scaled_x,
                    scaled_y,
                )
            };
            if let Some(luma) = luma {
                let color = if grayscale {
                    (luma << 16) | (luma << 8) | luma
                } else if luma < 85 {
                    c_dark
                } else if luma < 155 {
                    c_mid
                } else {
                    c_light
                };
                c.set_pixel(x + px, sy, color);
            }
        }
    }

    Some((draw_w, draw_h))
}

fn sample_bmp_luma(
    bmp_bytes: &[u8],
    data_offset: usize,
    row_stride: usize,
    width: i32,
    height: i32,
    top_down: bool,
    x: i32,
    y: i32,
) -> Option<u32> {
    if x < 0 || y < 0 || x >= width || y >= height {
        return None;
    }
    let source_y = if top_down { y } else { height - 1 - y };
    let index = data_offset + source_y as usize * row_stride + x as usize * 3;
    if index + 2 >= bmp_bytes.len() {
        return None;
    }

    let blue = bmp_bytes[index] as u32;
    let green = bmp_bytes[index + 1] as u32;
    let red = bmp_bytes[index + 2] as u32;
    Some((red * 30 + green * 59 + blue * 11) / 100)
}

fn sample_bmp_luma_bilinear(
    bmp_bytes: &[u8],
    data_offset: usize,
    row_stride: usize,
    width: i32,
    height: i32,
    top_down: bool,
    x: f64,
    y: f64,
) -> Option<u32> {
    let left = x.floor() as i32;
    let top = y.floor() as i32;
    let right = (left + 1).min(width - 1);
    let bottom = (top + 1).min(height - 1);
    let x_fraction = x - left as f64;
    let y_fraction = y - top as f64;

    let top_left = sample_bmp_luma(
        bmp_bytes,
        data_offset,
        row_stride,
        width,
        height,
        top_down,
        left,
        top,
    )? as f64;
    let top_right = sample_bmp_luma(
        bmp_bytes,
        data_offset,
        row_stride,
        width,
        height,
        top_down,
        right,
        top,
    )? as f64;
    let bottom_left = sample_bmp_luma(
        bmp_bytes,
        data_offset,
        row_stride,
        width,
        height,
        top_down,
        left,
        bottom,
    )? as f64;
    let bottom_right = sample_bmp_luma(
        bmp_bytes,
        data_offset,
        row_stride,
        width,
        height,
        top_down,
        right,
        bottom,
    )? as f64;
    let top_luma = top_left + (top_right - top_left) * x_fraction;
    let bottom_luma = bottom_left + (bottom_right - bottom_left) * x_fraction;

    Some((top_luma + (bottom_luma - top_luma) * y_fraction).round() as u32)
}

#[cfg(test)]
fn bmp_preview_size(bmp_bytes: &[u8], max_w: i32, max_h: i32) -> Option<(i32, i32)> {
    bmp_scaled_size(bmp_bytes, max_w, max_h, 1.0)
}

fn bmp_zoom_size(bmp_bytes: &[u8], max_w: i32, max_h: i32) -> Option<(i32, i32)> {
    bmp_scaled_size(bmp_bytes, max_w, max_h, f64::INFINITY)
}

fn bmp_scaled_size(bmp_bytes: &[u8], max_w: i32, max_h: i32, max_scale: f64) -> Option<(i32, i32)> {
    if bmp_bytes.len() < 54 || &bmp_bytes[0..2] != b"BM" {
        return None;
    }
    if u16::from_le_bytes([bmp_bytes[28], bmp_bytes[29]]) != 24 {
        return None;
    }
    let width = i32::from_le_bytes(bmp_bytes[18..22].try_into().ok()?);
    let height = i32::from_le_bytes(bmp_bytes[22..26].try_into().ok()?).checked_abs()?;
    if width <= 0 || height <= 0 {
        return None;
    }
    let scale = (max_w as f64 / width as f64)
        .min(max_h as f64 / height as f64)
        .min(max_scale);
    Some((
        ((width as f64 * scale).round() as i32).max(1),
        ((height as f64 * scale).round() as i32).max(1),
    ))
}

pub fn draw_n9000_status_widget(
    c: &mut Canvas,
    x: i32,
    y: i32,
    lcd_bg: u32,
    lcd_fg: u32,
    lcd_shade: u32,
) {
    let status_bmp = generate_n9000_status_bmp();
    let _ = blit_24bit_bmp(
        c,
        None,
        x,
        y,
        56,
        20,
        &status_bmp,
        lcd_fg,
        lcd_shade,
        lcd_bg,
    );
}

fn draw_page_image_preview(
    c: &mut Canvas,
    viewport: Rect,
    x: i32,
    y: i32,
    src: &str,
    alt: &str,
    local_base: Option<&Path>,
    lcd_bg: u32,
    lcd_fg: u32,
    lcd_shade: u32,
) -> (i32, Rect) {
    let resolved_src;
    let src = if src.starts_with("http://")
        || src.starts_with("https://")
        || src.starts_with("data:")
        || src.starts_with("file://")
    {
        src
    } else if let Some(base) = local_base {
        resolved_src = local_file_uri(&base.join(src));
        &resolved_src
    } else {
        src
    };
    if y + 104 >= viewport.y && y < viewport.y + viewport.h {
        if let Some(bmp_bytes) = get_cached_bmp_for_src(src) {
            let max_w = (viewport.w - 28).max(40);
            let max_h = 96;
            if let Some((dw, dh)) = blit_24bit_bmp_grayscale(
                c,
                Some(viewport),
                x + 2,
                y + 2,
                max_w,
                max_h,
                &bmp_bytes,
                false,
            ) {
                let frame = Rect {
                    x,
                    y,
                    w: dw + 4,
                    h: dh + 4,
                };
                if frame.y + frame.h >= viewport.y && frame.y < viewport.y + viewport.h {
                    c.stroke_rect(frame, 1, lcd_fg);
                }
                return (dh + 8, frame);
            }
        }
    }

    let thumb_w = 64;
    let thumb_h = 36;
    let box_h = thumb_h + 6;
    let frame_w = (viewport.w - 22).max(120);
    let frame = Rect {
        x,
        y,
        w: frame_w,
        h: box_h,
    };

    if frame.y + frame.h >= viewport.y && frame.y < viewport.y + viewport.h {
        c.fill_rect(frame, lcd_bg);
        c.stroke_rect(frame, 1, lcd_fg);

        let thumb = Rect {
            x: x + 3,
            y: y + 3,
            w: thumb_w,
            h: thumb_h,
        };
        c.fill_rect(thumb, lcd_shade);
        c.stroke_rect(thumb, 1, lcd_fg);

        for py in (thumb.y + 3)..(thumb.y + thumb.h - 3) {
            for px in (thumb.x + 3)..(thumb.x + thumb.w - 3) {
                if ((px + py) % 3 == 0) && ((px * 2 + py) % 4 != 0) {
                    c.set_pixel(px, py, lcd_fg);
                }
            }
        }
        c.draw_text_clipped(
            thumb.x + 6,
            thumb.y + 14,
            thumb.x + thumb.w - 4,
            "B&W IMG",
            1,
            lcd_fg,
        );

        let kind_tag =
            if src.starts_with("data:image/svg") || src.to_ascii_lowercase().contains(".svg") {
                "SVG"
            } else if src.to_ascii_lowercase().contains(".webp") {
                "WEBP"
            } else if src.to_ascii_lowercase().contains(".avif") {
                "AVIF"
            } else {
                "IMG"
            };
        c.draw_text_clipped(
            thumb.x + thumb.w + 10,
            y + 8,
            frame.x + frame.w - 8,
            &format!("[{kind_tag}] {alt}"),
            1,
            lcd_fg,
        );
        c.draw_text_clipped(
            thumb.x + thumb.w + 10,
            y + 22,
            frame.x + frame.w - 8,
            "LCD FSTN MONOCHROME",
            1,
            lcd_fg,
        );
    }

    (box_h + 4, frame)
}

pub fn draw_image_overlay(c: &mut Canvas, viewport: Rect, src: &str, lcd_bg: u32, lcd_fg: u32) {
    c.fill_rect(viewport, lcd_bg);
    c.stroke_rect(viewport, 2, lcd_fg);
    c.draw_text_clipped(
        viewport.x + 8,
        viewport.y + 4,
        viewport.x + viewport.w - 8,
        "PODGLAD OBRAZU",
        1,
        lcd_fg,
    );

    let max_w = 320.min((viewport.w - 16).max(1));
    let max_h = 250.min((viewport.h - 30).max(1));
    if let Some(bmp) = get_cached_bmp_for_src(src) {
        if let Some((width, height)) = bmp_zoom_size(&bmp, max_w, max_h) {
            let x = viewport.x + (viewport.w - width) / 2;
            let y = viewport.y + (viewport.h - height) / 2;
            let _ = blit_24bit_bmp_grayscale(c, Some(viewport), x, y, width, height, &bmp, true);
            c.stroke_rect(
                Rect {
                    x,
                    y,
                    w: width,
                    h: height,
                },
                1,
                lcd_fg,
            );
        } else {
            draw_image_message(c, viewport, lcd_fg, "NIE MOZNA ODCZYTAC OBRAZU");
        }
    } else if image_fetch_is_loading(src) {
        draw_image_message(c, viewport, lcd_fg, "LADOWANIE OBRAZU...");
    } else {
        draw_image_message(c, viewport, lcd_fg, "NIE MOZNA ODCZYTAC OBRAZU");
    }

    fn draw_image_message(c: &mut Canvas, viewport: Rect, lcd_fg: u32, message: &str) {
        c.draw_text_clipped(
            viewport.x + 12,
            viewport.y + viewport.h / 2,
            viewport.x + viewport.w - 12,
            message,
            1,
            lcd_fg,
        );
    }

    c.draw_text_clipped(
        viewport.x + 8,
        viewport.y + viewport.h - 10,
        viewport.x + viewport.w - 8,
        "KLIKNIJ LUB ESC, ABY ZAMKNAC",
        1,
        lcd_fg,
    );
}

pub fn render_html_to_canvas(
    c: &mut Canvas,
    viewport: Rect,
    html: &str,
    scroll_y: i32,
    local_base: Option<&Path>,
    lcd_bg: u32,
    lcd_fg: u32,
    lcd_shade: u32,
    scale_percent: u32,
    selection: Option<(usize, usize)>,
) -> HtmlRenderResult {
    let blocks = parse_html_blocks(html);
    let mut link_zones = Vec::new();
    let mut image_zones = Vec::new();
    let mut text_zones = Vec::new();
    let mut plain_text = String::new();
    let scale_percent = scale_percent.clamp(100, 140);
    let mut cursor_y = viewport.y + 6 - scroll_y;
    let char_w = (9 * scale_percent).div_ceil(100) as i32;
    let line_height = (13 * scale_percent).div_ceil(100) as i32;
    let block_height = (14 * scale_percent).div_ceil(100) as i32;
    let glyph_height = (8 * scale_percent).div_ceil(100) as i32;
    let max_x = viewport.x + viewport.w - 8;

    for block in blocks {
        let HtmlBlock::Line {
            spans,
            boxed,
            inverted,
            img_src,
            img_alt,
        } = block;

        if spans.is_empty() && img_src.is_none() {
            plain_text.push('\n');
            cursor_y += 10;
            continue;
        }

        let line_text: String = spans.iter().map(|span| span.text.as_str()).collect();
        let line_start = plain_text.chars().count();
        plain_text.push_str(&line_text);
        plain_text.push('\n');

        if inverted {
            let line_end = line_start + line_text.chars().count();
            let selected =
                selection.is_some_and(|(start, end)| start < line_end && end > line_start);
            if cursor_y - 2 >= viewport.y && cursor_y + line_height <= viewport.y + viewport.h {
                let bar = Rect {
                    x: viewport.x + 4,
                    y: cursor_y - 2,
                    w: viewport.w - 8,
                    h: line_height + 2,
                };
                c.fill_rect(bar, if selected { lcd_shade } else { lcd_fg });
                let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
                c.draw_text_scaled_clipped(
                    bar.x + 4,
                    cursor_y + 1,
                    bar.x + bar.w - 4,
                    joined.trim(),
                    scale_percent,
                    if selected { lcd_fg } else { lcd_bg },
                );
                if line_end > line_start {
                    text_zones.push(RenderedTextZone {
                        rect: bar,
                        start: line_start,
                        end: line_end,
                    });
                }
            }
            cursor_y += block_height + 5;
            continue;
        }

        let start_y = cursor_y;
        let mut cursor_x = viewport.x + if boxed { 10 } else { 6 };
        let mut line_char_offset = 0usize;

        for (span_index, span) in spans.iter().enumerate() {
            let trimmed_start = if span_index == 0 {
                span.text.trim_start()
            } else {
                span.text.as_str()
            };
            let leading_chars = span.text.chars().count() - trimmed_start.chars().count();
            let mut span_char_offset = leading_chars;

            for word in trimmed_start.split_inclusive(' ') {
                let w_px = word.chars().count() as i32 * char_w;
                if cursor_x + w_px > max_x && cursor_x > viewport.x + 12 {
                    cursor_y += line_height;
                    cursor_x = viewport.x + if boxed { 10 } else { 6 };
                }

                if cursor_y >= viewport.y && cursor_y + glyph_height <= viewport.y + viewport.h {
                    let visible = word.trim();
                    let leading_word_chars =
                        word.chars().take_while(|ch| ch.is_whitespace()).count();
                    let visible_len = visible.chars().count();
                    let text_start = line_start + line_char_offset + span_char_offset;
                    let text_end = text_start + word.chars().count();
                    let selected = selection.is_some_and(|(start, end)| {
                        start < text_start + leading_word_chars + visible_len
                            && end > text_start + leading_word_chars
                    });
                    if let Some(href) = &span.href {
                        let trimmed_w = visible;
                        if !trimmed_w.is_empty() {
                            let link_w = (trimmed_w.chars().count() as i32 * char_w + 4)
                                .min(max_x - cursor_x);
                            let link_rect = Rect {
                                x: cursor_x,
                                y: cursor_y - 1,
                                w: link_w.max(8),
                                h: glyph_height + 2,
                            };
                            c.fill_rect(link_rect, if selected { lcd_fg } else { lcd_shade });
                            c.stroke_rect(link_rect, 1, lcd_fg);
                            c.draw_text_scaled_clipped(
                                cursor_x + 2,
                                cursor_y + 1,
                                max_x,
                                trimmed_w,
                                scale_percent,
                                if selected { lcd_bg } else { lcd_fg },
                            );
                            text_zones.push(RenderedTextZone {
                                rect: link_rect,
                                start: text_start + leading_word_chars,
                                end: (text_start + leading_word_chars + visible_len).min(text_end),
                            });
                            link_zones.push(RenderedLinkZone {
                                rect: link_rect,
                                href: href.clone(),
                            });
                            cursor_x += link_w + 4;
                            span_char_offset += word.chars().count();
                            continue;
                        }
                    }

                    let text_rect = Rect {
                        x: cursor_x,
                        y: cursor_y,
                        w: (visible_len as i32 * char_w).max(1),
                        h: glyph_height + 1,
                    };
                    if selected {
                        c.fill_rect(text_rect, lcd_shade);
                    }
                    c.draw_text_scaled_clipped(
                        cursor_x,
                        cursor_y,
                        max_x,
                        word,
                        scale_percent,
                        lcd_fg,
                    );
                    if span.bold {
                        c.draw_text_scaled_clipped(
                            cursor_x + 1,
                            cursor_y,
                            max_x,
                            word,
                            scale_percent,
                            lcd_fg,
                        );
                    }
                    if visible_len > 0 {
                        text_zones.push(RenderedTextZone {
                            rect: text_rect,
                            start: text_start + leading_word_chars,
                            end: (text_start + leading_word_chars + visible_len).min(text_end),
                        });
                    }
                }
                cursor_x += w_px;
                span_char_offset += word.chars().count();
            }
            line_char_offset += span.text.chars().count();
        }

        cursor_y += block_height;

        if let Some(src) = &img_src {
            let alt_txt = img_alt.as_deref().unwrap_or("Obraz");
            let (added_h, image_rect) = draw_page_image_preview(
                c,
                viewport,
                viewport.x + 10,
                cursor_y,
                src,
                alt_txt,
                local_base,
                lcd_bg,
                lcd_fg,
                lcd_shade,
            );
            if image_rect.y + image_rect.h >= viewport.y && image_rect.y < viewport.y + viewport.h {
                image_zones.push(RenderedImageZone {
                    rect: image_rect,
                    src: src.clone(),
                });
            }
            cursor_y += added_h;
        }

        if boxed {
            let box_h = (cursor_y - start_y + 2).max(15);
            if start_y + box_h >= viewport.y && start_y < viewport.y + viewport.h {
                c.stroke_rect(
                    Rect {
                        x: viewport.x + 5,
                        y: start_y - 3,
                        w: viewport.w - 10,
                        h: box_h,
                    },
                    1,
                    lcd_fg,
                );
            }
            cursor_y += 5;
        }
    }

    let total_content_h = (cursor_y + scroll_y) - viewport.y;
    HtmlRenderResult {
        links: link_zones,
        images: image_zones,
        text_zones,
        plain_text,
        total_height: total_content_h.max(0),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        blit_24bit_bmp, blit_24bit_bmp_grayscale, bmp_preview_size, bmp_zoom_size,
        get_cached_bmp_for_src, local_file_uri, parse_html_blocks, render_html_to_canvas,
    };
    use crate::grst_gfx::{Canvas, Rect};
    use std::fs;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    fn bmp24(width: i32, height: i32) -> Vec<u8> {
        let row_stride = ((width as usize * 3 + 3) / 4) * 4;
        let image_size = row_stride * height as usize;
        let mut bmp = vec![0; 54 + image_size];
        let file_size = bmp.len() as u32;
        bmp[..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&file_size.to_le_bytes());
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&width.to_le_bytes());
        bmp[22..26].copy_from_slice(&height.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        bmp[34..38].copy_from_slice(&(image_size as u32).to_le_bytes());
        bmp
    }

    #[test]
    fn large_bmp_preview_is_scaled_without_cropping() {
        let mut pixels = vec![0; 180 * 96];
        let mut canvas = Canvas::new(180, 96, &mut pixels);
        let bmp = bmp24(320, 160);

        assert_eq!(
            blit_24bit_bmp(&mut canvas, None, 0, 0, 180, 96, &bmp, 1, 2, 3),
            Some((180, 90))
        );
        assert_eq!(bmp_preview_size(&bmp, 90, 48), Some((90, 45)));
        assert_eq!(bmp_zoom_size(&bmp24(20, 10), 80, 48), Some((80, 40)));
        assert_eq!(bmp_zoom_size(&bmp24(20, 10), 320, 250), Some((320, 160)));
    }

    #[test]
    fn photo_rendering_preserves_multiple_grayscale_levels() {
        let mut bmp = bmp24(5, 1);
        let pixels_bgr = [
            [0, 0, 0],
            [255, 255, 255],
            [0, 0, 255],
            [0, 255, 0],
            [255, 0, 0],
        ];
        for (index, pixel) in pixels_bgr.into_iter().enumerate() {
            let start = 54 + index * 3;
            bmp[start..start + 3].copy_from_slice(&pixel);
        }

        let mut pixels = vec![0; 5];
        let mut canvas = Canvas::new(5, 1, &mut pixels);
        assert_eq!(
            blit_24bit_bmp_grayscale(&mut canvas, None, 0, 0, 5, 1, &bmp, false),
            Some((5, 1))
        );
        assert_eq!(
            canvas.pixels,
            &[0x000000, 0xFFFFFF, 0x4C4C4C, 0x969696, 0x1C1C1C]
        );
    }

    #[test]
    fn photo_zoom_uses_interpolated_grayscale_pixels() {
        let mut bmp = bmp24(2, 1);
        bmp[54..57].copy_from_slice(&[0, 0, 0]);
        bmp[57..60].copy_from_slice(&[255, 255, 255]);
        let mut pixels = vec![0; 8];
        let mut canvas = Canvas::new(4, 2, &mut pixels);

        assert_eq!(
            blit_24bit_bmp_grayscale(&mut canvas, None, 0, 0, 4, 2, &bmp, true),
            Some((4, 2))
        );
        assert!(canvas.pixels[1] > 0 && canvas.pixels[1] < 0xFFFFFF);
        assert!(canvas.pixels[2] > canvas.pixels[1] && canvas.pixels[2] < 0xFFFFFF);
    }

    #[test]
    fn local_bmp_uri_loads_and_html_img_tags_are_renderable() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after Unix epoch")
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("grst-preview-{}-{unique}.bmp", std::process::id()));
        let bmp = bmp24(2, 2);
        fs::write(&path, &bmp).expect("temporary bitmap should be written");

        assert_eq!(get_cached_bmp_for_src(&local_file_uri(&path)), Some(bmp));
        let blocks =
            parse_html_blocks("<html><body><img src=\"photo.bmp\" alt=\"Photo\"></body></html>");
        assert!(matches!(
            blocks.as_slice(),
            [super::HtmlBlock::Line {
                img_src: Some(src),
                img_alt: Some(alt),
                ..
            }] if src == "photo.bmp" && alt == "Photo"
        ));

        fs::remove_file(path).expect("temporary bitmap should be removed");
    }

    #[test]
    fn remote_image_fetch_starts_without_blocking_the_caller() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after Unix epoch")
            .as_nanos();
        let src = format!("https://example.invalid/grst-{unique}.jpg");
        let started = Instant::now();

        assert!(get_cached_bmp_for_src(&src).is_none());
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn image_preview_returns_click_zone_and_text_reflows_at_larger_scales() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after Unix epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "grst-image-zone-{}-{unique}.bmp",
            std::process::id()
        ));
        fs::write(&path, bmp24(8, 8)).expect("temporary bitmap should be written");

        let image_url = local_file_uri(&path);
        let html = format!(
            "<html><body><p>alpha beta gamma delta epsilon zeta eta theta iota kappa</p><img src=\"{image_url}\" alt=\"preview\"></body></html>"
        );
        let mut pixels = vec![0; 180 * 220];
        let mut canvas = Canvas::new(180, 220, &mut pixels);
        let normal = render_html_to_canvas(
            &mut canvas,
            Rect {
                x: 0,
                y: 0,
                w: 100,
                h: 220,
            },
            &html,
            0,
            None,
            0,
            1,
            2,
            100,
            Some((0, 5)),
        );
        assert!(normal.plain_text.contains("alpha"));
        assert!(!normal.text_zones.is_empty());
        assert_eq!(normal.images.len(), 1);
        assert_eq!(normal.images[0].src, image_url);

        let mut pixels = vec![0; 180 * 220];
        let mut canvas = Canvas::new(180, 220, &mut pixels);
        let zoomed = render_html_to_canvas(
            &mut canvas,
            Rect {
                x: 0,
                y: 0,
                w: 100,
                h: 220,
            },
            &html,
            0,
            None,
            0,
            1,
            2,
            140,
            None,
        );
        assert!(zoomed.total_height > normal.total_height);

        fs::remove_file(path).expect("temporary bitmap should be removed");
    }
}
