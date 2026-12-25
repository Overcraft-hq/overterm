import AppKit
import Overterm
import SwiftUI

/// Settings ▸ Browser ▸ Import (daily driver): history and bookmarks from
/// Chrome, Brave, Arc, Edge or Safari — on the press, after the question
/// names the folder it reads — into the Overterm profile picked. Safari's
/// needs Full Disk Access; refused, it says how to give it, or to import
/// Safari's own export. Never cookies or passwords.
struct BrowserImportSettings: View {
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    @State private var profile = BrowserProfile.defaultID
    @State private var status: String?
    @State private var running = false

    var body: some View {
        VStack(alignment: .leading, spacing: ChromeSpace.small) {
            Text("Import").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
            let profiles = settings.browserProfiles
            if BrowserProfiles.showsProfiles(profiles) {
                Picker("Into profile", selection: $profile) {
                    ForEach(profiles) { Text(verbatim: $0.name).tag($0.id) }
                }
                .pickerStyle(.menu)
                .fixedSize()
                .accessibilityIdentifier("browserImportProfile")
            }
            HStack(spacing: ChromeSpace.small) {
                Text("Import History from").foregroundStyle(theme.text)
                ForEach(BrowserImport.Source.allCases, id: \.self) { source in
                    Button("\(source.title)…" as String) { ask(source) }
                        .disabled(running)
                        .accessibilityIdentifier("browserImport-\(source.rawValue)")
                }
            }
            Button("Import an Exported File…") { chooseExport() }
                .disabled(running)
                .accessibilityIdentifier("browserImportFile")
            Text(
                "Bookmarks come too, into Saved. Only what you import is read, after you see which folder; cookies and passwords never. Safari's needs Full Disk Access, or its own export (File ▸ Export Browsing Data…)."
            )
            .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            if running { ProgressView().controlSize(.small) }
            if let status {
                Text(verbatim: status).font(.caption).foregroundStyle(theme.text).fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("browserImportStatus")
            }
        }
        .padding(.top, ChromeSpace.small)
    }

    private var since: Date { BrowserHistory.retentionCutoff(days: settings.browserHistoryDays, now: Date()) }

    private var profileName: String { BrowserProfiles.profile(profile, in: settings.browserProfiles).name }

    /// A browser's button: its profiles found, the question put, then the import.
    private func ask(_ source: BrowserImport.Source) {
        let home = AppEnvironment.browserImportHome
        let found = BrowserImporter.profiles(source, home: home)
        guard !found.isEmpty else {
            status = "No \(source.title) profile was found in \(source.root(home: home).path)."
            return
        }
        let alert = NSAlert()
        alert.messageText = BrowserImportSheet.title(source)
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.alignment = .leading
        let popup = NSPopUpButton()
        for profile in found { popup.addItem(withTitle: profile.name) }
        let history = NSButton(checkboxWithTitle: "History", target: nil, action: nil)
        history.state = settings.browserHistoryEnabled ? .on : .off
        history.isEnabled = settings.browserHistoryEnabled
        if !settings.browserHistoryEnabled { history.toolTip = "History is off in Settings ▸ Browser." }
        let bookmarks = NSButton(checkboxWithTitle: "Bookmarks, into Saved", target: nil, action: nil)
        bookmarks.state = .on
        if found.count > 1 { stack.addArrangedSubview(popup) }
        stack.addArrangedSubview(history)
        stack.addArrangedSubview(bookmarks)
        stack.frame = NSRect(x: 0, y: 0, width: 320, height: found.count > 1 ? 80 : 50)
        alert.accessoryView = stack
        func describe() {
            let picked = found[max(popup.indexOfSelectedItem, 0)]
            alert.informativeText = BrowserImportSheet.detail(
                picked, history: history.state == .on, bookmarks: bookmarks.state == .on, home: home, into: profileName)
        }
        describe()
        // The question follows the profile picked and the boxes ticked.
        popup.removeAllItems()
        for picked in found { popup.menu?.addItem(ClosureMenuItem(picked.name) { describe() }) }
        let watcher = ClosureMenuItem("") { describe() }
        for box in [history, bookmarks] {
            box.target = watcher
            box.action = watcher.action
        }
        alert.addButton(withTitle: "Import")
        alert.addButton(withTitle: "Cancel")
        let into = profile
        let days = since
        let done: (NSApplication.ModalResponse) -> Void = { response in
            withExtendedLifetime(watcher) {}
            guard response == .alertFirstButtonReturn else { return }
            let picked = found[max(popup.indexOfSelectedItem, 0)]
            let plan = BrowserImporter.Plan(
                source: source, history: history.state == .on ? picked.history : nil, bookmarks: bookmarks.state == .on ? picked.bookmarks : nil,
                profile: into, since: days)
            running = true
            status = nil
            BrowserImporter.run(plan) { outcome in
                running = false
                switch outcome {
                case .success(let result): status = result.sentence
                case .failure(.noAccess): askFullDiskAccess()
                case .failure(let failure): status = failure.sentence
                }
            }
        }
        if let window = NSApp.keyWindow {
            alert.beginSheetModal(for: window) { response in MainActor.assumeIsolated { done(response) } }
        } else {
            done(alert.runModal())
        }
    }

    /// Safari refused: how to give Full Disk Access, or its own export instead.
    private func askFullDiskAccess() {
        let alert = NSAlert()
        alert.messageText = "Safari's history needs Full Disk Access"
        alert.informativeText = BrowserImport.fullDiskAccessHelp
        alert.addButton(withTitle: "Open Privacy Settings")
        alert.addButton(withTitle: "Import an Exported File…")
        alert.addButton(withTitle: "Cancel")
        let handle: (NSApplication.ModalResponse) -> Void = { response in
            switch response {
            case .alertFirstButtonReturn:
                if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles") { NSWorkspace.shared.open(url) }
                status = "Once Overterm has Full Disk Access, press Safari… again."
            case .alertSecondButtonReturn:
                chooseExport()
            default:
                status = nil
            }
        }
        if let window = NSApp.keyWindow {
            alert.beginSheetModal(for: window) { response in MainActor.assumeIsolated { handle(response) } }
        } else {
            handle(alert.runModal())
        }
    }

    /// Safari's export (a zip, its History.json) or any browser's bookmarks HTML.
    private func chooseExport() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.zip, .json, .html]
        panel.allowsMultipleSelection = false
        panel.message = "Pick Safari's export (File ▸ Export Browsing Data…), its History.json, or a bookmarks HTML file."
        panel.prompt = "Import"
        guard panel.runModal() == .OK, let file = panel.url else { return }
        running = true
        status = nil
        BrowserImporter.runExport(file, profile: profile, since: since) { outcome in
            running = false
            switch outcome {
            case .success(let result): status = result.sentence
            case .failure(let failure): status = failure.sentence
            }
        }
    }
}
