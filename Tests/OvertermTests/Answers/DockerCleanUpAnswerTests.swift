import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// Clean Up and the new resources, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): what Clean Up would remove under each choice,
/// listed before anything goes (`DockerPrunePlan.make`, `reclaimable`), and
/// why a new volume's or network's name can't be made
/// (`DockerNewResource.refusal`). Every input is made up.
final class DockerCleanUpAnswerTests: XCTestCase {
    private static let containers = #"""
        [{"Id":"c-up","Names":["/web"],"Image":"nginx","ImageID":"sha256:nginx","State":"running","Status":"Up","Created":1,
          "Mounts":[{"Type":"volume","Name":"data","Destination":"/d"}],"NetworkSettings":{"Networks":{"shop_default":{"NetworkID":"n-shop"}}}},
         {"Id":"c-down","Names":["/old"],"Image":"redis","ImageID":"sha256:redis","State":"exited","Status":"Exited (0)","Created":1,
          "Mounts":[{"Type":"volume","Name":"cache","Destination":"/c"}],"NetworkSettings":{"Networks":{"old_net":{"NetworkID":"n-old"}}}},
         {"Id":"c-made","Names":["/made"],"Image":"alpine","ImageID":"sha256:alpine","State":"created","Status":"Created","Created":1},
         {"Id":"c-paused","Names":["/held"],"Image":"busybox","ImageID":"sha256:busybox","State":"paused","Status":"Up (Paused)","Created":1,
          "NetworkSettings":{"Networks":{"by_id":{"NetworkID":"n-by-id"}}}}]
        """#
    private static let images = #"""
        [{"Id":"sha256:nginx","RepoTags":["nginx:1.27"],"Created":1,"Size":100},
         {"Id":"sha256:redis","RepoTags":["redis:7"],"Created":1,"Size":200},
         {"Id":"sha256:dangling","RepoTags":["<none>:<none>"],"Created":1,"Size":30},
         {"Id":"sha256:untagged","Created":1,"Size":7},
         {"Id":"sha256:alpine","RepoTags":["alpine:3"],"Created":1,"Size":5},
         {"Id":"sha256:busybox","RepoTags":["busybox"],"Created":1,"Size":1}]
        """#
    private static let volumes = #"""
        [{"Name":"data","Driver":"local","Mountpoint":"/v/data","UsageData":{"Size":1000,"RefCount":1}},
         {"Name":"cache","Driver":"local","Mountpoint":"/v/cache","UsageData":{"Size":500,"RefCount":1}},
         {"Name":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","Driver":"local","Mountpoint":"/v/a","Labels":{"com.docker.volume.anonymous":""},"UsageData":{"Size":40,"RefCount":0}},
         {"Name":"named","Driver":"local","Mountpoint":"/v/n"}]
        """#
    private static let networks = #"""
        [{"Name":"bridge","Id":"n-bridge","Driver":"bridge"},{"Name":"host","Id":"n-host","Driver":"host"},{"Name":"none","Id":"n-none","Driver":"null"},
         {"Name":"shop_default","Id":"n-shop","Driver":"bridge"},{"Name":"old_net","Id":"n-old","Driver":"bridge"},
         {"Name":"renamed","Id":"n-by-id","Driver":"bridge"},{"Name":"lonely","Id":"n-lonely","Driver":"bridge"},
         {"Name":"busy","Id":"n-busy","Driver":"bridge","Containers":{"x":{"Name":"x"}}}]
        """#
    private static let cache = #"[{"ID":"a","Size":10,"InUse":false,"Shared":false},{"ID":"b","Size":20,"InUse":true},{"ID":"c","Size":40,"Shared":true},{"ID":"d","Size":80}]"#

    private static func decode<T: Decodable>(_ type: T.Type, _ text: String) -> T { try! JSONDecoder().decode(type, from: Data(text.utf8)) }

    private static func object(_ text: String) -> Any { try! JSONSerialization.jsonObject(with: Data(text.utf8)) }

    func testPlans() {
        typealias Choice = DockerPrunePlan.Choice
        var choices: [Choice] = [Choice()]
        var everything = Choice()
        everything.allImages = true
        everything.volumes = true
        everything.namedVolumes = true
        choices.append(everything)
        var anonymous = Choice()
        anonymous.volumes = true
        choices.append(anonymous)
        var none = Choice()
        (none.containers, none.images, none.networks, none.buildCache) = (false, false, false, false)
        choices.append(none)
        var keepContainers = Choice()
        keepContainers.containers = false
        keepContainers.allImages = true
        keepContainers.volumes = true
        keepContainers.namedVolumes = true
        choices.append(keepContainers)
        let containers = Self.decode([ContainerSummary].self, Self.containers)
        let images = Self.decode([ImageSummary].self, Self.images)
        let volumes = Self.decode([VolumeSummary].self, Self.volumes)
        let networks = Self.decode([NetworkSummary].self, Self.networks)
        let cache = Self.decode([DockerDiskUsage.BuildCacheEntry].self, Self.cache)
        SharedAnswers.check(
            "docker", "clean-up-plan",
            choices.map { choice in
                let plan = DockerPrunePlan.make(choice, containers: containers, images: images, volumes: volumes, networks: networks, buildCache: cache)
                return SharedAnswers.Case(
                    [
                        "choice": [
                            "containers": choice.containers, "images": choice.images, "allImages": choice.allImages, "volumes": choice.volumes,
                            "namedVolumes": choice.namedVolumes, "networks": choice.networks, "buildCache": choice.buildCache,
                        ],
                        "containers": Self.object(Self.containers), "images": Self.object(Self.images), "volumes": Self.object(Self.volumes),
                        "networks": Self.object(Self.networks), "buildCache": Self.object(Self.cache),
                    ],
                    [
                        "containers": plan.containers.map(\.Id), "images": plan.images.map(\.Id), "volumes": plan.volumes.map(\.Name),
                        "networks": plan.networks.map(\.Id), "buildCache": plan.buildCache, "reclaimable": plan.reclaimable, "isEmpty": plan.isEmpty,
                    ])
            })
    }

    func testNewNames() {
        let cases: [(String, String)] = [
            ("data", "volume"), ("shop_net", "network"), (" new-one ", "volume"), ("a", "volume"), ("-bad", "network"), ("has space", "volume"),
            ("ok.name_1", "network"), ("", "volume"), ("ünicode", "volume"), ("x/y", "network"),
        ]
        SharedAnswers.check(
            "docker", "new-resource",
            cases.map { name, kind in
                SharedAnswers.Case(
                    ["name": name, "kind": kind, "taken": ["data", "shop_net"]],
                    DockerNewResource.refusal(name, kind: kind, taken: ["data", "shop_net"]) ?? NSNull())
            })
    }
}
