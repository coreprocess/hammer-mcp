# Hammer: the server of a tenant and the console with its web app, in one image. Build with the repository as context:
#   docker build -t hammer .
#
# The versions match toolchain.env. Every base image is pinned to its digest; a new version brings a new digest.
FROM node:26.15.1-bookworm-slim@sha256:91800df00693b328158b9ed5ed77eb28d63afdba500fed37789eed57dc17e214 AS web
WORKDIR /src/ts
# Corepack takes the version of pnpm and its checksum from package.json and refuses anything else.
COPY ts/package.json ts/pnpm-lock.yaml ./
RUN corepack enable && pnpm fetch
COPY ts ./
RUN pnpm install --frozen-lockfile --offline && pnpm build

FROM rust:1.98.0-bookworm@sha256:82150a52ec202c1b14d7817e14516c392bb7f5cfebd88f1ed531cb37ebd39922 AS server
WORKDIR /src/rs
COPY rs ./
RUN cargo build --release --locked

FROM gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f
COPY --from=server /src/rs/target/release/hammer /usr/local/bin/hammer
COPY --from=web /src/ts/dist /srv/web
ARG HAMMER_VERSION=dev
ENV HAMMER_VERSION=$HAMMER_VERSION LISTEN=0.0.0.0:8080 WEB_DIR=/srv/web
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/hammer"]
