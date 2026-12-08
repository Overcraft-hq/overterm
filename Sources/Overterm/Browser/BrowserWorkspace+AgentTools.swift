import Foundation

/// Stage 9's tools on a terminal tab's browser: the page that shows, as
/// every agent tool acts on — its own tab's pages only.
extension BrowserWorkspace {
    private func shownPage() throws -> BrowserSession {
        if showsKeptPage { throw BrowserError.kept }
        guard let page = active else { throw BrowserError.script("No page is open — browser_navigate opens one.") }
        return page
    }

    package var pendingDialog: BrowserAgentTools.Dialog? { agentActive?.pendingAgentDialog }

    package func answerDialog(accept: Bool, text: String?) throws { try shownPage().answerAgentDialog(accept: accept, text: text) }

    package func scroll(_ arguments: [String: Any]) async throws -> BrowserAgentTools.ScrollPlace { try await shownPage().scroll(arguments) }

    package func hover(ref: String) async throws { try await shownPage().hover(ref: ref) }

    package func pressKey(_ key: BrowserAgentTools.Key, ref: String?) async throws -> String { try await shownPage().pressKey(key, ref: ref) }

    package func select(ref: String, values: [String]) async throws -> [String] { try await shownPage().select(ref: ref, values: values) }

    package func probe(selector: String?, text: String?) async throws -> BrowserAgentTools.Probe {
        try await shownPage().probe(selector: selector, text: text)
    }

    package var requestsInFlight: Int? {
        guard let page = agentActive, page.network.isAvailable else { return nil }
        return page.network.log.requests.count { !$0.isFinished }
    }

    package func cookies() async -> [BrowserAgentTools.Cookie] {
        guard let page = agentActive else { return [] }
        return await page.pageCookies().map(BrowserSession.agentCookie)
    }

    package func cookieValues() async -> [String] {
        guard let page = agentActive else { return [] }
        return await page.pageCookies().map(\.value)
    }

    package func storage(values: Bool) async throws -> [BrowserAgentTools.Storage] { try await shownPage().storage(values: values) }

    package func setStorage(_ kind: BrowserAgentTools.StorageKind, key: String, value: String?) async throws {
        try await shownPage().setStorage(kind, key: key, value: value)
    }

    package var agentActionLog: BrowserAgentActionLog? { agentActive }

    package func markAgentTarget(ref: String, ring: Bool) async -> BrowserAgentActions.Target? {
        await agentActive?.markAgentTarget(ref: ref, ring: ring)
    }
}
