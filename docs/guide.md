# oh-my-map 使用手册

[中文首页](../README.md) · [English](README.en.md) · [桌面操作](#看地图验收草稿) · [构建与运行](#构建与运行) · [Agent 接口](#agent-接口) · [文件与恢复](#文件与恢复)

**第一次使用**　先[启动应用](#构建与运行)，再打开 MOD。只看地图不需要 AI。想改地图时，给能使用本机终端的 Agent 复制提示词，告诉它改哪里、保留什么、哪些路一定要通。

**按任务查找**　[检查陆路](#检查陆路) · [重建山地](#重建山地) · [对比改动](#对比改动) · [铺设河道](#铺设河道) · [在江户附近造林](#在江户附近造林) · [保存或续改草稿](#保存或续改草稿) · [操作参数](#支持的修改) · [通行规则](#mod-规则和通行限制)

## 从首页开始

双击应用进入首页。点 **打开 MOD** 选择含 `map.txt` 的模组文件夹，或直接把文件夹、`map.txt` 拖进窗口。也可以按 ⌘O 或 Ctrl+O。

- **复制 Agent 提示词** 可以在选择 MOD 前使用。首页只复制本机程序路径和调用说明，不包含最近打开的目录。把提示词发给能运行本机命令的助手，打开地图后再说出需求。
- **最近打开** 最多显示五个成功打开过的 MOD。有草稿时，点 **继续草稿** 就能回到改动区域。点 × 只移除这条记录，地图和草稿都会保留。
- 在地图左上角点击 **oh-my-map → 返回首页** 可换一张地图，也能直接选择 **打开 MOD**。

## 看地图，验收草稿

1. 按 <kbd>⌘ K</kbd> 或 <kbd>Ctrl K</kbd> 搜索地名、地点 ID 或坐标。坐标用逗号分隔，例如 `-33.9,-118.5`。拖动平移，滚轮缩放，双击回到全图。
2. 单击地图标记位置。已收到通用提示词的 Agent 可以查询这个标记。在地图内点 **复制 Agent 提示词** 还会附上 MOD 路径和当前标记。提示词含本机信息，请只发给你信任的助手。
3. Agent 保存草稿后，窗口自动刷新。金色轮廓标出改动，青色线表示规划路线。按住空格看原图，松开回到草稿。
4. 按 `3` 切换 3D 视图。拖动旋转，右键拖动或按住 Shift 拖动平移，滚轮缩放。打开网格可检查连线。按住空格，原图和草稿始终共用一个机位。
5. 打开 **风险** 查看通行和地点问题，点有定位标记的条目跳到对应位置。满意后进入 **草稿详情 → 应用草稿 → 确认应用**。存在阻断项时，先让 Agent 修正。

每个 MOD 只有一份当前草稿。关闭窗口后草稿仍在。命令行只能提交草稿，正式写入需要在桌面确认。

### 看城镇与森林

在立体视图中搜索城镇可直接拉近查看。远处显示地点标记，近处留出模型。要看山坡和河岸，可以在图层里选择 **仅看地形**。打开网格时也会隐藏模型和树木。

模型读取 `map_icons.txt`、`parties.txt` 和 BRF 分件，位置、朝向、缩放取自地图数据。颜色使用 DDS 底图、顶点色和预览光照。树种和森林范围来自 MOD，树木的位置与数量按地形估算。地表颜色、阴影和树木分布与游戏可能有差异。

找不到本体资源时，在地图菜单关联含 `CommonRes` 的战团目录，或用 `--game` 临时指定。用 `assets` 查看缺失原因、各分件和贴图的来源。若某个材质只在未注册的独立材质包里有唯一匹配，预览会标注 `supplemental`，并保留提示。程序不会改写 BRF、DDS 或 `module.ini`。

## 草稿历史与恢复

从 v0.4.0 起，每次保存不同的草稿，应用都会把上一版存入 MOD 下的 `.oh-my-map/history/`。内容相同的版本只存一次。旧版程序已经覆盖的草稿无法补回。历史保存在本机，暂不自动清理。

1. 打开「草稿详情 → 草稿历史」，点选旧版，在当前视角预览它。
2. 点「恢复此版」，核对后点「确认恢复」。刚才的草稿也会进入历史，可以再切回去。
3. 恢复只更换草稿。需要写入 MOD 时，单独确认「应用草稿」。历史只列出基于同一份原图的版本。已经写入地图的改动请看[文件与恢复](#文件与恢复)。

Agent 先用 `oh-my-map --module ./MyMod history` 获取版本号，翻页可加 `--offset 20`。下列命令中的 `OLD` 和 `CURRENT` 分别换成历史版本的完整 `revision` 和 `review` 返回的当前版本号。

```sh
oh-my-map --module ./MyMod restore OLD
# 用户确认后再执行下一行
oh-my-map --module ./MyMod restore OLD --replace CURRENT
```

第一条只预演。若预览期间有人保存了新草稿，第二条会拒绝覆盖，请重新核对。

## 下载与更新

[官网下载](https://openbrfstudio.okethan.com/oh-my-map/#download) · [GitHub Releases](https://github.com/zhangzhao-gg/oh-my-map/releases)

桌面启动后在后台查询签名版本清单。设置 `OH_MY_MAP_NO_UPDATE_CHECK=1` 可关闭自动查询。Agent 用 `oh-my-map update check` 查看版本和变化。每次征得用户同意后才能用 `oh-my-map update install --confirm TOKEN` 安装对应版本，令牌取自本次检查结果。

## 构建与运行

在源码仓库根目录运行以下命令。需要支持 Rust 2024 和文件锁的稳定工具链。首次构建需要下载锁定版本的 [OpenBRF Studio 资源读取库](https://github.com/zhangzhao-gg/openbrf_studio)。运行时无需另装 Studio。直接启动可查看首页，指定 MOD 路径可跳过首页。

```sh
cargo build --release --locked
./target/release/oh-my-map
./target/release/oh-my-map --module "/path/to/MyMod" view
./target/release/oh-my-map --module "/path/to/MyMod" --game "/path/to/Warband" view --3d
```

macOS 可运行 `./package-macos.sh` 生成本机签名的 `target/preview.noindex/<版本>/oh-my-map.app`。程序不含游戏或 MOD 数据。运行 `cargo test --locked` 可以用临时地图做回归测试。

立体视图和命令行共用 wgpu。桌面启动遇到显卡兼容问题时，可设置环境变量 `OH_MY_MAP_SOFTWARE=1` 重启。出图支持 `--backend auto`、`gpu` 和 `cpu`。自动模式优先使用显卡，软件模式仅绘制地形。用 `--terrain-only` 主动跳过模型加载。

可选的本机测试需要图形设备和一份含河道的完整方案。将 `OH_MY_MAP_BENCH` 指向测试用 MOD 目录，`OH_MY_MAP_PROPOSAL` 指向方案 JSON 文件。执行 `cargo test --release --locked -- --include-ignored --test-threads=1 --nocapture` 可检查 GPU 读回、旋转耗时和网格写回。写回用例会另建临时目录复制地图，核对备份和重读结果。

## Agent 接口

可在桌面点「复制 Agent 提示词」，或运行 `oh-my-map prompt` 读取和当前版本配套的用法。下文用 `oh-my-map` 代表可执行文件，若未加入 PATH，请换成提示词里的 `program` 路径。

先运行 `oh-my-map current`。已知 MOD 时用 `oh-my-map --module "MOD 目录" current` 过滤窗口。它只查询本机已打开的地图窗口，不会从最近记录推测目标。

| 返回状态 | 处理方式 |
| --- | --- |
| `open` | 从 `module` 取得目录。用 `base`、`view`、`draft_revision`、`pin` 和 `camera` 核对版本、标记与机位。`rendering` 显示绘制方式和资源加载状态。若 `needs_review` 为真，先核对窗口内的错误。 |
| `none` | 当前没有打开地图。让用户在首页打开 MOD，或提供明确的目录。 |
| `multiple` | `windows` 列出多个已打开的地图。先与用户核对目标，避免将其他窗口的标记混入方案。 |

对具体地图操作时使用 `oh-my-map --module "MOD 目录" 命令`，也可以先进入该目录，再运行示例。查询默认读取原图，加 `--draft` 读取当前草稿。数据命令输出 JSON，失败时以非零状态退出并向标准错误输出错误信息。

```sh
oh-my-map inspect
oh-my-map find 江户
oh-my-map near 115 -131 --radius 12 --limit 100
oh-my-map route 江户 横滨 --land-only
oh-my-map suggest 江户 --radius 15 --spacing 3 --count 5
```

| 我想知道 | 命令 |
| --- | --- |
| 应用版本、原图版本、地形编号、地点类型、规则、草稿版本及剩余容量 | `inspect` |
| 地形面积、桥面、航线和网格问题 | `analyze` |
| 只走陆路、允许航线时各有哪些连通区域 | `connectivity` |
| 地点名称、编号、朝向或图标 | `find 查询词`，加 `--all` 包含隐藏和非固定记录 |
| 固定地点用到的 BRF 分件、DDS、实例和缺失提示 | `assets` 或 `assets --draft` |
| 一处的高度、坡度、三角面、顶点和附近地点 | `near X Y`，用 `--offset` 和 `--limit` 分页 |
| 选区边界、高度分布、典型边长与建议点距 | `survey --polygon '[[1,1],[9,1],[9,9],[1,9]]' --edges` |
| 以当前机位出图或查看草稿连线 | `render --window --out view.png` 或 `render --draft --wire --out mesh.png` |
| 对比改动、检查陡坡和必通路线 | `proof --request @plan.json --out preview` 或 `proof --draft --out review-v2` |
| 两点能否通行、经过哪些桥、走多长的水路 | `route 起点 终点`，加 `--land-only` 限定陆路 |
| 附近有哪些地势平缓、离其他地点足够远的位置 | `suggest 目标` |
| 全图问题及草稿新增的风险 | `validate` 和 `validate --draft` |
| 当前计划、改动数量、保护跳过记录、逐项前后值 | `review` 和 `diff` |
| 桌面定位地点或查看一条路线 | `view --focus 江户` 或 `view --route 江户 京都 --land-only` |
| 获取通用提示词或附上指定 MOD | `prompt` 或 `--module "MOD 目录" prompt` |

### 检查陆路

首页的飞驒山地案例使用《下克上》的测试副本。下面的前两条命令分别检查原图和当前草稿，第三条在地图上显示草稿路线。请先确认这个 MOD 已有草稿，且两处地名能唯一匹配。

```sh
oh-my-map route 金泽 岐阜城 --land-only
oh-my-map route 金泽 岐阜城 --land-only --draft
oh-my-map view --draft --3d --route 金泽 岐阜城 --land-only
```

[![青色路线从金泽出发，绕过山地西端，到达岐阜城](images/route.webp)](images/route.webp)

青色路线从山地西端绕行。两次查询都返回 `reachable: true`，`length` 均约为 82.54 个地图单位。改造后即使道路仍通，也值得比较路程有没有变长。`bridges` 会列出这条路线经过的桥。

在《下克上：维新之岚》的测试副本上，`oh-my-map route 江户 横滨 --land-only` 返回的路线经过 `p_bridge_6`。再运行 `oh-my-map find p_bridge_6`，可以查到桥名「桥 6」和坐标。其他 MOD 的地点编号可能不同，先用 `find` 核对。

### 重建山地

> 把我标记的盆地做成连续山地。主脊从西南延伸到东北，山腰分出几条支脊。保留两条能穿过的山谷，别动山脚的城和路。先给我看看。

先查 `current` 的标记和 `near` 的邻域。用 `survey` 确认能改的范围和高程。以下示例演示一条山脊和一条山谷，使用测试用的 10 × 10 平面网格。首页飞驒案例有自己的坐标和控制线。请按当前地图重新选点。

```sh
oh-my-map survey --polygon '[[1,1],[9,1],[9,9],[1,9]]' --clearance 1 --edges
```

`boundary` 是实际接缝，`seams` 是内部地表分界，两者的端点坐标见 `edge_vertices`。`edge_lengths` 和 `heights` 分别给出最小值、四分位数、中位数和最大值。参考 `suggested_spacing` 选择初始点距。

把下面的示例存为 `mountain.json`。它在一个小区域里重排顶点，指定一条山脊和一条谷底。

```json
{
  "clearance": 1,
  "ops": [{
    "op": "remesh",
    "polygon": [[1,1], [9,1], [9,9], [1,9]],
    "spacing": 0.48,
    "outer_spacing": 0.9,
    "resample": true,
    "base": 0.2,
    "blend": 1,
    "lines": [
      {"kind": "ridge",  "path": [[2,6,1], [5,6,1.8], [8,7,1.2]], "width": 3},
      {"kind": "valley", "path": [[3,4,0.4], [6,4,0.25], [8,4,0.1]], "width": 1.5}
    ]
  }]
}
```

```sh
oh-my-map draft --request @mountain.json --dry-run
oh-my-map proof --request @mountain.json --out mountain-review
oh-my-map render --focus "5,5" --span 12 --tilt 55 --yaw 17 --out before.png
oh-my-map render --request @mountain.json --focus "5,5" --span 12 --tilt 55 --yaw 17 --out after.png
oh-my-map render --request @mountain.json --focus "5,5" --span 12 --tilt 0 --wire --out mesh.png
```

### 对比改动

打开 `mountain-review/index.html`，拖动分界线对比原图和方案。可切换立体、俯视和线框视图。展开下方的检查摘要，可以看到路线长度变化和风险提示。

[![飞驒山地的离线报告，用分界线比较同一机位的原图与草稿](images/report.webp)](images/report.webp)

上图是飞驒山地的草稿报告。要查看自己当前的草稿，可运行 `oh-my-map proof --draft --out hida-review`。把要保留的路线写入请求的 `routes`，例如下方的[江户造林示例](#在江户附近造林)。

文件夹中有对比页、六张 PNG 和一份 `report.json`。分享前先检查其中的本机路径和方案内容。要保留拖动对比功能，请分享整个文件夹。

- `checks.route_comparison` 对比每条指定路线在改造前后的连通状态和长度。
- `checks.over_45_degrees` 统计改动区内坡度超过 45° 的三角面。
- `blocked` 和 `findings` 列出是否存在阻断项及具体问题。即使有阻断项，仍然可以生成报告。

`proof` 写入新文件夹，`render` 只写一张新 PNG。两者都不会覆盖已有输出。`--request` 使用相对原图的完整候选，不会叠加或替换当前草稿。续改时可取回 `review.request`，保留已有操作和必通路线再合成完整候选。

用 `render --window --request @mountain.json --out option.png` 沿用窗口机位。平面窗口对应俯视地形。独立出图时，用 `render --focus p_town_1 --out town.png` 可直接查看地点近景。加 `--pixels '[[200,180],[320,230]]'` 可读出地表坐标、高度和地形，房屋和树冠下方取地面。像素从输出 PNG 左上角的 `[0,0]` 开始，按列、行排列，不含工具栏和文字。

核对 `meshes` 中的面数、增删边数、最小内角和面积误差。`min_angle_at` 标出最小内角所在面的中心，`below_5_degrees` 统计小于 5° 的面。结合 `findings` 和 `routes` 排查过陡坡面和断路。`enclosed` 表示改动区内有未接通外围的可走地面，核对它是否应当封闭。满意后按[保存或续改草稿](#保存或续改草稿)提交，用 `view --draft --3d` 验收。

### 重布网格有哪些控制项

| 参数 | 用法 |
| --- | --- |
| `polygon`、`spacing` | 必填。给出 3 到 128 个 XY，不重复起点。只重建完整落在范围内的陆地三角面。点距按地图单位计算。 |
| `outer_spacing` | 可选。离开特征线或锚点后放宽点距，最大值为 `spacing` 的 1 到 4 倍。省略时按统一点距布点。 |
| `resample` | 默认保留原有 XY。开启后重新分布内部顶点，允许新增点。不会删除旧编号，点太少时请减小点距。 |
| `lines`、`anchors` | 折线 `path` 和单独锚点使用绝对 XYZ。`ridge` 控制山脊，`valley` 控制谷底，`width` 是单侧影响距离，默认 5 倍点距。`edge` 指定连边，不带宽度。交汇处写同一个 XYZ 点。同一 XY 只能有一个高度。 |
| `lines` 里的 `river` | 河心线按上游到下游排列，Z 是水面高度。必填 `width` 表示全宽。用一个数保持等宽，或为每个河心控制点给出一个正数，例如 `[0.5, 1, 1.3]`。 |
| `base`、`blend` | 坡面的底高默认取原图插值。可设统一底高消去原有平台。拼接处按距离过渡，默认宽度为两倍点距，边界顶点固定。 |
| `cover` | 默认沿用地表分界。需要改变地表时，可设 `"cover": {"ground": 3, "bands": [{"above": 4, "terrain": 1}]}`。按面上三个顶点的平均高度从低到高分带。先用 `inspect` 核对地形号和通行规则。 |

重建会绕开地点、桥面、水域、河道、航线、非零标记面及特殊材质。`remesh` 不接受 `allow_protected: true`。每个选区最多 64 条特征线，折线控制点与独立锚点合计不超过 512 个。单个选区的原始面数与重建顶点数各限 16,384。可分区处理。重布后内部编号对应的几何可能改变，继续精调前用 `near X Y --draft` 重新核对。

[设计依据和算法取舍](../src/draft/mesh/DESIGN.md) 包含有关战团格式、特征线、布点、三角化和验收的资料。

### 铺设河道

原网格够密时，用 `op: river` 沿 XY 折线修改现有地形面。需要控制两岸位置和水面高程时，用 `remesh` 里的 `kind: river`。下面的例子仍然使用 10 × 10 平面网格，存为 `river.json`。

```json
{
  "ops": [{
    "op": "remesh",
    "polygon": [[1,1], [9,1], [9,9], [1,9]],
    "spacing": 0.48,
    "resample": true,
    "lines": [
      {"kind": "river", "path": [[2,4,-0.1], [5,5,-0.2], [8,4,-0.3]], "width": [0.5, 1, 1.3]}
    ]
  }]
}
```

执行 `oh-my-map proof --request @river.json --out river-review`。在俯视图核对两岸，在网格图查看弯道。报告的 `meshes` 列出河道数 `river_channels`、河面数 `river_faces` 和投影面积 `river_area`。

水面允许水平或向下。工具沿河心、两岸与断面连边，检查水面连通和面积。请确认 MOD 以 8 号地形表示河流。河道必须完整落在可改陆地内，避开桥梁、已有水域、其他控制线和保护区。

**河面连通不代表水能流出去。** 工具不模拟水流，也不会自动连接其他河流或架桥。保存草稿后，沿两岸和下游延长线用 `near X Y --draft` 取样，检查周围地面是否低于水面、出水口是否被山坡挡住。

### 在江户附近造林

以下坐标和地名取自《下克上：维新之岚》。换用其他 MOD 时先查地点与地形。把以下请求保存为 `plan.json`。

```json
{
  "clearance": 1.4,
  "ops": [
    {"op": "forest", "at": [115, -131], "radius": 13, "max_slope": 30, "density": 0.94}
  ],
  "routes": [
    {"from": "江户", "to": "横滨", "land_only": true}
  ]
}
```

```sh
oh-my-map draft --request @plan.json --dry-run
```

### 保存或续改草稿

试算不会保存草稿或改写地图。先看 `blocked`、`findings`、`skipped` 和 `files`。确认符合要求且没有现存草稿，再执行以下命令。

```sh
oh-my-map draft --request @plan.json
oh-my-map review
oh-my-map diff
oh-my-map validate --draft
oh-my-map view --draft
```

若已有草稿，从 `review` 获取完整的 `revision`。用 `draft --request @more.json --append REVISION` 追加操作和路线，用 `--replace REVISION` 提交完整替换方案。两者都支持先加 `--dry-run` 预演。追加时沿用原来的保护距离和 `allow_protected`。同名地点请用 `p_` 开头的唯一 ID。

**先查还能追加多少。** `inspect` 直接读取草稿统计，`review` 和 `draft` 返回预演结果。查看 `capacity` 下各项的 `used`、`limit` 和 `remaining` 即可知道用量、上限和余量。`--append` 按合并后的整份草稿计数，超限时原草稿保持不变。

| 项目 | 单份草稿上限 |
| --- | --- |
| `ops` 操作 | 16,384 条，至少 1 条 |
| `remesh` 重建选区 | 64 个，每个同时占 1 条操作 |
| `routes` 必通路线 | 128 条，单独计数 |
| `bytes` 草稿文件 | 8 MiB，按保存后的 JSON 计算。输入请求也限 8 MiB |

从 v0.3.0 升级可以直接续改。超过旧上限后，请用 v0.3.1 或更新的窗口验收。`current.app_version` 表示窗口版本，`inspect.app_version` 表示命令行版本。旧窗口没有这个字段。

### 支持的修改

| 操作 | 参数和含义 |
| --- | --- |
| `remesh` | 多边形内重新布点、约束连线和塑造高程，见上面的山系示例。 |
| `forest` | 用 `at` 和 `radius` 或 `polygon` 划定区域。可选高度范围 `min_height`、`max_height`、最大坡度 `max_slope`、覆盖比例 `density` 和 `seed`。把适合的地形面转成对应森林类型。 |
| `ridge`、`river` | 沿 `path` 建山脉或河道。`width` 为总宽，山脉用 `height` 指定抬升量，可加 `snow_above`。河道可用 `depth` 下切。用 `gaps` 里的 `at` 和 `radius` 留出缺口。 |
| `raise`、`smooth`、`flatten` | 用 `at` 和 `radius` 选区，再分别用 `delta` 调高低、`strength` 平滑或 `z` 平整。 |
| `paint`、`face`、`height` | 按 `at`、`radius`、`from`、`to` 换地形，或按 `id` 修改单个面的 `to` 或顶点的 `z`。 |
| `move` | 用 `id` 指定已有的固定地点。`at` 为目标坐标，`yaw` 为绝对角度。移动桥梁图标后需另行核对桥面。 |

XY 使用地图原坐标，面和顶点编号从 0 开始。先计算地点的新位置，再按顺序处理地形。地点原址和新址、水域、河流、桥面、航线默认受保护。`clearance` 可以扩大地点保护范围。仅在有明确需求时使用 `allow_protected: true`。未知基础类型、WSE2 材质变体和零面积面始终跳过。

### MOD 规则和通行限制

默认根据 `scenes.txt` 和 `parties.txt` 判断是否使用下克上规则。战团原版的 7 号地形表示桥面，下克上把它用作航线。工具同时根据桥梁地点和相邻地形识别局部桥面。用 `inspect` 查看实际采用的规则。

可在 MOD 根目录放置可选的 `oh-my-map.json`。例如，某一 MOD 使用 7 号航线，并有自定义港口地点。

```json
{
  "profile": "native",
  "sea": [7],
  "bridges": [],
  "blocked": [0, 1, 8],
  "names": {"7": "航线"},
  "kinds": {"p_port_1": "town"},
  "protected": [4],
  "bridge_radius": 1.25
}
```

`profile` 支持 `auto`、`native`、`gekokujo`。`sea`、`bridges`、`blocked` 互斥。`protected` 只控制编辑保护。

通行分析按共享边连接可通行三角面。它能找出新增的断路、地点重叠、越界和陡坡等问题。必须保留的通路请写入 `routes`，断开时会阻止应用。行军速度、动态脚本、实际寻路和最终美术效果仍需进游戏验证。

## 文件与恢复

- 最近记录和窗口摘要保存在当前用户的应用数据目录。macOS 默认在 `~/Library/Application Support/oh-my-map`，Windows 在 `%LOCALAPPDATA%\oh-my-map`，Linux 在 `$XDG_STATE_HOME/oh-my-map` 或 `~/.local/state/oh-my-map`。可用 `OH_MY_MAP_HOME` 指定独立的测试目录。桌面和命令行要使用同一目录才能互相识别。
- 草稿保存在 MOD 的 `.oh-my-map/draft.json`。旧版命名草稿留在原处。可以用 `draft --request @.oh-my-map/draft-旧名称.json --dry-run` 检查能否导入当前地图。
- 普通笔刷只改地形号或高度。`remesh` 可更新 `map.txt` 的三维坐标、三角面连接和计数，新增记录追加到相应表尾。选区外的面和顶点保留编号与原文，所有面标记保留。暂不新增或删除地点。
- 地点修改会更新 `parties.txt`。能唯一识别 `module_parties.py` 时同步改写静态坐标和角度，不执行 Python。存在多份源码、动态表达式或编译值冲突时停止地点修改。没有源码时会提示重新编译可能覆盖这次改动。
- 确认应用前会重新核对版本，并在 `.oh-my-map/backup-*/` 下备份将要改写的原件和草稿。每个文件独立替换，出错时尝试回退。请勿同时在其他工具中保存。若需恢复，关闭游戏和地图工具，先留存当前文件，再按相对路径复制同一份备份中的原件。`draft.json` 是留档的计划。

## 设计参考

[Swyter 的 Cartographer](https://github.com/Swyter/cartographer) 支持在大地图上摆放和旋转城镇、保存地图、导入导出 OBJ。参考其[地图读写](https://github.com/Swyter/cartographer/blob/32375ef7f729c0a00f7071c5b13f4ab0c21e76ef/mab-map.lua)和[地点处理](https://github.com/Swyter/cartographer/blob/32375ef7f729c0a00f7071c5b13f4ab0c21e76ef/mab-parties.lua)来核对文件含义。oh-my-map 用 Rust 独立实现，桌面和命令行共用同一个地图解析器。
