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
# 与 CNB 官方默认环境同版本：升级前先确认 cnb-welcome / coding-copilot 扩展仍兼容
ARG CODE_SERVER_VERSION=4.138.0

ENV LANG=C.UTF-8 \
    LANGUAGE=C.UTF-8 \
    LC_ALL=C.UTF-8 \
    SHELL=/usr/bin/zsh \
    ANDROID_SDK_ROOT=${ANDROID_SDK_ROOT} \
    ANDROID_HOME=${ANDROID_SDK_ROOT} \
    ANDROID_NDK_HOME=${ANDROID_SDK_ROOT}/ndk/${ANDROID_NDK_VERSION} \
    JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64 \
    CARGO_HOME=/root/.cargo \
    RUSTUP_HOME=/usr/local/rustup \
    PATH=/usr/lib/jvm/java-17-openjdk-amd64/bin:${ANDROID_SDK_ROOT}/cmdline-tools/latest/bin:${ANDROID_SDK_ROOT}/platform-tools:/root/.cargo/bin:${PATH}

RUN apt-get update && apt-get install -y --no-install-recommends \
        bind9-dnsutils \
        build-essential \
        ca-certificates \
        curl \
        gettext-base \
        git \
        git-lfs \
        gnupg \
        htop \
        jq \
        libssl-dev \
        locales \
        lsof \
        net-tools \
        openjdk-17-jdk-headless \
        openssh-server \
        pkg-config \
        python3 \
        python-is-python3 \
        rsync \
        unzip \
        vim \
        wget \
        xz-utils \
        zip \
        zsh \
        zsh-autosuggestions \
        zsh-syntax-highlighting \
    && sed -i 's/^# *\(zh_CN.UTF-8\)/\1/; s/^# *\(en_US.UTF-8\)/\1/' /etc/locale.gen \
    && locale-gen \
    && ln -sf /bin/bash /bin/sh \
    && git lfs install --system \
    && ( grep -qx /usr/bin/zsh /etc/shells || echo /usr/bin/zsh >> /etc/shells ) \
    && chsh -s /usr/bin/zsh root \
    && rm -rf /var/lib/apt/lists/*

# Node 24 LTS：Expo SDK 58 要求 ^22.13.0 || ^24.3.0 || >=26.0.0，不支持奇数线
RUN curl -fsSL "https://deb.nodesource.com/setup_${NODE_MAJOR}.x" | bash - \
    && apt-get install -y --no-install-recommends nodejs \
    && rm -rf /var/lib/apt/lists/* \
    && node --version \
    && npm --version

# uv：Python 包与虚拟环境管理；Python 3.12 由系统 python3 提供，这里只补 uv 本体
ENV UV_INSTALL_DIR=/usr/local/bin
RUN curl -LsSf https://astral.sh/uv/install.sh | sh \
    && uv --version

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

# code-server：装好后走单容器模式，WebIDE 与开发环境同容器；装不上时 CNB 会退化为双容器模式
RUN curl -fsSL https://code-server.dev/install.sh | sh -s -- --version "${CODE_SERVER_VERSION}" \
    && code-server --version

# WebIDE 插件（来自 Open VSX）：
#   cnbcool.cnb-welcome           CNB 助手（状态栏、资源监控、关闭安全检查）
#   tencent-cloud.coding-copilot  CodeBuddy 侧边栏；缺了就没有 AI 面板
#   rust-lang.rust-analyzer       engine/ 的 Rust 补全
#   redhat.vscode-yaml            .cnb.yml / workflows 的 schema 校验
#   mhutchie.git-graph            分支历史图（比命令行看 rebase 直观）
# 这里刻意不加 `|| true`：插件缺失应当让构建失败，而不是悄悄产出一个残缺镜像
RUN code-server --install-extension cnbcool.cnb-welcome \
    && code-server --install-extension tencent-cloud.coding-copilot \
    && code-server --install-extension rust-lang.rust-analyzer \
    && code-server --install-extension redhat.vscode-yaml \
    && code-server --install-extension mhutchie.git-graph

# CodeBuddy Code CLI：CNB 门户的「CodeBuddy Web」入口要求镜像内有 codebuddy 且 >= 2.137.0，
# 缺了入口按钮直接不展示（包很大，约 230MB 解包体积，构建会多花一两分钟）
# cnb-cli：终端里查流水线日志与制品，省得每次开网页
RUN npm install -g @tencent-ai/codebuddy-code@latest @cnbcool/cnb-cli@latest \
    && npm ls -g --depth=0

# 编辑器 Machine 级默认配置：WebIDE 与 Remote-SSH 两端共用同一份（内容见 .ide/settings.json）
COPY settings.json /root/.local/share/code-server/Machine/settings.json
COPY settings.json /root/.vscode-server/data/Machine/settings.json

# 交互式 shell：zsh + 自动建议 + 语法高亮 + git 别名（内容见 .ide/zshrc）
# code-server 的集成终端在 Linux 上按 process.env.SHELL 选默认 shell，上面已设为 zsh
COPY zshrc /root/.zshrc
RUN zsh -n /root/.zshrc

WORKDIR /workspace
