//! The PrzmTerm shell: the tab PrzmTerm opens with. It connects to saved
//! sessions (`ssh <name>`, with Tab completing the name) and to hosts that
//! are not saved (`ssh user@host`), like the Quick connect bar, and adds,
//! deletes and exports saved sessions (`add`, `delete`, `export`: lines
//! that `export` prints in one PrzmTerm are pasted into another). It is not
//! a system shell: it only knows its own commands.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

use przmterm_session::Session;
use przmterm_session::commands::{
    AddSpec, VaultMiss, add_session, clean_folder, count_inside, export_line, quote, split_args,
    subfolders, vault_entry,
};
use przmterm_transport::{Protocol, Size, Transport, TransportError};

const PROMPT: &str = "\x1b[1;36mprzmterm\x1b[0m \x1b[1;34m~>\x1b[0m ";

/// The commands, for `help` and Tab.
const COMMANDS: [&str; 13] = [
    "ssh", "telnet", "open", "sessions", "add", "delete", "export", "help", "clear", "colors",
    "styles", "size", "version",
];

/// A saved session as the shell knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Folders and name: `Lab/Core/router-lab`.
    pub label: String,
    pub protocol: Protocol,
    /// Where it connects, e.g. `admin@10.0.0.1:22`.
    pub target: String,
    /// Its settings file.
    pub path: PathBuf,
    pub description: Option<String>,
    /// The `add` line that makes it again (`export`); `None` for what
    /// `add` cannot make (a local shell).
    pub export: Option<String>,
}

impl Entry {
    pub fn of(session: &Session) -> Self {
        let mut label = session.folder.join("/");
        if !label.is_empty() {
            label.push('/');
        }
        label.push_str(&session.name);
        Self {
            name: session.name.clone(),
            label,
            protocol: session.protocol,
            target: session.display_target(),
            path: session.path.clone(),
            description: session.description.clone(),
            export: export_line(session),
        }
    }
}

/// The settings folder, where `add` and `delete` work; set at start.
static CONFIG_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

pub fn set_config_dir(dir: Option<PathBuf>) {
    if let Ok(mut slot) = CONFIG_DIR.write() {
        *slot = dir;
    }
}

fn config_dir() -> Option<PathBuf> {
    CONFIG_DIR.read().ok().and_then(|d| d.clone())
}

/// The vault's entry names while it is open (`None` while locked), for
/// `add -c`; set by the app.
static VAULT_NAMES: RwLock<Option<Vec<String>>> = RwLock::new(None);

pub fn set_vault_names(names: Option<Vec<String>>) {
    if let Ok(mut slot) = VAULT_NAMES.write() {
        *slot = names;
    }
}

fn vault_names() -> Option<Vec<String>> {
    VAULT_NAMES.read().ok().and_then(|n| n.clone())
}

/// The saved sessions every PrzmTerm shell sees; set when they load.
static CATALOG: RwLock<Vec<Entry>> = RwLock::new(Vec::new());

pub fn set_catalog(entries: Vec<Entry>) {
    if let Ok(mut catalog) = CATALOG.write() {
        *catalog = entries;
    }
}

fn catalog() -> Vec<Entry> {
    CATALOG.read().map(|c| c.clone()).unwrap_or_default()
}

/// What the shell asks the application to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    /// Open the saved session with this label (see [`Entry::label`]).
    Open(String),
    /// Connect to a host that is not saved: a quick-connect string
    /// ([`Session::quick_connect`]), checked; the app adds the global
    /// settings.
    Connect(String),
    /// Sessions were added or deleted: read them again.
    Reload,
    /// `add -c` named an entry it could not check: ask to unlock the vault.
    UnlockVault,
}

pub type Requests = Arc<Mutex<Vec<Request>>>;

pub struct Launcher {
    out: VecDeque<u8>,
    line: String,
    /// Where the cursor is in the line, in characters; none: at its end.
    cursor: Option<usize>,
    /// The start of a UTF-8 character typed in pieces.
    pending: Vec<u8>,
    size: Size,
    /// An escape sequence being read (arrow keys…).
    escape: Option<Vec<u8>>,
    history: Vec<String>,
    /// The history line shown, while going through it.
    browsing: Option<usize>,
    /// What was typed before going through the history.
    draft: String,
    closed: bool,
    requests: Requests,
    /// What `delete` asked about: the next line answers.
    confirm_delete: Option<Deletion>,
}

impl Launcher {
    pub fn new(requests: Requests) -> Self {
        let mut shell = Self {
            out: VecDeque::new(),
            line: String::new(),
            cursor: None,
            pending: Vec::new(),
            size: Size::default(),
            escape: None,
            history: Vec::new(),
            browsing: None,
            draft: String::new(),
            closed: false,
            requests,
            confirm_delete: None,
        };
        shell.emit(&format!(
            "\x1b[1mPrzmTerm {}\x1b[0m\r\n\
             Type \x1b[33mssh\x1b[0m and a session name to connect (\x1b[33mTab\x1b[0m \
             completes it), or \x1b[33mssh user@host\x1b[0m for a host that is not saved. \
             \x1b[33mhelp\x1b[0m lists the commands.\r\n\r\n{PROMPT}",
            przmterm_core::VERSION
        ));
        shell
    }

    fn emit(&mut self, s: &str) {
        self.out.extend(s.as_bytes());
    }

    fn error(&mut self, s: &str) {
        self.emit(&format!("\x1b[31m{s}\x1b[0m\r\n"));
    }

    fn request(&mut self, request: Request) {
        if let Ok(mut list) = self.requests.lock() {
            list.push(request);
        }
    }

    /// Shows the prompt and the line again (after it changed), the cursor
    /// back where it was.
    fn redraw(&mut self) {
        let line = self.line.clone();
        self.emit(&format!("\r\x1b[K{PROMPT}{line}"));
        let back = self.chars() - self.at();
        if back > 0 {
            self.emit(&format!("\x1b[{back}D"));
        }
    }

    /// The line's length, in characters.
    fn chars(&self) -> usize {
        self.line.chars().count()
    }

    /// Where the cursor is, in characters.
    fn at(&self) -> usize {
        self.cursor.unwrap_or_else(|| self.chars())
    }

    /// The byte offset of character `n` of the line.
    fn byte_at(&self, n: usize) -> usize {
        self.line
            .char_indices()
            .nth(n)
            .map_or(self.line.len(), |(i, _)| i)
    }

    /// Moves the cursor to character `n` (the end: none).
    fn move_to(&mut self, n: usize) {
        let n = n.min(self.chars());
        let from = self.at();
        self.cursor = (n < self.chars()).then_some(n);
        match n.cmp(&from) {
            std::cmp::Ordering::Less => self.emit(&format!("\x1b[{}D", from - n)),
            std::cmp::Ordering::Greater => self.emit(&format!("\x1b[{}C", n - from)),
            std::cmp::Ordering::Equal => {}
        }
    }

