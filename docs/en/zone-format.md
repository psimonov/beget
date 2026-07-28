[Русский](../ru/zone-format.md) | **English**

# DNS zone JSON format

One file describes the complete desired state of one zone. Missing records are
deleted.

```json
{
  "$schema": "https://raw.githubusercontent.com/psimonov/beget/main/schema/zone.schema.json",
  "schemaVersion": 1,
  "zone": "example.com",
  "records": [
    { "name": "@", "type": "A", "value": "192.0.2.10" },
    {
      "name": "@",
      "type": "MX",
      "value": "mail.example.net",
      "priority": 10
    },
    { "name": "*", "type": "A", "value": "192.0.2.20" }
  ]
}
```

`name` is always relative: `@`, `www`, `*`, or `*.dev`. `MX`, `CNAME`, and
`NS` values are full domain names. `priority` is required for `MX` and `NS`;
other types default to `0`. Unknown fields are rejected.
