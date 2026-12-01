mod grst_apps;
/// Natywny klient desktopowy GRST w czystym Ruście:
/// - Własne okno X11 (`grst_x11.rs`) — zero Chrome/Chromium/WebKit
/// - Własny generator HTML (`grst_html.rs`) + własny renderer HTML (`grst_html_render.rs`)
/// - Pulpit i aplikacje offline: kontakty, kalendarz, zadania, narzędzia i dokumenty
/// - Retro gry kieszonkowe (`grst_games.rs`)
mod grst_games;
mod grst_truck;
mod grst_gfx;
mod grst_html;
mod grst_html_render;
mod grst_http;
mod grst_media;
mod grst_parser;
mod grst_x11;

use grst_apps::{
    calculate, convert_units, organizer_path, CalendarEntry, Contact, Organizer, Task,
};
use grst_games::{GameId, RetroGamesSuite};
use grst_gfx::{Canvas, Rect};
use grst_html::{build_geos_viewport_html, PageBody, PageViewModel};
use grst_html_render::{
    draw_image_overlay, draw_n9000_status_widget, render_html_to_canvas, RenderedImageZone,
    RenderedLinkZone, RenderedTextZone,
};
use grst_http::{parse_query_params, proxy_get, url_decode, url_encode};
use grst_parser::{parse_grst_document, DocNode};
use grst_x11::{
    NativeWindow, WindowEvent, XK_BACKSPACE, XK_DOWN, XK_ESCAPE, XK_F1, XK_F2, XK_F3, XK_F4,
    XK_PAGE_DOWN, XK_PAGE_UP, XK_RETURN, XK_UP,
};
use std::env;
use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PROXY_ADDR: &str = "127.0.0.1:8080";
const WIN_W: usize = 840;
const WIN_H: usize = 420;

const CHASSIS_BG: u32 = 0x23272A;
const BEZEL_BG: u32 = 0x121417;
const KEY_BG: u32 = 0x2F353A;
const KEY_TXT: u32 = 0xE6ECF0;
const CLOCK_ZONES: [(&str, &str); 6] = [
    ("LAPTOP", ""),
    ("UTC", "UTC"),
    ("WARSZAWA", "Europe/Warsaw"),
    ("LONDYN", "Europe/London"),
    ("NOWY JORK", "America/New_York"),
    ("TOKIO", "Asia/Tokyo"),
];

fn documents_directory() -> PathBuf {
    env::var_os("XDG_DOCUMENTS_DIR")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join("Documents")))
        .unwrap_or_else(|| PathBuf::from("Documents"))
}

fn system_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

fn write_file_atomically(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("ścieżka nie ma katalogu nadrzędnego"))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, contents)?;
    fs::rename(temporary, path)
}

fn date_output(epoch: i64, timezone: Option<&str>, format: &str) -> Result<String, String> {
    let mut command = Command::new("date");
    command
        .arg("-d")
        .arg(format!("@{epoch}"))
        .arg(format!("+{format}"));
    if let Some(timezone) = timezone.filter(|timezone| !timezone.is_empty()) {
        command.env("TZ", timezone);
    }
    let output = command
        .output()
        .map_err(|error| format!("Nie można odczytać daty: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "Nie można sformatować daty (date: {})",
            output.status
        ));
    }
    String::from_utf8(output.stdout)
        .map(|text| text.trim().to_string())
        .map_err(|error| format!("Nieprawidłowy wynik zegara: {error}"))
}

fn polish_clock_label(epoch: i64, timezone: Option<&str>) -> Result<String, String> {
    let value = date_output(epoch, timezone, "%d|%m|%H:%M")?;
    let mut fields = value.split('|');
    let day = fields.next().unwrap_or_default();
    let month = match fields.next().unwrap_or_default() {
        "01" => "sty",
        "02" => "lut",
        "03" => "mar",
        "04" => "kwi",
        "05" => "maj",
        "06" => "cze",
        "07" => "lip",
        "08" => "sie",
        "09" => "wrz",
        "10" => "paź",
        "11" => "lis",
        "12" => "gru",
        _ => return Err("Nieprawidłowy miesiąc zegara".to_string()),
    };
    let time = fields.next().unwrap_or_default();
    Ok(format!("{day} {month} {time}"))
}

#[derive(Clone)]
struct ClockSettings {
    automatic: bool,
    timezone: String,
    manual_epoch: i64,
    saved_system_epoch: i64,
    input: Option<String>,
    display: String,
    path: Option<PathBuf>,
    error: Option<String>,
}

impl ClockSettings {
    fn load(path: Option<PathBuf>) -> Self {
        let now = system_epoch_seconds();
        let mut settings = Self {
            automatic: true,
            timezone: String::new(),
            manual_epoch: now,
            saved_system_epoch: now,
            input: None,
            display: String::new(),
            path,
            error: None,
        };
        if let Some(path) = settings.path.as_ref() {
            match fs::read_to_string(path) {
                Ok(contents) => {
                    for line in contents.lines() {
                        let Some((key, value)) = line.split_once('=') else {
                            settings.error = Some("Nieprawidłowe ustawienia zegara".to_string());
                            break;
                        };
                        match key {
                            "automatic" => match value {
                                "0" => settings.automatic = false,
                                "1" => settings.automatic = true,
                                _ => settings.error = Some("Nieprawidłowy tryb zegara".to_string()),
                            },
                            "timezone" if CLOCK_ZONES.iter().any(|(_, zone)| *zone == value) => {
                                settings.timezone = value.to_string()
                            }
                            "manual_epoch" => match value.parse() {
                                Ok(value) => settings.manual_epoch = value,
                                Err(_) => {
                                    settings.error =
                                        Some("Nieprawidłowa ręczna data zegara".to_string())
                                }
                            },
                            "saved_system_epoch" => match value.parse() {
                                Ok(value) => settings.saved_system_epoch = value,
                                Err(_) => {
                                    settings.error = Some("Nieprawidłowy zapis zegara".to_string())
                                }
                            },
                            "timezone" => {
                                settings.error = Some("Nieznana strefa czasowa".to_string())
                            }
                            _ => settings.error = Some("Nieznane ustawienie zegara".to_string()),
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => settings.error = Some(format!("Nie można odczytać zegara: {error}")),
            }
        }
        settings.refresh_display();
        settings
    }

    fn timezone_label(&self) -> &'static str {
        CLOCK_ZONES
            .iter()
            .find(|(_, zone)| *zone == self.timezone)
            .map(|(label, _)| *label)
            .unwrap_or("LAPTOP")
    }

    fn timestamp(&self) -> i64 {
        if self.automatic {
            system_epoch_seconds()
        } else {
            self.manual_epoch
                .saturating_add(system_epoch_seconds().saturating_sub(self.saved_system_epoch))
        }
    }

    fn active_timezone(&self) -> Option<&str> {
        if self.automatic {
            None
        } else {
            Some(self.timezone.as_str())
        }
    }

    fn refresh_display(&mut self) {
        match polish_clock_label(self.timestamp(), self.active_timezone()) {
            Ok(display) => self.display = display,
            Err(error) => self.error = Some(error),
        }
    }

    fn save(&mut self) {
        let Some(path) = self.path.as_ref() else {
            self.error = Some("Brak katalogu danych zegara".to_string());
            return;
        };
        let contents = format!(
            "automatic={}\ntimezone={}\nmanual_epoch={}\nsaved_system_epoch={}\n",
            u8::from(self.automatic),
            self.timezone,
            self.manual_epoch,
            self.saved_system_epoch
        );
        if let Err(error) = write_file_atomically(path, contents.as_bytes()) {
            self.error = Some(format!("Nie można zapisać ustawień zegara: {error}"));
            return;
        }
        self.error = None;
    }
}

fn local_file_url(path: &Path) -> String {
    let encoded_path = path
        .to_string_lossy()
        .split('/')
        .map(url_encode)
        .collect::<Vec<_>>()
        .join("/");
    format!("file://{encoded_path}")
}

fn local_path_from_url(url: &str) -> Option<PathBuf> {
    let encoded_path = url.strip_prefix("file://")?;
    let decoded_path = encoded_path
        .split('/')
        .map(url_decode)
        .collect::<Vec<_>>()
        .join("/");
    Some(PathBuf::from(decoded_path))
}

fn truncate_chars(text: &mut String, max_chars: usize) {
    if let Some((byte_index, _)) = text.char_indices().nth(max_chars) {
        text.truncate(byte_index);
    }
}

fn key_character(keysym: u64, ch: Option<char>) -> Option<char> {
    ch.or_else(|| match keysym {
        0xffb0..=0xffb9 => Some(char::from(b'0' + (keysym - 0xffb0) as u8)),
        0xffaa => Some('*'),
        0xffab => Some('+'),
        0xffad => Some('-'),
        0xffaf => Some('/'),
        0xffae => Some('.'),
        _ => None,
    })
}

#[derive(Copy, Clone, PartialEq)]
enum AppMode {
    Home,
    Browser,
    Stats,
    Games,
    Contacts,
    Calendar,
    Tasks,
    Messages,
    Calculator,
    Clock,
    Converter,
    Composer,
    Notes,
    Documents,
}

#[derive(Copy, Clone)]
enum EditorKind {
    Contact,
    Calendar,
    Task,
}

struct AppEditor {
    kind: EditorKind,
    fields: Vec<String>,
    active_field: usize,
}

struct ClickZone {
    rect: Rect,
    action: ClickAction,
}

#[derive(Clone)]
enum ClickAction {
    FocusUrl,
    OpenUrl,
    Function(usize),
    ToggleTheme,
    ToggleImages,
    SetTextScale(u32),
    ToggleClockMode,
    CycleClockZone,
    BeginClockInput,
    SaveClockInput,
    OpenImage(String),
    SwitchMode(AppMode),
    SwitchTab(usize),
    CloseTab(usize),
    NewTab,
    SelectGame(GameId),
    NavigateHref(String),
    DownloadSave,
    DownloadOpen,
    DownloadCancel,
    AddRecord(EditorKind),
    AdvanceEditor,
    CancelEditor,
    DeleteRecord,
    SelectRecord(usize),
    ToggleTask(usize),
    Calculate,
    Convert,
    PlayComposer,
    SelectFile(usize),
    OpenSelectedFile,
    ToggleCalendarTasks,
    RefreshFiles,
}

struct ProxyProcess {
    child: Option<Child>,
}

#[derive(Clone)]
struct HistoryEntry {
    url: String,
    scroll_y: i32,
}

#[derive(Clone)]
struct BrowserTab {
    url_input: String,
    current_url: String,
    history: Vec<HistoryEntry>,
    page_nodes: Option<Vec<DocNode>>,
    status_text: String,
    rendered_html: String,
    scroll_y: i32,
    max_scroll: i32,
}

struct DownloadDialog {
    filename: String,
    content_type: String,
    bytes: Vec<u8>,
}

impl ProxyProcess {
    fn start_if_needed() -> Self {
        if TcpStream::connect(PROXY_ADDR).is_ok() {
            return Self { child: None };
        }
        let candidates = [
            PathBuf::from("./grst-proxy"),
            PathBuf::from("./proxy/grst-proxy"),
            PathBuf::from("/tmp/grst-proxy"),
        ];
        for bin in candidates {
            if bin.is_file() {
                if let Ok(child) = Command::new(&bin)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    for _ in 0..20 {
                        if TcpStream::connect(PROXY_ADDR).is_ok() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(40));
                    }
                    return Self { child: Some(child) };
                }
            }
        }
        Self { child: None }
    }
}

