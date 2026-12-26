# 让 Agent 重塑战团的山系

要把一圈山墙改成连续的山地，先确定哪些地方必须保留，再用折线描述山脊、谷底和山口。程序负责布点、连接和检查，Agent 根据图像和通行结果修改方案。用户只看原图和草稿，决定是否应用。可运行的请求见 [README](../../../README.md)。

## 调研结论

| 设计问题 | 调研依据 | oh-my-map 的选择 |
| --- | --- | --- |
| 写回什么 | [战团地图格式](https://mbmodwiki.github.io/World_map) 由 XYZ 顶点表和带地形编号的三角面表组成。[Cartographer 的读写代码](https://github.com/Swyter/cartographer/blob/32375ef7f729c0a00f7071c5b13f4ab0c21e76ef/mab-map.lua) 还处理 WSE2 材质变体。 | 用 XY 定位表面，在顶点写 Z。直接处理三角网，保留外部索引、面标记和特殊地表，不要求往返 OBJ。 |
| Agent 该给出哪些数据 | [3D-GPT](https://arxiv.org/abs/2310.12945) 让语言模型选择过程建模函数并设置参数。[Hnaidi 等的地形建模研究](https://perso.liris.cnrs.fr/egalin/Articles/2010-terrain.pdf) 通过控制曲线描述高度和梯度。 | 给 Agent 区域、三维折线、单点、宽度和点距。一次请求可重复生成，适合比较不同方案。 |
| 如何组织山体 | [Terrain Modeling from Feature Primitives](https://perso.liris.cnrs.fr/egalin/Articles/2015-terrain-from-primitives.pdf) 描述如何从多个地形要素组合地貌。 | 先定峰顶和鞍部，再沿主脊接支脊，用不同高度的谷线分隔。控制点固定，坡面按距离混合。这里没有实现论文的扩散方程或物理侵蚀。 |
| 如何让连线跟随山脊 | [ArcGIS 的 TIN 编辑说明](https://doc.esri.com/en/arcgis-pro/latest/help/data/tin/tin-editing-basics.html) 用特征线约束三角边。[Triangle 的定义](https://www.cs.cmu.edu/~quake/triangle.defs.html) 解释约束 Delaunay 三角化如何容纳指定线段。 | 使用 [Spade 2.15.1](https://docs.rs/spade/2.15.1/spade/struct.ConstrainedDelaunayTriangulation.html) 先约束接缝与地表分界，再强制脊谷折线进入边链。交会点需要唯一高程。 |
| 如何控制面数 | [CGAL 的重布网格手册](https://doc.cgal.org/latest/PMP_Remeshing/) 讨论局部重布、边操作和目标边长。[Gmsh 教程 t10](https://gmsh.info/doc/texinfo/gmsh.html#t10) 展示如何按到特征的距离设定网格大小。 | 只重建选区。通过 `outer_spacing` 允许远离脊谷后逐步降低密度。采样点距是目标值，约束边、固定点和孔洞会使实际边长不同。 |
| 如何判断结果是否可用 | [Triangle 的网格质量说明](https://www.cs.cmu.edu/~quake/triangle.quality.html) 讨论最小内角和面积限制。 | 报告最小内角及所在面的位置、过细三角面数、面数增量和接缝误差。5° 仅为本工具的观察阈值，不代表战团引擎的要求。 |

## 从一张截图到候选方案

1. **确定位置。** 从 `current` 确认 MOD、原图指纹、草稿版本、镜头和标记。用 `render --window` 拿到无文字覆盖的地形图。通过 `--pixels` 查询可见表面。若用户给的是裁剪过的截图，先用地名、道路和地点标记配准。斜视下远处被挡住的谷地要换角度确认。
2. **测量。** 用 `near` 查地表和坡度，用 `survey --edges` 查实际选区、保护区、边长及高程分布。把需要保留的通路写入 `routes`。相同的多边形与地点保护距离用于试算。
3. **设计。** 选好山脊走向，峰顶高、鞍部低，支脊在共用 XYZ 处分叉。谷线沿两脊间的低处延伸，河谷可以只塑形。`edge` 用于明确指定连边，`anchors` 用于固定零散的峰顶或低点。先保留原地表，有重画需求再指定 `cover`。高度和通行类型是两个独立决定。
4. **比较。** 用 `draft --dry-run` 检查质量和通行，用 `render --request` 生成同机位的多份候选。斜视看山口、谷深和外缘，俯视线框看局部密度、长细面和道路。还要检查 `enclosed`，一块无人谷地可能被山脊封住，即使所有城际路线仍然畅通。用更少的面也能保留形状时，优先保留轻量方案。
5. **提交。** 只保存选定的一份草稿。窗口会更新，用户可按住空格看原图。已保存草稿的内部编号可能与原图不同，继续编辑时重新测量。正式应用由用户在桌面确认。

## 几何和写回的边界

- `patch` 只选完全落在简单多边形内的完整陆地面，保留凹口和受保护的孔洞。与外部共用的顶点锁定 XYZ。默认保留内部分界的 XY 和边链，穿越分界时插入双方共用的顶点。
- `sample` 先布控制点和线，再用带固定扰动的三角格采样坡面。开启 `resample` 时复用内部编号，剩余新点追加到表尾。它支持重连和加密，不删除原有顶点或压缩整张地图的编号。
- `shape` 以每条线的最近点插值高度。脊线向基面收坡，谷线在中心附近保持低处。按归一化距离加权，与原图接缝平滑衔接。地表分带只看面均高。
- `triangulate` 在 XY 平面做约束三角化，筛回原选区。`quality` 校验拼接边集合、顶点引用、控制边、投影面积、面方向和单精度下的退化。选区边界不变时，每新增一个内部点应增加两个面。
- 应用前重放同一份请求，核对原图和草稿版本，把序列化结果读回再比对。写入前备份。地形只支持同一 XY 一个高度，不能表示悬挑、洞穴或立交。没有输入真实高程数据时，结果是手工设计的山系。共享边通行检查不能替代游戏内寻路和性能验证。
