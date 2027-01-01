# Changelog

All notable changes to PrzmTerm are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and versions follow
[Semantic Versioning](https://semver.org/) as described in
[docs/VERSIONING.md](docs/VERSIONING.md).

## [Unreleased]

### Security

- On Linux, the D-Bus library is on zbus 5.19.3: a program of the same
  user could make the accessibility connection stop answering by asking
  for its properties at the wrong moment (RUSTSEC-2026-0752).

### Fixed

- Showing the button bar (or anything else that makes the terminal
  shorter) no longer pushes the text at the top into the history when
  the rows below the prompt are empty, and hiding it again brings back
  the lines it had pushed: toggling it leaves the text where it was.
- The terminal's rows are a whole number of pixels apart again, all the
  same height: a taller or shorter pane no longer moves the text a pixel
  or two, or changes the cursor's height. What is left over, less than a
  row, stays below the last one.

### Changed

- The site moved to its own address, term.przm.com.br: *About PrzmTerm*,
  *Help › Website* and the packages lead there. The old address still
  takes you to it.

## [1.0.1] - 2026-12-31

### Security

- On Linux, the D-Bus library for accessibility and the file dialogs is on
  fixed releases (zbus 5.19.2, zvariant 5.15.2): one message from another
  program of the same user can no longer cut those connections off, make
  them use up memory or panic (RUSTSEC-2026-0724, -0740, -0741).
- On Linux, saved passwords reach the Secret Service (GNOME Keyring,
  KWallet) through the system's libdbus instead of zbus 4, which has no
  release fixing those advisories; the passwords saved before are the
  same. The .deb now depends on libdbus-1-3, there on any desktop.

### Added

- A paste that takes a while to go out shows how far it got: "Pasting 34%
  · Ctrl+C stops" at the top right of its pane, and the percentage after
  its tab's title, so the session does not look stuck. All gone from
  PrzmTerm, it says "Pasted · waiting for the session" until the session
  replies (a shell shows a bracketed paste only once it has taken it all
  in), for up to a minute. The line saying
  how far the view is scrolled back sits on the terminal's background,
  as this one does, so the text under them does not run through.
- Closing a tab or a pane, disconnecting a tab, or quitting while a file
  browser's transfers run on that connection asks first, whatever the
  close-confirmation setting, and says how many transfers would stop
  (Close or Quit in red, the keyboard on it).
- Keys in the file browser's list: Ctrl/⌘+A selects all, F2 renames,
  Delete (⌘⌫ on a Mac) deletes, F5 or Ctrl/⌘+R refreshes, Backspace or
  Alt+↑ (⌘↑ on a Mac) goes up a folder, Esc clears the selection (and,
  with none, closes the window, as Esc closes the others).
- Selecting in the file browser as in Windows: Shift+↑/↓ (and Shift+Home
  or End) stretches the selection from the last row clicked; Home and End
  go to the first and last rows; Ctrl/⌘+Shift+click adds the range to
  the selection.
- Dragging the file browser's selection box past the top or bottom of
  the list scrolls it, faster the further out, the box growing with it.
- A vault entry's password refused at login, and the one typed accepted,
  is offered to the entry: "Update the vault entry … with the password
  typed? (yes/no)" (Enter alone is no). Yes saves it in the vault, which
  every session using the entry then logs in with; a vault locked since
  asks for its master password first. Jump hosts' entries too.

### Changed

- Close tab?, Close pane?, Disconnect, Quit PrzmTerm? and Send to all stay
  in the middle of the window, as the other questions: their title bar no
  longer moves them.
- The log's times are the computer's own, with their offset from UTC
  (`2026-12-31T16:35:42.907662-03:00`), instead of UTC: they match the
  clock of what happened.
- Questions hold the window while they are open: a click beside one (on
  the terminal, the tabs, the empty window) does nothing, and the keyboard
  stays on its button, where it was taken away. Close tab?, Close pane?,
  Disconnect, Quit PrzmTerm? and Send to all dim what is behind them, as
  the questions before deleting do; a click beside those, or beside the
  file browser's questions, no longer answers Cancel. The other dialogs
  keep the keyboard the same way.
- The history is kept compact, as text and where its style changes, and
  unpacked only a line at a time to be drawn, searched or copied: 128,000
  lines of a log take about 17 MB instead of 260 MB (550 MB with what the
  memory allocator kept around them). Re-wrapping it to a new width takes
  a few milliseconds instead of a third of a second, as a line of history
  that fits the new width is left as it is, and nothing holds all of it
  unpacked at once any more.
- The graphics card's memory is taken in small blocks instead of 128 to
  256 MB at a time, as games want it: on a computer whose graphics are
  built in, that memory is the computer's own, and PrzmTerm took 310 MB
  with nothing open.
- Ctrl+C typed while a long paste goes out drops the rest of it and goes
  at once: it waited behind the whole paste, with no way to stop it. A
  paste the other side reads slowly (a shell taking in 128,000 lines) is
  held back in PrzmTerm, no more than 32 KB on its way, so Ctrl+C is not
  stuck behind it either; a bracketed paste cut short is ended first.
- The paste window (Paste into …) is redone: a line saying how many lines
  run as commands, with the count of lines and characters; the text on a
  card, long lines scrolling sideways instead of wrapping, the thin scroll
  bar, fading out while more is below; notes when the last line has no line
  break (it waits at the prompt) and when typing to all sends it to every
  session of the tab; the shortcut as a key cap.
  It opens as tall as the text, up to 14 lines. Counts have their
  thousands apart (130,000).
- A paste too long to edit there (over 2,000 lines or 200 KB) is shown as
  pasted, only its lines in view drawn: a paste of 130,000 lines opens at
  once instead of after seconds, and scrolls without stalling.
- While logging, a click on the status bar's log button opens its menu
  instead of stopping the log, so a click by mistake cannot split a log
  in two files: Stop Logging is in the menu, led by a red square. Not
  logging, a click starts it as before; the shortcut still starts and
  stops it.
- The questions before deleting (sessions, folders, files on a server,
  scripts, vault entries, keyword sets, button groups) have the alerts'
  warning mark before their title; their words stay as they were.
- In every question (closing a tab or a pane, quitting, sending to all
  sessions, closing the file browser, deleting), the button that Enter or
  Space presses has a clear ring from the moment it opens, however it was
  opened: Close, Disconnect or Quit for closing tabs and panes,
  disconnecting and quitting (what was just asked for), Turn on for
  sending to all, Cancel (Keep open) for deleting and for closing the
  file browser. Tab moves it to the other button.
- The alerts (Close tab?, Close pane?, Disconnect, Quit PrzmTerm?, Send
  to all sessions, Close the file browser?) are as wide as their words
  (up to a limit, then they wrap at their longest line), the mark, text
  and note as one block on one left edge, as far from the title bar as
  from the line above the buttons; the file browser's is a fixed, narrower
  width with its words centred. Every question's title bar has one shade.
- The tab's menu is shorter, so it fits under a terminal: Run Script
  (Tools) and the Script Guide (Help) are in the menu bar, Stop Script
  stays while one runs, and Reset Name is gone: a tab renamed to nothing
  takes its session's name again, as the Rename window now says.
- The status bar's link to a newer release says "New version available"
  and, clicked, looks again for the newest one (a release out since
  PrzmTerm started is the one shown), what was found staying in the
  window meanwhile, and if the network fails. Check for Updates in the
  menu does the same. Not while an update is downloading or ready.
- The Import list and the Setup Assistant's pages scroll with the file
  browser's scroll bar: thin and grey, beside the content, shown at rest.
- The files of a build in GitHub Actions are named with the version
  (`przmterm-1.0.1-windows-x86_64-msi`), as the files in them already are.
- Every question before deleting (sessions, folders, files on a server,
  scripts, vault entries, keyword sets, button groups) looks the same: a
  window with the usual title bar, fixed in the middle over the dimmed
  app (a click beside it cancels), the name set apart (file names in a
  fixed-width font), what else it affects, "This can't be undone.", and
  Cancel / Delete at the bottom right, always as wide. Long lists show
  their first ten names.
  The keyboard still starts on Cancel, its ring shown when the question
  was opened from the keyboard (Delete), or once Tab or an arrow is
  pressed. Renaming a keyword set asks in the same layout.
- The file browser (SFTP/SCP): the whole row of a file clicks, opens and
  has its menu, its hover and selection end to end; the list's scroll bar
  is seen at rest, in a strip of its own, so the columns stay in line with
  their headers; the status line says how many items there are (and how
  many hidden), or what is selected and its size; an empty list says
  whether only hidden files are there; the transfers have a heading with
  how many are running and Clear finished beside it; Delete is red when it
  would delete (a reddish ground and edge); its New folder, Rename and
  Password questions look like the others; its title bar is like the
  other windows' (no folding arrow).
- The file browser looks lighter: the list on a panel of its own, rounded,
  without lines down the columns (short marks between the headers, and a
  line down the list only while a column is resized); rows a little
  taller; folders amber, files and sizes, dates and permissions quieter
  (in the fixed-width font, so digits line up); the selection a
  see-through blue with round corners; a thin grey scroll bar; a folder
  mark in the path field; the transfers on a panel like the list's, the
  running ones first, up to four rows before it scrolls; their heading
  and Clear finished on the status line, at the right.
- The questions before closing a tab or a pane, disconnecting a tab,
  quitting, closing the file browser while transfers run, and turning on
  sending to all sessions look alike: as wide, the warning mark on the
  first line, the text and its note (on an amber strip) on one left edge,
  a thin line above the buttons; counts in words ("1 connected session",
  "3 connected sessions"). Closing, disconnecting, quitting and stopping
  transfers are red; Turn on is blue.
- The keyboard's ring on a dialog's buttons is one soft halo, no longer a
  blue edge with a ring around it.
- Back up: what goes in the backup is on a card, in two columns (Sessions
  and App), with All and None at the top, and a note that passwords in the
  system keychain are never in it.
- Software Update: the versions on a pill beside the title; What's new on
  a card with a link to the release page, more compact (headings in small
  capitals, sections with nothing in them left out), with a thin scroll
  bar, fading out while more is below; the same line of buttons in every
  state, the main one at the right: Install and Restart (Download where
  this copy is not replaced in place), Cancel while downloading, Restart
  Now, Try Again after a failed download or check, OK.

### Fixed

- On macOS, *Keyboard Shortcuts* shows ⌘Q for Quit PrzmTerm, from the
  PrzmTerm menu as in every Mac app, and says it cannot be changed: the
  row had no key while ⌘Q quit all the same.
- A paste with the view scrolled up in the history takes it back to the
  bottom, as typing does: it stayed where it was.
- Pasting many lines keeps the delay between lines set in Settings (5 ms
  by default): the lines went one a screen frame, 16 ms and more apart,
  so 1,000 lines took 16 s and more instead of 5.
- A paste to a program that reads pastes whole (bracketed paste, as bash
  and other shells ask for) goes at once: sent line by line with the
  delay, nothing ran until its end arrived (10,000 lines: 50 s), the
  session seeming stuck and keys typed meanwhile waiting behind it. With
  typing to all, each session gets the paste as its own program asked.
- In the paste window, only the text scrolls: the whole text box, frame
  and all, scrolled up and down with it. Selecting text past its edge
  scrolls it too.
- The thin scroll bars' handle is never shorter than 40 points, so over a
  very long text it still reads as a handle.
- The scroll bars of the paste window and of the release notes lie over
  the text, with no strip kept for them beside it; the other quiet lists'
  bars have no grey track behind the handle any more.
- In the paste window, a line break typed after the last line no longer
  takes the keyboard from the text back to Paste.
- The paste window says in its first line when the last line waits at the
  prompt, instead of a note under the text that came and went (the window
  laid out anew) as a line break was typed.
- In the paste window, ↑ from the buttons puts the cursor at the end of
  the text and brings it into view every time, and the cursor's line and column stay clear of the scroll bars
  lying over the text; the window opens as tall as its lines.
- The arrow keys on a question's buttons stay on them: ← and → go from
  one to the other, and in the paste window ↑ goes to the text. They took
  the keyboard to any control that way, behind the window too.
- Close tab?, Close pane?, Disconnect, Quit PrzmTerm? and Send to all are
  drawn above every other window: Quit asked with the paste window open
  showed behind it.
- The log button's menu no longer spreads "Logging to" across its width
  when a long file name wraps.
- Dragging the scroll bar of the file browser (SFTP/SCP) scrolls the list
  and no longer selects the files under the pointer as well.
- In the file browser's list, the arrows, Tab and Esc stay in the list:
  they no longer move the keyboard to the window's buttons or path, or out
  to the terminal (where F5 then typed `~`). Tab stays in the path field.
  After Rename, Delete or New folder the list has the keys again.
- The file browser has the keys as any window in front: from when it
  opens, and when it is clicked anywhere, until the terminal (or another
  window) is clicked; typing no longer goes to the terminal behind. It is
  still not in the way: the terminal is a click away.
- Closing the file browser (✕ or Esc) while transfers are running asks
  first: Keep open (where the keyboard starts) or Stop and close.
- Forget saved password is there for a session without a user name (the
  user typed at `login as:`), whose password the keychain keeps under that
  user: once it has logged in with the saved password or saved one.
  Deleting such a session forgets its password too (unless another session
  to the same host and port has none either), where before it stayed in
  the keychain.
- Selecting text with the mouse past the top or bottom of a page that
  scrolls (release notes, Settings, the script guide, Problems, Import,
  the setup assistant, dialogs) scrolls it, faster the further out, and
  the selection runs on and stays for copying, instead of stopping at the
  edge or being dropped once its start scrolled out.

## [1.0.0] - 2026-12-28

### Added

- The Setup Assistant asks how many lines of history each session keeps
  (*Session logs* › *History*): 10000 unless another number is typed, up
  to 128000.
- Import from MTPuTTY: its servers in `mtputty.xml` (`%APPDATA%\TTYPlus`)
  or exported from it, in their folders, with host, port, user, SSH, Telnet or serial (its line
  and `-sercfg` settings), and from their PuTTY command line the key file,
  tunnels and X11; a one-line script
  becomes the *Command after login*. Found on this computer too, and in
  the Setup Assistant. Passwords stay behind.
- On Windows and Linux, Alt and a menu's first letter opens it (Alt+F
  *File*, Alt+E *Edit* and so on, underlined while Alt is held); Up, Down
  and Enter go through it, Left and Right to the next menu.
