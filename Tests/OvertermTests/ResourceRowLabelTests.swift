import AppKit
import SwiftUI
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermKubernetes

/// Docker's and Kubernetes' list rows say what they are to VoiceOver
/// (A11Y-G3): the shared table sets each row's label, masked; each page
/// says its own row's words.
final class ResourceRowLabelTests: XCTestCase {
    // MARK: The shared words

    func testWordsAreJoinedWithoutTheEmptyOnes() {
        XCTAssertEqual(ResourceRowLabel.said(["web", nil, " ", "Running ", ""]), "web, Running")
        XCTAssertEqual(ResourceRowLabel.ready("1/3"), "1 of 3 ready")
        XCTAssertNil(ResourceRowLabel.ready("Running"))
        XCTAssertNil(ResourceRowLabel.ready(nil))
    }

    func testALabelIsMaskedAsTheTableSetsIt() {
        let masked = ResourceRowLabel.masked("api, password=hunter22, postgres://app:s3cret@db/shop")
        XCTAssertFalse(masked.contains("hunter22"), masked)
        XCTAssertFalse(masked.contains("s3cret"), masked)
        XCTAssertTrue(masked.hasPrefix("api, "), masked)
        XCTAssertEqual(ResourceRowLabel.masked("web-1, Pod, Running"), "web-1, Pod, Running", "plain words untouched")
    }

    // MARK: Docker

    private func container(_ name: String, project: String?, state: String = "running", status: String = "Up 3 minutes", image: String = "nginx:1.27")
        -> ContainerSummary
    {
        var labels: [String: String] = [:]
        if let project {
            labels["com.docker.compose.project"] = project
            labels["com.docker.compose.service"] = name
            labels["com.docker.compose.project.config_files"] = "/w/\(project)/compose.yaml"
            labels["com.docker.compose.project.working_dir"] = "/w/\(project)"
        }
        return ContainerSummary(Id: name + "-id", Names: ["/" + name], Image: image, Created: 1, Labels: labels, State: state, Status: status)
    }

    func testDockersRowsSayNameStateAndWhatTheyRun() {
        let (projects, loose) = ComposeProjects.group([
            container("web", project: "shop"), container("db", project: "shop", state: "exited", status: "Exited (1) 2 minutes ago", image: "postgres:16"),
            container("redis", project: nil),
        ])
        let groups = DockerPageModel.groups(projects: projects, loose: loose, filter: DockerFilter(""), runningOnly: false)
        let labels = DockerTableRow.rows(groups, collapsed: []).map(\.accessibilityLabel)
        XCTAssertEqual(labels.count, 5)
        XCTAssertTrue(labels[0].hasPrefix("shop, Compose project, Failing, 1 of 2 running, 1 failing"), labels[0])
        let db = labels.first { $0.hasPrefix("db,") } ?? ""
        XCTAssertEqual(db, "db, container, Exited with code 1, Exited (1) 2 minutes ago, postgres:16, in project shop")
        let web = labels.first { $0.hasPrefix("web,") } ?? ""
        XCTAssertEqual(web, "web, container, Running, Up 3 minutes, nginx:1.27, in project shop")
        XCTAssertEqual(labels[3], "Other containers, 1 container")
        XCTAssertEqual(labels[4], "redis, container, Running, Up 3 minutes, nginx:1.27")
    }

    // MARK: Kubernetes

    private let podColumns = ["Name", "Ready", "Status", "Restarts", "Age"].map { KubeColumn(name: $0) }

    private func pod(_ name: String, ready: String, status: String, restarts: KubeCell, age: String) -> KubeListRow {
        let row = KubeRow(id: KubeRowID(namespace: "shop", name: name), cells: [.text(name), .text(ready), .text(status), restarts, .text(age)])
        return KubeListRow(row: row, summary: KubePodSummary(row: row, columns: podColumns))
    }

