import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../../api/client'
import { MaterializeWizard } from './MaterializeWizard'

function wrap(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })
  return <QueryClientProvider client={qc}>{ui}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

describe('MaterializeWizard', () => {
  it('goes scope → dry-run plan → apply', async () => {
    const spy = vi.spyOn(api, 'postMaterialize')
      .mockResolvedValueOnce({ dry_run: true, endpoint: 'http://x', counts: { mapped: 2, approximated: 0, stubbed: 1 }, outcomes: [{ native_id: 'b', canonical_type: 'object_storage', disposition: 'mapped', status: 'planned' }] })
      .mockResolvedValueOnce({ dry_run: false, endpoint: 'http://x', counts: { mapped: 2, approximated: 0, stubbed: 1 }, outcomes: [{ native_id: 'b', canonical_type: 'object_storage', disposition: 'mapped', status: 'created', emulator_id: 'b' }] })
    render(wrap(<MaterializeWizard />))
    await userEvent.click(screen.getByRole('button', { name: /dry run/i }))
    // reaching the plan step renders the Apply button
    await waitFor(() => expect(screen.getByRole('button', { name: /apply onto emulator/i })).toBeInTheDocument())
    await userEvent.click(screen.getByRole('button', { name: /apply onto emulator/i }))
    await waitFor(() => expect(screen.getByText('created')).toBeInTheDocument())
    expect(spy).toHaveBeenCalledTimes(2)
    expect(spy.mock.calls[1][0]).toMatchObject({ dry_run: false })
  })

  it('surfaces a 502 as an error message', async () => {
    vi.spyOn(api, 'postMaterialize').mockRejectedValue(new api.ApiError(502, 'emulator not reachable'))
    render(wrap(<MaterializeWizard />))
    await userEvent.click(screen.getByRole('button', { name: /dry run/i }))
    await waitFor(() => expect(screen.getByText(/emulator not reachable/i)).toBeInTheDocument())
  })
})
