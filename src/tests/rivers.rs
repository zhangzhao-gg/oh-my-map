//! [INPUT]: 合成平原、保护区、河心线与局部重布请求，可选外部地图和完整候选
//! [OUTPUT]: 定宽与变宽河道的面积、高程、跨地表连续、保护和正式写回回归断言
//! [POS]: 只写临时目录，用实际草稿复核和文件解析验证结果
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;

fn line(path: Value, width: f64) -> Value {
    json!({"kind":"river","path":path,"width":width})
}
fn request(lines: Vec<Value>) -> Value {
    json!({"ops":[{"op":"remesh","polygon":[[1,1],[13,1],[13,13],[1,13]],
        "spacing":0.48,"resample":true,"lines":lines}]})
}

// ---- 只复制测试所需的原文字节。锁、草稿、备份和正式写回都只发生在临时目录 ----
#[test]
#[ignore = "需要 OH_MY_MAP_BENCH 和 OH_MY_MAP_PROPOSAL，原件只读"]
fn local_map_river_roundtrip_in_temp_dir() {
    let source = std::path::PathBuf::from(std::env::var_os("OH_MY_MAP_BENCH").unwrap());
    let proposal = std::env::var_os("OH_MY_MAP_PROPOSAL").unwrap();
    let req = fs::read_to_string(proposal).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for file in [
        "map.txt",
        "parties.txt",
        "map_icons.txt",
        "module.ini",
        "scenes.txt",
        "oh-my-map.json",
        "languages/cns/parties.csv",
    ] {
        if source.join(file).is_file() {
            fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
            fs::write(dir.join(file), fs::read(source.join(file)).unwrap()).unwrap();
        }
    }
    let original = fs::read(dir.join("map.txt")).unwrap();
    let plan = draft::submit(dir, &req, None, false, false).unwrap();
    assert!(plan.meshes.iter().any(|m| m.river_channels > 0));
    assert!(!plan.risk.blocked());
    let backup = draft::apply(dir, &plan).unwrap();
    let loaded = World::load(dir).unwrap();
    assert_eq!(loaded.points, plan.world.points);
    assert_eq!(loaded.faces, plan.world.faces);
    assert_eq!(fs::read(backup.join("map.txt")).unwrap(), original);
    assert!(draft::read(dir).unwrap().is_none());
    assert!(
        plan.risk
            .routes
            .iter()
            .all(|r| r.query.compute(&loaded).unwrap().reachable)
    );
    eprintln!(
        "重读 {} 个点、{} 个面，复查 {} 条路线",
        loaded.points.len(),
        loaded.faces.len(),
        plan.risk.routes.len()
    );
}

#[test]
fn channel_keeps_full_width_crosses_land_seams_and_roundtrips() {
    let d = grid(14, 14, |x, _| if x < 7 { 3 } else { 11 });
    let river = line(json!([[2, 6, -0.1], [12, 6, -0.6]]), 1.2);
    let data = request(vec![river]);
    let p = save(d.path(), data.clone());
    let q = dry(d.path(), data);
    assert_eq!(p.world.faces, q.world.faces);
    assert_eq!(p.world.points, q.world.points);
    assert_eq!(p.meshes[0].river_channels, 1);
    assert!(p.meshes[0].river_faces > 20);
    assert!((p.meshes[0].river_area - 12.).abs() < 1e-8);
    assert!(p.meshes[0].seam_crossings > 0);
    for x in [2.1, 3.6, 6.99, 7.01, 9.3, 11.93] {
        for y in [5.39, 5.41, 6., 6.59, 6.61] {
            let at = [x, y];
            let k = p.world.locate(at).unwrap();
            if (5.4..6.6).contains(&y) {
                assert_eq!(p.world.faces[k].terrain, 8);
                assert!((p.world.height(at).unwrap() + 0.05 * x).abs() < 1e-7);
            } else {
                assert_eq!(p.world.faces[k].terrain, if x < 7. { 3 } else { 11 });
            }
        }
    }
    assert!(!p.risk.blocked());
    draft::apply(d.path(), &p).unwrap();
    let reread = World::load(d.path()).unwrap();
    assert_eq!(p.world.faces, reread.faces);
    assert_eq!(p.world.points, reread.points);
}

