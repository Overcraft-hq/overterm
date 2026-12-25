import AppKit
import Combine
import SwiftUI

/// The app's one armed quit — Quit When Agents Finish — and what it knows
/// (`QuitWhenDone`, pure). Armed by the app delegate once everything a quit
/// asks first was answered; looks at the agents every half second while
/// armed, and not at all otherwise; when nothing has worked or asked for
/// `QuitWhenDone.settle` it hands over to `finish`, which asks the app to
/// quit. Whatever stops that quit puts the wait away.
///
/// Memory only: a crash or a log-out forgets it.
@MainActor
package final class QuitWait: ObservableObject {
    package static let shared = QuitWait()

    @Published package private(set) var state: QuitWhenDone.State?
    @Published package private(set) var facts = QuitWhenDone.Facts()
    package private(set) var purpose: QuitWhenDone.Purpose = .quit
    /// When it was armed.
    package private(set) var since: Date?
    /// What the quit asked before it was armed, answered.
    package private(set) var answered = QuitWhenDone.Answered()
    /// While `finish` runs: the quit now asked for is the wait's own.
    package private(set) var isEnding = false

    /// The agents as they are now, over every window (the shell's).
    package var read: () -> QuitWhenDone.Facts = { .init() }
    /// Ends the wait: the app quits, or relaunches. A scenario records it.
    package var finish: (QuitWhenDone.Purpose) -> Void = { _ in }
    /// A tab brought forward, whichever window has it.
    package var select: (UUID) -> Void = { _ in }
    /// The person's own Quit Now, Relaunch and Quit When Agents Finish.
    package var quitNow: (QuitWhenDone.Purpose) -> Void = { _ in }
    package var quitWhenDone: (QuitWhenDone.Purpose) -> Void = { _ in }
    /// Armed or put away, after `state` says so.
    package var onChange: () -> Void = {}
    /// Monotonic, stopped while the Mac sleeps: a wake is no quiet time.
    package var clock: () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }

    /// An app-modal question is open: the end waits for its answer.
    package var isBlocked: () -> Bool = { (NSApp as NSApplication?)?.modalWindow != nil }

    private var quietSince: TimeInterval?
    private var timer: Timer?

    package init() {}

    package var isArmed: Bool { state != nil }
    package var now: TimeInterval { clock() }

    package func arm(_ purpose: QuitWhenDone.Purpose, answered: QuitWhenDone.Answered = .init()) {
        self.purpose = purpose
        self.answered = answered
        since = Date()
        quietSince = nil
        look()
        timer?.invalidate()
        let timer = Timer(timeInterval: 0.5, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        timer.tolerance = 0.1
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
        onChange()
    }

    package func cancel() {
        guard isArmed else { return }
        timer?.invalidate()
        timer = nil
        state = nil
        since = nil
        quietSince = nil
        onChange()
    }

    /// One look: the state said again, and the end when it is due.
    package func tick() {
        guard isArmed, !isEnding, !isBlocked() else { return }
        look()
        guard state == .go else { return }
        isEnding = true
        finish(purpose)
        // Still here: something new was asked, and the person kept the app.
        isEnding = false
        cancel()
    }

    private func look() {
        let read = read()
        if read != facts { facts = read }
        if read.isQuiet { quietSince = quietSince ?? now } else { quietSince = nil }
        let next = QuitWhenDone.state(read, quietSince: quietSince, now: now)
        // Settling is said again each time: its seconds count down.
        if next != state || next.isSettling { state = next }
    }
}

extension QuitWhenDone.State {
    package var isSettling: Bool {
        if case .settling = self { return true }
        return false
    }
}

/// "Quits when 2 agents finish" in the strip while a quit waits, and the
/// list behind it: who works, who asks, who isn't waited for.
package struct QuitWaitChip: View {
    @ObservedObject package var wait: QuitWait
    @ObservedObject package var theme: ChromeTheme
    @State private var showing = false

    package init(wait: QuitWait = .shared, theme: ChromeTheme) {
        self.wait = wait
        self.theme = theme
    }

    package var body: some View {
        if let state = wait.state {
            HStack(spacing: 6) {
                Button {
                    showing.toggle()
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: held(state) ? "exclamationmark.circle.fill" : "hourglass").font(.system(size: ChromeMetrics.text(11)))
                        Text(verbatim: QuitWhenDone.chip(state, purpose: wait.purpose, now: wait.now))
                            .font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .frame(maxWidth: 280)
                            .fixedSize(horizontal: true, vertical: false)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("strip.quitWait")
                .help("Overterm waits for its agents — who, Quit Now and Cancel")
                if state.isSettling {
                    Button("Cancel") { wait.cancel() }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(12)))
                        .underline()
                        .accessibilityIdentifier("strip.quitWait.cancel")
                }
            }
            .foregroundStyle(held(state) ? theme.orangeText : theme.text)
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(28))
            .background(Capsule().fill(held(state) ? theme.attnBg : theme.selected))
            .padding(.trailing, 6)
            .popover(isPresented: $showing, arrowEdge: .bottom) {
                QuitWaitList(wait: wait, theme: theme) { showing = false }
            }
        }
    }

    private func held(_ state: QuitWhenDone.State) -> Bool {
        if case .held = state { return true }
        return false
    }
}

/// The chip's list: each agent selects its tab.
package struct QuitWaitList: View {
    @ObservedObject package var wait: QuitWait
    @ObservedObject package var theme: ChromeTheme
    package let close: () -> Void

    package init(wait: QuitWait, theme: ChromeTheme, close: @escaping () -> Void) {
        self.wait = wait
        self.theme = theme
        self.close = close
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(verbatim: title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
                .padding(.horizontal, 8).padding(.vertical, 4)
            ForEach(wait.facts.turns) { row($0, "working") }
            ForEach(wait.facts.asking) { row($0, "needs you") }
            ForEach(wait.facts.silent) { row($0, "not waited for") }
            if wait.facts.isQuiet {
                Text("No agent is working.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                    .padding(.horizontal, 8).padding(.vertical, 6)
            }
            Divider().padding(.horizontal, 8).padding(.vertical, 6)
            HStack(spacing: 8) {
                Spacer()
                Button("Cancel") {
                    close()
                    wait.cancel()
                }
                Button(wait.purpose == .quit ? "Quit Now…" : "Relaunch Now…") {
                    close()
                    wait.quitNow(wait.purpose)
                }
            }
            .controlSize(.small)
            .padding(.horizontal, 8).padding(.bottom, 6)
        }
        .padding(6)
        .frame(width: 320)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    private var title: String {
        let since = wait.since.map { " — since \($0.formatted(date: .omitted, time: .shortened))" } ?? ""
        return (wait.purpose == .quit ? "Quits when these finish" : "Relaunches when these finish") + since
    }

    private func row(_ agent: QuitWhenDone.Agent, _ word: String) -> some View {
        Button {
            close()
            wait.select(agent.id)
        } label: {
            HStack(spacing: 8) {
                Text(verbatim: agent.said).font(.system(size: ChromeMetrics.text(13))).foregroundStyle(theme.text).lineLimit(1)
                Spacer(minLength: 8)
                Text(verbatim: word).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(word == "needs you" ? theme.orangeText : theme.text2)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(32))
    }
}
