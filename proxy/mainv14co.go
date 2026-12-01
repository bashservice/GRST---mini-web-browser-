package main

import (
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"image"
	_ "image/gif"
	_ "image/jpeg"
	_ "image/png"
	"io"
	"log"
	"math"
	"mime"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"golang.org/x/net/html"
)

const (
	statsFileName         = "stats.json"
	imagePreviewScale     = 4
	imagePreviewMaxWidth  = 180 * imagePreviewScale
	imagePreviewMaxHeight = 96 * imagePreviewScale
)

var outboundHTTPClient = &http.Client{
	Timeout: 12 * time.Second,
	Transport: &http.Transport{
		MaxIdleConns:        64,
		MaxIdleConnsPerHost: 8,
		IdleConnTimeout:     45 * time.Second,
	},
}

var blockedDomains = map[string]bool{
	"doubleclick.net":       true,
	"googlesyndication.com": true,
	"google-analytics.com":  true,
	"googletagmanager.com":  true,
	"gemius.pl":             true,
	"ads.pubmatic.com":      true,
}

var trackingParams = map[string]bool{
	"utm_source":   true,
	"utm_medium":   true,
	"utm_campaign": true,
	"utm_term":     true,
	"utm_content":  true,
	"utm_id":       true,
	"src":          true,
	"tpcc":         true,
	"fbclid":       true,
	"gclid":        true,
}

type Stats struct {
	mu             sync.Mutex
	PagesFetched   int   `json:"pages_fetched"`
	TotalRawBytes  int64 `json:"total_raw_bytes"`
	TotalCleanByte int64 `json:"total_clean_bytes"`
	TotalSavedByte int64 `json:"total_saved_bytes"`
	SkippedImages  int   `json:"skipped_images"`
	SkippedVideos  int   `json:"skipped_videos"`
	SkippedLinks   int   `json:"skipped_links"`
	BlockedDomains int   `json:"blocked_domains"`
}

type FetchResult struct {
	URL            string  `json:"url"`
	RawBytes       int     `json:"raw_bytes"`
	CleanBytes     int     `json:"clean_bytes"`
	SavedBytes     int     `json:"saved_bytes"`
	SavedPct       float64 `json:"saved_pct"`
	SkippedImages  int     `json:"skipped_images"`
	SkippedVideos  int     `json:"skipped_videos"`
	SkippedLinks   int     `json:"skipped_links"`
	BlockedDomains int     `json:"blocked_domains"`
	TextView       string  `json:"text_view"`
}

type ExtractMetrics struct {
	TextView       string
	SkippedImages  int
	SkippedVideos  int
	SkippedLinks   int
	BlockedDomains int
}

var globalStats = &Stats{}

func statsFilePath() string {
	if envPath := os.Getenv("GRST_STATS_FILE"); envPath != "" {
		return envPath
	}
	return statsFileName
}

func loadStats() {
	globalStats.mu.Lock()
	defer globalStats.mu.Unlock()

	data, err := os.ReadFile(statsFilePath())
	if err != nil {
		return
	}
	_ = json.Unmarshal(data, globalStats)
}

func saveStatsLocked() {
	payload, err := json.MarshalIndent(globalStats, "", "  ")
	if err != nil {
		return
	}
	targetPath := statsFilePath()
	tmpFile := targetPath + ".tmp"
	if err := os.WriteFile(tmpFile, payload, 0644); err != nil {
		log.Printf("Błąd zapisu %s: %v", tmpFile, err)
		return
	}
	_ = os.Rename(tmpFile, filepath.Clean(targetPath))
}

func recordBlockedDomainOnly() {
	globalStats.mu.Lock()
	defer globalStats.mu.Unlock()
	globalStats.BlockedDomains++
	saveStatsLocked()
}

func recordStatsAndSave(rawBytes, cleanBytes, savedBytes, imgs, vids, links, blocked int) {
	globalStats.mu.Lock()
	defer globalStats.mu.Unlock()

	globalStats.PagesFetched++
	globalStats.TotalRawBytes += int64(rawBytes)
	globalStats.TotalCleanByte += int64(cleanBytes)
	globalStats.TotalSavedByte += int64(savedBytes)
	globalStats.SkippedImages += imgs
	globalStats.SkippedVideos += vids
	globalStats.SkippedLinks += links
	globalStats.BlockedDomains += blocked

	saveStatsLocked()
}

