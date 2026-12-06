import Foundation

/// Text on its way to an agent — a tool's answer, an Ask Agent prompt, a
/// brief — which lands in the agent's transcript and, from there, in its
/// provider's logs. It is made only by scrubbing (SEC-N1): every URL's
/// password and every credential `Secrets.scrubCredentials` finds are
/// masked, whatever a feature did before. A feature's own masking (a
/// container's env values, a Secret's data, Terraform's sensitive values)
/// still comes first: this gate knows no names, only shapes, and a second
/// pass over masked text leaves it as it was.
package struct AgentText: Sendable, Equatable {
    package let text: String

    package init(scrubbing text: String) { self.text = Self.scrub(text) }

    /// As it is, at the person's word: Ask Agent's "Send unmasked", ticked
    /// in the sheet after it said what the gate masked (AGT-G4). Nothing
    /// else makes one — a feature's own masking came before and stays.
    package init(unmaskedAtThePersonsWord text: String) { self.text = text }

    /// How many values the gate masked in `text`: its masks, less those
    /// the text had already.
    package static func maskedCount(in text: String) -> Int {
        let mask = Secrets.credentialMask
        return max(0, scrub(text).components(separatedBy: mask).count - text.components(separatedBy: mask).count)
    }

    package var isEmpty: Bool { text.isEmpty }

    /// `Secrets`' rules for what an agent reads, in Terraform's order —
    /// then the token shapes a terminal's text may carry with no name
    /// beside them (`Secrets.maskTokens`: an OpenAI or Anthropic key, a
    /// private key cut short), as every other text leaving a pane gets.
    package static func scrub(_ text: String) -> String {
        guard !text.isEmpty else { return text }
        return Secrets.maskURLs(in: Secrets.maskTokens(in: Secrets.scrubCredentials(text)).text)
    }

    /// A JSON-RPC reply on its way back over the MCP bridge with every text
    /// an agent reads in it scrubbed: each text part of a tool's result and
    /// an error's message. Images pass as they are.
    package static func scrubbing(reply: [String: Any]) -> [String: Any] {
        var reply = reply
        if var result = reply["result"] as? [String: Any], let content = result["content"] as? [[String: Any]] {
            result["content"] = content.map { part in
                guard part["type"] as? String == "text", let text = part["text"] as? String else { return part }
                var part = part
                part["text"] = scrub(text)
                return part
            }
            reply["result"] = result
        }
        if var error = reply["error"] as? [String: Any], let message = error["message"] as? String {
            error["message"] = scrub(message)
            reply["error"] = error
        }
        return reply
    }
}
