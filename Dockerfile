# Hammer: the server of a tenant and the console with its web app, in one image. Build with the repository as context:
#   docker build -t hammer .
#
# The versions match toolchain.env. Every base image is pinned to its digest; a new version brings a new digest.
FROM node:24.14.1-bookworm-slim@sha256:b506e7321f176aae77317f99d67a24b272c1f09f1d10f1761f2773447d8da26c AS web
WORKDIR /src/ts
# Corepack takes the version of pnpm and its checksum from package.json and refuses anything else.
COPY ts/package.json ts/pnpm-lock.yaml ./
RUN corepack enable && pnpm fetch
COPY ts ./
RUN pnpm install --frozen-lockfile --offline && pnpm build

FROM rust:1.100.1-bookworm@sha256:ee8a3230f0354f37138a93947f3e75893448215e160623e125340aa2da114b1d AS server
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
