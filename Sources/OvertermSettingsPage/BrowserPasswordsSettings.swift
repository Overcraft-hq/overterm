import AppKit
import Overterm
import SwiftUI
import UniformTypeIdentifiers

/// Settings ▸ Browser ▸ Passwords (R3): a profile's saved logins — site
/// and name; a password shown or copied only once unlocked (Touch ID or
/// the account's password), copied with the concealed marks so no
/// clipboard history keeps it and cleared after 90 s —, hidden again when
/// the lock locks, Edit (unlocked first) and Delete, the sites never saved,
/// and Import from a password export's CSV, read in memory.
struct BrowserPasswordsSettings: View {
    @ObservedObject var logins: BrowserLogins
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    /// Locked again — the screen, sleep, idle: what was shown is hidden.
    @ObservedObject var lock: BrowserLoginLock = .shared
    @State private var profile = BrowserProfile.defaultID
    @State private var revealed: [UUID: String] = [:]
    @State private var editing: BrowserLogin?
    @State private var problem: String?
    @State private var note: String?
    @State private var importedFile: URL?
    @State private var filter = ""

    var body: some View {
        let profiles = settings.browserProfiles
        let shown = logins.logins(profile: profile).filter {
            filter.isEmpty || $0.origin.shown.localizedCaseInsensitiveContains(filter) || $0.username.localizedCaseInsensitiveContains(filter)
        }
        VStack(alignment: .leading, spacing: ChromeSpace.regular) {
            HStack {
                Text("Saved Passwords").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
                Spacer()
                Button("Import from CSV…") {
                    // Writes many passwords at once: unlocked first.
                    Task { @MainActor in if await lock.unlock(reason: "import passwords") { pickImport() } }
                }
                .disabled(!settings.browserPasswords)
                .accessibilityIdentifier("browserPasswordsImport")
            }
            Text(
                "Each password is in your keychain; this list keeps the site and name. Until Overterm is signed with a real identity, they live in your login keychain like Safari's older items — backed up with it, and another program may ask macOS for one, which you'd be asked to allow. Showing, copying, editing or importing asks for Touch ID or your password first. No agent can read, list or fill them."
            )
            .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            if profiles.count > 1 {
                Picker("Profile", selection: $profile) {
                    ForEach(profiles) { Text(verbatim: $0.name).tag($0.id) }
                }
                .frame(width: 260)
            }
            if let problem {
                Text(verbatim: problem).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
            if let note {
                VStack(alignment: .leading, spacing: ChromeSpace.tight) {
                    Text(verbatim: note).font(.callout).fixedSize(horizontal: false, vertical: true)
                    if let importedFile {
                        Button("Show the CSV in Finder") { NSWorkspace.shared.activateFileViewerSelecting([importedFile]) }
                    }
                }
                .padding(ChromeSpace.regular)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.orange.opacity(0.14)))
                .accessibilityIdentifier("browserPasswordsImportNote")
            }
            if logins.logins(profile: profile).count > 8 {
                TextField("Filter", text: $filter).textFieldStyle(.roundedBorder).frame(width: 260)
            }
            if shown.isEmpty {
                Text(filter.isEmpty ? "None saved." : "None match.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
            }
            ForEach(shown) { login in
                BrowserPasswordRow(
                    login: login, password: revealed[login.id], theme: theme,
                    reveal: { reveal(login) }, hide: { revealed[login.id] = nil }, copy: { copy(login) },
                    edit: { edit(login) }, delete: { delete(login) })
                Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
            }
            let never = logins.index.neverSave[profile] ?? []
            if !never.isEmpty {
                Text("Never Saved").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.dimText).padding(.top, ChromeSpace.small)
                ForEach(never, id: \.self) { key in
                    HStack {
                        Text(verbatim: BrowserLoginOrigin(key: key)?.shown ?? key).foregroundStyle(theme.text)
                        Spacer()
                        Button {
                            if !logins.allowSaving(key, profile: profile) { problem = "Overterm's list of saved sites couldn't be written." }
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                        }
                        .buttonStyle(.borderless)
                        .help("Offer to save passwords for this site again")
                    }
                }
            }
        }
        .padding(.top, ChromeSpace.small)
        .onAppear { if !profiles.contains(where: { $0.id == profile }) { profile = BrowserProfile.defaultID } }
        .onDisappear { revealed = [:] }
        .onChange(of: profile) { _, _ in revealed = [:] }
        .onChange(of: lock.state) { _, state in if state.unlockedAt == nil { revealed = [:] } }
        .sheet(item: $editing) { login in
            BrowserPasswordEditor(login: login, theme: theme) { username, password in
                if !logins.update(login.id, username: username, password: password) {
                    problem = "The change couldn't be kept — the keychain or Overterm's list of saved sites refused it. Nothing changed."
                }
                revealed[login.id] = nil
                editing = nil
            } cancel: {
                editing = nil
            }
        }
    }

    private func reveal(_ login: BrowserLogin) {
        Task { @MainActor in
            guard await BrowserLoginLock.shared.unlock(reason: "show the saved password for \(login.origin.shown)") else { return }
            revealed[login.id] = logins.password(for: login) ?? ""
        }
    }

    private func copy(_ login: BrowserLogin) {
        Task { @MainActor in
            guard await BrowserLoginLock.shared.unlock(reason: "copy the saved password for \(login.origin.shown)"), let password = logins.password(for: login)
            else { return }
            // Concealed and Overterm's own: no clipboard history keeps it,
            // and it is cleared in 90 seconds unless something else was copied.
            BrowserLoginClipboard.copy(password)
        }
    }

    /// Edit… changes a password: unlocked first.
    private func edit(_ login: BrowserLogin) {
        Task { @MainActor in
            guard await lock.unlock(reason: "edit the saved password for \(login.origin.shown)") else { return }
            editing = login
        }
    }

    private func delete(_ login: BrowserLogin) {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Delete the saved password for \(login.username.isEmpty ? login.origin.shown : "“\(login.username)” on \(login.origin.shown)")?"
        alert.informativeText = "It is removed from your keychain. It can't be undone."
        alert.addButton(withTitle: "Delete").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        revealed[login.id] = nil
        if !logins.delete(login.id) {
            problem = "The password is gone from the keychain, but Overterm's list of saved sites couldn't be written: it may show again."
        }
    }

    /// A password export, read once in memory — never copied — its count
    /// shown before anything is kept, then the note to delete it.
    private func pickImport() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.commaSeparatedText, .plainText]
        panel.message = "Pick a password export: Chrome's, Brave's, Safari's or 1Password's CSV"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        problem = nil
        note = nil
        importedFile = nil
        let parsed: Result<BrowserLoginCSV.Result, BrowserLoginCSV.Failure>
        do {
            parsed = BrowserLoginCSV.parse(try Data(contentsOf: url))
        } catch {
            problem = "Couldn't read \(url.lastPathComponent): \(error.localizedDescription)"
            return
        }
        switch parsed {
        case .failure(.notAPasswordExport):
            problem = "\(url.lastPathComponent) isn't a password export: it has no url and password columns."
        case .failure(.unreadable):
            problem = "\(url.lastPathComponent) isn't text Overterm can read."
        case .success(let result):
            let profileName = settings.browserProfiles.first { $0.id == profile }?.name ?? "Default"
            let alert = NSAlert()
            alert.messageText = "Import \(result.rows.count) password\(result.rows.count == 1 ? "" : "s") from \(result.format.rawValue)?"
            var detail = "Into the profile “\(profileName)”, each into your keychain. A site and name already saved takes the file's password."
            if result.skipped > 0 { detail += " \(result.skipped) row\(result.skipped == 1 ? "" : "s") without a web address or a password are passed over." }
            alert.informativeText = detail
            alert.addButton(withTitle: "Import")
            alert.addButton(withTitle: "Cancel")
            guard !result.rows.isEmpty, alert.runModal() == .alertFirstButtonReturn else {
                if result.rows.isEmpty { problem = "\(url.lastPathComponent) holds no web logins." }
                return
            }
            let rows = result.rows
            let target = profile
            Task { @MainActor in
                let said = await logins.importRows(rows, profile: target)
                var words = "Imported \(said.added) new, \(said.updated) updated."
                if said.indexFailed {
                    words = "Overterm's list of saved sites couldn't be written, so no new login was kept (\(said.updated) updated)."
                } else if said.failed > 0 {
                    words += " \(said.failed) couldn't be kept in the keychain."
                }
                words +=
                    " Now delete \(url.lastPathComponent) and empty the Trash: it holds every one of those passwords as plain text, readable by anything you run. Overterm kept no copy."
                note = words
                importedFile = url
            }
        }
    }
}

