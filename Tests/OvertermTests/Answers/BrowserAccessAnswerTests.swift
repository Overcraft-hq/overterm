import XCTest

@testable import Overterm
@testable import OvertermCore

/// Whether a tab's agents can see a page (`BrowserAccess`: what a new page
/// starts as, the chip's and the question's words, a saved session's
/// Browser Page and kept pages made one list of locked pages), for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md).
final class BrowserAccessAnswerTests: XCTestCase {
    func testNewPagesAndWords() {
        var cases: [SharedAnswers.Case] = []
        let origins: [(String, BrowserAccess.Origin)] = [("tab", .tab), ("full", .full), ("agent", .agent)]
        for setting in BrowserAccess.NewPage.allCases {
            for (name, origin) in origins {
                cases.append(SharedAnswers.Case(["setting": setting.rawValue, "origin": name], "\(BrowserAccess.start(setting, origin: origin))"))
            }
            cases.append(SharedAnswers.Case(["label": setting.rawValue], setting.label))
        }
        for locked in [false, true] {
            cases.append(SharedAnswers.Case(["chipTip": locked], BrowserAccess.chipTip(locked: locked)))
            for agent in [false, true] {
                cases.append(SharedAnswers.Case(["toggleTitle": locked, "tabHasAgent": agent], BrowserAccess.toggleTitle(locked: locked, tabHasAgent: agent)))
            }
        }
        cases += [
            SharedAnswers.Case("askTitle", BrowserAccess.askTitle()),
            SharedAnswers.Case(["askDetail": "Claude Code in the tab “feat/x”"], BrowserAccess.askDetail(asker: "Claude Code in the tab “feat/x”")),
            SharedAnswers.Case("pagesChanged", BrowserAccess.pagesChanged), SharedAnswers.Case("lockedAtAsk", BrowserAccess.lockedAtAsk),
        ]
        SharedAnswers.check("browser", "access", cases)
    }

    static func json(_ mark: BrowserPageMark) -> [String: Any] {
        var out: [String: Any] = [:]
        if let title = mark.title { out["title"] = title }
        if let pinned = mark.pinned { out["pinned"] = pinned }
        if let suspended = mark.suspended { out["suspended"] = suspended }
        if let profile = mark.profile { out["profile"] = profile }
        return out
    }

    static func json(_ session: BrowserPageSession?) -> Any {
        guard let session else { return NSNull() }
        return [
            "pages": session.pages, "active": session.active, "open": session.open, "marks": session.marks.map { $0.map(json) } ?? NSNull(),
        ] as [String: Any]
    }

    func testSessionMigration() {
        let pinned = BrowserPageMark(pinned: true)
        let named = BrowserPageMark(title: "Docs", profile: "work")
        let sleeping = BrowserPageMark(suspended: true)
        let sessions: [BrowserPageSession?] = [
            nil, BrowserPageSession(pages: [], active: 0, open: true), BrowserPageSession(pages: [], active: 0, open: false),
            BrowserPageSession(pages: ["http://localhost:3000/", "https://docs.example.test/a"], active: 1, open: true),
            BrowserPageSession(pages: ["http://localhost:5173/", "", "https://x.test/"], active: 2, open: false, marks: [pinned, named, sleeping]),
            BrowserPageSession(pages: ["https://kept.example.test/"], active: 0, open: false, marks: [named]),
            BrowserPageSession(pages: ["https://a.test/", "https://b.test/"], active: 9, open: true, marks: [BrowserPageMark()]),
            BrowserPageSession(pages: ["", ""], active: 0, open: true),
            BrowserPageSession(pages: ["https://c.test/"], active: -3, open: true, marks: [sleeping, pinned]),
        ]
        var cases: [SharedAnswers.Case] = []
        for page in sessions {
            for kept in sessions {
                let made = BrowserAccess.migrate(browserPage: page, kept: kept)
                cases.append(
                    SharedAnswers.Case(["browserPage": Self.json(page), "kept": Self.json(kept)], ["locked": Self.json(made.locked), "fullSize": made.fullSize]))
            }
        }
        SharedAnswers.check("browser", "migrate", cases)
    }
}
