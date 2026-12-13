# Built from the release binaries, not from source: CI unpacks
# lazypock-linux-<arch>.tar.gz here as ./binaries/<arch>/lazypock before
# building, and buildx picks the one matching the target platform.
FROM debian:bookworm-slim

ARG TARGETARCH

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY binaries/${TARGETARCH}/lazypock /usr/local/bin/lazypock

RUN useradd --system --uid 10001 --home-dir /data --create-home lazypock \
    && mkdir -p /data/files \
    && chown -R lazypock:lazypock /data

USER lazypock
WORKDIR /data

# Everything the server writes (state file, uploads) stays on the /data volume.
ENV LAZYPOCK_LISTEN_ADDR=0.0.0.0:8000 \
    LAZYPOCK_GRPC_ADDR=0.0.0.0:7700 \
    LAZYPOCK_STATE_FILE=/data/lazypock-state.json \
    LAZYPOCK_FILES_DIR=/data/files \
    LAZYPOCK_LOG_FORMAT=json

EXPOSE 8000 7700

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD ["lazypock", "healthcheck"]

ENTRYPOINT ["lazypock"]
CMD ["serve"]