    func testAPodSaysNameKindNamespaceStatusAndAge() {
        let running = pod("web-1", ready: "1/1", status: "Running", restarts: .integer(0), age: "5m")
        XCTAssertEqual(KubeRowLabel.said(running, kind: "Pod", columns: podColumns), "web-1, Pod, in namespace shop, Running, 1 of 1 ready, age 5m")
        XCTAssertEqual(
            KubeRowLabel.said(running, kind: "Pod", columns: podColumns, age: 3_600 * 3), "web-1, Pod, in namespace shop, Running, 1 of 1 ready, age 3h",
            "the page's own age, where it counts one")
    }

    func testAFailingPodSaysWhy() {
        let failing = pod("api-0", ready: "0/1", status: "CrashLoopBackOff", restarts: .text("7 (2m ago)"), age: "1h")
        XCTAssertEqual(
            KubeRowLabel.said(failing, kind: "Pod", columns: podColumns),
            "api-0, Pod, in namespace shop, failing: CrashLoopBackOff, 0 of 1 ready, 7 restarts, last 2m ago, age 1h")
    }

    func testADeploymentWithoutStatusSaysItsHint() {
        let columns = ["Name", "Ready", "Up-to-date", "Available", "Age"].map { KubeColumn(name: $0) }
        let row = KubeRow(id: KubeRowID(namespace: "shop", name: "web"), cells: [.text("web"), .text("1/3"), .text("3"), .text("1"), .text("2d")])
        let listed = KubeListRow(row: row, summary: nil, hint: KubeDeploymentHint(row: row, columns: columns))
        XCTAssertEqual(
            KubeRowLabel.said(listed, kind: "Deployment", columns: columns),
            "web, Deployment, in namespace shop, \(listed.hint?.text ?? ""), 1 of 3 ready, age 2d")
    }

    func testAClusterScopedRowHasNoNamespace() {
        let columns = ["Name", "Status", "Age"].map { KubeColumn(name: $0) }
        let row = KubeListRow(row: KubeRow(id: KubeRowID(namespace: nil, name: "node-a"), cells: [.text("node-a"), .text("Ready"), .text("9d")]), summary: nil)
        XCTAssertEqual(KubeRowLabel.said(row, kind: "Node", columns: columns), "node-a, Node, Ready, age 9d")
    }

    func testAGitOpsRowSaysStateKindAndWhy() {
        var application = KubeGitOpsRow(
            id: "applications.argoproj.io/argocd/acme-shop", key: .init(kind: "Application", namespace: "argocd", name: "acme-shop"),
            resource: "applications.argoproj.io", ref: KubeRowID(namespace: "argocd", name: "acme-shop"), role: .application, tool: .argo, state: .failed,
            why: "ComparisonError", summarised: true)
        application.into = "shop"
        XCTAssertEqual(KubeRowLabel.said(.object(application)), "acme-shop, Application, in namespace argocd, Failed, into shop, ComparisonError")
        XCTAssertEqual(KubeRowLabel.kindWord(.source("GitRepository")), "GitRepository")
    }

    // MARK: The table

    private struct Item: ResourceTableRow {
        let id: String
        var height: CGFloat { 24 }
    }

    /// The table sets the page's words on each row's view, masked.
    @MainActor
    func testTheTableSetsEachRowsLabelMasked() throws {
        let items = [Item(id: "a"), Item(id: "token=abcdef123456")]
        let list = ResourceTable<Item>(
            rows: items, selection: .constant([]), cell: { _ in AnyView(Text(verbatim: "cell")) }, verbs: { _ in [] }, copy: {},
            accessibilityLabel: { "row \($0.id)" })
        let coordinator = list.makeCoordinator()
        let table = ResourceTableView()
        table.dataSource = coordinator
        table.delegate = coordinator
        coordinator.table = table
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 300, height: 200))
        scroll.documentView = table
        let window = NSWindow(contentRect: scroll.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        window.contentView = scroll
        coordinator.update(list)
        table.layoutSubtreeIfNeeded()
        let first = try XCTUnwrap(table.rowView(atRow: 0, makeIfNecessary: false))
        XCTAssertEqual(first.accessibilityLabel(), "row a")
        let second = try XCTUnwrap(table.rowView(atRow: 1, makeIfNecessary: false))
        let said = second.accessibilityLabel() ?? ""
        XCTAssertTrue(said.hasPrefix("row token="), said)
        XCTAssertFalse(said.contains("abcdef123456"), said)
    }
}
