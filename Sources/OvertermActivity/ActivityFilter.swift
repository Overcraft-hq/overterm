import Foundation

/// What the Activity page's filter field means (docs/design/activity/
/// analysis.md, 6.6): `ResourceFilter`'s words — ANDed, `key:value`, a
/// leading `-` to negate — with two more things:
///
///     mem:>500m  age:<5m       quantities with units, turned into numbers
///     name:node|python         `|` inside a value ORs, as htop 3.2's does
///                              (`ResourceFilter`'s now: every page's)
///     status:running           the lifecycle (`state:`), `is:` the flags
///
/// Text matches only masked text, never the raw argv: typing a token a
/// character at a time could otherwise confirm a secret in another
/// process's arguments. Pure.
package typealias ActivityFilter = ResourceFilter<ActivityFilterKey>

/// The filter's keys, and every name they go by.
package enum ActivityFilterKey: String, ResourceFilterKey {
    case text, pid, ppid, pgid, user, name, cmd, tab, pane, checkout, branch, agent, role, port, cpu, mem, threads, age, energy, state, flag
    // An ended process's (ACT-N6).
    case exit
    // Listening's own.
    case proto, family, scope, owner

    package static let names: [String: ActivityFilterKey] = [
        "pid": .pid, "ppid": .ppid, "pgid": .pgid,
        "user": .user, "u": .user,
        "name": .name, "n": .name,
        "cmd": .cmd, "command": .cmd,
        "tab": .tab, "pane": .pane,
        "checkout": .checkout, "wt": .checkout, "worktree": .checkout, "branch": .branch,
        "agent": .agent, "role": .role, "port": .port,
        "cpu": .cpu, "mem": .mem, "memory": .mem, "threads": .threads, "age": .age, "energy": .energy,
        "state": .state, "status": .state, "is": .flag, "exit": .exit,
        "proto": .proto, "family": .family, "scope": .scope, "owner": .owner,
    ]

    package static var help: [ResourceFilterWord] {
        [
            word(.name, "name", "the process's name or label"),
            word(.state, "status", "running, sleeping, stopped, zombie (r s t z), ended; in Listening listen, established"),
            word(
                .flag, "is",
                "mine, system, agent, tab, app, macos, overterm, listening, connected, new, stopped, zombie, nohup, detached, rosetta, awake, probably, ended (the last 15 min's), killed, failed; in Listening lan, local, collision, forwarded, exposed"
            ),
            word(.cmd, "cmd", "its command line, masked"),
            word(.user, "user", "its user; me"),
            word(.pid, "pid", "a number compared: pid:>1000"),
            word(.ppid, "ppid", "its parent's pid"),
            word(.pgid, "pgid", "its process group"),
            word(.tab, "tab", "the tab it runs in"),
            word(.pane, "pane", "the pane's number"),
            word(.checkout, "checkout", "the checkout it runs in"),
            word(.branch, "branch", "that checkout's branch"),
            word(.agent, "agent", "claude, codex, any"),
            word(.role, "role", "mcp, shell, server, build, test"),
            word(.port, "port", "a port it listens on: port:3000, port:>8000"),
            word(.cpu, "cpu", "percent compared: cpu:>50"),
            word(.mem, "mem", "bytes compared, k m g t: mem:>1g (a bare number MB)"),
            word(.threads, "threads", "a number compared"),
            word(.age, "age", "time since it started, s m h d: age:<5m"),
            word(.energy, "energy", "energy impact compared"),
            word(.exit, "exit", "an ended process's exit code, as its shell said: exit:0, exit:>0"),
            word(.proto, "proto", "Listening's: tcp, udp"),
            word(.family, "family", "Listening's: 4, 6"),
            word(.scope, "scope", "Listening's: lan, local"),
            word(.owner, "owner", "Listening's: tab, container, forward, tunnel, overterm, service, app, macos, system, elsewhere"),
        ]
    }
}

/// A filter value read as a number compared, with a unit (6.6): now
/// every page's (`ResourceFilterQuantity`; Kubernetes' `age:`).
package typealias ActivityQuantity = ResourceFilterQuantity

