import { describe, it, expect } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { TwinMap } from './TwinMap'
import type { GraphSnapshot } from '../model/types'

// React Flow needs layout measurement; jsdom lacks it. Smoke-render only.
const snap: GraphSnapshot = {
  nodes: [
    { canonical_type: 'relational_db', provider: 'aws', native_id: 'db', account_id: 'a',
      region: 'us-east-1', name: 'orders', properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' },
  ],
  edges: [], org_nodes: [], account_edges: [],
}

describe('TwinMap', () => {
  it('renders the canvas and a layout toggle', () => {
    render(<TwinMap snapshot={snap} onSelect={() => {}} />)
    expect(screen.getByRole('button', { name: /layout/i })).toBeInTheDocument()
  })

  it('toggles layout mode without crashing', async () => {
    render(<TwinMap snapshot={snap} onSelect={() => {}} />)
    await userEvent.click(screen.getByRole('button', { name: /layout/i }))
    expect(screen.getByRole('button', { name: /layout/i })).toBeInTheDocument()
  })
})