impl Drop for ProxyProcess {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn normalize_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "https://onet.pl".to_string();
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

fn unique_download_path(directory: &Path, filename: &str) -> PathBuf {
    let original = directory.join(filename);
    if !original.exists() {
        return original;
    }

    let path = Path::new(filename);
    let stem = path
        .file_stem()
        .and_then(|part| part.to_str())
        .unwrap_or("download");
    let extension = path.extension().and_then(|part| part.to_str());
    for suffix in 1.. {
        let candidate_name = match extension {
            Some(ext) => format!("{stem} ({suffix}).{ext}"),
            None => format!("{stem} ({suffix})"),
        };
        let candidate = directory.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn format_number(value: f64) -> String {
    format!("{value:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn melody_wav(notes: &str) -> Vec<u8> {
    const SAMPLE_RATE: u32 = 22_050;
    const FRAMES_PER_NOTE: usize = 3_969;
    let frequencies = notes
        .chars()
        .take(32)
        .filter_map(|note| match note.to_ascii_uppercase() {
            'C' => Some(261.63),
            'D' => Some(293.66),
            'E' => Some(329.63),
            'F' => Some(349.23),
            'G' => Some(392.0),
            'A' => Some(440.0),
            'B' => Some(493.88),
            _ => None,
        })
        .collect::<Vec<_>>();
    if frequencies.is_empty() {
        return Vec::new();
    }

    let mut samples = Vec::with_capacity(frequencies.len() * FRAMES_PER_NOTE * 2);
    for frequency in frequencies {
        for frame in 0..FRAMES_PER_NOTE {
            let phase = std::f64::consts::TAU * frequency * frame as f64 / SAMPLE_RATE as f64;
            let envelope = (frame.min(FRAMES_PER_NOTE - frame) as f64 / 256.0).min(1.0);
            let sample = (phase.sin() * 7_000.0 * envelope) as i16;
            samples.extend_from_slice(&sample.to_le_bytes());
        }
    }

    let data_size = samples.len() as u32;
    let mut wav = Vec::with_capacity(44 + samples.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_size).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());
    wav.extend_from_slice(&samples);
    wav
}

#[derive(Clone)]
struct FileManagerEntry {
    label: String,
    path: PathBuf,
    is_dir: bool,
}

struct UndoState {
    mode: AppMode,
    editor_field: Option<usize>,
    previous_text: String,
}

struct PendingPaste {
    mode: AppMode,
    editor_field: Option<usize>,
    base_text: String,
    previous_text: String,
}

struct AppState {
    mode: AppMode,
    theme: String,
    load_images: bool,
    text_scale_percent: u32,
    clock: ClockSettings,
    image_viewer: Option<String>,
    url_input: String,
    current_url: String,
    history: Vec<HistoryEntry>,
    page_nodes: Option<Vec<DocNode>>,
    url_focused: bool,
    status_text: String,
    rendered_html: String,
    scroll_y: i32,
    max_scroll: i32,
    tabs: Vec<BrowserTab>,
    active_tab: usize,
    download_dialog: Option<DownloadDialog>,
    games: RetroGamesSuite,
    organizer_path: Option<PathBuf>,
    organizer: Organizer,
    organizer_error: Option<String>,
    editor: Option<AppEditor>,
    selected_record: Option<usize>,
    list_start: usize,
    calculator_input: String,
    calculator_result: String,
    converter_input: String,
    converter_result: String,
    composer_notes: String,
    file_manager_entries: Vec<FileManagerEntry>,
    file_manager_dir: Option<PathBuf>,
    selected_file: Option<usize>,
    document_start: usize,
    notes_path: Option<PathBuf>,
    notes_text: String,
    notes_error: Option<String>,
    notes_scroll: usize,
    browser_text: String,
    browser_text_zones: Vec<RenderedTextZone>,
    selection_anchor: Option<usize>,
    selection_focus: Option<usize>,
    mouse_down: Option<(i32, i32, u32)>,
    mouse_dragging: bool,
    undo_state: Option<UndoState>,
    pending_paste: Option<PendingPaste>,
    clicks: Vec<ClickZone>,
}

impl AppState {
    fn new(start_url: Option<String>) -> Self {
        let home_page = start_url.is_none();
        let initial_url = start_url.unwrap_or_else(|| "https://onet.pl".to_string());
        let (organizer_path, organizer, organizer_error) = match organizer_path() {
            Ok(path) => match Organizer::load(&path) {
                Ok(organizer) => (Some(path), organizer, None),
                Err(error) => (Some(path), Organizer::default(), Some(error)),
            },
            Err(error) => (None, Organizer::default(), Some(error)),
        };
        let legacy_notes_path = organizer_path
            .as_ref()
            .map(|path| path.with_file_name("notes.txt"));
        let notes_path = documents_directory().join("GRST-notatki.txt");
        let (notes_text, notes_error) = match fs::read_to_string(&notes_path) {
            Ok(text) => (text, None),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match legacy_notes_path.as_ref().map(fs::read_to_string) {
                    Some(Ok(text)) => (text, None),
                    Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => {
                        (String::new(), Some(error.to_string()))
                    }
                    _ => (String::new(), None),
                }
            }
            Err(error) => (String::new(), Some(error.to_string())),
        };
        let clock_path = organizer_path
            .as_ref()
            .map(|path| path.with_file_name("clock.conf"));
        let clock = ClockSettings::load(clock_path);
        let mut st = Self {
            mode: if home_page {
                AppMode::Home
            } else {
                AppMode::Browser
            },
            theme: "n9000".to_string(),
            load_images: false,
            text_scale_percent: 100,
            clock,
            image_viewer: None,
            url_input: if home_page {
                String::new()
            } else {
                initial_url.clone()
            },
            current_url: initial_url.clone(),
            history: Vec::new(),
            page_nodes: None,
            url_focused: false,
            status_text: if home_page {
                "PULPIT GRST".to_string()
            } else {
                "GOTOWY".to_string()
            },
            rendered_html: String::new(),
            scroll_y: 0,
            max_scroll: 0,
            tabs: Vec::new(),
            active_tab: 0,
            download_dialog: None,
            games: RetroGamesSuite::new(),
            organizer_path,
            organizer,
            organizer_error,
            editor: None,
            selected_record: None,
            list_start: 0,
            calculator_input: String::new(),
            calculator_result: String::new(),
            converter_input: String::new(),
            converter_result: String::new(),
            composer_notes: String::new(),
            file_manager_entries: Vec::new(),
            file_manager_dir: None,
            selected_file: None,
            document_start: 0,
            notes_path: Some(notes_path),
            notes_text,
            notes_error,
            notes_scroll: 0,
            browser_text: String::new(),
            browser_text_zones: Vec::new(),
            selection_anchor: None,
            selection_focus: None,
            mouse_down: None,
            mouse_dragging: false,
            undo_state: None,
            pending_paste: None,
            clicks: Vec::new(),
        };
        let initial_tab = st.snapshot_active_tab();
        st.tabs.push(initial_tab);
        if !home_page {
            st.fetch_page(&initial_url, false);
        }
        st
    }

    fn snapshot_active_tab(&self) -> BrowserTab {
        BrowserTab {
            url_input: self.url_input.clone(),
            current_url: self.current_url.clone(),
            history: self.history.clone(),
            page_nodes: self.page_nodes.clone(),
            status_text: self.status_text.clone(),
            rendered_html: self.rendered_html.clone(),
            scroll_y: self.scroll_y,
            max_scroll: self.max_scroll,
        }
    }

    fn sync_active_tab(&mut self) {
        if self.active_tab < self.tabs.len() {
            self.tabs[self.active_tab] = self.snapshot_active_tab();
        }
    }

    fn restore_tab(&mut self, tab: BrowserTab) {
        self.url_input = tab.url_input;
        self.current_url = tab.current_url;
        self.history = tab.history;
        self.page_nodes = tab.page_nodes;
        self.status_text = tab.status_text;
        self.rendered_html = tab.rendered_html;
        self.scroll_y = tab.scroll_y;
        self.max_scroll = tab.max_scroll;
        self.mode = AppMode::Browser;
        self.image_viewer = None;
        self.selection_anchor = None;
        self.selection_focus = None;
        self.browser_text_zones.clear();
    }

    fn switch_tab(&mut self, index: usize) {
        if index >= self.tabs.len() || index == self.active_tab {
            return;
        }
        self.sync_active_tab();
        self.active_tab = index;
        self.restore_tab(self.tabs[index].clone());
    }

    fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 || index >= self.tabs.len() {
            return;
        }
        self.sync_active_tab();
        self.tabs.remove(index);
        if index < self.active_tab {
            self.active_tab -= 1;
        } else if index == self.active_tab {
            self.active_tab = index.min(self.tabs.len() - 1);
            self.restore_tab(self.tabs[self.active_tab].clone());
        }
    }

    fn open_blank_tab(&mut self) {
        self.sync_active_tab();
        let target = "https://onet.pl";
        self.url_input = target.to_string();
        self.current_url = target.to_string();
        self.history.clear();
        self.page_nodes = None;
        self.scroll_y = 0;
        self.max_scroll = 0;
        self.image_viewer = None;
        self.selection_anchor = None;
        self.selection_focus = None;
        self.status_text = "NOWA ZAKLADKA".to_string();
        self.rendered_html.clear();
        self.tabs.push(self.snapshot_active_tab());
        self.active_tab = self.tabs.len() - 1;
        self.mode = AppMode::Browser;
        self.fetch_page(target, false);
    }

    fn lcd_palette(&self) -> (u32, u32, u32) {
        if self.theme == "nokia" {
            (0x8EA896, 0x101C15, 0x7B9684)
        } else {
            (0xB5BEB9, 0x121715, 0x9DA7A1)
        }
    }

    fn fetch_page(&mut self, raw_url: &str, push_history: bool) {
        if raw_url.starts_with("file://") {
            if let Some(path) = local_path_from_url(raw_url) {
                self.open_local_path(&path);
            }
            return;
        }
        let target = normalize_url(raw_url);
        let q = format!("/fetch?url={}&raw=1", url_encode(&target));
        let response = proxy_get(PROXY_ADDR, &q);
        if let Ok((200, headers, body)) = &response {
            if headers.get("x-grst-download").map(String::as_str) == Some("1") {
                self.download_dialog = Some(DownloadDialog {
                    filename: headers
                        .get("x-grst-filename")
                        .map(|name| url_decode(name))
                        .unwrap_or_else(|| "download".to_string()),
                    content_type: headers.get("content-type").cloned().unwrap_or_default(),
                    bytes: body.clone(),
                });
                return;
            }
        }

        if push_history && self.current_url != target {
            self.history.push(HistoryEntry {
                url: self.current_url.clone(),
                scroll_y: self.scroll_y,
            });
        }
        self.current_url = target.clone();
        self.url_input = target.clone();
        self.scroll_y = 0;
        self.max_scroll = 0;
        self.image_viewer = None;
        self.selection_anchor = None;
        self.selection_focus = None;
        self.browser_text_zones.clear();
        self.mode = AppMode::Browser;

        let (status, nodes) = match response {
            Ok((200, _, body)) => {
                let txt = String::from_utf8_lossy(&body);
                let parsed = parse_grst_document(&txt);
                let img_mode = if self.load_images { "IMG:ON" } else { "IMG:OFF" };
                (
                    format!(
                        "CONNECTED | {:.1} KB | HTML RENDERER ({img_mode})",
                        body.len() as f64 / 1024.0
                    ),
                    parsed,
                )
            }
            Ok((code, _, body)) => (
                format!("HTTP ERROR {code}"),
                vec![DocNode::Text(String::from_utf8_lossy(&body).into_owned())],
            ),
            Err(e) => (
                "NO CARRIER (Brak proxy 127.0.0.1:8080)".to_string(),
                vec![
                    DocNode::Text(e),
                    DocNode::NewLine,
                    DocNode::Text(
                        "Uruchom lokalne proxy na porcie 8080 lub kliknij GAMES po prawej stronie ekranu."
                            .to_string(),
                    ),
                ],
            ),
        };

        self.status_text = status;
        self.page_nodes = Some(nodes.clone());
        self.rendered_html = build_geos_viewport_html(&PageViewModel {
            current_url: &self.current_url,
            prev_url: self.history.last().map(|entry| entry.url.as_str()),
            load_images: self.load_images,
            theme: &self.theme,
            status_line: &self.status_text,
            body: PageBody::Nodes(&nodes),
        });
    }

    fn refresh_stats(&mut self) {
        self.mode = AppMode::Stats;
        self.scroll_y = 0;
        self.max_scroll = 0;
        match proxy_get(PROXY_ADDR, "/stats") {
            Ok((200, _, body)) => {
                let json_txt = String::from_utf8_lossy(&body).into_owned();
                self.status_text = "DATA COUNTER | Statystyki HTML".to_string();
                self.rendered_html = build_geos_viewport_html(&PageViewModel {
                    current_url: &self.current_url,
                    prev_url: Some(&self.current_url),
                    load_images: self.load_images,
                    theme: &self.theme,
                    status_line: &self.status_text,
                    body: PageBody::StatsJson(&json_txt),
                });
            }
            _ => {
                let fallback = vec![DocNode::Text(
                    "Brak polaczenia z proxy /stats (127.0.0.1:8080).".to_string(),
                )];
                self.status_text = "STATS OFFLINE".to_string();
                self.rendered_html = build_geos_viewport_html(&PageViewModel {
                    current_url: &self.current_url,
                    prev_url: Some(&self.current_url),
                    load_images: self.load_images,
                    theme: &self.theme,
                    status_line: &self.status_text,
                    body: PageBody::Nodes(&fallback),
                });
            }
        }
    }

    fn go_back(&mut self) {
        if let Some(prev) = self.history.pop() {
            self.fetch_page(&prev.url, false);
            self.scroll_y = prev.scroll_y;
        } else if self.mode != AppMode::Home {
            self.switch_mode(AppMode::Home);
        }
    }

    fn save_pending_download(&mut self, open_after_save: bool) {
        let Some(download) = self.download_dialog.take() else {
            return;
        };
        let filename = Path::new(&download.filename)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty() && *name != "." && *name != "..")
            .unwrap_or("download")
            .replace(['/', '\\'], "_");
        let download_dir = env::var_os("XDG_DOWNLOAD_DIR")
            .map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads")))
            .unwrap_or_else(|| PathBuf::from("Downloads"));

        if let Err(err) = fs::create_dir_all(&download_dir) {
            self.status_text = format!("BLAD KATALOGU POBRAN: {err}");
            self.download_dialog = Some(download);
            return;
        }

        let path = unique_download_path(&download_dir, &filename);
        if let Err(err) = fs::write(&path, &download.bytes) {
            self.status_text = format!("BLAD ZAPISU PLIKU: {err}");
            self.download_dialog = Some(download);
            return;
        }

        self.status_text = format!("ZAPISANO: {}", path.display());
        if open_after_save {
            self.open_download_in_tab(&download, &path);
        }
    }

    fn open_download_in_tab(&mut self, _download: &DownloadDialog, path: &Path) {
        self.open_local_path(path);
    }

    fn switch_mode(&mut self, mode: AppMode) {
        self.url_focused = false;
        self.selected_record = None;
        self.list_start = 0;
        match mode {
            AppMode::Browser => {
                let url = self.current_url.clone();
                self.fetch_page(&url, false);
            }
            AppMode::Stats => self.refresh_stats(),
            AppMode::Documents => {
                self.mode = mode;
                self.file_manager_dir = None;
                self.refresh_documents();
            }
            _ => {
                self.mode = mode;
                self.status_text = match mode {
                    AppMode::Home => "PULPIT GRST".to_string(),
                    AppMode::Contacts => format!("KONTAKTY | {}", self.organizer.contacts.len()),
                    AppMode::Calendar => format!("KALENDARZ | {}", self.organizer.calendar.len()),
                    AppMode::Tasks => format!("ZADANIA | {}", self.organizer.tasks.len()),
                    AppMode::Messages => "WIADOMOSCI OFFLINE".to_string(),
                    AppMode::Calculator => "KALKULATOR".to_string(),
                    AppMode::Clock => {
                        if self.clock.automatic {
                            "ZEGAR".to_string()
                        } else {
                            "CZAS".to_string()
                        }
                    }
                    AppMode::Converter => "KONWERTER JEDNOSTEK".to_string(),
                    AppMode::Composer => "COMPOSER | C D E F G A B".to_string(),
                    AppMode::Notes => {
                        if let Some(error) = &self.notes_error {
                            format!("BLAD NOTATNIKA: {error}")
                        } else {
                            "NOTATNIK".to_string()
                        }
                    }
                    AppMode::Games => "GRY".to_string(),
                    AppMode::Stats | AppMode::Browser | AppMode::Documents => String::new(),
                };
                if mode == AppMode::Home {
                    self.url_input.clear();
                }
            }
        }
    }

