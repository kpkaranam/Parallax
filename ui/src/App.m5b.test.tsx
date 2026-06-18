import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from './api/client'
import { App } from './App'

function wrap() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })
  return ({ children }: { children: React.ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

describe('App M5b routing', () => {
  it('navigates to Simulate, Sandbox, and Snapshots', async () => {
    vi.spyOn(api, 'getGraph').mockResolvedValue({ nodes: [], edges: [], org_nodes: [], account_edges: [] })
    vi.spyOn(api, 'getEmulatorStatus').mockResolvedValue({ endpoint: 'http://x', reachable: true, support: {} })
    vi.spyOn(api, 'getSnapshots').mockResolvedValue({ snapshots: [] })
    render(<App />, { wrapper: wrap() })

    await userEvent.click(screen.getByRole('tab', { name: /simulate/i }))
    expect(screen.getByText(/simulate outage/i)).toBeInTheDocument()

    await userEvent.click(screen.getByRole('tab', { name: /sandbox/i }))
    await waitFor(() => expect(screen.getByText(/seed sample sandbox/i)).toBeInTheDocument())

    await userEvent.click(screen.getByRole('tab', { name: /snapshots/i }))
    expect(screen.getByRole('heading', { name: /snapshots/i })).toBeInTheDocument()
  })
})
