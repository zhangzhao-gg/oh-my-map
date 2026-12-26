// [INPUT]: 世界坐标、正交机位、地形顶点、模型分件、贴图和日光深度
// [OUTPUT]: 日光投影、三维地表与岸线、贴图模型和抗锯齿网格
// [POS]: 地图窗口与命令行截图共用的着色器
// [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
struct Frame {
    focus: vec4f,
    camera: vec4f,
    light: vec4f,
    options: vec4f,
}
@group(0) @binding(0) var<uniform> frame: Frame;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var filtering: sampler;
@group(2) @binding(0) var shadows: texture_depth_2d;
@group(2) @binding(1) var comparison: sampler_comparison;

// ---- 坐标变换与 Rust 中 Lens.project 保持一致，深度越小越靠近相机 ----
fn project(point: vec3f, axis: vec4f, span: f32, aspect: f32) -> vec4f {
    let d = point - frame.focus.xyz;
    let u = dot(d.xy, axis.yx);
    let back = dot(d.xy, vec2f(-axis.x, axis.y));
    let up = axis.w * back + axis.z * d.z;
    let depth = axis.w * d.z - axis.z * back;
    return vec4f(2.0 * u / span, 2.0 * up * aspect / span, 0.5 - 0.5 * depth / frame.options.y, 1.0);
}
fn camera(p: vec3f) -> vec4f {
    return project(p, frame.camera, frame.focus.w, frame.options.x);
}
fn sunlight(p: vec3f) -> vec4f {
    return project(p, frame.light, frame.options.w, 1.0);
}
fn visibility(point: vec3f, slope: f32) -> f32 {
    let p = sunlight(point);
    let uv = p.xy * vec2f(0.5, -0.5) + 0.5;
    let side = f32(textureDimensions(shadows).x);
    let bias = 0.68 * frame.options.w / (frame.options.y * side * max(slope, 0.045));
    let v = textureSampleCompareLevel(shadows, comparison, uv, p.z - bias);
    return select(1.0, v, max(abs(p.x),abs(p.y)) < 1.0);
}
fn fog(color: vec3f, z: f32) -> vec4f {
    let depth = (1.0 - 2.0 * z) * frame.options.y;
    let amount = clamp(0.04 - depth / frame.focus.w * 0.43, 0.0, 0.54);
    return vec4f(mix(color, vec3f(0.68, 0.79, 0.82), amount), 1.0);
}

