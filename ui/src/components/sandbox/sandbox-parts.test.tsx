import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../../api/client'
import { EmulatorStatusBanner } from './EmulatorStatusBanner'
import { SandboxSeedButton } from './SandboxSeedButton'

function wrap(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })
  return <QueryClientProvider client={qc}>{ui}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

describe('EmulatorStatusBanner', () => {
  it('shows unreachable with the start hint', async () => {
    vi.spyOn(api, 'getEmulatorStatus').mockResolvedValue({ endpoint: 'http://localhost:4566', reachable: false, support: { object_storage: 'full' } })
    render(wrap(<EmulatorStatusBanner />))
    await waitFor(() => expect(screen.getByText(/not reachable/i)).toBeInTheDocument())
    expect(screen.getByText(/--profile sandbox/)).toBeInTheDocument()
  })
})

describe('SandboxSeedButton', () => {
  it('seeds and reports the result', async () => {
    vi.spyOn(api, 'postSandboxSeed').mockResolvedValue({
      materialization: { dry_run: false, endpoint: 'http://x', counts: { mapped: 7, approximated: 1, stubbed: 2 }, outcomes: [] },
      stub_nodes_inserted: 2, discovered: true,
    })
    render(wrap(<SandboxSeedButton />))
    await userEvent.click(screen.getByRole('button', { name: /seed sample/i }))
    await waitFor(() => expect(screen.getByText(/2 stub nodes inserted/i)).toBeInTheDocument())
  })
})
