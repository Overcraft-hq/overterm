//! What a made-up server says of its kinds: its OpenAPI documents, in the shape that a real
//! one's have, with a few of the fields.

use serde_json::{Value, json};

const META: &str = "io.k8s.apimachinery.pkg.apis.meta.v1.ObjectMeta";
const POD: &str = "io.k8s.api.core.v1.PodSpec";
const TEMPLATE: &str = "io.k8s.api.core.v1.PodTemplateSpec";
const CONTAINER: &str = "io.k8s.api.core.v1.Container";
const QUANTITY: &str = "io.k8s.apimachinery.pkg.api.resource.Quantity";
const PORT: &str = "io.k8s.apimachinery.pkg.util.intstr.IntOrString";

/// Where the documents are; what follows the `?` is another once they are others.
pub const APPS: &str = "/openapi/v3/apis/apps/v1";
pub const CORE: &str = "/openapi/v3/api/v1";

pub fn index() -> Value {
    json!({ "paths": {
        "api/v1": { "serverRelativeURL": format!("{CORE}?hash=C1") },
        "apis/apps/v1": { "serverRelativeURL": format!("{APPS}?hash=A1") },
        "apis/elsewhere/v1": { "serverRelativeURL": "/api/v1/namespaces/shop/secrets" },
    } })
}

fn of(name: &str, about: &str) -> Value {
    let refers = json!({ "$ref": format!("#/components/schemas/{name}") });
    json!({ "allOf": [refers], "default": {}, "description": about })
}

fn kind(group: &str, kind: &str, about: &str, mut fields: Value) -> Value {
    let text = |about: &str| json!({ "type": "string", "description": about });
    fields["apiVersion"] = text("APIVersion defines the versioned schema of this object.");
    fields["kind"] = text("Kind is a string value representing the REST resource.");
    fields["metadata"] = of(META, "Standard object's metadata.");
    json!({ "type": "object", "description": about, "properties": fields,
        "x-kubernetes-group-version-kind": [{ "group": group, "version": "v1", "kind": kind }] })
}

pub fn apps() -> Value {
    let map = json!({ "type": "string" });
    let list =
        |of: Value, about: &str| json!({ "type": "array", "items": of, "description": about });
    json!({ "openapi": "3.0.0", "components": { "schemas": {
        "io.k8s.api.apps.v1.Deployment": kind("apps", "Deployment",
            "Deployment enables declarative updates for Pods and ReplicaSets.",
            json!({
                "spec": of("io.k8s.api.apps.v1.DeploymentSpec", "Specification of the desired behavior of the Deployment."),
                "status": { "type": "object" },
            })),
        "io.k8s.api.apps.v1.DeploymentSpec": { "type": "object",
            "description": "DeploymentSpec is the specification of the desired behavior of the Deployment.",
            "required": ["selector", "template"],
            "properties": {
                "replicas": { "type": "integer", "format": "int32",
                    "description": "Number of desired pods. This is a pointer to distinguish between explicit zero and not specified. Defaults to 1." },
                "revisionHistoryLimit": { "type": "integer", "format": "int32",
                    "description": "The number of old ReplicaSets to retain to allow rollback." },
                "selector": { "type": "object", "additionalProperties": map,
                    "description": "Label selector for pods." },
                "template": of(TEMPLATE, "Template describes the pods that will be created."),
            } },
        TEMPLATE: { "type": "object", "properties": {
            "metadata": of(META, "Standard object's metadata."),
            "spec": of(POD, "Specification of the desired behavior of the pod.") } },
        POD: { "type": "object", "description": "PodSpec is a description of a pod.",
            "required": ["containers"],
            "properties": {
                "containers": list(of(CONTAINER, ""), "List of containers belonging to the pod."),
                "restartPolicy": { "type": "string", "enum": ["Always", "Never", "OnFailure"],
                    "description": "Restart policy for all containers within the pod." },
            } },
        CONTAINER: { "type": "object", "required": ["name"],
            "description": "A single application container that you want to run within a pod.",
            "properties": {
                "name": { "type": "string", "description": "Name of the container." },
                "image": { "type": "string", "description": "Container image name." },
                "args": list(json!({ "type": "string" }), "Arguments to the entrypoint."),
                "env": list(json!({ "type": "object", "properties": {
                    "name": { "type": "string" }, "value": { "type": "string" } } }),
                    "List of environment variables to set in the container."),
                "port": of(PORT, "Where it is asked."),
                "limits": { "type": "object", "additionalProperties": of(QUANTITY, ""),
                    "description": "The most it may use." },
            } },
        QUANTITY: { "type": "string", "description": "Quantity is a number: 100m, 128Mi." },
        PORT: { "type": "string", "format": "int-or-string" },
        META: { "type": "object", "description": "ObjectMeta is metadata that all have.",
            "properties": {
                "name": { "type": "string", "description": "Name must be unique within a namespace." },
                "namespace": { "type": "string" }, "uid": { "type": "string" },
                "resourceVersion": { "type": "string" },
                "labels": { "type": "object", "additionalProperties": map },
                "annotations": { "type": "object", "additionalProperties": map },
            } },
    } } })
}
