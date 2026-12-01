# syntax=docker/dockerfile:1
# Builds the ichnos CLI. Third-party crates compile in their own cached layer
# (cargo-chef), so a source edit rebuilds only the workspace crates.

FROM rust:1.100.0-bookworm AS chef
RUN cargo install cargo-chef --version 0.1.78 --locked
WORKDIR /src

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /src/recipe.json recipe.json
RUN cargo chef cook --release --locked -p ichnos-cli --recipe-path recipe.json
COPY . .
RUN cargo build --release --locked -p ichnos-cli

FROM debian:bookworm-slim
RUN useradd --create-home --uid 10001 ichnos
USER ichnos
WORKDIR /work
ENTRYPOINT ["ichnos"]
COPY --from=builder /src/target/release/ichnos /usr/local/bin/ichnos
