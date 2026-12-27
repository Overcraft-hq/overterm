import XCTest

@testable import Overterm
@testable import OvertermCore

/// Learning as you go, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): which launch this is, what a fresh install sets,
/// the welcome sheet, the Start card's steps and tips fed events in order,
/// every sentence the card and the tips say, and the setup check's rows.
/// Every path here is made up; `home` is a made-up one.
final class OnboardingAnswerTests: XCTestCase {
    static let home = "/home/person"

    // MARK: First run and a fresh install

    static func launch(_ launch: FirstRun.Launch) -> [String: Any] {
        switch launch {
        case .fresh: ["fresh": true]
        case .upgraded(let from): ["upgraded": from as Any? ?? NSNull()]
        case .same: ["same": true]
        }
    }

    func testFirstRun() {
        var cases: [SharedAnswers.Case] = []
        for last in [nil, "", "1.6.9", "1.7.0", "2.0.0"] as [String?] {
            for session in [false, true] {
                for settings in [false, true] {
                    for check in [false, true] {
                        let answer = FirstRun.decide(
                            lastRunVersion: last, hasSession: session, hasSettingsFile: settings,
                            lastUpdateCheck: check ? Date(timeIntervalSince1970: 1_800_000_000) : nil, current: "1.7.0")
                        cases.append(
                            .init(
                                ["last": last as Any? ?? NSNull(), "hasSession": session, "hasSettingsFile": settings, "hasUpdateCheck": check, "current": "1.7.0"],
                                Self.launch(answer)))
                    }
                }
            }
        }
        SharedAnswers.check("onboarding", "first-run", cases)
    }

    func testFreshInstall() {
        var hide: [SharedAnswers.Case] = []
        for known in [false, true] {
            for mask in 0..<8 {
                for set in [[], ["docker.enabled"], ["kubernetes.enabled", "terraform.enabled"]] {
                    let tools = FreshInstall.Tools(pathKnown: known, docker: mask & 1 != 0, kubectl: mask & 2 != 0, terraform: mask & 4 != 0)
                    hide.append(
                        .init(
                            ["pathKnown": known, "docker": tools.docker, "kubectl": tools.kubectl, "terraform": tools.terraform, "set": set],
                            FreshInstall.panelsToHide(tools, isSet: { set.contains($0) }).map(\.rawValue)))
                }
            }
        }
        SharedAnswers.check("onboarding", "panels-to-hide", hide)
        let stored: [[String]] = [[], ["docker"], ["terraform", "docker"], ["notes", "kubernetes", "nothing"], ["docker", "docker"]]
        SharedAnswers.check(
            "onboarding", "hidden",
            stored.map { list in
                let panels = FreshInstall.hidden(stored: list)
                return .init(list, ["panels": panels.map(\.rawValue), "line": FreshInstall.hiddenLine(panels) as Any? ?? NSNull()])
            })
        var themes: [SharedAnswers.Case] = []
        for ghostty in [false, true] {
            for settings in [false, true] {
                for available in [false, true] {
                    themes.append(
                        .init(
                            ["ghostty": ghostty, "settings": settings, "available": available],
                            FreshInstall.choosesTheme(ghosttySetsTheme: ghostty, settingsHasTheme: settings, themesAvailable: available)))
                }
            }
        }
        SharedAnswers.check("onboarding", "chooses-theme", themes)
        let configs = [
            "", "theme = Dracula", "theme=\"Gruvbox Dark\"", "# theme = Commented\ntheme = A\ntheme = B", "theme =", "  theme   =   light:x,dark:y  ",
            "config-file = more.conf\nconfig-file = ?optional.conf\nconfig-file = ?", "font-size = 12", "theme = \"", "theme = \"\"", "x = theme = y",
            "theme = a\r\ntheme = b", "\ttheme\t=\tTabbed", "themes = no", "config-file = \"quoted.conf\"",
        ]
        SharedAnswers.check(
            "onboarding", "ghostty-config",
            configs.map { text in
                let said = FreshInstall.ghosttyConfig(text)
                return .init(text, ["theme": said.theme as Any? ?? NSNull(), "includes": said.includes])
            })
        let trees: [([String], [String: String])] = [
            (["/cfg/config"], [:]),
            (["/cfg/config"], ["/cfg/config": "theme = A"]),
            (["/cfg/config", "/cfg/second"], ["/cfg/config": "theme = A", "/cfg/second": "theme ="]),
            (["/cfg/config"], ["/cfg/config": "config-file = more.conf", "/cfg/more.conf": "theme = B"]),
            (["/cfg/config"], ["/cfg/config": "config-file = /other/abs.conf", "/other/abs.conf": "theme = C"]),
            (["/cfg/config"], ["/cfg/config": "theme = A\nconfig-file = reset.conf", "/cfg/reset.conf": "theme ="]),
            (["/cfg/config"], ["/cfg/config": "config-file = config"]),
            (["/cfg/config"], ["/cfg/config": (1...70).map { "config-file = missing\($0).conf" }.joined(separator: "\n")]),
            (
                ["/cfg/config"],
                Dictionary(uniqueKeysWithValues: [("/cfg/config", (1...20).map { "config-file = f\($0)" }.joined(separator: "\n"))] + (1...20).map { ("/cfg/f\($0)", "x = 1") })
            ),
            (["/cfg/config"], ["/cfg/config": "config-file = sub/a.conf", "/cfg/sub/a.conf": "config-file = b.conf", "/cfg/sub/b.conf": "theme = Deep"]),
            (["/cfg/config"], ["/cfg/config": "config-file = ./same/../config"]),
        ]
        SharedAnswers.check(
            "onboarding", "ghostty-sets-theme",
            trees.map { tree in
                .init(
                    ["files": tree.0, "contents": tree.1],
                    FreshInstall.ghosttySetsTheme(files: tree.0.map { URL(fileURLWithPath: $0) }, read: { tree.1[$0.path] }))
            })
    }

