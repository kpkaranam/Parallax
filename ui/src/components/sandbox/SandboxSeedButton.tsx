import { useSandboxSeed } from '../../hooks/useSandbox'

export function SandboxSeedButton() {
  const { seed, report, isPending, error } = useSandboxSeed()
  return (
    <div style={{ background: 'var(--panel)', border: '1px solid var(--border)', borderRadius: 6, padding: 12, marginBottom: 14 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
        <button onClick={() => seed()} disabled={isPending} style={{ background: 'var(--accent)', color: '#0b0e14', border: 'none', borderRadius: 4, padding: '6px 12px', fontWeight: 600, cursor: 'pointer' }}>
          {isPending ? 'Seeding…' : 'Seed sample sandbox'}
        </button>
        <span style={{ fontSize: 12, color: 'var(--muted)' }}>Provision a sample topology onto the emulator and discover it.</span>
      </div>
      {error && <div style={{ marginTop: 8, fontSize: 12, color: 'var(--sev-down)' }}>Seed failed: {error.message}</div>}
      {report && (
        <div style={{ marginTop: 8, fontSize: 12, color: 'var(--muted)' }}>
          Seeded: {report.materialization.counts.mapped} mapped, {report.materialization.counts.approximated} approximated, {report.materialization.counts.stubbed} stubbed; {report.stub_nodes_inserted} stub nodes inserted.
        </div>
      )}
    </div>
  )
}