func isHostBlocked(rawURL string) bool {
	u, err := url.Parse(rawURL)
	if err != nil {
		return false
	}
	host := strings.ToLower(u.Hostname())
	for blocked := range blockedDomains {
		if host == blocked || strings.HasSuffix(host, "."+blocked) {
			return true
		}
	}
	return false
}

func cleanTrackingURL(rawURL string) string {
	u, err := url.Parse(rawURL)
	if err != nil {
		return rawURL
	}
	q := u.Query()
	for param := range q {
		if trackingParams[strings.ToLower(param)] {
			q.Del(param)
		}
	}
	u.RawQuery = q.Encode()
	return u.String()
}

func collapseBlankLines(input string) string {
	lines := strings.Split(input, "\n")
	var out []string
	emptyStreak := 0

	for _, line := range lines {
		trimmedLine := strings.TrimSpace(line)
		cleanedLine := strings.Join(strings.Fields(trimmedLine), " ")
		if cleanedLine == "" {
			emptyStreak++
			if emptyStreak <= 1 {
				out = append(out, "")
			}
			continue
		}
		emptyStreak = 0
		out = append(out, cleanedLine)
	}

	return strings.TrimSpace(strings.Join(out, "\n"))
}

func isSkippableHref(rawHref string) bool {
	trimmed := strings.TrimSpace(rawHref)
	if trimmed == "" || trimmed == "#" {
		return true
	}
	lower := strings.ToLower(trimmed)
	return strings.HasPrefix(lower, "javascript:") || strings.HasPrefix(lower, "mailto:")
}

func encodeImageToN9000BMP(raw []byte) ([]byte, error) {
	var srcImg image.Image
	var err error
	if isSVG(raw) {
		srcImg, err = renderSVG(raw)
	} else {
		srcImg, _, err = image.Decode(bytes.NewReader(raw))
		if err != nil {
			srcImg, err = decodeWithImageMagick(raw)
		}
	}
	if err != nil {
		return nil, err
	}
	b := srcImg.Bounds()
	sw, sh := b.Dx(), b.Dy()
	if sw <= 0 || sh <= 0 {
		return nil, fmt.Errorf("empty image")
	}

	scale := math.Min(float64(imagePreviewScale), math.Min(
		float64(imagePreviewMaxWidth)/float64(sw),
		float64(imagePreviewMaxHeight)/float64(sh),
	))
	dw := max(1, int(math.Round(float64(sw)*scale)))
	dh := max(1, int(math.Round(float64(sh)*scale)))

	rowStride := ((dw*3 + 3) / 4) * 4
	pixelDataSize := rowStride * dh
	fileSize := 54 + pixelDataSize

	var buf bytes.Buffer
	buf.Grow(fileSize)

	// BMP Header (14 B)
	buf.WriteString("BM")
	_ = binary.Write(&buf, binary.LittleEndian, uint32(fileSize))
	_ = binary.Write(&buf, binary.LittleEndian, uint16(0))
	_ = binary.Write(&buf, binary.LittleEndian, uint16(0))
	_ = binary.Write(&buf, binary.LittleEndian, uint32(54))

	// BITMAPINFOHEADER (40 B)
	_ = binary.Write(&buf, binary.LittleEndian, uint32(40))
	_ = binary.Write(&buf, binary.LittleEndian, int32(dw))
	_ = binary.Write(&buf, binary.LittleEndian, int32(dh))
	_ = binary.Write(&buf, binary.LittleEndian, uint16(1))
	_ = binary.Write(&buf, binary.LittleEndian, uint16(24))
	_ = binary.Write(&buf, binary.LittleEndian, uint32(0))
	_ = binary.Write(&buf, binary.LittleEndian, uint32(pixelDataSize))
	_ = binary.Write(&buf, binary.LittleEndian, int32(2835))
	_ = binary.Write(&buf, binary.LittleEndian, int32(2835))
	_ = binary.Write(&buf, binary.LittleEndian, uint32(0))
	_ = binary.Write(&buf, binary.LittleEndian, uint32(0))

	pad := make([]byte, rowStride-dw*3)
	filterScaleX := math.Max(1, float64(sw)/float64(dw))
	filterScaleY := math.Max(1, float64(sh)/float64(dh))
	for y := dh - 1; y >= 0; y-- {
		sourceY := float64(b.Min.Y) + (float64(y)+0.5)*float64(sh)/float64(dh) - 0.5
		for x := 0; x < dw; x++ {
			sourceX := float64(b.Min.X) + (float64(x)+0.5)*float64(sw)/float64(dw) - 0.5
			r, g, bl := sampleCatmullRom(srcImg, sourceX, sourceY, filterScaleX, filterScaleY)
			buf.WriteByte(bl)
			buf.WriteByte(g)
			buf.WriteByte(r)
		}
		if len(pad) > 0 {
			buf.Write(pad)
		}
	}

	return buf.Bytes(), nil
}

