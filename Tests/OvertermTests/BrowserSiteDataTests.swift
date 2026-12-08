import AppKit
import XCTest

@testable import Overterm
@testable import OvertermCore

/// BROW-N7, the Storage tab's pure parts: which cookies are a host's, the
/// rows, a value masked until shown, and the questions Delete and Clear ask.
@MainActor
final class BrowserSiteDataTests: XCTestCase {
    private let secret = "site-secret-value-5150"

    private func snapshot(origin: String = "http://localhost:3000") -> BrowserSiteData.Snapshot {
        let cookies = [
            BrowserSiteData.Row(store: .cookie, name: "sid", value: secret, domain: "localhost", path: "/", httpOnly: true, secure: true, sameSite: "lax"),
            BrowserSiteData.Row(store: .cookie, name: "theme", value: "dark-mode-on", domain: "localhost", path: "/app"),
        ]
        let storages = [
            BrowserAgentTools.Storage(kind: .local, items: [.init(key: "token", value: secret, length: secret.count), .init(key: "a", value: "", length: 0)], count: 2),
            BrowserAgentTools.Storage(kind: .session, items: [.init(key: "tab", value: "tab-value-77", length: 12)], count: 1),
        ]
        return BrowserSiteData.Snapshot(origin: origin, host: "localhost", rows: BrowserSiteData.rows(cookies: cookies, storages: storages))
    }

    func testACookieIsItsHostsOrAParentDomains() {
        XCTAssertTrue(BrowserSiteData.cookie(domain: "localhost", goesTo: "localhost"))
        XCTAssertTrue(BrowserSiteData.cookie(domain: ".example.com", goesTo: "app.example.com"))
        XCTAssertTrue(BrowserSiteData.cookie(domain: "127.0.0.1", goesTo: "127.0.0.1"))
        XCTAssertFalse(BrowserSiteData.cookie(domain: "example.com", goesTo: "evil-example.com"))
        XCTAssertFalse(BrowserSiteData.cookie(domain: "app.example.com", goesTo: "example.com"))
        XCTAssertFalse(BrowserSiteData.cookie(domain: "", goesTo: "example.com"))
    }

    func testRowsAreCookiesThenEachStorageByName() {
        let rows = snapshot().rows
        XCTAssertEqual(rows.map(\.store), [.cookie, .cookie, .local, .local, .session])
        XCTAssertEqual(rows.map(\.name), ["sid", "theme", "a", "token", "tab"])
        XCTAssertEqual(Set(rows.map(\.id)).count, rows.count)
        XCTAssertEqual(BrowserSiteData.summary(snapshot()), "http://localhost:3000 — 2 cookies · 2 in localStorage · 1 in sessionStorage")
    }

    func testAValueIsMaskedUntilShown() {
        let rows = snapshot().rows
        for row in rows where !row.value.isEmpty {
            XCTAssertEqual(BrowserSiteData.shownValue(row, revealed: false), Secrets.mask(row.value))
            XCTAssertFalse(BrowserSiteData.shownValue(row, revealed: false).contains(row.value))
            XCTAssertEqual(BrowserSiteData.shownValue(row, revealed: true), row.value)
        }
        let empty = rows.first { $0.name == "a" }!
        XCTAssertEqual(BrowserSiteData.shownValue(empty, revealed: false), "(empty)")
        let long = BrowserSiteData.Row(store: .local, name: "blob", value: String(repeating: "x", count: BrowserSiteData.valueShown + 10))
        XCTAssertTrue(BrowserSiteData.shownValue(long, revealed: true).hasSuffix("… (\(BrowserSiteData.valueShown + 10) characters)"))
    }

