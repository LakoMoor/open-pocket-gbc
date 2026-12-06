use crate::install::{Images, Target};
use std::{
    env, fs,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Copy)]
pub enum Profile {
    Full,
    Minimal,
}

impl Profile {
    pub fn bitstream(self) -> &'static str {
        match self {
            Self::Full => "build/gbc_top/gbc_top.fs",
            Self::Minimal => "build/minimal-states/gbc_top.fs",
        }
    }

    fn defines(self) -> &'static str {
        match self {
            Self::Full => "-D INPUT_MOVIES",
            Self::Minimal => "-D MINIMAL -D SAVESTATES -D INPUT_MOVIES",
        }
    }
}

pub enum Job {
    BuildFirmware,
    BuildSimulator,
    BuildBitstream(Profile),
    LoadSram(PathBuf),
    WriteFlash(Target, PathBuf),
    UpdateBoard(Profile, bool),
    PrepareCard(PathBuf, Profile, bool),
}

pub fn checkout(path: &Path) -> bool {
    ["build.sh", "fw/build.sh", "rtl/files.f"]
        .iter()
        .all(|file| path.join(file).is_file())
}

pub fn data_dir() -> Option<PathBuf> {
    if let Some(directory) = env::var_os("OPGBC_STUDIO_DATA") {
        return Some(PathBuf::from(directory));
    }
    let home = env::home_dir()?;
    let directory = if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Open Pocket Studio")
    } else if cfg!(target_os = "windows") {
        PathBuf::from(env::var_os("APPDATA")?).join("Open Pocket Studio")
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .map_or_else(|| home.join(".config"), PathBuf::from)
            .join("open-pocket-studio")
    };
    Some(directory)
}

fn config_file() -> Option<PathBuf> {
    data_dir().map(|directory| directory.join("checkout.txt"))
}

pub fn find_checkout() -> Option<PathBuf> {
    let saved = config_file()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(PathBuf::from);
    let cwd = env::current_dir().ok();
    [
        env::var_os("OPGBC_ROOT").map(PathBuf::from),
        saved,
        cwd.as_ref()
            .and_then(|path| path.ancestors().find(|ancestor| checkout(ancestor)))
            .map(Path::to_path_buf),
    ]
    .into_iter()
    .flatten()
    .find(|path| checkout(path))
}

pub fn save_checkout(root: &Path) -> io::Result<()> {
    let file = config_file()
        .ok_or_else(|| io::Error::other("Could not locate Studio settings directory"))?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(file, root.as_os_str().as_encoded_bytes())
}

pub fn tool_paths(root: Option<&Path>) -> io::Result<std::ffi::OsString> {
    let suite = env::var_os("TOOLS").map(PathBuf::from).or_else(|| {
        [
            root.map(|root| root.join("build/toolchain/oss-cad-suite")),
            env::home_dir().map(|path| path.join("oss-cad-suite")),
            Some(PathBuf::from("/opt/oss-cad-suite")),
            Some(PathBuf::from("E:/tools/oss-cad-suite")),
        ]
        .into_iter()
        .flatten()
        .find(|path| path.join("bin").is_dir())
    });
    let mut paths = Vec::new();
    if let Some(suite) = suite {
        paths.extend([suite.join("bin"), suite.join("lib")]);
    }
    if cfg!(target_os = "macos") {
        paths.extend([
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]);
    }
    if let Some(path) = env::var_os("PATH") {
        paths.extend(env::split_paths(&path));
    }
    env::join_paths(paths).map_err(io::Error::other)
}

fn ghdl(root: &Path) -> Option<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("/opt/homebrew/bin/ghdl"),
        PathBuf::from("/usr/local/bin/ghdl"),
    ];
    if let Ok(entries) = fs::read_dir(root.join("build/toolchain/ghdl-official")) {
        let mut installed = entries
            .flatten()
            .map(|entry| entry.path().join("bin/ghdl"))
            .collect::<Vec<_>>();
        installed.sort_by(|first, second| second.cmp(first));
        candidates.extend(installed);
    }
    candidates.into_iter().find(|path| path.is_file())
}

fn bash() -> PathBuf {
    if cfg!(target_os = "windows") {
        let git = PathBuf::from("C:/Program Files/Git/bin/bash.exe");
        if git.is_file() {
            return git;
        }
    }
    PathBuf::from("bash")
}

fn build(root: Option<&Path>, script: &str) -> io::Result<Command> {
    let root = root
        .filter(|path| checkout(path))
        .ok_or_else(|| io::Error::other("Select an Open Pocket GBC checkout"))?;
    let mut command = Command::new(bash());
    command.current_dir(root).arg(script);
    Ok(command)
}

