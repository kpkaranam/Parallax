import { describe, it, expect } from 'vitest'
import { snapshotDeltas, staleSplit } from './snapshots'
import type { GraphSnapshot, SnapshotSummary } from '../model/types'

describe('snapshotDeltas', () => {
  it('computes resource-count change vs the older snapshot (newest-first input)', () => {
    // newest-first: s3 (6) is latest, s1 (5) is oldest
    const list: SnapshotSummary[] = [
      { snapshot_id: 's3', resources: 6, active: 6, discovered_at: '2026-06-14T00:00:00Z' },
      { snapshot_id: 's2', resources: 8, active: 7, discovered_at: '2026-06-12T00:00:00Z' },
      { snapshot_id: 's1', resources: 5, active: 5, discovered_at: '2026-06-10T00:00:00Z' },
    ]
    const d = snapshotDeltas(list)
    expect(d.map((x) => x.delta)).toEqual([6 - 8, 8 - 5, 0]) // [-2, 3, 0]
  })
})

describe('staleSplit', () => {
  it('counts active vs stale nodes by state', () => {
    const g: GraphSnapshot = {
      nodes: [
        { canonical_type: 'object_storage', provider: 'aws', native_id: 'a', account_id: 'x', region: 'r', name: 'a', properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' },
        { canonical_type: 'object_storage', provider: 'aws', native_id: 'b', account_id: 'x', region: 'r', name: 'b', properties: {}, snapshot_id: 's', state: 'stale', discovered_at: 't' },
      ],
      edges: [], org_nodes: [], account_edges: [],
    }
    expect(staleSplit(g)).toEqual({ active: 1, stale: 1 })
  })
})
