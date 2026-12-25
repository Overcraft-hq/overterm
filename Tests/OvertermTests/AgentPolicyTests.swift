import XCTest

@testable import Overterm
@testable import OvertermKubernetes

/// ERA-N6: the policy profiles — their rules read through the tests' model
/// of each agent's matcher, the launch by agent, the production cluster's
/// reach — and the permission modes offered.
final class AgentPolicyTests: XCTestCase {
    private func claudeDenies(_ command: String, _ profile: AgentPolicyProfile) -> Bool {
        AgentKillGuard.denies(command, rules: profile.claudeRules)
    }

    private func opencodeDenies(_ command: String, _ profile: AgentPolicyProfile) -> Bool {
        command.components(separatedBy: CharacterSet(charactersIn: "|;&")).map { $0.trimmingCharacters(in: .whitespaces) }.contains { part in
            profile.opencodeRules.contains { pattern in
                let regex = "^" + NSRegularExpression.escapedPattern(for: pattern).replacingOccurrences(of: "\\*", with: ".*") + "$"
                return part.range(of: regex, options: .regularExpression) != nil
            }
        }
    }

    /// Gemini's regexes from the start of the command's JSON value.
    private func geminiDenies(_ command: String, _ profile: AgentPolicyProfile) -> Bool {
        let value = command + "\""
        return profile.geminiRegexes.contains { value.range(of: "^" + $0, options: .regularExpression) != nil }
    }

    private let cases: [AgentPolicyProfile: (denied: [String], allowed: [String])] = [
        .forcePush: (
            [
                "git push --force", "git push -f origin main", "git push origin main --force-with-lease", "git push origin +main", "git -C app push --force",
                "cd app && git push -f",
            ],
            ["git push", "git push origin main", "git push -u origin feat", "git push --follow-tags", "git fetch --force", "git status"]
        ),
        .pullRequestMerge: (
            [
                "gh pr merge", "gh pr merge 12 --squash", "gh pr -R acme/app merge 12", "gh api -X PUT repos/acme/app/pulls/12/merge",
                "gh api graphql -f query='mutation { mergePullRequest(input: {}) { clientMutationId } }'",
            ],
            ["gh pr view 12", "gh pr view 12 --json mergeable", "gh pr list", "gh pr checks 12", "git merge main"]
        ),
        .dockerPrune: (
            ["docker system prune -af", "docker volume prune", "docker image prune -a", "docker --context remote system prune"],
            ["docker ps", "docker system df", "docker volume ls", "docker image ls", "docker container prune"]
        ),
        .productionClusterWrites: (
            [
                "kubectl apply -f deploy.yaml", "kubectl -n prod delete pod web-1", "kubectl --context=acme-prod scale deploy/web --replicas=0",
                "kubectl rollout restart deploy/web", "kubectl exec -it web-1 -- sh", "helm upgrade web ./chart", "helm uninstall web",
                "cd k8s && kubectl apply -k .",
            ],
            [
                "kubectl get pods", "kubectl -n prod describe deploy web", "kubectl logs web-1", "kubectl rollout status deploy/web",
                "kubectl auth can-i create pods", "helm list", "helm status web", "kubectl diff -f deploy.yaml",
            ]
        ),
    ]

    func testEachProfileDeniesItsCommandsAndNotTheReads() {
        for (profile, commands) in cases {
            for command in commands.denied {
                XCTAssertTrue(claudeDenies(command, profile), "Claude \(profile) \(command)")
                XCTAssertTrue(opencodeDenies(command, profile), "opencode \(profile) \(command)")
                XCTAssertTrue(geminiDenies(command, profile), "Gemini \(profile) \(command)")
            }
            for command in commands.allowed {
                XCTAssertFalse(claudeDenies(command, profile), "Claude \(profile) \(command)")
                XCTAssertFalse(opencodeDenies(command, profile), "opencode \(profile) \(command)")
                XCTAssertFalse(geminiDenies(command, profile), "Gemini \(profile) \(command)")
            }
        }
    }

