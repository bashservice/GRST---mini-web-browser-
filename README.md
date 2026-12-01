# GRST — Desktop (Pure Rust X11 + HTML Engine + Retro Games)

Natywna aplikacja desktopowa dla systemu Linux napisana w **100% w czystym Ruście** (zero zewnętrznych zależności w `Cargo.toml`, zero Chrome/Chromium/WebKit):
- **Własny silnik okna (`src/grst_x11.rs`)** — bezpośrednie wiązania FFI do systemowej biblioteki `libX11` + własny framebuffer RGB (`Vec<u32>`).
- **Własny silnik graficzny 2D (`src/grst_gfx.rs`)** — prymitywy geometryczne oraz wbudowana czcionka bitmapowa 8x8 z obsługą polskich znaków.
- **Własny generator i renderer HTML (`src/grst_html.rs` + `src/grst_html_render.rs`)** — treść stron i plików lokalnych jest parsowana i renderowana wprost do pikseli, bez zewnętrznego silnika przeglądarki.
- **Retro gry (`src/grst_games.rs`)** — **Snake**, **Tetris**, **Wyścigi**, **Sokoban**, **Pac-Man** i **Kółko i krzyżyk** przeciwko komputerowi.
- **Pulpit GRST** — układ 3 × 4: Web, Kalkulator, Zegar, Kalendarz, Wiadomości, Kontakty, Konwerter, Composer, Notatnik, Menedżer plików, Gry i Statystyki.
- **Aplikacje offline** — kontakty, kalendarz z widokiem zadań i notatnik zapisują dane lokalnie. Kalkulator, zegar, konwerter i Composer działają bez nowych crate'ów.
- **Menedżer plików** — foldery Dom, Pobrane, Dokumenty i Zdjęcia; HTML, TXT i obrazy można otwierać we wbudowanej przeglądarce GRST. Notatnik zapisuje `GRST-notatki.txt` w folderze Dokumenty. Obsługa niektórych formatów obrazów wymaga opcjonalnego ImageMagick.
- **Sterowanie** — cztery klawisze funkcyjne po prawej zmieniają działanie zależnie od aplikacji; F1–F4 działają jak ich odpowiedniki. Przeglądarkę można przewijać klawiszami i kółkiem myszy, bez ekranowego paska przewijania. Pasek u góry pozwala wybrać rozmiar tekstu 100%, 120% lub 140%; większe rozmiary są rasteryzowane z pokryciem pikseli, aby krawędzie liter nie stawały się blokowe.
- **Zaznaczanie i obrazy** — tekst na stronie zaznacza się przeciągając lewym przyciskiem myszy, a Ctrl+C kopiuje zaznaczenie do schowka X11. Kliknięcie podglądu obrazu otwiera widok do 320×250 px; kliknięcie lub Escape go zamyka.
- **Data i czas** — pasek pokazuje datę i godzinę laptopa. Aplikacja Zegar pozwala przełączyć się na zegar GRST, wybrać strefę czasową i ustawić własną datę oraz godzinę; nie zmienia czasu systemowego.
- **Schowek** — Ctrl+C/X/V/Z działa w edytowalnych polach. Ctrl+C kopiuje zaznaczony tekst strony, jeśli zaznaczenie istnieje.

https://github.com/user-attachments/assets/149b5f31-7f55-41d2-9728-3ad223bf9ea8

## Budowanie i uruchamianie

1. (Opcjonalnie) Zbuduj lokalne proxy HTTP w Go (jeśli chcesz pobierać prawdziwe strony WWW):
   ```bash
   cd proxy && go build -o ../grst-proxy main.go && cd ..
   ```
2. Skompiluj i uruchom natywną aplikację w Ruście:
   ```bash
   cargo run --release
   ```


## Obrazy

Proxy konwertuje SVG do BMP bez dodatkowych bibliotek. Wbudowany renderer obsługuje podstawowe kształty oraz ścieżki `M`, `L`, `H`, `V`, `C`, `S`, `Q`, `T` i `Z`; obraz źródłowy jest konwertowany filtrem Catmull–Rom do BMP o rozmiarze do 720×384 (4× względem miniatury), a na stronie dopasowywany do małego podglądu. Kliknięcie miniatury pokazuje większy obraz w rendererze czarno-białym z 256 poziomami szarości; skalowanie podglądu używa interpolacji dwuliniowej zamiast powielania pikseli. Zdalne obrazy są pobierane i konwertowane w tle, maksymalnie cztery naraz, a żądania są uruchamiane dopiero dla widocznych obrazów, żeby nie blokować obsługi okna. Zaawansowane elementy SVG (m.in. CSS, transformacje, filtry i łuki ścieżek `A`) nie są jeszcze obsługiwane.

Formaty obsługiwane przez standardowe dekodery Go (GIF, JPEG, PNG) są konwertowane bezpośrednio. Dla BMP, AVIF, WebP i innych formatów spoza tego zestawu proxy może użyć zewnętrznego programu ImageMagick (`magick` lub `convert`); nie dodaje to biblioteki ani zależności do `go.mod`, ale wymaga programu oraz odpowiedniego kodeka w systemie. Bez niego bezpośredni podgląd części formatów będzie niedostępny.

Linki zwracające załącznik otwierają okno z opcjami **Pobierz**, **I otwórz** i **Anuluj**. Plik jest zapisywany w `XDG_DOWNLOAD_DIR` albo `~/Downloads`; kolizja nazwy tworzy nową nazwę zamiast nadpisywać istniejący plik. **I otwórz** tworzy dodatkową zakładkę pod paskiem adresu. Zakładki można przełączać i zamykać krzyżykiem; zostaje co najmniej jedna.

Odnośniki na stronach są wyświetlane bez numerów indeksowych. Po otwarciu linku przycisk BACK wraca do poprzedniej strony z zachowaniem jej pozycji przewinięcia.
