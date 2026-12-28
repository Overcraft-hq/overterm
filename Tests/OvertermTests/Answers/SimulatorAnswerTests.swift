import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermSimulator

/// The iOS simulator's pure halves, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): what `simctl list` says there is
/// (`SimulatorList`), what `simctl` is asked (`SimulatorControl.Verb`,
/// `SimulatorSetting`, `SimulatorPush`), what an agent hands the tools
/// (`SimulatorAgentInput`), where a click lands and how the device is laid
/// out (`SimulatorDisplayView`), which CoreSimulator takes the legacy input
/// (`SimulatorHost`), and the tools' calls over a fake `simctl` and pane
/// (`SimulatorMCP`) — no device is booted, read or touched.
@MainActor
final class SimulatorAnswerTests: XCTestCase {
    /// A number as text, to six places: the two sides' JSON numbers aren't
    /// written alike.
    private func places(_ value: Double, _ count: Int = 6) -> String { String(format: "%.\(count)f", locale: Locale(identifier: "en_US_POSIX"), value) }

    private func parsed(_ json: String) -> Any { (try? JSONSerialization.jsonObject(with: Data(json.utf8), options: .fragmentsAllowed)) ?? NSNull() }

    private func said(_ device: SimulatorDevice) -> [String: Any] {
        ["udid": device.udid, "name": device.name, "runtime": device.runtime, "isBooted": device.isBooted, "label": device.label]
    }

    // MARK: What simctl lists

    static let listings = [
        """
        {"devices": {
          "com.apple.CoreSimulator.SimRuntime.iOS-18-6": [
            {"udid": "AAA", "name": "iPhone 16 Pro", "state": "Shutdown", "isAvailable": true},
            {"udid": "OLD", "name": "iPhone 8", "state": "Shutdown", "isAvailable": false}],
          "com.apple.CoreSimulator.SimRuntime.iOS-26-2": [
            {"udid": "BBB", "name": "iPad Air 11-inch (M3)", "state": "Shutdown", "isAvailable": true},
            {"udid": "CCC", "name": "iPhone 17 Pro", "state": "Booted", "isAvailable": true}],
          "com.apple.CoreSimulator.SimRuntime.watchOS-26-2": [
            {"udid": "DDD", "name": "Apple Watch Series 11 (46mm)", "state": "Shutdown", "isAvailable": true}]
        }}
        """,
        #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-9-3": [{"udid": "N", "name": "Nine", "state": "Shutdown"}], "com.apple.CoreSimulator.SimRuntime.iOS-10-0": [{"udid": "T", "name": "Ten", "state": "Shutdown"}], "com.apple.CoreSimulator.SimRuntime.iOS-10-1": [{"udid": "TO", "name": "Ten one", "state": "Shutdown"}]}}"#,
        #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [{"udid": "A", "name": "Zed", "state": "Booted"}, {"udid": "B", "name": "Alpha", "state": "Booted"}, {"udid": "C", "name": "Mid", "state": "Shutting Down"}, {"udid": "D", "name": "Low", "state": "booted"}]}}"#,
        #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [{"udid": "A", "name": "One", "isAvailable": 0}, {"udid": "B", "name": "Two", "isAvailable": 1}, {"udid": "C", "name": "Three", "isAvailable": "false"}, {"udid": "D", "name": "Four", "isAvailable": null}, {"udid": "E", "name": "Five", "isAvailable": 2}]}}"#,
        #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [{"udid": 7, "name": "Number"}, {"name": "No udid"}, {"udid": "N", "name": null}, {"udid": "OK", "name": "Fine"}]}}"#,
        #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [{"udid": "A", "name": "One"}, "not a device"], "com.apple.CoreSimulator.SimRuntime.iOS-18-0": [{"udid": "B", "name": "Kept"}]}}"#,
        #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": {"udid": "A", "name": "Not a list"}, "com.apple.CoreSimulator.SimRuntime.xrOS-2-0": [{"udid": "V", "name": "Vision", "state": "Booted"}]}}"#,
        #"{"devices": {"something-else": [{"udid": "S", "name": "Shape"}], "com.apple.CoreSimulator.SimRuntime.iOS-beta": [{"udid": "B", "name": "Beta"}], "com.apple.CoreSimulator.SimRuntime.tvOS-26": [{"udid": "TV", "name": "Apple TV"}]}}"#,
        #"{"devices": {}}"#, #"{"devices": []}"#, #"{"other": {}}"#, "[]", "", "not json", #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": []}}"#,
        #"{"devices": {"com.apple.CoreSimulator.SimRuntime.iOS-26-2": [{"udid": "Ü", "name": "Ünïcode", "state": "Booted"}]}}"#,
    ]

