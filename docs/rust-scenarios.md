# The Swift scenarios, by area

The Swift app has 134 end-to-end scenarios (`Sources/OvertermE2E`, about 11,650 checks). They run inside the Swift app and read its objects, so none can try the Rust app as it is. What they ask is carried over area by area: each area's owner sorts its own here, each check **kept** (a Rust scenario asks it), **unit** (a Rust unit test or the shared answers answer it already) or **dropped** (with why). Issue-tracker#188 holds the layout they run in.

Fakes until an area has its own: `swift build --product OvertermFakes`, then `.build/debug/OvertermFakes docker|kube --socket <path> [--tcp]` serves the Swift scenarios' Docker engine or Kubernetes API server on that socket; it says `ready <socket>` (and `tcp <port>`), and stops when its standard input closes. It starts empty, as the scenarios' fakes do.

## #159 Terminal pane (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `terminal` |  | — |
| `suspend` |  | — |
| `copyMode` |  | — |
| `imagePaste` |  | — |
| `follow` |  | — |
| `link` |  | — |
| `keyboard` |  | — |
| `closeGrace` |  | — |
| `scrollback` |  | — |
| `throughput` |  | — |

## #160 Window, tabs, groups, splits, session (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `tabs` |  | — |
| `rename` |  | — |
| `pin` |  | — |
| `close` |  | — |
| `sessionGroups` |  | — |
| `fullScreen` |  | — |
| `closeKeys` |  | — |
| `layout` |  | — |
| `session` |  | — |
| `windows` |  | — |
| `attention` |  | — |
| `tabSigns` |  | — |
| `marks` |  | — |
| `reorder` |  | — |
| `info` |  | — |
| `cleanup` |  | — |
| `splits` |  | — |
| `peek` |  | — |
| `peekFilter` |  | — |
| `quitWhenDone` |  | — |
| `openFromFinder` |  | — |
| `dropFiles` |  | — |
| `groups` |  | — |
| `groupSwitcher` |  | — |
| `dropSplit` |  | — |
| `chrome` |  | — |

## #161 Look, themes, settings, keys, palette (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `palette` |  | — |
| `accessibilityAudit` |  | — |
| `settings` |  | — |
| `themes` |  | — |
| `appearance` |  | — |

## #189 Rest of the window (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `onboarding` |  | — |
| `snippets` |  | — |
| `spotlight` |  | — |
| `searchResults` |  | — |
| `clipboard` |  | — |
| `clipboardHistory` |  | — |
| `blocks` |  | — |

## #163 Git changes, review, file tree (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `review` |  | — |
| `reviewPerf` |  | — |
| `sidebarPanels` |  | — |
| `fileActions` |  | — |
| `diff` |  | — |
| `branchDiff` |  | — |
| `why` |  | — |
| `diffStyle` |  | — |

## #190 Overgit, pull requests, conflicts (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `pullRequest` |  | — |
| `pullRequestInbox` |  | — |
| `overgit` |  | — |
| `overgitGit` |  | — |
| `overgitWork` |  | — |
| `gitFailures` |  | — |
| `gitCommands` |  | — |
| `gitConflicts` |  | — |
| `stack` |  | — |

## #164 / #178 Editor (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `editor` |  | — |
| `editorZed` |  | — |
| `runOnFile` |  | — |
| `editorBeside` |  | — |
| `bigFiles` |  | — |
| `openWith` |  | — |

## #185 File previews (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `filePreview` |  | — |
| `model3D` |  | — |

## #162 / #184 Agents, tasks, Inbox (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `task` |  | — |
| `claude` |  | — |
| `mcpApprovals` |  | — |
| `agentTask` |  | — |
| `overview` |  | — |
| `sessions` |  | — |
| `usage` |  | — |
| `inbox` |  | — |
| `askAgent` |  | — |
| `agents` |  | — |

## #153 overterm command (Bahattin, done)

| Scenario | Fakes | Sorted |
|---|---|---|
| `overtermCLI` |  | — |

## #181 Updates (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `updates` |  | — |

## #176 API client (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `api` |  | — |
| `apiImport` |  | — |
| `apiGraphQL` |  | — |
| `apiMCP` |  | — |
| `apiGRPC` |  | — |
| `apiWebSocket` |  | — |

## #180 Notes (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `notes` |  | — |
| `drawing` |  | — |

## #173 / #174 Databases (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `database` | database servers | — |
| `databaseOps` |  | — |
| `databaseOpsClickHouse` |  | — |
| `databaseOpsKinds` |  | — |
| `storage` |  | — |
| `redis` | Redis | — |
| `observability` |  | — |
| `mongodb` | MongoDB | — |
| `mongoOps` |  | — |
| `databaseAgent` |  | — |
| `databaseTunnel` |  | — |

## #169 / #170 Docker (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `dockerPerf` | Docker | — |
| `docker` | Docker | — |

## #171 / #172 Kubernetes (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `kubernetes` | Kubernetes | — |
| `kubernetesCharts` | Kubernetes | — |
| `kubernetesPerf` | Kubernetes | — |
| `kubernetesOverview` | Kubernetes | — |
| `kubernetesScale` | Kubernetes | — |
| `kubernetesGitOpsMarks` | Kubernetes | — |

## #175 Terraform (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `terraform` |  | — |
| `terraformRoots` |  | — |
| `terraformAgents` |  | — |
| `terraformPlan` |  | — |
| `terraformPerf` |  | — |
| `terraformApply` | Terraform backend | — |

## #177 Activity and Disk (Ali)

| Scenario | Fakes | Sorted |
|---|---|---|
| `activity` |  | — |
| `activityPerf` |  | — |
| `disk` |  | — |
| `diskPage` |  | — |
| `diskReclaim` |  | — |
| `diskAgents` |  | — |
| `diskLow` |  | — |
| `diskGrew` |  | — |
| `diskPerf` |  | — |

## #179 Browser (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `browser` |  | — |
| `browserHosts` |  | — |
| `browserPage` |  | — |

## #191 iOS simulator (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `simulator` |  | — |
| `simulatorAgent` |  | — |

## #188 The whole app (Bahattin)

| Scenario | Fakes | Sorted |
|---|---|---|
| `showcase` |  | — |
| `performance` |  | — |

