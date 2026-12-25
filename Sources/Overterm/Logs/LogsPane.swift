import AppKit
import SwiftUI

/// What the log shows: a word in it, how bad a line must be, and — for
/// merged logs (a compose project's) — whose. Pure.
package struct LogFilter: Equatable {
    package enum Level: String, CaseIterable, Identifiable {
        case all, warnings, errors

        package var id: String { rawValue }
        package var title: String {
            switch self {
            case .all: "All levels"
            case .warnings: "Warnings+"
            case .errors: "Errors"
            }
        }
    }

    package var text = ""
    package var level = Level.all
    /// One source's lines (a service's); nil, every one's.
    package var source: String?
    /// The text is a regular expression (case aside).
    package var regex = false
    /// The text marks the lines it matches rather than picking them out.
    package var highlight = false

    package init(text: String = "", level: Level = Level.all, source: String? = nil, regex: Bool = false, highlight: Bool = false) {
        self.text = text
        self.level = level
        self.source = source
        self.regex = regex
        self.highlight = highlight
    }

    /// Whether the text picks lines: it marks them instead, highlighting.
    package var picksByText: Bool { !text.isEmpty && !highlight }
    package var isEmpty: Bool { !picksByText && level == .all && source == nil }

    /// The text as a regular expression: itself, or escaped. Nil when
    /// there's none, or it isn't one (`problem` says).
    package var expression: NSRegularExpression? {
        guard !text.isEmpty else { return nil }
        return try? NSRegularExpression(pattern: regex ? text : NSRegularExpression.escapedPattern(for: text), options: [.caseInsensitive])
    }

    /// What is wrong with the text: a regular expression that isn't one.
    package var problem: String? { regex && !text.isEmpty && expression == nil ? "Not a regular expression" : nil }

    package func matches(_ line: LogLine) -> Bool { matcher().matches(line) }

    /// The filter, its expression made once: a log's thousands of lines go through it.
    package func matcher() -> Matcher { Matcher(filter: self, expression: regex && picksByText ? expression : nil) }

    package struct Matcher {
        package let filter: LogFilter
        package let expression: NSRegularExpression?

        package func matches(_ line: LogLine) -> Bool {
            if let source = filter.source, line.source != source { return false }
            switch filter.level {
            case .all: break
            // A line nobody levelled isn't taken for a warning, but stderr's
            // unlevelled lines are kept: that is where most errors go.
            case .warnings: guard (line.level ?? (line.stream == .stderr ? .warning : .info)) >= .warning else { return false }
            case .errors: guard (line.level ?? .info) >= .error else { return false }
            }
            guard filter.picksByText else { return true }
            if filter.regex {
                // Not a regular expression: nothing is picked out by it (the pane says why).
                guard let expression else { return true }
                func found(_ text: String) -> Bool { expression.firstMatch(in: text, range: NSRange(location: 0, length: (text as NSString).length)) != nil }
                return found(line.message) || line.fields.contains { found($0.1) }
            }
            let text = filter.text
            return line.message.localizedCaseInsensitiveContains(text) || line.fields.contains { $0.1.localizedCaseInsensitiveContains(text) }
        }
    }
}

/// How a log is shown, besides its filter: kept per window by a page that
/// keeps them (Kubernetes'), else the pane's own.
package struct LogViewOptions: Equatable {
    package var wrap = true
    package var timestamps = true
    package var newestFirst = false
    package var regex = false
    package var highlight = false

    package init(wrap: Bool = true, timestamps: Bool = true, newestFirst: Bool = false, regex: Bool = false, highlight: Bool = false) {
        self.wrap = wrap
        self.timestamps = timestamps
        self.newestFirst = newestFirst
        self.regex = regex
        self.highlight = highlight
    }
}