    func testTheRulesSurviveClaudeCodesSplitterAndGeminisLiterals() {
        for profile in AgentPolicyProfile.allCases {
            for rule in profile.claudeRules {
                XCTAssertTrue(rule.hasPrefix("Bash(") && rule.hasSuffix(")"), rule)
                XCTAssertFalse(rule.contains(",") || rule.contains("'"), rule)
            }
            // A TOML literal string: no single quote inside.
            for regex in profile.geminiRegexes {
                XCTAssertFalse(regex.contains("'"), regex)
                XCTAssertNoThrow(try NSRegularExpression(pattern: regex), regex)
            }
        }
    }

    func testTheProductionClustersOnlyWhereItsReached() {
        let all = Set(AgentPolicyProfile.allCases)
        XCTAssertEqual(AgentPolicy.applicable(on: all, reachesProductionCluster: true), AgentPolicyProfile.allCases)
        XCTAssertEqual(AgentPolicy.applicable(on: all, reachesProductionCluster: false), [.forcePush, .pullRequestMerge, .dockerPrune])
        XCTAssertEqual(AgentPolicy.applicable(on: [.dockerPrune], reachesProductionCluster: true), [.dockerPrune])
        XCTAssertEqual(AgentPolicy.applicable(on: [], reachesProductionCluster: true), [])
    }

    func testTheLaunchByAgent() {
        let profiles: [AgentPolicyProfile] = [.forcePush, .dockerPrune]
        XCTAssertEqual(AgentPolicy.launch(for: .claude, profiles: profiles), .denied(profiles))
        XCTAssertEqual(AgentPolicy.launch(for: .opencode, profiles: profiles), .denied(profiles))
        XCTAssertEqual(AgentPolicy.launch(for: .gemini, profiles: profiles), .denied(profiles))
        XCTAssertEqual(AgentPolicy.launch(for: .claude, profiles: []), .none)
        for agent in [Agent.codex, .pi] {
            guard case .notGuarded(let why, let said) = AgentPolicy.launch(for: agent, profiles: profiles) else { return XCTFail("\(agent)") }
            XCTAssertEqual(said, profiles)
            XCTAssertTrue(why.contains("git force-push and docker prune"), why)
        }
        guard case .notGuarded = AgentPolicy.launch(for: .gemini, profiles: profiles, geminiAdminPolicies: true) else { return XCTFail("admin") }
        XCTAssertEqual(AgentPolicy.support(for: .claude, on: profiles).0, .unverified)
        XCTAssertTrue(AgentPolicy.support(for: .claude, on: profiles).1.contains("seat belt"))
        XCTAssertEqual(AgentPolicy.support(for: .codex, on: profiles).0, .notPossible)
    }

