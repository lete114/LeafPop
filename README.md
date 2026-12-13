# LeafPop

[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](LICENSE)
[![Sunrise 26.3](https://img.shields.io/badge/Sunrise-26.3-6f42c1.svg)](https://playsunrise.net)
[![Version](https://img.shields.io/badge/version-0.1.4-blue.svg)](sunrise-mod.toml)

**Chop the tree. Pop the leaves.**

Felling a tree usually means staring at the same leaves for the next two minutes while random ticks slowly eat through them. LeafPop fixes that. When you break a log, the natural leaves that are no longer connected to any log fall away in a few quick, randomly spaced batches. Leaves still hanging onto a log stay where they are, and leaves you placed yourself are never touched.

**English** · [简体中文](README.zh-CN.md)

> 0.1.4 · Sunrise 26.3 · native Rust · server side

## Screenshots

![Right after the trunk is broken, the crown is still full](page/after-chopping.png)

![Two seconds later, the leaves are thinning out](page/leaves-decaying.png)

## What it does

- Watches for a player breaking a log, or any other block that counts as leaf support.
- A moment later it scans the area and picks out the natural leaves that have lost every nearby log.
- Queues them with a short random delay and clears a few per tick, so the crown disappears quickly but not all at once.
- Keeps leaves that are still supported, including leaves from a neighbouring tree.
- Never loads terrain to finish the job: leaves in unloaded chunks are simply left alone.

## Installation

### Players

LeafPop is a Sunrise native mod, not a Java mod. It runs on the server side, so install it where the world runs: into your instance for single-player, or onto the dedicated server. Install it from the [Sunrise mod registry](https://playsunrise.net/mods) or unpack the released `.smod`, then turn it on in **Options > Mods**. Players joining a server that has LeafPop do not need to install it. Fabric, Forge and NeoForge are not involved.

There is no activation key. Once the mod is on, it works whenever you break a log.

### From source

```sh
cargo sunrise-mod build
```

The first build downloads the pinned SDK into `.sunrise/sdk/`. Make sure `cargo-sunrise-mod` is on your `PATH` first: `~/.local/bin` on macOS and Linux, `%USERPROFILE%\.sunrise\bin` on Windows.

## Using it

1. Break a log, or another block in the leaf-support tag.
2. Wait out the delay (10 ticks by default, about half a second).
3. Unsupported leaves start disappearing in small batches.

The delay and the batch size live in **Options > Mods > LeafPop > Config**.

A few things worth knowing:

- Player-placed leaves (`persistent = true`) are ignored completely.
- A leaf with a log anywhere nearby is left alone, even if that log belongs to another tree.
- The crown comes down gradually. Decay speed is a limit per tick, not a single sweep.

## Settings

| Setting | Default | Notes |
| --- | --- | --- |
| Enable leaf decay | On | Turn it off to get vanilla behaviour back. |
| Delay after breaking | 10 ticks | How long to wait after the last break in an area. 1–100 ticks; 20 ticks is one second. |
| Decay speed | 12 | How many ready leaves are processed per server tick. 1–16; higher is faster, but leaves fall in bigger clumps. |

Settings are stored in `sunrise-mods/.sunrise-mod-data/lete114_leaf_pop/`, one file per key. Because the mod is server side only, the **Options > Mods** screen shows the server's values and writes them there, so you can change them from any connected client. Editing the files directly works too, for example on a server before anyone joins.

## Compatibility

- Sunrise 26.3, native mod API 0.2. Runs on the server side, in single-player, on a LAN world and on a dedicated server. A client that joins does not need it.
- No Java mod loader needed.
- Vanilla random ticks still run. LeafPop does not disable normal leaf decay; it just makes the unsupported leaves finish sooner.
- With `randomTickSpeed = 0`, forced decay is off too. The mod leaves the world alone.
- Works with ChopPop: every log ChopPop breaks goes through the normal player break path, so LeafPop reacts exactly as it would to a hand break.

## How it behaves

- **Trigger:** a player breaks a log or another block in `#minecraft:prevents_nearby_leaf_decay`. Explosions, pistons, commands and other non-player changes are ignored.
- **Sessions:** breaks by the same player within 8 blocks on each axis share one timer. After the configured delay, LeafPop scans a fixed 7-block radius.
- **Candidates:** only natural leaves with `persistent = false` are considered.
- **Support:** a leaf is eligible at `distance = 7`, and a short local search keeps anything still connected to a log. There is no tree ownership, so two crowns that touch are not wiped out together.
- **Decay:** each queued leaf waits a random 0–20 ticks, and up to the decay speed are processed per tick. Unloaded chunks are skipped; vanilla random ticks keep running; `randomTickSpeed = 0` disables the forced decay.
- **Modded leaves:** leaves that use vanilla's leaf properties behave normally. Ones without `persistent` are skipped.

## Limitations

- There is no tree ownership, so touching crowns or leaf structures you built yourself can behave in ways you did not expect.
- Non-player removals do not start a session.
- Very large crowns are capped; the rest waits for vanilla decay.
- Leaves in unloaded chunks wait for vanilla or for the next player break.
- A player keeps at most 4 areas waiting at once, and the server 512. Breaking a fifth separate tree drops the oldest waiting area, which then falls back to vanilla decay.

## Development

You need Sunrise 26.3, Rust 1.95+ and the Sunrise mod tool.

```sh
cargo sunrise-mod build
cargo test
cargo fmt -- --check
```

The first build fetches the pinned SDK. The mod's logic is in `src/`, language files are under `assets/lete114_leaf_pop/lang/`, and the manifest with the build pin is `sunrise-mod.toml`. Unit tests do not start the game.

## Contributing

Issues and pull requests are welcome. Run `cargo test` and `cargo fmt -- --check` before opening a PR, and update both language files and both READMEs when player-facing behaviour changes.

## License

MIT. See [LICENSE](LICENSE).

## Disclaimer

LeafPop is an independent Sunrise implementation, not affiliated with Mojang Studios or Microsoft.

Minecraft is a trademark of Mojang Studios. This project is not associated with Mojang or Microsoft.
