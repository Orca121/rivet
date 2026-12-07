# Rebased Rust 重写总方案

本文是后续工作的单一参考。旧版“保留 IntelliJ UI，通过 JNA 替换内部逻辑”的方案不再采用。

本文在 2026-12-06 根据实施评审修订：划定 MVP 与后 MVP 边界，将发布门槛改为内存、正确性和绝对延迟，把 100 倍提速改为进取目标，要求尽早用真实 Git 子进程压测内存预算，并写明本工作在 `Orca121/Rivet` fork 上独立演进。

## 0. 文档控制

施工总纲是 `rewrite-guide.md`。重构全程以本文为准。

| 内容 | 位置 |
|---|---|
| 施工总纲（权威副本） | `master` 分支的 `D:\repository\rivet\rewrite-guide.md` |
| 施工总纲（M0 镜像） | `m0` 工作树的 `rewrite-guide.md` |
| M0 文档（合并） | `docs/rust-migration/M0.md` |
| 性能验收目标（机器可读） | `docs/rust-migration/PERFORMANCE_BASELINE.json` |
| 功能清单（机器可读） | `docs/rust-migration/FEATURE_INVENTORY.json` |
| 依赖与许可证证据 | `native/rebased/evidence/reports/` |

修改里程碑、范围或门槛时，先改 `master` 上的权威副本，再同步到 M0 工作树：

```cmd
copy /Y "D:\repository\rivet\rewrite-guide.md" "C:\Users\patri\.paseo\worktrees\025b57wd\m0-gpui\rewrite-guide.md"
```

文档冲突时，以 `master` 上的副本为准。状态只写入 `M0_STATUS.md`，不写入本文。

## 1. 项目现状与硬性目标

- 工作仓库：`Orca121/Rivet`，在 `DetachHead/rebased` 的基础上独立演进。
- 上游 `DetachHead/rebased` 只作为行为、UI 和测试数据的 oracle，不是本重写的合入目标。
- 产品：基于 IntelliJ IDEA Community 的独立 Git 客户端。
- 当前技术栈：Kotlin + Java + Swing，JetBrains Runtime 25，Bazel 构建。发行运行时以仓库 `MODULE.bazel` 中注册的 `REMOTE_JBR25_REPOS` 与 JBR 25 工具链为准。若后续实测安装包使用的 JBR 版本不同，先更新本节再继续基线测量。
- 当前内存：空闲和小仓库约 500–600 MB。这是用户实测值，仍需建立统一基准。
- 当前启动器已经使用 Rust，但它通过 JNI 创建 JVM。启动器不是内存问题的解决方案。

重写的硬性目标如下：

1. 使用 Rust 实现应用核心和原生 UI。
2. 目标版本不加载 JVM、JBR、Swing、JNA 或 JNI。
3. 在已纳入当前交付范围的页面上，UI 的视觉、布局、交互和功能与原版一致。M4 的交付范围是下文定义的 MVP，不是原版全部页面。
4. 内存是设计目标，不是发布门槛。目标是完整进程树峰值低于 240,000,000 bytes，常规稳定状态不超过 192,000,000 bytes。发布只要求同一场景不差于原版。原版用户报告 1–1.5 GB，仍需正式测量。有初版后再压缩内存。
5. 可索引、可缓存、可增量的指定端到端操作可以将 100 倍提速作为进取目标。100 倍不是发布硬门槛，也不是 M2、M4、M5 或 M6 的退出条件。发布门槛是正确性和绝对延迟。其他操作不得通过降低 UI 或功能一致性来提速。
6. M0–M4 采用双轨施工。原版代码、构建和发布保持可用，Rust 版本在同一仓库中逐模块形成 MVP。M4 交付 MVP。GitHub/GitLab、终端、全量搜索和 local history 属于 M5，不得塞进同一个 M4。
7. M6 才切换默认发行入口。M6 可以在 MVP 通过后切换，不以完成 M5 为前置条件。原版代码在切换后保留一个回滚周期，M7 经明确批准后才能清理。
8. 重写的最终目标是完全复刻原版功能。M4 之后增设 M5 完善阶段，覆盖第 1.2 节列出的剩余功能，以及 M0 功能清单中尚未纳入 MVP 的其余原版可见页面和 Git 增强。M5 是必做阶段，不是可选项，也不得静默标为排除。它不并入 M4，也不是 M6 切换的必要前置，但必须按第 9 节完成。未完成前不得宣布重写结束，也不得进入 M7 清理。永久排除任何原版功能必须获得明确批准。

编号说明：完善阶段编号为 M5。默认发行入口切换为 M6，旧实现清理为 M7。M4 仍交付 MVP，完整复刻由 M5 完成。见第 1.2 节和第 9.1 节。

“UI 一致”指用户可观察的结果一致，不指继续运行 Swing 实现。原版代码作为行为规范、测试数据来源和视觉基准。一致范围跟随当前里程碑的产品边界：MVP 页面必须在 M4 前一致。M5 范围内的页面在纳入实施前进入基线清单，不作为 M4 或 M6 的完成条件；M5 完成时，必须达到同一标准。除已批准的排除外，全部原版用户可见功能完成复刻后，重写才达到最终目标。

100 倍提速只是进取目标，不适用于网络传输、用户凭据等待、外部工具或 Git 内部不可控的固定成本。只有同一机器上的原版与 Rust 端到端测量结果可以证明提速。微观基准不能代替用户操作。M0 必须先在真实仓库上录制 P1–P3 的原版基线，计算“原版中位数 ÷ 100”的绝对下界，再决定是否把任一场景的 100 倍表述保留为进取目标。若下界低于一帧呈现、必要 fsync、进程启动与测量噪声之和，该场景改为绝对延迟目标，不得在实现后再更换场景以凑出 100 倍。

### 1.1 仓库与协作

本重写在 `Orca121/Rivet` 中开发，不假设成果可以贡献回 `DetachHead/rebased`。

上游 `CONTRIBUTING.md` 不接受 AI 生成代码。外部贡献须先由 `@detachhead` 在 issue 上指派，再由维护者代开 PR。因此，不得按“随后把 AI 辅助的实现、文档或测试合回上游”来规划工期或分支策略。上游同步只把 `DetachHead/rebased` 当作行为、UI 和测试数据 oracle。M0–M4 对上游代码的同步只进入本仓库中的原版实现。

本地施工仍约定保留 `upstream` 指向 `DetachHead/rebased`，便于比较 oracle。该 remote 不是合入通道。

### 1.2 产品边界

MVP 是 M4 的交付范围，也是 M6 切换默认发行入口时的功能前置：

- 打开仓库。
- Log，包括 editor area 和 tool window 两种布局。
- Changes。
- Commit。
- Branches。
- Diff 与 Merge，包括文本 diff、合并 diff 和冲突解决。
- 凭据与 SSH，包括 credential helper。

以下能力在 M4 之后由 M5 完善阶段完成。它们是必做项，必须排入第 9 节，不得并入同一个 M4，也不得从规划中省略：

- GitHub 与 GitLab 集成，包括登录、PR/MR、review、timeline、clone 和评论。
- 终端。
- 全量搜索与持久文本索引，包括 Search Everywhere 的完整产品行为。
- local history。

M5 在 M4 交付 MVP 之后开始，可以在 M6 之前实施，或在 M6 切换之后继续。它不是 M4 的完成条件，也不是 M6 切换的必要前置。若某项在 M6 前完成，可以随默认发行入口一起发布；未完成则不得阻塞 MVP 发布。完成一项，验收一项。M5 全部完成前，不得宣布重写结束，也不得进入 M7。

打开仓库、status 和 Log 所需的有界文件扫描、文件名检索和 Git 状态刷新属于 MVP。为 Search Everywhere 构建持久文本索引、完整跨项目搜索体验属于后 MVP。

凭据与 SSH 属于 MVP，因为打开远程仓库以及 fetch、pull、push 等写路径都依赖它们。托管网站的完整 UI 不属于 MVP。

stash、interactive rebase、shelf、blame 和 file history 与 Git 工作流密切相关，但不是 MVP 的退出条件。它们可以在 M3 或 M4 经明确批准后提前实施，否则纳入 M5。

其余原版运行时可见页面，例如 Project View、欢迎页、Bookmarks 和各类查看器，必须在 M0 进入基线清单，并纳入 M5。它们不是 M4 或 M6 的完成条件，但是必做复刻范围。将任何 MVP 项降出 M4，或将 M5 范围重新纳入 M4，都需要明确批准。将任何原版功能永久移出产品必须明确批准，并标为 `excluded`。M5 范围内的项不是排除；推迟实施不得标为 `excluded`。

### 1.3 发布门槛与 M0 时限

发布硬门槛只有两项：

1. 正确性：功能差分、Git 行为、当前交付范围内的 UI 一致性和安全约束全部通过。
2. 绝对延迟：每个性能场景使用预先写明的绝对延迟或“不慢于原版”标准。不得用 100 倍比值代替该项。

内存不是发布硬门槛。内存按第 6.1 节的目标测量并报告。发布只要求同一场景不差于原版。

100 倍提速是进取目标。场景可以报告提速倍数，也可以把某个场景标记为“达到 100 倍进取目标”，但 `speedup >= 100` 不是里程碑退出条件。

M0 的时限为 4–8 周。M0 的 kill gate 在当前工程环境上完成，不绑定某台个人电脑；工程环境可以是 Linux。产品仍需支持 Windows、macOS 和 Linux，但多端验收不作为 M0 的退出条件。时限结束时，若在该环境上仍未通过：可运行的 release 构建、GPUI 竖切（Log 两种布局、10 MB 编辑器、普通 diff、三路 merge）、许可证门槛，以及 Git 子进程压测结论，必须更换原生 UI 栈或缩小范围，不得直接进入 M1。Windows 发布构建、CJK/死键输入法、无障碍树与纯键盘导航，以及真 GPU 上的 S0/P0 帧时间，属于多端与性能矩阵，推迟到 M6，不是 M0 的 kill gate。软件渲染（如 lavapipe）可作为 M0 功能证据，不得当作真 GPU 成绩。原版运行时导出与基线在任何能运行原版的环境完成即可，同样不绑定某台个人电脑。

## 2. 代码事实与改造范围

### 2.1 当前运行时

- `native/XPlatLauncher/src/java.rs:205-211` 调用 `JNI_CreateJavaVM`。
- `native/XPlatLauncher/src/lib.rs:153-156` 启动 JVM 和事件循环。
- `build/src/org/jetbrains/intellij/build/RebasedProperties.kt:218-247` 引入平台核心和 `ideCommon`。
- `platform/build-scripts/src/org/jetbrains/intellij/build/productLayout/CoreModuleSets.kt:245-290` 包含 `lang.impl`、索引、重构、VFS 和 `ide.impl`。
- `platform/platform-impl/src/com/intellij/openapi/wm/impl/IdeFrameImpl.kt:54` 使用 `JFrame`。
- `platform/build-scripts/src/org/jetbrains/intellij/build/impl/VmOptionsGenerator.kt:14-19,60-61` 设置 128 MB 初始堆、2048 MB 最大堆和 512 MB 代码缓存预留。

因此，只替换 Git 算法不会移除主要运行时成本。

### 2.2 当前 UI 位置

