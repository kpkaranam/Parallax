import type { CanonicalType } from '../model/types'
import type { FilterState, FilterOptions } from '../graph/filters'

interface Props {
  options: FilterOptions
  value: FilterState
  onChange: (next: FilterState) => void
}

function toggle<T>(set: Set<T>, v: T): Set<T> {
  const next = new Set(set)
  if (next.has(v)) next.delete(v)
  else next.add(v)
  return next
}

const DIM_LABEL: Record<keyof FilterState, string> = {
  types: 'type', accounts: 'account', regions: 'region', providers: 'provider', vpcs: 'vpc',
}

export function FilterRail({ options, value, onChange }: Props) {
  const section = <T extends string>(
    title: string, dim: keyof FilterState, values: T[],
  ) => (
    <div style={{ marginBottom: 14 }}>
      <div style={{ fontSize: 11, textTransform: 'uppercase', color: 'var(--muted)', marginBottom: 6 }}>{title}</div>
      {values.map((v) => (
        <label key={v} style={{ display: 'flex', gap: 6, fontSize: 12, padding: '2px 0', cursor: 'pointer' }}>
          <input
            type="checkbox"
            aria-label={`${DIM_LABEL[dim]}:${v}`}
            checked={(value[dim] as Set<string>).has(v)}
            onChange={() => onChange({ ...value, [dim]: toggle(value[dim] as Set<string>, v) })}
          />
          {v}
        </label>
      ))}
    </div>
  )

  return (
    <aside style={{ width: 200, background: 'var(--rail)', borderRight: '1px solid var(--border)', padding: 12, overflowY: 'auto' }}>
      <div style={{ fontSize: 12, color: 'var(--muted)', marginBottom: 10 }}>FILTERS</div>
      {section<CanonicalType>('Type', 'types', options.types)}
      {section('Account', 'accounts', options.accounts)}
      {section('Region', 'regions', options.regions)}
      {section('VPC', 'vpcs', options.vpcs)}
      {section('Provider', 'providers', options.providers)}
    </aside>
  )
}
