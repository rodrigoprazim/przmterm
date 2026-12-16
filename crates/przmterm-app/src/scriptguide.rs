//! The script guide: how to write scripts, with snippets and the shipped
//! examples, each of which opens in the script editor to become a script.

use eframe::egui;
use przmterm_script::EXAMPLES;

/// A topic of the guide: what to read and a snippet to start from.
struct Topic {
    title: &'static str,
    text: &'static str,
    code: &'static str,
}

const TOPICS: [Topic; 7] = [
    Topic {
        title: "Getting started",
        text: "A script drives a session for you: it types commands, waits for the \
answers and reacts to them. Scripts are written in Rhai, a small language that looks \
like JavaScript or Rust.\n\n\
Scripts are listed on the Scripts tab of the side panel, below Sessions: double-click \
one to run it in the tab in front, or use Run Script… in the tab menu. A script can also \
be on a button (the Script field of the button dialog) or be a session's Logon script, \
run each time the session connects. While it runs, the status bar shows its name and a \
Stop button.\n\n\
Open in the Editor makes the snippet below a new script: there it is checked as you \
type, and Test shows what it would type at the prompt, without a device.",
        code: r##"// Waits for the shell prompt and runs one command.
if session.wait_for("$ ", 10) {
    session.send("uptime\r");
    log("uptime sent to " + session.name);
}
"##,
    },
    Topic {
        title: "Sending text",
        text: "session.send(text) types text into the session, exactly as given. \
\"\\r\" is Enter, \"\\t\" is Tab and \"\\x03\" is Ctrl+C. Nothing is added: end a \
command with \"\\r\" to run it.",
        code: r##"session.send("terminal length 0\r");
session.send("show ip interface brief\r");
session.send("\x03");   // Ctrl+C
"##,
    },
    Topic {
        title: "Waiting for output",
        text: "session.wait_for(text, seconds) waits until text appears in the output \
and returns true, or false if the time runs out or the session closes. Without seconds \
it waits as long as it takes.\n\n\
With a list, session.wait_for([a, b, c], seconds) returns the position of the text \
that came first (0, 1, 2…) or -1.\n\n\
session.read_until(text, seconds) returns everything that came before text.\n\n\
Each wait uses up the output up to what it found, so the same prompt is not found \
twice. Colours and cursor moves are removed first. Tip: after sending a command, wait \
for its echo first, then for the prompt; older prompts are skipped that way.",
        code: r##"let command = "show version";
session.send(command + "\r");
session.wait_for(command, 10);              // the echo of the command
let output = session.read_until("#", 30);   // what it printed
log("got " + output.len() + " characters");

let seen = session.wait_for(["#", ">", "denied"], 10);
if seen == 2 { throw "access denied"; }
"##,
    },
    Topic {
        title: "Asking the user",
        text: "prompt(question) opens a box and returns what was typed; \
prompt_secret(question) hides the typing, for passwords. Stop script in the box stops \
the script. Answers are not saved anywhere.",
        code: r##"let host = prompt("Which host?");
let password = prompt_secret("Password for " + host);
session.send("ssh " + host + "\r");
if session.wait_for("assword:", 15) {
    session.send(password + "\r");
}
"##,
    },
    Topic {
        title: "Messages and pauses",
        text: "log(text) and print(text) show a line in the terminal, in colour; it is \
not sent to the session. sleep(ms) waits. throw \"message\" stops the script and shows \
the message in red.",
        code: r##"log("starting");
sleep(2000);   // two seconds
if !session.wait_for("ready", 5) {
    throw "the device is not ready";
}
"##,
    },
    Topic {
        title: "Session details",
        text: "session.name is the session's name, session.host its host (or serial \
port) and session.username the user name it logs in with: its vault entry's while the \
vault is open, otherwise the session's; empty when there is none.",
        code: r##"let user = session.username;
if user == "" { user = prompt("User name for " + session.name); }
log("logging in to " + session.host + " as " + user);
"##,
    },
    Topic {
        title: "Rhai in short",
        text: "Variables: let x = 1; text: \"a\" + \"b\" + 3. Conditions: if … { } \
else { }. Loops: for x in [1, 2, 3] { }, while … { }, loop { } with break. \
Functions: fn name(a, b) { … } — a function does not see the script's variables, so \
pass session to it. Text: .len(), .contains(x), .split(\";\"), .trim() (changes the \
text in place), .to_upper(). Every function is listed in docs/SCRIPTING.md in the \
project; the full language is described at rhai.rs.",
        code: r##"fn run(s, command) {
    s.send(command + "\r");
    s.wait_for(command, 10);
    s.wait_for("#", 30);
}

for command in ["show clock", "show users"] {
    run(session, command);
}
"##,
    },
];

