func lanczosWeight(x, a float64) float64 {
	x = math.Abs(x)
	if x == 0 {
		return 1
	}
	if x >= a {
		return 0
	}
	px := math.Pi * x
	pxa := px / a
	return (math.Sin(px) / px) * (math.Sin(pxa) / pxa)
}

func readableGray(r16, g16, b16 float64) uint8 {
	// Normalizacja z 16-bitowego RGBA (0..65535) do 0..1
	r := r16 / 65535.0
	g := g16 / 65535.0
	b := b16 / 65535.0

	// Luminancja percepcyjna (BT.709)
	lum := 0.2126*r + 0.7152*g + 0.0722*b

	// Lekka krzywa kontrastu wokół 0.5 (styl podglądu czytelnego na LCD)
	// contrast = 1.18 -> wyraźniejsze cienie i światła bez ucinania detali
	const contrast = 1.18
	adjusted := (lum-0.5)*contrast + 0.5
	if adjusted < 0 {
		adjusted = 0
	} else if adjusted > 1 {
		adjusted = 1
	}

	return uint8(math.Round(adjusted * 255.0))
}

func sampleLanczosGray(img image.Image, x, y, filterScaleX, filterScaleY float64) uint8 {
	bounds := img.Bounds()
	const lobes = 3.0
	radiusX := lobes * filterScaleX
	radiusY := lobes * filterScaleY

	startX := int(math.Floor(x-radiusX)) + 1
	endX := int(math.Ceil(x+radiusX)) - 1
	startY := int(math.Floor(y-radiusY)) + 1
	endY := int(math.Ceil(y+radiusY)) - 1

	var red, green, blue, total float64
	for sy := startY; sy <= endY; sy++ {
		wy := lanczosWeight((y-float64(sy))/filterScaleY, lobes)
		if wy == 0 {
			continue
		}
		sampleY := max(bounds.Min.Y, min(sy, bounds.Max.Y-1))
		for sx := startX; sx <= endX; sx++ {
			wx := lanczosWeight((x-float64(sx))/filterScaleX, lobes)
			w := wx * wy
			if w == 0 {
				continue
			}
			sampleX := max(bounds.Min.X, min(sx, bounds.Max.X-1))
			r, g, b, _ := img.At(sampleX, sampleY).RGBA()
			red += float64(r) * w
			green += float64(g) * w
			blue += float64(b) * w
			total += w
		}
	}

	if total == 0 {
		return 0
	}
	return readableGray(red/total, green/total, blue/total)
}