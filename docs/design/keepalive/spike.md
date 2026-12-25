# Keeping programs running: the spike

2026-12-25. The checks of design.md, section 9, that need no privacy prompt, no system setting and no installed app
replaced. Everything was done with throwaway programs outside the repository: a small holder in C (a pty of its own between the
program and the terminal, both ways copied and parsed), a terminal that times it, and `libghostty-vt` as our build makes it.
Overterm itself, its files and the agents' accounts weren't touched. macOS 27.3, Apple silicon.

## Verdict

**No go yet, and nothing found that rules (c) out.** Checks 2, 3 and 4 meet the go rule; 5 and 6 pass for what could be
tried; 7 fails as designed and has a simple way round. The rule also asks for check 1 (privacy grants), which only a
person can do: it is the one that can still stop (c). Until it is done, stop at (a) and (b).

| # | Check | Result |
|---|---|---|
| 1 | Privacy grants after the app quits | **Not done**: steps below |
| 2 | The formatter's output rebuilds the screen | **Passes** for vim, htop, top, less, Claude Code. Codex not tried |
| 3 | The primary screen under the alternate | **Passes** |
| 4 | Speed through two ptys and a second parser | **Passes**: 1.2 to 1.7 times the time, 0.03 ms more a key |
| 5 | Shell integration and `login` through the client | **Passes** for zsh. fish and Homebrew's bash not tried |
| 6 | Agents finding the bridge again | **Passes** for Claude Code after 10 minutes. The other agents not tried |
| 7 | `NWListener` beside a bound, silent socket | **Fails**: the design's 6.5 has to change, see below |
| 8 | Survival for hours | **Not done**: steps below |
| 9 | Memory per holder | Not measured as a process; the saved state is 0.5 MB with 10 MB of scrollback |

## 2 and 3: the screen

Each program's output was recorded at 120 x 40 and fed to one terminal. Its state was printed by the VT formatter and fed to
a second one, and the two compared: cursor, pending wrap, which screen, scrollback rows, plain text, HTML (so colours and
styles) and the VT text again. Then the rest of the recording was fed to both, and they were compared once more.

- Programs: vim with a split, htop, top, less, Claude Code 2.1.357 (which draws on the alternate screen), and made-up
  recordings for scroll regions, modes, wide characters, emoji and a pending wrap. All the same, also when cut at 30, 50, 70 and 90 %
  of the recording, in the middle of an escape sequence too. That needs the unfinished bytes sent after the state
  (`terminal_continuation_alloc`).
- The primary screen under the alternate one came back in all nine combinations tried, also after leaving the alternate screen.
- With a full 10 MB of scrollback the state is 489 to 584 KB, made in 2 to 3.2 ms and replayed in 1.3 to 6.2 ms.

Not covered: Codex, opencode, images (Kitty graphics), prompt marks (OSC 133) in the rebuilt scrollback, and the app's own renderer: both sides
were `libghostty-vt`. Without the prompt marks a reattached pane's command blocks would come only from the app's saved ledger.

## 4: speed

Runs of 200 MB, direct and held in turns; the best of four each. The outer terminal parses with
`libghostty-vt`, as the app's surface would.

| | direct | held | ratio |
|---|---|---|---|
| 200 MB, coloured and mixed | 3.50 s | 4.29 s | 1.23 |
| 200 MB, plain | 1.27 s | 2.14 s | 1.68 |
| `yes`, 5 s | 48.1 MB/s | 52.8 MB/s | 1.10 |
| key to echo, median | 0.019 to 0.027 ms | 0.044 to 0.060 ms | +0.03 ms |
| key to echo, 95th percentile | 0.038 to 0.059 ms | 0.088 to 0.095 ms | +0.04 ms |

Within the rule (twice the time, 2 ms a key). The Mac wasn't idle: one held run of the four took 12 s beside 5.1 s
direct, when other work started, and an earlier round under a load average of 36 gave ratios from 0.9 to 1.8.

## 5: shell integration and login

zsh with Ghostty's integration, typed the same commands directly and through the holder, with and without
`/usr/bin/login -flpq`: the same 5 prompt marks, 5 command starts, exit codes 0, 0, 1, 0, 7 folder reports and 10 titles.
`logname` answers inside `login` through the holder. macOS's own bash 3.2 loads no integration either way.

Not covered: fish and Homebrew's bash (not installed here), and the shell's own exit status reaching the app: the throwaway client doesn't carry
it. The real one has to, or a pane can't tell `exit` from a failure.

## 6: agents and the bridge

Claude Code 2.1.357 against a local stand-in for its API and a small MCP server (no account, no real server):

| | What the tool call answered |
|---|---|
| bridge up | the tool's answer |
| bridge stopped | at once: "ECONNREFUSED: Unable to connect" |
| back on the same port and token after 1 s, and after 600 s | the tool's answer, with no new session |
| 35 s later | the tool's answer |

So Claude Code needs nothing said to it, as long as port and token stay. Codex, opencode, pi and Gemini CLI: **unverified**.

## 7: the port while the app is gone

The design's idea was that each holder keeps the bridge's port bound but not listening. It doesn't work:

- With that socket there, `NWListener` fails with `EADDRINUSE`, with `allowLocalEndpointReuse` on or off, and with
  `SO_REUSEADDR` and `SO_REUSEPORT` on the holder's socket. Binding under a live `NWListener` is refused too.
- A client that connects to such a port isn't refused: it **times out**. Agents' hooks and tool calls would hang instead of failing fast.
- Once the holder's socket is closed, `NWListener` gets the port at once.

