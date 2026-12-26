//! [INPUT]: 临时合成世界、docs/guide.md 示例、JSON 操作和草稿写回接口
//! [OUTPUT]: 局部重布线、特征线、通行、孔洞、候选出图及写回的回归断言
//! [POS]: 仅测试临时目录，不接触游戏目录
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use crate::world::{Role, XY, xy};

fn sculpt() -> Value {
    json!({"ops":[{"op":"remesh","spacing":0.48,"resample":true,
    "polygon":[[1,1],[9,1],[9,9],[1,9]],"base":0.2,"blend":1,
    "lines":[
        {"kind":"ridge","path":[[2,6,1],[5,6,1.8],[8,7,1.2]],"width":3},
        {"kind":"valley","path":[[3,4,0.4],[6,4,0.25],[8,4,0.1]],"width":1.5}
    ]}]})
}
fn reject(dir: &Path, v: Value) -> String {
    match draft::submit(dir, &v.to_string(), None, false, true) {
        Ok(_) => panic!("应拒绝 {v}"),
        Err(e) => format!("{e:#}"),
    }
}
fn connected(w: &World, a: usize, b: usize) -> bool {
    w.faces
        .iter()
        .any(|f| f.ids.contains(&a) && f.ids.contains(&b))
}
fn at(w: &World, p: XY) -> usize {
    w.points.iter().position(|&pt| xy(pt) == p).unwrap()
}
#[test]
fn flips_a_diagonal_without_adding_vertices_or_raising_the_surface() {
    let d = grid(4, 4, |_, _| 3);
    let spec = json!({"ops":[{"op":"remesh","polygon":[[1,1],[2,1],[2,2],[1,2]],"spacing":4,
        "lines":[{"kind":"edge","path":[[1,2,0],[2,1,0]]}]}]});
    let base = World::load(d.path()).unwrap();
    let p = save(d.path(), spec);
    assert_eq!(p.world.points, base.points);
    assert_eq!(p.faces.len(), 2);
    assert_eq!(p.meshes[0].removed_edges, 1);
    assert_eq!(p.meshes[0].added_edges, 1);
    assert!(connected(
        &p.world,
        at(&base, [1., 2.]),
        at(&base, [2., 1.])
    ));
    assert!(!connected(
        &p.world,
        at(&base, [1., 1.]),
        at(&base, [2., 2.])
    ));
    draft::apply(d.path(), &p).unwrap();
    assert_eq!(World::load(d.path()).unwrap().faces, p.world.faces);
}

#[test]
fn resampling_is_repeatable_preserves_exact_control_heights_and_sews_all_edges() {
    let d = grid(10, 10, |_, _| 3);
    let old = World::load(d.path()).unwrap();
    let a = dry(d.path(), sculpt());
    assert!(!d.path().join(".oh-my-map").exists());
    let b = save(d.path(), sculpt());
    let c = draft::current(d.path(), &old).unwrap();
    assert_eq!(a.revision, b.revision);
    assert_eq!(a.world.points, c.world.points);
    assert_eq!(a.world.faces, c.world.faces);
    let m = &a.meshes[0];
    assert_eq!(
        (m.faces_before, m.boundary_edges, m.moved_xy),
        (128, 32, 49)
    );
    assert!(m.area_error < 1e-8 && m.added_vertices > 20);
    assert_eq!(m.faces_after, 128 + 2 * m.added_vertices);
    assert_eq!(a.world.grid.boundary, old.grid.boundary);
    assert_eq!(a.world.grid.non_manifold, 0);
    for i in 0..old.points.len() {
        if old.points[i][..2].iter().any(|&v| v <= 1. || v >= 9.) {
            assert_eq!(old.points[i], a.world.points[i]);
        }
    }
    for (i, [x, y]) in old.grid.centers.iter().copied().enumerate() {
        if !(1.0..9.).contains(&x) || !(1.0..9.).contains(&y) {
            assert_eq!(old.faces[i], a.world.faces[i])
        }
    }
    for (xy, z) in [([5., 6.], 1.8), ([3.5, 6.], 1.4), ([6., 4.], 0.25)] {
        assert!((a.world.height(xy).unwrap() - z).abs() < 1e-8)
    }
    let diff = a.diff(&old);
    assert!(diff["faces"].as_array().unwrap().last().unwrap()["old_ids"].is_null());
    assert!(diff["vertices"].as_array().unwrap().last().unwrap()["from"].is_null());
    assert!(a.world.height([5., 5.3]).unwrap() > a.world.height([5., 4.1]).unwrap());
}

