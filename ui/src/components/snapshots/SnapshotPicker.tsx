import type { SnapshotSummary } from '../../model/types'

interface Props {
  snapshots: SnapshotSummary[]
  value: string | null // null = Latest (live graph)
  onChange: (id: string | null) => void
}

function label(s: SnapshotSummary): string {
  const t = s.discovered_at ? s.discovered_at.slice(0, 16).replace('T', ' ') : s.snapshot_id
  return `${t} · ${s.resources}`
}

export function SnapshotPicker({ snapshots, value, onChange }: Props) {
  return (
    <select
      aria-label="snapshot"
      value={value ?? ''}
      onChange={(e) => onChange(e.target.value === '' ? null : e.target.value)}
      style={{ marginLeft: 'auto', background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '3px 6px', fontSize: 12 }}
    >
      <option value="">Latest snapshot</option>
      {snapshots.map((s) => (
        <option key={s.snapshot_id} value={s.snapshot_id}>{label(s)}</option>
      ))}
    </select>
  )
}
