import Network
import XCTest

@testable import Overterm
@testable import OvertermCore

/// GIT-U6: a git failure read from git's own words, said plainly, with the
/// next steps that fit it.
final class GitFailureTests: XCTestCase {
    func testTheCommonFailuresAreRecognisedInGitsOwnWords() {
        let fetchFirst = """
            To github.com:acme/shop.git
             ! [rejected]        feature -> feature (fetch first)
            error: failed to push some refs to 'github.com:acme/shop.git'
            hint: Updates were rejected because the remote contains work that you do not
            hint: have locally.
            """
        XCTAssertEqual(GitFailure.read(fetchFirst), .remoteAhead)
        XCTAssertEqual(GitFailure.read(" ! [rejected]        main -> main (non-fast-forward)\nerror: failed to push some refs"), .remoteAhead)
        XCTAssertEqual(
            GitFailure.read("hint: You have divergent branches and need to specify how to reconcile them.\nfatal: Need to specify how to reconcile divergent branches."),
            .diverged)
        XCTAssertEqual(GitFailure.read("There is no tracking information for the current branch.\nPlease specify which branch you want to merge with."), .noUpstream)
        XCTAssertEqual(GitFailure.read("remote: Invalid username or password.\nfatal: Authentication failed for 'https://github.com/acme/shop.git/'"), .authentication)
        XCTAssertEqual(GitFailure.read("git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository."), .authentication)
        XCTAssertEqual(GitFailure.read("husky - pre-push hook exited with code 1 (error)\nerror: failed to push some refs to 'origin'"), .hook("pre-push"))
        XCTAssertEqual(
            GitFailure.read("error: Your local changes to the following files would be overwritten by merge:\n\tapi/bank.ts\nPlease commit your changes or stash them before you merge."),
            .localChanges)
        XCTAssertEqual(GitFailure.read(" ! [rejected]        feature -> feature (stale info)\nerror: failed to push some refs"), .leaseStale)
        XCTAssertEqual(GitFailure.leaseStale.next(pushing: true, branch: "feature", isDefault: false), [], "a lease's no isn't retried for you")
        XCTAssertEqual(GitFailure.read("fatal: something nobody planned for"), .other)
    }

    func testTheNextStepsFitTheFailure() {
        XCTAssertEqual(
            GitFailure.remoteAhead.next(pushing: true, branch: "feature", isDefault: false), [.pullThenPush, .pullRebaseThenPush, .forcePushWithLease])
        XCTAssertEqual(GitFailure.remoteAhead.next(pushing: true, branch: "main", isDefault: true), [.pullThenPush, .pullRebaseThenPush], "never a force push to the default branch")
        XCTAssertEqual(GitFailure.remoteAhead.next(pushing: true, branch: nil, isDefault: false), [.pullThenPush, .pullRebaseThenPush], "nor from a detached HEAD")
        XCTAssertEqual(GitFailure.diverged.next(pushing: false, branch: "feature", isDefault: false), [.pullRebase, .pullMerge])
        XCTAssertEqual(GitFailure.noUpstream.next(pushing: false, branch: "feature", isDefault: false), [.publish])
        XCTAssertEqual(GitFailure.localChanges.next(pushing: false, branch: "feature", isDefault: false), [.stash])
        XCTAssertEqual(GitFailure.authentication.next(pushing: true, branch: "feature", isDefault: false), [], "a sign-in is said, not retried")
    }

    func testTheDefaultBranchAndTheLease() {
        XCTAssertTrue(GitFailure.isDefault("main", defaultBranch: "origin/main"))
        XCTAssertFalse(GitFailure.isDefault("feature", defaultBranch: "origin/main"))
        XCTAssertTrue(GitFailure.isDefault("trunk", defaultBranch: "origin/trunk"))
        XCTAssertTrue(GitFailure.isDefault("master", defaultBranch: nil), "by name when nothing better is known")
        XCTAssertFalse(GitFailure.isDefault(nil, defaultBranch: "origin/main"))
        XCTAssertEqual(
            GitFailure.forcePushArguments(remote: "origin", branch: "feature", target: "feature"),
            ["push", "--force-with-lease=feature:refs/remotes/origin/feature", "origin", "feature:feature"])
    }

