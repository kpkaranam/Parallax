import { describe, it, expect } from 'vitest'
import { applyFilters, extractOptions, emptyFilters } from './filters'
import type { GraphSnapshot } from '../model/types'

const snap: GraphSnapshot = {
  nodes: [
    { canonical_type: 'relational_db', provider: 'aws', native_id: 'db', account_id: 'a1',
      region: 'us-east-1', name: 'db', properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' },
    { canonical_type: 'object_storage', provider: 'floci', native_id: 'b', account_id: 'a2',
      region: 'eu-west-1', name: 'b', properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' },
  ],
  edges: [{ from_native_id: 'b', to_native_id: 'db', edge_type: 'WritesTo' }],
  org_nodes: [], account_edges: [],
}

describe('filters', () => {
  it('no selection returns everything', () => {
    expect(applyFilters(snap, emptyFilters()).nodes).toHaveLength(2)
  })

  it('filters by canonical type', () => {
    const out = applyFilters(snap, { ...emptyFilters(), types: new Set(['relational_db']) })
    expect(out.nodes.map((n) => n.native_id)).toEqual(['db'])
  })

  it('filters by account and provider together (AND across dimensions)', () => {
    const out = applyFilters(snap, { ...emptyFilters(), accounts: new Set(['a2']), providers: new Set(['floci']) })
    expect(out.nodes.map((n) => n.native_id)).toEqual(['b'])
  })

  it('filters by VPC via properties.vpc_id, excluding resources without one', () => {
    const vpcSnap: GraphSnapshot = {
      ...snap,
      nodes: [
        { ...snap.nodes[0], native_id: 'in', properties: { vpc_id: 'vpc-1' } },
        { ...snap.nodes[1], native_id: 'out', properties: {} },
      ],
    }
    const out = applyFilters(vpcSnap, { ...emptyFilters(), vpcs: new Set(['vpc-1']) })
    expect(out.nodes.map((n) => n.native_id)).toEqual(['in'])
  })

  it('drops edges whose endpoints were filtered out', () => {
    const out = applyFilters(snap, { ...emptyFilters(), types: new Set(['relational_db']) })
    expect(out.edges).toHaveLength(0)
  })

  it('extractOptions lists sorted unique values', () => {
    const opts = extractOptions(snap)
    expect(opts.accounts).toEqual(['a1', 'a2'])
    expect(opts.regions).toEqual(['eu-west-1', 'us-east-1'])
    expect(opts.providers).toEqual(['aws', 'floci'])
    expect(opts.vpcs).toEqual([])
  })
})
