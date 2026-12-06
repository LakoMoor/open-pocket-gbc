use serialport::SerialPort;
use std::{
    io::{self, ErrorKind},
    time::{Duration, Instant},
};

pub const PAGES: [&str; 5] = ["Display", "Audio", "Controls", "System", "Power"];

#[derive(Clone, Debug)]
pub struct OptionRow {
    pub page: usize,
    pub item: usize,
    pub value: usize,
    pub label: String,
    pub choices: Vec<String>,
}

fn parse(line: &str) -> Option<OptionRow> {
    let (index, content) = line.strip_prefix("opt ")?.split_once('|')?;
    let (label, choices) = content.split_once('|')?;
    let mut indices = index.split_whitespace();
    let page = indices.next()?.parse().ok()?;
    let item = indices.next()?.parse().ok()?;
    let value = indices.next()?.parse().ok()?;
    let choices = choices.split(';').map(str::to_owned).collect::<Vec<_>>();
    (page < PAGES.len() && value < choices.len()).then(|| OptionRow {
        page,
        item,
        value,
        label: label.to_owned(),
        choices,
    })
}

pub type Selection = (usize, usize, usize);

pub fn exchange(
    port: &mut dyn SerialPort,
    selection: Option<Selection>,
) -> io::Result<Vec<OptionRow>> {
    let mut lines = Lines::default();
    let mut opened = false;
    let result = (|| {
        port.write_all(b"0")?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            port.write_all(b"[Z")?;
            match lines.next(port, Duration::from_millis(330), |line| line == "#CFG") {
                Ok(_) => {
                    opened = true;
                    break;
                }
                Err(error) if error.kind() == ErrorKind::TimedOut => {}
                Err(error) => return Err(error),
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    ErrorKind::TimedOut,
                    "The board did not answer the settings request",
                ));
            }
        }
        let wait = Duration::from_secs(5);
        if let Some((page, item, value)) = selection {
            port.write_all(format!("set {page} {item} {value}\n").as_bytes())?;
            if lines.next(port, wait, |line| matches!(line, "ok" | "err"))? != "ok" {
                return Err(io::Error::other("The board refused this value"));
            }
        }
        port.write_all(b"list\n")?;
        let mut options = Vec::new();
        lines.next(port, wait, |line| {
            if let Some(option) = parse(line) {
                options.push(option);
            }
            line == "end"
        })?;
        Ok(options)
    })();

    let finish = (|| {
        if opened {
            port.write_all(b"bye\n")?;
            lines.next(port, Duration::from_secs(4), |line| line == "#CFG end")?;
        }
        Ok(())
    })();
    let reset = port.write_all(b"]0");
    result.and_then(|options| finish.and(reset).map(|()| options))
}

#[derive(Default)]
pub(crate) struct Lines {
    pending: Vec<u8>,
}

impl Lines {
    pub(crate) fn next(
        &mut self,
        port: &mut dyn SerialPort,
        timeout: Duration,
        mut accepts: impl FnMut(&str) -> bool,
    ) -> io::Result<String> {
        let start = Instant::now();
        let mut buffer = [0; 1024];
        while start.elapsed() < timeout {
            while let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
                let line = self.pending.drain(..=end).collect::<Vec<_>>();
                let line = String::from_utf8_lossy(&line).trim_end().to_owned();
                if accepts(&line) {
                    return Ok(line);
                }
            }
            if self.pending.len() >= 8192 {
                self.pending.clear();
            }
            match port.read(&mut buffer) {
                Ok(count) => self.pending.extend_from_slice(&buffer[..count]),
                Err(error)
                    if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            ErrorKind::TimedOut,
            "No settings reply from the board",
        ))
    }
}
