//! Plumbing shared by the network and serial transports: a background task
//! or thread on one side, the GUI's non-blocking [`Transport`] calls on the
//! other.
//!
//! [`Transport`]: crate::Transport

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc as std_mpsc};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;

use crate::{Ending, Size, TransportError, Waker};

/// Set once by the task when the session ends, read by the GUI.
#[derive(Clone, Default)]
pub(crate) struct Closed(Arc<(AtomicBool, Mutex<Option<Ending>>)>);

impl Closed {
    pub(crate) fn is_closed(&self) -> bool {
        self.0.0.load(Ordering::Acquire)
    }

    pub(crate) fn ending(&self) -> Option<Ending> {
        self.0.1.lock().ok().and_then(|e| *e)
    }

    /// Records the first ending; later calls keep it.
    pub(crate) fn set(&self, ending: Ending) {
        if let Ok(mut slot) = self.0.1.lock()
            && slot.is_none()
        {
            *slot = Some(ending);
        }
        self.0.0.store(true, Ordering::Release);
    }
}

/// The Tokio runtime shared by every network session.
pub(crate) fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("przmterm-net")
            .enable_all()
            .build()
            .expect("failed to start the network runtime")
    })
}

/// What the GUI asks of a session task.
pub(crate) enum Cmd {
    /// Typed (or pasted, or sent by a script or button) at that moment;
    /// counted as not gone out yet until the task is done with it.
    Data(Vec<u8>, Instant, Unsent),
    Resize(Size),
    Break,
    Close,
}

/// Bytes handed to a session task and not yet gone out: kept by
/// [`Cmd::Data`], counted off when the task is done with it (sent, or
/// dropped with the session).
pub(crate) struct Unsent(Arc<AtomicUsize>, usize);

impl Drop for Unsent {
    fn drop(&mut self) {
        self.0.fetch_sub(self.1, Ordering::AcqRel);
    }
}

/// Typing that waited or took this long to go out is logged.
const SLOW_TYPING: Duration = Duration::from_millis(300);
/// A first reply to typing later than this goes to the detailed log.
const SLOW_REPLY: Duration = Duration::from_secs(1);

/// Logs typing that waited this long for its session's task before going
/// out: the task was busy, or something on this computer held it up. Only
/// times are logged, never what was typed.
pub(crate) fn picked_up(at: Instant) {
    let waited = at.elapsed();
    if waited >= SLOW_TYPING {
        tracing::warn!("typing waited {} ms before going out", waited.as_millis());
    }
}

/// Logs typing whose sending (begun at `start`) took long.
pub(crate) fn sent(start: Instant) {
    let took = start.elapsed();
    if took >= SLOW_TYPING {
        tracing::warn!("typing took {} ms to send", took.as_millis());
    }
}

/// Terminal-bound side of a session task.
#[derive(Clone)]
pub(crate) struct Output {
    tx: std_mpsc::Sender<Vec<u8>>,
    pub(crate) waker: Waker,
    /// Show [`Output::debug`] lines.
    debug: bool,
    /// When typing last went out with no reply yet, for the log.
    typed: Arc<Mutex<Option<Instant>>>,
}

impl Output {
    /// Typing just went out: the next bytes back are its reply.
    pub(crate) fn typed(&self) {
        if let Ok(mut typed) = self.typed.lock() {
            typed.get_or_insert_with(Instant::now);
        }
    }

    pub(crate) fn with_debug(mut self, on: bool) -> Self {
        self.debug = on;
        self
    }

    /// A step of the connection, shown only with debugging on (like `ssh -v`),
    /// and written to the detailed log.
    pub(crate) fn debug(&self, text: &str) {
        tracing::debug!("{text}");
        if self.debug {
            self.text(&format!("\x1b[36mdebug: {text}\x1b[0m\r\n"));
        }
    }

    pub(crate) fn debugging(&self) -> bool {
        self.debug
    }

