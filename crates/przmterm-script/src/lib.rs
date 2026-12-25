//! Rhai scripts that drive a session: send text, wait for prompts, read
//! output, ask the user. A script runs on a thread of its own; the
//! application feeds it the session's output as plain text and carries out
//! what it asks ([`Request`]).
//!
//! ```rhai
//! session.send("terminal length 0\r");
//! if session.wait_for("#", 10) {
//!     let version = session.read_until("#");
//!     log("got " + version.len() + " characters");
//! }
//! ```

use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rhai::{Array, Dynamic, Engine, EvalAltResult, Position, Scope};

/// Output kept while nothing waits for it.
const KEEP: usize = 64 * 1024;
/// File extension of scripts.
pub const EXTENSION: &str = "rhai";

/// What a script asks the application to do.
#[derive(Debug)]
pub enum Request {
    /// Type this into the session.
    Send(String),
    /// Show this line in the terminal (not sent).
    Log(String),
    /// A test run ([`Script::rehearse`]) passed by something that would wait
    /// for the device: what it would have waited for.
    Note(String),
    /// Ask the user; the answer goes back on `reply` (`None` = cancelled).
    Prompt {
        question: String,
        secret: bool,
        reply: Sender<Option<String>>,
    },
    /// The script ended.
    Done(Outcome),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    Cancelled,
    Failed(String),
}

/// Facts about the session, readable from the script.
#[derive(Debug, Clone, Default)]
pub struct SessionInfo {
    pub name: String,
    pub host: String,
    pub username: String,
}

#[derive(Default)]
struct Inbox {
    /// Output not consumed by a wait yet.
    text: String,
    /// The session ended: waits give up.
    closed: bool,
    cancelled: bool,
}

struct Shared {
    inbox: Mutex<Inbox>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(|e| e.into_inner())
    }
}

type Waker = Arc<dyn Fn() + Send + Sync>;
type R<T> = Result<T, Box<EvalAltResult>>;

/// The `session` object scripts see.
#[derive(Clone)]
struct Api {
    shared: Arc<Shared>,
    requests: Sender<Request>,
    waker: Waker,
    info: SessionInfo,
    /// A test run: nothing waits for a device (see [`Script::rehearse`]).
    rehearsal: bool,
    /// Requests made, counted in a test run.
    steps: Arc<std::sync::atomic::AtomicUsize>,
}

/// A test run stops after this many requests: the script seems to go on
/// forever (as one that watches until stopped does).
const REHEARSAL_STEPS: usize = 1000;
/// And after this many operations without any (a loop that only counts).
const REHEARSAL_OPERATIONS: u64 = 5_000_000;
const FOREVER: &str = "the test stopped here: the script seems to go on forever";

const CANCELLED: &str = "the script was stopped";

fn stop() -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorTerminated(
        Dynamic::from(CANCELLED),
        Position::NONE,
    ))
}

fn error(text: impl Into<String>) -> Box<EvalAltResult> {
    Box::new(EvalAltResult::ErrorRuntime(
        Dynamic::from(text.into()),
        Position::NONE,
    ))
}

enum Found {
    /// Which text, and the output before it.
    Match(usize, String),
    TimedOut,
    Closed,
}

impl Api {
    fn ask(&self, request: Request) -> Result<(), Box<EvalAltResult>> {
        if self.shared.lock().cancelled {
            return Err(stop());
        }
        if self.rehearsal
            && self
                .steps
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                >= REHEARSAL_STEPS
        {
            return Err(error(FOREVER));
        }
        self.requests.send(request).map_err(|_| stop())?;
        (self.waker)();
        Ok(())
    }

