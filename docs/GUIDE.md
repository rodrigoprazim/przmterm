# PrzmTerm user guide

How to use PrzmTerm, task by task. Two references go with it: the
[configuration reference](CONFIG.md), with every setting and file, and the
[scripting reference](SCRIPTING.md), with everything a script can do.

- [First steps](#first-steps)
- [Sessions and folders](#sessions-and-folders)
- [Connecting](#connecting)
- [Passwords: keychain and vault](#passwords-keychain-and-vault)
- [Network equipment](#network-equipment)
- [Tunnels, jump hosts and X11](#tunnels-jump-hosts-and-x11)
- [Working in the terminal](#working-in-the-terminal)
- [Tabs, splits and windows](#tabs-splits-and-windows)
- [Buttons, shortcuts and triggers](#buttons-shortcuts-and-triggers)
- [Keyword highlighting](#keyword-highlighting)
- [Logging](#logging)
- [Files: SFTP, SCP, Zmodem](#files-sftp-scp-zmodem)
- [Scripts](#scripts)
- [Commands without a window](#commands-without-a-window)
- [AI assistants (MCP)](#ai-assistants-mcp)
- [Backup, sharing and sync](#backup-sharing-and-sync)
- [Moving from another terminal](#moving-from-another-terminal)
- [When something goes wrong](#when-something-goes-wrong)

## First steps

The first time PrzmTerm starts with no settings (a new install, a new
portable copy), the **Setup Assistant** opens: seven short steps, each
optional, whose choices are all in *Settings* too. The theme, and the
terminal's colours and cursor (shape, colour, blinking) with a preview of
them, kept in the session defaults; where the
settings live (a synced folder can be chosen before any session comes
in); copy on select and the mouse button that pastes; whether every
session is logged, in which folder and with the time on each line (kept
in the session defaults); the sessions of other terminals found on this
computer, each imported with one click (or an export, from a file); the
password vault; and a few things worth knowing. *Next* keeps what a step
set, *Skip setup* leaves the rest as it is, and *Help › Setup Assistant*
opens it again at any time.

The window has the **menus** and **Quick connect** at the top, the
**side panel** on the left, the **tabs** on the right and the **status
bar** at the bottom. The side panel shows the sessions or the scripts: its
edge has a tab for each, *Sessions* above *Scripts*, and a click on a tab
shows it. *View › Session List* and *Script List* take a tab off the edge
or put it back, as *Button Bar* does the button bar; with both off there is
no side panel. The pin above the panel (lit while pinned) lets it hide: it
folds to its edge, opens over the terminal when the pointer rests on a tab
a moment (or at once on a click), and folds again a moment after the
pointer leaves (the terminal keeps its size); its pin pins it again. The
pause keeps it shut when the pointer only passes over the edge on its way
to the start of a line, and a mouse button held (a selection being dragged)
never opens it. *Settings* › *Appearance* › *Open the side panel* makes it
open at once instead, or only on a click (the shortcuts below always open
it at once). Drag its right edge, pinned or open over the
terminal, to make it wider or narrower; PrzmTerm opens with it as it was
left, pinned or not and as wide. Two keyboard shortcuts, with no key until
you give them one in *Tools › Keyboard Shortcuts*, open the session list
or the script list with the keyboard in its search: unpinned, the list
opens over the terminal and stays, the pointer away or not, until Escape,
the same shortcut again, or a session opened or a script run from it.
They do nothing for a list taken off in *View*. While the search has the
keyboard, the first session (or script) is marked, and the first match
as you type; the up and down arrows move the mark through the list,
right and left open and close the marked folder, and Enter connects the
marked session (runs the marked script, or opens or closes the folder). **Quick connect** takes `user@host:port` (also
`telnet://host` and `serial://PORT@BAUD`) and connects on Enter; its field,
after a ⚡ (a click on it puts the keyboard in the field), takes the width
the row leaves, and what is wrong with a target shows under
it. A click on the (?) after the field lists examples (one clicked goes in the field, with
the cursor at its end to edit it), and the arrow beside
the field lists what was
opened there before (the last 20), to open again with a click. A double
click on a saved session opens it.

The first tab is PrzmTerm's own small shell, not a system one: `ssh
router-lab` opens a saved session (Tab completes the name, or `Lab/Core/` for
a folder), `ssh -p 2222 admin@10.0.0.1` a host that is not saved, `telnet host
[port]` a Telnet one, and `sessions [text]` lists them. Up and Down go
through what was typed; Left and Right move in the line (Home, End,
Ctrl+A and Ctrl+E to its ends, Delete under the cursor); `help` lists the
commands. It also adds, deletes
and exports saved sessions; see [Sessions from the PrzmTerm shell](#sessions-from-the-przmterm-shell). Open another with **+**
at the end of the tabs, a double click on the free part of the tab bar, or
Ctrl+Shift+N (⌘⇧N on macOS).

A session's or folder's *Description* (in its settings) shows when the
pointer rests on it in the session list, and the search above the list finds
it too.

The menus (in the window's top bar on Windows and Linux, in the menu bar on
macOS) hold every command, with its keyboard shortcut beside it:

| Menu | What is in it |
| --- | --- |
| File | New session, folder and tabs; restore or import, import from another terminal; back up; close the tab |
| Edit | Copy, paste, select all; find and highlights |
| View | Session list, script list, button bar and keyword colours (ticked while shown), zoom, splitting (and closing one pane of a split tab), next and previous tab |
| Session | Reconnect, disconnect, clone, session settings; logging; file browser and transfers; BREAK, reset terminal, send to all, font and colours |
| Tools | Settings, password vault, keyboard shortcuts; the script manager, a new script, run and stop a script; the settings folder |
| Help | Script guide, diagnostics, updates, the project's page, About |

On Windows and Linux, Alt and a menu's first letter opens it (Alt+F
*File*, Alt+E *Edit*, Alt+V *View*, Alt+S *Session*, Alt+T *Tools*, Alt+H
*Help*; the letters are underlined while Alt is held). Up and Down go
through its entries, Enter picks one, Left and Right go to the next menu
and Escape closes it. A keyboard shortcut of yours on the same keys comes
first, and the keys open no menu while a dialog is open.

The **+** above the session list makes a session or a folder, or imports.

## Sessions and folders

A session is a file, and a folder of sessions is a directory, in the
**settings folder**: `$PRZMTERM_HOME` when it is set, *PrzmTerm Data*
beside a portable copy (the portable Windows program, or a copy with a
file or folder named `portable` next to it), the folder chosen in
*Settings* › *General* › *Settings folder* (see [Several computers](#several-computers)), or
by default:

| OS | Directory |
| --- | --- |
| Linux | `~/.config/przmterm` |
| macOS | `~/Library/Application Support/PrzmTerm` |
| Windows | `%APPDATA%\PrzmTerm` |

```text
przmterm/
  defaults.toml           # global defaults
  sessions/
    core-sw-01.toml
    Cisco/
      folder.toml         # inherited by everything in Cisco/
      edge-rtr-01.toml
```

Each session takes what it does not set from its folder, the folders above,
and then the **global settings** (*Settings* › *Session defaults*). Set something once on a folder (a user
name, a keyword set, a log) and every session in it follows. Every key is in
the [configuration reference](CONFIG.md).

A session that is open takes its changed settings as soon as they are
saved (in the session, its folders or the global settings): the font and
colours, history size, keyword set, triggers, anti-idle, SCP shell,
logon script and auto-reconnect. A log that is running keeps its file, so
nothing is split off: a new log folder or name is used once the log is
stopped and started again (or at the next connection). Settings of the connection itself (host,
port, user, protocol, credential, key, jump host, tunnels, X11, keepalive,
terminal type) are used when it reconnects; the message after saving
names the sessions this applies to.

Sessions can also be created and edited from the app: **+** next to
*Sessions* (or *File* › *New Session*), or right-click a session for
*Edit*, *Duplicate*, *Color* (its icon's colour, as a script's) and
*Delete*. Right-click
a folder to add a session or subfolder there, rename it, give it a colour
(*Color*, also in its settings), edit the settings its sessions inherit, or
delete it. Right-click the free space below the list for a new session or
folder at the top level, *Expand all*, *Collapse all*, *Reload*, the
session defaults and the settings folder. Folders closed stay closed the next
time PrzmTerm starts. Deleting a folder can keep what is in
it: its sessions and subfolders move up a level and keep the folder's
settings (written into each), so they connect as before. One whose name is
already in the folder above takes ` (2)` (or the next free number).

### The settings windows

*Tools* › *Settings* (⌘, on macOS) holds PrzmTerm's own settings (*General*:
updates, the settings folder, backup, the vault, shortcuts and the detailed
log; *Appearance*; *Mouse*; *Tabs*) and, under *Session defaults*, the global
settings every session inherits. The gear above the sessions opens it at
the session defaults. A session's or folder's settings (right-click ›
*Edit* or *Folder settings*) have the same pages:

| Page | What is on it |
| --- | --- |
| Connection | Name, folder, description, protocol, host, port; *Keep alive*: keepalive, auto reconnect, anti-idle |
| Authentication | User name, vault entry, key file, saving the password; *Advanced*: debug login |
| SSH | Jump host, X11, tunnels; *Advanced*: legacy algorithms, SCP shell |
| Serial port | Baud rate and the line (folders and defaults; a serial session has them on *Connection*) |
| Terminal | Terminal type, Backspace, scrollback (up to 128,000 lines), font, colours, cursor |
| Keywords | The keyword set, and the sets themselves |
| Automation | Command after login, logon script, triggers |
| Logging | Log to file, folder, file name |
| AI access | What an assistant may do, blocked commands |

What is changed stays a draft until *Save* (or Enter); the footer says when
there are unsaved changes, and *Cancel*, Esc or × ask before throwing them
away. A value that cannot be saved (a port of 70000, a key file that does
not exist) is marked in red under its field, with a red dot on its page in
the side menu, and *Save* waits until it is fixed. An empty field takes the
value shown in grey; ↺ (*Use the inherited value*) says where it comes from,
and *Restore defaults* clears the whole page shown.

The *Folder* list in a session's settings shows every folder as a tree, with
a search (Enter takes the first folder found). *New folder in …* at its
bottom names a folder inside the one selected; it is made only when the
session is saved, so Cancel leaves nothing behind.

When a settings file has a problem (a session without a host, a typo in a
file edited by hand, a setting from a newer version), a warning under the
session list says how many. Click it for the list: each file, what is
wrong, and what can be done: *Edit* a session that is not listed until it
is fixed, *Remove them* for unknown settings, *Open* the file, *Show in
folder* or *Delete* it; *Reload* reads the files again after fixing one by
hand.

Global defaults live in `defaults.toml` (⚙ next to *Sessions* in the app).
Changing them asks which existing sessions take the new values: those that
use the default (sessions with their own value keep it), all of them
(their own values for those settings are removed), or only new sessions
(PrzmTerm writes the old value into the existing ones).

Unlock the padlock next to *Sessions* to drag sessions and folders (by the
dots before their names) onto another folder, or to the top level.

While it is unlocked, a click picks a session or folder; Ctrl+click
(⌘+click on macOS) adds or takes one away, and Shift+click picks the rows
from the last one picked. Right-click one of several picked for
**Delete N items…**, asked once for all of them (with the choice to keep
the sessions of picked folders); drag one of them to move them all. What
is inside a picked folder goes with it. Esc (with the pointer on the
list), a click on the free space below or locking again lets the picks
go; a search lets go of what it hides.

The row whose right-click menu is open stays lit, so you can see whose
menu it is.

A sample tree is in [examples/config](../examples/config). Try it with
`PRZMTERM_HOME=examples/config cargo run`.

## Connecting

Open a saved session with a double click (or *Connect* in its right-click
menu), or type the address in Quick connect. Host key questions, `login as:`, passwords, key passphrases and two-factor
prompts appear in the terminal, as with OpenSSH. Authentication tries, in
order: ssh-agent (Pageant or the OpenSSH agent on Windows), the session's
`identity_file`, `~/.ssh/id_ed25519`, `id_ecdsa`, `id_rsa`, keyboard-interactive
and password.

Passwords are never written to session files. After a typed password works,
PrzmTerm offers to save it in the OS keychain (Keychain on macOS, Credential
Manager on Windows, Secret Service on Linux); right-click a session to forget it.
On macOS, builds not signed with an Apple Developer ID (development builds
and the releases) make the system ask for your login keychain password (your
Mac account password) after each rebuild or update; choose *Always Allow*.

### Why did the login fail?

Turn on **Debug login** in the session editor (or `debug = true` in the
session file), or type `-v` before the target in Quick connect
(`-v admin@10.0.0.1`). Each step then shows in the terminal in cyan, like
`ssh -v`: the addresses tried, the server version and algorithms, the host key
and the known_hosts file it was found in, every key, password and
keyboard-interactive attempt with the server's answer and the methods it still
allows, and the reason the server gave if it disconnected.

### Keepalive, reconnect and anti-idle

Sessions send a keepalive every 30 s (`keepalive`, 0 turns it off). With
**Auto reconnect** on (`auto_reconnect = true`), a pane whose connection drops,
or cannot be made, tries again after 2, 5, 10, 20 and then every 30 seconds,
on the same screen. Enter reconnects at once; Ctrl+C stops the retries. A
normal logout or a rejected login never triggers it.

Some devices close a session when nobody types, whatever the keepalives.
**Anti-idle** (*Connection* page of the settings, under *Keep alive*) sends a text after that many
seconds without typing: one character, sent as it is with no Enter after it
(`anti_idle = ' '`), with `anti_idle_interval = 60` (the default;
0 turns it off). It keeps going while the window is minimized or hidden,
waits until an SSH login is over, and applies to quick connects when set in
the global settings; a change reaches open sessions at once. SecureCRT's
"Send string" setting is imported.

### A command after the login

**Command after login** (*Automation* page, `login_command`) is typed, with
Enter, once an SSH login is over and the prompt is up (the output has been
still for a moment), each time the session connects, reconnects included:
`sudo -i`, `tmux attach`, `cd /var/log`… The shell stays open afterwards.
It is saved as plain text, so it is no place for a password. For more than
one command, or to answer questions, use a logon script (see
[Scripts](#scripts)).

### Host keys

Accepted host keys go to `known_hosts` in the configuration directory (OpenSSH
format). `~/.ssh/known_hosts` is also consulted, read-only. If a host's key
changes, PrzmTerm refuses to connect and shows the old and new fingerprints.
The kind of key already recorded for a host is asked for first. If the host
offers a key of a kind not recorded while another is (an ECDSA key where an
Ed25519 one is known), PrzmTerm warns that the keys changed or someone may be
in between, and asks *Trust the new key anyway?*: check its fingerprint
first. `przm run --accept-host-key` does not answer that question.

## Passwords: keychain and vault

*Tools* › *Password Vault* creates an encrypted vault of
user names, passwords and key passphrases, opened with a master password
(it cannot be recovered, so keep it safe). Give a session or a whole folder
an entry under *Vault entry* in its settings: its user name replaces the
session's, its password is used before the keychain's, and its passphrase
opens encrypted key files. When the password of many devices changes, edit
one entry.

The vault is `<config>/vault.toml`. It can be copied to another machine and
opened there with the same master password; backups include it, still
encrypted. Opening a session that uses the vault asks for the master
password once per run; *Lock* in the vault window asks again next time.
Sessions without an entry keep using the system keychain.

The vault window lists the entries with how many sessions and folders use
each; find one by its name or user name, and change or delete it with the
pencil and the bin at its end. The **key passphrase**, under *More* in an
entry, is only for SSH keys protected by a passphrase (*Key file* in a
session's *Authentication*): it opens the key file on this computer and is
never sent to the server; leave it empty for logins with a password.

Buttons and shortcuts can type a vault entry's password too: see
[Buttons](#buttons).

## Network equipment

### Telnet and serial

Quick connect also takes `telnet://host[:port]` and `serial://PORT[@BAUD]`,
for example `serial:///dev/ttyUSB0@115200` or `serial://COM3`. Telnet
negotiates echo, window size (updated on resize) and terminal type; the login
happens in the terminal. Serial sessions set baud rate, data bits, parity,
stop bits and flow control; the session editor lists the ports it finds
(on macOS the `/dev/cu.*` devices). On Linux your user needs to be in the
`dialout` group to open serial ports.

**Send BREAK** (Ctrl+Shift+B, ⌘⇧B, the *Break* button in the status bar, or
the right-click menu) holds the serial line in break for 300 ms, or sends
Telnet's BREAK command, e.g. for ROMMON password recovery.

### Old equipment

Switches and routers that only know old SSH algorithms connect as they are:
**Legacy algorithms** is on unless turned off (`legacy_algorithms = false`),
so SHA-1 key exchange, CBC and 3DES ciphers, HMAC-SHA1 and DSA host keys are
offered after the modern ones, which a modern server always picks. A
connection that ends up on old ones shows a **legacy** badge in the status
bar and a warning sign on its tab. With the option off, the error names the algorithms
the server offers.

## Tunnels, jump hosts and X11

### Tunnels and jump hosts

```toml
jump_host = "bastion"        # a saved session, or "user@host:port"

[[forward]]                  # ssh -L
listen = "5432"              # 127.0.0.1:5432 here…
target = "db.internal:5432"  # …reaches this, from the server's side

[[forward]]                  # ssh -R
type = "remote"
listen = "8022"              # port on the server…
target = "localhost:22"      # …reaches this, from here

[[forward]]                  # ssh -D
type = "dynamic"
listen = "1080"              # SOCKS 4/5 proxy here
enabled = false              # kept, not opened
description = "lab proxy"
```

The editor has the same under *Jump host* and *Tunnels*. A jump host's own
`jump_host` is followed too, so chains work. Tunnels open after login and
close with the session.

Each tunnel in the editor has a box that switches it on or off and a
description under it. Several can be kept for one port, but only one of
them on: switching one on, or typing a port another switched-on tunnel
takes, switches the other off and says which. Local and SOCKS tunnels take
their port on this computer, remote ones on the server, so a local and a
remote tunnel on the same port can both be on. Tunnels imported from
another terminal bring their names as descriptions.

### X11 forwarding

**X11 forwarding** (`x11_forwarding = true`) works like `ssh -Y`: programs
started on the server (`xclock`, `wireshark`, installers) open on this
computer. It needs a local X server: XQuartz on macOS (log out and in once
after installing it), VcXsrv or similar on Windows; Linux desktops have one.
PrzmTerm uses `$DISPLAY` (default `:0`, or `localhost:0` on Windows) and the
display's cookie from `xauth`; the server only ever sees a random stand-in.

Turn it on only for servers you trust. Programs that reach this computer's
X server this way are trusted by it: one on a compromised server could read
what you type in other X windows or take pictures of them, as with
`ssh -Y`.

## Working in the terminal

| Action | Linux / Windows | macOS |
| --- | --- | --- |
| New tab (same session, no new login) | Ctrl+Shift+T | ⌘⇧T |
| New PrzmTerm tab (to connect to another host) | Ctrl+Shift+N | ⌘⇧N |
| Split: grid / side by side / stacked | Ctrl+Shift+G / D / E | ⌘⇧G / D / E |
| Close tab | Ctrl+Shift+W | ⌘⇧W |
| Next / previous tab | Ctrl+Tab / Ctrl+Shift+Tab | same |
| Tab 1 to 9 (when turned on in *Settings* › *Tabs*) | Alt+1 … Alt+9 | ⌘1 … ⌘9 |
| Copy | Ctrl+Shift+C, or Ctrl+C with a selection | ⌘C |
| Paste | Ctrl+Shift+V or Ctrl+V | ⌘V |
| Scroll back | wheel, scroll bar, Shift+PageUp/PageDown, Shift+Home/End | same |
| Send BREAK (serial, Telnet) | Ctrl+Shift+B | ⌘⇧B |
| Hide / show the session list | Ctrl+Shift+S | ⌘⇧S |
| Zoom the pane's font in / out | Ctrl+wheel, Ctrl+= / Ctrl+- | ⌘+wheel or pinch, ⌘= / ⌘- |
| Reset the zoom | Ctrl+0, or ⟲ in the status bar | ⌘0, or ⟲ |
| Find in the session | Ctrl+Shift+F, or the magnifier in the status bar | ⌘F |
| Session defaults (the global settings) | the gear above the sessions | same |
| Settings (PrzmTerm's and the session defaults) | *Tools* › *Settings* | ⌘, |

Zooming changes the font of the pane under the pointer (the keys: the
active pane), a point at a time, and is not saved. While a pane is zoomed,
the status bar shows its size and the reset arrow, which goes back to the
size it had. To keep a size, set it in *Font, Colors and Cursor*.

Drag to select, double-click selects a word, triple-click a line.
Shift+click, or Shift and a drag, carries the selection to that point.
Dragging past the top or the bottom scrolls, faster the farther out. To
select a long output from its start to its end, start the drag at the top
and type any key with the button still down: the view goes to the bottom,
the selection keeps its start, and what you typed is sent when you let go,
leaving the selection there to copy. Right-click
opens Copy / Paste, Find and Highlight (the text selected, when there is
one), Select all, the three Clear entries and Reset terminal. Text with
line breaks is shown before it is pasted, to check or edit it (*Settings* ›
*Mouse* › *Check pasted text* says from how many line breaks, or turns it
off). Control characters in pasted text (Esc, Ctrl+C and the like) are left
out; Tab and line breaks stay. Buttons and shortcuts still send them.

**Clear scrollback**, **Clear screen** and **Clear screen and
scrollback** (also in the *Edit* menu, with no key until you give one in
*Keyboard Shortcuts*) empty PrzmTerm's own copy only: nothing is sent to
the server and the session's log keeps everything. *Clear screen* keeps
the line you are typing on, at the top. While a full-screen program (vim,
less, top) is drawing, the two that empty the screen are greyed out: it
would draw it all again at once; *Clear scrollback* still works.

**Reset terminal** undoes what a program left set when it did not end
cleanly (or a file of escape sequences was shown with `cat`): its screen
stays, the mouse wheel sends arrow keys, only part of the screen scrolls.
The text and the history stay, and nothing is sent to the other side, so it
works on equipment without a shell too (`reset` or `printf '\ec'` do the
same from a Unix shell). It is also in the tab's right-click menu, for
all of the tab's panes (and when the right button pastes, the terminal has
no menu), and can have a shortcut in *Keyboard shortcuts*.

*Settings* › *Mouse* has the mouse options, for the whole app, all off
until chosen but the last:

- *Copy on select*: what is selected is copied at once.
- *Paste with*: *Off*, the *Middle* or the *Right* button. With the right
  one the terminal has no right-click menu.
- *Hide the pointer* while typing, until it moves.
- *Open web addresses* with Ctrl+click (⌘+click): the pointer turns into a
  hand over an address while Ctrl (⌘) is held.
- *Triple-click* selects the line with its line break.
- *Check pasted text* (on, from 1 line break): pasted text, by the keys
  or the mouse, with at least that many line breaks is shown to check
  first. Off, everything is pasted at once, and each line runs as a
  command.
- *Pause after each pasted line* (5 ms): pasted text goes a line at a
  time, each waiting this long after its Enter, so that a slow device
  takes every line; 0 sends it all at once.

Dialogs can be used from the keyboard: Tab and Shift+Tab go from control to
control (the one with the keyboard is ringed in blue) and Space presses or
switches it.

*Backspace sends*, on the *Terminal* page of the session settings, is `^H`
(BS), as in SecureCRT: shells erase with it, and Huawei VRP and Nokia
equipment need it (they read `^?` as "delete the character under the
cursor"). `^?` (DEL, what Linux terminals send) is for the rare program that
erases only with it, such as `cat` or a script's `read`, which show `^H`.

*Font, Colors and Cursor* in a tab's menu picks the font (the built-in one or
any installed monospace font), its size, the terminal's background and text
colours, the cursor (block, underline or bar), its colour and whether it blinks;
*Save* keeps them for the session. They are also in the session settings
(*Terminal* page), so a folder or the defaults can set them for many sessions.

*Settings* › *Appearance* switches the interface between dark and light, or
follows the system's mode, as soon as it is chosen (*Cancel* takes it back).
The terminal keeps its own colours whichever is chosen.

*Transparency*, on the same page (macOS and Linux; not on Windows yet),
lets the desktop show through the terminal, the tab strip and the pinned
session list; text, menus, the bars and dialogs stay solid, and so does the
session list when it opens over the terminal. *Opacity* goes from 60 % to
100 %; *Behind other windows* keeps the window see-through, or turns it
solid while another window is in front. It all changes at once. On Linux it
needs a desktop that composites its windows; without one the window stays
solid.

On macOS the PrzmTerm menu in the menu bar also has *About PrzmTerm*,
*Settings* and the other app windows (shortcuts, vault, settings folder),
beside the same File, Edit, View, Session, Tools and Help menus as elsewhere.

## Tabs, splits and windows

The split icons at the top right join sessions open in other tabs to the
current one: *Split Right* (side by side) and *Split Down* (stacked), and
**⋯** for *Grid (two per row)*; then tick the sessions (several at once);
they move into this tab. To see one session twice, clone it first (*Clone
Session* in the tab menu). In a split tab the **⋯** menu rearranges the
panes, moves the active pane to a tab of its own or
separates them all into tabs again. Each pane shows its session's name, and
connected sessions have a green plug before their icon in the session list,
the icon keeping its colour (a terminal for SSH, a screen for
Telnet, a cable for serial, a laptop for a local shell).

A tab of a connection starts with an icon: a green plug while connected, a
red unplugged one once the connection has ended. A tab you are not looking
at tells you when output comes: a green pulse while it is coming in, then a
green bell once it stops (the command you left running has finished, say)
until you open the tab. Split panes show the same icon in their caption.

In a split tab, **Send to all** in the status bar sends what you type to
every pane of the tab (after a warning) until you turn it off.

In a split tab, drag a pane by its caption onto another to swap them, or
right-click the caption to move it left or right.

*Settings* › *Tabs* decides:

- what the bar does with **tabs that do not fit**: *One row* (the
  default) keeps it to a row that scrolls, with the mouse wheel or the
  **‹ ›** arrows at its end, and a **⌄** list of every tab beside them,
  with their connection icons; the tab you go to is scrolled into sight.
  *More rows* gives it more rows, where every tab takes the same width so
  the rows line up, long titles end in **…**, and the active tab on an
  upper row is a box outlined in the accent colour;
- the **active tab's colour**: *Default* is its terminal's background, so
  the tab and the terminal read as one; *Custom* takes a colour of your
  own, its title black or white to read on it, and its icons darker or
  lighter in their own colour when it is too close to the tab's;
- what a **double click on a tab** does: nothing (the default), close it,
  clone it (a new connection of its session in a tab of its own), clone it
  to a new window, move it to a new window, reconnect it (a disconnected
  one) or rename it. A double click on the empty bar opens a new tab;
- whether closing a tab, a pane or the window with a **connected session**
  asks first (on);
- whether opening a session that has a **disconnected tab** reconnects in
  that tab instead of opening another (on);
- whether tabs of the same session are **numbered** while more than one is
  open, *router (1)*, *router (2)*: each keeps its number when tabs move,
  join a group or others close, and a new one takes the lowest free number
  (on);
- whether **Ctrl+Tab goes to the tab used last**, as Alt+Tab does between
  programs: press Tab again with Ctrl held to go further back (off: Ctrl+Tab
  goes to the next tab on the right);
- whether **Alt+1 to Alt+9** (⌘1 to ⌘9 on a Mac) go to that tab (on on a
  Mac; off on Windows and Linux, where Alt+number also reaches the shell).

Drag a tab along the tab bar to move it; a line shows where it will go.
Dropped among the tabs of a group it joins the group; dragged away from
its group it leaves it.

**Tab groups.** *Group › New Group* in a tab's menu starts a group: its tabs
sit together after a coloured label, each with a bar of its colour, and *Group › Add to …* puts more tabs in
it. Clicking the label offers *Send Command to Group* (one or more commands,
to every connected session of the group, with Enter after each line),
*Rename Group*, *Ungroup* and *Close Group*.

**Windows.** *Window › Move to New Window* opens the tab in a window of its
own, the connection and all; *Clone to New Window* opens a second connection
to the same session there; *Move to Main Window* brings it back. Other
windows have their tabs and panes; dialogs and the session list stay in the
main one. Closing a window closes its tabs (asking first if any is
connected).

**Locking.** *Lock* hides a tab's screen behind a password: nothing is typed
into it, it does not close, and its session cannot be cloned or browsed until
the password is given again. The connection stays up and keeps receiving.
The password is only kept in memory (as an Argon2 hash).

## Buttons, shortcuts and triggers

### Buttons

**▤ Buttons** in the status bar shows the button bar: groups of buttons (one
per device type, say) that send commands. The list at the left of the bar
picks the group; **⋯** next to it renames,
adds or deletes groups, or shows or hides all the group's tooltips. The bar
is one row: buttons that do not fit are in the list of the **›** at its
end, each with a square of its colour. **+** on the bar adds a button; right-click a button to edit, move or delete it, give
it a colour (*Color*, also in its editor, with any other colour from the
picker), or turn its tooltip off. A coloured button's text is black or white,
whichever reads. A button sends to the current session. In
the text, `\r` is Enter, `\t` Tab, `\e` Esc, `\n` a line feed and `\p` a
one-second pause. **Vault ▾** next to the text adds `{vault:NAME}`, which
types the password of that [vault](#passwords-keychain-and-vault) entry
(`{vault:NAME:username}` its user name): the button keeps only the entry's
name, and the vault is unlocked first if it is locked. Shortcuts that send
text take the same.

**Only when** keeps a button from typing at the wrong place: a regular
expression for the prompt the button answers, matched at the end of the
line, right before the cursor (trailing spaces aside). `(?i)password:|senha:`
suits a button that types a password; `]#` matches `[root@host ~]#`, while
`]` alone does not, since that line ends with `#`. `.*` reaches further
back: `(?i)password.*:` also matches `[sudo] password for root:`. Pressed
anywhere else, the button sends nothing and the status bar says so, and the
vault is not even asked for. The check is made when the button is pressed;
`(?i)` makes it ignore case. The dialog warns when a button types from the
vault without it.

Changing a button or shortcut that types from the vault asks for the master
password, even while the vault is open: opening it to edit, or saving one
that newly types from the vault. Pressing it never asks (beyond unlocking a
locked vault). This guards the app, not the file: anyone who can edit
`buttons.toml` can still change it there. Buttons are kept in
`<config>/buttons.toml`:

```toml
[[group]]
name = "Cisco"

[[group.button]]
label = "Save"
send = 'copy run start\r\p\r'   # single quotes keep the backslashes
description = "Saves the running configuration"
```

### Keyboard shortcuts

These are the built-in shortcuts. *Tools* › *Keyboard Shortcuts* lists
**PrzmTerm's commands**, each with its keys or none: the pencil changes them
or, with *No Shortcut*, takes them off (a command is never deleted). Under
them, **your shortcuts**: *New Shortcut* makes a key send text (`show ip
interface brief\r`), run an app command, run a script or press a button;
these have a pencil and a bin. *New Shortcut* starts by asking for the keys:
press them in the *Record Keys* window (Esc cancels; the dialog then reminds
you that the shortcut still needs a key). *Record* opens that window again.
They are kept in
`<config>/keymap.toml`:

```toml
[[key]]
keys = "F5"                    # Cmd is ⌘ on macOS and Ctrl elsewhere
send = 'show ip interface brief\r'

[[key]]
keys = "Alt+1"
script = "cisco-show.rhai"

[[key]]
keys = "Cmd+Shift+T"
command = "new_tab"
```

### Triggers

A trigger types an answer when some text shows up: `--More--` → space,
`[confirm]` → Enter, a second device's prompt → a command. Set them under
**Triggers** in the session, folder or global settings, or in the file:

```toml
[[trigger]]
match = "--More--"
send = ' '

[[trigger]]
match = '\[confirm\]$'     # a regular expression
regex = true
send = '\r'
once = true                # only the first time per connection
```

Triggers are saved as plain text, so leave passwords to the keychain.

## Keyword highlighting

A keyword set colours words and patterns in the output: `up` green, `down`
red, IP addresses, MAC addresses… It is optional: none is made unless you
make one. The *Keywords* page of the session, folder or global settings has
both: *Keyword set* at the top is the one this session uses (`keywords =
"CORES"`; a set that is gone shows as *not found*), and *Keyword sets* below
edits the sets, with a live preview. *Editing* picks the set to edit (which
does not choose it for the session) and says which sessions use it; *New
set* makes one; *Rename…* gives it a new name; changes are saved with the
settings. *Delete…* asks first; deleting a set takes it out of the sessions
and folders that chose it, and renaming one renames it there. The rules
are in one box: *Match case* and *Find a rule* at its top (the help mark
beside *Rules* says how overlaps and whole words work), *Add rule* at its
foot.

To read the output plain for a while, *View › Keyword Colors* (ticked while
they show; it can have a key in *Keyboard Shortcuts*) takes the keyword
colours off the tab in front, its panes and what is already on screen; the
colours the device sends itself stay. *Keyword colors off* shows in the
status bar until you click it, choose the entry again, or the session
reconnects. For good, take
the set off the session in its settings.

Sets are files in `<config>/keywords/<name>.toml`:

```toml
[[rule]]
text = "down"                 # whole word: also "link-down", not "downtime"
color = "#ff0000"

[[rule]]
text = "admin-down"           # longer matches win over "down"
color = "#ffff00"

[[rule]]
regex = '\b\d{1,3}(\.\d{1,3}){3}\b'
color = "#ff55ff"
bold = true
```

Keyword lists come in with *Import from Another Terminal*, and open
sessions that use them highlight with them at once. Only text the remote side left uncoloured is
recoloured, so `ls --color` or `vim` keep their own colours.

### Highlights of one session

For troubleshooting, mark text in one session only, while it is open:
**Highlights** in the status bar, or select the text, right-click ›
*Highlight "…"*. Each highlight has its text (found anywhere in a line;
with **.\*** a regular expression, with **Aa** matching case), a colour, and
*Text* (only the text) or *Line* (the whole line). They are painted over the
program's own colours, show as marks on the scroll bar, and change as you
type. With the bell on, the tab shows a marker in the highlight's colour
when the text turns up while you are on another tab, so a `tail -f` can run
in the background. Nothing is saved: *Save as keyword set…* keeps them as a
keyword set, to choose in other sessions.

### Finding text

Ctrl+Shift+F (⌘F on macOS), the magnifier in the status bar or
right-click › *Find* opens the find bar. It searches the session's history
and screen as you type, marks every match (also on the scroll bar) and
counts them. Enter goes to the older match, Shift+Enter to the newer; the
count follows new output. **Aa** matches case, **.\*** takes a regular
expression, and the marker button turns the search into a highlight. In a
split tab the grid button searches every pane instead of only the one with
the keyboard. Esc closes the bar.

## Logging

Every connection is logged from the start unless **Log to file** is turned
off in a session's (or a folder's, or the global) *Logging* page. A logged
tab shows the log icon (teal, the log button's colour), with the file in
its tooltip, and the status bar's log button shows the file's name on teal
(or *Not logging*); click it to stop or start
logging the current pane (*Session* › *Start Logging*, or the *Start / stop
the log* shortcut command).

The *File name* list offers the session's name with the date and time
(the default, `session-20261130-174903.log`), the same with separators,
one file per session per day, or the host instead of the session's name;
*Custom* takes your own, with the session's name, the host, the date and
the time (the (?) beside it lists the codes). A relative name goes in the
*Folder* (`<config>/logs` by default). The log holds the text as shown,
without colours or escape sequences. The codes are listed in the
[configuration reference](CONFIG.md#log).

**Timestamp each line** starts every line with the time it arrived:
`[2026-11-30 17:49:03] router# show clock`. The *Format* list has the
date and time, the same with milliseconds, the time alone and ISO 8601;
*Custom* takes strftime codes (`[%H:%M:%S]`), with the codes behind its
(?) and an error under it for one it does not know. A line that arrives
in several parts has the time of its first part, empty lines are stamped
too, and the log's start and end lines are not. *Time zone* picks local
time or UTC, for the stamps and for the date and time in the file name.
A preview shows a line as it will be written. Logging changes apply to
logs started after saving.

Right-click the log button for more:

- *Log to File* logs the current pane to a file you name, anywhere,
  from now on. It is for this pane only and is forgotten when it closes;
  the session's own log settings do not change. Stopping and starting the
  log again adds to the same file.
- *Save History As* writes what the pane's history and screen hold now
  to a text file.

## Files: SFTP, SCP, Zmodem

### SFTP

*File Browser › SFTP* in a tab's menu, the folder icon at the top right
(beside the split icons, for the session shown), or an SSH session's menu
in the list (it connects first if needed) opens a file browser on the
same connection, without logging in again. Double-click a folder to open it and a file to download
it; *Download* takes several files or whole folders. *Upload files*,
*Upload folder* or dropping files on the window sends them to the folder
shown. Transfers run in the background with a progress bar and *Cancel*.
Right-click a file or folder for its menu: *Open* (folders), *Download*,
*Rename*, *Delete*, *Copy Path* and *Copy Name*, and the folder's *New
Folder*, *Upload Files*, *Upload Folder* and *Refresh*. It acts on the
selection; right-clicking something not selected selects it first. The
empty part of the list has the folder's menu, with *Copy Folder Path*.

A click on the list gives it the keyboard (until you click the terminal):
typing the start of a name selects the first file or folder with that
start and scrolls to it (a pause of a second starts a new search), the
up and down arrows move the selection, and Enter opens the folder or
downloads the file.

Click a column's header to sort by it (name, size, date or permissions),
again to reverse; folders stay on top. Drag the line between two headers
to resize the columns; double-click it for the first widths. The window
opens in the middle and keeps the size you give it.

### SCP, also as root

*File Browser › SCP* (same menus) opens the same file browser as SFTP,
over SCP on the same connection: folders are listed with `ls` and changed
with `mkdir`, `rm` and `mv`, and files move with `scp`, as in WinSCP's SCP
mode. The commands run in the session's **SCP shell** (session settings,
*Shells ▾*: *Default* is the login shell; `/bin/bash`, `/bin/ksh`, or
`sudo su -` and `su -` to work as root — the same as typing `sudo su -`
first). When the shell asks for a password, the browser asks for it once.
If the shell cannot start (`sudo su -` on a host without sudo, say), the
browser says why and offers *Open without the SCP shell*: it then works as
the user logged in, with that user's permissions, and says so at its top;
closing the window gives up.
**Transfer** › protocol *SCP* sends or fetches files the same way, beside
the terminal, with the progress in the status bar. The other side needs
`scp`; with the *Default* shell nothing else is typed, so routers and
switches with an SCP server work too.

### Xmodem, Ymodem and Zmodem

For serial consoles and hosts without SFTP. Run `sz file` on a Unix host and
PrzmTerm asks where to save it (Downloads first; *Cancel* refuses the
files); run `rz` and PrzmTerm asks which files to send. Since a host, or a
file shown with `cat`, can start Zmodem too, *Settings* › *General* ›
*Zmodem downloads* can also save them straight in Downloads or refuse them
all. Files asked for from **Transfer** go where you chose, without asking. `rz` and `sz` come from the lrzsz package (`dnf install
lrzsz`, `apt install lrzsz`); without it, use SFTP. Routers, switches and
OLTs do not have it. For a device (a bootloader waiting for firmware, say) use
**Transfer** in the status bar (tabs *Send* and *Receive*): choose the protocol and
the files, with *Start the other side for me* off. The status bar shows the
progress and *Cancel*. Zmodem streams and is much faster over a network;
Xmodem and Ymodem wait for an answer after each block.

## Scripts

Scripts are [Rhai](https://rhai.rs) files (`.rhai`) that drive a session:
they type commands, wait for the answers, read them and react. They are kept
in `<config>/scripts/`, in folders if you like. Run one from the **Scripts**
tab of the side panel (below *Sessions* on the panel's edge: double-click a
script, or its run button), with *Run Script* in the tab menu, put it on a button or a
shortcut, or give a session a **Logon script** that runs each time it
connects. **Stop** in the status bar stops it.

The **Scripts** tab (*View › Script List*) lists the scripts
folder as the session list does: open
and close folders, *Find a script*, **+** for a new script or folder, the
lock to drag scripts and folders between folders, and right-click for the
rest: *Color* gives a script's icon a colour, or a folder its colour, as in
the session list (kept in `scripts/.colors.toml`). Pointing at a script shows the run button (run it in the tab in front), the pencil
(edit) and the bin. Moving or renaming a script updates the buttons that run
it; sessions that run it as their logon script are named, to change by hand.

The pencil (or **+** › *New script*, or *Tools › Script Manager*) opens the
**script editor**. Its *Script* list, at the top, opens any other script (or
a new one) in the same window, asking first if there are unsaved changes.
Then the name,
folder and the script, checked as you type (an error is shown with its line,
in red). **Test**, beside it, runs the script without a device: it asks the
script's questions (the answers stay listed above), and **Result** shows
what it would type at the prompt, each Enter marked with an arrow (↵), with what it waits for or
reads in italics (taken as seen at once in a test, and read as nothing) and
its `log` lines. In a test, `session.name`, `session.host` and
`session.username` are `test`, `192.0.2.1` and `user`.
A script that never ends (one that watches until stopped) stops by itself
in a test. **Apply** (or ⌘S, Ctrl+S) saves and keeps the editor open;
**Save and Close** saves and closes it. Selecting with the mouse past an
edge of the script scrolls that way, so the selection stays in sight.

```rhai
session.send("terminal length 0\r");
session.wait_for("#", 10);
session.send("show version\r");
session.wait_for("show version", 10);
let version = session.read_until("#", 30);   // the output before "#"
log("version: " + version.len() + " characters");
```

*Help* › *Script Guide* teaches scripting in the app, with a snippet per
topic and ready examples ([`examples/scripts/`](../examples/scripts/)); *Open
in the Editor* makes any of them a new script of your own. Its *Write a
script with AI* page has a prompt to copy into an AI chat (ChatGPT, Gemini,
Claude or another): it gives the assistant every function a script can use
and the Rhai mistakes to avoid, and ends with a line for you to replace with
what the script should do. Every function, how waiting works, errors and the
examples are in the [scripting reference](SCRIPTING.md).

## Commands without a window

`przm run` connects a session from a shell or a cron job, logs in, sends
commands and prints what comes back:

```sh
przm run core-sw-01 -c 'show clock' -c 'show version'
przm run Lab/Core/router-lab < commands.txt     # one command per line
przm run admin@10.0.0.1:2222 --password-env PW -c uptime
```

The session logs in as it does in the app: with its key, its vault entry
(the master password comes from `PRZMTERM_VAULT_PASSWORD`, or is asked) or
the password saved in the keychain. Other login questions are asked on the
terminal; without one, the run stops and says what was asked. A host key seen
for the first time needs `--accept-host-key`. Each command waits for the
prompt (`--prompt`, a regular expression, by default a line ending in `$ # >
% ]`) up to `--timeout` seconds; the session's triggers answer `--More--` and
the like. The exit code is 0 when all commands ran, 1 when the connection or
login failed and 2 when a prompt did not come back. `-v` shows the login on
stderr, `--raw` keeps the escape sequences.

The saved sessions can be managed from a shell too, with the same rules as
the [PrzmTerm shell's commands](#sessions-from-the-przmterm-shell):

```sh
przm add "Core DB" admin@10.0.0.5:2222 -f "Data Center" -d "Main database"
przm add sw-core-01 10.0.0.1 -l netops -f "Data Center/Network" -c netops
przm delete sw-core-01 -f "Data Center/Network"
przm delete -f Lab --yes                        # a folder and what is in it
przm export > hosts.txt                         # on the old computer
przm import hosts.txt                           # on the new one (or: < hosts.txt)
przm sessions                                   # the tree, with descriptions
```

`delete` asks first; in a script add `--yes`. For `-c`, the vault is
opened (master password from `PRZMTERM_VAULT_PASSWORD`, or asked) only when
the entry is not used by a session yet. `import` adds every `add` line of
the list (the ones `export` prints, also pasted into a PrzmTerm shell),
skipping blank lines and `#` comments; it goes on past a line it cannot
add, says which, and exits with 1. `--replace` writes over sessions of the
same names.

Tab completes `przm`'s commands and options, saved sessions (`przm run`,
`przm delete`, `-J`), folders a level at a time (`-f`) and the vault
entries the sessions use (`-c`). Turn it on once in the shell's startup
file:

```sh
echo 'source <(COMPLETE=zsh przm)' >> ~/.zshrc     # zsh
echo 'source <(COMPLETE=bash przm)' >> ~/.bashrc   # bash
echo 'COMPLETE=fish przm | source' >> ~/.config/fish/config.fish
```

## AI assistants (MCP)

`przm mcp` is a [Model Context Protocol](https://modelcontextprotocol.io)
server: an AI assistant such as Claude Desktop or Claude Code can list your
sessions, open one, send commands, read the screen and run scripts. It only
sees the sessions you allow, on the **AI access** page of a session's (or a
folder's, or the global) settings:

| Access | The assistant can |
| --- | --- |
| none (default) | nothing: the session is not listed |
| read | open it and read the screen |
| full | also send commands and run scripts |

Even with full access, lines matching the **Blocked** list (regular
expressions, case ignored) are refused: by default restarts and shutdowns
(`reload`, `reboot`, `sudo shutdown`…), `write erase`, `erase`, `format`,
`delete`, `rm -r`, `mkfs` and `dd` onto a disk, with the abbreviations
network equipment takes (`relo`, `wr er`, `req sys reb`). The line is
checked as it is typed, whether it comes in one piece, in several or a
letter at a time from a script; after keys that edit it on the device
(arrows, history, Tab), PrzmTerm checks the line the screen shows before
pressing Enter. A refused line is erased with Ctrl+U. New host keys are
never accepted from there: connect once in the app first.

The list guards against mistakes; it is not a security boundary. A command
can be written in more ways than a list can know (an alias, a script on the
device, a menu). For a session an assistant must not change, give it
**read** access, or log it in with an account that has only the rights it
needs on the device.

Claude Desktop (`claude_desktop_config.json`):

```json
{
  "mcpServers": {
    "przmterm": { "command": "/Users/you/.cargo/bin/przm", "args": ["mcp"] }
  }
}
```

Claude Code: `claude mcp add przmterm -- przm mcp`.

Sessions log in with their key or the password saved in the keychain. For
vault entries, add `"env": { "PRZMTERM_VAULT_PASSWORD": "…" }` to the server;
that file then holds the master password in plain text, so prefer keys or the
keychain for the sessions you share.

The tools: `list_sessions`, `open_session` (returns an id such as `s1`),
`send` (types a command, waits for the prompt and returns the output),
`read_screen`, `run_script` (a file of the scripts folder, or its source) and
`close_session`.

What a script run this way may do is in the
[scripting reference](SCRIPTING.md#scripts-through-mcp).

## Backup, sharing and sync

*File* › *Back Up Settings* (or *Settings* › *General*) writes one `.przm` file
with the parts you tick, all of them at first: sessions and folders, session
defaults, the app's settings (appearance, mouse, tabs, the side panel…),
keyword sets, the button bar, scripts, keyboard shortcuts, the password vault
(still encrypted) and known hosts. *Restore or import* takes it back, on this
or another machine, with the parts it holds ticked: untick what should stay
as it is here. Files with the same name are replaced, and all the settings in
use are first saved in `<config>/backups/`.

To share sessions, right-click a folder or session › *Export folder* or
*Export session*. Whoever gets the file picks *Restore or import* and the
sessions arrive in a new folder; nothing of theirs is replaced. Passwords are
never in these files (they stay in the system keychain), but triggers are
copied as typed, so check them before sharing if they answer password
prompts.

On Windows and Linux (the `.msi` and the `.deb`), a double click on
a `.przm` file opens it in *Restore backup* or *Import sessions*, as *Restore
or import* would; nothing changes until you choose *Restore* or *Import*. If
PrzmTerm is already open, that window takes it and comes to the front. On
macOS, use *File* › *Restore or Import*.

### Sessions from the PrzmTerm shell

The PrzmTerm shell (the first tab) saves sessions with one line, handy for
moving many hosts from another client:

```
add "Core DB" admin@10.0.0.5:2222 -f "Data Center" -d "Main database, call DBA"
add sw-core-01 10.0.0.1 -l netops -f "Data Center/Network" -J bastion
add rtr-lab telnet://10.0.0.9
add console serial:///dev/ttyUSB0@115200 -f Lab
```

The target is what Quick connect takes. `-f` is the folder (made if it is
not there), `-l` the user, `-p` the port, `-c` a vault credential, `-i` an
SSH key, `-J` a jump host and `-d` a description; quote what has spaces.
A session that exists is left alone unless `--replace` is added. `add` on
its own prints this help.

`-c` must name an entry of the password vault (letter case aside), and Tab
after it lists them. While the vault is locked only the entries other
sessions use can be checked: for another one PrzmTerm asks to unlock the
vault, then run the line again.

`export [text]` prints the `add` lines of the saved sessions (or those
whose name, address or description has the text). Copy them, paste them into
the PrzmTerm shell of another computer, and the sessions are there: where
they connect, how they log in, their folder and description; the rest
takes that PrzmTerm's defaults. Lines starting with `#` are comments.

`delete <session>` (or `rm`) deletes a saved session after asking `[y/N]`;
Tab completes the name. `delete <name> -f <folder>` deletes the session of
that name in that folder, and `delete -f <folder>` deletes a folder with the
sessions and folders in it, saying how many first (`delete <folder>` does
the same when no session has that name). Letter case does not matter for
folders, in `add` or `delete`, and Tab after `-f` completes the folder a
level at a time (`-f da` Tab gives `-f "Data Center/"`, Tab again lists or
completes what is in it).

### Several computers

*Settings* › *General* › *Settings folder* moves the settings to any folder, such as one synced by iCloud
Drive, Dropbox or OneDrive, so several computers share the sessions. An empty
folder gets a copy of the current settings (the old ones stay where they
were); a folder that already holds PrzmTerm settings is used as it is, which is
how a second computer joins. Only `location.toml`, naming the folder, stays in
the default place. The `przm` CLI follows the same choice.

Computers on different 1.x versions can share a folder: a setting only a
newer version knows is left out by an older one, which says so (see
[Compatibility](CONFIG.md#compatibility)).

## Moving from another terminal

*File* › *Restore or Import* and *File* › *Import from Another Terminal*
(also in **+** next to *Sessions*) open the same window: choose where from in
*Import from*, pick the file or folder (*Browse…* offers both), and
**Next**. *PrzmTerm backup or export*
(chosen by *Restore or Import*) takes a `.przm` file and goes on to restore
or import it; *SecureCRT* (chosen by *Import from Another Terminal*) takes
the XML file of *File › Export Settings* in that program, or its `Config`
folder as it is on disk; *PuTTY* takes its key exported from the
registry (`reg export HKCU\Software\SimonTatham\PuTTY putty.reg`: the
sessions and the host keys; `…\PuTTY\Sessions` exports the sessions
alone), or its `~/.putty/sessions` folder; *MTPuTTY* takes its
`mtputty.xml` (in `%APPDATA%\TTYPlus`) or servers exported from it (an
`.xml` file), whose folders come along and whose
SSH and Telnet servers become sessions with their host, port and user, and
from their PuTTY command line the key file (`-i`), tunnels
(`-L`/`-R`/`-D`) and X11 (`-X`); a serial server becomes a serial session
with its line (the server name, such as `COM3`) and the speed, data bits,
parity, stop bits and flow control of `-sercfg`; Raw and Rlogin servers
are listed as not imported; a one-line script of an SSH server
becomes its *Command after login*; servers based on a PuTTY saved session
are counted (import PuTTY's sessions too), and the PuTTY sessions MTPuTTY
lists come in with *PuTTY*; *Xshell* takes its export
(*File › Export*, an `.xts` file), its `Sessions` folder or one `.xsh`
session; *MobaXterm* takes its `MobaXterm.ini` (in `%APPDATA%\MobaXterm`, or
next to the portable edition) or sessions exported from it
(`.mxtsessions`); *ZOC* takes its export (*File › Export Configuration*, a
`.zcfg` file) or its host directory, `HostDirectory.zhd` (in the `Options`
folder of its data folder), whose tabs and folders become folders; *SSH
config* takes OpenSSH's `~/.ssh/config`, where each host named in a `Host`
line (not a pattern such as `*` or `lab-*`) becomes a session with what
applies to it, the first value winning as in `ssh`: `HostName`, `User`,
`Port`, the first `IdentityFile`, `ProxyJump` (as the jump host; of a
chain, the last), the `LocalForward`, `RemoteForward` and `DynamicForward`
tunnels, `ForwardX11`, `ServerAliveInterval` (the keepalive) and
`RemoteCommand` (the *Command after login*). `Include` is followed;
`Match` blocks and `ProxyCommand` are left out and counted; *iTerm2*
takes its profiles saved as JSON (*Settings › Profiles › Other Actions ›
Save All Profiles as JSON*) or its preferences,
`com.googlecode.iterm2.plist`: each profile that runs `ssh` (its
*Command*, or the *SSH* choice) becomes a session with what the `ssh`
command line says (destination, `-p`, `-l`, `-i`, `-J`, `-L`/`-R`/`-D`,
`-X`, `-o`, and a command after the destination as the *Command after
login*), its font and size, scrollback and terminal type, in a folder
named after its first tag (`a/b` for folders in folders); *Royal TS*
(*Royal TSX* on macOS) takes a document, an `.rtsz` file saved without a
document password, whose folders come along and whose terminal
connections (SSH and Telnet) become sessions with their host, port, user
(their own or their folder's), key file and description; other kinds of
connection are listed as not imported; *WezTerm* takes its
configuration, `wezterm.lua` (in your home folder, or in
`~/.config/wezterm`), which is read and never run: the `ssh_domains` and
the `launch_menu` items that run `ssh`, as they are written there (a list
built by code, such as a loop, cannot be read and is counted). WezTerm
also uses the hosts of `~/.ssh/config` by itself: those are left out here
and come in with *SSH config*. **Back** in the next step returns to the
window as it was left.

The program does not need to be installed: a folder holding a copy of its
files (a backup, OneDrive, a disk from the old computer) can be chosen as
it is. PrzmTerm looks through it and the folders in it (five levels down)
for that program's sessions and exports and lists what it finds, the newest
first, with **Import** beside each (straight to the wizard when there is
just one; **Back** returns to the Import window). Looking reads names, and
only the few files that tell whose they are.

**Find on This Computer** in that window looks for the sessions of PuTTY
(its registry key on Windows, `~/.putty/sessions` elsewhere), MTPuTTY
(its `mtputty.xml` on Windows), SecureCRT
(the `Config` folder its options name, in the Windows registry or its
macOS preferences, or the usual one), Xshell (each
version's data folder, wherever Documents is), MobaXterm (its
`MobaXterm.ini`), ZOC (each version's data folder, the one its options
name or the one in Documents; on macOS the one in Application Support,
and Documents is not looked at there), OpenSSH (`~/.ssh/config`),
WezTerm (`wezterm.lua`) and, on macOS, iTerm2 (its preferences) and lists
how many each has,
with **Import** beside each. The first time PrzmTerm starts it looks by
itself and opens that list when it finds something. Finding them reads only
names; nothing in the other program changes, and passwords never come
along (PuTTY keeps none; the others keep theirs encrypted).

A wizard then lists what the export holds, each with a box: sessions by
folder, keyword sets, button groups, and under *Other* the host keys and
the options. It marks what
is already here; for those it skips them (the default: importing again adds
nothing), replaces them or keeps both (` (2)` after the name). Sessions land
in a folder named after the source, with the same sub-folders, or the folder
named in the wizard. From the command line:

```sh
przm import-securecrt --dry-run export.xml     # show what would be imported
przm import-securecrt export.xml --into Imported
```

What comes along with each session: host, port, user name, key file, jump
host, X11, port forwards (local and remote, with the address they listen on
when one was given; those that take a port another of the session takes
come in switched off), the serial line, terminal type, scrollback (up to
128,000 lines), keepalive, anti-idle, auto-reconnect, the font and its size
when one was chosen, the colours of its colour scheme, the cursor's shape,
blinking and colour, what Backspace sends, the log (its file name pattern,
the time on each line) and the description; from PuTTY, Xshell and
MobaXterm, the remote command too, as the *Command after login* (there it
runs in place of the shell and the session ends with it; here it is typed
and the shell stays). From the other terminals, besides the connection:

- **Xshell**: its quick button sets (as button groups), highlight sets (as
  keyword sets, to choose in the settings), each session's log (on at
  connect, the file name, the time on each line), description, terminal
  type, cursor blinking and colour, and the colours of its colour scheme.
- **ZOC**: what each entry's session profile has: the user buttons (a
  group for the profile and one for each of its button folders), the auto
  replies (as triggers), the auto highlights (as a keyword set the entries
  use), the log and the text and background colours.
- **PuTTY**: the log, the keepalive, the terminal type and the colours
  changed from PuTTY's own.
- **MobaXterm**: the colours, the terminal type and the SSH gateway (as
  the jump host).

A button whose label says it types a password sends only at a password
prompt, and the summary counts it: keep the password in the vault. Log file
name codes PrzmTerm has no match for (the computer's name, a window
number) are left out of the name and counted. X11 forwarding is not taken from MobaXterm, which
turns it on for every session: here it is trusted forwarding, to turn on
where it is wanted. ZOC's login scripts and recorded logins stay behind. Local shell and RDP sessions are left out until PrzmTerm has them.

- **Saved credentials**: a session that logs in with one gets its user
  name; the password is asked at the first login.
- **Host keys** go into PrzmTerm's `known_hosts`, so servers already trusted
  connect without asking: SecureCRT's, PuTTY's (the registry, an export of
  its whole key, or `~/.putty/sshhostkeys`), Xshell's (its `HostKeys`
  folder, or the export's), MobaXterm's (`[SSH_Hostkeys]` in
  `MobaXterm.ini`) and ZOC's (`ssh/known_hosts` in its data folder or
  export).
- **Options** (off until ticked) set the options PrzmTerm also has: copy on
  select, the mouse button that pastes, the check of pasted text with line
  breaks, Alt+number for tabs and a few more; the wizard lists them.
- **Button bars** become button groups (buttons already there are left
  alone). Send String buttons keep their text and escapes. Send Credentials
  buttons type the password of the vault entry of the same name; like
  buttons whose label says they type a password, they send only at a
  password prompt (*Only when*). Buttons for menu functions, scripts or
  programs are listed as skipped.

Passwords and logon actions are not imported: the export keeps them
encrypted. PrzmTerm asks for a password at the first login and can save it
in the system keychain or the vault. The summary after the import counts
what needs a look (key files on the old machine, port forwards of older
exports, sessions skipped and why), a short line each; the session list
shows which sessions they are, and the log (*Help* › *Diagnostics*) names
them.

## When something goes wrong

*Help* › *Diagnostics* shows the
version, the system, the graphics card and driver in use, how the terminal
is drawn and where the log file is. *Copy details* copies it all, to paste
in an issue or a message.

PrzmTerm writes a log every time it runs: what it opened and closed,
imports, keyword sets not found, the graphics chosen, graphics errors and
crashes; the window minimized, restored (with its size) and maximized;
frames slower than a quarter of a second; and typing that waited or took
long to go out to the session. The detailed log adds the window's size as
it settles and replies that came more than a second after typing. Only
times are written, never what was typed or shown. It has no passwords. Each start keeps the run before as
`przmterm.previous.log` (*Open last run's log*), so a problem that went
away after a restart can still be looked at. The logs are in:

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\PrzmTerm\logs` |
| macOS | `~/Library/Logs/PrzmTerm` |
| Linux | `~/.local/state/przmterm/logs` |

*Detailed log* adds PrzmTerm's steps in detail (and the graphics library's)
until it is turned off; turn it on, do what goes wrong, then send the log.
`RUST_LOG` (for example `RUST_LOG=debug`) sets the level by hand.

If the terminal's colours or cursor look wrong on one computer, try the
built-in font first (*Font, Colors and Cursor*): a font installed there
may draw differently. Then the graphics card is the suspect. Start PrzmTerm with `PRZMTERM_RENDERER=egui` to
draw the terminal without the card's help, or with `WGPU_BACKEND=vulkan`
(Windows: Direct3D 12 by default) to try another way of using it. On
Windows, from a Command Prompt:

```
set PRZMTERM_RENDERER=egui
"%LOCALAPPDATA%\Programs\PrzmTerm\przmterm.exe"
```
