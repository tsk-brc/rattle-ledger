# syntax=docker/dockerfile:1
#
# Rattleは配布バイナリが無いため、コンパイラをソースからビルドする。初回は数時間〜半日以上かかる。
# Rattleはx86-64のLinuxでしか動かないので、Apple SiliconではRosetta経由のamd64で動かす。
# Rosettaが無い環境(QEMUのエミュレーション)だとさらに何倍も遅くなる。
#
# 公式のブートストラップを、ステージごとに別のRUNで実行する。あるステージを直しても、
# それより前のステージはキャッシュが効く。手順をスクリプトに切り出すと、その1ファイルの変更で全ステージが作り直しになる。

ARG RATTLE_COMMIT=3237c1496bb7566637d2bacf51c67d8c984d4e56

FROM --platform=linux/amd64 ubuntu:24.04 AS base
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
       build-essential ca-certificates curl diffutils file findutils gawk git python3 unzip xz-utils zip \
    && rm -rf /var/lib/apt/lists/*

# ブートストラップの一部は環境変数を消してcargoを呼び、CARGO_HOMEとRUSTUP_HOMEだけを引き継ぐ。
# この2つで置き場所を固定しないと、そこでcargoが見つからない。
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain none

ARG BAZELISK_VERSION=v1.31.0
ARG BAZELISK_SHA256=37c6c243a5a0d2cb6a16a74012c108c47ae9eb5c0455251881e66e7f393a4ce1
RUN curl -fsSL -o /usr/local/bin/bazel \
       https://github.com/bazelbuild/bazelisk/releases/download/${BAZELISK_VERSION}/bazelisk-linux-amd64 \
    && echo "${BAZELISK_SHA256}  /usr/local/bin/bazel" | sha256sum --check \
    && chmod +x /usr/local/bin/bazel

FROM base AS source
ARG RATTLE_COMMIT
WORKDIR /opt/rattle
RUN git init -q . \
    && git remote add origin https://github.com/anthropics/rattle.git \
    && git fetch -q --depth 1 origin "${RATTLE_COMMIT}" \
    && git checkout -q FETCH_HEAD
# AnTTが指定するnightlyと、静的リンク用のmuslを入れる。
RUN cd antt && rustup toolchain install && rustup target add x86_64-unknown-linux-musl
WORKDIR /opt/rattle/rattle
SHELL ["/bin/bash", "-euo", "pipefail", "-c"]
ENV ANTT_CACHE_DIR=/opt/rattle/rattle/build/stage1/antt-cache

FROM source AS stage0
RUN source bootstrap/steps.sh \
    && mkdir -p build/stage{1..4} \
    && build_antt \
    && generate_sources \
    && bootstrap/mounts/generate.sh

FROM stage0 AS stage1
# stdの名前解決はJOB_MEMORYに関係なく17GBを使う。足りないと数時間進んだ後で落ちるので、先に確かめて止める。
ARG SKIP_MEMORY_CHECK=
RUN have=$(awk '/^(MemTotal|SwapTotal):/ { sum += $2 } END { print sum }' /proc/meminfo); \
    if [ "$have" -lt 18000000 ] && [ -z "${SKIP_MEMORY_CHECK}" ]; then \
      echo "error: メモリとスワップの合計が$((have / 1048576))GiBしかない。Docker Desktopで18GiB以上にしてから再実行する。" >&2; \
      exit 1; \
    fi; \
    source bootstrap/steps.sh \
    && compile_with_antt build/stage1/bootstrap

FROM stage1 AS stage2
RUN source bootstrap/steps.sh \
    && compile_with_prover build/stage1/bootstrap build/stage2 \
    && build_image \
    && link build/stage1/bootstrap build/stage2 rattle --image "$image"

FROM stage2 AS stage3
RUN source bootstrap/steps.sh \
    && optimize build/stage2/rattle build/stage3 \
    && link build/stage2/rattle build/stage3 rattle --image "$image"

# 公式手順のステージ5は、ステージ4と同じバイト列になるかの確認だけなので省き、ビルド時間を縮める。
FROM stage3 AS stage4
RUN source bootstrap/steps.sh \
    && optimize build/stage3/rattle build/stage4 -O3 --profile compiler/cli/rattle/profile.txt \
    && link build/stage3/rattle build/stage4 rattle --image "$image" \
    && sha256sum build/stage4/rattle

# 途中のステージの生成物は大きいので持ち込まず、ソースとコンパイラだけにする。
FROM source AS toolchain
COPY --from=stage4 /opt/rattle/rattle/build/stage4/rattle /opt/rattle/rattle/build/rattle
# Bazelの依存の取得と、AnTTのビルド・標準ライブラリの証明検査をここで済ませる。
# アプリは同じワークスペースの中でビルドするので、この結果がそのまま再利用される。
# bazel shutdownは付けない。このコンテナの中ではサーバーを止めきれずにエラーで終わる。RUNが終われば、サーバーも一緒に止まる。
RUN bazel build //library/std

# GHCRは、sourceのラベルでパッケージをこのリポジトリに紐付ける。
# ラベルはRUNより後に置く。前に置くと、ラベルを変えただけで標準ライブラリのビルドと検査がやり直しになる。
# versionはベースのubuntuの値を引き継いでしまうので、Rattleのコミットで上書きする。
ARG RATTLE_COMMIT
LABEL org.opencontainers.image.source="https://github.com/tsk-brc/rattle-ledger" \
      org.opencontainers.image.description="rattle-ledgerのビルドに使う、Rattleのコンパイラと証明を検査済みの標準ライブラリ" \
      org.opencontainers.image.version="${RATTLE_COMMIT}"
