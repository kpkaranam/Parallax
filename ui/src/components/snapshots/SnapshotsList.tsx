import type { SnapshotSummary } from '../../model/types'
import { snapshotDeltas } from '../../graph/snapshots'

interface Props { snapshots: SnapshotSummary[]; activeId?: string }

function fmtTime(iso: string): string {
  return iso ? iso.slice(0, 16).replace('T', ' ') : '—'
}

export function SnapshotsList({ snapshots, activeId }: Props) {
  if (snapshots.length === 0) return <div style={{ color: 'var(--muted)', fontSize: 12 }}>No snapshots yet.</div>
  // `snapshots` arrives newest-first from /api/snapshots; deltas are vs the older row.
  const rows = snapshotDeltas(snapshots)
  return (
    <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: 12 }}>
      <thead>
        <tr style={{ color: 'var(--muted)', textAlign: 'left' }}>
          <th style={th}>Snapshot</th><th style={th}>Discovered</th><th style={th}>Resources</th><th style={th}>Active</th><th style={th}>Δ</th>
        </tr>
      </thead>
      <tbody>
        {rows.map((s) => (
          <tr key={s.snapshot_id} style={{ borderTop: '1px solid var(--border)' }}>
            <td style={td}>
              {s.snapshot_id}
              {s.snapshot_id === activeId && <span style={{ marginLeft: 6, fontSize: 9, background: 'var(--bg)', borderRadius: 3, padding: '0 4px', color: 'var(--cat-compute)' }}>active</span>}
            </td>
            <td style={{ ...td, color: 'var(--muted)' }}>{fmtTime(s.discovered_at)}</td>
            <td style={td}>{s.resources}</td>
            <td style={td}>{s.active}</td>
            <td style={{ ...td, color: s.delta > 0 ? 'var(--cat-compute)' : s.delta < 0 ? 'var(--sev-down)' : 'var(--muted)' }}>
              {s.delta > 0 ? `+${s.delta}` : s.delta}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}

const th: React.CSSProperties = { padding: '4px 6px', fontWeight: 500 }
const td: React.CSSProperties = { padding: '4px 6px' }
