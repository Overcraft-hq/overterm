import SwiftUI

/// Under Settings ▸ About's update switches (SET-U12): why updates aren't
/// checked when gh isn't installed or signed in — said once, here, not
/// again in red below — and, for an Overterm the Homebrew cask installed,
/// its upgrade line typed into a new tab, never run: Return is yours.
struct UpdateNotes: View {
    @ObservedObject var updates: UpdateChecker
    @ObservedObject var model: SettingsPageModel
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        let problem = updates.ghProblemNow
        let cask = updates.homebrewCask
        if problem != nil || cask != nil {
            VStack(alignment: .leading, spacing: 8) {
                if let problem {
                    Label(UpdateChecker.ghSaid(problem), systemImage: "exclamationmark.triangle")
                        .font(.callout)
                        .foregroundStyle(theme.orangeText)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("about.updates.gh")
                }
                if let cask {
                    HStack(spacing: 8) {
                        Text(verbatim: "Installed with Homebrew (\(cask)): \(UpdateChecker.brewUpgrade) updates it.")
                            .font(.callout)
                            .foregroundStyle(theme.dimText)
                            .fixedSize(horizontal: false, vertical: true)
                        Button("Upgrade in a Tab") { model.typeInNewTab(UpdateChecker.brewUpgrade) }
                            .fixedSize()
                            .help("Types \(UpdateChecker.brewUpgrade) into a new tab; nothing runs until you press Return" as String)
                            .accessibilityIdentifier("about.updates.brew")
                    }
                }
            }
            .frame(maxWidth: 640, alignment: .leading)
        }
    }
}
