FROM node:22-bookworm-slim AS frontend
WORKDIR /frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/index.html ./
COPY frontend/src ./src
RUN npm run build

FROM rust:1.94.1-slim-trixie AS backend
WORKDIR /build
COPY Cargo.toml Cargo.lock build.rs ./
COPY src ./src
COPY migrations ./migrations
COPY sql ./sql
RUN cargo build --locked --release

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends curl ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=backend /build/target/release/mailing-bot /usr/local/bin/mailing-bot
COPY --from=frontend /frontend/dist ./frontend/dist
USER 1000:1000
ENTRYPOINT ["mailing-bot"]
CMD ["--listen", "0.0.0.0:8080"]