    func testWelcome() {
        SharedAnswers.check("onboarding", "welcome-lines", SidebarPanel.allCases.map { .init($0.rawValue, Welcome.line(of: $0)) })
        SharedAnswers.check(
            "onboarding", "theme-choice",
            Welcome.ThemeChoice.allCases.map { choice in
                .init(
                    choice.rawValue,
                    [
                        "title": choice.title, "themes": choice.themes,
                        "settings": choice.settings.map { setting -> [Any] in
                            switch setting.value {
                            case .string(let text)?: [setting.key, text]
                            case .bool(let flag)?: [setting.key, flag]
                            case nil: [setting.key, NSNull()]
                            default: [setting.key, "other"]
                            }
                        },
                    ] as [String: Any])
            })
        var notes: [SharedAnswers.Case] = []
        let names = ["", FreshInstall.darkTheme, FreshInstall.lightTheme, "Dracula"]
        for dark in names {
            for light in names {
                for follows in [false, true] {
                    for ghostty in [false, true] {
                        let theme = StartText.Theme(dark: dark, light: light, follows: follows, ghosttyConfig: ghostty)
                        notes.append(
                            .init(
                                ["dark": dark, "light": light, "follows": follows, "ghosttyConfig": ghostty],
                                [
                                    "current": Welcome.ThemeChoice.current(dark: dark, light: light, follows: follows)?.rawValue as Any? ?? NSNull(),
                                    "note": Welcome.themeNote(theme) as Any? ?? NSNull(), "line": StartText.themeLine(theme),
                                ] as [String: Any]))
                    }
                }
            }
        }
        SharedAnswers.check("onboarding", "theme", notes)
    }

    // MARK: The Start card

    static let origin = 1_800_000_000.0

    static func date(_ seconds: Double) -> Date { Date(timeIntervalSince1970: origin + seconds) }
    static func seconds(_ date: Date?) -> Any { date.map { $0.timeIntervalSince1970 - origin } ?? NSNull() }

    static func banner(_ banner: StartState.Banner?) -> Any {
        switch banner {
        case nil: NSNull()
        case .needsYou(let tab, let mark, let id)?: ["needsYou": tab, "mark": mark.rawValue, "id": id?.uuidString as Any? ?? NSNull()]
        case .production(.kubernetes(let context))?: ["kubernetes": context]
        case .production(.terraform(let root))?: ["terraform": root]
        case .agentTools?: ["agentTools": true]
        }
    }

