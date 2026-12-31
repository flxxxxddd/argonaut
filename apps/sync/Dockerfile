FROM rust:1-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /src
# from the root of the repository: docker build -f apps/sync/Dockerfile .
COPY . .
RUN cargo build --release --locked -p argonaut-sync

FROM alpine:3
RUN adduser -D -H -u 10001 argonaut && mkdir /data && chown argonaut /data
COPY --from=build /src/target/release/argonaut-sync /usr/local/bin/
USER argonaut
ENV DATA_DIR=/data PORT=8080
VOLUME /data
EXPOSE 8080
HEALTHCHECK CMD wget -qO- http://127.0.0.1:8080/healthz >/dev/null || exit 1
CMD ["argonaut-sync"]
