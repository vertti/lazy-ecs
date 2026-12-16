FROM --platform=$BUILDPLATFORM alpine:3.25.1@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e AS certs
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
