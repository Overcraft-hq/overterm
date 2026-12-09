import SwiftUI

/// The Disk page (⌥⌘V; docs/design/disk/analysis.md, 6.5): the sections
/// and the volume down the left; the header with the free space, the scope
/// and the section's controls; the low-disk banner; then the list
/// (`ResourceTable`), its verbs the rows' right-click menu, and what the
/// last verb or key said under it. Volume is figures, not a list.
package struct DiskPageView: View {
    @ObservedObject package var page: DiskPageModel
    @ObservedObject package var space: DiskSpaceGuard
    @ObservedObject package var theme: ChromeTheme
    /// ⌘C: the selection, as the window copies it.
    package let copy: ([String]) -> Void
    /// The list given the keyboard back (the filter's ↩ and Esc).
    package var focusList: () -> Void = {}

    @FocusState private var filterFocused: Bool

    package init(page: DiskPageModel, space: DiskSpaceGuard = .shared, theme: ChromeTheme, copy: @escaping ([String]) -> Void, focusList: @escaping () -> Void = {}) {
        self._page = ObservedObject(wrappedValue: page)
        self._space = ObservedObject(wrappedValue: space)
        self._theme = ObservedObject(wrappedValue: theme)
        self.copy = copy
        self.focusList = focusList
    }

    package var body: some View {
        HStack(spacing: 0) {
            sidebar.frame(width: 210).background(theme.panelGround)
            Rectangle().fill(theme.border).frame(width: 1)
            VStack(spacing: 0) {
                header
                Rectangle().fill(theme.border).frame(height: 1)
                if space.level != .ok, let free = space.space {
                    lowBanner(free)
                    Rectangle().fill(theme.border).frame(height: 1)
                }
                if page.section == .folders {
                    folderBar
                    Rectangle().fill(theme.border).frame(height: 1)
                }
                if page.section == .volume {
                    volume
                } else if page.treemapShown {
                    VStack(spacing: 0) {
                        DiskTreemapView(page: page, theme: theme).padding(8).frame(minHeight: 140, idealHeight: 280, maxHeight: 360)
                        Rectangle().fill(theme.border).frame(height: 1)
                        list
                    }
                } else {
                    list
                }
                if page.section == .checkouts, let kept = page.keptNote {
                    Rectangle().fill(theme.border).frame(height: 1)
                    footer(kept, identifier: "disk.kept")
                }
                if page.section == .folders, let ticked = page.tickedSummary {
                    Rectangle().fill(theme.border).frame(height: 1)
                    footer(ticked, identifier: "disk.ticked")
                }
                if let keySaid = page.keySaid {
                    Rectangle().fill(theme.border).frame(height: 1)
                    footer(keySaid, identifier: "disk.keySaid")
                } else if let said = page.said {
                    Rectangle().fill(theme.border).frame(height: 1)
                    footer(said, identifier: "disk.said")
                }
            }
        }
        .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
        .overlay {
            if page.cheatSheet {
                ResourceKeySheet<DiskKey>(
                    theme: theme, identifier: "disk.keys", title: "Keys on the Disk page", footnote: DiskKey.footnote, windowCommands: ["disk."],
                    filterWords: DiskFilter.words
                ) { page.cheatSheet = false }
            }
        }
        .overlay(alignment: .top) {
            if page.command != nil {
                ResourceCommandBarView(
                    bar: $page.command, theme: theme, placeholder: "checkouts is:idle · tools · /node_modules", identifier: "disk.command",
                    onRun: { page.runCommand() }, onClose: { page.closeCommand() }
                )
                .padding(.top, 70)
            }
        }
        .onChange(of: page.focusFilter) { _, _ in filterFocused = true }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("disk.page")
    }

    private func footer(_ words: String, identifier: String) -> some View {
        Text(verbatim: words).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1)
            .padding(.horizontal, 14).frame(height: ChromeMetrics.row(26)).frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityIdentifier(identifier)
    }

    // MARK: The left

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("Disk").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
                .padding(.horizontal, 10).padding(.top, 12).padding(.bottom, 4)
            ForEach(DiskPageModel.Section.allCases) { section in
                Button {
                    page.section = section
                    focusList()
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: section.symbol).font(.system(size: ChromeMetrics.text(12))).frame(width: 16)
                        Text(section.title).font(.system(size: ChromeMetrics.text(12.5)))
                        Spacer(minLength: 4)
                        Text(verbatim: section.key).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text3)
                    }
                    .foregroundStyle(page.section == section ? theme.text : theme.text2)
                    .padding(.horizontal, 10).frame(height: ChromeMetrics.row(26))
                    .background(RoundedRectangle(cornerRadius: 6).fill(page.section == section ? theme.selected : Color.clear))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 6)
                .accessibilityIdentifier("disk.section.\(section.rawValue)")
            }
            Spacer(minLength: 8)
            if let free = space.space {
                VStack(alignment: .leading, spacing: 4) {
                    Text("This Mac's disk").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase).foregroundStyle(theme.text3)
                    GeometryReader { proxy in
                        ZStack(alignment: .leading) {
                            RoundedRectangle(cornerRadius: 2).fill(theme.text3.opacity(0.18))
                            RoundedRectangle(cornerRadius: 2).fill(space.level == .ok ? theme.text2.opacity(0.6) : theme.orangeText)
                                .frame(width: max(1, proxy.size.width * Double(max(0, free.total - free.free)) / Double(max(free.total, 1))))
                        }
                    }
                    .frame(height: 6)
                    Text(verbatim: free.said).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(space.level == .ok ? theme.text2 : theme.orangeText)
                        .lineLimit(2).accessibilityIdentifier("disk.free")
                }
                .padding(12)
            }
        }
    }

    // MARK: The header

    private var header: some View {
        HStack(spacing: 10) {
            Text(page.section.title).font(.system(size: ChromeMetrics.text(14), weight: .semibold)).foregroundStyle(theme.text)
            if page.section == .grew, let summary = page.grewSummary {
                Text(verbatim: summary).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1).layoutPriority(-1)
                    .help("Two readings of the same things — the checkpoint's and now — never a cause; moves under \(DiskBytes.text(DiskGrowth.threshold)) left out" as String)
                    .accessibilityIdentifier("disk.grew.summary")
            }
            if page.section == .tools, let reclaimable = page.reclaimableText {
                Text(verbatim: reclaimable).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1).layoutPriority(-1)
                    .help("What the caches' Clean would free together, as measured — at most, where a tool keeps part of its cache; each asked on its own")
                    .accessibilityIdentifier("disk.reclaimable")
            }
            Spacer(minLength: 8)
            if page.section.isScoped {
                scopePicker
            }
            switch page.section {
            case .checkouts:
                Menu {
                    Picker("Group by", selection: $page.grouping) {
                        ForEach(DiskCheckoutGrouping.allCases, id: \.self) { grouping in Text(verbatim: grouping.title).tag(grouping) }
                    }
                    .pickerStyle(.inline)
                    Divider()
                    ForEach(DiskPageModel.checkoutColumns.filter { DiskPageModel.extraColumns.contains($0.id) }, id: \.id) { column in
                        Button((page.shownExtras.contains(column.id) ? "✓ " : "") + column.title) { page.toggleColumn(column.id) }
                    }
                } label: {
                    Text(verbatim: page.grouping.title).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                }
                .menuStyle(.borderlessButton).menuIndicator(.visible).fixedSize()
                .help("Group by repository, class or tab group — G steps to the next; the hidden columns")
                .accessibilityIdentifier("disk.grouping")
            case .tools:
                Button("Measure Again") { page.measure() }.controlSize(.small)
                    .help("Every cache's size read again, four at a time, each walk at most a minute")
            case .folders:
                Toggle(isOn: $page.showsChanges) {
                    Text("Changes").font(.system(size: ChromeMetrics.text(11.5)))
                }
                .toggleStyle(.checkbox).controlSize(.small)
                .disabled(page.scanned == nil)
                .help("The folders that grew or shrank by 100 MB or more since an earlier scan of this folder — a day old or more when there is one")
                .accessibilityIdentifier("disk.changes")
                Toggle(isOn: Binding(get: { page.showsTreemap }, set: { _ in page.toggleTreemap().map { page.refuse($0) } })) {
                    Text("Treemap").font(.system(size: ChromeMetrics.text(11.5)))
                }
                .toggleStyle(.checkbox).controlSize(.small)
                .disabled(!page.treemapOffered && !page.showsTreemap)
                .help("The folder drawn as rectangles by size, coloured by class — a checkout's folder only (m)")
                .accessibilityIdentifier("disk.treemapToggle")
            case .volume:
                Button("Storage Settings…") { page.openStorageSettings() }.controlSize(.small)
                Button("Disk Utility") { page.openDiskUtility() }.controlSize(.small)
            case .agents:
                Button("Measure Again") { page.measureAgents() }.controlSize(.small)
                    .help("The agents' folders measured again — read only: their agents keep them, Overterm offers no cleaning here")
            case .grew:
                checkpointPicker
            }
            if page.section != .volume { filterField }
            Button {
                page.cheatSheet.toggle()
            } label: {
                Image(systemName: "keyboard").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
            }
            .buttonStyle(.plain)
            .help("Keys (?)")
        }
        .padding(.horizontal, 14)
        .frame(height: ChromeMetrics.row(40))
    }

    /// What Grew's checkpoint: picked from the kept ones — `<` and `>`.
    private var checkpointPicker: some View {
        Menu {
            ForEach(page.checkpoints.reversed(), id: \.date) { checkpoint in
                Button((page.grewBaseline?.date == checkpoint.date ? "✓ " : "") + DiskPageModel.day(checkpoint.date)) { page.pickCheckpoint(checkpoint.date) }
            }
        } label: {
            Text(verbatim: page.grewBaseline.map { "Since " + DiskPageModel.day($0.date) } ?? "No checkpoint")
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
        }
        .menuStyle(.borderlessButton).menuIndicator(.visible).fixedSize()
        .disabled(page.checkpoints.isEmpty)
        .help("The checkpoint compared with — < earlier, > later; one is kept when the page closes, at most one an hour, for 90 days")
        .accessibilityIdentifier("disk.grew.since")
    }

    /// The ladder: Mac, Checkout, Tab — `[` and `]`.
    private var scopePicker: some View {
        Menu {
            ForEach(DiskPageModel.Scope.allCases) { scope in
                Button((page.scope == scope ? "✓ " : "") + scope.title) { page.setScope(scope) }
            }
        } label: {
            Text(verbatim: page.scopeTitle).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(page.scope == .mac ? theme.text2 : theme.text)
        }
        .menuStyle(.borderlessButton).menuIndicator(.visible).fixedSize()
        .help("Every checkout, the selected tab's checkout, or the tab — [ narrower, ] wider")
        .accessibilityIdentifier("disk.scope")
    }

    private var filterField: some View {
        HStack(spacing: 4) {
            Image(systemName: "line.3.horizontal.decrease").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            TextField("Filter  /", text: Binding(get: { page.filter(page.section) }, set: { page.setFilter($0) }))
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
                .focused($filterFocused)
                .onSubmit { focusList() }
                .onExitCommand {
                    page.setFilter("")
                    focusList()
                }
                .accessibilityIdentifier("disk.filter")
        }
        .padding(.horizontal, 8)
        .frame(minWidth: 110, idealWidth: 200, maxWidth: 200, minHeight: 24, maxHeight: 24)
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .help(DiskFilter.help)
    }

    /// Under the threshold (`disk.lowSpaceGB`): said, with what could go —
    /// nothing goes on its own.
    private func lowBanner(_ free: DiskSpace) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(theme.orangeText)
            Text(verbatim: Self.lowSentence(free: free, level: space.level, thresholdGB: Settings.shared.diskLowSpaceGB, suggestions: page.suggestions))
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text).lineLimit(2)
                .accessibilityIdentifier("disk.low")
            Spacer(minLength: 4)
            if page.section != .tools {
                Button("Show Tools") { page.section = .tools }.controlSize(.small)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 6)
        .background(theme.orangeText.opacity(0.12))
    }

    /// The banner's words: how much is free against the threshold, and
    /// the three largest caches that could go. Pure.
    package nonisolated static func lowSentence(free: DiskSpace, level: DiskLevel, thresholdGB: Double, suggestions: [DiskCacheRow]) -> String {
        let threshold = DiskBytes.text(Int64(thresholdGB * 1_000_000_000))
        var words = "\(level == .critical ? "Critically low" : "Low") disk: \(DiskBytes.text(free.free)) available, under \(threshold)."
        let named = suggestions.compactMap { row in row.bytes.map { "\(row.entry.name) \(DiskBytes.text($0))" } }
        words += named.isEmpty ? " Checkouts and Folders show what takes space." : " Could go: " + named.joined(separator: ", ") + " — each asked first."
        return words
    }

    // MARK: Folders' folder

    private var folderBar: some View {
        HStack(spacing: 6) {
            if page.scanned != nil, !page.showsChanges {
                ForEach(Array(page.crumbs.enumerated()), id: \.offset) { index, crumb in
                    if index > 0 { Image(systemName: "chevron.right").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3) }
                    Button {
                        page.open(crumb.path)
                    } label: {
                        Text(verbatim: crumb.name).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(index == page.crumbs.count - 1 ? theme.text : theme.text2)
                    }
                    .buttonStyle(.plain)
                }
            } else {
                Text(verbatim: page.root.map { DiskBytes.tilde($0, home: AppEnvironment.diskHome.path) } ?? "No checkout in this tab")
                    .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
            }
            if let scanning = page.scanning {
                ProgressView().controlSize(.small)
                Text(verbatim: "\(scanning.files.formatted(.number.locale(Locale(identifier: "en_US")))) files · \(DiskBytes.text(scanning.bytes))")
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    .accessibilityIdentifier("disk.scanning")
            }
            Spacer(minLength: 8)
            Button("Choose Folder…") { page.chooseFolder() }.controlSize(.small).disabled(page.scanning != nil)
            Button("Scan Home…") { page.scanHome() }.controlSize(.small).disabled(page.scanning != nil)
                .help(DiskPageModel.scanHomeHelp)
                .accessibilityIdentifier("disk.scanHome")
            if page.scanning != nil {
                Button("Stop") { page.stopScan() }.controlSize(.small)
            } else {
                Button(page.scanned == nil ? "Scan" : "Scan Again") { page.scan() }.controlSize(.small)
                    .disabled(page.root == nil)
                    .help("Ranks the folder's folders and files by size on disk: off the main thread, bounded, never into a link, another volume or a folder macOS protects")
                    .accessibilityIdentifier("disk.scan")
            }
        }
        .lineLimit(1)
        .padding(.horizontal, 14)
        .frame(height: ChromeMetrics.row(30))
    }

    // MARK: Volume

    private var volume: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                if let facts = page.volume {
                    Text(verbatim: facts.name).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text)
                    figure("Capacity", DiskBytes.text(facts.total), "the volume's total")
                    if let available = facts.available {
                        figure("Available", DiskBytes.text(available), "what Finder says — macOS's figure for what an app may use, purgeable space included")
                    }
                    if let plain = facts.plain {
                        figure("Free now", DiskBytes.text(plain), "free without anything macOS would purge first")
                    }
                    if let purgeable = facts.purgeable {
                        figure("Purgeable", "about " + DiskBytes.text(purgeable), "what macOS frees itself when an app needs it: caches, local snapshots, iCloud copies")
                    }
                    if let used = facts.used {
                        figure("Used", DiskBytes.text(used), "the capacity less what is available")
                        figure("Listed here", DiskBytes.text(page.listedBytes), "the checkouts and tools this page measured")
                        if let elsewhere = facts.elsewhere(listed: page.listedBytes) {
                            figure("Elsewhere", DiskBytes.text(elsewhere), "used and not listed here — apps, photos, the system: Storage Settings says what")
                        }
                    }
                    Divider().padding(.vertical, 4)
                    Text("Local snapshots").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                    if let snapshots = facts.snapshots {
                        Text(verbatim: snapshots.isEmpty ? "None on this volume." : "\(snapshots.count) — Time Machine removes them itself when space is needed")
                            .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                            .accessibilityIdentifier("disk.volume.snapshots")
                        ForEach(snapshots.prefix(20), id: \.self) { name in
                            Text(verbatim: name).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                        }
                    } else {
                        Text(verbatim: facts.snapshotsNote ?? "not read").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3)
                            .accessibilityIdentifier("disk.volume.snapshots")
                    }
                } else {
                    Text("Reading…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                }
            }
            .padding(18)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("disk.volume")
    }

    private func figure(_ name: String, _ value: String, _ source: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(name).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).frame(width: 110, alignment: .leading)
            Text(verbatim: value).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.text).frame(width: 110, alignment: .leading)
            Text(verbatim: source).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(2)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("disk.volume.\(name.lowercased().replacingOccurrences(of: " ", with: ""))")
    }

    // MARK: The list

    private var list: some View {
        let rows = page.rows(filter: page.filter(page.section))
        let page = page
        let sort: Binding<ResourceSort?> =
            page.section == .checkouts
            ? Binding(get: { page.checkoutSort }, set: { if let sort = $0 { page.checkoutSort = sort } })
            : page.section == .grew
                ? Binding(get: { page.grewSort }, set: { if let sort = $0 { page.grewSort = sort } })
                : Binding(get: { page.sort }, set: { page.sort = $0 })
        return ZStack {
            ResourceTable(
                rows: rows, selection: Binding(get: { page.selection }, set: { page.selection = $0 }), columns: page.columns, sort: sort,
                cell: { row, column in cell(row, column?.id) },
                verbs: { [weak page] ids in page?.verbs(for: ids) ?? [] }, copy: { [weak page, copy] in copy(page?.lines(for: page?.selection ?? []) ?? []) },
                accessibilityIdentifier: "disk.list",
                accessibilityLabel: { $0.accessibilityLabel }
            )
            .with { table in
                table.fillsProposal = true
                table.uniformHeight = true
                table.fold = { [weak page] id, open in page?.fold(id, open: open) ?? false }
            }
            if rows.isEmpty {
                VStack(spacing: 10) {
                    Text(verbatim: page.emptySentence).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).multilineTextAlignment(.center)
                    if page.section == .folders, page.scanned == nil, page.scanning == nil {
                        if page.root != nil {
                            Button("Scan") { page.scan() }.controlSize(.regular)
                        } else {
                            HStack {
                                Button("Choose Folder…") { page.chooseFolder() }.controlSize(.regular)
                                Button("Scan Home…") { page.scanHome() }.controlSize(.regular)
                            }
                            Text(verbatim: DiskPageModel.scanHomeHelp).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                                .multilineTextAlignment(.center).frame(maxWidth: 460)
                        }
                    }
                }
                .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
                .accessibilityIdentifier("disk.empty")
            }
        }
    }

    private func cell(_ row: DiskListRow, _ column: String?) -> AnyView {
        switch row {
        case .checkout(let checkout): AnyView(checkoutCell(checkout, column))
        case .cache(let cache): AnyView(cacheCell(cache, column))
        case .item(let item): AnyView(itemCell(item, column))
        case .change(let change): AnyView(changeCell(change, column))
        case .grew(let line): AnyView(grewCell(line, column))
        }
    }

    private func text(_ words: String, _ color: Color? = nil, mono: Bool = false) -> some View {
        Text(verbatim: words).font(.system(size: ChromeMetrics.text(12), design: mono ? .monospaced : .default)).foregroundStyle(color ?? theme.text)
            .lineLimit(1).truncationMode(.middle).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
    }

    private func bytes(_ value: Int64?, partial: Bool = false) -> String {
        guard let value else { return "" }
        return (partial ? "≥ " : "") + DiskBytes.text(value)
    }

    @ViewBuilder
    private func checkoutCell(_ row: DiskCheckoutRow, _ column: String?) -> some View {
        let figures = row.figures
        switch column {
        case "size":
            if let figures, let kept = figures.kept {
                text(bytes(figures.size) + " · " + DiskPageModel.keptAge(kept), theme.text3)
                    .help("As read \(DiskPageModel.day(kept)), at an earlier launch: shown until it is read again" as String)
            } else if let figures {
                text(bytes(figures.size, partial: figures.partial) + (figures.stale ? " ·" : ""), figures.size >= 10_000_000_000 ? theme.orangeText : theme.text)
                    .help(figures.stale ? "Changed since it was read: read again when shown" : "")
            } else {
                text(row.reading ? "reading…" : row.kind == .group ? "" : "not read yet", theme.text3)
            }
        case "frees":
            if let frees = figures?.frees {
                text(DiskBytes.text(frees), theme.text2)
            } else if row.kind == .checkout, let figures, figures.nested > 0 {
                text("—", theme.text3).help("It holds \(figures.nested) other checkout\(figures.nested == 1 ? "" : "s"), each counted on its own row: its group says what all of it frees" as String)
            } else {
                text("", nil)
            }
        case "build": text(figures.map { $0.build > 0 ? DiskBytes.text($0.build) : "" } ?? "", theme.text2)
        case "deps": text(figures.map { $0.dependencies > 0 ? DiskBytes.text($0.dependencies) : "" } ?? "", theme.text2)
        case "cache": text(figures.map { $0.cache > 0 ? DiskBytes.text($0.cache) : "" } ?? "", theme.text2)
        case "other": text(figures.map { $0.other > 0 ? DiskBytes.text($0.other) : "" } ?? "", theme.text2)
        case "shared": text(figures?.shared.map { $0 > 0 ? DiskBytes.text($0) : "" } ?? "", theme.text3)
        case "files": text(figures.map { $0.files.formatted(.number.locale(Locale(identifier: "en_US"))) } ?? "", theme.text2, mono: true)
        case "used": text(figures?.used.map { DiskPageModel.day($0) } ?? "", theme.text2)
        case "path": text(row.kind == .checkout ? DiskBytes.tilde(row.path, home: AppEnvironment.diskHome.path) : "", theme.text3)
        case "where":
            HStack(spacing: 4) {
                if row.checkout?.running == true {
                    Circle().fill(theme.orangeText).frame(width: 6, height: 6).help("Something runs in it")
                }
                Text(verbatim: row.whereText).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.tail)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 6)
        default:
            HStack(spacing: 6) {
                if row.kind == .group {
                    Image(systemName: row.folded ? "chevron.right" : "chevron.down").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.text3)
                    Text(verbatim: row.summary ?? row.name).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                    if row.summary == nil {
                        Text(verbatim: "\(row.count)").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                    }
                } else {
                    Image(systemName: row.checkout?.isMain == true ? "folder" : "arrow.triangle.branch").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    Text(verbatim: row.name).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 6)
            .help(row.kind == .checkout ? row.path : "")
        }
    }

    @ViewBuilder
    private func cacheCell(_ cache: DiskCacheRow, _ column: String?) -> some View {
        switch column {
        case "size":
            switch cache.state {
            case .measuring: text(cache.bytes.map { DiskBytes.text($0) + " …" } ?? "measuring…", theme.text3)
            case .unreadable: text(cache.sizeText, theme.text3)
            case .ranInTab: text(cache.sizeText + " · cleaned in a tab", theme.text2)
            case .measured: text(cache.sizeText, (cache.bytes ?? 0) >= 1_000_000_000 ? theme.orangeText : theme.text)
            }
        case "clean": text(cache.entry.clean.said(home: AppEnvironment.diskHome.path), cache.entry.clean.cleans ? theme.text2 : theme.text3, mono: Self.isCommand(cache.entry.clean))
        case "note": text(cache.entry.note, cache.entry.strong ? theme.orangeText : theme.text3)
        default: text(cache.entry.name)
        }
    }

    private static func isCommand(_ clean: DiskCacheClean) -> Bool {
        if case .command = clean { return true }
        return false
    }

    @ViewBuilder
    private func itemCell(_ item: DiskItemRow, _ column: String?) -> some View {
        switch column {
        case "size": text(item.sizeText, item.kind == .smaller ? theme.text3 : theme.text)
        case "class": text(item.classText ?? "", item.diskClass == .source || item.diskClass == .state ? theme.text3 : theme.text2)
        case "frees": text(item.freesText ?? "", theme.text2)
        case "share" where item.kind == .notRead || item.otherVolume:
            text("", nil)
        case "share":
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 2).fill(theme.text3.opacity(0.18))
                    RoundedRectangle(cornerRadius: 2).fill(theme.text2.opacity(0.6)).frame(width: max(1, proxy.size.width * item.share))
                }
            }
            .frame(height: 6).padding(.horizontal, 6)
            .help(Text(verbatim: "\(Int((item.share * 100).rounded()))% of the folder"))
        case "change":
            if let delta = item.delta, abs(delta) >= DiskHistory.threshold {
                text(DiskBytes.delta(delta), delta > 0 ? theme.orangeText : theme.text2, mono: true)
            } else if page.baseline != nil, item.delta == nil, item.kind == .folder {
                // Deeper than the earlier scan kept, or not in it: not known.
                text("—", theme.text3, mono: true)
            } else {
                text("", nil)
            }
        default:
            HStack(spacing: 6) {
                if item.ticked {
                    Image(systemName: "checkmark.circle.fill").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text)
                        .help(Text("Ticked for the review — ⌫ reviews the ticked rows, x unticks"))
                        .accessibilityIdentifier("disk.tick")
                }
                Image(systemName: Self.symbol(item)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                Text(verbatim: item.name).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(item.kind == .smaller || item.kind == .notRead ? theme.text3 : theme.text)
                    .lineLimit(1).truncationMode(.middle)
                if item.unreadable {
                    Text("not readable — macOS did not allow it").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                }
                if item.otherVolume {
                    Text("another volume — not read").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 6)
            .help(item.unread ? "Not all of it was read — past the scan's depth or its time: at least this much" : item.path)
        }
    }

    private static func symbol(_ item: DiskItemRow) -> String {
        switch item.kind {
        case .folder: item.otherVolume ? "externaldrive" : "folder"
        case .file: "doc"
        case .smaller: "ellipsis"
        case .notRead: "lock"
        }
    }

    @ViewBuilder
    private func grewCell(_ line: DiskGrowthRow, _ column: String?) -> some View {
        switch column {
        case "before": text(line.before.map { DiskBytes.text($0) } ?? "not listed", theme.text3)
        case "size": text(DiskBytes.text(line.now))
        case "change":
            if let delta = line.delta {
                text(DiskBytes.delta(delta), delta > 0 ? theme.orangeText : theme.text2, mono: true)
            } else {
                text("—", theme.text3, mono: true).help("Not listed at the checkpoint: its size now, no change said")
            }
        default: text(line.name, line.kind == .elsewhere ? theme.text2 : nil)
        }
    }

    @ViewBuilder
    private func changeCell(_ change: DiskChange, _ column: String?) -> some View {
        switch column {
        case "size": text(DiskBytes.text(change.size))
        case "change": text(DiskBytes.delta(change.delta) + (change.isNew ? " new" : ""), change.delta > 0 ? theme.orangeText : theme.text2, mono: true)
        default: text(change.path)
        }
    }
}
