<div align="center">

# ◆ Parallax

### Your entire multi-cloud estate — as one living graph.

Discover **AWS · GCP · Azure · OCI** into a single dependency graph, then **visualize** it,
**simulate** outages before they happen, and **track** every change over time.

[![License: BSL 1.1](https://img.shields.io/badge/license-BSL%201.1-blue)](LICENSE)
&nbsp;![clouds](https://img.shields.io/badge/clouds-AWS%20%C2%B7%20GCP%20%C2%B7%20Azure%20%C2%B7%20OCI-2ea44f)
&nbsp;![release](https://img.shields.io/badge/release-v1.0.0--rc.1-orange)

<img src="docs/images/twin-map.png" alt="Parallax Twin Map — a multi-cloud dependency graph" width="920">

</div>

> **License:** Parallax is **source-available** under the **Business Source License 1.1** (see [`LICENSE`](LICENSE)) — free to self-host, but you may not offer it as a competing hosted service. Each release converts to Apache-2.0 four years after publication. Advanced capabilities (continuous discovery & drift, attack-path analysis, SSO/RBAC, policy/compliance, integrations) are part of the commercial Enterprise edition.

## Docs

- **Quickstart & configuration:** below
- **API examples:** see [API Examples](#api-examples)
- **Per-cloud setup:** see the Multi-cloud (GCP / Azure / OCI) and IAM sections below
- **Contributing:** [`CONTRIBUTING.md`](CONTRIBUTING.md) · **Security:** [`SECURITY.md`](SECURITY.md) · **Changes:** [`CHANGELOG.md`](CHANGELOG.md)

## Quickstart

```bash
docker compose up --build
```

This starts Neo4j (bolt on :7687, browser on :7474), the Parallax API on :8080,
and the web UI on :3000 (`parallax-ui` nginx container).

## Configuration

All configuration is via environment variables (set-but-empty is treated as unset):

| Variable | Default | Purpose |
|----------|---------|---------|
| `BIND_ADDR` | `0.0.0.0:8080` | API listen address |
| `NEO4J_URI` / `NEO4J_USER` / `NEO4J_PASSWORD` | `bolt://127.0.0.1:7687` / `neo4j` / `parallax-dev` | Graph store |
| `PARALLAX_MAX_ACCOUNTS` | unlimited | Cap accounts discovered per org (OSS is uncapped by default) |
| `PARALLAX_MAX_SNAPSHOTS` | `30` | Snapshot retention (`0` = unlimited) |
| `PARALLAX_GCP_SCOPE` | unset | Enable GCP discovery (`projects/<id>` or `organizations/<id>`) |
| `PARALLAX_AZURE_SCOPE` | unset | Enable Azure discovery (`subscriptions/<id>` or `managementGroups/<id>`) |
| `PARALLAX_OCI_SCOPE` / `PARALLAX_OCI_AUTH` | unset / `config` | Enable OCI discovery; auth mode (`config` or `instance_principal`) |

> The OSS edition has **no built-in authentication** — run it in a trusted,
> single-operator environment (behind your own gateway/VPN). Multi-user SSO/RBAC is
> an Enterprise capability.

## Web UI (Twin Map)

Parallax ships a React web client (`ui/`) with four views. **Twin Map** renders
the discovered environment as an interactive dependency graph (React Flow): a
service icon per resource, color-coded by category, with a per-provider
badge (AWS / GCP / Azure / OCI); filter by type / account / region / VPC / provider; click a node for
details; toggle between a layered and an account-grouped layout. The **Discover**
button triggers a discovery run and refreshes the graph when it completes.
**Simulate** picks a failure scope (node / AZ / region / account) and overlays
the blast radius on the graph (nodes recolored by severity, unaffected dimmed)
with an impacted-resource list. **Sandbox** shows the emulator status and
capability matrix, offers one-click sample seeding, and runs a materialize
wizard (scope → dry-run plan → apply → coverage report). **Snapshots** lists
discovery history newest-first with timestamps, resource/active counts, and the
net count delta versus the previous discovery, plus the current active/stale
split. It also **compares two snapshots** — grouped added / removed / changed
resources with property-level old→new deltas, plus edge changes — and a
**"View on map"** overlay colors the diff on the Twin Map (removed shown as ghost
nodes). The top-bar **snapshot picker** renders the environment **as of any past
snapshot** (read-only, with "Back to latest"), powered by the content-addressed
snapshot archive (see the Snapshot history & diff API above).

### Simulate — outage blast radius

Pick a failure scope and Parallax recolors the graph by severity (down / degraded / at-risk), dims the unaffected, and lists every impacted resource. Zone-redundant resources (e.g. a multi-AZ database) correctly show **degraded**, not down.

<img src="docs/images/simulate.png" alt="Simulate view — blast-radius overlay" width="920">

### Snapshots — history & diff

Every discovery is archived. Compare any two snapshots (added / removed / changed, with per-property deltas and edge changes) and browse the history.

<img src="docs/images/snapshots.png" alt="Snapshots view — diff between two discoveries" width="920">

```bash
# Dev (backend + Neo4j running separately):
cd ui && npm install && npm run dev      # http://localhost:5173

# Full stack via compose (UI on :3000):
docker compose up --build
```

Graph node icons are placeholders wired through a swappable `canonical_type` →
icon map (`ui/src/graph/icons.ts`); the official AWS Architecture Icons drop in
with no code change and are used strictly as in-graph service depictions.

## API Examples

### Trigger a discovery run

Provide explicit accounts and optionally an `endpoint_url` to target an emulator:

```bash
curl -s -X POST http://localhost:8080/api/discover \
  -H 'Content-Type: application/json' \
  -d '{
    "accounts": [{
      "account_id": "123456789012",
      "name": "prod",
      "org_path": "/root",
      "credential_strategy": {"kind": "ambient"}
    }],
    "region": "us-east-1"
  }'
# -> {"run_id":"<uuid>","accounts_included":1,"total_discovered":1,"capped":false}
```

To target an emulator:

```bash
curl -s -X POST http://localhost:8080/api/discover \
  -H 'Content-Type: application/json' \
  -d '{
    "accounts": [{"account_id":"000000000000","name":"local","org_path":"/root","credential_strategy":{"kind":"ambient"}}],
    "region": "us-east-1",
    "endpoint_url": "http://host.docker.internal:4566"
  }'
```

### Poll run status

```bash
curl -s http://localhost:8080/api/discoveries/<run_id>
# -> {"state":"completed","report":{...}}
```

### Snapshot history & diff

Every discovery run is archived as an immutable, **content-addressed** snapshot:
resources are deduplicated by a content hash (over their semantic fields), so
storage grows with *changes*, not runs. Query history and drift:

```bash
# Retained snapshots, newest first, with timestamps + counts and the retention cap.
curl -s http://localhost:8080/api/snapshots
# -> {"snapshots":[{"snapshot_id":"...","discovered_at":"...","resources":42,"active":42}],
#     "retention":{"max":2}}

# A snapshot's full resources + edges (with provenance).
curl -s http://localhost:8080/api/snapshots/<id>/resources

# What changed between two snapshots: added / removed / changed (old+new) + edge add/remove.
curl -s "http://localhost:8080/api/snapshots/diff?from=<id>&to=<id>"
# -> {"from":{...},"to":{...},"added":[...],"removed":[...],
#     "changed":[{"native_id":"...","from":{...},"to":{...}}],"edges":{"added":[...],"removed":[...]}}
```

Retention is an open-core lever: the OSS tier keeps the last **2** snapshots
(enough for current-vs-previous diff); the commercial tier is unlimited. Pruning
deletes the oldest snapshot and garbage-collects now-unreferenced resource
versions, and is reported in the discovery report (`snapshots_pruned`) — never
silent. Each snapshot records **provenance** (which accounts/clouds the run
covered vs skipped) so a diff over a partial multi-cloud run isn't misread.
Everything is computed on the provider-agnostic canonical model, so it works
across clouds. (The Snapshots history/diff UI lands in M6b.)

### Query the resource graph

```bash
curl -s http://localhost:8080/api/graph
# -> {"nodes":[...],"edges":[...],"org_nodes":[...],"account_edges":[...]}
```

### Simulate an outage (blast radius)

`POST /api/simulate` answers "if X fails, what breaks?" by traversing the
dependency graph and classifying every impacted resource. The simulation is
read-only and synchronous.

The request body names what failed, via a tagged `kind`:

| `kind`              | Body fields           | Seeds (the directly-failed resources)                    |
|---------------------|-----------------------|----------------------------------------------------------|
| `node`              | `native_id`           | the single resource                                      |
| `availability_zone` | `az`                  | resources whose `availability_zone` property matches     |
| `region`            | `region`              | all resources in that region                             |
| `account`           | `account_id`          | all resources in that account                            |

```bash
curl -s -X POST http://localhost:8080/api/simulate \
  -H 'Content-Type: application/json' \
  -d '{"kind":"node","native_id":"arn:aws:rds:us-east-1:111111111111:db:orders"}'
# -> {
#   "simulation": "blast_radius",
#   "input": {"kind":"node","native_id":"arn:...:db:orders"},
#   "seed_count": 1,
#   "impacted": [
#     {"native_id":"arn:...:db:orders","canonical_type":"relational_db",
#      "severity":"down","distance":0,"is_seed":true, ...},
#     {"native_id":"arn:...:function:checkout","canonical_type":"serverless_function",
#      "severity":"down","distance":1,"is_seed":false, ...}
#   ],
#   "counts": {"down":2,"degraded":0,"at_risk":0}
# }
```

**Severity tiers:**
- `down` — hard dependency on a failed resource, no surviving alternative.
- `degraded` — a redundant path survives (a multi-AZ database under a
  single-AZ outage; a load balancer that still has a target outside the
  blast set).
- `at_risk` — soft dependency only: reached via a security-group `ALLOWS` or
  WAF `PROTECTS` edge, so posture is weakened but the resource still serves.

**Propagation model:** containment (`CONTAINS`) propagates from parent to
children (a failed VPC takes down its subnets and instances); dependency edges
(`READS_FROM`, `WRITES_TO`, `ROUTES_TO`, `ASSUMES`, `ENCRYPTS_WITH`) propagate
to the dependents of the failed resource; coverage edges (`ALLOWS`, `PROTECTS`)
propagate from the provider to the covered resource as `at_risk`; `MONITORS`
does not propagate.

**v1 limitations:** redundancy detection covers multi-AZ RDS and multi-target
load balancers; a multi-AZ resource caught in a whole-region or whole-account
outage is reported `down` (the entire scope failed); failure is binary
(up/down), and cross-region/cross-account latency is not modeled.
`OrgUnit`-scoped input is deferred until the resolver materializes real OU
structure — use `account` for the equivalent scope today.

## Discovered Resource Types

Parallax discovers all 20 canonical resource types across AWS services
(`canonical_type` values shown; sub-resources are carried via a `subtype`
property on the same canonical type):

| Canonical Type       | AWS Service(s)                                              |
|----------------------|-------------------------------------------------------------|
| `virtual_network`    | EC2 VPCs, Subnets, Security Groups (subtypes)               |
| `virtual_machine`    | EC2 Instances                                               |
| `container_cluster`  | EKS Clusters and Node Groups                                |
| `serverless_function`| Lambda Functions                                            |
| `relational_db`      | RDS DB Instances                                            |
| `no_sql_db`          | DynamoDB Tables                                             |
| `cache`              | ElastiCache Cache Clusters                                  |
| `message_queue`      | SQS Queues and SNS Topics (kind property: queue/topic)      |
| `object_storage`     | S3 Buckets                                                  |
| `load_balancer`      | ELBv2 Load Balancers and Target Groups (subtype)            |
| `cdn`                | CloudFront Distributions                                    |
| `dns`                | Route 53 Hosted Zones and Record Sets (subtype: record)     |
| `iam`                | IAM Roles (with trust + permission policy documents)        |
| `secrets_manager`    | Secrets Manager Secrets                                     |
| `key_management`     | KMS Keys                                                    |
| `waf`                | WAFv2 Web ACLs                                              |
| `monitoring`         | CloudWatch Alarms                                           |
| `service_mesh`       | App Mesh Meshes                                             |
| `data_warehouse`     | Redshift Clusters                                           |
| `ml_platform`        | SageMaker Endpoints                                         |

## Multi-cloud (GCP)

Discovery is provider-agnostic: the engine orchestrates collection, edge
inference, and snapshotting against a `CloudProvider` seam, and each cloud plugs
in behind it. AWS is the default provider; **GCP** is available as a second,
opt-in provider that maps onto the same 20 canonical types.

The GCP adapter reads from **Cloud Asset Inventory** (`searchAllResources`) and
enumerates projects via **Resource Manager** (`projects:search`). It
authenticates with **Application Default Credentials** (ADC) — the same
credentials the `gcloud` CLI and GCP SDKs use — requesting the
`cloud-platform.read-only` scope.

### Enable it

GCP is enabled only when `PARALLAX_GCP_SCOPE` is set **and** ADC credentials
resolve. If the scope is set but ADC is unavailable, the server logs a warning
and runs AWS-only.

```bash
# Authenticate ADC once (interactive):
gcloud auth application-default login

# Point Parallax at a project or organization root:
export PARALLAX_GCP_SCOPE=projects/my-project        # or organizations/123456789012
```

Then select the provider per discovery run with `"provider": "gcp"`:

```bash
curl -s -X POST http://localhost:8080/api/discover \
  -H 'Content-Type: application/json' \
  -d '{"provider": "gcp", "region": "us-east-1"}'
```

When `provider` is omitted it defaults to `"aws"`. With a GCP scope set, the
member "accounts" are GCP projects (subject to the same account cap as AWS).

### GCP resource coverage

| Canonical Type        | GCP Asset Type(s)                                          |
|-----------------------|-----------------------------------------------------------|
| `virtual_machine`     | `compute.googleapis.com/Instance`                         |
| `virtual_network`     | `compute.googleapis.com/Network`, `.../Subnetwork`        |
| `load_balancer`       | `compute.googleapis.com/ForwardingRule`                   |
| `container_cluster`   | `container.googleapis.com/Cluster`                        |
| `serverless_function` | `cloudfunctions.googleapis.com/Function`, `run.../Service`|
| `object_storage`      | `storage.googleapis.com/Bucket`                           |
| `relational_db`       | `sqladmin.../Instance`, `spanner.../Instance`             |
| `no_sql_db`           | `bigtableadmin.googleapis.com/Instance`                   |
| `cache`               | `redis.googleapis.com/Instance`                           |
| `message_queue`       | `pubsub.../Topic`, `pubsub.../Subscription`               |
| `dns`                 | `dns.googleapis.com/ManagedZone`                          |
| `key_management`      | `cloudkms.googleapis.com/CryptoKey`                       |
| `secrets_manager`     | `secretmanager.googleapis.com/Secret`                     |
| `iam`                 | `iam.googleapis.com/ServiceAccount`                       |
| `data_warehouse`      | `bigquery.googleapis.com/Dataset`                         |
| `monitoring`          | `monitoring.googleapis.com/AlertPolicy`                   |

### Adding a service

Coverage is declarative and additive — extending either cloud is a one-row
change, with no engine edits:

- **GCP:** add an `assetType → CanonicalType` row to the table in
  `src/discovery/providers/gcp/mapping.rs`.
- **Azure:** add a `type → CanonicalType` row to the table in
  `src/discovery/providers/azure/mapping.rs`.
- **OCI:** add a `resourceType → CanonicalType` row to the table in
  `src/discovery/providers/oci/mapping.rs`.
- **AWS:** register a collector in `src/discovery/collectors`.

## Multi-cloud (Azure)

Azure is the third provider behind the same `CloudProvider` + `ScopeResolver`
seam. It reads from **Azure Resource Graph** (a single Kusto query across
subscriptions) and enumerates subscriptions via **Azure Resource Manager**. It
authenticates with the `azure_identity` chain — `az` CLI login for local dev,
or workload/managed identity when running in Azure.

### Enable it

Azure is enabled only when `PARALLAX_AZURE_SCOPE` is set **and** an Azure
credential resolves. Otherwise the server logs a warning and runs without it.

```bash
# Authenticate once (dev):
az login

# Point Parallax at a subscription or management group:
export PARALLAX_AZURE_SCOPE=subscriptions/00000000-0000-0000-0000-000000000000
# or: export PARALLAX_AZURE_SCOPE=managementGroups/my-mg     # all descendant subscriptions
```

Select the provider per discovery run with `"provider": "azure"`:

```bash
curl -s -X POST http://localhost:8080/api/discover \
  -H 'Content-Type: application/json' \
  -d '{"provider": "azure", "region": "eastus"}'
```

The member "accounts" are Azure subscriptions (subject to the same account cap).

### Azure resource coverage

| Canonical Type        | Azure resource type(s)                                       |
|-----------------------|--------------------------------------------------------------|
| `virtual_machine`     | `Microsoft.Compute/virtualMachines`                          |
| `virtual_network`     | `Microsoft.Network/virtualNetworks` (+ `/subnets`)           |
| `load_balancer`       | `Microsoft.Network/loadBalancers`, `applicationGateways`     |
| `container_cluster`   | `Microsoft.ContainerService/managedClusters` (AKS)           |
| `serverless_function` | `Microsoft.Web/sites`                                        |
| `object_storage`      | `Microsoft.Storage/storageAccounts`                          |
| `relational_db`       | `Microsoft.Sql/servers/databases`, `DBforPostgreSQL/...`     |
| `no_sql_db`           | `Microsoft.DocumentDB/databaseAccounts` (Cosmos DB)          |
| `cache`               | `Microsoft.Cache/Redis`                                      |
| `message_queue`       | `Microsoft.ServiceBus/namespaces`, `EventHub/namespaces`     |
| `dns`                 | `Microsoft.Network/dnsZones`                                 |
| `key_management`      | `Microsoft.KeyVault/vaults`                                  |
| `iam`                 | `Microsoft.ManagedIdentity/userAssignedIdentities`           |
| `cdn`                 | `Microsoft.Cdn/profiles`, `Network/frontDoors`               |
| `waf`                 | `Microsoft.Network/firewallPolicies`                         |
| `monitoring`          | `Microsoft.Insights/components`                              |
| `data_warehouse`      | `Microsoft.Synapse/workspaces`                               |
| `ml_platform`         | `Microsoft.MachineLearningServices/workspaces`               |

Azure-native edge inference links managed identities (ASSUMES), Key Vault
references (ENCRYPTS_WITH), virtual-network/subnet references (ROUTES_TO), and
data-store references (READS_FROM).

## Multi-cloud (OCI)

Oracle Cloud Infrastructure is the fourth provider behind the same
`CloudProvider` + `ScopeResolver` seam. It reads from **OCI Resource Search**
(one structured query per compartment) and enumerates compartments via the
**Identity** service. OCI has no official Rust SDK and signs every request, so
Parallax implements the documented **RSA-SHA256 request signing** itself
(isolated to `client.rs`), reading `~/.oci/config` (`OCI_CONFIG_FILE` /
`OCI_CONFIG_PROFILE` honored).

### Enable it

OCI is enabled only when `PARALLAX_OCI_SCOPE` is set **and** `~/.oci/config` plus
the API signing key resolve. Otherwise the server logs a warning and runs without
it.

```bash
# Configure ~/.oci/config with tenancy, user, fingerprint, key_file, region
# (e.g. via `oci setup config`), then:
export PARALLAX_OCI_SCOPE=ocid1.tenancy.oc1..aaaa     # tenancy or a compartment OCID
```

**Auth mode.** `PARALLAX_OCI_AUTH` selects how requests are signed:

- unset / `config` (default) — API-key signing from `~/.oci/config`.
- `instance_principal` — for running Parallax **on an OCI compute instance**:
  fetches the instance's leaf certificate from the instance metadata service (IMDS)
  and federates it via `auth.<region>.oraclecloud.com/v1/x509` to obtain a session
  token, then signs with the session key. No `~/.oci/config` needed. (The IMDS +
  federation path is exercised only on an OCI instance.)

Select the provider per discovery run with `"provider": "oci"`:

```bash
curl -s -X POST http://localhost:8080/api/discover \
  -H 'Content-Type: application/json' \
  -d '{"provider": "oci", "region": "us-ashburn-1"}'
```

The member "accounts" are OCI compartments (subject to the same account cap).

### OCI resource coverage

| Canonical Type        | OCI resourceType(s)                                       |
|-----------------------|-----------------------------------------------------------|
| `virtual_machine`     | `Instance`                                                |
| `virtual_network`     | `Vcn`, `Subnet`                                            |
| `load_balancer`       | `LoadBalancer`                                             |
| `container_cluster`   | `Cluster` (OKE)                                            |
| `serverless_function` | `FunctionsApplication`                                     |
| `object_storage`      | `Bucket`                                                   |
| `relational_db`       | `Database`, `AutonomousDatabase`, `DbSystem`              |
| `no_sql_db`           | `NoSQLTable`                                               |
| `cache`               | `RedisCluster`                                             |
| `message_queue`       | `Stream`, `Queue`, `OnsTopic`                             |
| `dns`                 | `DnsZone`                                                  |
| `key_management`      | `Vault`, `Key`                                             |
| `iam`                 | `DynamicResourceGroup`                                     |
| `waf`                 | `WebAppFirewall`                                           |
| `monitoring`          | `LogGroup`                                                 |
| `ml_platform`         | `DataScienceProject`                                       |

OCI Resource Search returns resource summaries only, so cross-reference edges
come from a small detail-fetch pass: subnet→VCN and instance→subnet (`ROUTES_TO`),
and DB/volume/bucket→key (`ENCRYPTS_WITH`).

## IAM: Discovery Role Setup

Parallax assumes a read-only IAM role in each member account.  The recommended
setup uses the provided CloudFormation template, which attaches the AWS-managed
`SecurityAudit` policy plus a small inline extension for services not covered by
that policy.

### What the template deploys

`deploy/parallax-discovery-role.yaml` creates an IAM role with:

- **Trust policy:** allows `sts:AssumeRole` from the management account root
  (`arn:aws:iam::<ManagementAccountId>:root`).
- **Managed policy:** `arn:aws:iam::aws:policy/SecurityAudit` — covers EC2,
  Lambda, S3, RDS, DynamoDB, SQS, SNS, IAM, SecretsManager, KMS, ELBv2,
  CloudFront, Route 53, CloudWatch, ElastiCache, Redshift, and more.
- **Inline extension** (read-only actions not reliably in SecurityAudit):
  - `eks:ListClusters`, `eks:DescribeCluster`, `eks:ListNodegroups`,
    `eks:DescribeNodegroup`
  - `wafv2:ListWebACLs`, `wafv2:GetWebACL`, `wafv2:ListResourcesForWebACL`
  - `appmesh:ListMeshes`, `appmesh:DescribeMesh`
  - `sagemaker:ListEndpoints`, `sagemaker:DescribeEndpoint`

No write permissions are required or granted.

> **Management account only:** `sts:GetCallerIdentity`,
> `organizations:DescribeOrganization`, and `organizations:ListAccounts` are
> called only from the management account's own credentials (the Parallax
> service role), not from the member-account discovery role.  The member role
> template does not need these permissions.

### Deploy to a single account

```bash
aws cloudformation create-stack \
  --stack-name parallax-discovery-role \
  --template-body file://deploy/parallax-discovery-role.yaml \
  --capabilities CAPABILITY_NAMED_IAM \
  --parameters \
    ParameterKey=ManagementAccountId,ParameterValue=<YOUR_MGMT_ACCOUNT_ID>
```

Override the default role name if needed:

```bash
aws cloudformation create-stack \
  --stack-name parallax-discovery-role \
  --template-body file://deploy/parallax-discovery-role.yaml \
  --capabilities CAPABILITY_NAMED_IAM \
  --parameters \
    ParameterKey=ManagementAccountId,ParameterValue=<YOUR_MGMT_ACCOUNT_ID> \
    ParameterKey=RoleName,ParameterValue=MyCustomRoleName
```

### Deploy org-wide via StackSets

1. **Create the StackSet** (run once from the management account):

```bash
aws cloudformation create-stack-set \
  --stack-set-name parallax-discovery-role \
  --template-body file://deploy/parallax-discovery-role.yaml \
  --capabilities CAPABILITY_NAMED_IAM \
  --parameters \
    ParameterKey=ManagementAccountId,ParameterValue=<YOUR_MGMT_ACCOUNT_ID> \
  --permission-model SERVICE_MANAGED \
  --auto-deployment Enabled=true,RetainStacksOnAccountRemoval=false
```

2. **Deploy to all accounts in your organization** (or specific OUs):

```bash
# Deploy to the entire organization root OU
aws cloudformation create-stack-instances \
  --stack-set-name parallax-discovery-role \
  --deployment-targets OrganizationalUnitIds=<ROOT_OU_ID> \
  --regions us-east-1 \
  --operation-preferences \
    FailureTolerancePercentage=20,MaxConcurrentPercentage=25
```

```bash
# Or deploy to specific accounts
aws cloudformation create-stack-instances \
  --stack-set-name parallax-discovery-role \
  --accounts 111111111111 222222222222 333333333333 \
  --regions us-east-1
```

3. **Check stack instance status:**

```bash
aws cloudformation list-stack-instances \
  --stack-set-name parallax-discovery-role
```

> **SELF_MANAGED vs SERVICE_MANAGED:** If your org does not have CloudFormation
> StackSets trusted access enabled, use `--permission-model SELF_MANAGED` and
> create `AWSCloudFormationStackSetAdministrationRole` /
> `AWSCloudFormationStackSetExecutionRole` per the AWS documentation.

## IAM Edge Inference

Edges come from two sources: collectors emit structural edges directly
(CONTAINS containment, security-group ALLOWS, alarm MONITORS, WAF PROTECTS,
load-balancer ROUTES_TO targets), and a pure post-collection inference pass
derives dependency edges from policy documents and resource properties:

| Edge Type     | Produced By                                                                 |
|---------------|-----------------------------------------------------------------------------|
| READS_FROM    | IAM role policy allows read-ish S3/DynamoDB/SQS actions on a discovered ARN |
| WRITES_TO     | IAM role policy allows write-ish S3/DynamoDB/SQS/SNS actions on a discovered ARN; also Lambda env-var values matched to discovered resource endpoints |
| ASSUMES       | IAM trust policy principal matches a discovered role or account; Lambda function whose `role` property is a role ARN |
| ALLOWS        | EC2 security group referenced in an instance's security-group list           |
| ENCRYPTS_WITH | Any resource whose `kms_key_id` property matches a discovered KMS key        |
| MONITORS      | CloudWatch alarm whose dimension value matches a discovered resource id       |
| PROTECTS      | WAFv2 web ACL associated with a resource via `list_resources_for_web_acl`    |
| ROUTES_TO     | ELB target group → targets; CloudFront origin matched to an LB or S3; DNS alias record matched to an LB or CloudFront distribution |

Edges to undiscovered targets are silently dropped by the graph store (no
dangling references).  `"Resource": "*"` in IAM policies produces no edges
(intentional — too noisy).

## OSS Account Cap

The open-source tier caps discovery at **10 AWS accounts** per run (`MAX_ACCOUNTS=10`).
When your organization has more than 10 accounts, the first 10 are discovered and
the response includes `"capped": true` with the true org size reported for
transparency.  The commercial tier removes this limit.

## Sandbox & Materialization

Materialization **provisions a discovered topology onto a local AWS-compatible
emulator** so you can stand up a structural replica of production — VPCs,
subnets, security groups, buckets, queues, topics, tables, and databases — for
testing, demos, and what-if work. It copies **structure only, never data**, and
it is synchronous.

Every discovered resource is classified by the emulator's capability matrix into
one of three **dispositions**:

- **mapped** — provisions cleanly as an equivalent resource.
- **approximated** — provisions, but with cosmetic differences from production.
- **stubbed** — the emulator cannot host this type; it is recorded but not
  created (so the modeled topology stays whole and nothing silently disappears).

Capability matrix for the bundled local emulator:

| Disposition  | Canonical types                                                        |
|--------------|------------------------------------------------------------------------|
| mapped       | `object_storage`, `message_queue`, `no_sql_db`, `virtual_network`      |
| approximated | `relational_db`                                                        |
| stubbed      | everything else (e.g. `serverless_function`, `cdn`, `load_balancer`, …)|

The recommended workflow is **dry-run first**: preview the ordered plan and the
mapped/approximated/stubbed counts before provisioning anything.

### Check emulator status

```bash
curl -s http://localhost:8080/api/emulator/status
# -> {
#   "endpoint": "http://localhost:4566",
#   "reachable": true,
#   "support": {"object_storage":"full","relational_db":"approximate",
#               "serverless_function":"unsupported", ...}
# }
```

`reachable` is `false` when no emulator is answering at the configured endpoint; the
capability matrix is reported regardless.

### Materialize the discovered graph

`POST /api/materialize` materializes the current graph. The body is optional;
`dry_run` defaults to `true`, and an optional `account_ids` filter restricts
materialization to specific accounts (otherwise the whole graph is used).

```bash
# Dry run (default): returns the ordered plan, touches no emulator.
curl -s -X POST http://localhost:8080/api/materialize \
  -H 'Content-Type: application/json' -d '{"dry_run": true}'
# -> {
#   "dry_run": true,
#   "endpoint": "http://localhost:4566",
#   "counts": {"mapped": 7, "approximated": 1, "stubbed": 2},
#   "outcomes": [
#     {"native_id":"sandbox-vpc","canonical_type":"virtual_network",
#      "disposition":"mapped","status":"planned","emulator_id":null,"detail":"..."},
#     ...
#   ]
# }

# Apply: provisions onto the emulator (502 if the emulator is unreachable).
curl -s -X POST http://localhost:8080/api/materialize \
  -H 'Content-Type: application/json' -d '{"dry_run": false}'
# outcomes[].status is "created" | "stubbed" | "failed"; "emulator_id" carries
# the new id (bucket name, queue url, vpc/subnet id, db identifier, ...).
```

Provisioning respects containment ordering — a VPC is created before its
subnets and security groups, which then reference the **newly-created** VPC id
(ids are remapped from the original discovered ids).

### Seed the bundled sample sandbox

`POST /api/sandbox/seed` provisions a built-in 3-tier sample topology onto the
emulator, discovers what was created back into the graph, and inserts stub
nodes for the unsupported sample elements — so `GET /api/graph` then shows the
whole topology (real resources plus stub nodes badged with `"stub": true`).

```bash
# Start the sandbox stack (Neo4j + API + local emulator on :4566):
docker compose --profile sandbox up --build

# Seed and inspect:
curl -s -X POST http://localhost:8080/api/sandbox/seed
# -> {"materialization":{...},"stub_nodes_inserted":2,"discovered":true}
curl -s http://localhost:8080/api/graph   # the seeded topology (real + stub)
```

The emulator endpoint is configured via an environment variable
(default `http://localhost:4566`).

### Attribution & v1 limitations

Sandbox/materialization works against any **LocalStack-compatible** local
emulator. Integration is **API-boundary only** — the Parallax code uses only
standard AWS SDK calls against the endpoint URL; no vendor-proprietary SDK or
extension is embedded or required.

Known v1 limitations:

- Provisioning covers `object_storage` (S3), `message_queue` (SQS queues / SNS
  topics), `no_sql_db` (DynamoDB), `virtual_network` (VPC + subnet + security
  group), and `relational_db` (RDS). All other canonical types are **stubbed**.
- Artifact contents are not reproduced — Lambda code, EC2 AMIs, and object/row
  data are out of scope; materialization replicates **structure only**.
- Materialization is **synchronous** and does not poll for eventual-consistency
  readiness of created resources.