    func testGitsOwnWordsAreBoundedAndSaid() {
        let long = (1...40).map { "line \($0)" }.joined(separator: "\n")
        let excerpt = GitFailure.excerpt(long)
        XCTAssertTrue(excerpt.hasSuffix("line 40") && !excerpt.contains("line 32\n"), excerpt)
        XCTAssertTrue(GitFailure.remoteAhead.sentence(branch: "feature").hasPrefix("feature on the remote has commits"))
        XCTAssertTrue(GitFailure.hook("pre-push").sentence(branch: nil).contains("The pre-push hook"))
    }

    // MARK: GIT-G8: a prompt nobody could answer

    func testAPromptNobodyCouldAnswerIsToldApartFromARefusal() {
        XCTAssertEqual(
            GitFailure.read("fatal: could not read Username for 'https://github.com': terminal prompts disabled"), .needsTerminal(.password))
        XCTAssertEqual(GitFailure.read("error: unable to read askpass response from '/usr/bin/false'\nfatal: could not read Password for 'https://ada@git.example'"), .needsTerminal(.password))
        XCTAssertEqual(
            GitFailure.read(
                "read_passphrase: can't open /dev/tty: Device not configured\ngit@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository."),
            .needsTerminal(.passphrase), "a passphrase ssh couldn't ask for, not a key the remote refused")
        XCTAssertEqual(
            GitFailure.read("Host key verification failed.\nfatal: Could not read from remote repository.\n\nPlease make sure you have the correct access rights"),
            .needsTerminal(.hostKey))
        XCTAssertEqual(GitFailure.read("git@github.com: Permission denied (publickey).\nfatal: Could not read from remote repository."), .authentication)
    }

    func testARemotesPromptOffersTheTerminalTabAndSaysWhy() {
        XCTAssertEqual(GitFailure.needsTerminal(.passphrase).next(pushing: true, branch: "feature", isDefault: false, network: true), [.runInTerminal])
        XCTAssertEqual(GitFailure.authentication.next(pushing: false, branch: nil, isDefault: false, network: true), [.runInTerminal])
        XCTAssertEqual(GitFailure.needsTerminal(.password).next(pushing: false, branch: nil, isDefault: false), [], "only a command that reached a remote")
        XCTAssertEqual(GitFailure.Next.runInTerminal.title, "Run in a Terminal Tab")
        let passphrase = GitFailure.needsTerminal(.passphrase).sentence(branch: "feature")
        XCTAssertTrue(passphrase.contains("passphrase") && passphrase.contains("terminal tab") && passphrase.contains("ssh-add"), passphrase)
        let password = GitFailure.needsTerminal(.password).sentence(branch: nil)
        XCTAssertTrue(password.contains("user name and password") && password.contains("credential helper"), password)
        XCTAssertTrue(GitFailure.needsTerminal(.hostKey).sentence(branch: nil).contains("fingerprint"))
    }

    func testTheTerminalLineIsTheSameCommandQuoted() {
        XCTAssertEqual(GitFailure.terminalLine(["fetch", "--all", "--prune"]), "git fetch --all --prune")
        XCTAssertEqual(GitFailure.terminalLine(["push", "--set-upstream", "origin", "feature/pay"]), "git push --set-upstream origin feature/pay")
        XCTAssertEqual(GitFailure.terminalLine(["push", "origin", "it's"]), "git push origin 'it'\\''s'")
        XCTAssertEqual(GitFailure.terminalLine(["push", "origin", "a;rm -rf x"]), "git push origin 'a;rm -rf x'")
        XCTAssertEqual(GitFailure.terminalLine(["push", "origin", "a\u{15}b"]), "git push origin $'a\\x15b'", "a control character never raw on the line")
    }

