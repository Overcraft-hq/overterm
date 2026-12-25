import XCTest

@testable import OvertermCore

final class OvertermLinkTests: XCTestCase {
    private func link(_ text: String) -> OvertermLink? { try? OvertermLink.parse(text).get() }
    private func problem(_ text: String) -> OvertermLink.Problem? {
        if case .failure(let problem) = OvertermLink.parse(text) { problem } else { nil }
    }

    func testTheFourForms() {
        let id = UUID()
        XCTAssertEqual(link("overterm://tab?id=\(id.uuidString)"), .tab(id: id, name: nil))
        XCTAssertEqual(link("overterm://tab?name=my%20api"), .tab(id: nil, name: "my api"))
        XCTAssertEqual(link("OVERTERM://Tab/?name=a&id=\(id.uuidString)"), .tab(id: id, name: "a"))
        XCTAssertEqual(link("overterm://open?path=/Users/me/src/my%20app/"), .folder(path: "/Users/me/src/my app"))
        XCTAssertEqual(link("overterm://open?path=%2FUsers%2Fme%2Fgit%C3%BC"), .folder(path: "/Users/me/gitü"))
        XCTAssertEqual(link("overterm://settings"), .setting(nil))
        XCTAssertEqual(link("overterm://settings/"), .setting(nil))
        XCTAssertEqual(link("overterm://settings/appearance.paneHeaders"), .setting("appearance.paneHeaders"))
        XCTAssertEqual(link("overterm://review?repo=acme/shop.js&number=12"), .review(repository: "acme/shop.js", number: 12))
        XCTAssertEqual(link("overterm://review?repo=acme%2Fshop&number=12"), .review(repository: "acme/shop", number: 12))
    }

    func testWhatIsNoLinkOfOurs() {
        for text in [
            "", "overterm", "overterm:", "overterm://", "overterm:///open?path=/a", "https://tab?name=a", "overterm:tab?name=a",
            "overterm://me@tab?name=a", "overterm://me:pw@tab?name=a", "overterm://tab:80?name=a", "overterm://tab?name=a#x",
            "overterm://tab/more?name=a", "overterm://open/x?path=/a", "overterm://tab?name=a b", "overterm://tab?name=a\n", "overterm://tab?name=ü",
            "overterm://settings?key=general.theme", "overterm://tab?name=" + String(repeating: "a", count: OvertermLink.longest),
        ] { XCTAssertEqual(problem(text), .malformed, text.prefix(60).description) }
        for text in ["overterm://run?command=ls", "overterm://type?text=a", "overterm://setting/x", "overterm://exec"] {
            XCTAssertEqual(problem(text), .unknown, text)
        }
    }

    /// Nothing passes along unread: a parameter no form takes, or one given twice, is no link.
    func testParametersAreTheFormsOwnEachOnce() {
        for text in [
            "overterm://open?path=/a&command=ls", "overterm://open?path=/a&path=/b", "overterm://tab?name=a&run=1",
            "overterm://review?repo=a/b&number=1&number=2", "overterm://open?Path=/a",
        ] { XCTAssertEqual(problem(text), .malformed, text) }
        XCTAssertEqual(problem("overterm://open"), .parameter("path"))
        XCTAssertEqual(problem("overterm://open?path"), .parameter("path"))
        XCTAssertEqual(problem("overterm://open?path="), .parameter("path"))
        XCTAssertEqual(problem("overterm://tab"), .parameter("name"))
        XCTAssertEqual(problem("overterm://tab?id=12"), .parameter("id"))
        XCTAssertEqual(problem("overterm://review?repo=a/b"), .parameter("number"))
    }

    func testAFolderIsAbsolutePlainAndLocal() {
        for path in [
            "src/app", "~/src", "/", "//", "/a//b", "/a/../b", "/a/./b", "/..", "/a/..", "/a/%2E%2E/b", "/net/host/share", "/Network/Servers", "/NET/x",
            "file:///a", "/" + String(repeating: "a", count: 1100),
        ] { XCTAssertEqual(problem("overterm://open?path=\(path)"), .parameter("path"), path.prefix(40).description) }
    }

    /// What a question would show must be what is there.
    func testTextThatHidesOrTurnsIsRefused() {
        for hidden in ["%00", "%0A", "%0D", "%1B", "%7F", "%E2%80%AE", "%E2%80%8B", "%E2%80%A8", "%E2%81%A6", "%EF%BB%BF", "%C2%AD"] {
            XCTAssertEqual(problem("overterm://open?path=/a\(hidden)b"), .parameter("path"), hidden)
            XCTAssertEqual(problem("overterm://tab?name=a\(hidden)b"), .parameter("name"), hidden)
        }
        XCTAssertNotNil(problem("overterm://tab?name=%FF%FE"), "not UTF-8")
        XCTAssertNotNil(problem("overterm://tab?name=%2"), "half an escape")
        XCTAssertEqual(problem("overterm://tab?name=%20%20"), .parameter("name"))
    }

    func testARepositoryAndANumberAreGitHubs() {
        for repo in ["shop", "a/b/c", "/b", "a/", "-a/b", "a/..", "a/.", "a_b/c", "a b/c", "a/b%3Bls", "a/$(x)", String(repeating: "a", count: 40) + "/b"] {
            let text = "overterm://review?repo=\(repo.replacingOccurrences(of: " ", with: "%20"))&number=1"
            XCTAssertNotNil(problem(text), repo)
        }
        for number in ["0", "-1", "+1", "1.5", "0x1", "1e3", "abc", "9999999999", "%D9%A1"] {
            XCTAssertEqual(problem("overterm://review?repo=a/b&number=\(number)"), .parameter("number"), number)
        }
    }

    func testASettingsNameIsAWord() {
        for key in ["a/b", "a%20b", "../x", "a;b", String(repeating: "a", count: 90)] {
            XCTAssertEqual(problem("overterm://settings/\(key)"), .parameter("setting"), key)
        }
    }

    func testATabsLinkReadsBack() {
        let id = UUID()
        for name in ["api", "a & b = c?", "ünïcode #1", "50% +1"] {
            XCTAssertEqual(link(OvertermLink.toTab(id: id, name: name)), .tab(id: id, name: name), name)
        }
        XCTAssertEqual(link(OvertermLink.toTab(id: id, name: "a\u{202E}b")), .tab(id: id, name: nil))
    }

    /// The repository `gh` would read the number in, not any remote's.
    func testTheReviewedRepositoryIsGhs() {
        let fork = "remote.origin.url git@github.com:me/shop.git\nremote.upstream.url https://token@github.com/acme/shop\n"
        XCTAssertEqual(OvertermLink.reviewed(remotes: fork)?.path, "acme/shop")
        XCTAssertEqual(OvertermLink.reviewed(remotes: fork + "remote.origin.gh-resolved base\n")?.path, "me/shop")
        XCTAssertEqual(OvertermLink.reviewed(remotes: fork + "remote.origin.gh-resolved other/shop\n")?.path, "other/shop")
        XCTAssertEqual(OvertermLink.reviewed(remotes: "remote.mine.fetch x\nremote.mine.url https://github.com/a/b\n")?.path, "a/b")
        XCTAssertNil(OvertermLink.reviewed(remotes: ""))
        XCTAssertNil(OvertermLink.reviewed(remotes: "remote.origin.url /some/local/path\n"))
    }
}
