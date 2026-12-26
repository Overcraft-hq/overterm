// What today's app makes of a recording: Ghostty's whole surface, from the
// GhosttyKit the app is built with, plays each one and says what it has on its
// screen. `tests/recordings.rs` compares the library with that. For a Mac, by
// hand, when Ghostty's pin moves (docs/rust.md, Recordings):
//
//     surface <recording>.rec…      writes <recording>.surface beside each
//
// It opens no window, reads nobody's configuration and never has the keyboard.

import AppKit
import GhosttyKit

// Both sizes a recording is looked at in, columns and rows: as it was made,
// and after the terminal became another.
let sizes = [(80, 24), (57, 18)]

/// Asked after the recording. The last is of a mode there isn't, which ends the
/// answers. The same is in `tests/recordings.rs`.
let questions =
    "\u{1b}[6n\u{1b}[?6n\u{1b}P$qm\u{1b}\\\u{1b}P$q q\u{1b}\\\u{1b}P$qr\u{1b}\\\u{1b}[?u"
    + [1, 5, 6, 7, 9, 12, 25, 45, 47, 66, 69, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1015, 1016, 1035, 1036, 1039,
        1045, 1047, 1048, 1049, 2004, 2026, 2027, 2031, 2048]
    .map { "\u{1b}[?\($0)$p" }.joined()
    + "\u{1b}[4$p\u{1b}[20$p\u{1b}[18t\u{1b}[c\u{1b}[?9999$p"

// MARK: - The program in the surface

/// Writes the recording as it is, asks, and leaves the answers in a file. Then
/// asks again whenever it is told to by one.
func play(_ recording: String, _ answers: String) -> Never {
    var raw = termios()
    tcgetattr(0, &raw)
    cfmakeraw(&raw)
    tcsetattr(0, TCSANOW, &raw)
    func write(_ data: Data) {
        FileHandle.standardOutput.write(data)
    }
    func ask(_ file: String) {
        write(Data(questions.utf8))
        var said = Data()
        while said.range(of: Data("\u{1b}[?9999;0$y".utf8)) == nil {
            let more = FileHandle.standardInput.availableData
            if more.isEmpty { break }
            said.append(more)
        }
        try! said.write(to: URL(fileURLWithPath: file), options: .atomic)
    }
    // What login(1) said before is gone with a reset.
    write(Data("\u{1b}c".utf8))
    write(try! Data(contentsOf: URL(fileURLWithPath: recording)))
    ask(answers + ".0")
    while !FileManager.default.fileExists(atPath: answers + ".again") { usleep(20_000) }
    ask(answers + ".1")
    while true { sleep(60) }
}

// MARK: - The surface

nonisolated(unsafe) var app: ghostty_app_t?
nonisolated(unsafe) var copied: String?
nonisolated(unsafe) var total: UInt64 = 0

nonisolated(unsafe) var shown: ghostty_surface_t?

