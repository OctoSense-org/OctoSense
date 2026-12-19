# OctoSense

<img src="desktop/packaging/icons/icon.svg" width="96" height="96" alt="OctoSense" />

[English](README.md) | 简体中文

[宿主 OS API 状态](docs/host-os-api-status.zh-CN.md)记录文件、定位和外部链接支持，以及已有服务、剩余缺口和验证范围。

[OctoSense Updates](docs/updater.zh-CN.md) 检查并下载经过校验的宿主发行版，再打开操作系统安装流程。桌面 RC6 已发布此功能。RC5 及更早版本须先手动升级一次，才能用它更新后续版本。

源码构建新增 macOS **Install & Restart**，沿用应用关闭确认并保留旧应用包；RC6 尚不包含此功能。详见[更新器指南](docs/updater.zh-CN.md)。

[能力声明与执行边界](docs/capabilities.zh-CN.md)说明声明式 API、用户同意、账户和应用隔离。

**桌面预发布版下载：** [OctoSense 0.1.0-rc.6](https://github.com/OctoSense-org/OctoSense/releases/tag/desktop-v0.1.0-rc.6) 包含应用契约 1.12.0、WASI TCP/UDP/DNS、共享组件、GitHub 证明应用安装及 OctoSense Updates。请选择与操作系统和架构对应的安装包。发行说明记录了经过验证的校验和、GitHub 签名、各平台验收范围及剩余限制。此桌面发布不会更新 Android Home。

用自己的邮箱[复现真实邮件 → 卡片 → Calendar 演示](docs/demos/mail-calendar/README.zh-CN.md)：固定源码版本、重要邮件策略、虚构测试输入、人工修改草稿和日历跳转。

OctoSense 是运行在普通操作系统之上的 Agent Shell。从屏幕上看，它就是你熟悉的启动器和应用；在它们背后，一个 AI 内核运行着为用户做事的**系统 Agent**，以及每个应用各自的**应用 Agent**。Agent 要动用应用、有风险的操作要找用户，都只能经过 Shell。

本仓库存放 Shell、Shell 服务、系统应用，以及由它们构建的三个产品。大多数原生应用来自其他仓库：OctoSense 的 Makepad fork、App Hub 和 Rinx（见[依赖](#依赖)）。

脚本应用在桌面和手机端共用[自适应主题与布局](apps/README.zh-CN.md#共用外观)。[本机原生 UX 检查](tools/app-ux/README.zh-CN.md)验证真实交互和保存状态；手机尺寸预览与真机验收分别记录。

[图标设计规范](docs/design/icon-family/README.zh-CN.md)定义共用的视觉语言，并提供 28 个 SVG 替换图标与 Rinx 原始图标，附前后对比、尺寸检查图。批准的图标已接入源码构建的共享 Shell 及系统应用包，包括浏览器的 C5 夜色罗盘。本地图标覆盖层保持 Makepad 图标文件原样，并保留上游新增的应用身份。

| 产品 | 是什么 | 位置 |
| --- | --- | --- |
| **OctoSense 桌面端** | 在 macOS、Windows 或 Linux 上作为一个 Makepad 窗口运行的 Shell；各平台要求和验收范围见发行说明 | [`desktop/`](desktop/README.zh-CN.md) |
| **OctoSense Home** | 手机 Shell，可作为普通 Home 应用安装在任意 Android 手机上（也支持 OpenHarmony 和 iOS 模拟器） | [`phone/`](phone/README.zh-CN.md) |
| **OctoSense ROM** | 面向 OnePlus 6 的 LineageOS 22.2，预装 Home、具有系统权限的系统桥、Quickstep 和 SystemUI | [`rom/`](rom/README.zh-CN.md) |

> **要开发 OctoSense 应用？** 开发、检查或发布应用都不需要本仓库。请从 [OctoSense App Flow](https://github.com/OctoSense-org/OctoSense-App-Flow)（原 Design Flow；先读 `AGENTS.md`，再读 `docs/QUICKSTART.md`）和 [OctoSense-App-Hub](https://github.com/OctoSense-org/OctoSense-App-Hub) 开始。[`apps/`](apps/README.zh-CN.md) 中的系统应用就是完整的示例。只有想在发布前先在 Shell 里试用自己的应用时，才需要从这里构建桌面端 Shell（[PUBLISHING §4](https://github.com/OctoSense-org/OctoSense-App-Flow/blob/main/docs/PUBLISHING.zh-CN.md#4-在本地演练商店流程)）。

[原生图表 API](docs/charts.zh-CN.md) 介绍完整应用与 Glance 共用的 Makepad D3 组件、兼容性要求及数据处理限制。桌面 RC6 已包含这项集成。

Android 桌面支持从左右边缘滑动翻页、衔接松手速度的弹簧吸附，以及搜索和 Glance 列表的弹性滚动；应用和已展开卡片仍使用返回手势。参见[手机手势说明](phone/README.zh-CN.md#手势)。

## 关键概念

| 术语 | 在这里的含义 |
| --- | --- |
| **octos** | 用 Rust 编写的开源 Agent 内核（[octos-org/octos](https://github.com/octos-org/octos)）。它运行 Agent **会话**：一段与模型的对话，带有自己的工具、记忆和工作区文件夹。一个会话可以拥有其他会话，称为 **peer**。OctoSense 每台设备运行一个 octos。 |
| **OUP** | octos UI 协议：octos 与其客户端之间的 JSON-RPC 2.0 消息（`octos-ui/v1alpha1`），通常经由内核的 stdin 和 stdout 传递。 |
| **Shell** | 设备上唯一的 OctoSense 进程。它绘制全部界面、托管应用，并持有与 octos 之间唯一的完整连接。桌面端和手机端构建的是同一个 crate：`crates/shell`。 |
| **系统 Agent** | 用户的助手：一个 octos 会话，拥有并监督所有应用 Agent。 |
| **应用 Agent** | 对应某个应用、某个账户的一个 octos peer，所以登录了两个账户的邮件应用有两个 Agent。每个 Agent 有自己的记忆、对话记录、模型和工具列表，通常还有一个工作用的文件夹。 |
| **通道** | 应用 Agent 并行进行的两段对话之一：系统 Agent 的通道，以及用户的通道；应用自己发起的回合也走用户的通道。 |
| **原生应用** | 用 Makepad 构建、登记在 [`native-apps.json`](native-apps.json) 中的 Rust 应用。它作为模块运行在 Shell 内，或作为独立的沙箱进程运行（桌面端的 Terminal）。 |
| **脚本应用** | 一个 OctoScript 应用包：manifest、用 Splash（Makepad 的界面脚本语言）编写的界面，以及可选的、写在 `tools.json` 里的 Agent 工具。它只能通过 `host.request` 访问 Shell。系统应用（邮件、日历、新闻等）和所有商店应用都是脚本应用。 |
| **Card runner** | App Hub 运行脚本应用的环境，位于 Shell 进程内：每个应用实例一个隔离的脚本虚拟机，有自己的文件 jail 和配额。 |
| **宿主服务** | Shell 中的 Rust 代码，负责应答某一族 `host.request` 调用（`mail.*`、`calendar.*`），并执行该应用的 Agent 工具。 |
| **peer link** | 除 Rinx 外，原生应用经 Shell 与自己的 Agent 通信的方式：使用 Makepad 的 `OctosPeer` 客户端；应用是进程时走它的 hub 连接，是模块时走一条内存中的通道。 |
| **glance 卡片** | 应用或它的 Agent 发到 glance 面板（桌面端）或 glance 页面（手机端）上的小卡片。它要么是 L0 卡片（只有声明：数据由宿主填入，没有表达式，也没有调用），要么是 Splash 脚本。 |
| **审批路由** | Shell 中决定一次工具调用是直接运行、需要用户确认还是被拒绝的代码。 |

想按顺序读源码，请从[从应用窗口到 Agent 回合](docs/architecture-walkthrough.zh-CN.md)开始。[产品导读](desktop/docs/code-walkthrough.zh-CN.md)补充了各个产品的运行方式。

连接账户的 App Hub 示例共用宿主持有的 GitHub/Google OAuth 服务，无需创建 OctoSense 账户。请从[服务与示例指南](crates/oauth-service/README.zh-CN.md)和 [ADR 0010](docs/adr/0010-shared-oauth-and-connected-apps.zh-CN.md)开始。GitHub Notes 复用 Rinx 的 Markdown 编辑器；Inbox Assistant 和 Google Calendar 都是普通应用包。**服务商登录需要发行方提供 OAuth 客户端注册信息。** RC2、RC1 和较早的 beta.2 下载包均未包含这些信息；RC6 发布工作流也未提供服务商注册信息。运维人员须提供私有宿主 `oauth/clients.json` 配置，或按[注册设置](crates/oauth-service/README.zh-CN.md#配置发行版本维护者)构建。从 App Hub 安装应用不会自动配置其服务商登录。普通应用用户应拿到已配置的发行包。真实 GitHub 和 Google 账户的登录已在 macOS 上通过，[macOS 测试账户的 Calendar 登录与保存](tools/connected-e2e/evidence/calendar-login-20261007.json)也已在收据记录的构建上通过，但这不代表 Google 已完成公开验证。GitHub 写入和 Gmail 发信仍未验证，Android 上的 Google 登录还需要原生授权适配器。

此源码构建中的 App Hub 默认使用带 GitHub 证明的签名目录，并通过应用契约 1.12.0（桌面 RC2 为 1.10.0，RC1 为 1.8.0）支持 `publisher-github-v1` 的 Release。开发者通过 [App Hub 提交 issue](https://github.com/OctoSense-org/OctoSense-App-Hub/issues/new?template=submit-app.yml) 申请发布。App Hub 只接受带 GitHub 证明的 Release，因此开发者无需发布者密钥：应用的公开仓库就是它的发布者身份（[App Hub ADR 0002](https://github.com/OctoSense-org/OctoSense-App-Hub/blob/main/docs/adr/0002-github-attested-publisher-identity.zh-CN.md)）。准入仍须由 Hub 管理员批准。首次获取签名目录需要网络连接，旧的离线签名目录不会转换成 GitHub 证明。使用自定义的本地测试签名目录时，可以在全新的应用数据目录下显式设置 `OCTOSENSE_HUB_CATALOG=legacy`；已有 v2 缓存的应用库会拒绝这种降级。beta.2 不支持这种发布方式。RC2 可以安装与其兼容的 GitHub 证明应用；要求共享组件或更新宿主 API 的应用需要兼容的新宿主，详见[能力与发布状态](docs/capabilities.zh-CN.md)。

[手机上的 App Studio](docs/adr/0006-app-studio-on-the-phone.md) 现已提供开发者工具，可检查、打开、观测、操作并本地安装离线 `main.splash` 应用。预览状态可丢弃；已安装应用的状态在开发者授权范围内持久保留。参见 [Studio 代码导读](docs/architecture-walkthrough.zh-CN.md#从-agent-调用跟到-app-studio-中可运行的应用)。

在包含 Studio AI 工具且已配置主模型的版本中，点击 **Build This App** 即可生成离线预览。Studio 仅在本轮授权 Assistant 操作该预览，无需开启开发者模式或 App Hub。成功打开预览后，进入 **My Work → Build**。选择 **Review** 重新运行该预览，选择 **Apply** 将其保存为新版本，或选择 **Discard** 保留当前版本。仅收到文字回复时，项目内容不会改变。

**Open saved app** 在临时创作者沙箱中运行已验证的版本，无需调用模型。**Refine with text** 从已保存的文件开始修改。另行授予开发者权限后，在 Assistant 中紧接着提出修改要求时，如果打开的是同一项目目录和应用 ID，也可以查看并应用修改结果。点击版本按钮可逐步回退到最初的模板。**Install to Home** 和 **Export pack** 分别安装和导出已应用的版本。手动安装到主屏幕的应用在离线创作者沙箱中运行，预览会话结束后仍可使用。

模型从头编写的 Task Planner 在合并 `main` 之前已在 OnePlus 6 上通过 129 次真机工具调用，合并之后另一个 Task Planner 又在一部普通小米手机上通过了同样的验证（见[再次验证](docs/studio/xiaomi-revalidation.md)），两次都覆盖交互和已安装状态持久化；[竖屏应用与键盘视觉评审](docs/studio/oneplus6-validation.md)在两部手机上都已通过。故障注入仍待完成；图像生成、可编辑工具箱流程与公开发布仍是后续工作。Home 的[构建选项](phone/README.zh-CN.md#构建与运行)提供开发者模式和独立测试包。

## 整体如何运作

每台设备一个 Shell 进程，每个 Shell 一个 octos 内核，每个 Agent 都是这个内核中的一个会话。Shell 是内核唯一的完整客户端：它启动 octos 并持有宿主 token，启动每个应用 Agent 的回合，转交每一次对应用工具的调用，并掌管所有审批。应用从不直接与内核通信。

![OctoSense processes and connections](docs/images/agents-processes.png)

<details><summary>文字版（Mermaid）</summary>

```mermaid
flowchart LR
  person(["用户"])
  ext["Talk to Octos 客户端<br/>网页或终端，需手动开启"]
  subgraph shellp["OctoSense Shell 进程"]
    ui["窗口管理器、启动器、<br/>系统对话、Ask app 面板、面板"]
    mods["原生模块<br/>App Hub、Rinx、Notes、Clock 等"]
    runner["Card runner<br/>脚本应用、glance 卡片"]
    aihost["ai-host + app-peers 代理<br/>宿主连接"]
    relay["宿主工具中转"]
    router["审批路由"]
    svc["应用宿主服务<br/>mail、calendar、news"]
  end
  term["Terminal<br/>在系统沙箱中的进程应用"]
  subgraph kern["octos 内核：子进程，OpenHarmony 上在进程内"]
    sys["系统 Agent<br/>系统会话"]
    peers["应用 Agent<br/>每个应用、每个账户一个 peer"]
  end
  person --> ui
  ui --- mods
  ui --- runner
  ui -->|"用户的回合：<br/>Ask app、卡内对话"| aihost
  mods -->|"OctosPeer、OctosAppService"| aihost
  runner -->|"host.request octos.*"| aihost
  term <-->|"hub：画面、AI bus"| ui
  term -.->|"peer link"| aihost
  aihost <-->|"OUP，宿主 token"| kern
  sys -->|"peer_send_input"| peers
  kern -->|"peer/tool/call、审批"| relay
  relay --> router
  relay -->|"应用的工具"| svc
  svc -->|"glance.publish：卡片"| runner
  ext -.->|"外部 token：<br/>只能用系统对话"| sys
```

</details>

- **Shell** 承载窗口管理器、原生应用、运行脚本应用的 Card runner、系统对话、审批路由和宿主工具中转。它的 AI 部分是 [`crates/ai-host`](crates/ai-host/README.md)，其中的 [app-peers 代理](crates/app-peers/README.md)负责驱动每个应用 Agent。
- **octos 内核**（[`crates/kernel`](crates/kernel/README.zh-CN.md)）在第一个连接到来时启动，随 Shell 一起退出。桌面端和 Android 上，它是通过 stdio 讲 OUP 的子进程；OpenHarmony 上，它在 Shell 进程内运行；iOS 上没有内核。用户在 **AI providers** 应用中、在宿主面板上选择模型并输入密钥。密钥留在 Shell 一侧（macOS 上存入钥匙串，其他平台存入 Shell 自己数据目录中的文件），永远不会到达应用。
- **进程应用**在 Shell 之外运行，处在系统沙箱中（macOS 上是 Seatbelt，Linux 上是 Landlock 和 seccomp，Windows 上尚未实现）。目前的进程应用是 Terminal 和 Task（Task Manager，没有 Agent），而且只在从源码检出构建的桌面端上；发布包还不附带它们的二进制，所以发布包里 Terminal 运行在 Shell 内，也没有 Task。Terminal 通过 Shell 的本地 hub 发送画面，并通过同一连接上的 peer link 使用自己的 Agent。
- **外部客户端**（Talk to Octos，需手动开启）可以凭受限的 token 从浏览器或终端使用系统对话，但拿不到任何应用 Agent、`peer/*` 方法或宿主工具。

可选的 AppCard 原型是唯一的例外：它不经过代理，而是自己打开内核连接。想看带代码路径的完整说明，请读 [docs/architecture.zh-CN.md](docs/architecture.zh-CN.md)；信任模型以及如何在本地测试 AI 服务，见 [docs/ai-services.zh-CN.md](docs/ai-services.zh-CN.md)；背后的决策见 [ADR 0004（英文）](docs/adr/0004-native-apps-hosting-and-peers.md)。

### 系统 Agent 与应用 Agent

**系统 Agent** 是 octos 会话 `_main:api:octosense#system`。用户在系统对话中与它交谈：桌面端按 F8 或点 Dock 上的 Assistant 图标，手机上点 Assistant 磁贴。它有两组工具：

- **它自己的内核工具**，即 [`SYSTEM_AGENT_TOOLS`](crates/kernel/src/system_tools.rs) 中固定的列表：用于监督应用 Agent 的 `peer_*` 工具，以及自己工作区里的文件、记忆、向用户提问和网页搜索。octos 自带的 shell 工具永远不在其中。
- **Shell 为它注册的宿主工具**：`agents.list` 和 `agents.ask` 用来查找应用 Agent、请用户允许某个 Agent；`agents.provision` 和 `agents.status` 用来运行邮件的新邮件自动处理；Setup 中的 Command execution 开关打开、且 Terminal 作为独立的沙箱进程运行时，还有 `terminal.run`；以及原生应用共享给它的只读工具（见下表最后一列）。

系统 Agent 永远不能批准工具调用，只有用户可以。

**应用 Agent** 要等用户允许后才会存在，每个应用只问一次。它何时运行取决于应用的类型：

- **脚本应用**的 Agent 在获准时立即准备好，此后每次启动时也会准备，并注册应用的工具，所以即使应用没有打开，系统 Agent 的 `peer_list` 也能看到它。
- **原生应用**的 Agent 属于应用已打开的窗口，只在应用打开期间运行；它的记忆和对话记录在两次打开之间会保留。它的工具也在那个窗口里运行：Notes 没打开时，调用会回答 “Open Notes first”。

退出登录会保留 Agent；删除账户或卸载应用会清除它的对话记录和记忆。

以下应用有 Agent：

| 应用 | 类型 | 它的 Agent 自己的工具 | 系统 Agent 可以调用 |
| --- | --- | --- | --- |
| Rinx（Matrix 聊天） | 原生，在 Shell 内 | octos 的文件、记忆和网页工具 | – |
| Terminal（桌面端） | 原生；源码检出构建中为独立进程，发布包中在 Shell 内 | `terminal.read_screen`、`terminal.read_scrollback` | `terminal.run`，只在它作为独立的沙箱进程运行时提供，受 Setup 开关控制，每条命令都要批准 |
| Calculator、Clock、Notes、Reminders、Weather | 原生，在 Shell 内 | 各自的只读工具 | 同样的只读工具 |
| App Hub | 原生，在 Shell 内 | `apphub.search`、`apphub.installed`、`apphub.updates`，只读：安装和更新仍在 App Hub 自己的界面上进行 | 同样的只读工具 |
| 邮件 | 脚本应用 | 绑定当前登录账户的 `mail.*` 工具：读取、卡片（`mail.publish_card`），以及它可以提议但永远不能发送的回复草稿 | – |
| 日历 | 脚本应用 | `calendar.events`、`calendar.add_event`、`calendar.remove_event`（先问用户）、`calendar.notify`、`calendar.agenda` | – |
| 新闻 | 脚本应用 | `news.list`、`news.read`、`news.notify` | – |
| 相册、地图、YouTube；手机上的相机 | 脚本应用 | `<app>.notify` | – |

AI providers 没有 Agent。

### 系统 Agent 如何与应用 Agent 通信

系统 Agent 从不自己执行应用的工具，而是请应用的 Agent 去做：

1. 系统 Agent 调用 `peer_send_input`，用普通的话写下请求。
2. octos 不自己运行这一轮，而是把它作为 `peer/input` 事件交给 Shell。
3. Shell 在应用 Agent 的会话上启动这一轮，带着应用的工具、记忆和审批规则。如果用户没有允许这个 Agent，或者账户已退出登录，Shell 会拒绝这次输入。
4. 结果写到 peer 共享的**黑板**上，系统 Agent 用 `peer_gather` 读取。

下图中，用户请系统 Agent 在 glance 屏幕上提醒自己，邮件的 Agent 随后发出一张卡片：

![From the system agent to a card on the glance screen](docs/images/agents-card-flow.png)

<details><summary>文字版（Mermaid）</summary>

```mermaid
sequenceDiagram
  autonumber
  actor P as Person
  participant S as System agent
  participant B as Shell: app-peers broker
  participant A as Mail's agent (kernel-issued peer)
  participant R as Shell: tool relay
  participant M as Mail's host service
  participant G as Shell: glance service
  P->>S: "Tell me on the glance screen when ..."
  S->>B: peer_send_input (octos delivers peer/input)
  B->>A: turn/start on the peer's session, with Mail's tools
  A->>R: peer/tool/call mail.notify {title, body}
  R->>R: grant, consent, schema, budget
  R->>M: run on Mail's host service
  M->>G: glance.publish as os.mail: notice.card, notify
  G-->>P: desktop: a toast and the glance panel; phone: a shade notification
  M-->>R: {card_id}
  R-->>A: peer/tool/result
  A-->>S: the turn's result on the blackboard (peer_gather)
```

</details>

`<app>.notify` 工具填充固定的卡片模板（[`notice.card`](crates/shell/resources/glance/notice.card)，或日历的[日程与议程卡片](apps/calendar/host-service/resources)），模型只负责文字。邮件另有 `mail.publish_card`，它接收模型编写的卡片，检查后再发布。无论哪种方式，Shell 都以已准入应用的身份发布；`glance` 声明描述用途，卡片验证和调用方检查仍然有效。

邮件的 Agent 也可以自己启动。用户登录、允许邮件的 Agent，并请系统 Agent 打开新邮件处理（`agents.provision`）之后，宿主会独立于模型回合在后台同步收件箱，把每封新邮件排入队列交给 Agent。Agent 用绑定账户的工具读取邮件，自己判断要不要发卡片。内置路径详见[邮件事件导读](docs/mail-agent-events.zh-CN.md)。独立安装的 Gmail 应用也能通过已连接账户服务收到同类事件：它们声明绑定账户的触发器 `<应用短名>.new_message`，其中应用短名是应用 id 的最后一段（见 [OAuth 指南](crates/oauth-service/README.zh-CN.md)）。

### 一个应用 Agent，两条通道

系统 Agent 和用户与同一个应用 Agent 对话，但各走各的通道：

![One app agent, two lanes](docs/images/agents-two-lanes.png)

<details><summary>文字版（Mermaid）</summary>

```mermaid
flowchart TB
  sys["系统 Agent"]
  person(["用户"])
  mini["Rinx 小程序"]
  subgraph peer["应用 Agent：每个应用、每个账户一个 peer"]
    direction TB
    lane1["系统 Agent 的通道<br/>peer 会话 #peer-app"]
    lane2["用户的通道<br/>请求上下文 #peerctx-app.id<br/>以 share_history 打开"]
    own[("应用的工作区、<br/>记忆和工具")]
    ctx["其他请求上下文<br/>不共享"]
  end
  sys -->|"peer_send_input"| input["octos：peer/input<br/>发给 Shell"]
  input -->|"Shell 启动这一轮"| lane1
  person -->|"Shell 的 Ask-app 面板、<br/>卡片的对话或应用自己的界面"| lane2
  lane1 -.->|"最近消息，只读"| lane2
  lane2 -.->|"最近消息，只读"| lane1
  lane1 --- own
  lane2 --- own
  mini -->|"open_context"| ctx
```

</details>

- **系统 Agent 的通道**是 peer 自己的会话 `…#peer-<app>`。
- **用户的通道**是一个以 `share_history` 打开的请求上下文 `…#peerctx-<app>.<id>`。用户的回合在这里运行，应用自己发起的回合也在这里运行。

两条通道并行运行，用户永远不必排在系统 Agent 的任务后面。每一轮都会以只读上下文的形式看到另一条通道最近的消息，每条消息都标明说话者（`[from the person: Mail]`、`[from the system agent]`）。用户的回合也会把结果留在黑板上，系统 Agent 由此知道用户做了什么。Rinx 小程序有各自私有的上下文（`open_context`），不与任一通道共享。

### 直接与应用的 Agent 对话

用户可以直接与任何应用的 Agent 对话。这些回合在用户的通道里运行，和系统 Agent 的回合一样，带着应用的工具、记忆和审批。

| 入口 | 怎么用 |
| --- | --- |
| **“Ask &lt;app&gt;”** 面板 | Shell 为每个有 Agent 的应用提供的面板，从顶栏的 “Ask &lt;app&gt;” 按钮或按 Shift+F8 打开。桌面端上它出现在系统对话旁边。手机上它全屏显示，但还没有可以打开它的触控入口。 |
| **卡内对话** | 打开有 Agent 的应用发布的卡片，切换到 Chat 标签页；或在声明了 `sys.chat` 的卡片里输入（[见下文](#卡内对话)）。 |
| **应用自己的界面** | 应用可以自己打开用户的通道（[见下一节](#应用如何使用自己的-agent)），但随附的应用都还没有这样做；所有应用都通过 “Ask &lt;app&gt;” 面板进入。 |

面板会先征得同意，然后显示两条通道，每条消息都标明说话者。面板上的“停止”只结束用户自己的回合。面板的其他行为见 [docs/architecture.zh-CN.md 第 2 节](docs/architecture.zh-CN.md#2-agent)。

### 应用如何使用自己的 Agent

应用只能经过 Shell 访问自己的 Agent，从不直接使用内核协议；Shell 会在每次调用上标注应用的身份。

| 应用类型 | 接口 | 谁在用 |
| --- | --- | --- |
| 脚本应用 | `host.request("octos.session.open" / "octos.session.history" / "octos.turn.start" / "octos.turn.interrupt")`，要求应用已准入、确实提供助手且得到用户同意 | 商店应用；Shell 也会驱动系统应用的 Agent。 |
| 原生应用（在 Shell 内或作为进程） | Makepad 的 `OctosPeer` 客户端，经由 peer link：先打开链接，再用 `serve_tools` 应答 Agent 对应用自身工具的调用。同一份代码在两种托管方式下都能用。 | App Hub、Calculator、Clock、Notes、Reminders、Weather、Terminal |
| 使用注入服务的原生应用 | `OctosAppService`：`open_conversation` 打开用户的通道，`open_context` 打开私有上下文 | Rinx，目前只用 `open_context`，供它的小程序使用 |

脚本应用先通过 `agent`/工具元数据提供助手。能力列表可以说明要使用的接口，但不会创建助手，也不代表用户授权：

```json
"capabilities": ["octos.session.open", "octos.turn.start"]
```

再写几行 Splash，打开用户的通道并发送一轮：

```splash
fn ask(){
    ui.answer.set_text("Waiting for the assistant…")
    host.request("octos.session.open", {}, fn(s){
        if !s.is_ok {
            ui.answer.set_text("Assistant unavailable: " + s.error)
            return
        }
        host.request("octos.turn.start", {text: ui.prompt.text()}, fn(r){
            if r.is_ok { ui.answer.set_text(r.data.text) }
            else { ui.answer.set_text("Assistant unavailable: " + r.error) }
        })
    })
}
```

在托管了内核的 Shell 中，第一次调用会请用户允许这个应用的 Agent。请把“不可用”当作正常状态处理：设备可能没有内核（iOS）或没有配置提供商，用户也可能拒绝了。这个示例和完整接口见 App Flow 的 [AI-SERVICES 指南](https://github.com/OctoSense-org/OctoSense-App-Flow/blob/main/docs/AI-SERVICES.zh-CN.md#最小调用示例与不可用状态)。

### 应用要给 Agent 提供什么

Agent 能做什么，取决于应用交给它什么。脚本应用把这些都声明在应用包里；原生应用则声明在 `native-apps.json` 的条目里。

- **声明。** manifest 的 `agent` 块从宿主准入时提供的工具中选择工具，列出需要的模型能力（`tool_calling`），还可提供写有指令的 `AGENT.md` 和技能，Shell 会随每一轮发送它们。工具箱工具是宿主拥有的共享工具；列出名称不会把它们加入商店默认提供的工具列表。原生应用的条目还会说明它自己的 Agent 可以调用它的哪些工具（`own_tools`），系统 Agent 又可以调用哪些（`system_tools`）。
- **工具。** `tools.json` 描述每个工具（命名为 `<app>.<tool>`）：输入 schema、`risk`（`read`、`act` 或 `destructive`）、由谁确认（`confirm: host` 用 Shell 面板，`app` 用应用自己的面板），以及其他应用的 Agent 能否使用（`shareable`）。
- **执行工具的地方。** 声明了的工具还需要执行者：应用的宿主服务（邮件、日历、新闻）、Shell 的通知服务（其他系统应用的 `<app>.notify`），或原生应用已打开的窗口。商店应用没有自己的宿主服务，但 `host_method` 可以把它的某个工具映射到某个共享服务中经过审查的方法（`inbox.message` → `gmail.message`），然后该工具以应用的身份在那个服务上运行（见 [architecture.zh-CN.md 第 4 节](docs/architecture.zh-CN.md#中转)）。自桌面版 RC1 起，声明了 `requires: ["script-tools-v1"]` 的应用打开期间，标为 `implemented_by: "app"` 的工具由应用自己的 Splash 代码执行；应用关闭时返回 `app_not_running`。较早的 `desktop-v0.1.0-beta.2` 会以 `app_tool_unavailable` 拒绝这类调用。
- **数据。** Agent 在它所属账户的文件夹 `apps/<app id>/accounts/<account hash>/` 中工作（不区分账户的应用只有一个 `device` 文件夹），并用宿主的只读工具 `files.list`、`files.read` 和 `files.search`（Unix 上）读取它。脚本应用可以声明 `storage.agent_workspace: "none"`，让 Agent 没有文件夹，只能看到自己的工具返回的内容；原生应用的 Agent 无论怎样声明都会得到自己的文件夹。任何 Agent 都看不到别的账户的文件夹。
- **记忆。** 每个 Agent 有自己的记忆命名空间 `app/<app>/acct-<hash>`，随账户一起清除。
- **联系用户的方式。** 工具可使用应用的已验证身份发布获准的 Glance 模板或 L0 卡片；`glance` 声明说明这种用途，不是绕过审核的权限。
- **事件**（目前只有新邮件）。一个 `triggers.events` 条目让 Agent 不等人开口就能行动。邮件的 Agent 处理新邮件，由它的 `AGENT.md` 和一项分拣技能指导。已安装的应用可以从它的 Gmail 连接收到新邮件事件：应用需要自己有效的连接及用户允许的 Agent，并在 `agent` 块中设置 `background: true`、列出 `<应用短名>.new_message`，例如 `inbox.new_message`（见 [OAuth 指南](crates/oauth-service/README.zh-CN.md#新邮件与-glance)）。

新增一个工具的步骤（manifest、`tools.json`、授权、处理代码、审批路径）见 [AGENTS.md（英文）](AGENTS.md#architecture-documentation-and-code-walkthroughs)，设计见 [ADR 0002（英文）](docs/adr/0002-event-driven-app-agents.md)。

### 一次带审批的工具调用

![A tool call with an approval](docs/images/agents-tool-call.png)

<details><summary>文字版（Mermaid）</summary>

```mermaid
sequenceDiagram
  autonumber
  participant Ag as 应用 Agent 的一轮
  participant K as octos 内核
  participant Re as Shell 中转
  participant Ro as 审批路由
  participant P as 用户
  participant Ex as 拥有工具的应用
  Ag->>K: 调用 calendar.remove_event
  alt confirm host
    K->>Ro: approval/requested，host_tool
    Ro->>Ro: 先看开发者模式，再看常设规则
    Ro->>P: Shell 面板，显示确切参数
    P->>Ro: 批准或拒绝
    Ro->>K: approval/respond
    K->>Re: peer/tool/call，已批准
    Re->>Re: 授权、schema 和预算检查
  else confirm app
    K->>Re: peer/tool/call
    Re->>Re: 授权、schema 和预算检查
    Re->>Ro: 转交，并向内核确认收到
    Ro->>Ex: 应用自己的面板，显示调用方
    P->>Ex: 批准或拒绝
  end
  Re->>Ex: 在应用的执行器上运行
  Ex->>Re: 结果，按其 schema 检查
  Re->>K: 结果，只回答一次
  Note over Ro,P: 10 分钟无人回答，拒绝，绝不批准。<br/>30 秒后这一轮仍在运行，中断。
```

</details>

- **中转**（[`crates/shell/src/host_tools/`](crates/shell/src/host_tools/)）接收每一个 `peer/tool/call`。它先检查这个调用方能否使用这个工具，按工具的 schema 校验参数，并从调用方的预算中扣除（默认每轮 32 次、每天 1000 次工具调用）；之后才在拥有该工具的应用中运行它：原生应用已打开的窗口、脚本应用的宿主服务，或经 peer link 交给进程应用。结果同样要按 schema 检查。
- **审批路由**（[`crates/shell/src/approvals/`](crates/shell/src/approvals/)）按固定顺序做决定。开发者模式只能由用户打开，它会批准所覆盖应用经路由的调用。`confirm: app` 的工具交给应用自己的面板。必须每次都问的调用（例如 Terminal 的命令）直接弹出面板。其余调用可以由用户的常设规则决定，否则由 Shell 面板展示确切参数，请用户确认。每个决定都会写入审计日志。完整顺序见 [architecture.zh-CN.md 第 5 节](docs/architecture.zh-CN.md#5-审批)。发送邮件不走这个顺序。用户总要在宿主的审阅界面上亲手点按，确认确切的邮件内容：Android 上触摸屏幕，macOS 上用鼠标或触控板点击（在 macOS 上**未验证**，还没有实际发送过邮件）。合成输入和远程输入都会被拒绝，开发者模式也不能跳过审阅。
- **时限。** 10 分钟内无人回答的审批或提问会被拒绝，绝不会被批准。如果 30 秒后这一轮仍在运行，Shell 会中断它，好让下一轮开始。

### 卡片与提问

已准入应用以自己的身份发布卡片（`glance.publish`、`glance.withdraw`、`glance.list`）；Shell 从调用方取得发布者，从不读取参数中的发布者。卡片在应用自己的权限下运行，所以在卡片上按下按钮是应用自己的操作，不是 Agent 的工具调用。卡片显示在桌面端的[一览面板](desktop/README.zh-CN.md#一览面板)中，桌面端 README 对它有详细说明。在手机上，卡片的通知会打开那张卡片的工作区；卡片已不存在时打开 glance 页面。

#### 卡内对话

卡片可以带着与其应用 Agent 的对话，Agent 在用户的通道里回答：

- **打开的卡片**会成为一个工作区：手机上是全屏，桌面端是居中的窗口。如果发布卡片的应用有 Agent，工作区就有 **Card** 和 **Chat** 两个标签页，即使卡片没有声明对话也是如此。Shell 把卡片的数据和本地状态作为上下文交给 Agent，并绑定到发布卡片的账户；对话只使用应用已有的工具和已有的同意。
- **邮件回复卡片**有 **Email** 和 **Chat** 两个标签页，共用一份保存的草稿。Agent 可以修改草稿并提议发送，但只有用户能发送：用户要在宿主的审阅界面上亲手点按确认（见[一次带审批的工具调用](#一次带审批的工具调用)）。Windows 和 Linux 还不能确认发送。详情和手机上的测试结果见[可组合的邮件卡片](docs/mail-composable-cards.zh-CN.md)。
- **声明了 `sys.chat(app, thread, fields)` 的卡片**保留它声明的对话线程。

所有对话记录都归 Shell 所有，保存在应用的账户文件夹中；只有用户亲手输入的内容才记为用户的话。模型写的文字会标为 AI 撰写，且从不作为操作执行。详见 [`crates/l0-chat`](crates/l0-chat/README.zh-CN.md)。

#### 提问

Agent 的 `ask_user_question` 出现在这一轮的来处：用户和应用自己发起的回合在应用的对话中提问，系统 Agent 发起的回合在系统对话中提问。只有用户能回答，而且只能在 Shell 界面上回答。

## 为什么它省内存、省算力

一部手机要同时运行 Shell、内核、最多十来个应用 Agent 以及它们的应用。下面这些设计让这件事并不昂贵：

- **一个内核，Agent 只是会话。** 所有 Agent 都在同一个 octos 内核里。在内核中，一个 Agent 就是一份存储的状态（对话记录、记忆和黑板条目），加上运行回合时的 Tokio 任务。没有哪个 Agent 独占一个进程。
- **到内核只有一条连接。** 系统对话和每个应用 Agent 的代理共用一条通往内核的流。一个小小的路由器（[`crates/kernel/src/router.rs`](crates/kernel/src/router.rs)）为每个请求分配唯一的 id，并把每条通知只发给关心该会话的使用方。
- **线程按服务分配，而不是按回合。** 回合是 Tokio 任务。在 Shell 中，内核服务运行在一个有两个工作线程的 Tokio 运行时上，每个活跃应用 Agent 的代理有自己的单线程运行时（所以一个慢吞吞的 Agent 拖不住别的 Agent，也拖不住界面），系统对话则用一个线程，只在有变化时才通过 Makepad 的 `SignalToUI` 唤醒界面。octos 子进程（桌面端和 Android）使用 Tokio 的默认运行时，每个 CPU 核心一个工作线程。
- **按需启动，空闲即停。** 内核在第一个连接到来时启动：如果用户已经允许过某个脚本应用的 Agent，就在 Shell 启动时；否则在某个 Agent 或系统对话第一次需要它时。系统对话只在面板打开或有回合运行时才保持连接。Talk to Octos 关闭时，最后一个连接断开，内核就停止。没有获准 Agent 的应用既没有代理，也没有 peer。
- **应用共享 Shell 进程。** 脚本应用是同一个 Card runner 中的隔离环境，原生应用是模块，所以大多数应用不单独占用进程。脚本出错只影响它自己的隔离环境，原生模块的 panic 在模块边界被捕获。只有声明为独立进程的应用（为了系统沙箱的 Terminal，以及没有模块的 Task）才作为进程运行，前提是有它的二进制。
- **进程应用的画面零拷贝。** Terminal 的画面以共享 GPU 表面的形式到达 Shell：macOS 上是 IOSurface，Windows 上是 D3D11 共享句柄，Linux 上是 DMA_BUF。在 Linux 上，Shell 只在 Vulkan 构建且处于 Wayland 会话时把 Terminal 作为进程启动，否则在 Shell 内运行它。Task 没有模块，所以在 Linux 上总是作为进程运行；GL 驱动无法导出 DMA_BUF 时，它的画面经 CPU 拷贝送到 Shell。

## 目录结构

| 路径 | 内容 |
| --- | --- |
| [`desktop/`](desktop/README.zh-CN.md) | 桌面端打包，package `octosense`：入口（只有 `src/main.rs`）、应用目录（`config/apps.json`）、从上游 Makepad 同步窗口管理器（`upstream/`、`scripts/upstream.py`），以及桌面端的系统应用选择。 |
| [`phone/`](phone/README.zh-CN.md) | Home 应用，package `octosense-home`（APK id `dev.makepad.octosense`）：入口、内置设置应用、Android、OpenHarmony 和 iOS 打包、系统桥的手机端（`android/`），以及手机端的系统应用选择。 |
| [`rom/`](rom/README.zh-CN.md) | 仅 OnePlus 6 ROM 镜像：`vendor/`、`patches/`、镜像/刷机/OTA 脚本、Home APK 构建脚本、`web-installer/`、产品测试。 |
| `crates/shell/` | Shell，package `octosense-shell`：窗口管理器、应用托管、系统对话和 “Ask &lt;app&gt;” 面板、宿主工具中转和审批路由、手机层，以及主题、壁纸和图标。 |
| [`crates/ai-host/`](crates/ai-host/README.md) | Shell 的 AI 服务，统一入口，package `octosense-ai-host`：内核服务、`llm` 与 `model` 服务，以及为每个脚本应用提供 Agent（`card.<应用 id>`）的 `octos` 宿主服务。 |
| [`crates/kernel/`](crates/kernel/README.zh-CN.md) | 作为 Shell 服务的 octos 内核，package `octosense-kernel`：每个进程一个，由 AI providers 配置，供所有使用方共享；以及系统 Agent 的精确工具列表。 |
| [`crates/app-peers/`](crates/app-peers/README.md) | 应用 Agent 的代理，package `octosense-app-peers`：每个（应用，账户）一个 peer，它的两条通道、工具、`peer/input`、时限和清除。 |
| [`crates/l0-chat/`](crates/l0-chat/README.zh-CN.md) | L0 卡片卡内对话（`sys.chat`）的宿主一侧，package `octosense-l0-chat`。 |
| [`crates/toolbox/`](crates/toolbox/README.md) | 系统工具箱，package `octosense-toolbox`：工作流模板和 `mod.research`，需要 `toolbox-peers` 特性，并受宿主工具列表、Agent 同意及研究范围约束。 |
| [`crates/wasm-host/`](docs/wasm.zh-CN.md) | 应用自带 WebAssembly 函数的运行时，package `octosense-wasm-host`：Wasmtime、沙箱及其限制。当前 macOS、Windows、Linux、Android 和 OpenHarmony（Pulley）构建包含 `wasm` 服务；各平台的验收状态见链接中的指南。 |
| [`apps/`](apps/README.zh-CN.md) | 系统应用（新闻、相册、地图、相机、邮件、日历、AI providers、YouTube、Quick Deck、PDF Tools、Writer），均为脚本应用；它们的宿主服务（`mail`、`calendar`、`news`、`llm`）；`apps/reference`；以及需显式启用的 AppCard 助手。 |
| [`native-apps.json`](native-apps.json) | 所有原生应用：代码来自哪里、在各平台上如何托管，以及它的 Agent。`tools/native_apps.py` 据此生成 Shell 的代码和 Cargo 条目。 |
| `tools/` | `setup.py`（锁定版本的框架源码）、经审查的 Makepad 运行时补丁（`runtime-patches/`）、`kernel-artifact.py`（构建 octos 内核）、`check-shell-graph.sh`（依赖图检查）。 |
| [`docs/`](docs/architecture.zh-CN.md) | 架构说明、代码导读和[架构决策记录](docs/adr/README.zh-CN.md)。 |
| `Cargo.toml`、`Cargo.lock`、`native-runtime.lock.json`、`runtime-patches.lock.json` | 一个工作区。所有外部依赖都只锁定一次；运行时锁文件指定 OctoScript-Makepad 发行版和 Makepad 之上经审查的补丁。 |

Shell 只有一份，位于 `crates/shell`（[ADR 0001（英文）](docs/adr/0001-one-octosense-repository.md)）：桌面端与手机端以目标平台和 feature 区分，而不是各持一份源码副本。若某个 Shell 源文件同时出现在两个 crate 中，CI 会失败。

从桌面版 0.1.0-rc.1 起，桌面 Shell 在 X11 或 XWayland 下的 Linux 以及 Windows 上也能在应用内显示网页，分别使用系统的 WebKitGTK 和 WebView2 引擎。各平台的运行条件见[桌面嵌入式浏览器](docs/desktop-embedded-browser.zh-CN.md)。这不改变这两个平台对登录和审批的支持范围。

## 依赖

只在根目录 `Cargo.toml` 和运行时锁文件中锁定一次：

| 仓库 | 作用 |
| --- | --- |
| [makepad（OctoSense fork）](https://github.com/OctoSense-org/makepad) | UI 框架、`cargo-makepad` 打包工具，以及原生应用 Calculator、Clock、Notes、Reminders、Weather、Terminal、Sheets 和 Task。检出到 `.sources/makepad`，并应用经审查的运行时补丁。 |
| [OctoScript-Makepad](https://github.com/OctoSense-org/OctoScript-Makepad)、[OctoScript](https://github.com/OctoSense-org/OctoScript) | 指定 Makepad 和 OctoScript 版本的运行时发行版（`native-runtime.lock.json`）。 |
| [OctoSense-App-Hub](https://github.com/OctoSense-org/OctoSense-App-Hub) | 签名目录、商店，以及隔离运行每个脚本应用的 Card runner。 |
| [octos](https://github.com/octos-org/octos) | Agent 内核。Android 上 APK 以 `liboctos.so` 形式内置它；桌面端运行 Shell 旁随附的 `octos-kernel`，并核对其版本与此处固定的一致（由 `tools/kernel-artifact.py --host --stage` 构建）。 |
| [Rinx](https://github.com/hagency-org/Rinx) | Matrix 聊天与小程序，作为原生模块托管。 |
| [OctosCode](https://github.com/octos-org/octoscode-app) | 用户助手的编码客户端，作为原生模块托管，经由编码范围内的内核端口访问内核（ADR 0003 第 9 条）。 |

相关但不参与构建：[OctoSense-App-Flow](https://github.com/OctoSense-org/OctoSense-App-Flow)（如何构建和发布应用）、[OctoScript-Android](https://github.com/OctoSense-org/OctoScript-Android) 和 [OctoScript-OH](https://github.com/OctoSense-org/OctoScript-OH)（其他渲染后端）、[OctoSense 网站](https://github.com/OctoSense-org/octosense-org.github.io)。

## 环境准备

需要稳定版 Rust（`cargo` 位于 `~/.cargo/bin`）、Git、Python 3.9+（`desktop/scripts/upstream.py` 需要 3.11），macOS 上还需要 Xcode Command Line Tools。Makepad 和 OctoScript 解析到 `.sources/`（已被 git 忽略）中的检出，由环境准备脚本按锁定版本准备好：

```sh
git clone https://github.com/OctoSense-org/OctoSense.git
cd OctoSense
python3 tools/setup.py                  # prepare .sources/ (makepad, octoscript, octoscript-makepad)
python3 tools/setup.py --check --cargo  # verify: one Makepad, App Hub, octos and Rinx in the graph
```

锁文件变化后，`--update` 会把没有本地修改的检出移到新版本；`--cache DIR` 从已有克隆（`DIR/makepad`、`DIR/octoscript`、`DIR/octoscript-makepad`）借用 Git 对象。`.sources/` 中的本地修改会被保留。

<details><summary><b>本机已有这些仓库的克隆？</b>把它们用作 hub。</summary>

每个仓库在本机只保留一个克隆，`.sources/` 中的每一项都作为它的 `git worktree`，这样每个仓库只有一个对象库，不会出现过时的副本。在 `~/.config/octosense/sources.json` 中一次性写明存放克隆的目录（其中为 `<dir>/makepad`、`<dir>/octoscript`、`<dir>/octoscript-makepad`）：

```json
{ "hub": "/path/to/clones" }
```

也可以每次运行时用 `--hub DIR` 或 `OCTOSENSE_SOURCES_HUB=DIR` 指定。之后环境准备脚本会把锁定的版本 fetch 到该克隆，并运行 `git worktree add --detach .sources/<name> <rev>`，而不是重新克隆；`--update` 会移动这些 worktree。未配置 hub 时（CI、新机器）仍像以前一样克隆，`--no-hub` 可强制如此。`.sources/` 中已经是完整克隆的项只会被报告，不会被删除；其中没有本地工作时，`--convert` 会把它替换为 worktree。

删除本仓库的某个检出之前，先移除它的 `.sources/` worktree，免得各克隆里留下失效的记录：

```sh
python3 tools/setup.py --remove-worktrees   # git worktree remove + prune in each clone; stops on local work
git worktree remove <this checkout>         # if it is itself a worktree
```

</details>

## 构建

**桌面端**（在根目录或 `desktop/` 中运行；详见 [desktop/README.zh-CN.md](desktop/README.zh-CN.md)）：

```sh
cargo run --release -p octosense
cargo check --locked -p octosense --features mobile-apps                        # the set phones link
cargo check --locked -p octosense -p octosense-appcard --features mobile-apps,app-appcard
```

助手需要 Shell 旁的 octos 内核：`python3 tools/kernel-artifact.py --host --stage target/release` 构建固定版本并放到该处，每个 octos 固定版本做一次。桌面端会拒绝版本不符的内核并说明原因（[构建与运行](desktop/README.zh-CN.md#构建与运行)）。没有内核时，桌面端在没有助手的情况下运行。

**手机端**（在 `phone/` 中运行，它会选择手机端的系统应用；详见 [phone/README.zh-CN.md](phone/README.zh-CN.md)）：

```sh
cd phone
cargo run --release -p octosense-home --features mobile-only    # Home in a phone-sized window
cargo check --locked -p octosense-home --features mobile-apps
python3 ../rom/scripts/build-home.py --help                     # the Home and Bridge APK pair, liboctos.so bundled
```

**ROM 镜像**（Linux 构建主机，外部 LineageOS 源码树；不在 CI 中）：[rom/README.zh-CN.md](rom/README.zh-CN.md)。

## CI

`.github/workflows/` 中的工作流按路径过滤，每次改动只运行其路径需要的任务：

| 工作流 | 触发路径 | 检查内容 |
| --- | --- | --- |
| `desktop.yml` | `desktop/`、`crates/`、`apps/`、工作区文件、`tools/` | 编译桌面端（默认、`mobile-apps`、`mobile-apps,app-appcard`），Shell 依赖图检查，每个 Shell 源文件只有一份，`tools/` 的测试 |
| `phone.yml` | `phone/`、`crates/`、`apps/`、工作区文件、`tools/` | 在 macOS 上编译 Home 及其内置模块，Shell 依赖图检查，并运行 Shell、Home、AI 服务、App Hub 准入和运行时策略的测试 |
| `apps.yml` | `apps/`、`crates/`、工作区文件、`tools/setup.py` | 内核服务、app peers、AI providers 配置、邮件与 `llm` 宿主服务、Shell 的 AI 服务、AppCard |
| `rom.yml` | `rom/`、`phone/android/`、手机端的 Android 资源与测试、`tools/kernel-artifact.py` | 产品测试、生成的 Agent Binder 客户端、网页安装器 |
| `release-desktop.yml` | `desktop-v*` 标签、手动运行，或修改打包的 pull request | macOS、Windows、Linux 的未签名桌面包和私有路径扫描；对标签还会签名并生成草稿 release（[desktop/README.zh-CN.md](desktop/README.zh-CN.md#发布构建)） |

每个工作流的依赖图检查（`tools/setup.py --check --cargo`）确保锁定的依赖图中只有一个 Makepad、一个 App Hub、一个 octos 和一个 Rinx。`tools/ci-local.sh` 可以在你自己的机器上运行同样的步骤（[docs/local-ci.md（英文）](docs/local-ci.md)）。

## 发布

每个产品单独打标签：`desktop-v*`、`home-v*`（APK）和 `rom-v*`（镜像），构建回执记录仓库提交。`desktop-v*` 标签会把桌面包（`.dmg`、Windows 安装包、`.deb`、`.AppImage`）构建到草稿 release 中（[发布构建](desktop/README.zh-CN.md#发布构建)）。系统应用只随 Shell 一起发布，按摘要准入。手机如何获取 ROM 更新，见 [rom/docs/updates.md（英文）](rom/docs/updates.md)。

## 参与贡献

`main` 受保护：每个改动都要通过 pull request，禁止强制推送。一个改动就是一个 pull request，按需同时修改 `desktop/`、`phone/`、`crates/` 和 `apps/`。面向人和编码 Agent 的规则见 [AGENTS.md（英文）](AGENTS.md)。

## 许可证

Apache License 2.0（[LICENSE](LICENSE)、[NOTICE](NOTICE)）。从 Makepad 复制的源码保留其 MIT 声明（[LICENSES/](LICENSES)）。依赖项保留各自的许可证。

后端 OAuth 的 HTTPS 客户端读取系统证书信任，包括用户明确设为可信的本地开发 CA；证书与域名校验保持启用。
