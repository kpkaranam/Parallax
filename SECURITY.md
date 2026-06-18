# Security Policy

## Reporting a vulnerability

**Please do not report security vulnerabilities through public GitHub issues.**

Email **security@qlucent.com** with:

- a description of the issue and its impact,
- steps to reproduce (a proof of concept if possible),
- affected version(s) / commit.

You'll get an acknowledgement within 3 business days and an assessment with a
remediation timeline. Please give us a reasonable window to fix before any public
disclosure; we're happy to credit you.

## Scope notes

- Parallax discovers cloud resources using **read-only** credentials (e.g. the AWS
  `ParallaxDiscoveryRole`, GCP ADC, Azure service principal, OCI API signing). It does
  not modify your cloud accounts during discovery.
- The OSS edition has **no built-in authentication** and is intended to run in a
  trusted, single-operator environment (behind your own gateway/VPN). Do not expose
  the API/UI directly to untrusted networks. Multi-user auth (SSO/RBAC) is an
  Enterprise capability.
- The Floci sandbox/materialization path provisions resources on a **local emulator**,
  not on real cloud accounts.

## Supported versions

Until a 1.0 stable release, security fixes target the latest `main` / latest release.
