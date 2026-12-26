# oh-my-map

**让 Agent 修改《骑马与砍杀：战团》的战略大地图。你在桌面看效果，满意后再应用。**

> 把江户西北的平原改成一片树林，河流和桥别动。先留一份草稿给我看。

打开含 `map.txt` 的 MOD 目录，搜索「江户」，单击想改的位置。点「复制 Agent 提示词」，发给能运行本机命令的助手，再告诉它你的要求。提示词会带上程序路径、MOD 目录和你标记的坐标。

## 在桌面验收

- 拖动平移，滚轮缩放，双击回到全图。鼠标所在位置会显示地图坐标、地形和面编号。
- 每个 Agent 用独立草稿名。窗口自动发现新草稿，选中的草稿保存后自动刷新。关闭窗口后草稿仍在。
- 点草稿定位改动，按住空格看原图，松开看草稿。关掉「标出差异」可以看完整地形。
- 点「应用草稿」并再次确认，才会备份并替换 `map.txt`。原图或草稿变了，旧的验收结果会失效。

## 运行预览版

用近期稳定版 Rust 构建。仓库不含游戏数据，首次试用建议选择 MOD 副本。

```sh
cargo build --release --locked
./target/release/oh-my-map --module "/path/to/MyMod"
```

macOS 可执行 `./package-macos.sh` 生成本机临时签名的 `target/preview.noindex/oh-my-map.app`，双击后选择 MOD。当前已在 Apple 芯片 Mac 上验证。Windows 和 Linux 尚未实机验证，Linux 中文界面需要 Noto CJK 或文泉驿微米黑字体。

## 给 Agent 的接口

在 MOD 目录运行，或把 `--module "MOD 目录"` 放在子命令前。查询和草稿操作输出 JSON。`prompt` 输出纯文本，`view` 打开原生窗口。CLI 没有直接写回地图的命令。

```sh
oh-my-map inspect
oh-my-map find 江户
oh-my-map near 116 -134.5 --radius 10
oh-my-map draft edo --request @plan.json
oh-my-map review edo
oh-my-map near 116 -134.5 --radius 10 --draft edo
oh-my-map view --draft edo
```

下面的 `plan.json` 示例取自《下克上：维新之岚》的坐标。先用 `find` 和 `near` 核对实际地点、范围与地形。

```json
{
  "ops": [
    { "op": "paint", "at": [116, -134.5], "radius": 12, "from": 3, "to": 11 }
  ]
}
```

| 操作 | 作用 |
| --- | --- |
| `paint` | 按三角面中心筛选圆内的 `from` 地形，换成 `to`。示例只将平原改成森林。 |
| `raise` | 用 `at`、`radius`、`delta` 抬高或降低顶点，位移从中心线性递减到边缘的零。 |
| `face` | 用 `id` 和 `to` 改一个面的基础地形。 |
| `height` | 用 `id` 和 `z` 设置一个顶点的绝对高度。 |

XY 沿用地图坐标，Z 为高度，编号从零开始。`near` 返回命中面、附近地点及最多 100 个面的顶点与坐标。每份草稿按顺序执行 1 至 256 项操作。草稿名用 1 至 48 位英文字母、数字、短横线或下划线。

更新已有草稿时，先看 `review` 返回的完整操作和 `revision`，再用 `draft edo --request @plan.json --replace REVISION` 提交完整新方案。不同草稿独立保存，不自动合并。应用一份后，其他依赖旧地图的方案需要按新地图重新核对并提交。

## 数据与边界

- 读取 `map.txt` 中的三角面和顶点，以地形色和明暗展示起伏。地点来自可选的 `parties.txt` 和 `languages/cns/parties.csv`，目前识别城镇、城堡、村庄、桥梁的常规 ID。
- 只替换指定的高度和地形数字，保留其余文本、面标志和顶点顺序。未知类型和 WSE2 材质变体不会被涂刷覆盖。
- 草稿与备份保存在 MOD 的 `.oh-my-map/`。需要恢复时，退出地图工具和游戏，从应用后显示的 `backup-*.txt` 路径取回旧图，先留存当前文件，再将备份复制为 `map.txt`。
- 目前不移动城镇，不改 `module_parties.py`、`parties.txt` 或战斗场景。地形显示用于对照方案，最终材质、通行和 AI 寻路仍需进游戏验证。

## 设计参考

[Swyter 的 Cartographer](https://github.com/Swyter/cartographer) 支持在大地图上摆放和旋转城镇、保存地图、导入导出 OBJ。参考其[地图读写](https://github.com/Swyter/cartographer/blob/32375ef7f729c0a00f7071c5b13f4ab0c21e76ef/mab-map.lua)和[地点处理](https://github.com/Swyter/cartographer/blob/32375ef7f729c0a00f7071c5b13f4ab0c21e76ef/mab-parties.lua)来核对文件含义。oh-my-map 用 Rust 独立实现，桌面和命令行共用同一个地图解析器。
