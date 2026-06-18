import { describe, it, expect } from 'vitest'
import { toFlow } from './adapter'
import type { GraphSnapshot } from '../model/types'

const snap: GraphSnapshot = {
  nodes: [
    { canonical_type: 'relational_db', provider: 'aws', native_id: 'db', account_id: 'a',
      region: 'us-east-1', name: 'orders', properties: {}, snapshot_id: 's', state: 'active',
      discovered_at: 't' },
    { canonical_type: 'serverless_function', provider: 'floci', native_id: 'fn', account_id: 'a',
      region: 'us-east-1', name: 'checkout', properties: {}, snapshot_id: 's', state: 'active',
      discovered_at: 't' },
  ],
  edges: [{ from_native_id: 'fn', to_native_id: 'db', edge_type: 'ReadsFrom' }],
  org_nodes: [],
  account_edges: [],
}

describe('toFlow', () => {
  it('maps nodes with id, category, tint, provider and raw', () => {
    const { nodes } = toFlow(snap)
    const db = nodes.find((n) => n.id === 'db')!
    expect(db.type).toBe('twin')
    expect(db.data.label).toBe('orders')
    expect(db.data.category).toBe('data')
    expect(db.data.tint).toBe('var(--cat-data)')
    expect(db.data.provider).toBe('aws')
    expect(db.data.raw.native_id).toBe('db')
    expect(typeof db.data.iconUrl).toBe('string')
    expect(db.data.iconUrl.length).toBeGreaterThan(0)
  })

  it('maps edges to source/target with the edge type as data', () => {
    const { edges } = toFlow(snap)
    expect(edges).toHaveLength(1)
    expect(edges[0]).toMatchObject({ source: 'fn', target: 'db', data: { edgeType: 'ReadsFrom' } })
  })

  it('drops edges whose endpoints are not in the node set', () => {
    const withDangling: GraphSnapshot = {
      ...snap, edges: [...snap.edges, { from_native_id: 'fn', to_native_id: 'ghost', edge_type: 'WritesTo' }],
    }
    expect(toFlow(withDangling).edges).toHaveLength(1)
  })
})
