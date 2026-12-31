//! What helps find out why something goes wrong on one computer and not
//! another: a log file (each start keeps the last run's beside it), the
//! graphics in use, graphics errors written down instead of ending the app,
//! and the Diagnostics window that shows it all and copies it.
//!
//! The log has no passwords: nothing PrzmTerm logs carries one.

use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use eframe::egui;
use eframe::egui_wgpu;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{EnvFilter, Registry, fmt, reload};

/// The log's level, for PrzmTerm's crates and the rest.
const NORMAL: &str = "warn,przmterm=info,przmterm_app=info,przmterm_session=info,\
                      przmterm_connect=info,przmterm_transport=info,przmterm_term=info,\
                      przmterm_script=info";
/// With *Detailed log* on: PrzmTerm's own steps, and the graphics library's.
const DETAILED: &str = "warn,przmterm=debug,przmterm_app=debug,przmterm_session=debug,\
                        przmterm_connect=debug,przmterm_transport=debug,przmterm_term=debug,\
                        przmterm_script=debug,russh=info,wgpu_core=info,wgpu_hal=info";

const LOG_NAME: &str = "przmterm.log";
const PREVIOUS_NAME: &str = "przmterm.previous.log";

static LOG_PATH: OnceLock<PathBuf> = OnceLock::new();
static FILTER: OnceLock<reload::Handle<EnvFilter, Registry>> = OnceLock::new();
static GRAPHICS: OnceLock<Graphics> = OnceLock::new();
/// Graphics errors seen; only the first ones are written down.
static GPU_ERRORS: AtomicUsize = AtomicUsize::new(0);
const GPU_ERRORS_LOGGED: usize = 20;

/// Where the logs go: not the settings folder, which may be synced; a
/// portable copy's beside it, with its settings.
pub fn log_dir() -> Option<PathBuf> {
    if let Some(dir) = przmterm_session::location::portable_dir() {
        return Some(dir.join("logs"));
    }
    if cfg!(target_os = "macos") {
        return dirs::home_dir().map(|h| h.join("Library/Logs/PrzmTerm"));
    }
    if cfg!(windows) {
        return dirs::data_local_dir().map(|d| d.join("PrzmTerm").join("logs"));
    }
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .map(|d| d.join("przmterm").join("logs"))
}

/// The log file of this run, once open.
pub fn log_path() -> Option<&'static PathBuf> {
    LOG_PATH.get()
}

/// The computer's time with its offset from UTC, to the microsecond.
fn local_time() -> fmt::time::ChronoLocal {
    fmt::time::ChronoLocal::new("%Y-%m-%dT%H:%M:%S%.6f%:z".to_owned())
}

/// Starts logging to stderr and to the log file (the last run's file is
/// kept as `przmterm.previous.log`). `RUST_LOG` overrides the level.
///
/// Times are the computer's own, with their offset from UTC
/// (`2026-12-31T16:35:42.907-03:00`), to match what the user saw happen;
/// they were in UTC.
pub fn init(detailed: bool) {
    let filter = std::env::var("RUST_LOG")
        .ok()
        .and_then(|f| EnvFilter::try_new(f).ok())
        .unwrap_or_else(|| level(detailed));
    let (filter, handle) = reload::Layer::new(filter);
    let file = open_log().map(|f| {
        fmt::layer()
            .with_timer(local_time())
            .with_ansi(false)
            .with_writer(Mutex::new(f))
    });
    tracing_subscriber::registry()
        .with(filter)
        .with(
            fmt::layer()
                .with_timer(local_time())
                .with_writer(std::io::stderr),
        )
        .with(file)
        .init();
    let _ = FILTER.set(handle);

    // A crash leaves its reason in the log, not only on a console nobody
    // sees (Windows has none).
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("crash: {info}");
        default(info);
    }));

    tracing::info!(
        "PrzmTerm {} on {} {}{}",
        przmterm_core::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        if detailed { " (detailed log)" } else { "" }
    );
}

/// The detailed log on or off, from now on.
pub fn set_detailed(on: bool) {
    if std::env::var_os("RUST_LOG").is_some() {
        return;
    }
    if let Some(handle) = FILTER.get() {
        let _ = handle.modify(|f| *f = level(on));
    }
    tracing::info!("detailed log {}", if on { "on" } else { "off" });
}

fn level(detailed: bool) -> EnvFilter {
    EnvFilter::new(if detailed { DETAILED } else { NORMAL })
}

