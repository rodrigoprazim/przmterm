//! A pane: one terminal and the connection behind it.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

use przmterm_session::buttons::Chunk;
use przmterm_session::{Session, Target};
use przmterm_term::Terminal;
use przmterm_term::log::TextLog;
use przmterm_transport::modem;
use przmterm_transport::{Ending, Size, Transport, TransportError, Waker};

use przmterm_script::{Outcome, Request, Script, SessionInfo};
use przmterm_term::plain::PlainText;

use crate::launcher::{Launcher, Requests};
use crate::view::TerminalView;
pub use przmterm_connect::{Env, vault_entries_used};
use przmterm_connect::{connect, message};

/// The font and cursor of the global settings, for the PrzmTerm shell
/// (which has no session of its own); set when the settings load.
static SHELL_LOOK: std::sync::RwLock<Option<crate::view::Look>> = std::sync::RwLock::new(None);

pub fn set_shell_look(look: crate::view::Look) {
    if let Ok(mut l) = SHELL_LOOK.write() {
        *l = Some(look);
    }
}

pub fn shell_look() -> Option<crate::view::Look> {
    SHELL_LOOK.read().ok().and_then(|l| l.clone())
}

/// A plain-text log of everything a pane receives. The text is made and
/// written on a thread of its own, so a slow disk never holds up the
/// window: the pane only hands over what arrived and when.
pub struct SessionLog {
    to_writer: Option<std::sync::mpsc::Sender<(std::time::SystemTime, Vec<u8>)>>,
    /// Says when the writer has written the end of the log and let the file go.
    done: std::sync::mpsc::Receiver<()>,
    pub path: PathBuf,
}

/// How long closing a log waits for its writer to finish (a hung network
/// share must not freeze the window).
const LOG_CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Log files currently open, so two panes never write to the same file.
fn open_logs() -> &'static std::sync::Mutex<std::collections::HashSet<PathBuf>> {
    static OPEN: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
        std::sync::OnceLock::new();
    OPEN.get_or_init(Default::default)
}

/// `path`, or `name-2.ext`, `name-3.ext`… if another pane has it open.
fn claim_log_path(path: PathBuf) -> PathBuf {
    let mut open = open_logs().lock().unwrap_or_else(|e| e.into_inner());
    let mut candidate = path.clone();
    let mut n = 2;
    while open.contains(&candidate) {
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = match path.extension() {
            Some(ext) => format!("{stem}-{n}.{}", ext.to_string_lossy()),
            None => format!("{stem}-{n}"),
        };
        candidate = path.with_file_name(name);
        n += 1;
    }
    open.insert(candidate.clone());
    candidate
}

impl SessionLog {
    /// Opens (or adds to) the log at `path`, or the next free name if
    /// another pane has it. `stamp` starts each line with its time; `utc`
    /// gives the start and end lines in UTC.
    fn start(
        path: PathBuf,
        title: &str,
        stamp: Option<przmterm_term::log::Stamp>,
        utc: bool,
    ) -> std::io::Result<Self> {
        let path = claim_log_path(path);
        let opened = Self::open(path.clone(), title, stamp, utc);
        if opened.is_err() {
            release_log_path(&path);
        }
        opened
    }

    fn open(
        path: PathBuf,
        title: &str,
        stamp: Option<przmterm_term::log::Stamp>,
        utc: bool,
    ) -> std::io::Result<Self> {
        if let Some(dir) = path.parent() {
            przmterm_core::private::create_dir(dir)?;
        }
        // What the session showed: its user's alone.
        let file = przmterm_core::private::append(&path)?;
        let mut file = BufWriter::new(file);
        // Opened and begun here, so a log that cannot be written says so.
        writeln!(
            file,
            "===== PrzmTerm log: {title} — started {} =====",
            log_time(utc)
        )?;
        file.flush()?;
        let (to_writer, from_pane) = std::sync::mpsc::channel();
        let (done_tx, done) = std::sync::mpsc::channel();
        let text = TextLog::stamped(stamp);
        let writer_path = path.clone();
        std::thread::Builder::new()
            .name("przmterm-log".into())
            .spawn(move || {
                write_log(file, text, &from_pane, utc);
                release_log_path(&writer_path);
                let _ = done_tx.send(());
            })?;
        Ok(Self {
            to_writer: Some(to_writer),
            done,
            path,
        })
    }

    /// Hands what arrived to the writer, with the time it arrived.
    fn write(&mut self, bytes: &[u8]) {
        if let Some(to_writer) = &self.to_writer {
            let _ = to_writer.send((std::time::SystemTime::now(), bytes.to_vec()));
        }
    }
}

impl Drop for SessionLog {
    fn drop(&mut self) {
        // The writer ends the log once it has written what it was given.
        self.to_writer = None;
        let _ = self.done.recv_timeout(LOG_CLOSE_WAIT);
    }
}

/// The writer thread: the text of what arrives, flushed whenever nothing
/// more is waiting; the unfinished line and the end line once the pane
/// lets go.
fn write_log(
    mut file: BufWriter<File>,
    mut text: TextLog,
    from_pane: &std::sync::mpsc::Receiver<(std::time::SystemTime, Vec<u8>)>,
    utc: bool,
) {
    while let Ok((at, bytes)) = from_pane.recv() {
        let mut lines = text.feed_at(&bytes, at);
        // Everything already waiting goes in the same write.
        while let Ok((at, bytes)) = from_pane.try_recv() {
            lines.push_str(&text.feed_at(&bytes, at));
        }
        if !lines.is_empty() {
            let _ = file.write_all(lines.as_bytes());
            let _ = file.flush();
        }
    }
    let rest = text.finish();
    let _ = file.write_all(rest.as_bytes());
    let _ = writeln!(file, "===== log closed {} =====", log_time(utc));
    let _ = file.flush();
}

/// Now, for a log's start and end lines.
fn log_time(utc: bool) -> String {
    if utc {
        chrono::Utc::now()
            .format("%Y-%m-%d %H:%M:%S UTC")
            .to_string()
    } else {
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
    }
}

fn release_log_path(path: &std::path::Path) {
    open_logs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(path);
}

/// The next pane's [`Pane::id`].
static NEXT_PANE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// How long the output stays still before the command after login is
/// typed: the prompt is up.
const LOGIN_QUIET: std::time::Duration = std::time::Duration::from_millis(400);
/// The command after login is typed this long after the login, even if the
/// output never stops.
const LOGIN_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// One terminal and the connection behind it.
pub struct Pane {
    /// Stays the same while the pane lives, wherever it moves (another
    /// place in the tab, another tab): what waits for it, a paste to
    /// confirm, finds it by this.
    pub id: u64,
    pub term: Terminal,
    pub transport: Box<dyn Transport>,
    pub view: TerminalView,
    /// Shown in the status bar, e.g. `ssh admin@10.0.0.1:22`.
    pub label: String,
    /// The session to reconnect to, if any.
    pub origin: Option<Session>,
    pub log: Option<SessionLog>,
    /// The file of the log running now or, once stopped, of the last one.
    pub log_path: Option<PathBuf>,
    /// A log file chosen for this pane only ("Log to File…"), used instead
    /// of the session's until the pane closes.
    pub log_to: Option<PathBuf>,
    closed_announced: bool,
    /// A pending automatic reconnect.
    retry: Option<Retry>,
    /// Failed attempts in a row, for the back-off.
    attempts: usize,
    /// What the PrzmTerm shell in this pane asks for (`None`: not one).
    launcher: Option<Requests>,
    /// When something was last sent, for the anti-idle text.
    last_sent: std::time::Instant,
    /// Output arrived since the connection started: the far end is up.
    heard: bool,
    /// The session's command after login, until it is typed.
    login_command: Option<String>,
    /// When the login was first seen done, for the command after it.
    logged_in_at: Option<std::time::Instant>,
    /// When output last arrived from the far end.
    pub last_output: Option<std::time::Instant>,
    /// Output arrived that nobody has seen: the pane was not on screen
    /// (its tab not the active one). Cleared when it is.
    pub unseen: bool,
    /// A highlight set to alert turned up while the pane was not on
    /// screen: its colour. Cleared when it is.
    pub alert: Option<[u8; 3]>,
    /// Watches the output for those highlights.
    watch: crate::marks::Watch,
    /// Watches the output for the session's triggers.
    triggers: Option<przmterm_term::triggers::TriggerEngine>,
    /// Macro text still to send, and when the next piece is due (`\p`).
    queue: VecDeque<Chunk>,
    queue_at: Option<std::time::Instant>,
    /// A paste going out over a while: how much, since when.
    pasting: Option<Pasting>,
    /// The script driving this pane, if one runs.
    script: Option<Script>,
    /// Output as plain text, for the script.
    plain: PlainText,
    /// An Xmodem/Ymodem/Zmodem transfer: while it runs, the session's
    /// output goes to it instead of the terminal.
    transfer: Option<Transfer>,
    /// What transfers need from the application.
    transfer_events: Vec<TransferEvent>,
    /// The other side runs `rz` and we asked for files already.
    upload_asked: bool,
    /// Files for the `rz` we just typed, sent when it starts.
    queued_upload: Option<Vec<std::path::PathBuf>>,
    /// Where the `sz` we just typed saves to.
    queued_download: Option<std::path::PathBuf>,
    /// `sz` started on the other side unasked: its start, kept until the
    /// application says where to save (or to refuse).
    download_wanted: Option<Vec<u8>>,
    /// An Xmodem/Ymodem receive that starts once the typed `sx`/`sb` runs.
    delayed: Option<(std::time::Instant, modem::Kind, std::path::PathBuf, String)>,
    /// After typing `rz`/`sz`/…: the tool, until when to watch, and the
    /// output since (to see "command not found").
    watching: Option<(String, std::time::Instant, String)>,
}

