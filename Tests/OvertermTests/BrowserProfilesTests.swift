import XCTest

@testable import Overterm

/// Browser profiles: the list, a page's profile through a session, the
/// panel's filter, and which profile an agent's page uses.
final class BrowserProfilesTests: XCTestCase {
    private let work = "8E3C2A54-1B7D-4C55-9E0B-6B1F3B7A1C11"
    private let home = "1A2B3C4D-1111-4222-8333-944455556666"

    func testTheListIsDefaultFirstThenByNameSkippingWhatDoesntRead() {
        let entries: [String: [String: SettingValue]] = [
            work: ["name": .string("Work"), "color": .string("green")],
            home: ["name": .string("  Personal "), "color": .string("nonsense")],
            "not-a-uuid": ["name": .string("Bad")],
            "2A2B3C4D-1111-4222-8333-944455556666": ["color": .string("red")],
        ]
        let list = BrowserProfiles.list(entries)
        XCTAssertEqual(list.map(\.name), ["Default", "Personal", "Work"])
        XCTAssertEqual(list[2].color, .green)
        XCTAssertEqual(list[1].color, .blue, "an unknown colour reads as blue")
        XCTAssertTrue(list[0].isDefault)
        XCTAssertNil(list[0].storeIdentifier, "Default keeps today's store")
        XCTAssertEqual(list[2].storeIdentifier, UUID(uuidString: work))
        XCTAssertFalse(BrowserProfiles.showsProfiles(BrowserProfiles.list([:])), "one profile: no profile UI anywhere")
        XCTAssertTrue(BrowserProfiles.showsProfiles(list))
    }

    func testAddRenameRemove() {
        let id = UUID(uuidString: work)!
        var added = BrowserProfiles.adding(" Work ", color: .orange, to: [:], id: id)
        XCTAssertEqual(added.id, work)
        XCTAssertEqual(BrowserProfiles.list(added.entries).last?.name, "Work")
        added = BrowserProfiles.adding("work", color: .red, to: added.entries, id: UUID(uuidString: home)!)
        XCTAssertEqual(BrowserProfiles.list(added.entries).map(\.name), ["Default", "Work", "work 2"], "a name used gets a number")
        let renamed = BrowserProfiles.updating(work.lowercased(), name: "Job", color: .teal, in: added.entries)
        XCTAssertEqual(BrowserProfiles.profile(work, in: BrowserProfiles.list(renamed)).name, "Job")
        XCTAssertEqual(BrowserProfiles.profile(work, in: BrowserProfiles.list(renamed)).color, .teal)
        XCTAssertEqual(BrowserProfiles.updating(work, name: "   ", in: renamed), renamed, "an empty name changes nothing")
        let removed = BrowserProfiles.removing(work, from: renamed)
        XCTAssertEqual(BrowserProfiles.list(removed).map(\.name), ["Default", "work 2"])
        XCTAssertEqual(BrowserProfiles.resolve(work, in: BrowserProfiles.list(removed)), BrowserProfile.defaultID, "a page of a deleted profile is Default's")
    }