    /// Waits until one of `needles` shows up in the output, consuming the
    /// output up to the end of the earliest match.
    fn wait(
        &self,
        needles: &[String],
        timeout: Option<Duration>,
    ) -> Result<Found, Box<EvalAltResult>> {
        if needles.iter().all(|n| n.is_empty()) {
            return Err(error("wait_for needs some text to wait for"));
        }
        if self.rehearsal {
            // No device: what it waits for is taken as seen (the first of
            // several), with nothing before it.
            let what = match needles {
                [one] => format!("waits for {one:?}"),
                _ => format!(
                    "waits for one of {}",
                    needles
                        .iter()
                        .map(|n| format!("{n:?}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            self.ask(Request::Note(format!("{what} — taken as seen")))?;
            return Ok(Found::Match(0, String::new()));
        }
        let deadline = timeout.map(|t| Instant::now() + t);
        let mut inbox = self.shared.lock();
        loop {
            if inbox.cancelled {
                return Err(stop());
            }
            let best = needles
                .iter()
                .enumerate()
                .filter(|(_, n)| !n.is_empty())
                .filter_map(|(i, n)| inbox.text.find(n.as_str()).map(|at| (at, i, n.len())))
                .min_by_key(|&(at, i, _)| (at, i));
            if let Some((at, i, len)) = best {
                let before = inbox.text[..at].to_string();
                inbox.text.drain(..at + len);
                return Ok(Found::Match(i, before));
            }
            if inbox.closed {
                return Ok(Found::Closed);
            }
            let wait = match deadline {
                Some(d) => match d.checked_duration_since(Instant::now()) {
                    Some(left) if !left.is_zero() => left,
                    _ => return Ok(Found::TimedOut),
                },
                None => Duration::from_secs(3600),
            };
            inbox = self
                .shared
                .changed
                .wait_timeout(inbox, wait)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn prompt(&self, question: &str, secret: bool) -> Result<String, Box<EvalAltResult>> {
        let (reply, answer) = mpsc::channel();
        self.ask(Request::Prompt {
            question: question.to_string(),
            secret,
            reply,
        })?;
        loop {
            match answer.recv_timeout(Duration::from_millis(200)) {
                Ok(Some(text)) => return Ok(text),
                Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => return Err(stop()),
                Err(mpsc::RecvTimeoutError::Timeout) if self.shared.lock().cancelled => {
                    return Err(stop());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn sleep(&self, ms: i64) -> Result<(), Box<EvalAltResult>> {
        if self.rehearsal {
            let seconds = ms.max(0) as f64 / 1000.0;
            return self.ask(Request::Note(format!("pauses {seconds} s")));
        }
        let deadline = Instant::now() + Duration::from_millis(ms.max(0) as u64);
        let mut inbox = self.shared.lock();
        loop {
            if inbox.cancelled {
                return Err(stop());
            }
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(());
            };
            if left.is_zero() {
                return Ok(());
            }
            inbox = self
                .shared
                .changed
                .wait_timeout(inbox, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
}

fn seconds(timeout: f64) -> Option<Duration> {
    (timeout > 0.0).then(|| Duration::from_secs_f64(timeout))
}

fn strings(list: &Array) -> Result<Vec<String>, Box<EvalAltResult>> {
    list.iter()
        .map(|v| {
            v.clone()
                .into_string()
                .map_err(|t| error(format!("wait_for: expected text, got {t}")))
        })
        .collect()
}

/// The most a script's text may hold, in bytes: far more than a command's
/// output, too little to take the computer's memory.
const MAX_STRING: usize = 64 * 1024 * 1024;
/// The most items in a script's array.
const MAX_ARRAY: usize = 1_000_000;
/// The most entries in a script's map (fewer in tests, which run slowly
/// unoptimised).
const MAX_MAP: usize = if cfg!(test) { 5_000 } else { 100_000 };

fn engine(api: &Api) -> Engine {
    let mut engine = Engine::new();
    // A script (or an assistant, through `przm mcp`) cannot grow a value
    // until PrzmTerm runs out of memory.
    engine
        .set_max_string_size(MAX_STRING)
        .set_max_array_size(MAX_ARRAY)
        .set_max_map_size(MAX_MAP);
    // How deep functions call each other is left to Rhai: 64 levels in a
    // release build, 8 in a debug one, whose larger frames would overflow
    // a thread's stack sooner (Windows' first).
    if api.rehearsal {
        engine.set_max_operations(REHEARSAL_OPERATIONS);
    }
    engine
        .register_type_with_name::<Api>("Session")
        .register_get("name", |s: &mut Api| s.info.name.clone())
        .register_get("host", |s: &mut Api| s.info.host.clone())
        .register_get("username", |s: &mut Api| s.info.username.clone())
        .register_fn("send", |s: &mut Api, text: &str| {
            s.ask(Request::Send(text.to_string()))
        })
        // wait_for(text) → true when seen, false when the session closed;
        // with a timeout in seconds also false when it ran out.
        .register_fn("wait_for", |s: &mut Api, text: &str| -> R<bool> {
            Ok(matches!(
                s.wait(&[text.to_string()], None)?,
                Found::Match(..)
            ))
        })
        .register_fn(
            "wait_for",
            |s: &mut Api, text: &str, timeout: i64| -> R<bool> {
                Ok(matches!(
                    s.wait(&[text.to_string()], seconds(timeout as f64))?,
                    Found::Match(..)
                ))
            },
        )
        .register_fn(
            "wait_for",
            |s: &mut Api, text: &str, timeout: f64| -> R<bool> {
                Ok(matches!(
                    s.wait(&[text.to_string()], seconds(timeout))?,
                    Found::Match(..)
                ))
            },
        )
        // wait_for([a, b, …]) → the index of the text seen first, -1 if none.
        .register_fn("wait_for", |s: &mut Api, list: Array| -> R<i64> {
            Ok(match s.wait(&strings(&list)?, None)? {
                Found::Match(i, _) => i as i64,
                _ => -1,
            })
        })
        .register_fn(
            "wait_for",
            |s: &mut Api, list: Array, timeout: i64| -> R<i64> {
                Ok(match s.wait(&strings(&list)?, seconds(timeout as f64))? {
                    Found::Match(i, _) => i as i64,
                    _ => -1,
                })
            },
        )
        .register_fn(
            "wait_for",
            |s: &mut Api, list: Array, timeout: f64| -> R<i64> {
                Ok(match s.wait(&strings(&list)?, seconds(timeout))? {
                    Found::Match(i, _) => i as i64,
                    _ => -1,
                })
            },
        )
        // read_until(text) → the output before `text`; an error if the
        // session closes or the timeout runs out first.
        .register_fn("read_until", |s: &mut Api, text: &str| {
            read_until(s, text, None)
        })
        .register_fn("read_until", |s: &mut Api, text: &str, timeout: i64| {
            read_until(s, text, seconds(timeout as f64))
        })
        .register_fn("read_until", |s: &mut Api, text: &str, timeout: f64| {
            read_until(s, text, seconds(timeout))
        });

    let a = api.clone();
    engine.register_fn("log", move |text: &str| {
        a.ask(Request::Log(text.to_string()))
    });
    let a = api.clone();
    engine.register_fn("sleep", move |ms: i64| a.sleep(ms));
    let a = api.clone();
    engine.register_fn("prompt", move |question: &str| a.prompt(question, false));
    let a = api.clone();
    engine.register_fn("prompt_secret", move |question: &str| {
        a.prompt(question, true)
    });
    let a = api.clone();
    engine.on_print(move |text| {
        let _ = a.ask(Request::Log(text.to_string()));
    });
    let a = api.clone();
    engine.on_debug(move |text, _, pos| {
        let _ = a.ask(Request::Log(format!("debug {pos}: {text}")));
    });
    let shared = api.shared.clone();
    engine.on_progress(move |_| shared.lock().cancelled.then(|| Dynamic::from(CANCELLED)));
    engine
}

fn read_until(
    s: &Api,
    text: &str,
    timeout: Option<Duration>,
) -> Result<String, Box<EvalAltResult>> {
    if s.rehearsal {
        s.ask(Request::Note(format!(
            "reads the output up to {text:?} — nothing in a test"
        )))?;
        return Ok(String::new());
    }
    match s.wait(&[text.to_string()], timeout)? {
        Found::Match(_, before) => Ok(before),
        Found::TimedOut => Err(error(format!("timed out waiting for {text:?}"))),
        Found::Closed => Err(error(format!("the session closed before {text:?}"))),
    }
}

/// A running script.
pub struct Script {
    pub name: String,
    shared: Arc<Shared>,
    requests: Receiver<Request>,
    thread: Option<JoinHandle<()>>,
    done: bool,
}

impl Script {
    /// Runs the script in the file `path`.
    pub fn run_file(path: &Path, info: SessionInfo, waker: Waker) -> Script {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "script".into());
        match std::fs::read_to_string(path) {
            Ok(source) => Script::run(name, source, info, waker),
            Err(e) => {
                let (tx, rx) = mpsc::channel();
                let _ = tx.send(Request::Done(Outcome::Failed(format!(
                    "cannot read the script: {e}"
                ))));
                Script {
                    name,
                    shared: Arc::new(Shared {
                        inbox: Mutex::new(Inbox::default()),
                        changed: Condvar::new(),
                    }),
                    requests: rx,
                    thread: None,
                    done: false,
                }
            }
        }
    }

    /// Runs `source`.
    pub fn run(name: String, source: String, info: SessionInfo, waker: Waker) -> Script {
        Script::start(name, source, info, waker, false)
    }

    /// Tries `source` out with no device: it asks its questions and its
    /// sends and logs come as usual, but what it waits for is taken as seen
    /// at once ([`Request::Note`] says what), what it reads is empty and its
    /// pauses take no time. It stops after a while if it seems to go on
    /// forever.
    pub fn rehearse(name: String, source: String, info: SessionInfo, waker: Waker) -> Script {
        Script::start(name, source, info, waker, true)
    }

    fn start(
        name: String,
        source: String,
        info: SessionInfo,
        waker: Waker,
        rehearsal: bool,
    ) -> Script {
        let shared = Arc::new(Shared {
            inbox: Mutex::new(Inbox::default()),
            changed: Condvar::new(),
        });
        let (tx, rx) = mpsc::channel();
        let api = Api {
            shared: shared.clone(),
            requests: tx.clone(),
            waker: waker.clone(),
            info,
            rehearsal,
            steps: Arc::default(),
        };
        let thread = std::thread::Builder::new()
            .name(format!("script {name}"))
            .spawn(move || {
                let engine = engine(&api);
                let mut scope = Scope::new();
                scope.push_constant("session", api.clone());
                let outcome = match engine.run_with_scope(&mut scope, &source) {
                    Ok(()) => Outcome::Finished,
                    Err(e) if matches!(*e, EvalAltResult::ErrorTerminated(..)) => {
                        Outcome::Cancelled
                    }
                    Err(e) if matches!(*e, EvalAltResult::ErrorTooManyOperations(..)) => {
                        Outcome::Failed(FOREVER.into())
                    }
                    Err(e) => Outcome::Failed(e.to_string()),
                };
                let _ = tx.send(Request::Done(outcome));
                waker();
            })
            .ok();
        Script {
            name,
            shared,
            requests: rx,
            thread,
            done: false,
        }
    }

    /// Output of the session, as plain text.
    pub fn feed(&self, text: &str) {
        if text.is_empty() {
            return;
        }
        let mut inbox = self.shared.lock();
        inbox.text.push_str(text);
        if inbox.text.len() > KEEP {
            let mut cut = inbox.text.len() - KEEP / 2;
            while !inbox.text.is_char_boundary(cut) {
                cut += 1;
            }
            inbox.text.drain(..cut);
        }
        drop(inbox);
        self.shared.changed.notify_all();
    }

    /// The session ended: waiting stops.
    pub fn session_closed(&self) {
        self.shared.lock().closed = true;
        self.shared.changed.notify_all();
    }

    pub fn cancel(&self) {
        self.shared.lock().cancelled = true;
        self.shared.changed.notify_all();
    }

    /// What the script asked since the last call. After
    /// [`Request::Done`] the script has ended.
    pub fn poll(&mut self) -> Vec<Request> {
        let requests: Vec<Request> = self.requests.try_iter().collect();
        if requests.iter().any(|r| matches!(r, Request::Done(_))) {
            self.done = true;
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
        requests
    }

    pub fn is_done(&self) -> bool {
        self.done
    }
}

impl Drop for Script {
    fn drop(&mut self) {
        // The thread ends at its next step; it is not waited for.
        self.cancel();
    }
}

/// A sample script shipped with the app.
pub struct Example {
    /// File name without `.rhai`.
    pub name: &'static str,
    /// One line on what it does.
    pub about: &'static str,
    pub source: &'static str,
}

/// A prompt for an AI chat (any assistant) that writes PrzmTerm scripts:
/// the API, the rules of Rhai that assistants get wrong, two examples, and
/// a last line for the user to replace with the task. Shown in the script
/// guide, to copy.
pub const AI_PROMPT: &str = include_str!("ai-prompt.md");

/// What the user replaces in [`AI_PROMPT`].
pub const AI_PROMPT_TASK: &str = "[DESCRIBE WHAT YOU WANT THE SCRIPT TO DO]";

/// The samples in `examples/scripts`.
pub const EXAMPLES: [Example; 6] = [
    Example {
        name: "linux-health",
        about: "Linux: uptime, disk and memory, with a summary line",
        source: include_str!("../../../examples/scripts/linux-health.rhai"),
    },
    Example {
        name: "ask-and-run",
        about: "Any device: asks for commands separated by ; and runs them",
        source: include_str!("../../../examples/scripts/ask-and-run.rhai"),
    },
    Example {
        name: "ping-watch",
        about: "Linux/macOS: logs when a host goes up or down, until stopped",
        source: include_str!("../../../examples/scripts/ping-watch.rhai"),
    },
    Example {
        name: "cisco-show",
        about: "Cisco: enable if needed, paging off, show commands",
        source: include_str!("../../../examples/scripts/cisco-show.rhai"),
    },
    Example {
        name: "huawei-show",
        about: "Huawei VRP: paging off and display commands",
        source: include_str!("../../../examples/scripts/huawei-show.rhai"),
    },
    Example {
        name: "logon-generic",
        about: "Logon script: answers the user name and password prompts",
        source: include_str!("../../../examples/scripts/logon-generic.rhai"),
    },
];

/// A syntax error in a script, and its line (from 1) when known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    pub line: Option<usize>,
}

/// The first syntax error in `source`, if any.
pub fn problem(source: &str) -> Option<Problem> {
    let e = Engine::new().compile(source).err()?;
    Some(Problem {
        message: e.0.to_string(),
        line: e.1.line(),
    })
}

/// Checks a script for syntax errors without running it.
pub fn check(source: &str) -> Result<(), String> {
    Engine::new()
        .compile(source)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(source: &str) -> Script {
        Script::run(
            "test".into(),
            source.into(),
            SessionInfo {
                name: "core-sw".into(),
                host: "10.0.0.1".into(),
                username: "ops".into(),
            },
            Arc::new(|| {}),
        )
    }

    /// Collects requests until the script ends, answering prompts and
    /// feeding `output` whenever it sends something.
    fn drive(
        script: &mut Script,
        mut on_send: impl FnMut(&str, &Script),
    ) -> (Vec<String>, Outcome) {
        let mut log = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            for r in script.poll() {
                match r {
                    Request::Send(t) => {
                        log.push(format!("send {t}"));
                        on_send(&t, script);
                    }
                    Request::Log(t) => log.push(format!("log {t}")),
                    Request::Note(t) => log.push(format!("note {t}")),
                    Request::Prompt {
                        question,
                        secret,
                        reply,
                    } => {
                        log.push(format!("prompt {question} {secret}"));
                        let _ = reply.send(Some("answer".into()));
                    }
                    Request::Done(o) => return (log, o),
                }
            }
            assert!(Instant::now() < deadline, "script did not end: {log:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn rehearse(source: &str) -> Script {
        Script::rehearse(
            "test".into(),
            source.into(),
            SessionInfo {
                name: "olt-1".into(),
                host: "192.0.2.1".into(),
                username: "ops".into(),
            },
            Arc::new(|| {}),
        )
    }

    #[test]
    fn a_test_run_waits_for_nothing() {
        let mut s = rehearse(
            r##"
            let ont = prompt("ONT");
            session.send("show ont " + ont + "\r");
            if session.wait_for("#", 60) { log("on " + session.name); }
            let which = session.wait_for(["denied", "#"]);
            let text = session.read_until("#");
            sleep(60000);
            log("which " + which + ", read '" + text + "'");
            "##,
        );
        let started = Instant::now();
        let (log, outcome) = drive(&mut s, |_, _| {});
        assert_eq!(outcome, Outcome::Finished, "{log:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            log,
            [
                "prompt ONT false",
                "send show ont answer\r",
                "note waits for \"#\" — taken as seen",
                "log on olt-1",
                "note waits for one of \"denied\", \"#\" — taken as seen",
                "note reads the output up to \"#\" — nothing in a test",
                "note pauses 60 s",
                "log which 0, read ''",
            ]
        );
    }

    #[test]
    fn a_test_run_of_a_script_that_never_ends_stops() {
        for source in [
            r##"loop { session.send("ping\r"); session.wait_for("#"); }"##,
            "let n = 0; loop { n += 1; }",
        ] {
            let mut s = rehearse(source);
            let (_, outcome) = drive(&mut s, |_, _| {});
            match outcome {
                Outcome::Failed(e) => assert!(e.contains("forever"), "{e}"),
                o => panic!("{o:?}"),
            }
        }
    }

    #[test]
    fn problems_have_their_line() {
        assert_eq!(problem("let a = 1;\nlog(a);"), None);
        let p = problem("let a = 1;\nlet b = ;\n").unwrap();
        assert_eq!(p.line, Some(2));
        assert!(!p.message.is_empty());
    }

    #[test]
    fn sends_waits_and_reads_like_a_login() {
        let mut s = start(
            r##"
            if !session.wait_for("Username:", 5) { throw "no prompt"; }
            session.send(session.username + "\r");
            session.wait_for("Password:");
            let pw = prompt_secret("Password for " + session.name);
            session.send(pw + "\r");
            let which = session.wait_for(["denied", "#"], 5);
            if which == 1 {
                session.send("show version\r");
                let v = session.read_until("#", 5);
                v.trim();
                print("version: " + v);
            }
            "##,
        );
        s.feed("\x07Username: ");
        let (log, outcome) = drive(&mut s, |sent, s| match sent {
            "ops\r" => s.feed("Password: "),
            "answer\r" => s.feed("\r\nrouter#"),
            "show version\r" => {
                s.feed("show version\r\nIOS 15.2\r");
                s.feed("\nrouter#");
            }
            _ => {}
        });
        assert_eq!(outcome, Outcome::Finished, "{log:?}");
        assert_eq!(
            log,
            [
                "send ops\r",
                "prompt Password for core-sw true",
                "send answer\r",
                "send show version\r",
                "log version: show version\r\nIOS 15.2\r\nrouter",
            ]
        );
    }

    #[test]
    fn values_cannot_take_all_the_memory() {
        for source in [
            r#"let s = "x"; loop { s += s; }"#,
            "let a = [1]; loop { a += a; }",
            "let m = #{}; let n = 0; loop { let x = #{}; x[`k${n}`] = n; m += x; n += 1; }",
            "fn f(n) { f(n + 1) } f(0);",
        ] {
            let mut s = start(source);
            let (_, outcome) = drive(&mut s, |_, _| {});
            assert!(
                matches!(outcome, Outcome::Failed(_)),
                "{source}: {outcome:?}"
            );
        }
    }

    #[test]
    fn timeouts_closed_sessions_and_errors() {
        let mut s = start(
            r##"print(session.wait_for("never", 0.05)); print(session.wait_for(["a", "b"], 1));"##,
        );
        s.session_closed();
        let (log, outcome) = drive(&mut s, |_, _| {});
        assert_eq!(outcome, Outcome::Finished);
        assert_eq!(log, ["log false", "log -1"]);

        let mut s = start(r##"session.read_until("#", 0.05);"##);
        let (_, outcome) = drive(&mut s, |_, _| {});
        match outcome {
            Outcome::Failed(e) => assert!(e.contains("timed out"), "{e}"),
            o => panic!("{o:?}"),
        }

        let mut s = start("let x = ;");
        let (_, outcome) = drive(&mut s, |_, _| {});
        assert!(matches!(outcome, Outcome::Failed(_)));
        assert!(check("let x = ;").is_err());
        assert!(check("let x = 1;").is_ok());
    }

    #[test]
    fn stopping_ends_waits_sleeps_and_loops() {
        for source in [
            r##"session.wait_for("never");"##,
            "sleep(60000);",
            "loop { }",
        ] {
            let mut s = start(source);
            std::thread::sleep(Duration::from_millis(30));
            s.cancel();
            let (_, outcome) = drive(&mut s, |_, _| {});
            assert_eq!(outcome, Outcome::Cancelled, "{source}");
        }
    }

    #[test]
    fn output_before_the_wait_is_not_lost_and_is_consumed_once() {
        let mut s = start(
            r##"
            session.wait_for("$");
            session.wait_for("$");
            print("two prompts");
            "##,
        );
        s.feed("a$ b$");
        let (log, outcome) = drive(&mut s, |_, _| {});
        assert_eq!(outcome, Outcome::Finished);
        assert_eq!(log, ["log two prompts"]);
    }

    #[test]
    fn functions_get_the_session_as_a_parameter() {
        let mut s = start(
            r##"
            fn run(s, command) { s.send(command + "\r"); }
            run(session, "show clock");
            "##,
        );
        let (log, outcome) = drive(&mut s, |_, _| {});
        assert_eq!(outcome, Outcome::Finished, "{log:?}");
        assert_eq!(log, ["send show clock\r"]);
    }

    #[test]
    fn the_examples_compile() {
        for e in &EXAMPLES {
            assert_eq!(check(e.source), Ok(()), "{}", e.name);
        }
    }

    #[test]
    fn a_missing_file_is_reported() {
        let mut s = Script::run_file(
            Path::new("/nonexistent/x.rhai"),
            SessionInfo::default(),
            Arc::new(|| {}),
        );
        let (_, outcome) = drive(&mut s, |_, _| {});
        match outcome {
            Outcome::Failed(e) => assert!(e.contains("cannot read"), "{e}"),
            o => panic!("{o:?}"),
        }
    }

    /// Everything scripts can call: the names registered here, and Rhai's
    /// `print` and `debug`.
    fn api_names() -> Vec<&'static str> {
        let source = include_str!("lib.rs");
        let mut names: Vec<&str> = Vec::new();
        for call in ["register_fn(", "register_get("] {
            for piece in source.split(call).skip(1) {
                let piece = piece.trim_start();
                if let Some(rest) = piece.strip_prefix('"')
                    && let Some(end) = rest.find('"')
                    && rest[..end]
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                {
                    names.push(&rest[..end]);
                }
            }
        }
        names.extend(["print", "debug"]);
        names.sort_unstable();
        names.dedup();
        assert!(names.len() > 8, "{names:?}");
        names
    }

    /// The ```rhai blocks of a Markdown text.
    fn rhai_blocks(text: &str) -> Vec<String> {
        let mut blocks = Vec::new();
        let mut lines = text.lines();
        while let Some(line) = lines.next() {
            if line.trim() == "```rhai" {
                blocks.push(
                    lines
                        .by_ref()
                        .take_while(|l| l.trim() != "```")
                        .map(|l| format!("{l}\n"))
                        .collect(),
                );
            }
        }
        blocks
    }

    /// The AI prompt names everything scripts can call, its examples run,
    /// and it ends with the task to fill in.
    #[test]
    fn the_ai_prompt_covers_the_api_and_its_examples_run() {
        for name in api_names() {
            assert!(
                AI_PROMPT.contains(&format!("{name}("))
                    || AI_PROMPT.contains(&format!("session.{name}`")),
                "{name} is not in the AI prompt"
            );
        }
        let blocks = rhai_blocks(AI_PROMPT);
        assert_eq!(blocks.len(), 2);
        for code in blocks {
            assert_eq!(check(&code), Ok(()), "{code}");
            let mut s = rehearse(&code);
            let (log, outcome) = drive(&mut s, |_, _| {});
            assert_eq!(outcome, Outcome::Finished, "{code}\n{log:?}");
        }
        assert!(AI_PROMPT.trim_end().ends_with(AI_PROMPT_TASK));
    }

    /// docs/SCRIPTING.md names everything scripts can call, and every
    /// example script is listed there.
    #[test]
    fn the_reference_covers_the_api_and_the_examples() {
        let doc = include_str!("../../../docs/SCRIPTING.md");
        for name in api_names() {
            assert!(
                doc.contains(&format!("{name}(")) || doc.contains(&format!("session.{name}`")),
                "{name} is not in docs/SCRIPTING.md"
            );
        }
        for example in &EXAMPLES {
            assert!(
                doc.contains(&format!("| `{}` |", example.name)),
                "{} is not listed",
                example.name
            );
        }
        // The examples in the reference compile.
        let blocks = rhai_blocks(doc);
        for code in &blocks {
            assert_eq!(check(code), Ok(()), "{code}");
        }
        assert!(blocks.len() >= 7, "{}", blocks.len());
    }
}
