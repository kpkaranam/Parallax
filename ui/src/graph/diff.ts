import type { CanonicalResource, DiffStatus, GraphSnapshot, SnapshotContents, SnapshotDiff } from '../model/types'

export interface PropertyDelta { key: string; old: unknown; new: unknown }

/** Keys whose value differs between two property maps (added/removed/changed), sorted by key. */
export function propertyDeltas(from: Record<string, unknown>, to: Record<string, unknown>): PropertyDelta[] {
  const keys = [...new Set([...Object.keys(from), ...Object.keys(to)])].sort()
  const deltas: PropertyDelta[] = []
  for (const key of keys) {
    const a = from[key]
    const b = to[key]
    if (JSON.stringify(a) !== JSON.stringify(b)) deltas.push({ key, old: a, new: b })
  }
  return deltas
}

export function contentsToGraph(c: SnapshotContents): GraphSnapshot {
  return { nodes: c.resources, edges: c.edges, org_nodes: [], account_edges: [] }
}

/** Build the union graph for a diff overlay: the `to` snapshot plus removed ghost
 *  nodes/edges, with a per-node diff status. */
export function diffOverlayGraph(
  to: SnapshotContents,
  diff: SnapshotDiff,
): { graph: GraphSnapshot; statusById: Record<string, DiffStatus> } {
  const nodes: CanonicalResource[] = [...to.resources, ...diff.removed]
  const edges = [...to.edges, ...diff.edges.removed]
  const statusById: Record<string, DiffStatus> = {}
  for (const r of diff.added) statusById[r.native_id] = 'added'
  for (const r of diff.removed) statusById[r.native_id] = 'removed'
  for (const c of diff.changed) statusById[c.native_id] = 'changed'
  return { graph: { nodes, edges, org_nodes: [], account_edges: [] }, statusById }
}

export function diffStatusColor(s: DiffStatus): string {
  return s === 'added' ? 'var(--cat-compute)' : s === 'removed' ? 'var(--sev-down)' : 'var(--cat-data)'
}
