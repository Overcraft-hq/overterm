use super::*;

fn sizes(spec: &str) -> Sizes {
    let spec: Box<RawValue> = serde_json::from_str(spec).unwrap();
    Sizes::read("u-1", "7", &spec).unwrap()
}

/// `app` and `proxy`, which restarts for another memory.
fn cart() -> Sizes {
    sizes(
        "{\"containers\": [\
           {\"name\": \"app\", \"resources\": {\"requests\": {\"cpu\": \"100m\", \"memory\": \
            \"128Mi\"}, \"limits\": {\"memory\": \"256Mi\"}}}, \
           {\"name\": \"proxy\", \"resources\": {\"requests\": {\"cpu\": 1}}, \
            \"resizePolicy\": [{\"resourceName\": \"cpu\", \"restartPolicy\": \"NotRequired\"}, \
            {\"resourceName\": \"memory\", \"restartPolicy\": \"RestartContainer\"}]}]}",
    )
}

fn plan(of: &Sizes, at: usize, field: Field, text: &str) -> Result<Vec<String>, String> {
    let mut typed = of.typed();
    typed[at][field as usize] = text.into();
    Ok(of.plan(&typed)?.iter().map(ToString::to_string).collect())
}

#[test]
fn what_is_typed_is_a_change_or_why_it_cant_be() {
    use Field::{CpuLimit, CpuRequest, MemoryLimit, MemoryRequest};
    let cart = cart();
    let says = |at, field, text: &str| plan(&cart, at, field, text);
    assert_eq!(says(0, CpuRequest, " 250m ").unwrap(), ["app: CPU request 100m → 250m"]);
    assert_eq!(says(0, CpuLimit, "1").unwrap(), ["app: CPU limit none → 1"]);
    assert_eq!(says(1, CpuRequest, "2").unwrap(), ["proxy: CPU request 1 → 2"]);
    // The same number in other words.
    for same in ["0.1", "100m", "1e-1"] {
        assert_eq!(says(0, CpuRequest, same).unwrap_err(), "Nothing is changed by it.", "{same}");
    }
    for (at, field, text, why) in [
        (0, CpuRequest, "", "app's CPU request (100m) can't be taken away in place."),
        (0, CpuRequest, "lots", "app's CPU request: lots is no quantity"),
        (0, CpuRequest, "0", "app's CPU request: 0 is no quantity"),
        (0, CpuRequest, "-1", "app's CPU request: -1 is no quantity"),
        (0, CpuRequest, "1Gi", "app's CPU request: CPU is in cores"),
        (0, CpuRequest, "500M", "500M would be millions or more of cores"),
        (0, MemoryLimit, "512m", "512m would be a part of a byte"),
        (0, MemoryRequest, "1Gi", "app's memory request (1Gi) is over its limit (256Mi)."),
        (0, MemoryLimit, "64Mi", "app's memory request (128Mi) is over its limit (64Mi)."),
    ] {
        let said = says(at, field, text).unwrap_err();
        assert!(said.contains(why), "{text}: {said}");
    }
}

#[test]
fn a_pods_class_stays() {
    let whole = |more: &str| {
        sizes(&format!(
            "{{\"containers\": [{{\"name\": \"app\", \"resources\": {{\"limits\": {{\"cpu\": \
             \"1\", \"memory\": \"1Gi\"}}}}}}]{more}}}"
        ))
    };
    // A request that isn't said is its limit.
    let why = plan(&whole(""), 0, Field::CpuRequest, "500m").unwrap_err();
    assert!(why.starts_with("The pod is Guaranteed"), "{why}");
    let mut both = whole("").typed();
    (both[0][0], both[0][1]) = ("2".into(), "2".into());
    assert_eq!(whole("").plan(&both).unwrap().len(), 2);
    // One init container without a limit, and the pod never was.
    let burstable = whole(", \"initContainers\": [{\"name\": \"first\"}]");
    assert!(plan(&burstable, 0, Field::CpuRequest, "500m").is_ok());

    let none = sizes("{\"containers\": [{\"name\": \"app\"}]}");
    let why = plan(&none, 0, Field::CpuRequest, "500m").unwrap_err();
    assert!(why.starts_with("The pod is BestEffort"), "{why}");
    let half = "{\"containers\": [{\"name\": \"app\", \"resources\": {\"requests\": {\"cpu\": \
                \"1\"}, \"limits\": {\"cpu\": \"2\", \"memory\": \"1Gi\"}}}]}";
    let why = plan(&sizes(half), 0, Field::CpuRequest, "2").unwrap_err();
    assert!(why.starts_with("Every request would be its limit"), "{why}");
}

