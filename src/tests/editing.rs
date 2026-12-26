//! [INPUT]: 合成地形、地点表和不执行的 Python 源码
//! [OUTPUT]: 高级笔刷、保护掩模、源码同步和失败保护的断言
//! [POS]: 测试编辑请求到人工确认后的字节变化
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;

fn town() -> TempDir {
    let t = grid(9, 8, |_, _| 3);
    parties(
        t.path(),
        &[
            ("p_town_1", [1.5, 1.25], FIXED),
            ("p_town_2", [7.25, 6.8], FIXED),
        ],
    );
    t
}
const PY: &str = "# 保留注释、CRLF 与末尾内容\r\nparties = [\r\n  ('town_1','Town, (East)', flags, 0, 0, faction, 0, 0, 0, (1.5, 1.25), [(3,2,1)]), # town_1\r\n  ('town_2', 'West', flags, 0, 0, faction, 0, 0, 0, (7.25,6.8), [], 0),\r\n]\r\n";
const SOURCE: &str = "Module_system/module_parties.py";
fn source(dir: &Path) {
    fs::create_dir_all(dir.join("Module_system")).unwrap();
    fs::write(dir.join(SOURCE), PY).unwrap()
}
fn moving() -> Value {
    json!({"ops":[{"op":"move","id":"p_town_1","at":[3.1234567,2.1],"yaw":90.},
        {"op":"move","id":"p_town_2","yaw":-45.},{"op":"face","id":12,"to":11}]})
}
#[test]
fn updates_static_source_three_compiled_coordinate_pairs_and_degrees_in_one_review() {
    let t = town();
    let d = t.path();
    source(d);
    let original = World::load(d).unwrap();
    let old = fs::read_to_string(d.join("parties.txt")).unwrap();
    let p = save(d, moving());
    assert_eq!(p.files, vec!["map.txt", "parties.txt", SOURCE]);
    assert!(!p.risk.blocked());
    assert_eq!(p.sites, vec![0, 1]);
    assert_eq!(
        p.diff(&original)["places"][0]["to"]["at"],
        json!([3.123457, 2.1])
    );
    assert_eq!(fs::read_to_string(d.join(SOURCE)).unwrap(), PY);
    let backup = draft::apply(d, &p).unwrap();
    let w = World::load(d).unwrap();
    assert_eq!(w.places[0].at, [3.123457, 2.1]);
    assert_eq!(w.places[1].at, [7.25, 6.8]);
    assert!((w.places[0].yaw - 90.).abs() < 0.001);
    assert!((w.places[1].yaw + 45.).abs() < 0.001);
    assert_eq!(fs::read_to_string(backup.join(SOURCE)).unwrap(), PY);
    assert_eq!(fs::read_to_string(backup.join("parties.txt")).unwrap(), old);
    assert_eq!(
        fs::read_to_string(backup.join("map.txt")).unwrap(),
        original.raw
    );
    let py = PY
        .replace("(1.5, 1.25)", "(3.123457, 2.1)")
        .replace("[(3,2,1)])", "[(3,2,1)], 90)")
        .replace("[], 0)", "[], -45)");
    assert_eq!(fs::read_to_string(d.join(SOURCE)).unwrap(), py);
    let compiled = fs::read_to_string(d.join("parties.txt")).unwrap();
    assert_eq!(compiled.matches("3.123457 2.100000").count(), 3);
    assert!(compiled.contains("\n1.570796\r\n"));
    assert!(compiled.contains("\n-0.785398\r\n"));
    assert_eq!(w.faces[12].terrain, 11);
    assert_eq!(
        dry(d, json!({"ops":[{"op":"move","id":"p_town_1","yaw":30}]})).sites,
        vec![0]
    );
}
#[test]
fn source_ids_use_compiler_rules_and_must_have_a_single_match() {
    let t = town();
    let d = t.path();
    source(d);
    let text = PY
        .replace("'town_1'", "'Town-,1|'")
        .replace("'town_2'", "'Town 2'");
    fs::write(d.join(SOURCE), &text).unwrap();
    assert!(dry(d, moving()).files.contains(&SOURCE));
    fs::write(d.join(SOURCE), text.replace("Town 2", "Town 1")).unwrap();
    assert!(draft::submit(d, &moving().to_string(), None, false, true).is_err());
}
#[test]
fn multiple_distinct_source_files_prevent_site_edits_but_not_map_edits() {
    let t = town();
    let d = t.path();
    source(d);
    fs::write(d.join("module_parties.py"), PY).unwrap();
    let info = World::load(d).unwrap().inspect();
    assert_eq!(info["sources"].as_array().unwrap().len(), 2);
    assert!(info["source"].is_null());
    assert!(draft::submit(d, &moving().to_string(), None, false, true).is_err());
    assert_eq!(
        dry(d, json!({"ops":[{"op":"face","id":12,"to":11}]})).files,
        vec!["map.txt"]
    );
}
#[test]
fn compiled_only_edits_warn_and_protect_both_old_and_new_locations() {
    let t = town();
    let dir = t.path();
    let base = World::load(dir).unwrap();
    let p = dry(
        dir,
        json!({"ops":[{"op":"forest","at":[4,4],"radius":20},{"op":"move","id":"p_town_1","at":[3.2,2.1]}],"clearance":0.7}),
    );
    assert!(p.risk.findings.iter().any(|f| f.code == "compiled_only"));
    for at in [base.places[0].at, p.world.places[0].at, base.places[1].at] {
        assert_eq!(p.world.faces[base.locate(at).unwrap()].terrain, 3);
    }
    assert!(p.faces.len() > 50);
    assert!(p.skipped.faces > 0)
}
#[test]
fn dynamic_or_stale_coordinates_cannot_be_overwritten() {
    let t = town();
    let d = t.path();
    source(d);
    for coords in [
        "(2.5, 1.25)",
        "(0.5+1,1.25)",
        "(1.5, 1.25) + ()",
        "get_xy()",
        "(1.5,1.25*1)",
    ] {
        fs::write(d.join(SOURCE), PY.replace("(1.5, 1.25)", coords)).unwrap();
        assert!(
            draft::submit(d, &moving().to_string(), None, false, true).is_err(),
            "{coords}"
        );
    }
    fs::write(d.join(SOURCE), PY).unwrap();
    let old = fs::read_to_string(d.join("parties.txt")).unwrap();
    fs::write(
        d.join("parties.txt"),
        old.replacen("1.500000", "2.500000", 1),
    )
    .unwrap();
    assert!(draft::submit(d, &moving().to_string(), None, false, true).is_err());
    assert!(draft::read(d).unwrap().is_none());
}
#[test]
fn moving_onto_water_outside_or_onto_another_site_blocks_application() {
    let t = grid(9, 8, |x, y| if x == 2 && y == 0 { 0 } else { 3 });
    let dir = t.path();
    parties(
        dir,
        &[
            ("p_town_1", [1.5, 1.25], FIXED),
            ("p_town_2", [7.25, 6.8], FIXED),
        ],
    );
    for (at, code) in [
        ([7.25, 6.8], "overlap"),
        ([10., 25.], "outside"),
        ([2.8, 0.1], "blocked_site"),
    ] {
        let req = json!({"ops":[{"op":"move","id":"p_town_1","at":at}]});
        let p = dry(dir, req);
        assert!(
            p.risk.findings.iter().any(|f| f.code == code && f.blocking),
            "{code}"
        );
    }
}
#[test]
fn ridge_forest_and_smoothing_use_the_preceding_operation() {
    let t = grid(14, 10, |_, _| 3);
    let d = t.path();
    let ridge =
        json!({"op":"ridge","path":[[2.,5.],[12.,5.]],"width":3.5,"height":4,"snow_above":2});
    let q = dry(d, json!({"ops":[ridge]}));
    let peak = 5 * 15 + 7;
    assert_eq!(q.world.points[peak][2], 4.);
    assert!(q.world.faces.iter().any(|f| f.terrain == 4));
    assert!(q.world.faces.iter().any(|f| f.terrain == 1));
    assert!(q.risk.findings.iter().any(|f| f.code == "steep"));
    let smooth = dry(
        d,
        json!({"ops":[ridge,{"op":"smooth","at":[7,5],"radius":5,"strength":1.0}]}),
    );
    assert!(smooth.world.points[peak][2] < 4.);
    let flat = dry(
        d,
        json!({"ops":[ridge,{"op":"flatten","at":[7,5],"radius":3,"z":1.25}]}),
    );
    assert_eq!(flat.world.points[peak][2], 1.25);
    assert_eq!(flat.world.points[peak + 3][2], 4.);
    let trees = dry(
        d,
        json!({"ops":[ridge,{"op":"forest","at":[7,5],"radius":6,"max_slope":90,"min_height":2.}]}),
    );
    assert!(trees.world.faces.iter().any(|f| f.terrain == 12));
    assert!(!trees.world.faces.iter().any(|f| f.terrain == 11));
}
#[test]
fn forest_is_deterministic_and_confined_to_the_polygon() {
    let t = grid(14, 10, |_, _| 3);
    let d = t.path();
    let q = |seed| json!({"ops":[{"op":"forest","polygon":[[2,1],[8,1],[8,8],[2,8]],"density":0.6,"seed":seed}]});
    let p = dry(d, q(3));
    assert_eq!(p.faces, dry(d, q(3)).faces);
    assert_ne!(p.faces, dry(d, q(4)).faces);
    for i in p.faces {
        let [x, y] = p.world.grid.centers[i];
        assert!((2.0..=8.).contains(&x) && (1.0..=8.).contains(&y));
    }
}
#[test]
fn river_carves_height_and_leaves_a_land_gap() {
    let t = grid(9, 10, |_, _| 3);
    let p = dry(
        t.path(),
        json!({"ops":[{"op":"river","path":[[4.1,0.02],[4.1,9.98]],"width":2.2,"depth":1.5,"gaps":[{"at":[4.1,5],"radius":1.7}]}]}),
    );
    assert!(p.world.points[24][2] < 0.);
    assert_eq!(p.world.points[54][2], 0.);
    let w = &p.world;
    assert_eq!(w.faces[w.locate([4.1, 5.2]).unwrap()].terrain, 3);
    assert_eq!(w.faces[w.locate([4.1, 2.2]).unwrap()].terrain, 8);
}
#[test]
fn variant_faces_and_their_vertices_are_never_edited() {
    let t = grid(5, 2, |x, _| if x == 1 { 259 } else { 3 });
    let d = t.path();
    let plan = dry(
        d,
        json!({"allow_protected":true,"ops":[{"op":"face","id":2,"to":11},{"op":"raise","at":[2,1],"radius":10,"delta":1}]}),
    );
    assert_eq!(plan.world.faces[2].terrain, 259);
    assert_eq!(plan.skipped.unchanged_ops, vec![1]);
    for id in plan.world.faces[2].ids {
        assert_eq!(plan.world.points[id][2], 0.)
    }
}
#[test]
fn invalid_operations_never_publish_partial_results() {
    let t = town();
    let d = t.path();
    for op in [
        json!({"op":"move","id":"p_town_1","yaw":720}),
        json!({"op":"move","id":"p_unknown","at":[0,0]}),
        json!({"op":"forest","at":[2,2],"radius":5,"polygon":[[1,2],[2,2],[1,1]]}),
        json!({"op":"forest","at":[2,2],"radius":5,"density":2}),
        json!({"op":"river","path":[[1,1],[1,1]],"width":2}),
        json!({"op":"ridge","path":[[1,1],[2,2]],"width":0,"height":2}),
        json!({"op":"smooth","at":[4,4],"radius":5,"strength":-1}),
    ] {
        let req = json!({"ops":[{"op":"face","id":12,"to":11},op]});
        assert!(draft::submit(d, &req.to_string(), None, false, false).is_err());
        assert!(draft::read(d).unwrap().is_none());
    }
}

#[test]
fn repeating_a_compiled_rotation_does_not_produce_spurious_edits() {
    let t = town();
    let dir = t.path();
    source(dir);
    let req = json!({"ops":[{"op":"move","id":"p_town_1","yaw":195.}]});
    let p = save(dir, req.clone());
    draft::apply(dir, &p).unwrap();
    let w = World::load(dir).unwrap();
    assert_eq!(w.places[0].yaw, 195.);
    assert!(draft::submit(dir, &req.to_string(), None, false, true).is_err());
}
#[test]
fn appending_cannot_silently_inherit_an_unsafe_override() {
    let t = town();
    let d = t.path();
    let req = json!({"allow_protected":true,"ops":[{"op":"face","id":12,"to":11}]});
    let p = save(d, req);
    let q = json!({"ops":[{"op":"face","id":15,"to":11}]}).to_string();
    assert!(draft::submit(d, &q, Some(&p.revision), true, false).is_err());
    assert_eq!(draft::sha(&draft::read(d).unwrap().unwrap()), p.revision);
}
