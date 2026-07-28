**Русский** | [English](../en/zone-format.md)

# JSON-формат DNS-зоны

Один файл описывает полное желаемое состояние одной зоны. Отсутствующие записи
удаляются.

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

`name` всегда относительное: `@`, `www`, `*`, `*.dev`. Значения `MX`, `CNAME`
и `NS` — полные доменные имена. `priority` обязателен для `MX` и `NS`; для
остальных типов по умолчанию используется `0`. Неизвестные поля отклоняются.
