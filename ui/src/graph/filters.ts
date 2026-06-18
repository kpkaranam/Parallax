import type { CanonicalType, GraphSnapshot } from '../model/types'

export interface FilterState {
  types: Set<CanonicalType>
  accounts: Set<string>
  regions: Set<string>
  providers: Set<string>
  vpcs: Set<string>
}

export function emptyFilters(): FilterState {
  return { types: new Set(), accounts: new Set(), regions: new Set(), providers: new Set(), vpcs: new Set() }
}

function pass<T>(set: Set<T>, value: T): boolean {
  return set.size === 0 || set.has(value)
}

function vpcId(props: Record<string, unknown>): string | undefined {
  return typeof props.vpc_id === 'string' ? props.vpc_id : undefined
}

export function applyFilters(snap: GraphSnapshot, f: FilterState): GraphSnapshot {
  const nodes = snap.nodes.filter((n) => {
    const vpcOk = f.vpcs.size === 0 || (vpcId(n.properties) !== undefined && f.vpcs.has(vpcId(n.properties)!))
    return pass(f.types, n.canonical_type) && pass(f.accounts, n.account_id)
      && pass(f.regions, n.region) && pass(f.providers, n.provider) && vpcOk
  })
  const ids = new Set(nodes.map((n) => n.native_id))
  const edges = snap.edges.filter((e) => ids.has(e.from_native_id) && ids.has(e.to_native_id))
  return { ...snap, nodes, edges }
}

export interface FilterOptions {
  types: CanonicalType[]
  accounts: string[]
  regions: string[]
  providers: string[]
  vpcs: string[]
}

export function extractOptions(snap: GraphSnapshot): FilterOptions {
  const uniq = <T,>(xs: T[]) => [...new Set(xs)].sort()
  const vpcIds = snap.nodes.map((n) => vpcId(n.properties)).filter((v): v is string => v !== undefined)
  return {
    types: uniq(snap.nodes.map((n) => n.canonical_type)),
    accounts: uniq(snap.nodes.map((n) => n.account_id)),
    regions: uniq(snap.nodes.map((n) => n.region)),
    providers: uniq(snap.nodes.map((n) => n.provider)),
    vpcs: uniq(vpcIds),
  }
}
