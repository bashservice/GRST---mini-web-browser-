package main

import (
	"bytes"
	"encoding/base64"
	"encoding/xml"
	"fmt"
	"image"
	"image/color"
	"math"
	"net/url"
	"regexp"
	"strconv"
	"strings"
)

type svgElement struct {
	XMLName  xml.Name
	Attrs    []xml.Attr   `xml:",any,attr"`
	Children []svgElement `xml:",any"`
}

type svgPoint struct {
	x float64
	y float64
}

type svgStyle struct {
	fill        color.RGBA
	fillEnabled bool
	stroke      color.RGBA
	strokeOn    bool
	strokeWidth float64
	opacity     float64
}

type svgRenderer struct {
	img            *image.RGBA
	minX, minY     float64
	scale, offsetX float64
	offsetY        float64
}

var svgPathToken = regexp.MustCompile(`[A-Za-z]|[-+]?(?:[0-9]*\.)?[0-9]+(?:[eE][-+]?[0-9]+)?`)
var svgNumber = regexp.MustCompile(`[-+]?(?:[0-9]*\.)?[0-9]+(?:[eE][-+]?[0-9]+)?`)

func renderSVG(raw []byte) (image.Image, error) {
	var root svgElement
	if err := xml.Unmarshal(raw, &root); err != nil {
		return nil, fmt.Errorf("invalid SVG: %w", err)
	}
	if root.XMLName.Local != "svg" {
		return nil, fmt.Errorf("document root is not svg")
	}

	attrs := svgAttributes(root)
	viewBox, hasViewBox := parseSVGNumbers(attrs["viewbox"])
	if hasViewBox && len(viewBox) != 4 {
		return nil, fmt.Errorf("invalid SVG viewBox")
	}
	width, widthOK := parseSVGLength(attrs["width"])
	height, heightOK := parseSVGLength(attrs["height"])
	if hasViewBox {
		if !widthOK {
			width = viewBox[2]
		}
		if !heightOK {
			height = viewBox[3]
		}
	}
	if !widthOK && !hasViewBox || !heightOK && !hasViewBox || width <= 0 || height <= 0 {
		return nil, fmt.Errorf("SVG must specify a positive width and height or viewBox")
	}

	minX, minY := 0.0, 0.0
	if hasViewBox {
		minX, minY = viewBox[0], viewBox[1]
		width, height = viewBox[2], viewBox[3]
	}
	if width <= 0 || height <= 0 {
		return nil, fmt.Errorf("invalid SVG dimensions")
	}

	scale := math.Min(
		float64(imagePreviewMaxWidth)/width,
		float64(imagePreviewMaxHeight)/height,
	)
	outW := max(1, int(math.Round(width*scale)))
	outH := max(1, int(math.Round(height*scale)))
	img := image.NewRGBA(image.Rect(0, 0, outW, outH))
	for i := 0; i < len(img.Pix); i += 4 {
		img.Pix[i], img.Pix[i+1], img.Pix[i+2], img.Pix[i+3] = 255, 255, 255, 255
	}

	renderer := svgRenderer{
		img:     img,
		minX:    minX,
		minY:    minY,
		scale:   scale,
		offsetX: (float64(outW) - width*scale) / 2,
		offsetY: (float64(outH) - height*scale) / 2,
	}
	defaultStyle := svgStyle{
		fill:        color.RGBA{A: 255},
		fillEnabled: true,
		strokeWidth: 1,
		opacity:     1,
	}
	rootStyle, err := parseSVGStyle(attrs, defaultStyle)
	if err != nil {
		return nil, err
	}
	for _, child := range root.Children {
		if err := renderer.drawElement(child, rootStyle); err != nil {
			return nil, err
		}
	}
	return img, nil
}

func isSVG(raw []byte) bool {
	decoder := xml.NewDecoder(bytes.NewReader(raw))
	for {
		token, err := decoder.Token()
		if err != nil {
			return false
		}
		if start, ok := token.(xml.StartElement); ok {
			return start.Name.Local == "svg"
		}
	}
}

