# Hammer: the server of a tenant and the console with its web app, in one image. Build with the repository as context:
#   docker build -t hammer .
#
# The versions match toolchain.env. Every base image is pinned to its digest; a new version brings a new digest.
FROM node:26.15.1-trixie-slim@sha256:a74d637856659a6f5bb7e8e815a0c9c0be1901711ae0d0279c1e8a53e8d0c27e AS web
WORKDIR /src/ts
# Node.js no longer brings Corepack, so npm installs it. Corepack takes the version of pnpm and its checksum from
# package.json and refuses anything else.
COPY ts/package.json ts/pnpm-lock.yaml ./
RUN npm install --global corepack@0.37.0 && corepack enable && pnpm fetch
COPY ts ./
RUN pnpm install --frozen-lockfile --offline && pnpm build

FROM rust:1.101.0-trixie@sha256:5acc77a1b13f4770295cabb9bec92ad15fea1f773af2e468a26af954b2fb31be AS server
WORKDIR /src/rs
COPY rs ./
RUN cargo build --release --locked

FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=server /src/rs/target/release/hammer /usr/local/bin/hammer
COPY --from=web /src/ts/dist /srv/web
ARG HAMMER_VERSION=dev
ENV HAMMER_VERSION=$HAMMER_VERSION LISTEN=0.0.0.0:8080 WEB_DIR=/srv/web
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/hammer"]
