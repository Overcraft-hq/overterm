import XCTest

@testable import Overterm

/// Device Mode, the user agents a page can be given, and profiles, pure
/// (`BrowserDeviceMode`, `BrowserDeviceFit`, `BrowserUserAgents`,
/// `BrowserProfiles`), for the Rust side (`SharedAnswers`, docs/rust-answers.md).
@MainActor
final class BrowserDeviceAnswerTests: XCTestCase {
    private func said(_ mode: BrowserDeviceMode) -> [String: Any] {
        [
            "preset": mode.presetID, "width": mode.width, "height": mode.height, "landscape": mode.landscape, "ratio": mode.pixelRatio,
            "viewport": [mode.viewport.width, mode.viewport.height], "title": mode.title, "userAgent": mode.userAgentID,
        ]
    }

    func testPresets() {
        SharedAnswers.check(
            "browser", "device-presets",
            BrowserDevicePresets.all.map {
                SharedAnswers.Case($0.id, ["title": $0.title, "width": $0.width, "height": $0.height, "ratio": $0.pixelRatio, "userAgent": $0.userAgent])
            })
    }

    func testModes() {
        let runs: [[String]] = [
            [], ["rotate"], ["choose iPad"], ["choose iPad", "rotate", "choose iPhoneSE"], ["custom 500 700"], ["rotate", "custom 852 393"],
            ["custom 50 700"], ["custom 500 9000"], ["custom 1000 700"], ["custom 599 900"], ["custom 600 900"], ["rotate", "custom 900 1000"],
            ["choose desktop", "rotate"],
        ]
        SharedAnswers.check(
            "browser", "device-mode",
            runs.map { steps in
                var mode = BrowserDeviceMode()
                var answers: [Bool] = []
                for step in steps {
                    let words = step.split(separator: " ").map(String.init)
                    switch words[0] {
                    case "rotate": mode.rotate()
                    case "choose": mode.choose(BrowserDevicePresets.preset(words[1])!)
                    default: answers.append(mode.setCustom(width: Int(words[1])!, height: Int(words[2])!))
                    }
                }
                var answer = said(mode)
                answer["set"] = answers
                return SharedAnswers.Case(steps, answer)
            })
    }

    func testSizes() {
        let given = ["393", " 852 ", "99", "100", "4096", "4097", "", "abc", "12.5", "-5", "+200"]
        SharedAnswers.check("browser", "device-size", given.map { SharedAnswers.Case($0, BrowserDeviceMode.size($0).map { $0 as Any } ?? NSNull()) })
    }

    func testFit() {
        let given: [([Double], [Double], Bool)] = [
            ([393, 852], [800, 1000], true), ([393, 852], [800, 600], true), ([393, 852], [800, 600], false), ([1920, 1080], [700, 900], true),
            ([1920, 1080], [700, 900], false), ([0, 852], [800, 600], true), ([744, 1133], [744, 1133], true), ([100, 100], [20, 20], true),
            ([5000, 100], [300, 300], true),
        ]
        SharedAnswers.check(
            "browser", "device-fit",
            given.map { viewport, area, canScale in
                let placed = BrowserDeviceFit.layout(
                    viewport: CGSize(width: viewport[0], height: viewport[1]), in: CGSize(width: area[0], height: area[1]), canScale: canScale)
                return SharedAnswers.Case(
                    ["viewport": viewport, "area": area, "scale": canScale],
                    [
                        "frame": [placed.frame.origin.x, placed.frame.origin.y, placed.frame.width, placed.frame.height],
                        "scale": (placed.scale * 1_000_000).rounded() / 1_000_000,
                        "says": BrowserDeviceFit.scaleText(placed.scale).map { $0 as Any } ?? NSNull(),
                    ])
            })
    }

    func testUserAgents() {
        SharedAnswers.check(
            "browser", "user-agents",
            BrowserUserAgents.presets(safariVersion: "26.2").enumerated().map { group, rows in
                SharedAnswers.Case(group, rows.map { ["id": $0.id, "title": $0.title, "value": $0.value] })
            })
        let typed = ["", "   ", " Mozilla/5.0 X ", "a\tb", "line\nbreak", String(repeating: "x", count: 1024), String(repeating: "x", count: 1025), "\u{202E}x"]
        SharedAnswers.check(
            "browser", "user-agent-custom",
            typed.map { text in
                let answer: Any
                switch BrowserUserAgents.custom(text) {
                case .success(let value): answer = ["value": value.map { $0 as Any } ?? NSNull()]
                case .failure(let error): answer = ["error": error.message]
                }
                return SharedAnswers.Case(text, answer)
            })
        var cases: [SharedAnswers.Case] = []
        for choice in BrowserUserAgents.Choice.allCases {
            for custom in ["", "My Agent/1.0", "bad\nagent"] {
                cases.append(
                    SharedAnswers.Case(
                        ["choice": choice.rawValue, "custom": custom],
                        [
                            "fallback": BrowserUserAgents.fallback(choice, custom: custom).map { $0 as Any } ?? NSNull(),
                            "application": BrowserUserAgents.applicationName(choice, safariVersion: "26.2").map { $0 as Any } ?? NSNull(),
                        ]))
            }
        }
        SharedAnswers.check("browser", "user-agent-fallback", cases)
    }

