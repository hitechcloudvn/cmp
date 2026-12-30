# syntax=docker/dockerfile:1
FROM node:22-alpine AS web
WORKDIR /src
COPY frontend ./
RUN npm ci --no-audit --no-fund && npm run build

FROM rust:1-alpine AS bin
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY migrations migrations
COPY connectors connectors
COPY deploy/catalog.yaml deploy/catalog.yaml
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target cargo build --release --locked -p htc-server -p htc-cli && cp target/release/cmp-server target/release/hcmp /

FROM alpine:3.22 AS server
RUN apk add --no-cache ca-certificates tzdata openssh-client && adduser -D -H -u 10001 cmp
COPY --from=bin /cmp-server /hcmp /usr/local/bin/
COPY connectors /app/connectors
WORKDIR /app
USER cmp
ENV CMP_BIND=0.0.0.0:8088 CMP_CONNECTORS=/app/connectors
EXPOSE 8088
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s CMD wget -qO- http://127.0.0.1:8088/api/public/config >/dev/null || exit 1
ENTRYPOINT ["cmp-server"]
CMD ["serve"]

FROM caddy:2-alpine AS web-server
COPY deploy/Caddyfile /etc/caddy/Caddyfile
COPY --from=web /src/portal/dist /srv/portal
COPY --from=web /src/admin/dist /srv/admin
ENV WEB_ROOT=/srv API_UPSTREAM=api:8088
