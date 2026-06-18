import { useQuery } from '@tanstack/react-query'
import { getDiff } from '../api/client'

export function useDiff(from: string | null, to: string | null) {
  return useQuery({
    queryKey: ['snapshot-diff', from, to],
    queryFn: () => getDiff(from as string, to as string),
    enabled: from != null && to != null && from !== to,
  })
}
