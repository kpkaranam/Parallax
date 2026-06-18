import { describe, it, expect } from 'vitest'
import { render } from '@testing-library/react'
import { ReactFlowProvider } from '@xyflow/react'
import { TwinMapNode } from './TwinMapNode'
import type { TwinNode } from '../graph/adapter'

function nodeProps(over: Partial<TwinNode['data']>): { data: TwinNode['data'] } {
  return {
    data: {
      label: 'orders', canonicalType: 'relational_db', category: 'data', tint: 'var(--cat-data)',
      iconUrl: 'x', provider: 'aws',
      raw: { canonical_type: 'relational_db', provider: 'aws', native_id: 'db', account_id: 'a', region: 'r', name: 'orders', properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' },
      ...over,
    },
  }
}

// TwinMapNode renders React Flow <Handle>s, which need the React Flow store.
function renderNode(over: Partial<TwinNode['data']>) {
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  const node = <TwinMapNode {...(nodeProps(over) as any)} />
  return render(<ReactFlowProvider>{node}</ReactFlowProvider>)
}

describe('TwinMapNode overlay', () => {
  it('uses the severity color for the border when severity is set', () => {
    const { container } = renderNode({ severity: 'down' })
    const div = container.firstElementChild as HTMLElement
    expect(div.style.borderLeft).toContain('var(--sev-down)')
  })

  it('does not dim an impacted (severity-set, not-dimmed) node', () => {
    const { container } = renderNode({ severity: 'down', dimmed: false })
    const div = container.firstElementChild as HTMLElement
    expect(Number(div.style.opacity)).toBe(1)
  })

  it('dims when dimmed is true', () => {
    const { container } = renderNode({ dimmed: true })
    const div = container.firstElementChild as HTMLElement
    expect(Number(div.style.opacity)).toBeLessThan(1)
  })

  it('falls back to category tint when no severity', () => {
    const { container } = renderNode({})
    const div = container.firstElementChild as HTMLElement
    expect(div.style.borderLeft).toContain('var(--cat-data)')
  })
})
