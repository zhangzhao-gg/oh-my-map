<h1 align="center"><img src="../app-icon.svg" width="38" alt="" align="absmiddle"> oh-my-map</h1>

<p align="center">
  <strong>Edit the Mount &amp; Blade: Warband campaign map with an AI agent</strong><br>
  Drop a pin and ask your agent to reshape a ridge, plant a forest or move a town.<br>
  Inspect the terrain in 3D and check routes before you save changes to your mod.
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/oh-my-map/en/#download"><img src="badges/preview.svg" alt="Release v0.4.1"></a>
  <a href="guide.md#看地图验收草稿"><img src="badges/view.svg" alt="2D and 3D map"></a>
  <a href="guide.md#agent-接口"><img src="badges/agent.svg" alt="Agent · CLI · JSON"></a>
  <a href="guide.md#构建与运行"><img src="badges/stack.svg" alt="Rust · egui · wgpu"></a>
</p>

<p align="center">
  <a href="#reshaping-the-hida-mountains">Before&nbsp;and&nbsp;after</a> ·
  <a href="#your-first-draft"><strong>Quick&nbsp;start</strong></a> ·
  <a href="https://openbrfstudio.okethan.com/oh-my-map/en/#download">Download</a> ·
  <a href="#run-from-source">Build</a> ·
  <a href="guide.md">Guide</a> ·
  <a href="guide.md#agent-接口">Agent&nbsp;CLI</a> ·
  <a href="../README.md">简体中文</a>
</p>

[![The desktop viewer showing a draft of the Hida Mountains between Kanazawa and Gifu Castle](images/desktop.webp)](images/desktop.webp)

<p align="center"><sub>Gekokujo campaign map · Press 3 to switch views. Hold Space for the original and release to see the draft.</sub></p>

## Reshaping the Hida Mountains

> The mountains between Kanazawa and Gifu Castle form a ring with a flat center. Add ridges and valleys inside the ring. Keep the towns where they are and check that I can still get from Kanazawa to Gifu by land.

| Original | Revised |
| :---: | :---: |
| [![Steep slopes around a flat interior](images/hida-before.webp)](images/hida-before.webp) | [![New ridges and valleys from the same camera position](images/hida-after.webp)](images/hida-after.webp) |
| [![Top view of the original terrain mesh](images/mesh-before.webp)](images/mesh-before.webp) | [![The new mesh follows the ridges and valley floors](images/mesh-after.webp)](images/mesh-after.webp) |

The agent rebuilt the selected area from **412 to 3,336 triangles** without moving any settlements. **All seven requested land routes** remained connected in the map analysis. Check actual party movement in Warband.

[Kanazawa to Gifu route](images/route.webp) · [Comparison report screenshot](images/report.webp) · [Terrain example (中文)](guide.md#重建山地)

## Your first draft

You need a Warband mod and an agent that can run local commands, such as Codex. The desktop interface and detailed guide are in Simplified Chinese.

1. **Pick a spot.** Click **打开 MOD** (Open mod), choose a folder containing `map.txt` and click a point on the map.
2. **Give your agent a task.** Click **复制 Agent 提示词** (Copy agent prompt). Paste it into the assistant, then add a request.

   > Plant trees at the foot of the hill I marked. Leave the village entrance clear. Save a draft and show me a before-and-after comparison.

3. **Review the draft.** The window refreshes when the agent saves. Hold <kbd>Space</kbd> to compare. Open **风险** (Risks) to check for blocked routes and overlapping settlements.
4. **Apply the changes.** Open **草稿详情** (Draft details), choose **应用草稿** (Apply draft) and review the target files. Click **确认应用** (Confirm) to back them up and write the changes.

Each mod has one saved draft. Open **草稿详情 → 草稿历史** to preview and restore a previous version. Restoring also archives the draft you just replaced. Only the desktop confirmation can apply the draft to your mod. [Backups and recovery (中文)](guide.md#文件与恢复)

## More things to ask your agent

| Task | Example |
| --- | --- |
| [Check a route](guide.md#检查陆路) | Which bridge does the land route from Edo to Yokohama cross? Show me on the map. |
| [Shape a river](guide.md#铺设河道) | Cut a narrow channel along this valley and widen it at the bend. Show me the top view and the wireframe. |
| [Plant trees](guide.md#在江户附近造林) | Add forest to the gentle slopes in the north. Keep the villages and bridge approaches clear. |
| [Move a town](guide.md#支持的修改) | Find three flat sites west of town. Show me their coordinates and slopes before I pick one. |

## Run from source

[Download desktop builds](https://github.com/zhangzhao-gg/oh-my-map/releases) for Windows x64, Apple Silicon or Ubuntu 24.04. The desktop interface is in Chinese.

Install stable Rust and run this command in the repository root to launch the desktop preview.

```sh
cargo run --release --locked
```

Run `cargo run --release --locked -- prompt` to print the agent instructions. If town, bridge or tree models are missing, use the map menu to select the Warband installation containing `CommonRes`. The build includes the OpenBRF Studio reader. You do not need a separate Studio installation.

[Build and package for macOS](guide.md#构建与运行) · [CLI and JSON examples](guide.md#agent-接口) · [Terrain design](../src/draft/mesh/DESIGN.md) · [Contributing](../AGENTS.md) (中文)

**Related projects**　Use [oh-my-scene](https://github.com/zhangzhao-gg/oh-my-scene) for streets and battlefields, and [OpenBRF Studio](https://github.com/zhangzhao-gg/openbrf_studio) for troops, equipment and models.

**Feedback**　Include your OS, app version, steps and a screenshot in a [GitHub issue](https://github.com/zhangzhao-gg/oh-my-map/issues). Hide local paths and keep the mod files on your computer.
