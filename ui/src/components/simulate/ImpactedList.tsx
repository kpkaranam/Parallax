import type { SimulationResult } from '../../model/types'
import { severityColor, severityLabel } from '../../graph/severity'

interface Props { result: SimulationResult }

export function ImpactedList({ result }: Props) {
  return (
    <aside style={{ width: 300, background: 'var(--panel)', borderLeft: '1px solid var(--border)', padding: 14, overflowY: 'auto' }}>
      <div style={{ display: 'flex', gap: 12, marginBottom: 12, fontSize: 12 }}>
        <span style={{ color: 'var(--sev-down)' }}>down {result.counts.down}</span>
        <span style={{ color: 'var(--sev-degraded)' }}>degraded {result.counts.degraded}</span>
        <span style={{ color: 'var(--sev-at-risk)' }}>at risk {result.counts.at_risk}</span>
      </div>
      {result.impacted.length === 0 && (
        <div style={{ fontSize: 12, color: 'var(--muted)' }}>No impacted resources (resource not found or isolated).</div>
      )}
      {result.impacted.map((r) => (
        <div key={r.native_id} style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12, padding: '4px 0', borderBottom: '1px solid var(--border)' }}>
          <span style={{ width: 8, height: 8, borderRadius: 2, background: severityColor(r.severity), flexShrink: 0 }} />
          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', minWidth: 0 }}>
            {r.native_id}
            <span style={{ color: 'var(--muted)', fontSize: 10, marginLeft: 6 }}>{r.canonical_type}</span>
          </span>
          {r.is_seed && <span style={{ fontSize: 9, background: 'var(--bg)', borderRadius: 3, padding: '0 4px', color: 'var(--muted)', flexShrink: 0 }}>seed</span>}
          <span style={{ marginLeft: 'auto', color: 'var(--muted)', fontSize: 10, flexShrink: 0 }}>{severityLabel(r.severity)} ·{r.distance}</span>
        </div>
      ))}
    </aside>
  )
}
