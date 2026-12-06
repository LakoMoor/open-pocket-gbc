use crate::{
    tools::{self, Profile},
    update,
};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};

const REPO: &str = "LakoMoor/open-pocket-gbc";
const MIB: usize = 0x100000;

#[derive(Clone, Copy)]
pub enum Target {
    Firmware,
    Bitstream,
    Games,
}

impl Target {
    pub fn label(self) -> &'static str {
        match self {
            Self::Firmware => "Firmware",
            Self::Bitstream => "FPGA bitstream",
            Self::Games => "Flash game library",
        }
    }

    fn offset(self) -> &'static str {
        match self {
            Self::Firmware => "0x100000",
            Self::Bitstream => "0",
            Self::Games => "0x200000",
        }
    }

    pub fn bytes(self, file: &Path) -> io::Result<Vec<u8>> {
        let data = fs::read(file)?;
        if matches!(self, Self::Bitstream)
            && file
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("fs"))
        {
            return pack_fs(&data);
        }
        let valid = match self {
            Self::Firmware => {
                if let Some((header, contents)) = data.split_first_chunk::<4>() {
                    contents.len() >= 12
                        && contents.len() < 0x70000
                        && u32::from_le_bytes(*header) as usize == contents.len()
                } else {
                    false
                }
            }
            Self::Bitstream => (100_000..=MIB).contains(&data.len()),
            Self::Games => data.len() >= 16 && data.len() <= 4 * MIB && data.starts_with(b"GBCP"),
        };
        if !valid {
            return Err(io::Error::other(format!(
                "Invalid {} image: {}",
                self.label(),
                file.display()
            )));
        }
        Ok(data)
    }

    pub fn flash(
        self,
        file: &Path,
        root: Option<&Path>,
        log: &mut impl FnMut(&str),
    ) -> io::Result<()> {
        let data = self.bytes(file)?;
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("image.bin");
        fs::write(&source, &data)?;
        let mut loader = Command::new("openFPGALoader");
        loader
            .env("PATH", tools::tool_paths(root)?)
            .args([
                "--freq",
                "1000000",
                "-b",
                "tangnano20k",
                "-f",
                "--verify",
                "-o",
                self.offset(),
                "--file-type",
                "bin",
            ])
            .arg(source);
        log(&format!("Writing {}", self.label()));
        match tools::run_command(loader, log) {
            Err(error) if !matches!(self, Self::Games) => {
                log(&format!("JTAG failed: {error}. Trying USB UART."));
                update::write(&data, matches!(self, Self::Bitstream), log)
            }
            result => result,
        }
    }
}

pub struct Images {
    firmware: Vec<u8>,
    bitstream: Vec<u8>,
}

impl Images {
    pub fn from_checkout(root: &Path, profile: Profile) -> io::Result<Self> {
        Ok(Self {
            firmware: Target::Firmware.bytes(&root.join("fw/build/fw.bin"))?,
            bitstream: Target::Bitstream.bytes(&root.join(profile.bitstream()))?,
        })
    }

    pub fn from_release(profile: Profile, log: &mut impl FnMut(&str)) -> io::Result<Self> {
        let json = fetch(
            &format!("https://api.github.com/repos/{REPO}/releases/latest"),
            256 * 1024,
        )?;
        let release: serde_json::Value = serde_json::from_slice(&json).map_err(io::Error::other)?;
        let tag = release["tag_name"]
            .as_str()
            .ok_or_else(|| io::Error::other("Release has no version"))?;
        let bitstream = if matches!(profile, Profile::Minimal) {
            "opgbc_fpga_min.bin"
        } else {
            "opgbc_fpga.bin"
        };
        let pull = |name| -> io::Result<Vec<u8>> {
            let url = release["assets"]
                .as_array()
                .and_then(|assets| assets.iter().find(|asset| asset["name"] == name))
                .and_then(|asset| asset["browser_download_url"].as_str())
                .filter(|url| {
                    url.starts_with(&format!("https://github.com/{REPO}/releases/download/"))
                })
                .ok_or_else(|| io::Error::other(format!("Missing release asset {name}")))?;
            fetch(url, MIB)
        };
        log(&format!("Downloading {tag} firmware and FPGA bitstream"));
        let stage = tempfile::tempdir()?;
        let fw = stage.path().join("firmware.bin");
        fs::write(&fw, pull("opgbc_fw.bin")?)?;
        let fpga = stage.path().join("fpga.bin");
        fs::write(&fpga, pull(bitstream)?)?;
        Ok(Self {
            firmware: Target::Firmware.bytes(&fw)?,
            bitstream: Target::Bitstream.bytes(&fpga)?,
        })
    }

    pub fn write_card(&self, directory: &Path) -> io::Result<()> {
        let write = |name, data: &[u8]| -> io::Result<()> {
            let mut file = tempfile::NamedTempFile::new_in(directory)?;
            file.write_all(data)?;
            file.as_file().sync_all()?;
            file.persist(directory.join(name))?;
            Ok(())
        };
        write("opgbc_fw.bin", &self.firmware)?;
        write("opgbc_fpga.bin", &self.bitstream)
    }

    pub fn flash(&self, root: Option<&Path>, log: &mut impl FnMut(&str)) -> io::Result<()> {
        let stage = tempfile::tempdir()?;
        for (target, data) in [
            (Target::Bitstream, &self.bitstream),
            (Target::Firmware, &self.firmware),
        ] {
            let path: PathBuf = stage.path().join(target.offset()).with_extension("bin");
            fs::write(&path, data)?;
            target.flash(&path, root, log)?;
        }
        Ok(())
    }
}

fn fetch(url: &str, max_bytes: usize) -> io::Result<Vec<u8>> {
    let output = Command::new("curl")
        .args([
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "75",
            "--user-agent",
            "Open-Pocket-Studio",
        ])
        .arg("--max-filesize")
        .arg(max_bytes.to_string())
        .arg(url)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(output.stdout)
}

fn pack_fs(text: &[u8]) -> io::Result<Vec<u8>> {
    let text = std::str::from_utf8(text).map_err(io::Error::other)?;
    let mut image = Vec::new();
    let mut byte = 0u8;
    let mut width = 0;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("//"))
    {
        for bit in line.bytes() {
            if !matches!(bit, b'0' | b'1') {
                return Err(io::Error::other("Invalid Gowin bitstream text"));
            }
            byte = (byte << 1) | (bit - b'0');
            width += 1;
            if width == 8 {
                image.push(byte);
                width = 0;
            }
        }
    }
    if width != 0 || !(100_000..=MIB).contains(&image.len()) {
        return Err(io::Error::other("Invalid Gowin bitstream size"));
    }
    Ok(image)
}