func sampleCatmullRom(img image.Image, x, y, filterScaleX, filterScaleY float64) (uint8, uint8, uint8) {
	bounds := img.Bounds()
	radiusX := 2 * filterScaleX
	radiusY := 2 * filterScaleY
	startX := int(math.Floor(x-radiusX)) + 1
	endX := int(math.Ceil(x+radiusX)) - 1
	startY := int(math.Floor(y-radiusY)) + 1
	endY := int(math.Ceil(y+radiusY)) - 1

	var red, green, blue, total float64
	for sy := startY; sy <= endY; sy++ {
		weightY := catmullRomWeight((y-float64(sy))/filterScaleY) / filterScaleY
		if weightY == 0 {
			continue
		}
		sampleY := max(bounds.Min.Y, min(sy, bounds.Max.Y-1))
		for sx := startX; sx <= endX; sx++ {
			weightX := catmullRomWeight((x-float64(sx))/filterScaleX) / filterScaleX
			weight := weightX * weightY
			if weight == 0 {
				continue
			}
			sampleX := max(bounds.Min.X, min(sx, bounds.Max.X-1))
			r, g, b, _ := img.At(sampleX, sampleY).RGBA()
			red += float64(r) * weight
			green += float64(g) * weight
			blue += float64(b) * weight
			total += weight
		}
	}

	if total == 0 {
		return 0, 0, 0
	}
	return clamp8Bit(red / total), clamp8Bit(green / total), clamp8Bit(blue / total)
}

func catmullRomWeight(value float64) float64 {
	value = math.Abs(value)
	switch {
	case value < 1:
		return 1 + value*value*(-2.5+1.5*value)
	case value < 2:
		return 2 + value*(-4+value*(2.5-0.5*value))
	default:
		return 0
	}
}

func clamp8Bit(value float64) uint8 {
	return uint8(math.Round(math.Max(0, math.Min(65535, value)) / 257))
}

func decodeWithImageMagick(raw []byte) (image.Image, error) {
	binaryPath, err := exec.LookPath("magick")
	if err != nil {
		binaryPath, err = exec.LookPath("convert")
		if err != nil {
			return nil, fmt.Errorf("unsupported image format and ImageMagick is unavailable")
		}
	}

	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
	defer cancel()
	args := []string{
		"-limit", "memory", "128MiB",
		"-limit", "map", "256MiB",
		"-thumbnail", fmt.Sprintf("%dx%d", imagePreviewMaxWidth, imagePreviewMaxHeight),
		"-background", "white",
		"-alpha", "remove",
		"-alpha", "off",
		"-",
		"png:-",
	}
	if filepath.Base(binaryPath) == "magick" {
		args = append([]string{"convert"}, args...)
	}
	cmd := exec.CommandContext(ctx, binaryPath, args...)
	cmd.Stdin = bytes.NewReader(raw)
	pngData, err := cmd.Output()
	if err != nil {
		return nil, fmt.Errorf("ImageMagick image conversion failed: %w", err)
	}
	img, _, err := image.Decode(bytes.NewReader(pngData))
	if err != nil {
		return nil, fmt.Errorf("ImageMagick returned invalid image data: %w", err)
	}
	return img, nil
}

func filenameForDownload(disposition, rawURL string) string {
	filename := ""
	if _, params, err := mime.ParseMediaType(disposition); err == nil {
		filename = params["filename"]
	}
	if filename == "" {
		if parsed, err := url.Parse(rawURL); err == nil {
			filename = parsed.Query().Get("file")
			if filename == "" {
				filename = filepath.Base(parsed.Path)
			}
		}
	}
	filename = filepath.Base(strings.TrimSpace(filename))
	if filename == "." || filename == string(filepath.Separator) || filename == "" {
		return "download"
	}
	return filename
}

func isDownloadResponse(contentType, disposition string) bool {
	if mediaType, _, err := mime.ParseMediaType(disposition); err == nil && strings.EqualFold(mediaType, "attachment") {
		return true
	}
	mediaType, _, err := mime.ParseMediaType(contentType)
	if err != nil {
		return contentType != ""
	}
	mediaType = strings.ToLower(mediaType)
	return !strings.HasPrefix(mediaType, "text/") &&
		!strings.HasPrefix(mediaType, "image/") &&
		mediaType != "application/json" &&
		mediaType != "application/xml" &&
		mediaType != "application/xhtml+xml" &&
		mediaType != "application/javascript"
}

