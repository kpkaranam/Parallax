import type { SnapshotDiff } from '../../model/types'
import { ChangedRow } from './ChangedRow'

interface Props { diff: SnapshotDiff; onViewOnMap: () => void }

export function DiffList({ diff, onViewOnMap }: Props) {
  const empty = diff.added.length === 0 && diff.removed.length === 0 && diff.changed.length === 0
    && diff.edges.added.length === 0 && diff.edges.removed.length === 0
  if (empty) return <div style={{ fontSize: 12, color: 'var(--muted)' }}>No changes between these snapshots.</div>

  const group = (title: string, color: string, ids: { native_id: string; canonical_type: string }[]) => (
    <div style={{ marginBottom: 12 }}>
      <div style={{ fontSize: 12, color, marginBottom: 4 }}>{title} ({ids.length})</div>
      {ids.map((r) => (
        <div key={r.native_id} style={{ fontSize: 12, padding: '2px 0', borderBottom: '1px solid var(--border)', display: 'flex', gap: 6 }}>
          {r.native_id}<span style={{ color: 'var(--muted)', fontSize: 10 }}>{r.canonical_type}</span>
        </div>
      ))}
    </div>
  )

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 10 }}>
        <span style={{ fontSize: 12, color: 'var(--muted)' }}>
          +{diff.edges.added.length} / −{diff.edges.removed.length} edges
        </span>
        <button onClick={onViewOnMap} style={{ background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '4px 10px', fontSize: 12, cursor: 'pointer' }}>
          View on map
        </button>
      </div>
      {group('Added', 'var(--cat-compute)', diff.added)}
      {group('Removed', 'var(--sev-down)', diff.removed)}
      <div style={{ marginBottom: 12 }}>
        <div style={{ fontSize: 12, color: 'var(--cat-data)', marginBottom: 4 }}>Changed ({diff.changed.length})</div>
        {diff.changed.map((c) => <ChangedRow key={c.native_id} item={c} />)}
      </div>
    </div>
  )
}