    func testTheList() {
        SharedAnswers.check(
            "simulator", "devices", Self.listings.map { SharedAnswers.Case($0, SimulatorList.devices(fromJSON: Data($0.utf8)).map(said)) })
        let names = [
            "com.apple.CoreSimulator.SimRuntime.iOS-26-2", "com.apple.CoreSimulator.SimRuntime.watchOS-11-0", "something-else", "", "iOS-26-2",
            "com.apple.CoreSimulator.SimRuntime.iOS", "com.apple.CoreSimulator.SimRuntime.iOS-beta-2", "com.apple.CoreSimulator.SimRuntime.iOS--26--2",
            "com.apple.CoreSimulator.SimRuntime.", "SimRuntime.tvOS-26-0-1", "a.SimRuntime.b.SimRuntime.iOS-1-2", "com.apple.CoreSimulator.SimRuntime.iOS-+3-0",
            "com.apple.CoreSimulator.SimRuntime.iOS-99999999999999999999-0", "com.apple.CoreSimulator.SimRuntime.-26-2", "x-1",
        ]
        SharedAnswers.check("simulator", "runtime-name", names.map { SharedAnswers.Case($0, SimulatorList.runtimeName($0)) })

        let a = SimulatorDevice(udid: "A", name: "iPhone 17 Pro", runtime: "iOS 26.2", isBooted: true)
        let b = SimulatorDevice(udid: "B", name: "iPad Air", runtime: "iOS 26.2", isBooted: true)
        let c = SimulatorDevice(udid: "C", name: "iPhone 16e", runtime: "iOS 18.6", isBooted: false)
        let d = SimulatorDevice(udid: "D", name: "iPhone SE", runtime: "iOS 18.6", isBooted: false)
        let lists: [String: [SimulatorDevice]] = ["two booted": [a, b, c], "none booted": [c, d], "empty": []]
        var cases: [SharedAnswers.Case] = []
        for name in lists.keys.sorted() {
            for picked in [nil, "A", "B", "C", "D", "gone"] as [String?] {
                for booting in [nil, "C", "D"] as [String?] {
                    let shown = SimulatorList.shown(in: lists[name]!, picked: picked, booting: booting)
                    cases.append(
                        SharedAnswers.Case(
                            ["devices": lists[name]!.map(said), "picked": picked ?? NSNull(), "booting": booting ?? NSNull()] as [String: Any],
                            shown?.udid ?? NSNull()))
                }
            }
        }
        SharedAnswers.check("simulator", "shown", cases)
    }

    // MARK: What simctl is asked

