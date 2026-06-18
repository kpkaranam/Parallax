import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../api/client'
import { DiscoverDialog } from './DiscoverDialog'

function wrap(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return <QueryClientProvider client={qc}>{ui}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

describe('DiscoverDialog', () => {
  it('submits a discovery and shows completion', async () => {
    vi.spyOn(api, 'postDiscover').mockResolvedValue({ run_id: 'r1', accounts_included: 1, total_discovered: 2, capped: false })
    vi.spyOn(api, 'getDiscovery').mockResolvedValue({ state: 'completed', report: {} })
    render(wrap(<DiscoverDialog onClose={() => {}} />))
    await userEvent.type(screen.getByLabelText(/account id/i), '111111111111')
    await userEvent.click(screen.getByRole('button', { name: /^discover$/i }))
    await waitFor(() => expect(screen.getByText(/completed/i)).toBeInTheDocument())
  })

  it('surfaces the OSS account cap when capped is true', async () => {
    vi.spyOn(api, 'postDiscover').mockResolvedValue({ run_id: 'r2', accounts_included: 10, total_discovered: 42, capped: true })
    vi.spyOn(api, 'getDiscovery').mockResolvedValue({ state: 'completed', report: {} })
    render(wrap(<DiscoverDialog onClose={() => {}} />))
    await userEvent.type(screen.getByLabelText(/account id/i), '111111111111')
    await userEvent.click(screen.getByRole('button', { name: /^discover$/i }))
    await waitFor(() => expect(screen.getByText(/10 of 42/i)).toBeInTheDocument())
  })
})