    fn begin_editor(&mut self, kind: EditorKind) {
        if self.organizer_error.is_some() || self.organizer_path.is_none() {
            self.status_text = self
                .organizer_error
                .clone()
                .unwrap_or_else(|| "Brak katalogu danych".to_string());
            return;
        }
        let fields = match kind {
            EditorKind::Contact => vec![String::new(), String::new(), String::new()],
            EditorKind::Calendar => vec![String::new(), String::new(), String::new()],
            EditorKind::Task => vec![String::new()],
        };
        self.editor = Some(AppEditor {
            kind,
            fields,
            active_field: 0,
        });
        self.status_text = "WPROWADZ DANE | ENTER: DALEJ".to_string();
    }

    fn advance_editor(&mut self) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        if editor.active_field + 1 < editor.fields.len() {
            editor.active_field += 1;
        } else {
            self.save_editor();
        }
    }

    fn save_editor(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        if editor.fields.iter().all(|field| field.trim().is_empty()) {
            self.status_text = "WPROWADZ PRZYNAJMNIEJ JEDNA WARTOSC".to_string();
            return;
        }
        let mut updated = self.organizer.clone();
        match editor.kind {
            EditorKind::Contact => updated.contacts.push(Contact {
                name: editor.fields[0].trim().to_string(),
                phone: editor.fields[1].trim().to_string(),
                email: editor.fields[2].trim().to_string(),
            }),
            EditorKind::Calendar => updated.calendar.push(CalendarEntry {
                date: editor.fields[0].trim().to_string(),
                time: editor.fields[1].trim().to_string(),
                title: editor.fields[2].trim().to_string(),
            }),
            EditorKind::Task => updated.tasks.push(Task {
                done: false,
                title: editor.fields[0].trim().to_string(),
            }),
        }
        if let Some(path) = self.organizer_path.as_ref() {
            match updated.save(path) {
                Ok(()) => {
                    self.organizer = updated;
                    self.editor = None;
                    self.organizer_error = None;
                    self.status_text = "ZAPISANO".to_string();
                }
                Err(error) => self.status_text = error,
            }
        }
    }

    fn delete_selected_record(&mut self) {
        let Some(index) = self.selected_record else {
            self.status_text = "NAJPIERW WYBIERZ WPIS".to_string();
            return;
        };
        let mut updated = self.organizer.clone();
        let removed = match self.mode {
            AppMode::Contacts => (index < updated.contacts.len())
                .then(|| updated.contacts.remove(index))
                .is_some(),
            AppMode::Calendar => (index < updated.calendar.len())
                .then(|| updated.calendar.remove(index))
                .is_some(),
            AppMode::Tasks => (index < updated.tasks.len())
                .then(|| updated.tasks.remove(index))
                .is_some(),
            _ => false,
        };
        if !removed {
            self.status_text = "NIE ZNALEZIONO WPISU".to_string();
            return;
        }
        self.save_organizer_update(updated, "USUNIETO");
        self.selected_record = None;
    }

    fn toggle_task(&mut self, index: usize) {
        if index >= self.organizer.tasks.len() {
            return;
        }
        let mut updated = self.organizer.clone();
        updated.tasks[index].done = !updated.tasks[index].done;
        self.save_organizer_update(updated, "ZMIENIONO ZADANIE");
    }

    fn save_organizer_update(&mut self, updated: Organizer, success: &str) {
        let Some(path) = self.organizer_path.as_ref() else {
            self.status_text = "Brak katalogu danych".to_string();
            return;
        };
        match updated.save(path) {
            Ok(()) => {
                self.organizer = updated;
                self.organizer_error = None;
                self.status_text = success.to_string();
            }
            Err(error) => self.status_text = error,
        }
    }

    fn refresh_documents(&mut self) {
        let home = env::var_os("HOME").map(PathBuf::from);
        let download_dir = env::var_os("XDG_DOWNLOAD_DIR")
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|path| path.join("Downloads")))
            .unwrap_or_else(|| PathBuf::from("Downloads"));
        let documents_dir = documents_directory();
        let pictures_dir = env::var_os("XDG_PICTURES_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                home.as_ref().map(|path| {
                    let pictures = path.join("Pictures");
                    if pictures.exists() {
                        pictures
                    } else {
                        path.join("Obrazy")
                    }
                })
            })
            .unwrap_or_else(|| PathBuf::from("Pictures"));

        if self.file_manager_dir.is_none() {
            self.file_manager_entries = [
                home.map(|path| ("Dom", path)),
                Some(("Pobrane", download_dir)),
                Some(("Dokumenty", documents_dir)),
                Some(("Zdjęcia", pictures_dir)),
            ]
            .into_iter()
            .flatten()
            .map(|(label, path)| FileManagerEntry {
                label: label.to_string(),
                path,
                is_dir: true,
            })
            .collect();
            self.selected_file = None;
            self.document_start = 0;
            self.status_text = format!(
                "MENEDZER PLIKOW | {} FOLDEROW",
                self.file_manager_entries.len()
            );
            return;
        }

        let directory = self.file_manager_dir.clone().unwrap_or_default();
        let mut entries = Vec::new();
        match fs::read_dir(&directory) {
            Ok(directory_entries) => {
                let home_root = env::var_os("HOME").map(PathBuf::from);
                if let Some(parent) = directory.parent() {
                    let can_go_up = home_root
                        .as_ref()
                        .is_some_and(|home| directory != *home && parent.starts_with(home));
                    if can_go_up {
                        entries.push(FileManagerEntry {
                            label: "..".to_string(),
                            path: parent.to_path_buf(),
                            is_dir: true,
                        });
                    }
                }
                for entry in directory_entries {
                    match entry {
                        Ok(entry) => match entry.file_type() {
                            Ok(file_type) if file_type.is_dir() => entries.push(FileManagerEntry {
                                label: entry.file_name().to_string_lossy().into_owned(),
                                path: entry.path(),
                                is_dir: true,
                            }),
                            Ok(file_type) if file_type.is_file() => {
                                entries.push(FileManagerEntry {
                                    label: entry.file_name().to_string_lossy().into_owned(),
                                    path: entry.path(),
                                    is_dir: false,
                                })
                            }
                            Ok(_) => {}
                            Err(error) => {
                                self.status_text = format!("BLAD ODCZYTU WPISU: {error}");
                                return;
                            }
                        },
                        Err(error) => {
                            self.status_text = format!("BLAD ODCZYTU FOLDERU: {error}");
                            return;
                        }
                    }
                }
                let first_sortable = if entries.first().is_some_and(|entry| entry.label == "..") {
                    1
                } else {
                    0
                };
                entries[first_sortable..]
                    .sort_by_key(|entry| (!entry.is_dir, entry.label.to_ascii_lowercase()));
                self.status_text = format!(
                    "MENEDZER PLIKOW | {} | {} WPISOW",
                    directory.display(),
                    entries.len()
                );
            }
            Err(error) => {
                self.status_text =
                    format!("NIE MOZNA ODCZYC FOLDERU {}: {error}", directory.display());
            }
        }
        self.file_manager_entries = entries;
        self.selected_file = None;
        self.document_start = 0;
    }

    fn open_selected_file(&mut self) {
        let Some(index) = self.selected_file else {
            self.status_text = "WYBIERZ PLIK".to_string();
            return;
        };
        let Some(entry) = self.file_manager_entries.get(index).cloned() else {
            self.status_text = "NIE ZNALEZIONO PLIKU".to_string();
            return;
        };
        if entry.is_dir {
            self.file_manager_dir = Some(entry.path);
            self.refresh_documents();
            return;
        }

        self.open_local_path(&entry.path);
    }

    fn open_local_path(&mut self, path: &Path) {
        if path.is_dir() {
            self.mode = AppMode::Documents;
            self.file_manager_dir = Some(path.to_path_buf());
            self.refresh_documents();
            return;
        }
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match extension.as_str() {
            "html" | "htm" | "txt" => self.open_local_document(path, &extension),
            "avif" | "bmp" | "gif" | "heic" | "heif" | "ico" | "jpeg" | "jpg" | "png" | "svg"
            | "tif" | "tiff" | "webp" => self.open_local_image(path),
            _ => match Command::new("xdg-open").arg(path).spawn() {
                Ok(_) => self.status_text = format!("OTWIERANIE: {}", path.display()),
                Err(error) => self.status_text = format!("NIE MOZNA OTWORZYC PLIKU: {error}"),
            },
        }
    }

    fn open_local_document(&mut self, path: &Path, extension: &str) {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.status_text = format!("BLAD ODCZYTU PLIKU: {error}");
                return;
            }
        };
        if bytes.len() > 2 * 1024 * 1024 {
            self.status_text = "PLIK JEST WIEKSZY NIZ 2 MB".to_string();
            return;
        }
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => {
                self.status_text = format!("PLIK NIE JEST TEKSTEM UTF-8: {error}");
                return;
            }
        };
        if extension == "txt" {
            let file_url = local_file_url(path);
            let status = format!("OTWARTO: {}", path.display());
            let theme = self.theme.clone();
            let mut nodes = Vec::new();
            for (index, line) in text.lines().enumerate() {
                if index > 0 {
                    nodes.push(DocNode::NewLine);
                }
                nodes.push(DocNode::Text(line.to_string()));
            }
            self.open_file_in_browser(path, |_| {
                (
                    build_geos_viewport_html(&PageViewModel {
                        current_url: &file_url,
                        prev_url: None,
                        load_images: false,
                        theme: &theme,
                        status_line: &status,
                        body: PageBody::Nodes(&nodes),
                    }),
                    status.clone(),
                )
            });
        } else {
            self.open_file_in_browser(path, |status| (text, status.to_string()));
        }
    }

    fn open_local_image(&mut self, path: &Path) {
        self.load_images = true;
        let file_url = local_file_url(path);
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Obraz");
        let nodes = vec![DocNode::Image {
            num: 1,
            alt: filename.to_string(),
            url: file_url.clone(),
        }];
        let status = format!("PODGLAD OBRAZU: {filename}");
        self.open_file_in_browser(path, |_| {
            (
                build_geos_viewport_html(&PageViewModel {
                    current_url: &file_url,
                    prev_url: None,
                    load_images: true,
                    theme: "grst",
                    status_line: &status,
                    body: PageBody::Nodes(&nodes),
                }),
                status.clone(),
            )
        });
    }

    fn open_file_in_browser<F>(&mut self, path: &Path, render: F)
    where
        F: FnOnce(&str) -> (String, String),
    {
        self.sync_active_tab();
        let file_url = local_file_url(path);
        self.current_url = file_url.clone();
        self.url_input = file_url;
        self.history.clear();
        self.page_nodes = None;
        self.scroll_y = 0;
        self.max_scroll = 0;
        self.image_viewer = None;
        self.selection_anchor = None;
        self.selection_focus = None;
        self.browser_text_zones.clear();
        self.mode = AppMode::Browser;
        let status = format!("OTWARTO: {}", path.display());
        (self.rendered_html, self.status_text) = render(&status);
        self.tabs.push(self.snapshot_active_tab());
        self.active_tab = self.tabs.len() - 1;
    }

    fn run_calculator(&mut self) {
        self.calculator_result = match calculate(&self.calculator_input) {
            Ok(value) => format_number(value),
            Err(error) => format!("BLAD: {error}"),
        };
    }

    fn run_converter(&mut self) {
        let fields: Vec<&str> = self.converter_input.split_whitespace().collect();
        if fields.len() != 3 {
            self.converter_result = "FORMAT: wartosc jednostka_z jednostka_na".to_string();
            return;
        }
        let value = fields[0].replace(',', ".").parse::<f64>();
        self.converter_result = match value {
            Ok(value) => match convert_units(value, fields[1], fields[2]) {
                Ok(result) => format!("{} {}", format_number(result), fields[2]),
                Err(error) => format!("BLAD: {error}"),
            },
            Err(_) => "BLAD: nieprawidlowa wartosc".to_string(),
        };
    }

    fn play_composer(&mut self) {
        let mut wav = melody_wav(&self.composer_notes);
        if wav.is_empty() {
            self.status_text = "DODAJ NUTY: C D E F G A B".to_string();
            return;
        }
        let mut player = match Command::new("aplay")
            .arg("-q")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(player) => player,
            Err(error) => {
                self.status_text = format!("BRAK ODTWARZACZA APLAY: {error}");
                return;
            }
        };
        let write_result = player
            .stdin
            .take()
            .ok_or_else(|| "Brak wejścia odtwarzacza".to_string())
            .and_then(|mut input| {
                input
                    .write_all(&wav)
                    .map_err(|error| format!("Błąd wysyłania melodii: {error}"))
            });
        wav.clear();
        if let Err(error) = write_result {
            self.status_text = error;
            return;
        }
        match player.wait() {
            Ok(status) if status.success() => self.status_text = "MELODIA ODTWORZONA".to_string(),
            Ok(status) => self.status_text = format!("ODTWARZACZ ZAKONCZYL: {status}"),
            Err(error) => self.status_text = format!("BLAD ODTWARZANIA: {error}"),
        }
    }

    fn handle_href(&mut self, href: &str) {
        if let Some((_, query_str)) = href.split_once('?') {
            let params = parse_query_params(query_str);
            if let Some(target_url) = params.get("url") {
                self.open_link_target(target_url);
                return;
            }
        }
        self.open_link_target(href);
    }

    fn open_link_target(&mut self, href: &str) {
        if href.starts_with("http://") || href.starts_with("https://") {
            self.fetch_page(href, true);
            return;
        }
        let file_target = href.split(['?', '#']).next().unwrap_or("");
        if file_target.is_empty() {
            return;
        }
        if let Some(path) = local_path_from_url(file_target) {
            self.open_local_path(&path);
        } else if self.current_url.starts_with("file://") {
            let current_path = local_path_from_url(&self.current_url);
            if let Some(parent) = current_path.as_deref().and_then(Path::parent) {
                let target = parent.join(file_target);
                self.open_local_path(&target);
            }
        }
    }

    fn handle_click(&mut self, x: i32, y: i32, button: u32) {
        if self.image_viewer.is_some() {
            self.image_viewer = None;
            return;
        }
        if button == 4 {
            self.scroll_y = (self.scroll_y - 36).clamp(0, self.max_scroll);
            return;
        }
        if button == 5 {
            self.scroll_y = (self.scroll_y + 36).clamp(0, self.max_scroll);
            return;
        }

        let zones = std::mem::take(&mut self.clicks);
        for z in zones {
            if z.rect.contains(x, y) {
                match z.action {
                    ClickAction::FocusUrl => {
                        self.url_focused = true;
                        self.mode = AppMode::Browser;
                    }
                    ClickAction::OpenUrl => {
                        self.url_focused = false;
                        let u = self.url_input.clone();
                        self.fetch_page(&u, true);
                    }
                    ClickAction::Function(index) => self.handle_function_key(index),
                    ClickAction::ToggleTheme => {
                        self.theme = if self.theme == "n9000" {
                            "nokia".to_string()
                        } else {
                            "n9000".to_string()
                        };
                    }
                    ClickAction::ToggleImages => {
                        self.load_images = !self.load_images;
                        if self.mode == AppMode::Browser {
                            if let Some(nodes) = self.page_nodes.clone() {
                                let image_status = if self.load_images {
                                    "IMG:ON"
                                } else {
                                    "IMG:OFF"
                                };
                                self.status_text = self
                                    .status_text
                                    .replace("IMG:ON", image_status)
                                    .replace("IMG:OFF", image_status);
                                self.rendered_html = build_geos_viewport_html(&PageViewModel {
                                    current_url: &self.current_url,
                                    prev_url: self.history.last().map(|entry| entry.url.as_str()),
                                    load_images: self.load_images,
                                    theme: &self.theme,
                                    status_line: &self.status_text,
                                    body: PageBody::Nodes(&nodes),
                                });
                            } else {
                                let u = self.current_url.clone();
                                self.fetch_page(&u, false);
                            }
                        } else if self.mode == AppMode::Stats {
                            self.refresh_stats();
                        }
                    }
                    ClickAction::SetTextScale(percent) => {
                        self.text_scale_percent = percent.clamp(100, 140);
                        self.scroll_y = 0;
                        self.max_scroll = 0;
                        self.status_text = format!("ROZMIAR TEKSTU: {}%", self.text_scale_percent);
                    }
                    ClickAction::ToggleClockMode => self.toggle_clock_mode(),
                    ClickAction::CycleClockZone => self.cycle_clock_zone(),
                    ClickAction::BeginClockInput => self.begin_clock_input(),
                    ClickAction::SaveClockInput => self.submit_clock_input(),
                    ClickAction::OpenImage(src) => {
                        let resolved = if src.starts_with("http://")
                            || src.starts_with("https://")
                            || src.starts_with("data:")
                            || src.starts_with("file://")
                        {
                            src
                        } else if let Some(base) = local_path_from_url(&self.current_url)
                            .and_then(|path| path.parent().map(Path::to_path_buf))
                        {
                            local_file_url(&base.join(src))
                        } else {
                            src
                        };
                        self.image_viewer = Some(resolved);
                        self.selection_anchor = None;
                        self.selection_focus = None;
                    }
                    ClickAction::SwitchMode(mode) => self.switch_mode(mode),
                    ClickAction::SwitchTab(index) => {
                        self.switch_tab(index);
                    }
                    ClickAction::CloseTab(index) => {
                        self.close_tab(index);
                    }
                    ClickAction::NewTab => {
                        self.open_blank_tab();
                    }
                    ClickAction::SelectGame(gid) => {
                        self.url_focused = false;
                        self.mode = AppMode::Games;
                        self.games.select_game(gid);
                    }
                    ClickAction::NavigateHref(href) => {
                        self.url_focused = false;
                        self.handle_href(&href);
                    }
                    ClickAction::DownloadSave => self.save_pending_download(false),
                    ClickAction::DownloadOpen => self.save_pending_download(true),
                    ClickAction::DownloadCancel => self.download_dialog = None,
                    ClickAction::AddRecord(kind) => self.begin_editor(kind),
                    ClickAction::AdvanceEditor => self.advance_editor(),
                    ClickAction::CancelEditor => self.editor = None,
                    ClickAction::DeleteRecord => self.delete_selected_record(),
                    ClickAction::SelectRecord(index) => self.selected_record = Some(index),
                    ClickAction::ToggleTask(index) => {
                        self.selected_record = Some(index);
                        self.toggle_task(index);
                    }
                    ClickAction::Calculate => self.run_calculator(),
                    ClickAction::Convert => self.run_converter(),
                    ClickAction::PlayComposer => self.play_composer(),
                    ClickAction::SelectFile(index) => self.selected_file = Some(index),
                    ClickAction::OpenSelectedFile => self.open_selected_file(),
                    ClickAction::ToggleCalendarTasks => {
                        self.mode = if self.mode == AppMode::Tasks {
                            AppMode::Calendar
                        } else {
                            AppMode::Tasks
                        };
                        self.status_text = if self.mode == AppMode::Tasks {
                            format!("ZADANIA | {}", self.organizer.tasks.len())
                        } else {
                            format!("KALENDARZ | {}", self.organizer.calendar.len())
                        };
                        self.selected_record = None;
                        self.list_start = 0;
                    }
                    ClickAction::RefreshFiles => self.refresh_documents(),
                }
                break;
            }
        }
    }

    fn current_editable_text(&self) -> Option<(Option<usize>, String)> {
        if let Some(editor) = &self.editor {
            return editor
                .fields
                .get(editor.active_field)
                .map(|text| (Some(editor.active_field), text.clone()));
        }
        match self.mode {
            AppMode::Browser if self.url_focused => Some((None, self.url_input.clone())),
            AppMode::Calculator => Some((None, self.calculator_input.clone())),
            AppMode::Converter => Some((None, self.converter_input.clone())),
            AppMode::Composer => Some((None, self.composer_notes.clone())),
            AppMode::Notes => Some((None, self.notes_text.clone())),
            _ => None,
        }
    }

    fn set_editable_text(&mut self, field: Option<usize>, text: String) {
        if let Some(editor) = &mut self.editor {
            if let Some(field) = field {
                if let Some(current) = editor.fields.get_mut(field) {
                    *current = text;
                }
            }
            return;
        }
        match self.mode {
            AppMode::Browser => self.url_input = text,
            AppMode::Calculator => self.calculator_input = text,
            AppMode::Converter => self.converter_input = text,
            AppMode::Composer => self.composer_notes = text,
            AppMode::Notes => {
                self.notes_text = text;
                self.notes_scroll = self.notes_text.lines().count().saturating_sub(9);
                self.save_notes();
            }
            _ => {}
        }
    }

    fn remember_undo(&mut self) {
        if let Some((editor_field, previous_text)) = self.current_editable_text() {
            self.undo_state = Some(UndoState {
                mode: self.mode,
                editor_field,
                previous_text,
            });
        }
    }

    fn save_notes(&mut self) {
        let Some(path) = self.notes_path.as_ref() else {
            self.notes_error = Some("Brak katalogu danych".to_string());
            self.status_text = "NIE MOZNA ZAPISAC NOTATKI".to_string();
            return;
        };
        match write_file_atomically(path, self.notes_text.as_bytes()) {
            Ok(()) => {
                self.notes_error = None;
                self.status_text = format!("ZAPISANO: {}", path.display());
            }
            Err(error) => {
                self.notes_error = Some(error.to_string());
                self.status_text = format!("BLAD ZAPISU NOTATKI: {error}");
            }
        }
    }

    fn save_clock_settings(&mut self) {
        self.clock.save();
        self.clock.refresh_display();
        self.status_text = if let Some(error) = &self.clock.error {
            format!("BLAD ZEGARA: {error}")
        } else {
            "USTAWIENIA ZEGARA ZAPISANE".to_string()
        };
    }

    fn toggle_clock_mode(&mut self) {
        if self.clock.automatic {
            let now = system_epoch_seconds();
            self.clock.manual_epoch = now;
            self.clock.saved_system_epoch = now;
            self.clock.automatic = false;
        } else {
            self.clock.automatic = true;
        }
        self.save_clock_settings();
    }

    fn cycle_clock_zone(&mut self) {
        if self.clock.automatic {
            let now = system_epoch_seconds();
            self.clock.manual_epoch = now;
            self.clock.saved_system_epoch = now;
            self.clock.automatic = false;
        }
        let current = CLOCK_ZONES
            .iter()
            .position(|(_, zone)| *zone == self.clock.timezone)
            .unwrap_or(0);
        self.clock.timezone = CLOCK_ZONES[(current + 1) % CLOCK_ZONES.len()].1.to_string();
        self.save_clock_settings();
    }

    fn begin_clock_input(&mut self) {
        let timezone = self.clock.active_timezone();
        match date_output(self.clock.timestamp(), timezone, "%Y-%m-%d %H:%M") {
            Ok(value) => {
                self.clock.input = Some(value);
                self.status_text = "WPISZ YYYY-MM-DD HH:MM I ZATWIERDZ ENTEREM".to_string();
            }
            Err(error) => {
                self.clock.error = Some(error.clone());
                self.status_text = format!("BLAD ZEGARA: {error}");
            }
        }
    }

    fn submit_clock_input(&mut self) {
        let Some(input) = self.clock.input.clone() else {
            return;
        };
        let timezone = self.clock.active_timezone();
        let mut command = Command::new("date");
        command.arg("-d").arg(&input).arg("+%s");
        if let Some(timezone) = timezone.filter(|timezone| !timezone.is_empty()) {
            command.env("TZ", timezone);
        }
        let parsed = command.output().and_then(|output| {
            if !output.status.success() {
                return Err(std::io::Error::other("nieprawidłowa data lub godzina"));
            }
            String::from_utf8(output.stdout)
                .map_err(|error| std::io::Error::other(error.to_string()))?
                .trim()
                .parse::<i64>()
                .map_err(|error| std::io::Error::other(error.to_string()))
        });
        match parsed {
            Ok(epoch) => {
                self.clock.input = None;
                self.clock.automatic = false;
                self.clock.manual_epoch = epoch;
                self.clock.saved_system_epoch = system_epoch_seconds();
                self.save_clock_settings();
            }
            Err(error) => {
                self.clock.error = Some(format!("Nieprawidłowa data i godzina: {error}"));
                self.status_text = format!("BLAD USTAWIENIA CZASU: {error}");
            }
        }
    }

    fn browser_selection(&self) -> Option<(usize, usize)> {
        let anchor = self.selection_anchor?;
        let focus = self.selection_focus?;
        let (start, end) = if anchor <= focus {
            (anchor, focus.saturating_add(1))
        } else {
            (focus, anchor.saturating_add(1))
        };
        (start < end).then_some((start, end))
    }

    fn text_index_at(&self, x: i32, y: i32) -> Option<usize> {
        let zone = self
            .browser_text_zones
            .iter()
            .find(|zone| zone.rect.contains(x, y))?;
        let width = (9 * self.text_scale_percent).div_ceil(100) as i32;
        let character_count = zone.end.saturating_sub(zone.start);
        if character_count == 0 {
            return None;
        }
        let offset = ((x - zone.rect.x).max(0) / width.max(1)) as usize;
        Some(zone.start + offset.min(character_count - 1))
    }

    fn begin_mouse_action(&mut self, x: i32, y: i32, button: u32) {
        if button == 4 || button == 5 {
            self.handle_click(x, y, button);
            return;
        }
        self.mouse_down = Some((x, y, button));
        self.mouse_dragging = false;
        self.selection_anchor = if button == 1 && self.mode == AppMode::Browser {
            self.text_index_at(x, y)
        } else {
            None
        };
        self.selection_focus = None;
    }

    fn move_mouse_action(&mut self, x: i32, y: i32, left_button_down: bool) -> bool {
        let Some((start_x, start_y, 1)) = self.mouse_down else {
            return false;
        };
        if !left_button_down || self.mode != AppMode::Browser || self.selection_anchor.is_none() {
            return false;
        }
        let mut changed = false;
        if (x - start_x).abs() + (y - start_y).abs() >= 4 {
            changed = !self.mouse_dragging;
            self.mouse_dragging = true;
        }
        if self.mouse_dragging {
            if let Some(index) = self.text_index_at(x, y) {
                if self.selection_focus != Some(index) {
                    self.selection_focus = Some(index);
                    changed = true;
                }
            }
        }
        changed
    }

    fn end_mouse_action(&mut self, x: i32, y: i32, button: u32) {
        let Some((start_x, start_y, started_button)) = self.mouse_down.take() else {
            return;
        };
        if button != started_button {
            return;
        }
        if self.mouse_dragging {
            if let Some(index) = self.text_index_at(x, y) {
                self.selection_focus = Some(index);
            }
        } else {
            self.selection_anchor = None;
            self.selection_focus = None;
            self.handle_click(start_x, start_y, button);
        }
        self.mouse_dragging = false;
    }

    fn finish_clipboard_paste(&mut self, result: Result<String, String>) {
        let Some(pending) = self.pending_paste.take() else {
            return;
        };
        let pasted = match result {
            Ok(pasted) => pasted,
            Err(error) => {
                self.status_text = format!("BLAD SCHOWKA: {error}");
                return;
            }
        };
        let current_field = self.current_editable_text().map(|(field, _)| field);
        if self.mode != pending.mode || current_field != Some(pending.editor_field) {
            self.status_text = "WKLEJANIE ANULOWANE: ZMIENIONO POLE".to_string();
            return;
        }
        self.undo_state = Some(UndoState {
            mode: pending.mode,
            editor_field: pending.editor_field,
            previous_text: pending.previous_text,
        });
        let mut text = pending.base_text;
        text.push_str(&pasted);
        let limit = if pending.editor_field.is_some() {
            80
        } else {
            match pending.mode {
                AppMode::Browser => 4096,
                AppMode::Calculator | AppMode::Converter => 64,
                AppMode::Composer => 32,
                AppMode::Notes => 16_384,
                _ => 0,
            }
        };
        truncate_chars(&mut text, limit);
        self.set_editable_text(pending.editor_field, text);
        if self.mode != AppMode::Notes || self.notes_error.is_none() {
            self.status_text = "WKLEJONO ZE SCHOWKA".to_string();
        }
    }

    fn handle_clipboard_shortcut(&mut self, key: char, window: &mut NativeWindow) -> bool {
        match key {
            'c' => {
                let selected_text = self.browser_selection().map(|(start, end)| {
                    self.browser_text
                        .chars()
                        .skip(start)
                        .take(end - start)
                        .collect::<String>()
                });
                let text = selected_text
                    .or_else(|| self.current_editable_text().map(|(_, text)| text))
                    .or_else(|| (self.mode == AppMode::Browser).then(|| self.url_input.clone()));
                if let Some(text) = text {
                    self.status_text = match window.set_clipboard(&text) {
                        Ok(()) => "SCHOWEK: SKOPIOWANO".to_string(),
                        Err(error) => format!("BLAD SCHOWKA: {error}"),
                    };
                }
                true
            }
            'x' => {
                let Some((field, text)) = self.current_editable_text() else {
                    return false;
                };
                match window.set_clipboard(&text) {
                    Ok(()) => {
                        self.remember_undo();
                        self.set_editable_text(field, String::new());
                        if self.mode != AppMode::Notes || self.notes_error.is_none() {
                            self.status_text = "SCHOWEK: WYCIETO".to_string();
                        }
                    }
                    Err(error) => self.status_text = format!("BLAD SCHOWKA: {error}"),
                }
                true
            }
            'v' => {
                let replace_address = self.mode == AppMode::Browser && !self.url_focused;
                let (editor_field, previous_text) = if replace_address {
                    (None, self.url_input.clone())
                } else if let Some((field, text)) = self.current_editable_text() {
                    (field, text)
                } else {
                    return false;
                };
                if replace_address {
                    self.url_focused = true;
                }
                let base_text = if replace_address {
                    String::new()
                } else {
                    previous_text.clone()
                };
                match window.request_clipboard() {
                    Ok(()) => {
                        self.pending_paste = Some(PendingPaste {
                            mode: self.mode,
                            editor_field,
                            base_text,
                            previous_text,
                        });
                        self.status_text = "ODCZYT SCHOWKA...".to_string();
                    }
                    Err(error) => self.status_text = format!("BLAD SCHOWKA: {error}"),
                }
                true
            }
            'z' => {
                let editor_field = self.current_editable_text().map(|(field, _)| field);
                if let Some(undo) = self.undo_state.take() {
                    if undo.mode == self.mode && Some(undo.editor_field) == editor_field {
                        self.set_editable_text(undo.editor_field, undo.previous_text);
                        if self.mode != AppMode::Notes || self.notes_error.is_none() {
                            self.status_text = "COFNIETO ZMIANE".to_string();
                        }
                    } else {
                        self.undo_state = Some(undo);
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn move_selection(&mut self, movement: isize) {
        if self.mode == AppMode::Browser || self.mode == AppMode::Stats {
            self.scroll_y = (self.scroll_y + movement as i32 * 18).clamp(0, self.max_scroll);
            return;
        }
        if self.mode == AppMode::Notes {
            let max_scroll = self.notes_text.lines().count().saturating_sub(9);
            self.notes_scroll = if movement > 0 {
                self.notes_scroll
                    .saturating_add(movement as usize)
                    .min(max_scroll)
            } else {
                self.notes_scroll.saturating_sub((-movement) as usize)
            };
            return;
        }
        let count = match self.mode {
            AppMode::Contacts => self.organizer.contacts.len(),
            AppMode::Calendar => self.organizer.calendar.len(),
            AppMode::Tasks => self.organizer.tasks.len(),
            AppMode::Documents => self.file_manager_entries.len(),
            _ => 0,
        };
        if count == 0 {
            return;
        }
        let selected = if self.mode == AppMode::Documents {
            self.selected_file
        } else {
            self.selected_record
        };
        let next = match selected {
            Some(current) if movement > 0 => {
                current.saturating_add(movement as usize).min(count - 1)
            }
            Some(current) => current.saturating_sub((-movement) as usize),
            None if movement > 0 => 0,
            None => count - 1,
        };
        if self.mode == AppMode::Documents {
            self.selected_file = Some(next);
            if next < self.document_start {
                self.document_start = next;
            } else if next >= self.document_start + 10 {
                self.document_start = next + 1 - 10;
            }
        } else {
            self.selected_record = Some(next);
            if next < self.list_start {
                self.list_start = next;
            } else if next >= self.list_start + 9 {
                self.list_start = next + 1 - 9;
            }
        }
    }

    fn handle_function_key(&mut self, index: usize) {
        match index {
            0 => match self.mode {
                AppMode::Browser if self.url_focused => {
                    self.url_focused = false;
                    let url = self.url_input.clone();
                    self.fetch_page(&url, true);
                }
                AppMode::Browser => self.switch_mode(AppMode::Home),
                AppMode::Calculator => self.run_calculator(),
                AppMode::Converter => self.run_converter(),
                AppMode::Composer => self.play_composer(),
                AppMode::Notes => self.save_notes(),
                AppMode::Documents => self.open_selected_file(),
                AppMode::Games => self.games.handle_key(XK_RETURN, None),
                AppMode::Tasks => {
                    if let Some(index) = self.selected_record {
                        self.toggle_task(index);
                    }
                }
                AppMode::Contacts => self.begin_editor(EditorKind::Contact),
                AppMode::Calendar => self.begin_editor(EditorKind::Calendar),
                AppMode::Clock => self.switch_mode(AppMode::Home),
                _ => self.switch_mode(AppMode::Home),
            },
            1 | 2 => {
                let movement = if index == 1 { -1 } else { 1 };
                match self.mode {
                    AppMode::Browser | AppMode::Stats => {
                        let delta = if movement < 0 { -48 } else { 48 };
                        self.scroll_y = (self.scroll_y + delta).clamp(0, self.max_scroll);
                    }
                    AppMode::Games => self
                        .games
                        .handle_key(if movement < 0 { XK_UP } else { XK_DOWN }, None),
                    AppMode::Calculator => {
                        self.remember_undo();
                        if movement < 0 {
                            self.calculator_input.pop();
                        } else {
                            self.calculator_input.clear();
                        }
                    }
                    AppMode::Converter => {
                        self.remember_undo();
                        if movement < 0 {
                            self.converter_input.pop();
                        } else {
                            self.converter_input.clear();
                        }
                    }
                    AppMode::Composer => {
                        self.remember_undo();
                        if movement < 0 {
                            self.composer_notes.pop();
                        } else {
                            self.composer_notes.clear();
                        }
                    }
                    AppMode::Clock if index == 1 => self.cycle_clock_zone(),
                    AppMode::Clock if index == 2 => self.toggle_clock_mode(),
                    _ => self.move_selection(movement),
                }
            }
            3 => match self.mode {
                AppMode::Browser => self.go_back(),
                AppMode::Documents => {
                    if let Some(directory) = self.file_manager_dir.clone() {
                        let home = env::var_os("HOME").map(PathBuf::from);
                        if let Some(parent) = directory.parent() {
                            if home
                                .as_ref()
                                .is_some_and(|home| directory != *home && parent.starts_with(home))
                            {
                                self.file_manager_dir = Some(parent.to_path_buf());
                            } else {
                                self.file_manager_dir = None;
                            }
                        } else {
                            self.file_manager_dir = None;
                        }
                        self.refresh_documents();
                    } else {
                        self.switch_mode(AppMode::Home);
                    }
                }
                AppMode::Tasks => {
                    self.mode = AppMode::Calendar;
                    self.status_text = format!("KALENDARZ | {}", self.organizer.calendar.len());
                    self.selected_record = None;
                    self.list_start = 0;
                }
                AppMode::Clock => self.begin_clock_input(),
                _ => self.switch_mode(AppMode::Home),
            },
            _ => {}
        }
    }

    fn handle_key(
        &mut self,
        keysym: u64,
        ch: Option<char>,
        control: bool,
        window: &mut NativeWindow,
    ) -> bool {
        if self.download_dialog.is_some() {
            if keysym == XK_ESCAPE {
                self.download_dialog = None;
            }
            return true;
        }

        if self.image_viewer.is_some() && keysym == XK_ESCAPE {
            self.image_viewer = None;
            return true;
        }

        if control {
            let key = (keysym <= u8::MAX as u64)
                .then(|| (keysym as u8 as char).to_ascii_lowercase())
                .or_else(|| ch.map(|character| character.to_ascii_lowercase()));
            if let Some(key) = key.filter(|key| matches!(key, 'c' | 'x' | 'v' | 'z')) {
                if self.handle_clipboard_shortcut(key, window) {
                    return true;
                }
            }
        }

        match keysym {
            XK_F1 => {
                self.handle_function_key(0);
                return true;
            }
            XK_F2 => {
                self.handle_function_key(1);
                return true;
            }
            XK_F3 => {
                self.handle_function_key(2);
                return true;
            }
            XK_F4 => {
                self.handle_function_key(3);
                return true;
            }
            _ => {}
        }

        if keysym == XK_ESCAPE {
            if self.mode == AppMode::Clock && self.clock.input.is_some() {
                self.clock.input = None;
                return true;
            }
            if self.url_focused {
                self.url_focused = false;
                return true;
            }
            if self.mode == AppMode::Home {
                return false;
            }
            self.editor = None;
            self.switch_mode(AppMode::Home);
            return true;
        }

        if self.editor.is_some() {
            match keysym {
                XK_RETURN => self.advance_editor(),
                XK_BACKSPACE => {
                    self.remember_undo();
                    if let Some(field) = self
                        .editor
                        .as_mut()
                        .and_then(|editor| editor.fields.get_mut(editor.active_field))
                    {
                        field.pop();
                    }
                }
                _ => {
                    if let Some(character) = ch.filter(|character| !character.is_control()) {
                        if self
                            .editor
                            .as_ref()
                            .and_then(|editor| editor.fields.get(editor.active_field))
                            .is_some_and(|field| field.chars().count() < 80)
                        {
                            self.remember_undo();
                            if let Some(field) = self
                                .editor
                                .as_mut()
                                .and_then(|editor| editor.fields.get_mut(editor.active_field))
                            {
                                field.push(character);
                            }
                        }
                    }
                }
            }
            return true;
        }

        if self.mode == AppMode::Clock && self.clock.input.is_some() {
            match keysym {
                XK_RETURN => self.submit_clock_input(),
                XK_BACKSPACE => {
                    if let Some(input) = self.clock.input.as_mut() {
                        input.pop();
                    }
                }
                _ => {
                    if let Some(character) = ch.filter(|character| {
                        character.is_ascii_digit() || matches!(character, '-' | ':' | ' ')
                    }) {
                        if let Some(input) = self.clock.input.as_mut() {
                            if input.len() < 16 {
                                input.push(character);
                            }
                        }
                    }
                }
            }
            return true;
        }

        if self.url_focused {
            match keysym {
                XK_RETURN => {
                    self.url_focused = false;
                    let url = self.url_input.clone();
                    self.fetch_page(&url, true);
                }
                XK_BACKSPACE => {
                    self.remember_undo();
                    self.url_input.pop();
                }
                _ => {
                    if let Some(character) = ch
                        .filter(|character| !character.is_control())
                        .filter(|_| self.url_input.chars().count() < 4096)
                    {
                        self.remember_undo();
                        self.url_input.push(character);
                    }
                }
            }
            return true;
        }

        if self.mode == AppMode::Games {
            if let Some(character) = ch.map(|character| character.to_ascii_lowercase()) {
                let game = match character {
                    '1' => Some(GameId::Snake),
                    '2' => Some(GameId::Tetris),
                    '3' => Some(GameId::Racing),
                    '4' => Some(GameId::Sokoban),
                    '5' => Some(GameId::Pacman),
                    '6' => Some(GameId::TicTacToe),
                    '7' => Some(GameId::HardTruck),
                    _ => None,
                };
                if let Some(game) = game {
                    self.games.select_game(game);
                    return true;
                }
            }
            self.games.handle_key(keysym, ch);
            return true;
        }

        let key_character = key_character(keysym, ch);

        match self.mode {
            AppMode::Calculator => match keysym {
                XK_RETURN | 0xff8d => self.run_calculator(),
                XK_BACKSPACE => {
                    self.remember_undo();
                    self.calculator_input.pop();
                }
                _ => {
                    if let Some(character) = key_character.filter(|character| {
                        character.is_ascii_digit()
                            || matches!(character, '+' | '-' | '*' | '/' | '.' | ',' | '(' | ')')
                    }) {
                        if self.calculator_input.len() < 64 {
                            self.remember_undo();
                            self.calculator_input.push(character);
                        }
                    }
                }
            },
            AppMode::Converter => match keysym {
                XK_RETURN => self.run_converter(),
                XK_BACKSPACE => {
                    self.remember_undo();
                    self.converter_input.pop();
                }
                _ => {
                    if let Some(character) = key_character.filter(|character| {
                        character.is_ascii_alphanumeric() || matches!(character, ' ' | ',' | '.')
                    }) {
                        if self.converter_input.len() < 64 {
                            self.remember_undo();
                            self.converter_input.push(character);
                        }
                    }
                }
            },
            AppMode::Composer => match keysym {
                XK_RETURN => self.play_composer(),
                XK_BACKSPACE => {
                    self.remember_undo();
                    self.composer_notes.pop();
                }
                _ => {
                    if let Some(character) = key_character
                        .filter(|character| matches!(character.to_ascii_lowercase(), 'a'..='g'))
                    {
                        if self.composer_notes.len() < 32 {
                            self.remember_undo();
                            self.composer_notes.push(character.to_ascii_uppercase());
                        }
                    }
                }
            },
            AppMode::Notes => match keysym {
                XK_UP => self.move_selection(-1),
                XK_DOWN => self.move_selection(1),
                XK_PAGE_UP => self.move_selection(-8),
                XK_PAGE_DOWN => self.move_selection(8),
                XK_RETURN => {
                    if self.notes_text.chars().count() < 16_384 {
                        self.remember_undo();
                        self.notes_text.push('\n');
                        self.notes_scroll = self.notes_text.lines().count().saturating_sub(9);
                        self.save_notes();
                    }
                }
                XK_BACKSPACE => {
                    self.remember_undo();
                    self.notes_text.pop();
                    self.notes_scroll = self.notes_text.lines().count().saturating_sub(9);
                    self.save_notes();
                }
                _ => {
                    if let Some(character) =
                        key_character.filter(|character| !character.is_control())
                    {
                        if self.notes_text.chars().count() < 16_384 {
                            self.remember_undo();
                            self.notes_text.push(character);
                            self.save_notes();
                        }
                    }
                }
            },
            AppMode::Contacts | AppMode::Calendar | AppMode::Tasks => {
                let movement = match keysym {
                    XK_UP => Some(-1),
                    XK_DOWN => Some(1),
                    XK_PAGE_UP => Some(-9),
                    XK_PAGE_DOWN => Some(9),
                    _ => None,
                };
                if let Some(movement) = movement {
                    self.move_selection(movement);
                } else if keysym == XK_RETURN && self.mode == AppMode::Tasks {
                    if let Some(index) = self.selected_record {
                        self.toggle_task(index);
                    }
                }
            }
            AppMode::Documents => match keysym {
                XK_RETURN => self.open_selected_file(),
                XK_UP => self.move_selection(-1),
                XK_DOWN => self.move_selection(1),
                _ => {}
            },
            _ => match keysym {
                XK_PAGE_UP => self.scroll_y = (self.scroll_y - 180).clamp(0, self.max_scroll),
                XK_PAGE_DOWN => self.scroll_y = (self.scroll_y + 180).clamp(0, self.max_scroll),
                XK_UP => self.scroll_y = (self.scroll_y - 18).clamp(0, self.max_scroll),
                XK_DOWN => self.scroll_y = (self.scroll_y + 18).clamp(0, self.max_scroll),
                _ => {}
            },
        }
        true
    }

    fn draw_app_button(
        &mut self,
        c: &mut Canvas,
        rect: Rect,
        label: &str,
        action: ClickAction,
        lcd_fg: u32,
        lcd_shade: u32,
    ) {
        c.fill_rect(rect, lcd_shade);
        c.stroke_rect(rect, 1, lcd_fg);
        c.draw_text_clipped(
            rect.x + 6,
            rect.y + rect.h / 2 - 4,
            rect.x + rect.w - 6,
            label,
            1,
            lcd_fg,
        );
        self.clicks.push(ClickZone { rect, action });
    }

    fn render_home(&mut self, c: &mut Canvas, view: Rect, lcd_fg: u32, _lcd_shade: u32) {
        let apps = [
            ("WWW", "Web", AppMode::Browser),
            ("123", "Kalkulator", AppMode::Calculator),
            (
                if self.clock.automatic { "CLK" } else { "TIME" },
                if self.clock.automatic {
                    "Zegar"
                } else {
                    "Czas"
                },
                AppMode::Clock,
            ),
            ("CAL", "Kalendarz", AppMode::Calendar),
            ("SMS", "Wiadomości", AppMode::Messages),
            ("AB", "Kontakty", AppMode::Contacts),
            ("CONV", "Konwerter", AppMode::Converter),
            ("MUS", "Composer", AppMode::Composer),
            ("NOTE", "Notatnik", AppMode::Notes),
            ("FILE", "Menedżer plików", AppMode::Documents),
            ("GAME", "Gry", AppMode::Games),
            ("STAT", "Statystyki", AppMode::Stats),
        ];
        let columns = 3;
        let rows = 4;
        let cell_width = view.w / columns;
        let cell_height = view.h / rows;
        for (index, (icon, label, mode)) in apps.into_iter().enumerate() {
            let column = index as i32 % columns;
            let row = index as i32 / columns;
            let rect = Rect {
                x: view.x + column * cell_width,
                y: view.y + row * cell_height,
                w: cell_width,
                h: cell_height,
            };
            let icon_width = icon.chars().count() as i32 * 16;
            c.draw_text(
                rect.x + (rect.w - icon_width) / 2,
                rect.y + 8,
                icon,
                2,
                lcd_fg,
            );
            c.draw_text_clipped(
                rect.x + 4,
                rect.y + 34,
                rect.x + rect.w - 4,
                label,
                1,
                lcd_fg,
            );
            self.clicks.push(ClickZone {
                rect,
                action: ClickAction::SwitchMode(mode),
            });
        }
    }

    fn render_organizer(&mut self, c: &mut Canvas, view: Rect, lcd_fg: u32, lcd_shade: u32) {
        if let Some(editor) = &self.editor {
            let dialog = Rect {
                x: view.x + 30,
                y: view.y + 22,
                w: view.w - 60,
                h: view.h - 44,
            };
            c.fill_rect(dialog, lcd_shade);
            c.stroke_rect(dialog, 2, lcd_fg);
            let title = match editor.kind {
                EditorKind::Contact => "NOWY KONTAKT",
                EditorKind::Calendar => "NOWE WYDARZENIE",
                EditorKind::Task => "NOWE ZADANIE",
            };
            c.draw_text(dialog.x + 12, dialog.y + 12, title, 1, lcd_fg);
            let labels: &[&str] = match editor.kind {
                EditorKind::Contact => &["NAZWA", "TELEFON", "EMAIL"],
                EditorKind::Calendar => &["DATA (RRRR-MM-DD)", "GODZINA", "OPIS"],
                EditorKind::Task => &["ZADANIE"],
            };
            for (index, (label, value)) in labels.iter().zip(&editor.fields).enumerate() {
                let y = dialog.y + 38 + index as i32 * 38;
                let marker = if index == editor.active_field {
                    ">"
                } else {
                    " "
                };
                c.draw_text(dialog.x + 12, y, &format!("{marker} {label}"), 1, lcd_fg);
                c.draw_text_clipped(
                    dialog.x + 18,
                    y + 13,
                    dialog.x + dialog.w - 14,
                    &format!(
                        "{}{}",
                        value,
                        if index == editor.active_field {
                            "_"
                        } else {
                            ""
                        }
                    ),
                    1,
                    lcd_fg,
                );
            }
            let buttons_y = dialog.y + dialog.h - 28;
            self.draw_app_button(
                c,
                Rect {
                    x: dialog.x + 12,
                    y: buttons_y,
                    w: 130,
                    h: 20,
                },
                "DALEJ / ZAPISZ",
                ClickAction::AdvanceEditor,
                lcd_fg,
                lcd_shade,
            );
            self.draw_app_button(
                c,
                Rect {
                    x: dialog.x + dialog.w - 92,
                    y: buttons_y,
                    w: 80,
                    h: 20,
                },
                "ANULUJ",
                ClickAction::CancelEditor,
                lcd_fg,
                lcd_shade,
            );
            return;
        }

        let (heading, rows): (&str, Vec<String>) = match self.mode {
            AppMode::Contacts => (
                "KSIAZKA ADRESOWA",
                self.organizer
                    .contacts
                    .iter()
                    .map(|contact| {
                        format!("{} | {} | {}", contact.name, contact.phone, contact.email)
                    })
                    .collect(),
            ),
            AppMode::Calendar => (
                "KALENDARZ",
                self.organizer
                    .calendar
                    .iter()
                    .map(|entry| format!("{} {} | {}", entry.date, entry.time, entry.title))
                    .collect(),
            ),
            AppMode::Tasks => (
                "LISTA ZADAN",
                self.organizer
                    .tasks
                    .iter()
                    .map(|task| format!("[{}] {}", if task.done { "x" } else { " " }, task.title))
                    .collect(),
            ),
            _ => ("APLIKACJE", Vec::new()),
        };
        c.draw_text(view.x + 8, view.y + 8, heading, 1, lcd_fg);
        if matches!(self.mode, AppMode::Calendar | AppMode::Tasks) {
            self.draw_app_button(
                c,
                Rect {
                    x: view.x + view.w - 126,
                    y: view.y + 4,
                    w: 118,
                    h: 20,
                },
                if self.mode == AppMode::Tasks {
                    "KALENDARZ"
                } else {
                    "ZADANIA"
                },
                ClickAction::ToggleCalendarTasks,
                lcd_fg,
                lcd_shade,
            );
        }
        if let Some(error) = &self.organizer_error {
            c.draw_text_clipped(
                view.x + 8,
                view.y + 24,
                view.x + view.w - 8,
                error,
                1,
                lcd_fg,
            );
        }

        let list_y = view.y + 42;
        let row_height = 21;
        let max_rows = ((view.y + view.h - list_y - 40) / row_height).max(0) as usize;
        for (index, row) in rows.iter().enumerate().skip(self.list_start).take(max_rows) {
            let rect = Rect {
                x: view.x + 8,
                y: list_y + index as i32 * row_height,
                w: view.w - 16,
                h: row_height - 1,
            };
            let selected = self.selected_record == Some(index);
            if selected {
                c.fill_rect(rect, lcd_shade);
            }
            c.draw_text_clipped(rect.x + 4, rect.y + 6, rect.x + rect.w - 4, row, 1, lcd_fg);
            self.clicks.push(ClickZone {
                rect,
                action: if self.mode == AppMode::Tasks {
                    ClickAction::ToggleTask(index)
                } else {
                    ClickAction::SelectRecord(index)
                },
            });
        }

        let buttons_y = view.y + view.h - 28;
        let add_kind = match self.mode {
            AppMode::Contacts => Some(EditorKind::Contact),
            AppMode::Calendar => Some(EditorKind::Calendar),
            AppMode::Tasks => Some(EditorKind::Task),
            _ => None,
        };
        if let Some(kind) = add_kind {
            self.draw_app_button(
                c,
                Rect {
                    x: view.x + 8,
                    y: buttons_y,
                    w: 110,
                    h: 20,
                },
                "DODAJ",
                ClickAction::AddRecord(kind),
                lcd_fg,
                lcd_shade,
            );
            self.draw_app_button(
                c,
                Rect {
                    x: view.x + 126,
                    y: buttons_y,
                    w: 110,
                    h: 20,
                },
                "USUN",
                ClickAction::DeleteRecord,
                lcd_fg,
                lcd_shade,
            );
        }
    }

    fn render_simple_app(&mut self, c: &mut Canvas, view: Rect, lcd_fg: u32, lcd_shade: u32) {
        match self.mode {
            AppMode::Calculator => {
                c.draw_text(view.x + 12, view.y + 18, "KALKULATOR", 2, lcd_fg);
                c.draw_text(
                    view.x + 12,
                    view.y + 54,
                    "Dzialania: + - * / ( )",
                    1,
                    lcd_fg,
                );
                c.draw_text_clipped(
                    view.x + 12,
                    view.y + 84,
                    view.x + view.w - 12,
                    &format!("> {}", self.calculator_input),
                    2,
                    lcd_fg,
                );
                c.draw_text_clipped(
                    view.x + 12,
                    view.y + 126,
                    view.x + view.w - 12,
                    &self.calculator_result,
                    2,
                    lcd_fg,
                );
                self.draw_app_button(
                    c,
                    Rect {
                        x: view.x + 12,
                        y: view.y + view.h - 34,
                        w: 140,
                        h: 24,
                    },
                    "OBLICZ (ENTER)",
                    ClickAction::Calculate,
                    lcd_fg,
                    lcd_shade,
                );
            }
            AppMode::Clock => {
                let mode_label = if self.clock.automatic {
                    "AUTOMATYCZNIE Z LAPTOPA"
                } else {
                    "CZAS RECZNIE USTAWIONY"
                };
                let zone = self.clock.timezone_label();
                c.draw_text(
                    view.x + 12,
                    view.y + 18,
                    if self.clock.automatic {
                        "ZEGAR"
                    } else {
                        "CZAS"
                    },
                    2,
                    lcd_fg,
                );
                let timezone = self.clock.active_timezone();
                match date_output(self.clock.timestamp(), timezone, "%Y-%m-%d|%H:%M:%S") {
                    Ok(value) => {
                        let mut parts = value.split('|');
                        c.draw_text(
                            view.x + 12,
                            view.y + 54,
                            parts.next().unwrap_or(""),
                            1,
                            lcd_fg,
                        );
                        c.draw_text(
                            view.x + 12,
                            view.y + 82,
                            parts.next().unwrap_or(""),
                            3,
                            lcd_fg,
                        );
                    }
                    Err(error) => self.clock.error = Some(error),
                }
                c.draw_text_clipped(
                    view.x + 12,
                    view.y + 122,
                    view.x + view.w - 12,
                    &format!("{mode_label} | {zone}"),
                    1,
                    lcd_shade,
                );
                if let Some(error) = &self.clock.error {
                    c.draw_text_clipped(
                        view.x + 12,
                        view.y + 140,
                        view.x + view.w - 12,
                        error,
                        1,
                        lcd_fg,
                    );
                }
                if let Some(input) = &self.clock.input {
                    c.draw_text_clipped(
                        view.x + 12,
                        view.y + 158,
                        view.x + view.w - 12,
                        &format!("DATA/CZAS YYYY-MM-DD HH:MM: {input}_"),
                        1,
                        lcd_fg,
                    );
                }
                let button_y = view.y + view.h - 34;
                let button_w = (view.w - 48) / 3;
                for (index, (label, action)) in [
                    (
                        if self.clock.automatic {
                            "TRYB: AUTO"
                        } else {
                            "TRYB: RECZNY"
                        },
                        ClickAction::ToggleClockMode,
                    ),
                    (
                        if self.clock.automatic {
                            "STREFA LAPTOPA"
                        } else {
                            match zone {
                                "UTC" => "STREFA: UTC",
                                "WARSZAWA" => "STREFA: PL",
                                "LONDYN" => "STREFA: UK",
                                "NOWY JORK" => "STREFA: NY",
                                "TOKIO" => "STREFA: JP",
                                _ => "STREFA: LAPTOP",
                            }
                        },
                        ClickAction::CycleClockZone,
                    ),
                    (
                        if self.clock.input.is_some() {
                            "ZAPISZ (ENTER)"
                        } else {
                            "USTAW DATE/CZAS"
                        },
                        if self.clock.input.is_some() {
                            ClickAction::SaveClockInput
                        } else {
                            ClickAction::BeginClockInput
                        },
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    self.draw_app_button(
                        c,
                        Rect {
                            x: view.x + 12 + index as i32 * (button_w + 12),
                            y: button_y,
                            w: button_w,
                            h: 24,
                        },
                        label,
                        action,
                        lcd_fg,
                        lcd_shade,
                    );
                }
            }
            AppMode::Converter => {
                c.draw_text(view.x + 12, view.y + 18, "KONWERTER JEDNOSTEK", 2, lcd_fg);
                c.draw_text(
                    view.x + 12,
                    view.y + 54,
                    "Wpisz: wartosc jednostka_z jednostka_na",
                    1,
                    lcd_fg,
                );
                c.draw_text(
                    view.x + 12,
                    view.y + 72,
                    "Np. 10 km mi | 500 g kg | 0 C F",
                    1,
                    lcd_fg,
                );
                c.draw_text_clipped(
                    view.x + 12,
                    view.y + 112,
                    view.x + view.w - 12,
                    &format!("> {}", self.converter_input),
                    2,
                    lcd_fg,
                );
                c.draw_text_clipped(
                    view.x + 12,
                    view.y + 148,
                    view.x + view.w - 12,
                    &self.converter_result,
                    1,
                    lcd_fg,
                );
                self.draw_app_button(
                    c,
                    Rect {
                        x: view.x + 12,
                        y: view.y + view.h - 34,
                        w: 140,
                        h: 24,
                    },
                    "PRZELICZ (ENTER)",
                    ClickAction::Convert,
                    lcd_fg,
                    lcd_shade,
                );
            }
            AppMode::Composer => {
                c.draw_text(view.x + 12, view.y + 18, "COMPOSER", 2, lcd_fg);
                c.draw_text(
                    view.x + 12,
                    view.y + 54,
                    "Nuty C D E F G A B | max. 32",
                    1,
                    lcd_fg,
                );
                c.draw_text_clipped(
                    view.x + 12,
                    view.y + 92,
                    view.x + view.w - 12,
                    &format!("> {}", self.composer_notes),
                    2,
                    lcd_fg,
                );
                c.draw_text(
                    view.x + 12,
                    view.y + 132,
                    "Odtwarzanie wymaga programu aplay.",
                    1,
                    lcd_fg,
                );
                self.draw_app_button(
                    c,
                    Rect {
                        x: view.x + 12,
                        y: view.y + view.h - 34,
                        w: 140,
                        h: 24,
                    },
                    "ODTWORZ (ENTER)",
                    ClickAction::PlayComposer,
                    lcd_fg,
                    lcd_shade,
                );
            }
            AppMode::Messages => {
                c.draw_text(view.x + 12, view.y + 22, "WIADOMOSCI", 2, lcd_fg);
                c.draw_text(
                    view.x + 12,
                    view.y + 62,
                    "Brak zapisanych wiadomosci.",
                    1,
                    lcd_fg,
                );
                c.draw_text(
                    view.x + 12,
                    view.y + 82,
                    "Funkcje sieciowe sa nieaktywne.",
                    1,
                    lcd_fg,
                );
            }
            AppMode::Notes => {
                c.draw_text(view.x + 12, view.y + 12, "NOTATNIK", 2, lcd_fg);
                if let Some(error) = &self.notes_error {
                    c.draw_text_clipped(
                        view.x + 12,
                        view.y + 38,
                        view.x + view.w - 12,
                        error,
                        1,
                        lcd_fg,
                    );
                }
                for (line_index, line) in self
                    .notes_text
                    .lines()
                    .skip(self.notes_scroll)
                    .take(8)
                    .enumerate()
                {
                    c.draw_text_clipped(
                        view.x + 12,
                        view.y + 55 + line_index as i32 * 17,
                        view.x + view.w - 12,
                        line,
                        1,
                        lcd_fg,
                    );
                }
                c.draw_text(
                    view.x + 12,
                    view.y + view.h - 16,
                    "PISZ | ENTER: NOWA LINIA",
                    1,
                    lcd_shade,
                );
            }
            AppMode::Documents => {
                let location = self
                    .file_manager_dir
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "Foldery".to_string());
                c.draw_text_clipped(
                    view.x + 12,
                    view.y + 12,
                    view.x + view.w - 12,
                    &format!("MENEDZER PLIKOW | {location}"),
                    1,
                    lcd_fg,
                );
                let row_height = 18;
                let max_rows = ((view.h - 66) / row_height).max(0) as usize;
                for (index, entry) in self
                    .file_manager_entries
                    .iter()
                    .enumerate()
                    .skip(self.document_start)
                    .take(max_rows)
                {
                    let rect = Rect {
                        x: view.x + 8,
                        y: view.y + 34 + (index - self.document_start) as i32 * row_height,
                        w: view.w - 16,
                        h: row_height - 1,
                    };
                    if self.selected_file == Some(index) {
                        c.fill_rect(rect, lcd_shade);
                    }
                    let label = if entry.is_dir {
                        format!("[{}]", entry.label)
                    } else {
                        entry.label.clone()
                    };
                    c.draw_text_clipped(
                        rect.x + 4,
                        rect.y + 6,
                        rect.x + rect.w - 4,
                        &label,
                        1,
                        lcd_fg,
                    );
                    self.clicks.push(ClickZone {
                        rect,
                        action: ClickAction::SelectFile(index),
                    });
                }
                self.draw_app_button(
                    c,
                    Rect {
                        x: view.x + 12,
                        y: view.y + view.h - 30,
                        w: 120,
                        h: 22,
                    },
                    "OTWORZ",
                    ClickAction::OpenSelectedFile,
                    lcd_fg,
                    lcd_shade,
                );
                self.draw_app_button(
                    c,
                    Rect {
                        x: view.x + 142,
                        y: view.y + view.h - 30,
                        w: 120,
                        h: 22,
                    },
                    "ODSWIEZ",
                    ClickAction::RefreshFiles,
                    lcd_fg,
                    lcd_shade,
                );
            }
            _ => {}
        }
    }

    fn render(&mut self, c: &mut Canvas) {
        self.sync_active_tab();
        self.clicks.clear();
        let (lcd_bg, lcd_fg, lcd_shade) = self.lcd_palette();
        c.clear(CHASSIS_BG);

        c.stroke_rect(
            Rect {
                x: 6,
                y: 6,
                w: WIN_W as i32 - 12,
                h: WIN_H as i32 - 12,
            },
            3,
            0x4A5258,
        );
        let header_action = if self.mode == AppMode::Browser && self.url_focused {
            "ENTER"
        } else {
            "HOME"
        };
        if self.mode == AppMode::Browser {
            let home_key = Rect {
                x: 10,
                y: 7,
                w: 60,
                h: 22,
            };
            c.fill_rect(home_key, KEY_BG);
            c.stroke_rect(home_key, 1, 0x9EC4B0);
        }
        c.draw_text(18, 12, header_action, 1, 0xDCE3DF);
        self.clicks.push(ClickZone {
            rect: Rect {
                x: 10,
                y: 7,
                w: 60,
                h: 22,
            },
            action: ClickAction::Function(0),
        });

        for (index, percent) in [100, 120, 140].into_iter().enumerate() {
            let button = Rect {
                x: 306 + index as i32 * 42,
                y: 9,
                w: 38,
                h: 16,
            };
            let selected = self.text_scale_percent == percent;
            c.fill_rect(button, if selected { 0x3D464D } else { KEY_BG });
            c.stroke_rect(button, 1, if selected { 0x9EC4B0 } else { 0x566068 });
            c.draw_text(
                button.x + 2,
                button.y + 4,
                &format!("{percent}%"),
                1,
                KEY_TXT,
            );
            self.clicks.push(ClickZone {
                rect: button,
                action: ClickAction::SetTextScale(percent),
            });
        }

        let clock_belt = Rect {
            x: 438,
            y: 9,
            w: 144,
            h: 16,
        };
        c.fill_rect(clock_belt, KEY_BG);
        c.stroke_rect(clock_belt, 1, 0x566068);
        c.draw_text_clipped(
            clock_belt.x + 7,
            clock_belt.y + 4,
            clock_belt.x + clock_belt.w - 6,
            &self.clock.display,
            1,
            KEY_TXT,
        );
        self.clicks.push(ClickZone {
            rect: clock_belt,
            action: ClickAction::SwitchMode(AppMode::Clock),
        });

        let img_btn = Rect {
            x: WIN_W as i32 - 246,
            y: 9,
            w: 110,
            h: 14,
        };
        c.fill_rect(img_btn, if self.load_images { 0x3D464D } else { KEY_BG });
        c.stroke_rect(
            img_btn,
            1,
            if self.load_images { 0x9EC4B0 } else { 0x566068 },
        );
        let img_lbl = if self.load_images {
            "OBRAZY: ON"
        } else {
            "OBRAZY: OFF"
        };
        c.draw_text(img_btn.x + 8, img_btn.y + 3, img_lbl, 1, KEY_TXT);
        self.clicks.push(ClickZone {
            rect: img_btn,
            action: ClickAction::ToggleImages,
        });

        let theme_btn = Rect {
            x: WIN_W as i32 - 130,
            y: 9,
            w: 112,
            h: 14,
        };
        c.fill_rect(theme_btn, KEY_BG);
        c.stroke_rect(theme_btn, 1, 0x566068);
        let theme_lbl = if self.theme == "n9000" {
            "LCD: ZIELONY"
        } else {
            "LCD: SZARY"
        };
        c.draw_text(theme_btn.x + 8, theme_btn.y + 3, theme_lbl, 1, KEY_TXT);
        self.clicks.push(ClickZone {
            rect: theme_btn,
            action: ClickAction::ToggleTheme,
        });

        let bezel = Rect {
            x: 14,
            y: 26,
            w: WIN_W as i32 - 28,
            h: WIN_H as i32 - 40,
        };
        c.fill_rect(bezel, BEZEL_BG);

        let lcd = Rect {
            x: 22,
            y: 34,
            w: WIN_W as i32 - 148,
            h: WIN_H as i32 - 56,
        };
        c.fill_rect(lcd, lcd_bg);
        c.stroke_rect(lcd, 2, lcd_fg);

        let title_bar = Rect {
            x: lcd.x + 2,
            y: lcd.y + 2,
            w: lcd.w - 4,
            h: 20,
        };
        c.fill_rect(title_bar, lcd_fg);
        let mode_label = match self.mode {
            AppMode::Home => "GRST DESKTOP",
            AppMode::Browser => "WWW BROWSER (HTML ENGINE)",
            AppMode::Stats => "DATA COUNTER (HTML)",
            AppMode::Games => "RETRO PAD GAMES",
            AppMode::Contacts => "CONTACTS",
            AppMode::Calendar => "CALENDAR",
            AppMode::Tasks => "TO-DO LIST",
            AppMode::Messages => "MESSAGES",
            AppMode::Calculator => "CALCULATOR",
            AppMode::Clock if self.clock.automatic => "CLOCK",
            AppMode::Clock => "TIME",
            AppMode::Converter => "CONVERTER",
            AppMode::Composer => "COMPOSER",
            AppMode::Notes => "NOTEPAD",
            AppMode::Documents => "FILE MANAGER",
        };
        c.draw_text(title_bar.x + 8, title_bar.y + 6, mode_label, 1, lcd_bg);

        draw_n9000_status_widget(
            c,
            title_bar.x + title_bar.w - 60,
            title_bar.y,
            lcd_bg,
            lcd_fg,
            lcd_shade,
        );
        c.draw_text(
            title_bar.x + title_bar.w - 172,
            title_bar.y + 6,
            "9.6 kbps CSD",
            1,
            lcd_bg,
        );

        let addr_bar = Rect {
            x: lcd.x + 2,
            y: title_bar.y + title_bar.h,
            w: lcd.w - 4,
            h: 24,
        };
        c.fill_rect(addr_bar, lcd_shade);
        c.draw_text(addr_bar.x + 6, addr_bar.y + 8, "URL:", 1, lcd_fg);

        let go_btn = Rect {
            x: addr_bar.x + addr_bar.w - 48,
            y: addr_bar.y + 3,
            w: 42,
            h: 18,
        };
        let input_box = Rect {
            x: addr_bar.x + 38,
            y: addr_bar.y + 3,
            w: go_btn.x - (addr_bar.x + 44),
            h: 18,
        };
        c.fill_rect(input_box, lcd_bg);
        c.stroke_rect(input_box, if self.url_focused { 2 } else { 1 }, lcd_fg);
        let cursor = if self.url_focused { "_" } else { "" };
        c.draw_text_clipped(
            input_box.x + 4,
            input_box.y + 5,
            input_box.x + input_box.w - 4,
            &format!("{}{}", self.url_input, cursor),
            1,
            lcd_fg,
        );
        self.clicks.push(ClickZone {
            rect: input_box,
            action: ClickAction::FocusUrl,
        });

        c.fill_rect(go_btn, lcd_bg);
        c.stroke_rect(go_btn, 1, lcd_fg);
        c.draw_text(go_btn.x + 8, go_btn.y + 5, "OPEN", 1, lcd_fg);
        self.clicks.push(ClickZone {
            rect: go_btn,
            action: ClickAction::OpenUrl,
        });

        let tab_bar = Rect {
            x: lcd.x + 2,
            y: addr_bar.y + addr_bar.h,
            w: lcd.w - 4,
            h: 18,
        };
        c.fill_rect(tab_bar, lcd_bg);
        let new_tab_btn = Rect {
            x: tab_bar.x + tab_bar.w - 22,
            y: tab_bar.y + 1,
            w: 20,
            h: 16,
        };
        let visible_tabs = ((tab_bar.w - 26) / 112).max(1) as usize;
        let first_tab = self
            .active_tab
            .saturating_sub(visible_tabs.saturating_sub(1));
        let last_tab = (first_tab + visible_tabs).min(self.tabs.len());
        let tab_width = ((tab_bar.w - 26) / visible_tabs as i32).max(70);
        for index in first_tab..last_tab {
            let x = tab_bar.x + (index - first_tab) as i32 * tab_width;
            let rect = Rect {
                x,
                y: tab_bar.y + 1,
                w: tab_width - 2,
                h: 16,
            };
            let selected = index == self.active_tab;
            c.fill_rect(rect, if selected { lcd_shade } else { lcd_bg });
            c.stroke_rect(rect, 1, lcd_fg);
            let current_url = &self.tabs[index].current_url;
            let title = if let Some(path) = current_url.strip_prefix("file://") {
                Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("plik")
            } else {
                current_url
                    .split("://")
                    .last()
                    .unwrap_or(current_url)
                    .split('/')
                    .next()
                    .unwrap_or("nowa")
            };
            let label = if title.is_empty() { "nowa" } else { title };
            c.draw_text_clipped(
                rect.x + 4,
                rect.y + 4,
                rect.x + rect.w - 18,
                label,
                1,
                lcd_fg,
            );
            let close = Rect {
                x: rect.x + rect.w - 15,
                y: rect.y,
                w: 14,
                h: 15,
            };
            c.draw_text(close.x + 4, close.y + 4, "x", 1, lcd_fg);
            self.clicks.push(ClickZone {
                rect: close,
                action: ClickAction::CloseTab(index),
            });
            self.clicks.push(ClickZone {
                rect,
                action: ClickAction::SwitchTab(index),
            });
        }
        c.fill_rect(new_tab_btn, lcd_shade);
        c.stroke_rect(new_tab_btn, 1, lcd_fg);
        c.draw_text(new_tab_btn.x + 7, new_tab_btn.y + 4, "+", 1, lcd_fg);
        self.clicks.push(ClickZone {
            rect: new_tab_btn,
            action: ClickAction::NewTab,
        });

        let status_bar = Rect {
            x: lcd.x + 2,
            y: tab_bar.y + tab_bar.h,
            w: lcd.w - 4,
            h: 16,
        };
        c.draw_text_clipped(
            status_bar.x + 6,
            status_bar.y + 4,
            status_bar.x + status_bar.w - 6,
            &self.status_text,
            1,
            lcd_fg,
        );

        let view = Rect {
            x: lcd.x + 4,
            y: status_bar.y + status_bar.h + 2,
            w: lcd.w - 8,
            h: lcd.y + lcd.h - (status_bar.y + status_bar.h + 6),
        };

        match self.mode {
            AppMode::Browser | AppMode::Stats => {
                let local_base = local_path_from_url(&self.current_url)
                    .and_then(|path| path.parent().map(Path::to_path_buf));
                let result = render_html_to_canvas(
                    c,
                    view,
                    &self.rendered_html,
                    self.scroll_y,
                    local_base.as_deref(),
                    lcd_bg,
                    lcd_fg,
                    lcd_shade,
                    self.text_scale_percent,
                    self.browser_selection(),
                );
                self.max_scroll = (result.total_height - view.h).max(0);
                self.browser_text = result.plain_text;
                self.browser_text_zones = result.text_zones;
                for RenderedLinkZone { rect, href } in result.links {
                    self.clicks.push(ClickZone {
                        rect,
                        action: ClickAction::NavigateHref(href),
                    });
                }
                for RenderedImageZone { rect, src } in result.images {
                    self.clicks.push(ClickZone {
                        rect,
                        action: ClickAction::OpenImage(src),
                    });
                }
                if let Some(src) = &self.image_viewer {
                    draw_image_overlay(c, view, src, lcd_bg, lcd_fg);
                }
            }
            AppMode::Home => self.render_home(c, view, lcd_fg, lcd_shade),
            AppMode::Games => {
                let tab_y = view.y + 2;
                let tabs = [
                    ("[1] SNAKE", GameId::Snake, 96),
                    ("[2] TETRIS", GameId::Tetris, 104),
                    ("[3] WYSCIGI", GameId::Racing, 114),
                    ("[4] SOKOBAN", GameId::Sokoban, 106),
                    ("[5] PACMAN", GameId::Pacman, 96),
                    ("[6] TIC TAC TOE", GameId::TicTacToe, 112),
                    ("[7] TRUCKS", GameId::HardTruck, 96),
                ];

                let mut tx = view.x + 6;
                for (label, gid, tw) in tabs {
                    let r = Rect {
                        x: tx,
                        y: tab_y,
                        w: tw,
                        h: 20,
                    };
                    let sel = self.games.active_game == gid;
                    c.fill_rect(r, if sel { lcd_fg } else { lcd_shade });
                    c.stroke_rect(r, 1, lcd_fg);
                    c.draw_text(
                        r.x + 6,
                        r.y + 6,
                        label,
                        1,
                        if sel { lcd_bg } else { lcd_fg },
                    );
                    self.clicks.push(ClickZone {
                        rect: r,
                        action: ClickAction::SelectGame(gid),
                    });
                    tx += tw + 8;
                }

                let game_area = Rect {
                    x: view.x + 4,
                    y: tab_y + 24,
                    w: view.w - 8,
                    h: view.h - 28,
                };
                self.games.draw(c, game_area, lcd_fg, lcd_shade);
            }
            AppMode::Contacts | AppMode::Calendar | AppMode::Tasks => {
                self.render_organizer(c, view, lcd_fg, lcd_shade);
            }
            AppMode::Messages
            | AppMode::Calculator
            | AppMode::Clock
            | AppMode::Converter
            | AppMode::Composer
            | AppMode::Notes
            | AppMode::Documents => self.render_simple_app(c, view, lcd_fg, lcd_shade),
        }

        let sk_x = lcd.x + lcd.w + 8;
        let sk_w = bezel.x + bezel.w - sk_x - 4;
        let sk_h = (lcd.h - 24) / 4;

        let softkeys = match self.mode {
            AppMode::Browser if self.url_focused => [
                ("ENTER", "Otworz adres"),
                ("UP", "Przewin w gore"),
                ("DOWN", "Przewin w dol"),
                ("BACK", "Wstecz"),
            ],
            AppMode::Browser => [
                ("HOME", "Pulpit GRST"),
                ("UP", "Przewin w gore"),
                ("DOWN", "Przewin w dol"),
                ("BACK", "Wstecz"),
            ],
            AppMode::Documents => [
                ("OPEN", "Otworz wybor"),
                ("UP", "Poprzedni"),
                ("DOWN", "Nastepny"),
                ("BACK", "Wstecz"),
            ],
            AppMode::Games => [
                ("ENTER", "Ruch / wybor"),
                ("UP", "W gore"),
                ("DOWN", "W dol"),
                ("BACK", "Pulpit"),
            ],
            AppMode::Contacts | AppMode::Calendar | AppMode::Tasks => [
                ("SELECT", "Otworz / dodaj"),
                ("UP", "Poprzedni"),
                ("DOWN", "Nastepny"),
                ("BACK", "Pulpit"),
            ],
            AppMode::Calculator => [
                ("ENTER", "Oblicz"),
                ("DEL", "Usun znak"),
                ("CLR", "Wyczysc"),
                ("BACK", "Pulpit"),
            ],
            AppMode::Converter => [
                ("ENTER", "Przelicz"),
                ("DEL", "Usun znak"),
                ("CLR", "Wyczysc"),
                ("BACK", "Pulpit"),
            ],
            AppMode::Composer => [
                ("ENTER", "Odtworz"),
                ("DEL", "Usun note"),
                ("CLR", "Wyczysc"),
                ("BACK", "Pulpit"),
            ],
            AppMode::Clock => [
                ("HOME", "Pulpit GRST"),
                ("ZONE", "Nastepna strefa"),
                ("AUTO", "Laptop / reczny"),
                ("SET", "Ustaw date i czas"),
            ],
            AppMode::Notes => [
                ("SAVE", "Zapisz notatke"),
                ("UP", "Przewin"),
                ("DOWN", "Przewin"),
                ("BACK", "Pulpit"),
            ],
            _ => [
                ("HOME", "Pulpit GRST"),
                ("UP", "Przewin / lista"),
                ("DOWN", "Przewin / lista"),
                ("BACK", "Pulpit"),
            ],
        };

        for (i, (lbl, sub)) in softkeys.iter().enumerate() {
            let sy = lcd.y + i as i32 * (sk_h + 8);
            let r = Rect {
                x: sk_x,
                y: sy,
                w: sk_w,
                h: sk_h,
            };
            let active = i == 0 && (self.mode == AppMode::Browser && self.url_focused);
            c.fill_rect(r, if active { 0x3D464D } else { KEY_BG });
            c.stroke_rect(r, 2, if active { 0x9EC4B0 } else { 0x566068 });
            c.draw_text(r.x + 8, r.y + 16, lbl, 2, KEY_TXT);
            c.draw_text_clipped(r.x + 8, r.y + 38, r.x + r.w - 4, sub, 1, 0xB8C2CA);
            self.clicks.push(ClickZone {
                rect: r,
                action: ClickAction::Function(i),
            });
        }

        if let Some(download) = &self.download_dialog {
            self.clicks.clear();
            let overlay = Rect {
                x: bezel.x,
                y: bezel.y,
                w: bezel.w,
                h: bezel.h,
            };
            c.fill_rect(overlay, 0x20272B);
            let dialog = Rect {
                x: lcd.x + 82,
                y: lcd.y + 102,
                w: lcd.w - 164,
                h: 132,
            };
            c.fill_rect(dialog, lcd_bg);
            c.stroke_rect(dialog, 2, lcd_fg);
            c.draw_text(dialog.x + 12, dialog.y + 12, "POBRANO PLIK", 2, lcd_fg);
            c.draw_text_clipped(
                dialog.x + 12,
                dialog.y + 42,
                dialog.x + dialog.w - 12,
                &download.filename,
                1,
                lcd_fg,
            );
            c.draw_text_clipped(
                dialog.x + 12,
                dialog.y + 58,
                dialog.x + dialog.w - 12,
                &format!("{} | {} B", download.content_type, download.bytes.len()),
                1,
                lcd_shade,
            );
            let button_y = dialog.y + dialog.h - 34;
            let button_width = (dialog.w - 48) / 3;
            let buttons = [
                ("POBIERZ", ClickAction::DownloadSave),
                ("I OTWORZ", ClickAction::DownloadOpen),
                ("ANULUJ", ClickAction::DownloadCancel),
            ];
            for (index, (label, action)) in buttons.into_iter().enumerate() {
                let rect = Rect {
                    x: dialog.x + 12 + index as i32 * (button_width + 12),
                    y: button_y,
                    w: button_width,
                    h: 24,
                };
                c.fill_rect(rect, lcd_shade);
                c.stroke_rect(rect, 1, lcd_fg);
                c.draw_text(rect.x + 6, rect.y + 8, label, 1, lcd_fg);
                self.clicks.push(ClickZone { rect, action });
            }
        }
    }
}

fn main() {
    let start_url = env::args()
        .nth(1)
        .filter(|a| !a.starts_with("--"))
        .map(|u| normalize_url(&u));

    let _proxy = ProxyProcess::start_if_needed();

    let mut win = match NativeWindow::open("GRST", WIN_W, WIN_H) {
        Ok(w) => w,
        Err(err) => {
            eprintln!("Błąd X11: {err}");
            return;
        }
    };

    let mut app = AppState::new(start_url);
    let mut last_tick = Instant::now();
    let mut last_clock_tick = Instant::now();
    let mut dirty = true;

    'main_loop: loop {
        while let Some(ev) = win.poll_event() {
            match ev {
                WindowEvent::Quit => break 'main_loop,
                WindowEvent::Expose => dirty = true,
                WindowEvent::MouseClick { x, y, button } => {
                    app.handle_click(x, y, button);
                    dirty = true;
                }
                WindowEvent::MouseDown { x, y, button } => {
                    app.begin_mouse_action(x, y, button);
                }
                WindowEvent::MouseMove {
                    x,
                    y,
                    left_button_down,
                } => {
                    dirty |= app.move_mouse_action(x, y, left_button_down);
                }
                WindowEvent::MouseUp { x, y, button } => {
                    app.end_mouse_action(x, y, button);
                    dirty = true;
                }
                WindowEvent::KeyPress {
                    keysym,
                    ch,
                    control,
                } => {
                    if !app.handle_key(keysym, ch, control, &mut win) {
                        break 'main_loop;
                    }
                    dirty = true;
                }
                WindowEvent::ClipboardText(result) => {
                    app.finish_clipboard_paste(result);
                    dirty = true;
                }
            }
        }

        let tick_interval = if app.mode == AppMode::Games {
            Duration::from_millis(130)
        } else {
            Duration::from_millis(250)
        };

        if last_tick.elapsed() >= tick_interval {
            last_tick = Instant::now();
            if app.mode == AppMode::Games {
                app.games.tick();
                dirty = true;
            }
        }

        if last_clock_tick.elapsed() >= Duration::from_secs(1) {
            last_clock_tick = Instant::now();
            app.clock.refresh_display();
            dirty = true;
        }

        if dirty {
            {
                let mut canvas = Canvas::new(win.width, win.height, &mut win.pixels);
                app.render(&mut canvas);
            }
            win.present();
            dirty = false;
        }

        thread::sleep(Duration::from_millis(12));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        key_character, local_file_url, local_path_from_url, polish_clock_label, truncate_chars,
        write_file_atomically,
    };
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn calculator_keys_include_laptop_and_numeric_keypad_digits() {
        assert_eq!(key_character('7' as u64, Some('7')), Some('7'));
        assert_eq!(key_character(0xffb3, None), Some('3'));
        assert_eq!(key_character(0xffab, None), Some('+'));
    }

    #[test]
    fn file_urls_round_trip_unicode_spaces_and_plus_signs() {
        let path = Path::new("/tmp/GRST + zdjęcia/one photo.png");
        assert_eq!(
            local_path_from_url(&local_file_url(path)).as_deref(),
            Some(path)
        );
    }

    #[test]
    fn truncating_text_preserves_unicode_characters() {
        let mut text = "Zażółć gęślą".to_string();
        truncate_chars(&mut text, 6);
        assert_eq!(text, "Zażółć");
    }

    #[test]
    fn clock_formats_polish_month_and_manual_timezone() {
        assert_eq!(
            polish_clock_label(1_732_329_120, Some("UTC")).unwrap(),
            "23 lis 02:32"
        );
    }

    #[test]
    fn notepad_atomic_save_creates_a_readable_text_file() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after Unix epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("grst-notes-{}-{unique}", std::process::id()));
        let path: PathBuf = root.join("Documents/GRST-notatki.txt");

        write_file_atomically(&path, "Notatka GRST".as_bytes())
            .expect("notepad should save a text file");
        assert_eq!(
            fs::read_to_string(&path).expect("saved note should be readable"),
            "Notatka GRST"
        );

        fs::remove_dir_all(root).expect("temporary note directory should be removed");
    }
}
