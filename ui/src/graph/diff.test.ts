import { describe, it, expect } from 'vitest'
import { propertyDeltas, contentsToGraph, diffOverlayGraph, diffStatusColor } from './diff'
import type { CanonicalResource, SnapshotContents, SnapshotDiff } from '../model/types'

function res(native_id: string, props: Record<string, unknown>): CanonicalResource {
  return {
    canonical_type: 'object_storage', provider: 'aws', native_id, account_id: 'a',
    region: 'us-east-1', name: native_id, properties: props, snapshot_id: 's',
    state: 'active', discovered_at: 't',
  }
}

describe('propertyDeltas', () => {
  it('reports changed, added, and removed keys', () => {
    const d = propertyDeltas({ engine: 'postgres', size: 10, gone: true }, { engine: 'mysql', size: 10, added: 1 })
    expect(d).toEqual([
      { key: 'added', old: undefined, new: 1 },
      { key: 'engine', old: 'postgres', new: 'mysql' },
      { key: 'gone', old: true, new: undefined },
    ])
  })
})

describe('contentsToGraph', () => {
  it('wraps resources+edges into a GraphSnapshot', () => {
    const c: SnapshotContents = { snapshot_id: 's', discovered_at: 't',
      provenance: { covered_account_ids: [], skipped_account_ids: [] },
      resources: [res('a', {})], edges: [{ from_native_id: 'a', to_native_id: 'b', edge_type: 'ReadsFrom' }] }
    const g = contentsToGraph(c)
    expect(g.nodes).toHaveLength(1)
    expect(g.edges).toHaveLength(1)
    expect(g.org_nodes).toEqual([])
    expect(g.account_edges).toEqual([])
  })
})

describe('diffOverlayGraph', () => {
  it('unions the `to` graph with removed ghost nodes and assigns status', () => {
    const to: SnapshotContents = { snapshot_id: 's2', discovered_at: 't2',
      provenance: { covered_account_ids: [], skipped_account_ids: [] },
      resources: [res('keep', {}), res('new', {}), res('chg', { v: 2 })],
      edges: [{ from_native_id: 'new', to_native_id: 'keep', edge_type: 'ReadsFrom' }] }
    const diff: SnapshotDiff = {
      from: { snapshot_id: 's1', discovered_at: 't1', provenance: { covered_account_ids: [], skipped_account_ids: [] } },
      to: { snapshot_id: 's2', discovered_at: 't2', provenance: { covered_account_ids: [], skipped_account_ids: [] } },
      added: [res('new', {})],
      removed: [res('gone', {})],
      changed: [{ native_id: 'chg', from: res('chg', { v: 1 }), to: res('chg', { v: 2 }) }],
      edges: { added: [], removed: [{ from_native_id: 'gone', to_native_id: 'keep', edge_type: 'WritesTo' }] },
    }
    const { graph, statusById } = diffOverlayGraph(to, diff)
    expect(graph.nodes.map((n) => n.native_id).sort()).toEqual(['chg', 'gone', 'keep', 'new'])
    expect(graph.edges).toHaveLength(2)
    expect(statusById).toEqual({ new: 'added', gone: 'removed', chg: 'changed' })
  })
})

describe('diffStatusColor', () => {
  it('maps each status to a token', () => {
    expect(diffStatusColor('added')).toBe('var(--cat-compute)')
    expect(diffStatusColor('removed')).toBe('var(--sev-down)')
    expect(diffStatusColor('changed')).toBe('var(--cat-data)')
  })
})
