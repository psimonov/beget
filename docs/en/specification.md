[Русский](../ru/specification.md) | **English**

# Beget technical specification

Status: review draft; implementation has not started.

## 1. Purpose and scope

Beget is a cross-platform CLI client for Beget services. Its executable and
command are named `beget`. The first release
manages DNS records of domains that already exist in a Beget account.

Included:

- discovery of available domains and their DNS state;
- record CRUD for zone apexes, subdomains, and wildcard subdomains;
- complete zone export to JSON;
- declarative application of a complete zone from JSON;
- subdomain creation and safe deletion during zone application;
- interactive and CI/script operation;
- secure credential storage;
- change verification and compensating rollback;
- self-update from GitHub Releases.

Excluded:

- root domain registration, addition, or deletion;
- root delegation changes (`DNS`, `DNS_IP`);
- TTL management;
- undocumented record types, including `AAAA` and `SRV`;
- multiple accounts/profiles;
- persistent operation logs;
- telemetry.

## 2. External API and constraints

The documented Beget Hosting API is used:

- `domain/getList`;
- `domain/getSubdomainList`;
- `domain/addSubdomainVirtual`;
- `domain/deleteSubdomain`;
- `dns/getData`;
- `dns/changeRecords`.

Supported records:

- `A`, `MX`, and `TXT`;
- `CNAME` and `NS` for subdomains.

Provider constraints:

- at most 10 records of each regular type;
- one `CNAME` per subdomain;
- `CNAME` and `NS` are exclusive subdomain modes and cannot be mixed with
  `A/MX/TXT`;
- the API replaces the complete record set of an FQDN and exposes no record
  IDs, ETags, or zone-wide transactions;
- wildcard names are supported by the CLI domain model but must be documented
  as not verified against a real account;
- an entirely empty apex is rejected because API behavior is undocumented;
- TTL is rejected as unsupported and is never silently ignored.

## 3. Command structure

The public interface leaves room for future Beget services:

```text
beget auth login
beget auth status
beget auth logout

beget dns domain list
beget dns zone show <zone>
beget dns zone export <zone> --file <path>
beget dns zone apply --file <path>

beget dns record list <zone> [--name <relative-name>] [--type <type>]
beget dns record get <zone> --name <name> --type <type> --value <value> [--priority <n>]
beget dns record add <zone> --name <name> --type <type> --value <value> [--priority <n>]
beget dns record update <zone> --name <name> --type <type> --value <old-value> [--priority <old-n>] --new-value <value> [--new-priority <n>]
beget dns record delete <zone> --name <name> --type <type> --value <value> [--priority <n>]

beget completions <powershell|bash|zsh|fish>
beget self-update [--check]
```

In the first release, `record update` changes the value and/or priority. A name
or type change uses the safer `add` followed by `delete` sequence. Old and new
states are always explicit.

A record is identified by:

```text
root zone + relative name + type + value + priority
```

Local or unstable record IDs are not used.

Common options:

- `--output human|json`;
- `--non-interactive`;
- `--yes`;
- `--dry-run`;
- `--force`;
- `--show-sensitive`;
- `--wait-dns`;
- configurable timeouts.

Results go to `stdout`; diagnostics go to `stderr`. Machine-readable JSON and
exit codes are a stable public contract.

## 4. Zone JSON

One file describes exactly one root zone and all its subdomains.

```json
{
  "$schema": "https://raw.githubusercontent.com/psimonov/beget/main/schema/zone.schema.json",
  "schemaVersion": 1,
  "zone": "example.com",
  "records": [
    {
      "name": "@",
      "type": "A",
      "value": "192.0.2.10"
    },
    {
      "name": "@",
      "type": "MX",
      "value": "mail.example.net",
      "priority": 10
    },
    {
      "name": "www",
      "type": "CNAME",
      "value": "example.com"
    },
    {
      "name": "*",
      "type": "A",
      "value": "192.0.2.20"
    }
  ]
}
```

Rules:

