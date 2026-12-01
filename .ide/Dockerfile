# AAO Player · CNB 云原生开发镜像
#
# 由 .cnb.yml 在 main 分支且 .ide/** 变更时自动构建并推送：
#   ${CNB_DOCKER_REGISTRY}/${CNB_REPO_SLUG_LOWERCASE}/dev-env:latest
#
# 版本口径与 scripts/bootstrap.sh、rust-toolchain.toml、.nvmrc 保持一致；
# 改这里的版本必须同步改那两处，否则云端与 Windows 会漂移。
FROM ubuntu:24.04

ARG DEBIAN_FRONTEND=noninteractive
ARG NODE_MAJOR=24
ARG ANDROID_SDK_ROOT=/opt/android-sdk
ARG ANDROID_CMDLINE_TOOLS=15859902
# RN 0.88.1 / Expo SDK 58 的实际 pin：compileSdk 37 / build-tools 37.0.0 / NDK 27.1.12297006
# 注意：API 37 的 SDK 包名带次版本号，是 platforms;android-37.0
ARG ANDROID_PLATFORM=android-37.0
ARG ANDROID_BUILD_TOOLS=37.0.0
ARG ANDROID_NDK_VERSION=27.1.12297006
# AGP 9.2.1 的默认 CMake 版本（已从 AGP 包内常量核对）
ARG ANDROID_CMAKE_VERSION=3.22.1

ENV LANG=C.UTF-8 \
    LANGUAGE=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    ANDROID_SDK_ROOT=${ANDROID_SDK_ROOT} \
    ANDROID_HOME=${ANDROID_SDK_ROOT} \
    ANDROID_NDK_HOME=${ANDROID_SDK_ROOT}/ndk/${ANDROID_NDK_VERSION} \
    JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64 \
    CARGO_HOME=/root/.cargo \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/lib/jvm/java-17-openjdk-amd64/bin:${ANDROID_SDK_ROOT}/cmdline-tools/latest/bin:${ANDROID_SDK_ROOT}/platform-tools:/root/.cargo/bin:${PATH}

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        git \
        gnupg \
        jq \
        libssl-dev \
        openjdk-17-jdk-headless \
        openssh-server \
        pkg-config \
        python3 \
        unzip \
        wget \
        xz-utils \
        zip \
    && rm -rf /var/lib/apt/lists/*

# Node 24 LTS：Expo SDK 58 要求 ^22.13.0 || ^24.3.0 || >=26.0.0，不支持奇数线
RUN curl -fsSL "https://deb.nodesource.com/setup_${NODE_MAJOR}.x" | bash - \
    && apt-get install -y --no-install-recommends nodejs \
    && rm -rf /var/lib/apt/lists/* \
    && node --version \
    && npm --version

# Rust stable + 四个 Android target + cargo-ndk
RUN curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --profile minimal --default-toolchain stable \
    && rustup component add clippy rustfmt \
    && rustup target add \
        aarch64-linux-android \
        armv7-linux-androideabi \
        x86_64-linux-android \
        i686-linux-android \
    && cargo install cargo-ndk --locked

# Android 命令行工具；dl.google.com 不可达时回退腾讯云镜像
RUN mkdir -p "${ANDROID_SDK_ROOT}/cmdline-tools" \
    && cd "${ANDROID_SDK_ROOT}/cmdline-tools" \
    && ( curl -fL -o cmdline-tools.zip "https://dl.google.com/android/repository/commandlinetools-linux-${ANDROID_CMDLINE_TOOLS}_latest.zip" \
         || curl -fL -o cmdline-tools.zip "https://mirrors.cloud.tencent.com/AndroidSDK/commandlinetools-linux-${ANDROID_CMDLINE_TOOLS}_latest.zip" ) \
    && unzip -q cmdline-tools.zip -d tmp \
    && mv tmp/cmdline-tools latest \
    && rm -rf cmdline-tools.zip tmp

RUN yes | sdkmanager --licenses > /dev/null \
    && sdkmanager --install \
        "platform-tools" \
        "platforms;${ANDROID_PLATFORM}" \
        "build-tools;${ANDROID_BUILD_TOOLS}" \
        "ndk;${ANDROID_NDK_VERSION}" \
        "cmake;${ANDROID_CMAKE_VERSION}"

# code-server：单容器模式启动云原生开发环境；安装失败会退化为双容器模式，不阻断构建
RUN ( curl -fsSL https://code-server.dev/install.sh | sh || true ) \
    && ( code-server --install-extension cnbcool.cnb-welcome || true ) \
    && ( code-server --install-extension rust-lang.rust-analyzer || true )

WORKDIR /workspace
