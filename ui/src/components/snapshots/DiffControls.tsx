import type { SnapshotSummary } from '../../model/types'

interface Props {
  snapshots: SnapshotSummary[]
  from: string
  to: string
  onChange: (from: string, to: string) => void
}

export function DiffControls({ snapshots, from, to, onChange }: Props) {
  if (snapshots.length < 2) {
    return <div style={{ fontSize: 12, color: 'var(--muted)', marginBottom: 10 }}>Two or more snapshots are needed to diff.</div>
  }
  const opt = (s: SnapshotSummary) => <option key={s.snapshot_id} value={s.snapshot_id}>{(s.discovered_at || s.snapshot_id).slice(0, 16).replace('T', ' ')}</option>
  const sel: React.CSSProperties = { background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '3px 6px', fontSize: 12 }
  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12, fontSize: 12 }}>
      <span style={{ color: 'var(--muted)' }}>Diff from</span>
      <select aria-label="diff from" value={from} onChange={(e) => onChange(e.target.value, to)} style={sel}>{snapshots.map(opt)}</select>
      <span style={{ color: 'var(--muted)' }}>to</span>
      <select aria-label="diff to" value={to} onChange={(e) => onChange(from, e.target.value)} style={sel}>{snapshots.map(opt)}</select>
    </div>
  )
}
