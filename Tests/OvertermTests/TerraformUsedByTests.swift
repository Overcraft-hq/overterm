import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// What uses a resource the plan replaces or deletes (TF-N4): the plan's
/// configuration — a module's references read relative to it, outputs too
/// —, a state's `depends_on`, the checkout's roots whose
/// `terraform_remote_state` names this root's state by literal settings
/// only; "nothing found" never said as "nothing uses it".
final class TerraformUsedByTests: XCTestCase {
    private static let plan = #"""
        {
          "format_version": "1.2", "applyable": true, "complete": true, "errored": false,
          "resource_changes": [],
          "configuration": {
            "root_module": {
              "resources": [
                {"address": "aws_vpc.main", "expressions": {"cidr_block": {"constant_value": "10.0.0.0/16"}}},
                {"address": "aws_subnet.a", "expressions": {"vpc_id": {"references": ["aws_vpc.main.id", "aws_vpc.main"]}}},
                {"address": "aws_route.r", "expressions": {"gateway_id": {"references": ["aws_internet_gateway.gw.id"]}}}
              ],
              "outputs": {
                "vpc_id": {"expression": {"references": ["aws_vpc.main.id", "aws_vpc.main"]}},
                "other": {"expression": {"references": ["aws_route.r.id"]}}
              },
              "module_calls": {
                "net": {
                  "module": {
                    "resources": [
                      {"address": "aws_vpc.inner", "expressions": {}},
                      {"address": "aws_subnet.b", "expressions": {"vpc_id": {"references": ["aws_vpc.inner.id"]}}},
                      {"address": "aws_subnet.c", "expressions": {"vpc_id": {"references": ["aws_vpc.main.id"]}}}
                    ]
                  }
                }
              }
            }
          }
        }
        """#

    func testThePlansConfiguration() throws {
        let plan = try TerraformPlan.decode(Data(Self.plan.utf8), scrub: TerraformPlan.scrub)
        XCTAssertEqual(plan.outputReferences["vpc_id"], ["aws_vpc.main.id", "aws_vpc.main"])
        let main = TerraformUsedBy.inPlan("aws_vpc.main", plan: plan)
        XCTAssertEqual(main.resources, ["aws_subnet.a"], "the module's aws_vpc.main is its own, not the root's")
        XCTAssertEqual(main.outputs, ["vpc_id"])
        XCTAssertEqual(TerraformUsedBy.inPlan("module.net.aws_vpc.inner", plan: plan).resources, ["module.net.aws_subnet.b"])
        XCTAssertEqual(TerraformUsedBy.inPlan("module.net.aws_vpc.main", plan: plan).resources, ["module.net.aws_subnet.c"])
        // An instance's index left out.
        XCTAssertEqual(TerraformUsedBy.inPlan(#"aws_vpc.main["eu"]"#, plan: plan).resources, ["aws_subnet.a"])
        XCTAssertEqual(TerraformUsedBy.modulePrefix("module.a.module.b.aws_vpc.x"), "module.a.module.b")
        XCTAssertNil(TerraformUsedBy.modulePrefix("aws_vpc.x"))
    }

    func testTheStatesDependsOn() throws {
        let json = #"""
            {"format_version": "1.0", "values": {"root_module": {"resources": [
              {"address": "aws_vpc.main", "mode": "managed", "type": "aws_vpc", "name": "main", "provider_name": "aws", "values": {}},
              {"address": "aws_instance.web[0]", "mode": "managed", "type": "aws_instance", "name": "web", "index": 0, "provider_name": "aws", "values": {}, "depends_on": ["aws_vpc.main"]},
              {"address": "aws_eip.ip", "mode": "managed", "type": "aws_eip", "name": "ip", "provider_name": "aws", "values": {}, "depends_on": ["aws_instance.web"]}
            ]}}}
            """#
        let state = try TerraformState.decode(Data(json.utf8))
        XCTAssertEqual(TerraformUsedBy.inState("aws_vpc.main", state: state), ["aws_instance.web[0]"])
        XCTAssertEqual(TerraformUsedBy.inState("aws_instance.web[0]", state: state), ["aws_eip.ip"])
    }

    func testRootsThatReadThisState() {
        let config = TerraformConfigFacts.read([
            """
            data "terraform_remote_state" "net" {
              backend = "s3"
              config = {
                bucket = "acme-state"
                key    = "envs/net/terraform.tfstate"
                region = "eu-west-1"
              }
            }
            data "terraform_remote_state" "local" {
              backend = "local"
              config = {
                path = "../dev/terraform.tfstate"
              }
            }
            """
        ])
        XCTAssertEqual(config.remoteStates.first?.settings, ["bucket": "acme-state", "key": "envs/net/terraform.tfstate", "region": "eu-west-1"])
        XCTAssertEqual(config.remoteStates.last?.path, "../dev/terraform.tfstate")

        let net = TerraformUsedBy.Root(
            name: "envs/net", folder: "/acme/envs/net",
            backend: .init(type: "s3", settings: ["bucket": "acme-state", "key": "envs/net/terraform.tfstate"]), remoteStates: [])
        let dev = TerraformUsedBy.Root(name: "envs/dev", folder: "/acme/envs/dev", backend: .init(type: "local"), remoteStates: [])
        let app = TerraformUsedBy.Root(name: "envs/app", folder: "/acme/envs/app", backend: .init(type: "local"), remoteStates: config.remoteStates)
        let other = TerraformUsedBy.Root(
            name: "envs/other", folder: "/acme/envs/other", backend: .init(type: "local"),
            remoteStates: [.init(backend: "s3", settings: ["bucket": "acme-state", "key": "envs/elsewhere.tfstate"])])
        let noKey = TerraformUsedBy.Root(
            name: "envs/vague", folder: "/acme/envs/vague", backend: .init(type: "local"), remoteStates: [.init(backend: "s3", settings: ["bucket": "acme-state"])])
        XCTAssertEqual(TerraformUsedBy.readers(of: net, among: [net, dev, app, other, noKey]), ["envs/app"], "bucket and key both, literally")
        XCTAssertEqual(TerraformUsedBy.readers(of: dev, among: [net, dev, app, other, noKey]), ["envs/app"], "a local path from the reader's folder")
    }

    func testTheAnswersWords() {
        var answer = TerraformUsedBy.Answer(resources: ["aws_subnet.a"], outputs: ["vpc_id"], dependents: nil, readers: ["envs/app"])
        XCTAssertEqual(
            answer.lines,
            [
                "Read by: aws_subnet.a", "Outputs reading it: vpc_id", "depends_on not checked: no state read of this root in the last 15 minutes.",
                "Roots that read this root's state (terraform_remote_state): envs/app",
            ])
        answer = TerraformUsedBy.Answer(dependents: [], stateAge: "read 4 min ago")
        XCTAssertEqual(answer.lines.first, "No object's depends_on names it in the state (read 4 min ago).")
        XCTAssertTrue(answer.lines.last?.hasPrefix("Nothing found that uses it — only what the configuration") == true)
    }
}
