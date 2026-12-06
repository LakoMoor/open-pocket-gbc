use crate::{serial, settings::Lines};
use serialport::SerialPort;
use std::{
    io::{self, ErrorKind},
    thread,
    time::{Duration, Instant},
};

const NORMAL: u32 = 115_200;
const BLOCK: usize = 4096;

pub fn write(data: &[u8], bitstream: bool, log: &mut impl FnMut(&str)) -> io::Result<()> {
    let path = serial::default_port()?;
    let mut port = serialport::new(path, NORMAL)
        .timeout(Duration::from_millis(120))
        .open()?;
    let result = transfer(port.as_mut(), data, bitstream, log);
    let restored = port.set_baud_rate(NORMAL).map_err(io::Error::from);
    let released = if restored.is_ok() {
        port.write_all(b"]0")
    } else {
        Ok(())
    };
    result.and(restored).and(released)
}

fn transfer(
    port: &mut dyn SerialPort,
    data: &[u8],
    bitstream: bool,
    log: &mut impl FnMut(&str),
) -> io::Result<()> {
    let mut lines = Lines::default();
    let deadline = Instant::now() + Duration::from_secs(12);
    let baud = loop {
        port.write_all(b"Y")?;
        match lines.next(port, Duration::from_millis(330), |line| {
            line.starts_with("#UPD ")
        }) {
            Ok(line) => {
                let baud = line[5..]
                    .parse::<u32>()
                    .ok()
                    .filter(|rate| (450_000..=550_000).contains(rate))
                    .ok_or_else(|| {
                        io::Error::other(format!("Unsupported board update speed: {line}"))
                    })?;
                break ((baud + 25_000) / 50_000) * 50_000;
            }
            Err(error) if error.kind() == ErrorKind::TimedOut && Instant::now() < deadline => {}
            Err(error) => return Err(error),
        }
    };
    thread::sleep(Duration::from_millis(80));
    port.set_baud_rate(baud)?;

    let length = u32::try_from(data.len()).map_err(io::Error::other)?;
    let mut header = [0; 9];
    header[..4].copy_from_slice(b"OPUP");
    header[4] = u8::from(bitstream);
    header[5..].copy_from_slice(&length.to_le_bytes());
    for attempt in 0..6 {
        port.write_all(&header)?;
        match reply(port, Duration::from_millis(850))? {
            Some(b'K') => break,
            Some(b'E') => return Err(io::Error::other("The board refused the update header")),
            _ if attempt == 5 => {
                return Err(io::Error::other(
                    "The board did not accept the update header",
                ));
            }
            _ => {}
        }
    }

    let mut packet = Vec::with_capacity(BLOCK + 2);
    for (index, block) in data.chunks(BLOCK).enumerate() {
        let checksum = block
            .iter()
            .fold(0u16, |sum, &byte| sum.wrapping_add(u16::from(byte)));
        packet.clear();
        packet.extend_from_slice(block);
        packet.extend(checksum.to_le_bytes());
        for attempt in 0..8 {
            port.write_all(&packet)?;
            match reply(port, Duration::from_secs(3))? {
                Some(b'K') => break,
                Some(b'R') if attempt < 7 => continue,
                _ => {
                    return Err(io::Error::other(format!(
                        "Transfer failed at offset {:#x}",
                        index * BLOCK
                    )));
                }
            }
        }
        let sent = ((index + 1) * BLOCK).min(data.len());
        if index % 8 == 0 || sent == data.len() {
            log(&format!("Sent {sent} of {} bytes", data.len()));
        }
    }

    port.set_baud_rate(NORMAL)?;
    log("Waiting for the board to write and verify flash");
    let result = lines.next(port, Duration::from_secs(120), |line| {
        line.starts_with("#UPD ok") || line.starts_with("#UPD fail")
    })?;
    if result.starts_with("#UPD fail") {
        return Err(io::Error::other(result));
    }
    log("The board verified the flash write");
    Ok(())
}

fn reply(port: &mut dyn SerialPort, timeout: Duration) -> io::Result<Option<u8>> {
    let start = Instant::now();
    let mut buffer = [0u8; 16];
    while start.elapsed() < timeout {
        match port.read(&mut buffer) {
            Ok(count) => {
                if let Some(byte) = buffer[..count]
                    .iter()
                    .copied()
                    .find(|byte| matches!(byte, b'K' | b'R' | b'E'))
                {
                    return Ok(Some(byte));
                }
            }
            Err(error) if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}