#[test]
fn preserves_bom_crlf_flags_and_unchanged_literals_when_appending_records() {
    let d = grid(10, 10, |_, _| 3);
    let file = d.path().join("map.txt");
    let original = format!(
        "\u{feff}  {}\r\n\r\n",
        fs::read_to_string(&file)
            .unwrap()
            .trim_end()
            .replacen("0 0 0", "0.000   0.0  0.0", 1)
            .replacen("3 0 3 0 1 12", "  3 -42   3 0  1 12", 1)
            .replace('\n', "\r\n")
    );
    fs::write(&file, &original).unwrap();
    let p = save(d.path(), sculpt());
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
    let backup = draft::apply(d.path(), &p).unwrap();
    assert_eq!(
        fs::read_to_string(backup.join("map.txt")).unwrap(),
        original
    );
    let content = fs::read_to_string(&file).unwrap();
    assert!(content.starts_with(&format!(
        "\u{feff}  {}\r\n0.000   0.0  0.0",
        p.world.points.len()
    )));
    assert!(content.contains("\r\n  3 -42   3 0  1 12\r\n"));
    assert!(!content.replace("\r\n", "").contains('\n'));
    assert!(content.ends_with("\r\n\r\n"));
    let new = World::load(d.path()).unwrap();
    assert_eq!(new.points, p.world.points);
    assert_eq!(new.faces, p.world.faces);
    assert!(draft::read(d.path()).unwrap().is_none());
}
#[test]
fn selected_faces_keep_clockwise_orientation_and_missing_final_newline() {
    let d = grid(10, 10, |_, _| 3);
    let path = d.path().join("map.txt");
    let file = fs::read_to_string(&path).unwrap();
    let lines: Vec<_> = file
        .lines()
        .map(|s| {
            let mut row: Vec<_> = s.split_ascii_whitespace().collect();
            if row.len() == 6 {
                row.swap(4, 5)
            }
            row.join(" ")
        })
        .collect();
    fs::write(&path, lines.join("\n")).unwrap();
    let p = save(d.path(), sculpt());
    draft::apply(d.path(), &p).unwrap();
    assert!(!fs::read_to_string(&path).unwrap().ends_with('\n'));
    assert!(p.world.faces.iter().all(|f| {
        let [a, b, c] = f.ids.map(|i| xy(p.world.points[i]));
        crate::world::grid::cross(a, b, c) < 0.
    }));
}
#[test]
fn seams_are_preserved_by_default_and_repainting_is_explicit() {
    let d = grid(10, 10, |x, _| if x < 5 { 3 } else { 11 });
    let mut req = sculpt();
    req["ops"][0]["lines"] = json!([]);
    let plan = dry(d.path(), req.clone());
    for f in &plan.world.faces {
        let side = f.ids.map(|i| plan.world.points[i][0]);
        assert!(if f.terrain == 3 {
            side.iter().all(|&v| v <= 5.)
        } else {
            side.iter().all(|&v| v >= 5.)
        });
    }
    let mut req = sculpt();
    req["ops"][0]["cover"] = json!({"ground":3,"bands":[{"above":1,"terrain":1}]});
    let plan = dry(d.path(), req.clone());
    let summit = plan.world.locate([5., 6.]).unwrap();
    assert_eq!(plan.world.role(summit), Role::Blocked);
    for t in [0, 7, 8, 259] {
        req["ops"][0]["cover"]["ground"] = json!(t);
        assert!(reject(d.path(), req.clone()).contains("cover"));
    }
}
#[test]
fn unchanged_islands_include_locations_water_variants_and_incident_vertices() {
    let d = grid(10, 10, |x, y| match (x, y) {
        (3, 3) => 8,
        (4, 6) => 0,
        (6, 3) => 7,
        (7, 6) => 259,
        _ => 3,
    });
    parties(d.path(), &[("p_town_1", [5., 5.], FIXED)]);
    let mut req = sculpt();
    req["ops"][0]["lines"] = json!([]);
    let old = World::load(d.path()).unwrap();
    let p = dry(d.path(), req.clone());
    assert!(p.meshes[0].protected_faces >= 14);
    for (id, f) in old.faces.iter().enumerate() {
        if f.terrain != 3 || f.ids.iter().any(|&i| xy(old.points[i]) == [5., 5.]) {
            assert_eq!(p.world.faces[id], *f);
            for &i in &f.ids {
                assert_eq!(old.points[i], p.world.points[i])
            }
        }
    }
    req["ops"][0]["lines"] = json!([{"kind":"edge","path":[[2.5,3.5,0],[5.5,3.5,0]]}]);
    assert!(reject(d.path(), req).contains("边界"));
}
#[test]
fn terrain_changes_after_a_remesh_use_the_rebuilt_topology() {
    let d = grid(10, 10, |_, _| 3);
    let a = save(d.path(), sculpt());
    let id = a.world.points.len() - 1;
    let face = a.world.faces.len() - 1;
    let req = json!({"ops":[{"op":"height","id":id,"z":2.345},{"op":"face","id":face,"to":11}]})
        .to_string();
    let b = draft::submit(d.path(), &req, Some(&a.revision), true, false).unwrap();
    assert_eq!(b.world.points[id][2], 2.345);
    assert_eq!(b.world.faces[face].terrain, 11);
    assert!(draft::apply(d.path(), &a).is_err());
    draft::apply(d.path(), &b).unwrap();
    let w = World::load(d.path()).unwrap();
    assert_eq!(w.points, b.world.points);
    assert_eq!(w.faces, b.world.faces);
}
#[test]
fn rejects_invalid_controls_and_density_before_saving() {
    let d = grid(10, 10, |_, _| 3);
    let old = save(d.path(), sculpt());
    for (field, v) in [
        ("polygon", json!([[0, 0], [9, 9], [0, 9], [9, 0]])),
        ("spacing", json!(0.0001)),
        ("spacing", json!(12)),
        ("spacing", json!(0)),
        ("lines", json!([{"kind":"ridge","path":[[1,1,4],[4,4,4]]}])),
        ("lines", json!([{"kind":"ridge","path":[[0,1,0],[4,4,4]]}])),
        (
            "lines",
            json!([{"kind":"edge","path":[[2.5,2,1],[8.5,8,1]]},{"kind":"edge","path":[[2.5,8,1],[8.5,2,1]]}]),
        ),
        (
            "lines",
            json!([{"kind":"ridge","path":[[2,2,1],[5,5,2]]},{"kind":"valley","path":[[5,5,0],[8,8,0]]}]),
        ),
        ("lines", json!([{"kind":"valley","path":[[2,2,1],[2,2,0]]}])),
        (
            "cover",
            json!({"ground":3,"bands":[{"above":4,"terrain":1},{"above":4,"terrain":3}]}),
        ),
        ("unknown", json!(1)),
    ] {
        let mut req = sculpt();
        req["ops"][0][field] = v;
        assert!(
            draft::submit(
                d.path(),
                &req.to_string(),
                Some(&old.revision),
                false,
                false
            )
            .is_err(),
            "{req}"
        );
    }
    let base = World::load(d.path()).unwrap();
    assert_eq!(
        draft::current(d.path(), &base).unwrap().revision,
        old.revision
    );
    assert_eq!(base.points.len(), 121);
}