    static func state(_ state: StartState) -> [String: Any] {
        [
            "steps": Dictionary(uniqueKeysWithValues: state.steps.map { ($0.key.rawValue, seconds($0.value)) }),
            "card": state.card?.rawValue as Any? ?? NSNull(), "tips": state.tips, "asked": state.asked, "tipsSeen": state.storedTips,
            "paletteOpens": state.paletteOpens, "fresh": state.fresh, "banner": banner(state.banner), "placedAt": seconds(state.bannerPlacedAt),
            "displaced": banner(state.displaced), "waiting": state.waiting.map { banner($0) }, "bannerThisLaunch": state.bannerThisLaunch,
            "paletteTip": state.paletteTip, "blocked": state.blocked, "inFront": state.inFront, "doneCount": state.doneCount,
            "current": state.current?.rawValue as Any? ?? NSNull(), "isShown": state.isShown, "holdsAsk": state.holdsNotificationAsk,
            "shown": banner(state.shownBanner), "allDone": state.allDone,
        ]
    }

    static let tab = "11111111-2222-3333-4444-555555555555"
    static let other = "AAAAAAAA-2222-3333-4444-555555555555"

    static func event(_ op: [String: Any]) -> StartState.Event {
        let id = (op["id"] as? String).flatMap(UUID.init(uuidString:))
        switch op["event"] as! String {
        case "inRepository": return .inRepository
        case "agentChosen": return .agentChosen
        case "agentTabStarted": return .agentTabStarted
        case "taskCreated": return .taskCreated
        case "inboxOpened": return .inboxOpened(waiting: op["waiting"] as! Bool)
        case "waitingTabSelected": return .waitingTabSelected(id)
        case "changesShown": return .changesShown
        case "markRaised": return .markRaised(StartState.Mark(rawValue: op["mark"] as! String)!, tab: op["tab"] as! String, id: id)
        case "kubernetes": return .productionPane(.kubernetes(context: op["context"] as! String))
        case "terraform": return .productionPane(.terraform(root: op["root"] as! String))
        default: return .paletteOpened
        }
    }

