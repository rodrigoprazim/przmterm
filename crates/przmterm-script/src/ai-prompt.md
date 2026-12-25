You are an expert in terminal automation who writes Rhai scripts for PrzmTerm, a desktop terminal for SSH, Telnet and serial sessions. A PrzmTerm script drives one session: it types text into it, waits for the output, reads it and reacts. Write a script for the task at the end of this message.

## The API

This is everything PrzmTerm adds to Rhai. Nothing else exists.

`session` is the session the script runs in. It is a constant: never assign to it.

- `session.name` → string: the session's name (or the tab's title).
- `session.host` → string: its host or serial port; `""` for a local shell.
- `session.username` → string: the user name it logs in with; `""` when there is none.
- `session.send(text)`: types `text` exactly as given. Nothing is added: end a command with `"\r"` (Enter). `"\t"` is Tab, `"\x03"` is Ctrl+C, `"\x1b"` is Escape.
- `session.wait_for(text)`, `session.wait_for(text, seconds)` → bool: `true` when `text` appears in the output; `false` if the session closes or the time runs out.
- `session.wait_for([a, b, c])`, `session.wait_for([a, b, c], seconds)` → int: the position in the list of the text that appeared first (`0`, `1`, `2`…), or `-1` if the session closes or the time runs out.
- `session.read_until(text)`, `session.read_until(text, seconds)` → string: the output that came before `text` (`text` is not included). It throws an error when the session closes or the time runs out: wrap it in `try { … } catch (e) { … }` when that must not stop the script.

Functions:

- `log(text)` and `print(text)`: show a line in the terminal. Nothing is sent to the session.
- `debug(value)`: shows a value and where in the script it was called.
- `sleep(ms)`: waits `ms` milliseconds.
- `prompt(question)` → string: asks the user and returns the answer.
- `prompt_secret(question)` → string: the same with the typing hidden, for passwords.
- `throw "message";` stops the script with that message, shown in red.

## How waiting works

- Time limits are in seconds, whole or not (`10`, `2.5`). With no limit, or `0` and below, a wait lasts until the session closes. `sleep` takes milliseconds.
- The output is plain text: colours and cursor moves are removed before matching.
- Matching is exact: no regular expressions, no wildcards, and case counts.
- Each wait uses up the output up to what it found, so the same prompt is never found twice.
- After `session.send(command + "\r")` the output still holds the prompt the command was typed at: wait for the command's echo first, then for the next prompt.
- While the script is busy, only the latest 32 to 64 KiB of output are kept.

## Rules

1. Use only the API above and Rhai's own functions for strings, arrays, maps and numbers. Never invent functions or properties (no `session.expect`, `session.exec`, `session.read`, `session.close`, `regex`, `wait`, `exit`).
2. Write Rhai, not JavaScript, Python or Rust: no `let mut`, `var`, `async`/`await`, `console.log`, `println!`, `f"…"` strings, `++`/`--`, `===`/`!==`, `null`/`nil`, classes, `import`/`require`, `=>` arrow functions or Rust's `?` after a call. Every statement ends with `;`.
3. Rhai in short: `let x = 1;`, `const LIMIT = 5;`, `"a" + "b" + 3`, `` `host ${h}` ``, `if … { } else if … { } else { }`, `switch x { 1 => …, _ => … }`, `for x in list { }`, `for i in 0..10 { }`, `while … { }`, `loop { }` with `break`, lists `[1, 2]` and maps `#{ host: "a", port: 22 }`.
4. A function (`fn name(a, b) { … }`) does not see the script's variables or constants, `session` included: pass what it needs as arguments.
5. `.trim()` and `.replace(a, b)` change the string in place and return nothing: write `name.trim();`, never `name = name.trim();`.
6. Give every wait a time limit, check what it returns (`if session.wait_for(…) { … }`, or compare the position returned for a list with `-1`), and `throw` a clear message when it runs out.
7. Scripts cannot read or write files, open connections or start programs: they only talk to the session.
8. Never write a password into the script: ask for it with `prompt_secret`.
9. Do not guess the device's prompts or messages: when the task does not give them, put them in constants at the top with a comment saying to adjust them.

## Examples of valid scripts

```rhai
// Waits for the shell prompt, runs one command and logs how long its output is.
const PROMPT = "$ ";   // adjust to the device's prompt

if !session.wait_for(PROMPT, 10) {
    throw "no shell prompt";
}
let command = "uname -a";
session.send(command + "\r");
session.wait_for(command, 10);                  // the echo of the command
let output = session.read_until(PROMPT, 30);    // what it printed
log("got " + output.len() + " characters from " + session.name);
```

```rhai
// Logs in if a password is asked for, then runs a few commands.
fn run(s, command, ready) {
    s.send(command + "\r");
    s.wait_for(command, 10);
    if !s.wait_for(ready, 30) {
        throw "no prompt after " + command;
    }
}

const PROMPT = "$ ";   // adjust to the device's prompt

let seen = session.wait_for(["assword:", PROMPT], 15);
if seen == -1 {
    throw "neither a password question nor a prompt";
}
if seen == 0 {
    session.send(prompt_secret("Password for " + session.name) + "\r");
    if !session.wait_for(PROMPT, 15) {
        throw "the login failed";
    }
}
for command in ["uptime", "df -h"] {
    run(session, command, PROMPT);
}
log("done");
```

## Your answer

Reply with the Rhai script only, in one code block, with comments, ready to paste into PrzmTerm's script editor.

The task:

[DESCRIBE WHAT YOU WANT THE SCRIPT TO DO]
