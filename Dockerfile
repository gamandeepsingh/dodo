FROM rust:slim AS builder

RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
COPY invoice-service/Cargo.toml invoice-service/Cargo.toml
COPY mock-psp/Cargo.toml mock-psp/Cargo.toml

RUN mkdir -p invoice-service/src mock-psp/src && \
    echo 'fn main(){}' > invoice-service/src/main.rs && \
    echo 'fn main(){}' > mock-psp/src/main.rs && \
    cargo build --release --bin invoice-service 2>/dev/null || true && \
    rm -rf invoice-service/src mock-psp/src

COPY invoice-service/src invoice-service/src
COPY mock-psp/src mock-psp/src
COPY migrations migrations

RUN touch invoice-service/src/main.rs && \
    cargo build --release --bin invoice-service

FROM debian:bookworm-slim AS runtime

RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/invoice-service /app/invoice-service
COPY --from=builder /app/migrations /app/migrations

EXPOSE 3000
CMD ["/app/invoice-service"]
