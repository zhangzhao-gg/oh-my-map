//! [INPUT]: 共享边网格、不同的地点和地形解释
//! [OUTPUT]: 连通分组、通路切断、桥面和航线的独立断言
//! [POS]: 静态通行模型验收，不依赖实际引擎
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use crate::{
    analysis::{self, risk, route::Query},
    world::{Kind, Role},
};

fn road() -> TempDir {
    let t = grid(5, 1, |_, _| 3);
    parties(
        t.path(),
        &[
            ("p_town_1", [0.4, 0.2], FIXED),
            ("p_town_2", [4.6, 0.8], FIXED),
        ],
    );
    t
}
fn query(land_only: bool) -> Query {
    Query {
        from: "p_town_1".into(),
        to: "p_town_2".into(),
        land_only,
    }
}
#[test]
fn profile_separates_native_bridges_and_gekokujo_sea_routes() {
    let t = grid(5, 1, |x, _| if x == 2 { 7 } else { 3 });
    let dir = t.path();
    parties(
        dir,
        &[
            ("p_town_1", [0.4, 0.2], FIXED),
            ("p_town_2", [4.6, 0.8], FIXED),
        ],
    );
    let native = World::load(dir).unwrap();
    assert_eq!(native.role(4), Role::Bridge);
    assert!(query(true).compute(&native).unwrap().reachable);
    fs::write(dir.join("scenes.txt"), " scn_gekokujo_sea_beach test\n").unwrap();
    let w = World::load(dir).unwrap();
    assert_eq!(w.role(4), Role::Sea);
    assert_eq!(w.label(4), "航线");
    let r = query(false).compute(&w).unwrap();
    assert!(r.reachable);
    assert_eq!(r.sea_faces, 2);
    assert!(r.length >= 4.2);
    assert!(
        r.faces
            .windows(2)
            .all(|ids| w.grid.neighbors[ids[0]].contains(&ids[1]))
    );
    assert_eq!(r.points.len(), r.faces.len() + 1);
    assert!(!query(true).compute(&w).unwrap().reachable);
    let a = analysis::analyze(&w);
    assert_eq!(a["connectivity"]["land_only"]["inhabited"], 2);
    assert_eq!(a["connectivity"]["combined"]["inhabited"], 1);
    assert_eq!(
        a["sea_lanes"][0]["access_faces"].as_array().unwrap().len(),
        2
    );
    fs::write(dir.join("oh-my-map.json"), r#"{"profile":"native"}"#).unwrap();
    assert_eq!(World::load(dir).unwrap().role(4), Role::Bridge);
}
#[test]
fn local_snow_bridge_does_not_consume_the_entire_snowfield() {
    let t = grid(12, 2, |_, _| 4);
    let d = t.path();
    parties(d, &[("p_bridge_5", [5.2, 0.5], FIXED)]);
    let w = World::load(d).unwrap();
    let id = w.locate([5.2, 0.5]).unwrap();
    assert_eq!(w.label(id), "桥面");
    assert_eq!(w.label(0), "雪地");
    assert_eq!(w.faces[id].terrain, 4);
    assert_eq!(w.role(0), Role::Ground);
    let p = dry(d, json!({"ops":[{"op":"forest","at":[5,1],"radius":30.0}]}));
    assert_eq!(p.world.faces[id].terrain, 4);
    assert_eq!(p.world.faces[0].terrain, 12);
    assert!(p.skipped.faces > 0);
    let bridge = analysis::analyze(&w)["bridges"][0].clone();
    assert_eq!(bridge["id"], "p_bridge_5");
    assert_eq!(bridge["local_bridge_faces"], p.skipped.faces);
}
#[test]
fn mod_rules_change_access_names_and_protection_without_rewriting_the_map() {
    let t = grid(4, 3, |x, _| if x == 1 { 2 } else { 3 });
    let dir = t.path();
    let file = dir.join("oh-my-map.json");
    fs::write(
        &file,
        r#"{"names":{"2":"驿道"},"sea":[2],"protected":[3],"kinds":{"p_stop":"fort"}}"#,
    )
    .unwrap();
    parties(dir, &[("p_stop", [3.4, 1.5], 1024)]);
    let w = World::load(dir).unwrap();
    assert_eq!(w.places[0].kind, Kind::Fort);
    assert_eq!(w.label(2), "驿道");
    assert_eq!(w.role(2), Role::Sea);
    assert!(w.passable(2, false));
    assert!(!w.passable(2, true));
    let all = json!({"ops":[{"op":"forest","at":[2,2],"radius":20}]});
    assert!(draft::submit(dir, &all.to_string(), None, false, true).is_err());
    for bad in [
        r#"{"sea":[7],"bridges":[7]}"#,
        r#"{"typo":1}"#,
        r#"{"blocked":[256]}"#,
        r#"{"bridge_radius":0}"#,
    ] {
        fs::write(&file, bad).unwrap();
        assert!(World::load(dir).is_err());
    }
}
#[test]
fn no_travel_through_a_corner_or_a_degenerate_triangle() {
    let raw = "5\n0 0 0\n1 0 0\n1 1 0\n2 1 0\n2 2 0\n3\n3 0 3 0 1 2\n3 0 3 2 3 4\n3 0 3 0 2 4\n";
    let w = World::parse(raw.into()).unwrap();
    assert_eq!(w.grid.degenerate, vec![2]);
    let q = Query {
        from: "0.75,0.25".into(),
        to: "1.75,1.25".into(),
        land_only: false,
    };
    assert!(!q.compute(&w).unwrap().reachable);
    assert_eq!(analysis::Regions::navigation(&w, false).sizes, vec![1, 1]);
    assert!(
        risk::validate(&w)
            .findings
            .iter()
            .any(|f| f.code == "degenerate")
    );
}
#[test]
fn disconnected_required_routes_block_application_and_protected_sites_stay_clear() {
    let t = road();
    let d = t.path();
    let req = json!({"ops":[{"op":"river","path":[[2.45,0.01],[2.45,0.98]],"width":0.2}],"routes":[query(true)]});
    let p = save(d, req);
    let original = World::load(d).unwrap();
    assert_eq!(p.faces, vec![4, 5]);
    assert!(query(true).compute(&original).unwrap().reachable);
    assert!(!p.risk.routes[0].reachable);
    assert!(p.risk.blocked());
    for code in ["disconnected", "required_route"] {
        assert!(
            p.risk
                .findings
                .iter()
                .any(|r| r.code == code && r.at.is_some())
        );
    }
    assert!(draft::apply(d, &p).is_err());
    assert_eq!(World::load(d).unwrap().raw, original.raw);
    assert!(draft::read(d).unwrap().is_some());
}
#[test]
fn alternate_route_prevents_false_disconnects() {
    let t = grid(7, 4, |_, _| 3);
    let d = t.path();
    parties(
        d,
        &[
            ("p_town_1", [0.4, 0.2], FIXED),
            ("p_town_2", [6.6, 0.8], FIXED),
        ],
    );
    let p = dry(
        d,
        json!({"ops":[{"op":"ridge","path":[[3.45,0.02],[3.45,3.99]],"height":1,"width":0.2,"gaps":[{"at":[3.5,3.4],"radius":0.6}]}],"routes":[query(true)]}),
    );
    assert!(p.risk.routes[0].reachable);
    assert!(
        !p.risk
            .findings
            .iter()
            .any(|f| f.code == "disconnected" || f.blocking)
    );
}
#[test]
fn localized_names_icons_flags_and_hidden_records_are_distinct() {
    let t = grid(5, 2, |_, _| 3);
    let dir = t.path();
    parties(
        dir,
        &[
            ("p_town_1", [0.2, 0.3], FIXED),
            ("p_town_2", [2., 1.], FIXED | 256),
            ("p_secret", [1.4, 1.], 1024),
            ("p_site", [4., 1.], FIXED | 1),
            ("p_patrol", [2., 1.], 0),
        ],
    );
    fs::create_dir_all(dir.join("languages/cns")).unwrap();
    fs::write(
        dir.join("languages/cns/parties.csv"),
        "\u{feff}p_town_1|江 户 \r\n",
    )
    .unwrap();
    fs::write(
        dir.join("map_icons.txt"),
        "map_icons_file version 1\n2\ntown 0 town 0 0 0\nbridge_c 0 bridge 0 0 0\n",
    )
    .unwrap();
    let w = World::load(dir).unwrap();
    assert_eq!(w.places.len(), 2);
    assert_eq!(w.hidden.len(), 3);
    assert!(w.hidden[0].disabled);
    assert_eq!(w.places[1].kind, Kind::Bridge);
    assert_eq!(w.point("江户").unwrap(), [0.2, 0.3]);
    assert_eq!(w.point("town_0").unwrap(), [0.2, 0.3]);
    assert!(w.resolve("p_town_2").is_err());
    let v = crate::run(
        dir,
        Action::Find {
            query: "p_".into(),
            all: true,
        },
        false,
    )
    .unwrap();
    assert_eq!(v.as_array().unwrap().len(), 5);
}
#[test]
fn suggested_sites_are_spaced_passable_and_within_camera() {
    let t = grid(12, 8, |x, _| if x == 9 { 0 } else { 3 });
    let d = t.path();
    fs::write(
        d.join("module.ini"),
        "map_min_x=1\nmap_min_y=1\nmap_max_x=10\nmap_max_y=6\n",
    )
    .unwrap();
    parties(d, &[("p_town_1", [3., 3.], FIXED)]);
    let w = World::load(d).unwrap();
    let v = analysis::suggest(&w, [4., 4.], 10., 2., 5).unwrap();
    let mut picked = vec![[3., 3.]];
    for row in v["candidates"].as_array().unwrap() {
        let point: [f64; 2] = serde_json::from_value(row["at"].clone()).unwrap();
        assert!(w.rules.in_camera(point));
        assert!(w.passable(w.locate(point).unwrap(), true));
        assert!(
            picked
                .iter()
                .all(|&other| crate::world::dist(other, point) >= 2.)
        );
        picked.push(point);
    }
    assert_eq!(picked.len(), 6);
}

#[test]
fn every_route_segment_remains_within_its_traversable_triangle() {
    let t = grid(18, 14, |x, y| {
        if x == 7 && y != 8 {
            1
        } else if x == 13 {
            7
        } else {
            3
        }
    });
    let dir = t.path();
    fs::write(dir.join("oh-my-map.json"), r#"{"sea":[7]}"#).unwrap();
    let w = World::load(dir).unwrap();
    for start in ["0.3,0.5", "1.1,12.8", "1,1"] {
        for end in ["17.8,1.3", "17.9,12.8", "17,12"] {
            let q = Query {
                from: start.into(),
                to: end.into(),
                land_only: false,
            };
            let r = q.compute(&w).unwrap();
            assert!(r.reachable);
            assert!(r.sea_distance >= 1.);
            assert_eq!(r.points.len(), r.faces.len() + 1);
            for (&id, step) in r.faces.iter().zip(r.points.windows(2)) {
                let tri = w.faces[id].ids.map(|i| crate::world::xy(w.points[i]));
                assert!(w.passable(id, false));
                for &pt in step {
                    assert!(crate::world::grid::contains(tri, pt));
                }
            }
        }
    }
}
#[test]
fn height_and_slope_track_the_current_draft_and_original_independently() {
    let t = fixture();
    let base = World::load(t.path()).unwrap();
    let p = dry(t.path(), edit());
    let at = [1.5, 0.5];
    assert_eq!(base.height(at), Some(0.25));
    assert_eq!(p.world.height(at), Some(2.375));
    assert_eq!(p.world.height([0., -1.]), None);
    let v = p.world.region(at, 0.01, 0, 1).unwrap();
    assert_eq!(v["height"], 2.375);
    assert_eq!(v["faces"][0]["land_passable"], true);
    assert!(analysis::slope(&p.world, 0) > analysis::slope(&base, 0));
}
