**Русский** | [English](../en/usage.md)

# Краткое руководство Beget

> [!IMPORTANT]
> Это неофициальный проект, не связанный с ООО «Бегет». Проверяйте diff перед
> изменением рабочих DNS-зон.

## Авторизация

В панели Beget включите Hosting API и задайте отдельный API-пароль.

Для локальной работы:

```console
beget auth login
beget auth status
```

Для CI:

```text
BEGET_LOGIN=<login>
BEGET_API_PASSWORD=<api-password>
```

Не передавайте пароль аргументом командной строки.

## Основные команды

```console
beget dns domain list
beget dns zone show example.com
beget dns zone export example.com --file zone.json
beget dns zone apply --file zone.json --dry-run
beget dns zone apply --file zone.json --yes --non-interactive
```

CRUD отдельной записи:

```console
beget dns record add example.com --name www --type a --value 192.0.2.10
beget dns record list example.com --name www
beget dns record update example.com --name www --type a --value 192.0.2.10 --new-value 192.0.2.11
beget dns record delete example.com --name www --type a --value 192.0.2.11
```

Для JSON-ответа добавьте `--output json`. TXT скрыты по умолчанию; полный вывод
требует `--show-sensitive`. Удаление поддоменов, неизвестных локальному
состоянию, требует `--allow-unmanaged-delete --yes`.

## Автодополнение

```console
beget completions powershell
beget completions bash
beget completions zsh
beget completions fish
```

## Ограничения

Поддерживаются только документированные `A`, `MX`, `TXT`, `CNAME` и `NS`.
`AAAA`, `SRV`, TTL и изменение делегирования корневого домена не
поддерживаются. Wildcard реализован, но пока не проверен на реальном аккаунте.
