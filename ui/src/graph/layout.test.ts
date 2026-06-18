import { describe, it, expect } from 'vitest'
import { layout } from './layout'
import type { TwinNode, TwinEdge } from './adapter'

function node(id: string, account = 'a'): TwinNode {
  return {
    id, type: 'twin', position: { x: 0, y: 0 },
    data: {
      label: id, canonicalType: 'virtual_network', category: 'network',
      tint: 'var(--cat-network)', iconUrl: 'x', provider: 'aws',
      raw: { canonical_type: 'virtual_network', provider: 'aws', native_id: id, account_id: account,
        region: 'us-east-1', name: id, properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' },
    },
  }
}

describe('layout', () => {
  const nodes = [node('vpc'), node('subnet')]
  const edges: TwinEdge[] = [{ id: 'e', source: 'vpc', target: 'subnet', data: { edgeType: 'Contains' } }]

  it('layered: assigns finite positions and places parent above child', () => {
    const out = layout(nodes, edges, 'layered')
    const vpc = out.find((n) => n.id === 'vpc')!
    const subnet = out.find((n) => n.id === 'subnet')!
    expect(Number.isFinite(vpc.position.x)).toBe(true)
    expect(vpc.position.y).toBeLessThan(subnet.position.y)
  })

  it('is deterministic (same input → same positions)', () => {
    const a = layout(nodes, edges, 'layered')
    const b = layout(nodes, edges, 'layered')
    expect(a.map((n) => n.position)).toEqual(b.map((n) => n.position))
  })

  it('account-grouped: nodes of different accounts get different x bands', () => {
    const multi = [node('n1', 'acct-1'), node('n2', 'acct-2')]
    const out = layout(multi, [], 'grouped')
    const x1 = out.find((n) => n.id === 'n1')!.position.x
    const x2 = out.find((n) => n.id === 'n2')!.position.x
    expect(x1).not.toEqual(x2)
  })
})
