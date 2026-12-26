//! [INPUT]: 临时目录与合成战略地图
//! [OUTPUT]: 验证坐标、草稿隔离以及写回条件
//! [POS]: 只在测试构建中启用，不依赖游戏
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use crate::{
    draft::{self, Op, Request},
    world::World,
};
use std::fs;
use tempfile::TempDir;
const MAP: &str =
    "4\r\n0 0 0.00\r\n2 0 0.00\r\n2 2 1.00\r\n0 2 0.00\r\n2\r\n  3 42 3 0 1 2\r\n  8 0 3 0 2 3\r\n";
fn fixture() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("map.txt"), MAP).unwrap();
    dir
}
fn edit() -> Request {
    Request {
        ops: vec![
            Op::Paint {
                at: [1., 1.],
                radius: 2.,
                from: 3,
                to: 11,
            },
            Op::Height { id: 2, z: 4.25 },
        ],
    }
}
#[test]
fn coordinate_and_face_order() {
    let w = World::parse(MAP.to_owned()).unwrap();
    assert_eq!(w.locate([1.5, 0.5]), Some(0));
    assert_eq!(w.locate([0.5, 1.5]), Some(1));
    assert_eq!(w.locate([-1., 0.]), None);
    let n = w.near([1.8, 0.1], 0.01).unwrap();
    assert_eq!(n["faces"][0]["id"], 0);
}
#[test]
fn malformed_input_is_rejected() {
    for bad in [
        MAP.replace("1.00", "NaN"),
        MAP.replace("3 0 1 2", "3 0 1 4"),
        MAP.replace("42 3", "42 4"),
        format!("{MAP}1"),
    ] {
        assert!(World::parse(bad).is_err())
    }
    assert!(
        serde_json::from_str::<Request>(r#"{"ops":[{"op":"face","id":0,"to":11,"typo":1}]}"#)
            .is_err()
    );
}
#[test]
fn approved_bytes_preserve_flags_spacing_and_backup() {
    let tmp = fixture();
    let dir = tmp.path();
    let file = dir.join("map.txt");
    let p = draft::save(dir, "one", edit(), None).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), MAP);
    assert_eq!(p.vertices, vec![2]);
    assert_eq!(p.faces, vec![0]);
    let backup = draft::apply(dir, &p).unwrap();
    assert_eq!(fs::read_to_string(backup).unwrap(), MAP);
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        MAP.replace("1.00", "4.25").replace("  3 42", "  11 42")
    );
    assert!(draft::apply(dir, &p).is_err());
}
#[test]
fn stale_review_never_overwrites_new_map_or_draft() {
    let tmp = fixture();
    let dir = tmp.path();
    let p = draft::save(dir, "east", edit(), None).unwrap();
    assert!(draft::save(dir, "east", edit(), None).is_err());
    let q = draft::save(
        dir,
        "east",
        Request {
            ops: vec![Op::Raise {
                at: [0., 0.],
                radius: 2.,
                delta: 2.,
            }],
        },
        Some(p.revision.clone()),
    )
    .unwrap();
    assert_eq!(q.vertices, vec![0]);
    assert_eq!(q.world.points[0][2], 2.);
    assert!(draft::apply(dir, &p).is_err());
    let file = dir.join("map.txt");
    let changed = MAP.replace("1.00", "7.00");
    fs::write(&file, &changed).unwrap();
    assert!(draft::apply(dir, &q).is_err());
    assert_eq!(fs::read_to_string(file).unwrap(), changed);
}
#[test]
fn reject_unknown_terrain_noops_and_invalid_names() {
    let tmp = fixture();
    let dir = tmp.path();
    for bad in ["../map", "abc/def", "", "file.json"] {
        assert!(draft::save(dir, bad, edit(), None).is_err())
    }
    for to in [3, 6, 333] {
        assert!(
            draft::save(
                dir,
                "x",
                Request {
                    ops: vec![Op::Face { id: 0, to }]
                },
                None
            )
            .is_err()
        );
    }
    fs::write(dir.join("map.txt"), MAP.replace("3 42", "259 42")).unwrap();
    assert!(
        draft::save(
            dir,
            "x",
            Request {
                ops: vec![Op::Face { id: 0, to: 1 }]
            },
            None
        )
        .is_err()
    );
}
#[test]
fn two_agents_write_separate_drafts_and_only_one_claims_same_name() {
    let tmp = fixture();
    let dir = tmp.path();
    let results = std::thread::scope(|s| {
        let handles = ["north", "south", "north"]
            .map(|name| s.spawn(move || draft::save(dir, name, edit(), None).is_ok()));
        handles.map(|h| h.join().unwrap())
    });
    assert_eq!(results.iter().filter(|&&b| b).count(), 2);
    assert_eq!(draft::list(dir).unwrap(), vec!["north", "south"]);
    assert_eq!(fs::read_to_string(dir.join("map.txt")).unwrap(), MAP);
}

#[test]
fn compiled_parties_and_localized_names_have_the_same_xy() {
    let tmp = fixture();
    let d = tmp.path();
    fs::create_dir_all(d.join("languages/cns")).unwrap();
    fs::write(
        d.join("languages/cns/parties.csv"),
        "\u{feff}p_town_1|江 户 \r\n",
    )
    .unwrap();
    fs::write(d.join("parties.txt"),"partiesfile version 1\n2 2\n 1 0 0 p_town_1 town 0 0 0 0 0 0 0 0 0 116 -134.5 116 -134.5 116 -134.5 0 0\n0\n 1 1 1 p_bridge_7 {!}7 0 0 0 0 0 0 0 0 0 1 1 1 1 1 1 0 0\n0\n").unwrap();
    let w = World::load(d).unwrap();
    assert_eq!(w.places[0].name, "江户");
    assert_eq!(w.places[0].at, [116., -134.5]);
    assert_eq!(w.places[1].name, "桥 7");
}