#[test]
fn survey_uses_the_same_protected_cutout_and_reports_the_actual_seam() {
    let d = grid(10, 10, |x, _| if x < 5 { 3 } else { 11 });
    let w = World::load(d.path()).unwrap();
    let poly = [[1., 1.], [9., 1.], [9., 9.], [1., 9.]];
    let summary = draft::survey(&w, &w, &poly, 0., true).unwrap();
    assert_eq!(summary["faces"], 128);
    assert_eq!(summary["terrain_seams"], 8);
    assert_eq!(summary["boundary_edges"], 32);
    assert_eq!(summary["heights"], json!([0., 0., 0., 0., 0.]));
    assert_eq!(summary["seams"].as_array().unwrap().len(), 8);
    assert_eq!(summary["edge_vertices"]["12"], json!([1., 1., 0.]));
    assert!(!d.path().join(".oh-my-map").exists());
}

#[test]
fn crossing_a_material_seam_inserts_shared_points_without_changing_terrain_areas() {
    let d = grid(10, 10, |x, _| if x < 5 { 3 } else { 11 });
    let mut req = sculpt();
    req["ops"][0]["lines"] = json!([
        {"kind":"ridge","path":[[2.5,5.1,0.75],[7.5,6.3,1.25]],"width":2},
        {"kind":"edge","path":[[3,3.9,0.5],[6,3.3,0.5]]}
    ]);
    let p = save(d.path(), req);
    assert_eq!(p.meshes[0].seam_crossings, 2);
    assert!((p.world.height([5., 5.7]).unwrap() - 1.).abs() < 1e-8);
    for k in [3, 11] {
        let area: f64 = p
            .world
            .faces
            .iter()
            .enumerate()
            .filter(|(_, f)| f.terrain == k)
            .map(|(i, _)| p.world.grid.areas[i])
            .sum();
        assert!((area - 50.).abs() < 1e-9);
    }
    draft::apply(d.path(), &p).unwrap();
}