extension ResourceFilter where Key == ActivityFilterKey {
    /// Every term holds for a process row, `now` its age's clock.
    package func matches(_ row: ActivityProcessRow, now: Date) -> Bool {
        matches(by: { term in term.alternatives.contains { term.matches(row, value: $0, now: now) } })
    }

    /// Every term holds for a process that ended (ACT-N6): its name, pid,
    /// tab, age and peaks, `is:ended`, how it ended — what isn't kept of
    /// it matches nothing.
    package func matches(_ ended: ActivityEndedProcess, now: Date) -> Bool {
        matches(by: { term in term.alternatives.contains { term.matches(ended, value: $0, now: now) } })
    }

    /// Every term holds for a listener's row.
    package func matches(_ row: ActivityPortRow) -> Bool {
        matches(by: { term in term.alternatives.contains { term.matches(row, value: $0) } })
    }
}

extension ResourceFilter where Key == ActivityFilterKey {
    /// It asks for Listening's connections: `state:established` or
    /// `is:connected`, not negated (6.8).
    package var asksConnections: Bool {
        terms.contains { term in
            !term.negated
                && ((term.key == .state && term.alternatives.contains { $0 == "established" || $0 == "connected" })
                    || (term.key == .flag && term.alternatives.contains { $0 == "connected" || $0 == "connection" }))
        }
    }
}

extension ResourceFilter.Term where Key == ActivityFilterKey {
    private func number(_ value: String, _ number: Double?, unit: ActivityQuantity.Unit = .plain) -> Bool {
        guard let number, let quantity = ActivityQuantity(value, unit: unit) else { return false }
        return quantity.holds(for: number)
    }

    package func matches(_ row: ActivityProcessRow, value: String, now: Date) -> Bool {
        switch key {
        case .text:
            return [row.name, row.label ?? "", row.command ?? "", row.tabTitle ?? "", row.checkout ?? "", row.branch ?? ""]
                .contains { $0.lowercased().contains(value) }
        case .pid: return number(value, Double(row.identity.pid))
        case .ppid: return number(value, Double(row.parentPID))
        case .pgid: return number(value, Double(row.group))
        case .user:
            if value == "me" || value == "mine" { return row.isOwn }
            return row.user.lowercased() == value
        case .name: return row.name.lowercased().contains(value) || row.label?.lowercased().contains(value) == true
        case .cmd: return row.command?.lowercased().contains(value) == true
        case .tab: return row.tabTitle?.lowercased().contains(value) == true
        case .pane: return number(value, row.pane.map { Double($0) })
        case .checkout: return row.checkout?.lowercased().contains(value) == true
        case .branch: return row.branch?.lowercased().contains(value) == true
        case .agent:
            guard let agent = row.owner?.agentKind else { return false }
            return value == "any" || agent.rawValue == value
        case .role:
            switch value {
            case "mcp": return row.owner?.role == .mcp
            case "shell": return row.owner?.role == .shell
            case "server": return row.owner?.role == .server || !row.listening.isEmpty
            case "build", "test": return row.owner?.role == .build
            default: return false
            }
        case .port:
            let ports = row.listening + row.boundUDP
            if let port = Int(value) { return ports.contains(port) }
            return ports.contains { number(value, Double($0)) }
        case .cpu: return number(value, row.cpu)
        case .mem: return number(value, row.memory.map { Double($0) }, unit: .bytes)
        case .threads: return number(value, row.threads.map { Double($0) })
        case .age: return number(value, max(now.timeIntervalSince(row.started), 0), unit: .seconds)
        case .energy: return number(value, row.energy)
        case .state:
            switch value {
            case "running", "r": return row.state == .running
            case "sleeping", "s": return row.state == .sleeping
            case "stopped", "t": return row.state == .stopped
            case "zombie", "z": return row.state == .zombie
            case "ended": return row.ended
            default: return false
            }
        case .flag: return flag(row, value, now: now)
        case .exit, .proto, .family, .scope, .owner: return false
        }
    }

