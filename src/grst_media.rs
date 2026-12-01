/// Własna biblioteka (moduł MIT) do generowania lekkich obrazów systemowych
/// bez zewnętrznych zależności (proceduralne BMP i SVG w stylu GRST).

pub fn generate_n9000_status_bmp() -> Vec<u8> {
    let width: u32 = 56;
    let height: u32 = 22;
    let row_bytes = width * 3;
    let pixel_data_size = row_bytes * height;
    let file_size = 54 + pixel_data_size;

    let mut bmp = Vec::with_capacity(file_size as usize);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size.to_le_bytes());
    bmp.extend_from_slice(&0u16.to_le_bytes());
    bmp.extend_from_slice(&0u16.to_le_bytes());
    bmp.extend_from_slice(&54u32.to_le_bytes());

    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&(width as i32).to_le_bytes());
    bmp.extend_from_slice(&(height as i32).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&24u16.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_data_size.to_le_bytes());
    bmp.extend_from_slice(&2835i32.to_le_bytes());
    bmp.extend_from_slice(&2835i32.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());

    let bg = [0xAE, 0xB8, 0xB2];
    let mid = [0x6E, 0x77, 0x72];
    let fg = [0x14, 0x1A, 0x17];

    for y in 0..height {
        for x in 0..width {
            let mut tone = 0;
            if x == 4 && (3..=17).contains(&y) {
                tone = 2;
            }
            if (2..=6).contains(&x) && y == 17 {
                tone = 2;
            }
            let sig_bars = [
                (8..=10, 3..=6),
                (12..=14, 3..=10),
                (16..=18, 3..=14),
                (20..=22, 3..=18),
            ];
            for (xr, yr) in sig_bars {
                if xr.contains(&x) && yr.contains(&y) {
                    tone = 2;
                }
            }
            if (31..=51).contains(&x) && (y == 5 || y == 16) {
                tone = 2;
            }
            if (x == 31 || x == 51) && (5..=16).contains(&y) {
                tone = 2;
            }
            if (52..=53).contains(&x) && (8..=13).contains(&y) {
                tone = 2;
            }
            let bat_cells = [33..=36, 38..=41, 43..=46, 48..=49];
            for (idx, xr) in bat_cells.iter().enumerate() {
                if xr.contains(&x) && (7..=14).contains(&y) {
                    tone = if idx == 3 { 1 } else { 2 };
                }
            }
            let c = match tone {
                2 => fg,
                1 => mid,
                _ => bg,
            };
            bmp.extend_from_slice(&c);
        }
    }
    bmp
}

#[allow(dead_code)]
pub fn generate_n9000_header_svg() -> String {
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="28" viewBox="0 0 640 28">
  <rect width="640" height="28" fill="#18201c"/>
  <rect x="2" y="2" width="636" height="24" fill="none" stroke="#aeb8b2" stroke-width="1"/>
  <text x="10" y="18" font-family="monospace" font-size="13" font-weight="bold" fill="#dce3df" letter-spacing="1">GRST WWW BROWSER</text>
  <text x="530" y="18" font-family="monospace" font-size="11" fill="#aeb8b2">9.6 kbps CSD</text>
</svg>"##
        .to_string()
}
