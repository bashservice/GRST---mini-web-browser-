package main

import (
	"bytes"
	"encoding/binary"
	"image"
	"image/color"
	"image/jpeg"
	"image/png"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os/exec"
	"testing"
)

func TestFetchHandlerReturnsAttachmentMetadataInsteadOfBinaryHTML(t *testing.T) {
	payload := []byte("sample download bytes")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "image/bmp")
		w.Header().Set("Content-Disposition", `attachment; filename="sample.bmp"`)
		_, _ = w.Write(payload)
	}))
	defer server.Close()

	oldClient := outboundHTTPClient
	outboundHTTPClient = server.Client()
	defer func() { outboundHTTPClient = oldClient }()

	query := url.Values{"url": {server.URL + "/download.php"}, "raw": {"1"}}
	request := httptest.NewRequest(http.MethodGet, "/fetch?"+query.Encode(), nil)
	response := httptest.NewRecorder()
	fetchHandler(response, request)

	if response.Code != http.StatusOK {
		t.Fatalf("unexpected status: %d", response.Code)
	}
	if response.Header().Get("X-GRST-Download") != "1" {
		t.Fatal("attachment was not marked as a download")
	}
	if got := response.Header().Get("X-GRST-Filename"); got != "sample.bmp" {
		t.Fatalf("unexpected download filename: %q", got)
	}
	if !bytes.Equal(response.Body.Bytes(), payload) {
		t.Fatal("download bytes were changed")
	}
}

func TestFetchHandlerReturnsImageMarkerForRawImagePage(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "image/bmp")
		_, _ = w.Write([]byte("not-decoded-in-raw-mode"))
	}))
	defer server.Close()

	oldClient := outboundHTTPClient
	outboundHTTPClient = server.Client()
	defer func() { outboundHTTPClient = oldClient }()

	query := url.Values{"url": {server.URL + "/sample.bmp"}, "raw": {"1"}}
	request := httptest.NewRequest(http.MethodGet, "/fetch?"+query.Encode(), nil)
	response := httptest.NewRecorder()
	fetchHandler(response, request)

	if got := response.Body.String(); got != "[OBRAZ: sample.bmp -> "+server.URL+"/sample.bmp]\n" {
		t.Fatalf("unexpected image page response: %q", got)
	}
}

func TestFetchHandlerScalesBMPPreview(t *testing.T) {
	if _, err := exec.LookPath("magick"); err != nil {
		if _, err := exec.LookPath("convert"); err != nil {
			t.Skip("ImageMagick is required to decode BMP previews")
		}
	}

	payload := testBMP24(320, 160)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "image/bmp")
		_, _ = w.Write(payload)
	}))
	defer server.Close()

	oldClient := outboundHTTPClient
	outboundHTTPClient = server.Client()
	defer func() { outboundHTTPClient = oldClient }()

	query := url.Values{"url": {server.URL + "/sample.bmp"}, "bmp": {"1"}}
	request := httptest.NewRequest(http.MethodGet, "/fetch?"+query.Encode(), nil)
	response := httptest.NewRecorder()
	fetchHandler(response, request)

	if response.Code != http.StatusOK {
		t.Fatalf("unexpected status: %d (%s)", response.Code, response.Body.String())
	}
	result := response.Body.Bytes()
	if len(result) < 54 || !bytes.Equal(result[:2], []byte("BM")) {
		t.Fatal("preview response is not a BMP")
	}
	width := int32(binary.LittleEndian.Uint32(result[18:22]))
	height := int32(binary.LittleEndian.Uint32(result[22:26]))
	if width != 720 || height != 360 {
		t.Fatalf("expected 4x preview dimensions 720x360, got %dx%d", width, height)
	}
}