    func testTheCard() {
        func ev(_ name: String, _ at: Double = 0, _ extra: [String: Any] = [:]) -> [String: Any] {
            extra.merging(["op": "apply", "event": name, "at": at]) { a, _ in a }
        }
        let fresh: [String: Any] = ["op": "launched", "launch": "fresh"]
        let upgraded: [String: Any] = ["op": "launched", "launch": "upgraded"]
        let same: [String: Any] = ["op": "launched", "launch": "same"]
        let mark: [String: Any] = ["mark": "waiting", "tab": "build", "id": Self.tab]
        let sequences: [[[String: Any]]] = [
            [],
            [fresh],
            [fresh, same],
            [["op": "gettingStarted"], upgraded],
            [fresh, ev("inRepository", 5), ev("inRepository", 9), ev("agentChosen", 20), ev("taskCreated", 60), ev("inboxOpened", 70, ["waiting": false])],
            [fresh, ev("inboxOpened", 70, ["waiting": true]), ev("waitingTabSelected", 80), ev("changesShown", 4000)],
            [
                fresh, ev("markRaised", 10, mark), ev("waitingTabSelected", 10.5, ["id": Self.tab]), ev("waitingTabSelected", 12, ["id": Self.other]),
                ev("waitingTabSelected", 13, ["id": Self.tab]),
            ],
            [fresh, ev("agentTabStarted", 1), ev("markRaised", 2, mark), ["op": "dismiss", "at": 3]],
            [
                fresh, ev("agentTabStarted", 1), ev("kubernetes", 2, ["context": "prod-eu"]), ev("terraform", 3, ["root": "infra/prod"]), ["op": "dismiss", "at": 4],
                ["op": "dismiss", "at": 5],
            ],
            [
                fresh, ["op": "room", "blocked": true, "inFront": true, "at": 1], ev("agentTabStarted", 2), ev("markRaised", 3, mark),
                ["op": "room", "blocked": false, "inFront": true, "at": 9], ev("waitingTabSelected", 9.5, ["id": Self.tab]),
                ev("waitingTabSelected", 10, ["id": Self.tab]),
            ],
            [
                fresh, ["op": "room", "blocked": false, "inFront": false, "at": 1], ev("terraform", 2, ["root": "infra"]),
                ["op": "room", "blocked": false, "inFront": true, "at": 3],
            ],
            [
                fresh, ev("paletteOpened", 1), ev("paletteOpened", 2), ev("inRepository", 2.5), ev("paletteOpened", 3), ev("paletteOpened", 4), ["op": "reset"],
                ev("paletteOpened", 5),
            ],
            [fresh, ev("agentTabStarted", 1), ["op": "dismiss", "at": 2], ev("kubernetes", 3, ["context": "c"]), ["op": "reset"], ev("agentTabStarted", 4)],
            [fresh, ["op": "tips", "on": false], ev("markRaised", 1, mark), ev("paletteOpened", 2), ["op": "tips", "on": true], ev("agentTabStarted", 3)],
            [fresh, ev("markRaised", 1, mark), ["op": "tips", "on": false]],
            [fresh, ["op": "toggled"], ["op": "toggled"], ["op": "closed"], ["op": "toggled"], ["op": "gettingStarted"], ["op": "tips", "on": false]],
            [fresh, ev("markRaised", 1, ["mark": "failed", "tab": "deploy"]), ev("waitingTabSelected", 3)],
            [
                fresh, ev("markRaised", 1, ["mark": "done", "tab": "a", "id": Self.tab]), ev("markRaised", 2, ["mark": "failed", "tab": "b"]),
                ev("inboxOpened", 3, ["waiting": true]),
            ],
            [upgraded, ev("markRaised", 1, mark), ev("agentTabStarted", 2)],
            [same, ev("agentTabStarted", 1), ev("agentTabStarted", 2)],
        ]
        SharedAnswers.check(
            "onboarding", "start-state",
            sequences.map { ops in
                var state = StartState(tips: true)
                var placed: [Any] = []
                for op in ops {
                    let at = Self.date((op["at"] as? NSNumber)?.doubleValue ?? 0)
                    switch op["op"] as! String {
                    case "launched":
                        let launch: FirstRun.Launch =
                            switch op["launch"] as! String {
                            case "fresh": .fresh
                            case "upgraded": .upgraded(from: "1.6.9")
                            default: .same
                            }
                        state = state.launched(launch)
                    case "apply":
                        let (next, tip) = state.apply(Self.event(op), now: at)
                        state = next
                        placed.append(Self.banner(tip))
                    case "dismiss":
                        let (next, tip) = state.dismissingTip(now: at)
                        state = next
                        placed.append(Self.banner(tip))
                    case "room":
                        let (next, tip) = state.withRoom(blocked: op["blocked"] as! Bool, inFront: op["inFront"] as! Bool, now: at)
                        state = next
                        placed.append(Self.banner(tip))
                    case "reset": state = state.resettingTips()
                    case "gettingStarted": state = state.gettingStarted()
                    case "toggled": state = state.toggled()
                    case "closed": state = state.closed()
                    case "tips": state = state.withTips(op["on"] as! Bool)
                    default: XCTFail("no such operation")
                    }
                }
                return .init(["operations": ops], ["state": Self.state(state), "placed": placed])
            })
        let kept: [(String?, [String: Double], Bool, [String], Int)] = [
            (nil, [:], true, [], 0), ("open", ["repository": 5, "nothing": 6], false, ["needsYou", "unknown", "clearMoved"], 7),
            ("collapsed", ["task": 1], true, [], -2), ("gone", [:], true, ["agentTools", "agentTools"], 2),
        ]
        SharedAnswers.check(
            "onboarding", "stored",
            kept.map { item in
                let state = StartState(
                    storedCard: item.0, storedSteps: item.1.mapValues { Self.date($0) as Any }, tips: item.2, storedTips: item.3, paletteOpens: item.4)
                return .init(
                    ["card": item.0 as Any? ?? NSNull(), "steps": item.1, "tips": item.2, "tipsSeen": item.3, "paletteOpens": item.4],
                    Self.state(state))
            })
    }

    // MARK: The card's words and the setup check