    func testAnHttpOnlyCookieIsListedAndSaysSo() {
        let rows = snapshot().rows
        let now = Date(timeIntervalSince1970: 1_800_000_000)
        XCTAssertEqual(BrowserSiteData.details(rows[0], now: now), "localhost/ · HttpOnly · Secure · SameSite=lax · session")
        XCTAssertEqual(BrowserSiteData.details(rows[1], now: now), "localhost/app · session")
        var expiring = rows[1]
        expiring.expires = now.addingTimeInterval(-60)
        XCTAssertTrue(BrowserSiteData.details(expiring, now: now).hasSuffix("expired"))
        XCTAssertEqual(BrowserSiteData.details(rows[3], now: now), "\(secret.count) characters")
        for row in rows { XCTAssertFalse(BrowserSiteData.details(row, now: now).contains(secret)) }
    }

    func testAStorageThatCouldntBeReadIsSaid() {
        let notes = BrowserSiteData.notes(storages: [
            BrowserAgentTools.Storage(kind: .local, items: [], count: 0, error: "The operation is insecure."),
            BrowserAgentTools.Storage(kind: .session, items: [.init(key: "k", value: "v", length: 1)], count: 3),
        ])
        XCTAssertEqual(notes, ["localStorage couldn't be read (The operation is insecure.).", "sessionStorage: the first 1 of 3 keys."])
    }

    func testDeleteAndClearAskFirstAndNeverSayAValue() {
        let shot = snapshot()
        var questions = shot.rows.map { BrowserSiteData.deleteQuestion($0, origin: shot.origin) }
        XCTAssertEqual(questions[0].title, "Delete this cookie?")
        XCTAssertTrue(questions[0].detail.contains("“sid”") && questions[0].detail.contains("HttpOnly"))
        XCTAssertEqual(questions[3].title, "Delete this stored value?")
        XCTAssertTrue(questions[3].detail.contains("“token”") && questions[3].detail.contains("localStorage"))
        let clear = BrowserSiteData.clearQuestion(shot)
        XCTAssertTrue(clear.detail.contains("the 2 cookies sent to localhost") && clear.detail.contains("localStorage and sessionStorage on http://localhost:3000"))
        XCTAssertEqual(clear.button, "Clear")
        questions.append(clear)
        for question in questions {
            // Vocabulary rule 7: a destructive ask, its button with no ellipsis.
            XCTAssertTrue(question.destroys)
            XCTAssertEqual(question.scope, shot.origin)
            XCTAssertFalse(question.button.hasSuffix("…"))
            XCTAssertFalse(question.detail.contains(secret) || question.title.contains(secret))
            XCTAssertFalse(question.detail.contains("tab-value-77") || question.detail.contains("dark-mode-on"))
        }
    }

    func testThePanelMasksEveryRowUntilItsOwnShow() {
        let panel = BrowserSiteDataPanel(theme: EditorTheme(background: .black, terminal: nil))
        XCTAssertEqual(panel.messageText, "No page.")
        panel.show(nil)
        XCTAssertEqual(panel.messageText, BrowserSiteData.noOrigin)
        let shot = snapshot()
        panel.show(shot)
        XCTAssertEqual(panel.summaryText, BrowserSiteData.summary(shot))
        XCTAssertTrue(panel.rows.allSatisfy { $0.value.isEmpty || panel.shownValue($0) == Secrets.mask($0.value) })
        XCTAssertEqual(panel.menuTitles(forRow: 0), ["Show Value", "Delete…"])
        panel.toggleShown(panel.rows[0])
        XCTAssertEqual(panel.shownValue(panel.rows[0]), secret)
        XCTAssertEqual(panel.menuTitles(forRow: 0), ["Hide Value", "Delete…"])
        XCTAssertEqual(panel.shownValue(panel.rows[3]), Secrets.mask(secret), "another row's stays masked")
        // Read again on the same origin: what was shown stays shown.
        panel.show(shot)
        XCTAssertEqual(panel.revealed, [shot.rows[0].id])
        // Another origin's rows start masked, even under the same names.
        panel.show(snapshot(origin: "http://localhost:4000"))
        XCTAssertTrue(panel.revealed.isEmpty)
        panel.toggleShown(panel.rows[0])
        panel.forget()
        XCTAssertTrue(panel.rows.isEmpty && panel.revealed.isEmpty && panel.snapshot == nil)
    }
}
