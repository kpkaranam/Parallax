import type { Edge as RFEdge, Node as RFNode } from '@xyflow/react'
import type { CanonicalResource, GraphSnapshot } from '../model/types'
import { categoryOf, tintOf, type Category } from './categories'
import { iconFor } from './icons'

export interface TwinNodeData extends Record<string, unknown> {
  label: string
  canonicalType: CanonicalResource['canonical_type']
  category: Category
  tint: string
  iconUrl: string
  provider: string
  raw: CanonicalResource
  severity?: import('../model/types').Severity
  dimmed?: boolean
  diffStatus?: import('../model/types').DiffStatus
}

export type TwinNode = RFNode<TwinNodeData, 'twin'>
export type TwinEdge = RFEdge<{ edgeType: string }>

export function toFlow(snap: GraphSnapshot): { nodes: TwinNode[]; edges: TwinEdge[] } {
  const ids = new Set(snap.nodes.map((n) => n.native_id))
  const nodes: TwinNode[] = snap.nodes.map((r) => ({
    id: r.native_id,
    type: 'twin',
    position: { x: 0, y: 0 }, // positions assigned by layout (Task 4)
    data: {
      label: r.name,
      canonicalType: r.canonical_type,
      category: categoryOf(r.canonical_type),
      tint: tintOf(r.canonical_type),
      iconUrl: iconFor(r.canonical_type, r.provider),
      provider: r.provider,
      raw: r,
    },
  }))
  const edges: TwinEdge[] = snap.edges
    .filter((e) => ids.has(e.from_native_id) && ids.has(e.to_native_id))
    .map((e) => ({
      id: `${e.from_native_id}->${e.to_native_id}:${e.edge_type}`,
      source: e.from_native_id,
      target: e.to_native_id,
      data: { edgeType: e.edge_type },
    }))
  return { nodes, edges }
}
