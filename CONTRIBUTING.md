# Contributing to Parallax

Thanks for your interest in Parallax! Contributions are welcome.

## License of contributions

Parallax is **source-available** under the **Business Source License 1.1** (see
[`LICENSE`](LICENSE)) — free to self-host, but you may not offer it as a competing
hosted service. Each release converts to Apache-2.0 after its Change Date.

By submitting a contribution you agree it is licensed under the same terms and that
the Licensor may relicense the project (including the eventual Apache-2.0 conversion).
A formal CLA may be introduced later.

## Development setup

Requirements: Rust (stable), Node 20+, Docker (for Neo4j and the Floci sandbox).

```bash
# Backend + Neo4j
docker compose up -d neo4j
cargo run --bin parallax

# UI (dev server on :5173, proxies /api -> :8080)
cd ui && npm install && npm run dev
```

## Before opening a PR

Run the same checks CI runs (the Windows build benefits from `-j 1`):

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test -j 1 --no-fail-fast       # Neo4j integration tests need Docker running
cd ui && npm run test && npm run build
```

- Keep changes focused; match the surrounding style and the existing seams
  (`CloudProvider`, `ScopeResolver`, `EmulatorProvider`).
- Add tests for new behavior. New cloud services are usually a **one-row** change in
  the relevant provider mapping table — see the README "Adding a service" notes.
- Conventional-ish commit messages (`feat(...)`, `fix(...)`, `docs(...)`) are
  appreciated.

## Reporting issues

Use the issue templates. For **security** problems, do **not** open a public
issue — see [`SECURITY.md`](SECURITY.md).
