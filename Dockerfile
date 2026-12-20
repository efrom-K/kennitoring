FROM rust:1.88-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY web ./web
RUN cargo build --locked --release
FROM debian:bookworm-slim AS runtime
# dmidecode: optional type/speed. curl + CA roots: optional HTTPS connectors.
RUN apt-get update && apt-get install -y --no-install-recommends dmidecode curl ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/kennitoring /usr/local/bin/kennitoring
ENV KENNITORING_BIND=0.0.0.0:8050
EXPOSE 8050
ENTRYPOINT ["/usr/local/bin/kennitoring"]

# Explicit opt-in; regular Docker deployments keep the same dependency footprint.
FROM runtime AS libvirt
RUN apt-get update && apt-get install -y --no-install-recommends libvirt-clients && rm -rf /var/lib/apt/lists/*

FROM runtime AS default