- PrzmTerm can be installed with Homebrew on macOS
  (`brew install --cask rodrigoprazim/przmterm/przmterm`) and, from 1.0.0,
  with winget on Windows (`winget install RodrigoPrazim.PrzmTerm`). The
  release workflow updates the tap and sends winget's manifests after each
  release.
- The site lists the portable `.exe` and the `.rpm`, and shows the
  Homebrew command (and winget's once PrzmTerm is in it); files a release
  does not have are left out instead of linking nowhere.

### Changed

- A line of history takes only as much memory as its text, not the whole
  width of the window: 128,000 lines of a session log took 561 MB at 218
  columns and take 60 MB, the same at any width, and searching them takes
  less than half the time.
- A session keeps at most 128,000 lines of history: a larger number in
  *Scrollback* becomes 128,000 when the field is left, and sessions saved
  with more open with 128,000. Each line holds the terminal's whole width,
  so a history with no limit took gigabytes of memory and searching it
  froze the window. Imports cap at the same number (100,000 before).
- In the import wizard's list, a click anywhere on a row ticks or unticks
  it (a folder's row: all its sessions; its arrow alone opens it), the
  whole row lights under the pointer, its words are no longer selectable,
  and a folder whose sessions are only partly ticked shows a dash.
- The Delete folder window keeps its size: it asks only "Delete the folder
  “name”?" (how many sessions it holds is beside *Keep*), and what keeping
  them or not does is in the (?) beside *Keep*, as in the window that
  deletes several items. The delete windows are as wide as what they say,
  a long name wrapping, with no room left beside it.
- When PrzmTerm starts and finds a newer release, the *Software Update*
  window opens (once) instead of only a link in the status bar. *Skip This
  Version* keeps it closed for that release and older ones, until a newer
  one comes out.
- The site and the README name every program sessions are imported from,
  not SecureCRT alone, and the site's guide link goes to *Moving from
  another terminal*.
- CI skips pull requests that change only the site, the README, the guide
  or the changelog; `main` still runs everything after each merge.
- A test build (*Actions › Release › Run workflow*) builds only the systems
  ticked (Windows, macOS, Linux); a release still builds all three.

### Fixed

- Icons are centred in their buttons: each was off to the left by the
  room its drawing leaves at its side (most by under a point, `×` and `#`
  by nearly two).
- Typing in *Find in the session*, or output coming in while it is open,
  no longer freezes the window with a long history: the search no longer
  goes through the whole history again at each key and every 300 ms of
  output. What it found is kept, only new lines and the screen are
  searched again, and a new search goes through the older history a few
  milliseconds a frame, newest first (the count shows `12+` meanwhile, and
  *Searching* until a match turns up). The newest 19,999 matches are kept,
  as an editor does: past that the count reads `19999+`, and the `#`
  button beside the arrows counts them all, on a line under the bar
  (*Counting* with a turning ring and how far it got, then the total). The scroll bar's marks for a session's
  highlights are worked out the same way.
- The keyboard stays with the window in front in the Setup Assistant,
  Software Update, About, Settings problems and the questions of SFTP and
  SCP windows: Tab and the letters no longer go to the session behind.
- In a dialog, Tab goes round the dialog's own controls instead of the
  main window's behind it, and the main window takes no clicks until the
  dialog closes.
- Escape closes the Setup Assistant and the script guide, as it does the
  other windows.
- A focused button or switch at the edge of a window or panel (the
  script manager's buttons at its foot, for one) shows its whole focus
  ring instead of one cut off by the edge.

## [1.0.0-rc.25] - 2026-12-25

### Added

- **Write a script with AI** in the script guide: a prompt to copy into an
  AI chat (ChatGPT, Gemini, Claude or another) that lists every function a
  script can use, the Rhai mistakes assistants make and two working
  examples, and ends with a line to replace with what the script should
  do. *New Script* opens the editor to paste the answer into.
- **Setup Assistant**: the first time PrzmTerm starts with no settings, a
  few optional steps set the theme, the terminal colours and cursor (with
  a preview), the settings folder, copy on select
  and paste, session logs (on or off, folder, time on each line), import
  the sessions of other terminals found on the computer and make the
  password vault. *Help › Setup Assistant* opens it again. It takes the
  place of the window of other terminals' sessions at the first start.
- **Portable Windows program** (`…-windows-x86_64-portable.exe` in each
  release): one file, nothing to install; it keeps its settings, sessions,
  vault and logs in *PrzmTerm Data* beside it, and *Install and Restart*
  puts the new version in its place under the same name. Any copy becomes
  portable with a file or folder named `portable` next to it.
- **RPM package** (`…-linux-x86_64.rpm`) for Fedora, RHEL, Rocky,
  AlmaLinux and openSUSE, with the menu entry, icon and `.przm` file type
  of the `.deb`; a copy installed from it is updated by the new package
  (`pkexec rpm -U`).
- Import from OpenSSH's `~/.ssh/config` (*SSH config* in *Import from*,
  and found by *Find on This Computer*): each host named in a `Host` line
  becomes a session with its address, user, port, key, jump host,
  tunnels, X11, keepalive and remote command; `Include` is followed.
- Import from iTerm2 (its profiles saved as JSON, or its preferences,
  found on this computer on macOS): profiles that run `ssh` become
  sessions with what the command line says, the font, scrollback and
  terminal type, in folders named after their first tag.
- Import from Royal TSX and Royal TS (an `.rtsz` document): folders, and
  terminal connections (SSH and Telnet) as sessions with host, port,
  user, key file and description.
- Import from WezTerm (`wezterm.lua`, read and never run): the
  `ssh_domains` and the launch menu items that run `ssh`; hosts that are
  in `~/.ssh/config` too are left out, as they come in from there.
- **Command after login** (*Automation* page of the session settings,
  `login_command`): an SSH session types it, with Enter, once the login is
  over and the prompt is up, each time it connects (`sudo -i`,
  `tmux attach`); the shell stays open. Importing from PuTTY or Xshell fills
  it with their remote command.

- Import from PuTTY (its registry key on Windows, a `.reg` file exported
  from it, or `~/.putty/sessions`), from Xshell (its `Sessions` folder) and
  from SecureCRT's `Config` folder as well as its XML export: host, port,
  user, protocol (SSH, Telnet, serial with its line settings), tunnels,
  X11, font and scrollback, in a folder named after the program. Passwords
  never come along.
- Import from MobaXterm (its `MobaXterm.ini`, or an `.mxtsessions` export)
  and from ZOC (its host directory, `HostDirectory.zhd`; its tabs and folders
  become folders): SSH, Telnet and serial sessions with host, port, user,
  key file, the serial line and its flow control, MobaXterm's remote
  command and font. Passwords never come along.
- Import from an export of Xshell (*File › Export*, `.xts`) or of ZOC
  (*Export Configuration*, `.zcfg`), and from a single Xshell session
  (`.xsh`).
- Host keys from every other terminal go into `known_hosts`, so servers
  already trusted there connect without asking: PuTTY's (registry, an
  export of its whole key, `~/.putty/sshhostkeys`), Xshell's (`HostKeys`,
  or in its export), MobaXterm's (`[SSH_Hostkeys]`) and ZOC's
  (`ssh/known_hosts`, or in its export).
- More than the connection from the other terminals: Xshell's quick
  buttons, highlight sets, colour schemes, log, description, terminal type
  and cursor; ZOC's user buttons, auto replies (as triggers), auto
  highlights, log and colours from each entry's profile; PuTTY's log,
  keepalive, terminal type and colours; MobaXterm's colours, terminal type
  and SSH gateway (as the jump host). Buttons that seem to type a password send only at a password
  prompt and are counted.
- Import from a folder for every other terminal: *Browse…* offers a file or
  a folder, and a folder holding a copy of the program's files (a backup,
  OneDrive, the old computer's disk) is looked through, five levels down,
  for its sessions and exports; what is found is listed, the newest first,
  so the program need not be installed.
- *Import* › *Find on This Computer* lists the sessions of PuTTY,
  SecureCRT, Xshell, MobaXterm and ZOC found here, with *Import* beside
  each; the first time PrzmTerm starts it looks by itself and offers what
  it finds. The window stays in the middle (it cannot be dragged).
- The windows of an import from another terminal look new: each program
  found on a card with its badge and how many sessions it has; the wizard
  with a header saying what was found, a list box of a fixed height with
  folders that open and close, icons for each kind of session and counts
  in small labels. Each program's badge glows in the colour its own icon is mostly
  drawn in.
- *Restore or Import*, *Import from Another Terminal* (in *File* and in
  **+**) and *Find on This Computer* lose their "…"; the last has a
  magnifier before it.

### Changed

- The interface's look follows the computer's light or dark mode by
  default (*System*), no longer dark; a look chosen before is kept.
- On macOS, SecureCRT's sessions are also looked for in the `Config`
  folder chosen in its options (its preferences' *Config Path*), as on
  Windows through the registry.
- On macOS, ZOC's sessions are looked for in Application Support (where
  ZOC keeps them) and no longer in Documents, so the first start does not
  make macOS ask for access to Documents.
- After an import, the summary says how many: sessions imported, skipped
  (by reason) and what to look at, one short line each, without listing
  the sessions (the session list shows them; the names go to the
  diagnostic log). Long session names in the import window are cut (whole
  on hover) instead of widening it, and the window opens at its own width
  each time.
- The script guide is laid out like the settings windows: a side menu with
  small headings, and a page whose title, text and code scroll together,
  so no paragraph is cut. The code is coloured, its box is as tall as the
  code (scrolling inside only when long, with the script editor's scroll
  bars along its edges, and following a selection dragged past an edge),
  the page's scroll bar shows at rest, and the buttons stay under a line at
  the foot of the page.

### Fixed

- *Import from* shows every program in its list at once; the last ones
  (Royal TS, WezTerm) were below the fold, behind a scroll bar hidden at
  rest, and looked missing.

## [1.0.0-rc.24] - 2026-12-20

### Security

- Downloads (SFTP, SCP, Zmodem, Xmodem, Ymodem) refuse a name from the
  other side that would leave the folder chosen (`../x`, `/Users/…`) or, on
  Windows, name a drive, a stream or a device (`C:x`, `NUL`): a malicious
  server could otherwise write files anywhere the user can.
- Zmodem files the other side sends unasked (`sz`, or a file shown with
  `cat`) are no longer saved on their own: PrzmTerm asks where to save them,
  and *Cancel* refuses them. *Settings* › *General* › *Zmodem downloads* can
  save them in Downloads (as before) or refuse them all.
- Pasting leaves out control characters other than Tab and line breaks: an
  Esc in copied text could end bracketed paste early (`ESC[201~`) and run
  the rest as if typed.
- AI access: the Blocked list checks the whole line being typed, so a
  command sent in pieces, a letter at a time by a script, or brought back
  from the history is still caught (a refused line is erased with Ctrl+U);
  the default list also stops the abbreviations network equipment takes
  (`relo`, `wr er`, `req sys reb`), `sudo -u root reboot` and
  `rm --recursive`. The guide says plainly that the list guards against
  mistakes and is not a security boundary.
- SSH: a host that offers a host key of a kind not recorded, while one of
  another kind is (ECDSA where Ed25519 is known), gets a warning instead of
  the first-visit question, and `--accept-host-key` does not accept it. The
  kind of key already recorded is asked for first, as OpenSSH does.
- Session logs, the diagnostic log, backups and restored files are made
  readable by their owner alone on macOS and Linux (`0600`; new log folders
  `0700`), and PrzmTerm's folder in the system settings is closed to other
  users. A settings folder chosen elsewhere keeps its permissions.
- Scripts have limits on the size of their values (text 64 MiB, arrays a
  million items, maps 100 000 entries), so a script, or an assistant
  through `przm mcp`, cannot make PrzmTerm run out of memory that way.
- The vault refuses a file asking for key-derivation costs beyond what
  PrzmTerm makes (over 1 GiB of memory or 20 passes), instead of trying
  them before the master password can be checked.
- X11 forwarding says it is for servers you trust (it works like `ssh -Y`,
  not `ssh -X` as the session settings said).
- `SECURITY.md`: how to report a vulnerability privately, which versions
  get fixes, and what is in scope.
- Releases: the GPG key that signs the checksums reaches only the signing
  step, in a keyring deleted after it; a release without the key is not
  published (it went out unsigned before); every GitHub action is pinned to
  a commit; the workflows' token only reads, except to publish.

### Added

- Selecting long output: typing with the mouse button down while dragging
  a selection takes the view to the bottom and keeps the selection's start;
  the keys are sent when the button is let go, and the selection stays to
  be copied. Shift+click (or Shift and a drag) carries a selection on, and
  dragging past an edge scrolls faster the farther out.
- A keyboard shortcut to quit PrzmTerm (*Quit PrzmTerm*): Ctrl+Shift+Q on
  Windows and Linux, which can be changed (to Ctrl+Q, for one); on macOS
  ⌘Q quits from the menu, as before.
- A keyboard shortcut to lock the tab (*Lock the tab*), with no key until
  one is chosen; the tab's menu shows it next to *Lock*.
- Script editor: **Save and Close**; *Save*, which keeps the editor open,
  is now **Apply**.
- Tabs that do not fit stay in one row that scrolls by default
  (*Settings* › *Tabs* › *One row*); *More rows* is still there.