#[test]
fn a_suggestion_is_typed_over_what_there_is() {
    let of = |container: &str, cpu: &str, memory: Option<&str>| Suggested {
        container: container.into(),
        cpu: Some(cpu.into()),
        memory: memory.map(Into::into),
    };
    let typed = cart().with(&[of("proxy", "300m", None), of("gone", "1", None)]);
    assert_eq!(typed, [["100m", "", "128Mi", "256Mi"], ["300m", "", "", ""]]);
    let typed = cart().with(&[of("app", "245m", Some("46Mi"))]);
    assert_eq!(typed[0], ["245m", "", "46Mi", "46Mi"], "a limit of the CPU isn't suggested");
    // Unless it was the request.
    let even = "{\"containers\": [{\"name\": \"app\", \"resources\": {\"requests\": {\"cpu\": \
                \"1\", \"memory\": \"1Gi\"}, \"limits\": {\"cpu\": \"1000m\", \"memory\": \
                \"1Gi\"}}}]}";
    let typed = sizes(even).with(&[of("app", "245m", Some("46Mi"))]);
    assert_eq!(typed[0], ["245m", "245m", "46Mi", "46Mi"]);
    assert!(sizes(even).plan(&typed).is_ok(), "it is Guaranteed still");
}

#[test]
fn who_restarts_is_said() {
    let cart = cart();
    let mut typed = cart.typed();
    typed[0][Field::MemoryLimit as usize] = "200Mi".into();
    let tells = cart.tells(&cart.plan(&typed).unwrap());
    assert_eq!(tells[0], "No container restarts for it, by their resizePolicy.");
    assert!(tells[1].starts_with("app's memory limit goes down without a restart"), "{tells:?}");
    let mut typed = cart.typed();
    typed[1] = ["2", "", "1Gi", ""].map(Into::into);
    let tells = cart.tells(&cart.plan(&typed).unwrap());
    assert_eq!(tells, ["proxy restarts: its resizePolicy says so for another memory."]);
}

#[test]
fn what_undoes_it_is_said() {
    let on = Identity { group: "", kind: "Pod", namespace: Some("shop"), name: "cart-7f9" };
    let bare = json!({ "labels": { "app.kubernetes.io/instance": "cart" } });
    let deployed = json!({ "annotations": {
        "argocd.argoproj.io/tracking-id": "cart:apps/Deployment:shop/cart" } });
    let said = undone(&bare, &on, Some(("Deployment", "cart", Some(&deployed))));
    assert_eq!(said.len(), 2, "a label that its template gave it says nothing: {said:?}");
    assert!(said[0].starts_with("Deployment cart makes its pods by a template"), "{said:?}");
    assert!(said[0].contains("Argo CD (") && said[0].ends_with("change it there."), "{said:?}");
    let said = undone(&bare, &on, Some(("Rollout", "cart", None)));
    assert!(said[0].ends_with("make it in that template."), "{said:?}");
    // One that was deployed itself, and one that an autoscaler sizes.
    let flux = json!({ "labels": { "kustomize.toolkit.fluxcd.io/name": "shop",
        "kustomize.toolkit.fluxcd.io/namespace": "flux-system" },
        "annotations": { "vpaUpdates": "Pod resources updated by cart" } });
    let said = undone(&flux, &on, None);
    assert!(said[0].starts_with("Flux deploys it"), "{said:?}");
    assert!(said[1].starts_with("A VerticalPodAutoscaler"), "{said:?}");
}
