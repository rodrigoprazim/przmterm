//! The script guide: how to write scripts, with snippets and the shipped
//! examples, each of which opens in the script editor to become a script,
//! and a prompt that has an AI chat write one.
//!
//! The window is a side menu and a page. The page scrolls as one piece
//! (title, text, code), so no paragraph is ever cut, and its buttons stay
//! under it.

use eframe::egui::{self, Sense, Stroke, vec2};
use przmterm_script::{AI_PROMPT, EXAMPLES};

use crate::shell::{nav_group, nav_item};
use crate::theme::{
    CONTROL_HEIGHT, RADIUS_CONTROL, SPACE_8, SPACE_12, SPACE_16, TEXT_MONO, p, title_font,
};

// The layout, in points.
/// The window's size, less if PrzmTerm's window is smaller.
const WINDOW_SIZE: [f32; 2] = [860.0, 600.0];
/// The side menu's width.
const NAV_WIDTH: f32 = crate::shell::NAV_WIDTH;
/// Between the side menu and the page.
const NAV_GAP: f32 = SPACE_16;
/// More room above a heading of the side menu after the first.
const NAV_SECTION_GAP: f32 = SPACE_8;
/// Under the page's title.
const TITLE_GAP: f32 = 12.0;
/// Between paragraphs.
const PARAGRAPH_GAP: f32 = 10.0;
/// Between the text and the code.
const CODE_GAP: f32 = 18.0;
/// Inside the code's box, around the code.
const CODE_PADDING: f32 = 14.0;
/// The code's box grows with the code down to the page's foot, then
/// scrolls inside; never less than this, where the page scrolls instead.
const CODE_MIN_HEIGHT: f32 = 160.0;
/// Under the page's end, before its edge.
const PAGE_END_GAP: f32 = SPACE_16;
/// Room on the page's right for its scroll bar.
const SCROLL_ROOM: f32 = SPACE_12;
/// Above and below the buttons, under their line.
const ACTIONS_GAP: f32 = SPACE_12;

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
one to run it in the tab in front, or use Run Script in the tab menu. A script can also \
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

/// What the side menu has chosen.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Selected {
    Topic(usize),
    Example(usize),
    Prompt,
}

const PROMPT_TITLE: &str = "Write a script with AI";
const PROMPT_TEXT: &str = "Let an AI chat write a script for you. Copy this prompt into \
ChatGPT, Gemini, Claude or another assistant, replace its last line with what the script \
should do, and send it.\n\n\
The prompt lists everything a script can use and the mistakes assistants tend to make in \
Rhai, so the script that comes back should run as it is. Read it before running it on a \
device: New Script opens the editor to paste it into, where it is checked as you type, and \
Test shows what it would type, without a device.";

