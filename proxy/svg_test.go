package main

import (
	"encoding/base64"
	"image/color"
	"net/http/httptest"
	"net/url"
	"testing"
)

func TestRenderSVGRectAndViewBox(t *testing.T) {
	raw := []byte(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50"><rect x="10" y="5" width="30" height="20" fill="#000"/></svg>`)
	img, err := renderSVG(raw)
	if err != nil {
		t.Fatal(err)
	}
	if got := img.Bounds().Size(); got.X != 720 || got.Y != 360 {
		t.Fatalf("unexpected output dimensions: %v", got)
	}
	if got := color.RGBAModel.Convert(img.At(150, 100)).(color.RGBA); got.R > 20 || got.G > 20 || got.B > 20 {
		t.Fatalf("expected filled black pixel, got %#v", got)
	}
	if got := color.RGBAModel.Convert(img.At(500, 300)).(color.RGBA); got.R < 240 || got.G < 240 || got.B < 240 {
		t.Fatalf("expected white background, got %#v", got)
	}
}

func TestRenderSVGPath(t *testing.T) {
	raw := []byte(`<svg width="40" height="40"><path d="M5 5 H35 V35 H5 Z" fill="black"/></svg>`)
	img, err := renderSVG(raw)
	if err != nil {
		t.Fatal(err)
	}
	if got := color.RGBAModel.Convert(img.At(192, 192)).(color.RGBA); got.R > 20 {
		t.Fatalf("expected filled path pixel to be black, got %#v", got)
	}
}

func TestDecodeSVGDataURI(t *testing.T) {
	svg := `<svg width="1" height="1"/>`
	encoded := base64.StdEncoding.EncodeToString([]byte(svg))
	got, err := decodeSVGDataURI("data:image/svg+xml;base64," + encoded)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != svg {
		t.Fatalf("unexpected decoded SVG: %q", got)
	}
}

func TestEncodeSVGToBMP(t *testing.T) {
	bmp, err := encodeImageToN9000BMP([]byte(`<svg width="20" height="10"><circle cx="10" cy="5" r="4" fill="black"/></svg>`))
	if err != nil {
		t.Fatal(err)
	}
	if len(bmp) < 54 || string(bmp[:2]) != "BM" {
		t.Fatal("SVG did not produce a BMP image")
	}
}

func TestFetchHandlerConvertsSVGDataURIToBMP(t *testing.T) {
	svg := `<svg width="20" height="10"><rect width="20" height="10" fill="black"/></svg>`
	query := url.Values{
		"url": {"data:image/svg+xml," + svg},
		"bmp": {"1"},
	}
	request := httptest.NewRequest("GET", "/fetch?"+query.Encode(), nil)
	response := httptest.NewRecorder()

	fetchHandler(response, request)

	if response.Code != 200 {
		t.Fatalf("unexpected status: %d (%s)", response.Code, response.Body.String())
	}
	if response.Header().Get("Content-Type") != "image/bmp" || response.Body.Len() < 54 || response.Body.String()[:2] != "BM" {
		t.Fatal("data SVG did not produce a BMP response")
	}
}

func TestRenderSVGRejectsUnsupportedPathCommand(t *testing.T) {
	_, err := renderSVG([]byte(`<svg width="20" height="20"><path d="M1 1 A2 2 0 0 1 4 4"/></svg>`))
	if err == nil {
		t.Fatal("expected unsupported arc command to return an error")
	}
}
