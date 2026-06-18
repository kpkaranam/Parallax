import type { CanonicalType, CanonicalTypeMeta } from '../model/types'

export type Category = 'network' | 'compute' | 'data' | 'security' | 'observability'

export const CANONICAL_TYPES: CanonicalType[] = [
  'virtual_network', 'virtual_machine', 'container_cluster', 'serverless_function',
  'relational_db', 'no_sql_db', 'cache', 'message_queue', 'object_storage',
  'load_balancer', 'cdn', 'dns', 'iam', 'secrets_manager', 'key_management',
  'waf', 'monitoring', 'service_mesh', 'data_warehouse', 'ml_platform',
]

const FALLBACK_CATEGORY: Record<CanonicalType, Category> = {
  virtual_network: 'network', load_balancer: 'network', cdn: 'network', dns: 'network',
  service_mesh: 'network',
  virtual_machine: 'compute', container_cluster: 'compute', serverless_function: 'compute',
  ml_platform: 'compute',
  relational_db: 'data', no_sql_db: 'data', cache: 'data', message_queue: 'data',
  object_storage: 'data', data_warehouse: 'data',
  iam: 'security', secrets_manager: 'security', key_management: 'security', waf: 'security',
  monitoring: 'observability',
}

// Populated from GET /api/canonical-types; falls back to the static map above.
const categoryCache: Partial<Record<string, Category>> = {}
const displayNameCache: Partial<Record<string, string>> = {}
const descriptionCache: Partial<Record<string, string>> = {}

export function setCanonicalRegistry(types: CanonicalTypeMeta[]): void {
  for (const t of types) {
    categoryCache[t.id] = t.category
    displayNameCache[t.id] = t.display_name
    descriptionCache[t.id] = t.description
  }
}

export function categoryOf(t: CanonicalType): Category {
  return categoryCache[t] ?? FALLBACK_CATEGORY[t]
}

export function tintOf(t: CanonicalType): string {
  return `var(--cat-${categoryOf(t)})`
}

export function displayNameOf(t: CanonicalType): string {
  return displayNameCache[t] ?? t
}

export function descriptionOf(t: CanonicalType): string | undefined {
  return descriptionCache[t]
}
