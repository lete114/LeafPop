# LeafPop / 叶落

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Sunrise 26.3](https://img.shields.io/badge/Sunrise-26.3-6f42c1.svg)](https://playsunrise.net)
[![Version](https://img.shields.io/badge/version-0.1.4-blue.svg)](sunrise-mod.toml)

**树倒了，叶子跟着落。**

砍完树，原版会剩一树叶子在那儿慢慢等随机刻，往往要盯着看上一两分钟。LeafPop 就是解决这个的：你砍掉原木之后，附近已经没有任何原木支撑的自然树叶会分成几小批、带着随机间隔快速消失。还连着原木的叶子照旧留着，你自己放的叶子一律不碰。

**简体中文** · [English](README.md)

> 0.1.4 · Sunrise 26.3 · 原生 Rust · 服务端

## 截图

![刚砍完树时，树冠还是完整的](page/after-chopping.png)

![两秒之后，叶子已经明显变稀](page/leaves-decaying.png)

## 它做什么

- 盯着玩家砍原木，或者砍掉其它算作“树叶支撑”的方块。
- 稍等片刻后扫一遍周围，挑出已经失去全部邻近原木的天然树叶。
- 把这些叶子排进队列，每片随机等一小会儿，然后每个 tick 清掉几片——树冠很快就没了，但不会“啪”一下整体消失。
- 只要叶子旁边还有原木就保留，邻树伸过来的树冠也一样。
- 不会为了收尾去加载地形：未加载区块里的叶子直接放过。

## 安装

### 玩家

LeafPop 是 Sunrise 原生模组，不是 Java 模组。它装在服务端，所以放法跟着世界走：单人游戏放进自己的实例，专用服务器就放在服务器上。可以从 [Sunrise 模组注册表](https://playsunrise.net/mods) 安装，或者把发布页的 `.smod` 放进对应位置，然后在 **选项 > 模组** 里启用。连进已经装了 LeafPop 的服务器的玩家不需要自己装。不需要 Fabric、Forge 或 NeoForge。

没有激活键。模组启用后，正常砍树就会触发。

### 从源码

```sh
cargo sunrise-mod build
```

首次构建会把对应版本的 SDK 下载到 `.sunrise/sdk/`。前提是 `cargo-sunrise-mod` 已经在 `PATH` 里：macOS/Linux 是 `~/.local/bin`，Windows 是 `%USERPROFILE%\.sunrise\bin`。

## 怎么用

1. 砍一根原木，或者砍掉触发标签里的其它支撑方块。
2. 等过延迟（默认 10 tick，约半秒）。
3. 失去支撑的叶子开始一小批一小批地落。

延迟和每 tick 处理多少片，都在 **选项 > 模组 > LeafPop > Config** 里调。

几点需要知道：

- 玩家自己放的叶子（`persistent = true`）完全不处理。
- 只要附近还有原木，叶子就保留——哪怕那根原木属于另一棵树。
- 树冠是慢慢落完的。腐烂速度是每个 tick 的上限，不是一次扫光。

## 设置

| 设置 | 默认 | 说明 |
| --- | --- | --- |
| 启用树叶腐烂 | 开 | 关掉就回到原版行为。 |
| 破坏后等待 | 10 tick | 同一区域最后一次破坏之后等多久再开始检查。1–100 tick，20 tick 就是 1 秒。 |
| 腐烂速度 | 12 | 每个服务器 tick 最多处理多少片到时间的叶子。1–16，越大越快，但叶子会成团掉。 |

设置存在 `sunrise-mods/.sunrise-mod-data/lete114_leaf_pop/` 下，一个键一个文件。因为模组装在服务端，**选项 > 模组** 里显示的是服务端的值，改了也写回服务端，所以连进来的客户端就能调。直接改这些文件也可以，比如服务器还没人进的时候。

## 兼容性

- Sunrise 26.3，原生模组 API 0.2；装在服务端，单人、局域网世界和专用服务器都能用。连进来的客户端不需要装。
- 不需要 Java 模组加载器。
- 原版随机刻照常跑。LeafPop 没有关掉正常的树叶腐烂，只是让失去支撑的叶子早点结束。
- `randomTickSpeed = 0` 时强制腐烂也会停。随机刻关了，模组就不去动世界。
- 和 ChopPop 配合没问题：ChopPop 砍的每根原木都走正常的玩家破坏流程，LeafPop 收到的和手砍完全一样。

## 具体行为

- **触发**：玩家破坏原木，或破坏 `#minecraft:prevents_nearby_leaf_decay` 里的其它方块。爆炸、活塞、命令之类的非玩家改动不算。
- **会话**：同一个玩家在每轴 8 格范围内的破坏共用一个计时器。等过设定的延迟后，扫描固定 7 格半径。
- **候选**：只看 `persistent = false` 的自然树叶。
- **支撑**：叶子要达到 `distance = 7`，同时附近确实找不到原木。模组不判断“这片叶子属于哪棵树”，所以两棵树的树冠挨在一起也不会被一起清掉。
- **腐烂**：每片叶子随机等 0–20 tick，每 tick 最多处理“腐烂速度”那么多片。未加载区块跳过；原版随机刻照常；`randomTickSpeed = 0` 时不强制腐烂。
- **模组树叶**：用原版树叶属性的模组树叶能正常工作；没有 `persistent` 属性的会跳过。

## 已知限制

- 不判断树的归属，所以相邻树冠、或者你自己用树叶搭的东西，效果可能和预期不一样。
- 非玩家造成的方块移除不会触发。
- 特别大的树冠有上限，剩下的交给原版腐烂。
- 未加载区块里的叶子只能等原版或下一次玩家砍树。
- 每个玩家最多同时挂 4 个待处理区域，整台服务器最多 512 个。去砍第 5 棵不相干的树时，最旧的那个区域会被丢掉，那片树叶就交还给原版随机腐烂。

## 开发

需要 Sunrise 26.3、Rust 1.95+ 和 Sunrise 模组工具。

```sh
cargo sunrise-mod build
cargo test
cargo fmt -- --check
```

首次构建会自动准备 SDK。主逻辑在 `src/`，语言文件在 `assets/lete114_leaf_pop/lang/`，模组信息和构建版本钉在 `sunrise-mod.toml`。单元测试不会启动游戏。

## 贡献

欢迎提 Issue 和 Pull Request。提交前跑一下 `cargo test` 和 `cargo fmt -- --check`；玩家能看到的行为有变化时，两份语言文件和两份 README 都要跟着改。

## 许可证

MIT，见 [LICENSE](LICENSE)。

## 声明

LeafPop 是独立的 Sunrise 实现，与 Mojang Studios 和 Microsoft 都没有关系。

Minecraft 是 Mojang Studios 的商标，本项目与 Mojang 或 Microsoft 无关。