pub struct ScriptGuide {
    selected: Selected,
    /// The page was just changed: it starts at its top.
    to_top: bool,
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
            to_top: false,
        }
    }

    /// The page's title and its paragraphs.
    fn page(&self) -> (&'static str, &'static str) {
        match self.selected {
            Selected::Topic(i) => (TOPICS[i].title, TOPICS[i].text),
            Selected::Example(i) => (EXAMPLES[i].name, EXAMPLES[i].about),
            Selected::Prompt => (PROMPT_TITLE, PROMPT_TEXT),
        }
    }

    /// What the box under the text holds: a script, or the prompt.
    fn code(&self) -> &'static str {
        match self.selected {
            Selected::Topic(i) => TOPICS[i].code,
            Selected::Example(i) => EXAMPLES[i].source,
            Selected::Prompt => AI_PROMPT,
        }
    }

    /// Draws the window.
    pub fn show(&mut self, ctx: &egui::Context) -> GuideAnswer {
        let mut open = !crate::theme::escape_closes(ctx);
        let mut edit = None;
        // A fixed size, within PrzmTerm's window.
        let (_, max) = crate::shell::fitting(ctx, vec2(520.0, 320.0), vec2(16.0, 16.0));
        let size = egui::Vec2::from(WINDOW_SIZE).min(max);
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
                let whole = ui.available_size();
                ui.allocate_ui_with_layout(
                    whole,
                    egui::Layout::left_to_right(egui::Align::Min),
                    |ui| {
                        ui.set_min_size(whole);
                        self.nav(ui, whole.y);
                        ui.add_space(NAV_GAP);
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), whole.y),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| edit = self.page_ui(ui, whole.y),
                        );
                    },
                );
            });
        crate::theme::keep_placed(ctx, shown.as_ref());
        GuideAnswer { open, edit }
    }

    /// The side menu, on its own background, scrolling when short.
    fn nav(&mut self, ui: &mut egui::Ui, height: f32) {
        let (rect, _) = ui.allocate_exact_size(vec2(NAV_WIDTH, height), Sense::hover());
        ui.painter()
            .rect_filled(rect, RADIUS_CONTROL, p().bg_sidebar);
        let mut nav = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink(SPACE_8))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        nav.style_mut().spacing.scroll = crate::shell::scroll_style();
        let mut pick = None;
        egui::ScrollArea::vertical()
            .id_salt("guide-nav")
            .auto_shrink([false, false])
            .show(&mut nav, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut item = |ui: &mut egui::Ui, which: Selected, label: &str| {
                    let response = nav_item(ui, self.selected == which, label, false);
                    if response.clicked() {
                        pick = Some(which);
                    }
                    response
                };
                nav_group(ui, "How to");
                for (i, t) in TOPICS.iter().enumerate() {
                    item(ui, Selected::Topic(i), t.title);
                }
                ui.add_space(NAV_SECTION_GAP);
                nav_group(ui, "AI assistant");
                item(ui, Selected::Prompt, PROMPT_TITLE);
                ui.add_space(NAV_SECTION_GAP);
                nav_group(ui, "Examples");
                for (i, e) in EXAMPLES.iter().enumerate() {
                    item(ui, Selected::Example(i), e.name).on_hover_text(e.about);
                }
            });
        if let Some(which) = pick
            && which != self.selected
        {
            self.selected = which;
            self.to_top = true;
        }
    }

    /// The page: title, text and code in one scrolling column, and the
    /// buttons under a line at its foot. Returns a script to open in the
    /// editor.
    fn page_ui(&mut self, ui: &mut egui::Ui, height: f32) -> Option<(String, String)> {
        let to_top = std::mem::take(&mut self.to_top);
        let actions_height = CONTROL_HEIGHT + 2.0 * ACTIONS_GAP;
        let body = (height - actions_height).max(60.0);
        let (title, text) = self.page();
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), body),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(body);
                ui.style_mut().spacing.scroll = crate::shell::scroll_style();
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt("guide-page")
                    .auto_shrink([false, false]);
                if to_top {
                    scroll = scroll.vertical_scroll_offset(0.0);
                }
                // How much of the page is seen (the area takes all the room).
                let seen = ui.available_height();
                scroll.show(ui, |ui| {
                    crate::theme::follow_text_selection(ui, |ui| {
                        ui.set_max_width(ui.available_width() - SCROLL_ROOM);
                        // Where the page starts, not moved by scrolling.
                        let top = ui.min_rect().top();
                        ui.label(
                            egui::RichText::new(title)
                                .font(title_font())
                                .color(p().text_primary),
                        );
                        ui.add_space(TITLE_GAP);
                        for (i, paragraph) in text.split("\n\n").enumerate() {
                            if i > 0 {
                                ui.add_space(PARAGRAPH_GAP);
                            }
                            ui.label(egui::RichText::new(paragraph).color(p().text_primary));
                        }
                        ui.add_space(CODE_GAP);
                        let used = ui.cursor().top() - top;
                        // Less the box's border and the gap egui leaves after
                        // it (its padding is inside its scrolling).
                        let room = seen - used - PAGE_END_GAP - 2.0 - ui.spacing().item_spacing.y;
                        self.code_box(ui, room.max(CODE_MIN_HEIGHT));
                        ui.add_space(PAGE_END_GAP);
                    })
                });
            },
        );
        // The buttons, under a line, never scrolled away.
        let line = ui.available_rect_before_wrap();
        ui.painter().hline(
            line.left()..=line.right(),
            line.top(),
            Stroke::new(1.0, p().border_subtle),
        );
        ui.add_space(ACTIONS_GAP);
        let mut edit = None;
        ui.horizontal(|ui| {
            // Right to left: the main button is added first, so it ends up last.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.selected == Selected::Prompt {
                    if crate::widgets::primary_button(ui, "Copy Prompt")
                        .on_hover_text("Copy the prompt, to paste into an AI chat")
                        .clicked()
                    {
                        ui.ctx().copy_text(AI_PROMPT.to_string());
                    }
                    if crate::widgets::secondary_button(ui, "New Script")
                        .on_hover_text("Open an empty script, to paste what the AI wrote")
                        .clicked()
                    {
                        edit = Some((String::new(), String::new()));
                    }
                } else {
                    if crate::widgets::primary_button(ui, "Open in the Editor")
                        .on_hover_text("Make it a new script, to change, test and save")
                        .clicked()
                    {
                        let name = match self.selected {
                            Selected::Example(i) => EXAMPLES[i].name.to_string(),
                            _ => String::new(),
                        };
                        edit = Some((name, self.code().to_string()));
                    }
                    if crate::widgets::secondary_button(ui, "Copy")
                        .on_hover_text("Copy the script to the clipboard")
                        .clicked()
                    {
                        ui.ctx().copy_text(self.code().to_string());
                    }
                }
            });
        });
        edit
    }

    /// The code (or the prompt) in a box as tall as it is, up to `max`,
    /// then scrolling inside; read only, selectable. Its scroll bars are
    /// the script editor's (thin, wider under the pointer, over the
    /// padding along the box's edges).
    fn code_box(&self, ui: &mut egui::Ui, max: f32) {
        let pal = p();
        let prompt = self.selected == Selected::Prompt;
        egui::Frame::new()
            .fill(pal.bg_input)
            .stroke(Stroke::new(1.0, pal.border_subtle))
            .corner_radius(RADIUS_CONTROL)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let scroll = if prompt {
                    egui::ScrollArea::vertical()
                } else {
                    // Long lines scroll sideways rather than wrap.
                    egui::ScrollArea::both()
                };
                scroll
                    .id_salt(("guide-code", self.selected_key()))
                    .max_height(max)
                    .content_margin(CODE_PADDING)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let id = ui.make_persistent_id(("guide-code-text", self.selected_key()));
                        let mut code = self.code().trim_end();
                        let lines = code.lines().count().max(1);
                        let mono = egui::FontId::monospace(TEXT_MONO);
                        let dark = ui.visuals().dark_mode;
                        let mut layouter =
                            |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                                // The prompt wraps; code keeps its lines.
                                let job = if prompt {
                                    egui::text::LayoutJob::simple(
                                        text.as_str().to_string(),
                                        mono.clone(),
                                        pal.text_primary,
                                        wrap,
                                    )
                                } else {
                                    crate::scripteditor::highlight(text.as_str(), &mono, dark)
                                };
                                ui.fonts_mut(|f| f.layout_job(job))
                            };
                        ui.add(
                            egui::TextEdit::multiline(&mut code)
                                .id(id)
                                .code_editor()
                                .frame(egui::Frame::NONE)
                                .desired_rows(lines)
                                .desired_width(f32::INFINITY)
                                .layouter(&mut layouter),
                        );
                        // Selecting past an edge scrolls that way, as in the
                        // script editor.
                        crate::scripteditor::follow_selection(ui, id);
                    });
            });
    }

    /// Tells the pages apart, for what each one keeps (its code's scroll).
    fn selected_key(&self) -> (u8, usize) {
        match self.selected {
            Selected::Topic(i) => (0, i),
            Selected::Example(i) => (1, i),
            Selected::Prompt => (2, 0),
        }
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

#[cfg(test)]
mod snapshots {
    use super::*;

    #[test]
    #[ignore = "writes pictures to look at"]
    fn snapshot_guide() {
        let wide = egui::vec2(980.0, 700.0);
        for (name, selected, size) in [
            ("guide-waiting", Selected::Topic(2), wide),
            ("guide-start", Selected::Topic(0), wide),
            ("guide-ai", Selected::Prompt, wide),
            ("guide-example", Selected::Example(0), wide),
            // In a small PrzmTerm window, the page scrolls.
            ("guide-small", Selected::Topic(2), egui::vec2(760.0, 480.0)),
        ] {
            let mut guide = ScriptGuide::new();
            guide.selected = selected;
            let path = crate::snapshot::snapshot(name, size, |ctx| {
                guide.show(ctx);
            });
            eprintln!("{}", path.display());
        }
    }
}
