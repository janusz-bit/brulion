# The Code mode's terminal

The terminal panel of the Code mode (the coding-agent workspace: projects, agent threads, a git
changes panel and this terminal) is a real terminal emulator: an xterm-compatible parser and screen
model in core, a pseudo-terminal per platform, and a Qt Quick view that paints only what changed.

```
src/core/term/        brulion::term — GUI-free (QtCore): Parser, Screen, Terminal, keys, widths,
                      the text as lines and its search (screentext.h), links without OSC 8 (links.h)
src/platform/pty.h    brulion::platform::Pty — pty_posix.cpp (Linux, macOS, BSDs) / pty_conpty.cpp
                      (Windows) / pty_none.cpp
src/app/terminal/     brulion::terminal — TerminalSession, TerminalGroup (a tab: splits),
                      TerminalThread (a thread's tabs), TerminalRegistry (every thread's), TerminalView;
                      terminalwiring.cpp (in the app: the registry follows the notebook),
                      shellLaunch() (Windows' shells)
src/app/qml/terminal/ TerminalPanel.qml (a thread's tabs, splits, find, the menu), TerminalTab.qml,
                      TerminalPane.qml (one terminal), TerminalFindBar.qml
```

Data flow: the program writes to the pty → `Pty::dataReceived` → `TerminalSession` feeds
`term::Terminal` (parser → screen; replies to queries go back through `Terminal::reply` →
`Pty::write`) → `TerminalSession::contentChanged` → `TerminalView` asks for the rectangles of the
dirty rows and paints them on the next frame. Keys go the other way: `TerminalView` →
`term::encodeKey()` → `TerminalSession::writeBytes()` → `Pty::write()`.

## The emulator (`src/core/term`)

### Parser (`parser.h`)

Paul Williams' DEC-compatible state machine (vt100.net/emu/dec_ansi_parser): ground, escape,
escape intermediate, CSI entry / param / intermediate / ignore, DCS entry / param / intermediate /
passthrough / ignore, OSC string, SOS/PM/APC string. It feeds a `ParserHandler` with print,
execute, ESC, CSI and OSC actions.

* UTF-8 is decoded in the ground state only, and survives sequences split across reads. Invalid
  bytes, overlong forms, surrogates, code points beyond U+10FFFF and sequences cut short by another
  byte become U+FFFD, one per maximal invalid subpart (as the Unicode Standard recommends). 8-bit
  C1 controls are not recognised (in UTF-8 those bytes are parts of characters); C1 code points that
  arrive as UTF-8 characters are dropped.
* CSI parameters: at most 32 (more are dropped, the sequence is still dispatched), each saturating
  at 65535; `:` separates sub-parameters (`38:2::r:g:b`). More than two intermediates: the sequence
  is dropped. C0 controls inside a CSI are executed as they come; CAN and SUB cancel a sequence;
  ESC starts a new one anywhere.
* OSC strings end with BEL or ST and are cut at 4096 bytes (the rest is consumed). DCS and
  SOS/PM/APC strings are consumed and ignored — DECRQSS, XTGETTCAP, sixel and kitty graphics get
  no answer.

### Screen (`screen.h`, `cell.h`)

