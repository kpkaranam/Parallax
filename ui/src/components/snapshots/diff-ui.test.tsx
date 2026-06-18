import { describe, it, expect, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { DiffControls } from './DiffControls'
import { DiffList } from './DiffList'
import type { CanonicalResource, SnapshotDiff } from '../../model/types'

const snaps = [
  { snapshot_id: 's2', resources: 5, active: 5, discovered_at: '2026-06-14T00:00:00Z' },
  { snapshot_id: 's1', resources: 3, active: 3, discovered_at: '2026-06-10T00:00:00Z' },
]
function res(id: string, props: Record<string, unknown>): CanonicalResource {
  return { canonical_type: 'relational_db', provider: 'aws', native_id: id, account_id: 'a', region: 'r', name: id, properties: props, snapshot_id: 's', state: 'active', discovered_at: 't' }
}
const diff: SnapshotDiff = {
  from: { snapshot_id: 's1', discovered_at: 't1', provenance: { covered_account_ids: [], skipped_account_ids: [] } },
  to: { snapshot_id: 's2', discovered_at: 't2', provenance: { covered_account_ids: [], skipped_account_ids: [] } },
  added: [res('new-bucket', {})], removed: [res('old-db', {})],
  changed: [{ native_id: 'orders', from: res('orders', { engine: 'postgres' }), to: res('orders', { engine: 'mysql' }) }],
  edges: { added: [], removed: [] },
}

describe('DiffControls', () => {
  it('changing the from selector emits the new pair', async () => {
    const onChange = vi.fn()
    render(<DiffControls snapshots={snaps} from="s1" to="s2" onChange={onChange} />)
    await userEvent.selectOptions(screen.getByLabelText('diff from'), 's2')
    expect(onChange).toHaveBeenCalledWith('s2', 's2')
  })
  it('shows a hint with fewer than two snapshots', () => {
    render(<DiffControls snapshots={[snaps[0]]} from="" to="" onChange={() => {}} />)
    expect(screen.getByText(/two or more snapshots/i)).toBeInTheDocument()
  })
})

describe('DiffList', () => {
  it('groups added/removed/changed and expands property deltas', async () => {
    render(<DiffList diff={diff} onViewOnMap={() => {}} />)
    expect(screen.getByText(/Added \(1\)/)).toBeInTheDocument()
    expect(screen.getByText('new-bucket')).toBeInTheDocument()
    expect(screen.getByText('old-db')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: /orders/ }))
    expect(screen.getByText(/engine:/)).toBeInTheDocument()
    expect(screen.getByText('"postgres"')).toBeInTheDocument()
    expect(screen.getByText('"mysql"')).toBeInTheDocument()
  })
  it('fires onViewOnMap', async () => {
    const onView = vi.fn()
    render(<DiffList diff={diff} onViewOnMap={onView} />)
    await userEvent.click(screen.getByRole('button', { name: /view on map/i }))
    expect(onView).toHaveBeenCalled()
  })
  it('shows no-changes for an empty diff', () => {
    const empty = { ...diff, added: [], removed: [], changed: [], edges: { added: [], removed: [] } }
    render(<DiffList diff={empty} onViewOnMap={() => {}} />)
    expect(screen.getByText(/no changes/i)).toBeInTheDocument()
  })
})