    func testOneLaunchWithEveryGuard() throws {
        let all = AgentKillGuard.denials + AgentPolicy.denials(AgentPolicyProfile.allCases)
        let line = all.command("claude", agent: .claude)
        XCTAssertEqual(line.components(separatedBy: "--disallowedTools").count, 2)
        XCTAssertTrue(AgentKillGuard.carriesRules(line))
        for profile in AgentPolicyProfile.allCases { XCTAssertTrue(AgentPolicy.carries(profile, line), "\(profile)") }
        XCTAssertFalse(AgentPolicy.carries(.forcePush, AgentKillGuard.denials.command("claude", agent: .claude)))
        XCTAssertEqual(all.geminiFile.name, "gemini-kill-policy-deny.toml")
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(all.opencodePermission.utf8)) as? [String: Any])
        let bash = try XCTUnwrap(object["bash"] as? [String: String])
        XCTAssertEqual(bash["git push --force*"], "deny")
        XCTAssertEqual(AgentPolicy.denials([]), AgentDenials())
        XCTAssertEqual(AgentPolicy.denials(AgentPolicyProfile.allCases).command("codex", agent: .codex), "codex")
    }

    func testWhetherKubectlReachesProduction() {
        func context(_ name: String) -> KubeContext {
            KubeContext(
                name: name, cluster: name, server: nil, namespace: nil, user: "u", auth: KubeAuth.none, file: nil, contextClass: .remote,
                settings: KubeContextSettings())
        }
        let prod = context("acme-prod")
        let dev = context("kind-dev")
        let list = KubeContextList(contexts: [prod, dev], current: "acme-prod")
        let marked = ["acme-prod": KubeContextSettings(contextClass: .production)]
        XCTAssertEqual(KubePaneWarning.reachesProduction(pin: nil, lost: false, ambient: list, settings: marked), true)
        var devCurrent = list
        devCurrent.current = "kind-dev"
        XCTAssertEqual(KubePaneWarning.reachesProduction(pin: nil, lost: false, ambient: devCurrent, settings: marked), false)
        XCTAssertEqual(KubePaneWarning.reachesProduction(pin: nil, lost: false, ambient: KubeContextList(), settings: marked), false)
        XCTAssertNil(KubePaneWarning.reachesProduction(pin: nil, lost: false, ambient: nil, settings: marked), "one marked, not read: unknown")
        XCTAssertEqual(KubePaneWarning.reachesProduction(pin: nil, lost: true, ambient: list, settings: marked), false)
        let pin = KubeTerminalPin(context: "kind-dev", cluster: "kind-dev", user: "dev", namespace: nil, displayName: "kind-dev", isProduction: false)
        XCTAssertEqual(KubePaneWarning.reachesProduction(pin: pin, lost: false, ambient: list, settings: marked), false, "the pin, not the files")
        XCTAssertEqual(
            KubePaneWarning.reachesProduction(pin: pin, lost: false, ambient: nil, settings: ["kind-dev": KubeContextSettings(contextClass: .production)]), true)
        // Nothing marked: the name decides nothing, and unread files are not production.
        XCTAssertEqual(KubePaneWarning.reachesProduction(pin: nil, lost: false, ambient: list, settings: [:]), false)
        XCTAssertEqual(KubePaneWarning.reachesProduction(pin: nil, lost: false, ambient: nil, settings: [:]), false)
        // A dev-named context made production.
        XCTAssertEqual(
            KubePaneWarning.reachesProduction(
                pin: nil, lost: false, ambient: devCurrent, settings: ["kind-dev": KubeContextSettings(contextClass: .production)]), true)
    }

    func testNoModeSkipsPermissions() {
        for agent in Agent.allCases {
            for mode in agent.permissionModes {
                for flag in AgentPermissionMode.skipping { XCTAssertFalse(mode.flags.contains(flag), "\(agent) \(mode.value)") }
            }
            if agent.permissionModes.isEmpty {
                XCTAssertNotNil(agent.permissionModeNote, "\(agent) says why it has none")
            } else {
                XCTAssertEqual(agent.permissionModes.first?.value, AgentPermissionMode.defaultValue)
                XCTAssertEqual(agent.permissionModes.first?.flags, "", "its default adds nothing")
            }
        }
        // A value not offered — one written into settings.json — is the default.
        XCTAssertEqual(Agent.claude.permissionMode("bypassPermissions")?.flags, "")
        XCTAssertEqual(Agent.claude.permissionMode("plan")?.flags, "--permission-mode plan")
        XCTAssertNil(Agent.pi.permissionMode("default"))
    }

    func testTheSettingsAreHeldAndOnByDefault() {
        for profile in AgentPolicyProfile.allCases {
            let spec = SettingsSchema.all.first { $0.key == profile.settingKey }
            XCTAssertEqual(spec?.defaultValue, .bool(true), profile.settingKey)
            XCTAssertEqual(spec?.heldWhenEditedOutside, true, profile.settingKey)
        }
        for agent in Agent.allCases where !agent.permissionModes.isEmpty {
            let spec = SettingsSchema.all.first { $0.key == agent.permissionModeKey }
            XCTAssertEqual(spec?.defaultValue, .string(AgentPermissionMode.defaultValue))
            XCTAssertEqual(spec?.heldWhenEditedOutside, true)
            XCTAssertNotNil(spec?.problem(with: .string("bypassPermissions")), "a skipping mode isn't a value it holds")
        }
    }
}
