import type { ReactNode } from 'react'

export type View = 'twin' | 'simulate' | 'sandbox' | 'snapshots'

const TABS: { id: View; label: string; enabled: boolean }[] = [
  { id: 'twin', label: 'Twin Map', enabled: true },
  { id: 'simulate', label: 'Simulate', enabled: true },
  { id: 'sandbox', label: 'Sandbox', enabled: true },
  { id: 'snapshots', label: 'Snapshots', enabled: true },
]

interface Props {
  view: View
  onView: (v: View) => void
  onDiscover: () => void
  picker?: ReactNode
  rail?: ReactNode
  drawer?: ReactNode
  children: ReactNode
}

export function AppShell({ view, onView, onDiscover, picker, rail, drawer, children }: Props) {
  return (
    <div style={{ display: 'flex', flexDirection: 'column', height: '100%' }}>
      <header style={{ display: 'flex', alignItems: 'center', gap: 14, padding: '8px 12px', background: 'var(--panel)', borderBottom: '1px solid var(--border)' }}>
        <span style={{ color: 'var(--accent)', fontWeight: 700 }}>◆ Parallax</span>
        <div role="tablist" style={{ display: 'flex', gap: 12 }}>
          {TABS.map((t) => (
            <button
              key={t.id} role="tab" aria-selected={view === t.id} disabled={!t.enabled}
              onClick={() => t.enabled && onView(t.id)}
              style={{
                background: 'none', border: 'none', cursor: t.enabled ? 'pointer' : 'default',
                color: view === t.id ? 'var(--text)' : 'var(--muted)',
                borderBottom: view === t.id ? '2px solid var(--accent)' : '2px solid transparent',
                paddingBottom: 3, fontSize: 13, opacity: t.enabled ? 1 : 0.5,
              }}
            >
              {t.label}
            </button>
          ))}
        </div>
        {/* Snapshot picker (view-as-of-T); when absent, a spacer keeps Discover right-aligned. */}
        {picker ?? <span style={{ marginLeft: 'auto' }} />}
        <button onClick={onDiscover} style={{ background: 'var(--bg)', border: '1px solid var(--border)', color: 'var(--cat-compute)', borderRadius: 4, padding: '4px 10px', fontSize: 12, cursor: 'pointer' }}>
          ▶ Discover
        </button>
      </header>
      <div style={{ display: 'flex', flex: 1, minHeight: 0 }}>
        {rail}
        <main style={{ flex: 1, display: 'flex', minWidth: 0 }}>{children}</main>
        {drawer}
      </div>
    </div>
  )
}