pub struct Transfer {
    engine: Box<dyn modem::Engine>,
    /// The protocol, for messages: `Zmodem`, `SCP`…
    pub label: &'static str,
    pub sending: bool,
    /// Runs through the terminal (X/Y/Zmodem): the session's output goes
    /// to it and typing waits. SCP has a channel of its own.
    in_band: bool,
}

/// An SCP transfer seen as an [`modem::Engine`], so it shows and ends like
/// the others.
struct ScpEngine {
    transfer: przmterm_transport::scp::ScpTransfer,
    progress: modem::Progress,
    status: modem::Status,
}

impl modem::Engine for ScpEngine {
    fn input(&mut self, _: &[u8], _: std::time::Instant) {}
    fn output(&mut self) -> Vec<u8> {
        Vec::new()
    }
    fn tick(&mut self, _: std::time::Instant) {
        use przmterm_transport::scp::ScpEvent;
        for event in self.transfer.poll() {
            match event {
                ScpEvent::Progress(p) => self.progress = p,
                ScpEvent::Done(Ok(files)) => self.status = modem::Status::Finished(files),
                ScpEvent::Done(Err(e)) if e == "cancelled" => {
                    self.status = modem::Status::Cancelled;
                }
                ScpEvent::Done(Err(e)) => self.status = modem::Status::Failed(e),
            }
        }
    }
    fn progress(&self) -> modem::Progress {
        self.progress.clone()
    }
    fn status(&self) -> modem::Status {
        self.status.clone()
    }
    fn cancel(&mut self) {
        self.transfer.cancel();
    }
}

/// What a transfer needs from the application.
pub enum TransferEvent {
    /// The other side runs `rz`: ask which files to send.
    UploadWanted,
    /// The other side runs `sz` (nobody asked for it here): ask where to
    /// save, or whether to refuse.
    DownloadWanted,
    /// A transfer ended; a message for the status bar.
    Ended(String),
}

/// What a running script needs from the application.
pub enum ScriptEvent {
    /// Ask the user, then answer on `reply` (`None` stops the script).
    Prompt {
        script: String,
        question: String,
        secret: bool,
        reply: std::sync::mpsc::Sender<Option<String>>,
    },
    /// The script ended; a message for the status bar.
    Ended(String),
}

/// When the next automatic reconnect happens.
#[derive(Debug, Clone, Copy)]
pub struct Retry {
    pub at: std::time::Instant,
}

/// Seconds before each automatic reconnect attempt; the last one repeats.
const RETRY_DELAYS: [u64; 5] = [2, 5, 10, 20, 30];

impl Pane {
    fn with(
        term: Terminal,
        transport: Box<dyn Transport>,
        view: TerminalView,
        label: String,
        origin: Option<Session>,
    ) -> Self {
        Self {
            id: NEXT_PANE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            term,
            transport,
            view,
            label,
            origin,
            log: None,
            log_path: None,
            log_to: None,
            closed_announced: false,
            retry: None,
            attempts: 0,
            launcher: None,
            last_sent: std::time::Instant::now(),
            heard: false,
            login_command: None,
            logged_in_at: None,
            last_output: None,
            unseen: false,
            alert: None,
            watch: crate::marks::Watch::default(),
            triggers: None,
            queue: VecDeque::new(),
            queue_at: None,
            pasting: None,
            script: None,
            plain: PlainText::new(),
            transfer: None,
            transfer_events: Vec::new(),
            upload_asked: false,
            queued_upload: None,
            queued_download: None,
            download_wanted: None,
            delayed: None,
            watching: None,
        }
    }

    /// Types the command that starts the other side, and watches whether
    /// it runs.
    fn type_command(&mut self, cmd: &str) {
        let _ = self.transport.write(format!("{cmd}\r").as_bytes());
        let tool = cmd.split_whitespace().next().unwrap_or(cmd).to_string();
        self.watching = Some((
            tool,
            std::time::Instant::now() + std::time::Duration::from_secs(15),
            String::new(),
        ));
    }

    /// Looks at the output after a typed command: when it failed, nothing
    /// is started (and nothing is sent to the shell).
    fn watch_start(&mut self, data: &[u8]) {
        let Some((tool, until, seen)) = &mut self.watching else {
            return;
        };
        seen.push_str(&String::from_utf8_lossy(data));
        if seen.len() > 4096 {
            let cut = seen.len() - 2048;
            let cut = (cut..seen.len())
                .find(|&i| seen.is_char_boundary(i))
                .unwrap_or(0);
            seen.drain(..cut);
        }
        // Skip the echo of the command itself.
        let after = seen.split_once('\n').map_or("", |(_, rest)| rest);
        let failed = crate::transfer::start_failed(after);
        let late = std::time::Instant::now() > *until;
        let tool = tool.clone();
        if failed {
            self.abandon(&crate::transfer::not_started_message(&tool));
        } else if late {
            self.watching = None;
            if self.queued_upload.is_some() || self.queued_download.is_some() {
                self.abandon(&crate::transfer::not_started_message(&tool));
            }
        }
    }

    /// Gives up on a transfer that never started, without sending anything.
    fn abandon(&mut self, message: &str) {
        self.watching = None;
        self.queued_upload = None;
        self.queued_download = None;
        self.download_wanted = None;
        self.delayed = None;
        if self.transfer.take().is_some() {
            self.upload_asked = false;
        }
        self.term
            .feed(format!("\r\n\x1b[33m[{message}]\x1b[0m\r\n").as_bytes());
        self.transfer_events
            .push(TransferEvent::Ended(message.to_string()));
    }

    /// Starts what the transfer dialog asked for.
    pub fn begin(&mut self, start: crate::transfer::Start, waker: Waker) {
        use crate::transfer::Start;
        let now = std::time::Instant::now();
        match start {
            Start::Scp(request) => self.start_scp(request, waker),
            // Zmodem's own start (from rz/sz) begins the transfer, so the
            // shell never sees protocol bytes.
            Start::Send {
                kind: modem::Kind::Zmodem,
                files,
                command: Some(cmd),
            } => {
                self.queued_upload = Some(files);
                self.type_command(&cmd);
            }
            Start::Send {
                kind,
                files,
                command,
            } => self.start_send(kind, files, command),
            Start::Receive {
                kind: modem::Kind::Zmodem,
                dir,
                command: Some(cmd),
                ..
            } => {
                self.queued_download = Some(dir);
                self.type_command(&cmd);
            }
            Start::Receive {
                kind,
                dir,
                name,
                command: Some(cmd),
            } => {
                self.type_command(&cmd);
                // Time for the command to fail before we ask it for data.
                self.delayed = Some((
                    now + std::time::Duration::from_millis(1500),
                    kind,
                    dir,
                    name,
                ));
            }
            Start::Receive {
                kind, dir, name, ..
            } => self.start_receive(kind, dir, &name),
        }
    }

    /// Starts sending `files` with `kind`. With `command`, it is typed
    /// first to start the receiver on a Unix host (`rz`, `rb`, `rx NAME`).
    pub fn start_send(
        &mut self,
        kind: modem::Kind,
        files: Vec<std::path::PathBuf>,
        command: Option<String>,
    ) {
        if let Some(cmd) = command {
            self.type_command(&cmd);
        }
        match modem::send(kind, files, std::time::Instant::now()) {
            Ok(engine) => {
                self.term.feed(
                    format!("\r\n\x1b[2m[{} upload started]\x1b[0m\r\n", kind.label()).as_bytes(),
                );
                self.transfer = Some(Transfer {
                    engine,
                    label: kind.label(),
                    sending: true,
                    in_band: true,
                });
            }
            Err(e) => self
                .transfer_events
                .push(TransferEvent::Ended(format!("Cannot send: {e}"))),
        }
    }

    /// Starts an SCP transfer on a channel of its own.
    fn start_scp(&mut self, request: przmterm_transport::scp::Request, waker: Waker) {
        use przmterm_transport::scp::Direction;
        let sending = matches!(request.direction, Direction::Upload { .. });
        let who = request
            .shell
            .as_ref()
            .map(|s| format!(" in {s}"))
            .unwrap_or_default();
        match self.transport.scp(request, waker) {
            // The terminal is left alone: the shell keeps its prompt, and
            // the status bar shows the progress and the end.
            Some(transfer) => {
                tracing::info!("SCP started{who}");
                self.transfer = Some(Transfer {
                    engine: Box::new(ScpEngine {
                        transfer,
                        progress: modem::Progress::default(),
                        status: modem::Status::Running,
                    }),
                    label: "SCP",
                    sending,
                    in_band: false,
                });
            }
            None => self.transfer_events.push(TransferEvent::Ended(
                "SCP needs a connected SSH session.".into(),
            )),
        }
    }

    /// Starts receiving into `dir` (Xmodem names its file `name`).
    pub fn start_receive(&mut self, kind: modem::Kind, dir: std::path::PathBuf, name: &str) {
        self.term
            .feed(format!("\r\n\x1b[2m[{} download started]\x1b[0m\r\n", kind.label()).as_bytes());
        self.transfer = Some(Transfer {
            engine: modem::receive(kind, dir, name, std::time::Instant::now()),
            label: kind.label(),
            sending: false,
            in_band: true,
        });
    }

    /// A transfer runs through the terminal (X/Y/Zmodem).
    fn in_band_transfer(&self) -> bool {
        self.transfer.as_ref().is_some_and(|t| t.in_band)
    }

    /// The running transfer and how far it is.
    pub fn transfer(&self) -> Option<(&Transfer, modem::Progress)> {
        self.transfer.as_ref().map(|t| (t, t.engine.progress()))
    }