impl Job {
    pub fn uses_board(&self) -> bool {
        matches!(
            self,
            Self::LoadSram(_) | Self::WriteFlash(..) | Self::UpdateBoard(..)
        )
    }

    pub fn run(&self, root: Option<&Path>, mut log: impl FnMut(&str)) -> io::Result<()> {
        let mut command = match self {
            Self::BuildFirmware => build(root, "fw/build.sh")?,
            Self::BuildSimulator => build(root, "sim/tang/build.sh")?,
            Self::BuildBitstream(profile) => {
                let mut command = build(root, "build.sh")?;
                let output = Path::new(profile.bitstream())
                    .parent()
                    .ok_or_else(|| io::Error::other("Bitstream output directory is missing"))?;
                command
                    .arg("gbc_top")
                    .env("DEFS", profile.defines())
                    .env("OUT_DIR", output)
                    .env("REUSE_SYNTH", "0");
                if cfg!(target_os = "macos")
                    && matches!(profile, Profile::Minimal)
                    && env::var_os("GHDL").is_none()
                    && let Some(path) = root.and_then(ghdl)
                {
                    command.env("GHDL", path);
                }
                command
            }
            Self::LoadSram(path) => {
                if path
                    .extension()
                    .is_none_or(|ext| !ext.eq_ignore_ascii_case("fs"))
                    || !path.is_file()
                {
                    return Err(io::Error::other("Select a Gowin .fs bitstream for SRAM"));
                }
                let mut command = Command::new("openFPGALoader");
                command
                    .args(["--freq", "1000000", "-b", "tangnano20k", "-m"])
                    .arg(path.canonicalize()?);
                command
            }
            Self::WriteFlash(target, path) => return target.flash(path, root, &mut log),
            Self::UpdateBoard(profile, latest) => {
                return images(root, *profile, *latest, &mut log)?.flash(root, &mut log);
            }
            Self::PrepareCard(destination, profile, latest) => {
                images(root, *profile, *latest, &mut log)?.write_card(destination)?;
                log("On the board, open System → System Update.");
                return Ok(());
            }
        };
        command.env("PATH", tool_paths(root)?);
        run_command(command, &mut log)
    }
}

fn images(
    root: Option<&Path>,
    profile: Profile,
    latest: bool,
    log: &mut impl FnMut(&str),
) -> io::Result<Images> {
    if latest {
        Images::from_release(profile, log)
    } else {
        Images::from_checkout(
            root.ok_or_else(|| io::Error::other("Select a checkout first"))?,
            profile,
        )
    }
}

pub fn run_command(mut command: Command, log: &mut impl FnMut(&str)) -> io::Result<()> {
    let (reader, writer) = io::pipe()?;
    command
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer);
    let mut child = command.spawn().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!(
                "Could not start {}: {error}",
                command.get_program().to_string_lossy()
            ),
        )
    })?;
    drop(command);
    let mut reader = BufReader::new(reader);
    let mut bytes = Vec::new();
    let mut read_result = Ok(());
    loop {
        bytes.clear();
        match reader.read_until(b'\n', &mut bytes) {
            Ok(0) => break,
            Ok(_) => {
                for line in String::from_utf8_lossy(&bytes).split(['\n', '\r']) {
                    if !line.is_empty() {
                        log(line);
                    }
                }
            }
            Err(error) => {
                read_result = Err(error);
                break;
            }
        }
    }
    let status = child.wait()?;
    read_result?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("Command exited with {status}")))
    }
}

pub fn source_files(root: &Path) -> io::Result<Vec<(PathBuf, String)>> {
    let firmware = root.join("fw");
    let mut files = Vec::new();
    for dir in ["src", "home"] {
        for entry in fs::read_dir(firmware.join(dir))? {
            let entry = entry?;
            let path = entry.path();
            let extension = path.extension().and_then(|ext| ext.to_str());
            if entry.file_type()?.is_file()
                && matches!(
                    extension,
                    Some("c" | "h" | "S" | "asm" | "py" | "ld" | "sh" | "inc")
                )
            {
                files.push((
                    path,
                    format!("{dir}/{}", entry.file_name().to_string_lossy()),
                ));
            }
        }
    }
    files.sort_by(|first, second| first.1.cmp(&second.1));
    Ok(files)
}

pub fn open_source(file: &Path) -> io::Result<()> {
    let mut command = if let Some(editor) = env::var_os("VISUAL").or_else(|| env::var_os("EDITOR"))
    {
        Command::new(editor)
    } else if cfg!(target_os = "macos") {
        let mut command = Command::new("/usr/bin/open");
        command.arg("-t");
        command
    } else if cfg!(target_os = "windows") {
        Command::new("notepad.exe")
    } else {
        Command::new("xdg-open")
    };
    let mut child = command.arg(file).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