    func testEffectiveUserAgent() {
        var cases: [SharedAnswers.Case] = []
        for develop in [nil, "Develop/1"] as [String?] {
            for (preset, deviceAgent, custom) in [(nil, false, false), ("iPhone", false, false), ("iPhone", true, false), ("iPad", true, false), ("laptop", true, false), ("", true, true)]
                as [(String?, Bool, Bool)]
            {
                var device: BrowserDeviceMode?
                if let preset {
                    var mode = BrowserDeviceMode()
                    if let chosen = BrowserDevicePresets.preset(preset) { mode.choose(chosen) }
                    if custom { mode.setCustom(width: 500, height: 800) }
                    mode.deviceUserAgent = deviceAgent
                    device = mode
                }
                let agent = BrowserDeviceUserAgent.effective(develop: develop, device: device, safariVersion: "26.2")
                cases.append(
                    SharedAnswers.Case(
                        ["develop": develop.map { $0 as Any } ?? NSNull(), "preset": preset.map { $0 as Any } ?? NSNull(), "deviceAgent": deviceAgent, "custom": custom],
                        agent.map { $0 as Any } ?? NSNull()))
            }
        }
        SharedAnswers.check("browser", "user-agent-effective", cases)
    }

    private let work = "5F0C9B0E-2D3A-4B1C-9E8F-0A1B2C3D4E5F"
    private let home = "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"

    private func entries() -> [String: [String: SettingValue]] {
        [
            work: ["name": .string(" Work "), "color": .string("green")], home: ["name": .string("home")], "not-a-uuid": ["name": .string("Bad")],
            "11111111-2222-4333-8444-555555555555": ["name": .string("  ")], "22222222-3333-4444-8555-666666666666": ["name": .string("Art"), "color": .string("plaid")],
        ]
    }

    private func listed(_ list: [BrowserProfile]) -> [[String]] { list.map { [$0.id, $0.name, $0.color.rawValue] } }

    func testProfiles() {
        let list = BrowserProfiles.list(entries())
        let fixed = UUID(uuidString: "99999999-8888-4777-8666-555555555555")!
        SharedAnswers.check(
            "browser", "profiles",
            [
                SharedAnswers.Case("list", listed(list)), SharedAnswers.Case("list empty", listed(BrowserProfiles.list([:]))),
                SharedAnswers.Case("shows", [BrowserProfiles.showsProfiles(list), BrowserProfiles.showsProfiles([.default])]),
                SharedAnswers.Case(
                    "resolve",
                    [nil, "default", work, home.uppercased(), home, "gone"].map { BrowserProfiles.resolve($0, in: list) }),
                SharedAnswers.Case("profile", [nil, work, "gone"].map { BrowserProfiles.profile($0, in: list).name }),
                SharedAnswers.Case(
                    "adding",
                    [("Work", BrowserProfile.Color.red), ("  ", .blue), ("work", .teal), ("Home", .pink)].map { name, color in
                        listed(BrowserProfiles.list(BrowserProfiles.adding(name, color: color, to: entries(), id: fixed).entries))
                    }),
                SharedAnswers.Case(
                    "updating",
                    [
                        listed(BrowserProfiles.list(BrowserProfiles.updating(work.lowercased(), name: " Job ", color: .purple, in: entries()))),
                        listed(BrowserProfiles.list(BrowserProfiles.updating(work, name: "  ", in: entries()))),
                        listed(BrowserProfiles.list(BrowserProfiles.updating("default", name: "X", in: entries()))),
                    ]),
                SharedAnswers.Case("removing", listed(BrowserProfiles.list(BrowserProfiles.removing(work.lowercased(), from: entries())))),
                SharedAnswers.Case(
                    "matches",
                    [(nil, nil), ("default", nil), (nil, "default"), (work, "default"), (work, work)].map { BrowserProfiles.matches($0, filter: $1) }
                ),
                SharedAnswers.Case(
                    "agent",
                    [("tab", nil, "default"), ("tab", work, "default"), (work, nil, "default"), ("gone", work, "default"), ("tab", "gone", work)].map {
                        BrowserProfiles.agentProfile(setting: $0, showingPage: $1, newPages: $2, in: list)
                    }),
                SharedAnswers.Case(
                    "delete question",
                    [0, 1, 3].map { pages in
                        let asked = BrowserProfileActions.deleteQuestion(BrowserProfiles.profile(work, in: list), openPages: pages)
                        return [asked.title, asked.detail]
                    }),
                SharedAnswers.Case("colors", BrowserProfile.Color.allCases.map { [$0.rawValue, $0.label] as [Any] + [$0.rgb.0, $0.rgb.1, $0.rgb.2] }),
            ])
    }
}
