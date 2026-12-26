<h1 align="center"><img src="app-icon.svg" width="38" alt="" align="absmiddle"> oh-my-map</h1>

<p align="center">
  <strong>用 AI 编辑《骑马与砍杀：战团》的大地图</strong><br>
  你标位置，Agent 造山、种树、移城。<br>
  看地形、查路线，满意后再写入 MOD。
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/oh-my-map/#download"><img src="docs/badges/preview.svg" alt="Release v0.4.0"></a>
  <a href="docs/guide.md#看地图验收草稿"><img src="docs/badges/view.svg" alt="2D 与 3D 地图"></a>
  <a href="docs/guide.md#agent-接口"><img src="docs/badges/agent.svg" alt="Agent · CLI · JSON"></a>
  <a href="docs/guide.md#构建与运行"><img src="docs/badges/stack.svg" alt="Rust · egui · wgpu"></a>
</p>

<p align="center">
  <a href="#飞驒山地改造前后">改造前后</a> ·
  <a href="#第一次改地图"><strong>快速上手</strong></a> ·
  <a href="https://openbrfstudio.okethan.com/oh-my-map/#download">下载应用</a> ·
  <a href="#从源码运行">从源码运行</a> ·
  <a href="docs/guide.md">使用手册</a> ·
  <a href="docs/guide.md#agent-接口">Agent 接口</a> ·
  <a href="docs/README.en.md">English</a>
</p>

[![oh-my-map 桌面窗口，金泽以南、岐阜城以北的飞驒山地草稿](docs/images/desktop.webp)](docs/images/desktop.webp)

<p align="center"><sub>《下克上》飞驒山地 · 按 3 切换视图，按住空格看原图。</sub></p>

## 飞驒山地改造前后

> 金泽和岐阜城之间这片山，外面围了一圈，中间却是平的。把它改成连绵的山脊，留几条山谷。城镇别动，改完查一下两地还能不能走陆路。

| 改造前 | 改造后 |
| :---: | :---: |
| [![原图中一圈陡坡围着大片平地](docs/images/hida-before.webp)](docs/images/hida-before.webp) | [![同一视角下，主脊和支脊之间留出了山谷](docs/images/hida-after.webp)](docs/images/hida-after.webp) |
| [![俯视原图，山体内部的三角面较大](docs/images/mesh-before.webp)](docs/images/mesh-before.webp) | [![同一俯视角度，三角网沿山脊和谷底重新排列](docs/images/mesh-after.webp)](docs/images/mesh-after.webp) |

Agent 沿山脊和谷底重新布线，选区内的三角面从 **412 个增加到 3,336 个**。城镇都留在原处。按网格估算，**7 条指定陆路仍然连通**。实际行军还需进游戏验证。

[看金泽到岐阜城的路线](docs/images/route.webp) · [看对比报告截图](docs/images/report.webp) · [了解如何重建山地](docs/guide.md#重建山地)

## 第一次改地图

准备一个战团 MOD 和能在本机运行命令的 AI 助手，例如 Codex。oh-my-map 不内置 AI，也无需另装 OpenBRF Studio。

1. **标位置**　点「打开 MOD」，选择含 `map.txt` 的文件夹。搜索城镇，单击地图上想改的地方。
2. **告诉 Agent 怎么改**　点「复制 Agent 提示词」，粘贴给助手，再说出你的要求。

   > 把我标记的山脚种上树，留出村口。先存成草稿，给我看改造前后对比。

3. **看草稿**　Agent 保存后，窗口自动刷新。按住 <kbd>空格</kbd> 看原图，松开看草稿。打开「风险」检查断路和地点重叠。
4. **确认写入**　打开「草稿详情」，点「应用草稿」。核对改动和目标文件，点「确认应用」后，程序先备份再写入。

每个 MOD 保留一份草稿，关闭窗口后仍可继续。在「草稿详情 → 草稿历史」里点选旧版，预览后可以恢复。恢复前的版本也会保留。[查看步骤](docs/guide.md#草稿历史与恢复)

Agent 只能提交草稿，写入 MOD 需要你在桌面确认。[备份与恢复](docs/guide.md#文件与恢复)

## 还可以让 Agent 做什么

| 任务 | 可以直接这样说 |
| --- | --- |
| [检查路线](docs/guide.md#检查陆路) | 从江户到横滨，走陆路要过哪座桥？在图上把路线标出来。 |
| [调整河道](docs/guide.md#铺设河道) | 沿这条山谷开一条河，上游窄一些，到河湾再放宽。给我看俯视图和线框图。 |
| [调整森林](docs/guide.md#在江户附近造林) | 只在北面的缓坡种树，避开村庄和桥头。 |
| [移动城镇](docs/guide.md#支持的修改) | 在城西找三块平地，列出坐标和坡度。我选好后再把城移过去。 |

## 从源码运行

[官网](https://openbrfstudio.okethan.com/oh-my-map/) 和 [GitHub Releases](https://github.com/zhangzhao-gg/oh-my-map/releases) 提供 Windows x64、Apple 芯片 Mac 和 Ubuntu 24.04 安装包。自行构建时，安装稳定版 Rust，在仓库根目录运行以下命令即可打开桌面窗口。

```sh
cargo run --release --locked
```

在同一目录运行 `cargo run --release --locked -- prompt` 可取得 Agent 提示词。查看城镇、桥梁和森林模型时，若缺少本体资源，请在地图菜单里关联含 `CommonRes` 的战团目录。

[构建与 macOS 打包](docs/guide.md#构建与运行) · [命令与 JSON 示例](docs/guide.md#agent-接口) · [网格设计](src/draft/mesh/DESIGN.md) · [协作与测试](AGENTS.md)

**相关工具**　用 [oh-my-scene](https://github.com/zhangzhao-gg/oh-my-scene) 布置城内街道和战场，用 [OpenBRF Studio](https://github.com/zhangzhao-gg/openbrf_studio) 查看兵种、装备与模型。

**反馈问题**　请在 [GitHub Issues](https://github.com/zhangzhao-gg/oh-my-map/issues) 附上系统、版本、复现步骤和截图。请遮住个人路径，无需上传整个 MOD。