`plugins/git4idea/frontend` 并不包含全部 Git UI。提交日志、Commit、Branches、Changes 和 diff 分布在以下位置：

- `platform/vcs-log/impl/`：日志、提交图、过滤和提交详情。
- `platform/vcs-impl/`：Commit、Local Changes 和通用 VCS UI。
- `platform/diff-impl/`：diff 和 merge UI。
- `plugins/git4idea/backend/src/ui/`：Git 专属 UI。
- `plugins/git4idea/backend/src/log/`：Git 日志数据和部分 UI。

原生重写需要覆盖这些实际实现，不能只替换 `frontend` 模块。

### 2.3 当前内存风险

| 位置 | 现状 | 原生实现要求 |
|---|---|---|
| `platform/vcs-log/graph/src/com/intellij/vcs/log/graph/impl/facade/RowsMapping.kt:8-22` | 使用整数和时间戳数组 | 保留紧凑表示，但将全历史数据放到磁盘 |
| `platform/vcs-log/graph/src/com/intellij/vcs/log/graph/impl/permanent/PermanentLinearGraphImpl.java:23-32` | 使用位集和边数组 | 分页读取，避免额外的全历史副本 |
| `platform/vcs-log/impl/src/com/intellij/vcs/log/data/VcsLogRefresherImpl.kt:279,397-410` | 刷新时构造完整提交列表和新图 | 使用流式增量更新和磁盘代际切换 |
| `platform/vcs-log/impl/src/com/intellij/vcs/log/data/MiniDetailsGetter.kt:40` | 10,000 条元数据缓存 | 改为按字节限界的缓存 |
| `platform/vcs-log/impl/src/com/intellij/vcs/log/data/CommitDetailsGetter.kt:25-34` | 10,000 条完整详情缓存 | 改为按字节限界的缓存 |
| `platform/vcs-log/impl/src/com/intellij/vcs/log/data/VcsLogRefresherImpl.kt` | 刷新请求队列无界 | 使用有界队列、合并和取消 |
| `platform/vcs-log/graph/src/com/intellij/vcs/log/graph/impl/facade/PermanentGraphImpl.kt:108-151` | 过滤和分支条件可生成全历史集合 | 使用流式结果、位集预算和磁盘暂存 |
| `plugins/git4idea/backend/src/commands/GitBinaryHandler.java:31-34,175` | 完整 blob 缓冲并再次复制 | 使用流式读取和有界缓冲 |
| `plugins/git4idea/backend/src/log/GitLogDiffHandler.java:152-172` | diff 两侧加载完整内容 | 大输入使用临时文件和分块计算 |
| `platform/vcs-log/impl/src/com/intellij/vcs/log/data/VcsLogData.kt:329-367` | 持久存储失败可退回无界内存存储 | 原生版本禁止无界回退 |
| `plugins/git4idea/backend/src/repo/GitReftableReader.kt:1-60` | 原版读取 reftable refs | M1 只读兼容矩阵必须覆盖 reftable |
| `plugins/git4idea/backend/src/commands/GitImplBase.java:205-208` | 只读命令可禁用 optional locks | 原生 Git CLI adapter 保持相同行为 |
| `platform/build-scripts/src/org/jetbrains/intellij/build/productLayout/CommunityModuleSets.kt:434-476` | 产品包含完整 IDE module set | UI 基线从完整运行时导出，不只看 Git 目录 |
| `platform/lvcs-impl/src/com/intellij/history/core/PersistentChangeListStorage.kt:24-25` | local history 使用私有持久格式 | M0/M1 必须验证读取、迁移和回滚 |

文档引用的 GitComet 紧凑索引、256 行分块和 LRU 是参考设计，不是当前 Rebased 已有能力。

## 3. 最终技术决策

### 3.1 完全原生重写

采用一个独立 Rust 可执行程序。移除以下旧方案：

- Kotlin/Java UI + Rust `cdylib`。
- JNA/JNI 数据桥接。
- Rust 回调 IntelliJ EDT。
- 保留 JVM 的双版本策略。
- 以 JNA 打通为起点的里程碑。

### 3.2 UI 技术栈

首选 **GPUI**：

- 使用 Rust 原生窗口和 GPU 渲染。
- 不依赖系统 WebView。
- 适合自绘提交图、虚拟化列表、编辑器和 diff。
- 便于实现原版布局、主题和交互。

M0 必须验证 GPUI 对最难 MVP UI 的适配能力，重点是 Log、编辑器、普通 diff 和三路 merge。终端不是 M0 的 kill gate。若在 4–8 周时限内，当前工程环境上的 GPUI 竖切、可运行的 release 构建或许可证门槛未通过，先更换原生渲染方案或缩小范围，不进入 M1。不得通过重新引入 JVM 来解决 UI 问题。Windows 输入法、无障碍和真 GPU 上的 S0/P0 推迟到 M6，见第 1.3 节和第 9 节。

Tauri 不是默认方案。只有在完整 WebView 辅助进程也满足同一内存目标，并且 UI 一致性测试通过时，才可重新评估。

M0 必须固定 GPUI 的确切版本或提交，并审查完整依赖闭包。crate 清单中的许可证字段不能代表传递依赖、构建脚本、系统库和最终二进制都兼容。

