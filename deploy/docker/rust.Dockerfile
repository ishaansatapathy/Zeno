# syntax=docker/dockerfile:1.7
#
# Images for the Rust services. One build compiles all of them, so the dependency layers are shared:
#
#   docker build -f deploy/docker/rust.Dockerfile --target api       -t zeno-api       .
#   docker build -f deploy/docker/rust.Dockerfile --target keyserver -t zeno-keyserver .
#   docker build -f deploy/docker/rust.Dockerfile --target worker    -t zeno-worker    .
#   docker build -f deploy/docker/rust.Dockerfile --target live      -t zeno-live      .
#
# Base images are pinned by digest. To update one: pull the new tag, read its digest
# (`docker image inspect <tag> --format '{{index .RepoDigests 0}}'`), change it here, rebuild, scan.

ARG RUST_IMAGE=rust:1.99.1-bookworm@sha256:e6f2cff35d0f309acf8433b4f05878ed77092602c5065cc81801177da0bb3a9c
# The runtime is Debian 13 while the compiler image is Debian 12: a binary linked against the older glibc runs on the
# newer one, not the other way round. Debian 12's distroless image stopped being rebuilt (libc6 stayed at 2.36-9+deb12u14
# after the fix, deb12u15, shipped), so it could no longer pass the image scan.
ARG RUNTIME_IMAGE=gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
ARG DEBIAN_IMAGE=debian:bookworm-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e

# ---- dependency recipe: changes only when a Cargo.toml or the lockfile does ----------------------------------
FROM ${RUST_IMAGE} AS chef
# rust-toolchain.toml says "stable", which would make rustup download a toolchain; the image's own is pinned.
ENV RUSTUP_TOOLCHAIN=1.99.1
RUN cargo install cargo-chef --locked --version 0.1.78
WORKDIR /src

FROM chef AS planner
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
RUN cargo chef prepare --recipe-path recipe.json

# ---- compile ---------------------------------------------------------------------------------------------------
FROM chef AS builder
COPY --from=planner /src/recipe.json recipe.json
# Dependencies first: this layer is reused until the dependency list changes.
RUN cargo chef cook --release --locked --recipe-path recipe.json
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
# The schema is compiled into the binary (sqlx::migrate!).
COPY deploy/migrations ./deploy/migrations
RUN cargo build --release --locked \
      -p zeno-api -p zeno-keyserver -p zeno-worker -p zeno-live

# ---- api: no shell, no package manager, not root -----------------------------------------------------------------
FROM ${RUNTIME_IMAGE} AS api
COPY --from=builder /src/target/release/api /usr/local/bin/api
USER nonroot:nonroot
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/api"]
HEALTHCHECK --interval=10s --timeout=5s --start-period=20s --retries=3 \
  CMD ["/usr/local/bin/api", "--healthcheck"]

# ---- keyserver --------------------------------------------------------------------------------------------------
FROM ${RUNTIME_IMAGE} AS keyserver
COPY --from=builder /src/target/release/keyserver /usr/local/bin/keyserver
USER nonroot:nonroot
EXPOSE 8081
ENTRYPOINT ["/usr/local/bin/keyserver"]
HEALTHCHECK --interval=10s --timeout=5s --start-period=20s --retries=3 \
  CMD ["/usr/local/bin/keyserver", "--healthcheck"]

# ---- worker: the one image that carries an encoder -----------------------------------------------------------------
# ffmpeg comes from Debian's signed package archive, so the encoder is the distribution's build (it includes
# libx264, which is GPL: see docs/runbooks/containers.md for what that means when the image is shared) and an
# image scanner can see it. Its version is whatever the pinned Debian image's archive carries.
FROM ${DEBIAN_IMAGE} AS worker
# `upgrade` first: the base image is a snapshot, and the scanner (rightly) flags fixed vulnerabilities in it that
# Debian has already patched. The cost is that two builds of the same Dockerfile can differ by those patches.
RUN apt-get update \
 && apt-get -y --no-install-recommends upgrade \
 && apt-get install -y --no-install-recommends ffmpeg ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --no-create-home --shell /usr/sbin/nologin zeno \
 && mkdir /work && chown zeno /work
COPY --from=builder /src/target/release/worker /usr/local/bin/worker
COPY --from=builder /src/target/release/key-rotation /usr/local/bin/key-rotation
USER 10001
ENV WORK_DIR=/work FFMPEG_BIN=/usr/bin/ffmpeg FFPROBE_BIN=/usr/bin/ffprobe
ENTRYPOINT ["/usr/local/bin/worker"]
HEALTHCHECK --interval=15s --timeout=5s --start-period=30s --retries=3 \
  CMD ["/usr/local/bin/worker", "--healthcheck"]

# ---- live: the control service (ingest itself is MediaMTX) -----------------------------------------------------------
FROM ${RUNTIME_IMAGE} AS live
COPY --from=builder /src/target/release/live /usr/local/bin/live
USER nonroot:nonroot
EXPOSE 8082
ENTRYPOINT ["/usr/local/bin/live"]
