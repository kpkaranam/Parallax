import { useEffect, useState } from 'react'
import type { SimulationInput } from '../../model/types'

interface Props {
  nodeHint?: string // prefill native_id when a node was clicked on the map
  isPending: boolean
  onRun: (input: SimulationInput) => void
  onClear: () => void
  hasResult: boolean
}

type Kind = SimulationInput['kind']

export function SimulatePanel({ nodeHint, isPending, onRun, onClear, hasResult }: Props) {
  const [kind, setKind] = useState<Kind>('node')
  const [value, setValue] = useState('')
  // Clicking a node on the map prefills the value; the field stays editable.
  useEffect(() => { if (nodeHint) setValue(nodeHint) }, [nodeHint])

  const run = () => {
    const v = value.trim()
    if (!v) return
    const input: SimulationInput =
      kind === 'node' ? { kind, native_id: v }
      : kind === 'availability_zone' ? { kind, az: v }
      : kind === 'region' ? { kind, region: v }
      : { kind: 'account', account_id: v }
    onRun(input)
  }

  return (
    <aside style={{ width: 220, background: 'var(--rail)', borderRight: '1px solid var(--border)', padding: 12 }}>
      <div style={{ fontSize: 12, color: 'var(--muted)', marginBottom: 10 }}>SIMULATE OUTAGE</div>
      <label style={{ fontSize: 11, color: 'var(--muted)' }}>Scope</label>
      <select aria-label="scope kind" value={kind} onChange={(e) => setKind(e.target.value as Kind)} style={selStyle}>
        <option value="node">node</option>
        <option value="availability_zone">availability zone</option>
        <option value="region">region</option>
        <option value="account">account</option>
      </select>
      <input
        aria-label="scope value"
        placeholder={kind === 'node' ? 'native_id (or click a node)' : kind}
        value={value}
        onChange={(e) => setValue(e.target.value)}
        style={inputStyle}
      />
      <button onClick={run} disabled={isPending || !value.trim()} style={runStyle}>
        {isPending ? 'Running…' : '▶ Run'}
      </button>
      {hasResult && (
        <button onClick={onClear} style={clearStyle}>← Back to map</button>
      )}
    </aside>
  )
}

const selStyle: React.CSSProperties = { width: '100%', margin: '4px 0 8px', background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '5px' }
const inputStyle: React.CSSProperties = { width: '100%', marginBottom: 8, background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '5px 7px' }
const runStyle: React.CSSProperties = { width: '100%', background: 'var(--sev-down)', color: '#0b0e14', border: 'none', borderRadius: 4, padding: '7px', fontWeight: 600, cursor: 'pointer' }
const clearStyle: React.CSSProperties = { width: '100%', marginTop: 8, background: 'var(--bg)', color: 'var(--muted)', border: '1px solid var(--border)', borderRadius: 4, padding: '6px', cursor: 'pointer' }