    /// Types `s` where the cursor is.
    fn insert(&mut self, s: &str) {
        match self.cursor {
            None => {
                self.line.push_str(s);
                self.emit(s);
            }
            Some(n) => {
                let at = self.byte_at(n);
                self.line.insert_str(at, s);
                self.cursor = Some(n + s.chars().count());
                self.redraw();
            }
        }
    }

    /// Deletes the character before the cursor (Backspace) or under it
    /// (Delete).
    fn delete_char(&mut self, before: bool) {
        let n = self.at();
        let gone = if before { n.checked_sub(1) } else { Some(n) };
        let Some(gone) = gone.filter(|g| *g < self.chars()) else {
            return;
        };
        let at = self.byte_at(gone);
        self.line.remove(at);
        if self.cursor.is_none() && before {
            self.emit("\x08 \x08");
            return;
        }
        self.cursor = (gone < self.chars()).then_some(gone);
        self.redraw();
    }

    fn run(&mut self, cmd: &str) {
        // A comment (`export` starts with one).
        if cmd.trim_start().starts_with('#') {
            return;
        }
        let words: Vec<&str> = cmd.split_whitespace().collect();
        let Some((&first, args)) = words.split_first() else {
            return;
        };
        // All after the command, as typed: session names can have spaces.
        let rest = unquote(cmd.trim_start()[first.len()..].trim());
        match first {
            "help" | "?" => self.emit(
                "  ssh <session>            open a saved session (Tab completes the name)\r\n  \
                 ssh [user@]host[:port]   connect to a host that is not saved\r\n  \
                 \x20                        (-p port, -l user, -v shows the login steps)\r\n  \
                 telnet host [port]       connect with Telnet\r\n  \
                 open <session>           open a saved session of any kind (serial too)\r\n  \
                 sessions [text]          list the saved sessions, or those matching text\r\n  \
                 add <name> <target> ...  save a session (add with no more says how)\r\n  \
                 delete <session>         delete a saved session, after asking\r\n  \
                 delete -f <folder>       delete a folder and what is in it, after asking\r\n  \
                 export [text]            print add lines for the saved sessions, to\r\n  \
                 \x20                        paste into another PrzmTerm\r\n  \
                 clear                    clear the screen (also Ctrl+L)\r\n\
                 \r\n  \
                 Terminal checks: colors, styles, size, version\r\n",
            ),
            "add" | "new" => self.add(cmd.trim_start()[first.len()..].trim()),
            "delete" | "rm" => self.delete(cmd.trim_start()[first.len()..].trim()),
            "export" => self.export(&args.join(" ")),
            "ssh" => self.ssh(rest, args),
            "telnet" => self.telnet(args),
            "open" => match rest {
                "" => self.error("usage: open <session>"),
                name => {
                    if let Some(entry) = self.find(name) {
                        self.request(Request::Open(entry.label));
                    }
                }
            },
            "sessions" | "ls" => self.list(&args.join(" ")),
            "colors" => self.colors(),
            "styles" => self.emit(
                "\x1b[1mbold\x1b[0m \x1b[2mdim\x1b[0m \x1b[3mitalic\x1b[0m \
                 \x1b[4munderline\x1b[0m \x1b[7mreverse\x1b[0m\r\n",
            ),
            "size" => {
                let Size { cols, rows } = self.size;
                self.emit(&format!("{cols} columns × {rows} rows\r\n"));
            }
            "clear" => self.emit("\x1b[2J\x1b[H"),
            "version" => self.emit(&format!("PrzmTerm {}\r\n", przmterm_core::VERSION)),
            "exit" | "logout" => {
                self.emit("This is PrzmTerm's own shell: close the tab with ×.\r\n")
            }
            other => self.error(&format!("{other}: command not found (try help)")),
        }
    }

    /// `ssh <session>` or `ssh [-p port] [-l user] [-v] [user@]host[:port]`.
    fn ssh(&mut self, rest: &str, args: &[&str]) {
        // A saved session, its name as typed (spaces and all).
        if !rest.is_empty() && !rest.starts_with('-') {
            let found = matching(&catalog(), rest);
            match found.len() {
                1 => return self.request(Request::Open(found[0].label.clone())),
                0 => {}
                _ => return self.ambiguous(rest, &found),
            }
        }
        let mut port = None;
        let mut user = None;
        let mut verbose = false;
        let mut target = None;
        let mut args = args.iter();
        while let Some(&arg) = args.next() {
            match arg {
                "-p" => port = args.next().copied(),
                "-l" => user = args.next().copied(),
                "-v" | "-vv" | "-vvv" => verbose = true,
                flag if flag.starts_with('-') => {
                    return self.error(&format!("ssh: unknown option {flag}"));
                }
                t if target.is_none() => target = Some(t),
                _ => return self.error("ssh: one host or session at a time"),
            }
        }
        let Some(target) = target else {
            return self.error("usage: ssh <session> or ssh [user@]host[:port]");
        };
        // A saved session, unless options say otherwise.
        if port.is_none() && user.is_none() && !verbose {
            let found = matching(&catalog(), target);
            match found.len() {
                1 => return self.request(Request::Open(found[0].label.clone())),
                0 => {}
                _ => return self.ambiguous(target, &found),
            }
        }
        let mut quick = String::new();
        if verbose {
            quick.push_str("-v ");
        }
        if let Some(user) = user.filter(|_| !target.contains('@')) {
            quick.push_str(user);
            quick.push('@');
        }
        quick.push_str(target);
        if let Some(port) = port {
            if port.parse::<u16>().is_err() {
                return self.error(&format!("ssh: `{port}` is not a port"));
            }
            quick.push(':');
            quick.push_str(port);
        }
        match Session::quick_connect(&quick) {
            Ok(_) => self.request(Request::Connect(quick)),
            Err(e) => self.error(&format!("ssh: {e}")),
        }
    }

    fn telnet(&mut self, args: &[&str]) {
        let target = match args {
            [host] => format!("telnet://{host}"),
            [host, port] => format!("telnet://{host}:{port}"),
            _ => return self.error("usage: telnet host [port]"),
        };
        match Session::quick_connect(&target) {
            Ok(_) => self.request(Request::Connect(target)),
            Err(e) => self.error(&format!("telnet: {e}")),
        }
    }

    /// The saved session `name` stands for, saying why when there is none.
    fn find(&mut self, name: &str) -> Option<Entry> {
        let found = matching(&catalog(), name);
        match found.len() {
            1 => Some(found[0].clone()),
            0 => {
                self.error(&format!(
                    "{name}: no saved session by that name (try sessions)"
                ));
                None
            }
            _ => {
                self.ambiguous(name, &found);
                None
            }
        }
    }

    fn ambiguous(&mut self, name: &str, found: &[Entry]) {
        let labels: Vec<&str> = found.iter().map(|e| e.label.as_str()).collect();
        self.error(&format!(
            "{name} is the name of several sessions; type one of: {}",
            labels.join(", ")
        ));
    }

