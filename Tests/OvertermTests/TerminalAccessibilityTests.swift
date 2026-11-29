import XCTest

@testable import Overterm

/// A11Y-G1: what a terminal pane says to VoiceOver, without a terminal.
final class TerminalAccessibilityTests: XCTestCase {
    func testTheScreenIsReadWithoutItsPadding() {
        let screen = "$ ls   \nREADME.md  Sources   \n$     \n     \n\n"
        XCTAssertEqual(TerminalAccessibility.value(screen), "$ ls\nREADME.md  Sources\n$")
        XCTAssertEqual(TerminalAccessibility.value(""), "")
    }

    func testTheSelectionIsFoundWhereItLastIs() {
        let value = "$ echo hi\nhi\n$ echo hi\nhi"
        XCTAssertEqual(TerminalAccessibility.selectedRange("hi", in: value), NSRange(location: 23, length: 2), "the newest, lowest")
        XCTAssertEqual(TerminalAccessibility.selectedRange(nil, in: value), NSRange(location: 25, length: 0), "none: an empty range at the end")
        XCTAssertEqual(TerminalAccessibility.selectedRange("gone", in: value), NSRange(location: 25, length: 0), "scrolled away: the same")
        XCTAssertEqual(TerminalAccessibility.selectedRange("échec", in: "x échec"), NSRange(location: 2, length: 5), "UTF-16, as AppKit counts")
    }

    func testTheLabelNamesThePane() {
        XCTAssertEqual(TerminalAccessibility.label(title: "api — zsh"), "Terminal, api — zsh")
        XCTAssertEqual(TerminalAccessibility.label(title: "  "), "Terminal")
        XCTAssertEqual(TerminalAccessibility.label(title: nil), "Terminal")
    }
}