enum Selected {
    Topic(usize),
    Example(usize),
}

pub struct ScriptGuide {
    selected: Selected,
}

/// What the guide asks of the app.
pub struct GuideAnswer {
    /// Still open.
    pub open: bool,
    /// Open this (name, script) in the script editor, as a new script.
    pub edit: Option<(String, String)>,
}

impl ScriptGuide {
    pub fn new() -> Self {
        Self {
            selected: Selected::Topic(0),
        }
    }

    fn code(&self) -> &'static str {
        match self.selected {
            Selected::Topic(i) => TOPICS[i].code,
            Selected::Example(i) => EXAMPLES[i].source,
        }
    }

    /// Draws the window.
    pub fn show(&mut self, ctx: &egui::Context) -> GuideAnswer {
        let mut open = true;
        let mut edit = None;
        // A fixed size, within PrzmTerm's window.
        let (_, max) = crate::shell::fitting(ctx, egui::vec2(520.0, 320.0), egui::vec2(16.0, 16.0));
        let size = egui::vec2(820.0, 560.0).min(max);
        let shown = egui::Window::new(crate::theme::window_title(ctx, "Script guide"))
            .id(crate::theme::reopen_id(
                ctx,
                egui::Id::unique("script-guide"),
            ))
            .open(&mut open)
            .fixed_size(size)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    let mut pick = None;
                    ui.vertical(|ui| {
                        ui.set_width(190.0);
                        // The list scrolls in a short window.
                        egui::ScrollArea::vertical()
                            .id_salt("guide-list")
                            .max_height(ui.available_height())
                            .show(ui, |ui| {
                                ui.strong("How to");
                                for (i, t) in TOPICS.iter().enumerate() {
                                    let on = matches!(self.selected, Selected::Topic(n) if n == i);
                                    if ui.selectable_label(on, t.title).clicked() {
                                        pick = Some(Selected::Topic(i));
                                    }
                                }
                                ui.add_space(8.0);
                                ui.strong("Examples");
                                for (i, e) in EXAMPLES.iter().enumerate() {
                                    let on =
                                        matches!(self.selected, Selected::Example(n) if n == i);
                                    if ui
                                        .selectable_label(on, e.name)
                                        .on_hover_text(e.about)
                                        .clicked()
                                    {
                                        pick = Some(Selected::Example(i));
                                    }
                                }
                            });
                    });
                    if let Some(p) = pick {
                        self.selected = p;
                    }
                    ui.separator();
                    ui.vertical(|ui| {
                        let (title, text) = match self.selected {
                            Selected::Topic(i) => (TOPICS[i].title, TOPICS[i].text),
                            Selected::Example(i) => (EXAMPLES[i].name, EXAMPLES[i].about),
                        };
                        ui.heading(title);
                        // The text and the code share what the window leaves.
                        let text_height = (ui.available_height() * 0.3).clamp(60.0, 170.0);
                        egui::ScrollArea::vertical()
                            .id_salt("guide-text")
                            .max_height(text_height)
                            .show(ui, |ui| {
                                ui.label(text);
                            });
                        ui.add_space(6.0);
                        let room = (ui.available_height() - 40.0).max(60.0);
                        let mut code = self.code();
                        egui::ScrollArea::vertical()
                            .id_salt("guide-code")
                            .max_height(room)
                            .show(ui, |ui| {
                                // Read only: it is edited in the script editor.
                                ui.add(
                                    egui::TextEdit::multiline(&mut code)
                                        .code_editor()
                                        .desired_rows(16)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if crate::widgets::primary_button(ui, "Open in the Editor")
                                .on_hover_text("Make it a new script, to change, test and save")
                                .clicked()
                            {
                                let name = match self.selected {
                                    Selected::Topic(_) => String::new(),
                                    Selected::Example(i) => EXAMPLES[i].name.to_string(),
                                };
                                edit = Some((name, self.code().to_string()));
                            }
                            if crate::widgets::secondary_button(ui, "Copy")
                                .on_hover_text("Copy the script to the clipboard")
                                .clicked()
                            {
                                ui.ctx().copy_text(self.code().to_string());
                            }
                        });
                    });
                });
            });
        crate::theme::keep_placed(ctx, shown.as_ref());
        GuideAnswer { open, edit }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use przmterm_script::check;

    #[test]
    fn snippets_compile() {
        for t in &TOPICS {
            assert_eq!(check(t.code), Ok(()), "{}", t.title);
        }
        let mut g = ScriptGuide::new();
        g.selected = Selected::Example(0);
        assert_eq!(g.code(), EXAMPLES[0].source);
    }
}
