[Русский](../ru/usage.md) | **English**

# Beget quick start

> [!IMPORTANT]
> This is an unofficial project not affiliated with Beget LLC. Review the diff
> before changing production DNS zones.

## Authentication

Enable the Hosting API in the Beget control panel and set a dedicated API
password.

For local use:

```console
beget auth login
beget auth status
```

For CI:

```text
BEGET_LOGIN=<login>
BEGET_API_PASSWORD=<api-password>
```

Never pass the password as a command-line argument.

## Core commands

```console
beget dns domain list
beget dns zone show example.com
beget dns zone export example.com --file zone.json
beget dns zone apply --file zone.json --dry-run
beget dns zone apply --file zone.json --yes --non-interactive
```

Single-record CRUD:

```console
beget dns record add example.com --name www --type a --value 192.0.2.10
beget dns record list example.com --name www
beget dns record update example.com --name www --type a --value 192.0.2.10 --new-value 192.0.2.11
beget dns record delete example.com --name www --type a --value 192.0.2.11
```

Add `--output json` for machine output. TXT values are redacted by default;
full output requires `--show-sensitive`. Deleting subdomains unknown to local
state requires `--allow-unmanaged-delete --yes`.

## Completions

```console
beget completions powershell
beget completions bash
beget completions zsh
beget completions fish
```

## Limitations

Only documented `A`, `MX`, `TXT`, `CNAME`, and `NS` records are supported.
`AAAA`, `SRV`, TTL, and root delegation changes are unsupported. Wildcard
handling is implemented but has not been verified against a live account.
