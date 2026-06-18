import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../../api/client'
import { SimulateView } from './SimulateView'
import type { GraphSnapshot } from '../../model/types'

function wrap(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })
  return <QueryClientProvider client={qc}>{ui}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

const snapshot: GraphSnapshot = {
  nodes: [{ canonical_type: 'relational_db', provider: 'aws', native_id: 'db', account_id: 'a', region: 'us-east-1', name: 'orders', properties: {}, snapshot_id: 's', state: 'active', discovered_at: 't' }],
  edges: [], org_nodes: [], account_edges: [],
}

describe('SimulateView', () => {
  it('runs a simulation and shows the impacted list', async () => {
    vi.spyOn(api, 'postSimulate').mockResolvedValue({
      simulation: 'blast_radius', input: { kind: 'node', native_id: 'db' }, seed_count: 1,
      counts: { down: 1, degraded: 0, at_risk: 0 },
      impacted: [{ native_id: 'db', canonical_type: 'relational_db', account_id: 'a', region: 'us-east-1', severity: 'down', distance: 0, is_seed: true }],
    })
    render(wrap(<SimulateView snapshot={snapshot} />))
    await userEvent.type(screen.getByLabelText('scope value'), 'db')
    await userEvent.click(screen.getByRole('button', { name: /run/i }))
    await waitFor(() => expect(screen.getByText(/down 1/)).toBeInTheDocument())
    expect(screen.getByRole('button', { name: /back to map/i })).toBeInTheDocument()
  })
})