- Tabs in rows take the whole width: only the last row leaves room for
  +, and when that row is full every row leaves it, keeping as many tabs
  a row.
- Tabs of the same session keep their number, *router (9)* stays (9) when
  it is moved or put in a group (it was numbered again by place, so it
  looked as if another tab had moved); a new one takes the lowest free
  number.
- Tabs: a group's label lines up with the tabs at the start of a row too,
  and goes to the next row with the group's first tab instead of staying
  alone at the end of one. In rows of equal tabs the lock and log icons
  sit by the ×, the room left between them and the title.
- Terminal: **Clear scrollback**, **Clear screen** and **Clear screen and
  scrollback** in its right-click menu, the *Edit* menu and *Keyboard
  Shortcuts* (no key). They empty PrzmTerm's copy only: nothing is sent
  and the log keeps everything. *Clear screen* keeps the line being typed,
  at the top; the two that empty the screen wait while a full-screen
  program draws.
- Tunnels: each can be switched off (kept in the session, not opened) and
  has a description under it. Several can be kept for one port with one
  of them on: switching one on, or typing a port another takes, switches
  the other off and says which. Imported tunnels bring their names as
  descriptions.
- Session list: with the padlock open, click, Ctrl+click (⌘ on macOS) and
  Shift+click pick several sessions and folders; right-click one of them
  for **Delete N items…**, one confirmation for all, or drag one to move
  them all.
- Session and script lists: the row whose right-click menu is open stays
  lit while the menu is.
- Deleting a session no longer removes the saved password that another
  session to the same user, host and port still uses; the passwords that
  do go are removed without holding up the window (the system may ask
  about each).
- Deleting a folder but keeping its sessions no longer stops at a name
  already in the folder above: that session or folder takes ` (2)`, and
  the notice says which.
- Import: one window for every source. *File* › *Restore or Import…* and
  *Import from Another Terminal…* (also in **+** by the session list) open
  it: choose where from, pick the file and **Next**; **Back** in the next
  step returns to it.
- Importing another terminal's export now brings, with each session, its
  font and size, the colours of its scheme, the cursor's shape, blinking
  and colour, what Backspace sends, the time on each log line and its local
  and remote port forwards, with the address they listen on (one that
  takes a port another takes comes in switched off; local shell and RDP
  sessions are left out until PrzmTerm
  has them); and from the rest of the file the keyword lists (older
  exports' too), the button bars, the user name of saved credentials, the
  host keys for `known_hosts` and, when ticked, the options PrzmTerm also has (copy
  on select, the paste button, Alt+number for tabs and others).

### Changed

- The unpinned side panel opens when the pointer rests on its tab a moment
  (0.4 s), so passing over the edge on the way to the start of a line no
  longer covers the text; a click or its shortcut opens it at once, and a
  mouse button held never does. *Settings* › *Appearance* › *Open the side
  panel* can make it open at once, as before, or only on a click.
- Another terminal's settings are imported from its XML export only: the
  folder of session files and single `.ini` files are no longer read, and
  `przm import-securecrt` takes the one export file.
- Script editor: the test always uses test values; *As session* is gone.
- Settings: tunnels and triggers are added with **Add tunnel** and
  **Add trigger** under the list, which move down a line with each new
  row, instead of a + beside the last row's ×.
- Settings › Keywords: the rules are one box, with its title, the number
  of rules, a help mark (for the note on overlaps and whole words), *Match
  case* and *Find a rule* in a band at its top, slimmer column titles
  centred in their row, a faint line between rules and *Add rule* in a
  band at its foot; it shows up to eight rules before scrolling. A set is
  renamed with **Rename…** beside *New set* (the *Name* field is gone).
- The interface library is updated (egui 0.38): text is drawn faster,
  touchpad scrolling on Windows no longer stutters, a menu opened with
  the right button no longer closes when the same item is right-clicked
  again, and scroll bars and dividers light up under the pointer after a
  short delay.
- A window's close button is the plain × of its title bar again, without
  the lit square drawn over it; it answers in a small square around the
  cross.
- A window closed and reopened opens as the first time: in the middle and,
  if it was resized, at its default size, instead of where and how it was
  left.
- The Script Guide has a fixed size; it can no longer be resized.
- The windows that ask for the vault's master password (to unlock it or
  create it) are held in the middle, as About, and cannot be moved.
- The question asked before quitting with sessions still connected is held
  in the middle, as About, and cannot be moved.
- The *File Browser* submenu (*SFTP*, *SCP*) is half as wide.
- Resizable windows (*Settings* and a session's settings, the script
  editor, the file browser, the paste window) are resized by PrzmTerm
  itself: a click on an edge that moves a little no longer shrinks them,
  and an edge pulled past the smallest or largest size stops there, the
  opposite edge staying where it is, instead of the window being pushed
  aside. An edge pulled past PrzmTerm's window stops at its side (the
  other side no longer stretches), and a size made by hand is dropped
  when PrzmTerm's window changes size, so it is not taken back when
  PrzmTerm returns to its earlier size. An edge lights up only along its
  straight part, not over the rounded corners. *Settings problems* is no
  longer resizable.

### Fixed

- `przm run` and `przm mcp` say why a connection failed ("Cannot connect:
  Connection refused", an unknown host…) instead of only that it ended
  before a prompt: the last message, sent as the connection closed, was
  not read.
- When the system gives PrzmTerm the keys without telling it that its
  window is in front (on Windows, when the installer opens it), the
  password field showed no cursor and Enter did nothing until PrzmTerm
  was switched away from and back. Keys arriving now count as the window
  being in front, and Enter unlocks the vault from its password window
  wherever the focus is. The log notes when the window comes to the
  front or leaves it.
- On Windows and Linux, Ctrl+Q no longer asks to quit PrzmTerm: it goes to
  the session, where it lets the output go on after Ctrl+S (most servers
  stop the output on Ctrl+S, and typing then seems to do nothing). Quit
  with Ctrl+Shift+Q; on macOS, ⌘Q still quits.
- A session's settings: a long choice in a list (a log file name made
  from a long host name) no longer widens the page and the window; the
  list keeps a field's width, cuts the choice with "…" and shows it whole
  when the pointer rests on it.
- Settings › Keywords: *Add rule* scrolls the rules to the new one, its
  text ready to type, and keeps *Add rule* in sight; a filter in *Find a
  rule* is cleared so it shows.
- Script editor: selecting with the mouse past an edge of the script
  scrolls that way, so what is being selected stays in sight.
- Script editor: pressing on an edge or a corner of the window (without
  dragging) no longer moves the line between the script and the test side.
- Script editor: the test's *Result* title no longer has a note beside it
  that ran under *Copy* on a narrow side; the note shows when the pointer
  rests on the title.
- Windows stay inside PrzmTerm's window when it is made small: Settings
  and a session's or folder's settings no longer draw their title bar
  narrower than their content (with a second edge behind it), and they,
  the script editor, the file browser, the paste window and the script
  guide shrink with it; every other dialog is at most as large as the
  window, its text wraps to fit and what is too tall scrolls, so the title
  bar and the buttons stay in reach.
- Dialogs stay in the middle while PrzmTerm's window changes size, and the
  resizable ones at their usual size (or what fits), instead of staying
  where a smaller window pushed them; nothing blinks when the change ends.
- owned_ttf_parser 0.25.3 and ab_glyph 0.2.33: owned_ttf_parser 0.25.1,
  which the window toolkit uses on Linux, was yanked.

## [1.0.0-rc.23] - 2026-12-10

### Added

- *About* shows the date the version was released (a test build: the day
  it was built).
- Keyboard shortcuts to open the session list and the script list with
  the keyboard in their search (`open_sessions`, `open_scripts`, no key
  until given one in *Tools › Keyboard Shortcuts*). Unpinned, the list
  opens over the terminal and stays until Escape, the shortcut again, or a
  session opened or a script run from it. They do nothing for a list
  taken off in *View*.
- The session list and the script list move with the keyboard while
  their search has it: the first item (or the first match) is marked, the
  up and down arrows move the mark, right and left open and close a
  folder, and Enter connects the session or runs the script marked.

### Changed

- Pasted text goes a line at a time, each waiting 5 ms after its Enter
  (*Settings › Mouse › Pause after each pasted line*): a slow device could
  miss part of a paste that came all at once. Keys typed meanwhile wait their turn. A shell
  that asks for bracketed paste still gets the text at once.

### Fixed

- The SFTP/SCP file browser keeps the keyboard once its list is clicked:
  typing the start of a name selects and shows it, the arrows move, Enter
  opens a folder or downloads a file. Letters typed there went to the
  terminal behind.
- A remote side that sets 80 (or 132) columns, as some devices do when a
  session starts, now gets a clean screen with the text before it kept in
  the history, as on a new page. The window keeps its width. Its output
  was written over, or among, what was already on the screen.
- The *Vault* menu of a button's or a keyboard shortcut's text puts the
  password or user name where the cursor is (in place of the selection),
  and the cursor after it. It always went to the end.
- *Tools › Keyboard Shortcuts*: Send text, Run script and Press button
  each keep their own text. The text typed for one, or the button chosen,
  showed in the others when switching between them.
- Tabs in more than one row line up: every tab takes the same width and
  each row fills the bar, long titles end in "…", + follows the last tab,
  and the active tab on an upper row is a box outlined in the accent
  colour instead of its outline running over the tabs below it. *One
  row* is unchanged.
- p521 0.14.1 and ecdsa 0.17.1 (RUSTSEC-2026-0662; the advisory concerns
  signing prehashes of 66 bytes or more, while PrzmTerm signs with P-521
  keys only through ordinary SHA-512 signing).

## [1.0.0-rc.22] - 2026-12-09

### Changed

- Tabs of the same session are numbered while more than one is open,
  *router (1)*, *router (2)*…, left to right, and numbered again as they
  close or move: closing *router (1)* makes *router (2)* the new
  *router (1)*. Before, a tab kept the number it opened with.

### Fixed

- A paste with line breaks waiting to be confirmed belongs to the tab it
  was pasted in: another tab in front hides it, coming back shows it as
  left, and its title names where it goes (*Paste into router (2)*). It
  goes to its own session even when tabs close or move meanwhile (it
  could go to another one), and is dropped if that session's pane closes.
  The terminals stay usable while it waits: copy something in another
  session and paste it into the text. Escape and ⌘Enter (Ctrl+Enter) are
  the window's only while the keyboard is in it.

## [1.0.0-rc.21] - 2026-12-08

### Changed

- Windows: PrzmTerm installs from a Windows Installer package (`.msi`)
  instead of the setup program (`-setup.exe`), which antivirus programs
  kept flagging as they learnt each new release. It asks the same: only
  for you (no administrator) or for everyone, the PATH and a desktop
  shortcut. It installs over a copy from the setup program, in the same
  folder and with the same choices, and takes its place in *Apps*; the
  next updates come as `.msi`, installed once PrzmTerm has quit (Windows
  Installer shows its progress, and asks for an administrator when
  PrzmTerm is for everyone). A copy installed by the setup program of
  1.0.0-rc.20 or earlier cannot run an `.msi`: for you alone, it updates
  from the `.zip` and moves to the `.msi` at the next update; for everyone,
  it leaves the `.zip` in Downloads, and the `.msi` from the release page
  installs over it.
- Windows: the programs' version (*Properties* › *Details*) now counts
  release candidates, 1.0.0.21 for 1.0.0-rc.21.

## [1.0.0-rc.20] - 2026-12-08

### Added

- A see-through window on macOS and Linux (*Settings* › *Appearance* ›
  *Transparency*): the desktop shows through the terminal, the tab strip
  and the pinned session list, while text, menus, the title bar, the
  toolbar, the button bar, the status bar, dialogs and the session list
  opened over the terminal stay solid.
  The opacity goes from 60 % to 100 % and changes at once, as does turning
  it on and off; the window can turn solid while another one is in front.
  On Linux it needs a desktop that composites its windows. Not on Windows
  yet: a window there keeps an opaque surface under what PrzmTerm draws.
- *Settings* › *Mouse* › *Check pasted text*: from how many line breaks
  pasted text (by the keys or the mouse) is shown to check first, 1 as
  before, or off to paste everything at once (`paste_check_breaks`).

### Changed

- macOS: the toolbar is the title bar, as in today's editors: Quick
  connect centred beside the system's buttons, the split and file buttons
  at the right, one row less above the terminal. It stays solid in a
  see-through window; the system still moves the window from it, and a
  double click on its empty part zooms or minimizes as *Desktop & Dock*
  says.
- The terminal's text reaches both its top and its bottom edge, at every
  window size, font size and zoom: what is left over (less than a row) is
  shared out between the rows, a fraction of a point each, where it went
  all above the first row.

### Fixed

- The terminal takes the keyboard back whenever nothing else has it: after
  pasting from its right-click menu, after Escape, and when the window is
  in front again (typing went nowhere until the terminal was clicked).

## [1.0.0-rc.19] - 2026-12-06

### Fixed

- File browser: widening a column to its limit no longer makes the window
  creep wider until it passes the screen edge. The columns are laid out in
  whole points that never add up to more than the window has, and the
  window is never larger than the screen, so its corner stays in reach.
- File browser: a column's edge follows the pointer. Dragged past its
  limit and back, it waits until the pointer is over it again, instead of
  moving while the pointer is somewhere else.

### Security

- The change of release key is called off: the app no longer accepts the
  key that 1.0.0-rc.18 brought (`980C F280 D945 850F 226B 0BA3 1408 256E
  BC7E 47C0`), which signed none of the releases that are out. Releases
  stay signed with `7DD0 DEC1 0FB0 F51E E1AD 6455 96A1 88FD 92F2 8ECF`, so
  every earlier version, 1.0.0-rc.17 included, takes this update.

## [1.0.0-rc.18] - 2026-12-06

### Fixed