func TestFetchHandlerConvertsJPEGPreviewWithStandardDecoder(t *testing.T) {
	payload := testJPEG(t, 320, 160)
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "image/jpeg")
		_, _ = w.Write(payload)
	}))
	defer server.Close()

	oldClient := outboundHTTPClient
	outboundHTTPClient = server.Client()
	defer func() { outboundHTTPClient = oldClient }()

	query := url.Values{"url": {server.URL + "/sample.jpeg"}, "bmp": {"1"}}
	request := httptest.NewRequest(http.MethodGet, "/fetch?"+query.Encode(), nil)
	response := httptest.NewRecorder()
	fetchHandler(response, request)

	if response.Code != http.StatusOK {
		t.Fatalf("unexpected status: %d (%s)", response.Code, response.Body.String())
	}
	result := response.Body.Bytes()
	if response.Header().Get("Content-Type") != "image/bmp" || len(result) < 54 || !bytes.Equal(result[:2], []byte("BM")) {
		t.Fatal("JPEG preview was not converted to BMP")
	}
	width := int32(binary.LittleEndian.Uint32(result[18:22]))
	height := int32(binary.LittleEndian.Uint32(result[22:26]))
	if width != 720 || height != 360 {
		t.Fatalf("expected 4x preview dimensions 720x360, got %dx%d", width, height)
	}
}

func TestEncodeImageToBMPUpscalesSmallImagesFourTimes(t *testing.T) {
	bmp, err := encodeImageToN9000BMP(testJPEG(t, 40, 20))
	if err != nil {
		t.Fatal(err)
	}
	width := int32(binary.LittleEndian.Uint32(bmp[18:22]))
	height := int32(binary.LittleEndian.Uint32(bmp[22:26]))
	if width != 160 || height != 80 {
		t.Fatalf("expected 4x dimensions 160x80, got %dx%d", width, height)
	}
}

func TestEncodeImageToBMPUsesSmoothUpscaling(t *testing.T) {
	img := image.NewRGBA(image.Rect(0, 0, 2, 1))
	img.Set(0, 0, color.Black)
	img.Set(1, 0, color.White)
	var encoded bytes.Buffer
	if err := png.Encode(&encoded, img); err != nil {
		t.Fatal(err)
	}

	bmp, err := encodeImageToN9000BMP(encoded.Bytes())
	if err != nil {
		t.Fatal(err)
	}
	if width := binary.LittleEndian.Uint32(bmp[18:22]); width != 8 {
		t.Fatalf("expected 4x width 8, got %d", width)
	}

	hasIntermediateGray := false
	for x := 0; x < 8; x++ {
		red := bmp[54+x*3+2]
		if red > 0 && red < 255 {
			hasIntermediateGray = true
			break
		}
	}
	if !hasIntermediateGray {
		t.Fatal("upscaled image should contain interpolated gray pixels")
	}
}

func testJPEG(t *testing.T, width, height int) []byte {
	t.Helper()
	img := image.NewRGBA(image.Rect(0, 0, width, height))
	for y := 0; y < height; y++ {
		for x := 0; x < width; x++ {
			img.Set(x, y, color.RGBA{R: uint8(x), G: uint8(y), B: 100, A: 255})
		}
	}
	var encoded bytes.Buffer
	if err := jpeg.Encode(&encoded, img, &jpeg.Options{Quality: 80}); err != nil {
		t.Fatal(err)
	}
	return encoded.Bytes()
}

func testBMP24(width, height int32) []byte {
	rowStride := (int(width)*3 + 3) &^ 3
	imageSize := rowStride * int(height)
	bmp := make([]byte, 54+imageSize)
	copy(bmp[:2], "BM")
	binary.LittleEndian.PutUint32(bmp[2:6], uint32(len(bmp)))
	binary.LittleEndian.PutUint32(bmp[10:14], 54)
	binary.LittleEndian.PutUint32(bmp[14:18], 40)
	binary.LittleEndian.PutUint32(bmp[18:22], uint32(width))
	binary.LittleEndian.PutUint32(bmp[22:26], uint32(height))
	binary.LittleEndian.PutUint16(bmp[26:28], 1)
	binary.LittleEndian.PutUint16(bmp[28:30], 24)
	binary.LittleEndian.PutUint32(bmp[34:38], uint32(imageSize))
	return bmp
}
