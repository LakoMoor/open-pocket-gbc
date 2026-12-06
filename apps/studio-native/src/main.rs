mod audio;
mod install;
mod protocol;
mod recording;
mod screen;
mod serial;
mod settings;
mod simulator;
mod tools;
mod update;

use gpui::{
    App, Bounds, Context, FocusHandle, PathPromptOptions, PromptLevel, Render, RenderImage,
    Subscription, Window, WindowBounds, WindowOptions, div, img, prelude::*, px, rgb, size,
};
use image::RgbaImage;
use install::Target;
use recording::Recording;
use screen::{Pictures, Screen};
use serial::{Command, Connection, Status};
use std::{
    env,
    error::Error,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    sync::atomic::Ordering,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use tools::{Job, Profile};

#[derive(Clone, Copy)]
enum FileAction {
    Checkout,
    Sram,
    Flash(Target),
    Card,
}

enum JobEvent {
    Log(String),
    Done(io::Result<()>),
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Remote,
    Build,
    Settings,
    Simulator,
    Sources,
}

struct SimulatorPane {
    session: Option<simulator::Session>,
    mode: simulator::Mode,
    hdmi: Option<Arc<RenderImage>>,
    lcd: Option<Arc<RenderImage>>,
    revision: u64,
    image_revisions: [u64; 2],
    keys: u16,
    status: String,
    log: String,
}

impl Default for SimulatorPane {
    fn default() -> Self {
        Self {
            session: None,
            mode: simulator::Mode::Rtl { hdmi: true },
            hdmi: None,
            lcd: None,
            revision: 0,
            image_revisions: [0; 2],
            keys: 0,
            status: String::new(),
            log: String::new(),
        }
    }
}

struct Studio {
    port: Option<String>,
    connection: Option<Connection>,
    focus: FocusHandle,
    _activation: Subscription,
    status: Status,
    revision: u64,
    pictures: Option<Arc<Pictures>>,
    hdmi: Option<Arc<RenderImage>>,
    lcd: Option<Arc<RenderImage>>,
    log: String,
    notice: String,
    page: Page,
    checkout: Option<PathBuf>,
    job: Option<Receiver<JobEvent>>,
    job_log: Vec<String>,
    settings: Option<Result<Arc<[settings::OptionRow]>, String>>,
    settings_page: usize,
    sound: bool,
    install_profile: Profile,
    latest_release: bool,
    recording: Option<Recording>,
    simulator: SimulatorPane,
    simulate_after_build: bool,
}

impl Studio {
    fn new(port: Option<String>, live: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let activation = cx.observe_window_activation(window, |studio, window, _| {
            if !window.is_window_active() {
                studio.send(Command::Input(b'0'));
                studio.sim_keys(0);
            }
        });
        cx.spawn(async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(24))
                    .await;
                if entity.update(cx, |studio, cx| studio.update(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();

        let mut studio = Self {
            port,
            connection: None,
            focus,
            _activation: activation,
            status: Status::Disconnected,
            revision: 0,
            pictures: None,
            hdmi: None,
            lcd: None,
            log: String::new(),
            notice: String::new(),
            page: Page::Remote,
            checkout: tools::find_checkout(),
            job: None,
            job_log: Vec::new(),
            settings: None,
            settings_page: 0,
            sound: false,
            install_profile: Profile::Full,
            latest_release: true,
            recording: None,
            simulator: SimulatorPane::default(),
            simulate_after_build: false,
        };
        if live && studio.connect() {
            studio.send(Command::Screen(false));
        }
        studio
    }

    fn connect(&mut self) -> bool {
        let path = self.port.clone().map_or_else(serial::default_port, Ok);
        match path
            .and_then(|path| Connection::open(path.clone()).map(|connection| (path, connection)))
        {
            Ok((path, connection)) => {
                connection.sound.store(self.sound, Ordering::Relaxed);
                self.port = Some(path);
                self.connection = Some(connection);
                self.revision = 0;
                self.log.clear();
                self.settings = None;
                self.notice.clear();
                self.status = Status::Connected;
                true
            }
            Err(error) => {
                self.status = Status::Error(error.to_string());
                false
            }
        }
    }

    fn send(&self, command: Command) {
        if let Some(connection) = &self.connection {
            let _ = connection.commands.send(command);
        }
    }

    fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        self.sound = !self.sound;
        if let Some(connection) = &self.connection {
            connection.sound.store(self.sound, Ordering::Relaxed);
        }
        cx.notify();
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.status = Status::Stopping;
        self.send(Command::Disconnect);
        cx.notify();
    }

    fn update(&mut self, cx: &mut Context<Self>) {
        self.update_job(cx);
        self.update_simulator(cx);
        self.update_recording(cx);
        let Some(connection) = &self.connection else {
            return;
        };
        let Ok(update) = connection.update.lock() else {
            return;
        };
        if update.revision == self.revision {
            return;
        }
        self.revision = update.revision;
        self.status = update.status.clone();
        let log = update.log.iter().rev().take(6).cloned().collect::<Vec<_>>();
        self.log = log.iter().rev().cloned().collect::<Vec<_>>().join("\n");
        let pictures = update.pictures.clone();
        self.settings = update.settings.clone();
        drop(update);

        let same = match (&self.pictures, &pictures) {
            (Some(current), Some(next)) => Arc::ptr_eq(current, next),
            (None, None) => true,
            _ => false,
        };
        if !same {
            if let Some(previous) = self.hdmi.take() {
                cx.drop_image(previous, None);
            }
            if let Some(previous) = self.lcd.take() {
                cx.drop_image(previous, None);
            }
            if let Some(next) = &pictures {
                self.hdmi = Some(render_image(&next.hdmi));
                self.lcd = Some(render_image(&next.lcd));
            }
            self.pictures = pictures;
        }
        if matches!(self.status, Status::Error(_) | Status::Disconnected) {
            self.connection = None;
        }
        cx.notify();
    }

    fn start_simulator(&mut self, fresh: bool, cx: &mut Context<Self>) {
        if self.simulator.session.is_some() || self.job.is_some() {
            return;
        }
        let Some(root) = self.checkout.clone() else {
            self.simulator.status = "Select a checkout in Build and flash.".into();
            cx.notify();
            return;
        };
        match simulator::Session::start(root, self.simulator.mode, fresh) {
            Ok(session) => {
                let mode = self.simulator.mode;
                if let Some(image) = self.simulator.hdmi.take() {
                    cx.drop_image(image, None);
                }
                if let Some(image) = self.simulator.lcd.take() {
                    cx.drop_image(image, None);
                }
                self.simulator = SimulatorPane {
                    session: Some(session),
                    mode,
                    status: "Starting simulator…".into(),
                    ..Default::default()
                };
            }
            Err(error) => self.simulator.status = error.to_string(),
        }
        cx.notify();
    }

    fn update_simulator(&mut self, cx: &mut Context<Self>) {
        let sim = &mut self.simulator;
        let Some(session) = &sim.session else { return };
        let Ok(state) = session.state.lock() else {
            return;
        };
        if state.revision == sim.revision {
            return;
        }
        sim.revision = state.revision;
        if state.hdmi_revision != sim.image_revisions[0] {
            if let Some(image) = sim.hdmi.replace(render_image(&state.hdmi)) {
                cx.drop_image(image, None);
            }
            sim.image_revisions[0] = state.hdmi_revision;
        }
        if state.lcd_revision != sim.image_revisions[1] {
            if let Some(image) = sim.lcd.replace(render_image(&state.lcd)) {
                cx.drop_image(image, None);
            }
            sim.image_revisions[1] = state.lcd_revision;
        }
        let start = state.log.len().saturating_sub(12);
        sim.log = state
            .log
            .iter()
            .skip(start)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        let finished = state.finished;
        if state.ms > 0 {
            sim.status = format!("{:.2} seconds simulated", f64::from(state.ms) / 1000.0);
        }
        drop(state);
        if finished {
            sim.session = None;
            sim.keys = 0;
            sim.status = "Simulator stopped".into();
        }
        cx.notify();
    }

    fn sim_keys(&mut self, state: u16) {
        if let Some(session) = &self.simulator.session
            && state != self.simulator.keys
        {
            self.simulator.keys = state;
            let _ = session.input.send(simulator::Input::Buttons(state));
        }
    }

    fn sources_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sources = self
            .checkout
            .as_deref()
            .map(tools::source_files)
            .transpose();
        let mut page = div()
            .id("sources-body")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_y_scroll();
        match sources {
            Ok(Some(sources)) => {
                page = page.child(
                    "Open a firmware source file in your text editor, then build it in Studio.",
                );
                if self.job.is_none() {
                    page = page.child(
                        div()
                            .flex()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                button("source-build", "Build firmware").on_click(cx.listener(
                                    |studio, _, _, cx| studio.run_job(Job::BuildFirmware, cx),
                                )),
                            )
                            .child(button("source-run", "Build and run in simulator").on_click(
                                cx.listener(|studio, _, _, cx| {
                                    studio.run_job(Job::BuildFirmware, cx);
                                    studio.simulate_after_build = studio.job.is_some();
                                }),
                            ))
                            .child(button("source-flash", "Flash built firmware").on_click(
                                cx.listener(|studio, _, win, cx| {
                                    if let Some(root) = &studio.checkout {
                                        let path = root.join("fw/build/fw.bin");
                                        let description = path.display().to_string();
                                        studio.confirm_flash(
                                            Job::WriteFlash(Target::Firmware, path),
                                            &description,
                                            win,
                                            cx,
                                        );
                                    }
                                }),
                            )),
                    );
                }
                for (path, label) in sources {
                    page = page.child(
                        div()
                            .id(label.clone())
                            .cursor_pointer()
                            .p_2()
                            .rounded_md()
                            .bg(rgb(0x263244))
                            .hover(|style| style.bg(rgb(0x354660)))
                            .child(label)
                            .on_click(cx.listener(move |studio, _, _, cx| {
                                if let Err(error) = tools::open_source(&path) {
                                    studio.job_log = vec![error.to_string()];
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
            Ok(None) => page = page.child("Select a checkout in Build and flash."),
            Err(error) => page = page.child(error.to_string()),
        }
        page.when(!self.job_log.is_empty(), |page| {
            page.child(div().text_sm().child(self.job_log.join("\n")))
        })
    }

    fn simulator_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let panel = &self.simulator;
        let idle = panel.session.is_none() && self.job.is_none();
        div()
            .id("sim-body")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .when(idle, |row| {
                        row.child(
                            button(
                                "sim-rtl",
                                if matches!(panel.mode, simulator::Mode::Rtl { .. }) {
                                    "✓ FPGA RTL"
                                } else {
                                    "FPGA RTL"
                                },
                            )
                            .on_click(cx.listener(
                                |studio, _, _, cx| {
                                    studio.simulator.mode = simulator::Mode::Rtl { hdmi: true };
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                "sim-fast",
                                if panel.mode == simulator::Mode::Firmware {
                                    "✓ Firmware model"
                                } else {
                                    "Firmware model"
                                },
                            )
                            .on_click(cx.listener(
                                |studio, _, _, cx| {
                                    studio.simulator.mode = simulator::Mode::Firmware;
                                    cx.notify();
                                },
                            )),
                        )
                        .when_some(
                            match panel.mode {
                                simulator::Mode::Rtl { hdmi } => Some(hdmi),
                                _ => None,
                            },
                            |row, hdmi| {
                                row.child(
                                    button("sim-hdmi", if hdmi { "HDMI on" } else { "HDMI off" })
                                        .on_click(cx.listener(move |studio, _, _, cx| {
                                            studio.simulator.mode =
                                                simulator::Mode::Rtl { hdmi: !hdmi };
                                            cx.notify();
                                        })),
                                )
                            },
                        )
                        .child(button("sim-build", "Build RTL simulator").on_click(
                            cx.listener(|studio, _, _, cx| studio.run_job(Job::BuildSimulator, cx)),
                        ))
                        .child(
                            button("sim-run", "Run built firmware").on_click(cx.listener(
                                |studio, _, win, cx| {
                                    studio.focus.focus(win, cx);
                                    studio.start_simulator(true, cx);
                                },
                            )),
                        )
                        .child(
                            button("sim-resume", "Resume saved flash").on_click(cx.listener(
                                |studio, _, win, cx| {
                                    studio.focus.focus(win, cx);
                                    studio.start_simulator(false, cx);
                                },
                            )),
                        )
                        .child(
                            button("sim-sd-export", "Open SD files").on_click(cx.listener(
                                |studio, _, _, cx| {
                                    cx.spawn(async move |entity, cx| {
                                        let outcome = cx
                                            .background_executor()
                                            .spawn(async { simulator::export_sd() })
                                            .await;
                                        let _ = entity.update(cx, |studio, cx| {
                                            match outcome {
                                                Ok(path) => cx.reveal_path(&path),
                                                Err(error) => {
                                                    studio.simulator.status = error.to_string()
                                                }
                                            }
                                            cx.notify();
                                        });
                                    })
                                    .detach();
                                    studio.simulator.status = "Reading simulated SD card…".into();
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .when(panel.session.is_some(), |row| {
                        row.child(button("sim-stop", "Stop simulation").on_click(cx.listener(
                            |studio, _, _, _| {
                                if let Some(session) = &studio.simulator.session {
                                    let _ = session.input.send(simulator::Input::Stop);
                                }
                            },
                        )))
                    }),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0xa6c0dc))
                    .child(panel.status.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(420.))
                            .bg(rgb(0x080c10))
                            .when_some(panel.hdmi.clone(), |stage, image| {
                                stage.child(img(image).size_full())
                            }),
                    )
                    .child(
                        div()
                            .size(px(128.))
                            .bg(rgb(0x080c10))
                            .when_some(panel.lcd.clone(), |stage, image| {
                                stage.child(img(image).size_full())
                            }),
                    ),
            )
            .when(!panel.log.is_empty(), |page| {
                page.child(div().text_sm().child(panel.log.clone()))
            })
            .when(!self.job_log.is_empty(), |page| {
                page.child(div().text_sm().child(self.job_log.join("\n")))
            })
    }

    fn update_recording(&mut self, cx: &mut Context<Self>) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        if !matches!(self.status, Status::Live { .. }) && !recording.finishing {
            recording.finish();
        }
        let result = match recording.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(io::Error::other("Recording worker stopped"))
            }
        };
        self.notice = result.map_or_else(
            |error| error.to_string(),
            |path| format!("Recording saved to {}", path.display()),
        );
        self.recording = None;
        cx.notify();
    }

    fn record(&mut self, cx: &mut Context<Self>) {
        if let Some(recording) = &mut self.recording {
            recording.finish();
            cx.notify();
            return;
        }
        let directory =
            env::home_dir().map_or_else(|| PathBuf::from("."), |path| path.join("Movies"));
        let selected = cx.prompt_for_new_path(&directory, Some("Open Pocket.webm"));
        cx.spawn(async move |entity, cx| {
            let result = match selected.await {
                Ok(Ok(Some(path))) => Ok(path.with_extension("webm")),
                Ok(Ok(None)) => return,
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = entity.update(cx, |studio, cx| {
                match result {
                    Ok(path) => {
                        if let Some(connection) = &studio.connection
                            && matches!(studio.status, Status::Live { .. })
                            && studio.recording.is_none()
                        {
                            match connection.record(path) {
                                Ok(recording) => {
                                    studio.recording = Some(recording);
                                    studio.notice.clear();
                                }
                                Err(error) => studio.notice = error.to_string(),
                            }
                        }
                    }
                    Err(error) => studio.notice = error,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn update_job(&mut self, cx: &mut Context<Self>) {
        let Some(job) = &self.job else { return };
        let mut changed = false;
        for event in job.try_iter() {
            changed = true;
            match event {
                JobEvent::Log(line) => {
                    if self.job_log.len() >= 30 {
                        self.job_log.remove(0);
                    }
                    self.job_log.push(line);
                }
                JobEvent::Done(result) => {
                    let run = std::mem::take(&mut self.simulate_after_build) && result.is_ok();
                    self.job_log.push(match result {
                        Ok(()) => "Completed".into(),
                        Err(error) => error.to_string(),
                    });
                    self.job = None;
                    if run {
                        self.page = Page::Simulator;
                        self.start_simulator(true, cx);
                    }
                    break;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }

    fn run_job(&mut self, job: Job, cx: &mut Context<Self>) {
        if self.job.is_some() {
            return;
        }
        if job.uses_board() && self.connection.is_some() {
            self.job_log = vec!["Disconnect UART in Remote before programming the board.".into()];
            cx.notify();
            return;
        }
        let (sender, receiver) = mpsc::sync_channel(256);
        let root = self.checkout.clone();
        self.job_log = vec!["Starting".into()];
        match std::thread::Builder::new()
            .name("studio-tools".into())
            .spawn(move || {
                let result = job.run(root.as_deref(), |line| {
                    let _ = sender.send(JobEvent::Log(line.to_owned()));
                });
                let _ = sender.send(JobEvent::Done(result));
            }) {
            Ok(_) => self.job = Some(receiver),
            Err(error) => self.job_log.push(error.to_string()),
        }
        cx.notify();
    }

    fn confirm_flash(&self, job: Job, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = window.prompt(
            PromptLevel::Warning,
            "Write to the board’s SPI flash?",
            Some(target),
            &["Cancel", "Write and verify"],
            cx,
        );
        cx.spawn(async move |entity, cx| {
            if prompt.await == Ok(1) {
                let _ = entity.update(cx, |studio, cx| studio.run_job(job, cx));
            }
        })
        .detach();
    }

    fn pick_path(&mut self, action: FileAction, cx: &mut Context<Self>) {
        let directories = matches!(action, FileAction::Checkout | FileAction::Card);
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: false,
            prompt: Some(
                match action {
                    FileAction::Checkout => "Select checkout",
                    FileAction::Sram => "Load into SRAM",
                    FileAction::Flash(target) => target.label(),
                    FileAction::Card => "Select SD card root",
                }
                .into(),
            ),
        });
        cx.spawn(async move |entity, cx| {
            let result = match picked.await {
                Ok(Ok(Some(paths))) => Ok(paths.into_iter().next()),
                Ok(Ok(None)) => return,
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = entity.update_in(cx, |studio, window, cx| {
                match (action, result) {
                    (FileAction::Checkout, Ok(Some(path))) if tools::checkout(&path) => {
                        studio.checkout = Some(path.clone());
                        studio.job_log = tools::save_checkout(&path)
                            .err()
                            .map(|error| error.to_string())
                            .into_iter()
                            .collect();
                    }
                    (FileAction::Checkout, Ok(Some(_))) => {
                        studio.job_log =
                            vec!["Select the root of an Open Pocket GBC checkout.".into()];
                    }
                    (FileAction::Sram, Ok(Some(path))) => studio.run_job(Job::LoadSram(path), cx),
                    (FileAction::Flash(target), Ok(Some(path))) => {
                        let description = format!("{} · {}", target.label(), path.display());
                        studio.confirm_flash(
                            Job::WriteFlash(target, path),
                            &description,
                            window,
                            cx,
                        );
                    }
                    (FileAction::Card, Ok(Some(path))) => {
                        studio.run_job(
                            Job::PrepareCard(path, studio.install_profile, studio.latest_release),
                            cx,
                        );
                    }
                    (_, Ok(None)) => {}
                    (_, Err(error)) => studio.job_log = vec![error],
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_lg().child("Install"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        button(
                            "source",
                            if self.latest_release {
                                "Source · Latest release"
                            } else {
                                "Source · Local build"
                            },
                        )
                        .on_click(cx.listener(|studio, _, _, cx| {
                            studio.latest_release = !studio.latest_release;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "profile",
                            if matches!(self.install_profile, Profile::Minimal) {
                                "Profile · Minimal"
                            } else {
                                "Profile · Full"
                            },
                        )
                        .on_click(cx.listener(|studio, _, _, cx| {
                            studio.install_profile = match studio.install_profile {
                                Profile::Full => Profile::Minimal,
                                Profile::Minimal => Profile::Full,
                            };
                            cx.notify();
                        })),
                    )
                    .child(
                        button("update", "Update firmware and FPGA").on_click(cx.listener(
                            |studio, _, win, cx| {
                                let description = format!(
                                    "{} firmware and {} bitstream",
                                    if studio.latest_release {
                                        "Latest release"
                                    } else {
                                        "Local build"
                                    },
                                    if matches!(studio.install_profile, Profile::Minimal) {
                                        "Minimal"
                                    } else {
                                        "Full"
                                    }
                                );
                                studio.confirm_flash(
                                    Job::UpdateBoard(studio.install_profile, studio.latest_release),
                                    &description,
                                    win,
                                    cx,
                                );
                            },
                        )),
                    )
                    .child(button("prepare-card", "Prepare SD card").on_click(
                        cx.listener(|studio, _, _, cx| studio.pick_path(FileAction::Card, cx)),
                    )),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        button("custom-fw", "Flash firmware file").on_click(cx.listener(
                            |studio, _, _, cx| {
                                studio.pick_path(FileAction::Flash(Target::Firmware), cx)
                            },
                        )),
                    )
                    .child(
                        button("custom-fpga", "Flash FPGA file").on_click(cx.listener(
                            |studio, _, _, cx| {
                                studio.pick_path(FileAction::Flash(Target::Bitstream), cx)
                            },
                        )),
                    )
                    .child(
                        button("custom-games", "Flash games file").on_click(cx.listener(
                            |studio, _, _, cx| {
                                studio.pick_path(FileAction::Flash(Target::Games), cx)
                            },
                        )),
                    ),
            )
    }

    fn build_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.job.is_none();
        div()
            .id("build-body")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_y_scroll()
            .child(div().text_sm().text_color(rgb(0xa6c0dc)).child(
                self.checkout.as_deref().map_or_else(
                    || "Select an Open Pocket GBC checkout".into(),
                    |path| path.display().to_string(),
                ),
            ))
            .when(ready, |page| {
                page.child(
                    div()
                        .flex()
                        .gap_2()
                        .flex_wrap()
                        .child(button("choose", "Select checkout").on_click(cx.listener(
                            |studio, _, _, cx| studio.pick_path(FileAction::Checkout, cx),
                        )))
                        .when(self.checkout.is_some(), |row| {
                            row.child(button("fw", "Build firmware").on_click(cx.listener(
                                |studio, _, _, cx| studio.run_job(Job::BuildFirmware, cx),
                            )))
                            .child(button("full", "Build Full FPGA").on_click(cx.listener(
                                |studio, _, _, cx| {
                                    studio.run_job(Job::BuildBitstream(Profile::Full), cx)
                                },
                            )))
                            .child(
                                button("min", "Build Minimal FPGA").on_click(cx.listener(
                                    |studio, _, _, cx| {
                                        studio.run_job(Job::BuildBitstream(Profile::Minimal), cx)
                                    },
                                )),
                            )
                        })
                        .child(button("sram", "Try .fs in SRAM").on_click(
                            cx.listener(|studio, _, _, cx| studio.pick_path(FileAction::Sram, cx)),
                        )),
                )
            })
            .when(ready, |page| page.child(self.install_panel(cx)))
            .when(!self.job_log.is_empty(), |page| {
                page.child(
                    div()
                        .text_sm()
                        .bg(rgb(0x080c10))
                        .p_3()
                        .child(self.job_log.join("\n")),
                )
            })
    }

    fn screenshot(&mut self, cx: &mut Context<Self>) {
        let Some(pictures) = self.pictures.clone() else {
            return;
        };
        let directory =
            env::home_dir().map_or_else(|| PathBuf::from("."), |path| path.join("Pictures"));
        let selected = cx.prompt_for_new_path(&directory, Some("Open Pocket.png"));
        cx.spawn(async move |studio, cx| {
            let result = match selected.await {
                Ok(Ok(Some(path))) => {
                    let path = path.with_extension("png");
                    cx.background_executor()
                        .spawn(async move {
                            pictures.game.save(&path)?;
                            let stem = path.file_stem().unwrap_or_default();
                            let mut name = stem.to_os_string();
                            name.push("_hdmi.png");
                            pictures.hdmi.save(path.with_file_name(name))?;
                            Ok::<_, image::ImageError>(format!(
                                "Screenshots saved to {}",
                                path.display()
                            ))
                        })
                        .await
                        .map_err(|error| error.to_string())
                }
                Ok(Ok(None)) => return,
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = studio.update(cx, |studio, cx| {
                studio.notice = result.unwrap_or_else(|error| error);
                cx.notify();
            });
        })
        .detach();
    }

    fn key(&mut self, key: &str, down: bool) {
        if self.page == Page::Simulator {
            let code = match key {
                "up" => 0,
                "down" => 1,
                "left" => 2,
                "right" => 3,
                "x" => 4,
                "z" => 5,
                "backspace" => 6,
                "enter" => 7,
                "escape" | "m" => 8,
                "r" => 9,
                _ => return,
            };
            let mask = 1 << code;
            self.sim_keys(if down {
                self.simulator.keys | mask
            } else {
                self.simulator.keys & !mask
            });
            return;
        }
        if self.page != Page::Remote {
            return;
        }
        let Some(button) = (match key {
            "up" => Some(b'U'),
            "down" => Some(b'D'),
            "left" => Some(b'L'),
            "right" => Some(b'R'),
            "x" => Some(b'A'),
            "z" => Some(b'B'),
            "backspace" => Some(b'S'),
            "enter" => Some(b'T'),
            "m" => Some(b'M'),
            "r" => Some(b'X'),
            _ => None,
        }) else {
            return;
        };
        self.send(Command::Input(if down {
            button
        } else {
            button.to_ascii_lowercase()
        }));
    }
    fn request_settings(&mut self, selection: Option<settings::Selection>, cx: &mut Context<Self>) {
        if matches!(self.status, Status::Connected) && self.connection.is_some() {
            self.status = Status::Configuring;
            self.send(Command::Settings(selection));
            cx.notify();
        }
    }

    fn settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editable = matches!(self.status, Status::Connected) && self.connection.is_some();
        let mut page = div()
            .id("options-body")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .overflow_y_scroll();
        page = match self.status {
            Status::Configuring => page.child("Reading settings from the board…"),
            Status::Connected if editable => page.child(
                button("settings-refresh", "Refresh from board")
                    .on_click(cx.listener(|studio, _, _, cx| studio.request_settings(None, cx))),
            ),
            _ => page.child("Connect UART and stop live capture in Remote to read board settings."),
        };
        match &self.settings {
            Some(Ok(options)) => {
                let mut tabs = div().flex().gap_2().flex_wrap();
                for (index, label) in settings::PAGES.into_iter().enumerate() {
                    tabs = tabs.child(button(label, label).on_click(cx.listener(
                        move |studio, _, _, cx| {
                            studio.settings_page = index;
                            cx.notify();
                        },
                    )));
                }
                page = page.child(tabs);
                for setting in options
                    .iter()
                    .filter(|option| option.page == self.settings_page)
                {
                    let mut choices = div().flex().gap_2().flex_wrap();
                    for (value, label) in setting.choices.iter().enumerate() {
                        let selection = (setting.page, setting.item, value);
                        let choice = div()
                            .id(format!("option-{}-{}-{value}", setting.page, setting.item))
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .child(label.clone());
                        choices = choices.child(if value == setting.value {
                            choice.bg(rgb(0x346080))
                        } else if editable {
                            choice
                                .bg(rgb(0x263244))
                                .cursor_pointer()
                                .hover(|style| style.bg(rgb(0x354660)))
                                .on_click(cx.listener(move |studio, _, _, cx| {
                                    studio.request_settings(Some(selection), cx)
                                }))
                        } else {
                            choice.text_color(rgb(0x8d99a7))
                        });
                    }
                    page = page.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(setting.label.clone())
                            .child(choices),
                    );
                }
            }
            Some(Err(error)) => page = page.child(error.clone()),
            None => {}
        }
        page
    }
}

fn render_image(source: &RgbaImage) -> Arc<RenderImage> {
    let mut bgra = source.clone();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(bgra)]))
}

fn button(id: &'static str, label: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(0x263244))
        .hover(|style| style.bg(rgb(0x354660)))
        .cursor_pointer()
        .child(label)
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = match &self.status {
            Status::Disconnected => "Connect your Tang Nano 20K over USB".into(),
            Status::Connected => {
                format!("Connected · {}", self.port.as_deref().unwrap_or_default())
            }
            Status::Starting(false) => "Negotiating high-speed UART".into(),
            Status::Starting(true) => "Waiting for video at 115200 baud".into(),
            Status::Configuring => "Reading settings from the board".into(),
            Status::Stopping => "Restoring the control baud rate".into(),
            Status::Live { baud, frames, fps } => {
                format!("{baud} baud · {fps:.1} fps · {frames} frames")
            }
            Status::Error(error) => error.clone(),
        };
        let connected = self.connection.is_some();
        let idle = matches!(self.status, Status::Connected);
        let streaming = matches!(self.status, Status::Starting(_) | Status::Live { .. });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(rgb(0x121921))
            .text_color(rgb(0xe4ebf6))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|studio, event: &gpui::KeyDownEvent, _, _| {
                let key = &event.keystroke;
                if !event.is_held
                    && !key.modifiers.platform
                    && !key.modifiers.control
                    && !key.modifiers.alt
                {
                    studio.key(&key.key, true);
                }
            }))
            .on_key_up(cx.listener(|studio, event: &gpui::KeyUpEvent, _, _| {
                studio.key(&event.keystroke.key, false)
            }))
            .child(div().text_xl().child("Open Pocket Studio"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(button("remote-tab", "Remote").on_click(cx.listener(
                        |studio, _, _, cx| {
                            studio.sim_keys(0);
                            studio.page = Page::Remote;
                            cx.notify();
                        },
                    )))
                    .child(button("build-tab", "Build and flash").on_click(cx.listener(
                        |studio, _, _, cx| {
                            if studio.page == Page::Remote {
                                studio.send(Command::Input(b'0'));
                            }
                            studio.sim_keys(0);
                            studio.page = Page::Build;
                            cx.notify();
                        },
                    )))
                    .child(button("settings-tab", "Settings").on_click(cx.listener(
                        |studio, _, _, cx| {
                            if studio.page == Page::Remote {
                                studio.send(Command::Input(b'0'));
                            }
                            studio.sim_keys(0);
                            studio.page = Page::Settings;
                            if studio.settings.is_none() {
                                studio.request_settings(None, cx);
                            }
                            cx.notify();
                        },
                    )))
                    .child(button("sim-tab", "Simulator").on_click(cx.listener(
                        |studio, _, _, cx| {
                            studio.send(Command::Input(b'0'));
                            studio.page = Page::Simulator;
                            cx.notify();
                        },
                    )))
                    .child(
                        button("sources-tab", "Firmware sources").on_click(cx.listener(
                            |studio, _, _, cx| {
                                studio.send(Command::Input(b'0'));
                                studio.sim_keys(0);
                                studio.page = Page::Sources;
                                cx.notify();
                            },
                        )),
                    ),
            )
            .when(self.page == Page::Sources, |root| {
                root.child(self.sources_page(cx))
            })
            .when(self.page == Page::Simulator, |root| {
                root.child(self.simulator_page(cx))
            })
            .when(self.page == Page::Settings, |root| {
                root.child(self.settings_page(cx))
            })
            .when(self.page == Page::Build, |root| {
                root.child(self.build_page(cx))
            })
            .when(self.page == Page::Remote, |root| {
                root.child(
                    div()
                        .flex()
                        .gap_2()
                        .flex_wrap()
                        .when(!connected && self.job.is_none(), |row| {
                            row.child(button("connect", "Connect UART").on_click(cx.listener(
                                |studio, _, _, cx| {
                                    studio.connect();
                                    cx.notify();
                                },
                            )))
                        })
                        .when(idle, |row| {
                            row.child(button("fast", "Start live capture").on_click(
                                cx.listener(|studio, _, _, _| studio.send(Command::Screen(false))),
                            ))
                            .child(button("slow", "115200 baud").on_click(
                                cx.listener(|studio, _, _, _| studio.send(Command::Screen(true))),
                            ))
                            .child(
                                button("menu-snapshot", "Show menu").on_click(cx.listener(
                                    |studio, _, _, _| studio.send(Command::MenuSnapshot),
                                )),
                            )
                        })
                        .when(idle || streaming, |row| {
                            row.child(
                                button("disconnect", "Disconnect").on_click(
                                    cx.listener(|studio, _, _, cx| studio.disconnect(cx)),
                                ),
                            )
                        })
                        .when(streaming, |row| {
                            row.child(button("stop", "Stop capture").on_click(
                                cx.listener(|studio, _, _, _| studio.send(Command::StopScreen)),
                            ))
                        })
                        .when(
                            matches!(self.status, Status::Live { baud, .. } if baud > 115_200),
                            |row| {
                                row.child(
                                    button(
                                        "sound",
                                        if self.sound {
                                            "Mute live audio"
                                        } else {
                                            "Play live audio"
                                        },
                                    )
                                    .on_click(
                                        cx.listener(|studio, _, _, cx| studio.toggle_sound(cx)),
                                    ),
                                )
                            },
                        )
                        .when(self.pictures.is_some(), |row| {
                            row.child(
                                button("png", "Save screenshots").on_click(
                                    cx.listener(|studio, _, _, cx| studio.screenshot(cx)),
                                ),
                            )
                        }),
                )
                .when(
                    idle || matches!(self.status, Status::Live { .. }),
                    |remote| {
                        let mut controls = div().flex().gap_2().flex_wrap();
                        for (label, key) in [
                            ("↑", b'U'),
                            ("↓", b'D'),
                            ("←", b'L'),
                            ("→", b'R'),
                            ("A", b'A'),
                            ("B", b'B'),
                            ("Select", b'S'),
                            ("Start", b'T'),
                            ("Menu", b'M'),
                            ("Reset", b'X'),
                        ] {
                            controls = controls.child(button(label, label).on_click(cx.listener(
                                move |studio, _, _, _| {
                                    studio.send(Command::Pulse(key));
                                },
                            )));
                        }
                        remote.child(controls)
                    },
                )
                .child(div().text_sm().text_color(rgb(0xa6c0dc)).child(status))
                .child(
                    div()
                        .flex()
                        .gap_4()
                        .items_start()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .h(px(420.))
                                .bg(rgb(0x080c10))
                                .when_some(self.hdmi.clone(), |stage, image| {
                                    stage.child(img(image).size_full())
                                })
                                .when(
                                    matches!(self.status, Status::Live { .. })
                                        && self.recording.is_none(),
                                    |row| {
                                        row.child(button("record", "Record WebM").on_click(
                                            cx.listener(|studio, _, _, cx| studio.record(cx)),
                                        ))
                                    },
                                )
                                .when_some(self.recording.as_ref(), |row, recording| {
                                    if recording.finishing {
                                        row.child(div().px_3().py_2().child("Saving recording…"))
                                    } else {
                                        row.child(
                                            button("record-stop", "Finish recording").on_click(
                                                cx.listener(|studio, _, _, cx| studio.record(cx)),
                                            ),
                                        )
                                    }
                                })
                                .when(self.hdmi.is_none(), |stage| stage.child("HDMI preview")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .w(px(150.))
                                .child(div().text_sm().child("LCD"))
                                .child(
                                    div()
                                        .size(px(128.))
                                        .bg(rgb(0x080c10))
                                        .when_some(self.lcd.clone(), |lcd, image| {
                                            lcd.child(img(image).size_full())
                                        }),
                                )
                                .child(div().text_sm().text_color(rgb(0xa6c0dc)).child(
                                    "Arrows · X/Z · Enter · Backspace · M for menu · R for reset",
                                )),
                        ),
                )
                .when(!self.notice.is_empty(), |root| {
                    root.child(div().text_sm().child(self.notice.clone()))
                })
                .when(!self.log.is_empty(), |root| {
                    root.child(div().text_sm().child(self.log.clone()))
                })
            })
    }
}

fn decode(input: &Path, prefix: &Path) -> Result<(), Box<dyn Error>> {
    let mut file = File::open(input)?;
    let mut screen = Screen::default();
    let mut parser = protocol::Parser::default();
    let mut buffer = [0; 4096];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        parser.feed(&buffer[..count], |packet| screen.accept(packet));
    }
    let mut pixels = File::create(prefix.with_extension("raw"))?;
    for &pixel in &screen.pixels {
        pixels.write_all(&pixel.to_le_bytes())?;
    }
    let pictures = screen
        .pictures()
        .ok_or_else(|| io::Error::other("No complete video frames"))?;
    pictures.hdmi.save(prefix.with_extension("png"))?;
    println!(
        "{} frames decoded · last frame {}",
        screen.frames, screen.counter
    );
    Ok(())
}

fn capture_check(port: String, prefix: &Path, record: bool) -> Result<(), Box<dyn Error>> {
    let connection = Connection::open(port)?;
    connection.commands.send(Command::Screen(false))?;
    let started = Instant::now();
    let mut final_status = None;
    let mut failure = None;
    let mut recording = None;
    while started.elapsed() < Duration::from_secs(8) {
        {
            let update = connection
                .update
                .lock()
                .map_err(|_| io::Error::other("UART worker failed"))?;
            match &update.status {
                Status::Live { .. } => {
                    final_status = Some(update.status.clone());
                    if record && recording.is_none() && update.pictures.is_some() {
                        recording = Some(connection.record(prefix.with_extension("webm"))?);
                    }
                }
                Status::Error(error) => {
                    failure = Some(error.clone());
                    break;
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if let Ok(mut update) = connection.update.lock() {
        update.log.retain(|line| !line.starts_with("#HELLO "));
    }
    let _ = connection.commands.send(Command::StopScreen);
    if let Some(recording) = &mut recording {
        recording.finish();
        let saved = recording.result.recv_timeout(Duration::from_secs(30))??;
        println!("Saved {}", saved.display());
    }
    let stopped = Instant::now();
    while stopped.elapsed() < Duration::from_secs(5) {
        let update = connection
            .update
            .lock()
            .map_err(|_| io::Error::other("UART worker failed"))?;
        if let Status::Error(error) = &update.status {
            return Err(io::Error::other(error.clone()).into());
        }
        if matches!(update.status, Status::Connected)
            && let Some(reply) = update
                .log
                .iter()
                .rev()
                .find(|line| line.starts_with("#HELLO "))
            && let Some(pictures) = update.pictures.clone()
        {
            println!("{reply}");
            drop(update);
            pictures.hdmi.save(prefix.with_extension("png"))?;
            if let Some(Status::Live {
                baud: 2_000_000,
                frames,
                fps,
            }) = final_status
                && frames >= 20
            {
                println!("{frames} frames at 2000000 baud · {fps:.1} fps at end of capture");
                return Ok(());
            }
            return Err(
                io::Error::other(format!("High-speed check failed: {final_status:?}")).into(),
            );
        }
        drop(update);
        std::thread::sleep(Duration::from_millis(25));
    }
    let log = connection
        .update
        .lock()
        .ok()
        .map(|update| update.log.clone());
    Err(io::Error::other(failure.unwrap_or_else(|| {
        format!("No control reply after stopping capture ({final_status:?}); log: {log:?}")
    }))
    .into())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut port = None;
    let mut live = false;
    let mut args = env::args_os().skip(1);
    while let Some(argument) = args.next() {
        match argument.to_str() {
            Some("--port") => {
                port = Some(
                    args.next()
                        .and_then(|path| path.into_string().ok())
                        .ok_or_else(|| io::Error::other("--port requires a path"))?,
                )
            }
            Some("--live") => live = true,
            Some("--decode") => {
                let input = args
                    .next()
                    .ok_or_else(|| io::Error::other("--decode requires an input file"))?;
                let prefix = args
                    .next()
                    .ok_or_else(|| io::Error::other("--decode requires an output prefix"))?;
                return decode(Path::new(&input), Path::new(&prefix));
            }
            Some("--capture-check" | "--record-check") => {
                let prefix = args
                    .next()
                    .ok_or_else(|| io::Error::other("--capture-check requires an output prefix"))?;
                return capture_check(
                    port.map_or_else(serial::default_port, Ok)?,
                    Path::new(&prefix),
                    argument == "--record-check",
                );
            }
            Some("--settings") => {
                let port = port.map_or_else(serial::default_port, Ok)?;
                let mut port = serialport::new(port, 115_200)
                    .timeout(Duration::from_millis(35))
                    .open()?;
                for option in settings::exchange(port.as_mut(), None)? {
                    println!(
                        "{} · {} = {}",
                        settings::PAGES[option.page],
                        option.label,
                        option.choices[option.value]
                    );
                }
                return Ok(());
            }
            Some("--simulate") => {
                let mode = match args.next().as_deref().and_then(|mode| mode.to_str()) {
                    Some("rtl") => simulator::Mode::Rtl { hdmi: true },
                    Some("firmware") => simulator::Mode::Firmware,
                    _ => return Err(io::Error::other("--simulate expects rtl or firmware").into()),
                };
                let root =
                    tools::find_checkout().ok_or_else(|| io::Error::other("Select a checkout"))?;
                let session = simulator::Session::start(root, mode, true)?;
                let start = Instant::now();
                let mut stopped = None;
                loop {
                    {
                        let state = session
                            .state
                            .lock()
                            .map_err(|_| io::Error::other("Simulator worker failed"))?;
                        if state.finished {
                            for line in &state.log {
                                println!("{line}");
                            }
                            println!(
                                "{} ms simulated · {} HDMI updates · {} LCD updates",
                                state.ms, state.hdmi_revision, state.lcd_revision
                            );
                            if state.ms == 0 || state.hdmi_revision == 0 || state.lcd_revision == 0
                            {
                                return Err(io::Error::other(
                                    "Simulator did not produce both displays",
                                )
                                .into());
                            }
                            return Ok(());
                        }
                        if stopped.is_none()
                            && (state.lcd_revision > 0 && state.hdmi_revision > 0
                                || start.elapsed() >= Duration::from_secs(90))
                        {
                            session.input.send(simulator::Input::Stop)?;
                            stopped = Some(Instant::now());
                        }
                    }
                    if stopped.is_some_and(|stop| stop.elapsed() >= Duration::from_secs(10)) {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "Simulator stop timed out",
                        )
                        .into());
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            Some("--prepare-sd") => {
                let directory = args.next().map(PathBuf::from).ok_or_else(|| {
                    io::Error::other("--prepare-sd requires an SD root directory")
                })?;
                let mut profile = Profile::Full;
                let mut latest = false;
                for arg in args {
                    match arg.to_str() {
                        Some("--minimal") => profile = Profile::Minimal,
                        Some("--release") => latest = true,
                        _ => {
                            return Err(io::Error::other(format!(
                                "Unknown SD option {}",
                                arg.to_string_lossy()
                            ))
                            .into());
                        }
                    }
                }
                Job::PrepareCard(directory, profile, latest)
                    .run(tools::find_checkout().as_deref(), |line| println!("{line}"))?;
                return Ok(());
            }
            Some("--version") => {
                println!("Open Pocket Studio {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--build-firmware" | "--build-full" | "--build-minimal" | "--try-sram") => {
                let job = match argument.to_str() {
                    Some("--build-firmware") => Job::BuildFirmware,
                    Some("--build-full") => Job::BuildBitstream(Profile::Full),
                    Some("--build-minimal") => Job::BuildBitstream(Profile::Minimal),
                    _ => Job::LoadSram(
                        args.next()
                            .map(PathBuf::from)
                            .ok_or_else(|| io::Error::other("--try-sram requires a .fs path"))?,
                    ),
                };
                job.run(tools::find_checkout().as_deref(), |line| println!("{line}"))?;
                return Ok(());
            }
            _ => {
                return Err(io::Error::other(format!(
                    "Unknown option {}",
                    argument.to_string_lossy()
                ))
                .into());
            }
        }
    }

    gpui_platform::application().run(move |cx: &mut App| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1040.), px(740.)),
                cx,
            ))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some("Open Pocket Studio".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        match cx.open_window(options, move |window, cx| {
            cx.new(move |cx| Studio::new(port, live, window, cx))
        }) {
            Ok(_) => cx.activate(true),
            Err(error) => {
                eprintln!("{error}");
                cx.quit();
            }
        }
    });
    Ok(())
}
