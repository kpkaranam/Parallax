import { describe, it, expect, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { NodeDetailPanel } from './NodeDetailPanel'
import type { CanonicalResource } from '../model/types'

const res: CanonicalResource = {
  canonical_type: 'relational_db', provider: 'aws', native_id: 'db', account_id: 'a1',
  region: 'us-east-1', name: 'orders', properties: { engine: 'postgres' }, snapshot_id: 's',
  state: 'active', discovered_at: 't',
}

describe('NodeDetailPanel', () => {
  it('renders nothing when no resource is selected', () => {
    const { container } = render(<NodeDetailPanel resource={null} onClose={() => {}} />)
    expect(container).toBeEmptyDOMElement()
  })

  it('shows resource identity and properties', () => {
    render(<NodeDetailPanel resource={res} onClose={() => {}} />)
    expect(screen.getByText('orders')).toBeInTheDocument()
    expect(screen.getByText('relational_db')).toBeInTheDocument()
    expect(screen.getByText(/postgres/)).toBeInTheDocument()
  })

  it('calls onClose when the close button is clicked', async () => {
    const onClose = vi.fn()
    render(<NodeDetailPanel resource={res} onClose={onClose} />)
    await userEvent.click(screen.getByRole('button', { name: /close/i }))
    expect(onClose).toHaveBeenCalled()
  })
})