- The PrzmTerm shell (the first tab): Left and Right move the cursor in the
  line, and Home, End, Ctrl+A, Ctrl+E and Delete work, to fix a typo in the
  middle of a command.
- The file browser's transfers use its whole width: the name about two
  fifths, the progress bar the rest, Cancel at the end. A finished one
  shows its size and a check (a warning and the reason when it failed) at
  the right end, instead of "done" after the name.
- File browser: a long name no longer widens the window. The name column
  sets the width and the name ends in … (whole on hover), so the column
  narrows and the window shrinks from its corner as asked. *Hidden files*
  moved to the end of the path row, where it no longer lands on *Delete*
  in a narrow window.
- *File › Back Up Settings* is compact: the parts in two columns, the
  window as wide as they are, instead of one column in a wide window.
- The terminal's last line stays just above the bottom edge at every font
  size and zoom: the space left over, less than a line, goes above the
  first line instead of under the last.
- The active tab stands out on every background: a line runs along the
  bottom of the tab strip and rises around the active tab, open into the
  terminal, so the tab and its terminal read as one sheet (on Windows the
  tabs could hardly be told from the strip).

### Added

- Windows and Linux: a double click on a backup or export (`.przm`) opens
  PrzmTerm in *Restore backup* or *Import sessions* (the setup program and
  the `.deb` register the file type). A PrzmTerm already open takes the
  file and comes to the front instead of a second copy starting.
- *Settings › Tabs › Active tab colour*: *Default* (the terminal's
  background, as before) or a colour of your own (`active_color` under
  `[tabs]`). Its title is black or white, whichever reads better (4.5 to 1
  at least, on any colour), and a status, warning or logging icon too
  close to the tab's colour is drawn darker or lighter in its own hue until
  it shows (a darker green plug on a green tab).

### Changed

- *File Browser › SCP*'s hint is as short as SFTP's: "Browse and transfer
  files over SCP".
- Folders, sessions and scripts are offered the lively colours again (red,
  orange, yellow, green, teal, blue, purple, pink), the buttons' own. A
  session open in a tab no longer turns its icon green, which hid its
  colour: a green plug, the tab's, shows before its icon.

### Security

- The release key is being changed: the app now also accepts
  `docs/release-key-next.asc` (fingerprint `980C F280 D945 850F 226B 0BA3
  1408 256E BC7E 47C0`, expires 2028-12-05), which signs the releases
  after this one. This release is still signed with the current key, so
  updates keep working across the change.
- Updates: the download goes to a new folder of a random name (private to
  the user on Linux and macOS) instead of one named after the version, and
  the file is checked against the signed checksum again where it is used:
  archives are unpacked from the checked bytes, the `.dmg` and `.deb` are
  checked right before they are opened, and the Windows setup program is
  checked, and held so it cannot change, when PrzmTerm restarts to run it.
  Before, a program of the same user (or, on Linux, another user who made
  the folder first) could replace the file between the check and its use
  (TOCTOU, CWE-367). Leftover update folders are removed at start.
- russh 0.65.4 (GHSA-736f-c93q-9fwx and GHSA-9264-jvgf-6w2f, in parts of
  russh PrzmTerm does not use: the agent server, and a key-exchange
  callback that ignores the shared secret), now required from 0.65.1; with
  it rsa 0.10.0, fixed for RUSTSEC-2023-0071 (Marvin), so `deny.toml`
  needs no exception for it. pin-project-lite 0.2.19 (0.2.17 was yanked),
  and `cargo deny` now fails on a yanked crate.
- The update check honours the release key's life: a signature counts only
  if it was made while the key was valid and the key has not expired since
  (today's key expires on 2031-11-07). Releases may be signed by any of a
  list of keys compiled in, so the key can be changed without breaking
  updates; docs/VERSIONING.md describes how, and what to do if it leaks.
  Publishing a release now goes through the `release` environment, which
  can hold the key and require the maintainer's approval.
- Regular expressions run on what the remote sends (keyword highlighting,
  triggers, find, the CLI's `--prompt`) give up after 100,000 backtracking
  steps on a piece of text instead of the library's million, so a rule that
  backtracks badly cannot stall the terminal; the escape sequence reader no
  longer relies on every parameter group having a number.

## [1.0.0-rc.17] - 2026-12-04

### Added

- Sessions can have a colour, as scripts do: right-click a session ›
  *Color* colours its icon in the session list (`color` in its file). A
  session open in a tab keeps its green icon.
- The colours offered for folders, sessions and scripts leave out the
  app's own (green for connected, red, orange and amber for disconnected,
  warnings and folders, teal for logging): brown, sky, blue, indigo,
  purple, pink and slate. Colours already chosen stay. Buttons keep their
  palette.
- Backups and restores by part: *Back Up Settings* and *Restore or import*
  list the parts (sessions, session defaults, app settings, keyword sets,
  buttons, scripts, shortcuts, vault, known hosts) to tick.
- A script manager: the side panel has a **Scripts** tab, below *Sessions*
  on its edge, that lists the scripts folder in folders like the sessions
  (search, new, drag between folders, right-click for more; run, edit and
  delete on the row). The script editor checks the script as it is typed
  and has a **Test** that runs it without a device: it asks the script's
  questions and shows what it would type at the prompt. Moving or renaming
  a script updates the buttons that run it. Scripts (their icons) and their
  folders can have colours. *Tools › Script Manager* opens the editor, whose
  *Script* list opens any script, and *Tools › New Script* a new one.
- The log writes down, to find what goes wrong on one computer: the window
  minimized, restored (with its size) and maximized; frames slower than a
  quarter of a second; and typing that waited or took long to go out. The
  detailed log adds the window's size and replies that came more than a
  second after typing. Only times, never what was typed or shown.

### Changed

- *About PrzmTerm* and *Help › Website* lead to the new site,
  rodrigoprazim.github.io/przmterm, instead of the repository.
- Every icon is Lucide's, none drawn by hand or taken from a font's
  symbols: the arrows of folders, drop-down lists, submenus and sections;
  ticks and check boxes; windows' close cross; the help mark; the no-colour
  swatch; search fields; the weak-algorithm warning on a tab; the status
  bar's Stop, running script, Send to all, Transfer and Separate; transfer
  arrows; the file browser's files, folders, links and sort order.
- Menus of short entries are narrower: the button editor's *Vault* menu
  and its entries, the terminal's right-click menu, the **+** of the
  session list, the button groups' and tab groups' menus, and the pickers
  of shells, jump hosts, serial ports and rates. *Vault*, *Ports* and
  *Rates* show Lucide's chevron.
- The side panel's edge has a tab for the sessions and one for the scripts,
  pinned or not, each opening when the pointer is on it; it shows the one
  chosen, kept for the next start. *View › Session List* and *Script List*
  take a tab off the edge or put it back, as *Button Bar* does the button
  bar; the pin pins the panel on whichever is shown.
- The Script Guide's examples and snippets open in the script editor
  (*Open in the Editor*) instead of being saved from the guide.

### Fixed

- A backup left out the app's settings (*Settings*: appearance, mouse,
  tabs…), and after a restore the app wrote its settings, shortcuts and
  scripts from before back over the restored ones.

## [1.0.0-rc.16] - 2026-12-03

### Changed

- macOS: the system's own window tabs are off, and with them *Show Tab Bar*
  and *Show All Tabs* in the View menu, which had nothing to do with
  PrzmTerm's tabs.

## [1.0.0-rc.15] - 2026-12-03

### Added

- *Settings* › *Tabs* › *Tabs that do not fit*: *More rows*, as before, or
  *One row*, which scrolls (mouse wheel or the ‹ › arrows at its end) and
  has a list of every tab, with their connection icons; the tab you go to is
  scrolled into sight.

- *View › Keyword Colors* takes the keyword colours off the tab in front
  for a while, to read the output plain (the device's own colours stay);
  *Keyword colors off* in the status bar shows them again, as do the entry
  and reconnecting. It can be given a key in *Keyboard Shortcuts*.

### Changed

- *View*: *Session List*, *Button Bar* and *Keyword Colors* are ticked
  while shown, instead of saying Hide or Show.
- macOS: the menu bar follows the app as the window menus do elsewhere:
  ticks, entries that change (*Stop Logging*…) and entries that cannot be
  used now greyed out.

- The button bar stays one row: the buttons that do not fit are in the list
  of a › at its end, each with a square of its colour.
- The session list opens as it was left: pinned or not, and as wide.
- The session list open over the terminal (unpinned) can be made wider or
  narrower by its right edge, as the pinned one.

### Fixed

- *Settings* › *Tabs* was not saved: its options went back to the defaults
  and did not take effect.

## [1.0.0-rc.14] - 2026-12-02

### Added

- *Settings* › *Tabs*: what a double click on a tab does
  (nothing, close, clone, clone to a new window, move to a new window,
  reconnect or rename); asking before closing a connected tab (on);
  reconnecting in a session's disconnected tab instead of opening another
  (on); numbering a second tab of the same session, *router (2)* (on);
  Ctrl+Tab to the tab used last, as Alt+Tab does (off); Alt+1 to Alt+9
  (⌘1 to ⌘9 on a Mac) to go to a tab (on on a Mac only, as Alt+number
  also reaches the shell). `[tabs]` in `preferences.toml`; files without it
  keep what tabs did, with these defaults.

### Changed

- Questions start with the keyboard on their main button, so Enter or Space
  answers them and Tab goes to the other; the ones that delete something
  (a session or folder, a vault entry, a button group, a keyword set,
  remote files, the changes in a settings window) start on Cancel (or
  *Keep editing*). Enter on Cancel no longer confirms.
- The password vault window is redone: a search at the top; each entry
  with how many sessions and folders use it, and a pencil and a red bin to
  edit and delete it; a short explanation and a button when it is empty;
  *Lock*, *Change Master Password* and *New Entry* at the bottom. The entry
  form has an eye on each secret instead of one checkbox, and the key
  passphrase under *More* (open when the entry has one), with what it is
  for: only SSH keys protected by one. Its buttons lose their "…".
- *Keyboard Shortcuts* in two parts: **PrzmTerm commands**, all of them
  in a bordered list, each with its keys as key caps (or a dash) and a
  pencil, whose dialog
  shows the command, its keys and the built-in ones, with *No Shortcut* to
  take the key off; and **your shortcuts** (text, scripts, buttons), with a
  pencil and a red bin. *New Shortcut* is the window's main button, and the
  buttons lose their "…".
- Keys are recorded in a *Record Keys* window of their own, which *New
  Shortcut* opens first; leaving it without keys shows that the shortcut
  still needs one, and *Record* turns blue until it has.
- *Settings* › *Mouse*: the note that the terminal loses its right-click
  menu shows only when *Paste with* is *Right*.

### Fixed

- Find and the zoom shortcuts came back after being deleted (they are
  added to keymap files from before they existed). A command's key taken
  off is now kept in the file as `keys = ""`.
- In *Keyboard Shortcuts*, Esc in a dialog closed the whole window too, and
  a dialog opened a second time could open behind the window.

## [1.0.0-rc.13] - 2026-11-30

### Changed

- The session list's ‹ is a pin, lit while the list is pinned. Unpinned,
  the list folds to a strip half as wide as before, with *Sessions* up it;
  the list opens over the terminal while the pointer is on the strip (the
  terminal keeps its size) and folds again a moment after it leaves; a menu
  opened from it keeps it open.
- Ctrl+Shift+W (⌘⇧W) closes the tab; *Close pane*, which closes one pane of
  a split tab, has no shortcut by default.
- A folder with no colour of its own has a yellow icon in the session list
  (a file manager's folder yellow, deeper in the light look so it reads);
  its name stays in the text colour. A colour picked for a folder still
  replaces it.

### Fixed

- The block cursor is drawn in its colour as set: it was laid at 60 %
  over the background, so `#00ff00` looked duller than the same green in
  a highlight. The character under it is drawn on top in black or white,
  whichever reads on the colour.

## [1.0.0-rc.12] - 2026-11-30

### Added

- Timestamps in session logs: *Timestamp each line* (in a session's, a
  folder's or the global *Logging* page) starts every line with the time it
  arrived, `[2026-11-30 17:49:03] router# show clock`. The format is picked
  from a list (date and time, with milliseconds, time only, ISO 8601) or
  written in strftime codes, checked as it is typed; *Time zone* gives
  local time or UTC, for the stamps and the date and time in the file name.
  A line arriving in parts has the time of its first part; empty lines are
  stamped too. `[log]` `timestamp`, `timestamp_format` and `utc` in the
  settings files; files without them log as before.
- The log's *File name* is a list (session with date and time, the same
  with separators, one file a day, the host with date and time) and
  *Custom*, each shown as the name it gives; a preview shows a stamped line.
- Menus: *File*, *Edit*, *View*, *Session*, *Tools* and *Help*, with each
  command's keyboard shortcut beside it, in the window's top bar on Windows
  and Linux (on the row of Quick connect) and in the menu bar on macOS.
  *Edit* also copies, pastes and selects all in the terminal.
- The log icon on a tab whose session is logged, in the log button's teal,
  with the file in its tooltip.
- Tabs show *reconnecting* (arrows, amber) while an automatic reconnect is
  waiting.
- Quick connect remembers what was opened with it: the arrow beside the
  field lists the last 20 (newest first) to open again, or clears them
  (kept in `preferences.toml`, `quick_connect_history`). A click on its (?)
  lists examples, and one clicked goes in the field. It connects on Enter;
  the *Connect* button is gone.
- Buttons of the button bar can have a colour: right-click › *Color*, or
  *Color* in the button's editor (eight colours or any other from the
  picker; `color = "#rrggbb"` in `buttons.toml`). Their text turns black or
  white, whichever reads.
- The Debian / Ubuntu package carries AppStream metadata, so software
  centres (GNOME Software, KDE Discover) show it as *PrzmTerm* with its icon
  instead of the package name `przmterm`.
- *Help › About* of a test build shows its run number and commit
  (`1.0.0-rc.11+test.85.0f122fd`).

### Changed

- Session logs are written on a thread of their own: a slow or network
  disk no longer holds up the window. Each is flushed whenever nothing more
  is waiting, and its end line written when it stops.
- Quick connect's field takes the width the top row leaves (wider in a wide
  window): the *Quick connect* label is gone (the empty field says it, and
  a ⚡ before it, which puts the keyboard in the field when clicked; on
  macOS it starts the row, nearer the edge; on Windows and Linux the line
  after *Help* is as far from it as from the ⚡) and
  its (?) is between the field and the history arrow; an example picked
  from the (?)
  puts the cursor at its end, ready to edit; an error shows under the
  field, outlined in red, until the target is changed.
