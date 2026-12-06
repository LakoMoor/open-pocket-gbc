use crate::{
    audio::Playback,
    protocol::{Packet, Parser},
    recording::{AudioTap, Recording},
    screen::{Pictures, Screen},
    settings::{self, OptionRow, Selection},
};
use serialport::{SerialPort, SerialPortInfo, SerialPortType};
use std::{
    collections::VecDeque,
    io::{self, ErrorKind},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

const NORMAL: u32 = 115_200;
const KEEPALIVE: Duration = Duration::from_millis(330);
const WATCHDOG: Duration = Duration::from_millis(2200);

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Status {
    #[default]
    Disconnected,
    Connected,
    Starting(bool),
    Configuring,
    Live {
        baud: u32,
        frames: u64,
        fps: f64,
    },
    Stopping,
    Error(String),
}

#[derive(Default)]
pub struct Update {
    pub status: Status,
    pub pictures: Option<Arc<Pictures>>,
    pub revision: u64,
    pub log: VecDeque<String>,
    pub settings: Option<Result<Arc<[OptionRow]>, String>>,
}

type Shared = Arc<Mutex<Update>>;

pub enum Command {
    Screen(bool),
    StopScreen,
    Settings(Option<Selection>),
    Input(u8),
    Pulse(u8),
    MenuSnapshot,
    Disconnect,
}

pub struct Connection {
    pub commands: Sender<Command>,
    pub update: Shared,
    pub sound: Arc<AtomicBool>,
    pub recording_audio: Arc<AudioTap>,
}

pub fn ports() -> serialport::Result<Vec<SerialPortInfo>> {
    let mut ports = serialport::available_ports()?;
    ports.retain(|port| {
        #[cfg(target_os = "macos")]
        if !port.port_name.starts_with("/dev/cu.") {
            return false;
        }
        matches!(port.port_type, SerialPortType::UsbPort(_))
    });
    ports.sort_by(|a, b| a.port_name.cmp(&b.port_name));
    Ok(ports)
}

pub fn default_port() -> io::Result<String> {
    ports()?
        .into_iter()
        .rev()
        .find(|port| matches!(&port.port_type, SerialPortType::UsbPort(chip) if chip.vid == 0x0403 && chip.pid == 0x6010))
        .map(|port| port.port_name)
        .ok_or_else(|| io::Error::other("Tang Nano UART was not found. Connect the board or specify --port."))
}

impl Connection {
    pub fn open(path: String) -> io::Result<Self> {
        let (commands, requests) = mpsc::channel();
        let update = Shared::default();
        let shared = update.clone();
        let sound = Arc::new(AtomicBool::new(false));
        let playback_enabled = sound.clone();
        let recording_audio = Arc::new(AudioTap::default());
        let tap = recording_audio.clone();
        thread::Builder::new()
            .name("studio-uart".into())
            .spawn(move || {
                let result = run(&path, &requests, &shared, &playback_enabled, &tap);
                status(
                    &shared,
                    match result {
                        Ok(()) => Status::Disconnected,
                        Err(error) => Status::Error(error.to_string()),
                    },
                );
            })?;
        Ok(Self {
            commands,
            update,
            sound,
            recording_audio,
        })
    }

    pub fn record(&self, path: PathBuf) -> io::Result<Recording> {
        let update = self.update.clone();
        Recording::start(path, self.recording_audio.clone(), move || {
            update.lock().ok()?.pictures.clone()
        })
    }
}

fn status(shared: &Shared, status: Status) {
    if let Ok(mut update) = shared.lock() {
        update.status = status;
        update.revision += 1;
    }
}

fn log(shared: &Shared, bytes: &[u8]) {
    let line = String::from_utf8_lossy(bytes);
    let line = line.trim_end();
    if !line.is_empty()
        && let Ok(mut update) = shared.lock()
    {
        if update.log.len() >= 200 {
            update.log.pop_front();
        }
        update.log.push_back(line.to_owned());
        update.revision += 1;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Signal {
    Continue,
    Stop,
    Disconnect,
}

fn controls(
    requests: &Receiver<Command>,
    port: &mut dyn SerialPort,
    ready: bool,
) -> io::Result<Signal> {
    loop {
        match requests.try_recv() {
            Ok(Command::StopScreen) => return Ok(Signal::Stop),
            Ok(Command::Disconnect) => return Ok(Signal::Disconnect),
            Ok(Command::Input(key)) if ready => port.write_all(&[key])?,
            Ok(Command::Pulse(key)) if ready => pulse(port, key)?,
            Ok(_) => {}
            Err(TryRecvError::Empty) => return Ok(Signal::Continue),
            Err(TryRecvError::Disconnected) => return Ok(Signal::Disconnect),
        }
    }
}

fn read(port: &mut dyn SerialPort, buffer: &mut [u8]) -> io::Result<usize> {
    match port.read(buffer) {
        Err(error) if matches!(error.kind(), ErrorKind::TimedOut | ErrorKind::Interrupted) => Ok(0),
        result => result,
    }
}

fn run(
    path: &str,
    requests: &Receiver<Command>,
    shared: &Shared,
    sound: &AtomicBool,
    recording_audio: &AudioTap,
) -> io::Result<()> {
    let mut port = serialport::new(path, NORMAL)
        .timeout(Duration::from_millis(35))
        .open()?;
    let mut buffer = [0; 4096];
    let mut parser = Parser::default();
    let mut lease = Instant::now();
    let mut probe = Some((Instant::now() + Duration::from_millis(100), 0));
    status(shared, Status::Connected);
    port.write_all(b"0")?;
    loop {
        match requests.try_recv() {
            Ok(Command::Screen(slow)) => {
                let signal = session(
                    port.as_mut(),
                    requests,
                    shared,
                    slow,
                    sound,
                    recording_audio,
                )?;
                if signal == Signal::Disconnect {
                    return Ok(());
                }
                parser = Parser::default();
                status(shared, Status::Connected);
                probe = Some((Instant::now() + Duration::from_millis(100), 0));
                lease = Instant::now();
            }
            Ok(Command::Settings(selection)) => {
                status(shared, Status::Configuring);
                let result = settings::exchange(port.as_mut(), selection)
                    .map(Arc::from)
                    .map_err(|error| error.to_string());
                if let Ok(mut update) = shared.lock() {
                    update.status = Status::Connected;
                    update.settings = Some(result);
                    update.revision += 1;
                }
                parser = Parser::default();
                lease = Instant::now();
            }
            Ok(Command::Input(key)) => port.write_all(&[key])?,
            Ok(Command::Pulse(key)) => pulse(port.as_mut(), key)?,
            Ok(Command::MenuSnapshot) => {
                match menu_snapshot(port.as_mut()) {
                    Ok(pictures) => {
                        if let Ok(mut update) = shared.lock() {
                            update.pictures = Some(Arc::new(pictures));
                            update.revision += 1;
                        }
                    }
                    Err(error) => log(shared, error.to_string().as_bytes()),
                }
                parser = Parser::default();
                lease = Instant::now();
            }
            Ok(Command::StopScreen) | Err(TryRecvError::Empty) => {}
            Ok(Command::Disconnect) | Err(TryRecvError::Disconnected) => {
                port.write_all(b"0")?;
                return Ok(());
            }
        }
        if let Some((at, attempts)) = probe
            && Instant::now() >= at
        {
            port.write_all(b"?")?;
            probe = (attempts < 5).then(|| (Instant::now() + KEEPALIVE, attempts + 1));
            lease = Instant::now();
        } else if lease.elapsed() >= KEEPALIVE {
            lease = Instant::now();
            port.write_all(b"~")?;
        }
        let count = read(port.as_mut(), &mut buffer)?;
        parser.feed(&buffer[..count], |packet| {
            if let Packet::Text(bytes) = packet {
                if bytes.starts_with(b"#HELLO ") {
                    probe = None;
                }
                log(shared, bytes);
            }
        });
    }
}

fn session(
    port: &mut dyn SerialPort,
    requests: &Receiver<Command>,
    shared: &Shared,
    slow: bool,
    sound: &AtomicBool,
    recording_audio: &AudioTap,
) -> io::Result<Signal> {
    for mode in [false, true].into_iter().filter(|mode| !slow || *mode) {
        if let Ok(mut update) = shared.lock() {
            update.pictures = None;
        }
        status(shared, Status::Starting(mode));
        let result = stream(port, requests, shared, mode, sound, recording_audio);
        status(shared, Status::Stopping);
        let interrupted = matches!(result, Ok(Signal::Stop | Signal::Disconnect));
        // A failed rate switch can leave the host and firmware at different speeds.
        // Let the firmware watchdog run before another handshake.
        if port.baud_rate().ok().is_some_and(|baud| baud != NORMAL) || mode {
            let _ = port.write_all(b"v");
        }
        let deadline = Instant::now() + WATCHDOG;
        let mut discard = [0; 4096];
        while Instant::now() < deadline {
            let _ = read(port, &mut discard);
            thread::sleep(Duration::from_millis(5));
        }
        port.set_baud_rate(NORMAL)?;
        port.write_all(b"0")?;
        if interrupted {
            return result;
        }
        if let Err(error) = &result {
            log(shared, error.to_string().as_bytes());
        }
        if mode {
            return result;
        }
        let signal = controls(requests, port, false)?;
        if signal != Signal::Continue {
            return Ok(signal);
        }
    }
    Ok(Signal::Stop)
}

fn stream(
    port: &mut dyn SerialPort,
    requests: &Receiver<Command>,
    shared: &Shared,
    slow: bool,
    sound: &AtomicBool,
    recording_audio: &AudioTap,
) -> io::Result<Signal> {
    let mut buffer = [0; 16_384];
    let mut parser = Parser::default();
    let mut screen = Screen::default();
    let mut deadline = Instant::now() + Duration::from_millis(3800);
    let mut ping = Instant::now();
    let mut attempts = 0;
    let mut baud = None;
    let mut last_frame = Instant::now();
    let mut rate_start = last_frame;
    let mut rate_frames = 0;
    let mut fps = 0.0;
    let mut playback = None;
    let mut audio_failed = false;
    loop {
        let now = Instant::now();
        let ready = screen.frames > 0;
        let signal = controls(requests, port, ready)?;
        if signal != Signal::Continue {
            return Ok(signal);
        }
        if (!ready && now > deadline)
            || (ready && now.duration_since(last_frame) > Duration::from_secs(12))
        {
            return Err(io::Error::new(
                ErrorKind::TimedOut,
                "The board stopped sending video frames",
            ));
        }
        if now >= ping {
            ping = now + KEEPALIVE;
            let command: &[u8] = if baud.is_some() {
                if ready { b".~" } else { b"." }
            } else if slow {
                b"Q"
            } else if attempts > 6 && attempts % 2 == 1 {
                b"V"
            } else {
                b"W"
            };
            port.write_all(command)?;
            attempts += 1;
        }
        let count = read(port, &mut buffer)?;
        let sound_enabled = sound.load(Ordering::Relaxed);
        if !sound_enabled {
            playback = None;
            audio_failed = false;
        }
        let mut reply = None;
        let previous = screen.frames;
        parser.feed(&buffer[..count], |packet| match packet {
            Packet::Text(bytes) => {
                if baud.is_none() {
                    reply = reply.or_else(|| {
                        std::str::from_utf8(bytes)
                            .ok()?
                            .trim()
                            .strip_prefix("#SCR ")?
                            .parse::<u32>()
                            .ok()
                    });
                }
                log(shared, bytes);
            }
            Packet::Data(b'A', data) if !data.is_empty() => {
                recording_audio.push(data);
                if !sound_enabled {
                    return;
                }
                if playback.is_none() && !audio_failed {
                    match Playback::open() {
                        Ok(player) => playback = Some(player),
                        Err(error) => {
                            log(shared, format!("Audio output: {error}").as_bytes());
                            audio_failed = true;
                        }
                    }
                }
                if let Some(player) = &mut playback {
                    player.push(data);
                }
            }
            packet => screen.accept(packet),
        });
        if let Some(advertised) = reply {
            let speed = match advertised {
                NORMAL => NORMAL,
                250_000..=5_000_000 => ((advertised + 25_000) / 50_000) * 50_000,
                _ => {
                    return Err(io::Error::other(format!(
                        "Unsupported board baud rate {advertised}"
                    )));
                }
            };
            if speed != NORMAL {
                thread::sleep(Duration::from_millis(90));
                port.set_baud_rate(speed)?;
                parser = Parser::default();
            }
            baud = Some(speed);
            ping = Instant::now();
            deadline = ping + Duration::from_secs(if speed == NORMAL { 9 } else { 3 });
            rate_start = ping;
        }
        if screen.frames != previous
            && let Some(baud) = baud
        {
            last_frame = Instant::now();
            let elapsed = last_frame.duration_since(rate_start);
            if elapsed >= Duration::from_secs(1) {
                fps = (screen.frames - rate_frames) as f64 / elapsed.as_secs_f64();
                rate_start = last_frame;
                rate_frames = screen.frames;
            }
            let pictures = screen.pictures().map(Arc::new);
            if let Ok(mut update) = shared.lock() {
                update.status = Status::Live {
                    baud,
                    frames: screen.frames,
                    fps,
                };
                if pictures.is_some() {
                    update.pictures = pictures;
                }
                update.revision += 1;
            }
        }
    }
}

fn pulse(port: &mut dyn SerialPort, key: u8) -> io::Result<()> {
    port.write_all(&[key])?;
    thread::sleep(Duration::from_millis(80));
    port.write_all(&[key.to_ascii_lowercase()])
}

fn menu_snapshot(port: &mut dyn SerialPort) -> io::Result<Pictures> {
    use crate::settings::Lines;
    let mut lines = Lines::default();
    let wait = Duration::from_secs(3);
    pulse(port, b'S')?;
    lines.next(port, wait, |line| line == "LCD-BEGIN")?;
    let lcd = read_cells(port, &mut lines, "LCD-END", 16, 12)?;
    lines.next(port, wait, |line| line == "OSD-BEGIN")?;
    let osd = read_cells(port, &mut lines, "OSD-END", 42, 24)?;
    let mut screen = Screen::default();
    screen.accept(Packet::Data(b'O', &osd));
    screen.accept(Packet::Data(b'L', &lcd));
    screen.accept(Packet::Data(b'F', &[0, 0]));
    screen
        .pictures()
        .ok_or_else(|| io::Error::other("No menu image"))
}

fn read_cells(
    port: &mut dyn SerialPort,
    lines: &mut crate::settings::Lines,
    end: &str,
    columns: usize,
    rows: usize,
) -> io::Result<Vec<u8>> {
    let mut cells = vec![1];
    let row_size = columns * 4;
    lines.next(port, Duration::from_secs(3), |line| {
        if line.len() == row_size && line.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            for at in (0..row_size).step_by(4) {
                if let Ok(value) = u16::from_str_radix(&line[at..at + 4], 16) {
                    cells.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
        line == end
    })?;
    if cells.len() != 1 + columns * rows * 2 {
        return Err(io::Error::other("Incomplete menu image received"));
    }
    Ok(cells)
}