    pub fn cancel_transfer(&mut self) {
        if let Some(t) = &mut self.transfer {
            t.engine.cancel();
        }
    }

    /// Receives the files the other side's `sz` offered into `dir`.
    pub fn accept_download(&mut self, dir: std::path::PathBuf) {
        let Some(tail) = self.download_wanted.take() else {
            return;
        };
        self.start_receive(modem::Kind::Zmodem, dir, "");
        if let Some(t) = &mut self.transfer {
            t.engine.input(&tail, std::time::Instant::now());
        }
    }

    /// Tells the other side's `sz` that its files are not wanted.
    pub fn refuse_download(&mut self) {
        if self.download_wanted.take().is_none() {
            return;
        }
        let mut cancel = vec![0x18u8; 8];
        cancel.extend([0x08; 8]);
        let _ = self.transport.write(&cancel);
        self.term.feed(
            b"
[2m[Zmodem: the files were refused][0m
",
        );
    }

    /// Answers `rz` that there is nothing to send.
    pub fn refuse_upload(&mut self) {
        let mut cancel = vec![0x18u8; 8];
        cancel.extend([0x08; 8]);
        let _ = self.transport.write(&cancel);
        self.upload_asked = false;
    }

    pub fn take_transfer_events(&mut self) -> Vec<TransferEvent> {
        std::mem::take(&mut self.transfer_events)
    }

    /// Lets the transfer run: its timeouts, what it sends, and its end.
    fn run_transfer(&mut self) {
        let Some(t) = &mut self.transfer else {
            return;
        };
        t.engine.tick(std::time::Instant::now());
        let out = t.engine.output();
        if !out.is_empty() {
            match self.transport.write(&out) {
                Ok(()) => {}
                Err(_) => t.engine.cancel(),
            }
        }
        if self.transport.is_closed() && t.engine.status() == modem::Status::Running {
            t.engine.cancel();
        }
        let status = t.engine.status();
        if status == modem::Status::Running {
            return;
        }
        let (kind, sending) = (t.label, t.sending);
        let names = |files: &[std::path::PathBuf]| {
            files
                .iter()
                .filter_map(|f| f.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let message = match status {
            modem::Status::Finished(files) if sending => {
                format!("{kind}: sent {} file(s): {}", files.len(), names(&files))
            }
            modem::Status::Finished(files) => {
                format!(
                    "{kind}: received {} file(s): {}",
                    files.len(),
                    names(&files)
                )
            }
            modem::Status::Cancelled => format!("{kind}: transfer cancelled"),
            modem::Status::Failed(e) => format!("{kind}: transfer failed: {e}"),
            modem::Status::Running => unreachable!(),
        };
        tracing::info!("{message}");
        if t.in_band {
            self.term
                .feed(format!("\r\n\x1b[2m[{message}]\x1b[0m\r\n").as_bytes());
        }
        self.transfer = None;
        self.upload_asked = false;
        self.watching = None;
        self.transfer_events.push(TransferEvent::Ended(message));
    }

    /// A pane with the PrzmTerm shell, which opens sessions.
    pub fn launcher() -> Self {
        let requests = Requests::default();
        let mut view = TerminalView::default();
        if let Some(look) = shell_look() {
            view.set_look(&look);
        }
        let mut pane = Self::with(
            Terminal::new(80, 24),
            Box::new(Launcher::new(requests.clone())),
            view,
            "PrzmTerm".into(),
            None,
        );
        pane.launcher = Some(requests);
        pane
    }

    /// What the PrzmTerm shell in this pane asked for since last time.
    pub fn take_requests(&mut self) -> Vec<crate::launcher::Request> {
        self.launcher
            .as_ref()
            .and_then(|r| r.lock().ok().map(|mut r| std::mem::take(&mut *r)))
            .unwrap_or_default()
    }

    /// The PrzmTerm shell is running here.
    pub fn is_launcher(&self) -> bool {
        self.launcher.is_some()
    }

    pub fn open(session: &Session, env: &Env, size: Size, waker: Waker) -> Self {
        tracing::info!(
            "opening {} {} ({})",
            session.protocol,
            session.display_target(),
            session.name
        );
        let transport = connect(session, env, size, waker.clone());
        let mut pane = Self::with(
            Terminal::with_scrollback(
                usize::from(size.cols),
                usize::from(size.rows),
                session.scrollback,
            ),
            transport,
            TerminalView::for_session(session),
            format!("{} {}", session.protocol, session.display_target()),
            Some(session.clone()),
        );
        pane.load_keywords(session, env);
        pane.load_triggers(session);
        if session.log_enabled {
            pane.start_log(env);
        }
        pane.login_command = session.login_command.clone();
        pane.start_logon_script(env, waker);
        pane
    }

    /// Runs the session's logon script, if it has one.
    fn start_logon_script(&mut self, env: &Env, waker: Waker) {
        if let Some(name) = self.origin.as_ref().and_then(|s| s.logon_script.clone()) {
            let path = przmterm_session::script_path(env.config_dir.as_deref(), &name);
            self.run_script(&path, env.credentials.as_deref().map(Vec::as_slice), waker);
        }
    }

    /// Runs the script at `path` on this pane, stopping one already running.
    /// `credentials`: the vault's entries while it is open, for the user
    /// name of a session that logs in with one.
    pub fn run_script(
        &mut self,
        path: &std::path::Path,
        credentials: Option<&[przmterm_session::vault::VaultEntry]>,
        waker: Waker,
    ) {
        self.stop_script();
        tracing::info!("script {} started", path.display());
        let info = self.script_info(credentials);
        let script = Script::run_file(path, info, waker);
        self.term
            .feed(format!("\x1b[2m[Script {} started]\x1b[0m\r\n", script.name).as_bytes());
        if self.transport.is_closed() {
            script.session_closed();
        }
        self.plain.reset();
        self.script = Some(script);
    }

    /// What a script run in this pane reads as `session.name`, `host` and
    /// `username`: the session's, the user name as the login uses it (the
    /// vault entry's first).
    pub fn script_info(
        &self,
        credentials: Option<&[przmterm_session::vault::VaultEntry]>,
    ) -> SessionInfo {
        match &self.origin {
            Some(s) => SessionInfo {
                name: s.name.clone(),
                host: match &s.target {
                    Target::Network { host, .. } => host.clone(),
                    Target::Serial(line) => line.port.clone(),
                    Target::Local => String::new(),
                },
                // As the login uses it: the vault entry's user name first.
                username: s
                    .credential
                    .as_ref()
                    .and_then(|name| credentials?.iter().find(|e| &e.name == name))
                    .map(|e| e.username.clone())
                    .filter(|u| !u.is_empty())
                    .or_else(|| match &s.target {
                        Target::Network { username, .. } => username.clone(),
                        _ => None,
                    })
                    .unwrap_or_default(),
            },
            None => SessionInfo {
                name: self.label.clone(),
                ..SessionInfo::default()
            },
        }
    }

    /// The name of the running script, if any.
    pub fn script_name(&self) -> Option<&str> {
        self.script.as_ref().map(|s| s.name.as_str())
    }

    pub fn stop_script(&mut self) {
        if let Some(script) = &self.script {
            script.cancel();
        }
    }

    /// Carries out what the running script asked; prompts and the end are
    /// handed to the application.
    pub fn poll_script(&mut self) -> Vec<ScriptEvent> {
        let Some(script) = &mut self.script else {
            return Vec::new();
        };
        let name = script.name.clone();
        let mut events = Vec::new();
        let mut ended = false;
        for request in script.poll() {
            match request {
                Request::Send(text) => {
                    self.term.screen_mut().reset_display();
                    match self.transport.write(text.as_bytes()) {
                        Ok(()) | Err(TransportError::Closed) => {}
                        Err(e) => tracing::warn!("transport write failed: {e}"),
                    }
                }
                Request::Log(text) => {
                    let text = text.replace('\n', "\r\n");
                    // On a line of its own, not after the remote prompt.
                    let start = if self.term.screen().cursor().col > 0 {
                        "\r\n"
                    } else {
                        ""
                    };
                    self.term
                        .feed(format!("{start}\x1b[36m[{name}] {text}\x1b[0m\r\n").as_bytes());
                }
                // Only a test run makes notes.
                Request::Note(_) => {}
                Request::Prompt {
                    question,
                    secret,
                    reply,
                } => events.push(ScriptEvent::Prompt {
                    script: name.clone(),
                    question,
                    secret,
                    reply,
                }),
                Request::Done(outcome) => {
                    ended = true;
                    let message = match outcome {
                        Outcome::Finished => format!("Script {name} finished."),
                        Outcome::Cancelled => format!("Script {name} stopped."),
                        Outcome::Failed(e) => {
                            let shown = e.replace('\n', "\r\n");
                            self.term.feed(
                                format!("\x1b[31m[Script {name}: {shown}]\x1b[0m\r\n").as_bytes(),
                            );
                            format!("Script {name} failed: {e}")
                        }
                    };
                    events.push(ScriptEvent::Ended(message));
                }
            }
        }
        if ended {
            self.script = None;
        }
        events
    }

    /// Arms the session's triggers; problems are shown in the terminal.
    fn load_triggers(&mut self, session: &Session) {
        if session.triggers.is_empty() {
            self.triggers = None;
            return;
        }
        let (engine, problems) = przmterm_term::triggers::TriggerEngine::new(&session.triggers);
        for p in problems {
            self.term
                .feed(format!("\x1b[33m[Triggers: {p}]\x1b[0m\r\n").as_bytes());
        }
        self.triggers = (!engine.is_empty()).then_some(engine);
    }

    /// Reads the session's keyword set again, after it was edited.
    pub fn reload_keywords(&mut self, env: &Env) {
        self.view.highlighter = None;
        if let Some(session) = self.origin.clone() {
            self.load_keywords(&session, env);
        }
    }

    /// Sets up highlighting with the session's keyword set; problems with
    /// the set are shown in the terminal.
    fn load_keywords(&mut self, session: &Session, env: &Env) {
        let (Some(name), Some(dir)) = (&session.keywords, &env.config_dir) else {
            return;
        };
        match przmterm_session::read_keyword_set(dir, name) {
            Ok(set) => {
                let (h, mut problems) = przmterm_term::highlight::Highlighter::new(&set);
                tracing::debug!(
                    "keyword set {name} on {}: {} rules, {} problems",
                    session.name,
                    set.rules.len(),
                    problems.len()
                );
                if !set.unknown.is_empty() {
                    problems.push(format!(
                        "unknown setting(s) ignored: {}",
                        set.unknown.join(", ")
                    ));
                }
                for p in problems {
                    self.term
                        .feed(format!("\x1b[33m[Keywords {name}: {p}]\x1b[0m\r\n").as_bytes());
                }
                self.view.highlighter = Some(std::rc::Rc::new(h));
            }
            // Keywords are optional: a set that is gone (deleted, or never
            // copied to this computer) just highlights nothing.
            Err(przmterm_session::SessionError::Io { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                tracing::info!("keyword set {name} (of {}) not found", session.name);
            }
            Err(e) => self
                .term
                .feed(format!("\x1b[33m[Keywords {name}: {e}]\x1b[0m\r\n").as_bytes()),
        }
    }

    /// Queues macro text for this pane; pauses are kept.
    pub fn enqueue(&mut self, chunks: &[Chunk]) {
        self.queue.extend(chunks.iter().cloned());
    }

    /// Sends what was typed or pasted: lines of it (pasted text) one at a
    /// time, each followed by `pause`, behind whatever is still queued, so
    /// nothing overtakes it. Ctrl+C is the exception: it drops what is
    /// still queued (the rest of a long paste) and goes at once, as it would
    /// stop a command running; behind no more than [`QUEUE_BACKLOG`] still
    /// on its way. A bracketed paste cut short is ended first, so the
    /// program on the other side is not left reading a paste.
    ///
    /// The view goes back to the bottom, where what is sent shows, as it
    /// does for keys: a paste confirmed in the paste window or from the
    /// menu stayed scrolled up in the history.
    pub fn send_typed(&mut self, bytes: &[u8], pause: std::time::Duration) {
        if !bytes.is_empty() {
            self.term.screen_mut().reset_display();
        }
        if bytes.contains(&3) && !(self.queue.is_empty() && self.queue_at.is_none()) {
            let dropped = self.queue.len();
            let open_paste = self
                .queue
                .iter()
                .any(|c| matches!(c, Chunk::Bytes(b) if b.ends_with(PASTE_END)));
            self.queue.clear();
            self.queue_at = None;
            self.pasting = None;
            if open_paste {
                self.send(PASTE_END);
            }
            tracing::info!("Ctrl+C dropped {dropped} queued part(s) of what was being typed");
        }
        let chunks = typed_chunks(bytes, pause);
        if self.queue.is_empty() && self.queue_at.is_none() && chunks.len() == 1 {
            self.send(bytes);
        } else {
            // In pieces or line by line: its progress is shown, should it
            // take a while.
            if chunks.len() > 1 {
                let pasting = self.pasting.get_or_insert(Pasting {
                    total: 0,
                    since: std::time::Instant::now(),
                    gone: None,
                });
                pasting.total += bytes.len();
                // More of it: going out again, not waiting yet.
                pasting.gone = None;
            }
            self.queue.extend(chunks);
        }
    }

    /// How far a paste going out got, once it has taken longer than
    /// [`PASTING_SHOWN`]; `None` before, and when it is done.
    ///
    /// All gone from here is not all taken in on the other side: up to the
    /// SSH window (2 MB) can still be on its way, and a shell reading a
    /// bracketed paste shows nothing until it has it all. So it waits for
    /// the session's reply (the paste shown, or its last line's echo), for
    /// no longer than [`PASTE_REPLY`].
    pub fn paste_progress(&mut self, now: std::time::Instant) -> Option<PasteShown> {
        let pasting = self.pasting.as_mut()?;
        if self.transport.is_closed() {
            self.pasting = None;
            return None;
        }
        if let Some(gone) = pasting.gone {
            let replied = self.last_output.is_some_and(|at| at > gone);
            if replied || now.duration_since(gone) >= PASTE_REPLY {
                self.pasting = None;
                return None;
            }
            let shown = now.duration_since(pasting.since) >= PASTING_SHOWN;
            return shown.then_some(PasteShown::Waiting);
        }
        let queued: usize = self
            .queue
            .iter()
            .map(|c| match c {
                Chunk::Bytes(b) => b.len(),
                _ => 0,
            })
            .sum();
        let left = queued + self.transport.unsent();
        if left == 0 {
            if let Some(pasting) = self.pasting.as_mut() {
                pasting.gone = Some(now);
            }
            return self.paste_progress(now);
        }
        let pasting = self.pasting.as_ref()?;
        if now.duration_since(pasting.since) < PASTING_SHOWN {
            return None;
        }
        let gone = pasting.total.saturating_sub(left);
        Some(PasteShown::Going(
            (gone * 100 / pasting.total.max(1)).min(99) as u8,
        ))
    }

    /// Sends what is due from the macro queue. Returns when to come back for
    /// the rest, if a pause is pending.
    ///
    /// A pause is counted from when it was due, not from when the queue is
    /// looked at again: the queue runs once a frame (16 ms and more, and
    /// Windows rounds short waits up to about as much), so counted from
    /// then, pasted lines 5 ms apart went one a frame, three times slower
    /// and more. What fell due meanwhile goes out now, so on the whole the
    /// lines keep their pace; no further back than [`QUEUE_CATCH_UP`], so
    /// a window that was not drawn for a while (hidden) does not send a
    /// burst of lines on its return.
    pub fn run_queue(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        let mut due = now;
        if let Some(at) = self.queue_at {
            if at > now {
                return Some(at);
            }
            self.queue_at = None;
            due = at.max(now.checked_sub(QUEUE_CATCH_UP).unwrap_or(at));
        }
        while let Some(chunk) = self.queue.pop_front() {
            match chunk {
                // The far end reads slower than this is sent (a shell
                // taking in a huge paste): the rest waits here, where
                // Ctrl+C can drop it, not in the session's task.
                Chunk::Bytes(bytes) if self.transport.unsent() > QUEUE_BACKLOG => {
                    self.queue.push_front(Chunk::Bytes(bytes));
                    let at = now + BACKLOG_LOOK;
                    self.queue_at = Some(at);
                    return Some(at);
                }
                Chunk::Bytes(bytes) => {
                    self.term.screen_mut().reset_display();
                    self.send(&bytes);
                }
                Chunk::Pause(d) => {
                    due += d;
                    if due > now {
                        self.queue_at = Some(due);
                        return Some(due);
                    }
                }
                // Buttons and shortcuts fill these in before queueing;
                // elsewhere (triggers) nothing is typed for them.
                Chunk::Vault { entry, .. } => {
                    self.term.feed(
                        format!(
                            "\x1b[33m[{{vault:{entry}}}: only buttons and shortcuts type \
                             vault entries]\x1b[0m\r\n"
                        )
                        .as_bytes(),
                    );
                }
            }
        }
        // All handed over, some still on its way or the reply awaited:
        // come back to see the paste's progress to its end.
        if self.pasting.is_some() {
            return Some(now + PASTING_LOOK);
        }
        None
    }

    /// Queues the session's anti-idle text when nothing has been sent for
    /// its interval. Returns when to check again.
    pub fn anti_idle(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        let (text, every) = self.origin.as_ref()?.anti_idle.clone()?;
        if self.transport.is_closed() || !self.heard || self.in_band_transfer() {
            return None;
        }
        // Not into the password or keychain question of an SSH login.
        if !self.transport.logged_in() {
            return Some(now + std::time::Duration::from_secs(1));
        }
        let due = self.last_sent + every;
        if now < due {
            return Some(due);
        }
        // As typed: no escapes, no Enter.
        self.enqueue(&[Chunk::Bytes(text.into_bytes())]);
        self.last_sent = now;
        Some(now + every)
    }

    /// Types the session's command after login, once: when the login is
    /// over and the output has been still for [`LOGIN_QUIET`] (the prompt is
    /// up), or [`LOGIN_WAIT`] after the login if it never is. Returns when
    /// to check again.
    pub fn login_command(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        self.login_command.as_ref()?;
        if self.transport.is_closed() {
            // The next connection (a reconnect) sets it again.
            self.login_command = None;
            return None;
        }
        // Not into the password or keychain question of the login.
        if !self.heard || !self.transport.logged_in() || self.in_band_transfer() {
            return Some(now + std::time::Duration::from_millis(250));
        }
        let since = *self.logged_in_at.get_or_insert(now);
        let due = match self.last_output {
            // Output since the login: the prompt, once it stops.
            Some(t) if t >= since => (t + LOGIN_QUIET).min(since + LOGIN_WAIT),
            _ => since + LOGIN_WAIT,
        };
        if now < due {
            return Some(due);
        }
        let text = self.login_command.take()?;
        // What the command is stays out of the log.
        tracing::info!("typing the command after login");
        self.enqueue(&[Chunk::Bytes(format!("{text}\r").into_bytes())]);
        self.last_sent = now;
        None
    }

    /// Connects again on the same screen, keeping the scrollback and the log.
    pub fn reconnect(&mut self, env: &Env, waker: Waker) {
        let Some(session) = self.origin.clone() else {
            return;
        };
        self.retry = None;
        // Hidden only for a while: back with the new connection.
        self.view.keywords_off = false;
        self.term.feed(b"\r\n");
        let _ = self.transport.close();
        tracing::info!(
            "reconnecting {} ({} {})",
            session.name,
            session.protocol,
            session.display_target()
        );
        self.transport = connect(&session, env, self.size(), waker.clone());
        self.closed_announced = false;
        self.heard = false;
        self.login_command = session.login_command.clone();
        self.logged_in_at = None;
        self.last_sent = std::time::Instant::now();
        if let Some(engine) = &mut self.triggers {
            engine.reset();
        }
        self.start_logon_script(env, waker);
    }

    /// The pending automatic reconnect, if any.
    pub fn retry(&self) -> Option<Retry> {
        self.retry
    }

    /// Stops a pending automatic reconnect (Ctrl+C while waiting).
    pub fn cancel_retry(&mut self) {
        if self.retry.take().is_some() {
            self.term
                .feed(b"\x1b[2mAutomatic reconnect stopped. Press Enter to reconnect.\x1b[0m\r\n");
        }
    }

    /// After the connection ended: schedule a reconnect if the session wants
    /// one and retrying can help, else offer Enter.
    fn after_close(&mut self) {
        let Some(session) = &self.origin else {
            return;
        };
        let ending = self.transport.ending();
        tracing::info!(
            "{} closed: {}",
            session.name,
            ending.map_or("ended".into(), |e| format!("{e:?}").to_lowercase())
        );
        let retry =
            session.auto_reconnect && matches!(ending, Some(Ending::Lost | Ending::Unreachable));
        if !retry {
            self.term
                .feed(b"\x1b[2mPress Enter to reconnect.\x1b[0m\r\n");
            return;
        }
        // A connection that was up starts the back-off again.
        if ending == Some(Ending::Lost) {
            self.attempts = 0;
        }
        let delay = RETRY_DELAYS[self.attempts.min(RETRY_DELAYS.len() - 1)];
        self.attempts += 1;
        self.retry = Some(Retry {
            at: std::time::Instant::now() + std::time::Duration::from_secs(delay),
        });
        self.term.feed(
            format!(
                "\x1b[2mReconnecting in {delay} s (attempt {}). Enter: now, Ctrl+C: stop.\x1b[0m\r\n",
                self.attempts
            )
            .as_bytes(),
        );
    }

    /// Starts logging to the session's log file (or the default one).
    pub fn start_log(&mut self, env: &Env) {
        let session = self
            .origin
            .clone()
            .unwrap_or_else(|| Session::quick_connect("przmterm").expect("valid quick-connect"));
        let path = match &self.log_to {
            Some(path) => path.clone(),
            None if session.log_utc => {
                session.log_file(env.config_dir.as_deref(), &chrono::Utc::now())
            }
            None => session.log_file(env.config_dir.as_deref(), &chrono::Local::now()),
        };
        let stamp = session.log_timestamp.then(|| {
            przmterm_term::log::Stamp::new(&session.log_timestamp_format, session.log_utc)
                .unwrap_or_else(|e| {
                    // Written by hand in a settings file: the default instead.
                    tracing::warn!("log timestamp format: {e}");
                    przmterm_term::log::Stamp::new(
                        przmterm_session::DEFAULT_LOG_TIMESTAMP,
                        session.log_utc,
                    )
                    .expect("the default format is valid")
                })
        });
        match SessionLog::start(path.clone(), &session.name, stamp, session.log_utc) {
            Ok(log) => {
                tracing::debug!("session log of {} to {}", session.name, log.path.display());
                self.log_path = Some(log.path.clone());
                self.log = Some(log);
            }
            Err(e) => {
                tracing::warn!("session log {}: {e}", path.display());
                self.term.feed(
                    format!("\x1b[31m[Cannot write the log file: {e}]\x1b[0m\r\n").as_bytes(),
                );
            }
        }
    }

    pub fn stop_log(&mut self) {
        if self.log.take().is_some() {
            tracing::debug!("session log stopped");
        }
    }

    /// Logs to `path` from now on, for this pane only (the session's own
    /// log settings are left as they are).
    pub fn log_to(&mut self, path: PathBuf, env: &Env) {
        self.stop_log();
        // Chosen in a save dialog, which asked before replacing it: a new
        // file (starting and stopping later adds to it).
        let _ = przmterm_core::private::create(&path);
        self.log_to = Some(path);
        self.start_log(env);
    }

    /// The history and the screen as text, one line per line (soft-wrapped
    /// lines joined), for "Save History As…".
    pub fn history_text(&self) -> String {
        let screen = self.term.screen();
        let total = screen.total_lines();
        if total == 0 {
            return String::new();
        }
        let mut text = screen.text_range((0, 0), (total - 1, screen.cols().saturating_sub(1)));
        text.truncate(text.trim_end().len());
        text.push('\n');
        text
    }

    /// Takes the session's settings as saved again: what can change on an
    /// open session changes now (look, history, keywords, triggers,
    /// anti-idle, SCP shell, logon script and reconnecting; the log's file
    /// at its next start). Returns
    /// whether a setting of the connection itself changed, which only a
    /// reconnect takes.
    pub fn apply_saved(&mut self, session: Session, env: &Env) -> bool {
        let Some(old) = self.origin.replace(session.clone()) else {
            return false;
        };
        if old == session {
            return false;
        }
        // The look only if it changed in the settings, so a size set with
        // zoom or Font… stays otherwise.
        let look = TerminalView::for_session(&session).look();
        if TerminalView::for_session(&old).look() != look {
            self.view.set_look(&look);
        }
        self.view.backspace = session.backspace;
        if old.scrollback != session.scrollback {
            self.term.set_scrollback_limit(session.scrollback);
        }
        if old.keywords != session.keywords {
            self.reload_keywords(env);
        }
        if old.triggers != session.triggers {
            self.load_triggers(&session);
        }
        // A running log keeps its file: a new folder or name is used when
        // the log is next started (stopped and started again, or the next
        // connection), so nothing logged so far is split off. Logging
        // switched on starts it now if it is not running.
        if session.log_enabled && !old.log_enabled && self.log.is_none() {
            self.start_log(env);
        }
        old.protocol != session.protocol
            || old.target != session.target
            || old.credential != session.credential
            || old.identity_file != session.identity_file
            || old.jump_host != session.jump_host
            || old.tunnels != session.tunnels
            || old.legacy_algorithms != session.legacy_algorithms
            || old.x11_forwarding != session.x11_forwarding
            || old.keepalive != session.keepalive
            || old.term_type != session.term_type
            || old.debug != session.debug
    }

    pub fn size(&self) -> Size {
        let s = self.term.screen();
        Size {
            cols: s.cols().min(usize::from(u16::MAX)) as u16,
            rows: s.rows().min(usize::from(u16::MAX)) as u16,
        }
    }

    /// Moves bytes transport → emulator and emulator replies → transport.
    /// Returns true if anything arrived.
    pub fn pump(&mut self) -> bool {
        let mut buf = [0u8; 16 * 1024];
        let mut got = false;
        loop {
            match self.transport.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    got = true;
                    self.heard = true;
                    self.last_output = Some(std::time::Instant::now());
                    self.unseen = true;
                    let now = std::time::Instant::now();
                    if let Some(t) = self.transfer.as_mut().filter(|t| t.in_band) {
                        t.engine.input(&buf[..n], now);
                        // Data moving: the command ran. File contents must
                        // not be read as an error message.
                        if t.engine.progress().done > 0 {
                            self.watching = None;
                        }
                        if self.watching.is_some() {
                            self.watch_start(&buf[..n]);
                        }
                        continue;
                    }
                    // `sz` or `rz` started on the other side.
                    let mut data = &buf[..n];
                    let start = modem::find_zmodem(data);
                    let tail = start.map(|(at, _)| data[at..].to_vec());
                    if let Some((at, _)) = start {
                        data = &buf[..at];
                    }
                    self.term.feed(data);
                    if let Some(log) = &mut self.log {
                        log.write(&buf[..n]);
                    }
                    if let Some(engine) = &mut self.triggers {
                        for send in engine.feed(&buf[..n]) {
                            self.queue
                                .extend(przmterm_session::buttons::parse_send(&send));
                        }
                    }
                    let watching = crate::marks::Watch::wanted(&self.view.marks.highlights);
                    if self.script.is_some() || watching {
                        let text = self.plain.text(data);
                        if let Some(script) = &self.script {
                            script.feed(&text);
                        }
                        if watching
                            && let Some(color) = self.watch.feed(&text, &self.view.marks.highlights)
                        {
                            self.alert = Some(color);
                        }
                    }
                    if start.is_some() {
                        self.watching = None;
                    } else if self.watching.is_some() {
                        // After the terminal shows the error, so the note
                        // comes below it.
                        self.watch_start(&buf[..n]);
                    }
                    match (start, tail) {
                        (Some((_, modem::ZmodemStart::Download)), Some(tail)) => {
                            if let Some(dir) = self.queued_download.take() {
                                self.start_receive(modem::Kind::Zmodem, dir, "");
                                if let Some(t) = &mut self.transfer {
                                    t.engine.input(&tail, now);
                                }
                            } else {
                                // Files nobody asked for (a host, or a file
                                // shown with `cat`, can start this): the
                                // application asks first. `sz` repeats its
                                // start meanwhile; the newest is kept.
                                if self.download_wanted.is_none() {
                                    self.transfer_events.push(TransferEvent::DownloadWanted);
                                }
                                self.download_wanted = Some(tail);
                            }
                        }
                        (Some((_, modem::ZmodemStart::Upload)), Some(tail)) => {
                            if let Some(files) = self.queued_upload.take() {
                                self.start_send(modem::Kind::Zmodem, files, None);
                                if let Some(t) = &mut self.transfer {
                                    t.engine.input(&tail, now);
                                }
                            } else if !self.upload_asked {
                                self.upload_asked = true;
                                self.transfer_events.push(TransferEvent::UploadWanted);
                            }
                        }
                        _ => {}
                    }
                }
                Err(e) => {
                    tracing::warn!("transport read failed: {e}");
                    break;
                }
            }
        }
        let replies = self.term.take_output();
        if !replies.is_empty() && !self.in_band_transfer() {
            self.send(&replies);
        }
        if self.watching.is_some() {
            self.watch_start(&[]);
        }
        if let Some((at, kind, dir, name)) = self.delayed.clone()
            && std::time::Instant::now() >= at
        {
            self.delayed = None;
            self.start_receive(kind, dir, &name);
        }
        if self.transfer.is_some() || self.delayed.is_some() || self.watching.is_some() {
            self.run_transfer();
            // Keep going while it runs.
            got = true;
        }
        if self.transport.is_closed() && !self.closed_announced {
            self.closed_announced = true;
            if let Some(script) = &self.script {
                script.session_closed();
            }
            self.after_close();
            got = true;
        }
        got
    }

    pub fn send(&mut self, bytes: &[u8]) {
        // Typing during a transfer would break it; Ctrl+C stops it.
        if self.in_band_transfer() {
            if bytes.contains(&3) {
                self.cancel_transfer();
            }
            return;
        }
        match self.transport.write(bytes) {
            Ok(()) => self.last_sent = std::time::Instant::now(),
            Err(TransportError::Closed) => {}
            Err(e) => tracing::warn!("transport write failed: {e}"),
        }
    }
}

impl Pane {
    /// Tab and window title: what the remote side set, else the session name.
    pub fn title(&self) -> String {
        match self.term.screen().title() {
            "" => self
                .origin
                .as_ref()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| self.label.clone()),
            t => t.to_string(),
        }
    }

    /// A new pane on the same session: another channel on the live
    /// connection when possible (no new login, so no 2FA prompt), else a
    /// fresh connection. Without a session, the PrzmTerm shell.
    pub fn clone_session(&self, env: &Env, waker: Waker) -> Self {
        let Some(session) = &self.origin else {
            return Pane::launcher();
        };
        let size = self.size();
        if let (Target::Serial(line), false) = (&session.target, self.transport.is_closed()) {
            // A port opens once: a second pane would only get "busy".
            let mut pane = Pane::launcher();
            pane.launcher = None;
            pane.transport = message(&format!(
                "\x1b[33m{}\r\nis open in another pane.\x1b[0m\r\n",
                line.port
            ));
            pane.label = self.label.clone();
            return pane;
        }
        let Some(transport) = (!self.transport.is_closed())
            .then(|| self.transport.duplicate(size, waker.clone()))
            .flatten()
        else {
            return Pane::open(session, env, size, waker);
        };
        let mut pane = Self::with(
            Terminal::with_scrollback(
                usize::from(size.cols),
                usize::from(size.rows),
                session.scrollback,
            ),
            transport,
            TerminalView::for_session(session),
            self.label.clone(),
            Some(session.clone()),
        );
        pane.load_triggers(session);
        pane.view.highlighter = self.view.highlighter.clone();
        // The clone looks like this pane, with any change made in Font….
        pane.view.look_like(&self.view);
        if session.log_enabled {
            pane.start_log(env);
        }
        pane
    }
}

/// Typed or pasted bytes in pieces: one per line (up to and with its CR),
/// `pause` after each but the last. In one piece without a pause, or with
/// at most one CR (a key, a line).
/// How far back [`Pane::run_queue`] makes up for pauses that fell due
/// while it was not looked at: a few frames.
const QUEUE_CATCH_UP: std::time::Duration = std::time::Duration::from_millis(50);
/// What typing (a paste) is sent in pieces of, at most, so that the far end
/// reading it slowly holds up no more than a piece.
const TYPED_PIECE: usize = 16 * 1024;
/// How much may be on its way to the far end (sent and not gone out)
/// before the queue holds the rest back.
const QUEUE_BACKLOG: usize = 2 * TYPED_PIECE;
/// How often a held-back queue looks again.
const BACKLOG_LOOK: std::time::Duration = std::time::Duration::from_millis(10);
/// How a bracketed paste ends.
const PASTE_END: &[u8] = b"\x1b[201~";
/// A paste that takes longer than this to go out shows its progress.
const PASTING_SHOWN: std::time::Duration = std::time::Duration::from_millis(500);
/// How often the progress of a paste handed over and still on its way is
/// looked at.
const PASTING_LOOK: std::time::Duration = std::time::Duration::from_millis(100);

/// How long a paste all gone from here waits for the session's reply
/// before it is taken as done.
const PASTE_REPLY: std::time::Duration = std::time::Duration::from_secs(60);

/// A paste going out in pieces or line by line, for its progress.
struct Pasting {
    /// Bytes to go, all told.
    total: usize,
    since: std::time::Instant,
    /// When the last of it went from here: the session's reply awaited.
    gone: Option<std::time::Instant>,
}

/// How far a paste going out got, as its pane and tab show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteShown {
    /// Going out: how much of it has gone (percent).
    Going(u8),
    /// All gone from here; the session has not replied yet.
    Waiting,
}

/// What was typed or pasted, split into lines with `pause` after each. Not
/// a bracketed paste (`ESC [200~` … `ESC [201~`, asked for by the program
/// on the other side): that program reads it whole, as one paste, and
/// runs nothing until its end arrives, so paced it only kept the session
/// waiting (10,000 lines: 50 s of nothing, keys typed meanwhile stuck
/// behind it).
///
/// Anything longer than [`TYPED_PIECE`] goes in pieces of it, the last
/// never shorter than [`PASTE_END`], which so stays whole.
fn typed_chunks(bytes: &[u8], pause: std::time::Duration) -> Vec<Chunk> {
    let lines = bytes.iter().filter(|&&b| b == b'\r').count();
    let bracketed = bytes.starts_with(b"\x1b[200~");
    if pause.is_zero() || bracketed || lines < 2 && bytes.last() == Some(&b'\r') || lines == 0 {
        return pieces(bytes).map(Chunk::Bytes).collect();
    }
    let mut chunks = Vec::new();
    for line in bytes.split_inclusive(|&b| b == b'\r') {
        if !chunks.is_empty() {
            chunks.push(Chunk::Pause(pause));
        }
        chunks.extend(pieces(line).map(Chunk::Bytes));
    }
    chunks
}

/// `bytes` in pieces of [`TYPED_PIECE`], a short last one joined to the
/// one before.
fn pieces(bytes: &[u8]) -> impl Iterator<Item = Vec<u8>> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= bytes.len() && !(at == 0 && bytes.is_empty()) {
            return None;
        }
        let rest = bytes.len() - at;
        let take = if rest < TYPED_PIECE + PASTE_END.len() {
            rest
        } else {
            TYPED_PIECE
        };
        let piece = bytes[at..at + take].to_vec();
        at += take.max(1);
        Some(piece)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn pasted_lines_go_one_at_a_time() {
        let pause = std::time::Duration::from_millis(5);
        let bytes = |c: &Chunk| match c {
            Chunk::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
            Chunk::Pause(_) => "|".into(),
            Chunk::Vault { .. } => "?".into(),
        };
        let text = |input: &[u8], pause| {
            typed_chunks(input, pause)
                .iter()
                .map(bytes)
                .collect::<Vec<_>>()
                .join("")
        };
        // A key, a line: as they are.
        assert_eq!(typed_chunks(b"l", pause).len(), 1);
        assert_eq!(typed_chunks(b"show ver\r", pause).len(), 1);
        // Lines: a pause after each, but the last.
        assert_eq!(
            text(b"conf t\rint 1\rend\r", pause),
            "conf t\r|int 1\r|end\r"
        );
        // A last line without Enter waits after the one before it.
        assert_eq!(text(b"a\rb", pause), "a\r|b");
        // No pause chosen: all at once.
        assert_eq!(
            typed_chunks(b"a\rb\rc\r", std::time::Duration::ZERO).len(),
            1
        );
        // A bracketed paste is read whole: all at once too.
        assert_eq!(
            text(b"\x1b[200~a\rb\rc\r\x1b[201~", pause),
            "\x1b[200~a\rb\rc\r\x1b[201~"
        );
        // Long, in pieces; the end of a paste never cut.
        let long = [
            b"\x1b[200~".as_slice(),
            &[b'x'; 2 * TYPED_PIECE - 9],
            PASTE_END,
        ]
        .concat();
        let chunks = typed_chunks(&long, pause);
        let sizes: Vec<usize> = chunks
            .iter()
            .map(|c| match c {
                Chunk::Bytes(b) => b.len(),
                _ => 0,
            })
            .collect();
        // Cut at the piece, the end would be: the last piece takes it in.
        assert_eq!(sizes, [TYPED_PIECE, TYPED_PIECE + 3]);
        assert!(matches!(&chunks[1], Chunk::Bytes(b) if b.ends_with(PASTE_END)));
    }

