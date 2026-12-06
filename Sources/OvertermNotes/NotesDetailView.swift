import SwiftUI

/// The Notes panel's lower half — Obsidian's side panes: the links into
/// the note open (with the line each is on), its outline, the vault's
/// tags (one picked filters the tree), and its open tasks.
package struct NotesDetailView: View {
    @ObservedObject package var model: NotesModel
    @ObservedObject package var theme: ChromeTheme
    package let actions: NotesActions
    /// The vault's tasks past the first notes' (NOTE-U10).
    @State private var allTaskNotes = false
    /// The vault's tasks narrowed by their words or their note (NOTE-G10).
    @State private var taskFilter = ""

    package var body: some View {
        VStack(spacing: 0) {
            Rectangle().fill(theme.border).frame(height: 1)
            tabs
            if let detail = model.detail {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        switch detail {
                        case .backlinks: backlinks
                        case .outline: outline
                        case .tags: tags
                        case .tasks: tasks
                        }
                    }
                    .padding(.vertical, 4)
                }
                .frame(maxHeight: .infinity)
            }
        }
    }

    private var tabs: some View {
        HStack(spacing: 2) {
            ForEach(NotesDetail.allCases) { detail in
                Button {
                    model.detail = model.detail == detail ? nil : detail
                } label: {
                    Image(systemName: detail.symbol)
                        .font(.system(size: ChromeMetrics.text(11), weight: model.detail == detail ? .semibold : .regular))
                        .frame(width: 26, height: 22)
                        .background(RoundedRectangle(cornerRadius: 5).fill(model.detail == detail ? theme.rowSel : .clear))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .foregroundStyle(model.detail == detail ? theme.text : theme.text3)
                .help(detail.title)
                .accessibilityIdentifier("notesDetail-\(detail.rawValue)")
            }
            Spacer(minLength: 4)
            Button {
                model.detail = model.detail == nil ? .backlinks : nil
            } label: {
                Image(systemName: model.detail == nil ? "chevron.up" : "chevron.down").font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                    .frame(width: 20, height: 22).contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.text3)
            .help(model.detail == nil ? "Show" : "Hide")
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(30))
    }

    /// The note the panes are about: the one open, else the last one that
    /// was (`NotesModel.subject`) — unless it has gone from the vault since.
    private var currentPath: String? {
        guard let subject = model.subject else { return nil }
        let path = model.path(of: subject)
        if model.current == nil, model.index.document(path) == nil { return nil }
        return path
    }

    /// Over a pane about the last note while the editor shows something
    /// else: which note it is, a click opening it again.
    @ViewBuilder private var subjectLine: some View {
        if model.current == nil, let path = currentPath {
            Button {
                actions.open(model.url(of: path))
            } label: {
                HStack(spacing: 4) {
                    Image(systemName: "clock.arrow.circlepath").font(.system(size: ChromeMetrics.text(9)))
                    Text(verbatim: NotesDetailView.subjectTitle(path)).font(.system(size: ChromeMetrics.text(10.5), weight: .medium)).lineLimit(1)
                        .truncationMode(.middle)
                    Text("— the last note open").font(.system(size: ChromeMetrics.text(10.5))).lineLimit(1)
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.text3)
            .help("Open \(path)" as String)
            .padding(.horizontal, 12)
            .padding(.bottom, 2)
            .accessibilityIdentifier("notesDetailSubject")
        }
    }

    /// A note's name as the panes say it: its file's, without `.md`.
    package static func subjectTitle(_ path: String) -> String {
        (LinkResolver.name(of: path) as NSString).deletingPathExtension
    }

    private func placeholder(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).padding(.horizontal, 12).padding(.vertical, 6)
    }

    // MARK: Panes

    @ViewBuilder private var backlinks: some View {
        subjectLine
        if let path = currentPath {
            let lines = model.backlinkLines(of: path)
            if lines.isEmpty {
                placeholder("No links to this note")
            } else {
                sectionTitle("Linked from")
                ForEach(Array(lines.enumerated()), id: \.offset) { _, entry in
                    DetailRow(theme: theme, help: entry.source) {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(verbatim: (LinkResolver.name(of: entry.source) as NSString).deletingPathExtension)
                                .font(.system(size: ChromeMetrics.text(11.5), weight: .medium)).foregroundStyle(theme.text)
                            Text(verbatim: entry.text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(2)
                        }
                    } action: {
                        actions.openAt(model.url(of: entry.source), entry.line)
                    }
                }
            }
            outgoing(of: path)
        } else {
            placeholder("Open a note to see what links to it")
        }
    }

    /// What the note links to (NOTE-G1): the notes, then the names no note
    /// has yet — "not written yet", a click writing it where a click on the
    /// link would. From the index: nothing read.
    @ViewBuilder private func outgoing(of path: String) -> some View {
        let links = model.index.outgoing(of: path)
        if !links.written.isEmpty || !links.unwritten.isEmpty {
            sectionTitle("Links to")
            ForEach(links.written, id: \.self) { target in
                DetailRow(theme: theme, help: target) {
                    Text(verbatim: NotesDetailView.subjectTitle(target)).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text)
                        .lineLimit(1)
                } action: {
                    actions.open(model.url(of: target))
                }
            }
            ForEach(links.unwritten, id: \.self) { name in
                DetailRow(theme: theme, help: "Not written yet — Create “\(name)”") {
                    HStack(spacing: 6) {
                        Text(verbatim: name).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).lineLimit(1)
                        Text("not written yet").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3).lineLimit(1)
                        Spacer(minLength: 4)
                        Text("Create").font(.system(size: ChromeMetrics.text(10.5), weight: .medium)).foregroundStyle(theme.text2)
                    }
                } action: {
                    actions.createLinked(name, model.url(of: path))
                }
                .accessibilityIdentifier("notesOutgoingUnwritten")
            }
        }
    }

    private func sectionTitle(_ title: String) -> some View {
        Text(title).font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3)
            .padding(.horizontal, 12).padding(.top, 6).padding(.bottom, 2)
    }

    @ViewBuilder private var outline: some View {
        subjectLine
        if let path = currentPath, let doc = model.index.document(path) {
            if doc.headings.isEmpty {
                placeholder("No headings")
            } else {
                let top = doc.headings.map(\.level).min() ?? 1
                ForEach(Array(doc.headings.enumerated()), id: \.offset) { _, heading in
                    DetailRow(theme: theme, help: heading.text) {
                        Text(verbatim: heading.text).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1)
                            .padding(.leading, CGFloat(heading.level - top) * 12)
                    } action: {
                        actions.openAt(model.url(of: path), heading.line)
                    }
                }
            }
        } else {
            placeholder("Open a note to see its outline")
        }
    }

    @ViewBuilder private var tags: some View {
        let counts = model.index.tags
        if counts.isEmpty {
            placeholder("No tags in this vault")
        } else {
            ForEach(counts.keys.sorted { $0.localizedStandardCompare($1) == .orderedAscending }, id: \.self) { tag in
                let picked = model.tagFilter?.lowercased() == tag.lowercased()
                DetailRow(theme: theme, selected: picked, help: "Notes tagged #\(tag)") {
                    HStack(spacing: 4) {
                        Text(verbatim: "#" + (tag.split(separator: "/").last.map(String.init) ?? tag))
                            .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1)
                            .padding(.leading, CGFloat(tag.split(separator: "/").count - 1) * 12)
                        Spacer(minLength: 4)
                        Text(verbatim: "\(counts[tag] ?? 0)").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                    }
                } action: {
                    model.tagFilter = picked ? nil : tag
                }
            }
        }
    }

    /// The open note's tasks, done ones too — or the vault's open ones,
    /// grouped by note, the most recently changed first. A vault holding
    /// agents' plans had pages of tasks under file names; the note open is
    /// what is usually meant.
    @ViewBuilder private var tasks: some View {
        Picker("", selection: $model.tasksInVault) {
            Text("This Note").tag(false)
            Text("Vault").tag(true)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .controlSize(.small)
        .padding(.horizontal, 10)
        .padding(.bottom, 4)
        if model.tasksInVault {
            vaultTasks
        } else if let path = currentPath {
            subjectLine
            let items = model.index.document(path)?.tasks ?? []
            if items.isEmpty {
                placeholder("No tasks in this note")
            } else {
                ForEach(items, id: \.line) { task in taskRow(task, in: path) }
            }
        } else {
            // No note open yet: the vault's, rather than nothing.
            placeholder("No note open — the vault's open tasks")
            vaultTasks
        }
    }

    @ViewBuilder private var vaultTasks: some View {
        TextField("Filter tasks", text: $taskFilter)
            .textFieldStyle(.roundedBorder)
            .controlSize(.small)
            .padding(.horizontal, 10)
            .padding(.bottom, 4)
            .accessibilityIdentifier("notesTasksFilter")
        let every = NotesTaskGroups.filtered(NotesTaskGroups.all(model.index), by: taskFilter)
        let groups = allTaskNotes ? every : Array(every.prefix(NotesTaskGroups.shown))
        if groups.isEmpty {
            placeholder(taskFilter.trimmingCharacters(in: .whitespaces).isEmpty ? "No open tasks" : "No open tasks match")
        } else {
            ForEach(groups, id: \.path) { group in
                let open = !model.foldedTaskNotes.contains(group.path)
                HStack(spacing: 4) {
                    Button {
                        if open { model.foldedTaskNotes.insert(group.path) } else { model.foldedTaskNotes.remove(group.path) }
                    } label: {
                        Image(systemName: open ? "chevron.down" : "chevron.right").font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                            .frame(width: 12, height: 16).contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    Button {
                        actions.open(model.url(of: group.path))
                    } label: {
                        HStack(spacing: 4) {
                            Text(verbatim: group.title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
                                .lineLimit(1).truncationMode(.middle)
                            if !group.folder.isEmpty {
                                Text(verbatim: group.folder).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                                    .lineLimit(1).truncationMode(.head)
                            }
                        }
                    }
                    .buttonStyle(.plain)
                    .help(group.path)
                    Spacer(minLength: 4)
                    Text(verbatim: "\(group.tasks.count)").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                }
                .foregroundStyle(theme.text3)
                .padding(.horizontal, 10)
                .padding(.top, 6)
                .padding(.bottom, 2)
                if open {
                    ForEach(group.tasks, id: \.line) { task in taskRow(task, in: group.path) }
                }
            }
            // The list cut short says so (NOTE-U10).
            if let more = NotesTaskGroups.more(shown: groups.count, of: every.count) {
                HStack(spacing: 6) {
                    Text(verbatim: more).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    Button("Show All") { allTaskNotes = true }
                        .buttonStyle(.link)
                        .font(.system(size: ChromeMetrics.text(11)))
                        .accessibilityIdentifier("notesTasksShowAll")
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("notesTasksMore")
            }
        }
    }

    private func taskRow(_ task: NoteDocument.Task, in path: String) -> some View {
        // Its box a button of its own, beside the row's open.
        DetailRow(theme: theme, help: path, combined: false) {
            HStack(alignment: .top, spacing: 6) {
                Button {
                    actions.toggleTask(model.url(of: path), task.line, task.text)
                } label: {
                    Image(systemName: task.isDone ? "checkmark.square.fill" : "square").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(task.isDone ? theme.accentText : theme.text3)
                .help(task.isDone ? "Not done" : "Done")
                let dates = NoteTaskDates(task.text)
                Text(NotesTaskGroups.inline(dates.text))
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(task.isDone ? theme.text3 : theme.text2)
                    .strikethrough(task.isDone)
                    .lineLimit(2)
                // Its date, as the Tasks plugin and Dataview write it (NOTE-G10).
                if let label = dates.label(done: task.isDone) {
                    Spacer(minLength: 4)
                    Text(verbatim: label)
                        .font(.system(size: ChromeMetrics.text(10)))
                        .foregroundStyle(!task.isDone && dates.isOverdue() ? theme.orangeText : theme.text3)
                        .lineLimit(1)
                        .fixedSize()
                }
            }
        } action: {
            actions.openAt(model.url(of: path), task.line)
        }
    }
}

/// One row of a pane: hover, a click, the panel's rounded selection —
/// to VoiceOver a button, said whole unless it holds one of its own
/// (NOTE-U3).
private struct DetailRow<Content: View>: View {
    @ObservedObject var theme: ChromeTheme
    var selected = false
    let help: String
    /// One element, its text said whole — not for a row holding a button.
    var combined = true
    @ViewBuilder var content: Content
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 4)
            .background(
                RoundedRectangle(cornerRadius: 5).fill(selected ? theme.rowSel : (hovering ? theme.rowHover : .clear)).padding(.horizontal, 4)
            )
            .contentShape(Rectangle())
            .onHover { hovering = $0 }
            .onTapGesture(perform: action)
            .help(help)
            .accessibilityElement(children: combined ? .combine : .contain)
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction { action() }
    }
}

/// A task's dates as the Tasks plugin writes them — 📅 due, ⏳ scheduled,
/// 🛫 start, ✅ done, each `YYYY-MM-DD` — or Dataview's `[due:: …]`,
/// `[scheduled:: …]`, `[start:: …]`, `[completion:: …]` (NOTE-G10); `text`
/// the task without them. Pure.
package struct NoteTaskDates: Equatable {
    package var due: Date?
    package var scheduled: Date?
    package var start: Date?
    package var done: Date?
    package var text: String

    private static let cache = RegexCache()
    nonisolated(unsafe) private static let emoji: [(String, WritableKeyPath<NoteTaskDates, Date?>)] = [
        ("📅", \.due), ("⏳", \.scheduled), ("🛫", \.start), ("✅", \.done),
    ]
    nonisolated(unsafe) private static let fields: [(String, WritableKeyPath<NoteTaskDates, Date?>)] = [
        ("due", \.due), ("scheduled", \.scheduled), ("start", \.start), ("completion", \.done),
    ]

    package init(_ task: String, calendar: Calendar = .current) {
        text = task
        var out = task
        for (mark, key) in Self.emoji {
            guard let regex = Self.cache.regex("\\s*" + NSRegularExpression.escapedPattern(for: mark) + "\\uFE0F?\\s*(\\d{4}-\\d{2}-\\d{2})", []) else { continue }
            let ns = out as NSString
            if let match = regex.firstMatch(in: out, range: NSRange(location: 0, length: ns.length)) {
                self[keyPath: key] = Self.day(ns.substring(with: match.range(at: 1)), calendar: calendar)
                out = ns.replacingCharacters(in: match.range, with: "")
            }
        }
        for (name, key) in Self.fields {
            guard let regex = Self.cache.regex("\\s*[\\[(]" + name + "::\\s*(\\d{4}-\\d{2}-\\d{2})\\s*[\\])]", [.caseInsensitive]) else { continue }
            let ns = out as NSString
            if let match = regex.firstMatch(in: out, range: NSRange(location: 0, length: ns.length)) {
                self[keyPath: key] = Self.day(ns.substring(with: match.range(at: 1)), calendar: calendar)
                out = ns.replacingCharacters(in: match.range, with: "")
            }
        }
        text = out.trimmingCharacters(in: .whitespaces)
    }

    private static func day(_ text: String, calendar: Calendar) -> Date? {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.dateFormat = "yyyy-MM-dd"
        formatter.isLenient = false
        return formatter.date(from: text)
    }

    /// Open, its due day before `today`.
    package func isOverdue(today: Date = Date(), calendar: Calendar = .current) -> Bool {
        guard let due else { return false }
        return due < calendar.startOfDay(for: today)
    }

    /// What its row says: when it was done, else when it is due, else
    /// scheduled — "due Mar 7", "today", "overdue" said by the colour.
    package func label(done isDone: Bool, today: Date = Date(), calendar: Calendar = .current) -> String? {
        func shown(_ date: Date) -> String {
            if calendar.isDate(date, inSameDayAs: today) { return "today" }
            let formatter = DateFormatter()
            formatter.calendar = calendar
            formatter.timeZone = calendar.timeZone
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.dateFormat = calendar.component(.year, from: date) == calendar.component(.year, from: today) ? "MMM d" : "MMM d, yyyy"
            return formatter.string(from: date)
        }
        if isDone, let done { return "done " + shown(done) }
        if let due { return "due " + shown(due) }
        if let scheduled { return "scheduled " + shown(scheduled) }
        return nil
    }
}

/// The vault's open tasks by note, for the Tasks pane. Pure.
package enum NotesTaskGroups {
    package struct Group: Equatable {
        package var path: String
        /// The note's first heading, else its name.
        package var title: String
        package var folder: String
        package var modified: Date
        package var tasks: [NoteDocument.Task]
    }

    /// How many notes the vault's list shows before its Show All.
    package static let shown = 60

    /// Notes with an open task, the most recently changed first — the first `limit`.
    package static func make(_ index: NotesIndex, limit: Int = NotesTaskGroups.shown) -> [Group] {
        Array(all(index).prefix(limit))
    }

    /// What the list says under the notes it shows, when it holds back more.
    package static func more(shown: Int, of total: Int) -> String? {
        guard total > shown else { return nil }
        let rest = total - shown
        return "\(rest) more note\(rest == 1 ? "" : "s") with open tasks"
    }

    /// Every note with an open task, the most recently changed first.
    package static func all(_ index: NotesIndex) -> [Group] {
        index.paths.compactMap { path -> Group? in
            guard let entry = index.notes[path] else { return nil }
            let open = entry.document.tasks.filter { !$0.isDone && $0.status != "-" }
            guard !open.isEmpty else { return nil }
            let name = (LinkResolver.name(of: path) as NSString).deletingPathExtension
            return Group(
                path: path, title: entry.document.title ?? name, folder: LinkResolver.folder(of: path), modified: entry.modified, tasks: open)
        }
        .sorted { $0.modified != $1.modified ? $0.modified > $1.modified : $0.path < $1.path }
    }

    /// The groups narrowed to the tasks whose words — or whose note's title
    /// or path — hold every word of `query`, case and accents aside; a
    /// group left with none goes. An empty query keeps them all. Pure.
    package static func filtered(_ groups: [Group], by query: String) -> [Group] {
        let words = query.split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return groups }
        func holds(_ text: String) -> Bool {
            words.allSatisfy { text.range(of: $0, options: [.caseInsensitive, .diacriticInsensitive]) != nil }
        }
        return groups.compactMap { group in
            if holds(group.title + " " + group.path) { return group }
            var narrowed = group
            narrowed.tasks = group.tasks.filter { holds($0.text) }
            return narrowed.tasks.isEmpty ? nil : narrowed
        }
    }

    /// A task's Markdown as it reads: **bold**, `code`, links — not its markup.
    package static func inline(_ text: String) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        // Wikilinks read as their names.
        let plain = text.replacingOccurrences(of: #"\[\[([^\]|]+\|)?([^\]]+)\]\]"#, with: "$2", options: .regularExpression)
        return (try? AttributedString(markdown: plain, options: options)) ?? AttributedString(plain)
    }
}
