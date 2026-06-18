import { describe, it, expect, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { SnapshotPicker } from './SnapshotPicker'

const snaps = [
  { snapshot_id: 's2', resources: 5, active: 5, discovered_at: '2026-06-14T00:00:00Z' },
  { snapshot_id: 's1', resources: 3, active: 3, discovered_at: '2026-06-10T00:00:00Z' },
]

describe('SnapshotPicker', () => {
  it('lists Latest plus each snapshot and reports selection', async () => {
    const onChange = vi.fn()
    render(<SnapshotPicker snapshots={snaps} value={null} onChange={onChange} />)
    expect(screen.getByRole('option', { name: /latest snapshot/i })).toBeInTheDocument()
    await userEvent.selectOptions(screen.getByLabelText('snapshot'), 's1')
    expect(onChange).toHaveBeenCalledWith('s1')
  })
  it('selecting Latest reports null', async () => {
    const onChange = vi.fn()
    render(<SnapshotPicker snapshots={snaps} value={'s1'} onChange={onChange} />)
    await userEvent.selectOptions(screen.getByLabelText('snapshot'), 'Latest snapshot')
    expect(onChange).toHaveBeenCalledWith(null)
  })
})
