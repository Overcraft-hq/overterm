import AppKit
import Overterm
import SwiftUI

/// Settings ▸ Browser ▸ Profiles (`browser.profiles`): each profile's name
/// and colour, Add Profile, and Delete — asked first, its data removed
/// (`BrowserProfileActions.delete`). Default is always first and stays.
struct BrowserProfilesEditor: View {
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    @State private var problem: String?

    var body: some View {
        let profiles = settings.browserProfiles
        VStack(alignment: .leading, spacing: 6) {
            ForEach(profiles) { profile in
                BrowserProfileRow(profile: profile, theme: theme, delete: { ask(delete: profile) })
            }
            if let problem {
                Text(verbatim: problem).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
            Button("Add Profile") {
                let used = Set(profiles.map(\.color))
                let color = BrowserProfile.Color.allCases.first { !used.contains($0) } ?? .blue
                BrowserProfileActions.add(profiles.count == 1 ? "Work" : "Profile", color: color)
            }
            .accessibilityIdentifier("browserProfilesAdd")
        }
        .frame(width: 420, alignment: .leading)
    }

    private func ask(delete profile: BrowserProfile) {
        let question = BrowserProfileActions.deleteQuestion(profile, openPages: BrowserProfileActions.openPages(profile.id))
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = question.title
        alert.informativeText = question.detail
        alert.addButton(withTitle: "Delete Profile").hasDestructiveAction = true
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        Task { @MainActor in
            if let error = await BrowserProfileActions.delete(profile.id) {
                problem = "“\(profile.name)” is gone from the list, but its data couldn't be removed: \(error.localizedDescription)"
            }
        }
    }
}

/// One profile: its colour, its name — typed over, saved when editing ends — and Delete.
private struct BrowserProfileRow: View {
    let profile: BrowserProfile
    @ObservedObject var theme: ChromeTheme
    let delete: () -> Void
    @State private var name = ""

    var body: some View {
        HStack(spacing: 8) {
            Menu {
                ForEach(BrowserProfile.Color.allCases, id: \.self) { color in
                    Button(color.label) { BrowserProfileActions.update(profile.id, color: color) }
                }
            } label: {
                Circle().fill(profile.color.swiftUI).frame(width: 12, height: 12)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .disabled(profile.isDefault)
            .help(profile.isDefault ? "Default's colour" : "Colour")
            if profile.isDefault {
                Text(verbatim: profile.name).foregroundStyle(theme.text)
                Text("the browser's data as it was").font(.caption).foregroundStyle(theme.dimText)
                Spacer()
            } else {
                TextField("Name", text: $name)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 200)
                    .onSubmit { BrowserProfileActions.update(profile.id, name: name) }
                    .onAppear { name = profile.name }
                    .onChange(of: profile.name) { _, new in name = new }
                Spacer()
                Button("Delete…", action: delete)
                    .accessibilityIdentifier("browserProfileDelete-\(profile.name)")
            }
        }
    }
}

/// `browser.agentProfile`'s control: the tab's current profile, or one by name.
struct BrowserAgentProfilePicker: View {
    let spec: SettingSpec
    @ObservedObject var settings: Settings

    var body: some View {
        Picker(
            "",
            selection: Binding(
                get: {
                    let chosen = settings.browserAgentProfile
                    return settings.browserProfiles.contains { $0.id == chosen } ? chosen : BrowserProfiles.agentFollowsTab
                },
                set: { settings.set(spec.key, .string($0), by: .settingsPage) })
        ) {
            Text("The tab's current profile").tag(BrowserProfiles.agentFollowsTab)
            Divider()
            ForEach(settings.browserProfiles) { Text(verbatim: $0.name).tag($0.id) }
        }
        .labelsHidden()
        .fixedSize()
    }
}

extension BrowserProfile.Color {
    var swiftUI: Color {
        let (red, green, blue) = rgb
        return Color(.sRGB, red: red, green: green, blue: blue)
    }
}
