import type { GraphSnapshot } from '../../model/types'
import { staleSplit } from '../../graph/snapshots'

interface Props { graph: GraphSnapshot; onHighlightStale: () => void }

export function StaleBreakdown({ graph, onHighlightStale }: Props) {
  const { active, stale } = staleSplit(graph)
  return (
    <div style={{ background: 'var(--panel)', border: '1px solid var(--border)', borderRadius: 6, padding: 12, marginBottom: 14 }}>
      <div style={{ fontSize: 12 }}>
        Current snapshot: <span style={{ color: 'var(--cat-compute)' }}>{active} active</span>, <span style={{ color: 'var(--sev-down)' }}>{stale} stale</span>.
      </div>
      <button onClick={onHighlightStale} disabled={stale === 0} style={{ marginTop: 8, background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '5px 10px', fontSize: 12, cursor: stale === 0 ? 'default' : 'pointer' }}>
        Highlight stale on the map
      </button>
    </div>
  )
}