    fn list(&mut self, filter: &str) {
        let entries = catalog();
        let shown = filtered(&entries, filter);
        if shown.is_empty() {
            self.emit(if entries.is_empty() {
                "No saved sessions yet: add one with + above the session list.\r\n"
            } else {
                "No session matches.\r\n"
            });
            return;
        }
        let width = shown
            .iter()
            .map(|e| e.label.chars().count())
            .max()
            .unwrap_or(0);
        let mut text = String::new();
        for e in shown {
            let pad = " ".repeat(width - e.label.chars().count());
            let about = e
                .description
                .as_deref()
                .map(|d| {
                    let line = d.lines().next().unwrap_or_default();
                    let cut: String = line.chars().take(60).collect();
                    let more = cut.len() < d.trim_end().len();
                    format!("  \x1b[3m{cut}{}\x1b[0m", if more { "…" } else { "" })
                })
                .unwrap_or_default();
            text.push_str(&format!(
                "  {}{pad}  \x1b[2m{} {}\x1b[0m{about}\r\n",
                e.label, e.protocol, e.target
            ));
        }
        self.emit(&text);
    }

    /// `add <name> <target> [options]`: writes a session file.
    fn add(&mut self, text: &str) {
        let words = match split_args(text) {
            Ok(w) => w,
            Err(e) => return self.error(&format!("add: {e}")),
        };
        if words.is_empty() {
            return self.emit(ADD_USAGE);
        }
        let spec = match AddSpec::parse(&words) {
            Ok(spec) => spec,
            Err(e) => return self.error(&format!("add: {e}")),
        };
        let Some(dir) = config_dir() else {
            return self.error("add: there is no settings folder to save sessions in");
        };
        let mut spec = spec;
        // A vault entry that is there, as it is written.
        if let Some(name) = spec.settings.credential.clone().filter(|c| !c.is_empty()) {
            let open = vault_names();
            match vault_entry(&dir, &name, open.as_deref()) {
                Ok(entry) => spec.settings.credential = Some(entry),
                Err(miss) => {
                    let hint = match &miss {
                        VaultMiss::NoVault => " (+ › Password vault… makes one)",
                        VaultMiss::Unknown(names) if names.len() > 8 => "; Tab after -c lists them",
                        VaultMiss::Unknown(_) => "",
                        VaultMiss::Locked => "; unlock it and run the line again",
                    };
                    if miss == VaultMiss::Locked {
                        self.request(Request::UnlockVault);
                    }
                    return self.error(&format!("add: -c {name}: {}{hint}", miss.reason()));
                }
            }
        }
        // Already there: by its label (letter case aside) or its file.
        let known: Vec<(String, PathBuf)> =
            catalog().into_iter().map(|e| (e.label, e.path)).collect();
        let shown = spec.shown.clone();
        match add_session(&dir, spec, &known) {
            Ok(added) => {
                self.emit(&format!(
                    "{} \x1b[1m{}\x1b[0m \x1b[2m{shown}\x1b[0m\r\n",
                    if added.replaced { "Replaced" } else { "Added" },
                    added.label
                ));
                self.request(Request::Reload);
            }
            Err(e) => self.error(&format!("add: {e}")),
        }
    }

    /// `delete <session>`, `delete <name> -f <folder>` (the session in that
    /// folder) or `delete -f <folder>`: asks before deleting.
    fn delete(&mut self, text: &str) {
        let words = match split_args(text) {
            Ok(w) => w,
            Err(e) => return self.error(&format!("delete: {e}")),
        };
        let mut folder = None;
        let mut names = Vec::new();
        let mut words = words.into_iter();
        while let Some(word) = words.next() {
            match word.as_str() {
                "-f" | "--folder" => match words.next() {
                    Some(f) => folder = Some(f),
                    None => return self.error("delete: -f needs a folder"),
                },
                flag if flag.starts_with('-') && flag.len() > 1 => {
                    return self.error(&format!("delete: unknown option {flag}"));
                }
                _ => names.push(word),
            }
        }
        // A name typed without quotes, spaces and all.
        let name = names.join(" ");
        let folder = folder.map(|f| clean_folder(&f));
        let path = match (&folder, name.is_empty()) {
            (None, true) => {
                return self.error("usage: delete <session>, or delete -f <folder>");
            }
            (Some(f), true) => return self.ask_folder(f),
            (Some(f), false) if !f.is_empty() => format!("{f}/{name}"),
            _ => name,
        };
        let found = matching(&catalog(), &path);
        match found.as_slice() {
            [entry] => {
                self.emit(&format!(
                    "Delete \x1b[1m{}\x1b[0m ({} {})? Its settings file is removed. [y/N] ",
                    entry.label, entry.protocol, entry.target
                ));
                self.confirm_delete = Some(Deletion::Session(entry.clone()));
            }
            [] if folder.is_none() && found_folder(&path).is_some() => self.ask_folder(&path),
            [] => self.error(&format!(
                "{path}: no saved session by that name (try sessions; delete -f for a folder)"
            )),
            many => self.ambiguous(&path, many),
        }
    }

    /// Asks before deleting the folder `path` and what is in it.
    fn ask_folder(&mut self, path: &str) {
        let Some((dir, label)) = found_folder(path) else {
            return self.error(&format!("{path}: no folder by that name"));
        };
        let (sessions, folders) = count_inside(&dir);
        let inside = match (sessions, folders) {
            (0, 0) => "It is empty.".to_string(),
            (s, 0) => format!("{s} session{} in it will be deleted too.", plural(s)),
            (0, f) => format!("{f} folder{} in it will be deleted too.", plural(f)),
            (s, f) => format!(
                "{s} session{} and {f} folder{} in it will be deleted too.",
                plural(s),
                plural(f)
            ),
        };
        self.emit(&format!(
            "Delete the folder \x1b[1m{label}\x1b[0m? {inside} [y/N] "
        ));
        self.confirm_delete = Some(Deletion::Folder { dir, label });
    }

    /// The answer to `delete`'s question.
    fn answer_delete(&mut self, answer: &str, what: Deletion) {
        if !matches!(
            answer.trim().to_lowercase().as_str(),
            "y" | "yes" | "s" | "sim"
        ) {
            return self.emit("Not deleted.\r\n");
        }
        let (done, label) = match &what {
            Deletion::Session(entry) => (
                std::fs::remove_file(&entry.path).map_err(|e| e.to_string()),
                entry.label.clone(),
            ),
            Deletion::Folder { dir, label } => (
                przmterm_session::delete_folder(dir).map_err(|e| e.reason()),
                format!("the folder {label}"),
            ),
        };
        match done {
            Ok(()) => {
                self.emit(&format!("Deleted \x1b[1m{label}\x1b[0m.\r\n"));
                self.request(Request::Reload);
            }
            Err(e) => self.error(&format!("delete: {label}: {e}")),
        }
    }