#[test]
fn grades_spacing_around_ridges_and_supports_isolated_summits_on_material_edges() {
    let d = grid(12, 12, |x, _| if x < 7 { 3 } else { 11 });
    let all = [[0, 0], [12, 0], [12, 12], [0, 12]];
    let mut spec = json!({"ops":[{"op":"remesh","polygon":all,"spacing":0.35,"resample":true,
        "anchors":[[7,8.5,1.25]],"lines":[{"kind":"ridge","path":[[1,3,0.25],[11,3,1.25]]}]}]});
    let uniform = dry(d.path(), spec.clone());
    spec["ops"][0]["outer_spacing"] = json!(0.85);
    let graded = dry(d.path(), spec.clone());
    let m = &graded.meshes[0];
    assert!(m.faces_after < uniform.meshes[0].faces_after);
    assert_eq!(m.guide_edges, uniform.meshes[0].guide_edges);
    assert!(graded.world.locate(m.min_angle_at).is_some());
    assert_eq!(graded.world.height([7., 8.5]), Some(1.25));
    assert!((graded.world.height([7., 3.]).unwrap() - 0.85).abs() < 1e-7);
    for f in &graded.world.faces {
        assert!(f.ids.iter().all(|&id| if f.terrain == 3 {
            graded.world.points[id][0] <= 7.
        } else {
            graded.world.points[id][0] >= 7.
        }));
    }
    spec["ops"][0]["outer_spacing"] = json!(0.2);
    assert!(reject(d.path(), spec).contains("outer_spacing"));
}

#[test]
fn two_patches_keep_a_concave_notch_and_a_flagged_face_unchanged() {
    let d = grid(12, 6, |_, _| 3);
    let path = d.path().join("map.txt");
    let raw = fs::read_to_string(&path).unwrap();
    fs::write(&path, raw.replacen("3 0 3 14 15 28", "3 9 3 14 15 28", 1)).unwrap();
    let before = World::load(d.path()).unwrap();
    let a = json!({"op":"remesh","polygon":[[0,0],[5,0],[5,2],[3,2],[3,6],[0,6]],
        "resample":true,"spacing":0.4,"base":0.25});
    let b = json!({"op":"remesh","polygon":[[6,0],[12,0],[12,6],[6,6]],
        "resample":true,"spacing":0.5,"base":0.35});
    let mut plan = json!({"ops":[a,b],"allow_protected":true});
    assert!(reject(d.path(), plan.clone()).contains("必须保留"));
    plan["allow_protected"] = json!(false);
    let p = save(d.path(), plan);
    assert_eq!(p.meshes.len(), 2);
    assert_eq!(p.meshes[0].protected_faces, 1);
    assert_eq!(p.meshes[0].faces_before, 43);
    assert_eq!(p.meshes[1].faces_before, 72);
    assert_eq!(p.world.height([4., 4.]), Some(0.));
    for i in [26, before.locate([4.1, 4.2]).unwrap()] {
        assert_eq!(before.faces[i], p.world.faces[i]);
        for v in before.faces[i].ids {
            assert_eq!(before.points[v], p.world.points[v])
        }
    }
    draft::apply(d.path(), &p).unwrap();
    assert_eq!(World::load(d.path()).unwrap().faces, p.world.faces);
}

