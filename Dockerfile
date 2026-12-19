# syntax=docker/dockerfile:1
#
# FROM toolchainは、Composeが渡すビルドコンテキスト(rattle-toolchainのイメージ)を指す。
# docker buildで直接ビルドするときは、`--build-context toolchain=docker-image://rattle-toolchain:latest`が要る。

FROM toolchain AS build
# Rattleのワークスペースの中に置いてビルドする。外のBazelモジュールからだと、
# AnTTのビルドに要るRustのnightlyツールチェーンを、こちらで別に登録しなければならない。
COPY crates /opt/rattle/rattle/rattle_ledger/crates
RUN bazel build //rattle_ledger/crates/server \
    && bazel test //rattle_ledger/crates/... \
    && install -D bazel-bin/rattle_ledger/crates/server/server /out/server

FROM --platform=linux/amd64 busybox:1.37
COPY --from=build /out/server /app/server
COPY web /app/web
# 名前付きボリュームは初回にこのフォルダの所有者を引き継ぐので、root以外でも書き込める。
RUN mkdir /data && chown 65534:65534 /data
USER 65534:65534
ENV PORT=8080 DATA_DIR=/data WEB_DIR=/app/web
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
    CMD wget -q -O /dev/null http://127.0.0.1:8080/api/health || exit 1
ENTRYPOINT ["/app/server"]
