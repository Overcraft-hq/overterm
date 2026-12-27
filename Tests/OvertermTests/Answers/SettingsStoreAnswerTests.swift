import XCTest

@testable import Overterm
@testable import OvertermShell

/// The settings store's answers (`Settings`, `HeldSetting`,
/// `SettingsHeldBanner`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a launch, outside edits, the app's own, the JSON
/// view's Save, Keep and Revert, each step followed by what is in effect,
/// what is held and in which words, the problems, and the two files.
@MainActor
final class SettingsStoreAnswerTests: XCTestCase {
    override func setUp() {
        super.setUp()
        OvertermFeatures.install()
    }

    enum Step {
        /// A new `Settings` over the folder: the files as they are.
        case launch
        /// settings.json written by someone else, then read.
        case write(String)
        /// The app's own edit (`set`); nil json: back to the default.
        case set(String, String?)
        /// A section's Reset.
        case reset([String])
        /// The JSON view's Save.
        case save(String)
        /// The banner's Keep, of everything held.
        case keep
        /// The banner's Revert, of everything held.
        case revert
        /// settings-confirmed.json written (a launch's record).
        case confirmed(String)

        var json: [String: Any] {
            switch self {
            case .launch: ["launch": true]
            case .write(let text): ["write": text]
            case .set(let key, let json): ["set": key, "json": json ?? NSNull()]
            case .reset(let keys): ["reset": keys]
            case .save(let text): ["save": text]
            case .keep: ["keep": true]
            case .revert: ["revert": true]
            case .confirmed(let text): ["confirmed": text]
            }
        }
    }

    struct Scenario {
        let name: String
        let file: String?
        let watched: [String]
        let steps: [Step]
    }

    static let production = "{\n  // acme's\n  \"kubernetes.contexts\": { \"acme-prod\": { \"class\": \"production\" } },\n  \"appearance.fontSize\": 14\n}\n"

    static let scenarios: [Scenario] = [
        Scenario(
            name: "an outside edit is held, then kept", file: production, watched: ["kubernetes.contexts", "appearance.fontSize"],
            steps: [
                .launch,
                .write(
                    "{\n  // acme's\n  \"kubernetes.contexts\": { \"acme-prod\": { \"class\": \"remote\" }, \"acme-dev\": {} },\n  \"appearance.fontSize\": 15\n}\n"),
                .keep,
            ]),
        Scenario(
            name: "an outside edit is held, then reverted", file: production, watched: ["kubernetes.contexts"],
            steps: [.launch, .write("{\n  // acme's\n  \"kubernetes.contexts\": {},\n  \"appearance.fontSize\": 14\n}\n"), .revert]),
        Scenario(
            name: "a list widened outside", file: "{\n  \"browser.agentHosts\": [\"localhost\"]\n}\n", watched: ["browser.agentHosts"],
            steps: [.launch, .write("{\n  \"browser.agentHosts\": [\"acme-prod.example\", \"localhost\", \"evil\\u202Ehost\"]\n}\n"), .keep]),
        Scenario(
            name: "a toggle turned off outside, then the app sets it", file: "{\n}\n", watched: ["notes.agentAccess", "agents.coordination"],
            steps: [
                .launch, .write("{\n  \"notes.agentAccess\": false,\n  \"agents.coordination\": false\n}\n"), .set("notes.agentAccess", "false"), .keep,
            ]),
        Scenario(
            name: "what changed while Overterm was closed is held at launch", file: production, watched: ["kubernetes.contexts"],
            steps: [.confirmed("{\n  \"kubernetes.contexts\": {\"acme-prod\": {\"class\": \"production\"}}\n}\n"), .write("{\n  \"kubernetes.contexts\": {}\n}\n"), .launch]),
        Scenario(
            name: "the JSON view's Save", file: "{\n  \"notes.agentWrites\": false\n}\n", watched: ["notes.agentWrites", "appearance.fontSize"],
            steps: [
                .launch, .write("{\n  \"notes.agentWrites\": true\n}\n"), .save("{\n  \"notes.agentWrites\": true,\n  \"appearance.fontSize\": 13\n}\n"),
                .save("{\n  \"notes.agentWrites\": false,\n  \"appearance.fontSize\": 13\n}\n"),
            ]),
        Scenario(
            name: "problems, and a file that doesn't parse", file: nil, watched: ["appearance.fontSize", "general.newTabDirectory", "editor.fontSize"],
            steps: [
                .launch,
                .write(
                    "{\n  \"no.such\": 1,\n  \"general.newTabDirectory\": \"nowhere\",\n  \"appearance.fontSize\": \"big\",\n  \"general.scrollbackLines\": 99999,\n  \"kubernetes.contexts\": {\"a\": {\"class\": \"prod\", \"nope\": 1}}\n}\n"
                ),
                .write("{ \"appearance.fontSize\": "), .set("appearance.fontSize", "12"), .write("{\n  \"appearance.fontSize\": 12\n}\n"),
            ]),
        Scenario(
            name: "the app's own edits, in place and reset", file: "{\n  // mine\n  \"appearance.fontSize\": 14, // big\n  \"general.closeGrace\": 10\n}\n",
            watched: ["appearance.fontSize", "general.closeGrace", "general.newTabDirectory"],
            steps: [
                .launch, .set("appearance.fontSize", "16"), .set("general.newTabDirectory", "\"home\""), .set("general.closeGrace", "30"),
                .reset(["appearance.fontSize", "general.newTabDirectory"]),
            ]),
        Scenario(
            name: "a long change can't be kept from the banner", file: "{\n}\n", watched: ["agents.alwaysAllowedTools"],
            steps: [
                .launch,
                .write(
                    "{\n  \"agents.alwaysAllowedTools\": [\"browser_navigate\", \"browser_click\", \"browser_type\", \"browser_press\", \"browser_evaluate\", \"browser_back\", \"browser_reload\", \"not_a_tool\"]\n}\n"
                ),
            ]),
        Scenario(
            name: "no file at all", file: nil, watched: ["general.restoreTabs"],
            steps: [.launch, .set("general.restoreTabs", "false"), .set("general.restoreTabs", "true")]),
    ]

