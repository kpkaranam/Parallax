import dagre from '@dagrejs/dagre'
import type { TwinNode, TwinEdge } from './adapter'

export type LayoutMode = 'layered' | 'grouped'

const NODE_W = 180
const NODE_H = 44

export function layout(nodes: TwinNode[], edges: TwinEdge[], mode: LayoutMode): TwinNode[] {
  return mode === 'grouped' ? grouped(nodes) : layered(nodes, edges)
}

function layered(nodes: TwinNode[], edges: TwinEdge[]): TwinNode[] {
  const g = new dagre.graphlib.Graph()
  g.setGraph({ rankdir: 'TB', nodesep: 40, ranksep: 70, marginx: 20, marginy: 20 })
  g.setDefaultEdgeLabel(() => ({}))
  for (const n of nodes) g.setNode(n.id, { width: NODE_W, height: NODE_H })
  for (const e of edges) if (g.hasNode(e.source) && g.hasNode(e.target)) g.setEdge(e.source, e.target)
  dagre.layout(g)
  return nodes.map((n) => {
    const p = g.node(n.id)
    return { ...n, position: { x: p.x - NODE_W / 2, y: p.y - NODE_H / 2 } }
  })
}

function grouped(nodes: TwinNode[]): TwinNode[] {
  const accounts = [...new Set(nodes.map((n) => n.data.raw.account_id))].sort()
  const bandWidth = 320
  const rowH = NODE_H + 28
  // One vertical column of resources per account band.
  return nodes.map((n) => {
    const band = accounts.indexOf(n.data.raw.account_id)
    const within = nodes.filter((m) => m.data.raw.account_id === n.data.raw.account_id)
    const row = within.findIndex((m) => m.id === n.id)
    return { ...n, position: { x: band * bandWidth, y: 60 + row * rowH } }
  })
}
