//! Clean Up's plan and a new resource's name against Swift's answers
//! (`DockerCleanUpAnswerTests`).

use overterm_answers::{load, text};
use overterm_docker::models::{
    BuildCacheEntry, ContainerSummary, ImageSummary, NetworkSummary, VolumeSummary,
};
use overterm_docker::prune::{self, Choice, Plan};
use serde_json::{Value, json};

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn what_clean_up_would_remove() {
    load("docker", "clean-up-plan").check(|input| {
        let said = &input["choice"];
        let on = |key: &str| said[key].as_bool().unwrap();
        let choice = Choice {
            containers: on("containers"),
            images: on("images"),
            all_images: on("allImages"),
            volumes: on("volumes"),
            named_volumes: on("namedVolumes"),
            networks: on("networks"),
            build_cache: on("buildCache"),
        };
        let containers: Vec<ContainerSummary> = read(&input["containers"]);
        let images: Vec<ImageSummary> = read(&input["images"]);
        let volumes: Vec<VolumeSummary> = read(&input["volumes"]);
        let networks: Vec<NetworkSummary> = read(&input["networks"]);
        let cache: Vec<BuildCacheEntry> = read(&input["buildCache"]);
        let plan = Plan::make(choice, &containers, &images, &volumes, &networks, &cache);
        json!({
            "containers": plan.containers.iter().map(|it| &it.id).collect::<Vec<_>>(),
            "images": plan.images.iter().map(|it| &it.id).collect::<Vec<_>>(),
            "volumes": plan.volumes.iter().map(|it| &it.name).collect::<Vec<_>>(),
            "networks": plan.networks.iter().map(|it| &it.id).collect::<Vec<_>>(),
            "buildCache": plan.build_cache,
            "reclaimable": plan.reclaimable(),
            "isEmpty": plan.is_empty(),
        })
    });
}

#[test]
fn why_a_new_name_cant_be_made() {
    load("docker", "new-resource").check(|input| {
        let taken: Vec<String> = read(&input["taken"]);
        json!(prune::refusal(text(input, "name"), text(input, "kind"), &taken))
    });
}
