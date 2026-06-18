# Parallax UI

React + TypeScript + Vite web client for Parallax. Views: Twin Map, Simulate
(blast-radius overlay), Sandbox (materialize wizard + sample seeding), and
Snapshots (history & diff — view-as-of-T via the snapshot picker, snapshot
compare with property deltas + map overlay).

## Develop

```bash
cd ui
npm install
npm run dev      # http://localhost:5173, proxies /api -> http://localhost:8080
```

Run the Rust backend (and Neo4j) separately so `/api` resolves.

## Test / build / lint

```bash
npm test         # Vitest (component + unit)
npm run build    # tsc --noEmit + vite build -> dist/
npm run lint     # eslint, zero warnings
```

## Production

`docker compose up --build` serves the built app via the `parallax-ui` nginx
container (port 3000), reverse-proxying `/api` to the backend.

## Notes

Graph node icons currently use placeholder SVGs under
`src/assets/icons/aws/`. They are wired through a swappable `canonical_type ->
icon` map (`src/graph/icons.ts`); replacing them with the official AWS
Architecture Icons requires no code change. The icons are used strictly as
in-graph service depictions.