    /// `export [text]`: the `add` lines for the saved sessions (those
    /// matching text).
    fn export(&mut self, filter: &str) {
        let entries = catalog();
        let shown = filtered(&entries, filter);
        let lines: Vec<&str> = shown.iter().filter_map(|e| e.export.as_deref()).collect();
        if lines.is_empty() {
            return self.emit("No saved session to export.\r\n");
        }
        let mut text = format!(
            "# PrzmTerm {}: {} session{}. Paste these lines into another PrzmTerm \
             shell, or give them to `przm import`, to add them.\r\n",
            przmterm_core::VERSION,
            lines.len(),
            if lines.len() == 1 { "" } else { "s" }
        );
        for line in lines {
            text.push_str(line);
            text.push_str("\r\n");
        }
        self.emit(&text);
    }

    fn colors(&mut self) {
        let mut s = String::new();
        for i in 0..16 {
            s.push_str(&format!("\x1b[48;5;{i}m  "));
        }
        s.push_str("\x1b[0m\r\n");
        for row in 0..6 {
            for i in 0..36 {
                s.push_str(&format!("\x1b[48;5;{}m ", 16 + row * 36 + i));
            }
            s.push_str("\x1b[0m\r\n");
        }
        for i in 232..=255 {
            s.push_str(&format!("\x1b[48;5;{i}m "));
        }
        s.push_str("\x1b[0m\r\n");
        for i in 0..48 {
            let r = 255 - i * 5;
            let g = i * 5;
            s.push_str(&format!("\x1b[48;2;{r};{g};128m "));
        }
        s.push_str("\x1b[0m  truecolor\r\n");
        self.emit(&s);
    }

    /// Tab: completes the command, the session name after `ssh`, `open`
    /// or `delete`, or the folder after `-f`.
    fn complete(&mut self) {
        // Completes the end of the line.
        self.move_to(usize::MAX);
        let folder = [" -f ", " --folder "];
        if let Some((head, partial)) =
            arg_word(&self.line, &["add", "new", "delete", "rm"], &folder)
        {
            return self.complete_folder(&head, &partial);
        }
        if let Some((head, partial)) =
            arg_word(&self.line, &["add", "new"], &[" -c ", " --credential "])
        {
            return self.complete_credential(&head, &partial);
        }
        let (head, word) = match self.line.rfind(' ') {
            Some(i) => (self.line[..=i].to_string(), self.line[i + 1..].to_string()),
            None => (String::new(), self.line.clone()),
        };
        // After `ssh` or `open` without options the word is all the rest:
        // session names can have spaces.
        let (head, word) = match self.line.split_once(' ') {
            Some((cmd @ ("ssh" | "open" | "delete" | "rm"), rest))
                if !rest.trim_start().starts_with('-') && !rest.trim().is_empty() =>
            {
                (format!("{cmd} "), rest.trim_start().to_string())
            }
            _ => (head, word),
        };
        let command = head.split_whitespace().next().unwrap_or("");
        let sessions = !head.trim().is_empty();
        let options: Vec<String> = if !sessions {
            COMMANDS
                .iter()
                .filter(|c| c.starts_with(&word))
                .map(|c| c.to_string())
                .collect()
        } else if matches!(command, "ssh" | "open" | "delete" | "rm") && !word.starts_with('-') {
            completions(&catalog(), &word)
        } else {
            Vec::new()
        };
        match options.as_slice() {
            [] => self.emit("\x07"),
            [one] => {
                self.line = format!("{head}{one} ");
                self.redraw();
            }
            many => {
                let common = common_prefix(many);
                if common.chars().count() > word.chars().count() {
                    self.line = format!("{head}{common}");
                    self.redraw();
                } else {
                    let cols = usize::from(self.size.cols);
                    let list = if sessions {
                        by_folder(&catalog(), many, cols)
                    } else {
                        columns(many, cols, "")
                    };
                    self.emit(&format!("\r\n{list}"));
                    self.redraw();
                }
            }
        }
    }

    /// Tab after `-c`: the vault's entries (while it is locked, those the
    /// sessions use).
    fn complete_credential(&mut self, head: &str, partial: &str) {
        let open = vault_names();
        let locked = open.is_none();
        let names = open.unwrap_or_else(|| {
            config_dir()
                .map(|d| przmterm_session::vault::names_in_use(&d))
                .unwrap_or_default()
        });
        let start = partial.to_lowercase();
        let options: Vec<String> = names
            .into_iter()
            .filter(|n| n.to_lowercase().starts_with(&start))
            .collect();
        let note = "\x1b[2m(the vault is locked: unlock it for all of its entries)\x1b[0m\r\n";
        match options.as_slice() {
            [] if locked => {
                self.emit(&format!("\r\n{note}"));
                self.redraw();
            }
            [] => self.emit("\x07"),
            [one] => {
                self.line = format!("{head}{} ", quote(one));
                self.redraw();
            }
            many => {
                let common = common_prefix(many);
                if common.chars().count() > partial.chars().count() {
                    self.line = format!("{head}{}", quote(&common));
                } else {
                    let cols = usize::from(self.size.cols);
                    let list = columns(many, cols, "");
                    self.emit(&format!("\r\n{list}{}", if locked { note } else { "" }));
                }
                self.redraw();
            }
        }
    }

    /// Tab after `-f`: the folder, a level at a time. One with folders in it
    /// ends in `/` for the next Tab; the others end the word.
    fn complete_folder(&mut self, head: &str, partial: &str) {
        let options = folder_completions(partial);
        match options.as_slice() {
            [] => self.emit("\x07"),
            [(path, inside)] => {
                self.line = if *inside {
                    format!("{head}{}", quote(&format!("{path}/")))
                } else {
                    format!("{head}{} ", quote(path))
                };
                self.redraw();
            }
            many => {
                let paths: Vec<String> = many.iter().map(|(p, _)| p.clone()).collect();
                let common = common_prefix(&paths);
                if common.chars().count() > partial.chars().count() {
                    self.line = format!("{head}{}", quote(&common));
                } else {
                    let names: Vec<String> = many
                        .iter()
                        .map(|(path, inside)| {
                            let name = path.rsplit('/').next().unwrap_or(path);
                            if *inside {
                                format!("{name}/")
                            } else {
                                name.to_string()
                            }
                        })
                        .collect();
                    let cols = usize::from(self.size.cols);
                    self.emit(&format!("\r\n{}", columns(&names, cols, "")));
                }
                self.redraw();
            }
        }
    }

    /// Up (`back`) or down through the lines typed before.
    fn history_step(&mut self, back: bool) {
        self.cursor = None;
        let next = match (self.browsing, back) {
            (None, true) if !self.history.is_empty() => {
                self.draft = self.line.clone();
                Some(self.history.len() - 1)
            }
            (Some(i), true) => Some(i.saturating_sub(1)),
            (Some(i), false) if i + 1 < self.history.len() => Some(i + 1),
            (Some(_), false) => None,
            (None, _) => return,
        };
        self.browsing = next;
        self.line = match next {
            Some(i) => self.history[i].clone(),
            None => std::mem::take(&mut self.draft),
        };
        self.redraw();
    }