func svgAttributes(element svgElement) map[string]string {
	attrs := make(map[string]string, len(element.Attrs))
	for _, attr := range element.Attrs {
		attrs[strings.ToLower(attr.Name.Local)] = strings.TrimSpace(attr.Value)
	}
	if style, ok := attrs["style"]; ok {
		for _, declaration := range strings.Split(style, ";") {
			key, value, found := strings.Cut(declaration, ":")
			if found {
				attrs[strings.ToLower(strings.TrimSpace(key))] = strings.TrimSpace(value)
			}
		}
	}
	return attrs
}

func parseSVGLength(value string) (float64, bool) {
	value = strings.TrimSpace(value)
	if value == "" || strings.HasSuffix(value, "%") {
		return 0, false
	}
	value = strings.TrimSuffix(value, "px")
	n, err := strconv.ParseFloat(strings.TrimSpace(value), 64)
	return n, err == nil && !math.IsNaN(n) && !math.IsInf(n, 0)
}

func parseSVGNumbers(value string) ([]float64, bool) {
	matches := svgNumber.FindAllString(value, -1)
	if len(matches) == 0 {
		return nil, false
	}
	numbers := make([]float64, 0, len(matches))
	for _, match := range matches {
		n, err := strconv.ParseFloat(match, 64)
		if err != nil || math.IsNaN(n) || math.IsInf(n, 0) {
			return nil, false
		}
		numbers = append(numbers, n)
	}
	return numbers, true
}

func svgColor(value string) (color.RGBA, bool, error) {
	value = strings.ToLower(strings.TrimSpace(value))
	if value == "" || value == "none" {
		return color.RGBA{}, false, nil
	}
	if value == "transparent" {
		return color.RGBA{}, true, nil
	}
	named := map[string]color.RGBA{
		"black":   {R: 0, G: 0, B: 0, A: 255},
		"white":   {R: 255, G: 255, B: 255, A: 255},
		"red":     {R: 255, G: 0, B: 0, A: 255},
		"green":   {R: 0, G: 128, B: 0, A: 255},
		"blue":    {R: 0, G: 0, B: 255, A: 255},
		"yellow":  {R: 255, G: 255, B: 0, A: 255},
		"gray":    {R: 128, G: 128, B: 128, A: 255},
		"grey":    {R: 128, G: 128, B: 128, A: 255},
		"magenta": {R: 255, G: 0, B: 255, A: 255},
		"cyan":    {R: 0, G: 255, B: 255, A: 255},
	}
	if c, ok := named[value]; ok {
		return c, true, nil
	}
	if strings.HasPrefix(value, "#") {
		hex := value[1:]
		if len(hex) == 3 || len(hex) == 4 {
			var expanded strings.Builder
			for _, ch := range hex {
				expanded.WriteRune(ch)
				expanded.WriteRune(ch)
			}
			hex = expanded.String()
		}
		if len(hex) != 6 && len(hex) != 8 {
			return color.RGBA{}, false, fmt.Errorf("unsupported SVG color %q", value)
		}
		components := make([]uint8, len(hex)/2)
		for i := range components {
			n, err := strconv.ParseUint(hex[i*2:i*2+2], 16, 8)
			if err != nil {
				return color.RGBA{}, false, fmt.Errorf("unsupported SVG color %q", value)
			}
			components[i] = uint8(n)
		}
		alpha := uint8(255)
		if len(components) == 4 {
			alpha = components[3]
		}
		return color.RGBA{R: components[0], G: components[1], B: components[2], A: alpha}, true, nil
	}
	if strings.HasPrefix(value, "rgb(") && strings.HasSuffix(value, ")") {
		values, ok := parseSVGNumbers(value[4 : len(value)-1])
		if ok && len(values) == 3 {
			for i := range values {
				values[i] = math.Max(0, math.Min(255, values[i]))
			}
			return color.RGBA{R: uint8(values[0]), G: uint8(values[1]), B: uint8(values[2]), A: 255}, true, nil
		}
	}
	return color.RGBA{}, false, fmt.Errorf("unsupported SVG color %q", value)
}

