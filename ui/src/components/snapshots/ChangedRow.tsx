import { useState } from 'react'
import type { ChangedResource } from '../../model/types'
import { propertyDeltas } from '../../graph/diff'

export function ChangedRow({ item }: { item: ChangedResource }) {
  const [open, setOpen] = useState(false)
  const deltas = propertyDeltas(
    item.from.properties as Record<string, unknown>,
    item.to.properties as Record<string, unknown>,
  )
  return (
    <div style={{ borderBottom: '1px solid var(--border)', padding: '3px 0' }}>
      <button onClick={() => setOpen((o) => !o)} style={{ background: 'none', border: 'none', color: 'var(--text)', cursor: 'pointer', fontSize: 12, padding: 0, display: 'flex', gap: 6, alignItems: 'center' }}>
        <span style={{ color: 'var(--muted)' }}>{open ? '▾' : '▸'}</span>
        {item.native_id}
        <span style={{ color: 'var(--muted)', fontSize: 10 }}>{item.to.canonical_type}</span>
      </button>
      {open && (
        <div style={{ marginLeft: 18, marginTop: 4, fontSize: 11 }}>
          {deltas.length === 0 && <div style={{ color: 'var(--muted)' }}>No property changes (name/region/etc.).</div>}
          {deltas.map((d) => (
            <div key={d.key} style={{ display: 'flex', gap: 6 }}>
              <span style={{ color: 'var(--muted)' }}>{d.key}:</span>
              <span style={{ color: 'var(--sev-down)' }}>{JSON.stringify(d.old)}</span>
              <span style={{ color: 'var(--muted)' }}>→</span>
              <span style={{ color: 'var(--cat-compute)' }}>{JSON.stringify(d.new)}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}