/// A feed's lines a filter picks: each looked at once, as it comes, not all
/// of them again whenever some do.
@MainActor
package final class LogPicked {
    private var filter: LogFilter?
    private var verdicts: [Int: Bool] = [:]

    package init() {}

    package func lines(of feed: LogFeed, _ filter: LogFilter, _ matcher: LogFilter.Matcher) -> ([LogLine], [Int]) {
        if filter != self.filter {
            self.filter = filter
            verdicts = [:]
        }
        var lines: [LogLine] = []
        var ids: [Int] = []
        for (id, line) in zip(feed.ids, feed.lines) {
            let picks: Bool
            if let known = verdicts[id] {
                picks = known
            } else {
                picks = matcher.matches(line)
                verdicts[id] = picks
            }
            guard picks else { continue }
            lines.append(line)
            ids.append(id)
        }
        // The lines gone from the feed forgotten, now and then.
        if verdicts.count > 2 * max(feed.ids.count, 1000) {
            let there = Set(feed.ids)
            verdicts = verdicts.filter { there.contains($0.key) }
        }
        return (lines, ids)
    }
}

/// A Logs tab: followed, filtered, coloured by level — one source's (a
/// container's), or several merged (a compose project's services').
package struct LogsPane: View {
    @ObservedObject package var feed: LogFeed
    @ObservedObject package var theme: ChromeTheme
    /// Its accessibility identifiers' first word: `docker` makes
    /// `docker.logs.filter`, `docker.logs.service` and `docker.text`.
    package let identifier: String
    /// Types a command into a new terminal tab: the feed's
    /// `terminalCommand`, Follow Logs in a Tab.
    package let runInTerminal: (String) -> Void
    /// The merged feed's sources, for the picker; with `source`, the one
    /// shown (the project's session keeps it).
    package var sources: [String] = []
    package var source: Binding<String?>? = nil
    /// What a source is called in the picker: a service.
    package var noun = "service"
    /// Lines picked out of it, to an agent (`LogLinesTextView`).
    package var ask: ((String) -> Void)? = nil
    /// The options a page keeps for its window; nil, the pane's own.
    package var options: Binding<LogViewOptions>? = nil
    /// Save As…: the lines shown, as text. Nil: not offered.
    package var save: ((String) -> Void)? = nil
    /// Scrolled to the oldest line: older ones asked for. Nil: none to ask for.
    package var older: (() -> Void)? = nil
    /// What lines picked (or the one clicked) offer in the menu: a trace id's Open in Tempo.
    package var lineActions: ((String) -> [LogLineAction])? = nil
    /// What Stopped means, said on it.
    package var stoppedHelp = "Nothing runs: its log is followed again when it starts"
    /// Bumped by the page to give the filter field the keyboard (⌘F).
    package var focusFilter = 0
    /// Where its `file:line`s are looked for (FLOW-G9): ⌘-click one, or
    /// its line's menu, opens it in the editor. Nil: no link.
    package var links: LogLinkPlace? = nil
    @State private var filter = LogFilter()
    @FocusState private var filterFocused: Bool
    @State private var ownOptions = LogViewOptions()
    /// The Errors strip open (DOCK-N7), and the lines pinned above the log:
    /// this pane's, memory only.
    @State private var errorsOpen = false
    @State private var pins: [LogErrors.Pin] = []
    /// What the filter said of each line, kept while it is the same filter.
    @State private var picked = LogPicked()

    package init(
        feed: LogFeed, theme: ChromeTheme, identifier: String, runInTerminal: @escaping (String) -> Void, sources: [String] = [], source: Binding<String?>? = nil, noun: String = "service",
        ask: ((String) -> Void)? = nil, options: Binding<LogViewOptions>? = nil, save: ((String) -> Void)? = nil, older: (() -> Void)? = nil,
        stoppedHelp: String = "Nothing runs: its log is followed again when it starts", focusFilter: Int = 0, lineActions: ((String) -> [LogLineAction])? = nil,
        links: LogLinkPlace? = nil
    ) {
        self.lineActions = lineActions
        self.links = links
        self._feed = ObservedObject(wrappedValue: feed)
        self._theme = ObservedObject(wrappedValue: theme)
        self.identifier = identifier
        self.runInTerminal = runInTerminal
        self.sources = sources
        self.source = source
        self.noun = noun
        self.ask = ask
        self.options = options
        self.save = save
        self.older = older
        self.stoppedHelp = stoppedHelp
        self.focusFilter = focusFilter
    }

    private var view: Binding<LogViewOptions> { options ?? $ownOptions }

    /// The window's way to open a log's file at a line (FLOW-G9), and to
    /// say one wasn't found: set by the shell, the front window's.
    @MainActor package static var openFile: @MainActor (URL, Int?) -> Void = { _, _ in }
    @MainActor package static var notFound: @MainActor (String, String) -> Void = { _, _ in NSSound.beep() }

    /// The page's line actions with Pin, and each `file:line` the line names as
    /// Open — resolved when picked, never while the menu is drawn.
    private var actions: ((String) -> [LogLineAction])? {
        let base: ((String) -> [LogLineAction])? = withPin
        guard let links, !links.isEmpty else { return base }
        return { lines in
            let line = lines.split(separator: "\n", omittingEmptySubsequences: true).first.map(String.init) ?? lines
            let opens = LogFileLinks.tokens(in: line).map { token in
                LogLineAction(title: "Open \(token)") { Self.open(token, place: links) }
            }
            return opens + (base?(lines) ?? [])
        }
    }

    /// ⌘-click: the token under the pointer, if any, opened.
    private var openLink: ((String, Int) -> Bool)? {
        guard let links, !links.isEmpty else { return nil }
        return { line, offset in
            guard let token = LogFileLinks.token(at: offset, in: line) else { return false }
            Task { @MainActor in Self.open(token, place: links) }
            return true
        }
    }

    /// `token` found off the main thread — mapped, tried, walked down the
    /// checkout bounded — then opened in the editor, or said not found.
    @MainActor
    package static func open(_ token: String, place: LogLinkPlace) {
        Task { @MainActor in
            let found = await Task.detached(priority: .userInitiated) { LogFileLinks.resolve(token, place: place) }.value
            if let found { return openFile(found.url, found.line) }
            notFound(token, place.checkout.map { ($0 as NSString).lastPathComponent } ?? "the container's folders")
        }
    }

    /// The field's and the level's filter, narrowed to the source picked,
    /// as a regular expression or marking matches as the options say.
    private var effective: LogFilter {
        var filter = filter
        filter.source = source?.wrappedValue
        filter.regex = view.wrappedValue.regex
        filter.highlight = view.wrappedValue.highlight
        return filter
    }

    package var body: some View {
        VStack(spacing: 0) {
            toolbar
            Rectangle().fill(theme.border).frame(height: 1)
            if errorsOpen { errorsStrip }
            if !pins.isEmpty { pinned }
            let filter = effective
            let options = view.wrappedValue
            let matcher = filter.matcher()
            let (shown, ids) = filter.isEmpty ? (feed.lines, feed.ids) : picked.lines(of: feed, filter, matcher)
            if let note = Self.note(lines: feed.lines.count, shown: shown.count, filter: filter, following: feed.following) {
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                let text = theme.textNS
                let stamps = options.timestamps
                let marked = filter.highlight ? filter.expression : nil
                LogTextView(
                    count: shown.count,
                    // Filtered, it is another text: drawn again, not added to.
                    revision: feed.revision
                        &+ (filter.isEmpty ? 0 : filter.text.hashValue &+ filter.level.hashValue &+ (filter.source?.hashValue ?? 0) &+ (filter.regex ? 3 : 1))
                        &+ (options.timestamps ? 0 : 7) &+ (marked == nil ? 0 : filter.text.hashValue &+ (filter.regex ? 11 : 13)),
                    render: { range in
                        shown[range].map { LogStyle.line($0, text: text, dim: text.withAlphaComponent(0.45), timestamps: stamps, highlight: marked) }
                    },
                    wrap: options.wrap, follow: true, ask: ask, identifier: identifier + ".text", newestFirst: options.newestFirst,
                    prepended: feed.prepended, onOldest: older, lineActions: actions, openLink: openLink, ids: ids)
            }
        }
    }

    /// The lines picked (or the one clicked) offer Pin besides the caller's.
    private var withPin: (String) -> [LogLineAction] {
        { [lineActions] text in
            (lineActions?(text) ?? []) + [
                LogLineAction(title: "Pin Above the Log") {
                    if let pin = LogErrors.pin(text: text) { pins = LogErrors.adding(pin, to: pins) }
                }
            ]
        }
    }

    /// The newest errors, by source and time: one pressed is pinned with
    /// the lines around it, held while the log scrolls on.
    private var errorsStrip: some View {
        let errors = LogErrors.recent(feed.lines)
        return VStack(spacing: 0) {
            if errors.isEmpty {
                Text("No error-level lines in what is kept of the log.").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 12).padding(.vertical, 6)
            } else {
                ScrollView(.horizontal) {
                    HStack(spacing: 6) {
                        ForEach(Array(errors.enumerated()), id: \.offset) { _, entry in
                            Button {
                                if let pin = LogErrors.pin(entry, in: feed.lines) { pins = LogErrors.adding(pin, to: pins) }
                            } label: {
                                VStack(alignment: .leading, spacing: 1) {
                                    if !entry.label.isEmpty {
                                        Text(verbatim: entry.label).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(TabStatusStyle.failed)
                                    }
                                    Text(verbatim: entry.line.message).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text)
                                        .lineLimit(1).truncationMode(.tail)
                                }
                                .frame(maxWidth: 260, alignment: .leading)
                                .padding(.horizontal, 8).padding(.vertical, 4)
                                .background(RoundedRectangle(cornerRadius: 6).fill(TabStatusStyle.failed.opacity(0.10)))
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .help("Pin it above the log, with the lines around it")
                        }
                    }
                    .padding(.horizontal, 12).padding(.vertical, 6)
                }
            }
            Rectangle().fill(theme.border).frame(height: 1)
        }
        .accessibilityIdentifier(identifier + ".logs.errors")
    }

    /// The pinned lines, each with its ×: kept as they were when pinned.
    private var pinned: some View {
        VStack(spacing: 0) {
            ForEach(pins) { pin in
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Image(systemName: "pin.fill").font(.system(size: ChromeMetrics.text(9.5))).foregroundStyle(theme.accentText).accessibilityHidden(true)
                        Text(verbatim: pin.title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
                        Spacer(minLength: 0)
                        Button {
                            pins.removeAll { $0.id == pin.id }
                        } label: {
                            Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9.5)))
                        }
                        .buttonStyle(.plain)
                        .foregroundStyle(theme.text3)
                        .help("Unpin")
                        .accessibilityLabel(Text("Unpin"))
                    }
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            ForEach(Array(pin.lines.enumerated()), id: \.offset) { index, line in
                                Text(verbatim: line).font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                                    .foregroundStyle(index == pin.marked ? theme.text : theme.text2)
                                    .fontWeight(index == pin.marked ? .semibold : .regular)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(index == pin.marked ? TabStatusStyle.failed.opacity(0.10) : .clear)
                            }
                        }
                        .textSelection(.enabled)
                    }
                    .frame(maxHeight: 120)
                }
                .padding(.horizontal, 12).padding(.vertical, 6)
                Rectangle().fill(theme.border).frame(height: 1)
            }
        }
        .accessibilityIdentifier(identifier + ".logs.pins")
    }

    /// What the pane says in place of its lines: none at all, or none
    /// from the source picked — a filter over the merged feed, said rather
    /// than left blank. Each source keeps its last lines there
    /// (`LogFeed.keepEach`), so none is none. Nil: the lines. Pure.
    package nonisolated static func note(lines: Int, shown: Int, filter: LogFilter, following: Bool) -> String? {
        if lines == 0 { return following ? "Nothing written yet." : "No logs." }
        guard shown == 0, let source = filter.source else { return nil }
        return filter.text.isEmpty && filter.level == .all ? "Nothing from \(source) yet." : "Nothing from \(source) matches."
    }

    /// A picker at its own width, or cut short where the bar has no room.
    private func narrowing(@ViewBuilder _ picker: () -> some View) -> some View {
        let picker = picker()
        return ViewThatFits(in: .horizontal) {
            picker.fixedSize()
            picker.frame(width: 64)
        }
    }

    private var toolbar: some View {
        HStack(spacing: 8) {
            HStack(spacing: 4) {
                Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                TextField(view.wrappedValue.highlight ? "Find in the log" : "Filter the log", text: $filter.text).textFieldStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .focused($filterFocused)
                    .accessibilityIdentifier(identifier + ".logs.filter")
                if let problem = effective.problem {
                    Text(verbatim: problem).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(TabStatusStyle.failed).lineLimit(1).fixedSize()
                }
                Button {
                    view.wrappedValue.regex.toggle()
                } label: {
                    Text(verbatim: ".*").font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                        .foregroundStyle(view.wrappedValue.regex ? theme.accentText : theme.text3)
                }
                .buttonStyle(.plain)
                .help(view.wrappedValue.regex ? "A regular expression (case aside) — click for plain text" : "Plain text — click for a regular expression")
                .accessibilityIdentifier(identifier + ".logs.regex")
                Button {
                    view.wrappedValue.highlight.toggle()
                } label: {
                    Image(systemName: view.wrappedValue.highlight ? "highlighter" : "line.3.horizontal.decrease")
                        .font(.system(size: ChromeMetrics.text(10))).foregroundStyle(view.wrappedValue.highlight ? theme.accentText : theme.text3)
                }
                .buttonStyle(.plain)
                .help(view.wrappedValue.highlight ? "Matches are marked, every line shown — click to show only them" : "Only matching lines — click to mark them instead")
                .accessibilityIdentifier(identifier + ".logs.highlight")
            }
            .padding(.horizontal, 7)
            .frame(minWidth: 76, maxWidth: .infinity)
            .frame(height: ChromeMetrics.row(24))
            .quietGround(theme)
            narrowing {
                Picker("", selection: $filter.level) {
                    ForEach(LogFilter.Level.allCases) { Text($0.title).tag($0) }
                }
                .labelsHidden()
                .controlSize(.small)
            }
            .help("Lines shown: all, warnings and errors (stderr's unlevelled lines too), or errors")
            if let source, sources.count > 1 {
                narrowing {
                    Picker("", selection: source) {
                        Text(verbatim: "All \(noun)s").tag(String?.none)
                        ForEach(sources, id: \.self) { Text(verbatim: $0).tag(Optional($0)) }
                    }
                    .labelsHidden()
                    .controlSize(.small)
                }
                .help("One \(noun)'s lines, or all of them merged" as String)
                .accessibilityIdentifier(identifier + ".logs.service")
            }
            Button {
                errorsOpen.toggle()
            } label: {
                Image(systemName: "exclamationmark.octagon").font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(errorsOpen ? theme.accentText : theme.text3)
            }
            .buttonStyle(.plain)
            .help(errorsOpen ? "Hide the newest errors" : "The newest errors, by source and time — press one to pin it with the lines around it")
            .accessibilityLabel(Text("Errors"))
            .accessibilityIdentifier(identifier + ".logs.errorsButton")
            HStack(spacing: 4) {
                StatusDot(feed.following ? .good : .idle, color: feed.following ? TabStatusStyle.done : theme.text3)
                    .accessibilityHidden(true)
                // The dot alone where the pane is narrow: its help says it.
                ViewThatFits(in: .horizontal) {
                    Text(feed.following ? "Following" : "Stopped").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize()
                    Color.clear.frame(width: 0, height: 0)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(Text(feed.following ? "Following" : "Stopped"))
            .help(feed.following ? "New lines appear as they are written" : stoppedHelp)
            Menu {
                Toggle("Wrap Lines", isOn: view.wrap)
                Toggle("Timestamps", isOn: view.timestamps)
                Toggle("Newest First", isOn: view.newestFirst)
                Divider()
                if let save {
                    Button("Save As…") {
                        let filter = effective
                        let matcher = filter.matcher()
                        save((filter.isEmpty ? feed.lines : feed.lines.filter(matcher.matches)).map(\.plain).joined(separator: "\n") + "\n")
                    }
                }
                Button("Clear") { feed.clear() }
                if let command = feed.terminalCommand { Button("Follow Logs in a Tab") { runInTerminal(command) } }
            } label: {
                Image(systemName: "ellipsis.circle").font(.system(size: ChromeMetrics.text(12)))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .onChange(of: focusFilter) { _, _ in filterFocused = true }
    }
}
