FROM --platform=$BUILDPLATFORM alpine:3.25.0@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc AS certs
RUN apk add --no-cache ca-certificates && mkdir /home-lazyecs

FROM scratch
ARG TARGETARCH
# rustls-native-certs reads /etc/ssl/certs/ca-certificates.crt on Linux
COPY --from=certs /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=certs --chown=1000:1000 /home-lazyecs /home/lazyecs
COPY --chmod=755 docker-ctx/${TARGETARCH}/lazy-ecs /usr/local/bin/lazy-ecs
COPY LICENSE /usr/share/licenses/lazy-ecs/LICENSE
ENV HOME=/home/lazyecs
USER 1000:1000
ENTRYPOINT ["/usr/local/bin/lazy-ecs"]
