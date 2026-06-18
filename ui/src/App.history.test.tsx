import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from './api/client'
import { App } from './App'
import type { CanonicalResource } from './model/types'

function wrap() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return ({ children }: { children: React.ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

function res(id: string): CanonicalResource {
  return { canonical_type: 'object_storage', provider: 'aws', native_id: id, account_id: 'a', region: 'r', name: id, properties: {}, snapshot_id: 'hist', state: 'active', discovered_at: '2026-06-10T00:00:00Z' }
}

describe('App view-as-of-T', () => {
  it('selecting a snapshot renders the historical read-only banner', async () => {
    vi.spyOn(api, 'getGraph').mockResolvedValue({ nodes: [res('live')], edges: [], org_nodes: [], account_edges: [] })
    vi.spyOn(api, 'getSnapshots').mockResolvedValue({ snapshots: [{ snapshot_id: 'hist', resources: 1, active: 1, discovered_at: '2026-06-10T00:00:00Z' }] })
    vi.spyOn(api, 'getSnapshotResources').mockResolvedValue({ snapshot_id: 'hist', discovered_at: '2026-06-10T00:00:00Z', provenance: { covered_account_ids: [], skipped_account_ids: [] }, resources: [res('hist-only')], edges: [] })
    render(<App />, { wrapper: wrap() })
    // wait for the snapshot list to load so the 'hist' option exists
    await waitFor(() => expect(screen.getByRole('option', { name: /2026-06-10/ })).toBeInTheDocument())
    await userEvent.selectOptions(screen.getByLabelText('snapshot'), 'hist')
    await waitFor(() => expect(screen.getByText(/viewing snapshot/i)).toBeInTheDocument())
    expect(screen.getByRole('button', { name: /back to latest/i })).toBeInTheDocument()
  })
})
