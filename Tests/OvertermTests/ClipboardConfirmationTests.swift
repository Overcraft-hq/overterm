import GhosttyKit
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

final class ClipboardConfirmationTests: XCTestCase {
    /// libghostty asks again about a request completed unconfirmed — Overterm
    /// once answered that way and looped until the stack overflowed.
    func testEveryAnswerCompletesTheRequestConfirmed() throws {
        for request in [GHOSTTY_CLIPBOARD_REQUEST_PASTE, GHOSTTY_CLIPBOARD_REQUEST_OSC_52_READ] {
            let confirmation = try XCTUnwrap(ClipboardConfirmation(request: request, text: "secret"))
            XCTAssertEqual(confirmation.reply(allowed: true), .hand("secret"))
            XCTAssertEqual(confirmation.reply(allowed: false), .deny, "denied: libghostty's deny, nothing handed over")
        }
    }

    func testOnlyPastesAndClipboardReadsAreAskedAboutHere() {
        XCTAssertEqual(ClipboardConfirmation(request: GHOSTTY_CLIPBOARD_REQUEST_PASTE, text: "x")?.kind, .paste)
        XCTAssertEqual(ClipboardConfirmation(request: GHOSTTY_CLIPBOARD_REQUEST_OSC_52_READ, text: "x")?.kind, .read)
        XCTAssertNil(ClipboardConfirmation(request: GHOSTTY_CLIPBOARD_REQUEST_OSC_52_WRITE, text: "x"), "writes are confirmed through write_clipboard_cb")
    }

    /// What a paste hides is the reason to ask: control characters show,
    /// line breaks and tabs stay as they are.
    func testThePreviewShowsControlCharacters() throws {
        let paste = try XCTUnwrap(ClipboardConfirmation(request: GHOSTTY_CLIPBOARD_REQUEST_PASTE, text: "ls\u{1b}[201~echo injected\r\n\tdone\u{7f}"))
        XCTAssertEqual(paste.preview(), "ls␛[201~echo injected␍\n\tdone␡")
    }

    func testTheFullTextIsShownUpToTheLimit() throws {
        let read = try XCTUnwrap(ClipboardConfirmation(request: GHOSTTY_CLIPBOARD_REQUEST_OSC_52_READ, text: "abcdefgh"))
        XCTAssertEqual(read.preview(limit: 8), "abcdefgh")
        XCTAssertEqual(read.preview(limit: 5), "abcde\n… 3 more characters")
    }

    /// The tab's title is often the running command line: a long one is cut,
    /// keeping its start — the program's name.
    func testALongTabTitleIsCutInTheMessage() throws {
        let read = try XCTUnwrap(ClipboardConfirmation(request: GHOSTTY_CLIPBOARD_REQUEST_OSC_52_READ, text: "x"))
        let long = "nvim " + String(repeating: "a", count: 100)
        let message = read.message(tab: long)
        XCTAssertFalse(message.contains(long))
        XCTAssertTrue(message.contains("“nvim aaa"), message)
        XCTAssertTrue(message.contains("…”"), message)
        XCTAssertTrue(read.message(tab: "zsh").contains("“zsh”"), "a short title stays whole")
    }

    /// TERM-U13: the tab in front asks at once; a tab out of sight, or a
    /// request while a sheet is up, is kept to be asked when you look — one
    /// a pane, and never a paste, which is refused.
    func testOnlyTheTabInFrontAsksTheRestWait() {
        func decide(_ selected: Bool, asking: Bool = false, holding: Bool = false, _ kind: ClipboardConfirmation.Kind = .read)
            -> ClipboardConfirmation.Decision
        {
            ClipboardConfirmation.decide(fromSelectedTab: selected, alreadyAsking: asking, alreadyHolding: holding, kind: kind)
        }
        XCTAssertEqual(decide(true), .ask)
        XCTAssertEqual(decide(true, .paste), .ask)
        XCTAssertEqual(decide(true, .write), .ask)
        XCTAssertEqual(decide(false), .hold, "a background read waits for you")
        XCTAssertEqual(decide(false, .write), .hold)
        XCTAssertEqual(decide(true, asking: true), .hold, "behind another sheet: asked once it closes")
        XCTAssertEqual(decide(false, holding: true), .refuse, "one waiting a pane: a program can't pile them up")
        XCTAssertEqual(decide(true, asking: true, .paste), .refuse, "a paste is never kept")
        XCTAssertEqual(decide(false, .paste), .refuse)
    }

    func testAWriteAsksWithWhatItWouldPut() {
        let write = ClipboardConfirmation(write: "from the program")
        XCTAssertEqual(write.kind, .write)
        XCTAssertEqual(write.title, "Allow Setting the Clipboard?")
        XCTAssertTrue(write.message(tab: "nvim").contains("put the text below on the clipboard"))
        XCTAssertEqual(write.reply(allowed: true), .hand("from the program"))
        XCTAssertEqual(write.reply(allowed: false), .deny)
        XCTAssertEqual(write.allowTitle, "Allow")
    }

    func testWhatAWaitingOrRefusedRequestSays() throws {
        let read = try XCTUnwrap(ClipboardConfirmation(request: GHOSTTY_CLIPBOARD_REQUEST_OSC_52_READ, text: "x"))
        XCTAssertEqual(read.refusedWord, "Asked to read the clipboard, refused in the background")
        XCTAssertEqual(read.heldWord, "Asked to read the clipboard — look here to answer")
        XCTAssertEqual(read.tabNote, "Wants to read the clipboard")
        XCTAssertEqual(ClipboardConfirmation(write: "x").refusedWord, "Asked to set the clipboard, refused in the background")
    }

    /// Its tab's mark is the request's own: answered, it goes; another's stays.
    func testAKeptRequestMarksItsTab() {
        var activity = TabActivity()
        XCTAssertTrue(activity.clipboardAsked("Wants to read the clipboard", visible: false), "out of sight: the moment to notify")
        XCTAssertEqual(activity.mark, .waiting)
        XCTAssertEqual(activity.note, "Wants to read the clipboard")
        XCTAssertFalse(activity.clipboardAnswered("Wants to set the clipboard"), "another's note: not this one")
        XCTAssertTrue(activity.clipboardAnswered("Wants to read the clipboard"))
        XCTAssertEqual(activity.mark, .none)
    }
}
