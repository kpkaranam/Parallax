import { useMemo, useState } from 'react'
import { ReactFlow, Background, Controls, type NodeMouseHandler } from '@xyflow/react'
import '@xyflow/react/dist/style.css'
import type { CanonicalResource, DiffStatus, GraphSnapshot, Severity } from '../model/types'
import { toFlow, type TwinNode } from '../graph/adapter'
import { layout, type LayoutMode } from '../graph/layout'
import { TwinMapNode } from './TwinMapNode'

const nodeTypes = { twin: TwinMapNode }

interface Props {
  snapshot: GraphSnapshot
  onSelect: (resource: CanonicalResource) => void
  severityById?: Record<string, Severity>
  diffStatusById?: Record<string, DiffStatus>
}

export function TwinMap({ snapshot, onSelect, severityById, diffStatusById }: Props) {
  const [mode, setMode] = useState<LayoutMode>('layered')
  const { nodes, edges } = useMemo(() => {
    const flow = toFlow(snapshot)
    const laid = layout(flow.nodes, flow.edges, mode)
    let overlaid = laid
    if (severityById) {
      overlaid = laid.map((n) => ({ ...n, data: { ...n.data, severity: severityById[n.id], dimmed: !(n.id in severityById) } }))
    } else if (diffStatusById) {
      overlaid = laid.map((n) => ({ ...n, data: { ...n.data, diffStatus: diffStatusById[n.id], dimmed: !(n.id in diffStatusById) } }))
    }
    return { nodes: overlaid, edges: flow.edges }
  }, [snapshot, mode, severityById, diffStatusById])

  const onNodeClick: NodeMouseHandler = (_e, node) => {
    onSelect((node as TwinNode).data.raw)
  }

  return (
    <div style={{ position: 'relative', flex: 1, height: '100%' }}>
      <button
        onClick={() => setMode((m) => (m === 'layered' ? 'grouped' : 'layered'))}
        style={{ position: 'absolute', zIndex: 5, top: 10, left: 10, background: 'var(--panel)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '4px 8px', fontSize: 12, cursor: 'pointer' }}
      >
        Layout: {mode === 'layered' ? 'Layered' : 'Grouped'}
      </button>
      <ReactFlow nodes={nodes} edges={edges} nodeTypes={nodeTypes} onNodeClick={onNodeClick} fitView>
        <Background />
        <Controls />
      </ReactFlow>
    </div>
  )
}