fn open_log() -> Option<File> {
    let dir = log_dir()?;
    przmterm_core::private::create_dir(&dir).ok()?;
    let path = dir.join(LOG_NAME);
    if path.exists() {
        let _ = std::fs::rename(&path, dir.join(PREVIOUS_NAME));
        przmterm_core::private::tighten(&dir.join(PREVIOUS_NAME));
    }
    let file = przmterm_core::private::create(&path).ok()?;
    let _ = LOG_PATH.set(path);
    Some(file)
}

/// The graphics adapter and how it draws.
#[derive(Debug, Clone)]
pub struct Graphics {
    pub adapter: String,
    pub backend: String,
    pub kind: String,
    pub driver: String,
    pub ids: String,
    pub format: String,
    /// Drawn without a graphics card (Windows' WARP, llvmpipe…).
    pub software: bool,
}

/// Notes the graphics eframe chose, and writes graphics errors to the log
/// instead of ending the app (wgpu's default).
pub fn graphics_found(state: &egui_wgpu::RenderState) {
    let info = state.adapter.get_info();
    let software = info.device_type == egui_wgpu::wgpu::DeviceType::Cpu;
    let graphics = Graphics {
        adapter: info.name.clone(),
        backend: format!("{:?}", info.backend),
        kind: format!("{:?}", info.device_type),
        driver: [info.driver.as_str(), info.driver_info.as_str()]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" "),
        ids: format!("vendor {:04x}, device {:04x}", info.vendor, info.device),
        format: format!("{:?}", state.target_format),
        software,
    };
    tracing::info!(
        "graphics: {} ({}, {}), driver {}, {}, target {}",
        graphics.adapter,
        graphics.backend,
        graphics.kind,
        if graphics.driver.is_empty() {
            "?"
        } else {
            &graphics.driver
        },
        graphics.ids,
        graphics.format
    );
    if software {
        tracing::warn!("graphics drawn in software: no graphics card driver in use");
    }
    for other in &state.available_adapters {
        let o = other.get_info();
        tracing::debug!(
            "adapter available: {} ({:?}, {:?})",
            o.name,
            o.backend,
            o.device_type
        );
    }
    let _ = GRAPHICS.set(graphics);
    state.device.on_uncaptured_error(Arc::new(|error| {
        let n = GPU_ERRORS.fetch_add(1, Ordering::Relaxed);
        if n < GPU_ERRORS_LOGGED {
            tracing::error!("graphics error: {error}");
        } else if n == GPU_ERRORS_LOGGED {
            tracing::error!("more graphics errors; the rest are not written down");
        }
    }));
}

