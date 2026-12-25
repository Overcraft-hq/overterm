import AppKit
import Overterm
import SwiftUI

/// Settings ▸ Browser's default-browser line: whether macOS opens web links
/// here, and Make Overterm the Default Browser — macOS asks the person.
struct BrowserDefaultSettings: View {
    @ObservedObject var theme: ChromeTheme
    @State private var isDefault = BrowserDefault.isDefault
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Default Browser").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
            HStack {
                Text(isDefault ? "Overterm opens web links from other apps." : "Another browser opens web links from other apps.")
                    .foregroundStyle(theme.text)
                Spacer()
                if !isDefault {
                    Button("Make Overterm the Default Browser") {
                        Task { @MainActor in
                            problem = await BrowserDefault.make()
                            isDefault = BrowserDefault.isDefault
                        }
                    }
                    .disabled(AppEnvironment.isIsolated)
                    .accessibilityIdentifier("browserMakeDefault")
                }
            }
            Text("A link from Mail, Slack or any other app opens full size, locked — no agent sees it — in the profile new pages open in.")
                .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            if let problem {
                Text(verbatim: problem).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.top, 6)
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in isDefault = BrowserDefault.isDefault }
    }
}