- owner names are relative only: `@`, `www`, `*`, `*.dev`;
- a full FQDN in `name` is an error;
- `CNAME`, `MX`, and `NS` values are full domain names;
- `A`, `TXT`, and `CNAME` default to priority `0`;
- `MX` and `NS` require an explicit priority;
- `DNS`, `DNS_IP`, `AAAA`, `SRV`, `SOA`, and `ttl` are rejected;
- unknown fields are rejected;
- JSON is strict: no comments, trailing commas, or implicit coercion;
- a JSON Schema ships with the project;
- export sorts records deterministically and always writes the resolved
  priority;
- export does not overwrite an existing file without `--force`.

`zone apply` treats the file as the complete desired state. Missing records are
deleted. Partial changes use `record` commands only.

## 5. Normalization and validation

- Full IDN support: Unicode in the user interface and canonical Punycode
  internally.
- DNS name comparison is case-insensitive.
- A trailing dot in a record value is accepted and normalized.
- IP syntax, DNS names, priorities, lengths, and API limits are validated
  before network access.
- Every relative owner is checked against the root zone.
- Exclusive `A/MX/TXT`, `CNAME`, and `NS` modes are validated.
- Suspicious mixed-script Unicode names produce a warning.
- The apex must contain at least one supported record.

## 6. Apply, concurrency, and rollback

`zone apply`:

1. Reads and fully validates the JSON.
2. Retrieves domains/subdomains and a DNS snapshot for every affected FQDN.
3. Calculates and displays a deterministic diff.
4. Prompts interactively or requires `--yes` in non-interactive mode.
5. Acquires a local per-zone lock.
6. Re-reads an FQDN before each mutation and verifies that it has not changed
   since the snapshot.
7. Creates required subdomains and applies records sequentially.
8. Verifies expected state through the Beget API after every mutation using a
   bounded backoff.
9. Attempts to roll back completed changes after a failure.
10. Re-checks state before rollback and never overwrites third-party changes.
11. Returns a structured result distinguishing success, successful rollback,
    and incomplete rollback.

Beget has no zone transaction, so atomicity is compensating rather than
guaranteed. This limitation is documented prominently.

`--force` permits continuation after a snapshot conflict. `--dry-run` performs
reads, validation, and diffing without mutations.

`--wait-dns` additionally waits for public DNS answers. Normal operations wait
only for Beget API confirmation and do not wait for global DNS caches to
expire.

## 7. Subdomain ownership

`apply` may create subdomains introduced by JSON. It automatically deletes
only subdomains previously created by this CLI installation.

Private state is stored outside the project:

- Windows: `%LOCALAPPDATA%\beget\`;
- macOS: `~/Library/Application Support/beget/`;
- Linux: `$XDG_STATE_HOME/beget/` or `~/.local/state/beget/`.

State is separated by account hash and zone. It contains only a schema version,
managed subdomain FQDNs/IDs, and the last-apply hash. Passwords and DNS values
are not stored.

Unknown subdomain deletion is rejected when state is unavailable.
`--allow-unmanaged-delete` together with `--yes` explicitly permits it. The
operation is always visible in the diff.

## 8. Credentials and security

The user must enable Beget API access and set a dedicated API password.

Supported sources:

- `BEGET_LOGIN` and `BEGET_API_PASSWORD` for CI;
- a non-secret login in the platform configuration directory;
- a password in Windows Credential Manager, macOS Keychain, or Linux Secret
  Service;
- secure `stdin` input on headless Linux.

The password:

- is never accepted as a CLI argument;
- is never written to configuration or state;
- is redacted from URLs, debug output, and errors;
- is not stored in shell history.

Precedence: environment → system keyring → secure interactive input.

TXT values are redacted in diffs, diagnostics, and normal output. A short
SHA-256 fingerprint is shown instead. Full display requires
`--show-sensitive`. `zone export` preserves complete TXT values, warns the
user, and creates the file with the strictest practical platform permissions.

There are no persistent logs or telemetry. Temporary rollback snapshots are
removed after completion.

## 9. Errors and automation

Stable exit codes:

| Code | Meaning |
|---:|---|
| 0 | Success. The JSON `changed` field distinguishes whether changes occurred. |
| 2 | Argument or validation error. |
| 3 | Credentials are missing or unavailable. |
| 4 | Beget authentication failure. |
| 5 | Network failure or timeout. |
| 6 | Beget API failure. |
| 7 | Concurrent modification conflict. |
| 8 | User rejection or missing required `--yes`. |
| 9 | Apply failed and the original state was restored successfully. |
| 10 | Apply failed and rollback was incomplete. |
| 11 | Public DNS verification failed. |
| 12 | CLI update check or installation failed. |
| 70 | Unexpected internal error. |

Success always returns `0`, so standard shells and CI systems do not interpret
a successful change as a failure. Machine-readable responses use envelope
`schemaVersion: 1`, `status` (`success` or `error`), `changed`, and `data`;
errors additionally contain stable `error.code`, `error.message`, and
`error.details`.

Network retries use bounded exponential backoff with jitter. Mutations are
retried only when a state read proves that doing so is idempotent.

## 10. Implementation

- Language: latest stable Rust.
- Architecture: separate CLI, domain model, apply workflow, Beget API, secret
  storage, and platform integration layers.
- The HTTP API is isolated behind an interface for contract and mock tests.
- Formatting and static analysis use standard Rust tooling.
- Dependencies are selected from current official sources immediately before
  implementation and locked.

Testing without a live account:

- unit tests;
- contract fixtures derived from official Beget responses;
- a local mock HTTP server;
- property-based DNS/IDN normalization tests;
- conflict, partial-apply, and rollback scenarios;
- CLI and JSON snapshot tests;
- opt-in ignored integration tests for a future real account.

## 11. Platforms and releases

Minimum operating systems:

- Windows 10 x64;
- macOS 12+ x64 and ARM64;
- Linux kernel 4.18+ x64 and ARM64.

Linux uses statically linked `musl` binaries. A release contains:

- a Windows ZIP;
- Linux/macOS `tar.gz` archives;
- SHA-256 checksums;
- Ed25519 signatures;
- PowerShell, Bash, Zsh, and Fish completions;
- RU/EN documentation.

Authenticode and Apple Developer ID signing are unavailable. Documentation
explains artifact verification and possible SmartScreen/Gatekeeper warnings.

There is one stable SemVer update channel at `github.com/psimonov/beget`.
`self-update`:

- detects platform and architecture;
- ignores drafts and prereleases;
- verifies SHA-256 and an Ed25519 signature against an embedded public key;
- replaces the executable atomically, including a Windows-specific mechanism;
- supports check-only operation;
- never updates without an explicit command.

A release runs only for a `vX.Y.Z` tag. The workflow verifies:

- the tagged commit belongs to `main` history;
- the tag matches the project version;
- all tests and platform builds pass.

Signing and publishing require manual approval through a protected GitHub
Environment. The private Ed25519 key is stored in GitHub Actions Secrets.

Dependabot is not used. Renovate runs no more than monthly and creates one
grouped PR for Rust dependencies, toolchains, and GitHub Actions.

## 12. Documentation and legal status

The CLI and machine messages are English. All user documentation is maintained
in equivalent Russian and English versions with breadcrumbs and a link to the
matching page in the other language.

The repository is public; the software is proprietary and all rights are
reserved. Crates.io, package registries, Scoop, and Homebrew are not used.

Every major entry point states that:

- this is an unofficial project;
- it is not affiliated with, endorsed by, or sponsored by Beget LLC;
- trademarks belong to their respective owners;
- the third-party API may change;
- users are responsible for operations in their accounts.

Beget logos and visual identity are not used.

## 13. First-release acceptance criteria

- Every listed command and the JSON Schema are implemented and documented.
- RU/EN documentation is functionally equivalent.
- Tests pass on every target platform.
- Errors never expose passwords or TXT values.
- Apply, conflicts, and all rollback outcomes have scenario coverage.
- Releases are reproducibly built only from a tagged commit in `main`.
- `self-update` rejects unsigned or corrupted artifacts.
- The lack of live wildcard integration testing is explicitly documented.