    func testTheVerbs() {
        let udid = "11111111-2222-3333-4444-555555555555"
        let verbs: [(String, String, SimulatorControl.Verb)] = [
            ("openURL", "https://example.test/a?b=1", .openURL("https://example.test/a?b=1")), ("openURL", "myapp://orders/1", .openURL("myapp://orders/1")),
            ("install", "/repo/acme/build/Shop.app", .install(URL(fileURLWithPath: "/repo/acme/build/Shop.app"))),
            ("install", "/repo/acme/build/My Shop.app/", .install(URL(fileURLWithPath: "/repo/acme/build/My Shop.app/"))),
            ("launch", "com.example.shop", .launch("com.example.shop")), ("terminate", "com.example.shop", .terminate("com.example.shop")),
        ]
        SharedAnswers.check(
            "simulator", "verbs",
            verbs.map {
                SharedAnswers.Case(["verb": $0.0, "value": $0.1, "udid": udid], ["arguments": $0.2.arguments(udid), "failure": $0.2.failure] as [String: Any])
            }
                + [true, false].map { dark in
                    SharedAnswers.Case(["verb": "appearance", "value": dark ? "dark" : "light", "udid": udid], ["arguments": SimulatorControl.appearanceArguments(udid, dark: dark)])
                })
        let typed = [
            "https://example.test", "localhost:3000", "localhost:3000/path?q=1", "localhost", "example.test", "example.test:8080/x", "myapp://orders/1",
            "http://localhost:3000", " https://example.test ", "", "  ", "two words", "192.168.1.2:8080", "127.0.0.1", "mailto:a@example.test",
            "file:///etc/passwd", "javascript:alert(1)", "data:text/html,hi", "about:blank", ":3000", "host:+3000", "a:b", "localhost:abc", "-x",
            "ftp://files.example.test/a", "https://例え.テスト/パス", "%zz", "[::1]:3000", "http://[::1]:3000/", "x:", "HTTPS://EXAMPLE.TEST",
        ]
        SharedAnswers.check("simulator", "openable-url", typed.map { SharedAnswers.Case($0, SimulatorControl.openableURL($0) ?? NSNull()) })
        SharedAnswers.check(
            "simulator", "boot-failure",
            [
                ("iPhone 17 Pro", "An error was encountered processing the command (domain=com.apple.CoreSimulator.SimError, code=405):\nUnable to boot device in current state: Booted"),
                ("iPad", ""), ("iPad", "\n  \n"), ("iPad", String(repeating: "word ", count: 60)), ("iPad", "  one  \n\n  two\r\nthree  "),
            ].map { SharedAnswers.Case(["name": $0.0, "said": $0.1], SimulatorViewController.bootFailure($0.0, said: $0.1)) })
        SharedAnswers.check("simulator", "open-tip", [true, false].map { SharedAnswers.Case($0, SimulatorViewController.openTip(takesInput: $0)) })
    }

