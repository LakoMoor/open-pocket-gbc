use crate::{screen::Pictures, tools};
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

const FPS: u32 = 20;
const AUDIO_RATE: u32 = 16_000;
const AUDIO_PER_FRAME: usize = (AUDIO_RATE / FPS) as usize;
const FRAME_PERIOD: Duration = Duration::from_millis(1000 / FPS as u64);
const WIDTH_HEIGHT: &str = "720x480";

#[derive(Default)]
pub struct AudioTap(Mutex<Option<VecDeque<u8>>>);

impl AudioTap {
    pub fn push(&self, bytes: &[u8]) {
        if let Ok(mut tap) = self.0.lock()
            && let Some(samples) = tap.as_mut()
        {
            samples.extend(bytes);
            // Bound drift and memory if the computer or encoder briefly stalls.
            let excess = samples.len().saturating_sub(8 * AUDIO_PER_FRAME);
            samples.drain(..excess);
        }
    }

    fn set(&self, active: bool) {
        if let Ok(mut tap) = self.0.lock() {
            *tap = active.then(VecDeque::new);
        }
    }

    fn take_frame(&self, output: &mut [u8]) -> usize {
        let Ok(mut tap) = self.0.lock() else { return 0 };
        let Some(samples) = tap.as_mut() else {
            return 0;
        };
        let length = output.len().min(samples.len());
        for (byte, sample) in output.iter_mut().zip(samples.drain(..length)) {
            *byte = sample;
        }
        length
    }
}

pub struct Recording {
    stop: Sender<()>,
    pub result: Receiver<io::Result<PathBuf>>,
    pub finishing: bool,
}

impl Recording {
    pub fn start(
        path: PathBuf,
        audio: Arc<AudioTap>,
        frame: impl FnMut() -> Option<Arc<Pictures>> + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, ending) = mpsc::channel();
        let (done, result) = mpsc::channel();
        audio.set(true);
        let tap = audio.clone();
        let created = thread::Builder::new()
            .name("studio-recording".into())
            .spawn(move || {
                let result = encode(&path, &ending, &tap, frame).map(|()| path);
                tap.set(false);
                let _ = done.send(result);
            });
        if let Err(error) = created {
            audio.set(false);
            return Err(error);
        }
        Ok(Self {
            stop,
            result,
            finishing: false,
        })
    }

    pub fn finish(&mut self) {
        self.finishing = true;
        let _ = self.stop.send(());
    }
}

fn encode(
    path: &Path,
    stop: &Receiver<()>,
    audio: &AudioTap,
    mut frame: impl FnMut() -> Option<Arc<Pictures>>,
) -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let silent = dir.path().join("video.webm");
    let samples = dir.path().join("audio.pcm");
    let errors = dir.path().join("ffmpeg.log");
    let mut pcm = File::create(&samples)?;
    let executable_path = tools::tool_paths(None)?;
    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg
        .env("PATH", &executable_path)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            WIDTH_HEIGHT,
            "-framerate",
            &FPS.to_string(),
            "-i",
            "pipe:0",
            "-c:v",
            "libvpx-vp9",
            "-deadline",
            "realtime",
            "-cpu-used",
            "6",
            "-threads",
            "2",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&silent)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(File::create(&errors)?);
    let mut process = ffmpeg.spawn().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("FFmpeg is required for WebM recording: {error}"),
        )
    })?;

    let mut frames = 0u64;
    let mut sample_count = 0usize;
    let mut last = None;
    let result: io::Result<()> = (|| {
        let mut video = process
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("FFmpeg input is unavailable"))?;
        let mut next = Instant::now();
        loop {
            let now = Instant::now();
            if now < next {
                match stop.recv_timeout(next - now) {
                    Ok(()) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                    Err(RecvTimeoutError::Timeout) => {}
                }
            } else if !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                return Ok(());
            }
            if let Some(picture) = frame() {
                last = Some(picture);
            }
            if let Some(picture) = &last {
                video.write_all(picture.hdmi.as_raw())?;
                let mut sound = [128u8; AUDIO_PER_FRAME];
                sample_count += audio.take_frame(&mut sound);
                pcm.write_all(&sound)?;
                frames += 1;
            }
            next += FRAME_PERIOD;
            if Instant::now().saturating_duration_since(next) > Duration::from_secs(1) {
                next = Instant::now();
            }
        }
    })();
    let status = process.wait()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "FFmpeg failed: {}",
            fs::read_to_string(&errors)?.trim()
        )));
    }
    result?;
    if frames == 0 {
        return Err(io::Error::other("No frames were recorded"));
    }
    pcm.sync_all()?;

    let output = tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
    if sample_count == 0 {
        fs::copy(&silent, output.path())?;
    } else {
        let result = Command::new("ffmpeg")
            .env("PATH", executable_path)
            .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
            .arg(&silent)
            .args(["-f", "u8", "-ar", &AUDIO_RATE.to_string(), "-ac", "1", "-i"])
            .arg(&samples)
            .args(["-c:v", "copy", "-c:a", "libopus", "-shortest", "-f", "webm"])
            .arg(output.path())
            .output()?;
        if !result.status.success() {
            return Err(io::Error::other(format!(
                "FFmpeg audio: {}",
                String::from_utf8_lossy(&result.stderr).trim()
            )));
        }
    }
    output.as_file().sync_all()?;
    output.persist(path)?;
    Ok(())
}
