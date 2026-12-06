use crate::protocol::{HEIGHT, Packet, WIDTH, word};
use image::{Rgba, RgbaImage};

const PALETTE: [u32; 16] = [
    0x101010, 0x000000, 0x0f380f, 0x242424, 0x3c3c3c, 0x7a7a7a, 0xbebebe, 0xffffff, 0x3a6ff0,
    0x9bbc0f, 0xf5c518, 0xe5483c, 0x306230, 0x0e1a33, 0x8bac0f, 0x000000,
];

#[derive(Default)]
struct TextLayer {
    flags: u8,
    cells: Vec<u16>,
}

impl TextLayer {
    fn update(&mut self, data: &[u8]) -> bool {
        let changed = self.flags != data[0] || data.len() > 1;
        self.flags = data[0];
        if data.len() > 1 {
            self.cells.clear();
            self.cells.extend(
                data[1..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(u16::from_le_bytes),
            );
        }
        changed
    }

    fn draw(&self, image: &mut RgbaImage, font: &[u8], columns: usize, x: u32, y: u32, scale: u32) {
        for (index, &cell) in self.cells.iter().enumerate() {
            let [character, attributes] = cell.to_le_bytes();
            if attributes == 0 {
                continue;
            }
            let code = if character >= 160 {
                character
            } else {
                character & 127
            };
            let extend = (128..160).contains(&character);
            for row in 0..10u32 {
                let bits = if extend || (1..=8).contains(&row) {
                    let offset = row.saturating_sub(1).min(7) as usize;
                    font.get(usize::from(code) * 8 + offset)
                        .copied()
                        .unwrap_or(0)
                } else {
                    0
                };
                for column in 0..8u32 {
                    let color = if bits & (128 >> column) == 0 {
                        attributes >> 4
                    } else {
                        attributes & 15
                    };
                    if color != 0 {
                        block(
                            image,
                            x + ((index % columns) as u32 * 8 + column) * scale,
                            y + ((index / columns) as u32 * 10 + row) * scale,
                            scale,
                            rgba(PALETTE[usize::from(color)]),
                        );
                    }
                }
            }
        }
    }
}

fn rgba(rgb: u32) -> Rgba<u8> {
    Rgba([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255])
}

fn block(image: &mut RgbaImage, x: u32, y: u32, scale: u32, color: Rgba<u8>) {
    for dy in 0..scale {
        for dx in 0..scale {
            image.put_pixel(x + dx, y + dy, color);
        }
    }
}

pub struct Pictures {
    pub hdmi: RgbaImage,
    pub lcd: RgbaImage,
    pub game: RgbaImage,
}

pub struct Screen {
    pub pixels: Box<[u16]>,
    pub frames: u64,
    pub counter: u16,
    gbc: bool,
    raw: bool,
    dmg: [u32; 4],
    osd: TextLayer,
    lcd: TextLayer,
    font: Vec<u8>,
    dirty: bool,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            pixels: vec![0; WIDTH * HEIGHT].into_boxed_slice(),
            frames: 0,
            counter: 0,
            gbc: true,
            raw: false,
            dmg: [0xf8f8f8, 0xa8a8a8, 0x585858, 0x101010],
            osd: TextLayer::default(),
            lcd: TextLayer::default(),
            font: include_str!("../../../docs/web/font8x8.hex")
                .split_whitespace()
                .filter_map(|line| u8::from_str_radix(line, 16).ok())
                .collect(),
            dirty: true,
        }
    }
}

impl Screen {
    pub fn accept(&mut self, packet: Packet<'_>) {
        self.dirty |= match packet {
            Packet::Row(y, pixels) => {
                let row = &mut self.pixels[y * WIDTH..(y + 1) * WIDTH];
                let changed = row != pixels;
                row.copy_from_slice(pixels);
                changed
            }
            Packet::Data(b'P', data) => {
                self.gbc = data[0] != 0;
                self.raw = data[1] != 0;
                for (color, rgb) in self.dmg.iter_mut().zip(data[2..].as_chunks::<3>().0) {
                    *color = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
                }
                true
            }
            Packet::Data(b'O', data) => self.osd.update(data),
            Packet::Data(b'L', data) => self.lcd.update(data),
            Packet::Data(b'F', data) => {
                self.frames += 1;
                self.counter = word(data);
                false
            }
            _ => false,
        };
    }

    fn color(&self, pixel: u16, dim: bool) -> Rgba<u8> {
        let mut color = if self.gbc {
            let [r, g, b] = [pixel & 31, pixel >> 5 & 31, pixel >> 10 & 31];
            let channels = if self.raw {
                [r, g, b].map(|v| ((v << 3) | (v >> 2)) as u8)
            } else {
                [
                    r * 26 + g * 4 + b * 2,
                    g * 24 + b * 8,
                    r * 6 + g * 4 + b * 22,
                ]
                .map(|v| (v / 4).min(255) as u8)
            };
            Rgba([channels[0], channels[1], channels[2], 255])
        } else {
            rgba(self.dmg[usize::from(pixel & 3)])
        };
        if dim {
            for channel in &mut color.0[..3] {
                *channel = ((u16::from(*channel) * 2 + 2) / 5) as u8;
            }
        }
        color
    }

    pub fn pictures(&mut self) -> Option<Pictures> {
        if self.frames == 0 || !std::mem::take(&mut self.dirty) {
            return None;
        }
        let black = rgba(0);
        let mut hdmi = RgbaImage::from_pixel(720, 480, black);
        let mut lcd = RgbaImage::from_pixel(128, 128, black);
        let mut game = RgbaImage::from_pixel(480, 432, black);
        let dim = self.osd.flags & 3 == 3;
        for (index, &pixel) in self.pixels.iter().enumerate() {
            let x = (index % WIDTH) as u32 * 3;
            let y = (index / WIDTH) as u32 * 3;
            block(&mut hdmi, x + 120, y + 24, 3, self.color(pixel, dim));
            block(&mut game, x, y, 3, self.color(pixel, false));
        }
        for y in 0..115 {
            for x in 0..128 {
                let pixel =
                    self.pixels[(y as usize * HEIGHT / 115) * WIDTH + x as usize * WIDTH / 128];
                lcd.put_pixel(x, y + 6, self.color(pixel, dim));
            }
        }
        if self.osd.flags & 1 != 0 {
            self.osd.draw(&mut hdmi, &self.font, 42, 24, 0, 2);
            self.lcd.draw(&mut lcd, &self.font, 16, 0, 4, 1);
        }
        Some(Pictures { hdmi, lcd, game })
    }
}