func (r *svgRenderer) drawElement(element svgElement, inherited svgStyle) error {
	tag := strings.ToLower(element.XMLName.Local)
	if tag == "defs" || tag == "metadata" || tag == "title" || tag == "desc" || tag == "style" {
		return nil
	}
	attrs := svgAttributes(element)
	if attrs["transform"] != "" || attrs["clip-path"] != "" || attrs["mask"] != "" || attrs["filter"] != "" {
		return fmt.Errorf("unsupported SVG attributes on <%s>", tag)
	}
	switch tag {
	case "svg", "g", "a", "rect", "circle", "ellipse", "polygon", "polyline", "line", "path":
	default:
		return fmt.Errorf("unsupported SVG element <%s>", tag)
	}
	style, err := parseSVGStyle(attrs, inherited)
	if err != nil {
		return fmt.Errorf("SVG <%s>: %w", tag, err)
	}

	var polygons [][]svgPoint
	var closed []bool
	switch tag {
	case "rect":
		x, _ := parseSVGLength(attrs["x"])
		y, _ := parseSVGLength(attrs["y"])
		w, _ := parseSVGLength(attrs["width"])
		h, _ := parseSVGLength(attrs["height"])
		if w > 0 && h > 0 {
			polygons, closed = [][]svgPoint{{{x, y}, {x + w, y}, {x + w, y + h}, {x, y + h}}}, []bool{true}
		}
	case "circle", "ellipse":
		cx, _ := parseSVGLength(attrs["cx"])
		cy, _ := parseSVGLength(attrs["cy"])
		rx, _ := parseSVGLength(attrs["r"])
		ry := rx
		if tag == "ellipse" {
			rx, _ = parseSVGLength(attrs["rx"])
			ry, _ = parseSVGLength(attrs["ry"])
		}
		if rx > 0 && ry > 0 {
			polygon := make([]svgPoint, 48)
			for i := range polygon {
				angle := 2 * math.Pi * float64(i) / float64(len(polygon))
				polygon[i] = svgPoint{cx + math.Cos(angle)*rx, cy + math.Sin(angle)*ry}
			}
			polygons, closed = [][]svgPoint{polygon}, []bool{true}
		}
	case "polygon", "polyline":
		numbers, ok := parseSVGNumbers(attrs["points"])
		if ok && len(numbers) >= 4 && len(numbers)%2 == 0 {
			polygon := make([]svgPoint, 0, len(numbers)/2)
			for i := 0; i < len(numbers); i += 2 {
				polygon = append(polygon, svgPoint{numbers[i], numbers[i+1]})
			}
			polygons, closed = [][]svgPoint{polygon}, []bool{tag == "polygon"}
		}
	case "line":
		x1, _ := parseSVGLength(attrs["x1"])
		y1, _ := parseSVGLength(attrs["y1"])
		x2, _ := parseSVGLength(attrs["x2"])
		y2, _ := parseSVGLength(attrs["y2"])
		polygons, closed = [][]svgPoint{{{x1, y1}, {x2, y2}}}, []bool{false}
	case "path":
		polygons, closed, err = parseSVGPath(attrs["d"])
		if err != nil {
			return err
		}
	}

	for i, polygon := range polygons {
		points := make([]svgPoint, len(polygon))
		for j, point := range polygon {
			points[j] = r.transform(point)
		}
		isClosed := i < len(closed) && closed[i]
		if style.fillEnabled && len(points) >= 3 {
			r.fillPolygon(points, withOpacity(style.fill, style.opacity))
		}
		if style.strokeOn && len(points) >= 2 {
			r.strokePolyline(points, isClosed, withOpacity(style.stroke, style.opacity), style.strokeWidth*r.scale)
		}
	}

	for _, child := range element.Children {
		if err := r.drawElement(child, style); err != nil {
			return err
		}
	}
	return nil
}