// ---- 地表纹理锚定在世界坐标，拉近和旋转时不漂移 ----
fn hash(p: vec2f) -> f32 {
    let a = fract(vec3f(p.xyx) * vec3f(0.1031, 0.11369, 0.13787));
    let b = a + dot(a, a.yzx + 33.33);
    return fract((b.x + b.y) * b.z) * 2.0 - 1.0;
}
fn noise(p: vec2f) -> f32 {
    let a = floor(p);
    let u = smoothstep(vec2f(0.0), vec2f(1.0), fract(p));
    return mix(mix(hash(a), hash(a + vec2f(1.0, 0.0)), u.x),
               mix(hash(a + vec2f(0.0, 1.0)), hash(a + vec2f(1.0)), u.x), u.y);
}
struct Surface {
    @builtin(position) screen: vec4f,
    @location(0) point: vec4f,
    @location(1) blended: vec4f,
    @location(2) face: vec4f,
    @location(3) weights: vec3f,
}
@vertex fn sun_ground(@location(0) point: vec4f) -> @builtin(position) vec4f {
    return sunlight(point.xyz);
}
@vertex fn ground(@builtin(vertex_index) i: u32, @location(0) point: vec4f,
                  @location(1) blended: vec4f, @location(2) face: vec4f) -> Surface {
    // ---- FXC 不支持动态写入向量分量，按顶点序号直接生成重心坐标 ----
    let weights = select(vec3f(0.0), vec3f(1.0), vec3u(i % 3u) == vec3u(0u, 1u, 2u));
    return Surface(camera(point.xyz), point, blended, face, weights);
}
fn least(v: vec3f) -> f32 { return min(min(v.x,v.y),v.z); }
// ---- 水纹随地图缩放，远景只留岸线。水陆边界始终取自原始三角面 ----
fn water(xy: vec2f, river: bool, bank: f32, grain: f32, pixel: f32) -> vec3f {
    let near = 1.0 - smoothstep(0.02, 0.19, pixel);
    let phase = dot(xy, vec2f(1.6, 13.0)) + 2.3 * grain;
    let ripple = near * (0.55 * sin(phase) + 0.45 * sin(2.7 * phase - xy.x * 8.0));
    let depth_color = select(vec3f(27,66,85), vec3f(37,99,124), river);
    let shallow = select(vec3f(50,113,125), vec3f(70,139,146), river);
    let shore = smoothstep(0.25, 1.0, bank);
    let gleam = (7.0 + 6.0 * shore) * ripple + 8.0 * grain;
    return (mix(depth_color, shallow, shore) + gleam) / 255.0;
}
@fragment fn land(s: Surface) -> @location(0) vec4f {
    let xy = s.point.xy;
    let surface = u32(s.point.w + 0.5);
    let t = surface & 255u;
    let bridge = (surface >> 8u) == 7u;
    let wire = frame.options.z > 0.5;
    let step_size = max(fwidth(s.weights), vec3f(0.00001));
    let grain = noise(xy * 1.15) * 0.68 + noise(xy * 7.5) * 0.32;
    let forest = t >= 9u && t <= 13u;
    let detail = select(0.0, 0.13 * noise(xy * 3.2), forest);
    let blend = clamp(2.0 * least(s.weights) + grain * 0.10, 0.0, 0.60);
    let solid = wire || bridge || t == 0u || t == 8u;
    let show_bridge = bridge && frame.options.z != 0.0;
    let face = select(s.face.yzw,vec3f(241.0,190.0,112.0),show_bridge);
    let pigment = select(mix(s.blended.xyz, face, blend), face, solid);
    var base = pigment * (1.0 + 0.085 * grain + detail) / 255.0;
    let pixel = length(fwidth(xy));
    if !wire && !show_bridge && (t == 8u || t == 0u) {
        base = water(xy, t == 8u, s.blended.x, grain, pixel);
    }
    let light = mix(s.blended.w, s.face.x, 0.34);
    let lit = select(1.0,visibility(s.point.xyz, s.face.x),s.face.x>0.04);
    let direct = (0.94 * max(light, 0.0) + 0.05) * (0.18 + 0.82 * lit);
    var color = base * (vec3f(0.45, 0.52, 0.62) + direct * vec3f(1.10, 1.0, 0.83));
    if wire {
        let edge = least(s.weights / step_size);
        color = mix(color, vec3f(0.08,0.11,0.13), clamp(1.05 - edge, 0.0, 0.82));
    }
    return fog(color, s.screen.z);
}

// ---- 实例按地图朝向绕 Z 轴旋转，树叶透明区也不参与投影 ----
struct Mesh {
    @location(0) position: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) tint: vec4f,
    @location(4) offset: vec4f,
    @location(5) angle: vec4f,
}
fn rotate(p: vec3f, a: vec2f) -> vec3f {
    return vec3f(a.y*p.x - a.x*p.y, a.x*p.x + a.y*p.y, p.z);
}
fn world(m: Mesh) -> vec3f {
    return m.offset.xyz + m.offset.w * rotate(m.position, m.angle.xy);
}
struct Silhouette {
    @builtin(position) screen: vec4f,
    @location(0) uv: vec2f,
    @location(1) cutoff: f32,
}
@vertex fn sun_object(m: Mesh) -> Silhouette {
    return Silhouette(sunlight(world(m)), m.uv, m.tint.w);
}
@fragment fn cutout(s: Silhouette) {
    if textureSampleBias(image, filtering, s.uv, -0.7).a <= s.cutoff { discard; }
}
struct ObjectView {
    @builtin(position) screen: vec4f,
    @location(0) uv: vec2f,
    @location(1) position: vec3f,
    @location(2) normal: vec3f,
    @location(3) tint: vec4f,
    @location(4) tree: f32,
}
@vertex fn object(m: Mesh) -> ObjectView {
    let p = world(m);
    return ObjectView(camera(p), m.uv, p, rotate(m.normal, m.angle.xy), m.tint, m.angle.z);
}
@fragment fn material(s: ObjectView) -> @location(0) vec4f {
    let is_tree = s.tree > 0.5;
    let tex = textureSampleBias(image, filtering, s.uv, select(-0.3,-0.85,is_tree));
    if tex.a <= s.tint.w { discard; }
    let n = s.normal / max(length(s.normal), 0.001);
    let diffuse = dot(n,vec3f(-0.755,0.434,0.492));
    let direct = select(max(diffuse,0.0), 0.33 + abs(diffuse)*0.36, is_tree);
    let lit = visibility(s.position, abs(diffuse));
    let bounce = select(vec3f(0.72,0.75,0.80),vec3f(0.54,0.58,0.63),is_tree);
    let light = bounce + (0.18 + lit*0.82) * direct * vec3f(0.88,0.80,0.70);
    return fog(tex.rgb * s.tint.rgb * light, s.screen.z);
}
