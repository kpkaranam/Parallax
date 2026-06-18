import { describe, it, expect } from 'vitest'
import { render } from '@testing-library/react'
import { ReactFlowProvider } from '@xyflow/react'
import { TwinMapNode } from './TwinMapNode'
import type { TwinNode } from '../graph/adapter'

function renderNode(over: Partial<TwinNode['data']>) {
  const data: TwinNode['data'] = {
    label: 'x', canonicalType: 'object_storage', category: 'data', tint: 'var(--cat-data)',
    iconUrl: 'i', provider: 'aws',
    raw: { canonical_type: 'object_storage', provider: 'aws', native_id: 'x', account_id: 'a', region: 'r', name: 'x', properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' },
    ...over,
  }
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  return render(<ReactFlowProvider><TwinMapNode {...({ data } as any)} /></ReactFlowProvider>)
}

describe('TwinMapNode diff overlay', () => {
  it('colors added green, removed red, changed amber', () => {
    expect((renderNode({ diffStatus: 'added' }).container.firstElementChild as HTMLElement).style.borderLeft).toContain('var(--cat-compute)')
    expect((renderNode({ diffStatus: 'removed' }).container.firstElementChild as HTMLElement).style.borderLeft).toContain('var(--sev-down)')
    expect((renderNode({ diffStatus: 'changed' }).container.firstElementChild as HTMLElement).style.borderLeft).toContain('var(--cat-data)')
  })
  it('diff status takes precedence over severity', () => {
    const div = renderNode({ diffStatus: 'added', severity: 'down' }).container.firstElementChild as HTMLElement
    expect(div.style.borderLeft).toContain('var(--cat-compute)')
  })
})
