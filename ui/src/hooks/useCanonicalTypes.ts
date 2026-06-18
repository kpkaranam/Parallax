import { useQuery } from '@tanstack/react-query'
import { useEffect } from 'react'
import { getCanonicalTypes } from '../api/client'
import { setCanonicalRegistry } from '../graph/categories'

export function useCanonicalTypes() {
  const query = useQuery({
    queryKey: ['canonical-types'],
    queryFn: getCanonicalTypes,
    staleTime: Infinity,
  })
  useEffect(() => {
    if (query.data?.types) setCanonicalRegistry(query.data.types)
  }, [query.data])
  return query
}