    use super::*;
    use przmterm_core::Protocol;

    /// A transport that has already ended the given way.
    struct Ended(Ending);

    impl Transport for Ended {
        fn protocol(&self) -> Protocol {
            Protocol::Ssh
        }
        fn read(&mut self, _: &mut [u8]) -> Result<usize, TransportError> {
            Ok(0)
        }
        fn write(&mut self, _: &[u8]) -> Result<(), TransportError> {
            Err(TransportError::Closed)
        }
        fn resize(&mut self, _: Size) -> Result<(), TransportError> {
            Ok(())
        }
        fn close(&mut self) -> Result<(), TransportError> {
            Ok(())
        }
        fn is_closed(&self) -> bool {
            true
        }
        fn ending(&self) -> Option<Ending> {
            Some(self.0)
        }
    }

    fn ended_pane(ending: Ending, auto_reconnect: bool) -> Pane {
        let mut session = Session::quick_connect("10.0.0.1").unwrap();
        session.auto_reconnect = auto_reconnect;
        let mut pane = Pane::launcher();
        pane.origin = Some(session);
        pane.transport = Box::new(Ended(ending));
        pane
    }

    /// An open SSH-like transport that keeps what is written, logged in or
    /// still asking its own questions.
    struct Open {
        written: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
        logged_in: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl Transport for Open {
        fn protocol(&self) -> Protocol {
            Protocol::Ssh
        }
        fn read(&mut self, _: &mut [u8]) -> Result<usize, TransportError> {
            Ok(0)
        }
        fn write(&mut self, data: &[u8]) -> Result<(), TransportError> {
            self.written.lock().unwrap().extend_from_slice(data);
            Ok(())
        }
        fn resize(&mut self, _: Size) -> Result<(), TransportError> {
            Ok(())
        }
        fn close(&mut self) -> Result<(), TransportError> {
            Ok(())
        }
        fn logged_in(&self) -> bool {
            self.logged_in.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    #[test]
    fn saved_settings_reach_the_open_pane() {
        let env = Env {
            known_hosts: PathBuf::new(),
            config_dir: None,
            sessions: Vec::new(),
            credentials: None,
            headless: true,
        };
        let session = Session::quick_connect("10.0.0.1").unwrap();
        let mut pane = Pane::launcher();
        pane.origin = Some(session.clone());
        pane.term.feed(&b"line\r\n".repeat(50));
        // What an open session can take: taken, no reconnect needed.
        let mut changed = session.clone();
        changed.scp_shell = Some("sudo -i".into());
        changed.scrollback = 10;
        changed.font_size = 20;
        assert!(!pane.apply_saved(changed, &env));
        let origin = pane.origin.as_ref().unwrap();
        assert_eq!(origin.scp_shell.as_deref(), Some("sudo -i"));
        assert!(pane.term.screen().scrollback_len() <= 10);
        assert_eq!(pane.view.font_size, 20.0);
        // The connection's own settings: kept for the reconnect.
        let mut moved = pane.origin.clone().unwrap();
        moved.target = Target::Network {
            host: "10.0.0.2".into(),
            port: 22,
            username: None,
        };
        assert!(pane.apply_saved(moved.clone(), &env));
        assert_eq!(pane.origin, Some(moved.clone()));
        assert!(!pane.apply_saved(moved, &env), "nothing changed");
    }

    #[test]
    fn a_running_log_keeps_its_file_when_its_name_changes() {
        let dir = std::env::temp_dir().join(format!("przmterm-logname-{}", std::process::id()));
        let env = Env {
            known_hosts: PathBuf::new(),
            config_dir: Some(dir.clone()),
            sessions: Vec::new(),
            credentials: None,
            headless: true,
        };
        let mut session = Session::quick_connect("10.0.0.1").unwrap();
        session.log_enabled = true;
        session.log_path = Some("first.log".into());
        let mut pane = Pane::launcher();
        pane.origin = Some(session.clone());
        pane.start_log(&env);
        let first = pane.log_path.clone().unwrap();
        assert!(first.ends_with("first.log"));
        let mut renamed = session.clone();
        renamed.log_path = Some("second.log".into());
        pane.apply_saved(renamed, &env);
        assert!(pane.log.is_some());
        assert_eq!(pane.log_path.as_ref(), Some(&first), "still the same file");
        // Stopped and started again: the new name.
        pane.stop_log();
        pane.start_log(&env);
        assert!(pane.log_path.as_ref().unwrap().ends_with("second.log"));
        pane.stop_log();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn anti_idle_waits_for_the_login() {
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        let mut session = Session::quick_connect("10.0.0.1").unwrap();
        session.anti_idle = Some(("#".into(), Duration::from_secs(10)));
        let transport = Open {
            written: Default::default(),
            logged_in: Default::default(),
        };
        let (written, logged_in) = (transport.written.clone(), transport.logged_in.clone());
        let mut pane = Pane::launcher();
        pane.origin = Some(session);
        pane.transport = Box::new(transport);
        pane.heard = true;
        // Nothing sent for longer than the interval.
        let now = Instant::now();
        pane.last_sent = now.checked_sub(Duration::from_secs(11)).unwrap();
        // Due, but the password question is still up: look again soon.
        assert_eq!(pane.anti_idle(now), Some(now + Duration::from_secs(1)));
        pane.run_queue(now);
        assert!(written.lock().unwrap().is_empty());
        // Logged in: sent as it is, and again an interval later.
        logged_in.store(true, Ordering::Relaxed);
        assert_eq!(pane.anti_idle(now), Some(now + Duration::from_secs(10)));
        pane.run_queue(now);
        assert_eq!(&*written.lock().unwrap(), b"#");
        assert!(pane.anti_idle(now + Duration::from_secs(5)).is_some());
        pane.run_queue(now + Duration::from_secs(5));
        assert_eq!(&*written.lock().unwrap(), b"#");
    }

    #[test]
    fn the_command_after_login_waits_for_the_prompt() {
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        let transport = Open {
            written: Default::default(),
            logged_in: Default::default(),
        };
        let (written, logged_in) = (transport.written.clone(), transport.logged_in.clone());
        let mut pane = Pane::launcher();
        pane.origin = Some(Session::quick_connect("10.0.0.1").unwrap());
        pane.transport = Box::new(transport);
        pane.login_command = Some("sudo -i".into());
        let now = Instant::now();
        let ms = Duration::from_millis;
        // Nothing heard yet, then the password question: not now.
        assert_eq!(pane.login_command(now), Some(now + ms(250)));
        pane.heard = true;
        pane.last_output = Some(now);
        assert_eq!(pane.login_command(now), Some(now + ms(250)));
        // Logged in, but no prompt yet: at the latest after LOGIN_WAIT.
        logged_in.store(true, Ordering::Relaxed);
        let t = now + ms(100);
        assert_eq!(pane.login_command(t), Some(t + LOGIN_WAIT));
        // The prompt arrives; typed once the output is still.
        pane.last_output = Some(t + ms(200));
        assert_eq!(
            pane.login_command(t + ms(300)),
            Some(t + ms(200) + LOGIN_QUIET)
        );
        pane.run_queue(t + ms(300));
        assert!(written.lock().unwrap().is_empty());
        assert_eq!(pane.login_command(t + ms(600)), None);
        pane.run_queue(t + ms(600));
        assert_eq!(&*written.lock().unwrap(), b"sudo -i\r");
        // Only once.
        assert_eq!(pane.login_command(t + ms(2000)), None);
        pane.run_queue(t + ms(2000));
        assert_eq!(&*written.lock().unwrap(), b"sudo -i\r");
    }

    #[test]
    fn macro_queue_waits_at_pauses() {
        use przmterm_session::buttons::parse_send;
        let mut pane = Pane::launcher();
        pane.enqueue(&parse_send("one\\r\\ptwo\\r"));
        let now = std::time::Instant::now();
        let next = pane.run_queue(now).expect("waits at the pause");
        assert_eq!(pane.queue.len(), 1, "only the part after the pause is left");
        assert_eq!(pane.run_queue(now), Some(next), "not due yet");
        assert_eq!(pane.run_queue(next), None, "the rest went out");
        assert!(pane.queue.is_empty());
    }

    /// Pasted lines 5 ms apart keep that pace though the queue is looked
    /// at only once a frame: what fell due meanwhile goes out then. After a
    /// long gap (a window not drawn), no more than the catch-up's worth.
    #[test]
    fn pasted_lines_keep_their_pace_between_frames() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        let mut pane = Pane::launcher();
        let text: String = (0..1000).map(|i| format!("line {i}\r")).collect();
        pane.send_typed(text.as_bytes(), ms(5));
        let start = std::time::Instant::now();
        let lines_left = |pane: &Pane| {
            pane.queue
                .iter()
                .filter(|c| matches!(c, Chunk::Bytes(_)))
                .count()
        };
        // A frame every 16 ms: the 1,000 lines take 5 s, not one a frame.
        let mut t = start;
        while !pane.queue.is_empty() {
            pane.run_queue(t);
            t += ms(16);
        }
        // The frame that sent the last line: the 999 pauses after the
        // frame it fell due in.
        let took = t - ms(16) - start;
        assert!(took >= ms(4_995), "never faster than 5 ms a line: {took:?}");
        assert!(took < ms(4_995 + 16), "took {took:?}");
        // Paused for a second (nothing drawn): only the catch-up's worth
        // at once, then the pace again.
        pane.send_typed(text.as_bytes(), ms(5));
        let t = std::time::Instant::now();
        pane.run_queue(t);
        let before = lines_left(&pane);
        pane.run_queue(t + Duration::from_secs(1));
        let sent = before - lines_left(&pane);
        assert_eq!(sent, (QUEUE_CATCH_UP.as_millis() / 5) as usize + 1);
    }

    /// Ctrl+C typed while a paste goes out line by line drops the rest of
    /// it and goes at once, not after it.
    #[test]
    fn ctrl_c_drops_the_rest_of_a_paste() {
        let ms = std::time::Duration::from_millis;
        let transport = Open {
            written: Default::default(),
            logged_in: Default::default(),
        };
        let written = transport.written.clone();
        let mut pane = Pane::launcher();
        pane.transport = Box::new(transport);
        pane.send_typed(b"one\rtwo\rthree\r", ms(5));
        let now = std::time::Instant::now();
        assert!(pane.run_queue(now).is_some(), "waits after the first line");
        // Other keys wait their turn behind the paste.
        pane.send_typed(b"x", ms(5));
        assert_eq!(&*written.lock().unwrap(), b"one\r");
        pane.send_typed(b"\x03", ms(5));
        assert_eq!(&*written.lock().unwrap(), b"one\r\x03");
        assert_eq!(pane.run_queue(now + ms(100)), None, "nothing left");
        assert_eq!(&*written.lock().unwrap(), b"one\r\x03");
    }

    /// A paste the far end reads slowly waits in the queue, not in the
    /// session's task: no more than the backlog is on its way, and Ctrl+C
    /// drops the rest, ending the paste first.
    #[test]
    fn a_slow_far_end_holds_the_paste_back_where_ctrl_c_drops_it() {
        let transport = Slow::default();
        let (written, unsent) = (transport.written.clone(), transport.unsent.clone());
        let mut pane = Pane::launcher();
        pane.transport = Box::new(transport);
        let body = vec![b'x'; 10 * TYPED_PIECE];
        let paste = [b"\x1b[200~".as_slice(), &body, PASTE_END].concat();
        pane.send_typed(&paste, std::time::Duration::from_millis(5));
        let now = std::time::Instant::now();
        // Nothing goes out at the far end: only the backlog is sent.
        assert!(pane.run_queue(now).is_some());
        let sent = written.lock().unwrap().len();
        assert_eq!(sent, QUEUE_BACKLOG + TYPED_PIECE);
        assert!(
            pane.run_queue(now + std::time::Duration::from_secs(1))
                .is_some()
        );
        assert_eq!(written.lock().unwrap().len(), sent, "held back");
        // Some of it goes out: more follows.
        unsent.store(0, std::sync::atomic::Ordering::Relaxed);
        pane.run_queue(now + std::time::Duration::from_secs(2));
        assert!(written.lock().unwrap().len() > sent);
        // Ctrl+C: the paste is ended, the rest dropped.
        let before = written.lock().unwrap().len();
        pane.send_typed(b"\x03", std::time::Duration::from_millis(5));
        let tail = written.lock().unwrap()[before..].to_vec();
        assert_eq!(tail, [PASTE_END, b"\x03"].concat());
        assert_eq!(
            pane.run_queue(now + std::time::Duration::from_secs(3)),
            None
        );
    }

    /// A paste that takes a while shows how far it got, from what is
    /// still queued and still on its way; all gone from here, it waits for
    /// the session to reply (or for [`PASTE_REPLY`]) before it is done.
    #[test]
    fn a_long_paste_shows_its_progress() {
        let ms = std::time::Duration::from_millis;
        let transport = Slow::default();
        let unsent = transport.unsent.clone();
        let mut pane = Pane::launcher();
        pane.transport = Box::new(transport);
        let paste = [
            b"\x1b[200~".as_slice(),
            &vec![b'x'; 10 * TYPED_PIECE],
            PASTE_END,
        ]
        .concat();
        let send = |pane: &mut Pane| pane.send_typed(&paste, ms(5));
        send(&mut pane);
        let mut now = std::time::Instant::now();
        let start = now;
        pane.run_queue(now);
        // Not at once: only once it takes a while.
        assert_eq!(pane.paste_progress(now), None);
        now += PASTING_SHOWN;
        assert_eq!(pane.paste_progress(now), Some(PasteShown::Going(0)));
        // The far end takes in what is on its way, a frame at a time.
        let frame = |pane: &mut Pane, now: &mut std::time::Instant| {
            unsent.store(0, std::sync::atomic::Ordering::Relaxed);
            *now += ms(20);
            pane.run_queue(*now)
        };
        frame(&mut pane, &mut now);
        let Some(PasteShown::Going(part)) = pane.paste_progress(now) else {
            panic!("still going");
        };
        assert!((20..=40).contains(&part), "{part}%");
        while !pane.queue.is_empty() {
            frame(&mut pane, &mut now);
            assert!(now - start < std::time::Duration::from_secs(5), "stuck");
        }
        // All handed over, the last still on its way: still going.
        assert!(matches!(
            pane.paste_progress(now),
            Some(PasteShown::Going(_))
        ));
        // All gone from here: the session's reply awaited, and looked for.
        unsent.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(pane.paste_progress(now), Some(PasteShown::Waiting));
        assert!(pane.run_queue(now).is_some());
        now += ms(100);
        assert_eq!(pane.paste_progress(now), Some(PasteShown::Waiting));
        // It replied (the paste shown): done.
        pane.last_output = Some(now);
        now += ms(1);
        assert_eq!(pane.paste_progress(now), None);
        assert_eq!(pane.run_queue(now), None);
        // A session that never replies: done after a while all the same.
        send(&mut pane);
        while !pane.queue.is_empty() {
            frame(&mut pane, &mut now);
        }
        unsent.store(0, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(pane.paste_progress(now), Some(PasteShown::Waiting));
        assert_eq!(pane.paste_progress(now + PASTE_REPLY), None);
    }

    /// Takes what is written, and counts all of it as not gone out until
    /// told otherwise.
    #[derive(Default)]
    struct Slow {
        written: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
        unsent: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Transport for Slow {
        fn protocol(&self) -> Protocol {
            Protocol::Ssh
        }
        fn read(&mut self, _: &mut [u8]) -> Result<usize, TransportError> {
            Ok(0)
        }
        fn write(&mut self, data: &[u8]) -> Result<(), TransportError> {
            self.written.lock().unwrap().extend_from_slice(data);
            self.unsent
                .fetch_add(data.len(), std::sync::atomic::Ordering::Relaxed);
            Ok(())
        }
        fn unsent(&self) -> usize {
            self.unsent.load(std::sync::atomic::Ordering::Relaxed)
        }
        fn resize(&mut self, _: Size) -> Result<(), TransportError> {
            Ok(())
        }
        fn close(&mut self) -> Result<(), TransportError> {
            Ok(())
        }
    }

    /// Pasting with the view scrolled up in the history takes it back to
    /// the bottom, as typing does.
    #[test]
    fn a_paste_takes_the_view_back_to_the_bottom() {
        let mut pane = Pane::launcher();
        let lines: String = (0..200).map(|i| format!("line {i}\r\n")).collect();
        pane.term.feed(lines.as_bytes());
        pane.term.screen_mut().scroll_display(50);
        assert_ne!(pane.term.screen().display_offset(), 0);
        pane.send_typed(
            b"show version\rshow clock\r",
            std::time::Duration::from_millis(5),
        );
        assert_eq!(pane.term.screen().display_offset(), 0);
    }

    #[test]
    fn retries_only_when_it_can_help() {
        for (ending, auto, retry) in [
            (Ending::Lost, true, true),
            (Ending::Unreachable, true, true),
            (Ending::Clean, true, false),
            (Ending::Failed, true, false),
            (Ending::Cancelled, true, false),
            (Ending::Lost, false, false),
        ] {
            let mut pane = ended_pane(ending, auto);
            pane.pump();
            assert_eq!(pane.retry().is_some(), retry, "{ending:?} auto={auto}");
        }
    }

    #[test]
    fn back_off_grows_and_ctrl_c_stops_it() {
        let mut pane = ended_pane(Ending::Unreachable, true);
        let mut delays = Vec::new();
        for _ in 0..7 {
            pane.closed_announced = false;
            pane.pump();
            let left = pane.retry().unwrap().at - std::time::Instant::now();
            delays.push((left.as_secs_f64()).round() as u64);
        }
        assert_eq!(delays, [2, 5, 10, 20, 30, 30, 30]);
        pane.cancel_retry();
        assert!(pane.retry().is_none());
        // A connection that was up starts again from the shortest delay.
        pane.transport = Box::new(Ended(Ending::Lost));
        pane.closed_announced = false;
        pane.pump();
        let left = pane.retry().unwrap().at - std::time::Instant::now();
        assert_eq!(left.as_secs_f64().round() as u64, 2);
    }

    #[test]
    fn concurrent_logs_get_distinct_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sw-20261101.log");
        let a = SessionLog::start(path.clone(), "sw", None, false).unwrap();
        let b = SessionLog::start(path.clone(), "sw", None, false).unwrap();
        assert_eq!(a.path, path);
        assert_eq!(b.path, dir.path().join("sw-20261101-2.log"));
        drop(a);
        let c = SessionLog::start(path.clone(), "sw", None, false).unwrap();
        assert_eq!(c.path, path, "freed when the first log closes");
        drop((b, c));
    }

    #[test]
    fn the_writer_thread_writes_stamped_lines_and_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r1.log");
        let stamp = przmterm_term::log::Stamp::new("<%Y>", true).unwrap();
        let mut log = SessionLog::start(path.clone(), "r1", Some(stamp), true).unwrap();
        log.write(b"show ver");
        log.write(b"sion\r\nVersion 1\r\nrouter# ");
        drop(log);
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert!(
            lines[0].starts_with("===== PrzmTerm log: r1 — started ")
                && lines[0].ends_with(" UTC =====")
        );
        let year = chrono::Utc::now().format("%Y").to_string();
        assert_eq!(lines[1], format!("<{year}> show version"));
        assert_eq!(lines[2], format!("<{year}> Version 1"));
        assert_eq!(lines[3], format!("<{year}> router#"));
        assert!(lines[4].starts_with("===== log closed "));
    }
}