func parseSVGStyle(attrs map[string]string, inherited svgStyle) (svgStyle, error) {
	style := inherited
	if value, ok := attrs["fill"]; ok {
		var err error
		style.fill, style.fillEnabled, err = svgColor(value)
		if err != nil {
			return style, err
		}
	}
	if value, ok := attrs["stroke"]; ok {
		var err error
		style.stroke, style.strokeOn, err = svgColor(value)
		if err != nil {
			return style, err
		}
	}
	if value, ok := attrs["stroke-width"]; ok {
		width, valid := parseSVGLength(value)
		if !valid || width < 0 {
			return style, fmt.Errorf("invalid stroke-width %q", value)
		}
		style.strokeWidth = width
	}
	for key, multiply := range map[string]bool{"opacity": true, "fill-opacity": false, "stroke-opacity": false} {
		if value, ok := attrs[key]; ok {
			alpha, err := strconv.ParseFloat(value, 64)
			if err != nil || math.IsNaN(alpha) || math.IsInf(alpha, 0) {
				return style, fmt.Errorf("invalid %s %q", key, value)
			}
			alpha = math.Max(0, math.Min(1, alpha))
			if multiply {
				style.opacity *= alpha
			} else if key == "fill-opacity" {
				style.fill.A = uint8(float64(style.fill.A) * alpha)
			} else {
				style.stroke.A = uint8(float64(style.stroke.A) * alpha)
			}
		}
	}
	return style, nil
}

func withOpacity(c color.RGBA, opacity float64) color.RGBA {
	c.A = uint8(float64(c.A) * opacity)
	return c
}

func (r *svgRenderer) transform(p svgPoint) svgPoint {
	return svgPoint{
		x: (p.x-r.minX)*r.scale + r.offsetX,
		y: (p.y-r.minY)*r.scale + r.offsetY,
	}
}

func (r *svgRenderer) fillPolygon(points []svgPoint, fill color.RGBA) {
	if fill.A == 0 {
		return
	}
	minX, maxX := points[0].x, points[0].x
	minY, maxY := points[0].y, points[0].y
	for _, point := range points[1:] {
		minX, maxX = math.Min(minX, point.x), math.Max(maxX, point.x)
		minY, maxY = math.Min(minY, point.y), math.Max(maxY, point.y)
	}
	x0 := max(0, int(math.Floor(minX)))
	x1 := min(r.img.Bounds().Dx(), int(math.Ceil(maxX)))
	y0 := max(0, int(math.Floor(minY)))
	y1 := min(r.img.Bounds().Dy(), int(math.Ceil(maxY)))
	for y := y0; y < y1; y++ {
		for x := x0; x < x1; x++ {
			if pointInSVGPolygon(float64(x)+0.5, float64(y)+0.5, points) {
				r.blendPixel(x, y, fill)
			}
		}
	}
}

func pointInSVGPolygon(x, y float64, points []svgPoint) bool {
	inside := false
	for i, j := 0, len(points)-1; i < len(points); j, i = i, i+1 {
		a, b := points[i], points[j]
		if (a.y > y) != (b.y > y) && x < (b.x-a.x)*(y-a.y)/(b.y-a.y)+a.x {
			inside = !inside
		}
	}
	return inside
}

func (r *svgRenderer) strokePolyline(points []svgPoint, closed bool, stroke color.RGBA, width float64) {
	if stroke.A == 0 {
		return
	}
	radius := max(0, int(math.Floor(width/2)))
	segments := len(points) - 1
	if closed {
		segments++
	}
	for i := 0; i < segments; i++ {
		a, b := points[i%len(points)], points[(i+1)%len(points)]
		x0, y0 := int(math.Round(a.x)), int(math.Round(a.y))
		x1, y1 := int(math.Round(b.x)), int(math.Round(b.y))
		dx, dy := abs(x1-x0), -abs(y1-y0)
		sx, sy := -1, -1
		if x0 < x1 {
			sx = 1
		}
		if y0 < y1 {
			sy = 1
		}
		err := dx + dy
		for {
			for oy := -radius; oy <= radius; oy++ {
				for ox := -radius; ox <= radius; ox++ {
					r.blendPixel(x0+ox, y0+oy, stroke)
				}
			}
			if x0 == x1 && y0 == y1 {
				break
			}
			e2 := 2 * err
			if e2 >= dy {
				err += dy
				x0 += sx
			}
			if e2 <= dx {
				err += dx
				y0 += sy
			}
		}
	}
}