    static func setupFacts(_ input: [String: Any]) -> SetupFacts {
        var agents: [Agent: AgentFinder.Result] = [:]
        for (name, value) in input["agents"] as? [String: Any] ?? [:] {
            guard let agent = Agent(rawValue: name) else { continue }
            if let found = value as? [String: Any] {
                agents[agent] = .found(URL(fileURLWithPath: found["path"] as! String), onPath: found["onPath"] as! Bool)
            } else {
                agents[agent] = value as? String == "missing" ? .missing : .unknown
            }
        }
        return SetupFacts(
            shellAnswered: input["shellAnswered"] as! Bool, agents: agents,
            usedBefore: Set((input["usedBefore"] as? [String] ?? []).compactMap(Agent.init(rawValue:))), developerTools: input["developerTools"] as? Bool ?? true,
            gh: (input["gh"] as? String).map { URL(fileURLWithPath: $0) }, ghOnPath: (input["ghOnPath"] as? String).map { URL(fileURLWithPath: $0) },
            geminiSystemDefaults: input["gemini"] as? Bool ?? false,
            notifications: (input["notifications"] as? String).flatMap(NotificationPermission.init(rawValue:)), toolGroups: input["toolGroups"] as? Int ?? 0,
            bridgeServing: input["serving"] as? Bool ?? false)
    }

    nonisolated(unsafe) static let setups: [[String: Any]] = [
        ["shellAnswered": false],
        ["shellAnswered": true],
        [
            "shellAnswered": true,
            "agents": [
                "claude": ["path": "/home/person/.local/bin/claude", "onPath": true], "codex": ["path": "/opt/homebrew/bin/codex", "onPath": true],
                "gemini": ["path": "/home/person/.npm/bin/gemini", "onPath": false], "pi": "missing", "opencode": "unknown",
            ],
            "usedBefore": ["codex", "gemini"], "gh": "/opt/homebrew/bin/gh", "gemini": true, "notifications": "notAsked", "toolGroups": 1, "serving": true,
        ],
        [
            "shellAnswered": true, "agents": ["pi": ["path": "/usr/local/bin/pi", "onPath": true], "gemini": ["path": "/usr/local/bin/gemini", "onPath": true]],
            "developerTools": false, "ghOnPath": "/home/person/bin/gh", "notifications": "denied", "toolGroups": 8, "serving": false,
        ],
        ["shellAnswered": true, "agents": ["claude": "missing"], "notifications": "allowed", "toolGroups": 3, "serving": true, "gh": "/usr/bin/gh"],
    ]

    static func row(_ row: SetupRow) -> [String: Any] {
        let action: Any =
            switch row.action {
            case nil: NSNull()
            case .command(let text)?: ["command": text]
            case .page(let url)?: ["page": url.absoluteString]
            case .settings(let section, let key)?: ["settings": section.title, "key": key as Any? ?? NSNull()]
            case .allowNotifications?: ["allowNotifications": true]
            }
        return [
            "id": row.id.key, "title": row.title, "detail": row.detail, "found": row.found, "problem": row.isProblem,
            "looked": row.looked as Any? ?? NSNull(), "action": action, "more": row.more,
        ]
    }