- *Close This Pane* is in *View*, with the splitting (it closes one pane of
  a split tab); *File* keeps *Close Tab*.
- Test builds are numbered (`…+test.85.0f122fd`), so each `.deb` is newer
  than the one before for dpkg and installs over it; with the commit alone
  a later build could count as older and not be installed.
- curve25519-dalek 5.1.0 (RUSTSEC-2026-0620; its AVX-512 backend, the one
  affected, was never built into PrzmTerm).
- Logging is on by default: every connection is logged unless *Log to
  file* is turned off (`[log] enabled = false`).
- The status bar starts with where the pane is connected: its state,
  `user@host:port` in monospace and the protocol; then the size, the zoom
  and the legacy badge. The version is no longer there (it is in About; a
  newer release still shows). The log button shows the file's name on
  teal while logging (not red: logging is not an alarm), *Not logging*
  otherwise.
- The tab's menu in groups (the connection, the tab, scripts and files,
  panes and windows, closing), with shortcuts beside the entries.
- The **+** above the sessions keeps New session, New folder and the
  SecureCRT imports; the app's other windows are in the menus.
- The keyword rules' colour column says *Background* in full.
- Highlights: the text field takes the window's width, the buttons line
  up on the right.
- One *Settings* window for PrzmTerm's own settings (*General*,
  *Appearance*, *Mouse*) and the session defaults (the global settings);
  the gear above the sessions opens it at the session defaults. Update
  checks, the settings folder, backup, the vault, shortcuts and the
  detailed log are on *General*.
- The settings windows (Settings, and a session's or folder's) are larger
  and resizable, over a dimmed window, with a side menu of pages and a
  footer that stays put. Changes are kept until *Save*: the footer says
  when there are unsaved changes, *Save* waits for one, and *Cancel*, Esc
  or × ask before throwing changes away. *Restore defaults* clears the
  page shown.
- Errors show under their field as they are typed (a port outside
  1–65535, a missing host or serial port, a key file that does not exist,
  numbers, triggers, tunnels, blocked commands), with a red dot on the
  page in the side menu; *Save* waits until they are fixed.
- Pages reorganised: *Login* is *Authentication*; keepalive, auto
  reconnect and anti-idle are on *Connection* under *Keep alive*; debug
  login, legacy algorithms and the SCP shell are under *Advanced*. Every
  option has a line saying what it does; switches replace check boxes.
  ↺ (*Use the inherited value*) says where the inherited value comes from
  (a folder, the global settings or PrzmTerm's default).
- *Legacy algorithms* is on by default: old SSH key exchanges, ciphers and
  MACs are offered after the modern ones, so old switches and routers
  connect without changing anything (a modern server still picks a modern
  one; a connection that does not shows the *legacy* badge).
  `legacy_algorithms = false` offers only modern ones.
- The tab's menu says *Session Settings* (it was *Session Options*); the
  list's menu has *Session defaults*.
- A new look for the interface, dark and light: zinc greys, a deeper blue
  accent, rounder corners on controls (6) and windows (10), Inter Medium on
  buttons, and status colours (connected, disconnected, legacy, logging)
  from one set of colours. Text sizes and the height of controls are as
  they were. Every text colour reads at a contrast of 4.5:1 or more.
- Shared controls across the dialogs: main, secondary and red (delete)
  buttons, fields with their error under them, monospace fields for
  hosts, ports, numbers and paths (with *Browse…* beside them), switches,
  segmented choices, and a (?) beside technical options that explains them
  (keepalive, legacy algorithms, X11, SCP shell, jump host…). Each shows a
  blue ring while it has the keyboard, and Tab goes round a dialog's
  controls instead of the window behind it.
- *Settings*: the mouse options are switches, and *Paste with* is one
  choice of *Off*, *Middle* or *Right* (the same `[mouse]` keys).
- The terminal's built-in font is JetBrains Mono (with the line height
  Hack had, so as many rows fit). Sessions that never chose a font get it;
  Hack is still in the font list as *Hack (built-in)*, and monospace text
  in the interface is JetBrains Mono too.

### Fixed

- A text field no longer loses the keyboard when what is typed in it
  becomes wrong (a port out of range, an unknown code): typing goes on in
  the field.

## [1.0.0-rc.11] - 2026-11-26

### Added

- *Reset terminal* in the terminal's right-click menu, the tab's menu (all
  of its panes) and as a keyboard shortcut to set: undoes what a program
  left set when it did not end cleanly, such as its screen, arrow keys on
  the mouse wheel or a scroll region, keeping the text and the history.
  Nothing is sent to the server.
- A colour picker of PrzmTerm's own for every colour (cursor, terminal,
  keywords, highlights): a palette, the colours picked lately, a
  saturation and brightness square with a hue bar, and the colour as hue,
  saturation and lightness, red, green and blue, or hex to type in, with
  the colour before beside the new one.

### Changed

- The session list remembers which folders were closed: they stay closed
  the next time PrzmTerm starts (`closed_folders` in `preferences.toml`).
- SSH tunnels in the session settings: the address field takes the rest
  of the row, so it shows whole, and + follows the last tunnel (as in
  login triggers) instead of staying on the first.
- Progress bars (downloading an update, file browser transfers) are thin
  and flat, with what is being done and the percentage above the bar,
  instead of egui's rounded bar with the text inside it. When the size is
  not known, a piece of bar slides along.
- Menu items no longer end in "…" (*Settings*, *Edit*, *Export session*,
  *Font, Colors and Cursor*…), nor do the file browser's buttons.
- A folder icon at the top right, beside the split icons, opens the file
  browser of the session shown: SFTP or SCP.

### Fixed

- The file transfer dialog kept the same width whatever the protocol: a
  field filling its row (the file to receive, the SCP path) made it wider
  than its tabs and buttons, leaving an empty strip on the right.
- Editing in nano garbled lines and put the cursor in the wrong place (a
  character seemed left over, a space seemed added): nano went back to a
  tab stop with CBT (`CSI Z`), which the terminal ignored. It now follows
  tab stops as xterm does: CBT, CHT (`CSI I`), and stops set and cleared
  (HTS, TBC). It also supports insert mode (IRM) and REP, which
  `xterm-256color` promises and full-screen programs may use.
- SSH: the remote terminal's erase character is what Backspace sends, and
  it knows the text is UTF-8 (as OpenSSH tells the server). With `^H`
  (the default), Backspace erased nothing in programs that read a plain
  line, such as `read` or a password prompt.
- With some installed fonts the terminal's text lost its colours and came
  out all white (Lucida Console on Windows, a usual choice in SecureCRT
  settings): their small-size bitmap glyphs were drawn as pictures in their
  own colour. Those bitmaps are now left out and the fonts' outlines used.

## [1.0.0-rc.10] - 2026-11-25

### Added

- **+** › *Diagnostics…*: the version, the system, the graphics card and
  driver in use and how the terminal is drawn, to copy; the log file, which
  PrzmTerm now writes on every system (Windows had none), keeping the run
  before; and a *Detailed log* switch. Graphics errors are written to the
  log instead of closing the app, and crashes leave their reason in it.
  The log notes sessions opened and closed (and why), connection steps
  and errors, file transfers, scripts, session logs, the vault locked and
  unlocked, settings saved and the update check; the detailed log adds
  each step of a connection (as *Debug login*), the file browser's
  operations, escape sequences the terminal does not support, keyword
  sets loaded, window scale and terminal sizes. No passwords and nothing
  typed or shown in the terminal go into it.

### Fixed

- A window's close button answers in the whole corner of its title bar,
  not only on the cross itself.
- *Check for Updates…* works when GitHub's API turns the check down
  (it answers 60 requests an hour per address, shared by a whole company
  network): the release is then found from the releases' feed and files
  on github.com. Why the API refused, and until when, goes to the log.
- Windows: the title bar is drawn in the interface's own colours (Windows
  11), as part of the window, and changes with the look at once. It kept
  the old colours when the look changed, with buttons in the new ones (a
  dark bar with a close button that could not be seen).

## [1.0.0-rc.9] - 2026-11-22

### Added

- *Backspace sends* in the session settings (*Terminal*): `^H` (BS, now
  the default, as in SecureCRT) or `^?` (DEL, what PrzmTerm sent before).
  Huawei VRP and Nokia read DEL as "delete the character under the
  cursor", so Backspace seemed to work backwards there.
- *Mouse* options in *Settings…* (for the whole app, all off until chosen):
  copy on select, paste on the middle or right button (the right one then
  replaces the terminal's menu), hide the pointer while typing, open web
  addresses with Ctrl+click (⌘+click), and triple-click with the line break.

### Changed

- *About PrzmTerm* reads "A fast, lightweight terminal for SSH, Telnet and
  serial, built in Rust."
- The yes/no choices in the session, folder and global settings (debug
  login, legacy algorithms, X11 forwarding, reconnect, log to file) are
  checkboxes.
- *Appearance…* is now *Settings…* (PrzmTerm's own: the look and the mouse,
  ⌘, on macOS). The macOS menu no longer has the sessions' global settings
  as a second *Settings…* (they stay on the gear), and its items have no
  icons (macOS 26 put icons on only some of them).
- Keyword sets have their own *Keywords* page in the session, folder and
  global settings: the set the session uses at the top (a set that is gone
  shows as *not found*), the sets' editor below (no separate window, no
  *Keyword sets…* menu entry). *Editing* picks the set to edit and says
  which sessions use it; deleting asks in a popup; the rules take the
  whole width; changes are saved with the settings.
- Open sessions that use an imported keyword set highlight with it at once.
- *Import from SecureCRT…* asks for a folder only when there are sessions
  to import (keyword sets and buttons are for every session).

### Fixed

- `url` 2.5.9 (RUSTSEC-2026-0592: a stack overflow on nested `blob:`
  URLs, through the file dialog and the browser opener).
- Deleting a keyword set no longer leaves sessions naming it (which printed
  "No such file or directory" at each connection), and renaming one renames
  it in the sessions that use it. A missing set is ignored quietly.
- The keyword window no longer makes a new set on its own when there are
  none or the last one is deleted.

## [1.0.0-rc.8] - 2026-11-19

### Added

- PrzmTerm shell: `add <name> <target> [-f folder] [-l user] [-p port] [-c
  credential] [-i key] [-J jump] [-d description] [--replace]` saves a
  session, making its folders; `delete <session>` (or `rm`) deletes one
  after asking, and `delete -f <folder>` a folder and what is in it (Tab
  after `-f` completes folders and subfolders, and `-c` must be an entry
  of the password vault, which Tab after it lists);
  `export [text]` prints the `add` lines of the saved sessions, to paste into
  another PrzmTerm and move them there.
- `przm add`, `przm delete`, `przm export` and `przm import`: the same
  session commands from a system shell (`delete --yes` for scripts; `-c`
  opens the vault only for an entry no session uses yet), and `przm
  sessions` shows descriptions. Tab completion for `przm` in zsh, bash and
  fish (`source <(COMPLETE=zsh przm)`), with sessions, folders and vault
  entries.
- The *Folder* list in a session's settings is a tree with a search and
  *New folder in …*; the new folder is made when the session is saved.
- Sessions and folders have a *Description*, shown in the session list
  (also found by its search) and by `sessions`; imported from SecureCRT.

## [1.0.0-rc.7] - 2026-11-18

### Added

- Tabs can be dragged along the tab bar to reorder them; dropped among a
  group's tabs, a tab joins the group.
- SFTP / SCP browser: a right-click menu on files and folders (Open,
  Download, Rename, Delete, Copy Path, Copy Name, and the folder's New
  Folder, Upload and Refresh), for the selection; right-clicking outside
  it selects that item. The list's empty part has the folder's menu.
- *Log to File…* (right-click **Log**): logs the current session to a file
  you name, anywhere, until it closes, without changing its log settings.
  *Save History As…* writes the history and the screen to a text file.

### Fixed

- A session that is open takes its changed settings when they are saved
  (SCP shell, font and colours, history size, keyword set, triggers,
  anti-idle, logon script, auto-reconnect) instead of only after every tab
  of it was closed and opened again. A running log keeps its file; a new
  log name is used when the log is next started. Connection settings are used at the
  next reconnect, and the message after saving says so.
- The SCP file browser no longer shows "Opening SCP…" for ever when the
  SCP shell cannot start (e.g. `sudo su -` on a host without sudo): it
  says why and offers *Open without the SCP shell* (as the user logged in,
  marked in the window); closing the window gives up.
