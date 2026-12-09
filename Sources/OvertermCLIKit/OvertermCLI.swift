import Foundation

/// The `overterm` command: this pane's Overterm tools from a shell or a
/// script (MCP-U5 — an agent started by hand, or none, gets them too).
/// Every command is a JSON-RPC message to the pane's own MCP bridge
/// (`tools/list`, `tools/call`), so each call passes the same checks an
/// agent's does — the settings, the asks, the refusals — and is named in
/// them as the overterm command's (`params._meta`).
package enum OvertermCLI {
    /// What a run printed, and its exit status.
    package struct Outcome: Equatable, Sendable {
        package var out = ""
        package var err = ""
        package var code: Int32 = 0

        /// The token, should anything carry it, taken out of what is printed.
        func redacting(_ secret: String?) -> Outcome {
            guard let secret, !secret.isEmpty else { return self }
            var outcome = self
            outcome.out = out.replacingOccurrences(of: secret, with: "…")
            outcome.err = err.replacingOccurrences(of: secret, with: "…")
            return outcome
        }
    }

    package static func run(
        _ words: [String], environment: [String: String], transport: CLITransport = URLSessionTransport(),
        standardInput: @Sendable () -> Data = { FileHandle.standardInput.readDataToEndOfFile() }
    ) async -> Outcome {
        let command: CLICommand
        do {
            command = try CLIArguments.parse(words)
        } catch {
            return Outcome(err: "overterm: \(error.message)\n", code: 2)
        }
        if command == .usage { return Outcome(out: CLIText.usage + "\n") }
        let bridge: CLIBridge
        switch CLIBridge.from(environment: environment) {
        case .failure(let failure): return Outcome(err: failure.message + "\n", code: failure.code)
        case .success(let found): bridge = found
        }
        let client = CLIClient(bridge: bridge, transport: transport)
        do {
            return try await perform(command, client: client, standardInput: standardInput).redacting(bridge.token)
        } catch {
            return Outcome(err: error.message + "\n", code: error.code).redacting(bridge.token)
        }
    }

    private static func perform(_ command: CLICommand, client: CLIClient, standardInput: @Sendable () -> Data) async throws(CLIFailure) -> Outcome {
        switch command {
        case .usage:
            return Outcome(out: CLIText.usage + "\n")
        case .tools(let json):
            let tools = try await list(client)
            return Outcome(out: (json ? CLIText.json(tools) : CLIText.tools(tools)) + "\n")
        case .toolHelp(let name):
            let tools = try await list(client)
            guard let tool = tools.first(where: { $0["name"] as? String == name }) else { throw notListed(name) }
            return Outcome(out: CLIText.help(tool) + "\n")
        case .call(let call):
            var object = call.object
            if call.objectFromStandardInput { object = String(decoding: standardInput(), as: UTF8.self) }
            // The schema types key=value: read only when a pair needs it.
            var properties: [String: Any]?
            if call.pairs.contains(where: { !$0.raw }) {
                guard let tool = try await list(client).first(where: { $0["name"] as? String == call.tool }) else { throw notListed(call.tool) }
                properties = (tool["inputSchema"] as? [String: Any])?["properties"] as? [String: Any] ?? [:]
            }
            let arguments: [String: Any]
            do {
                arguments = try CLIArguments.arguments(object: object, pairs: call.pairs, properties: properties)
            } catch {
                throw CLIFailure("overterm: \(error.message)", code: 2)
            }
            let result = try await client.send("tools/call", ["name": call.tool, "arguments": arguments])
            let (text, isError) = CLIText.result(result)
            if call.json { return Outcome(out: CLIText.json(result) + "\n", code: isError ? 1 : 0) }
            let line = text.hasSuffix("\n") || text.isEmpty ? text : text + "\n"
            return isError ? Outcome(err: line, code: 1) : Outcome(out: line)
        }
    }

    private static func list(_ client: CLIClient) async throws(CLIFailure) -> [[String: Any]] {
        try await client.send("tools/list")["tools"] as? [[String: Any]] ?? []
    }

    private static func notListed(_ name: String) -> CLIFailure {
        CLIFailure("overterm: this pane has no tool “\(name)” — overterm tools lists the ones it has.", code: 2)
    }
}
