#if E2E
import AppKit

/// Browser profiles: with one profile nothing of them shows; with two, the
/// panel's menu picks where new pages open, a page is its profile's for
/// life — its tab marked —, and the stores are apart: a cookie set in one
/// profile isn't sent in the other. An isolated run's stores are in memory;
/// the person's are never touched. Deleting a profile closes its pages.
extension E2ERunner {
    package func browserProfileChecks(tab: Tab) async {
        let server = E2EEchoServer()
        do { try server.start() } catch { return check("the profiles' echo server starts", false, "\(error)") }
        defer { server.stop() }
        app.store.select(tab)
        guard let workspace = app.browserWorkspace(for: tab) else { return check("the tab has a browser", false) }
        let state = BrowserProfileState.shared
        check("one profile: no profile UI", !BrowserProfiles.showsProfiles(Settings.shared.browserProfiles))

        let work = BrowserProfileActions.add("Work", color: .green)
        defer {
            for workspace in BrowserWorkspace.every.allObjects { workspace.closePages(ofProfile: work) }
            Settings.shared.set(BrowserProfiles.key, nil)
            state.choose(BrowserProfile.defaultID)
        }
        check("a second profile is listed", Settings.shared.browserProfiles.map(\.name) == ["Default", "Work"], "\(Settings.shared.browserProfiles.map(\.name))")

        func text(of page: BrowserSession) async -> String {
            _ = await eventually(5) { !page.isLoading && page.url != nil }
            return ((try? await page.evaluate("document.body.innerText")) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        }

        // Default: a cookie set.
        state.choose(BrowserProfile.defaultID)
        let set = workspace.newPage(URL(string: server.baseURL + "/cookie/set?profile=default")!)
        _ = await text(of: set)
        let readDefault = workspace.newPage(URL(string: server.baseURL + "/cookie/get?who=default")!)
        let defaultSees = await text(of: readDefault)
        check("Default's page has its cookie", defaultSees.contains("profile=default"), defaultSees)

        // Work: chosen in the panel's menu, a new page is Work's and sees none of it.
        app.browserPanelActions.chooseProfile(work)
        check("choosing Work sets where new pages open", state.currentNewPageProfile == work && state.currentFilter == work)
        let readWork = workspace.newPage(URL(string: server.baseURL + "/cookie/get?who=work")!)
        check("a new page is Work's", readWork.profile == work)
        let workSees = await text(of: readWork)
        check("…and Default's cookie isn't sent in Work", !workSees.contains("profile=default"), workSees)
        check(
            "…its store isn't Default's", readWork.webView.configuration.websiteDataStore !== readDefault.webView.configuration.websiteDataStore)
        let setWork = workspace.newPage(URL(string: server.baseURL + "/cookie/set?profile=work")!)
        _ = await text(of: setWork)
        readDefault.reload()
        _ = await eventually(3) { readDefault.isLoading }
        let defaultAgain = await text(of: readDefault)
        check("Work's cookie isn't sent in Default", !defaultAgain.contains("profile=work") && defaultAgain.contains("profile=default"), defaultAgain)

        // The panel lists Work's alone; All Profiles both.
        app.showBrowserPanel(nil)
        check(
            "the panel lists the chosen profile's pages", await eventually(3) { self.app.browserPanel.rows(.thisTab).allSatisfy { $0.profile == work } },
            "\(app.browserPanel.rows(.thisTab).map(\.profile))")
        app.browserPanelActions.chooseProfile(nil)
        check(
            "All Profiles lists both", await eventually(3) { Set(self.app.browserPanel.rows(.thisTab).map(\.profile)) == [work, BrowserProfile.defaultID] })

        // An agent's page: the tab's profile, or the one it is confined to.
        workspace.select(workspace.pages.firstIndex { $0 === readDefault } ?? 0)
        check("an agent's page in the tab's current profile", workspace.newPage(origin: .agent).profile == BrowserProfile.defaultID)
        Settings.shared.set("browser.agentProfile", .string(work))
        check("…or the profile agents are confined to", workspace.newPage(origin: .agent).profile == work)
        Settings.shared.set("browser.agentProfile", nil)

        // Deleted: its pages close everywhere.
        _ = await BrowserProfileActions.delete(work, by: .overterm)
        check("deleting a profile closes its pages", !workspace.pages.contains { $0.profile == work })
        check("…and it leaves the list", Settings.shared.browserProfiles.count == 1)
        for page in [set, readDefault] { if let index = workspace.pages.firstIndex(where: { $0 === page }) { workspace.close(index) } }
        if let agents = workspace.pages.last, agents.profile == BrowserProfile.defaultID, agents.url == nil {
            workspace.close(workspace.pages.count - 1)
        }
    }
}
#endif