func (r *svgRenderer) blendPixel(x, y int, src color.RGBA) {
	if !image.Pt(x, y).In(r.img.Bounds()) || src.A == 0 {
		return
	}
	dst := r.img.RGBAAt(x, y)
	alpha := uint32(src.A)
	inv := 255 - alpha
	r.img.SetRGBA(x, y, color.RGBA{
		R: uint8((uint32(src.R)*alpha + uint32(dst.R)*inv) / 255),
		G: uint8((uint32(src.G)*alpha + uint32(dst.G)*inv) / 255),
		B: uint8((uint32(src.B)*alpha + uint32(dst.B)*inv) / 255),
		A: 255,
	})
}

func parseSVGPath(data string) ([][]svgPoint, []bool, error) {
	tokenLocations := svgPathToken.FindAllStringIndex(data, -1)
	tokens := make([]string, 0, len(tokenLocations))
	last := 0
	for _, location := range tokenLocations {
		if strings.Trim(data[last:location[0]], " \t\r\n,") != "" {
			return nil, nil, fmt.Errorf("unsupported SVG path syntax")
		}
		tokens = append(tokens, data[location[0]:location[1]])
		last = location[1]
	}
	if strings.Trim(data[last:], " \t\r\n,") != "" {
		return nil, nil, fmt.Errorf("unsupported SVG path syntax")
	}

	var paths [][]svgPoint
	var closed []bool
	var currentPath []svgPoint
	var current svgPoint
	var previousControl svgPoint
	var previousCommand byte
	command := byte(0)
	index := 0
	readNumber := func() (float64, error) {
		if index >= len(tokens) || len(tokens[index]) == 1 && (tokens[index][0] < '0' || tokens[index][0] > '9') && tokens[index][0] != '.' {
			return 0, fmt.Errorf("incomplete SVG path command")
		}
		value, err := strconv.ParseFloat(tokens[index], 64)
		index++
		return value, err
	}
	point := func(relative bool) (svgPoint, error) {
		x, err := readNumber()
		if err != nil {
			return svgPoint{}, err
		}
		y, err := readNumber()
		if err != nil {
			return svgPoint{}, err
		}
		if relative {
			x += current.x
			y += current.y
		}
		return svgPoint{x, y}, nil
	}
	for index < len(tokens) {
		if len(tokens[index]) == 1 && ((tokens[index][0] >= 'A' && tokens[index][0] <= 'Z') || (tokens[index][0] >= 'a' && tokens[index][0] <= 'z')) {
			command = tokens[index][0]
			index++
		} else if command == 0 {
			return nil, nil, fmt.Errorf("SVG path must start with a command")
		}
		relative := command >= 'a' && command <= 'z'
		switch command | 0x20 {
		case 'm', 'l':
			p, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			if command|0x20 == 'm' {
				if len(currentPath) > 0 {
					paths, closed = append(paths, currentPath), append(closed, false)
				}
				currentPath = []svgPoint{p}
				current = p
				if command == 'm' {
					command = 'l'
				} else {
					command = 'L'
				}
			} else {
				currentPath = append(currentPath, p)
				current = p
			}
			previousCommand = command | 0x20
		case 't':
			end, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			control := current
			if previousCommand == 'q' || previousCommand == 't' {
				control = svgPoint{2*current.x - previousControl.x, 2*current.y - previousControl.y}
			}
			start := current
			for step := 1; step <= 12; step++ {
				t := float64(step) / 12
				u := 1 - t
				currentPath = append(currentPath, svgPoint{
					x: u*u*start.x + 2*u*t*control.x + t*t*end.x,
					y: u*u*start.y + 2*u*t*control.y + t*t*end.y,
				})
			}
			current, previousControl, previousCommand = end, control, 't'
		case 'h', 'v':
			n, err := readNumber()
			if err != nil {
				return nil, nil, err
			}
			p := current
			if command|0x20 == 'h' {
				if relative {
					p.x += n
				} else {
					p.x = n
				}
			} else if relative {
				p.y += n
			} else {
				p.y = n
			}
			currentPath = append(currentPath, p)
			current = p
			previousCommand = command | 0x20
		case 'c':
			c1, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			c2, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			end, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			start := current
			for step := 1; step <= 12; step++ {
				t := float64(step) / 12
				u := 1 - t
				currentPath = append(currentPath, svgPoint{
					x: u*u*u*start.x + 3*u*u*t*c1.x + 3*u*t*t*c2.x + t*t*t*end.x,
					y: u*u*u*start.y + 3*u*u*t*c1.y + 3*u*t*t*c2.y + t*t*t*end.y,
				})
			}
			current, previousControl, previousCommand = end, c2, 'c'
		case 's':
			c2, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			end, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			start := current
			c1 := start
			if previousCommand == 'c' || previousCommand == 's' {
				c1 = svgPoint{2*start.x - previousControl.x, 2*start.y - previousControl.y}
			}
			for step := 1; step <= 12; step++ {
				t := float64(step) / 12
				u := 1 - t
				currentPath = append(currentPath, svgPoint{
					x: u*u*u*start.x + 3*u*u*t*c1.x + 3*u*t*t*c2.x + t*t*t*end.x,
					y: u*u*u*start.y + 3*u*u*t*c1.y + 3*u*t*t*c2.y + t*t*t*end.y,
				})
			}
			current, previousControl, previousCommand = end, c2, 's'
		case 'q':
			control, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			end, err := point(relative)
			if err != nil {
				return nil, nil, err
			}
			start := current
			for step := 1; step <= 12; step++ {
				t := float64(step) / 12
				u := 1 - t
				currentPath = append(currentPath, svgPoint{
					x: u*u*start.x + 2*u*t*control.x + t*t*end.x,
					y: u*u*start.y + 2*u*t*control.y + t*t*end.y,
				})
			}
			current, previousControl, previousCommand = end, control, 'q'
		case 'z':
			if len(currentPath) > 0 {
				paths, closed = append(paths, currentPath), append(closed, true)
				current = currentPath[0]
				currentPath = nil
			}
			previousCommand = 'z'
			command = 0
		default:
			return nil, nil, fmt.Errorf("unsupported SVG path command %q", command)
		}
	}
	if len(currentPath) > 0 {
		paths, closed = append(paths, currentPath), append(closed, false)
	}
	return paths, closed, nil
}

func abs(n int) int {
	if n < 0 {
		return -n
	}
	return n
}

func decodeSVGDataURI(value string) ([]byte, error) {
	if !strings.HasPrefix(strings.ToLower(value), "data:") {
		return nil, fmt.Errorf("not a data URI")
	}
	comma := strings.IndexByte(value, ',')
	if comma < 0 {
		return nil, fmt.Errorf("invalid SVG data URI")
	}
	metadata := strings.ToLower(value[5:comma])
	parts := strings.Split(metadata, ";")
	if parts[0] != "image/svg+xml" {
		return nil, fmt.Errorf("data URI is not SVG")
	}
	payload := value[comma+1:]
	for _, part := range parts[1:] {
		if part == "base64" {
			decoded, err := base64.StdEncoding.DecodeString(payload)
			if err != nil {
				return nil, fmt.Errorf("invalid base64 SVG data URI: %w", err)
			}
			return decoded, nil
		}
	}
	decoded, err := url.PathUnescape(payload)
	if err != nil {
		return nil, fmt.Errorf("invalid escaped SVG data URI: %w", err)
	}
	return []byte(decoded), nil
}
