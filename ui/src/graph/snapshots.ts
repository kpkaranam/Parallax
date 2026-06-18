import type { GraphSnapshot, SnapshotSummary } from '../model/types'

export interface SnapshotDelta extends SnapshotSummary {
  delta: number // resource-count change vs the chronologically previous (older) snapshot
}

// Expects a newest-first list (as /api/snapshots returns). Each row's delta is
// its resource count minus the next-older snapshot's; the oldest row is 0.
export function snapshotDeltas(list: SnapshotSummary[]): SnapshotDelta[] {
  return list.map((s, i) => ({
    ...s,
    delta: i === list.length - 1 ? 0 : s.resources - list[i + 1].resources,
  }))
}

export function staleSplit(graph: GraphSnapshot): { active: number; stale: number } {
  let active = 0
  let stale = 0
  for (const n of graph.nodes) {
    if (n.state === 'stale') stale++
    else active++
  }
  return { active, stale }
}