    fn handle(&mut self, byte: u8) {
        if let Some(seq) = &mut self.escape {
            seq.push(byte);
            let done = match seq.as_slice() {
                [b'[' | b'O'] => false,
                [b'[' | b'O', .., last] => (0x40..=0x7e).contains(last),
                _ => true,
            };
            if done {
                let seq = self.escape.take().unwrap_or_default();
                match seq.as_slice() {
                    [b'[' | b'O', b'A'] => self.history_step(true),
                    [b'[' | b'O', b'B'] => self.history_step(false),
                    [b'[' | b'O', b'C'] => self.move_to(self.at() + 1),
                    [b'[' | b'O', b'D'] => self.move_to(self.at().saturating_sub(1)),
                    [b'[' | b'O', b'H'] | [b'[', b'1' | b'7', b'~'] => self.move_to(0),
                    [b'[' | b'O', b'F'] | [b'[', b'4' | b'8', b'~'] => self.move_to(usize::MAX),
                    [b'[', b'3', b'~'] => self.delete_char(false),
                    // Other keys (F-keys…) do nothing here.
                    _ => {}
                }
            }
            return;
        }
        if byte >= 0x80 {
            self.pending.push(byte);
            match std::str::from_utf8(&self.pending) {
                Ok(s) => {
                    let s = s.to_string();
                    self.pending.clear();
                    self.insert(&s);
                }
                Err(e) if e.error_len().is_some() || self.pending.len() >= 4 => {
                    self.pending.clear();
                }
                Err(_) => {}
            }
            return;
        }
        self.pending.clear();
        match byte {
            0x1b => self.escape = Some(Vec::new()),
            b'\r' | b'\n' => {
                self.emit("\r\n");
                let line = std::mem::take(&mut self.line);
                self.cursor = None;
                self.browsing = None;
                if let Some(entry) = self.confirm_delete.take() {
                    self.answer_delete(&line, entry);
                    self.emit(PROMPT);
                    return;
                }
                if !line.trim().is_empty() && self.history.last() != Some(&line) {
                    self.history.push(line.clone());
                }
                self.run(&line);
                // A question (delete's) waits for its answer instead.
                if self.confirm_delete.is_none() {
                    self.emit(PROMPT);
                }
            }
            b'\t' => self.complete(),
            0x7f | 0x08 => self.delete_char(true),
            // Ctrl+A, Ctrl+E: start and end of the line.
            0x01 => self.move_to(0),
            0x05 => self.move_to(usize::MAX),
            0x03 => {
                self.line.clear();
                self.cursor = None;
                self.browsing = None;
                if self.confirm_delete.take().is_some() {
                    self.emit("^C Not deleted.\r\n");
                    self.emit(PROMPT);
                    return;
                }
                self.emit("^C\r\n");
                self.emit(PROMPT);
            }
            // Ctrl+U: clear the line.
            0x15 => {
                self.line.clear();
                self.cursor = None;
                self.redraw();
            }
            0x0c => {
                self.emit("\x1b[2J\x1b[H");
                self.redraw();
            }
            b if b >= 0x20 => self.insert(&(b as char).to_string()),
            _ => {}
        }
    }
}

const ADD_USAGE: &str = "usage: add <name> <target> [options]\r\n  \
     <target>          [user@]host[:port], telnet://host[:port] or serial://port[@baud]\r\n  \
     -f <folder>       the folder, e.g. Lab/Core (made if it is not there)\r\n  \
     -l <user>         the user (or user@ in the target)\r\n  \
     -p <port>         the port (or :port in the target)\r\n  \
     -c <credential>   an entry of the password vault (Tab lists them)\r\n  \
     -i <key file>     an SSH private key\r\n  \
     -J <jump host>    connect through this host\r\n  \
     -d <text>         a description\r\n  \
     --replace         write over a session of that name\r\n\
     Quote what has spaces: add \"Core DB\" admin@10.0.0.5 -f \"Data Center\" -d \"main DB\"\r\n";

/// What `delete` asked about.
#[derive(Debug, Clone)]
enum Deletion {
    Session(Entry),
    Folder { dir: PathBuf, label: String },
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// The folder `path` names (letter case aside) in the settings folder: its
/// directory and its path as written there.
fn found_folder(path: &str) -> Option<(PathBuf, String)> {
    przmterm_session::commands::found_folder(&config_dir()?, path)
}

/// The word being typed after one of `flags` (`" -f "`) in one of
/// `commands`, quotes and all, as it reads: the line before it and the word.
fn arg_word(line: &str, commands: &[&str], flags: &[&str]) -> Option<(String, String)> {
    let command = line.split_whitespace().next()?;
    if !commands.contains(&command) {
        return None;
    }
    let at = flags
        .iter()
        .filter_map(|flag| line.rfind(flag).map(|i| i + flag.len()))
        .max()?;
    let rest = &line[at..];
    let words = match split_args(rest) {
        // A space after it: the folder is done.
        Ok(_) if rest.ends_with(char::is_whitespace) => return None,
        Ok(words) => words,
        // A quote still open.
        Err(_) => split_args(&format!("{rest}\""))
            .or_else(|_| split_args(&format!("{rest}'")))
            .ok()?,
    };
    match words.as_slice() {
        [] => Some((line.to_string(), String::new())),
        [word] => Some((line[..at].to_string(), word.clone())),
        _ => None,
    }
}

/// The folders `partial` can complete to (letter case aside), by path,
/// and whether each has folders in it.
fn folder_completions(partial: &str) -> Vec<(String, bool)> {
    let Some(dir) = config_dir() else {
        return Vec::new();
    };
    let (parent, start) = match partial.rsplit_once('/') {
        Some((parent, start)) => (
            przmterm_session::commands::existing_folder(&dir, &clean_folder(parent)),
            start,
        ),
        None => (String::new(), partial),
    };
    let mut at = dir.join(przmterm_session::SESSIONS_DIR);
    for part in parent.split('/').filter(|p| !p.is_empty()) {
        at.push(part);
    }
    let start = start.trim_start().to_lowercase();
    let mut out: Vec<(String, bool)> = subfolders(&at)
        .into_iter()
        .filter(|name| name.to_lowercase().starts_with(&start))
        .map(|name| {
            let inside = !subfolders(&at.join(&name)).is_empty();
            let path = if parent.is_empty() {
                name
            } else {
                format!("{parent}/{name}")
            };
            (path, inside)
        })
        .collect();
    out.sort_by_key(|(path, _)| path.to_lowercase());
    out
}

/// The entries whose label, target or description has `filter` in it
/// (all of them for none).
fn filtered<'a>(entries: &'a [Entry], filter: &str) -> Vec<&'a Entry> {
    let wanted = filter.trim().to_lowercase();
    entries
        .iter()
        .filter(|e| {
            wanted.is_empty()
                || e.label.to_lowercase().contains(&wanted)
                || e.target.to_lowercase().contains(&wanted)
                || e.description
                    .as_deref()
                    .is_some_and(|d| d.to_lowercase().contains(&wanted))
        })
        .collect()
}

