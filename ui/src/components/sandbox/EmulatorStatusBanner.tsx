import { useEmulatorStatus } from '../../hooks/useSandbox'

export function EmulatorStatusBanner() {
  const { data, isLoading, isError } = useEmulatorStatus()
  if (isLoading) return <div style={wrap}>Checking emulator…</div>
  if (isError || !data) return <div style={wrap}>Couldn’t reach the Parallax API for emulator status. Is the backend running?</div>
  return (
    <div style={wrap}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
        <span style={{ width: 9, height: 9, borderRadius: 9, background: data.reachable ? 'var(--cat-compute)' : 'var(--sev-down)' }} />
        <strong>{data.reachable ? 'Emulator reachable' : 'Emulator not reachable'}</strong>
        <span style={{ color: 'var(--muted)', fontSize: 12 }}>{data.endpoint}</span>
      </div>
      {!data.reachable && (
        <div style={{ fontSize: 12, color: 'var(--muted)', marginTop: 4 }}>
          Start it with <code>docker compose --profile sandbox up</code>.
        </div>
      )}
      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, marginTop: 8 }}>
        {Object.entries(data.support).map(([type, level]) => (
          <span key={type} title={type} style={{ fontSize: 10, padding: '1px 6px', borderRadius: 10, border: '1px solid var(--border)', color: level === 'full' ? 'var(--cat-compute)' : level === 'approximate' ? 'var(--cat-data)' : 'var(--muted)' }}>
            {type}: {level}
          </span>
        ))}
      </div>
    </div>
  )
}

const wrap: React.CSSProperties = { background: 'var(--panel)', border: '1px solid var(--border)', borderRadius: 6, padding: 12, marginBottom: 14 }