- SFTP and SCP browser errors are said once and alike: a missing folder is
  "No such file or directory" in both (SFTP said "No such file: No such
  file", SCP repeated the shell's "bash: line 1: cd: …").

## [1.0.0-rc.6] - 2026-11-14

### Added

- SFTP / SCP browser: the columns are resized by dragging the line between
  two headers (double-click it for the first widths); text that does not
  fit is cut with "…".

### Fixed

- SFTP / SCP browser: the window no longer grows taller on its own or
  springs back when made smaller. It opens in the middle at its first size,
  and its buttons wrap when it is narrow.

## [1.0.0-rc.5] - 2026-11-13

### Added

- Find in the session: Ctrl+Shift+F (⌘F on macOS), the magnifier in the
  status bar or the terminal's right-click menu opens a find bar that
  searches the history and the screen as you type, with match case and
  regular expressions, a count, older / newer (Enter / Shift+Enter) and the
  matches marked on the scroll bar. In a split tab it can search every pane.
- Highlights of one session, while it is open: text or a regular
  expression marked in a colour (eight neon ones, or any from the palette),
  the text only or the whole line, over the
  program's own colours, with marks on the scroll bar. Set in the
  *Highlights* window (status bar), from a selection (right-click ›
  *Highlight*) or from the find bar. A highlight that turns up in a tab not
  looked at marks the tab in its colour. They can be saved as a keyword set.

### Changed

- The macOS disk image opens on a styled window: PrzmTerm's background, the
  app and Applications side by side with an arrow between them, and the
  app's icon on the volume. The Windows setup program shows PrzmTerm's
  artwork instead of the default pictures.

## [1.0.0-rc.4] - 2026-11-12

### Added

- A Debian / Ubuntu package (`…-linux-x86_64.deb`) next to the `.tar.gz`:
  PrzmTerm in the applications menu with its icon, `przmterm` and `przm` in
  /usr/bin. A copy installed from it updates itself with the new package,
  asking for an administrator's password.
- A Windows setup program (`…-windows-x86_64-setup.exe`) that installs for
  everyone (needs an administrator) or for the current user only (no
  administrator), with a Start menu entry, an optional desktop icon, `przm`
  on the PATH and an uninstaller. A copy installed with it updates itself
  through the new setup program, the same way it was installed.

- Deleting a folder can keep its sessions (checked by default): they and
  its subfolders move up a level, with the folder's settings written into
  each, so they connect as before.
- A connection's tab starts with an icon: a green plug while connected, a
  red unplugged plug once it has ended (instead of ○). A tab not looked at
  shows a green pulse while output comes in and a green bell once it stops
  (a command finished), until it is opened. Split panes show the same in
  their caption.
- An import wizard for SecureCRT: it lists what was found (sessions by
  folder, keyword sets, button groups) with a box for each, marks what is
  already here, and asks what to do with that: skip it (the default, so
  importing again adds nothing), replace it or keep both. The target folder
  can be changed there.
- The SecureCRT import brings the button bars too (`ButtonBarV5.ini` in
  SecureCRT's Config folder, picked with the other files or found next to a
  Sessions folder): each bar becomes a button group. Send String buttons
  keep their text; Send Credentials buttons type the vault entry of the same
  name. Buttons that type a password send only at a password prompt;
  functions PrzmTerm does not have are listed as skipped.
- Folder colours: *Color* in a folder's right-click menu, in its settings
  and in the *New folder* dialog colours its icon and name in the session
  list (`color` in `folder.toml`; none by default).
- Right-clicking the free space of the session list: new session, new
  folder, expand all, collapse all, reload, global settings and showing
  the settings folder.
- *Settings problems*: the warning under the session list opens a list of
  the files with problems, what is wrong with each and what can be done
  (edit the session, remove unknown settings, open, show or delete the
  file, reload). A SecureCRT import names the sessions it wrote without a
  host or serial port.
- The session list shows each session's kind: a terminal for SSH, a screen
  for Telnet, a cable for serial, a laptop for a local shell.

### Changed

- PrzmTerm opens maximized.
- Windows: the desktop app is `PrzmTerm.exe` (`przm.exe` stays). A 1.0.0-rc.3
  copy unpacked from the `.zip` cannot install this update itself: it
  leaves the file in Downloads.
- The settings folder is `PrzmTerm` on macOS and Windows
  (`~/Library/Application Support/PrzmTerm`, `%APPDATA%\PrzmTerm`); the old
  `przmterm` folder is renamed when PrzmTerm or `przm` starts. Linux keeps
  `~/.config/przmterm`.
- A session open in a tab has a green icon in the session list instead of
  a green dot before its name.
- The interface's icons are [Lucide](https://lucide.dev)'s (ISC licence),
  from a small font, instead of drawn lines; the Log and Buttons buttons
  in the status bar have icons too.

### Fixed

- The Linux build needed the C library of Ubuntu 26.04 (it was built on
  the newest Ubuntu): it is built on Ubuntu 22.04 again, so it runs on
  Ubuntu 22.04, Debian 12 and newer.
- Importing SecureCRT's Config folder read the session templates
  (`Default.ini`, `Default_RDP.ini`, `Default_LocalShell.ini`) as sessions:
  its Sessions folder is now read as the top level, without them, and only
  the newest button bar file.
- Small dialogs (new or renamed folder, tab and button group names, script
  prompts, the master password prompt, vault entries, the master password
  change, SFTP names and passwords, file transfers, imports, the settings
  folder, send to group): their text fields reach the dialog's edge, and
  long messages wrap inside it.
- A folder made while there were no sessions yet was not shown: the list
  said "No sessions yet" until a session existed.
- A session that could not connect (a serial one without a serial port,
  say) was saved but not listed: the session dialog now says what is
  missing instead of saving it.
- Windows: no console window opens with PrzmTerm.
- A maximized window flickered as the mouse moved on some Windows
  computers: PrzmTerm now draws with Direct3D 12 on Windows and asks for
  the integrated graphics where there are two (`WGPU_BACKEND` and
  `WGPU_POWER_PREF` still choose otherwise).

## [1.0.0-rc.3] - 2026-11-10

### Added

- *Only when* on buttons and on shortcuts that send text (`only_when` in
  `buttons.toml` and `keymap.toml`): a regular expression the prompt must
  end with, right before the cursor, such as `(?i)password:|senha:` or
  `]#`. Pressed at any other prompt, nothing is typed and the status bar
  says why, so a button that types a vault password does not show it at
  the shell by mistake. The button dialog warns when a button types from
  the vault without one.
- Changing a button or shortcut that types from the vault (opening it to
  edit, or saving one that newly does) asks for the master password, even
  while the vault is open, so its *Only when* cannot be taken off by
  someone else at the keyboard. Pressing it does not ask.
- Zoom: ⌘ (Ctrl) and the wheel, a pinch on a trackpad, or ⌘= and ⌘-
  change the font of a pane, a point at a time, without saving it. While a
  pane is zoomed, the status bar shows its size and a reset arrow; ⌘0
  (Ctrl+0) resets too. New commands `zoom_in`, `zoom_out` and `zoom_reset`.

### Changed

- ⌘+, ⌘- and ⌘0 (Ctrl elsewhere) zoom the terminal's font instead of
  the whole window.
- The right-click menus of a button, a session and a folder (and the
  *File Browser* submenu) are half as wide.

## [1.0.0-rc.2] - 2026-11-10

### Added

- Updates from the app: *Check for Updates…* shows what is new in the
  release, and *Install and Restart* downloads it, checks it against the
  checksums signed with the release key, replaces this copy (PrzmTerm.app on
  macOS, the programs in their folder elsewhere) and starts the new
  version. Without the right to write there, the checked file is left in
  Downloads and opened. *Skip This Version* stops a release from being
  announced at start (`skipped_version` in `preferences.toml`). The status
  bar follows the download.

## [1.0.0-rc.1] - 2026-11-10

### Changed

- *New shortcut*: the text to send is a box of several lines, the fields
  reach the window's edge, and the choice of what the shortcut does is one
  segmented control.
- Settings files with keys this version does not know (written by a newer
  version, or misspelt) are read without those keys instead of being
  refused; the status line under the session list, the button bar,
  *Keyboard shortcuts…* or the terminal (for keyword sets) names them.
- `buttons.toml` calls the button groups `[[group]]` and
  `[[group.button]]`; files with `[[tab]]` are still read.
- A new look, in the style of today's dark editors: the Inter font for the
  interface, flat surfaces with thin borders and one blue accent, compact
  window title bars, buttons with icons that stay flat until the pointer is
  on them, and a closer session list.
- Session tabs look like editor tabs: flat on their strip, the active one in
  the terminal's colour and joined to it (no line between), the one under
  the pointer shaped as a tab too, × on the active tab and under the
  pointer.
- Settings and session windows: each page has a title, sections a larger
  title with a line under it, choices such as ask/always/never are one
  segmented control, combo boxes look like the text fields and line up with
  them, and Save/OK are blue. Check boxes and radio buttons are filled with
  the blue when on; the cursor's shape is a list of radio buttons and its
  blinking a check box. Window titles sit in the middle of their bar.
  The cursor rows have no "Default" or reset buttons, and Log to file is
  just yes/no; the log's file name field is as wide as the folder row.
- The button bar's groups are a narrow drop-down list with **⋯** beside it to
  rename, add or delete them, so many groups no longer fill the bar.
- Menus (right-click and drop-down) have their entries closer together and
  are wider, so longer entries fit on one line.
- *Split Right* and *Split Down* are icons at the top right, with **⋯** for
  the grid and the arrangements, instead of the "◫ Split ▾" menu.

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- Buttons and shortcuts can type passwords from the vault:
  `{vault:NAME}` in the text to send types the entry's password
  (`{vault:NAME:username}` its user name), added from the **Vault ▾** menu
  next to the text. Only the entry's name is kept in `buttons.toml` or
  `keymap.toml`; the vault is unlocked first when it is locked.
- The configuration reference, [docs/CONFIG.md](docs/CONFIG.md): every file
  and key, their defaults, and what stays compatible from 1.0 on.
- *Appearance…* (**+** menu, and the PrzmTerm menu on macOS): the interface
  in dark or light, or following the system's mode.
- The terminal's background and text colours can be chosen: in the
  settings (*Terminal* › *Colors*, for every session, a folder or one
  session, with a sample) and per tab in *Font, Colors and Cursor…*. The
  active tab wears the terminal's colours.
- Changing the global settings can now apply the new values to *all*
  sessions, including those with their own value: their own values for the
  changed fields are removed (the address is never touched). The other
  choices stay: sessions that use the default, or new sessions only.
- macOS: PrzmTerm's own menu bar. The app menu says PrzmTerm (not
  "przmterm") and has *About PrzmTerm*, *Settings…* (⌘,), *Keyboard
  Shortcuts…*, *Password Vault…*, *Keyword Sets…* and *Settings Folder…*;
  *Help* has the script guide and the project on GitHub. *Quit PrzmTerm*
  (⌘Q) asks first when sessions are open, as closing the window does.
- *About PrzmTerm* (also at the end of the **+** menu): the version, the
  developer and links to the project.
- *Check for Updates…* (PrzmTerm menu on macOS, **+** menu elsewhere): asks
  GitHub for the releases and points to the download page of a newer one.
  PrzmTerm also checks when it starts and shows a newer version in the
  status bar; a checkbox in the window turns that off (`preferences.toml`).
  Proxies set in `HTTPS_PROXY` and the system's certificates are used.
- The file browser (SFTP and SCP) sorts by a column when its header is
  clicked (again to reverse; folders stay on top), and has lines between
  the columns and under the headers.

### Fixed

- macOS: PrzmTerm run outside the app bundle (`cargo run`) is called
  PrzmTerm in the menu bar and the Dock, not `przmterm`: the executable
  carries its own Info.plist.
- `session.username` in scripts is the user name the session logs in with:
  its vault entry's while the vault is open, as the script guide said.
- The session list indents sessions like folders: each name sits one step
  in from its folder's name, with a small session icon where folders have
  theirs.
- Recording a shortcut takes the whole combination again (Ctrl, Alt, Shift
  or ⌘ with a key): the modifier pressed first was recorded on its own.
- Anti-idle was not sent while the window was minimized or hidden: the
  sessions' work (reading, logging, triggers, scripts, transfers, anti-idle,
  reconnecting) now runs whether or not the window is drawn.
- Quick connects (the toolbar, and `ssh host` / `telnet host` in the
  PrzmTerm shell) ignored the global settings: they now take them (anti-idle,
  terminal, logging…), with what was typed (host, port, user) winning.
- A changed anti-idle reaches sessions already open, without reconnecting;
  and it no longer types into the password or keychain questions of an SSH
  login.

## [0.9.0] - 2026-11-08

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- macOS releases come as `PrzmTerm.app` on a disk image (drag it to
  Applications) instead of loose binaries: it has an icon, sits in the Dock,
  opens without a Terminal window and asks for local network access like
  other apps. `przm` is inside the app. PrzmTerm has an icon on every
  system: the window, and the Windows executables.

- Release signing with free services: Windows executables signed through
  the SignPath Foundation (they now carry the product name and version),
  macOS binaries ad-hoc signed, and `SHA256SUMS.txt` signed with GPG. The
  README explains how to install on each system, how to check a download,
  and the code signing policy.

- The terminal grid has its own wgpu renderer: backgrounds, underlines and
  glyphs are drawn as one batch per pane, glyphs rasterised once into an
  atlas, instead of laying the text out every frame. Colour emoji and
  characters only a system font has are still drawn by egui.
  `PRZMTERM_RENDERER=egui` brings back egui's painting.

- Tab groups: *Group* in the tab menu starts a group or adds a tab to one;
  the group's tabs sit together after a coloured label, each starting with a
  bar of the group's colour; new groups take the lowest free "Group N". The
  label offers *Send
  Command to Group…*, *Rename Group…*, *Ungroup* and *Close Group*.
- Several windows: *Window › Move to New Window* (with its live connection),
  *Clone to New Window* and *Move to Main Window* in the tab menu. Each
  window has its own tabs; next/previous tab stays within it.
- *Lock…* in the tab menu locks a tab with a password: its screen is hidden,
  and it takes no typing, does not close and cannot be cloned or browsed
  until unlocked. The password is kept in memory only, hashed.
- `przm mcp`: a Model Context Protocol server, so AI assistants (Claude
  Desktop, Claude Code…) can list sessions, open them, send commands, read
  the screen and run scripts. Each session (or folder, or the defaults) sets
  its **AI access** on a page of its own: none (the default: not even
  listed), read or full; a block list of regular expressions (by default
  restarts, erasing, formatting, `rm -r`, `mkfs`, `dd` onto disks) is never
  sent, also from scripts. New host keys are never accepted there.
