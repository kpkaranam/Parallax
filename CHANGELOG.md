# Changelog

All notable changes to Parallax are documented here. Format loosely follows
[Keep a Changelog](https://keepachangelog.com/); versioning is
[SemVer](https://semver.org/).

## [1.0.0-rc.1] - 2026-06-18

First public (source-available) release candidate. The OSS feature line is frozen;
new capabilities go to the Enterprise edition.

### Added
- **Multi-cloud discovery** — AWS, GCP, Azure, and OCI into one provider-agnostic
  graph of 20 canonical resource types, with per-cloud edge inference.
- **Twin Map** — interactive multi-cloud dependency graph (provider icons/badges,
  category tints, filters, node detail panel, view-as-of-snapshot).
- **Simulate** — blast-radius outage analysis (node / AZ / region / account) with
  severity tiers and zone-redundancy (`multi_az`) awareness across all clouds.
- **Sandbox** — Floci-emulator materialization (dry-run → apply, capability matrix).
- **Snapshots** — content-addressed archive, history, view-as-of-T, and diff.
- **Canonical-type metadata registry** + `GET /api/canonical-types`.

### Changed
- **Account and snapshot limits are now configurable and unlimited by default.**
  The previous hard caps (10 accounts, 2 snapshots) are removed; set
  `PARALLAX_MAX_ACCOUNTS` / `PARALLAX_MAX_SNAPSHOTS` to self-limit if desired.

### License
- Released under the **Business Source License 1.1** (source available). Each release
  converts to Apache-2.0 four years after publication. See [`LICENSE`](LICENSE).
