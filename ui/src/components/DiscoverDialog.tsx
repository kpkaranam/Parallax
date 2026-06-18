import { useState } from 'react'
import { useDiscovery } from '../hooks/useDiscovery'
import type { DiscoverAccepted } from '../model/types'

interface Props { onClose: () => void }

export function DiscoverDialog({ onClose }: Props) {
  const { start, status, isPolling } = useDiscovery()
  const [accountId, setAccountId] = useState('')
  const [name, setName] = useState('')
  const [region, setRegion] = useState('us-east-1')
  const [accepted, setAccepted] = useState<DiscoverAccepted | null>(null)

  const submit = async (e: React.FormEvent) => {
    e.preventDefault()
    const res = await start({
      accounts: [{ account_id: accountId, name: name || accountId, org_path: '/root', credential_strategy: { kind: 'ambient' } }],
      region,
    })
    setAccepted(res)
  }

  return (
    <div style={{ position: 'fixed', inset: 0, background: 'rgba(0,0,0,.5)', display: 'flex', alignItems: 'center', justifyContent: 'center', zIndex: 20 }}>
      <div style={{ width: 360, background: 'var(--panel)', border: '1px solid var(--border)', borderRadius: 8, padding: 18 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', marginBottom: 12 }}>
          <strong>Discover an account</strong>
          <button aria-label="close" onClick={onClose} style={{ background: 'none', border: 'none', color: 'var(--muted)', cursor: 'pointer' }}>×</button>
        </div>
        <form onSubmit={submit} style={{ display: 'grid', gap: 8 }}>
          <label style={{ fontSize: 12 }}>Account ID
            <input value={accountId} onChange={(e) => setAccountId(e.target.value)} aria-label="account id" required style={inputStyle} />
          </label>
          <label style={{ fontSize: 12 }}>Name
            <input value={name} onChange={(e) => setName(e.target.value)} aria-label="name" style={inputStyle} />
          </label>
          <label style={{ fontSize: 12 }}>Region
            <input value={region} onChange={(e) => setRegion(e.target.value)} aria-label="region" style={inputStyle} />
          </label>
          <button type="submit" disabled={isPolling} style={btnStyle}>Discover</button>
        </form>
        {status && (
          <div style={{ marginTop: 12, fontSize: 12, color: 'var(--muted)' }}>
            Status: <span style={{ color: status.state === 'failed' ? '#f7768e' : 'var(--cat-compute)' }}>{status.state}</span>
            {status.error ? ` — ${status.error}` : ''}
          </div>
        )}
        {accepted?.capped && (
          <div style={{ marginTop: 8, fontSize: 11, color: 'var(--cat-data)' }}>
            OSS cap: discovering {accepted.accounts_included} of {accepted.total_discovered} accounts.
            The commercial tier removes this limit.
          </div>
        )}
      </div>
    </div>
  )
}

const inputStyle: React.CSSProperties = { width: '100%', marginTop: 4, background: 'var(--bg)', color: 'var(--text)', border: '1px solid var(--border)', borderRadius: 4, padding: '5px 7px' }
const btnStyle: React.CSSProperties = { marginTop: 6, background: 'var(--accent)', color: '#0b0e14', border: 'none', borderRadius: 4, padding: '7px', fontWeight: 600, cursor: 'pointer' }