    func testTheStoresAnswers() throws {
        var cases: [SharedAnswers.Case] = []
        for scenario in Self.scenarios {
            let dir = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-store-\(UUID().uuidString)")
            defer { try? FileManager.default.removeItem(at: dir) }
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent("settings.json")
            if let file = scenario.file { try file.write(to: url, atomically: true, encoding: .utf8) }
            var settings: Settings?
            var snapshots: [Any] = []
            for step in scenario.steps {
                switch step {
                case .launch: settings = Settings(url: url, watch: false)
                case .write(let text):
                    try text.write(to: url, atomically: true, encoding: .utf8)
                    settings?.reload()
                case .set(let key, let json):
                    let value = json.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8), options: .fragmentsAllowed) }.flatMap { SettingValue(json: $0) }
                    _ = settings?.set(key, value)
                case .reset(let keys): _ = settings?.reset(keys)
                case .save(let text): _ = settings?.save(text: text)
                case .keep: settings.map { $0.keep($0.held) }
                case .revert: settings.map { $0.revert($0.held) }
                case .confirmed(let text):
                    try text.write(to: dir.appendingPathComponent("settings-confirmed.json"), atomically: true, encoding: .utf8)
                }
                snapshots.append(Self.snapshot(settings, dir: dir, watched: scenario.watched))
            }
            cases.append(
                SharedAnswers.Case(
                    ["name": scenario.name, "file": scenario.file ?? NSNull(), "watched": scenario.watched, "steps": scenario.steps.map(\.json)], snapshots))
        }
        SharedAnswers.check("settings", "store", cases)
    }

    static func snapshot(_ settings: Settings?, dir: URL, watched: [String]) -> [String: Any] {
        let file = try? String(contentsOf: dir.appendingPathComponent("settings.json"), encoding: .utf8)
        let confirmed = try? String(contentsOf: dir.appendingPathComponent("settings-confirmed.json"), encoding: .utf8)
        guard let settings else { return ["file": file ?? NSNull(), "confirmed": confirmed ?? NSNull()] }
        var values: [String: Any] = [:]
        var fileValues: [String: Any] = [:]
        for key in watched {
            values[key] = settings.value(key)?.json ?? NSNull()
            fileValues[key] = settings.fileValue(key)?.json ?? NSNull()
        }
        var held: [String: Any] = [:]
        for (key, change) in settings.held {
            held[key] = [
                "current": change.current?.json ?? NSNull(), "proposed": change.proposed?.json ?? NSNull(), "before": change.before?.json ?? NSNull(),
                "written": change.written?.json ?? NSNull(), "lines": change.lines.map { [$0.text, $0.widens] as [Any] },
            ]
        }
        let lines = SettingsHeldBanner.lines(settings.held)
        let summary = HeldBannerSummary(lines)
        return [
            "values": values, "fileValues": fileValues, "held": held, "problems": settings.problems, "file": file ?? NSNull(),
            "confirmed": confirmed ?? NSNull(),
            "banner": ["lines": lines, "shown": summary.shown, "hidden": summary.hidden, "cut": summary.cut, "keepInBanner": summary.keepInBanner],
        ]
    }

    /// `VisibleText.displayed`: what a confirmation shows, nothing hidden.
    func testVisibleText() {
        let texts = [
            "plain", "a\u{202E}b", "tab\there", "five     spaces", "\n\n\n\n\n", "zero\u{200B}width", "bell\u{07}", "é🙂", "a\u{2028}b", "", "  \t\n  x",
            "\u{FEFF}bom", "soft\u{00AD}hyphen",
        ]
        SharedAnswers.check("settings", "visible-text", texts.map { SharedAnswers.Case(["text": $0], VisibleText.displayed($0)) })
    }
}