func extractLynxView(r io.Reader, baseURL string) ExtractMetrics {
	doc, err := html.Parse(r)
	if err != nil {
		return ExtractMetrics{TextView: "Błąd parsowania HTML: " + err.Error()}
	}

	var out strings.Builder
	linkCounter := 1
	var metrics ExtractMetrics

	resolveURL := func(rawHref string) string {
		trimmed := strings.TrimSpace(rawHref)
		if trimmed == "" {
			return ""
		}
		base, err := url.Parse(baseURL)
		if err != nil {
			return trimmed
		}
		ref, err := url.Parse(trimmed)
		if err != nil {
			return trimmed
		}
		return base.ResolveReference(ref).String()
	}

	var walk func(*html.Node)
	walk = func(n *html.Node) {
		if n.Type == html.ElementNode {
			switch n.Data {
			case "script", "style", "noscript", "svg":
				return
			case "h1", "h2", "h3", "p", "li", "br":
				out.WriteString("\n")
			case "img":
				rawSrc := getAttr(n, "src")
				if rawSrc == "" {
					rawSrc = getAttr(n, "data-src")
				}
				src := resolveURL(rawSrc)
				if isSkippableHref(src) {
					metrics.SkippedImages++
					return
				}
				if isHostBlocked(src) {
					metrics.BlockedDomains++
					return
				}
				src = cleanTrackingURL(src)
				alt := strings.Join(strings.Fields(getAttr(n, "alt")), " ")
				if alt == "" {
					alt = "obraz"
				}
				metrics.SkippedImages++
				fmt.Fprintf(&out, "\n[OBRAZ: %s -> %s]\n", alt, src)
				return
			case "video":
				src := resolveURL(getAttr(n, "src"))
				if isSkippableHref(src) {
					metrics.SkippedVideos++
					return
				}
				if isHostBlocked(src) {
					metrics.BlockedDomains++
					return
				}
				src = cleanTrackingURL(src)
				metrics.SkippedVideos++
				fmt.Fprintf(&out, "\n[WIDEO -> %s]\n", src)
				return
			case "a":
				rawHref := getAttr(n, "href")
				label := strings.Join(strings.Fields(collectText(n)), " ")
				if isSkippableHref(rawHref) {
					metrics.SkippedLinks++
					if label != "" {
						out.WriteString(" " + label + " ")
					}
					return
				}

				resolved := resolveURL(rawHref)
				if isHostBlocked(resolved) {
					metrics.BlockedDomains++
					return
				}
				resolved = cleanTrackingURL(resolved)

				if label == "" {
					metrics.SkippedLinks++
					return
				}
				fmt.Fprintf(&out, "\n[%d: %s -> %s]\n", linkCounter, label, resolved)
				linkCounter++
				return
			}
		}

		if n.Type == html.TextNode {
			txt := strings.Join(strings.Fields(n.Data), " ")
			if txt != "" {
				out.WriteString(txt + " ")
			}
		}

		for c := n.FirstChild; c != nil; c = c.NextSibling {
			walk(c)
		}
	}

	walk(doc)
	metrics.TextView = collapseBlankLines(out.String())
	return metrics
}

func getAttr(n *html.Node, key string) string {
	for _, a := range n.Attr {
		if a.Key == key {
			return a.Val
		}
	}
	return ""
}

func collectText(n *html.Node) string {
	var b strings.Builder
	var f func(*html.Node)
	f = func(node *html.Node) {
		if node.Type == html.TextNode {
			b.WriteString(node.Data)
		}
		for c := node.FirstChild; c != nil; c = c.NextSibling {
			f(c)
		}
	}
	f(n)
	return b.String()
}

