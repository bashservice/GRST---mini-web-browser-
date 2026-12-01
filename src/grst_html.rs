/// Własna biblioteka (moduł MIT) budująca strukturę dokumentu jako czysty HTML
/// stylizowany na ekran GRST.
/// Dokument ten jest następnie renderowany przez nasz własny silnik HTML w Ruście (`grst_html_render.rs`),
/// bez udziału Chrome, WebKita czy zewnętrznych silników.
use crate::grst_http::url_encode;
use crate::grst_parser::{format_bytes, parse_stats_json, DocNode};

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub enum PageBody<'a> {
    Nodes(&'a [DocNode]),
    StatsJson(&'a str),
}

pub struct PageViewModel<'a> {
    pub current_url: &'a str,
    pub prev_url: Option<&'a str>,
    pub load_images: bool,
    pub theme: &'a str,
    pub status_line: &'a str,
    pub body: PageBody<'a>,
}

pub fn render_stats_html_fragment(raw_json: &str) -> String {
    let st = parse_stats_json(raw_json);
    let saved_pct = if st.total_raw_bytes > 0 {
        (st.total_saved_bytes as f64 / st.total_raw_bytes as f64 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };

    format!(
        r#"<div class="n9k-dialog">
  <div class="n9k-dialog-title">DATA COUNTER / GPRS SAVINGS</div>
  <p>Oszczedzono <b>{saved_pct:.1}%</b> transferu ({saved_fmt} z {raw_fmt})</p>
  <div class="stat-card">Pobrane strony: <b>{pages}</b></div>
  <div class="stat-card">Tekst po filtrze: <b>{clean_fmt}</b></div>
  <div class="stat-card">Zaoszczedzone: <b>{saved_fmt}</b></div>
  <div class="stat-card">Zablokowane domeny: <b>{blocked}</b></div>
  <div class="stat-card">Pominiete obrazy: <b>{imgs}</b></div>
  <div class="stat-card">Pominiete wideo: <b>{vids}</b></div>
  <div class="stat-card">Pominiete linki: <b>{links}</b></div>
  <div class="stat-card">Surowy HTML: <b>{raw_fmt}</b></div>
</div>"#,
        saved_pct = saved_pct,
        saved_fmt = format_bytes(st.total_saved_bytes),
        raw_fmt = format_bytes(st.total_raw_bytes),
        clean_fmt = format_bytes(st.total_clean_bytes),
        pages = st.pages_fetched,
        blocked = st.blocked_domains,
        imgs = st.skipped_images,
        vids = st.skipped_videos,
        links = st.skipped_links,
    )
}

pub fn build_geos_viewport_html(vm: &PageViewModel) -> String {
    let _ = vm.status_line;
    let img_flag = if vm.load_images { "1" } else { "0" };
    let mut html = String::with_capacity(8 * 1024);

    html.push_str("<!DOCTYPE html><html lang=\"pl\"><head><meta charset=\"utf-8\">");
    html.push_str("<title>GRST</title></head><body>");
    html.push_str("<div class=\"geos-viewport\">");

    match vm.body {
        PageBody::StatsJson(raw_json) => {
            html.push_str(&render_stats_html_fragment(raw_json));
        }
        PageBody::Nodes(nodes) => {
            for node in nodes {
                match node {
                    DocNode::Text(t) => html.push_str(&escape_html(t)),
                    DocNode::NewLine => html.push_str("<br>\n"),
                    DocNode::Link { label, url, .. } => {
                        let href = format!(
                            "/browse?url={}&prev={}&img={img_flag}&theme={}",
                            url_encode(url),
                            url_encode(vm.current_url),
                            escape_html(vm.theme)
                        );
                        html.push_str(&format!(
                            " <a class=\"n9k-link\" href=\"{href}\">{}</a> ",
                            escape_html(label)
                        ));
                    }
                    DocNode::Image { num, alt, url } => {
                        if vm.load_images {
                            html.push_str(&format!(
                                "<div class=\"media-box\" data-img=\"{}\" data-alt=\"{}\">[OBRAZ {num}: <b>{}</b>]</div>",
                                escape_html(url),
                                escape_html(alt),
                                escape_html(alt)
                            ));
                        } else {
                            html.push_str(&format!(
                                "<div class=\"media-box\">[OBRAZ {num}: <b>{}</b> — OFF]</div>",
                                escape_html(alt)
                            ));
                        }
                    }
                    DocNode::Video { num, url } => {
                        html.push_str(&format!(
                            "<div class=\"media-box\">[VIDEO {num}] <a class=\"n9k-link\" href=\"{}\">Otworz wideo</a></div>",
                            escape_html(url)
                        ));
                    }
                }
            }
        }
    }

    if let Some(prev) = vm.prev_url {
        html.push_str(&format!(
            "<div class=\"media-box\"><a class=\"n9k-link\" href=\"/browse?url={}\">[Wroc do poprzedniej strony]</a></div>",
            url_encode(prev)
        ));
    }

    html.push_str("</div></body></html>");
    html
}

#[cfg(test)]
mod tests {
    use super::{build_geos_viewport_html, PageBody, PageViewModel};
    use crate::grst_parser::DocNode;

    #[test]
    fn link_labels_do_not_show_parser_indices() {
        let nodes = [DocNode::Link {
            label: "Przykładowy link".to_string(),
            url: "https://example.test/".to_string(),
        }];
        let html = build_geos_viewport_html(&PageViewModel {
            current_url: "https://example.test/",
            prev_url: None,
            load_images: false,
            theme: "n9000",
            status_line: "",
            body: PageBody::Nodes(&nodes),
        });

        assert!(html.contains(">Przykładowy link</a>"));
        assert!(!html.contains("[7:"));
    }
}
