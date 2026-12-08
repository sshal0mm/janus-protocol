FROM rust:1-bookworm AS rust
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY backend ./backend
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p janus-api \
 && mkdir -p /out \
 && cp target/release/janus-api /out/janus-api

FROM node:22-alpine AS web
WORKDIR /web
RUN corepack enable && corepack prepare pnpm@10.28.0 --activate
COPY frontend ./
ARG NUXT_PUBLIC_API_BASE=https://janus.sshal0mm.dev
ENV NUXT_PUBLIC_API_BASE=${NUXT_PUBLIC_API_BASE}
RUN pnpm install --frozen-lockfile \
 && pnpm build

FROM debian:bookworm-slim AS api
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd -r -u 10001 -m janus \
 && mkdir -p /data && chown 10001:10001 /data
COPY --from=rust /out/janus-api /usr/local/bin/janus-api
USER janus
WORKDIR /data
EXPOSE 8080
CMD ["janus-api"]

FROM node:22-alpine AS site
WORKDIR /site
COPY --from=web /web/.output ./.output
USER node
ENV HOST=0.0.0.0 PORT=3000
EXPOSE 3000
CMD ["node", ".output/server/index.mjs"]
