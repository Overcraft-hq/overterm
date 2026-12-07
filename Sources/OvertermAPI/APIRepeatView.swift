import AppKit
import SwiftUI

/// Repeat… of one request (API-N6): how many and how many at once, then
/// its times and statuses as they come.
@MainActor
package final class APIRepeatModel: ObservableObject, Identifiable {
    package let id = UUID()
    @Published package var count = 50
    @Published package var concurrency = 4
    @Published package private(set) var done = 0
    @Published package private(set) var running = false
    @Published package private(set) var stats: APIRepeat.Stats?
    @Published package private(set) var problem: String?
    private let request: APIRequestModel
    private var task: Task<Void, Never>?

    package init(request: APIRequestModel) {
        self.request = request
    }

    package var name: String { request.file.name.isEmpty ? request.url.deletingPathExtension().lastPathComponent : request.file.name }

    /// Sends them — asked first on production, and for a write anywhere.
    package func start() {
        guard !running, let workspace = request.workspace else { return }
        let plan: APIRequestPlan
        do {
            plan = try request.plan()
        } catch {
            problem = error.localizedDescription
            return
        }
        problem = nil
        let repeatPlan = APIRepeat.Plan(count: count, concurrency: concurrency)
        let production = workspace.productionEnvironment(for: request.url)
        guard !APIRepeat.goesUnasked(method: plan.method, production: production != nil) else {
            return go(plan, repeatPlan, workspace: workspace)
        }
        guard let confirm = workspace.actions?.confirm else { return NSSound.beep() }
        guard let production else {
            let question = APIEnvironmentClass.repeatWriteQuestion(method: plan.method, request: name, count: repeatPlan.count, url: plan.url)
            return confirm(question) { [weak self] _ in self?.go(plan, repeatPlan, workspace: workspace) }
        }
        let question = APIEnvironmentClass.repeatQuestion(
            method: plan.method, request: name, count: repeatPlan.count, environment: production.environment, collection: production.collection.name)
        confirm(question) { [weak self] typed in
            guard DestructiveKeys.arms(typed, name: production.environment) else { return NSSound.beep() }
            self?.go(plan, repeatPlan, workspace: workspace)
        }
    }

    private func go(_ plan: APIRequestPlan, _ repeatPlan: APIRepeat.Plan, workspace: APIWorkspace) {
        let collection = workspace.collection(containing: request.url)
        let client = workspace.client(for: collection?.root)
        let options = workspace.requestOptions(for: request.file, collection: collection?.root)
        running = true
        done = 0
        stats = nil
        task = Task { [weak self] in
            let (samples, wall) = await APIRepeat.run(plan, repeatPlan: repeatPlan, client: client, options: options) { finished in
                Task { @MainActor in
                    if let self, self.running, finished > self.done { self.done = finished }
                }
            }
            guard let self else { return }
            self.stats = APIRepeat.stats(samples, wall: wall)
            self.done = samples.count
            self.running = false
        }
    }

    package func stop() { task?.cancel() }
}

struct APIRepeatView: View {
    @ObservedObject var model: APIRepeatModel
    @ObservedObject var theme: ChromeTheme
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(verbatim: "Repeat “\(model.name)”")
                .font(.system(size: ChromeMetrics.text(13), weight: .semibold))
            Text("Sent as Send makes it, without its scripts. A read to an environment that isn't production goes at once; production, and a write anywhere, is asked.")
                .font(.system(size: ChromeMetrics.text(11.5)))
                .foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 16) {
                Stepper(value: $model.count, in: 1...APIRepeat.maxCount, step: 10) {
                    Text(verbatim: "\(model.count) requests")
                }
                .accessibilityIdentifier("apiRepeatCount")
                Stepper(value: $model.concurrency, in: 1...APIRepeat.maxConcurrency) {
                    Text(verbatim: "\(model.concurrency) at once")
                }
                .accessibilityIdentifier("apiRepeatConcurrency")
            }
            .disabled(model.running)
            if model.running {
                ProgressView(value: Double(model.done), total: Double(max(model.count, 1)))
                Text(verbatim: "\(model.done) of \(APIRepeat.Plan(count: model.count, concurrency: model.concurrency).count) back")
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(theme.text2)
            }
            if let problem = model.problem {
                Text(verbatim: problem)
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(APIResponseView.statusColor(500))
            }
            if let stats = model.stats {
                Text(verbatim: APIRepeat.summary(stats, request: model.name))
                    .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("apiRepeatStats")
            }
            HStack {
                if let stats = model.stats {
                    Button("Copy") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(APIRepeat.summary(stats, request: model.name), forType: .string)
                    }
                }
                Spacer()
                if model.running {
                    Button("Stop") { model.stop() }
                } else {
                    Button("Done", action: close)
                    Button(model.stats == nil ? "Send" : "Send Again") { model.start() }
                        .keyboardShortcut(.defaultAction)
                        .accessibilityIdentifier("apiRepeatSend")
                }
            }
        }
        .padding(16)
        .frame(minWidth: 460)
    }
}