- `przm run <session> -c …`: connects a session without a window, logs in
  (key, vault entry or the password saved in the keychain; other questions
  asked on the terminal), runs the commands one after another, waiting for
  the prompt after each, and prints the output. Commands can also come from
  stdin. Exit code 0, 1 (connection or login failed) or 2 (a prompt did not
  come back in time).
- CI checks the dependencies with `cargo deny` on every push and weekly:
  RustSec security advisories, licences and crate sources (`deny.toml`).
- A scroll bar beside the terminal: it shows where the view is in the
  history; drag it or click its track to move.
- Pasting text with line breaks first shows it in a box, where it can be
  checked or edited: *Paste* (or Ctrl/⌘+Enter) sends it, *Cancel* drops it.
  The box is wide and can be resized from its corner.
- Panes of a split tab move: drag one by its caption onto another to swap
  them (the target lights up), or right-click the caption for *Move
  Left/Right* (*Up/Down* when stacked).
- Font and cursor per session: *Font and Cursor…* in the tab menu (was
  *Font…*) and the session settings pick the font (built-in or any installed
  monospace font), its size, the cursor shape (block, underline, bar), its
  colour and blinking. Changes show at once; *Cancel* (or Esc) undoes them,
  *Apply* keeps them in the tab and *Save* also in the session's settings.
- Anti-idle: a session can send one character (a space, say), as it is
  and without Enter, after a number of seconds without typing, so
  devices that drop idle sessions keep it open
  (`anti_idle`, `anti_idle_interval`; *Automation* page of the editor).
  SecureCRT's "Send string every N seconds" is imported.
- *Settings folder…* (under **+**) moves PrzmTerm's settings to another
  folder, a synced one for instance: an empty folder gets a copy of the
  current settings, a folder that already has PrzmTerm settings is used as it
  is. The `przm` CLI follows the choice.

### Changed

- The tab PrzmTerm opens with (the demo shell) is now a PrzmTerm shell that
  connects: `ssh <session>` opens a saved session, with Tab completing the
  name (or the folder path), `ssh [-p port] [-l user] user@host` and `telnet
  host [port]` connect to hosts that are not saved, `sessions [text]` lists
  them, and Up/Down recall earlier lines. Another one opens with **+** at
  the end of the tabs, a double click on the free part of the tab bar or
  Ctrl+Shift+N (⌘⇧N on macOS), or next to a session with *Split* (*A new
  PrzmTerm shell*).

- The session, folder and global settings are split into pages chosen from
  a menu on the left (Connection, Login, SSH, Serial port, Terminal,
  Automation, Logging): the window grows with the page instead of showing a
  scroll bar (one appears only when the screen is too short). Related
  options sit under a title (Tunnels, Anti-idle, Triggers, Font, Cursor)
  instead of repeating it in every label; the explanations open with **?**
  beside the title, like the help for log file names under its field.
  Tunnels and triggers are added with **+** (beside the first one's ×);
  removing the last one goes back to those from above.
- Fonts: the list shows every installed font that can draw text, the
  monospace ones first and the rest apart, with a search box; fonts that
  cannot be drawn (bitmap-only, emoji) are left out.
- One button size and drawn icons in every dialog: reset (↺), remove (✕),
  the lists of shells and jump hosts, and the SFTP browser's parent folder
  and refresh.
- The locked password vault and the unlock asked for from the session
  editor open as small windows, as wide as the password field.
- A session tab holds its close button: the title, a thin divider and a ✕
  in the tab's own colours, in one box; the whole close part is the button
  and lights up on its own.
- With *Send to all* in a split tab, every pane that gets the keys has the
  blue frame of the active pane (instead of an amber one); the status bar
  button is blue too.
- The *Log* button has the size and shape of the other status bar buttons
  (still red when not logging, green when logging), with a drawn dot; the
  button bar's *+* matches the other icon buttons.
- The session list's buttons (hide, reload, lock, settings, +) are drawn
  icons of one size, and the symbols in other buttons (◫ ▾ ⇱ ⇅ ▤ ●) sit on
  the text's line.

### Fixed

- `session.username` in scripts is the user name the session logs in with:
  its vault entry's while the vault is open, as the script guide said.
- `ssh` and `open` in the PrzmTerm shell take session names with spaces and
  dashes (`ssh Lab/Core - DB`, quotes allowed), and Tab completes them.
- Tab in the PrzmTerm shell lists many matching sessions under their
  folders, in aligned columns that fit the window, with a wider gap when
  names have spaces.
- The PrzmTerm shell tab uses the font and cursor of the global settings
  (and follows them when they change).
- Session list: with the padlock open, folders can be dragged too (into
  another folder or to the top level), and the grip and folder icons are
  drawn, so they line up with the names.
- The session list's horizontal scroll bar no longer covers the last
  session: the scroll bars take their own room.
- Quotes and accents typed with dead keys (ABNT2 and international layouts)
  reach the terminal; the key waiting for the next one shows at the cursor.
- Text re-wraps when the terminal's width changes, so lines cut by a split
  come back whole when it is separated (or the window widens).
- A session tab's tooltip names where it is connected (`SSH user@host:port`,
  or the serial line); a split tab lists each session.
- Button bar: the tooltip shows the description, or else what the button
  sends or the script it runs (none when it has neither). *Show tooltip* is
  set per button, in its menu and in the button editor; a tab's menu shows
  or hides them all for that tab. (0.8.0's switch for the whole bar is read
  as off on every button.)
- Session editor: with the vault locked, the vault entry list offers the
  entries the sessions use (and the one set), plus *Unlock to see every
  entry*.

## [0.8.0] - 2026-11-03

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- SFTP browser: *File Browser › SFTP* in the tab menu or in a session's menu
  in the list (connects first if needed), or a keyboard shortcut, opens a
  window on the same SSH connection, with no new login. Browse folders (path
  field, parent, refresh, hidden files), upload files or folders (also by
  dropping them on the window), download files or folders (double-click a
  file, or *Download…*), with progress and *Cancel*; new folder, rename and
  delete (folders with their contents, after asking). Downloads never
  overwrite: an existing name gets ` (2)`.
- File transfers in the terminal with Xmodem, Xmodem-1K, Ymodem and Zmodem
  (**⇅ Transfer** in the status bar, with *Send* and *Receive* tabs and the
  protocol in a list, Zmodem first; or shortcuts), for
  serial consoles and Telnet as well as SSH. Running `sz` on the other side
  downloads to the Downloads folder by itself; running `rz` asks for the
  files to send. On a Unix host the dialog can type the `rz`/`sz`/`rb`/`sb`/
  `rx`/`sx` command for you. The status bar shows the file and progress with
  *Cancel* (Ctrl+C works too); received files never overwrite others, and a
  cancelled one is removed. When the typed command does not exist on the
  other side ("command not found", "Unknown command"…), nothing is sent to
  the shell and a note says to install lrzsz or use SFTP.
- SCP on SSH sessions, as in WinSCP. *File Browser › SCP* in the tab menu or
  in a session's menu in the list (connects first if needed) opens the file
  browser (the same as for SFTP) over SCP, its item showing the shell: folders listed with
  `ls`, new folder, rename and delete with `mkdir`, `mv` and `rm`, uploads
  and downloads with `scp`. The *File transfer* dialog has *SCP* too, beside
  the terminal, with progress and *Cancel* in the status bar.
- *SCP shell* in the session settings: *Default* (the login shell),
  `/bin/bash`, `/bin/ksh`, `sudo su -`, `su -` or any other. With `sudo su -`
  or `su -` everything runs as root; PrzmTerm answers the password prompt
  (asked once per window) and reports a wrong password. Received files never
  overwrite others.

### Changed