GPUI 当前清单声明 Apache-2.0。其依赖链曾出现 GPL 兼容性问题，并在上游修复。历史问题说明每次升级都必须重新扫描。参见 GPUI 的 `Cargo.toml` 和 issue [#55470](https://github.com/zed-industries/zed/issues/55470)。

M0 的许可证门槛包括：

- 锁定 Cargo 依赖和 feature。
- 扫描全部 Rust crate、构建脚本和系统库。
- 检查许可证、漏洞和重复依赖。
- 生成依赖清单和许可证报告。
- 不兼容时停止 M0，不把许可证审查推迟到 M6。

### 3.3 Git 实现

- 读路径优先评估 `gix`，包括对象读取、历史和工作树信息。
- 写路径先使用官方 Git CLI，保持 hooks、配置、凭据、签名和仓库格式语义。
- `gix` 未覆盖或行为不一致的路径继续使用 Git CLI。
- Git CLI 子进程计入内存报告范围。
- 不以“完全不再启动进程”为硬目标。功能等价优先。
- 与原版一致性优先：Git 命令、参数、配置读取和错误处理与原版一致。内存预算只用于报告，不得据此改变参数或终止操作。
- M0 或首次能够启动 Git 子进程的竖切，必须用真实 Git 子进程压测 240 MB 峰值和 64 MB 单子进程树预算。压测至少包括大型 fetch/pack（含 `index-pack` 与 `pack-objects`）以及大型 merge。若无法满足，按第 6.1 节调整预算目标或单独记录，不得为此改变 Git 行为。

### 3.4 插件边界

原生版本不直接运行 IntelliJ JVM 插件。MVP 范围内的 Git 功能不因此减少。后 MVP 的托管集成另列计划，不要求以 JVM 插件形式提供。

若以后必须支持 JVM 插件，应使用独立插件进程，并单独制定内存目标。核心应用的内存报告不得依赖插件进程隐藏应用内存。

### 3.5 过渡方案取舍

参考方案提出先让现有 Rebased UI 通过桥接调用 Rust Git 后端。本项目不采用该主路线：

- JNA/JNI 桥接不能降低 JVM 和 IntelliJ Platform 内存。
- 桥接层、类型映射和 EDT 回调最终都要删除。
- 混合运行时会掩盖原生版本的真实内存和启动成本。
- Rust core 应先通过无 UI 差分测试，再进入原生 UI 竖切。

原版应用在开发期间保持可运行，用于行为、UI 和性能对照。原生版本不嵌入原版运行时。

初期不按 `core/git/fs/index/search/diff` 机械拆分 crate。只有模块具有独立测试、复用或发布需求时才拆 crate。

“接近原版”不能替代本项目的 UI 一致性门槛。视觉、交互和功能仍按固定原版运行时验收。该门槛适用于当前交付范围：M4 验收 MVP 页面，后 MVP 页面在纳入实施后才适用同一标准。

Slint 只作为 GPUI 未通过 M0 时的候选 fallback。候选必须通过同一组 M0 kill gate，并在 M6 补做真 GPU 上的 S0/P0 以及各平台输入法与无障碍测试，不能降低门槛。

### 3.6 特修斯式双轨与切换

M0–M4 遵守以下规则：

- 不删除、移动或重命名原版实现。
- 不因 Rust 迁移修改原版产品行为。
- 允许增加构建目标、测试工具和只读基线导出。
- 原版继续作为默认构建、默认发布和回滚版本。
- Rust 版本在同一仓库中独立构建，只生成内部 preview。
- CI 同时构建和测试原版与 Rust 版本。
- 功能矩阵逐项记录 Rust 替换进度，并标注 MVP、后 MVP 或清单项，但原版实现保持完整。

M6 发布切换遵守以下顺序：

1. 冻结原版 oracle 和发布配置。
2. 同时生成原版与 Rust release candidate。
3. 完成适用于 MVP 的场景、功能、UI、安全和迁移验收。默认包括 S0–S5、S7、S8 和 P0–P8、P10。S6、P9、P11、P12 属于后 MVP 表面，只有已纳入该次发布的项才成为切换门槛。
4. 将默认安装包、更新通道、文档和下载入口切换到 Rust 版本。
5. 保留原版安装包、构建和源码作为回滚路径。
6. 切换后继续监控崩溃、内存、性能和用户迁移问题。

M6 不以完成 M5（GitHub/GitLab、终端、全量搜索、local history 及第 9.1 节其余项）为前置条件。

M7 才评估清理旧代码。清理前必须满足：

- M5 完善阶段已全部完成。
- Rust 版本已稳定发布至少一个回滚周期。
- 没有阻止回滚的未解决缺陷。
- 已实施的数据与设置迁移稳定，包括 local history。
- 许可证、归档和 oracle 同步不再依赖旧实现。
- 清理范围经过明确批准。

### 3.7 仓库与施工文档

本项目在 `Orca121/Rivet` 中开发。保留 `upstream` 指向 `DetachHead/rebased`，只用于 oracle 比较，不要求 Rust 版本与上游源码长期兼容，也不规划把本重写合回上游。

`rewrite-guide.md` 是施工总纲。M0 创建以下文档：

```text
docs/rust-migration/
├── M0.md
├── FEATURE_INVENTORY.json
└── PERFORMANCE_BASELINE.json
```

`M0.md` 的「Feature migration matrix」表记录当前实现、Rust 实现、范围、状态、负责人、oracle 提交、测试和性能场景。范围使用 `mvp`、`post_mvp` 和 `inventory`。状态使用 `not_started`、`in_progress`、`complete`、`excluded` 和 `pending_approval`。推迟到后 MVP 的项使用 `post_mvp` 范围，不得标为 `excluded`。

代理名称和具体工具不写入架构。实施代理和审查代理都遵守仓库现有规则，并在修改模块接口或里程碑时更新本文和对应矩阵。

## 4. 目标架构

```text
┌──────────────────────────────────────────────────────┐
│ Rust 原生 UI                                         │
│ JetBrains 风格 UI kit · 主窗口 · 工具窗口 · 对话框     │
│ Log · Changes · Commit · Branches · Diff · Merge      │
│ Editor · Settings · 凭据/SSH                           │
│ （后 MVP：Terminal · GitHub/GitLab · 全量搜索 · Local History）│
├──────────────────────────────────────────────────────┤
│ UI 状态与交互模块                                     │
│ ViewModel · Action registry · Event · 快捷键 · 选择     │
│ 焦点 · 虚拟化 · 取消                                   │
├──────────────────────────────────────────────────────┤
│ 应用核心模块                                          │
│ Workspace · Repository · History · Graph · Worktree    │
│ Filesystem · Index · Search · Diff · Merge · Refs      │
│ Stash · Rebase · LocalHistory                          │
├──────────────────────────────────────────────────────┤
│ 存储与执行                                            │
│ 磁盘索引 · 字节缓存 · 有界任务队列 · 取消与代际         │
│ gix adapter · Git CLI adapter · PTY · OS 凭据/SSH      │
└──────────────────────────────────────────────────────┘
```

代码放在 `native/rebased/`。初期保持一个应用 crate 和一个无 UI 依赖的 core crate。只有独立测试或复用确实需要时，才继续拆分 crate。

架构图中的 Terminal、GitHub/GitLab、全量搜索和 Local History 属于后 MVP。M0–M4 可以预留接口，但不得把这些模块的完成当作 MVP 退出条件。

### 4.1 核心接口

接口只暴露调用者需要的行为。磁盘索引、缓存和任务调度留在实现内部。

- `WorkspaceSession`：持有仓库集合、active root、跨仓库日志、每仓库设置和共享预算。
- `RepositorySession`：打开仓库、刷新状态、执行 Git 命令、观察变更。
- `HistorySession`：读取可见提交行、加载选中提交详情、应用过滤条件。
- `DiffSession`：打开文本或合并 diff、读取可见 hunks、执行行级操作。
- `WorktreeSession`：读取 Changes、暂存、取消暂存和处理部分文件变更。
- `OperationSession`：执行 fetch、pull、push、rebase 等长任务，并报告进度和冲突。

每个 session 使用代际编号。新请求使旧请求失效。过期任务不得继续构建大型结果。

`RepositorySession` 持有仓库级 epoch，分别记录 refs、index、worktree 和配置代数。所有 session 缓存键都必须包含相关 epoch。写操作、文件监听和外部 Git 写入都要推进 epoch。其他 session 收到变化后丢弃在途结果和旧缓存。

per-session 代际只负责取消用户请求，不能代替仓库级 epoch。

### 4.2 并发规则

- UI 线程不执行 Git I/O、对象解码、图构建或大文件 diff。
- 重任务使用固定大小的有界工作池。
- 每类任务使用有界队列。相同仓库的重复刷新应合并。
- 全历史重建、大 diff 和全量索引共享全局并发限制。
- 所有解析和遍历循环支持取消。
- 结果返回 UI 前再次检查 session 代际和仓库 epoch。
- 每个任务持有其子进程组或 Job Object。
- 任务失效时终止整棵子进程树，关闭输入输出管道并等待回收。
- 持久 `cat-file --batch` 进程绑定仓库 epoch。对象库或 epoch 变化时必须重建。
- 取消路径必须运行并发压力测试。子进程退出前的内存仍计入峰值。

### 4.3 Action 与 Event

Action registry 是菜单、工具栏、快捷键和上下文菜单的唯一来源。每个 Action 记录：

- 稳定 ID、文本、图标和快捷键。
- 可见上下文、启用条件和更新时机。
- 同步或异步执行方式。
- 成功、取消和失败结果。
- 对应的原版 action ID 和测试。

原生 Action ID 尽量保持原版 ID，以支持 keymap 导入和功能清单对照。不得额外增加原版不存在的 Command Palette。

Action 执行返回可取消的 operation。重任务不得直接修改 UI。UI 只消费状态变化和 operation 进度。

Event 表示已经发生的事实，不表示命令。核心事件至少包括：

- `FilesystemChanged`
- `RepositoryEpochChanged`
- `IndexChanged`
- `OperationProgress`
- `ConfigurationChanged`

事件携带仓库、epoch、来源和必要摘要。事件不得携带完整文件列表、完整提交图或大块 diff。

文件系统和 Git 事件在源头合并。订阅方使用有界队列。队列溢出时发送 resync 事件，不允许无界积压。

## 5. UI 一致性方案

### 5.1 需要复刻的 UI

MVP 必须复刻的界面：

- 主窗口、菜单、工具窗口、标签页、分割条和状态栏中，打开仓库与 Git 工作流所需的部分。
- Log 表格、提交图、分支过滤、提交详情和变更树。
- Log 在 editor area 和 tool window 的两种布局。
- Changes、Commit 和 Branches。
- 文本 diff、合并 diff、行级暂存和冲突解决。
- 打开仓库、查看提交和冲突编辑所需的编辑器表面。
- 通知、进度、设置和错误对话框中，MVP 操作所需的部分。
- 凭据与 SSH 设置、credential helper 和相关错误提示。
- Rebased 的 `.idea` 位置开关和索引开关。
- 文件监听、OS 深色模式、剪贴板、输入法和无障碍接口，以支持上述页面。

后 MVP 必须复刻、但不得并入同一个 M4 的界面：

- 终端。
- GitHub/GitLab 登录、PR/MR、review、timeline、clone 和评论界面。
- Search Everywhere 的完整产品行为，以及为它服务的持久文本索引。
- local history。

其余原版运行时可见页面进入基线清单，未批准纳入实施里程碑前不是完成条件。例如：

- Stash、Shelf、History、Update Project、blame 和 file history。
- Find、Scopes、Project View、Bookmarks、Navbar、Structure View 和 Tasks。
- XML、图片和其他查看器。
- 欢迎页、最近项目，以及原版实际显示的调试、拼写、同步相关页面。
- 额外 Vue TextMate bundle。
- `rebased://`、`.ipr`、文件关联、命令行路径打开和单实例转发。
- macOS Screen Menu、Touch Bar，Linux Global Menu 和平台文件对话框。其中为打开仓库和基本窗口操作所必需的部分，经 M0 清单确认后可纳入 MVP。

功能基线以固定原版运行时实际显示和注册的页面为准。运行时不可见的模块不要求实现，但其 action、service 和扩展点仍需在基线清单中标记，并注明范围为 `mvp`、`post_mvp` 或 `inventory`。

### 5.2 视觉一致

逐项记录原版参数：

- 主题、颜色、字体、字号、图标和间距。
- 边框、圆角、阴影、滚动条和分割条。
- 选中、悬停、禁用、焦点和错误状态。
- 100%、150%、200% 缩放和高 DPI 行为。
- 各平台菜单、快捷键和字体差异。
- 原有文案和本地化。

使用原版图标和文案前，继续遵守其许可证和第三方声明。

M0 建立资产来源清单。每个图标、字体、TextMate bundle 和文案记录路径、SPDX、来源、修改和归属声明。

许可证未清除的资产不得进入 UI、原型或截图基线。M1 退出前必须完成全部 UI 资产审查。M6 只复核最终安装包和新增资产。

### 5.3 交互一致

建立交互矩阵，至少覆盖：

- 快捷键、助记键、焦点顺序和 Speed Search。
- 单选、多选、范围选择和键盘选择。
- 右键菜单、拖放、双击和悬停提示。
- 表格滚动、树展开、列宽和窗口布局持久化。
- 异步加载、进度、取消、失败和重试。
- 编辑器选区、滚动、折叠、行号和 gutter 操作。
- 输入法、剪贴板、屏幕阅读器和系统无障碍接口。

### 5.4 一致性验收

1. 固定原版代码提交、操作系统、主题、缩放、字体和测试仓库。
2. 为每个页面和状态录制原版截图及交互步骤。
3. 在受控环境执行逐像素截图比较。
4. 字体光栅化产生的平台差异必须单独记录和审批，不能设置通用容差后直接忽略。
5. 对快捷键、焦点、选择和滚动执行自动化交互测试。
6. 图布局使用 `platform/vcs-log/graph/testData/` 做差分测试。
7. diff 使用原版测试数据做结果比较。
8. 只有视觉、交互、功能和适用的性能场景同时通过，页面才标记为完成。未纳入当前里程碑的后 MVP 或清单项，不得仅因尚未复刻而阻塞 M4 或 M6。

## 6. 内存设计

### 6.1 初始预算

以下预算是设计目标，不是发布门槛。单位均为十进制 MB。M0 可以调整分项。总和只有在完成真实 Git 子进程压测并记录原因后才能提高。发布时不比较这两个数字，只比较 Rust 与原版在同一场景的实测值。

| 分项 | 峰值预算 |
|---|---:|
| 原生 UI、字体、渲染缓冲和 GPU 资源 | 90 MB |
| Core、存储运行时和固定缓冲 | 10 MB |
| 提交拓扑和可见图 | 30 MB |
| 元数据、status、Git index 页和当前可达性 | 15 MB |
| diff、编辑器和语法高亮 | 20 MB |
| 在途任务、分配器临时空间和应用控制的子进程 | 64 MB |
| 峰值安全余量 | 11 MB |
| **总计** | **240 MB** |

预算必须遵守以下限制：

- 100,000 个文件的 Git index 不得整表常驻。只读取当前需要的分页，页缓存计入 15 MB 分项。
- 5,000 refs 不得各保留一个百万提交位集。完整可达性使用磁盘压缩位图。内存只保留当前查询所需的位集。
- GPU swapchain、render target、glyph atlas、纹理和驱动分配计入 90 MB 分项。
- 映射文件驻留页计入对应分项。不得用私有工作集指标排除这些页。
- 文件、路径和文本索引使用磁盘分页。Core 的 10 MB 包含当前查询和索引页缓存。
- 禁止把完整文件树、文件名索引或文本索引常驻内存。
- Rebased 关闭索引时，不构建持久文本索引。status 和未跟踪文件扫描仍按需运行。
- 应用控制的子进程合计目标为 64 MB，单个子进程树目标为 64 MB。数字只用于报告。
- 非 pack 命令（status、log、rev-parse）的目标是 20 MB 单子进程树。
- 子进程使用 OS Job Object 或 process group 管理生命周期，取消时回收整棵进程树。不得因内存预算终止 Git 操作。
- 用户启动的终端 shell 和其中的程序单独报告，不属于应用预算。

90 MB UI 预算的初始子预算为：

| UI 子项 | 预算 |
|---|---:|
| 主窗口、Log、Project View 和通用控件 | 40 MB |
| GPU 资源 | 30 MB |
| 终端、PTY 和 scrollback | 8 MB |
| GitHub/GitLab 页面 | 7 MB |
| 设置、对话框和通知 | 5 MB |

终端 scrollback 按字节限界。编辑器、diff、三路 merge 和语法高亮共享 20 MB。M0 可以重新分配子预算，但 90 MB 和 240 MB 总预算不能再次提高。

若 M0 的原生 UI 基线超过 90 MB，应先优化或更换原生渲染方案。不得直接占用其他模块的必需预算继续推进。

终端与 GitHub/GitLab 的子预算在对应后 MVP 开始实施前，可以临时借给 MVP 页面。一旦开始实施对应功能，必须重新计入 90 MB 总额，不得因此提高 90 MB 或 240 MB 总预算。

#### 预算调整记录

2026-12-07：真实 Git 子进程压测后调整预算。证据见 `native/rebased/evidence/reports/git-subprocess-stress.md`。fixture 为 20,006 个对象、20.89 MiB pack。

| 项 | 原值 | 新值 | 原因 |
|---|---:|---:|---|
| 应用控制的子进程合计 | 30 MB | 64 MB | `pack-objects` 在限流后仍达 60,633,088 bytes |
| 单个子进程树 | 20 MB | 64 MB | 20 MB 对 pack 不可能满足 |
| 峰值安全余量 | 5 MB | 11 MB | 保持分项与总计一致 |
| 完整进程树峰值 | 200 MB | 240 MB | 90 MB UI 加 64 MB 子进程放不进 200 MB |
| 常规稳定状态 | 160 MB | 192 MB | 保持峰值的 80% |

附加约束：

- 合并的实测进程树为 103,411,712 到 162,787,328 bytes。合并按原版行为执行，不设冲突上限。内存只记录，不因此终止操作。
- 不得为满足预算改变 Git 命令参数，也不得因内存终止 Git 操作。原版不这样做。

#### 早期 Git 子进程压测

M0 或首次能够启动 Git 子进程的竖切，必须用真实 Git 子进程验证 240 MB 峰值和 64 MB 单子进程树预算。压测至少包括：

- 大型 fetch 或 pack，测量 `index-pack` 与 `pack-objects` 所在的子进程树。
- 大型 merge，包括会产生明显输出和临时文件的冲突合并。

统计口径与第 8.1 节相同，子进程计入完整进程树。若预算目标无法满足，写一条书面说明：调整预算目标，或将该类场景单独记录。禁止为得到较好的数字而在测量中排除 Git 子进程。

### 6.2 全历史拓扑

- 全历史提交 ID、时间戳、布局、父边和排序映射使用紧凑磁盘格式。
- OID 使用二进制表示。支持 SHA-1 和 SHA-256。
- 提交作者、消息和完整变更详情不随拓扑常驻。
- 内存只保留可见窗口、预取窗口和热点索引页。
- 256 行可以作为初始 chunk 大小，但必须同时限制 chunk 数量和总字节。
- BEK 排序、分支过滤和折叠产生的额外数组计入拓扑预算。
- 内存映射不是免费内存。其驻留页必须计入测量结果。

### 6.3 增量刷新

- 在磁盘上构建新代际，完成后原子切换。
- 只将变化页和可见页载入内存。
- 禁止在内存中同时保留旧完整图、完整提交对象列表和新完整图。
- refs 未变化时复用持久拓扑。
- 无法增量连接时执行有界磁盘重建，不退回全内存模式。

### 6.4 缓存

使用统一的全局字节预算，至少管理：

- 提交元数据和完整详情。
- 可见行和图绘制元素。
- refs、分支可达性和过滤结果。
- status、变更树和选择结果。
- diff 文本、hunks、语法高亮和图片。
- SQLite、对象库和 pack 读取缓存。

每条缓存记录必须估算实际字节。条目数限制只能作为附加保护，不能替代字节限制。

多仓库窗口共享同一预算。关闭仓库后释放其会话和私有缓存。

### 6.5 过滤与选择

- Git 过滤结果采用流式处理。
- 大结果集使用紧凑位集或磁盘暂存。
- 每个全历史位集和临时数组都计入任务预算。
- 不通过降低原版选择数量上限来节省内存。
- 多选提交和大型变更树使用磁盘分页与惰性 UI 模型。

### 6.6 diff 与编辑器

- blob 读取使用固定大小缓冲。
- 大输入写入临时文件，再分块计算和读取。
- diff hunks 使用流式输出或磁盘暂存。
- 编辑器只为可见区域生成绘制和语法高亮数据。
- 三侧合并共享只读输入，不复制相同文本。
- 二进制和超大文件沿用原版的提示和交互语义。
- 不允许 `读取完整输出 -> 再复制 -> 再构造完整 UI 模型` 的链路。

### 6.7 内存压力

内存接近预算时按顺序处理：

1. 回收不可见缓存。
2. 停止预取。
3. 降低重任务并发。
4. 将临时结果写入磁盘。
5. 沿用原版的大文件或失败提示，保持可恢复状态。

持久索引失败时不得启用无界内存回退。

## 7. 功能迁移方案

### 7.1 History 与提交图

必须保持以下行为：

- 日期拓扑排序、BEK 排序和 first-parent。
- 多仓库提交合并顺序。
- refs 排序、分支和标签显示。
- 折叠、长边、虚拟父节点和未加载父节点。
- 分支、路径、作者、文本和提交过滤。
- 文件历史、rename 检测和 merge 提交处理。
- 增量刷新及必要的全量重建。

先移植现有测试数据所定义的行为，再实现磁盘分页。不得只做外观相似的提交图。

### 7.2 Git 与 Worktree

- status 和未跟踪文件扫描使用流式处理。
- 文件监听事件按仓库合并。
- 所有只读 Git CLI 调用设置 `GIT_OPTIONAL_LOCKS=0` 或使用 `--no-optional-locks`。
- 保留原版 `git.use.no.optional.locks` 的默认值和用户设置。读取刷新不得改写 index。
- 验收测试同时运行应用刷新、外部 `git rebase` 和外部 `git commit`。任何操作都不能因可选锁失败。
- 保留 Git 配置、编码、quotepath、ignore 和 attributes 语义。
- 保留 credential helper、SSH、GPG、askpass 和代理行为。
- 支持 submodule、worktree、shallow 和 partial clone。
- Windows、macOS、Linux 和 WSL 使用明确的进程与路径 adapter。
- 写操作必须验证 hooks、取消、失败输出和仓库锁。

### 7.3 Diff 与 Merge

必须比较的不只是算法输出，还包括 UI 所需结果：

- 行级、词级和字符级 fragments。
- 换行、编码、空白和忽略空白选项。
- rename、二进制和文件模式变化。
- 两侧及三侧 diff。
- 行级暂存和冲突编辑。

`imara-diff` 或 `similar` 只有在原版测试数据完全一致时才能直接采用。否则移植原版算法和策略。

### 7.4 其余产品功能

以下功能按范围实施。不得在迁移中静默删除；未纳入当前里程碑的项进入基线清单，而不是标为排除。

MVP 必须在 M4 前提供原生等价实现：

- 打开仓库，以及最近仓库管理中为打开和切换仓库所需的部分。
- Commit、amend、partial commit 和行级暂存。
- Branches 所需的 branch、checkout 和与当前分支相关的基本操作。
- Diff 与 Merge，包括冲突解决。
- 凭据、SSH、credential helper，以及依赖它们的 fetch、pull、push 和 remote。
- Rebased 的 Log 位置、`.idea` 存储和索引开关。
- MVP 操作所需的设置、通知、进度和错误处理。

与 Git 工作流密切相关、默认作为后 MVP 增强的功能。经批准可提前到 M3 或 M4，但不自动成为 M4 退出条件：

- tag、stash、shelf、cherry-pick、revert、reset 和 interactive rebase。
- blame 和 file history。
- changelist、create/apply patch、文件与行级 rollback、ignore/add/remove。
- shelf 全部动作，以及 modal 和 non-modal 两种 Commit 模式。
- 多仓库管理中超出打开和切换所需的部分。

后 MVP，不得并入同一个 M4：

- local history。
- 终端。
- 全量搜索与持久文本索引。
- GitHub 和 GitLab，包括 PR/MR 创建、review、timeline、checkout、worktree、clone、fork 和评论。

其余原版运行时可见能力进入清单，待批准后纳入后续里程碑：

- 欢迎页、Project View、Bookmarks、Navbar、Structure View、Tasks、XML、图片查看器和额外 TextMate 高亮。
- 自动更新和崩溃恢复。自动更新是 M6 发布切换的工程门槛，见第 12.1 节；它不是 M4 的功能完成条件。

### 7.5 性能设计

性能优先级为：可见内容、用户当前操作、预取、后台索引。后台任务不得抢占当前交互所需的 CPU 和 I/O。

#### 数据布局与查询

- 使用 Structure of Arrays，避免为每个提交创建 Rust 对象。
- 使用持久哈希索引实现 OID 到节点编号的近似 O(1) 查询。
- 不移植 `commitIdMapping.indexOf` 的全历史线性扫描。
- 不移植 `allCommits.get()` 的逐提交对象分配。
- 作者、路径和分支名称使用去重存储。只有可见文本需要解码和排版。
- 查询优先使用索引。必须全扫描时使用流式处理、提前结束和分页。
- 多仓库日志使用流式归并，不构造完整中间对象列表。

#### 持久索引

按查询需要建立以下磁盘索引：

- OID、提交时间和拓扑位置。
- refs、作者、提交路径和消息 trigram。
- 分支可达性和常用过滤结果。
- status 快照和文件监听失效信息。
- diff 结果缓存。

历史数据代际必须包含对象格式、refs、ref namespace、replace refs、grafts、shallow 边界、alternates 和相关 Git 配置。任一项变化都使受影响索引失效。

Git 原生工件也必须纳入代际，包括 commit-graph、commit-graph-chain、multi-pack-index、pack 目录、shallow、alternates、`refs/replace` 和 `info/grafts`。记录文件身份、大小、mtime 和必要校验和。查询前验证这些状态。

任一工件变化时重新打开对象库并重建相关页。存在 replace refs 或 grafts 时，commit-graph 拓扑和 generation 快路径必须应用相同替换语义，或直接禁用。原生索引不得返回与 `git log` 不一致的历史。

每个索引记录仓库格式、数据代际和算法版本。失效条目不得参与查询。索引构建必须增量执行，并限制内存和并发。

#### 增量与缓存快路径

- 小量 refs 变化只读取增量提交和受影响的拓扑页。
- 不为一次新提交重建完整历史列表。
- diff 缓存键包含仓库标识、两侧内容标识、路径、文件模式、换行与过滤配置、textconv 配置、比较选项、算法版本和数据代际。
- 对象库内容使用 blob OID。工作树内容使用内容摘要或稳定快照标识。不能用 HEAD/index OID 代替尚未写入对象库的文件。
- textconv 和 external diff 还要记录命令及版本。无法稳定标识外部工具时禁止持久缓存。
- 已计算 diff 重开时直接读取持久 hunks，不重新读取内容或执行算法。
- status 快照键包含 index 文件身份、HEAD/refs、fsmonitor token、untracked cache token、影响 stat 的配置和数据代际。
- 必要校验包括 index 大小、mtime 和哈希。racy 条目、未知 flags、split/sparse 扩展或失效 fsmonitor 必须重新读取内容。
- `assume-unchanged` 和 `skip-worktree` 保持 Git 语义。
- 文件监听丢失、网络文件系统或任意外部 index 写入后执行完整 rescan。
- 缓存命中不得绕过正确性检查。

#### Git 对象与进程

- 优先读取 Git 已有 commit-graph、pack 索引和 multi-pack-index，避免重复扫描对象。
- 使用 commit-graph generation number 加速拓扑遍历和可达性判断。
- 使用 changed-path Bloom filter 排除路径过滤候选。命中后仍读取真实对象验证，不能把假阳性作为最终结果。
- Bloom 负结果只对单父提交有效。多父提交必须按 `DIFF_TO_PARENTS` 检查每个父，不能因相对第一父 treesame 而排除 merge。
- 路径过滤必须保持原版的 simplified/full history 语义，并包含只有第二父修改路径的 merge fixture。
- Git 缺少这些文件时，在应用缓存中构建等价索引。不得为了提速强制修改用户的 `.git` 内容。
- status 复用 `.git/index` 的 stat 信息。元数据不确定时仍验证文件内容。
- 读快路径使用 `gix` 直接访问对象和 pack，避免每个对象启动进程。
- Git CLI 回退路径使用持久批量协议，例如 `cat-file --batch`。禁止按文件反复启动进程。
- pack、对象和进程缓冲均有字节上限。
- 小 diff 保持内存处理。大 diff 才使用临时文件，避免无条件增加 I/O。
- 写操作不跳过 Git 锁、hooks、fsync 或必要检查来换取速度。

#### 并行与调度

- 提交解码、索引构建和独立文件 diff 可以有界并行。
- CPU 任务和 I/O 任务使用独立配额，防止互相饿死。
- 可见提交和当前 diff 优先于后台全量索引。
- 预取相邻提交页和可能选择的详情，但预取首先服从内存预算。
- 缓存不得小到反复换页。出现抖动时先调整任务并发和数据布局。
- 每个交互任务都可取消。过期并行任务及时退出。

#### UI 渲染

- Log、变更树和 diff 只布局可见行。
- 提交边、文本和背景使用批量绘制，避免逐行创建大量渲染对象。
- 字形、文本排版和图绘制元素使用有界缓存。
- 滚动帧内不读取 Git 对象、不访问数据库、不分配全历史数据。
- 首屏完成后立即响应输入，后台构建不得阻塞滚动和选择。

若某个场景仍保留 100 倍进取目标，收益应主要来自算法复杂度下降、增量更新和重复计算消除。不得通过跳过工作、返回过期数据或延迟错误来制造提速。

### 7.6 持久数据生命周期

- 区分可重建缓存与用户数据。索引、diff 缓存和拓扑缓存可以删除，设置和 local history 不得按缓存处理。
- 使用仓库身份、common dir 和 worktree 身份划分数据，避免共享仓库之间互相污染。
- 每种磁盘格式包含 schema 版本、算法版本、仓库格式和校验信息。
- 代际提交顺序固定：写入全部页文件并 fsync，写 manifest 和页校验和并 fsync，fsync 父目录，最后原子替换 `CURRENT`。
- 启动时验证 manifest、`CURRENT` 和全部页校验和。失败代际隔离，不信任原子文件名本身。
- 每个缓存根使用 OS 文件锁。锁记录 PID、进程启动身份、host 和 owner UUID。
- 崩溃后的陈旧锁必须可验证并安全接管。不能只按 PID 删除锁。
- 代际使用引用计数。读取方持有映射或文件时不得删除旧代际。
- 多进程访问使用明确锁规则。原版和 Rust 版本不得同时写对方的私有数据。
- 缓存设置磁盘配额和清理策略。索引过大时回收旧代际和低价值缓存。
- 定期压缩临时文件和旧代际，但不能在交互高峰执行重型压缩。
- 缓存损坏时隔离并重建。重建仍遵守内存预算，不退回全内存模式。
- 磁盘满、权限不足或文件损坏时保留仓库和用户数据，并给出原版一致的失败界面。
- 删除仓库缓存前确认其可重建属性。不得自动删除 local history、设置或用户凭据。

### 7.7 安全与恶意输入

仓库内容、Git 元数据和远程响应均按不可信输入处理。

`RepositorySession` 打开仓库时计算 trust state。检查仓库所有者、ACL、system/global `safe.directory`、`GIT_CEILING_DIRECTORIES` 和用户信任设置。

不可信仓库只读打开，并禁止执行 hooks、filters、textconv、external diff、fsmonitor 和 `core.sshCommand`。不可信仓库不得使用已保存凭据。用户明确信任后才允许执行。

- 对提交数量、父节点数量、路径长度、消息长度、对象大小和嵌套层级设置资源预算。
- 用户控制的分配使用可失败的容量申请，避免 OOM 直接终止进程。
- 对 pack、commit-graph、Git 配置、diff、URL 和远程元数据解析执行 fuzz 测试。
- 防止路径穿越、符号链接逃逸、大小写冲突和非法设备路径。
- `credential.helper` 启用时完全交给 Git helper 链，原生层不复制 secret。
- `credential.helper` 禁用时使用操作系统安全存储。
- 原版 PasswordSafe 条目只读导入或要求重新输入。不得迁移 `credential.helper=store` 的明文文件。
- 保持 SSH host key、TLS 证书、GPG 和 credential helper 的 Git 语义。
- 外部命令使用最小权限和脱敏环境。不得向日志、缓存或崩溃报告写入凭据。
- Rust `unsafe` 仅用于经过审查的系统接口或性能热点，并记录其不变量。
- 锁定 Cargo 依赖，执行依赖漏洞和许可证检查。

### 7.8 设置与数据迁移

- 原版和 Rust 版本可以共存，并使用不同的私有缓存目录。
- M0 建立设置矩阵。每项记录原版文件、key、原生目标 key、支持状态和测试。
- 以只读方式导入主题、快捷键、最近仓库、Git 设置和窗口布局。
- keymap 按原 action ID 映射。无法映射的 action 必须列出。
- theme 按 UI 和 editor token 映射。无法映射的 token 必须列出。
- 导入 `vcs.xml`、`window.state.xml`、每项目 `workspace.xml` 或集中式项目存储。
- 导入 GitHub/GitLab 账号元数据、terminal 和 TextMate 设置。这些项属于后 MVP 迁移，M4 只需在矩阵中记录来源和延期状态。秘密不写入迁移文件。
- 明确语言包和本地化是否支持，不能把未支持语言标为成功。
- 不支持的设置必须列出，不得静默丢弃。
- 不修改原版配置来配合原生版本。
- M0 完成 local history 格式与许可证审查，确认读取、追加、导出和回滚语义。这是风险审查，不是 M0 或 M4 的实现完成条件。local history 的迁移实现属于后 MVP。
- local history 一旦实施：原数据保持不可变；迁移执行一次性复制和校验，之后使用独立 store；原版进程运行时禁止共享写 local history。
- 迁移覆盖 Rebased 将所有非二进制文件视为 versioned 的特殊规则。
- 每个已实施的迁移步骤支持回滚到仍然可用的原版数据。

### 7.9 功能基线清单

M0 必须生成一份机器可读的功能基线清单。静态插件 XML 只能作为起点，不能代表最终产品行为。

清单来源包括：

- 在固定原版产品中导出实际注册的 action、group 和快捷键。
- `plugins/git4idea/backend/resources/intellij.vcs.git.backend.xml` 中的 Git action 和 group。
- `plugins/git4idea/frontend/resources/intellij.vcs.git.frontend.xml` 中的工具栏和 Search Everywhere 项。
- `platform/vcs/plugin/resources/META-INF/plugin.xml` 装配的通用 VCS 模块。
- `platform/vcs-impl`、`platform/vcs-log` 和 `platform/diff-impl` 的实际页面、设置和编辑器动作。
- GitHub、GitLab、terminal、TextMate、local history 和欢迎页面的实际注册项。这些来源用于完整清单，其中托管集成、终端、全量搜索和 local history 标记为 `post_mvp`。
- `CommunityModuleSets.ideCommon()` 中的全部 module set 和运行时可见页面。
- `ProductModulesLayout.DEFAULT_BUNDLED_PLUGINS` 中的插件。
- `RebasedProperties` 与 `REBASED_BUNDLED_PLUGINS` 中的插件。若代码中仍存在 `BaseIdeaProperties.REBASED_BUNDLED_PLUGINS` 的旧引用，以实际产品属性类为准并在基线中注明。
- GitHub/GitLab 的 extension point、service、editor provider、diff extension 和 clone 扩展。
- `native/` 中的菜单、Touch Bar、文件监听、shell integration 和进程辅助模块。

当前 Git backend XML 静态包含 125 个 action 和 44 个 group。前端 XML 包含 1 个 action 和 2 个 group。这些数量只用于发现明显遗漏，不能代替运行时导出。

每个清单项至少记录：

- 所属 plugin、module、service 或 editor provider。
- action ID、group ID、文本、图标和快捷键。
- extension point、OS 文件关联、命令行入口和单实例行为。
- 可见上下文、启用条件、更新线程和异步行为。
- 打开的页面、对话框、设置或后台任务。
- 成功、取消和失败后的 UI 状态。
- 设置来源文件、key、原生目标 key 和导入状态。
- 原生实现、行为等价实现、明确排除或待确认四种状态。
- 对应的截图、交互测试和性能场景。

每个 bundled plugin、module 和运行时页面都必须有状态。条件注册、动态 group 和运行时快捷键覆盖必须从原版运行时导出。

每个清单项还必须记录范围：`mvp`、`post_mvp` 或 `inventory`。

M0 必须输出完整排除清单。排除表示永久移出产品，需要明确批准，不能在实现中静默删除。将功能推迟到 M5 不是排除。

### 7.10 Git 兼容矩阵

M0 记录原版实际支持的 Git 版本和仓库特性。只读矩阵项必须在 M1 退出前通过差分测试。写矩阵项必须在 M3 前通过。Rust 支持范围不得窄于原版，除非明确批准。

矩阵至少覆盖：

- refs 后端 files/reftable，以及 object format SHA-1/SHA-256。
- reftable 创建、迁移和 SHA-256+reftable 组合。
- bare repository 和 alternates。
- shallow、partial clone、promisor remote 和缺失对象。
- worktree、submodule、sparse checkout 和 sparse index。
- replace refs、grafts、ref namespace 和多 remote。
- fsmonitor、untracked cache、racy index 和 index 扩展。
- Git LFS、clean/smudge filter、textconv、CRLF 和属性规则。
- hooks、credential helper、SSH、GPG、代理和自定义 Git 配置。
- Unicode、长路径、大小写冲突、符号链接和 Windows 保留名称。
- 损坏对象、锁文件、只读仓库、权限变化和磁盘满。

打开仓库时使用 `git rev-parse --show-ref-format` 和 `extensions.refStorage` 检测 refs 后端。`gix` 不支持 reftable 时使用 Git CLI adapter。

M1 的 diff 差分测试必须覆盖 filters、textconv 和 external diff。原生读取不得绕过这些配置来获得“更快但不同”的结果。

每个读路径记录使用 `gix`、Git CLI 或其他 adapter。每个 adapter 都必须运行同一组行为测试。出现差异时优先使用 Git CLI，除非性能测量证明不能接受。

原生版本保持原版的外部 Git 依赖策略。若要捆绑 Git，必须单独评估版本、许可证、安全更新和磁盘体积。

### 7.11 Workspace、文件系统、索引与搜索

`WorkspaceSession` 持有项目、仓库集合、active root、跨仓库日志和共享预算。它不复制各 `RepositorySession` 的 Git 状态。

Rust filesystem layer 负责：

- 目录遍历、文件元数据、仓库检测和 ignore 规则。
- 文件监听、事件合并、溢出 resync 和网络文件系统降级。
- 路径规范化、大小写、符号链接、编码和长路径。
- 有界元数据缓存和磁盘分页。
- 为 status、搜索、索引和 UI 提供同一份文件事实。

文件监听不得阻塞 UI。监听溢出、挂载变化或配置变化时执行有界 rescan。

Rust index 使用异步、增量、磁盘分页设计。索引内容按原版运行时需要选择：

- 文件名和路径。
- 文本内容。
- 文件元数据。
- symbols。只有原版运行时页面需要时才实现。

索引任务支持取消、generation 和配额。索引损坏时隔离并重建。重建不得突破 240 MB 门槛。

为打开仓库、status 和 Log 服务的有界文件扫描、文件名检索和 Git 状态刷新属于 MVP。完整的 Rust search 与持久文本索引属于后 MVP，独立于 UI：

- 文件名、路径、文本、仓库和过滤查询使用统一接口。
- 结果流式返回并增量更新 UI。
- 大结果集不完整物化。
- 查询取消后立即停止索引读取和结果生成。
- 排序、过滤和高亮行为与原版 Search Everywhere 对照。

Rebased 关闭索引时，不构建持久文本索引。文件名搜索和 Git 所需扫描仍可用，并保持原版对应行为。全量 Search Everywhere 不得作为 M4 退出条件。

项目状态、配置、最近项目和 workspace 布局由 Rust application core 管理。设置迁移和磁盘格式使用第 7.6、7.8 节的生命周期规则。

## 8. 测量与验收

### 8.1 统计口径

- 报告门槛：240,000,000 bytes 是设计目标，不是发布门槛。内存按本节方法测量并报告。
- 常规稳定状态：不超过 192,000,000 bytes。
- 发布门槛是正确性和绝对延迟。100 倍提速只作为进取目标报告，不替代绝对延迟。
- 记录冷启动、稳态和全过程峰值。
- 使用发布构建和固定测试数据。
- 包含主进程、渲染辅助进程和应用启动的 Git/凭据辅助进程。
- 用户自己启动的大型程序单独列出，不得掩盖应用辅助进程。

峰值不能只靠定时采样证明。时间序列采样间隔不超过 10 ms。每个进程和子进程还要读取操作系统高水位：

- Windows：`PeakWorkingSetSize`、`PeakPagefileUsage`，并读取 `QueryWorkingSetEx` 的映射页驻留状态。
- Linux：`VmHWM`，并读取 `smaps_rollup` 的 PSS、Private_Dirty 和映射文件页。
- macOS：ledger 或 `phys_footprint` 峰值，并使用 `vmmap` 统计映射页。

三平台统一门槛为“私有脏页 + 映射文件驻留页 + 应用 GPU 分配”。映射页按物理页去重。原始 Working Set、Private Commit、RSS 和 PSS 同时报告。

应用 GPU 分配单独统计：

- Windows：使用 DXGI `QueryVideoMemoryInfo`。
- Linux：使用 DRM fdinfo。
- macOS：使用 IOAccelerator。

最终峰值等于 `max(系统高水位, 时间序列最大值) + 应用 GPU 分配`。进程树同时使用所有进程高水位之和作为保守上界。只统计应用可归属的 GPU 资源，不把整个共享显存池计入应用。

同时记录应用内部分配器高水位。内部分配量不能替代系统内存。

### 8.2 固定场景

| 场景 | 数据与操作 | 通过条件 |
|---|---|---|
| S0 原生 UI 基线 | Log、10 MB 文件编辑器、普通 diff 和三路 merge；M0 在当前工程环境、1920×1080@100% 下运行并截图（含两种 Log 布局）。软件渲染可作为 M0 功能证据。2560×1440@150%、1920×1080@200%、真 GPU 帧时间，以及 Windows 输入法与无障碍推迟到 M6。终端最小竖切可作为探查，不是 S0 通过条件 | M0：100% 档报告内存并截图，竖切功能可用。M6：真 GPU 路径检查帧时间；CJK/死键输入法和各平台无障碍按矩阵验收。三平台矩阵在 M6 完成 |
| S1 小仓库 | 1,000 提交、10,000 文件；打开 Log、Changes、Commit 和普通 diff | 稳态不超过 192 MB，峰值低于 240 MB |
| S2 大历史 | 1,000,000 提交、100,000 工作树文件、5,000 refs；冷加载、首中尾滚动、随机跳转、过滤和刷新 | 全过程峰值低于 240 MB |
| S3 大变更集 | 50,000 项变更树，多选提交，多父 merge 和大文本 diff | 峰值低于 240 MB，交互语义不变 |
| S4 长时间运行 | 20 次仓库开关，30 分钟滚动、过滤和 diff 操作 | 无持续单调增长，最终稳态不超过 192 MB |
| S5 发布矩阵 | Windows、macOS、Linux 的 x86_64 和 aarch64 重复 S0–S4；记录 GPU 型号和驱动 | 每个平台与架构独立通过 |
| S6 后 MVP 产品表面 | 打开已纳入实施的后 MVP 表面，例如终端、Search Everywhere、文件索引、GitHub/GitLab、local history 和欢迎页；覆盖 light、dark 和 high contrast | 仅对已纳入该次发布的后 MVP 项强制执行；峰值低于 240 MB，截图和交互一致。未实施项不阻塞 M4 或 M6 |
| S7 多仓库 | 三个仓库、combined Log、独立 worktree；关闭其中一个仓库 | 峰值低于 240 MB，其他仓库状态不丢失 |
| S8 无 GPU 环境 | VM、RDP 和软件渲染环境 | 提供可用 fallback，或显示明确且可恢复的不支持提示 |

S 场景的通过条件以功能和延迟为主。内存数字是报告目标，不单独作为发布门槛。发布时只要求同一场景不差于原版。

测试仓库必须固定来源和提交。fixture builder 生成 SHA-256 manifest，记录 tree、pack 字节数、对象数、refs、gc 状态和 commit-graph 状态。

原版与 Rust 测量使用同一 Git 可执行文件。每轮重置原版 VCS 缓存，并固定 JVM 参数。报告记录双方可执行文件路径、Git 版本和基准提交。

测试报告记录硬件、操作系统、构建哈希、配置、原始样本和各阶段高水位。

### 8.3 性能验收

原版和 Rust 版本必须在同一机器、同一仓库副本和相同 Git 配置下测量。使用发布构建。冷启动和热缓存结果分开报告。

每个端到端场景从用户操作开始，到 UI 达到最终可用状态结束。不能只记录 core 返回时间。后台尚未完成的必要工作仍计入操作总耗时，同时单独报告首屏时间。

每次测量前后验证仓库状态和索引代际。写操作每轮从相同快照恢复，禁止让提交、refs 或缓存逐轮累积。P1–P3 必须明确已有索引和缓存的前置条件。

冷文件缓存的清理方法按操作系统固定并写入报告。只重启应用进程不等于冷文件缓存。无法安全清理系统缓存时，将结果标为温缓存，不能标为冷启动。

| 场景 | 固定操作 | 性能目标 |
|---|---|---|
| P0 UI 渲染 | 百万行虚拟 Log 连续滚动，打开变更树和可见 diff | 帧时间 p95 不超过 16.7 ms，p99 不超过 33.4 ms |
| P1 大历史小增量刷新 | 百万提交索引已存在，从固定快照创建独立仓库副本，加入预先固定的新提交，刷新并显示最终 Log | 硬门槛为 M0 根据原版基线写下的绝对延迟，且不慢于原版。100 倍只是进取目标 |
| P2 已索引过滤 | 百万提交中执行作者、路径和消息过滤并显示最终匹配结果 | 硬门槛为 M0 根据原版基线写下的绝对延迟，且不慢于原版。100 倍只是进取目标 |
| P3 已计算 diff 重开 | 同一进程关闭 diff 视图并清除内存缓存，保留持久缓存，使用相同内容和选项重开并显示最终 hunks | 硬门槛为 M0 根据原版基线写下的绝对延迟，且不慢于原版。100 倍只是进取目标 |
| P4 冷启动与首屏 | 新进程打开仓库，显示首批 Log 和 Changes | 不慢于原版，并单独记录提速倍数 |
| P5 滚动与随机跳转 | 在百万提交中滚动、跳转到首中尾和切换可见分支 | 缓存未命中响应 p95 不超过 50 ms，p99 不超过 100 ms |
| P6 普通 diff | 打开未缓存的小型和中等文本 diff | 相对原版的耗时回退不超过 5% |
| P7 Git 写操作 | commit、branch、stash 和本地 rebase | 相对原版的耗时回退不超过 5%，不设置 100 倍目标 |
| P8 网络操作 | fetch、pull 和 push | 记录本地耗时和网络耗时，不设置 100 倍目标 |
| P9 终端（后 MVP） | 打开终端，输入 ANSI、超链接、剪贴板和 IME 内容，滚动到 scrollback 末端 | 仅在终端纳入实施后强制执行；输入与滚动帧时间满足 P0，不慢于原版 |
| P10 设置与迁移 | 导入设置，应用 Log 位置、`.idea` 和索引开关，保存并重启 | 端到端正确，不慢于原版 |
| P11 GitHub/GitLab（后 MVP） | 打开 PR/MR 列表、详情、review 和 timeline，并刷新 | 仅在对应托管集成纳入实施后强制执行；UI 响应满足 P0；网络耗时单独记录 |
| P12 搜索与索引（后 MVP） | 在 100,000 文件仓库中构建索引，执行文件名、路径和文本搜索，取消并增量更新 | 仅在全量搜索纳入实施后强制执行；UI 响应满足 P0，端到端不慢于原版；索引成本单独记录。MVP 只要求 Git 所需的有界扫描不慢于原版 |

P1–P3 可以保留 100 倍作为进取目标，但里程碑退出使用绝对延迟。热场景至少测量 30 次，报告中位数、p95 和离散程度。冷场景至少测量 5 次。若报告进取倍数，使用中位数比值：

```text
speedup = original_end_to_end_time / rust_end_to_end_time
```

只有 `speedup >= 100` 时才能将该场景标记为达到 100 倍进取目标。该标记不是 M2、M4、M5 或 M6 的退出条件。微观 OID 查询、单次哈希或纯算法基准只能用于解释收益，不能作为 100 倍宣传依据。

M0 只录制 P0 与 P4 的原版基线。P1–P3 的原版基线与 100 倍判断推迟到 M2 开始前，原版基线不得晚于对应 Rust 实现。该下界必须不小于一帧呈现、必要 fsync 或进程启动，以及测量噪声之和。

原版中位数不满足该下界时，该场景不得继续把 100 倍写为进取目标，必须改为绝对延迟目标。不得在实现后为获得 100 倍而更换场景。M0 结束后，只有下界成立的场景才能在文档中保留 100 倍进取表述。

P1 每轮从未计时的同一快照创建独立仓库副本。索引和缓存副本在计时前预热。新提交的树、父节点、作者和时间固定，并在计时前验证 OID。禁止在同一工作树连续提交。

P2 的索引必须在计时前构建完成。P3 只测同一进程内的视图重开，不包含进程重启。无法满足前置条件时，场景无效。

P0–P12 必须满足绝对延迟门槛，并报告内存。P8 固定仓库大小、pack 大小和 Git 配置，并单独记录 Git 子进程峰值。P8 及同类 pack 场景必须在 M0 或首次可启动 Git 子进程的竖切中提前压测，不得留到 M6。

Git 内部的 `index-pack` 和 `pack-objects` 内存计入 64 MB 子进程预算，仅用于报告。不得据此终止操作，也不得改变 Git 命令参数。合并与原版一致，不设冲突上限。

P8 报告完整进程树内存，并与原版比较。不得因内存改变 Git 参数或终止操作。若早期压测显示某类 fetch/pack 远超目标，在基线文档中记录，并写出预算调整或单独记录的决定。

性能报告还需记录 CPU 时间、磁盘读取量、索引磁盘大小、分配量和后台索引成本。所有性能场景必须满足功能差分测试和 UI 一致性要求。

### 8.4 功能验收

- 原版和 Rust 版本使用同一仓库 fixture 执行差分测试。
- 比较提交顺序、图布局、refs、详情、变更和 diff。
- 比较 Git 写操作后的对象、refs、index 和工作树状态。
- 生成随机 DAG，覆盖 octopus merge、重复父节点、时间戳倒序、浅克隆边界和多仓库。
- 对持久索引、磁盘代际和缓存执行随机关闭及损坏恢复测试。
- 对 pack、commit-graph、配置、diff 和远程输入执行 fuzz 测试。
- 覆盖 hooks、取消、认证失败、损坏仓库、只读文件系统、磁盘满和权限变化。
- 覆盖设置迁移、回滚、local history 保留和原版共存。
- 在代际提交期间执行 SIGKILL 和断电模拟，并运行两个并发应用实例。
- 覆盖 `rebased://`、`.ipr`、文件关联、命令行、单实例、平台菜单和文件对话框。
- 对原版 UI 执行截图和交互矩阵比较。
- 性能门槛是发布条件。内存只报告，不阻塞发布。

## 9. 里程碑

编号说明：完善阶段为 M5，默认发行入口切换为 M6，旧实现清理为 M7。M4 交付第 1.2 节定义的 MVP，而不是完整产品对等。完整复刻由 M5 完成：不并入 M4，也不是 M6 的必要前置，但是必做阶段。M7 只能在 M5 全部完成、并经过一个回滚周期且获得明确批准后开始。

| 里程碑 | 范围 | 完成条件 |
|---|---|---|
| **M0 UI、性能与许可可行性** | 时限 4–8 周。在当前工程环境（可为 Linux，不绑定某台个人电脑）上完成 GPUI Log、10 MB 编辑器、普通 diff 和三路 merge 最小竖切；导出完整功能清单（标注 MVP / M5 / 清单项）、Git 兼容矩阵、设置与资产矩阵；在能运行原版的环境上录制 P0 与 P4 的原版基线；完成依赖许可证审查和 local history 格式审查；用真实 Git 子进程压测并形成预算结论 | 当前工程环境上 release 构建可运行；竖切在 1920×1080@100% 运行并截图，含两种 Log 布局，软件渲染可作为功能证据；许可证门槛通过；Git 子进程压测结论已记录；功能清单、矩阵和能在该环境完成的原版基线已落地。Windows 发布构建、CJK/死键输入法、无障碍树与纯键盘导航、真 GPU 上的 S0/P0 帧时间，以及三档显示、三平台矩阵和 macOS 签名，推迟到 M6。时限结束仍未通过上述 M0 kill gate 时，必须更换 UI 栈或缩小范围，不得进入 M1。终端竖切不是 M0 通过条件 |
| **M1 只读竖切** | 打开仓库、status、Log、详情和文本 diff；完成只读 Git 兼容矩阵 | MVP 只读页面视觉和交互通过；S1、P4、P6 通过；reftable、SHA-256、filters 和 textconv 差分测试通过；这些功能无 JVM |
| **M2 大历史、内存与速度闭环** | commit-graph 利用、磁盘拓扑、持久查询索引、分页、字节缓存、取消、增量刷新和大 diff | S2、S3、S4、P0–P6 通过；P1–P3 达到 M0 写下的绝对延迟，且不慢于原版；不存在无界队列或全内存回退。达到 100 倍可记为进取结果，不是退出条件 |
| **M3 MVP Git 写操作** | Commit、Branches、Diff/Merge、行级暂存、remote，以及凭据与 SSH。stash 与 interactive rebase 默认不阻塞本里程碑，除非已批准提前纳入 | 已纳入范围的写操作差分测试通过；对应 UI 通过；P7、P8 满足延迟门槛；内存报告持续更新 |
| **M4 交付 MVP** | 将打开仓库、Log 两种布局、Changes、Commit、Branches、Diff/Merge、凭据与 SSH 集成为可日常使用的应用；完成 MVP 设置导入和相关 OS 集成 | MVP 功能、截图、交互和迁移矩阵通过；S1–S5、S7 和适用的 P0–P8、P10 通过；已有 MVP 性能结果无回退。S6、P9、P11、P12 以及 GitHub/GitLab、终端、全量搜索、local history 不是本里程碑的完成条件 |
| **M5 完善** | 在 M4 交付 MVP 之后，完全复刻剩余原版功能：终端；GitHub 与 GitLab 托管集成；全量搜索与持久文本索引；local history；其余原版可见页面（如 Project View、欢迎页、Bookmarks、各类查看器）；以及 stash、interactive rebase、shelf、blame、file history。覆盖功能清单中所有尚未完成、且未获批准排除的项 | 各项达到与原版一致的视觉、交互和功能标准；P9、P11、P12 和适用的内存、安全场景通过；关闭搜索索引时行为仍与原版对应开关一致；local history 完成迁移、校验和回滚；Git 增强完成差分测试和 UI 验收。除已批准的排除外，清单中无未复刻项 |
| **M6 发布切换** | 三平台双架构打包、升级、崩溃恢复、缓存故障、安全测试、依赖检查、长时间运行和发行入口切换 | 适用于 MVP 的场景全部通过，默认包括 S0–S5、S7、S8 和 P0–P8、P10；已纳入该次发布的 M5 项按其场景验收；fuzz、故障恢复、签名和更新验证通过；Rust 发布包不包含 JBR；默认发行入口切换到 Rust；原版构建和安装包保留为回滚路径。M5 未全部完成不阻塞切换 |
| **M7 旧实现清理** | M5 全部完成且经过一个回滚周期后，评估删除原版代码、构建和文档 | M5 全部通过；无未解决回滚缺陷；已实施的数据迁移稳定；oracle 同步和许可证不再依赖旧实现；清理范围获得明确批准 |

M0–M4 期间，原版始终是默认构建和发布版本。Rust 版本只作为内部 preview，不进入公开更新通道。

M6 才切换默认安装包、更新通道、文档和下载入口。切换后保留原版构建、安装包和源码作为回滚路径。

M7 才允许清理旧实现。清理不是迁移完成的必要条件。

### 9.1 M5 完善阶段

M5 是 M4 之后插入的正式规划阶段，不是可选项，也不是排除清单。最终必须全部复刻原版功能。本阶段在 M4 交付 MVP 之后开始，可以在 M6 之前进行，也可以与默认发行入口切换并行，或在其后继续，但不得重新打包进 M4。

建议按下面工作项推进，但在不破坏内存、正确性和延迟门槛的前提下，完成一项即可验收一项并随当次发布合入。stash、interactive rebase、shelf、blame 和 file history 如已在 M3 或 M4 经批准提前实施，M5 只验收剩余项。

| 工作项 | 范围 | 完成条件 |
|---|---|---|
| 终端 | 内置终端、PTY、scrollback、IME 和相关设置迁移 | S0 中如有探查结果可参考；P9 和适用的内存场景通过；交互与输入法验收通过 |
| GitHub / GitLab | 登录、PR/MR、review、timeline、clone 和评论等托管 UI | P11 和适用的功能、安全与内存场景通过 |
| 全量搜索与持久文本索引 | Search Everywhere 的完整产品行为，以及文件名、路径和文本索引 | P12 和适用的内存场景通过；关闭索引时行为仍与原版对应开关一致 |
| local history | 独立 store、迁移、回滚和与原版数据的隔离 | 格式审查已在 M0 完成；迁移、校验和回滚测试通过 |
| 其余原版页面与 Git 增强 | Project View、欢迎页、Bookmarks、各类查看器，以及 stash、interactive rebase、shelf、blame、file history；并覆盖功能清单中所有尚未完成、且未获批准排除的 inventory 项 | 对应页面视觉、交互和功能通过；Git 增强完成差分测试和 UI 验收；清单中除已批准排除外无未复刻项 |

M5 未全部完成不得阻塞 M4，也不得单独因此阻塞 M6。全部完成前，不得宣布重写结束，也不得进入 M7。将任何本阶段项永久排除必须获得明确批准。

## 10. 上游同步

本工作在 `Orca121/Rivet` 独立演进。`DetachHead/rebased` 只是行为、UI 和测试数据 oracle，不是合入目标。不要假设 AI 辅助的重写可以贡献回上游：上游 `CONTRIBUTING.md` 不接受 AI 生成代码，外部 PR 须由 `@detachhead` 指派后代开。

原生版本不再维护 JNA adapter patch 集。改用以下流程：

1. 每个里程碑固定一个原版 oracle 提交，并记录基线 SHA。
2. 维护功能、页面、action、交互、图算法和 Git 行为清单。
3. 每次上游同步先比较清单、action XML 和测试数据变化。
4. 将行为变化转成新的差分测试和 UI 基准。
5. 每个里程碑开始前把 oracle 重新 pin 到当前上游提交。
6. CI 检测上游 action、plugin XML 和 testData 变化。变化未分级处理时阻止发布。
7. 每个性能报告记录 oracle SHA、Git 版本和 fixture manifest。
8. UI 基准变化必须人工检查，不能批量覆盖截图。

M0–M4 的上游代码同步只进入原版实现。Rust 版本根据变化更新行为矩阵、测试和 UI 基准，不直接合并上游 Java/Kotlin 代码。

M6 冻结原版 oracle 和发布配置。切换后，上游只作为行为、UI 和测试数据参考。

M7 清理旧实现前，必须确认 M5 已全部完成，并且不再需要从上游同步本仓库中的原版代码。

上游同步仍是持续成本，但同步对象从 FFI 替换点改为行为和测试契约。同步是为了保持 oracle 有效，不是为了把 Rust 实现推回上游。

## 11. 风险登记

| 风险 | 应对 |
|---|---|
| 原生 UI 只能做到相似，不能做到一致 | M0 先验证 Log 和 diff；逐页面截图与交互验收，不接受“基本完成” |
| GPUI 的编辑器、输入法或无障碍能力不足 | M0 在工程环境上验证编辑与竖切输入；M6 验证各平台输入法与无障碍；M4 验证已纳入范围的 MVP 页面无障碍矩阵；后 MVP 页面在纳入实施后再补验；必要时更换原生实现 |
| 大历史全量布局需要全局信息 | 在磁盘预计算全局布局，内存只保存分页结果 |
| 刷新产生双倍峰值 | 使用磁盘代际、增量页和原子切换 |
| `gix` 与 Git CLI 行为不同 | 使用同一接口的差分测试；不一致时使用 Git CLI adapter |
| Git CLI 子进程导致峰值超标 | 将子进程纳入测量，限制并发和输出缓冲 |
| 大 diff 或多选提交耗尽内存 | 临时文件、惰性模型、字节预算和有界并发 |
| 分配器释放后仍保留 RSS | 同时测量峰值与稳定值；按实测选择分配器和缓存策略 |
| 内存映射导致统计膨胀 | 统计驻留页，不将 mmap 视为免费缓存 |
| 功能范围在重写中缩小 | 从完整运行时导出清单并标注范围；每个 plugin、module、页面和 extension point 都有状态；排除项必须批准；M5 不得静默并入 M4，也不得被标成排除或从规划中省略 |
| 双轨实现长期漂移 | 原版和 Rust 使用同一 oracle、矩阵和差分测试；每个里程碑重新固定基线 |
| 发布切换后无法回滚 | M6 保留原版构建、安装包、更新通道和源码；数据格式支持回滚 |
| 上游同步破坏 Rust 行为 | M0–M4 只同步原版代码；Rust 根据行为变化更新测试和矩阵 |
| reftable 或特殊仓库在 M1 后才暴露 | M1 前完成只读兼容矩阵；不支持时使用 Git CLI adapter |
| 持久代际在崩溃后引用缺失页 | 使用 manifest、校验和、fsync 顺序、OS 锁和引用计数；运行断电与并发测试 |
| 不可信仓库执行外部命令或泄露凭据 | 打开时计算 trust state；不可信仓库只读并禁止 filters、textconv、fsmonitor 和凭据 |
| Git 子进程突破 240 MB | 在 M0 或首次 Git 竖切用真实 fetch/pack 和大 merge 压测，并记录数字；不得为此改变 Git 参数或终止操作。超限时调整预算目标，或把该场景单独记录 |
| 发布或更新制品被替换 | 签名全部制品和 TUF/Ed25519 清单；客户端内置公钥并拒绝回滚 |
| 第三方内存数字误导决策 | GitComet、GitUI、Tauri 等数字只作参考，以本项目 S0–S8 为准 |
| 百倍结果只覆盖热缓存 | 100 倍只是进取目标；冷启动、首次查询和最终完成时间必须单独报告，同时公开索引成本 |
| 把 M5 塞进 M4 或把 100 倍写成硬门槛 | 以第 1.2、1.3 和 9.1 节为准；评审时核对里程碑退出条件 |
| 将 M5 范围内的功能当作可选项，或未批准就排除 | 最终必须全部复刻；排除须明确批准；M7 前必须完成 M5 |
| M0 超过 4–8 周仍未通过 kill gate | 更换 UI 栈或缩小范围，不得直接进入 M1 |
| 误将本 fork 的工作按可合回上游来规划 | 本重写留在 `Orca121/Rivet`；上游仅作 oracle |
| 预取和并行导致缓存抖动 | 监控命中率、换页和 I/O 等待；减少并发后再调整缓存，不突破内存预算 |
| 持久索引返回过期结果 | 索引键包含数据代际和算法版本，并持续运行原版差分测试 |

## 12. 实施约束

- 新 Rust 代码遵守 `.agents/skills/rust-code-style/SKILL.md`。
- UI 和模块接口设计使用深模块。调用者和测试通过同一 session 接口验证行为。
- 用户可见字符串继续使用可本地化资源。
- 新 Cargo workspace 接入现有构建和打包流程。
- 修改 Bazel/Starlark 后运行 `bazel run //:format.check`。
- 只有新增或修改 JPS 模块时才修改 `.iml`，并运行既有生成流程。
- 每个里程碑先运行对应功能和 UI 测试，再运行当前范围内受影响的 S/P 场景。后 MVP 场景只在对应功能纳入实施后强制执行。
- 性能优化必须附前后测量。没有基线和 profile 数据时，不进行复杂优化。
- 优化不得改变 Git 锁、持久化、错误处理或 UI 语义。

### 12.1 发布构建门槛

- 提交 `Cargo.lock`。依赖更新必须重新运行许可证和漏洞扫描。
- 运行 `cargo fmt --check`、`cargo clippy --all-targets` 和全部 `cargo test`。
- M0–M4 的 CI 同时构建和测试原版与 Rust 版本。
- M0–M4 不改变原版发布配置、默认更新通道和安装包。
- M6 同时生成原版与 Rust release candidate，再切换默认发行入口。M6 的功能前置是 MVP，不是全部 M5。
- 六个平台架构组合分别运行 release 构建、UI 测试，以及适用于该次发布范围的 S/P 场景。未纳入的后 MVP 场景不作为发布阻塞项。
- release 使用 split-debuginfo，生成 PDB、dSYM、DWARF 和稳定 build ID。
- 每个发布版本保留符号并上传到访问受控的符号服务器。
- CI 使用合成崩溃验证符号化。符号不得包含源码路径或个人信息。
- Windows 签名安装包、全部可执行文件、DLL 和 updater。
- macOS 签名全部 bundle 内容，完成 hardened runtime、entitlements、notarization 和 stapling。
- M0 确认 Apple Developer ID 和 notarytool 凭据路径。无法取得时，必须明确批准继续发布未签名包。
- Linux 为 AppImage 和更新制品发布签名及校验和。
- 自动更新使用离线签名的 Ed25519/TUF 清单。客户端内置公钥并在替换前验证。
- 更新拒绝低于当前版本的清单，使用双目录原子切换并保留上一已签名版本。
- 自动更新失败必须回滚。升级不得破坏设置或缓存格式。若该版本已包含 local history，也不得破坏其数据。
- winget、Homebrew 和其他渠道发布对应校验和与签名。
- 明确最低操作系统、GPU 驱动和 Git 版本。
- S8 必须提供软件渲染 fallback，或显示明确且可恢复的不支持提示。
- Rust 默认发布包不得包含 JBR 或 JVM 运行时。原版回滚包保持原有内容。

## 13. 下一步

只启动 M0，时限为 4–8 周：

1. 构建并运行原版 Rebased，确认调试、Git 功能和发布配置可用。工作目录是 `Orca121/Rivet`。
2. 创建 `docs/rust-migration/` 基线、功能、UI、Git、设置、资产和性能文档。功能清单必须标注 `mvp`、`post_mvp` 或 `inventory`。
3. 建立原版 UI 基准，覆盖 Log 两种布局、编辑器、普通 diff、三路 merge 和 MVP 关键交互。终端截图可作后 MVP 参考，不是 M0 通过条件。
4. 从固定原版运行时导出完整 action、group、extension point、页面和排除清单。
5. 建立 Git 版本、refs 后端和仓库特性兼容矩阵。
6. 建立设置、资产来源和 local history 迁移矩阵。local history 在 M0 只做格式与许可证审查。
7. 在能同时运行原版与 Rust 的环境、于真实仓库上录制原版 P0 与 P4 基线，不绑定某台个人电脑。P1–P3 的录制与 100 倍判断推迟到 M2 开始前，不阻塞 M0。
8. 固定 GPUI 版本或提交，审查完整依赖、许可证和漏洞。
9. 确认 macOS 签名路径。该项推迟到 M6；M0 只记录未决状态。
10. 创建 `native/rebased/` Cargo workspace。
11. 实现 GPUI Log、10 MB 编辑器、普通 diff 和三路 merge 最小竖切。不要把终端或托管集成作为本步骤的完成条件。
12. 验证 Windows 上的 CJK/死键输入法、纯键盘导航和 UIA 无障碍树，以及 macOS 与 Linux 无障碍。该项推迟到 M6，不是 M0 的 kill gate。
13. 建立进程树内存、系统高水位、GPU 分配、端到端计时和报告。
14. 在当前工程环境、1920×1080@100% 下运行竖切并截图，报告 UI 内存。软件渲染可作为 M0 功能证据。真 GPU 上的 S0 与 P0 帧时间，以及 150% 与 200% 显示档，推迟到 M6。
15. 用真实 Git 子进程压测 240 MB 峰值和 64 MB 单子进程树预算，至少覆盖大型 fetch/pack 和大型 merge。超限时调整预算目标或单独记录，不得改变 Git 行为。
16. 对截图、编辑器、迁移矩阵和依赖许可证做 M0 评审。确认时限内 M0 kill gate 已通过；否则更换 UI 栈或缩小范围。输入法、无障碍和真 GPU 帧时间在 M6 评审。

M0 通过后再启动 M1。不要先投入 JNA、完整 Git 写操作、M5 页面或全量页面复刻。功能清单中的 `post_mvp` 与 `inventory` 项必须进入第 9 节 M5，不得在规划中省略。

---

## 附录 A：参考项目

| 项目 | 技术栈 | 用途 |
|---|---|---|
| `Auto-Explore/GitComet` | Rust + GPUI + gix | 大仓库紧凑索引和分块加载参考 |
| `noahbclarkson/rgitui` | Rust + GPUI | 提交图、行级暂存和三路冲突参考 |
| `danpercic86/bonsai` | Tauri + Rust(libgit2) + React | Git 功能和历史规模参考 |
| `Dancode-188/graft` | Tauri + Rust + React | 命令面板和交互式 rebase 参考 |
| `huiyi-li/idea_GitTools` | Tauri + Rust + Preact + CodeMirror | JetBrains 风格界面参考 |

这些项目不能证明 Rebased 可以达到同一内存数字。功能、平台和统计口径不同。

## 附录 B：许可证约束

`LICENSE.txt` 使用 JetBrains Open-Source Build Terms v1.3，并声明底层软件采用 Apache 2.0。`NOTICE.txt` 声明包含 IntelliJ IDEA 代码。第三方组件、图标、字体和文案仍按各自许可证处理。

移植源码或资源时需要：

- 保留适用的版权和许可证声明。
- 区分 Apache 2.0 代码与第三方资源。
- M0 审查 GPUI、`gix`、diff 库及其完整依赖闭包。
- M1 完成全部 UI 图标、字体、TextMate bundle 和文案许可证审查。
- M6 复核最终安装包、新增资产和第三方声明。
- 每次依赖升级重新生成许可证和漏洞报告。
- 将许可证审查纳入 M0、M1 和 M6。

本节只是文件梳理，不构成法律意见。

## 附录 C：参考迁移方案取舍

已吸收：

- 先构建并记录原版基线。
- M0–M4 保留原版代码和发布，M6 再切换发行入口。M5 完善阶段可在切换前或后进行。
- 使用功能、UI、Git、设置和资产矩阵。
- 先理解行为，再设计 Rust-native 模块。
- 增加 Action registry 和 event-driven application core。
- 增加 Rust filesystem、index 和 search 分层。
- 上游同步从代码同步逐步转向行为和 UI 参考。
- 实施与审查代理在架构变化时更新文档。

未采用：

- 现有 Swing UI 通过 JNA/JNI 调用 Rust Git 后端。
- 在 M0 前按功能机械拆分大量 crate。
- 将 UI 目标放宽为“视觉接近”。
- 在主路线中并行评估多个 UI 框架。
- 将 OpenCode、Pi、OMP 等具体代理名称写入架构。
- 使用没有场景、统计口径和绝对下界的性能目标。

这些取舍以无 JVM、适用场景的 240 MB 峰值、当前里程碑范围内的 UI 一致性，以及内存、正确性与绝对延迟三项发布门槛为优先。P1–P3 的 100 倍只作为进取目标，服从 M0 的基线判断。M4 交付 MVP，完整复刻由 M5 完成，是重写的最终目标。
