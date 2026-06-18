import { describe, it, expect, vi, afterEach } from 'vitest'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../../api/client'
import { SnapshotsView } from './SnapshotsView'
import type { GraphSnapshot } from '../../model/types'

function wrap(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return <QueryClientProvider client={qc}>{ui}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

const graph: GraphSnapshot = {
  nodes: [
    { canonical_type: 'object_storage', provider: 'aws', native_id: 'a', account_id: 'x', region: 'r', name: 'a', properties: {}, snapshot_id: 's2', state: 'active', discovered_at: 't' },
    { canonical_type: 'object_storage', provider: 'aws', native_id: 'b', account_id: 'x', region: 'r', name: 'b', properties: {}, snapshot_id: 's2', state: 'stale', discovered_at: 't' },
  ],
  edges: [], org_nodes: [], account_edges: [],
}

describe('SnapshotsView', () => {
  it('renders the history list, active/stale split, and fires highlight', async () => {
    vi.spyOn(api, 'getSnapshots').mockResolvedValue({ snapshots: [
      { snapshot_id: 's2', resources: 5, active: 1, discovered_at: '2026-06-14T00:00:00Z' },
      { snapshot_id: 's1', resources: 2, active: 2, discovered_at: '2026-06-10T00:00:00Z' },
    ] })
    // SnapshotsView now also runs a diff (two snapshots → auto from/to).
    vi.spyOn(api, 'getDiff').mockResolvedValue({
      from: { snapshot_id: 's1', discovered_at: 't1', provenance: { covered_account_ids: [], skipped_account_ids: [] } },
      to: { snapshot_id: 's2', discovered_at: 't2', provenance: { covered_account_ids: [], skipped_account_ids: [] } },
      added: [], removed: [], changed: [], edges: { added: [], removed: [] },
    })
    const onHighlight = vi.fn()
    render(wrap(<SnapshotsView graph={graph} onHighlightStale={onHighlight} onViewDiffOnMap={() => {}} />))
    expect(screen.getByText(/1 active/)).toBeInTheDocument()
    expect(screen.getByText(/1 stale/)).toBeInTheDocument()
    await waitFor(() => expect(screen.getByText('s2')).toBeInTheDocument())
    // newest-first: s2 is +3 vs the older s1
    expect(screen.getByText('+3')).toBeInTheDocument()
    // the timestamp now appears in both the list and the diff selectors
    expect(screen.getAllByText('2026-06-14 00:00').length).toBeGreaterThan(0)
    await userEvent.click(screen.getByRole('button', { name: /highlight stale/i }))
    expect(onHighlight).toHaveBeenCalled()
  })
})
