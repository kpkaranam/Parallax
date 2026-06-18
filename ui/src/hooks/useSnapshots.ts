import { useQuery } from '@tanstack/react-query'
import { getSnapshots } from '../api/client'

export function useSnapshots() {
  return useQuery({ queryKey: ['snapshots'], queryFn: getSnapshots })
}
