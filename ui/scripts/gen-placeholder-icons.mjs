// Generates branded placeholder icons for non-AWS providers.
// Each icon: a rounded-square tile in the provider brand colour with a short
// white canonical-type abbreviation. Replace these files with official packs
// later — iconFor needs no code change.
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))
const iconsRoot = join(here, '..', 'src', 'assets', 'icons')

const PROVIDERS = { gcp: '#4285F4', azure: '#0078D4', oci: '#C74634' }

const ABBR = {
  container_cluster: 'K8S', virtual_machine: 'VM', serverless_function: 'FN',
  relational_db: 'SQL', no_sql_db: 'NDB', cache: 'CSH', message_queue: 'MQ',
  object_storage: 'OBJ', load_balancer: 'LB', virtual_network: 'NET', cdn: 'CDN',
  dns: 'DNS', iam: 'IAM', secrets_manager: 'SEC', key_management: 'KEY', waf: 'WAF',
  monitoring: 'MON', service_mesh: 'MSH', data_warehouse: 'DWH', ml_platform: 'ML',
}

function svg(color, abbr) {
  const fontSize = abbr.length >= 4 ? 11 : abbr.length === 3 ? 13 : 16
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="48" height="48">` +
    `<rect x="2" y="2" width="44" height="44" rx="9" fill="${color}"/>` +
    `<text x="24" y="25" font-family="Arial,Helvetica,sans-serif" font-size="${fontSize}" ` +
    `font-weight="700" fill="#ffffff" text-anchor="middle" dominant-baseline="central">${abbr}</text>` +
    `</svg>\n`
}

let count = 0
for (const [provider, color] of Object.entries(PROVIDERS)) {
  const dir = join(iconsRoot, provider)
  mkdirSync(dir, { recursive: true })
  for (const [type, abbr] of Object.entries(ABBR)) {
    writeFileSync(join(dir, `${type}.svg`), svg(color, abbr))
    count++
  }
}
console.log(`wrote ${count} placeholder icons`)