    func testTheSettings() {
        let udid = "11111111-2222-3333-4444-555555555555"
        var settings: [([String: Any], SimulatorSetting)] = [
            (["setting": "appearance", "dark": true], .appearance(dark: true)), (["setting": "appearance", "dark": false], .appearance(dark: false)),
            (["setting": "increaseContrast", "on": true], .increaseContrast(true)), (["setting": "increaseContrast", "on": false], .increaseContrast(false)),
            (["setting": "statusBarOverride"], .statusBarOverride), (["setting": "statusBarClear"], .statusBarClear),
            (["setting": "push", "file": "/repo/acme/push/order.apns"], .push(file: "/repo/acme/push/order.apns", bundle: nil)),
            (["setting": "push", "file": "/repo/acme/push/order.apns", "bundle": "com.example.shop"], .push(file: "/repo/acme/push/order.apns", bundle: "com.example.shop")),
            (["setting": "locationClear"], .locationClear), (["setting": "shutdown"], .shutdown), (["setting": "erase"], .erase),
        ]
        for size in SimulatorSetting.ContentSize.allCases { settings.append((["setting": "contentSize", "size": size.rawValue], .contentSize(size))) }
        for (latitude, longitude) in [(41.0082, 28.9784), (-33.8688, 151.2093), (0, 0), (-0.0000001, 180), (90, -180), (12.3456789, -0.0000004)] {
            settings.append((["setting": "location", "latitude": latitude, "longitude": longitude], .location(latitude: latitude, longitude: longitude)))
        }
        for action in SimulatorSetting.PrivacyAction.allCases {
            for service in SimulatorSetting.PrivacyService.allCases {
                settings.append((["setting": "privacy", "action": action.rawValue, "service": service.rawValue], .privacy(action, service, bundle: nil)))
            }
            settings.append(
                (["setting": "privacy", "action": action.rawValue, "service": "photos", "bundle": "com.example.shop"], .privacy(action, .photos, bundle: "com.example.shop")))
        }
        SharedAnswers.check(
            "simulator", "settings",
            settings.map { input, setting in
                var input = input
                input["udid"] = udid
                return SharedAnswers.Case(
                    input,
                    [
                        "arguments": setting.arguments(udid), "done": setting.done(on: "iPhone 17 Pro"), "failure": setting.failure, "timeout": Int(setting.timeout),
                        "needsBooted": setting.needsBooted, "changesDevices": setting.changesDevices, "changesUI": setting.changesUI,
                    ] as [String: Any])
            })
        SharedAnswers.check(
            "simulator", "words",
            SimulatorSetting.ContentSize.allCases.map { SharedAnswers.Case(["contentSize": $0.rawValue], $0.title) }
                + SimulatorSetting.PrivacyAction.allCases.map { SharedAnswers.Case(["privacyAction": $0.rawValue], ["title": $0.title, "needsBundle": $0.needsBundle] as [String: Any]) }
                + SimulatorSetting.Reading.allCases.map { SharedAnswers.Case(["reading": $0.rawValue], $0.arguments(udid)) })

        let printed = [
            "dark\n", "light", "  dark  ", "unsupported", "unknown", "", "\n\n", "two words", String(repeating: "x", count: 60), String(repeating: "x", count: 61),
            "extra-large\nmore", "enabled\r\n", "\tdisabled", "\u{00A0}dark\u{00A0}", "\u{3000}light",
        ]
        SharedAnswers.check("simulator", "ui-value", printed.map { SharedAnswers.Case($0, SimulatorSetting.value(printed: $0) ?? NSNull()) })
        var states: [SharedAnswers.Case] = []
        for (appearance, size, contrast) in [
            ("dark\n", "large", "enabled"), ("light", "accessibility-medium\n", "disabled"), ("unknown", "huge", "maybe"), (nil, nil, nil) as (String?, String?, String?),
            ("", "extra-small", "unsupported"),
        ] {
            var state = SimulatorSetting.UIState()
            state.set(.appearance, appearance)
            state.set(.contentSize, size)
            state.set(.increaseContrast, contrast)
            states.append(
                SharedAnswers.Case(
                    ["appearance": appearance ?? NSNull(), "contentSize": size ?? NSNull(), "increaseContrast": contrast ?? NSNull()] as [String: Any],
                    [
                        "appearance": state.appearance ?? NSNull(), "contentSize": state.contentSize ?? NSNull(), "increaseContrast": state.increaseContrast ?? NSNull(),
                        "isDark": state.isDark ?? NSNull(), "size": state.size?.rawValue ?? NSNull(), "contrast": state.contrast ?? NSNull(),
                    ] as [String: Any]))
        }
        SharedAnswers.check("simulator", "ui-state", states)

        let said = [
            "", "\n", "one", "  one  \ntwo", "\n\n  second  ", "\r\nwindows\r\n", String(repeating: "é", count: 201), String(repeating: "a", count: 200),
            "\u{2028}after a separator", "\ttabbed\t", "\u{00A0}spaced\u{00A0}",
        ]
        SharedAnswers.check("simulator", "first-line", said.map { SharedAnswers.Case($0, SimulatorSetting.firstLine($0)) })
        let bundles = [
            "com.example.shop", " com.example.shop ", "-x", ".hidden", "1abc", "com.ex ample", "com.example;rm", "Ünicode", "", "a", String(repeating: "a", count: 155),
            String(repeating: "a", count: 156), "com_example-shop.App2", "com..example", "com.example.", "_private",
        ]
        SharedAnswers.check("simulator", "bundle-identifier", bundles.map { SharedAnswers.Case($0, SimulatorSetting.bundleIdentifier($0) ?? NSNull()) })
        let coordinates = [
            "41.0082, 28.9784", "41.0082,28.9784", "41.0082 28.9784", " -33.8688 , 151.2093 ", "90,180", "-90,-180", "90.1,0", "0,180.5", "1e3,0", "nan,0", "0x10,0",
            "infinity,0", "1,2,3", "1", "", ".,1", "+1.5,-.5", "1.,2.", "1.2.3,4", "٤١,٢٨", "41,0082 28,9784", "123456789012345678901,0",
        ]
        SharedAnswers.check(
            "simulator", "coordinate",
            coordinates.map {
                SharedAnswers.Case(
                    $0,
                    SimulatorSetting.coordinate($0).map {
                        ["latitude": SimulatorSetting.degrees($0.latitude), "longitude": SimulatorSetting.degrees($0.longitude)]
                    } ?? NSNull())
            })
        let degrees: [Double] = [41.0082, 28.9784, -0.0000001, 0, -0.0, 180, -90, 1e-7, 12.3456789, 0.0000004, 0.0000016, 1234567.1234567, 0.1, -151.2093]
        SharedAnswers.check("simulator", "degrees", degrees.map { SharedAnswers.Case($0, SimulatorSetting.degrees($0)) })

        let payloads = [
            #"{"aps": {"alert": "Hi"}}"#, #"{"aps": {"alert": "Hi"}, "Simulator Target Bundle": "com.example.shop"}"#,
            #"{"aps": {}, "Simulator Target Bundle": "-x"}"#, #"{"aps": null}"#, #"{"alert": "no aps"}"#, "[1, 2]", "\"text\"", "not json", "",
            #"{"aps": {}, "Simulator Target Bundle": 7}"#, "{\"aps\": \"" + String(repeating: "x", count: 4100) + "\"}",
            "{\"aps\": \"" + String(repeating: "x", count: 4084) + "\"}", #"{"aps": {}} trailing"#,
        ]
        SharedAnswers.check(
            "simulator", "push-target",
            payloads.map { text in
                let answer: Any =
                    switch SimulatorPush.targetBundle(of: Data(text.utf8)) {
                    case .success(let bundle): ["bundle": bundle.map { $0 as Any } ?? NSNull()]
                    case .failure(let problem): ["problem": problem.said]
                    }
                return SharedAnswers.Case(text, answer)
            })
    }

