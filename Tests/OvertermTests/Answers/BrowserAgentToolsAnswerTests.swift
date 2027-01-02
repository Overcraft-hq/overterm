import XCTest

@testable import Overterm

/// What the agents' browser tools take (`BrowserAgentTools`: a key as
/// `browser_press` reads it, `browser_scroll`'s arguments and what it says
/// after, `browser_wait`'s timeout), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
@MainActor
final class BrowserAgentToolsAnswerTests: XCTestCase {
    func testKeys() {
        let typed = [
            "", " ", "Enter", "return", " enter ", "ESC", "Tab", "Shift+Tab", "Control+a", "ctrl+A", "Meta+Shift+K", "cmd+option+z", "a", "A", "z", "5",
            "Shift+5", "+", "Control++", "++", "Control+", "+a", "F5", "f12", "F13", "F0", "f+5", "space", "Spacebar", "ArrowDown", "up", "PageUp",
            "Insert", "Delete", "Backspace", "Home", "end", "é", "e\u{301}", "Shift+é", "ß", "Shift+ß", "ab", "Hyper+a", "Alt+Opt+x", "Super+1",
            "/", "Shift+/", "👍", "Control+Shift+Alt+Meta+Enter", String(repeating: "a", count: 41), "\tq\t",
        ]
        SharedAnswers.check(
            "browser", "agent-key",
            typed.map { text in
                guard let key = BrowserAgentTools.key(text) else { return SharedAnswers.Case(text, NSNull()) }
                return SharedAnswers.Case(
                    text,
                    [
                        "key": key.key, "code": key.code, "keyCode": key.keyCode, "control": key.control, "shift": key.shift, "alt": key.alt,
                        "meta": key.meta, "printable": key.isPrintable,
                    ] as [String: Any])
            })
    }

    func testWaitTimeouts() {
        let given: [Any] = [NSNull(), 5, 2.5, 0, -3, 0.05, 30, 31, 1000, "7", [1]]
        SharedAnswers.check(
            "browser", "agent-wait-timeout", given.map { SharedAnswers.Case(["timeout": $0], BrowserAgentTools.waitTimeout($0 is NSNull ? nil : $0)) })
    }

    func testScrollArguments() throws {
        let given = [
            #"{}"#, #"{"ref":"e3"}"#, #"{"ref":""}"#, #"{"direction":"down"}"#, #"{"direction":"sideways"}"#, #"{"to":"bottom"}"#, #"{"to":"middle"}"#,
            #"{"direction":"up","amount":250}"#, #"{"direction":"left","amount":0.5}"#, #"{"direction":"right","amount":1e9}"#,
            #"{"direction":"down","amount":"300"}"#, #"{"ref":"e1","to":"top","amount":12.5}"#, #"{"ref":7,"direction":"down"}"#, #"{"direction":3}"#,
        ]
        var cases: [SharedAnswers.Case] = []
        for text in given {
            let arguments = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
            do {
                cases.append(SharedAnswers.Case(arguments, ["arguments": try BrowserAgentTools.scrollArguments(arguments)]))
            } catch let error as BrowserMCP.ToolError {
                cases.append(SharedAnswers.Case(arguments, ["error": error.message]))
            }
        }
        SharedAnswers.check("browser", "agent-scroll-arguments", cases)
    }

    func testScrollPlaces() {
        let places: [(Double, Double, Double, Double)] = [
            (0, 0, 0, 0), (0, 400, 0, 2000), (0, 1999.5, 0, 2000), (0, 2000, 0, 2000), (0, -5, 0, 2000), (120.7, 800.9, 300, 2000), (0, 10, 0, 0),
        ]
        SharedAnswers.check(
            "browser", "agent-scroll-place",
            places.map { x, y, maxX, maxY in
                SharedAnswers.Case(
                    ["x": x, "y": y, "maxX": maxX, "maxY": maxY], BrowserAgentTools.ScrollPlace(x: x, y: y, maxX: maxX, maxY: maxY).described)
            })
    }
}