    /// Real git, a fake ssh in a scratch folder: nothing reaches ~/.ssh, an
    /// agent, a keychain or a remote. git's own words are what is read.
    func testRealGitThroughAFakeSSHIsRecognised() async throws {
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("git-g8-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }
        _ = try await Git.run(["init", "-q"], in: scratch, environment: Self.isolated)
        func fakeSSH(_ name: String, _ said: String) throws -> URL {
            let url = scratch.appendingPathComponent(name)
            try "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"\(scratch.path)/\(name).calls\"\n\(said)\nexit 255\n".write(to: url, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: url.path)
            return url
        }
        let passphrase = try fakeSSH(
            "ssh-passphrase",
            "echo \"read_passphrase: can't open /dev/tty: Device not configured\" >&2\necho \"git@git.example.invalid: Permission denied (publickey).\" >&2")
        let hostKey = try fakeSSH("ssh-hostkey", "echo \"Host key verification failed.\" >&2")
        for (ssh, expected) in [(passphrase, GitFailure.needsTerminal(.passphrase)), (hostKey, .needsTerminal(.hostKey))] {
            var environment = Self.isolated
            environment["GIT_SSH_COMMAND"] = ssh.path
            do {
                _ = try await Git.run(["ls-remote", "ssh://git.example.invalid/acme/shop.git"], in: scratch, environment: environment)
                XCTFail("ls-remote can't succeed through \(ssh.lastPathComponent)")
            } catch let error as GitError {
                XCTAssertEqual(GitFailure.read(error.stderr), expected, error.stderr)
            }
        }
        XCTAssertTrue(FileManager.default.fileExists(atPath: scratch.appendingPathComponent("ssh-passphrase.calls").path), "git went through the fake")
    }

    /// Real git against a local HTTP remote that wants a sign-in: with
    /// prompts off, as every run of the app's git, it says so.
    func testRealGitOverHTTPWithNoCredentialHelperIsRecognised() async throws {
        let server = try Unauthorized()
        defer { server.stop() }
        let scratch = FileManager.default.temporaryDirectory.appendingPathComponent("git-g8-http-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: scratch) }
        do {
            _ = try await Git.run(["ls-remote", "http://127.0.0.1:\(server.port)/acme/shop.git"], in: scratch, environment: Self.isolated)
            XCTFail("a remote that wants a sign-in can't be listed")
        } catch let error as GitError {
            XCTAssertEqual(GitFailure.read(error.stderr), .needsTerminal(.password), error.stderr)
        }
        XCTAssertGreaterThan(server.requests, 0)
    }

    /// No global or system config: no credential helper, keychain or rewrite of the user's is reached.
    private static let isolated = ["GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1", "HOME": "/nonexistent-git-g8"]

    /// Every request answered 401, Basic: a remote that wants a password.
    private final class Unauthorized: @unchecked Sendable {
        private let queue = DispatchQueue(label: "git-g8-unauthorized")
        private let listener: NWListener
        private let lock = NSLock()
        private var count = 0
        private(set) var port: UInt16 = 0
        var requests: Int { lock.withLock { count } }

        init() throws {
            let parameters = NWParameters.tcp
            parameters.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: .any)
            listener = try NWListener(using: parameters)
            let ready = DispatchSemaphore(value: 0)
            listener.stateUpdateHandler = { state in
                switch state {
                case .ready, .failed: ready.signal()
                default: break
                }
            }
            let queue = queue
            listener.newConnectionHandler = { [weak self] connection in
                connection.start(queue: queue)
                self?.read(connection, Data())
            }
            listener.start(queue: queue)
            _ = ready.wait(timeout: .now() + 5)
            guard let port = listener.port?.rawValue else { throw URLError(.cannotConnectToHost) }
            self.port = port
        }

        private func read(_ connection: NWConnection, _ buffer: Data) {
            connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { [weak self] data, _, complete, error in
                var buffer = buffer
                if let data { buffer.append(data) }
                guard buffer.range(of: Data("\r\n\r\n".utf8)) != nil else {
                    if complete || error != nil { return connection.cancel() }
                    self?.read(connection, buffer)
                    return
                }
                self?.lock.withLock { self?.count += 1 }
                let reply = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"shop\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                connection.send(content: Data(reply.utf8), completion: .contentProcessed { _ in connection.cancel() })
            }
        }

        func stop() { listener.cancel() }
    }
}