/// One login: site, name, the password hidden or shown, its buttons.
private struct BrowserPasswordRow: View {
    let login: BrowserLogin
    let password: String?
    @ObservedObject var theme: ChromeTheme
    let reveal: () -> Void
    let hide: () -> Void
    let copy: () -> Void
    let edit: () -> Void
    let delete: () -> Void

    var body: some View {
        HStack(spacing: ChromeSpace.regular) {
            VStack(alignment: .leading, spacing: ChromeSpace.hair) {
                Text(verbatim: login.origin.shown).foregroundStyle(theme.text)
                Text(verbatim: login.username.isEmpty ? "(no name)" : login.username).font(.caption).foregroundStyle(theme.dimText)
            }
            .frame(width: 220, alignment: .leading)
            Text(verbatim: password ?? "••••••••")
                .font(.system(.body, design: .monospaced))
                .textSelection(.disabled)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(password == nil ? "Show" : "Hide") { password == nil ? reveal() : hide() }
            Button("Copy", action: copy)
            Button("Edit…", action: edit)
            Button(role: .destructive, action: delete) { Image(systemName: "trash") }.help("Delete")
        }
        .buttonStyle(.borderless)
        .controlSize(.small)
    }
}

/// Edit: the name, and a new password (left empty, the saved one stays).
private struct BrowserPasswordEditor: View {
    let login: BrowserLogin
    @ObservedObject var theme: ChromeTheme
    let save: (String, String?) -> Void
    let cancel: () -> Void
    @State private var username = ""
    @State private var password = ""

    var body: some View {
        VStack(alignment: .leading, spacing: ChromeSpace.regular) {
            Text(verbatim: login.origin.shown).font(.headline)
            TextField("Name", text: $username).textFieldStyle(.roundedBorder)
            SecureField("New password — empty keeps the saved one", text: $password).textFieldStyle(.roundedBorder)
            HStack {
                Spacer()
                Button("Cancel", action: cancel).keyboardShortcut(.cancelAction)
                Button("Save") { save(username, password.isEmpty ? nil : password) }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(ChromeSpace.section)
        .frame(width: 360)
        .onAppear { username = login.username }
    }
}
