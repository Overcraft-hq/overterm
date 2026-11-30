#if E2E
import AppKit

/// A pane's output in the editor and to a file (TERM-N5), in the `blocks`
/// scenario: a read-only, in-memory tab holding what the pane printed;
/// the same text written to a file, said in the header; a pane that
/// printed Terraform's secrets refused both ways.
extension E2ERunner {
    func paneOutputChecks(_ pane: TerminalView) async {
        let blocks = app.blocks(of: pane)
        pane.insertText("echo output-marker-$((6*7))")
        pane.pressReturn()
        check("the marker is printed", await eventually(8) { (pane.scrollbackText ?? "").contains("output-marker-42") })

        let buffer = app.openOutputInEditor(of: pane)
        check("Open Output in Editor opens a tab", buffer != nil)
        if let buffer {
            check("holding what the pane printed", buffer.storage.string.contains("output-marker-42"), String(buffer.storage.string.suffix(120)))
            check("read only, in memory", buffer.isReadOnly && buffer.document.isVirtual && buffer.name.hasPrefix("output-"), buffer.name)
            check("the editor shows it", app.editor?.active === buffer && app.editorItem?.isCollapsed == false)
        }

        let file = out("pane-output.txt")
        check("Save Output As… writes the file", app.writeOutput(of: pane, to: file))
        check("with what the pane printed", ((try? String(contentsOf: file, encoding: .utf8)) ?? "").contains("output-marker-42"))
        check("said in the header", blocks.notice?.done == true && blocks.notice?.text.hasPrefix("Saved ") == true, blocks.notice?.text ?? "nothing said")

        pane.terraformSensitive = true
        defer { pane.terraformSensitive = false }
        check("a pane that printed Terraform's secrets isn't opened", app.openOutputInEditor(of: pane) == nil)
        check("nor saved", !app.writeOutput(of: pane, to: out("pane-output-secret.txt")))
        check("and the header says why", blocks.notice == PaneBlocks.Notice(text: "Not opened: this pane printed Terraform's secrets", done: false), blocks.notice?.text ?? "nothing said")
        check("nothing was written", !FileManager.default.fileExists(atPath: out("pane-output-secret.txt").path))
    }
}
#endif
