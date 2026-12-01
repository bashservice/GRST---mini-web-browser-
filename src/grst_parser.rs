/// Własna biblioteka (moduł MIT) do parsowania treści GRST i statystyk JSON.

#[derive(Clone, Debug, PartialEq)]
pub enum MediaKind {
    None,
    Image,
    Video,
}

#[derive(Clone, Debug)]
pub enum DocNode {
    Text(String),
    NewLine,
    Link {
        label: String,
        url: String,
    },
    Image {
        num: usize,
        alt: String,
        url: String,
    },
    Video {
        num: usize,
        url: String,
    },
}

#[derive(Default, Debug, Clone)]
pub struct GrstStats {
    pub pages_fetched: u64,
    pub total_raw_bytes: u64,
    pub total_clean_bytes: u64,
    pub total_saved_bytes: u64,
    pub skipped_images: u64,
    pub skipped_videos: u64,
    pub skipped_links: u64,
    pub blocked_domains: u64,
}

fn extract_u64(json_str: &str, key: &str) -> u64 {
    let needle = format!("\"{key}\"");
    let Some(pos) = json_str.find(&needle) else {
        return 0;
    };
    let rest = &json_str[pos + needle.len()..];
    let Some(colon) = rest.find(':') else {
        return 0;
    };
    let digits: String = rest[colon + 1..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u64>().unwrap_or(0)
}

pub fn parse_stats_json(json_str: &str) -> GrstStats {
    GrstStats {
        pages_fetched: extract_u64(json_str, "pages_fetched"),
        total_raw_bytes: extract_u64(json_str, "total_raw_bytes"),
        total_clean_bytes: extract_u64(json_str, "total_clean_bytes"),
        total_saved_bytes: extract_u64(json_str, "total_saved_bytes"),
        skipped_images: extract_u64(json_str, "skipped_images"),
        skipped_videos: extract_u64(json_str, "skipped_videos"),
        skipped_links: extract_u64(json_str, "skipped_links"),
        blocked_domains: extract_u64(json_str, "blocked_domains"),
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub fn detect_media_kind(url: &str) -> MediaKind {
    let low = url.to_ascii_lowercase();
    if low.starts_with("data:image/") {
        return MediaKind::Image;
    }

    let base = low.split('?').next().unwrap_or(&low);
    if base.ends_with(".png")
        || base.ends_with(".jpg")
        || base.ends_with(".jpeg")
        || base.ends_with(".gif")
        || base.ends_with(".webp")
        || base.ends_with(".avif")
        || base.ends_with(".svg")
        || base.ends_with(".bmp")
    {
        MediaKind::Image
    } else if base.ends_with(".mp4") || base.ends_with(".webm") || base.ends_with(".mkv") {
        MediaKind::Video
    } else {
        MediaKind::None
    }
}

#[cfg(test)]
mod tests {
    use super::{detect_media_kind, MediaKind};

    #[test]
    fn detects_avif_images_with_query_strings() {
        assert_eq!(
            detect_media_kind("https://example.test/photo.avif?width=320"),
            MediaKind::Image
        );
        assert_eq!(
            detect_media_kind("data:image/avif;base64,AAAA"),
            MediaKind::Image
        );
    }
}

fn looks_like_junk_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    low.contains("srcset=")
        || low.contains("data-gatsby-image")
        || low.contains("data-main-image")
        || low.contains("htmlimageelement")
        || low.contains("decoding=\"async\"")
        || low.contains("loading=\"lazy\"")
        || low.contains("queryselectorall(")
        || low.starts_with("<picture")
        || low.starts_with("</picture")
        || low.starts_with("<source")
        || low.starts_with("<img ")
        || low.starts_with("const t=")
        || low.starts_with("for(let ")
}

fn sanitize_inline_noise(text: &str) -> String {
    let mut cleaned = text.to_string();
    for marker in [
        "<picture>",
        "</picture>",
        "<source",
        "<img ",
        "const t=\"undefined\"!=typeof HTMLImageElement",
    ] {
        if let Some(pos) = cleaned.find(marker) {
            cleaned.truncate(pos);
        }
    }
    cleaned
}

fn clean_image_label(raw_label: &str) -> String {
    let t = raw_label.trim();
    if t.is_empty()
        || t.eq_ignore_ascii_case("obraz")
        || t.starts_with("data:")
        || t.contains('<')
        || t.contains("srcSet=")
    {
        "Obraz".to_string()
    } else {
        t.chars().take(48).collect()
    }
}

pub fn parse_grst_document(raw_text: &str) -> Vec<DocNode> {
    let mut nodes = Vec::new();
    let mut auto_num = 1usize;

    for (line_idx, raw_line) in raw_text.lines().enumerate() {
        if looks_like_junk_line(raw_line) {
            continue;
        }
        let line_clean = sanitize_inline_noise(raw_line);
        let line = line_clean.as_str();

        if line_idx > 0 {
            nodes.push(DocNode::NewLine);
        }
        let mut rest = line;

        while let Some(open_idx) = rest.find('[') {
            let before = &rest[..open_idx];
            if !before.is_empty() {
                nodes.push(DocNode::Text(before.to_string()));
            }

            let after_open = &rest[open_idx + 1..];
            let Some(close_idx) = after_open.find(']') else {
                let tail = sanitize_inline_noise(&rest[open_idx..]);
                if !tail.trim().is_empty() {
                    nodes.push(DocNode::Text(tail));
                }
                rest = "";
                break;
            };

            let token = &after_open[..close_idx];
            let mut matched = false;

            if let Some((prefix, body)) = token.split_once(':') {
                if let Some((label_raw, url_raw)) = body.rsplit_once("->") {
                    let clean_url = url_raw.trim().to_string();
                    let low = clean_url.to_ascii_lowercase();
                    let is_http = low.starts_with("http://") || low.starts_with("https://");
                    let is_data_img = low.starts_with("data:image/");

                    if is_http || is_data_img {
                        let p_up = prefix.trim().to_ascii_uppercase();
                        let label = label_raw.trim();

                        if let Ok(num) = prefix.trim().parse::<usize>() {
                            match detect_media_kind(&clean_url) {
                                MediaKind::Image => nodes.push(DocNode::Image {
                                    num,
                                    alt: clean_image_label(label),
                                    url: clean_url,
                                }),
                                MediaKind::Video => nodes.push(DocNode::Video {
                                    num,
                                    url: clean_url,
                                }),
                                MediaKind::None => {
                                    let safe_lbl = sanitize_inline_noise(label);
                                    nodes.push(DocNode::Link {
                                        label: if safe_lbl.trim().is_empty() {
                                            clean_url.clone()
                                        } else {
                                            safe_lbl.trim().to_string()
                                        },
                                        url: clean_url,
                                    });
                                }
                            }
                            matched = true;
                        } else if p_up == "OBRAZ" || p_up == "IMG" || p_up == "IMAGE" {
                            nodes.push(DocNode::Image {
                                num: auto_num,
                                alt: clean_image_label(label),
                                url: clean_url,
                            });
                            auto_num += 1;
                            matched = true;
                        } else if (p_up == "WIDEO" || p_up == "VIDEO") && is_http {
                            nodes.push(DocNode::Video {
                                num: auto_num,
                                url: clean_url,
                            });
                            auto_num += 1;
                            matched = true;
                        }
                    }
                }
            } else if let Some((prefix, url_raw)) = token.split_once("->") {
                let p_up = prefix.trim().to_ascii_uppercase();
                let clean_url = url_raw.trim().to_string();
                let low = clean_url.to_ascii_lowercase();
                if (p_up == "OBRAZ" || p_up == "IMG" || p_up == "IMAGE")
                    && (low.starts_with("http://")
                        || low.starts_with("https://")
                        || low.starts_with("data:image/"))
                {
                    nodes.push(DocNode::Image {
                        num: auto_num,
                        alt: "Obraz".into(),
                        url: clean_url,
                    });
                    auto_num += 1;
                    matched = true;
                } else if (p_up == "WIDEO" || p_up == "VIDEO") && low.starts_with("http") {
                    nodes.push(DocNode::Video {
                        num: auto_num,
                        url: clean_url,
                    });
                    auto_num += 1;
                    matched = true;
                }
            }

            if !matched {
                let clean_tok = sanitize_inline_noise(token);
                if !clean_tok.trim().is_empty() {
                    nodes.push(DocNode::Text(format!("[{clean_tok}]")));
                }
            }

            rest = &after_open[close_idx + 1..];
        }

        if !rest.is_empty() {
            let tail = sanitize_inline_noise(rest);
            if !tail.is_empty() {
                nodes.push(DocNode::Text(tail));
            }
        }
    }

    nodes
}