* A grid of `Cell`s (16 bytes): a code point (0 for the right half of a wide character), foreground
  and background (`Color`: default, 256 indexed — 0-15 the view's ANSI palette —, 24-bit RGB),
  SGR attributes (bold, dim, italic, underline, double underline, blink, inverse, invisible,
  strikethrough, overline) and an OSC 8 hyperlink id. A code point with combining marks becomes a
  cluster kept by its `Line` (at most 32 UTF-16 units: a flood of marks stays bounded).
* Character widths (`charwidth.h`) are wcwidth()'s, so the cursor stays where shells and editors
  expect it: 2 for East Asian Wide and Fullwidth (CJK, Hangul syllables, emoji with an emoji
  presentation) and the CJK planes 2 and 3, 0 for Mn, Me, Cf (ZWJ; the variation selectors are Mn)
  and Hangul U+1160-U+11FF, 1 otherwise. Tables from Unicode 16 (`scripts/term-width-table.py`
  regenerates `charwidth_table_p.h` from Python's unicodedata). No grapheme clustering of emoji
  sequences: a ZWJ sequence takes the columns of its parts, a flag two cells of width 1.
* A wide character that does not fit at the right margin wraps first, leaving the last cell blank;
  writing over either half of a wide character blanks the other half.
* Main and alternate screen; the main screen has a scrollback of N lines (default 5000, a ring;
  trailing blank cells of its lines are dropped). Lines go into it when they leave the top of a
  scroll region that starts at the top of the screen (LF, IND, SU, wrapping) — a status line under
  the region stays. DL never adds to it. ED 3 clears it.
* Auto-wrap (DECAWM) with xterm's pending-wrap state; a line continued by wrapping is marked
  `wrapped` (selection and copying join it). Origin mode, insert mode, LNM, reverse video, tab stops
  (every 8 columns by default), G0/G1 with DEC Special Graphics and UK, DECSC/DECRC per screen.
* Erasing and scrolled-in lines use the current background (xterm's bce, which xterm-256color
  promises).
* Another width on the main screen **reflows** it (`reflow()`, on by default): the scrollback's and
  the screen's lines of text — rows joined where they wrapped — are wrapped again at the new width
  (a wide character that does not fit at the margin wraps first; combining marks, colours and links
  go with their cells; the blank a wide character left at the margin when it wrapped is dropped
  when the rows join); blank rows under the cursor and the last text are padding, not lines. The
  cursor — and the saved one (DECSC), which a prompt's right part goes back to — stays on its
  character, on the row it was on, moved down by as many rows as the text above
  it grew (the blank rows under it take them; beyond, the top rows go into the scrollback) and up
  when the rows under it would not fit. A split halving a terminal's width cuts nothing.
* Otherwise — the alternate screen (its program redraws it on SIGWINCH), the main screen under it, a
  change of height alone, `setReflow(false)` — resize keeps the content without reflow: lines are
  cut or padded (a wide character cut at the new edge goes), the cursor clamped. A shorter main
  screen pushes its top rows into the scrollback when the cursor would fall off (else drops rows
  below the cursor); a taller one takes lines back from the scrollback. The scroll region resets.
  Sizes are clamped to 1-1000 columns, 1-500 rows. A view drops its selection and link on a resize
  and finds its matches again.
* Dirty rows: `isRowDirty()` / `clearDirty()`, and `scrolledIntoHistory()` — how many lines went
  into the scrollback since, so a view scrolled back can keep showing the same lines.
* `clearKeepingCursorLine()` — the panel's "Clear": the scrollback goes and, on the main screen, the
  rows above the cursor's; the cursor's row (the prompt being typed) becomes the first, the rows
  under it are blanked. The shell is not told: its line editor works relative to the cursor. The
  alternate screen (a full-screen program draws it) stays.

### The text as the user reads it (`screentext.h`, `links.h`)

* `logicalLine(screen, line, withCells)`: the rows of one line of text — the row and those it
  wrapped into (`Line::wrapped`) — as one string, and for each UTF-16 unit its cell and width (a
  wide character's right half adds nothing, a cluster all its units to one cell). `indexAt(cell)`
  goes back (the right half of a wide character is the character).
* `findText(screen, needle, case, limit)`: every match in the scrollback and the screen, oldest
  first, apart, at most `limit`; one may span wrapped rows, never two lines. The text of a line is
  built first, its cell map only for lines that hold a match.
* `findLinks(text)`: links of one line that no OSC 8 marked — `http://`, `https://`, `file://` URLs
  (up to a space, a quote or an angle bracket; trailing `.,;:!?` and closing brackets they do not
  open are not theirs) and file path candidates: words of letters (any script), digits and `_ - . /
  ~ + @` with a `/` or a short extension (`name.ext`, no number like `3.14.2`), followed by
  `:line`, `:line:column`, `(line)`, `(line,column)` or Python's `", line N"`; a sentence's full
  stop after it is not part of it. `resolvePath(path, workingDirectory, home)` says which candidate
  is a file: `~/…` in the home folder, an absolute path as it is, anything else relative to the
  directory — and without a diff's `a/` / `b/` when nothing is there; folders and URLs are no files.

### Supported sequences (`terminal.h`)

| Kind | Sequences |
|---|---|
| C0 | BEL (`bell()`), BS, HT, LF / VT / FF, CR, SO, SI |
| ESC | DECSC `7`, DECRC `8`, IND `D`, NEL `E`, HTS `H`, RI `M`, RIS `c` (scrollback and title stay), DECKPAM `=`, DECKPNM `>`, DECID `Z`, DECALN `#8`, charsets `( ) 0 A B`, ST (ignored) |
| Cursor | CUU `A`, CUD `B`, CUF `C`, CUB `D`, CNL `E`, CPL `F`, CHA `G`, CUP `H`, HVP `f`, VPA `d`, HPA `` ` ``, HPR `a`, VPR `e`, CHT `I`, CBT `Z`, SCOSC `s`, SCORC `u` |
| Editing | ED `J` (0-3), EL `K` (0-2), DECSED / DECSEL (`?J`, `?K`, as ED / EL), ICH `@`, DCH `P`, ECH `X`, IL `L`, DL `M`, SU `S`, SD `T`, REP `b`, TBC `g` (0, 3) |
| Modes | SM / RM `h` / `l`: 4 IRM, 20 LNM. DECSET / DECRST `?h` / `?l`: 1 DECCKM, 5 DECSCNM, 6 DECOM, 7 DECAWM, 9 X10 mouse, 12 cursor blink, 25 DECTCEM, 47 / 1047 / 1049 alternate screen, 1048 save cursor, 1000 / 1002 / 1003 mouse, 1004 focus events, 1006 SGR mouse, 2004 bracketed paste, 2026 synchronized output, 2027 grapheme clusters (kitty's, WezTerm's, foot's: emoji joined by ZERO WIDTH JOINER, a flag's two regional indicators — two columns — and a skin tone after an emoji take one character's cells; off, the default, every code point counts as wcwidth() says, as most programs count; DECRQM answers 1 / 2) |
| Style | SGR `m`: 0-9, 21-29, 30-39, 40-49, 53, 55, 90-97, 100-107; 38 / 48 with `;5;n`, `;2;r;g;b`, `:5:n`, `:2::r:g:b`, `:2:r:g:b`; 58 (underline colour) parsed and not drawn; `4:0`-`4:5` underline styles (double drawn double, the rest single). DECSCUSR `SP q` (0-6), DECSTR `!p` |
| Replies | DSR `5n` → `CSI 0 n`; DSR `6n` → CPR (origin-relative); `?6n` → DECXCPR; DA `c` → `CSI ? 62 ; 22 c` (VT220 with ANSI colour); DA2 `>c` → `CSI > 1 ; 10 ; 0 c`; DECRQM `$p` / `?$p` for the modes above; XTWINOPS `18t` → `CSI 8 ; rows ; cols t`; OSC 10 / 11 / 12 `?` → the view's colours |
| OSC | 0 / 2 title (control characters dropped, cut at 256), 1 ignored, 7 working directory (`file://host/path`, percent-decoded; other schemes ignored), 8 hyperlinks (stored per cell — `Screen::hyperlink(id)`, at most 4096 distinct URIs of up to 2048 characters), 10 / 11 / 12 queries answered (setting colours ignored), 52 ignored, anything else ignored |

Not supported: DECSLRM / left and right margins, DECCOLM (132 columns), double-width and
double-height lines, sixel and other graphics, DECRQSS, XTGETTCAP, the kitty keyboard protocol,
modifyOtherKeys, title stacks (`22t` / `23t`), palette changes (OSC 4 / 104), the UTF-8 (1005) and
urxvt (1015) mouse encodings, blinking text (drawn steady), reverse wrap.

### Input (`keys.h`)

Pure functions of the event and the program's `InputModes`; Qt's key codes and modifiers are
QtCore types, so this stays GUI-free.

* Arrows, Home, End: `CSI A`… (`SS3 A`… with DECCKM), `CSI 1 ; m A` with modifiers (m = 1 + Shift 1
  + Alt 2 + Ctrl 4 + Meta 8). Insert, Delete, Page Up / Down, F5-F12: `CSI n ~` (`CSI n ; m ~`);
  F1-F4: `SS3 P`… (`CSI 1 ; m P`).
* Enter: CR; Backspace: DEL (Ctrl: BS); Tab: HT; Shift+Tab: `CSI Z`; Escape: ESC; Ctrl+Tab sends
  nothing (focus moves on).
* Ctrl with a letter, `@ [ \ ] ^ _ ?`, Space and xterm's digits 2-8: the C0 code. Alt: ESC before
  what the key sends. Anything else: the UTF-8 of the key's text.
* macOS: Qt's ControlModifier is Command, MetaModifier is Control; the view swaps them, so
  Control+C is ^C there too, and Option with a character is no Alt (it composes ą, ż).
* Pastes (`encodePaste`): CR LF and LF become CR; control characters other than TAB and line breaks
  (with ESC, DEL, C1) are dropped; with bracketed paste the text goes between `CSI 200 ~` and
  `CSI 201 ~` — it cannot end the bracket itself.
* Input method text (`encodeText`): its UTF-8, the same characters dropped.
* Mouse (`encodeMouse`): X10 (presses), 1000 (presses, releases, wheel), 1002 (+ motion with a
  button), 1003 (+ all motion); SGR encoding with ?1006, else xterm's `CSI M b x y` up to column
  and row 223 (beyond: nothing). Focus (`encodeFocus`): `CSI I` / `CSI O` with ?1004.

## The pseudo-terminal (`src/platform/pty.h`)

`platform::Pty` (QObject): `available()`, `defaultEnvironment()`, `userShell()`,
`start(program, arguments, workingDirectory, environment, columns, rows, &error)`, `write()`,
`resize()` (TIOCSWINSZ → SIGWINCH; ResizePseudoConsole), `terminate(graceMs)`, `isRunning()`,
`processId()`, `setNativeArguments()` (Windows: text after the quoted arguments, as it is — cmd.exe's
`/c`); signals `dataReceived(QByteArray)`, `finished(exitCode, crashed)`.

### POSIX

* `pty_posix.cpp` (Linux, macOS, the BSDs): `posix_openpt()` / `grantpt()` / `unlockpt()` /
  `ptsname_r()` (no libutil, nothing to link). The termios gets IUTF8 (the line editor erases whole
  UTF-8 characters) and VERASE = DEL.
* `fork()` then, in the child, only async-signal-safe calls: `setsid()` (its own session and
  process group), `TIOCSCTTY` (the pty becomes its controlling terminal), the pty on 0, 1, 2, every
  other descriptor closed (`close_range()` on Linux, a loop elsewhere), all signal dispositions
  back to default, an empty signal mask, `chdir()`, `execve()`. Everything the child needs (argv,
  envp, the program's path from the environment's PATH) is prepared before the fork. An exec
  failure comes back through a close-on-exec pipe, so `start()` reports it ("Exec format error")
  instead of a program that dies at once.
* Output: a `QSocketNotifier` on the non-blocking master, at most 4 × 64 KB a turn so a flood
  never starves the event loop. Input: written at once, queued while the pty is full (a write
  notifier flushes it), at most 16 MB queued.
* The child's end: a pidfd (Linux 5.3+) in a `QSocketNotifier`, else `waitpid(WNOHANG)` every
  250 ms (and at once on EOF). There is no SIGCHLD handler — that belongs to QProcess. The output
  the child wrote before it ended is delivered before `finished()`; the child is always reaped (no
  zombies — tested).
* `terminate()`: SIGHUP and SIGCONT to the child's process group and to the terminal's foreground
  process group (a job the shell runs), SIGKILL after the grace period (3 s) if it is still there.
  The destructor does the same with a 200 ms grace and waits for the child.
* `hasForegroundJob()`: the terminal's foreground process group (`tcgetpgrp()` on the master) is not
  the child's own — a job of the shell's runs (`npm run dev`, `vim`; the shell gives the terminal to
  a job's group while it runs and takes it back for its prompt).
* `currentDirectory()`: the foreground program's directory (the job's group leader, else the child)
  where the system tells it — Linux: `/proc/<pid>/cwd`; "" elsewhere and when nothing runs. Relative
  paths in the output resolve against it.
* `pty_none.cpp` (Android, the browser): `available()` is false, `start()` fails with "There is
  no terminal on this device". `src/platform/CMakeLists.txt` chooses the file.

### Windows: ConPTY (`pty_conpty.cpp`)

`hasForegroundJob()`: the job holds more than the child (`QueryInformationJobObject`'s active
processes: a program the shell started); `currentDirectory()`: "" (another process's directory is in
its PEB: not read; the session's folder and OSC 7 stand in).

```
app ──input pipe──▶ conhost (the pseudo console) ◀──console API── the program and its children
app ◀─output pipe── conhost: the screen rendered as UTF-8 VT
```

* `CreatePseudoConsole`, `ResizePseudoConsole` and `ClosePseudoConsole` are looked up in kernel32
  at run time: Windows 10 1809 and later have them; on older Windows the app starts and
  `available()` is false ("it needs Windows 10 version 1809 or later"). Nothing extra is linked.
* The program: found by its full path (`PATH` searched with `.exe` / `.com`, never the current
  folder, which CreateProcess's own search would try); a `.bat` / `.cmd` is refused ("runs through
  cmd.exe /c" — CreateProcess would hand it to cmd.exe with arguments cmd.exe reads by rules of its
  own). The command line: each argument quoted by the rules `CommandLineToArgvW` and the C runtime
  read back (quotes when it holds white space or a quote, backslashes doubled before a quote and the
  closing one), then `nativeArguments()` as it is; at most 32 766 characters.
* `CreateProcessW` with `EXTENDED_STARTUPINFO_PRESENT`, `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`,
  `CREATE_UNICODE_ENVIRONMENT` and suspended until it is in its job; `bInheritHandles` false and
  `STARTF_USESTDHANDLES` with no handles — the program's standard handles are the console's even
  when the app's are redirected (ctest, a service), and no handle of the app's reaches it. The
  console's first title is the program's name (`pwsh`), as Windows Terminal starts one with its
  profile's name.
* The environment block: `environment` with one entry a name (names in any case; the last entry
  wins), `COLORTERM=truecolor`, without `TERM` (the console is ConPTY's, as in Windows Terminal:
  native programs use the console API, Cygwin / MSYS programs set their own), `COLUMNS`, `LINES`,
  `TERMCAP`, `WT_SESSION`, `WT_PROFILE_ID`; sorted by name as CreateProcess wants it. The working
  folder as on POSIX (missing: the home folder).
* A job object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, `JOB_OBJECT_LIMIT_BREAKAWAY_OK`): every process
  the program starts is in it, and a crash of the app ends them all.
* Output: a reader thread (anonymous pipes have no overlapped I/O) reads 64 KB at a time into a
  buffer the GUI thread takes through queued calls, 256 KB a delivery; the reader waits while 4 MB
  are not taken, so a flood waits in ConPTY's pipe, not in memory. Input: a writer thread writes the
  queue (at most 16 MB), so `WriteFile` blocking while conhost is busy never stops the GUI thread —
  nor deadlocks with a program that writes while it is being written to.
* The end, in the order Microsoft documents: the process handle signals (`QWinEventNotifier`) →
  `ClosePseudoConsole` on a thread of its own (it waits for conhost, which can block until its last
  frame is read) while the reader keeps draining → conhost exits, the output pipe breaks → the rest
  of the output, then `finished()`. Programs the shell left on the console get `CTRL_CLOSE_EVENT`;
  ones without a console (an editor, a browser started from the shell) stay — the job no longer
  ends them, as a program started from a terminal on Linux outlives it. A console that does not
  close within 10 s is given up (the rest of its output too).
* `terminate(graceMs)`: the console closed at once (`CTRL_CLOSE_EVENT`: cmd, PowerShell, node end at
  once), the job — the whole tree, also what has no console — ended after the grace period
  (`TerminateJobObject`, exit code `0xC000013A`). The destructor does the same with 200 ms and
  waits for the program up to 2 s more.
* Exit codes are the process's own; an NTSTATUS (`0xC0000005` an access violation, `0xC000013A` the
  console's close) is negative and `crashed`, as QProcess has it.
* ConPTY answers the console API's queries itself and asks the terminal few: without
  `PSEUDOCONSOLE_INHERIT_CURSOR` it never waits for a cursor position report (the emulator answers
  DSR 6 anyway, and the session writes every reply back); it may ask for focus events (`?1004h`,
  supported) and for win32-input-mode (`?9001h`), which the emulator ignores — keys stay VT
  sequences, which ConPTY reads too. Brulion never asks for win32-input-mode.
* `userShell()`: `$SHELL` when it names an existing `.exe` by its full path (Git Bash:
  `C:\Program Files\Git\bin\bash.exe`; MSYS's own `/usr/bin/bash` is not one), else PowerShell 7
  (`pwsh.exe` on `PATH`), else Windows PowerShell, else `%ComSpec%` (cmd.exe).

## The session, the view, the panel (`src/app/terminal`, `qml/terminal`)

### TerminalSession

QML type `TerminalSession`. Properties: `folder` (rw), `command` (rw; "" = the user's shell),
`label` (rw), `title` (ro: the program's OSC title, else `label`, else the command, else the
shell's name), `workingDirectory` (ro, OSC 7), `currentDirectory` (ro: `Pty::currentDirectory()`,
else OSC 7's, else `folder`, else the home folder), `running`, `hasExited`, `exitCode` (128 + signal
when a signal ended it; -1 before), `errorString`, `available` (constant), `columns`, `rows`,
`busy`, `activity`, `bellRung`. Methods: `start()` (again after the end: on a clean screen),
`stop()`, `write(text)` (as is), `paste(text)` (encodePaste, bracketed when asked),
`resize(columns, rows)`, `clear()` (`Screen::clearKeepingCursorLine()`), `checkBusy()`. Signals:
`bell()`, `started()`, `exited(code)`, `contentChanged()`, `modesChanged()`, `cleared()` and the
properties' changes. C++: `terminal()`, `writeBytes()`, `commandLine()`, `setShown()`.

* `busy`: a program runs in it — `Pty::hasForegroundJob()`, or the session's own command (`$SHELL
  -lc` may exec it: no job of its own). Looked at 120 ms after output or input (one timer, not per
  read) and every 2 s while busy (a job that prints nothing ends unseen otherwise); idle, a session
  becomes busy only after input or with output, so nothing polls then.
* `activity` / `bellRung`: output came, or the program rang the bell, while no view showed the
  session (`setShown()`: TerminalView counts itself while it is visible in a window; two views
  may show one for a moment). Both go when a view shows it again; output while shown sets none, nor
  what the program prints in its first half second (a shell's first prompt: a tab opened or brought
  back without being shown).

The program: `command` empty → the user's shell (`$SHELL` when it is an executable file, else the
account's login shell, else `/bin/sh`) as an interactive, non-login shell with no arguments;
otherwise that shell runs it as `$SHELL -lc command` (the shell is the program — Brulion never
builds a shell string of its own). The child gets the app's environment with `TERM=xterm-256color`,
`COLORTERM=truecolor`, `PWD` = the folder, a UTF-8 `LC_CTYPE` when it names no locale at all;
`COLUMNS`, `LINES`, `TERMCAP` and the AppImage runtime's own `APPIMAGE`, `APPDIR`, `ARGV0`, `OWD` are
removed. A folder that does not exist: the home folder.

Windows (`shelllaunch.h`, pure and tested on every platform): the shell is `Pty::userShell()`, each
kind taking a command its own way —

| Shell | By itself | A command (a project's script) |
|---|---|---|
| PowerShell (`pwsh`, `powershell`) | `-NoLogo` | `-NoLogo -EncodedCommand <base64 of UTF-16LE>`: the command, then a line `exit $(if ($?) { 0 } elseif ($LASTEXITCODE) { $LASTEXITCODE } else { 1 })` — no quoting between the user's text and PowerShell's parser, and a native program's own exit code (`-Command` alone makes every failure a 1); the profile loads (fnm, nvm set `PATH` there), as `-l` on POSIX |
| cmd.exe | nothing | `/d /s /c "<command>"` as native arguments: `/s` takes the line between the outer quotes as it is, so quotes, `&` and `\|` are cmd's, as if typed; `/d` skips AutoRun |
| anything else (Git Bash) | `-i -l` (Git Bash's own start) | `-lc <command>`, as on Linux |

Exit codes are the process's own (no 128 + signal), and a tab's `label` comes before the console's
title — every console has one, and cmd.exe adds the command it runs to it.

### From another device

A thread of another computer's Code project (`docs/CODE.md`, continued from a phone or another desktop through that computer's `acp serve --projects`) opens live interactive PTY sessions on that host computer (`docs/CLI.md` "Terminals").

* **Host (`rust/crates/brulion-cli-serve/src/acp/{host.rs,terminals.rs}`, `rust/crates/brulion-cli/src/commands/{serve.rs,serve_runtime.rs}`):**
  `brulion-cli acp serve` — invoked standalone or by desktop sharing (`acp_share_start`) — wires `StdPtyFactory` into `AcpHost::set_pty_factory(...)` and advertises `"terminal"` in `GET /acp/v1/info`. On Unix, `StdPtyFactory` runs the user's shell inside a real pseudo-terminal (`pty.openpty()`, `TIOCSCTTY`, `TIOCSWINSZ`, `SIGWINCH`, `SIGHUP` on EOF/close, clamped to `1..=500` rows × `1..=1000` cols), falling back to pipes where no Python 3 PTY helper exists or on Windows. It strips AppImage and privileged Brulion daemon environment variables (`BRULION_APP_SOCKET`, `BRULION_APP_TOKEN`, `BRULION_APP_SHARE_TOKEN`, `BRULION_APP_CHAT_TOKEN`, `BRULION_APP_CLIENT`, `BRULION_APP_DEVICE`, `BRULION_OWN_APP_TOKEN`) and serializes PTY writes through a dedicated FIFO writer thread.
* **Host scopes & cleanup:** `POST projects/<id>/terminals` requires `start` scope and resolves the project (or its validated worktree) on disk; `GET terminals/<t>/output` requires `see`; `POST terminals/<t>/input` and `POST terminals/<t>/resize` require `steer`; `DELETE terminals/<t>` is always allowed for the owning device so cleanup succeeds even if scopes are narrowed. Another device's terminal returns `404`. Unpairing a device closes all of its terminals immediately, and `AcpHost::maintain()` evicts abandoned unpolled terminals via `AcpTerminals::evict_idle(stream_idle_ms)`.
* **Client runtime (`src-tauri/src/remote_threads.rs`, desktop and Android):** `RemoteTerminalRuntime` runs in Rust on both desktop and Android without desktop-only PTY crates. It exposes `acp_remote_terminal_open`, `acp_remote_terminal_input`, `acp_remote_terminal_resize`, `acp_remote_terminal_snapshot`, and `acp_remote_terminal_close` (documented in `docs/TAURI.md`) and emits `brulion://remote-terminal-output`. Each session feeds incoming host bytes into an in-process `brulion-term::Terminal` emulator, forwards DSR/query replies back, serializes keystrokes/pastes in FIFO order through a bounded async channel (`encode_dom_key_input`), long-polls `GET terminals/<t>/output?from=<offset>&wait=25`, reconnects across transient network/5xx drops with interruptible backoff, surfaces host-restart `404` (`no_terminal`) as `disconnected`, and sends `DELETE terminals/<t>` on explicit close, app exit (`RunEvent::Exit`), or drop. Pairing tokens never leave Rust.
* **Canvas UI (`web/src/views/RemoteThreadCanvas.tsx`, `web/src/views/m10a/code/terminalShared.tsx`):** Remote Code projects hosted directly by a paired computer show a `Terminal` toggle (`remote-toggle-terminal-btn`) that opens `RemoteTerminalDock` on both desktop and mobile viewports. It shares FIFO keystroke queueing, Polish AltGr/UTF-8 handling, paste support, theme-token ANSI rendering, and grid measurement with `CodeTerminalPanel`, adds mobile quick-keys (`Ctrl+C`, `Tab`, `Esc`, `↑`, `↓`) plus a command input bar, syncs grid dimensions via `ResizeObserver`, and supports Stop / Reconnect / Restart and Maximize / Restore. Closing the dock, switching threads/projects, navigating back, unmounting mid-open, or closing the window always invokes `acp_remote_terminal_close` so the host closes its PTY. An older host without `"terminal"` or a device lacking `start`/`steer` scopes shows a localized (`en`/`pl`/`de`) notice.

### Threads, tabs and splits (`TerminalRegistry`, `TerminalThread`, `TerminalGroup`)

A thread's terminals live outside the view, as in T3 Code: showing another thread shows its
terminals, and the first one's — tabs, splits, scrollback, the programs running in them — wait in
the registry until it is shown again. CodeView is made anew when Code mode is left and entered
again; the registry is not.

* **`TerminalRegistry`** (QML singleton; `TerminalRegistry::instance()`, a child of the
  application): one `TerminalThread` a key. Keys: a thread's page path (`AI/2026-11-26 Napraw
  testy.md`), a new thread's folder until its first message makes the page — CodeView then calls
  `rekey(folder, path)` (it sees ChatView's `path` change before the route does). `thread(key,
  folder)` (made when missing), `find(key)`, `shown(key)` (the panel shows it: the most recently
  shown), `rekey(from, to)`, `close(key)`, `closeIdle(key)`, `isBusy(key)`, `closeAll()`;
  properties `keys` (threads with terminals, the most recently shown first), `busyKeys`,
  `sessionCount`, `available`; signal `busyChanged(key, busy)` — CodeSidebar's thread rows mark the
  busy ones (`codeThreadTerminalBusy`: "a program runs in its terminal").
* It follows the notebook (`terminalwiring.cpp`, made with the QML singleton): a thread renamed or
  moved (`Workspace::pathRenamed`) — `rekey()`; deleted, to the trash or by another program
  (`Workspace::pathRemoved`) — `close()`; archived (`WorkspaceChats::archivedChanged`, also the
  automatic archiving of untouched threads) — `closeIdle()`, as T3 Code's settling closes a thread's
  idle terminals; the app quitting (`aboutToQuit`) — `hangUpAll()`: SIGHUP to every program at once,
  and the application's end deletes the registry (its child), which reaps them; the waits overlap.
* **Settling** (docs/CODE.md "Settling and snoozing"): `settle(key, stopCommands, folder, run)` — the
  wiring calls it on `CodeThreads::settledChanged(path, true)` with the commands of the project's
  scripts that have `stopOnSettle`, the thread's worktree ("" for a thread in the project's own folder)
  and its scripts with `runOnSettle`. Its terminals whose `command` is one of `stopCommands` end (a dev
  server started from its button), then those in which nothing runs (as archiving), then each `run`
  script opens a tab of the thread in `folder` — one script at a time across every thread
  (`settleWaiting()`, `settleRunning()`); one that ends with exit code 0 has its tab closed, one that
  fails (or does not start: -1) keeps it open for the user to read; `settleScriptEnded(key, label,
  exitCode)` after each.
* **Layouts over a restart**: what each thread had — its tabs, their splits and focus, every
  terminal's folder (where its shell is now), label and command; not the programs — is written to
  this device's settings (`code/terminalLayouts`, through `setLayoutStorage()` in the wiring) 2 s
  after a change and when the app quits (`layouts()`: the most recently shown threads first, within
  the limits; read back with `setLayouts()`, anything malformed skipped). After a restart a thread's
  layout comes back the first time its terminals are asked for (the panel shows it): shells in
  those folders (a missing one: the thread's), a command's tab its shell with the command typed —
  after the shell's first output, so its line editor has it — and not run: Enter runs it again (a
  command of several lines is not typed: its line breaks would run it; the tab keeps it for the
  next restart either way). A tab of more terminals than there is room for comes back with fewer.
  Layouts not asked for yet are kept (after the live ones), follow a renamed thread and go with a
  deleted or archived one.
* **Limits**: `MaxThreads` = 10 threads with terminals, `MaxSessions` = 40 terminals in all. When a
  thread is shown beyond the first, the least recently shown other threads' idle terminals end;
  when a new terminal would be the 41st, idle ones of the least recently shown other threads end,
  one at a time, until there is room. A terminal in which a program runs (`busy`) is never ended to
  make room: with only such ones left the thread limit waits, and the new terminal is refused
  (`TerminalThread::error`: "40 terminals are open already: close some of them first."; the panel
  shows it as a toast). Threads left without terminals are forgotten unless shown; those whose last
  terminal the user closed are remembered (20 at most) so that no shell opens by itself there.
* **`TerminalThread`** (a list model of its tabs; roles `group`, `title`, `activity`, `bellRung`,
  `busy`, `running`, `hasExited`, `exitCode`, `paneCount`): `key`, `folder` (where new terminals
  start; the thread's folder — its worktree's, else its project's), `count`, `sessionCount`,
  `currentIndex` (rw), `current`, `currentSession`, `busy`, `autoOpen` (false once the user closed
  its last terminal), `error`. `openTab(command, label)` (after the shown tab, shown, started),
  `split(orientation)` (a shell after the focused terminal of the shown tab, in the directory that
  terminal is in now, focused; a tab's terminals are all side by side or all stacked — the last
  split decides), `closeSession(session, byUser)`, `closeTab(index, byUser)`, `focusNext(delta)`
  (through every terminal: the shown tab's panes, then the next tab's, around), `closeIdle()`,
  `closeAll()`. Every new terminal asks the registry for room first.
* **`TerminalGroup`** (a tab; a list model of its sessions, roles `session`, `title`, `running`,
  `hasExited`, `exitCode`, `busy`, `activity`, `bellRung`): at most `MaxSessions` = 4, `orientation`
  (`Qt.Horizontal` side by side, `Qt.Vertical` stacked), `focusIndex` (rw), `focusSession`,
  `canSplit`; its `title`, `hasExited` and `exitCode` are the focused session's, its `activity`,
  `bellRung`, `busy` and `running` any session's.

### TerminalView

QML type `TerminalView` (`QQuickPaintedItem`). Properties: `session`, `font` (default: the
system's fixed font; the panel binds `Theme.fontMono`, `Theme.textBase`), `dark` (the default
palette), `foreground`, `background`, `cursorColor`, `selectionColor` (each with a default per
palette and `RESET`), `ansiColors` (16; fewer: the default palette), `padding`, `appShortcuts`
(portable key chords left to the app's shortcuts); read-only `columns`, `rows`, `cellWidth`,
`cellHeight`, `historySize`, `hasSelection`, `selectedText`, `accessibleText`, `mouseReporting`,
`hoveredLink`, `findText`, `findCount`, `findIndex`; `scrollOffset` (rw); `atrament` (drawn by
Atrament, below). Methods: `copy()`,
`paste()`, `selectAll()`, `clearSelection()`, `scrollToBottom()`, `scrollToTop()`, `scrollLines(n)`,
`visibleText()`, `clear()`, `find(text, caseSensitive)`, `findOlder()`, `findNewer()`, `clearFind()`,
`chatText()`; static `chatBlock(title, folder, text)`. Signals: `linkActivated(url)` (Ctrl+click on an
OSC 8 link or a web address in the text), `fileActivated(path, line, column)` (Ctrl+click on an
existing file's path or a `file:` URL), `contextMenuRequested(x, y)`, `findRequested()`.

* Painting: output marks rows dirty; the view turns them into `update(rect)` calls, the scene graph
  paints once a frame whatever piled up (the painter's clip is the dirty area: only those rows are
  drawn). `yes | head -100000` (200 KB) arrives in ~15 reads and costs ~7 paints. Runs of narrow
  Latin cells in one style are drawn with one `drawText()`; the fonts are letter-spaced so every
  glyph's advance is the cell's width (rounded to device pixels), so runs line up with the grid.
  Wide characters, clusters and other scripts are drawn a cell at a time (font fallback included).
  A synchronized update (?2026) is painted when the program ends it, or after 150 ms.
* Cell size: the font's advance of "M" and its height, rounded to device pixels; `columns` and
  `rows` are what fits inside `padding`, applied to the session (TIOCSWINSZ) once a frame
  (`polish()`), never while the view is too small for one cell (hidden, being laid out).
* Colours: the default foreground / background (swapped by DECSCNM), the 16 ANSI colours of the
  dark or light palette (`defaultAnsiColors()`: the hues at ≥ 4.5:1 on #16171b and #fbf7ee — UX
  benchmark round 2: git's red read dim on the dark one; black on the dark palette and white on the
  light one stay the background's tone, for a program's backgrounds), xterm's 6×6×6 cube and greys
  for 16-255, RGB as given. Inverse swaps, dim mixes the foreground 45 % towards the background,
  invisible draws nothing. Text is then drawn **readable on its own background** whatever the
  program chose (`readableOn()`, VS Code's minimum contrast ratio): a foreground under 4.5:1 against
  its cell's background (3:1 for dim text) moves towards white on a dark background, black on a
  light one, just far enough (cached per pair of colours). Bold uses the bold face (no "bold as bright").
* Cursor: block, underline or bar (DECSCUSR); steady by default, as T3 Code's and VS Code's
  terminals draw it (`cursorBlink: false`: the UX benchmark's round 1 caught a fresh terminal between
  two blinks, "pantry $" with nothing saying where typing goes) — with `cursorBlink` it blinks while
  the view has the focus and the program did not ask for a steady one; a hollow block without the
  focus; none once the program ended. The shell a panel opens by itself takes the keyboard when the
  user opened the panel (Ctrl+J, the header's terminal button: the panel had the focus).
* Keys: everything goes to the program except the terminal's own — Ctrl+Shift+C (copy), Ctrl+Shift+V
  and Shift+Insert (paste), Ctrl+Shift+A (select all the scrollback; Ctrl+A stays the shell's line
  start), Ctrl+Shift+F (`findRequested()`), Ctrl+Shift+Home / End (the start of the scrollback, the
  latest output) — Cmd+C / V / A / F on macOS —, Shift+Page Up / Page Down / Home / End (the
  scrollback, on the main screen) and Ctrl+Tab / Ctrl+Shift+Tab (left to the focus chain). The view
  accepts `ShortcutOverride` for every key but other Ctrl+Shift chords (and Command chords on macOS)
  and the chords in `appShortcuts` (the panel's commands: Ctrl+J, Ctrl+Alt+] …), so the app's own
  shortcuts (Ctrl+K…) do not take Ctrl+letters from the shell; Ctrl+Shift+<key> stays the app's.
  Typing scrolls to the bottom.
* Mouse: drag selects (positions between cells), double click a word (letters, digits and
  `_-.~/:@%+#&=?$`: paths and addresses), triple click a line (across wrapped rows), Shift+click
  extends. A right click the program does not take (no mouse reporting, or Shift held):
  `contextMenuRequested(x, y)` — the selection stays for the menu's Copy and Add to chat.
* Links without OSC 8: while Ctrl is held (Cmd on macOS) the line under the pointer is looked at
  (`logicalLine` + `findLinks`, a path checked with `resolvePath` against the session's
  `currentDirectory`) and the link found is underlined in the cursor's colour, the pointer a hand;
  without Ctrl a move costs a modifier test. Moving along the same link looks for nothing again; a
  word found to be no file is not looked at again until its line changes; output over the link's
  rows or scrolling ends it. Ctrl+click: an OSC 8 link first, then the text's — `linkActivated(url)`
  for web addresses, `fileActivated(path, line, column)` for files (a `file:` URL of an existing
  file too).
* The find bar's search: `find(text, caseSensitive)` (case-insensitive by default) highlights every
  match (`findText`, at most 10 000) under the selection's layer, the current one stronger, and
  scrolls to the newest; `findOlder()` / `findNewer()` step (around) and scroll a match out of view
  into the middle. New output moves the matches with their lines and finds them again 250 ms later
  (a flood: four searches a second, not one a read), keeping the current match where it was.
* `clear()`: the session's Clear; the selection, a link and the scroll position go, the search is
  run again.
* `chatText()` (the panel's "Add to chat"): the selection, else the rows in view, as
  `chatBlock(title, folder, text)` — "Terminal output (zsh, in ~/projekt):", then the text (trailing
  spaces and blank lines at its ends dropped) in a `console` fence longer than any run of
  backticks in it. Releasing copies to the primary selection where there is one (X11, Wayland); the middle
  button pastes it. The selection follows its text into the scrollback and ends when output changes
  its rows. When the program asked for the mouse, clicks, drags and the wheel go to it (Shift
  bypasses that for selecting). The wheel scrolls the scrollback (3 lines a notch, touchpads by
  pixels); on the alternate screen without mouse reporting it sends arrow keys (less, man).
  Scrolled back, new output keeps the same lines in view.
* Input method: committed text is typed (encodeText); the preedit text is drawn underlined at the
  cursor; `ImCursorRectangle` is the cursor's cell.
* Accessibility: the panel sets `Accessible.role: Accessible.Terminal`, the session's title as the
  name and `accessibleText` (the visible rows, rebuilt at most every 300 ms and only while an
  assistive technology is active) as the description.

### Drawn by Atrament

`atrament: true` (the panel binds Settings → Code mode → "Draw terminals with Atrament",
`AppSettings.terminalAtrament`, a device setting, off by default; off and hidden while Atrament is
paused, docs/ATRAMENT.md "Paused") draws the screen with Atrament,
Brulion's own UI framework (docs/ATRAMENT.md, M3), where it is built (`BRULION_ATRAMENT`: the
switch is shown when `TerminalRegistry.atramentAvailable`). The first view of the app Atrament
draws.

* `TerminalAtrament` (`src/app/terminal/terminalatrament.h`, only in builds with Atrament) puts an
  `AtramentItem` over the view — a child of its size, disabled, taking no mouse, hover, focus or
  input method, left out of the accessibility tree — showing a `TerminalScreen`, an Atrament view of the process's App
  (`AtramentView::atramentApp()`, which the app hands over at start: `TerminalAtrament::
  setAppProvider`). Keys, the mouse, selection, links, the find bar, the input method and
  accessibility stay `TerminalView`'s, unchanged.
* Every repaint the view asked for (`update(rect)`) becomes a frame of the Atrament window (whole:
  Atrament builds a frame's scene from scratch, there are no dirty rows). The frame asks the view
  for a `TerminalPicture` (`terminalpicture.h`: the screen, the scroll offset, the metrics, the
  colours, the selection, the matches, the link, the preedit, the cursor's focus, blink and the
  program running) and paints what `paint()` paints, in the same order: the background, row and run
  backgrounds as quads, the matches and the selection, each cell's glyphs at its own column, the
  underline / double underline / strike-out / overline, the link's underline, the cursor (block with
  the cell's text in the background colour, underline, bar, an outline without the focus, nothing
  while blinking off or once the program ended) and the preedit.
* Glyphs come from Atrament's font collection (the app's bundled fonts): the view's family when
  Atrament has it, else Brulion JetBrains Mono; bold from the bold face, italic falls back to the
  upright one (JetBrains Mono is bundled upright only). A cell's text (a character, or a character
  with its combining marks) is shaped once per style with HarfBuzz — the face that has it found by
  the collection's fallback (Brulion Emoji, Inter) — and its glyphs kept relative to the cell; a
  frame paints them from that cache (at most 8 192 entries, emptied when the family or size
  changes). Fallback glyphs never shift the grid: each cell is placed at its column.
* The cell metrics are Atrament's: the advance of "M" and ascent + descent of the face, rounded to
  device pixels as the QPainter path rounds Qt's, the lines (underline, strike-out) on whole device
  pixels. Switching changes the grid (and the program's size) when the two fonts differ.
* The painted item keeps a transparent 1 × 1 texture while Atrament draws (`textureSize`), so the
  view itself holds no screen-sized texture; the frames go through Atrament's GPU renderer inside
  Qt Quick's render pass (its CPU renderer where Qt Quick has no QRhi: the software backend).
  Switching back restores the item's own painting.

### TerminalPanel

`TerminalPanel { threadKey: …; folder: …; dark: Theme.dark }` (a FocusScope). Properties:
`threadKey` (whose terminals: TerminalRegistry's key), `folder` (where new ones start), `dark`,
`openShellOnStart` (default true: a shell opens by itself, without taking the focus, when the panel
is `shown` with a thread that has no terminals and whose last one the user did not close), `shown`,
read-only `thread`, `group`, `count`, `currentIndex`, `available`, `currentSession`, `findOpen`,
`appShortcuts`. Functions: `run(command, label)` (a new tab running `command` through the user's
shell — the project's "scripts" button: dev server, tests; CodeView.runScript), `newTerminal()`,
`openTab(command, label, takeFocus)`, `split(orientation)`, `select(index)`, `focusNext(delta)`,
`focusTerminal()`, `closeTab(index)`, `closeSession(session)`, `closeCurrent()`, `restart()`,
`openFind()`, `closeFind()`, `currentView()`. Signals: `linkActivated(url)` — the owner decides
whether to open a web address a program printed —, `fileActivated(path, line, column)` (CodeView:
`Workspace.projects.openInEditor(path)` for now), `addToChat(text)` (CodeView:
`chat.addToComposer(text)`).

The tab strip (one `TerminalTab` per tab: its focused terminal's title, dimmed once ended with
"exit N" — green for 0, red otherwise —, a dot in the accent colour when output came while it was not
shown, a bell when a program rang one, the number of terminals of a split tab, ×), "+" (new shell),
split right, split down, Find — `TerminalTool`s: on a panel 720 px wide or more (not on touch,
`labelledTools`) the 16-px icon **and its name** ("New", "Split right", "Split down", "Maximize",
"Find"; `terminalToolText`), else the icon alone, 28 px high either way, the tooltip the full name
with its key, the name the accessible name (UX benchmark round 3: "small, low-contrast glyphs";
round 7: "split/layout icons small and unlabelled"); under it the shown tab's terminals (`TerminalPane` each, at their
parts of the tab — `TerminalGroup.share(i)` / `start(i)` —, 1-pixel gaps; an edge between two
(`terminalSplitEdge`, the split cursor) dragged resizes those two, neither below `MinShare` = 10 % of
the tab (`moveEdge(edge, at)` over the pure `movedEdge()`), a double click on it gives every pane the
same part (`equalize()`); a new split makes them equal again, a closed pane's part goes to the others
in proportion; the parts are in the tab's layout over a restart — `sizes`, one a terminal, anything
else equal parts; in a split the focused one has an accent line on top; a click focuses one):
the view, a scroll bar over the scrollback (drag the thumb, click beside it), "Jump to latest" while
scrolled back, and once its program ended (or could not start) "Process exited with code N" with
Restart and ×. The find bar (`TerminalFindBar`, top right): the query, "3 of 12", Aa, older /
newer, × — Enter the older match, Shift+Enter the newer, Esc closes it (the keyboard back to the
terminal); another terminal focused: its matches (the panel hidden with the bar open: kept). The context menu (right click; a long press on a
touch screen): Add to chat, Copy, Paste, Select all, Find…, Jump to latest, Clear, Split right,
Split down, Close terminal. Closing a terminal or a tab in which a program runs asks first ("Close
the terminal?"). "No terminals open" with "New terminal" when a thread has none, and "No terminal on
this device" where `available` is false.

objectNames: `terminalPanel`, `terminalTabs`, `terminalTab_<n>` (`terminalTabTitle_<n>`,
`terminalTabActivity_<n>`, `terminalTabBell_<n>`, `terminalTabExit_<n>`, `terminalTabClose_<n>`),
`terminalNew`, `terminalSplitRight`, `terminalSplitDown`, `terminalMaximize` (shown with
`canMaximize`: Code mode on a wide window — `maximized`, `maximizeToggled()`: CodeView's
`terminalMaximized` hides the thread and the Changes panel, the terminal takes their room; the
height the user drags its edge to is kept in `code/terminalHeight` — UX benchmark round 4: the
panel's height was always 260 px and the edge, a handle left horizontal, could hardly be dragged;
on a short window — less than 640 px over the terminal for the thread, `terminalFolds` — the
Changes panel folds to its toggle while the terminal is open, the toggle showing it beside the
terminal anyway: round 6, "three panes plus the terminal"),
`terminalFindButton`, `terminalPanes`,
`terminalPane_<n>` (`terminalView` — `terminalView_<n>` in a split —, `terminalScrollBar_<n>`,
`terminalJumpLatest_<n>`, `terminalExited_<n>`, `terminalExitedText_<n>`, `terminalRestart_<n>`,
`terminalCloseExited_<n>`), `terminalFindBar` (`terminalFindField`, `terminalFindStatus`,
`terminalFindCase`, `terminalFindOlder`, `terminalFindNewer`, `terminalFindClose`), `terminalMenu`
(`terminalMenuAddToChat`, `terminalMenuCopy`, `terminalMenuPaste`, `terminalMenuSelectAll`,
`terminalMenuFind`, `terminalMenuJumpLatest`, `terminalMenuClear`, `terminalMenuSplitRight`,
`terminalMenuSplitDown`, `terminalMenuClose`), `terminalCloseConfirm`, `terminalEmpty`,
`terminalUnavailable`.

### Keys

The panel's commands are CommandModel's (the palette; Settings → Keyboard shortcuts changes them),
enabled in Code mode (route `code`), uiActions `terminal:<command>` that CodeView carries out — the
panel shown (made) first. Their chords are left to the app inside the terminal too
(`appShortcuts`). The others are the terminal's own (TerminalView: not customisable, like copy and
paste).

| Command | Default | T3 Code (Linux) | Notes |
|---|---|---|---|
| `terminal.toggle` Show or hide the terminal | Ctrl+J | mod+j | Code mode's scope (ShortcutMap): elsewhere Ctrl+J is today's journal; inside the terminal too (a shell's Ctrl+J, a newline, is Enter); shown: the keyboard to it, hidden: to the thread's field |
| `terminal.new` New terminal | Ctrl+Shift+T | mod+n | Ctrl+N is the shell's |
| `terminal.splitRight` Split terminal right | Ctrl+Shift+D | mod+d | Ctrl+D is EOF |
| `terminal.splitDown` Split terminal down | Ctrl+Alt+Shift+D | mod+shift+d | |
| `terminal.close` Close terminal | Ctrl+Shift+W | mod+w | asks when a program runs in it |
| `terminal.next` / `terminal.previous` | Ctrl+Alt+] / Ctrl+Alt+[ | the same | through every terminal: panes, then tabs |
| Select all (the view) | Ctrl+Shift+A | Ctrl+Shift+A | |
| Find (the view) | Ctrl+Shift+F | — | outside the terminal Ctrl+Shift+F is Search |
| Jump to start / latest (the view) | Ctrl+Shift+Home / End | the same | reserved keys of editing text: never commands |
| Copy / Paste (the view) | Ctrl+Shift+C / V | the same | |

## Security

* OSC 52 is ignored: a program — or a file shown with `cat`, or output of a remote host over ssh —
  can neither read nor replace the clipboard. The only clipboard writes are the user's copy
  (Ctrl+Shift+C, Cmd+C, `copy()`) and the primary selection after a mouse selection.
* Programs cannot change the view's colours (OSC 4 / 10 / 11 / 12 settings ignored), and colour
  queries reveal only the theme's colours.
* Hyperlinks (OSC 8) and links found in the text are never opened by the view: Ctrl+click emits
  `linkActivated(url)` or `fileActivated(path, …)` and the owner decides (CodeView: a note's link
  rules for URLs; files only once the view found them on disk, opened with the editor's command —
  `CodeProjects::openInEditor`, never the desktop's handler of files, which might run them). A path
  is looked up only for the word under the pointer while Ctrl is held — output cannot make the app
  touch files by itself. Titles are stripped of control characters and cut.
* "Add to chat" puts the text into the composer only (the user sends it); the fence cannot be closed
  by the output (longer than any run of backticks in it).
* Pastes cannot escape bracketed paste (ESC is removed from the text) and carry no control
  characters but TAB and line breaks. Without bracketed paste, a pasted line break is Enter, as in
  every terminal.
* No shell strings: the program is execve()d with an argument vector; a command line reaches only
  the user's own shell (`-lc`), which is what the user asked to run. Windows: the arguments are
  quoted by the rules the program reads them back with, the program is named by its full path (no
  search of the current folder), batch files are refused (cmd.exe would read their arguments by
  its own rules), and a command reaches PowerShell base64-encoded and cmd.exe between `/s /c`'s
  quotes — as the user typed it, never parsed or built by Brulion.
* The child inherits no descriptor of the app (the vault's files, sockets, the remote control's
  socket) — tested —, default signal dispositions, an empty signal mask, a session of its own. It
  does inherit the app's environment (minus the AppImage's own variables), as programs started from
  any terminal do. Windows: no handle is inherited (tested with an inheritable one), and the program
  with everything it starts is in a job object that ends with the app.
* Replies to queries are fixed strings or the cursor position and size; nothing the program sends is
  echoed back to it.
* Bounded memory under hostile output: 32 parameters, 4 KB OSC strings, 32-unit clusters, 4096
  links, 1000 × 500 cells, the scrollback's limit, 16 MB of queued input; 10 MB of random bytes and of
  random sequences with resizes in between are a test (`tst_term_fuzz`).

## Performance

Measured on the x86_64 desktop (Debug -O0 build of Brulion's code over Qt's release build, unless
noted):

* Parsing: 10 MB of random bytes 3.2 s (0.49 s with -O2), 10 MB of random sequences 1.2 s (0.46 s
  with -O2); 100 000 lines of `y` 0.47 s (45 ms with -O2).
* `yes | head -n 100000` through a real pty into a shown view: ~0.65 s end to end, 15 reads, 7
  paints.
* A full repaint of a 200 × 60 screen of coloured Polish text: ~9 ms (the dirty-row path repaints a
  typing line in a fraction of that).
* Links cost nothing while Ctrl is up (no hover work but a modifier test) and one line's scan plus
  at most one `stat()` per word under the pointer with it; output never looks for links.
* The find bar: a search of a full 5000-line scrollback builds each line's text once (its cell map
  only for lines with a match); with the bar open, output runs it again at most every 250 ms. The
  matches are painted with the rows being painted (a binary search for the row's first match).
* Threads' terminals: a hidden one costs its scrollback and its program; nothing polls an idle
  session (busy is looked at after output or input, and every 2 s only while a job runs).

Drawn by Atrament instead ("Drawn by Atrament" above), the same 200 × 60 screen is 9 121 primitives;
its scene is built in 1.7 ms with -O3 (9 ms in the Debug build) where QPainter paints the whole view
in 3.4 ms (6 ms) — `tst_terminal_atrament` prints both — and the GPU draws it from the glyph atlas
every view shares (the CPU renderer, where it draws, rasterizes it in 1.9 ms). Atrament builds the
whole frame each time where the painted item repaints dirty rows only: a frame's cost follows the
cells on screen, not what changed.

## Not done yet

* Windows: a terminal before Windows 10 1809 (no ConPTY: the panel says so); the scrollback holds
  what ConPTY scrolls off its screen — a resize makes ConPTY paint its screen again rather than
  reflow; programs started from a terminal (a GUI one too) end with it when its tab is closed while
  the shell runs (the job), unless they break away from jobs; the foreground program's directory
  (`currentDirectory()` is "" there).
* A split's own direction inside another (a tab is all side by side or all stacked).
* From another device: foreground job detection and remote-host filesystem path resolution (links follow URLs only); remote PTY sessions over a relayed third device (currently direct paired hosts only); a terminal that outlives `acp serve` or unpairing.
* Grapheme clusters by default (they are joined only in mode 2027, which a program asks for) and
  the rest of Unicode's cluster rules (Hangul jamo sequences, Indic conjuncts: as wcwidth() counts).
* Drawn by Atrament: colour emoji (Atrament's colour glyphs come later, docs/ATRAMENT.md D7: Brulion
  Emoji's outlines meanwhile), a system font chosen as the code font (Atrament has the bundled ones
  only), italic (no italic face bundled), and the terminal's own input in Atrament (with Atrament's
  own platforms, M4).
* Shell integration (OSC 133 / 633 prompts and command marks), OSC 4 palette queries, DECRQSS,
  XTGETTCAP, the kitty keyboard protocol, sixel / kitty graphics.

## Tests

* `tests/core/term`: `tst_term` (sequences in the style of vttest's basics, wrapping and the
  pending wrap, wide characters at the edge, combining marks, Polish text, SGR in every form,
  replies, OSC, hyperlinks, UTF-8 split at every byte and invalid bytes, long parameter lists,
  scroll regions, scrollback, the alternate screen, modes, resize and its reflow — narrower, wider,
  the scrollback, wide characters, marks and links, a cleared screen, one column —, dirty rows,
  character widths), `tst_term_keys` (keys, pastes, focus, mouse), `tst_term_fuzz` (10 MB random bytes and sequences
  with resizes, invariants checked; `yes` flood), `tst_term_text` (lines of text mapped back to cells
  with wide characters, marks and emoji; the search — case, Polish letters, wrapped matches, the
  limit; Clear keeping the prompt's row; URLs and paths as compilers, test runners, grep, git and
  Python print them, words that are none; resolving paths; a hostile 1000-column line).
* `tests/platform/tst_pty`: output, `stty size` before and after a resize, input through `cat`,
  the working directory, the environment, no inherited descriptors, exit codes and signals,
  programs that cannot start, terminate with a background job and with SIGHUP ignored, deletion
  while running, a 1 MB paste, a job in the foreground (job control), the foreground program's
  directory following a `cd` — every child reaped. Windows (ConPTY): the same through `pty_probe`
  (`tests/platform/pty_probe.cpp`, a console program that reports what it sees through the wide
  console API) and cmd.exe, the output read through the emulator as the screen ConPTY paints —
  Polish text both ways, the command line's quoting (spaces, quotes, trailing backslashes, `%`, `&`),
  cmd.exe's native arguments, the environment block, no inherited handle, a crash's NTSTATUS,
  terminate() of a child on the console and of one without a console, a program that holds the
  console's close up, a child without a console left running when the program ends by itself,
  deletion while running, a 200 KB paste and a flood of output.
* `tests/app/terminal/tst_terminal_shell`: `shellLaunch()` — shells by name, PowerShell's
  `-EncodedCommand` (Microsoft's example, Polish, characters beyond the BMP) and its exit line,
  cmd.exe's `/d /s /c`, `-lc` and `-i -l`.
* `tests/app/terminal/tst_terminal`: TerminalSession end to end (cat, the shell in its folder,
  sizes, titles, OSC 7, stop and restart, exit codes, busy with a job and with its command, marks
  while not shown, the current directory), tabs and splits (four at most, the direction, focus
  through every terminal, closing), the registry (keys, rekeying, renames, archiving leaving the
  busy terminal, deletion, quitting, the limits — never ending a running program —, layouts written,
  brought back after a restart with a command typed and not run, renamed, deleted, malformed),
  TerminalView in a
  window (keys, Ctrl+C, copy, the terminal's Ctrl+Shift chords, the app's shortcuts left alone, the
  input method, selection by drag / double / triple click, wrapped lines, the scrollback with keys
  and wheel, mouse reporting, links under Ctrl and Ctrl+click, the find bar's matches through new
  output, Clear, a resize reflowing the text, the context menu's request, the chat's block, painting
  at 0×0, 1×1 and other odd sizes, colours in both palettes, every ANSI colour readable on the
  background — `ansiColorsReadable` —, layout, a `yes` flood's paint count).
  Windows: the user's shell (PowerShell or cmd.exe) in its folder, commands through it with their
  exit codes (a native program's, a missing command's), a tab's label over the console's title, stop
  and restart.
* `tests/app/terminal/tst_terminal_atrament` (where Atrament is built): `TerminalScreen` on
  Atrament's test platform — the pixels of ANSI, 256 and true colour backgrounds, inverse video, the
  selection and the find bar's matches over them, the cursor's shapes and states (filled, outlined,
  blinking off, the program ended, bar, underline), the preedit, glyphs of "M", "ż", bold, an emoji
  over two cells and "e" with a combining accent each inside its cell, the glyph cache kept between
  frames and emptied for another size, a 200 × 60 screen's primitives (and both renderers' times) —,
  the grid's metrics from Atrament's fonts (whole and half pixels, an unknown family, the faces), and
  `TerminalView` with `atrament: true` in an offscreen window: nothing without an App, its item over
  the view and its size, none of the accessibility tree's, the pixels through the scene graph, a drag selecting as before, back to
  QPainter and on again.
* `tst_qml_compiled`: the panel's QML is compiled to C++ in full.
* Remote PTY terminal (Rust + Tauri + Web + Desktop E2E):
  * `rust/crates/brulion-cli-serve/tests/acp_host.rs` (`remote_pty_terminals_scope_reconnect_and_cleanup`): open/input/resize/output/delete lifecycle, `start`/`steer`/`see` scope enforcement, cross-device isolation, reconnect polling, and idle/unpair eviction.
  * `rust/crates/brulion-cli/tests/commands_serve.rs` (`acp_serve_live_remote_pty_terminal_round_trip`): real `brulion-cli acp serve --projects` process with live OS PTY, Polish UTF-8 round-trip, resize, and `DELETE` cleanup.
  * `src-tauri/src/remote_threads.rs` (`remote_terminal_*`): Tauri `RemoteTerminalRuntime` loopback HTTP integration tests covering streaming, FIFO UTF-8 input, resize, transient drop reconnect, host-restart disconnect, exit/scope errors, and `close_all` cleanup, plus `documented_events_and_commands_match_the_code`.
  * `web/src/views/RemoteThreadCanvasTerminal.test.tsx`: `RemoteThreadCanvas` live terminal UI (opening, ANSI & Polish UTF-8 output, FIFO keystroke order, mobile quick-keys & command bar, `ResizeObserver` resize, stop/reconnect, thread-switch and mid-open unmount cleanup, unsupported host errors).
  * `tests/desktop/remote-terminal.test.mjs`: desktop app E2E driving `RemoteThreadCanvas` against a real `brulion-cli acp serve` PTY (live Polish command execution, stop/reconnect, transient drop recovery, and guaranteed host `DELETE` on leave).
