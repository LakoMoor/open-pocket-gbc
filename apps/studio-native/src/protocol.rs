pub const WIDTH: usize = 160;
pub const HEIGHT: usize = 144;

pub enum Packet<'a> {
    Text(&'a [u8]),
    Row(usize, &'a [u16; WIDTH]),
    Data(u8, &'a [u8]),
}

#[derive(Default)]
pub struct Parser {
    pending: Vec<u8>,
}

impl Parser {
    pub fn feed(&mut self, data: &[u8], mut emit: impl FnMut(Packet<'_>)) {
        self.pending.extend_from_slice(data);
        let mut consumed = 0;
        while consumed < self.pending.len() {
            let bytes = &self.pending[consumed..];
            if bytes[0] != 0 {
                let end = match bytes.iter().position(|&b| b == 0 || b == b'\n') {
                    Some(index) => index + usize::from(bytes[index] == b'\n'),
                    None if bytes.len() >= 1024 => 1024,
                    None => break,
                };
                emit(Packet::Text(&bytes[..end]));
                consumed += end;
                continue;
            }

            let Some(&tag) = bytes.get(1) else { break };
            if matches!(tag, b'R' | b'M') {
                let Some(&y) = bytes.get(2) else { break };
                if usize::from(y) >= HEIGHT {
                    consumed += 2;
                    continue;
                }
                let row = if tag == b'R' {
                    packed(&bytes[3..], 4)
                } else {
                    masked(&bytes[3..]).map(Some)
                };
                match row {
                    None => break,
                    Some(None) => consumed += 2,
                    Some(Some((size, pixels))) => {
                        consumed += 3 + size;
                        emit(Packet::Row(y.into(), &pixels));
                    }
                }
                continue;
            }

            if !matches!(tag, b'P' | b'O' | b'L' | b'G' | b'F' | b'A') {
                consumed += if tag == 0 { 1 } else { 2 };
                continue;
            }
            let Some(length) = bytes.get(2..4) else { break };
            let length = usize::from(word(length));
            let valid = match tag {
                b'P' => length == 14,
                b'O' => matches!(length, 1 | 2017),
                b'L' => matches!(length, 1 | 385),
                b'F' => length == 2,
                b'A' => length <= 127,
                b'G' => (1..=481).contains(&length),
                _ => false,
            };
            if !valid {
                consumed += 2;
                continue;
            }
            let Some(payload) = bytes.get(4..4 + length) else {
                break;
            };
            if tag == b'G' {
                let y = usize::from(payload[0]);
                if y < HEIGHT
                    && let Some(Some((used, pixels))) = packed(&payload[1..], 2)
                    && used + 1 == length
                {
                    emit(Packet::Row(y, &pixels));
                }
            } else {
                emit(Packet::Data(tag, payload));
            }
            consumed += 4 + length;
        }
        self.pending.drain(..consumed);
    }
}

pub fn word(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

type Row = (usize, [u16; WIDTH]);

// None means that more bytes are needed. Some(None) is an invalid row.
fn packed(bytes: &[u8], unit: usize) -> Option<Option<Row>> {
    let mut at = 0;
    let mut pixels = [0; WIDTH];
    let mut x = 0;
    while x < WIDTH {
        let control = *bytes.get(at)?;
        at += 1;
        let literal = control < 128;
        let count = usize::from(if literal { control + 1 } else { control - 126 });
        let unit_pixels = unit / 2;
        if x + count * unit_pixels > WIDTH {
            return Some(None);
        }
        let size = if literal { count * unit } else { unit };
        let run = bytes.get(at..at + size)?;
        for i in 0..count {
            let offset = if literal { i * unit } else { 0 };
            for p in 0..unit_pixels {
                pixels[x] = word(&run[offset + p * 2..]);
                x += 1;
            }
        }
        at += size;
    }
    Some(Some((at, pixels)))
}

fn masked(bytes: &[u8]) -> Option<Row> {
    let mut at = 0;
    let mut previous = [0; 2];
    let mut pixels = [0; WIDTH];
    for group in pixels.as_chunks_mut::<16>().0 {
        let mask = *bytes.get(at)?;
        at += 1;
        for (index, pair) in group.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            if mask & (1 << index) == 0 {
                let bytes = bytes.get(at..at + 4)?;
                previous = [word(bytes), word(&bytes[2..])];
                at += 4;
            }
            pair.copy_from_slice(&previous);
        }
    }
    Some((at, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaved_packets_survive_bytewise_reads() {
        let mut input = b"#log\r\n\0R\x07\xce\x01\x02\x03\x04\0M\x08\xfe\x05\x06\x07\x08".to_vec();
        input.extend([255; 9]);
        input.extend(b"\0G\x07\0\x09\xff\x09\x0a\x9d\x09\x0a\0A\x02\0\0\xff\0F\x02\0\x34\x12");
        let mut parser = Parser::default();
        let mut tags = Vec::new();
        for byte in input {
            parser.feed(&[byte], |packet| match packet {
                Packet::Text(bytes) => assert_eq!(bytes, b"#log\r\n"),
                Packet::Data(b'A', bytes) => {
                    assert_eq!(bytes, [0, 255]);
                    tags.push(b'A');
                }
                Packet::Data(b'F', bytes) => {
                    assert_eq!(word(bytes), 0x1234);
                    tags.push(b'F');
                }
                Packet::Row(y, pixels) => {
                    let expected = match y {
                        7 => [0x0201, 0x0403],
                        8 => [0x0605, 0x0807],
                        9 => [0x0a09; 2],
                        _ => panic!("unexpected row {y}"),
                    };
                    assert!(
                        pixels
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .all(|pair| *pair == expected)
                    );
                    tags.push(y as u8);
                }
                Packet::Data(tag, _) => panic!("unexpected tag {tag}"),
            });
        }
        assert_eq!(tags, [7, 8, 9, b'A', b'F']);
    }

    #[test]
    fn rejects_overlong_runs_and_invalid_frame_markers() {
        let mut parser = Parser::default();
        let mut frames = 0;
        parser.feed(
            b"\0R\x01\xff\0F\x03\0\x11\x22\x33\0F\x02\0\x11\x22",
            |packet| {
                if let Packet::Data(b'F', _) = packet {
                    frames += 1;
                }
            },
        );
        assert_eq!(frames, 1);
    }
}