    // MARK: What an agent hands the tools

    func testWhatAnAgentHands() {
        let udids = [
            "11111111-2222-3333-4444-555555555555", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee", "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE", "booted", "",
            "11111111222233334444555555555555", "{11111111-2222-3333-4444-555555555555}", "11111111-2222-3333-4444-55555555555g",
            "11111111-2222-3333-4444-5555555555555", "1111111-12222-3333-4444-555555555555", " 11111111-2222-3333-4444-555555555555",
        ]
        SharedAnswers.check("simulator", "agent-udid", udids.map { SharedAnswers.Case($0, SimulatorAgentInput.isUDID($0)) })
        let bundles = [
            "com.example.shop", " com.example.Shop-2 ", "com..example", "shop", "-x", ".com.example", "com.example.", "com.example;rm", "a.b", "ab",
            "com.ex ample", "com.exämple.shop", String(repeating: "a", count: 127) + "." + String(repeating: "b", count: 127),
            String(repeating: "a", count: 128) + "." + String(repeating: "b", count: 127), "com.example_shop.App-2", "",
        ]
        SharedAnswers.check("simulator", "agent-bundle", bundles.map { SharedAnswers.Case($0, SimulatorAgentInput.bundleID($0) ?? NSNull()) })
        let urls = [
            "https://example.test/a?b=1", "myapp://orders/1", "localhost:3000", "file:///etc/passwd", "javascript:alert(1)", "JavaScript:alert(1)", "data:text/html,hi",
            "vbscript:x", "about:blank", "blob:https://x", "--erase", "", "   ", "two words", "example.test", "1app://x", "my_app://x", "my+app.v2-x://ok",
            String(repeating: "a", count: 4097), "https://" + String(repeating: "a", count: 4080), "mailto:a@example.test", "tel:+15555550100", ":3000",
        ]
        SharedAnswers.check(
            "simulator", "agent-url",
            urls.map { text in
                let answer: [String: Any] =
                    switch SimulatorAgentInput.url(text) {
                    case .open(let url): ["open": url]
                    case .refused(let why): ["refused": why]
                    }
                return SharedAnswers.Case(text, answer)
            })
        let ratios = ["0", "1", "0.5", "-0.1", "1.0000001", "\"0.5\"", "true", "false", "null", "1e-3", "[0.5]", "{}", "0.25", "-0"]
        SharedAnswers.check(
            "simulator", "agent-ratio", ratios.map { SharedAnswers.Case($0, SimulatorAgentInput.ratio(parsed($0)).map { places($0) } ?? NSNull()) })
        let texts = [
            "Hi!\n", "hello world", "café", "", String(repeating: "a", count: 500), String(repeating: "a", count: 501), "a\r\nb", "a\rb", "\t~`!@#$%^&*()_+-=[]{}\\|;:'\",<.>/?",
            "ABCXYZ abcxyz 0123456789", "😀", "e\u{0301}", String(repeating: "😀", count: 501), "tab\tand\nnew", "\u{00A0}",
        ]
        SharedAnswers.check(
            "simulator", "strokes",
            texts.map { text in
                let answer: Any =
                    switch SimulatorAgentInput.strokes(for: text) {
                    case .success(let strokes): strokes.map { [Int($0.code), $0.shift] as [Any] }
                    case .failure(let refusal): ["refused": refusal.message]
                    }
                return SharedAnswers.Case(text, answer)
            })
    }

