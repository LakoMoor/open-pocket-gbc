use crate::{audio::Playback, install::Target, protocol::Packet, screen::Screen, tools};
use fatfs::{FatType, FileSystem, FormatVolumeOptions, FsOptions};
use image::{Rgba, RgbaImage};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const FLASH_SIZE: usize = 8 << 20;
const FIRMWARE_OFFSET: usize = 0x100000;
const GAMES_OFFSET: usize = 0x200000;
const HDMI: (u32, u32) = (720, 480);

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Rtl { hdmi: bool },
    Firmware,
}

pub enum Input {
    Buttons(u16),
    Stop,
}

pub struct State {
    pub hdmi: RgbaImage,
    pub lcd: RgbaImage,
    pub hdmi_revision: u64,
    pub lcd_revision: u64,
    pub ms: u32,
    pub log: VecDeque<String>,
    pub revision: u64,
    pub finished: bool,
}

impl Default for State {
    fn default() -> Self {
        let black = Rgba([0, 0, 0, 255]);
        Self {
            hdmi: RgbaImage::from_pixel(HDMI.0, HDMI.1, black),
            lcd: RgbaImage::from_pixel(128, 128, black),
            hdmi_revision: 0,
            lcd_revision: 0,
            ms: 0,
            log: VecDeque::new(),
            revision: 1,
            finished: false,
        }
    }
}

impl State {
    fn message(&mut self, message: &str) {
        for line in message.lines().filter(|line| !line.is_empty()) {
            if self.log.len() >= 200 {
                self.log.pop_front();
            }
            self.log.push_back(line.to_owned());
        }
    }

    fn display(&mut self, tag: u8, data: &[u8], screen: &mut Screen) {
        match tag {
            b'L' => self.message(&String::from_utf8_lossy(data)),
            b'T' => {
                if let Some((bytes, _)) = data.split_first_chunk::<4>() {
                    self.ms = u32::from_le_bytes(*bytes);
                }
            }
            b'B' => {
                let Some((&[y_low, y_high, h_low, h_high], rgb)) = data.split_first_chunk::<4>()
                else {
                    return;
                };
                let y = usize::from(u16::from_le_bytes([y_low, y_high]));
                let rows = usize::from(u16::from_le_bytes([h_low, h_high]));
                let w = HDMI.0 as usize;
                if y + rows > HDMI.1 as usize || rgb.len() != rows * w * 3 {
                    return;
                }
                let at = y * w * 4;
                let rgba: &mut [u8] = self.hdmi.as_mut();
                for (pixel, &[r, g, b]) in rgba[at..at + rows * w * 4]
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(rgb.as_chunks::<3>().0)
                {
                    *pixel = [r, g, b, 255];
                }
                self.hdmi_revision += 1;
            }
            b'C' if data.len() == 128 * 128 * 2 => {
                for (pixel, &packed) in self
                    .lcd
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(data.as_chunks::<2>().0)
                {
                    let v = u16::from_le_bytes(packed);
                    *pixel = [
                        ((v >> 11) * 255 / 31) as u8,
                        ((v >> 5 & 63) * 255 / 63) as u8,
                        ((v & 31) * 255 / 31) as u8,
                        255,
                    ];
                }
                self.lcd_revision += 1;
            }
            b'O' if matches!(data.len(), 1 | 2017) => screen.accept(Packet::Data(b'O', data)),
            b'D' if matches!(data.len(), 1 | 385) => screen.accept(Packet::Data(b'L', data)),
            b'F' if data.len() == 2 => {
                screen.accept(Packet::Data(b'F', data));
                if let Some(pictures) = screen.pictures() {
                    self.hdmi = pictures.hdmi;
                    self.lcd = pictures.lcd;
                    self.hdmi_revision += 1;
                    self.lcd_revision += 1;
                }
            }
            _ => {}
        }
        self.revision += 1;
    }
}

pub struct Session {
    pub state: Arc<Mutex<State>>,
    pub input: Sender<Input>,
}

