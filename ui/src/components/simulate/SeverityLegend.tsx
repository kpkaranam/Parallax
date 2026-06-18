import type { Severity } from '../../model/types'
import { severityColor, severityLabel } from '../../graph/severity'

const ORDER: Severity[] = ['down', 'degraded', 'at_risk']

export function SeverityLegend() {
  return (
    <div style={{ display: 'flex', gap: 12, fontSize: 11, color: 'var(--muted)' }}>
      {ORDER.map((s) => (
        <span key={s} style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
          <span style={{ width: 9, height: 9, borderRadius: 2, background: severityColor(s) }} />
          {severityLabel(s)}
        </span>
      ))}
    </div>
  )
}