func pump(until done: () -> Bool) {
    let begun = Date()
    while !done() {
        guard Date().timeIntervalSince(begun) < 20 else {
            if let text = shown.map({ screen($0, "plain") }) { FileHandle.standardError.write(text) }
            fatalError("nothing came")
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
        ghostty_app_tick(app)
    }
}

func fit(_ surface: ghostty_surface_t, _ size: (Int, Int)) {
    ghostty_surface_set_size(surface, 1000, 1000)
    let cell = ghostty_surface_size(surface)
    ghostty_surface_set_size(surface, UInt32(size.0) * cell.cell_width_px, UInt32(size.1) * cell.cell_height_px)
    let now = ghostty_surface_size(surface)
    precondition((Int(now.columns), Int(now.rows)) == size, "\(now)")
}

/// The whole of the present screen, as `write_screen_file` gives it.
func screen(_ surface: ghostty_surface_t, _ format: String) -> Data {
    copied = nil
    shown = nil
    let action = "write_screen_file:copy,\(format)"
    precondition(ghostty_surface_binding_action(surface, action, UInt(action.utf8.count)))
    pump { copied != nil }
    shown = surface
    return try! Data(contentsOf: URL(fileURLWithPath: copied!))
}

func section(_ name: String, _ data: Data) -> Data {
    Data("== \(name) \(data.count)\n".utf8) + data + Data("\n".utf8)
}

func record(_ recording: String, in folder: URL) {
    let answers = folder.appendingPathComponent("answers").path
    let view = NSView(frame: NSRect(x: 0, y: 0, width: 1000, height: 1000))
    var config = ghostty_surface_config_new()
    config.platform_tag = GHOSTTY_PLATFORM_MACOS
    config.platform = ghostty_platform_u(macos: .init(nsview: Unmanaged.passUnretained(view).toOpaque()))
    config.scale_factor = 1
    let program = URL(fileURLWithPath: CommandLine.arguments[0]).standardizedFileURL.path
    let command = "\(program) --play \(recording) \(answers)"
    // The program waits for its terminal to be of the right size.
    let surface: ghostty_surface_t = command.withCString { command in
        folder.path.withCString { directory in
            config.command = command
            config.working_directory = directory
            return ghostty_surface_new(app, &config)!
        }
    }
    shown = surface
    fit(surface, sizes[0])
    try! Data().write(to: folder.appendingPathComponent("go"))
    var out = Data()
    for (index, size) in sizes.enumerated() {
        if index > 0 {
            fit(surface, size)
            // Its thread has the size a moment later.
            pump(until: { waited(0.3) })
            try! Data().write(to: URL(fileURLWithPath: answers + ".again"))
        }
        let file = answers + ".\(index)"
        pump { FileManager.default.fileExists(atPath: file) }
        pump(until: { waited(0.2) })
        out += Data("== size \(size.0)x\(size.1) total \(total)\n".utf8)
        out += section("answers", try! Data(contentsOf: URL(fileURLWithPath: file)))
        out += section("plain", screen(surface, "plain"))
        out += section("vt", screen(surface, "vt"))
    }
    shown = nil
    ghostty_surface_free(surface)
    let beside = recording.replacingOccurrences(of: ".rec", with: ".surface")
    try! out.write(to: URL(fileURLWithPath: beside))
    print(beside)
}

nonisolated(unsafe) var since: Date?
func waited(_ seconds: Double) -> Bool {
    let begun = since ?? Date()
    since = begun
    guard Date().timeIntervalSince(begun) >= seconds else { return false }
    since = nil
    return true
}

let arguments = CommandLine.arguments
if arguments.count > 2, arguments[1] == "--play" {
    while !FileManager.default.fileExists(atPath: "go") { usleep(10_000) }
    play(arguments[2], arguments[3])
}

// A home of its own, before the library looks for one.
let home = FileManager.default.temporaryDirectory.appendingPathComponent("surface-\(getpid())")
try! FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
for name in ["HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "TMPDIR"] {
    setenv(name, home.path + "/", 1)
}
for name in ["GHOSTTY_RESOURCES_DIR", "GHOSTTY_BIN_DIR"] { unsetenv(name) }
NSApplication.shared.setActivationPolicy(.prohibited)
var words: [UnsafeMutablePointer<CChar>?] = [strdup(arguments[0]), nil]
precondition(ghostty_init(1, &words) == GHOSTTY_SUCCESS)

let settings = home.appendingPathComponent("settings")
try! "window-padding-x = 0\nwindow-padding-y = 0\nshell-integration = none\n"
    .write(to: settings, atomically: true, encoding: .utf8)
let config = ghostty_config_new()
ghostty_config_load_file(config, settings.path)
ghostty_config_finalize(config)
precondition(ghostty_config_diagnostics_count(config) == 0)

var runtime = ghostty_runtime_config_s(
    userdata: nil,
    supports_selection_clipboard: false,
    wakeup_cb: { _ in },
    action_cb: { _, _, action in
        if action.tag == GHOSTTY_ACTION_SCROLLBAR { total = action.action.scrollbar.total }
        return true
    },
    read_clipboard_cb: { _, _, _, _, _, _ in GHOSTTY_CLIPBOARD_READ_UNSUPPORTED },
    confirm_read_clipboard_cb: { _, _, _, _ in },
    write_clipboard_cb: { _, _, content, count, _ in
        guard let content, count > 0, let data = content[0].data else { return }
        copied = String(decoding: UnsafeRawBufferPointer(start: data, count: content[0].len), as: UTF8.self)
    },
    close_surface_cb: { _, _ in }
)
app = ghostty_app_new(&runtime, config)
for (index, recording) in arguments.dropFirst().enumerated() {
    let folder = home.appendingPathComponent("\(index)")
    try! FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    total = 0
    record(URL(fileURLWithPath: recording).standardizedFileURL.path, in: folder)
}
try? FileManager.default.removeItem(at: home)
