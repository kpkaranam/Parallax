FROM rust:1-bookworm AS build
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends \
    libssl3 \
    ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=build /app/target/release/parallax /usr/local/bin/parallax
EXPOSE 8080
CMD ["parallax"]