    package func matches(_ ended: ActivityEndedProcess, value: String, now: Date) -> Bool {
        let process = ended.process
        switch key {
        case .text: return [process.name, process.tabTitle ?? ""].contains { $0.lowercased().contains(value) }
        case .pid: return number(value, Double(process.identity.pid))
        case .name: return process.name.lowercased().contains(value)
        case .tab: return process.tabTitle?.lowercased().contains(value) == true
        case .user: return value == "me" || value == "mine"
        case .cpu: return number(value, process.peakCPU)
        case .mem: return number(value, process.peakMemory.map { Double($0) }, unit: .bytes)
        case .age: return number(value, max(now.timeIntervalSince(process.started), 0), unit: .seconds)
        case .state: return value == "ended"
        case .exit: return number(value, ended.ending?.code.map { Double($0) })
        case .flag:
            switch value {
            case "ended", "mine", "own", "yours", "tab": return true
            case "killed", "signalled", "signaled": return ended.ending?.isKilled == true
            case "failed": return ended.ending?.isFailure == true
            default: return false
            }
        case .ppid, .pgid, .cmd, .pane, .checkout, .branch, .agent, .role, .port, .threads, .energy, .proto, .family, .scope, .owner: return false
        }
    }

    /// `is:` (6.6).
    private func flag(_ row: ActivityProcessRow, _ value: String, now: Date) -> Bool {
        let place = row.owner?.place
        switch value {
        case "mine", "own", "yours": return row.isOwn
        case "system": return !row.isOwn
        case "macos": return place == .macOS
        case "app": if case .app? = place { return true } else { return false }
        case "agent": return row.owner?.agentKind != nil
        case "tab": if case .pane? = place { return true } else { return false }
        case "overterm": return place == .overterm
        case "other-overterm": return place == .anotherOverterm
        case "probably": return row.owner?.certainty == .probably
        case "detached": return row.owner?.marks.contains(.detached) == true
        case "nohup": return row.ignoresHangup
        case "listening": return !row.listening.isEmpty || !row.boundUDP.isEmpty
        case "connected": return row.connected
        case "new": return now.timeIntervalSince(row.started) < 60
        case "stopped": return row.state == .stopped
        case "zombie": return row.state == .zombie
        case "rosetta": return row.translated
        // Shown once more after it ended (6.7); the last 15 minutes' are
        // the Ended group's (ACT-N6).
        case "ended": return row.ended
        // Holds the Mac or its display awake (read at the full level).
        case "awake", "sleep": return row.sleepHold.map { !$0.isEmpty } ?? false
        // Left Behind (stage 3) and what Activity put in the background
        // (stage 2) aren't made yet: nothing is either.
        case "left", "background": return false
        default: return false
        }
    }

    package func matches(_ row: ActivityPortRow, value: String) -> Bool {
        switch key {
        case .text:
            return [":\(row.port)", String(row.port), row.process, row.tabTitle ?? "", row.address, row.reach, row.ownerText, row.whereText, row.note ?? ""]
                .contains { $0.lowercased().contains(value) }
        case .port:
            if let port = Int(value) { return row.port == port }
            return number(value, Double(row.port))
        case .pid: return number(value, row.holder.map { Double($0.pid) })
        case .name: return row.process.lowercased().contains(value)
        case .tab: return row.tabTitle?.lowercased().contains(value) == true
        case .proto: return row.proto == value
        case .family:
            switch value {
            case "4", "v4", "ipv4": return row.families.contains(.v4)
            case "6", "v6", "ipv6": return row.families.contains(.v6)
            default: return false
            }
        case .scope: return scope(row, value)
        case .flag:
            switch value {
            case "lan", "local": return scope(row, value)
            case "listening": return row.kind == .listener
            case "connected", "connection": return row.kind == .connection
            case "collision", "collides": return !row.collisions.isEmpty
            case "forwarded": return row.forwardedBy != nil
            // Another machine can reach it (ACT-N10).
            case "exposed", "reachable": return row.isExposed
            default: return false
            }
        case .state:
            // Listeners and bound UDP, or the user's connections (6.8).
            switch value {
            case "listen", "listening": return row.kind == .listener
            case "established", "connected": return row.kind == .connection
            default: return false
            }
        case .owner: return row.owner == value
        default: return false
        }
    }

    /// `scope:lan` reaches past this Mac; `scope:local` loopback only.
    private func scope(_ row: ActivityPortRow, _ value: String) -> Bool {
        switch value {
        case "lan", "network": return row.scope != .thisMac
        case "local", "mac", "thismac": return row.scope == .thisMac
        default: return false
        }
    }
}