#[test]
fn a_fully_blocked_corridor_cannot_be_applied() {
    let d = grid(10, 6, |_, _| 3);
    let path = d.path().join("map.txt");
    let original = fs::read(&path).unwrap();
    let p = save(
        d.path(),
        json!({"ops":[{"op":"remesh",
        "polygon":[[3,0],[7,0],[7,6],[3,6]],"spacing":0.6,"cover":{"ground":1}}],
        "routes":[{"from":"1,3","to":"9,3","land_only":true}]}),
    );
    assert!(p.risk.blocked());
    assert!(!p.risk.routes[0].reachable);
    assert!(draft::apply(d.path(), &p).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn an_agent_can_probe_and_render_a_candidate_without_replacing_the_current_draft() {
    let d = grid(10, 10, |_, _| 3);
    let dir = d.path();
    let initial = save(dir, json!({"ops":[{"op":"height","id":60,"z":0.1}]}));
    let file = dir.join("preview.png");
    let request = sculpt().to_string();
    let preview = dry(dir, sculpt());
    let render = |pixels: &str| {
        let args = Args::try_parse_from([
            "oh-my-map",
            "render",
            "--request",
            &request,
            "--width",
            "256",
            "--height",
            "256",
            "--focus",
            "5,5",
            "--span",
            "10",
            "--yaw",
            "0",
            "--tilt",
            "0",
            "--pixels",
            pixels,
            "--out",
            file.to_str().unwrap(),
        ])?;
        crate::run(dir, args.action.unwrap(), args.draft)
    };
    assert!(render("[[256,1]]").is_err());
    assert!(!file.exists());
    let result = render("[[128,128],[10,34]]").unwrap();
    assert_eq!(result["revision"], preview.revision);
    assert_eq!(result["source"], "proposal");
    let at: XY = serde_json::from_value(result["samples"][0]["xy"].clone()).unwrap();
    assert_eq!(at, [5. + 5. / 256., 5. - 5. / 256.]);
    assert_eq!(
        result["samples"][0]["height"],
        json!(preview.world.height(at))
    );
    let image = fs::read(&file).unwrap();
    assert_eq!(&image[..8], b"\x89PNG\r\n\x1a\n");
    assert!(render("[]").is_err());
    assert_eq!(fs::read(&file).unwrap(), image);
    assert!(
        Args::try_parse_from([
            "p",
            "render",
            "--draft",
            "--request",
            "{}",
            "--out",
            "a.png"
        ])
        .is_err()
    );
    assert_eq!(
        draft::current(dir, &World::load(dir).unwrap())
            .unwrap()
            .revision,
        initial.revision
    );
}

#[test]
fn guide_and_copied_prompt_share_working_mountain_and_river_requests() {
    let d = grid(10, 10, |_, _| 3);
    let manual: Vec<_> = include_str!("../../docs/guide.md")
        .split("```json\n")
        .skip(1)
        .filter_map(|part| part.split("```").next())
        .filter(|s| s.contains("\"remesh\""))
        .collect();
    let prompt = crate::prompt(None);
    let examples: Vec<_> = prompt
        .lines()
        .filter(|s| s.starts_with('{') && s.contains("\"remesh\""))
        .collect();
    assert_eq!((manual.len(), examples.len()), (2, 2));
    for (document, example) in manual.into_iter().zip(examples) {
        let a = dry(d.path(), serde_json::from_str(document).unwrap());
        let b = dry(d.path(), serde_json::from_str(example).unwrap());
        assert_eq!(a.revision, b.revision);
        assert_eq!(a.meshes.len(), 1);
        let mesh = &a.meshes[0];
        assert!(mesh.added_vertices > 0 && mesh.guide_edges > 0);
        assert_eq!(mesh.river_channels > 0, example.contains("\"river\""));
        assert!(!a.risk.blocked());
    }
}

#[test]
fn isolated_walkable_pockets_are_reported_even_without_a_required_route() {
    let d = grid(10, 10, |_, _| 3);
    let s = json!({"op":"remesh","polygon":[[1,1],[9,1],[9,9],[1,9]],"spacing":0.4,
        "base":2.0,"resample":true,"blend":0.5,"cover":{"ground":3,"bands":[{"above":1,"terrain":1}]},
        "lines":[{"kind":"valley","path":[[4,5,0.2],[6,5,0.2]],"width":1.4}]});
    let p = dry(d.path(), json!({"ops":[s]}));
    let warnings: Vec<_> = p
        .risk
        .findings
        .iter()
        .filter(|f| f.code == "enclosed")
        .collect();
    assert_eq!(warnings.len(), 1);
    let xy = warnings[0].at.unwrap();
    assert!(xy[0] > 2. && xy[0] < 8. && xy[1] > 3. && xy[1] < 7.);
    assert!(!p.risk.blocked());
    let w = dry(d.path(), sculpt());
    assert!(w.risk.findings.iter().all(|f| f.code != "enclosed"));
}

#[test]
fn proposal_and_draft_cannot_be_selected_together_in_either_argument_order() {
    let d = grid(10, 10, |_, _| 3);
    save(d.path(), sculpt());
    let out = d.path().join("ambiguous.png");
    let request = sculpt().to_string();
    for first in [["--draft", "render"], ["render", "--draft"]] {
        let args = ["--request", &request, "--out", out.to_str().unwrap()];
        if let Ok(parsed) = Args::try_parse_from(["p"].into_iter().chain(first).chain(args)) {
            let result = crate::run(d.path(), parsed.action.unwrap(), parsed.draft);
            assert!(format!("{:#}", result.unwrap_err()).contains("--request"));
        }
        assert!(!out.exists());
    }
}
