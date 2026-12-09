import SwiftUI

/// Activity ▸ Disk (`4`): the header with the free space and the parts —
/// Caches, Big Files —, the low-disk banner with what could go, Big Files'
/// folder and its crumbs, then the list (`ResourceTable`), its verbs the
/// rows' right-click menu, and what the last verb said under it.
package struct ActivityDiskView: View {
    @ObservedObject package var page: ActivityPageModel
    @ObservedObject package var disk: ActivityDiskModel
    @ObservedObject package var space: DiskSpaceGuard
    @ObservedObject package var theme: ChromeTheme
    /// ⌘C: the selection, as the window copies it.
    package let copy: ([String]) -> Void
    /// The list given the keyboard back (the filter's ↩ and Esc).
    package var focusList: () -> Void = {}

    @FocusState private var filterFocused: Bool

    package init(
        page: ActivityPageModel, disk: ActivityDiskModel, space: DiskSpaceGuard = .shared, theme: ChromeTheme, copy: @escaping ([String]) -> Void,
        focusList: @escaping () -> Void = {}
    ) {
        self._page = ObservedObject(wrappedValue: page)
        self._disk = ObservedObject(wrappedValue: disk)
        self._space = ObservedObject(wrappedValue: space)
        self._theme = ObservedObject(wrappedValue: theme)
        self.copy = copy
        self.focusList = focusList
    }

    package var body: some View {
        VStack(spacing: 0) {
            header
            Rectangle().fill(theme.border).frame(height: 1)
            if space.level != .ok, let free = space.space {
                lowBanner(free)
                Rectangle().fill(theme.border).frame(height: 1)
            }
            if disk.part == .bigFiles {
                folderBar
                Rectangle().fill(theme.border).frame(height: 1)
            }
            list
            if let said = disk.said {
                Rectangle().fill(theme.border).frame(height: 1)
                Text(verbatim: said).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1)
                    .padding(.horizontal, 14).frame(height: ChromeMetrics.row(26)).frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("activity.disk.said")
            } else if let keySaid = page.keySaid {
                Rectangle().fill(theme.border).frame(height: 1)
                Text(verbatim: keySaid).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).lineLimit(1)
                    .padding(.horizontal, 14).frame(height: ChromeMetrics.row(26)).frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityIdentifier("activity.keySaid")
            }
        }
        .onChange(of: page.focusFilter) { _, _ in filterFocused = true }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activity.disk")
    }

    // MARK: The header

    private var header: some View {
        HStack(spacing: 10) {
            Text("Disk").font(.system(size: ChromeMetrics.text(14), weight: .semibold)).foregroundStyle(theme.text)
            if let free = space.space {
                Text(verbatim: free.said).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(space.level == .ok ? theme.text2 : theme.orangeText).lineLimit(1)
                    .layoutPriority(-1)
                    .accessibilityIdentifier("activity.disk.free")
            }
            Spacer(minLength: 8)
            Picker("", selection: $disk.part) {
                ForEach(ActivityDiskModel.Part.allCases) { part in Text(part.title).tag(part) }
            }
            .pickerStyle(.segmented).labelsHidden().fixedSize().controlSize(.small)
            .help("What tools can clean for you, or what takes space in a folder — only you decide about that")
            .accessibilityIdentifier("activity.disk.part")
            if disk.part == .caches {
                if let reclaimable = disk.reclaimableText {
                    Text(verbatim: reclaimable).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                        .help("What the caches' Clean would free together, as measured — at most, where a tool keeps part of its cache; each asked on its own")
                        .accessibilityIdentifier("activity.disk.reclaimable")
                }
                Button("Measure Again") { disk.measure() }.controlSize(.small)
                    .help("Every cache's size read again, four at a time, each walk at most 30 s")
            } else {
                Toggle(isOn: $disk.showsChanges) {
                    Text("Changes").font(.system(size: ChromeMetrics.text(11.5)))
                }
                .toggleStyle(.checkbox).controlSize(.small)
                .disabled(disk.scanned == nil)
                .help("The folders that grew or shrank by 100 MB or more since an earlier scan of this folder — a day old or more when there is one")
                .accessibilityIdentifier("activity.disk.changes")
            }
            filterField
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

    private var filterField: some View {
        HStack(spacing: 4) {
            Image(systemName: "line.3.horizontal.decrease").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            TextField("Filter  /", text: Binding(get: { page.filter(.disk) }, set: { page.setFilter($0, for: .disk) }))
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
                .focused($filterFocused)
                .onSubmit { focusList() }
                .onExitCommand {
                    page.setFilter("", for: .disk)
                    focusList()
                }
                .accessibilityIdentifier("activity.disk.filter")
        }
        .padding(.horizontal, 8)
        .frame(minWidth: 110, idealWidth: 180, maxWidth: 180, minHeight: 24, maxHeight: 24)
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .help("Names and paths containing the words")
    }

    /// Under the threshold (`activity.lowDiskGB`): said, with the caches
    /// that could go — nothing goes on its own.
    private func lowBanner(_ free: DiskSpace) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(theme.orangeText)
            Text(verbatim: Self.lowSentence(free: free, level: space.level, thresholdGB: Settings.shared.activityLowDiskGB, suggestions: disk.suggestions))
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text).lineLimit(2)
            Spacer(minLength: 4)
            if disk.part != .caches {
                Button("Show Caches") { disk.part = .caches }.controlSize(.small)
            }
        }
        .padding(.horizontal, 14).padding(.vertical, 6)
        .background(theme.orangeText.opacity(0.12))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("activity.disk.low")
    }

    /// The banner's words: how much is free against the threshold, and
    /// the three largest caches that could go. Pure.
    package nonisolated static func lowSentence(free: DiskSpace, level: DiskLevel, thresholdGB: Double, suggestions: [DiskCacheRow]) -> String {
        let threshold = DiskBytes.text(Int64(thresholdGB * 1_000_000_000))
        var words = "\(level == .critical ? "Critically low" : "Low") disk: \(DiskBytes.text(free.free)) available, under \(threshold)."
        let named = suggestions.compactMap { row in row.bytes.map { "\(row.entry.name) \(DiskBytes.text($0))" } }
        words += named.isEmpty ? " Big Files shows what takes space." : " Could go: " + named.joined(separator: ", ") + " — each asked first."
        return words
    }

    // MARK: Big Files' folder

    private var folderBar: some View {
        HStack(spacing: 6) {
            if disk.scanned != nil, !disk.showsChanges {
                ForEach(Array(disk.crumbs.enumerated()), id: \.offset) { index, crumb in
                    if index > 0 { Image(systemName: "chevron.right").font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3) }
                    Button {
                        disk.open(crumb.path)
                    } label: {
                        Text(verbatim: crumb.name).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(index == disk.crumbs.count - 1 ? theme.text : theme.text2)
                    }
                    .buttonStyle(.plain)
                }
            } else {
                Text(verbatim: disk.root.map { DiskBytes.tilde($0, home: AppEnvironment.diskHome.path) } ?? "No checkout in this tab")
                    .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
            }
            if let scanning = disk.scanning {
                ProgressView().controlSize(.small)
                Text(verbatim: "\(scanning.files.formatted(.number.locale(Locale(identifier: "en_US")))) files · \(DiskBytes.text(scanning.bytes))")
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    .accessibilityIdentifier("activity.disk.scanning")
            }
            Spacer(minLength: 8)
            Button("Choose Folder…") { disk.chooseFolder() }.controlSize(.small).disabled(disk.scanning != nil)
            Button("Scan Home…") { disk.scanHome() }.controlSize(.small).disabled(disk.scanning != nil)
                .help(ActivityDiskModel.scanHomeHelp)
                .accessibilityIdentifier("activity.disk.scanHome")
            if disk.scanning != nil {
                Button("Stop") { disk.stopScan() }.controlSize(.small)
            } else {
                Button(disk.scanned == nil ? "Scan" : "Scan Again") { disk.scan() }.controlSize(.small)
                    .disabled(disk.root == nil)
                    .help("Ranks the folder's folders and files by size on disk: off the main thread, at most 3 minutes, never into a link, another volume or a folder macOS protects")
                    .accessibilityIdentifier("activity.disk.scan")
            }
        }
        .lineLimit(1)
        .padding(.horizontal, 14)
        .frame(height: ChromeMetrics.row(30))
    }

    // MARK: The list

    private var list: some View {
        let rows = disk.rows(filter: page.filter(.disk))
        let disk = disk
        return ZStack {
            ResourceTable(
                rows: rows, selection: Binding(get: { disk.selection }, set: { disk.selection = $0 }), columns: disk.columns,
                sort: Binding(get: { disk.sort }, set: { disk.sort = $0 }),
                cell: { row, column in cell(row, column?.id) },
                verbs: { [weak disk] ids in disk?.verbs(for: ids) ?? [] }, copy: { [weak disk, copy] in copy(disk?.lines(for: disk?.selection ?? []) ?? []) },
                accessibilityIdentifier: "activity.disk.list",
                accessibilityLabel: { $0.accessibilityLabel }
            )
            .with { table in
                table.fillsProposal = true
                table.uniformHeight = true
            }
            if rows.isEmpty {
                VStack(spacing: 10) {
                    Text(verbatim: disk.emptySentence).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).multilineTextAlignment(.center)
                    if disk.part == .bigFiles, disk.scanned == nil, disk.scanning == nil {
                        if disk.root != nil {
                            Button("Scan") { disk.scan() }.controlSize(.regular)
                        } else {
                            HStack {
                                Button("Choose Folder…") { disk.chooseFolder() }.controlSize(.regular)
                                Button("Scan Home…") { disk.scanHome() }.controlSize(.regular)
                            }
                            Text(verbatim: ActivityDiskModel.scanHomeHelp).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                                .multilineTextAlignment(.center).frame(maxWidth: 460)
                        }
                    }
                }
                .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
                .accessibilityIdentifier("activity.disk.empty")
            }
        }
    }

    private func cell(_ row: DiskListRow, _ column: String?) -> AnyView {
        switch row {
        case .cache(let cache): AnyView(cacheCell(cache, column))
        case .item(let item): AnyView(itemCell(item, column))
        case .change(let change): AnyView(changeCell(change, column))
        }
    }

    private func text(_ words: String, _ color: Color? = nil, mono: Bool = false) -> some View {
        Text(verbatim: words).font(.system(size: ChromeMetrics.text(12), design: mono ? .monospaced : .default)).foregroundStyle(color ?? theme.text)
            .lineLimit(1).truncationMode(.middle).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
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
            } else if disk.baseline != nil, item.delta == nil, item.kind == .folder {
                // Deeper than the earlier scan kept, or not in it: not known.
                text("—", theme.text3, mono: true)
            } else {
                text("", nil)
            }
        default:
            HStack(spacing: 6) {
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
    private func changeCell(_ change: DiskChange, _ column: String?) -> some View {
        switch column {
        case "size": text(DiskBytes.text(change.size))
        case "change": text(DiskBytes.delta(change.delta) + (change.isNew ? " new" : ""), change.delta > 0 ? theme.orangeText : theme.text2, mono: true)
        default: text(change.path)
        }
    }
}