/// `text` without the quotes around it, if it has them.
fn unquote(text: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = text.strip_prefix(q).and_then(|t| t.strip_suffix(q)) {
            return inner;
        }
    }
    text
}

/// The saved sessions `name` stands for: the one with that label (folders
/// and name), else those with that name; case does not matter.
fn matching(entries: &[Entry], name: &str) -> Vec<Entry> {
    let name = name.trim_end_matches('/');
    let by_label: Vec<Entry> = entries
        .iter()
        .filter(|e| e.label.eq_ignore_ascii_case(name))
        .cloned()
        .collect();
    if !by_label.is_empty() {
        return by_label;
    }
    entries
        .iter()
        .filter(|e| e.name.eq_ignore_ascii_case(name))
        .cloned()
        .collect()
}

/// What `word` can complete to: session names, or the label (with its
/// folders) for a name several sessions share or when `word` has a `/`.
fn completions(entries: &[Entry], word: &str) -> Vec<String> {
    let lower = word.to_lowercase();
    let mut out: Vec<String> = Vec::new();
    for e in entries {
        let shared = entries.iter().filter(|o| o.name == e.name).count() > 1;
        let option = if word.contains('/') || shared {
            &e.label
        } else {
            &e.name
        };
        let hit = option.to_lowercase().starts_with(&lower)
            // A name that is also typed by its folder path.
            || e.name.to_lowercase().starts_with(&lower);
        if hit && !out.contains(option) {
            out.push(option.clone());
        }
    }
    out.sort_by_key(|o| o.to_lowercase());
    out
}

/// Session `options` under the folder each one is in (the top level first),
/// in columns that fit `cols`.
fn by_folder(entries: &[Entry], options: &[String], cols: usize) -> String {
    let folder = |option: &String| {
        entries
            .iter()
            .find(|e| &e.label == option || &e.name == option)
            .and_then(|e| e.label.rsplit_once('/'))
            .map(|(dir, _)| dir.to_string())
            .unwrap_or_default()
    };
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for option in options {
        let dir = folder(option);
        match groups.iter_mut().find(|(d, _)| *d == dir) {
            Some((_, items)) => items.push(option.clone()),
            None => groups.push((dir, vec![option.clone()])),
        }
    }
    groups.sort_by_key(|(d, _)| (!d.is_empty(), d.to_lowercase()));
    if let [(dir, items)] = groups.as_slice()
        && dir.is_empty()
    {
        return columns(items, cols, "");
    }
    let mut out = String::new();
    for (dir, items) in &groups {
        let title = if dir.is_empty() { "(top level)" } else { dir };
        out.push_str(&format!("\x1b[1;34m{title}\x1b[0m\r\n"));
        out.push_str(&columns(items, cols, "  "));
    }
    out
}

/// `items` in as many columns as fit `cols`, read down then across like
/// `ls`, every line starting with `indent`. Two spaces apart, or four when
/// names have spaces of their own.
fn columns(items: &[String], cols: usize, indent: &str) -> String {
    let gap = if items.iter().any(|i| i.contains(' ')) {
        4
    } else {
        2
    };
    let len = |s: &String| s.chars().count();
    let room = cols.saturating_sub(indent.len()).max(1);
    // The most columns whose widths (and gaps) fit the room.
    let mut layout = (items.len().max(1), vec![0]);
    for across in (1..=items.len()).rev() {
        let down = items.len().div_ceil(across);
        let widths: Vec<usize> = items
            .chunks(down)
            .map(|col| col.iter().map(len).max().unwrap_or(0))
            .collect();
        let total = widths.iter().sum::<usize>() + gap * (widths.len() - 1);
        if total <= room || across == 1 {
            layout = (down, widths);
            break;
        }
    }
    let (down, widths) = layout;
    let mut out = String::new();
    for row in 0..down {
        let mut line = String::from(indent);
        for (col, width) in widths.iter().enumerate() {
            if let Some(item) = items.get(col * down + row) {
                line.push_str(item);
                line.push_str(&" ".repeat(width - len(item) + gap));
            }
        }
        out.push_str(line.trim_end());
        out.push_str("\r\n");
    }
    out
}

/// The longest start every option shares (case-insensitively), as the first
/// option writes it.
fn common_prefix(options: &[String]) -> String {
    let first: Vec<char> = options[0].chars().collect();
    let mut len = first.len();
    for other in &options[1..] {
        let other: Vec<char> = other.chars().collect();
        len = len.min(
            first
                .iter()
                .zip(&other)
                .take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase()))
                .count(),
        );
    }
    first[..len].iter().collect()
}

impl Transport for Launcher {
    fn protocol(&self) -> Protocol {
        Protocol::Local
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
        let n = buf.len().min(self.out.len());
        for (slot, b) in buf.iter_mut().zip(self.out.drain(..n)) {
            *slot = b;
        }
        Ok(n)
    }

    fn write(&mut self, data: &[u8]) -> Result<(), TransportError> {
        if self.closed {
            return Err(TransportError::Closed);
        }
        for &b in data {
            self.handle(b);
        }
        Ok(())
    }

    fn resize(&mut self, size: Size) -> Result<(), TransportError> {
        self.size = size;
        Ok(())
    }

