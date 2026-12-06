#if E2E
import AppKit

/// API-U13, in the `apiMCP` scenario: the echo tool's flat schema as a
/// form, the arguments checked before Call, and the JSON a click away.
extension E2ERunner {
    func mcpArgumentFormChecks(_ inspector: MCPInspector) async {
        guard let tool = inspector.tools.first(where: { $0.name == "echo" }) else { return check("the echo tool", false) }
        inspector.pick(tool: tool)
        guard let form = inspector.argumentForm else { return check("a flat schema is a form", false) }
        check(
            "a flat schema is a form, its required field marked",
            form.fields.map(\.name) == ["text", "times"] && form.fields.first?.required == true && form.fields.last?.kind == .integer,
            "\(form.fields)")
        guard let text = form.fields.first, let times = form.fields.last else { return }
        let sent = inspector.log.filter { $0.direction == .sent && $0.text.contains("tools/call") }.count

        // Required is there or not: an empty string is a value, so the
        // field is taken out of the JSON for this one.
        inspector.toolArguments = "{}"
        inspector.setArgument(times, "twice")
        inspector.call()
        check(
            "Call checks first and says what is wrong",
            inspector.argumentProblems == ["“text” is required.", "“times” must be a whole number."], "\(inspector.argumentProblems)")
        await pause(0.3)
        check("…sending nothing", inspector.log.filter { $0.direction == .sent && $0.text.contains("tools/call") }.count == sent)

        inspector.setArgument(text, "from the form")
        inspector.setArgument(times, "2")
        check("a field typed is the arguments' JSON", MCPArgumentForm.object(of: inspector.toolArguments)["times"] == .int(2), inspector.toolArguments)
        inspector.argumentsAsJSON = true
        check("the JSON is a click away", inspector.argumentsAsJSON && inspector.toolArguments.contains("from the form"))
        inspector.argumentsAsJSON = false
        inspector.call()
        check("then it calls", inspector.argumentProblems.isEmpty)
        check(
            "…and shows what came back",
            await eventually(5) { inspector.outcome.map { MCPContent.parts($0.value) == [.text("echo: from the form")] } == true },
            "\(String(describing: inspector.outcome)) \(inspector.error ?? "")")
    }
}
#endif