/// What the Diagnostics window shows, and copies.
pub fn report(ctx: &egui::Context, config_dir: Option<&std::path::Path>, detailed: bool) -> String {
    let mut lines = vec![
        format!("PrzmTerm {}", przmterm_core::VERSION),
        format!(
            "System: {} {}",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    ];
    match GRAPHICS.get() {
        Some(g) => {
            lines.push(format!("Graphics: {}", g.adapter));
            lines.push(format!("  {} · {} · {}", g.backend, g.kind, g.ids));
            if !g.driver.is_empty() {
                lines.push(format!("  Driver: {}", g.driver));
            }
            lines.push(format!("  Target: {}", g.format));
            if g.software {
                lines.push("  Drawn in software (no graphics card driver in use)".into());
            }
        }
        None => lines.push("Graphics: not wgpu".into()),
    }
    let grid = if crate::grid::enabled() {
        "graphics card (wgpu)"
    } else if std::env::var("PRZMTERM_RENDERER").is_ok_and(|v| v.eq_ignore_ascii_case("egui")) {
        "egui (PRZMTERM_RENDERER=egui)"
    } else {
        "egui"
    };
    lines.push(format!("Terminal drawn by: {grid}"));
    lines.push(format!(
        "Graphics errors: {}",
        GPU_ERRORS.load(Ordering::Relaxed)
    ));
    lines.push(format!("Scale: {:.2}", ctx.pixels_per_point()));
    for var in [
        "PRZMTERM_RENDERER",
        "WGPU_BACKEND",
        "WGPU_POWER_PREF",
        "RUST_LOG",
    ] {
        if let Ok(v) = std::env::var(var) {
            lines.push(format!("{var}={v}"));
        }
    }
    if let Some(dir) = config_dir {
        lines.push(format!("Settings folder: {}", dir.display()));
    }
    lines.push(format!(
        "Log: {}{}",
        log_path().map_or("none".into(), |p| p.display().to_string()),
        if detailed { " (detailed)" } else { "" }
    ));
    lines.join("\n")
}

/// A frame (or the sessions' work before it) slower than this is logged.
const SLOW_FRAME: std::time::Duration = std::time::Duration::from_millis(250);
/// How long the window's size stays still before it is logged.
const SIZE_SETTLED: std::time::Duration = std::time::Duration::from_millis(500);

/// Logs, when dropped, a piece of work that took longer than a frame should:
/// `Slow::start("frame")` at the top of it.
pub struct Slow(&'static str, std::time::Instant);

impl Slow {
    pub fn start(what: &'static str) -> Self {
        Self(what, std::time::Instant::now())
    }
}

impl Drop for Slow {
    fn drop(&mut self) {
        let took = self.1.elapsed();
        if took >= SLOW_FRAME {
            tracing::warn!("slow {}: {} ms", self.0, took.as_millis());
        }
    }
}

/// What the log was last told about the window, to write down its changes:
/// minimized and restored, maximized, in front or not, and its size (in
/// pixels, with what egui draws and the screen's), once it settles.
#[derive(Default)]
pub struct WindowWatch {
    minimized: Option<bool>,
    maximized: Option<bool>,
    focused: Option<bool>,
    size: Option<String>,
    /// A size not logged yet, and since when it holds.
    unsettled: Option<(String, std::time::Instant)>,
}

impl WindowWatch {
    /// Called every frame, also while minimized.
    pub fn look(&mut self, ctx: &egui::Context) {
        let (minimized, maximized, focused, inner, monitor, drawn, ppp) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.minimized,
                v.maximized,
                v.focused,
                v.inner_rect,
                v.monitor_size,
                i.content_rect(),
                i.pixels_per_point,
            )
        });
        let px = |v: egui::Vec2| format!("{}×{}", (v.x * ppp).round(), (v.y * ppp).round());
        let size = format!(
            "window {} px, drawn {} px, screen {} px, scale {ppp:.2}",
            inner.map_or("?".into(), |r| px(r.size())),
            px(drawn.size()),
            monitor.map_or("?".into(), px),
        );
        if minimized.is_some() && minimized != self.minimized {
            let was = self.minimized.replace(minimized == Some(true));
            if minimized == Some(true) {
                tracing::info!("window minimized");
            } else if was.is_some() {
                // What it comes back as: a size gone wrong shows here.
                tracing::info!("window restored: {size}");
                self.size = Some(size.clone());
                self.unsettled = None;
            }
        }
        if maximized.is_some() && maximized != self.maximized {
            let was = self.maximized.replace(maximized == Some(true));
            if was.is_some() {
                tracing::info!(
                    "window {}",
                    if maximized == Some(true) {
                        "maximized"
                    } else {
                        "no longer maximized"
                    }
                );
            }
        }
        if focused.is_some() && focused != self.focused {
            self.focused = focused;
            tracing::debug!(
                "window {}",
                if focused == Some(true) {
                    "in front"
                } else {
                    "in the background"
                }
            );
        }
        // Minimized, the window has no size worth writing down.
        if minimized == Some(true) || self.size.as_ref() == Some(&size) {
            self.unsettled = None;
            return;
        }
        match &self.unsettled {
            Some((pending, since)) if *pending == size => {
                if since.elapsed() >= SIZE_SETTLED {
                    tracing::debug!("{size}");
                    self.size = Some(size);
                    self.unsettled = None;
                } else {
                    ctx.request_repaint_after(SIZE_SETTLED);
                }
            }
            _ => {
                self.unsettled = Some((size, std::time::Instant::now()));
                ctx.request_repaint_after(SIZE_SETTLED);
            }
        }
    }
}

/// The previous run's log, beside this one's.
pub fn previous_log() -> Option<PathBuf> {
    let path = log_path()?.with_file_name(PREVIOUS_NAME);
    path.exists().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Log times carry the computer's offset from UTC, not a bare UTC time.
    #[test]
    fn log_times_are_local_with_their_offset() {
        use tracing_subscriber::fmt::{format::Writer, time::FormatTime};
        let mut text = String::new();
        local_time()
            .format_time(&mut Writer::new(&mut text))
            .expect("formatted");
        // 2026-12-31T16:35:42.907662-03:00
        assert_eq!(text.len(), 32, "{text}");
        let offset = &text[26..];
        assert!(offset.starts_with('+') || offset.starts_with('-'), "{text}");
        let now = chrono::Local::now().format("%:z").to_string();
        assert_eq!(offset, now);
    }
}
