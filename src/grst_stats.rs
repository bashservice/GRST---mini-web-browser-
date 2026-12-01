/// Własna biblioteka (moduł MIT) do parsowania JSON-a ze statystykami GRST
/// i budowania czytelnego widoku HTML w stylu GRST.

use crate::grst_html::escape_html;

#[derive(Default, Debug)]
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

fn extract_u64_field(json_str: &str, key: &str) -> u64 {
    let needle = format!("\"{key}\"");
    let Some(key_pos) = json_str.find(&needle) else {
        return 0;
    };
    let after_key = &json_str[key_pos + needle.len()..];
    let Some(colon_pos) = after_key.find(':') else {
        return 0;
    };
    let after_colon = after_key[colon_pos + 1..].trim_start();
    let digits: String = after_colon
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u64>().unwrap_or(0)
}

pub fn parse_stats_json(json_str: &str) -> GrstStats {
    GrstStats {
        pages_fetched: extract_u64_field(json_str, "pages_fetched"),
        total_raw_bytes: extract_u64_field(json_str, "total_raw_bytes"),
        total_clean_bytes: extract_u64_field(json_str, "total_clean_bytes"),
        total_saved_bytes: extract_u64_field(json_str, "total_saved_bytes"),
        skipped_images: extract_u64_field(json_str, "skipped_images"),
        skipped_videos: extract_u64_field(json_str, "skipped_videos"),
        skipped_links: extract_u64_field(json_str, "skipped_links"),
        blocked_domains: extract_u64_field(json_str, "blocked_domains"),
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

pub fn render_stats_html_fragment(raw_json: &str) -> String {
    let st = parse_stats_json(raw_json);
    let saved_pct = if st.total_raw_bytes > 0 {
        (st.total_saved_bytes as f64 / st.total_raw_bytes as f64 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let bar_width = saved_pct.round() as u32;

    format!(
        r##"
        <div class="n9k-dialog">
          <div class="n9k-dialog-title">DATA COUNTER / GPRS SAVINGS</div>
          <div class="meter-wrap">
            <div class="meter-fill" style="width:{bar_width}%;"></div>
          </div>
          <div class="stats-sub">Oszczędzono <b>{saved_pct:.1}%</b> transferu ({saved_fmt} z {raw_fmt})</div>

          <div class="stats-grid">
            <div class="stat-card"><span>Pobrane strony</span><b>{pages}</b></div>
            <div class="stat-card"><span>Tekst po filtrze</span><b>{clean_fmt}</b></div>
            <div class="stat-card"><span>Zaoszczędzone</span><b>{saved_fmt}</b></div>
            <div class="stat-card"><span>Zablok. domeny</span><b>{blocked}</b></div>
            <div class="stat-card"><span>Pominięte obrazy</span><b>{imgs}</b></div>
            <div class="stat-card"><span>Pominięte wideo</span><b>{vids}</b></div>
            <div class="stat-card"><span>Pominięte linki</span><b>{links}</b></div>
            <div class="stat-card"><span>Surowy HTML</span><b>{raw_fmt}</b></div>
          </div>

          <details class="raw-json-box">
            <summary>Podgląd surowego JSON (/stats)</summary>
            <pre>{raw_esc}</pre>
          </details>
        </div>
        "##,
        saved_pct = saved_pct,
        saved_fmt = format_bytes(st.total_saved_bytes),
        raw_fmt = format_bytes(st.total_raw_bytes),
        clean_fmt = format_bytes(st.total_clean_bytes),
        pages = st.pages_fetched,
        blocked = st.blocked_domains,
        imgs = st.skipped_images,
        vids = st.skipped_videos,
        links = st.skipped_links,
        raw_esc = escape_html(raw_json.trim()),
    )
}
