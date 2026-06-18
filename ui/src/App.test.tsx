import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from './api/client'
import { App } from './App'

function wrap() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return ({ children }: { children: React.ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

describe('App', () => {
  it('shows the four view tabs with only Twin Map active', async () => {
    vi.spyOn(api, 'getGraph').mockResolvedValue({ nodes: [], edges: [], org_nodes: [], account_edges: [] })
    render(<App />, { wrapper: wrap() })
    expect(screen.getByRole('tab', { name: /twin map/i })).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('tab', { name: /simulate/i })).toBeInTheDocument()
  })

  it('renders an empty state when the graph has no nodes', async () => {
    vi.spyOn(api, 'getGraph').mockResolvedValue({ nodes: [], edges: [], org_nodes: [], account_edges: [] })
    render(<App />, { wrapper: wrap() })
    await waitFor(() => expect(screen.getByText(/run a discovery/i)).toBeInTheDocument())
  })

  it('shows an error banner when the backend is unavailable', async () => {
    vi.spyOn(api, 'getGraph').mockRejectedValue(new api.ApiError(503, 'graph backend unavailable'))
    render(<App />, { wrapper: wrap() })
    await waitFor(() => expect(screen.getByText(/backend unavailable/i)).toBeInTheDocument())
  })

  it('opens the discover dialog from the top bar', async () => {
    vi.spyOn(api, 'getGraph').mockResolvedValue({ nodes: [], edges: [], org_nodes: [], account_edges: [] })
    render(<App />, { wrapper: wrap() })
    await userEvent.click(screen.getByRole('button', { name: /discover/i }))
    expect(screen.getByText(/discover an account/i)).toBeInTheDocument()
  })
})