impl Session {
    pub fn start(root: PathBuf, mode: Mode, fresh: bool) -> io::Result<Self> {
        let (input, commands) = mpsc::channel();
        let state = Arc::new(Mutex::new(State::default()));
        let update = state.clone();
        thread::Builder::new()
            .name("studio-simulator".into())
            .spawn(move || {
                let result = run(&root, mode, fresh, commands, &update);
                if let Ok(mut state) = update.lock() {
                    if let Err(error) = result {
                        state.message(&error.to_string());
                    }
                    state.finished = true;
                    state.revision += 1;
                }
            })?;
        Ok(Self { state, input })
    }
}

pub fn data_dir() -> io::Result<PathBuf> {
    tools::data_dir()
        .map(|directory| directory.join("simulation"))
        .ok_or_else(|| io::Error::other("Could not locate Studio settings directory"))
}

pub fn prepare(root: &Path, directory: &Path, fresh: bool) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let flash_path = directory.join("flash.bin");
    let sd_path = directory.join("sd.img");
    let firmware_path = root.join("fw/build/fw.bin");
    let new_flash = !flash_path.is_file();
    if fresh || new_flash {
        let firmware = Target::Firmware.bytes(&firmware_path)?;
        let mut flash = if new_flash {
            vec![0xff; FLASH_SIZE]
        } else {
            fs::read(&flash_path)?
        };
        if flash.len() != FLASH_SIZE {
            return Err(io::Error::other("Invalid simulator flash size"));
        }
        let games_path = root.join("build/games.bin");
        if new_flash && games_path.is_file() {
            let games = Target::Games.bytes(&games_path)?;
            flash[GAMES_OFFSET..GAMES_OFFSET + games.len()].copy_from_slice(&games);
        }
        flash[FIRMWARE_OFFSET..GAMES_OFFSET].fill(0xff);
        flash[FIRMWARE_OFFSET..FIRMWARE_OFFSET + firmware.len()].copy_from_slice(&firmware);
        let mut output = tempfile::NamedTempFile::new_in(directory)?;
        output.write_all(&flash)?;
        output.persist(flash_path)?;
    }
    if !sd_path.is_file() {
        let output = tempfile::NamedTempFile::new_in(directory)?;
        let mut disk = output.reopen()?;
        disk.set_len(32 << 20)?;
        fatfs::format_volume(
            &mut disk,
            FormatVolumeOptions::new()
                .fat_type(FatType::Fat16)
                .volume_label(*b"OPENPOCKET "),
        )?;
        let fs = FileSystem::new(disk, FsOptions::new())?;
        let sd = fs.root_dir();
        if let Ok(games) = fs::read_dir(root.join("games")) {
            for game in games {
                let game = game?;
                let path = game.path();
                if path.extension().is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("gb") || ext.eq_ignore_ascii_case("gbc")
                }) && game.file_type()?.is_file()
                    && let Some(name) = path.file_name().and_then(|name| name.to_str())
                {
                    io::copy(&mut File::open(&path)?, &mut sd.create_file(name)?)?;
                }
            }
        }
        io::copy(
            &mut File::open(firmware_path)?,
            &mut sd.create_file("opgbc_fw.bin")?,
        )?;
        drop(sd);
        fs.unmount()?;
        output.persist(sd_path)?;
    }
    Ok(())
}

pub fn export_sd() -> io::Result<PathBuf> {
    let directory = data_dir()?;
    let fs = FileSystem::new(File::open(directory.join("sd.img"))?, FsOptions::new())?;
    let directory = tempfile::Builder::new()
        .prefix("sd-files-")
        .tempdir_in(directory)?;
    copy_dir(&fs.root_dir(), directory.path(), 0)?;
    Ok(directory.keep())
}

fn copy_dir(dir: &fatfs::Dir<'_, File>, path: &Path, depth: usize) -> io::Result<()> {
    if depth >= 16 {
        return Err(io::Error::other(
            "Simulator card has deeply nested directories",
        ));
    }
    for item in dir.iter() {
        let item = item?;
        let name = item.file_name();
        if name == "." || name == ".." {
            continue;
        }
        let leaf = Path::new(&name);
        if !matches!(
            leaf.components().next(),
            Some(std::path::Component::Normal(_))
        ) || leaf.components().count() != 1
        {
            continue;
        }
        let target = path.join(leaf);
        if item.is_dir() {
            fs::create_dir(&target)?;
            copy_dir(&item.to_dir(), &target, depth + 1)?;
        } else {
            io::copy(&mut item.to_file(), &mut File::create(target)?)?;
        }
    }
    Ok(())
}

