import AppKit
import Overterm
import SwiftUI
import UniformTypeIdentifiers

/// Settings ▸ Browser ▸ Extensions: the person's list — add a folder or a
/// `.zip`, turn each on or off, the sites it may read (each taken back
/// with ×), Private Pages, Remove. Below macOS 15.4 only the sentence that
/// says why there is none.
struct BrowserExtensionsSettings: View {
    @ObservedObject var extensions: BrowserExtensions
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !BrowserExtensions.isAvailable {
                Text("Web extensions need macOS 15.4 or later.")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                    .accessibilityIdentifier("browserExtensionsUnavailable")
            } else {
                HStack {
                    Text("Extensions").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
                    Spacer()
                    Button("Add Extension…") { pick() }
                        .disabled(!settings.browserExtensions)
                        .accessibilityIdentifier("browserExtensionsAdd")
                }
                Text(
                    "A folder holding manifest.json, or its .zip — loaded as it is, nothing downloaded. An extension is code from outside: it asks before it reads a site, and you answer for every tab's browser."
                )
                .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
                if let problem {
                    Text(verbatim: problem).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
                }
                if extensions.entries.isEmpty {
                    Text("None added.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
                }
                ForEach(extensions.entries) { entry in
                    BrowserExtensionRow(entry: entry, extensions: extensions, theme: theme)
                    Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
                }
            }
        }
        .padding(.top, 6)
    }

    private func pick() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = true
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.zip, .folder]
        panel.message = "Pick a web extension's folder (holding manifest.json) or its .zip"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        Task { @MainActor in
            problem = nil
            let summary = BrowserExtensionManifest.read(folder: url)
            var turnOn = true
            if case .success(let manifest) = summary {
                let alert = NSAlert()
                alert.messageText = "Turn on “\(manifest.name)”?"
                let permissions = manifest.permissions.isEmpty ? "nothing beyond its own pages" : manifest.permissions.joined(separator: ", ")
                alert.informativeText =
                    "It asks to use \(permissions), and to read and change \(manifest.sitesSummary) — each site asked the first time it needs it."
                alert.addButton(withTitle: "Turn On")
                alert.addButton(withTitle: "Add Turned Off")
                turnOn = alert.runModal() == .alertFirstButtonReturn
            }
            if case .failure(let error) = await extensions.add(url, turnOn: turnOn) { problem = error.errorDescription }
        }
    }
}

private struct BrowserExtensionRow: View {
    let entry: BrowserExtensions.Entry
    @ObservedObject var extensions: BrowserExtensions
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(verbatim: entry.manifest?.name ?? entry.record.name)
                            .font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                        if let version = entry.manifest?.version, !version.isEmpty {
                            Text(verbatim: version).font(.caption).foregroundStyle(theme.dimText)
                        }
                    }
                    Text(verbatim: entry.record.archive ?? entry.record.path).font(.system(size: ChromeMetrics.text(10), design: .monospaced))
                        .foregroundStyle(theme.dimText).lineLimit(1).truncationMode(.middle).help(entry.record.path)
                }
                Spacer()
                Toggle(
                    "On",
                    isOn: Binding(
                        get: { entry.record.enabled && !entry.held },
                        set: { on in Task { await extensions.setEnabled(entry.id, on) } })
                )
                .toggleStyle(.switch).labelsHidden()
                .accessibilityLabel("Turn \(entry.record.name) on" as String)
            }
            if entry.held {
                note("Changed outside Overterm, so it is off and its sites were not kept. Turn it on to use it again.", .orange)
            }
            if let problem = entry.problem { note(problem, .red) }
            if !entry.newPermissions.isEmpty {
                HStack {
                    note("Now also asks for \(entry.newPermissions.joined(separator: ", ")).", .orange)
                    Button("Allow") { Task { await extensions.setEnabled(entry.id, true) } }.controlSize(.small)
                }
            }
            if let manifest = entry.manifest {
                fact("Uses", manifest.permissions.isEmpty ? "—" : manifest.permissions.joined(separator: ", "))
                fact("Asks for", manifest.sitesSummary)
            }
            if !entry.commands.isEmpty { fact("Keys", entry.commands.joined(separator: "; ")) }
            sites
            HStack(spacing: 8) {
                Toggle(
                    "Allow in Private Pages",
                    isOn: Binding(
                        get: { entry.record.inPrivatePages },
                        set: { on in Task { await extensions.setInPrivatePages(entry.id, on) } })
                )
                .toggleStyle(.checkbox).disabled(entry.held || !entry.record.enabled)
                Spacer()
                if entry.manifest?.sites.isEmpty == false, !entry.record.grants.contains(where: { $0.pattern == "<all_urls>" }) {
                    Button("Allow on Every Website…") { askAllSites() }.controlSize(.small).disabled(!entry.running)
                }
                if entry.manifest?.hasOptions == true {
                    Button("Options") { extensions.openOptions(entry.id) }.controlSize(.small).disabled(!entry.running)
                }
                Button("Reload") { Task { await extensions.reloadFromDisk(entry.id) } }.controlSize(.small).disabled(!entry.running)
                Button("Remove…") { askRemove() }.controlSize(.small)
            }
        }
        .padding(.vertical, 6)
    }

    @ViewBuilder private var sites: some View {
        let grants = entry.record.grants.filter { $0.isLive(at: Date()) }
        if !grants.isEmpty || !entry.record.denied.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(grants, id: \.pattern) { grant in
                    siteRow(
                        grant.pattern == "<all_urls>" ? "Every website" : grant.pattern,
                        grant.until.map { "until \($0.formatted(date: .abbreviated, time: .shortened))" } ?? "always", pattern: grant.pattern)
                }
                ForEach(entry.record.denied, id: \.self) { site in siteRow(site, "not allowed", pattern: site) }
            }
        }
    }

    private func siteRow(_ site: String, _ how: String, pattern: String) -> some View {
        HStack(spacing: 6) {
            Text(verbatim: site).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text)
            Text(verbatim: how).font(.caption).foregroundStyle(theme.dimText)
            Button {
                extensions.revoke(entry.id, pattern: pattern)
            } label: {
                Image(systemName: "xmark.circle.fill")
            }
            .buttonStyle(.borderless).help("Forget this answer").accessibilityLabel("Forget \(site)" as String)
        }
    }

    private func fact(_ label: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(label).font(.caption).foregroundStyle(theme.dimText).frame(width: 60, alignment: .leading)
            Text(verbatim: value).font(.caption).foregroundStyle(theme.text).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func note(_ text: String, _ color: Color) -> some View {
        Text(verbatim: text).font(.caption).foregroundStyle(color).fixedSize(horizontal: false, vertical: true)
    }

    private func askAllSites() {
        let alert = NSAlert()
        alert.messageText = "Allow “\(entry.record.name)” on every website?"
        alert.informativeText =
            "It could read and change every page you open in Overterm's browser, signed in as you, without asking again. Sites you said no to stay no."
        alert.addButton(withTitle: "Allow on Every Website")
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn { extensions.grantAllSites(entry.id) }
    }

    private func askRemove() {
        let alert = NSAlert()
        alert.messageText = "Remove “\(entry.record.name)”?"
        alert.informativeText =
            entry.record.archive == nil
            ? "Its storage and the sites you allowed go; its folder stays where it is. It can't be undone."
            : "Its storage, the sites you allowed and the copy opened from its .zip go. It can't be undone."
        alert.addButton(withTitle: "Remove").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        if alert.runModal() == .alertFirstButtonReturn { Task { await extensions.remove(entry.id) } }
    }
}
