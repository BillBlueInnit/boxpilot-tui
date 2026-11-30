# BoxPilot TUI

[English](README.md) · [简体中文](README.zh-CN.md) · **Русский** · [Руководство](docs/usage.ru.md)

Автономный терминальный менеджер прокси для серверов **Linux и BSD** без графического окружения, роутеров, контейнеров и SSH-сессий. Написан на Rust с использованием [Ratatui](https://ratatui.rs), использует движок `boxpilot-core` и встроенный конвертер подписок из проекта [BoxPilot](https://github.com/BillBlueInnit/boxpilot) для управления ядром [sing-box](https://sing-box.sagernet.org).

В фоновом режиме остаётся работать **только само ядро `sing-box`**. При запуске `bp` (или `boxpilot-tui`) интерфейс подключается к уже запущенному процессу через PID и Clash API без разрыва соединений, а нажатие `q` закрывает TUI без расхода памяти, оставляя прокси работать в фоне даже после выхода из SSH.

## Быстрый старт

Внешний скрипт `install.sh` не нужен — `boxpilot-tui` поставляется как **единый самодостаточный бинарный файл** (нативная сборка с `glibc` и `rustls` на Linux без зависимостей от `libssl` и GUI, а также сборка для FreeBSD):

1. Скачайте архив для вашей платформы из раздела [Releases](https://github.com/BillBlueInnit/boxpilot-tui/releases):
   - **Linux x86_64** (`glibc`): `boxpilot-tui-<версия>-linux-x64.tar.gz`
   - **Linux ARM64** (`glibc`): `boxpilot-tui-<версия>-linux-arm64.tar.gz`
   - **FreeBSD x86_64**: `boxpilot-tui-<версия>-freebsd-x64.tar.gz`

2. Распакуйте и запустите:

   ```sh
   tar -xzf boxpilot-tui-*-linux-x64.tar.gz
   ./boxpilot-tui
   ```

3. При первом запуске автоматически откроется **встроенный мастер настройки**:
   - Выбор языка (**Русский**, **English**, **简体中文**, **繁體中文**)
   - Опциональная установка в `/usr/local/bin` (или `~/.local/bin`) и создание короткой команды **`bp`**
   - Поиск установленного `sing-box` или загрузка официального релиза с GitHub (с поддержкой зеркал)
   - Выбор серверного пресета маршрутизации, интеграции с shell / Docker / TUN и службы автозапуска (`systemd` / `OpenRC` / BSD `rc.d`)
   - Импорт первой подписки или ссылки узла

Подробная инструкция находится в [docs/usage.ru.md](docs/usage.ru.md).

## Основные возможности

- **Компактная консоль управления**: компактная панель статуса + быстрое цифровое меню `[1]`–`[9]` и интерактивные списки Ratatui.
- **Встроенный конвертер подписок**: ссылки v2ray / Shadowrocket (обычные и base64), Clash / Clash.Meta YAML и sing-box JSON (VLESS REALITY/Vision, VMess, Trojan, Shadowsocks 2022, Hysteria 2, TUIC, AnyTLS, WireGuard, SOCKS, HTTP, SSH).
- **Серверный пресет правил и `$EDITOR`**: готовый пресет **Server & DevOps** (Docker Hub, `ghcr.io`, `quay.io`, `k8s.io`, GitHub, HuggingFace, API ИИ, пакетные менеджеры Rust/Go/PyPI/Nix, Telegram), импорт внешних наборов `.srs` / Clash и редактирование `CustomRule.list` через системный `$EDITOR` (`vim`, `nano`, `vi`).
- **Интеграция без рабочего стола**:
  - **Умный прокси оболочки (`proxy.sh`)**: функции `proxy_on` / `proxy_off`, автоматическое выставление `http_proxy` в новых терминалах *только пока `sing-box` запущен* (остановка ядра никогда не ломает `curl`, `git` и `apt`).
  - **Прокси демона Docker**: настройка `/etc/systemd/system/docker.service.d/boxpilot-proxy.conf` в один клик для `docker pull` без TUN.
  - **Режим TUN и буфер обмена SSH (OSC 52)**: выдача прав `CAP_NET_ADMIN` / `setuid` через `sudo` или `doas` и копирование команд/ссылок напрямую в локальный буфер обмена через SSH.
- **CLI-команды для скриптов и cron**: `start`, `stop`, `restart`, `status`, `mode <rule|global|direct>`, `update`, `env [--unset]`, `wizard`.

## Лицензия

MIT — см. [LICENSE](LICENSE).
