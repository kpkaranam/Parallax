import { useState } from 'react'
import { useMaterialize } from '../../hooks/useSandbox'
import type { MaterializationReport } from '../../model/types'

type Step = 'scope' | 'plan' | 'applied'

export function MaterializeWizard() {
  const { materialize, isPending, reset } = useMaterialize()
  const [step, setStep] = useState<Step>('scope')
  const [accounts, setAccounts] = useState('')
  const [plan, setPlan] = useState<MaterializationReport | null>(null)
  const [applied, setApplied] = useState<MaterializationReport | null>(null)
  const [err, setErr] = useState<string | null>(null)

  const accountIds = accounts.split(',').map((s) => s.trim()).filter(Boolean)

  const runDryRun = async () => {
    setErr(null)
    try {
      const r = await materialize({ dry_run: true, account_ids: accountIds.length ? accountIds : undefined })
      setPlan(r); setStep('plan')
    } catch (e) { setErr(e instanceof Error ? e.message : 'materialize failed') }
  }
  const apply = async () => {
    setErr(null)
    try {
      const r = await materialize({ dry_run: false, account_ids: accountIds.length ? accountIds : undefined })
      setApplied(r); setStep('applied')
    } catch (e) { setErr(e instanceof Error ? e.message : 'materialize failed') }
  }

  return (
    <div style={{ background: 'var(--panel)', border: '1px solid var(--border)', borderRadius: 6, padding: 14 }}>
      <div style={{ display: 'flex', gap: 10, marginBottom: 12, fontSize: 12 }}>
        {(['scope', 'plan', 'applied'] as Step[]).map((s, i) => (
          <span key={s} style={{ color: step === s ? 'var(--accent)' : 'var(--muted)' }}>{i + 1}. {s}</span>
        ))}
      </div>
      {err && <div style={{ color: 'var(--sev-down)', fontSize: 12, marginBottom: 8 }}>{err}</div>}

      {step === 'scope' && (
        <div>
          <label style={{ fontSize: 12, color: 'var(--muted)' }}>Account ids (comma-separated, blank = whole graph)</label>
          <input aria-label="account ids" value={accounts} onChange={(e) => setAccounts(e.target.value)} style={inputStyle} />
          <button onClick={runDryRun} disabled={isPending} style={primary}>{isPending ? 'Planning…' : 'Dry run →'}</button>
        </div>
      )}

      {step === 'plan' && plan && (
        <div>
          <div style={{ fontSize: 12, marginBottom: 8 }}>
            Plan: <b>{plan.counts.mapped}</b> mapped, <b>{plan.counts.approximated}</b> approximated, <b>{plan.counts.stubbed}</b> stubbed.
          </div>
          <div style={{ maxHeight: 160, overflowY: 'auto', fontSize: 11, marginBottom: 8 }}>
            {plan.outcomes.map((o) => (
              <div key={o.native_id} style={{ display: 'flex', gap: 6, padding: '2px 0', color: 'var(--muted)' }}>
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{o.native_id}</span>
                <span style={{ marginLeft: 'auto' }}>{o.disposition}</span>
              </div>
            ))}
          </div>
          <button onClick={apply} disabled={isPending} style={primary}>{isPending ? 'Provisioning…' : 'Apply onto emulator →'}</button>
          <button onClick={() => setStep('scope')} style={secondary}>← Back</button>
        </div>
      )}

      {step === 'applied' && applied && (
        <div>
          <div style={{ fontSize: 12, marginBottom: 8 }}>Done. Outcomes:</div>
          <div style={{ maxHeight: 200, overflowY: 'auto', fontSize: 11 }}>
            {applied.outcomes.map((o) => (
              <div key={o.native_id} style={{ display: 'flex', gap: 6, padding: '2px 0' }}>
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{o.native_id}</span>
                <span style={{ marginLeft: 'auto', color: o.status === 'failed' ? 'var(--sev-down)' : o.status === 'created' ? 'var(--cat-compute)' : 'var(--muted)' }}>{o.status}</span>
              </div>
            ))}
          </div>
          <button onClick={() => { setStep('scope'); setPlan(null); setApplied(null); setErr(null); reset() }} style={secondary}>Start over</button>
        </div>
      )}
    </div>
  )
}

const inputStyle: React.CSSProperties = { width: '100%', margin: '4px 0 10px', background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '5px 7px' }
const primary: React.CSSProperties = { background: 'var(--accent)', color: '#0b0e14', border: 'none', borderRadius: 4, padding: '6px 12px', fontWeight: 600, cursor: 'pointer', marginRight: 8 }
const secondary: React.CSSProperties = { background: 'var(--bg)', color: 'var(--muted)', border: '1px solid var(--border)', borderRadius: 4, padding: '6px 12px', cursor: 'pointer' }