    // MARK: Where a click lands

    func testTheGeometry() {
        let picture = CGRect(x: 50, y: 20, width: 200, height: 400)
        var clicks: [SharedAnswers.Case] = []
        let sets: [(CGRect, [(Double, Double)])] = [
            (picture, [(50.0, 420.0), (150, 220), (250, 20), (150, 20), (10, 220), (250.5, 20), (49.9, 100), (50, 19.99), (123.4, 321.9)]),
            (CGRect.zero, [(0, 0), (150, 220)]), (CGRect(x: 0, y: 0, width: 0, height: 10), [(0, 5)]),
        ]
        for (rect, points) in sets {
            for point in points {
                for flipped in [false, true] {
                    let ratio = SimulatorDisplayView.ratio(of: CGPoint(x: point.0, y: point.1), in: rect, flipped: flipped)
                    clicks.append(
                        SharedAnswers.Case(
                            [
                                "point": [point.0, point.1], "picture": [rect.minX, rect.minY, rect.width, rect.height], "flipped": flipped,
                            ] as [String: Any], ratio.map { ["x": places($0.x), "y": places($0.y)] } ?? NSNull()))
                }
            }
        }
        SharedAnswers.check("simulator", "click-ratio", clicks)
        var layouts: [SharedAnswers.Case] = []
        let panes = [CGRect(x: 0, y: 0, width: 420, height: 900), CGRect(x: 10, y: 30, width: 333, height: 333), CGRect(x: 0, y: 0, width: 31, height: 31), CGRect(x: 0, y: 0, width: 30, height: 900)]
        for natural in [
            CGSize(width: 1206, height: 2622), CGSize(width: 1640, height: 2360), CGSize(width: 2622, height: 1206), CGSize(width: 396, height: 484), CGSize.zero, CGSize(width: 1000, height: 1801),
        ] {
            for pane in panes {
                for thickness in [10.0, 0] {
                    let layout = SimulatorDisplayView.layout(natural: natural, in: pane, thickness: thickness)
                    func rect(_ r: CGRect) -> [String] { [places(r.minX, 3), places(r.minY, 3), places(r.width, 3), places(r.height, 3)] }
                    layouts.append(
                        SharedAnswers.Case(
                            ["natural": [natural.width, natural.height], "bounds": [pane.minX, pane.minY, pane.width, pane.height], "thickness": thickness] as [String: Any],
                            layout.map { ["screen": rect($0.screen), "body": rect($0.body), "radius": places($0.radius, 3)] as [String: Any] } ?? NSNull()))
                }
            }
        }
        SharedAnswers.check("simulator", "layout", layouts)
        let versions = ["1051.17.7", "1155.3", "1155.4", "1155.10", "1200.1", "1155.4.0", "1155", "1156", "", "abc", "1155.3a", "999.999", "01155.4", "1155.04"]
        SharedAnswers.check(
            "simulator", "legacy-input",
            versions.map { SharedAnswers.Case($0, SimulatorHost.suppressesLegacyInput($0)) } + [SharedAnswers.Case(NSNull(), SimulatorHost.suppressesLegacyInput(nil))])
    }

