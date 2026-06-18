import { describe, it, expect, vi } from 'vitest'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { FilterRail } from './FilterRail'
import { emptyFilters } from '../graph/filters'

const options = { types: ['relational_db' as const], accounts: ['a1', 'a2'], regions: ['us-east-1'], providers: ['aws'], vpcs: [] }

describe('FilterRail', () => {
  it('renders dimension headers', () => {
    render(<FilterRail options={options} value={emptyFilters()} onChange={() => {}} />)
    expect(screen.getByText(/Account/i)).toBeInTheDocument()
    expect(screen.getByText(/Region/i)).toBeInTheDocument()
  })

  it('toggling an account emits an updated filter state', async () => {
    const onChange = vi.fn()
    render(<FilterRail options={options} value={emptyFilters()} onChange={onChange} />)
    await userEvent.click(screen.getByLabelText('account:a1'))
    expect(onChange).toHaveBeenCalled()
    const next = onChange.mock.calls[0][0]
    expect(next.accounts.has('a1')).toBe(true)
  })
})
