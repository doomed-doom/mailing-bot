# Mailing bot

Нужен Docker с Compose. Команды запускай из корня проекта.

1. Укажи `tdata_folder = "tdata"` в `config.toml`. Для импорта при старте положи сессии в подпапки `./tdata`, например `tdata/account-1/tdata/`. Можно оставить папку пустой и импортировать через панель.
2. Создай `.env` или дополни существующий:

   ```dotenv
   api_id=123456
   api_hash=твой_хеш_приложения
   POSTGRES_PASSWORD=твой_пароль
   ```

   `api_id` и `api_hash` получи на [my.telegram.org](https://my.telegram.org/apps). Для новой базы сгенерируй пароль через `openssl rand -hex 32`, для существующей сохрани текущий. `DATABASE_URL` для Docker не нужен. Если пароль требует URL-кодирования, задай `DOCKER_DATABASE_URL` с закодированным паролем и хостом `postgres`. Не коммить `.env` и `tdata`.
3. Собери и запусти всё одной командой:

   ```bash
   docker compose up -d --build --wait
   ```

Панель: [http://127.0.0.1:8080](http://127.0.0.1:8080). Если там запущена старая копия через `cargo run`, сначала останови её. Если контейнер не может прочитать `config.toml` или `tdata`, укажи свои `APP_UID` и `APP_GID` в `.env` (по умолчанию оба `1000`).

Остановка: `docker compose down`. Не добавляй `-v`: он удалит том с базой.