func fetchHandler(w http.ResponseWriter, r *http.Request) {
	target := r.URL.Query().Get("url")
	if target == "" {
		http.Error(w, "Podaj parametr ?url=", http.StatusBadRequest)
		return
	}

	if isHostBlocked(target) {
		recordBlockedDomainOnly()
		http.Error(w, "Domena zablokowana przez GRST", http.StatusForbidden)
		return
	}

	var rawBody []byte
	var contentType string
	var contentDisposition string
	var err error
	if strings.HasPrefix(strings.ToLower(target), "data:") {
		rawBody, err = decodeSVGDataURI(target)
		if err != nil {
			http.Error(w, "Błędny obraz data URI: "+err.Error(), http.StatusBadRequest)
			return
		}
		contentType = "image/svg+xml"
	} else {
		req, err := http.NewRequest(http.MethodGet, target, nil)
		if err != nil {
			http.Error(w, "Błędny URL: "+err.Error(), http.StatusBadRequest)
			return
		}
		req.Header.Set("User-Agent", "GRST/0.5")

		resp, err := outboundHTTPClient.Do(req)
		if err != nil {
			http.Error(w, "Błąd pobierania: "+err.Error(), http.StatusBadGateway)
			return
		}
		defer resp.Body.Close()

		rawBody, err = io.ReadAll(resp.Body)
		if err != nil {
			http.Error(w, "Błąd odczytu ciała: "+err.Error(), http.StatusInternalServerError)
			return
		}
		contentType = strings.ToLower(resp.Header.Get("Content-Type"))
		contentDisposition = resp.Header.Get("Content-Disposition")
	}

	if r.URL.Query().Get("bmp") != "1" && isDownloadResponse(contentType, contentDisposition) {
		w.Header().Set("X-GRST-Download", "1")
		w.Header().Set("X-GRST-Filename", url.QueryEscape(filenameForDownload(contentDisposition, target)))
		w.Header().Set("Content-Type", contentType)
		_, _ = w.Write(rawBody)
		return
	}
	if r.URL.Query().Get("raw") == "1" &&
		r.URL.Query().Get("bmp") != "1" &&
		strings.HasPrefix(contentType, "image/") {
		fmt.Fprintf(w, "[OBRAZ: %s -> %s]\n", filenameForDownload(contentDisposition, target), target)
		return
	}

	if r.URL.Query().Get("bmp") == "1" || strings.HasPrefix(contentType, "image/") {
		bmpData, conversionErr := encodeImageToN9000BMP(rawBody)
		if conversionErr == nil {
			w.Header().Set("Content-Type", "image/bmp")
			_, _ = w.Write(bmpData)
			return
		}
		if strings.HasPrefix(strings.ToLower(target), "data:") {
			http.Error(w, "Nie można przekonwertować obrazu SVG: "+conversionErr.Error(), http.StatusBadRequest)
			return
		}
		if strings.HasPrefix(contentType, "image/") || strings.HasPrefix(contentType, "application/octet-stream") {
			w.Header().Set("Content-Type", contentType)
			_, _ = w.Write(rawBody)
			return
		}
	}

	m := extractLynxView(strings.NewReader(string(rawBody)), target)
	rawBytes := len(rawBody)
	cleanBytes := len(m.TextView)
	savedBytes := rawBytes - cleanBytes
	if savedBytes < 0 {
		savedBytes = 0
	}

	recordStatsAndSave(rawBytes, cleanBytes, savedBytes, m.SkippedImages, m.SkippedVideos, m.SkippedLinks, m.BlockedDomains)
	log.Printf("URL=%s | raw=%dB | clean=%dB | saved=%dB | img=%d | vid=%d | skipLinks=%d | blocked=%d",
		target, rawBytes, cleanBytes, savedBytes, m.SkippedImages, m.SkippedVideos, m.SkippedLinks, m.BlockedDomains)

	if r.URL.Query().Get("raw") == "1" {
		w.Header().Set("Content-Type", "text/plain; charset=utf-8")
		_, _ = w.Write([]byte(m.TextView + "\n"))
		return
	}

	var savedPct float64
	if rawBytes > 0 {
		savedPct = float64(savedBytes) / float64(rawBytes) * 100.0
	}

	res := FetchResult{
		URL:            target,
		RawBytes:       rawBytes,
		CleanBytes:     cleanBytes,
		SavedBytes:     savedBytes,
		SavedPct:       savedPct,
		SkippedImages:  m.SkippedImages,
		SkippedVideos:  m.SkippedVideos,
		SkippedLinks:   m.SkippedLinks,
		BlockedDomains: m.BlockedDomains,
		TextView:       m.TextView,
	}

	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	_ = json.NewEncoder(w).Encode(res)
}

func statsHandler(w http.ResponseWriter, r *http.Request) {
	globalStats.mu.Lock()
	defer globalStats.mu.Unlock()

	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	_ = json.NewEncoder(w).Encode(globalStats)
}

func main() {
	loadStats()
	http.HandleFunc("/fetch", fetchHandler)
	http.HandleFunc("/stats", statsHandler)
	fmt.Println("GRST Proxy działa na http://127.0.0.1:8080 (endpointy: /fetch oraz /stats)")
	log.Fatal(http.ListenAndServe("127.0.0.1:8080", nil))
}
