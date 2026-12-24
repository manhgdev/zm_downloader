# Public web server: `docker build -t zm . && docker run -p 8080:8080 -v zm-data:/data zm`
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --locked --release -p zm-server

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --create-home zm \
 && mkdir /data && chown zm /data
COPY --from=build /src/target/release/zm-server /usr/local/bin/zm-server
COPY apps/web /app/web
USER zm
ENV ZM_BIND=0.0.0.0:8080 ZM_WEB_DIR=/app/web ZM_DATA_DIR=/data
VOLUME /data
EXPOSE 8080
# Behind a reverse proxy that sets X-Forwarded-For, also set ZM_TRUST_PROXY=1.
CMD ["zm-server"]