    fn close(&mut self) -> Result<(), TransportError> {
        self.closed = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(t: &mut Launcher) -> String {
        let mut buf = [0u8; 8192];
        let n = t.read(&mut buf).unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    fn entry(label: &str) -> Entry {
        Entry {
            name: label.rsplit('/').next().unwrap().to_string(),
            label: label.to_string(),
            protocol: Protocol::Ssh,
            target: "admin@10.0.0.1:22".into(),
            path: PathBuf::new(),
            description: None,
            export: None,
        }
    }

    /// The catalog and settings folder are shared: tests that set them
    /// take turns.
    static SHARED: Mutex<()> = Mutex::new(());

    fn shell() -> (Launcher, Requests) {
        let requests = Requests::default();
        let mut t = Launcher::new(requests.clone());
        drain(&mut t);
        (t, requests)
    }

    #[test]
    fn echoes_and_runs_commands() {
        let (mut t, _) = shell();
        t.write(b"versioX\x7fn\r").unwrap();
        let out = drain(&mut t);
        assert!(out.starts_with("versioX\x08 \x08n\r\n"));
        assert!(out.contains(&format!("PrzmTerm {}", przmterm_core::VERSION)));
    }

    #[test]
    fn up_and_down_go_through_the_history() {
        let (mut t, _) = shell();
        t.write(b"size\rversion\r").unwrap();
        drain(&mut t);
        t.write(b"x\x1b[A\x1b[A").unwrap();
        assert_eq!(t.line, "size");
        t.write(b"\x1b[B").unwrap();
        assert_eq!(t.line, "version");
        t.write(b"\x1bOB").unwrap();
        assert_eq!(t.line, "x");
        // Other keys are swallowed.
        t.write(b"\x1b[1;5D\x1b[15~").unwrap();
        assert_eq!(t.line, "x");
    }

    #[test]
    fn the_arrows_move_the_cursor_in_the_line() {
        let (mut t, _) = shell();
        t.write(b"sh ").unwrap();
        // Left twice, then type: in the middle.
        t.write(b"\x1b[D\x1b[Ds").unwrap();
        assert_eq!(t.line, "ssh ");
        assert_eq!(t.at(), 2);
        // Right, Backspace there; Home, Delete; End, type.
        t.write(b"\x1b[C\x7f").unwrap();
        assert_eq!((t.line.as_str(), t.at()), ("ss ", 2));
        t.write(b"\x1b[H\x1b[3~").unwrap();
        assert_eq!((t.line.as_str(), t.at()), ("s ", 0));
        t.write(b"\x1b[Fgw").unwrap();
        assert_eq!(t.line, "s gw");
        // Ctrl+A and Ctrl+E; accents count as one character.
        t.write("\x01é".as_bytes()).unwrap();
        assert_eq!((t.line.as_str(), t.at()), ("és gw", 1));
        t.write(b"\x05!").unwrap();
        assert_eq!(t.line, "és gw!");
        let out = drain(&mut t);
        assert!(out.contains("\x1b[2D"), "the cursor goes back on screen");
        // Right at the end and left at the start stay put.
        t.write(b"\x1b[C\x01\x1b[D").unwrap();
        assert_eq!(t.at(), 0);
    }

    #[test]
    fn keeps_utf8_typed_in_pieces() {
        let (mut t, _) = shell();
        let bytes = "ç".as_bytes();
        t.write(&bytes[..1]).unwrap();
        t.write(&bytes[1..]).unwrap();
        assert_eq!(t.line, "ç");
        t.write(b"\x7f").unwrap();
        assert_eq!(t.line, "");
    }

    #[test]
    fn finds_sessions_by_name_or_label() {
        let entries = [
            entry("Lab/Core/router-lab"),
            entry("Lab/sw1"),
            entry("Other/sw1"),
            entry("gw"),
        ];
        assert_eq!(
            matching(&entries, "ROUTER-lab")[0].label,
            "Lab/Core/router-lab"
        );
        assert_eq!(matching(&entries, "Lab/Core/router-lab").len(), 1);
        assert_eq!(matching(&entries, "sw1").len(), 2);
        assert_eq!(matching(&entries, "Other/sw1").len(), 1);
        assert!(matching(&entries, "10.0.0.1").is_empty());

        assert_eq!(completions(&entries, "ro"), ["router-lab"]);
        assert_eq!(completions(&entries, "s"), ["Lab/sw1", "Other/sw1"]);
        assert_eq!(
            completions(&entries, "Lab/"),
            ["Lab/Core/router-lab", "Lab/sw1"]
        );
        assert_eq!(completions(&entries, "x"), Vec::<String>::new());
        assert_eq!(
            common_prefix(&["Lab/Core/router-lab".into(), "lab/sw1".into()]),
            "Lab/"
        );
    }

    #[test]
    fn tab_completes_commands_and_sessions() {
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        set_catalog(vec![entry("Lab/Core/router-lab"), entry("gw")]);
        let (mut t, requests) = shell();
        t.write(b"ss\t").unwrap();
        assert_eq!(t.line, "ssh ");
        t.write(b"rou\t").unwrap();
        assert_eq!(t.line, "ssh router-lab ");
        t.write(b"\r").unwrap();
        let got = std::mem::take(&mut *requests.lock().unwrap());
        assert!(matches!(&got[..], [Request::Open(l)] if l == "Lab/Core/router-lab"));

        // Not a saved session: a quick connect.
        t.write(b"ssh -p 2222 -l admin 10.0.0.9\r").unwrap();
        let got = std::mem::take(&mut *requests.lock().unwrap());
        match &got[..] {
            [Request::Connect(s)] => assert_eq!(s, "admin@10.0.0.9:2222"),
            other => panic!("{other:?}"),
        }
        // Names with spaces, typed or completed.
        set_catalog(vec![entry("GeoFibra/GeoFibra - DB"), entry("gw")]);
        t.write(b"ssh GeoFibra/GeoFibra - DB\r").unwrap();
        let got = std::mem::take(&mut *requests.lock().unwrap());
        assert!(matches!(&got[..], [Request::Open(l)] if l == "GeoFibra/GeoFibra - DB"));
        t.write(b"open \"GeoFibra - DB\"\r").unwrap();
        let got = std::mem::take(&mut *requests.lock().unwrap());
        assert!(matches!(&got[..], [Request::Open(l)] if l == "GeoFibra/GeoFibra - DB"));
        t.write(b"ssh GeoFibra - \t").unwrap();
        assert_eq!(t.line, "ssh GeoFibra - DB ");
        t.write(b"\x15").unwrap();
        t.write(b"open nothing\r").unwrap();
        assert!(drain(&mut t).contains("no saved session"));
        assert!(requests.lock().unwrap().is_empty());
    }

    #[test]
    fn add_checks_the_vault_entry() {
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("przmterm-vault-c-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        set_config_dir(Some(dir.clone()));
        set_catalog(Vec::new());
        set_vault_names(None);
        let (mut t, requests) = shell();
        let credential = |name: &str| {
            przmterm_session::SessionTree::load(&dir)
                .root
                .all_sessions()
                .into_iter()
                .find(|s| s.name == name)
                .and_then(|s| s.credential.clone())
        };
        // No vault at all.
        t.write(b"add a 10.0.0.1 -c \"Lab Admin\"\r").unwrap();
        assert!(drain(&mut t).contains("no password vault"));
        assert!(credential("a").is_none());

        // Open: its entries, completed and checked, letter case aside.
        std::fs::write(przmterm_session::vault::vault_path(&dir), "").unwrap();
        set_vault_names(Some(vec!["Lab Admin".into(), "netops".into()]));
        t.write(b"add a 10.0.0.1 -c la\t").unwrap();
        assert_eq!(t.line, "add a 10.0.0.1 -c \"Lab Admin\" ");
        t.write(b"\r").unwrap();
        assert!(drain(&mut t).contains("Added"));
        t.write(b"add b 10.0.0.2 -c NETOPS\r").unwrap();
        assert!(drain(&mut t).contains("Added"));
        assert_eq!(credential("b").as_deref(), Some("netops"));
        t.write(b"add c 10.0.0.3 -c nobody\r").unwrap();
        let said = drain(&mut t);
        assert!(
            said.contains("no entry by that name") && said.contains("netops"),
            "{said}"
        );
        assert!(credential("c").is_none());

        // Locked: an entry the sessions use passes; another asks to unlock.
        set_vault_names(None);
        requests.lock().unwrap().clear();
        t.write(b"add c 10.0.0.3 -c \"lab admin\"\r").unwrap();
        assert!(drain(&mut t).contains("Added"));
        assert_eq!(credential("c").as_deref(), Some("Lab Admin"));
        t.write(b"add d 10.0.0.4 -c nobody\r").unwrap();
        assert!(drain(&mut t).contains("locked"));
        assert!(requests.lock().unwrap().contains(&Request::UnlockVault));
        t.write(b"add d 10.0.0.4 -c n\t").unwrap();
        assert_eq!(t.line, "add d 10.0.0.4 -c netops ");
        let _ = std::fs::remove_dir_all(&dir);
        set_config_dir(None);
    }

    #[test]
    fn adds_exports_and_deletes_sessions() {
        let _turn = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("przmterm-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        set_config_dir(Some(dir.clone()));
        set_catalog(Vec::new());
        let load = || {
            let tree = przmterm_session::SessionTree::load(&dir);
            let entries: Vec<Entry> = tree
                .root
                .all_sessions()
                .into_iter()
                .map(Entry::of)
                .collect();
            set_catalog(entries.clone());
            entries
        };
        let (mut t, requests) = shell();
        t.write(b"add \"Core DB\" admin@10.0.0.5:2222 -f Lab -d \"main db\"\r")
            .unwrap();
        assert!(drain(&mut t).contains("Added"));
        assert!(matches!(
            &std::mem::take(&mut *requests.lock().unwrap())[..],
            [Request::Reload]
        ));
        let entries = load();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].label, "Lab/Core DB");
        assert_eq!(entries[0].description.as_deref(), Some("main db"));
        // Not twice, unless replaced.
        t.write(b"add \"Core DB\" 10.0.0.6 -f lab\r").unwrap();
        assert!(drain(&mut t).contains("exists already"));
        // Another into `lab`: the folder `Lab` there.
        t.write(b"add sw1 10.0.0.7 -f lab\r").unwrap();
        assert!(drain(&mut t).contains("Added"));
        assert!(load().iter().any(|e| e.label == "Lab/sw1"));
        t.write(b"rm sw1\ry\r").unwrap();
        drain(&mut t);
        // Exported, the line adds the same session again.
        let line = entries[0].export.clone().unwrap();
        assert_eq!(
            line,
            r#"add "Core DB" admin@10.0.0.5:2222 -f Lab -d "main db""#
        );
        let again = AddSpec::parse(&split_args(&line).unwrap()[1..]).unwrap();
        let tree = przmterm_session::SessionTree::load(&dir);
        let first =
            przmterm_session::read_session_settings(&tree.root.all_sessions()[0].path).unwrap();
        assert_eq!(again.settings, first);
        t.write(b"export lab\r").unwrap();
        assert!(drain(&mut t).contains(&line));
        // Deleted only once said yes.
        t.write(b"delete Core DB\r").unwrap();
        assert!(drain(&mut t).contains("[y/N]"));
        t.write(b"n\r").unwrap();
        assert!(drain(&mut t).contains("Not deleted"));
        assert_eq!(load().len(), 1);
        t.write(b"rm Core DB\ryes\r").unwrap();
        assert!(drain(&mut t).contains("Deleted"));
        assert!(load().is_empty());
        // Folders made by add, deleted with what is in them.
        t.write(
            b"add r1 10.0.0.1 -f \"Data Center/Network\"\radd r2 10.0.0.2 -f \"data center\"\r",
        )
        .unwrap();
        drain(&mut t);
        assert_eq!(load().len(), 2);
        assert!(dir.join("sessions/Data Center/Network/r1.toml").is_file());
        assert!(dir.join("sessions/Data Center/r2.toml").is_file());
        t.write(b"delete r1 -f \"Data Center/Network\"\rn\r")
            .unwrap();
        assert!(drain(&mut t).contains("Data Center/Network/r1"));
        // Tab completes folders a level at a time, letter case aside.
        std::fs::create_dir_all(dir.join("sessions/Data Center/Nothing here")).unwrap();
        t.write(b"delete -f da\t").unwrap();
        assert_eq!(t.line, "delete -f \"Data Center/\"");
        t.write(b"\t").unwrap();
        assert_eq!(t.line, "delete -f \"Data Center/N\"");
        drain(&mut t);
        t.write(b"\t").unwrap();
        let listed = drain(&mut t);
        assert!(
            listed.contains("Network") && listed.contains("Nothing here"),
            "{listed}"
        );
        // Typed after the closing quote, as a shell reads it.
        t.write(b"et\t").unwrap();
        assert_eq!(t.line, "delete -f \"Data Center/Network\" ");
        t.write(b"\x15add x 10.0.0.3 -f \"data center/no\t")
            .unwrap();
        assert_eq!(t.line, "add x 10.0.0.3 -f \"Data Center/Nothing here\" ");
        t.write(b"\x15delete -f zz\t").unwrap();
        assert_eq!(t.line, "delete -f zz");
        t.write(b"\x15").unwrap();
        drain(&mut t);
        t.write(b"delete -f \"data center\"\r").unwrap();
        let asked = drain(&mut t);
        assert!(asked.contains("2 sessions and 2 folders"), "{asked}");
        t.write(b"y\r").unwrap();
        assert!(drain(&mut t).contains("Deleted"));
        assert!(!dir.join("sessions/Data Center").exists());
        assert!(load().is_empty());
        t.write(b"delete -f Nowhere\r").unwrap();
        assert!(drain(&mut t).contains("no folder"));

        set_config_dir(None);
        set_catalog(Vec::new());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lists_many_sessions_in_columns_by_folder() {
        let items: Vec<String> = ["a", "bb", "c - d", "e", "ff"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        // Down then across, as many columns as fit.
        assert_eq!(
            columns(&items, 14, ""),
            "a        e\r\nbb       ff\r\nc - d\r\n"
        );
        assert_eq!(
            columns(&items, 4, "  "),
            "  a\r\n  bb\r\n  c - d\r\n  e\r\n  ff\r\n"
        );
        let entries = vec![entry("Geo/Geo - DB"), entry("Geo/Geo - Host"), entry("gw")];
        let options = completions(&entries, "g");
        assert_eq!(
            by_folder(&entries, &options, 80),
            "\x1b[1;34m(top level)\x1b[0m\r\n  gw\r\n\
             \x1b[1;34mGeo\x1b[0m\r\n  Geo - DB    Geo - Host\r\n"
        );
        // All at the top level: no titles.
        let top = vec![entry("x1"), entry("x2")];
        assert_eq!(by_folder(&top, &completions(&top, "x"), 80), "x1  x2\r\n");
    }
}
