//! A container's settings and a stack's ports, checked as Swift checks them
//! (`Tests/Answers/docker`).

use std::collections::{BTreeMap, HashMap, HashSet};

use overterm_answers::{load, text, texts};
use overterm_docker::compose::{ComposeConfig, ComposeProject};
use overterm_docker::compose_ports::{self, Holder, PlanInput, PortKey, PortMove, PortPlan};
use overterm_docker::models::{ContainerSummary, EngineInfo};
use overterm_docker::settings::{self, ContainerSettings, HostConfig, size};
use serde_json::{Value, json};

#[test]
fn sizes() {
    let answers = load("docker", "size-parse");
    answers.check(|input| json!(size::parse(text(input, "text"))));
    answers.survives("text", 128, size::parse);
    load("docker", "size-format")
        .check(|input| json!(size::format(input["bytes"].as_i64().expect("bytes"))));
    load("docker", "container-name")
        .check(|input| json!(settings::name_problem(text(input, "name"))));
}

#[test]
fn container_settings() {
    load("docker", "container-settings").check(|input| {
        let summary: ContainerSummary = serde_json::from_str(text(input, "container")).expect("a container");
        let host: HostConfig = serde_json::from_str(text(input, "hostConfig")).expect("a host config");
        let engine: EngineInfo = serde_json::from_str(text(input, "engine")).expect("an engine");
        let mut sheet = ContainerSettings::new(&summary, Some(&host), Some(&engine));
        let initial = json!({"memory": sheet.memory, "cpus": sheet.cpus, "restart": sheet.restart, "retries": sheet.retries});
        sheet.memory = text(input, "memory").to_owned();
        sheet.cpus = text(input, "cpus").to_owned();
        sheet.restart = text(input, "restart").to_owned();
        sheet.retries = input["retries"].as_i64().expect("retries");
        sheet.in_use = input["inUse"].as_i64();
        let update = sheet.update().map(|it| {
            json!({
                "Memory": it.memory, "MemorySwap": it.memory_swap, "NanoCpus": it.nano_cpus, "CpuQuota": it.cpu_quota,
                "RestartPolicy": it.restart_policy.map(|policy| json!({"Name": policy.name, "MaximumRetryCount": policy.maximum_retry_count})),
            })
        });
        json!({
            "initial": initial, "problem": sheet.problem(), "caution": sheet.caution(), "changed": sheet.changed(),
            "memoryChanged": sheet.memory_changed(), "cpusChanged": sheet.cpus_changed(), "restartChanged": sheet.restart_changed(),
            "update": update, "line": sheet.line("$ "), "summary": sheet.summary(), "byQuota": sheet.current.by_quota(),
            "currentCPUs": sheet.current.cpus().map(|it| format!("{it:.6}")),
        })
    });
    load("docker", "restart-words").check(|input| {
        json!(settings::restart_words(
            text(input, "policy"),
            input["retries"].as_i64().expect("retries")
        ))
    });
    load("docker", "settings-number")
        .check(|input| json!(settings::number(text(input, "value").parse().expect("a number"))));
}

fn holder(text: &str) -> Holder {
    if text == "unknown" {
        return Holder::Unknown;
    }
    Holder::Container {
        id: "c1".to_owned(),
        name: text.to_owned(),
        project: Some("other".to_owned()),
        folder: Some("/w/other".to_owned()),
    }
}

fn plan(plan: &PortPlan) -> Value {
    let conflicts = |list: &[compose_ports::Conflict]| -> Vec<Value> {
        list.iter()
            .map(|it| json!({"service": it.service, "port": it.port, "proto": it.proto, "holder": it.holder.text(None)}))
            .collect()
    };
    json!({
        "fileName": plan.file_name, "name": plan.name, "nameHolder": plan.name_holder,
        "moves": plan.moves.iter().map(|it| json!({
            "service": it.service, "target": it.target, "proto": it.proto, "from": it.from, "to": it.to, "label": it.label(),
        })).collect::<Vec<_>>(),
        "blocking": conflicts(&plan.blocking), "unmovable": conflicts(&plan.unmovable), "ownVolumes": plan.own_volumes,
        "fixedNames": plan.fixed_names, "needsAsking": plan.needs_asking(), "changes": plan.changes(),
    })
}

#[test]
fn port_plans() {
    load("docker", "port-plan").check(|input| {
        let config = ComposeConfig::parse(text(input, "config")).expect("a project");
        let active: HashSet<String> = texts(input, "active").into_iter().collect();
        let mut taken = HashMap::new();
        for item in input["taken"].as_array().expect("taken") {
            taken.insert(
                PortKey { port: item[0].as_i64().expect("a port"), proto: item[1].as_str().expect("a proto").to_owned() },
                holder(item[2].as_str().expect("a holder")),
            );
        }
        let bound: HashSet<i64> = input["bound"].as_array().expect("bound").iter().filter_map(Value::as_i64).collect();
        let reserved: HashSet<i64> = input["reserved"].as_array().expect("reserved").iter().filter_map(Value::as_i64).collect();
        let keep: Vec<PortMove> = input["keep"]
            .as_array()
            .expect("keep")
            .iter()
            .map(|it| PortMove {
                service: it[0].as_str().expect("a service").to_owned(),
                target: it[1].as_i64().expect("a target"),
                proto: it[2].as_str().expect("a proto").to_owned(),
                from: it[3].as_i64().expect("from"),
                to: it[4].as_i64().expect("to"),
            })
            .collect();
        let free = |port: i64, _: &str| !bound.contains(&port);
        let made = PortPlan::make(
            &config,
            &PlanInput {
                active: &active,
                taken: &taken,
                is_free: &free,
                reserved: &reserved,
                keep: &keep,
                name: text(input, "name"),
                name_holder: input["nameHolder"].as_str(),
            },
        );
        let (title, detail) = compose_ports::question(&made, None);
        json!({
            "plan": plan(&made), "yaml": compose_ports::override_yaml(&made, &config, "/w/shop\nwt"),
            "question": [title, detail], "changes": compose_ports::changes(&keep, &made.moves, &config),
        })
    });
    load("docker", "port-candidates")
        .check(|input| json!(compose_ports::candidates(input["port"].as_i64().expect("a port"))));
    load("docker", "project-slug").check(|input| json!(compose_ports::slug(text(input, "text"))));
    load("docker", "compose-override-version")
        .check(|input| json!(compose_ports::supports_override(text(input, "version"))));
    load("docker", "active-profiles").check(|input| {
        let dot_env: BTreeMap<String, String> =
            serde_json::from_value(input["dotEnv"].clone()).expect("a .env");
        let mut active: Vec<String> =
            compose_ports::active_profiles(&dot_env, &texts(input, "extra")).into_iter().collect();
        active.sort();
        json!(active)
    });
    let project = |name: &str, folder: Option<&str>| ComposeProject {
        name: name.to_owned(),
        working_dir: folder.map(str::to_owned),
        config_files: Vec::new(),
        services: Vec::new(),
        planned: false,
    };
    let projects = [
        project("shop", Some("/w/other")),
        project("shop-wt-feat", Some("/w/third")),
        project("mine", Some("/w/shop-wt-feat")),
        project("nowhere", None),
    ];
    load("docker", "project-name").check(|input| {
        let reserved: BTreeMap<String, String> =
            serde_json::from_value(input["reserved"].clone()).expect("reserved");
        let (name, holder) = compose_ports::project_name(
            text(input, "fileName"),
            text(input, "folder"),
            input["running"].as_str(),
            &projects,
            &reserved,
        );
        json!({"name": name, "holder": holder})
    });
}
