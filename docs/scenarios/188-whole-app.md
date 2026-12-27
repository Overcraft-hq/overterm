# The whole app — the Swift scenarios' checks

Issue-tracker #188 (Bahattin). 2 scenarios, 49 checks. How to read and change this file: [README](README.md).

Sorted: kept 15 · kept (window) 33 · unit 0 · unit, to write 0 · dropped 1

## `showcase` — 37 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `showcase` (E2ERunner) | 3 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |
| `showcaseKubernetes` (E2ERunner+Showcase) | 3 | kept | checks 1–3 (the showcase's kubeconfig is never under ~/.kube, guards the user's): `app::showcase` |
| `showcaseKubernetes` (E2ERunner+Showcase) | 8 | kept (window) | checks 4–11 (the fake API server, the pods, the Metrics tab, an hour of Prometheus): `app::showcase` |
| `showcaseKubernetes` (E2ERunner+Showcase) | 1 | kept | check 12 (nothing written to the cluster): `app::showcase` |
| `showcaseTerraform` (E2ERunner+Showcase) | 8 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |
| `showcaseBases` (E2ERunner+ShowcaseFeatures) | 2 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |
| `showcaseDisk` (E2ERunner+ShowcaseFeatures) | 4 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |
| `showcaseDockerDomains` (E2ERunner+ShowcaseFeatures) | 2 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |
| `showcaseMock` (E2ERunner+ShowcaseFeatures) | 4 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |
| `showcasePullRequests` (E2ERunner+ShowcaseFeatures) | 1 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |
| `showcaseStacks` (E2ERunner+ShowcaseFeatures) | 1 | kept (window) | the showcase draws the README's pictures; every check is a step towards one: `app::showcase` |

<details><summary>The checks</summary>

- `showcase`: the showcase checkout is open · a tab in each state · the peek is open for the picture
- `showcaseKubernetes`: OVERTERM_KUBECONFIG isn't under ~/.kube · OVERTERM_KUBECONFIG names no file yet · the showcase guards the user's kubeconfig · the fake API server starts · the showcase's kubeconfig is written · the fake's contexts are read · the pods listed, with their usage · m opens the pod's Metrics tab · its Prometheus found · . is 1h · the pod's CPU over an hour of Prometheus · the showcase wrote nothing to the cluster
- `showcaseTerraform`: the Terraform checkout is written · the panel follows the checkout · its roots listed · envs/prod · envs/prod is production · the showcase's plan decodes · the plan in the right slot · the terminal gives way to the panels
- `showcaseBases`: showcase: the editor · showcase: the base drawn
- `showcaseDisk`: showcase: the Disk page opens · showcase: every checkout read · showcase: m draws the checkout's treemap · showcase: the treemap drawn
- `showcaseDockerDomains`: showcase: the fake engine starts · showcase: each web service has its name
- `showcaseMock`: showcase: the mock's collection is read · showcase: Start Mock Server · showcase: the request opens · showcase: the mock answers with its example
- `showcasePullRequests`: showcase: the inbox's rows
- `showcaseStacks`: showcase: the stack in Branches

</details>

## `performance` — 12 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `performanceScenario` (E2ERunner) | 10 | kept | the whole app's CPU, memory and main-thread stalls, idle and under load: `app::performance` |
| `measureThroughput` (E2ERunner) | 1 | kept | `app::performance` |
| `type` (E2ERunner) | 1 | dropped | the Swift harness's own guard that a character can be typed as a key event; a Rust scenario types through its own driver |

<details><summary>The checks</summary>

- `performanceScenario`: idle with ten tabs costs little CPU (< 3%) · and never stalls the main thread (< 150 ms) · in a sane amount of memory (< 900 MB) · five working agents' tabs cost little CPU (< 5%) · changes in folders never opened cost little (< 10%) · an edit reaches the badge while a build writes (< 4 s) · and refreshing costs little meanwhile (< 25%) · a thousand new files are counted · without stalling the main thread for long (< 600 ms) · the window stays responsive while output floods (< 250 ms)
- `measureThroughput`: the window answers while \(name) floods it (< 400 ms)
- `type`: typeable character

</details>
