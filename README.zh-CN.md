# ibx

📖 **文档**: [English](README.md) | [简体中文](README.zh-CN.md)

> 快速、轻依赖的 **Docker buildx 助手**

`ibx` 封装了 `docker buildx`，让构建、推送、导出镜像变得省心：合理的默认值、
本地分层缓存、跟随 git 的镜像标签、友好的 `doctor` 体检，以及一等一的 shell
补全。

```
$ ibx init --name my-svc
$ ibx doctor
$ ibx build --cache
$ ibx push --registry docker.io/me --latest
```

---

## 安装

### 1. 预编译二进制（推荐）

从 [Releases](https://github.com/persiliao/ibx/releases) 页面下载对应平台的
二进制并放到 `PATH` 上：

```bash
# 示例：Linux x86_64
curl -L https://github.com/persiliao/ibx/releases/latest/download/ibx-linux-x86_64.tar.gz \
  | tar -xz -C /usr/local/bin ibx
chmod +x /usr/local/bin/ibx
```

每个 release 都会发布 Linux、macOS、Windows 的 `x86_64` **和** `aarch64`
构建（Windows 产物是内含 `ibx.exe` 的 `.zip`），并附带覆盖全部文件的
`SHA256SUMS.txt`：

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
```

每个 Linux 平台都会发布两份产物：`ibx-linux-<arch>` 需要 **glibc 2.17+**
（RHEL/CentOS 7，2014 年，以及之后的一切发行版），而 `ibx-linux-<arch>-musl`
完全静态，运行期不依赖任何东西。如果较老的机器拒绝运行默认构建：

```
ibx: /lib64/libc.so.6: version `GLIBC_2.28' not found (required by ibx)
```

请改装静态产物：

```bash
curl -L https://github.com/persiliao/ibx/releases/latest/download/ibx-linux-x86_64-musl.tar.gz \
  | tar -xz -C /usr/local/bin ibx
chmod +x /usr/local/bin/ibx
```

### 2. 通过 Cargo 从源码安装

```bash
# 在本仓库内
cargo install --path .
# 或者发布之后：
cargo install ibx
```

### 3. 本地构建

```bash
git clone https://github.com/persiliao/ibx && cd ibx
cargo build --release
./target/release/ibx --help
```

> 需要带 **buildx** 插件的 **Docker**（Docker Desktop 与现代 Docker Engine 已
> 内置）。`ibx` 自身只是调用 Docker CLI。

---

## 二进制体积

`ibx` 以“小”为设计目标。release 二进制约 **575 KB**（已 strip，`aarch64`
macOS）——大致是同功能默认 `cargo build --release` 产物的一半。功能一个不少，
去掉的只是无用重量。

保持小巧的手段：

- **release profile**（`Cargo.toml`）——体积优先的优化：
  ```toml
  [profile.release]
  opt-level = "z"   # 以体积为目标优化
  lto = true        # 全程序链接期优化
  codegen-units = 1 # 更充分的优化
  panic = "abort"   # 丢掉展开表（在 macOS 上占比很大）
  strip = true      # 去掉调试符号
  ```
- **最小依赖** —— `clap` 以 `default-features = false` 引入（只启用 `derive`、
  `std`、`help`、`usage`、`error-context`）；不使用 `cargo` feature。
- **不引重型 crate** —— `colored`（改为内联 ANSI + `IsTerminal`）、`dotenvy`
  （改为内置的极简 `.ibx` 解析器）、`chrono`（改为基于 `libc` 的本地时钟工具，
  因为 `libc` 本来就要用）都已移除。

还想更小？两个可选的进阶步骤（默认不启用，以保证在稳定版 Rust 上可复现构建）：

1. **UPX** —— 就地压缩构建产物：
   ```bash
   upx --best --lzma target/release/ibx
   ```
   通常能把磁盘体积压到 200 KB 左右（加载时解压）。
2. **Nightly `build-std` + `panic = "abort"`** —— 连同标准库一起以无展开方式
   重建，可再省 100–200 KB。

---

## 跨平台构建

`ibx` 提供了 `make` 目标与 `cargo` 别名，让你在一台机器上就能构建所有常见部署
目标。

### 一次性准备

交叉编译使用 [`cargo-zigbuild`](https://github.com/rust-cross/cargo-zigbuild)
+ [Zig](https://ziglang.org) 作为交叉链接器/编译器（无需为每个目标安装工具链）：

```bash
make zigbuild-install        # cargo install cargo-zigbuild（并提示如何装 Zig）
# macOS : brew install zig
# Linux : apt-get install zig -y
make targets                 # rustup target add（所有交叉目标）
```

> **注意：** rustup 管理的 `cargo` 必须在 `PATH` 最前面（`Makefile` 已自动处理）。
> 如果被 Homebrew/系统的 `cargo` 覆盖，交叉目标的 std 会找不到。

### 构建快捷命令

```bash
make build              # 当前主机的 release 构建
make build-macos        # universal macOS 二进制（arm64 + x86_64）-> dist/ibx
make build-linux        # x86_64 + aarch64 Linux（glibc >= 2.17）
make build-linux-musl   # x86_64 + aarch64 Linux（静态 musl，随处可发）
make build-windows      # x86_64 Windows（mingw；发布产物用的是 MSVC）
make check-linux        # 校验 Linux 二进制的 libc 兼容性
make build-all          # 以上全部
```

也可以使用等价的 `cargo` 别名（如 `cargo build-macos-arm64`、
`cargo build-linux-x86_64`、`cargo build-windows-x86_64`）。

### glibc 基线

不指定基线的 `zigbuild` 会把 Linux 二进制链接到较新的 glibc，结果在老发行版上
启动即挂：

```
ibx: /lib64/libc.so.6: version `GLIBC_2.28' not found (required by ibx)
```

因此 `make build-linux` 会给 `cargo-zigbuild` 传一个带版本的目标
（`x86_64-unknown-linux-gnu.2.17`），把基线钉在 **2.17** —— 即 manylinux2014
的下限，也就是 RHEL/CentOS 7 及以后。这个下限是变量，抬高它是显式行为而非意外：

```bash
make build-linux LINUX_GLIBC=2.28   # 有意放弃 RHEL 7 支持
```

两个 Linux 目标最后都会跑 `tools/check-linux.sh`，release workflow 对每个产物
也执行同样的检查，所以一旦回退，失败的是构建而不是某个人的终端：

```
OK   target/x86_64-unknown-linux-gnu/release/ibx needs glibc >= 2.16 (baseline 2.17)
OK   target/aarch64-unknown-linux-gnu/release/ibx needs glibc >= 2.17 (baseline 2.17)
OK   target/x86_64-unknown-linux-musl/release/ibx is statically linked (no libc dependency)
```

### 支持的目标

| 平台 | 目标三元组 | 说明 |
|---|---|---|
| macOS | `aarch64-apple-darwin`、`x86_64-apple-darwin` | `make build-macos` 用 lipo 把两者合并为 `dist/ibx` |
| Linux（glibc） | `x86_64-unknown-linux-gnu`、`aarch64-unknown-linux-gnu` | 需要 glibc >= 2.17（`LINUX_GLIBC`） |
| Linux（静态） | `x86_64-unknown-linux-musl`、`aarch64-unknown-linux-musl` | 运行期不依赖 libc；用于连 glibc 2.17 都没有的老机器 |
| Windows | `x86_64-pc-windows-msvc`、`aarch64-pc-windows-msvc` | 在 Windows runner 上构建；`make build-windows` 交叉出来的 mingw（`windows-gnu`）二进制仅用于本地 |

**Windows 说明。** `ibx.exe` 只是去调用 `docker`，因此需要 Docker (Desktop)
在 `PATH` 中。仅 Unix 可用的部分已按平台加保护：`ibx config user` 仍然只在
Linux 可用；`ibx config daemon` 修改 Docker Desktop 的
`%APPDATA%\Docker\settings.json`；`ibx completions` 的自动安装只覆盖 zsh、
bash、fish，Windows 请用 `ibx completions powershell --print` 自行放置脚本。

### 发布产物

`make build-all` 只是把 `dist/` 填满；真正给大家下载的产物来自 Release
workflow（`.github/workflows/release.yml`），它先把整个矩阵构建通过，再一次性发布：

```bash
git tag v20261207.1 && git push origin v20261207.1   # 全量构建后发布
```

标签就是版本号。workflow 在编译前把它写进每一个二进制，下载后
`ibx --version` 输出的就是这次发布的标签；对不上的话，冒烟测试会直接让发布
失败。Cargo 只接受 `MAJOR.MINOR.PATCH`，因此位数不足的标签会补 `.0`
（`v20261207.1` → `20261207.1.0`），完整的 semver 标签则原样使用；
`Cargo.toml` 里的版本只是本地构建的占位值，不会随产物发布出去。

同一个 workflow 也能手动执行 —— Actions → Release → Run workflow —— 用来预演：
选好分支、填好版本号，**Publish** 不勾选时只构建并打包（产物汇总在
`release-bundle` 里，含 `SHA256SUMS.txt`），不开 Release；勾选 **Publish** 就会用你
填的版本号开 Release，标签打在所构建的那个 commit 上，所以请从真正要发布的分支
触发。

---

## Shell 补全

`ibx` 能为主流 shell 生成补全脚本，并可以直接帮你装好。不带 shell 参数时，它会
从 `$SHELL` 自动识别当前 shell，把脚本写到标准位置，并接入你的 shell rc，对新
开的终端立即生效：

```bash
ibx completions                 # 识别 $SHELL，安装并启用
ibx completions zsh             # 显式指定 shell
ibx completions zsh --print     # 只输出到 stdout（不安装）

# 安装器对各 shell 的行为：
#   zsh    → ~/.zsh/completions/_ibx（向 ~/.zshrc 前置 fpath）
#   bash   → macOS: $(brew --prefix)/share/bash-completion/completions/ibx
#            Linux: ~/.local/share/bash-completion/completions/ibx
#   fish   → ~/.config/fish/completions/ibx.fish（自动加载）
# 想让当前会话生效，执行 `exec zsh` / `source ~/.bashrc`。
```

手工/一次性用法依然支持：

```bash
ibx completions zsh --print > ~/.zfunc/_ibx
source <(ibx completions bash)
ibx completions elvish
ibx completions powershell
```

---

## 快速上手

```bash
# 1. 在当前项目里生成配置
ibx init --name my-svc

# 2. 校验环境
ibx doctor

# 3. 本地构建并加载进 Docker daemon
ibx build --cache

# 4. 推送到镜像仓库
ibx push --registry docker.io/you --latest

# 5. 不推送，导出为可移植的 tar
ibx tar ./my-svc.tar --platform linux/amd64
```

---

## 命令

| 命令 | 别名 | 说明 |
|---|---|---|
| `build`  | `load`、`l` | 本地构建镜像并加载进 Docker daemon |
| `push`   | `p` | 构建**并**推送到镜像仓库（多平台） |
| `tar`    | `t` | 构建并导出为 `.tar` 文件（覆盖多个平台时为 OCI layout） |
| `test`   | `preview` | 以 dry-run 方式预览所有构建输出（build / push / tar）与 `prune`，不构建也不推送 |
| `run`    | — | 本地构建后 `docker run` 一下，做冒烟测试；`--` 之后的参数会放在镜像名之前交给 `docker run`，用于配置容器 |
| `pull`   | — | `docker pull` 所有本地已知的镜像 |
| `clean`  | — | 清理悬空镜像 |
| `prune`  | — | 清理 buildx 构建缓存（`docker buildx prune`） |
| `builder` | `create` / `rebuild` | 管理 buildx builder；可配置 BuildKit 自动 GC / 缓存上限。`ibx builder`（不带子命令）= 创建或切换；`ibx builder rebuild`（别名 `ibx builder rb`）先删除再重建 |
| `inspect`| — | 查看 `multi` builder（`docker buildx inspect`） |
| `ls`     | — | 列出 buildx builder（`docker buildx ls`） |
| `bake`   | — | 执行 bake 目标（`docker buildx bake`，参数透传） |
| `promote`| — | 拉取镜像、重新打标签并推送到另一引用 |
| `scan`   | — | 扫描镜像漏洞（`docker scout`） |
| `init`   | — | 生成 `.ibx` 配置文件 |
| `doctor` | — | 检查 Docker / buildx / 配置健康度，并列出构建真正使用的参数 |
| `config` | `user` / `daemon` / `all` | Docker 主机配置助手：`ibx config user`（仅 Linux）把当前用户加入 `docker` 组；`ibx config daemon` 修改常用 daemon 参数（`--registry-mirror`、`--insecure-registry`、`--data-root`、`--log-driver`、`--log-max-size`、`--log-max-file`、`--dns`、`--storage-driver`、`--cgroup-driver`），支持 **Linux、macOS 与 Windows** —— Linux 改 `/etc/docker/daemon.json`，macOS/Windows 改 Docker Desktop 的 `settings.json`；`ibx config`（不带子命令）两者都执行 |
| `completions` | — | 安装 shell 补全脚本（自动识别 `$SHELL`；`--print` 输出到标准输出） |
| `compose` | `c` | 依据 `.ibx` 生成最佳实践的 `docker-compose.yml`，并一键更新/重建服务（`init` / `up` / `down`；默认 `up`） |
| `help`   | — | 查看帮助（也可用 `--help`） |

`build` / `push` / `tar` / `run` / `test` 会先执行一次只读的 `doctor` 预检，环境不健康就中止，
因此连不构建任何东西的 `ibx test` 也需要一个可访问的 Docker daemon。这次预检同时会列出构建
真正使用的参数（见[查看构建真正使用的参数](#查看构建真正使用的参数)）。

命令组（`builder`、`compose`、`config`）的选项写在子命令前后都可以：`ibx compose --file prod.yml up`
等价于 `ibx compose up -f prod.yml`；两处都写时以子命令后面的为准。

### 通用构建选项

以下选项适用于 `build`、`push`、`tar` 和 `run`。

**命名与打标签**

| 参数 | 含义 |
|---|---|
| `--name <NAME>` | 覆盖镜像名（否则取 `.ibx` 中的 `IBX_IMAGE_NAME`） |
| `--registry <URL>` | 镜像仓库地址，如 `docker.io`（org/命名空间由 `--org` 单独指定）。**可重复且可用逗号分隔**（如 `--registry a.io,b.io` 或 `--registry a.io --registry b.io`）：同一组标签会推送到列出的每个仓库。覆盖 `IBX_REGISTRY`。 |
| `--tag <TAG>` | 镜像标签；**可重复**且**优先级最高** —— 永远盖过 `IBX_IMAGE_TAG_BRANCH` 与 `IBX_IMAGE_TAG`（默认：当天日期 `YYYYMMDD`） |
| `--latest` | 额外打一个 `:latest` 标签 |
| `--tag-sha` | 额外用 git 短 SHA 打标签 |
| `--tag-branch` | 额外用 `<branch>-<git-sha>` 打标签（仅 git 管理时；斜杠转为 `-`） |
| `--git` | 额外用 `git describe --tags --always` 打标签 |

标签解析顺序为 `--tag` → `IBX_IMAGE_TAG_BRANCH`（按分支，见
[按分支设置镜像标签](#按分支设置镜像标签)）→ `IBX_IMAGE_TAG` → 当天日期；
`--latest` / `--tag-sha` / `--tag-branch` / `--git` 各自是在结果之上**追加**一个
标签，而不是替换它。

**构建输入**

| 参数 | 含义 |
|---|---|
| `-f, --file <PATH>` | Dockerfile 路径 |
| `--context <PATH>` | 构建上下文目录（默认 `.`） |
| `--target <STAGE>` | 多阶段构建中构建到指定阶段 |
| `--build-arg <K=V>` | 构建参数（可重复） |
| `--label <K=V>` | OCI 镜像标签（可重复） |
| `--annotation <K=V>` | OCI annotation（可重复） |
| `--secret <SPEC>` | 构建密钥，如 `id=npm,src=.npmrc`（可重复） |
| `--ssh <SPEC>` | 转发的 SSH agent/密钥，如 `default`（可重复） |
| `--add-host <HOST:IP>` | 额外的 `/etc/hosts` 条目（可重复） |
| `--network <MODE>` | `RUN` 指令的网络模式 |
| `--platform <PLAT>` | 目标平台，逗号分隔。对 `ibx build`（本地加载）会覆盖本机默认值，该模式下 `IBX_IMAGE_PLATFORM` 被忽略。 |

**缓存与输出**

| 参数 | 含义 |
|---|---|
| `--cache` | 启用本地分层缓存（`.buildx-cache`） |
| `--cache-registry <REF>` | 基于仓库的缓存（`type=registry`）——可跨机器/CI 共享。**可重复且可用逗号分隔**（如 `--cache-registry r1,r2`）；每个都会同时作为 `--cache-from` 与 `--cache-to`。 |
| `--cache-gha` | GitHub Actions 缓存后端（`type=gha`） |
| `--no-cache` | 关闭所有构建缓存 |
| `--pull` | 始终尝试拉取更新的基础镜像 |
| `--sbom` | 附加软件物料清单（SBOM） |
| `--provenance` | 附加来源证明（provenance attestation） |
| `--progress <TYPE>` | `auto`（默认）、`plain`、`tty`、`rawjson` |
| `-q, --quiet` | 抑制构建输出，只打印镜像 ID |
| `--dry-run` | 打印将要执行的 `docker buildx` 命令，但不执行 |
| `-v, --verbose` | 输出 debug 级日志（全局参数） |

用 `--name` 时完全可以不依赖 `.ibx` 配置：

```bash
ibx build --name my-svc --platform linux/amd64
```

执行前想确切看看会跑什么：

```bash
ibx push --name my-svc --registry docker.io/me \
  --platform linux/amd64,linux/arm64 --latest --tag-sha --dry-run
```

一次构建把**同样的标签推送到多个仓库** —— 逗号分隔或重复传参，例如
`--registry docker.io/me,ghcr.io/me`（或
`--registry docker.io/me --registry ghcr.io/me`）：

```bash
ibx push --name my-svc --registry docker.io/me,ghcr.io/me \
  --platform linux/amd64,linux/arm64 --tag v1 --dry-run
# → -t docker.io/me/my-svc:v1 -t ghcr.io/me/my-svc:v1  (--push)
```

想一次性预览**所有**输出模式（build→load、push、tar）而什么都不构建，用
`ibx test`：

```bash
ibx test --name my-svc --platform linux/amd64 --latest --tag-sha
# → 分别打印每种模式解析出的 docker buildx build 命令，
#   以及对应的 `docker buildx prune` 命令；不会构建也不会清理
ibx test --name my-svc --max-used-space 10gb --min-free-space 15gb
# → 预览出的 prune 命令会带上空间控制参数
```

### 工具型子命令

```bash
ibx run --name my-svc -- --env FOO=bar        # 构建后执行 `docker run --rm --env FOO=bar my-svc:<tag>`
ibx test --name my-svc --platform linux/amd64  # 预览 build/push/tar 命令，不实际构建
ibx prune --all --force                        # 回收 buildx 缓存占用的磁盘
ibx prune --max-used-space 10gb -f             # 清理直到缓存用量 <= 10GB（LRU 淘汰超出部分）
ibx prune --min-free-space 15gb -f             # 清理直到磁盘至少空闲 15GB
ibx prune --reserved-space 5gb -f              # 始终为缓存保留至少 5GB
ibx prune --max-used-space 10gb --min-free-space 15gb -f  # 同时满足：上限 10GB 且空闲 >= 15GB
ibx prune --max-used-space 10gb -f --dry-run     # 只打印 prune 命令，不清理
ibx ls                                          # 列出 builder
ibx inspect                                     # 查看 `multi` builder
ibx bake -f docker-bake.hcl default            # 之后的参数全部透传给 `buildx bake`
ibx promote app:staging docker.io/me/app:prod  # 拉取 → 重打标签 → 推送
ibx scan docker.io/me/app:prod                 # docker scout CVE 扫描
ibx completions                                 # 自动识别 shell 并安装补全
ibx completions zsh --print                      # 仅打印 zsh 补全脚本
```

### 带缓存上限（自动 GC）的 builder 管理

`ibx builder` 是管理 buildx builder 的命令组。不带子命令时创建（或切换到）一个
builder，并在首次创建时生成 `buildkitd.toml`，让 BuildKit 执行自动垃圾回收。
子命令 `create` 与 `rebuild` 接受相同参数：

```bash
# 默认：上限 5GB，为本地/cachemount/git 缓存保留 5GB，48 小时（172800s）过期
ibx builder                                  # 创建或切换（不带子命令）
ibx builder create                           # 显式创建或切换
ibx builder create --name ci --cache-max 8GB --cache-keep-duration 86400

# builder 细节：node 名称、BuildKit 容器网络、申报的平台
ibx builder create --node multi0 --network host --platform linux/amd64,linux/arm64

# 自带 buildkitd.toml
ibx builder create --config ./buildkitd.toml

# GC 配置只在创建时生效；调整上限需要 rebuild
ibx builder rebuild                          # 删除并重建（别名：ibx builder rb）
ibx builder rb --name ci --cache-max 8GB
```

生成的 `buildkitd.toml` 形如：

```toml
debug = false

[worker.oci]
enabled = true
gc = true
gcreservedspace = "5GB"             # --cache-max

[[worker.oci.gcpolicy]]             # --cache-reserved-local + --cache-keep-duration
reservedSpace = "5GB"
keepDuration = 172800
filters = ["type==source.local", "type==exec.cachemount", "type==source.git.checkout"]

[[worker.oci.gcpolicy]]             # 超出上限时裁剪缓存
reservedSpace = "5GB"

[[worker.oci.gcpolicy]]             # 对所有缓存类型的硬上限
all = true
reservedSpace = "5GB"
```

`gcreservedspace` / `reservedSpace` 指的是*为缓存保留的空间*；用量超过该值后，
BuildKit 的 GC 会移除价值较低的内容（过期、本地、cachemount）。GC 配置只在创建
时生效 —— 想改上限需删除并重建 builder。

推荐的 `--cache-max` 上限是 **10GB**。指定更大的值会打印告警，并提醒你这个改动
只有在删除并重建 builder（`docker buildx rm <name>`）后才生效。

创建时 builder 遵循推荐的 `docker-container` 调用方式 —— node 名默认
`<name>0`，平台列表默认取 `IBX_IMAGE_PLATFORM`，并且 bootstrap 是独立的一步，
因此 node 启动失败会被如实报告，而不是让整个创建失败：

```bash
docker buildx create --name multi --driver docker-container \
  --driver-opt network=host --node multi0 --platform linux/amd64,linux/arm64 \
  --config /tmp/ibx-buildkitd.toml
docker buildx use multi
docker buildx inspect --bootstrap multi
```

`network=host` 让 BuildKit 容器与 daemon 处于同一网络，因此在主机上可用的基础
镜像拉取、仓库 mirror 与代理，在 builder 内部同样可用，而不会在它的 NAT 网桥
后面超时。想要隔离网络传 `--network bridge`，传 `--network=` 则省略该 driver
选项；`--no-use` / `--no-bootstrap` 会跳过后两步。`--network` 与 `--platform`
都是 `docker-container` 的选项，换用其他 driver 时会被丢弃。注意这里的
`--network` 配置的是 BuildKit 容器的网络，而 `ibx build` 的 `--network` 配置的是
`RUN` 指令的网络。

### Compose

`ibx compose` 会把你的 `.ibx` 配置转成一份最佳实践的 `docker-compose.yml`，并且
能一条命令刷新运行中的服务。它读取与构建命令相同的配置项（`IBX_IMAGE_NAME`、
`IBX_REGISTRY`、`IBX_IMAGE_TAG`）再加若干 compose 专属项，且每个 CLI 参数都会
覆盖对应的配置项。

| 子命令 | 别名 | 说明 |
|---|---|---|
| `init`  | `gen` | 依据 `.ibx` 生成 `docker-compose.yml`（覆盖前会询问；`--force` 跳过询问） |
| `up`    | `u` | **一键更新：** 文件缺失则先生成，然后 `docker compose pull`，再 `up -d --force-recreate`。未配置镜像仓库时无处可拉，会跳过 pull，直接用本机镜像重建服务 |
| `down`  | — | 停止并移除服务（`docker compose down --remove-orphans`） |

`ibx compose` 不带子命令时默认执行 `up`，所以整条刷新链路就是一条命令：

```bash
ibx compose                     # = ibx compose up：按需生成 → pull → 重建
ibx compose init                # 仅（重新）生成 docker-compose.yml
ibx compose init --ports 8080:80 --volumes ./data:/app/data --env-file .env
ibx compose init --cpu 2.0 --memory 1g   # 覆盖默认的 CPU/内存上限
ibx compose up -f docker-compose.yml
ibx compose down
```

**镜像引用的解析。** compose 的 `image:` 是 `[registry/]name:tag`：registry 取
`IBX_REGISTRY`（或 `--registry`）的**第一个**条目；标签优先用 `--tag`，否则当
`IBX_IMAGE_TAG` 中包含 `latest` 时用 `latest`（常见的滚动更新场景），否则取
`IBX_IMAGE_TAG` 的第一个值。这里**故意不读取** `IBX_IMAGE_TAG_BRANCH`：compose
文件是要入库的产物，它的 `image:` 不应随当前 checkout 的分支而变化。若服务要
跟随最新构建，给镜像打 `:latest`（`ibx push --latest`），生成的 compose 就会引用
`:latest`。

**自动应用的最佳实践：** `restart: unless-stopped`、`init: true`、
`no-new-privileges` 安全选项、有上限的 `json-file` 日志（`max-size: 10m`、
`max-file: 3`）、稳定的项目 `name:`、独立的 `default` 网络、待你填写的注释版
healthcheck 模板，以及通过 `deploy.resources.limits` 设置的**资源上限**（`cpus`
默认 `1.0`，`memory` 默认 `512m`），避免失控容器拖垮主机。已配置的 `ports` /
`volumes` / `env_file` 会生成为生效条目；未配置时则以注释模板形式给出，可自行
取消注释。

compose 专属配置项（均可选）：

| 变量 | 必填 | 默认值 | 说明 |
|---|---|---|---|
| `IBX_COMPOSE_PORTS` | 否 | — | 逗号分隔的 `host:container` 端口映射（如 `8080:80,9090:90`） |
| `IBX_COMPOSE_VOLUMES` | 否 | — | 逗号分隔的卷挂载（如 `./data:/app/data`） |
| `IBX_COMPOSE_ENV_FILE` | 否 | — | 逗号分隔的 env 文件路径，通过 `env_file:` 注入（如 `.env`） |
| `IBX_COMPOSE_CPU` | 否 | `1.0` | CPU 上限（`deploy.resources.limits.cpus`）；可用 `--cpu` 覆盖 |
| `IBX_COMPOSE_MEMORY` | 否 | `512m` | 内存上限（`deploy.resources.limits.memory`）；可用 `--memory` 覆盖 |

---

## 配置

`ibx` 会按以下优先级查找并读取 `.ibx` 配置文件：

1. `${PWD}/.ibx` —— 当前工作目录
2. `<ibx 可执行文件所在目录>/.ibx`
3. `${HOME}/.ibx`

文件名可通过 `IBX_CONFIG` 环境变量覆盖（纯文件名时仍按上述三个位置查找；包含
路径分隔符的值会被直接使用）。`ibx init` 把文件写到当前目录（`--dir <DIR>`
可指定其他目录），且已有配置不会被静默覆盖——会先询问你。不传 `--name` 时，
镜像名取自 git 仓库目录名（规范化为合法的仓库名），不在仓库中则回退为 `app`。

构建参数**只**来自这个配置文件 —— 绝不读取进程环境变量 —— 且任何匹配的 CLI
参数永远优先。

可识别的变量：

| 变量 | 必填 | 默认值 | 说明 |
|---|---|---|---|
| `IBX_IMAGE_NAME` | **是** | — | 镜像/仓库名 |
| `IBX_REGISTRY` | 否 | — | 镜像仓库地址（如 `docker.io`、`ghcr.io`）；**逗号分隔**即可同时推送多个仓库（如 `docker.io,ghcr.io`）。与 `IBX_ORG` 组合为 `[registry/][org/]name`；可被 `--registry` 覆盖 |
| `IBX_ORG` | 否 | — | 仓库下的组织/命名空间（如 `myuser`）；组合为 `[registry/][org/]name`；可被 `--org` 覆盖 |
| `IBX_IMAGE_TAG` | 否 | 当天日期 | 可被 `--tag` 覆盖；支持逗号分隔的多个标签（如 `1,2,3`） |
| `IBX_IMAGE_TAG_BRANCH` | 否 | — | 按 git 分支决定标签：逗号分隔的 `<pattern>=<tag>` 条目，支持 `*` 通配，最具体的匹配优先，`*` 为兜底；命中时取代 `IBX_IMAGE_TAG`，仍可被 `--tag` 覆盖（见[按分支设置镜像标签](#按分支设置镜像标签)） |
| `IBX_IMAGE_PLATFORM` | push/tar | — | 如 `linux/amd64`；**`ibx build` 会忽略它**（该模式默认使用本机架构，除非显式传 `--platform`） |

### 查看构建真正使用的参数

`ibx doctor`（以及 `build` / `push` / `tar` / `run` / `test` 先跑的同一次预检）会把配置文件
与 CLI 参数、分支映射、ibx 默认值一起解析，然后并列展示每一项的两端结果：

```
$ ibx build --tag v9 --registry ghcr.io
[SUCCESS] Docker daemon is running
[SUCCESS] Docker Buildx is available
[SUCCESS] Config file found: .ibx
[INFO] Effective parameters:
  parameter           config                   effective    source
  IBX_IMAGE_NAME      my-svc                   my-svc       config
* IBX_REGISTRY        docker.io                ghcr.io      --registry
  IBX_ORG             persiliao                persiliao    config
* IBX_IMAGE_TAG       latest                   v9           --tag
* IBX_IMAGE_PLATFORM  linux/amd64,linux/arm64  linux/arm64  host arch (`ibx build` ignores IBX_IMAGE_PLATFORM)
[TIP] Not used by the build: IBX_COMPOSE_CPU, IBX_COMPOSE_PORTS

[SUCCESS] All checks passed!
[INFO] Target image:
  ghcr.io/persiliao/my-svc:v9
```

`config` 列是 `.ibx` 文件里写的值，`effective` 列是最终交给 `docker buildx` 的值。以 `*`
开头的行表示两者不一致 —— 某个命令行参数胜出、分支映射取代了 `IBX_IMAGE_TAG`，或者根本没
配置而由 ibx 默认值补齐 —— `source` 列写明最终生效的是谁。这张表取自拼装构建命令时所用的
同一套解析逻辑，因此不会与真正执行的命令有出入；`ibx test` 则会直接打印拼装好的
`docker buildx build` 命令。

### 按分支设置镜像标签

`IBX_IMAGE_TAG_BRANCH` 从当前 git 分支推导标签，于是一份配置即可覆盖整套
git-flow 模型。值是一串逗号分隔的 `<pattern>=<tag>` 条目；分支名会与每个模式
匹配，`*` 表示任意长度的任意字符（包含 `/`）：

```dotenv
IBX_IMAGE_TAG=latest
IBX_IMAGE_TAG_BRANCH=main=latest,develop=dev,release/*=rc,feature/*=preview,*=snapshot
```

**最具体**的匹配胜出：精确分支名优于任何通配，较长的通配（`release/1.*`）优于
较短的（`release/*`），单独的 `*` 只在其他条目都没命中时生效；具体程度相同的
条目会同时生效。模式同时匹配原始 ref *和* 其 docker 安全的 `-` 形式，所以
`feature/login=x` 与 `feature-login=x` 属于同一条规则。

标签的解析顺序是：`--tag`、分支映射、`IBX_IMAGE_TAG`、当天日期
（`YYYYMMDD`）。没有任何条目命中的分支 —— 以及不在 git 仓库里的构建 —— 仍使用
`IBX_IMAGE_TAG`。`ibx doctor` 的参数表会在 `source` 列标出当前分支命中的条目。

`--latest`、`--tag-sha`、`--tag-branch` 与 `--git` 依然会在映射结果之上追加各自
的额外标签。

> `ibx` **只**转发你在 CLI 上（或通过 `.ibx` 配置 → 显式 `--build-arg`）传入的
> 参数。它**不会**注入 `IBX_PATH` 这类隐式 build-arg。若 Dockerfile 需要，请显式
> 传 `--build-arg`。

`ibx init` 生成的最小 `.ibx`：

```dotenv
# Docker buildx configuration
# Generated by ibx init at 2026-09-12 23:00:00
# Image reference = [IBX_REGISTRY/][IBX_ORG/]IBX_IMAGE_NAME:IBX_IMAGE_TAG

# --- registry ------------------------------------------------------------
# Registry host, e.g. docker.io or ghcr.io. CLI --registry overrides this;
# comma-separated values push to several registries at once. Leave it commented
# out to build/pull from the local Docker daemon only.
# IBX_REGISTRY=docker.io
# Organization / namespace under the registry, e.g. myuser or myteam.
# CLI --org overrides this; only meaningful when a registry is set.
# IBX_ORG=myuser

# --- image ---------------------------------------------------------------
# Image / repository name (required).
IBX_IMAGE_NAME=my-svc

# --- tags ----------------------------------------------------------------
# Default tag(s). CLI --tag overrides this; comma-separated values build several
# tags at once (e.g. 1,2,3). Left unset, ibx tags with today's date (YYYYMMDD).
IBX_IMAGE_TAG=latest
# Tags by git branch, git-flow style: comma-separated <pattern>=<tag> entries
# matched against the current branch, where `*` matches any run of characters.
# The most specific match wins and replaces IBX_IMAGE_TAG above; --tag still wins.
# IBX_IMAGE_TAG_BRANCH=main=latest,develop=dev,release/*=rc,feature/*=preview,*=snapshot

# --- platforms -----------------------------------------------------------
# Target platform(s) for `ibx push` / `ibx tar`, comma-separated. Ignored by
# `ibx build`, which uses the host's native architecture unless --platform is set.
IBX_IMAGE_PLATFORM=linux/amd64,linux/arm64

# --- compose (only read by `ibx compose init`) ----------------------------
# Ports, volumes and env files are comma-separated; CPU and memory become
# deploy.resources.limits (defaults: 1.0 CPU, 512m memory).
# IBX_COMPOSE_PORTS=8080:80,9090:90
# IBX_COMPOSE_VOLUMES=./data:/app/data
# IBX_COMPOSE_ENV_FILE=.env
# IBX_COMPOSE_CPU=1.0
# IBX_COMPOSE_MEMORY=512m
```

`IBX_REGISTRY` 与 `IBX_ORG` 以注释形式写出：它们没有放之四海皆安全默认值，若
默认启用会把所有构建/推送指向一个占位命名空间。需要推送到远端时，取消注释并填值
（或使用 `--registry`/`--org`）。镜像引用按
`[IBX_REGISTRY/][IBX_ORG/]IBX_IMAGE_NAME:IBX_IMAGE_TAG` 拼装（如
`docker.io/myuser/my-svc:latest`）；两者都未设置时，镜像以裸名称引用并保存在本地
Docker daemon 中。

完整选项见 [`.ibx.example`](./.ibx.example)。

---

## 一次构建如何映射到 `docker buildx`

`ibx push --registry docker.io/me --tag v1 --latest` 大致展开为：

```bash
docker buildx build \
  -t "docker.io/me/my-svc:v1" \
  -t "docker.io/me/my-svc:latest" \
  --platform "$IBX_IMAGE_PLATFORM" \
  --push .
```

`--cache` 会加上 `--cache-from`/`--cache-to type=local,...`，并在构建成功后轮转
本地缓存目录，行为与最初的 shell 脚本一致。

`ibx tar` 导出时使用 `--output type=docker,dest=…`，也就是 `docker load` 能读取的
tar 包。但覆盖多个平台的构建不能用这个导出器——buildx 对 manifest list 直接拒绝——
因此 `ibx tar` 会明确提示并改写为 `type=oci`：同样是 `.tar`，内容是 OCI layout，
需用 `podman load -i` 或 `ctr images import --all-platforms` 导入。想要
docker-loadable 的 tar 包，就只传一个 `--platform`。

---

## 开发

```bash
cargo build                 # debug 构建
cargo clippy --all-targets  # 静态检查
cargo fmt --all --check     # 格式检查
cargo test                  # 单元测试（分支→标签解析）
cargo run -- --help         # 试用
```

代码以可读性为先组织：

```
src/
  main.rs      入口与分发，构建类操作的 doctor 预检
  cli.rs       clap 命令定义（子命令 + 别名）
  clock.rs     基于 libc、零依赖的本地日期时间（YYYYMMDD 默认标签）
  config.rs    .ibx 查找与加载（IBX_CONFIG 覆盖）、内存中的配置表
  logger.rs    分级彩色日志（DEBUG/INFO/WARN/ERROR/SUCCESS/TIP）
  docker.rs    `docker buildx` 的薄封装 + `docker` 辅助函数
  compose.rs   docker-compose.yml 生成 + `docker compose` 透传
  commands.rs  各命令的具体实现
```

---

## 许可证

[MIT](./LICENSE) © Persi.Liao <xiangchu.liao@gmail.com>
