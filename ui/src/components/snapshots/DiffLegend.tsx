export function DiffLegend() {
  const item = (label: string, color: string) => (
    <span style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
      <span style={{ width: 9, height: 9, borderRadius: 2, background: color }} />{label}
    </span>
  )
  return (
    <div style={{ display: 'flex', gap: 12, fontSize: 11, color: 'var(--muted)' }}>
      {item('added', 'var(--cat-compute)')}
      {item('removed', 'var(--sev-down)')}
      {item('changed', 'var(--cat-data)')}
    </div>
  )
}
