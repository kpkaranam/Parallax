export type CanonicalType =
  | 'virtual_network' | 'virtual_machine' | 'container_cluster' | 'serverless_function'
  | 'relational_db' | 'no_sql_db' | 'cache' | 'message_queue' | 'object_storage'
  | 'load_balancer' | 'cdn' | 'dns' | 'iam' | 'secrets_manager' | 'key_management'
  | 'waf' | 'monitoring' | 'service_mesh' | 'data_warehouse' | 'ml_platform'

export type EdgeType =
  | 'Contains' | 'RoutesTo' | 'ReadsFrom' | 'WritesTo' | 'Allows'
  | 'Assumes' | 'EncryptsWith' | 'Monitors' | 'Protects'

export type CanonicalCategory = 'network' | 'compute' | 'data' | 'security' | 'observability'

export interface CanonicalTypeMeta {
  id: CanonicalType
  display_name: string
  category: CanonicalCategory
  description: string
}

export interface CanonicalResource {
  canonical_type: CanonicalType
  provider: string
  native_id: string
  account_id: string
  region: string
  name: string
  properties: Record<string, unknown>
  snapshot_id: string
  state: string
  discovered_at: string
}

export interface Edge {
  from_native_id: string
  to_native_id: string
  edge_type: EdgeType
}

export interface OrgNode {
  kind: string
  native_id: string
  name: string
  parent_id?: string | null
}

export interface GraphSnapshot {
  nodes: CanonicalResource[]
  edges: Edge[]
  org_nodes: OrgNode[]
  account_edges: Edge[]
}

export type CredentialStrategy =
  | { kind: 'ambient' }
  | { kind: 'assume_role'; role_arn: string }

export interface AccountInput {
  account_id: string
  name: string
  org_path: string
  credential_strategy: CredentialStrategy
}

export interface DiscoverRequest {
  accounts: AccountInput[]
  region: string
  endpoint_url?: string
}

export interface DiscoverAccepted {
  run_id: string
  accounts_included: number
  total_discovered: number
  capped: boolean
}

export interface DiscoveryStatus {
  state: 'running' | 'completed' | 'failed'
  report?: unknown
  error?: string
}

// ---- M5b: simulation ----
export type Severity = 'down' | 'degraded' | 'at_risk'

export type SimulationInput =
  | { kind: 'node'; native_id: string }
  | { kind: 'availability_zone'; az: string }
  | { kind: 'region'; region: string }
  | { kind: 'account'; account_id: string }

export interface ImpactedResource {
  native_id: string
  canonical_type: CanonicalType
  account_id: string
  region: string
  severity: Severity
  distance: number
  is_seed: boolean
}

export interface SeverityCounts {
  down: number
  degraded: number
  at_risk: number
}

export interface SimulationResult {
  simulation: string
  input: SimulationInput
  seed_count: number
  impacted: ImpactedResource[]
  counts: SeverityCounts
}

// ---- M5b: materialization / sandbox ----
export type Disposition = 'mapped' | 'approximated' | 'stubbed'

export interface DispositionCounts {
  mapped: number
  approximated: number
  stubbed: number
}

export interface ResourceOutcome {
  native_id: string
  canonical_type: CanonicalType
  disposition: Disposition
  status: string
  emulator_id?: string | null
  detail?: string | null
}

export interface MaterializationReport {
  dry_run: boolean
  endpoint: string
  counts: DispositionCounts
  outcomes: ResourceOutcome[]
}

export interface MaterializeRequest {
  dry_run: boolean
  account_ids?: string[]
}

export interface SandboxReport {
  materialization: MaterializationReport
  stub_nodes_inserted: number
  discovered: boolean
}

export type Support = 'full' | 'approximate' | 'unsupported'

export interface EmulatorStatus {
  endpoint: string
  reachable: boolean
  support: Record<string, Support>
}

// ---- M5b: snapshots ----
export interface SnapshotSummary {
  snapshot_id: string
  resources: number
  active: number
  discovered_at: string
}

// ---- M6b: snapshot history & diff ----
export interface Provenance {
  covered_account_ids: string[]
  skipped_account_ids: string[]
}

export interface SnapshotContents {
  snapshot_id: string
  discovered_at: string
  provenance: Provenance
  resources: CanonicalResource[]
  edges: Edge[]
}

export interface SnapshotRef {
  snapshot_id: string
  discovered_at: string
  provenance: Provenance
}

export interface ChangedResource {
  native_id: string
  from: CanonicalResource
  to: CanonicalResource
}

export interface SnapshotDiff {
  from: SnapshotRef
  to: SnapshotRef
  added: CanonicalResource[]
  removed: CanonicalResource[]
  changed: ChangedResource[]
  edges: { added: Edge[]; removed: Edge[] }
}

export type DiffStatus = 'added' | 'removed' | 'changed'