#[test]
fn river_width_changes_from_source_to_outlet() {
    let d = grid(14, 14, |x, _| if x < 7 { 3 } else { 11 });
    let path = json!([[2, 7, -0.1], [6, 7, -0.3], [12, 7, -0.6]]);
    let mut data = request(vec![
        json!({"kind":"river","path":path,"width":[0.4,1.2,2.0]}),
    ]);
    let p = save(d.path(), data.clone());
    assert!((p.meshes[0].river_area - (4. * 0.8 + 6. * 1.6)).abs() < 1e-8);
    for (x, half) in [(3., 0.3), (6., 0.6), (9., 0.8)] {
        for y in [7. - half + 0.01, 7., 7. + half - 0.01] {
            let (face, h) = p.world.surface([x, y]).unwrap();
            assert_eq!(p.world.faces[face].terrain, 8);
            assert!((h + 0.05 * x).abs() < 1e-7);
        }
        let bank = p.world.locate([x, 7. + half + 0.01]).unwrap();
        assert_ne!(p.world.faces[bank].terrain, 8);
    }
    data["ops"][0]["lines"][0]["width"] = json!([1., 1., 1.]);
    let fixed = dry(d.path(), request(vec![line(path, 1.)]));
    let along = dry(d.path(), data);
    assert_eq!(fixed.world.points, along.world.points);
    assert_eq!(fixed.world.faces, along.world.faces);
    draft::apply(d.path(), &p).unwrap();
    assert_eq!(World::load(d.path()).unwrap().points, p.world.points);
}

#[test]
fn variable_width_bend_preserves_all_control_sections() {
    let d = grid(14, 14, |_, _| 3);
    let river =
        json!({"kind":"river","path":[[2,4,0],[8,4,-0.2],[8,10,-0.3]],"width":[0.6,1.4,2.]});
    let p = dry(d.path(), request(vec![river]));
    assert!((p.meshes[0].river_area - 16.2).abs() < 1e-7);
    for at in [[7.3, 4.7], [8., 4.], [8.7, 3.3]] {
        assert!((p.world.height(at).unwrap() + 0.2).abs() < 1e-7);
    }
    let before = fs::read(d.path().join("map.txt")).unwrap();
    for (kind, width) in [
        ("river", json!([1., 1.])),
        ("river", json!([0., 1., 2.])),
        ("valley", json!([1., 1., 1.])),
    ] {
        let data = request(vec![
            json!({"kind":kind,"path":[[2,4,0],[8,4,-0.2],[8,10,-0.3]],"width":width}),
        ]);
        let err = draft::submit(d.path(), &data.to_string(), None, false, false)
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains("特征线"));
    }
    assert!(draft::read(d.path()).unwrap().is_none());
    assert_eq!(before, fs::read(d.path().join("map.txt")).unwrap());
}

#[test]
fn two_distinct_streams_and_a_corner_are_continuous() {
    let d = grid(14, 14, |_, _| 3);
    let a = line(
        json!([[2, 4, -0.1], [8, 4, -0.3], [8, 8, -0.5], [11, 8, -0.6]]),
        1.,
    );
    let b = line(json!([[2, 11, 0], [11, 11, 0]]), 0.8);
    let p = dry(d.path(), request(vec![a, b]));
    assert_eq!(p.meshes[0].river_channels, 2);
    assert!((p.meshes[0].river_area - 20.2).abs() < 1e-8);
    for at in [[2.1, 4.], [7.8, 4.1], [8.1, 7.9], [9.5, 8.], [6., 11.]] {
        let i = p.world.locate(at).unwrap();
        assert_eq!(p.world.faces[i].terrain, 8);
    }
}

#[test]
fn incompatible_river_requests_are_rejected_before_draft_creation() {
    let d = grid(14, 14, |x, y| if (x, y) == (6, 6) { 8 } else { 3 });
    let normal = line(json!([[2, 4, 0], [9, 4, 0]]), 0.9);
    let mut no_width = normal.clone();
    no_width.as_object_mut().unwrap().remove("width");
    for (lines, reason) in [
        (vec![no_width], "全宽"),
        (vec![line(json!([[2, 4, 0], [10, 4, 1]]), 1.)], "上升"),
        (
            vec![line(json!([[2, 4, 0], [10, 4, 0], [3, 4, 0]]), 0.5)],
            "折返",
        ),
        (vec![line(json!([[2, 6.5, 0], [10, 6.5, 0]]), 2.)], "保护区"),
        (vec![line(json!([[2, 2, 0], [12, 2, 0]]), 2.)], "保护区"),
        (
            vec![normal.clone(), line(json!([[3, 2, 0], [3, 10, 0]]), 0.8)],
            "交叠",
        ),
    ] {
        let err = draft::submit(d.path(), &request(lines).to_string(), None, false, true)
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains(reason), "{err:#}");
    }
    assert!(!d.path().join(".oh-my-map").exists());
}
