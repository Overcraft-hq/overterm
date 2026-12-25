import AppKit
import Overterm
import SwiftUI

/// Settings ▸ Browser ▸ Site Permissions (daily driver): each profile's
/// decisions per site — Camera, Microphone, Screen Sharing, Notifications,
/// Location — changed or removed here as in the site menu. Ask is no entry:
/// a site with none isn't listed. Nothing an agent can reach.
struct BrowserSitePermissionsSettings: View {
    @ObservedObject var store: BrowserSitePermissionStore
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    @State private var profile = BrowserProfile.defaultID

    var body: some View {
        VStack(alignment: .leading, spacing: ChromeSpace.small) {
            Text("Site Permissions").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
            let profiles = settings.browserProfiles
            if BrowserProfiles.showsProfiles(profiles) {
                Picker("Profile", selection: $profile) {
                    ForEach(profiles) { Text(verbatim: $0.name).tag($0.id) }
                }
                .pickerStyle(.menu)
                .fixedSize()
                .accessibilityIdentifier("browserSitePermissionsProfile")
            }
            let sites = store.book.sites(profile: profile)
            if sites.isEmpty {
                Text("No site has a permission set. A site's menu — the icon at the start of the address field — sets them, and a page's own question is kept here.")
                    .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            }
            ForEach(sites, id: \.site) { site in
                VStack(alignment: .leading, spacing: ChromeSpace.tight) {
                    HStack {
                        Text(verbatim: site.site).foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                        Spacer()
                        Button("Remove") { store.forget(site: site.site, profile: profile) }
                            .accessibilityIdentifier("browserSitePermissionsRemove-\(site.site)")
                    }
                    ForEach(site.entries) { entry in
                        HStack {
                            Text(verbatim: entry.kind.title).foregroundStyle(theme.dimText).frame(width: 120, alignment: .leading)
                            Picker(
                                entry.kind.title,
                                selection: Binding(
                                    get: { entry.decision }, set: { store.set($0, entry.kind, site: site.site, profile: profile) })
                            ) {
                                ForEach(BrowserSitePermissions.Decision.allCases, id: \.self) { Text(verbatim: $0.title).tag($0) }
                            }
                            .labelsHidden()
                            .pickerStyle(.segmented)
                            .fixedSize()
                        }
                        .padding(.leading, ChromeSpace.wide)
                    }
                }
                .padding(.vertical, ChromeSpace.tight)
            }
            Text(
                "Agents never grant a permission: a page an agent is using is refused whatever is set here. Notifications come only while a site's page is open. \(BrowserSiteSecurity.screenNote)"
            )
            .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
        }
        .padding(.top, ChromeSpace.small)
        .id(BrowserSitePermissionsSettingsAnchor.id)
        .accessibilityIdentifier("browserSitePermissions")
    }
}