    // MARK: The tools' calls

    private let booted = SimulatorDevice(udid: "11111111-2222-3333-4444-555555555555", name: "iPhone 17 Pro", runtime: "iOS 26.2", isBooted: true)
    private let other = SimulatorDevice(udid: "AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE", name: "iPad Air", runtime: "iOS 26.2", isBooted: true)
    private let shut = SimulatorDevice(udid: "99999999-8888-7777-6666-555555555555", name: "iPhone 16e", runtime: "iOS 18.6", isBooted: false)

    func testTheCalls() async {
        let lists: [String: [SimulatorDevice]] = ["three": [booted, other, shut], "shut": [shut], "none": []]
        // Tool, its arguments as an agent sends them, the devices listed,
        // the device the column shows, whether it takes input, simctl's refusal.
        let calls: [(String, String, String, String?, Bool, String?)] = [
            ("sim_devices", "{}", "three", other.udid, false, nil), ("sim_devices", "{}", "three", other.udid, true, nil), ("sim_devices", "{}", "three", nil, false, nil),
            ("sim_devices", "{}", "three", shut.udid, true, nil), ("sim_devices", "{}", "shut", shut.udid, false, nil), ("sim_devices", "{}", "none", nil, false, nil),
            ("sim_open_url", #"{"url": "myapp://orders/1"}"#, "three", other.udid, false, nil),
            ("sim_open_url", #"{"url": "localhost:3000", "device": "11111111-2222-3333-4444-555555555555"}"#, "three", other.udid, false, nil),
            ("sim_open_url", #"{"url": "localhost:3000", "device": "11111111-2222-3333-4444-555555555555"}"#, "three", other.udid, false, "Failed\nmore"),
            ("sim_open_url", #"{"url": "file:///etc/passwd"}"#, "three", other.udid, false, nil), ("sim_open_url", "{}", "three", other.udid, false, nil),
            ("sim_open_url", #"{"url": 7}"#, "three", other.udid, false, nil), ("sim_open_url", #"{"url": "https://example.test"}"#, "shut", nil, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.shop"}"#, "three", other.udid, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.gone"}"#, "three", other.udid, false, "No such app\nmore"),
            ("sim_launch", #"{"bundle_id": "com.example.gone"}"#, "three", other.udid, false, String(repeating: "long ", count: 80)),
            ("sim_launch", #"{"bundle_id": "com.example.gone"}"#, "three", other.udid, false, "\n\n"),
            ("sim_launch", #"{"bundle_id": "-x"}"#, "three", other.udid, false, nil), ("sim_launch", "{}", "three", other.udid, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.shop", "device": "booted"}"#, "three", other.udid, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.shop", "device": 5}"#, "three", other.udid, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.shop", "device": "00000000-0000-0000-0000-000000000000"}"#, "three", other.udid, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.shop", "device": "99999999-8888-7777-6666-555555555555"}"#, "three", other.udid, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.shop", "device": "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"}"#, "three", nil, false, nil),
            ("sim_launch", #"{"bundle_id": "com.example.shop"}"#, "three", shut.udid, false, nil), ("sim_launch", #"{"bundle_id": "com.example.shop"}"#, "shut", nil, false, nil),
            ("sim_terminate", #"{"bundle_id": "com.example.shop"}"#, "three", nil, false, nil), ("sim_terminate", "{}", "three", nil, false, nil),
            ("sim_appearance", #"{"appearance": "dark"}"#, "three", other.udid, false, nil), ("sim_appearance", #"{"appearance": "light"}"#, "three", nil, false, "Refused"),
            ("sim_appearance", #"{"appearance": "sepia"}"#, "three", nil, false, nil), ("sim_appearance", "{}", "none", nil, false, nil),
            ("sim_tap", #"{"x": 0.5, "y": 0.5}"#, "three", other.udid, false, nil), ("sim_tap", #"{"x": 0.25, "y": 1}"#, "three", other.udid, true, nil),
            ("sim_tap", #"{"x": 1.5, "y": 0.5}"#, "three", other.udid, true, nil), ("sim_tap", #"{"x": 0.1}"#, "three", other.udid, true, nil),
            ("sim_tap", #"{"x": 0.12345, "y": 0.6789}"#, "three", shut.udid, true, nil), ("sim_tap", #"{"x": 0, "y": 0}"#, "three", nil, true, nil),
            ("sim_tap", #"{"x": 0.33333, "y": 0.0005}"#, "three", booted.udid, true, nil),
            ("sim_type", #"{"text": "Hi!\n"}"#, "three", other.udid, true, nil), ("sim_type", #"{"text": "Hi!\n"}"#, "three", other.udid, false, nil),
            ("sim_type", #"{"text": "café"}"#, "three", other.udid, true, nil), ("sim_type", "{}", "three", other.udid, true, nil),
            ("sim_unknown", "{}", "three", nil, false, nil),
        ]
        var cases: [SharedAnswers.Case] = []
        for (tool, json, list, shown, takesInput, refusal) in calls {
            let devices = lists[list]!
            let fake = FakeSimulatorControl(devices: devices)
            fake.refusal = refusal
            let screen = FakeSimulatorScreen(shownDevice: devices.first { $0.udid == shown }, takesInput: takesInput)
            SimulatorMCP.control = fake
            SimulatorMCP.sceneStandIn = { _ in SimulatorAgentScene(screen: screen) }
            let arguments = parsed(json) as? [String: Any] ?? [:]
            var answer: [String: Any]
            do {
                let result = try await SimulatorMCP.call(tool, arguments, pane: nil)
                let content = result["content"] as? [[String: Any]] ?? []
                answer = ["kind": "text", "text": content.compactMap { $0["text"] as? String }.joined(separator: "\n")]
            } catch let error as BrowserMCP.ToolError {
                answer = ["kind": error.kind == .arguments ? "arguments" : "result", "text": error.message]
            } catch {
                answer = ["kind": "other", "text": error.localizedDescription]
            }
            answer["ran"] = fake.ran
            answer["taps"] = screen.taps.map { [places($0.x), places($0.y)] }
            answer["typed"] = screen.typed.map { [Int($0.code), $0.shift] as [Any] }
            cases.append(
                SharedAnswers.Case(
                    [
                        "tool": tool, "arguments": parsed(json), "devices": list, "shown": shown ?? NSNull(), "takesInput": takesInput, "refusal": refusal ?? NSNull(),
                    ] as [String: Any], answer))
        }
        SimulatorMCP.control = LiveSimulatorControl()
        SimulatorMCP.sceneStandIn = nil
        SharedAnswers.check("simulator", "calls", cases)
        SharedAnswers.check(
            "simulator", "said",
            [
                SharedAnswers.Case("instructions", SimulatorMCP.instructions), SharedAnswers.Case("noneBooted", SimulatorMCP.noneBooted),
                SharedAnswers.Case("liveRefusal", SimulatorMCP.liveRefusal), SharedAnswers.Case("refusedSchemes", SimulatorAgentInput.refusedSchemes.sorted()),
            ])
    }
}
