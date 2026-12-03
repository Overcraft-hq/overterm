import Foundation

/// A folder listed for real: the context's kubectl and environment
/// (`KubeProxyPlanner.tool`, as `kubectl auth can-i`'s), `kubectl exec` on
/// a GCD thread, given 30 seconds, its output read up to a megabyte —
/// under the proxies' credential rules (`KubeProxies.beginShortLived`): a
/// stopped context starts nothing, an oidc sign-in waits for any other.
package enum KubePodFolderRunner {
    package static func run(
        _ context: KubeContext, _ request: KubePodFolderRequest, configuration: KubeProxies.Configuration,
        planner: KubeProxyPlanner = KubeProxyPlanner(), proxies: KubeProxies? = nil
    ) async -> KubePodFolder.Answer {
        let holds: Bool
        do {
            holds = try await proxies?.beginShortLived(context) ?? false
        } catch let problem as KubeProxyProblem {
            return .failed(problem.reason)
        } catch {
            return .failed(error.localizedDescription)
        }
        var answer = KubePodFolder.Answer.failed("Not listed.")
        var problem: KubeProxyProblem?
        do {
            let tool = try await planner.tool(context, configuration: configuration, serverMinor: nil)
            let arguments = KubePodFolder.arguments(
                pod: request.pod, container: request.container, namespace: request.namespace, context: context.name, folder: request.folder,
                cacheDirectory: tool.cacheDirectory)
            let result = await KubeBlocking.run {
                KubeProcessRun.run(tool.kubectl, arguments, environment: tool.environment, timeout: KubePodFolder.timeout, outputLimit: KubePodFolder.outputLimit)
            }
            if let result {
                answer = KubePodFolder.parse(status: result.status, stdout: result.stdout, stderr: result.stderr, truncated: result.truncated)
                if case .failed = answer { problem = KubeCanI.credentialProblem(stderr: result.stderr, signIn: KubeSignIn(context.auth)) }
            } else {
                answer = .failed("kubectl exec didn't answer in \(Int(KubePodFolder.timeout)) seconds.")
            }
        } catch let failure as KubeProxyProblem {
            answer = .failed(failure.reason)
            problem = failure
        } catch {
            answer = .failed(error.localizedDescription)
        }
        let answered = if case .failed = answer { false } else { true }
        await proxies?.endShortLived(context.name, holds: holds, problem: problem, answered: answered)
        return answer
    }
}
