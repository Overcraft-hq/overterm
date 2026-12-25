import AppKit
import SwiftUI
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermSettingsPage

/// What applying a search costs the Settings page: the page hosted in an
/// offscreen window, each query set and the window laid out and drawn.
/// Only with `OVERTERM_PERF=1` — a timing, not a check of behaviour.
@MainActor
final class SettingsSearchPerfTests: XCTestCase {
    func testApplyingASearchKeepsUp() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["OVERTERM_PERF"] == "1", "OVERTERM_PERF=1 times the Settings search")
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("settings-perf-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        let settings = Settings(url: dir.appendingPathComponent("settings.json"), watch: false)
        let keybindings = Keybindings(url: dir.appendingPathComponent("keybindings.json"), ghosttyDefault: { _ in nil }, watch: false)
        let theme = ChromeTheme(
            background: NSColor(srgbRed: 0.086, green: 0.090, blue: 0.102, alpha: 1),
            foreground: NSColor(srgbRed: 0.922, green: 0.922, blue: 0.941, alpha: 1))
        let model = SettingsPageModel()
        // `OVERTERM_PERF_SECTION=themes`: the section under the search's list.
        if let name = ProcessInfo.processInfo.environment["OVERTERM_PERF_SECTION"], let section = SettingsSection(rawValue: name) { model.section = section }
        // As the window holds it.
        let host = SettingsPageView.hostingView(model: model, settings: settings, keybindings: keybindings, theme: theme)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 1200, height: 800), styleMask: [.titled, .resizable], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = host
        defer { window.close() }

        // The main thread's own time, and the instructions it ran: other
        // work on the Mac (a build) slows the one, never the other.
        typealias SelfCounts = @convention(c) (Int32, UnsafeMutableRawPointer, Int) -> Int32
        let selfCounts = dlsym(dlopen(nil, RTLD_NOW), "thread_selfcounts").map { unsafeBitCast($0, to: SelfCounts.self) }
        func instructions() -> UInt64 {
            var counts: (UInt64, UInt64) = (0, 0)
            guard let selfCounts, withUnsafeMutableBytes(of: &counts, { selfCounts(1, $0.baseAddress!, 16) }) == 0 else { return 0 }
            return counts.0
        }
        var counted: [String: [Double]] = [:]
        func apply(_ query: String, as key: String = "") -> Double {
            let start = clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID)
            let ran = instructions()
            model.search = query
            host.layoutSubtreeIfNeeded()
            host.displayIfNeeded()
            counted[key, default: []].append(Double(instructions() - ran) / 1_000_000)
            return Double(clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) - start) / 1_000_000
        }
        _ = apply("")
        // `OVERTERM_PERF_QUERIES="a|ap"` times those alone, for a profile.
        let queries = ProcessInfo.processInfo.environment["OVERTERM_PERF_QUERIES"].map { $0.components(separatedBy: "|") } ?? ["a", "ap", "app", "", "font", "agent", "a", ""]
        let rounds = Int(ProcessInfo.processInfo.environment["OVERTERM_PERF_ROUNDS"] ?? "") ?? 3
        var times: [String: [Double]] = [:]
        for _ in 0..<rounds {
            for (i, query) in queries.enumerated() { times["\(i):\(query)", default: []].append(apply(query, as: "\(i):\(query)")) }
        }
        for (i, query) in queries.enumerated() {
            let sorted = (times["\(i):\(query)"] ?? []).sorted()
            let ran = (counted["\(i):\(query)"] ?? []).sorted()
            print(
                String(
                    format: "settings search %-8@ min %6.1f  median %6.1f  max %6.1f ms (main thread CPU), median %7.1f M instructions",
                    "“\(query)”" as NSString, sorted.first ?? 0, sorted[sorted.count / 2], sorted.last ?? 0, ran.isEmpty ? 0 : ran[ran.count / 2]))
        }
        // Generous: the stutter back (a second for "a") fails, a busy machine doesn't.
        let worst = times.values.flatMap { $0 }.max() ?? 0
        XCTAssertLessThan(worst, 500, "applying a query took \(worst) ms")
    }
}
