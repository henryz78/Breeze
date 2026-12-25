# syntax=docker/dockerfile:1
# Breeze 自托管镜像：breeze-server + Flutter Web。用法见 docs/self-hosting.md。

# ---- Web 端 ----
# 产物与 CPU 架构无关，始终在构建机的架构上编译。
FROM --platform=$BUILDPLATFORM debian:bookworm-slim AS web
ARG FLUTTER_VERSION=3.50.0
RUN apt-get update \
    && apt-get install -y --no-install-recommends brotli ca-certificates curl git python3 unzip xz-utils \
    && rm -rf /var/lib/apt/lists/*
RUN git clone --depth 1 --branch "$FLUTTER_VERSION" https://github.com/flutter/flutter.git /opt/flutter
ENV PATH=/opt/flutter/bin:$PATH
RUN flutter config --no-analytics && flutter precache --web --no-android --no-ios

WORKDIR /src
COPY pubspec.yaml pubspec.lock ./
COPY packages packages
COPY third_party third_party
RUN flutter pub get --enforce-lockfile
COPY script/web script/web
RUN python3 script/web/fetch_fonts.py /fonts

COPY .env.proxy slang.yaml ./
COPY asset asset
COPY web web
COPY lib lib
RUN flutter build web --wasm --release --no-web-resources-cdn \
    && script/web/package.sh build/web /fonts

# ---- 服务端 ----
FROM rust:1.96.1-slim-bookworm AS server
# rust-toolchain.toml 里还有 App 各平台的编译目标，这里只需要本机的。
ENV RUSTUP_TOOLCHAIN=1.96.1 CARGO_PROFILE_RELEASE_STRIP=true
RUN apt-get update \
    && apt-get install -y --no-install-recommends clang cmake g++ libclang-dev make \
    && rm -rf /var/lib/apt/lists/*
ARG TARGETARCH
WORKDIR /src/rust
COPY rust .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/target,id=breeze-target-$TARGETARCH \
    CARGO_TARGET_DIR=/target cargo build --release --locked -p breeze-server \
    && cp /target/release/breeze-server /breeze-server

# ---- 运行 ----
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home breeze \
    && install -d -o breeze -g breeze /data
COPY --from=server /breeze-server /usr/local/bin/breeze-server
COPY --from=web /src/build/web /app/web
ENV BREEZE_DATA_DIR=/data BREEZE_WEB_DIR=/app/web BREEZE_PORT=8080
USER breeze
VOLUME /data
EXPOSE 8080
HEALTHCHECK --start-period=10s CMD ["bash", "-c", \
    "exec 3<>/dev/tcp/127.0.0.1/$BREEZE_PORT && printf 'GET /api/v1/health HTTP/1.0\\r\\n\\r\\n' >&3 && grep -q '200 OK' <&3"]
CMD ["breeze-server"]