fn process(root: &Path, mode: Mode, img: &Path) -> io::Result<Child> {
    let mut command = match mode {
        Mode::Rtl { hdmi } => {
            let executable = root.join(if cfg!(target_os = "windows") {
                "build/tang_sim/tang_sim.exe"
            } else {
                "build/tang_sim/tang_sim"
            });
            if !executable.is_file() {
                return Err(io::Error::other("Build the RTL simulator first"));
            }
            let mut command = Command::new(executable);
            if !hdmi {
                command.arg("--no-hdmi");
            }
            command
        }
        Mode::Firmware => {
            let mut command = Command::new("node");
            command.arg("apps/studio-native/sim-firmware.cjs");
            command
        }
    };
    command
        .current_dir(root)
        .env("PATH", tools::tool_paths(Some(root))?)
        .args(["--flash"])
        .arg(img.join("flash.bin"))
        .args(["--sd"])
        .arg(img.join("sd.img"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
        .spawn()
        .map_err(|error| io::Error::other(format!("Could not start simulator: {error}")))
}

fn run(
    root: &Path,
    mode: Mode,
    fresh: bool,
    commands: Receiver<Input>,
    state: &Arc<Mutex<State>>,
) -> io::Result<()> {
    let directory = data_dir()?;
    prepare(root, &directory, fresh)?;
    let mut child = process(root, mode, &directory)?;
    let mut input = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("Simulator input is unavailable"))?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Simulator output is unavailable"))?;
    let errors = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("Simulator error output is unavailable"))?;
    let view = Arc::clone(state);
    let diagnostics = Arc::clone(state);
    let reader = thread::spawn(move || {
        let result = read_packets(BufReader::new(output), &view);
        if let Err(error) = result
            && let Ok(mut state) = view.lock()
        {
            state.message(&error.to_string());
            state.revision += 1;
        }
    });
    let logs = thread::spawn(move || {
        for line in BufReader::new(errors).lines().map_while(Result::ok) {
            if let Ok(mut state) = diagnostics.lock() {
                state.message(&line);
                state.revision += 1;
            }
        }
    });
    let result = loop {
        if let Some(exit) = child.try_wait()? {
            break if exit.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("Simulator exited with {exit}")))
            };
        }
        match commands.recv_timeout(Duration::from_millis(40)) {
            Ok(Input::Buttons(bits)) => {
                if let Err(error) = writeln!(input, "K {bits:x}") {
                    break Err(error);
                }
            }
            Ok(Input::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = input.write_all(b"Q\n");
                let started = Instant::now();
                while child.try_wait()?.is_none() {
                    if started.elapsed() > Duration::from_secs(4) {
                        child.kill()?;
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                }
                break Ok(());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    if result.is_err() && child.try_wait()?.is_none() {
        let _ = child.kill();
    }
    child.wait()?;
    let _ = reader.join();
    let _ = logs.join();
    result
}

fn read_packets(mut output: impl Read, view: &Arc<Mutex<State>>) -> io::Result<()> {
    let mut screen = Screen::default();
    let mut buffer = Vec::new();
    let mut speaker = None;
    loop {
        let mut tag = [0];
        if output.read(&mut tag)? == 0 {
            return Ok(());
        }
        let mut length = [0; 4];
        output.read_exact(&mut length)?;
        let length = u32::from_le_bytes(length) as usize;
        if length > HDMI.0 as usize * HDMI.1 as usize * 3 + 4 {
            return Err(io::Error::other("Simulator sent an invalid packet size"));
        }
        buffer.resize(length, 0);
        output.read_exact(&mut buffer)?;
        if tag[0] == b'A'
            && let Some((bytes, _)) = buffer.split_first_chunk::<4>()
        {
            let speaker = speaker.get_or_insert_with(Playback::open);
            if let Ok(playback) = speaker {
                playback.beep(u32::from_le_bytes(*bytes));
            }
        }
        if let Ok(mut state) = view.lock() {
            state.display(tag[0], &buffer, &mut screen);
        }
    }
}
