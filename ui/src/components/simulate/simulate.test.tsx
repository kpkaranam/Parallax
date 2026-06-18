import { describe, it, expect, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { SimulatePanel } from './SimulatePanel'
import { ImpactedList } from './ImpactedList'
import type { SimulationResult } from '../../model/types'

describe('SimulatePanel', () => {
  it('runs a node simulation with the typed native_id', async () => {
    const onRun = vi.fn()
    render(<SimulatePanel isPending={false} onRun={onRun} onClear={() => {}} hasResult={false} />)
    await userEvent.type(screen.getByLabelText('scope value'), 'db-1')
    await userEvent.click(screen.getByRole('button', { name: /run/i }))
    expect(onRun).toHaveBeenCalledWith({ kind: 'node', native_id: 'db-1' })
  })

  it('builds a region input when the kind is region', async () => {
    const onRun = vi.fn()
    render(<SimulatePanel isPending={false} onRun={onRun} onClear={() => {}} hasResult={false} />)
    await userEvent.selectOptions(screen.getByLabelText('scope kind'), 'region')
    await userEvent.type(screen.getByLabelText('scope value'), 'us-east-1')
    await userEvent.click(screen.getByRole('button', { name: /run/i }))
    expect(onRun).toHaveBeenCalledWith({ kind: 'region', region: 'us-east-1' })
  })
})

describe('ImpactedList', () => {
  const result: SimulationResult = {
    simulation: 'blast_radius', input: { kind: 'node', native_id: 'db' }, seed_count: 1,
    counts: { down: 1, degraded: 0, at_risk: 0 },
    impacted: [{ native_id: 'db', canonical_type: 'relational_db', account_id: 'a', region: 'r', severity: 'down', distance: 0, is_seed: true }],
  }
  it('shows counts and the impacted rows with type and a seed badge', () => {
    render(<ImpactedList result={result} />)
    expect(screen.getByText(/down 1/)).toBeInTheDocument()
    expect(screen.getByText('db')).toBeInTheDocument()
    expect(screen.getByText('relational_db')).toBeInTheDocument()
    expect(screen.getByText('seed')).toBeInTheDocument()
  })
})