    pub(crate) fn bytes(&self, data: &[u8]) {
        if let Some(at) = self.typed.lock().ok().and_then(|mut t| t.take()) {
            let took = at.elapsed();
            if took >= SLOW_REPLY {
                tracing::debug!("first reply {} ms after typing", took.as_millis());
            }
        }
        if !data.is_empty() && self.tx.send(data.to_vec()).is_ok() {
            (self.waker)();
        }
    }

    pub(crate) fn text(&self, text: &str) {
        self.bytes(text.as_bytes());
    }

    /// Normalises bare `\n` to `\r\n` for text that comes from the server.
    pub(crate) fn lines(&self, text: &str) {
        let normalised = text.replace("\r\n", "\n").replace('\n', "\r\n");
        self.text(&normalised);
    }

    /// A line for the user (dimmed), also in the log.
    pub(crate) fn notice(&self, text: &str) {
        tracing::info!("{text}");
        self.text(&format!("\x1b[2m{text}\x1b[0m\r\n"));
    }

    /// An error for the user (red), also in the log.
    pub(crate) fn error(&self, text: &str) {
        tracing::warn!("{text}");
        self.text(&format!("\x1b[31m{text}\x1b[0m\r\n"));
    }
}

/// The GUI's end of a session task.
pub(crate) struct Pipe {
    cmds: mpsc::UnboundedSender<Cmd>,
    /// Bytes written and not yet gone out ([`Unsent`]).
    unsent: Arc<AtomicUsize>,
    output: std_mpsc::Receiver<Vec<u8>>,
    pending: Vec<u8>,
    pending_pos: usize,
    pub(crate) closed: Closed,
}

/// The task's end: commands in, terminal bytes out, and the closed flag to
/// set when the session ends.
pub(crate) struct TaskEnd {
    pub(crate) cmds: mpsc::UnboundedReceiver<Cmd>,
    pub(crate) out: Output,
    pub(crate) closed: Closed,
}

/// Marks the session as ended and wakes the GUI to notice.
pub(crate) fn finish(closed: &Closed, out: &Output, ending: Ending) {
    closed.set(ending);
    (out.waker)();
}

impl Pipe {
    pub(crate) fn new(waker: Waker) -> (Pipe, TaskEnd) {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (out_tx, out_rx) = std_mpsc::channel();
        let closed = Closed::default();
        let pipe = Pipe {
            cmds: cmd_tx,
            unsent: Arc::default(),
            output: out_rx,
            pending: Vec::new(),
            pending_pos: 0,
            closed: closed.clone(),
        };
        let end = TaskEnd {
            cmds: cmd_rx,
            out: Output {
                tx: out_tx,
                waker,
                debug: false,
                typed: Arc::default(),
            },
            closed,
        };
        (pipe, end)
    }

    pub(crate) fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
        if self.pending_pos >= self.pending.len() {
            match self.output.try_recv() {
                Ok(chunk) => {
                    self.pending = chunk;
                    self.pending_pos = 0;
                }
                Err(_) => return Ok(0),
            }
        }
        let rest = &self.pending[self.pending_pos..];
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        self.pending_pos += n;
        Ok(n)
    }

    pub(crate) fn send(&self, cmd: Cmd) -> Result<(), TransportError> {
        self.cmds.send(cmd).map_err(|_| TransportError::Closed)
    }

    /// Hands `data` to the task to send, counted as unsent until it is.
    pub(crate) fn send_data(&self, data: &[u8]) -> Result<(), TransportError> {
        self.unsent.fetch_add(data.len(), Ordering::AcqRel);
        let owed = Unsent(self.unsent.clone(), data.len());
        self.send(Cmd::Data(data.to_vec(), Instant::now(), owed))
    }

    /// Bytes written and not yet gone out.
    pub(crate) fn unsent(&self) -> usize {
        self.unsent.load(Ordering::Acquire)
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.is_closed()
    }

    pub(crate) fn ending(&self) -> Option<Ending> {
        self.closed.ending()
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.cmds.send(Cmd::Close);
    }
}