- *File Browser* in the tab menu and in a session's menu holds *SFTP* and
  *SCP* (with the session's SCP shell) in one submenu.
- Dialog buttons sit on the right, the one that goes ahead (*Save*, *OK*,
  *Delete*, *Split*…) last and the one that backs out (*Cancel*, *Back*,
  *Close*) just before it.
- The *File transfer* dialog's *Send* and *Receive* tabs share its whole
  width.
- While *Send to all* is on, the status bar button reads *⇶ Typing to all*
  in an outline, and every pane that gets the keys is framed with a *typing
  to all* tag in its caption.
- The status bar *Log* button names the log file while logging (*● Log*
  and the file's name, still green; *○ Log* in red when not). Click still
  starts or stops logging. Right-click opens a menu with the file's name,
  *Start/Stop Logging*, *Open Log* (in the default text editor), *Show in
  Finder* (Explorer, or the folder on Linux) and *Log Settings…*, which opens
  the session editor at its log options.
- Symbols in the interface (⇱, ⇶, ⇅, ◫, ▤…) no longer show as empty squares
  on systems whose fonts lack them.
- In a split tab, **⇱ Separate** at the top right gives each pane its tab
  back; it replaces *× Pane* (closing a pane stays on Ctrl+Shift+W / ⌘⇧W).
- The SFTP window opens in the middle of the window; dragging over the list
  selects several entries (Ctrl/⌘ adds), and Shift+click selects a range.

## [0.7.0] - 2026-11-02

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- Scripts in [Rhai](https://rhai.rs) (`<config>/scripts/*.rhai`): a
  `session` object with `send`, `wait_for` (one text or a list, with a
  timeout), `read_until`, `name`, `host` and `username`, plus `log`/`print`,
  `prompt`, `prompt_secret` and `sleep`. Run them with *Run Script…* in the
  tab menu, from a button (*Script* in the button dialog) or as a session's
  *Logon script*, run each time it connects. The status bar shows the running
  script with **■ Stop**. Scripts are included in backups.
- Keyboard shortcuts (**+** › *Keyboard shortcuts…*): change or delete the
  built-in ones and add new ones that send text (with the button escapes),
  run an app command (19 of them: tabs, split, reconnect, log, scripts…),
  run a script or press a button. Keys are recorded by pressing them;
  clashes are refused and keys that would get in the way of typing are
  flagged. Saved in `<config>/keymap.toml` (and in backups); *Reset to
  defaults* goes back to the built-in ones. Menus and tooltips show the keys
  in use.
- Script guide (**+** › *Script guide…*, or *Script Guide…* in the tab menu):
  how to write scripts, topic by topic, with a snippet for each and six
  ready examples (Linux health check, run a list of commands, watch a host
  with ping, Cisco and Huawei show commands, a generic logon script). The
  snippet can be edited, checked for mistakes and saved as a new script.
  The examples are also in `examples/scripts/`.

## [0.6.0] - 2026-11-02

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- Keyword highlighting: named keyword sets in `<config>/keywords/*.toml`,
  each a list of whole words or regular expressions (lookaround allowed)
  with a text colour, optional background and bold. Chosen per session,
  folder or globally (*Keywords* in the editor, `keywords = "NAME"`). Where
  matches overlap the longest wins; only text the remote side left in the
  default colour is recoloured.
- Button bar with macro buttons in tabs (*▤ Buttons* in the status bar,
  `<config>/buttons.toml`): a button sends text with `\r` (Enter), `\t`,
  `\e`, `\n` and `\p` (one-second pause) to the current session. Each has
  an optional description, shown as its tooltip; tooltips can be turned off
  (right-click the bar). The button dialog has *Clear*. Right-click a button
  to edit, move or delete it, and a tab to rename, add or delete tabs.
- *⇶ Send to all* in the status bar of a split tab: after a warning, what is
  typed goes to every pane of that tab until turned off (or the tab changes).
- Search in the session list: filters by name, host or IP; Enter connects
  to the first match, Esc clears it.
- Triggers (*Triggers* in the session editor, `[[trigger]]` in session files):
  when text or a regular expression shows up in the output, PrzmTerm types
  the answer, with the button escapes (`\r`, `\p`…). Matches ignore colours
  and cursor moves, work across reads, never answer the same text twice, and
  can be limited to once per connection. Inherited from folders and globals
  like tunnels.
- Quitting with sessions connected asks first; so does closing a tab or pane
  whose session is connected.
- Tab menu (right-click a tab): *Rename…* (only the tab, until it closes),
  *Reset Name*, *Reconnect*, *Disconnect*, *Close*, *Close Disconnected
  Tabs*, *Close Other Tabs*, *Close Tabs to the Right*, *Close All Tabs*,
  *Clone Session*, *Session Options…* (or *Save Session…* for a quick-connect
  session), *Font…* (size, for the tab) and *Send Commands to This Tab* (split
  tabs).
- Keyword set editor (**+** › *Keyword sets…*, or *Edit sets…* next to
  *Keywords* in the session editor): create, rename and delete sets; add,
  find, reorder and remove rules with colour pickers; a live preview on
  editable sample text; *Cancel* drops unsaved changes, and closing or
  switching sets with unsaved changes asks first. Open panes using a changed
  set update at once.
- SecureCRT keyword lists (`Config/Keywords/*.ini`) import with the other
  SecureCRT files, and imported sessions keep their keyword set.
- Settings backup, export and import, in `.przm` files (plain TOML text).
  **+** › *Back up settings…* saves everything (global settings, folders,
  sessions, keyword sets, buttons, known hosts; not logs) and *Restore or
  import…* puts a backup back, on this or another machine, after saving the
  current settings in `<config>/backups/`. *Export folder…* and *Export
  session…* (right-click in the session list) save a part to share with
  someone; importing it adds a new folder and never replaces anything.
  Passwords are never included: they stay in the system keychain.
- Password vault (**+** › *Password vault…*): user names, passwords and key
  passphrases in one encrypted file, `<config>/vault.toml` (Argon2id key
  from a master password, XChaCha20-Poly1305; user names and entry names are
  encrypted too). A session, folder or the global settings choose an entry
  under *Vault entry*, so one change updates every device using it. Opening
  such a session asks for the master password once; *Lock* forgets the
  entries again. Renaming an entry updates the sessions that use it. A stale
  vault password falls back to asking in the terminal. Backups carry the
  vault still encrypted; exports never do. The OS keychain stays available
  for sessions without an entry.

### Changed

- *Split* is one menu (**◫ Split ▾**): *Grid (two per row)* (new, first,
  Ctrl+Shift+G / ⌘⇧G), *Side by side* and *Stacked* each ask which sessions
  open in other tabs join the current one (several at once); they move into
  this tab, and a tab left empty closes. To split a session with itself,
  clone it first (*Clone Session*). In a split tab the same menu changes the
  arrangement, moves the active pane to a tab of its own or separates all
  panes into tabs (also *Separate Panes into Tabs* in the tab menu), so
  nothing has to be closed.
- Each pane of a split tab has a caption with its session's name, the tab's
  tooltip lists them, and the session list marks connected sessions with a
  green dot.
- The password vault window: entry rows use the whole width; *Lock* is on
  the left, *Change master password…* and *New entry…* on the right.
- Messages no longer say where files are kept (log files, backups, the
  vault, session files); error messages still name a file that fails.

## [0.5.0] - 2026-11-02

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- Keepalive interval per session (`keepalive`, seconds; 0 turns it off):
  SSH keepalives, Telnet NOPs. Default 30 s.
- Import from SecureCRT (**+** › *Import from SecureCRT…*, or
  `przm import-securecrt`): the XML export, session `.ini` files or the whole
  `Config/Sessions` folder go into a `SecureCRT` folder with the same
  sub-folders. Taken over: protocol (SSH, Telnet, serial), host, port, user
  name, key file, jump host, serial line, terminal type, scrollback, keepalive
  and logging. Passwords are not imported (they stay encrypted in SecureCRT);
  sessions with logon scripts, port forwards or unsupported protocols (RDP,
  local shell) are listed in the summary.
- X11 forwarding (`x11_forwarding`, *X11 forwarding* in the editor), like
  `ssh -X`: remote graphical programs open on the local X server (XQuartz on
  macOS, VcXsrv and the like on Windows, the desktop on Linux). The server
  gets a random cookie; PrzmTerm swaps in the display's real one (from
  `xauth`) for each connection and refuses connections without it. Imported
  SecureCRT sessions keep their *Forward X11* setting.
- Legacy SSH algorithms per session (`legacy_algorithms`, *Legacy algorithms*
  in the editor) for old switches and routers: SHA-1 key exchange
  (`diffie-hellman-group1/14/exchange-sha1`), CBC and 3DES ciphers,
  HMAC-SHA1 and DSA host keys, offered after the modern ones. A connection
  that uses old algorithms shows a **legacy** badge in the status bar and ⚠ on
  its tab. When a server offers only old algorithms and the option is off,
  the error says so and which ones it offers.
- NIST ECDH key exchanges (`ecdh-sha2-nistp256/384/521`) are offered by default.
- Tunnels (`[[forward]]` in the session file, *Tunnels* in the editor):
  local (`-L`), remote (`-R`) and dynamic SOCKS 4/4a/5 (`-D`) port
  forwarding, opened after login and closed with the session. A port already
  in use is reported without ending the session.
- Jump hosts (`jump_host`): connect through another SSH server first, named
  by saved session or as `user@host:port`; a jump host's own jump host is
  used too (chained). Each hop asks for its own login in the terminal.
- Automatic reconnect (`auto_reconnect`): when a connection drops or cannot
  be made, the pane reconnects after 2, 5, 10, 20, then every 30 s. Enter
  reconnects at once, Ctrl+C stops it. Not after a normal logout or a failed
  login. Unplugging and replugging a USB serial adapter reconnects too.

### Changed

- Reconnecting (Enter, or automatically) keeps the screen, scrollback and log
  instead of starting a blank pane.

## [0.4.0] - 2026-11-01

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- Telnet sessions with option negotiation: the server echoes (ECHO),
  character mode (SGA), 8-bit (BINARY), terminal type (TTYPE) and window size
  (NAWS, sent again on resize). Unknown options are refused without loops.
- Serial console sessions: baud rate, data bits, parity, stop bits and flow
  control (XON/XOFF or RTS/CTS). The session editor lists the serial ports
  found on the machine (USB adapter name included) and common baud rates.
- Send BREAK on serial (300 ms line break) and Telnet sessions:
  Ctrl+Shift+B / ⌘⇧B, the *Break* button in the status bar, or the right-click menu.
- Quick connect accepts `serial://PORT[@BAUD]`, e.g. `serial:///dev/ttyUSB0@115200`.
- New session settings `data_bits`, `parity`, `stop_bits` and `flow_control`.
- SSH login debugging, like `ssh -v`: the **Debug login** setting (`debug`)
  or `-v` in Quick connect shows each step in the terminal — addresses,
  server version, negotiated algorithms, host key and known_hosts file, every
  key, password and keyboard-interactive attempt with the server's answer and
  remaining methods, and the server's disconnect reason.

### Changed

- The session editor shows only the fields of the chosen protocol. Folder and
  global settings keep the other protocols' fields under a collapsed section.
- A split or new tab of a serial session explains that the port is already
  open instead of failing to open it twice.
- Messages such as "Saved …" or "BREAK sent." appear in the status bar for a
  few seconds instead of under *Sessions*.
- The **+** after the tabs is gone (*Clone Session* in the tab menu, or
  Ctrl+Shift+T / ⌘⇧T); *× Pane* shows only in a split tab; the button
  dialog has *Clear* on the left and *Save* / *Cancel* on the right.
- The session list reaches up to the toolbar; the tabs of open sessions and
  the button bar span the terminal only.
- Long session names stay on one line; the session list scrolls sideways
  instead of wrapping them.
- The session list can be hidden for a wider terminal: ◀ next to *Sessions*,
  ▶ to bring it back, or Ctrl+Shift+S / ⌘⇧S.

### Fixed

- `session.username` in scripts is the user name the session logs in with:
  its vault entry's while the vault is open, as the script guide said.
- Renaming a folder or session by changing only letter case (`GeOFibra` →
  `GeoFibra`) failed with "already exists" on macOS and Windows; renaming a
  session that way could lose its file. Saving a session never overwrites
  another one.
- Characters a file name cannot have (`/ \ : * ? " < > |`) are dropped while
  a session or folder name is typed, with a note, instead of failing on save.
- A key file set to the public key (`.pub`) uses the private key next to it;
  without one, the error says to choose the private key. The file dialog
  does the same.

## [0.3.0] - 2026-11-01

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- Tabs and split panes (side by side or stacked). A new tab or pane opens the
  same session. Shortcuts: Ctrl+Shift+T / ⌘⇧T new tab, Ctrl+Shift+D and
  Ctrl+Shift+E split, Ctrl+Shift+W close pane, Ctrl+Tab next tab.
- Mouse selection: drag, double-click for a word (IP addresses and paths stay
  whole), triple-click for a line. Copy with Ctrl+Shift+C, or Ctrl+C when text
  is selected; paste with Ctrl+Shift+V or Ctrl+V (⌘C / ⌘V on macOS); right-click menu.
- Scrollback browsing with the mouse wheel and Shift+PageUp/PageDown/Home/End.
  On full-screen programs (less, vim) the wheel sends arrow keys.
- Wide characters (CJK, emoji) take two cells.
- DEC Special Graphics line-drawing charset.
- Per-session plain-text logs: escape sequences removed, `\r` progress lines
  collapsed. File names take `%S` (session), `%H` (host), `%Y %M %D`,
  `%h %m %s`; relative paths go under `<config>/logs`. The status bar button
  toggles logging for the active pane: green while logging, red while not.
- Saved passwords in the OS keychain (Keychain on macOS, Credential Manager on
  Windows, Secret Service on Linux). After a typed password works, PrzmTerm
  asks whether to save it; a saved password that stops working is forgotten.
  The `save_password` setting makes this always or never.
- Session editor: create, edit, duplicate and delete sessions from the tree
  (right-click, or + for a new one). Only values set in the file are written;
  empty fields show the value they inherit in grey. The folder
  is chosen from a compact tree, the terminal type from a list, and the key
  file with the system file dialog.
- Folders: right-click a folder to add a session or a subfolder, rename it,
  delete it, or edit its settings (`folder.toml`), which the sessions inside inherit.
- New tabs and split panes open another channel on the existing SSH connection,
  so there is no second login or two-factor prompt.
- Two panes logging the same session write to separate files (`-2`, `-3`…).
  If the server refuses a second session on one connection, the new pane
  logs in on its own and says why. Opening a session that is already
  connected also reuses its connection.
- Global settings (⚙ next to *Sessions*, saved in `defaults.toml`). Saving a
  change asks for confirmation and whether existing sessions that use the
  default should follow it; if not, they keep their current value.
- Log folder setting (`[log] dir`) with a folder picker, and a `?` next to the
  log file name listing the variables, examples and the next file name.
- Drag sessions onto folders (or the top level) to move them, after unlocking
  the padlock next to *Sessions*.
- Enter saves and Esc cancels in the editor and the folder dialogs. Dialogs
  open in the middle of the window.

### Fixed

- `session.username` in scripts is the user name the session logs in with:
  its vault entry's while the vault is open, as the script guide said.
- A password followed by a two-factor prompt (keyboard-interactive in two
  rounds) was never saved, and a saved password was wrongly dropped when the
  token prompt came. The password is now saved and reused; the token is always asked.
- macOS: saving a password failed with "already exists" when an earlier build
  had saved it; the old item is now replaced.

## [0.2.0] - 2026-11-01

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- SSH sessions: password, public key files, ssh-agent (Pageant and the OpenSSH
  agent on Windows) and keyboard-interactive (2FA) authentication.
- Host keys are checked against PrzmTerm's own `known_hosts` and, read-only,
  `~/.ssh/known_hosts`. Unknown keys are confirmed in the terminal; a changed
  key blocks the connection and shows both fingerprints.
- Host key, `login as:`, password and passphrase prompts appear in the terminal.
- Quick-connect field (`user@host:port`, `telnet://host`) and double-click to
  connect from the session tree. Press Enter in a closed session to reconnect.
- `identity_file` session setting.

### Changed

- The 16 ANSI colours use a palette that stays readable on the dark background.

## [0.1.0] - 2026-11-01

### Added

- The user guide, [docs/GUIDE.md](docs/GUIDE.md), organised by task; the
  README keeps the introduction, installation and a short start.
- The scripting reference, [docs/SCRIPTING.md](docs/SCRIPTING.md): every
  function, how waiting works, errors, scripts through MCP and the
  examples.
- `session.wait_for([…], seconds)` takes fractional seconds too.
- Cargo workspace with `core`, `transport`, `term`, `session`, `cli` and `app` crates.
- Command bus shared by every front end.
- `Transport` trait and an in-memory loopback transport.
- Terminal emulator: cursor movement, erase, insert/delete, scroll regions,
  SGR with 16/256/truecolor, alternate screen, DECCKM, bracketed paste,
  cursor position and device attribute replies.
- Session files in TOML with global, folder and session inheritance.
- `przm` CLI with `sessions` and `render` commands.
- Desktop app with a session tree, terminal widget, xterm key mapping and a demo shell.
- CI on Linux, macOS and Windows and a release workflow for version tags.

[Unreleased]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.1...main
[0.1.0]: https://github.com/rodrigoprazim/przmterm/releases/tag/v0.1.0
[0.2.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.1.0...v0.2.0
[0.3.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.2.0...v0.3.0
[0.4.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.3.0...v0.4.0
[0.5.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.4.0...v0.5.0
[0.6.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.5.0...v0.6.0
[0.7.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.6.0...v0.7.0
[0.8.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.7.0...v0.8.0
[0.9.0]: https://github.com/rodrigoprazim/przmterm/compare/v0.8.0...v0.9.0
[1.0.0-rc.1]: https://github.com/rodrigoprazim/przmterm/compare/v0.9.0...v1.0.0-rc.1
[1.0.0-rc.2]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.1...v1.0.0-rc.2
[1.0.0-rc.3]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.2...v1.0.0-rc.3
[1.0.0-rc.4]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.3...v1.0.0-rc.4
[1.0.0-rc.5]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.4...v1.0.0-rc.5
[1.0.0-rc.6]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.5...v1.0.0-rc.6
[1.0.0-rc.7]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.6...v1.0.0-rc.7
[1.0.0-rc.8]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.7...v1.0.0-rc.8
[1.0.0-rc.9]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.8...v1.0.0-rc.9
[1.0.0-rc.10]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.9...v1.0.0-rc.10
[1.0.0-rc.11]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.10...v1.0.0-rc.11
[1.0.0-rc.12]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.11...v1.0.0-rc.12
[1.0.0-rc.13]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.12...v1.0.0-rc.13
[1.0.0-rc.14]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.13...v1.0.0-rc.14
[1.0.0-rc.15]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.14...v1.0.0-rc.15
[1.0.0-rc.16]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.15...v1.0.0-rc.16
[1.0.0-rc.17]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.16...v1.0.0-rc.17
[1.0.0-rc.18]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.17...v1.0.0-rc.18
[1.0.0-rc.19]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.18...v1.0.0-rc.19
[1.0.0-rc.20]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.19...v1.0.0-rc.20
[1.0.0-rc.21]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.20...v1.0.0-rc.21
[1.0.0-rc.22]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.21...v1.0.0-rc.22
[1.0.0-rc.23]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.22...v1.0.0-rc.23
[1.0.0-rc.24]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.23...v1.0.0-rc.24
[1.0.0-rc.25]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.24...v1.0.0-rc.25
[1.0.0]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0-rc.25...v1.0.0
[1.0.1]: https://github.com/rodrigoprazim/przmterm/compare/v1.0.0...v1.0.1