What to do instead, simplest first:

1. Hold nothing; ask for the same port at the next launch. If another process has it, revoke the held tokens and say
   "Overterm's tools need a new tab". Calls meanwhile fail at once, which check 6 shows is harmless. The risk is
   the one 6.5 names: another process could listen there and be sent a token by a hook.
2. To close that: have one holder *listen* and answer every connection with a close, and pass that listening descriptor to the app over
   its socket. The app then accepts on it through SwiftNIO, not `NWListener`. This is more code in the bridge; **not tried**.

## For a person: check 1, privacy grants

About 15 minutes. It asks for two real permissions, for an app called GrantProbe that you delete at the end.

1. In an empty folder, save the program at the end of this page as `main.swift`, then:

   ```
   swiftc main.swift -o GrantProbe
   mkdir -p GrantProbe.app/Contents/MacOS && mv GrantProbe GrantProbe.app/Contents/MacOS/
   cat > GrantProbe.app/Contents/Info.plist <<'EOF'
   <?xml version="1.0" encoding="UTF-8"?>
   <!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
   <plist version="1.0"><dict>
   <key>CFBundleIdentifier</key><string>test.overterm.grantprobe</string>
   <key>CFBundleExecutable</key><string>GrantProbe</string>
   <key>CFBundlePackageType</key><string>APPL</string>
   <key>NSMicrophoneUsageDescription</key><string>A test.</string>
   <key>NSDocumentsFolderUsageDescription</key><string>A test.</string>
   </dict></plist>
   EOF
   codesign --force --sign "$SIGN_IDENTITY" GrantProbe.app   # the identity `make install` uses
   mv GrantProbe.app /Applications/
   ```

2. `open /Applications/GrantProbe.app`, and allow both questions. In another window: `tail -f ~/grantprobe.log`. A `child`
   line comes every 5 s. Note `responsible`, `documents` and `microphone`.
3. Quit GrantProbe from the Dock. Watch for 30 s: does the child still say `documents yes` and `microphone yes`? Does macOS
   ask anything? What is `responsible` now?
4. Open GrantProbe again, and compare the **first** child (its pid) with the new one.
5. Quit it. Make it another build by the same identity, as an update is:
   `plutil -insert CFBundleVersion -string 2 /Applications/GrantProbe.app/Contents/Info.plist`, then
   `codesign --force --sign "$SIGN_IDENTITY" /Applications/GrantProbe.app`. Open it and look at the first child again.
6. Do 1 to 5 once more with `--sign -` (ad hoc), which is what a build without an identity gets. First run
   `tccutil reset All test.overterm.grantprobe`, so that it asks again.
7. Clean up: quit it, `kill` the child pids the log names, `tccutil reset All test.overterm.grantprobe`, and move
   `/Applications/GrantProbe.app` and `~/grantprobe.log` to the Trash.

**Go** needs: signed, after step 4 at least, the first child reads Documents. If it also does in step 3, held panes lose nothing.
If it is refused even after step 4, (c) can only hold panes that need no grant, which isn't worth building.

`microphone` is the status macOS reports to the child, not a recording: enough to see a grant lost.

## For a person: check 8, survival

With the same app after step 2, an `ok` when the log goes on with the **same child pid**:

1. Quit from the Dock. 2. Force Quit (⌥⌘⎋). 3. `kill -SEGV <the app's pid>`, a crash. 4. Replace the app in the
Finder: drag a copy over it while only the child runs. Note whether the Finder refuses. 5. Close the lid for ten minutes. 6. Leave it
overnight, then check that no gap in the log is longer than the sleep. 7. Log out and in: the child is expected to be **gone**.

If 1 to 6 hold, no LaunchAgent is needed.

## If it is a go

Do these before the first stage of (c): Codex's screen (check 2) and its bridge (check 6), fish (check 5), one holder's memory and forty's (check 9),
and choose between the two ways of check 7.

## The program for checks 1 and 8

```swift
import AVFoundation
import AppKit

let log = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("grantprobe.log")
func say(_ who: String) {
    typealias Responsible = @convention(c) (pid_t) -> pid_t
    let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "responsibility_get_pid_responsible_for_pid")
    let owner = symbol.map { unsafeBitCast($0, to: Responsible.self)(getpid()) } ?? -1
    let documents = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Documents").path
    let listed = (try? FileManager.default.contentsOfDirectory(atPath: documents)).map { "yes (\($0.count))" } ?? "REFUSED"
    let microphone = AVCaptureDevice.authorizationStatus(for: .audio) == .authorized ? "yes" : "NO"
    let line = "\(Date()) \(who) pid \(getpid()) parent \(getppid()) responsible \(owner) documents \(listed) microphone \(microphone)\n"
    if let file = fopen(log.path, "a") { fputs(line, file); fclose(file) }
}
if CommandLine.arguments.contains("hold") {
    while true { say("child"); sleep(5) }
}
AVCaptureDevice.requestAccess(for: .audio) { _ in
    say("app")
    var attributes: posix_spawnattr_t?
    posix_spawnattr_init(&attributes)
    posix_spawnattr_setflags(&attributes, Int16(POSIX_SPAWN_SETSID))
    var pid: pid_t = 0
    let path = Bundle.main.executablePath!
    var words: [UnsafeMutablePointer<CChar>?] = [strdup(path), strdup("hold"), nil]
    posix_spawn(&pid, path, nil, &attributes, &words, environ)
}
NSApplication.shared.setActivationPolicy(.regular)
NSApplication.shared.run()
```

It compiles here; it has **not been run**.
