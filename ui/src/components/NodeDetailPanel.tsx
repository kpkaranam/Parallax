import type { CanonicalResource } from '../model/types'
import { displayNameOf, descriptionOf } from '../graph/categories'

interface Props {
  resource: CanonicalResource | null
  onClose: () => void
}

export function NodeDetailPanel({ resource, onClose }: Props) {
  if (!resource) return null
  const row = (label: string, value: string) => (
    <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 12, padding: '3px 0' }}>
      <span style={{ color: 'var(--muted)' }}>{label}</span><span>{value}</span>
    </div>
  )
  return (
    <aside style={{ width: 300, background: 'var(--panel)', borderLeft: '1px solid var(--border)', padding: 14, overflowY: 'auto' }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 10 }}>
        <strong>{resource.name}</strong>
        <button aria-label="close" onClick={onClose} style={{ background: 'none', border: 'none', color: 'var(--muted)', cursor: 'pointer', fontSize: 16 }}>×</button>
      </div>
      {row('Type', displayNameOf(resource.canonical_type))}
      {row('Provider', resource.provider)}
      {row('Account', resource.account_id)}
      {row('Region', resource.region)}
      {row('State', resource.state)}
      {descriptionOf(resource.canonical_type) && (
        <div style={{ marginTop: 8, fontSize: 12, color: 'var(--muted)' }}>
          {descriptionOf(resource.canonical_type)}
        </div>
      )}
      <div style={{ marginTop: 12, fontSize: 11, color: 'var(--muted)' }}>PROPERTIES</div>
      <pre style={{ fontSize: 11, whiteSpace: 'pre-wrap', wordBreak: 'break-word', background: 'var(--bg)', padding: 8, borderRadius: 4 }}>
        {JSON.stringify(resource.properties, null, 2)}
      </pre>
    </aside>
  )
}