    func testAPagesProfileLivesThroughTheSession() throws {
        let marks = [BrowserPageMark(profile: work), BrowserPageMark(profile: BrowserProfile.defaultID), BrowserPageMark()]
        XCTAssertEqual(marks[0].profile, work)
        XCTAssertNil(marks[1].profile, "Default's is never written")
        XCTAssertFalse(marks[0].isEmpty, "a profile is worth keeping")
        XCTAssertTrue(marks[1].isEmpty)
        let pages = [
            BrowserPageSession.Page(url: URL(string: "https://a.example/"), isPrivate: false, mark: marks[0]),
            BrowserPageSession.Page(url: URL(string: "https://b.example/"), isPrivate: false, mark: marks[1]),
        ]
        let kept = try XCTUnwrap(BrowserPageSession.kept(pages, active: 0))
        let data = try JSONEncoder().encode(BrowserPageSession(saved: kept, open: false))
        let back = try XCTUnwrap(JSONDecoder().decode(BrowserPageSession.self, from: data).restorable)
        XCTAssertEqual(back.mark(at: 0).profile, work)
        XCTAssertNil(back.mark(at: 1).profile)
        // An old session's page: no profile, Default's.
        let old = try JSONDecoder().decode(BrowserPageSession.self, from: Data(#"{"pages":["https://c.example/"],"active":0,"open":false,"marks":[{"pinned":true}]}"#.utf8))
        XCTAssertNil(old.restorable?.mark(at: 0).profile)
        XCTAssertEqual(BrowserProfiles.resolve(old.restorable?.mark(at: 0).profile, in: BrowserProfiles.list([:])), BrowserProfile.defaultID)
    }

    func testThePanelAndTheBookFilterByProfile() {
        var book = BrowserAddressBook()
        let url = URL(string: "https://mail.example/")!
        book.pin(url, title: "Mail", profile: work)
        book.pin(url, title: "Mail", profile: BrowserProfile.defaultID)
        book.visited(url, title: "Mail", profile: work)
        book.visited(URL(string: "https://news.example/")!, title: "News")
        book.closed(url, title: "Mail", place: .tab, profile: work)
        XCTAssertEqual(book.pinned.count, 2, "pinned once per profile")
        XCTAssertEqual(book.filtered(work).pinned.map(\.profile), [work])
        XCTAssertEqual(book.filtered(BrowserProfile.defaultID).recent.map(\.url), ["https://news.example/"])
        XCTAssertEqual(book.filtered(nil), book, "All Profiles: everything")
        XCTAssertEqual(book.suggestions(for: "news", profile: work), [], "completion stays per profile")
        XCTAssertEqual(book.suggestions(for: "news", profile: BrowserProfile.defaultID).map(\.url), ["https://news.example/"])
        XCTAssertTrue(BrowserProfiles.matches(nil, filter: BrowserProfile.defaultID), "an older entry is Default's")
        book.forget(profile: work)
        XCTAssertTrue(book.pinned.allSatisfy { $0.profile == nil } && book.closed.isEmpty)

        var inputs = BrowserPanel.Inputs()
        inputs.thisTab = .init(
            id: UUID(), title: "zsh",
            pages: [
                .init(title: "Mine", url: URL(string: "https://a.example/")), .init(title: "Job", url: URL(string: "https://b.example/"), profile: work),
            ], active: 1)
        inputs.profileFilter = work
        let rows = BrowserPanel.sections(inputs).first { $0.id == .thisTab }?.rows ?? []
        XCTAssertEqual(rows.map(\.title), ["Job"])
        XCTAssertEqual(rows.first?.target, .tabPage(tab: inputs.thisTab!.id, index: 1), "the page's own index, filtered or not")
        XCTAssertEqual(rows.first?.profile, work)
        inputs.profileFilter = nil
        XCTAssertEqual(BrowserPanel.sections(inputs).first { $0.id == .thisTab }?.rows.count, 2)
    }

    func testAnAgentsPageUsesTheTabsProfileUnlessConfined() {
        let list = BrowserProfiles.list([work: ["name": .string("Work")], home: ["name": .string("Agents")]])
        XCTAssertEqual(BrowserProfiles.agentProfile(setting: "tab", showingPage: work, newPages: home, in: list), work, "the showing page's")
        XCTAssertEqual(BrowserProfiles.agentProfile(setting: "tab", showingPage: nil, newPages: home, in: list), home, "else where new pages open")
        XCTAssertEqual(BrowserProfiles.agentProfile(setting: home, showingPage: work, newPages: work, in: list), home, "confined to one")
        XCTAssertEqual(
            BrowserProfiles.agentProfile(setting: "5A2B3C4D-1111-4222-8333-944455556666", showingPage: work, newPages: home, in: list), work,
            "a profile that went: the tab's")
        XCTAssertEqual(BrowserProfiles.agentProfile(setting: "tab", showingPage: "gone", newPages: "gone", in: list), BrowserProfile.defaultID)
    }

    @MainActor
    func testAWorkspacesPagesKeepTheirProfileAndAnAgentsFollowsTheRule() {
        let workspace = BrowserWorkspace()
        workspace.newPageProfile = { self.work }
        workspace.agentProfile = { _ in self.home }
        let mine = workspace.newPage()
        XCTAssertEqual(mine.profile, work)
        let agents = workspace.newPage(origin: .agent)
        XCTAssertEqual(agents.profile, home)
        let given = workspace.newPage(profile: BrowserProfile.defaultID)
        XCTAssertEqual(given.profile, BrowserProfile.defaultID)
        XCTAssertEqual(BrowserWorkspace.mark(of: mine).profile, work)
        XCTAssertEqual(workspace.closePages(ofProfile: home), 1)
        XCTAssertFalse(workspace.pages.contains { $0.profile == home })
        workspace.closeAll()
    }

    @MainActor
    func testTheSettingsAreThereAndTheAgentsOneIsHeld() {
        XCTAssertEqual(SettingsSchema.byKey["browser.profiles"]?.defaultValue, .entries([:]))
        XCTAssertEqual(SettingsSchema.byKey["browser.agentProfile"]?.defaultValue, .string("tab"))
        XCTAssertEqual(SettingsSchema.byKey["browser.agentProfile"]?.heldWhenEditedOutside, true)
        XCTAssertEqual(Settings.shared.browserAgentProfile, "tab")
        XCTAssertEqual(Settings.shared.browserProfiles.map(\.id), [BrowserProfile.defaultID])
    }
}
