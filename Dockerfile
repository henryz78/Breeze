# syntax=docker/dockerfile:1
# Breeze 自托管镜像：breeze-server + Flutter Web。用法见 docs/self-hosting.md。

# ---- Web 端 ----
# 产物与 CPU 架构无关，始终在构建机的架构上编译。
FROM --platform=$BUILDPLATFORM debian:bookworm-slim AS web-build
# 与 .fvmrc 保持一致。3.50.0 有缺陷，网页文字会错位甚至卡死（flutter/flutter#193695）。
ARG FLUTTER_VERSION=3.50.3
RUN apt-get update \
    && apt-get install -y --no-install-recommends brotli ca-certificates curl git python3 python3-pip unzip xz-utils \
    && rm -rf /var/lib/apt/lists/*
RUN git clone --depth 1 --branch "$FLUTTER_VERSION" https://github.com/flutter/flutter.git /opt/flutter
ENV PATH=/opt/flutter/bin:$PATH
RUN flutter config --no-analytics && flutter precache --web --no-android --no-ios

# 裁剪中文字体用；Debian 自带的 fonttools 太旧，读不了 Google 的 woff2。
RUN pip install --no-cache-dir --break-system-packages fonttools==4.68.0 brotli==1.2.1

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

# 只含网页文件。CI 只编译一次，再用 `--build-context web=<目录>` 给各架构共用。
FROM scratch AS web
COPY --from=web-build /src/build/web /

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
# 只带服务端依赖的动态库、根证书、时区和一份 busybox（排查问题用的 sh、rm 等命令），
# 比直接用 debian:bookworm-slim 小约 70 MB。
FROM debian:bookworm-slim AS rootfs
RUN apt-get update \
    && apt-get install -y --no-install-recommends busybox-static ca-certificates tzdata
COPY --from=server /breeze-server /rootfs/usr/local/bin/breeze-server
RUN cd /rootfs \
    && mkdir -p bin etc/ssl/certs usr/share \
    && ldd usr/local/bin/breeze-server | grep -o '/[^ ]*' | xargs cp -L --parents -t . \
    && cp /bin/busybox bin/ \
    && chroot . /bin/busybox --install -s /bin \
    && cp /etc/ssl/certs/ca-certificates.crt etc/ssl/certs/ \
    && cp -r /usr/share/zoneinfo usr/share/ \
    && echo 'breeze:x:1000:1000::/data:/bin/sh' > etc/passwd \
    && echo 'breeze:x:1000:' > etc/group \
    && echo 'hosts: files dns' > etc/nsswitch.conf \
    && install -d -m 1777 tmp \
    && install -d -o 1000 -g 1000 data

FROM scratch
COPY --from=rootfs /rootfs /
COPY --from=web / /app/web
ENV BREEZE_DATA_DIR=/data BREEZE_WEB_DIR=/app/web BREEZE_PORT=8080
USER breeze
VOLUME /data
EXPOSE 8080
HEALTHCHECK --start-period=10s CMD wget -q -O /dev/null "http://127.0.0.1:$BREEZE_PORT/api/v1/health"
CMD ["breeze-server"]