    func testTheWords() {
        let bound = [
            "file.openFolder": "⌘O", "tasks.new": "⌘N", "inbox.show": "⌘I", "tabs.nextAttention": "⌃⌘↓", "changes.toggle": "⇧⌘D", "review.branch": "⇧⌘R",
            "palette.show": "⌘K", "terminal.clear": "⇧⌘K",
        ]
        var cases: [SharedAnswers.Case] = []
        for keys in [bound, [:]] {
            let text = StartText(keys: keys)
            for setup in [nil] + Self.setups.map { Optional($0) } {
                for agent in ["claude", "shell"] {
                    for inRepository in [false, true] {
                        let facts = StartText.Facts(
                            inRepository: inRepository, setup: setup.map(Self.setupFacts), taskAgent: agent, anyNeedsYou: inRepository)
                        let steps: [[String: Any]] = StartState.Step.allCases.map { step in
                            let button: Any =
                                text.button(of: step, facts: facts).map {
                                    [
                                        "title": $0.title, "command": $0.command, "key": $0.key as Any? ?? NSNull(),
                                        "disabled": $0.disabledReason as Any? ?? NSNull(), "label": $0.accessibilityLabel,
                                    ]
                                } ?? NSNull()
                            return ["title": StartText.title(of: step), "line": text.line(of: step, facts: facts), "button": button]
                        }
                        cases.append(
                            .init(
                                ["keys": keys, "setup": setup as Any? ?? NSNull(), "taskAgent": agent, "inRepository": inRepository],
                                ["steps": steps, "shellOnly": facts.shellOnly, "done": text.doneLine] as [String: Any]))
                    }
                }
            }
        }
        SharedAnswers.check("onboarding", "start-text", cases)
        let banners: [StartState.Banner] = [
            .needsYou(tab: "build", mark: .waiting), .needsYou(tab: "deploy", mark: .done), .needsYou(tab: "x", mark: .failed),
            .production(.kubernetes(context: "prod-eu")), .production(.terraform(root: "infra/prod")), .agentTools,
        ]
        var tips: [SharedAnswers.Case] = []
        for keys in [bound, [:]] {
            for banner in banners {
                for permission in [nil, NotificationPermission.notAsked, .allowed] {
                    let buttons = StartText.tipButtons(banner, permission: permission).map { button -> [String: Any] in
                        let action: Any =
                            switch button.action {
                            case .openInbox: "openInbox"
                            case .allowNotifications: "allowNotifications"
                            case .settings(let section, let key): ["settings": section.title, "key": key as Any? ?? NSNull()]
                            case .dismiss: "dismiss"
                            case .turnOffTips: "turnOffTips"
                            }
                        return ["title": button.title, "action": action, "id": button.id]
                    }
                    tips.append(
                        .init(
                            ["keys": keys, "banner": Self.banner(banner), "permission": permission?.rawValue as Any? ?? NSNull()],
                            [
                                "words": StartText(keys: keys).tip(banner), "offer": StartText.tipOffer(banner, permission: permission) as Any? ?? NSNull(),
                                "buttons": buttons,
                            ] as [String: Any]))
                }
            }
            for ghostty in [false, true] {
                tips.append(.init(["keys": keys, "paletteTip": ghostty], StartText(keys: keys).paletteTip(ghosttyConfig: ghostty)))
            }
        }
        SharedAnswers.check("onboarding", "tips", tips)
        var setups: [SharedAnswers.Case] = []
        for setup in Self.setups {
            let facts = Self.setupFacts(setup)
            let step: Any =
                switch StartText.agentStep(facts) {
                case .asking: "asking"
                case .noAnswer: "noAnswer"
                case .noneFound: "noneFound"
                case .choose(let choices): choices.map { [$0.value, $0.title] }
                }
            setups.append(
                .init(
                    setup,
                    [
                        "rows": SetupCheck.rows(facts: facts, home: Self.home).map(Self.row), "agentStep": step,
                        "problems": StartText.problems(facts, home: Self.home).map { $0.id.key }, "found": facts.agentsFound.map(\.rawValue),
                    ] as [String: Any]))
        }
        SharedAnswers.check("onboarding", "setup", setups)
        SharedAnswers.check("onboarding", "choice-title", ["claude", "gemini", "shell", "nothing"].map { .init($0, StartText.choiceTitle($0)) })
        SharedAnswers.check(
            "onboarding", "duration", [-5.0, 0, 59.9, 60, 3599, 3600, 7200, 172_799, 172_800, 1_000_000].map { .init($0, SetupCheck.duration($0)) })
        let times: [([String: Double], Double?)] = [
            ([:], nil), (["repository": 30], 0), (["repository": 30, "task": 400, "changes": 90_000], 0), (["agent": 100, "answered": 50], nil),
            (["changes": 7200], 3600), (["repository": 10], 20),
        ]
        SharedAnswers.check(
            "onboarding", "step-times",
            times.map { item in
                let steps = Dictionary(uniqueKeysWithValues: item.0.map { (StartState.Step(rawValue: $0.key)!, Self.date($0.value)) })
                return .init(
                    ["steps": item.0, "firstLaunch": item.1 as Any? ?? NSNull()],
                    SetupCheck.stepTimes(steps, firstLaunch: item.1.map(Self.date)) as Any? ?? NSNull())
            })
        let collapsed = [StartState(), StartState(steps: [.repository: Self.date(1), .changes: Self.date(2)])]
        SharedAnswers.check("onboarding", "collapsed", collapsed.map { .init(Array($0.steps.keys.map(\.rawValue)).sorted(), StartText.collapsed($0)) })
    }
}
