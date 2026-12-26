//! [INPUT]: 临时目录、合成战略地图与单草稿接口
//! [OUTPUT]: 共享合成三角网与解析、地点资源、命令行、草稿容量、历史恢复、版本保护和备份回归测试
//! [POS]: 仅在测试构建启用，不读取用户 MOD
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
mod editing;
mod mesh;
mod navigation;
mod rivers;

use crate::{
    Action, Args,
    draft::{self, Plan},
    world::World,
};
use clap::Parser;
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::TempDir;

const MAP: &str = "\u{feff}4\r\n0 0 0.00\r\n2 0 0.00\r\n2 2 1.00\r\n0 2 0.00\r\n2\r\n  3 42 3 0 1 2\r\n  8 0 3 0 2 3\r\n";
fn fixture() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("map.txt"), MAP).unwrap();
    dir
}
pub(crate) fn grid(cols: usize, rows: usize, kind: impl Fn(usize, usize) -> u32) -> TempDir {
    let dir = fixture();
    let mut text = format!("{}\n", (cols + 1) * (rows + 1));
    for y in 0..=rows {
        for x in 0..=cols {
            text.push_str(&format!("{x} {y} 0\n"))
        }
    }
    text.push_str(&format!("{}\n", cols * rows * 2));
    for y in 0..rows {
        for x in 0..cols {
            let a = y * (cols + 1) + x;
            let (b, d) = (a + 1, a + cols + 1);
            let k = kind(x, y);
            text.push_str(&format!(
                "{k} 0 3 {a} {b} {}\n{k} 0 3 {a} {} {d}\n",
                d + 1,
                d + 1
            ))
        }
    }
    fs::write(dir.path().join("map.txt"), text).unwrap();
    dir
}
const FIXED: u64 = 0x4400;
pub(crate) fn parties(dir: &Path, places: &[(&str, [f64; 2], u64)]) {
    let mut text = format!("partiesfile version 1\r\n{0} {0}\r\n", places.len());
    for (i, (id, [x, y], flags)) in places.iter().enumerate() {
        let xy = format!("{x:.6} {y:.6}");
        text.push_str(&format!(
            " 1 {i} {i} {id} Town_{i} {flags} 0 0 3 0 0 0 0 0 {xy} {xy} {xy} 0.0 0 \r\n0.000000\r\n"
        ));
    }
    fs::write(dir.join("parties.txt"), text).unwrap();
}
fn dry(dir: &Path, req: Value) -> Plan {
    draft::submit(dir, &req.to_string(), None, false, true).unwrap()
}
fn save(dir: &Path, req: Value) -> Plan {
    draft::submit(dir, &req.to_string(), None, false, false).unwrap()
}
fn edit() -> Value {
    json!({"ops":[{"op":"paint","at":[1,1],"radius":2,"from":3,"to":11},{"op":"height","id":1,"z":4.25}]})
}

#[test]
fn assets_keep_draft_placements_separate_without_game_resources() {
    let d = grid(12, 12, |_, _| 3);
    let dir = d.path();
    parties(dir, &[("p_town_1", [3., 3.], FIXED | 1)]);
    fs::write(dir.join("map_icons.txt"),
        "map_icons_file version 1\n2\nflag 1 flag_mesh 0 0 0 0 0 1\n-70.000000 2 122 1 2 3\ncastle 0 stone_town 0.75 0 0\n").unwrap();
    save(
        dir,
        json!({"ops":[{"op":"move","id":"p_town_1","at":[6,5],"yaw":75}]}),
    );
    let old = crate::run(dir, Action::Assets, false).unwrap();
    let new = crate::run(dir, Action::Assets, true).unwrap();
    assert_eq!(old["icons"], 2);
    assert_eq!(old["locations"][0]["mesh"], "stone_town");
    assert_eq!(old["locations"][0]["position"], json!([3., 3., 0.]));
    assert_eq!(new["locations"][0]["position"], json!([6., 5., 0.]));
    assert_eq!(new["locations"][0]["scale"], 0.75);
    assert_eq!(new["locations"][0]["yaw"], 75.);
    assert_eq!(new["placed"], 0);
    assert!(new["warnings"][0].as_str().unwrap().contains("module.ini"));
    assert_eq!(new["forest"]["estimated"], true);
    assert_eq!(old, crate::run(dir, Action::Assets, false).unwrap());
}
#[test]
fn point_queries_keep_hit_and_page_in_stable_order() {
    let w = World::parse(MAP.to_owned()).unwrap();
    assert_eq!(w.locate([1.5, 0.5]), Some(0));
    assert_eq!(w.locate([0.5, 1.5]), Some(1));
    assert_eq!(w.locate([1., 1.]), Some(0));
    assert_eq!(w.locate([-1., 0.]), None);
    assert_eq!(w.locate([f64::NAN, 1.]), None);
    let hit = w.region([1.8, 0.1], 0.01, 0, 1).unwrap();
    assert_eq!(hit["faces"][0]["id"], 0);
    let first = w.region([0.3, 1.7], 3., 0, 1).unwrap();
    let second = w.region([0.3, 1.7], 3., 1, 1).unwrap();
    assert_eq!(first["total"], 2);
    assert_eq!(first["next_offset"], 1);
    assert_eq!(first["faces"][0]["id"], 1);
    assert_eq!(second["faces"][0]["id"], 0);
    assert_eq!(second["next_offset"], Value::Null);
    assert!(w.region([1., 0.], 1., 0, 0).is_err());
}
#[test]
fn malformed_input_fails_before_publication() {
    for bad in [
        MAP.replace("1.00", "NaN"),
        MAP.replace("3 0 1 2", "3 0 1 4"),
        MAP.replace("42 3", "42 4"),
        format!("{MAP}1"),
    ] {
        assert!(World::parse(bad).is_err())
    }
    let t = fixture();
    for value in [
        json!({"ops":[]}),
        json!({"ops":[{"op":"face","id":0,"to":11,"typo":1}]}),
        json!({"ops":[{"op":"face","id":0,"to":3}]}),
        json!({"ops":[{"op":"face","id":0,"to":6}]}),
        json!({"ops":[{"op":"face","id":0,"to":333}]}),
        json!({"ops":[{"op":"height","id":0,"z":100000000}]}),
    ] {
        assert!(draft::submit(t.path(), &value.to_string(), None, false, false).is_err())
    }
    assert_eq!(draft::read(t.path()).unwrap(), None);
}
#[test]
fn dry_run_does_not_create_any_files_and_legacy_is_opt_in() {
    let t = fixture();
    let dir = t.path();
    let p = dry(dir, edit());
    assert!(!dir.join(".oh-my-map").exists());
    fs::create_dir(dir.join(".oh-my-map")).unwrap();
    let old = dir.join(".oh-my-map/draft-north.json");
    let data = json!({"base":draft::sha(MAP.as_bytes()),"request":edit()}).to_string();
    fs::write(&old, &data).unwrap();
    assert!(draft::read(dir).unwrap().is_none());
    let next = draft::submit(dir, &data, None, false, false).unwrap();
    assert_eq!(next.revision, p.revision);
    assert_eq!(fs::read_to_string(old).unwrap(), data);
}
#[test]
fn approved_bytes_preserve_flags_spacing_and_backup() {
    let t = fixture();
    let dir = t.path();
    let p = save(dir, edit());
    assert_eq!(p.faces, vec![0]);
    assert_eq!(p.vertices, vec![1]);
    assert_eq!(fs::read_to_string(dir.join("map.txt")).unwrap(), MAP);
    let backup = draft::apply(dir, &p).unwrap();
    assert_eq!(fs::read_to_string(backup.join("map.txt")).unwrap(), MAP);
    assert_eq!(
        draft::sha(&fs::read(backup.join("draft.json")).unwrap()),
        p.revision
    );
    assert_eq!(
        fs::read_to_string(dir.join("map.txt")).unwrap(),
        MAP.replace("2 0 0.00", "2 0 4.25")
            .replace("  3 42", "  11 42")
    );
    assert!(draft::read(dir).unwrap().is_none());
    assert!(draft::apply(dir, &p).is_err());
}
#[test]
fn one_draft_requires_a_revision_and_append_keeps_earlier_operations() {
    let t = fixture();
    let dir = t.path();
    let p = save(dir, edit());
    let next = json!({"ops":[{"op":"height","id":1,"z":2.5}]}).to_string();
    assert!(draft::submit(dir, &next, None, false, false).is_err());
    assert!(draft::submit(dir, &next, Some("wrong"), true, false).is_err());
    let q = draft::submit(dir, &next, Some(&p.revision), true, false).unwrap();
    assert_eq!(q.request.ops.len(), 3);
    assert_eq!(q.world.points[1][2], 2.5);
    assert!(draft::apply(dir, &p).is_err());
    let r = draft::submit(dir, &next, Some(&q.revision), false, false).unwrap();
    assert_eq!(r.request.ops.len(), 1);
    assert!(r.faces.is_empty());
    assert!(draft::apply(dir, &q).is_err());
    assert_eq!(fs::read_to_string(dir.join("map.txt")).unwrap(), MAP);
}

// ---- 一格一个独立选区，沿另一根对角线重布。重建同时占用操作与选区 ----
fn batch(first: usize, patches: usize, ops: usize, routes: usize) -> Value {
    let mut edits: Vec<_> = (first..first + patches)
        .map(|n| {
            let (x, y) = (1 + n % 8, 1 + n / 8);
            json!({"op":"remesh","polygon":[[x,y],[x+1,y],[x+1,y+1],[x,y+1]],"spacing":4,
            "lines":[{"kind":"edge","path":[[x,y+1,0],[x+1,y,0]]}]})
        })
        .collect();
    edits.extend((patches..ops).map(|i| json!({"op":"height","id":0,"z":i % 2})));
    let route = json!({"from":"0.2,0.3","to":"9.6,9.7","land_only":true});
    json!({"ops":edits,"routes":vec![route;routes]})
}

#[test]
fn append_at_old_limits_can_fill_every_new_limit_and_roundtrip() {
    let t = grid(10, 10, |_, _| 3);
    let dir = t.path();
    let initial = crate::run(dir, Action::Inspect, false).unwrap();
    assert!(initial["draft"].is_null());
    assert_eq!(
        initial["capacity"]["ops"],
        json!({"used":0,"limit":16384,"remaining":16384})
    );
    let p = save(dir, batch(0, 8, 256, 16));
    let current = crate::run(dir, Action::Inspect, false).unwrap();
    assert_eq!(current["capacity"], p.summary()["capacity"]);
    assert_eq!(current["capacity"]["ops"]["remaining"], 16128);
    assert_eq!(current["capacity"]["remesh"]["remaining"], 56);
    assert_eq!(current["capacity"]["routes"]["remaining"], 112);

    let input = batch(8, 56, 16128, 112).to_string();
    let append = |dry| draft::submit(dir, &input, Some(&p.revision), true, dry).unwrap();
    let preview = append(true);
    assert_eq!(draft::sha(&draft::read(dir).unwrap().unwrap()), p.revision);
    let full = append(false);
    assert_eq!(preview.revision, full.revision);
    assert_eq!(full.request.ops.len(), 16384);
    assert_eq!(full.meshes.len(), 64);
    assert_eq!(full.risk.routes.len(), 128);
    let read = crate::run(dir, Action::Inspect, true).unwrap();
    assert_eq!(read["capacity"], full.summary()["capacity"]);
    for key in ["ops", "remesh", "routes"] {
        assert_eq!(read["capacity"][key]["remaining"], 0);
    }
    let data = draft::read(dir).unwrap().unwrap();
    assert!(data.len() > 1024 * 1024);
    assert_eq!(read["capacity"]["bytes"]["used"], data.len());
    let err = draft::submit(
        dir,
        &batch(0, 0, 1, 0).to_string(),
        Some(&full.revision),
        true,
        false,
    )
    .err()
    .unwrap();
    assert!(err.to_string().contains("16385"));
    assert_eq!(draft::read(dir).unwrap().unwrap(), data);
    let backup = draft::apply(dir, &full).unwrap();
    assert_eq!(fs::read(backup.join("draft.json")).unwrap(), data);
    assert_eq!(World::load(dir).unwrap().faces, full.world.faces);
}

#[test]
fn excess_patches_or_routes_fail_before_rebuilding_and_preserve_saved_bytes() {
    let t = grid(10, 10, |_, _| 3);
    let dir = t.path();
    let p = save(dir, batch(0, 8, 256, 16));
    let original = draft::read(dir).unwrap().unwrap();
    for (extra, reason) in [(batch(0, 57, 57, 0), "65"), (batch(0, 0, 0, 113), "129")] {
        for dry in [true, false] {
            let err = draft::submit(dir, &extra.to_string(), Some(&p.revision), true, dry)
                .err()
                .unwrap();
            assert!(err.to_string().contains(reason), "{err}");
            assert_eq!(draft::read(dir).unwrap().unwrap(), original);
        }
    }
    let more = batch(0, 0, 1, 0).to_string();
    fs::write(dir.join("oh-my-map.json"), "{}").unwrap();
    assert!(draft::submit(dir, &more, Some(&p.revision), true, false).is_err());
    assert_eq!(draft::read(dir).unwrap().unwrap(), original);
}

#[test]
fn request_files_and_stored_drafts_share_the_byte_limit() {
    let t = fixture();
    let dir = t.path();
    let p = save(dir, edit());
    let path = dir.join(".oh-my-map/draft.json");
    let reference = format!("@{}", path.display());
    let limit = p.summary()["capacity"]["bytes"]["limit"].as_u64().unwrap();
    assert_eq!(limit, 8 * 1024 * 1024);
    let mut raw = fs::read(&path).unwrap();
    raw.resize(limit as usize, b' ');
    fs::write(&path, &raw).unwrap();
    let request = crate::request_text(&reference).unwrap();
    assert_eq!(
        dry(dir, serde_json::from_str(&request).unwrap()).revision,
        p.revision
    );
    assert_eq!(
        crate::run(dir, Action::Review, false).unwrap()["capacity"]["bytes"]["remaining"],
        0
    );
    raw.push(b' ');
    fs::write(&path, &raw).unwrap();
    assert!(crate::request_text(&reference).is_err());
    assert!(draft::read(dir).is_err());
    assert!(
        draft::preview(
            &World::load(dir).unwrap(),
            std::str::from_utf8(&raw).unwrap()
        )
        .is_err()
    );
}
#[test]
fn stale_inputs_invalidate_the_version_even_if_only_metadata_changed() {
    for key in [
        "map.txt",
        "parties.txt",
        "module.ini",
        "scenes.txt",
        "module_parties.py",
        "oh-my-map.json",
    ] {
        let t = fixture();
        let dir = t.path();
        let p = save(dir, edit());
        let raw = match key {
            "map.txt" => MAP.replace("1.00", "7.00"),
            "oh-my-map.json" => "{}".to_string(),
            _ => "changed".to_string(),
        };
        fs::write(dir.join(key), &raw).unwrap();
        assert!(draft::apply(dir, &p).is_err(), "{key}");
        assert_eq!(fs::read_to_string(dir.join(key)).unwrap(), raw);
        assert!(draft::read(dir).unwrap().is_some());
    }
}
#[test]
fn cli_selects_the_current_draft_without_named_slots_or_an_apply_command() {
    let args = Args::try_parse_from(["oh-my-map", "near", "1", "-3", "--draft"]).unwrap();
    assert!(args.draft && matches!(args.action, Some(Action::Near { y: -3., .. })));
    for verb in [
        "apply",
        "review north",
        "view --draft east",
        "draft north --request {}",
        "draft --request {} --append a --replace a",
    ] {
        assert!(
            Args::try_parse_from(std::iter::once("oh-my-map").chain(verb.split(' '))).is_err(),
            "{verb}"
        );
    }
    let t = fixture();
    let dir = t.path();
    let p = save(dir, edit());
    let v = crate::run(dir, Action::Inspect, true).unwrap();
    assert_eq!(v["draft"]["revision"], p.revision);
    assert_eq!(v["view"], "draft");
    assert_eq!(
        crate::run(dir, Action::Diff, false).unwrap()["vertices"][0]["to"],
        4.25
    );
    assert!(!crate::prompt(Some(dir)).contains("draft NAME"));
}
#[cfg(unix)]
#[test]
fn refuses_symbolic_links_to_draft_or_map() {
    use std::os::unix::fs::symlink;
    let a = fixture();
    let b = fixture();
    symlink(b.path(), a.path().join(".oh-my-map")).unwrap();
    assert!(draft::submit(a.path(), &edit().to_string(), None, false, false).is_err());
    let t = fixture();
    let file = t.path().join("map.txt");
    fs::remove_file(&file).unwrap();
    symlink(b.path().join("map.txt"), file).unwrap();
    let p = save(t.path(), edit());
    assert!(draft::apply(t.path(), &p).is_err());
    assert_eq!(fs::read_to_string(b.path().join("map.txt")).unwrap(), MAP)
}

// ---- 历史只恢复当前草稿，原图始终由桌面另行验收 ----
#[test]
fn history_keeps_exact_versions_and_restore_can_itself_be_undone() {
    let t = fixture();
    let dir = t.path();
    let first = save(dir, edit());
    let original = draft::read(dir).unwrap().unwrap();
    let base = World::load(dir).unwrap();
    let history = || draft::history(dir, &base, 0).unwrap();
    assert!(history().versions.is_empty());
    let next = json!({"ops":[{"op":"height","id":1,"z":1.5}]}).to_string();
    draft::submit(dir, &next, Some(&first.revision), true, true).unwrap();
    assert!(history().versions.is_empty());
    let second = draft::submit(dir, &next, Some(&first.revision), true, false).unwrap();
    let latest = draft::read(dir).unwrap().unwrap();
    let list = history();
    assert_eq!(list.current.as_ref(), Some(&second.revision));
    assert_eq!(list.versions[0].revision, first.revision);
    assert_eq!(list.versions[0].ops, 2);
    let preview = draft::restore(dir, &first.revision, None).unwrap();
    assert_eq!(preview.world.points, first.world.points);
    assert_eq!(draft::read(dir).unwrap().unwrap(), latest);
    assert!(draft::restore(dir, &first.revision, Some("stale")).is_err());
    draft::restore(dir, &first.revision, Some(&second.revision)).unwrap();
    assert_eq!(draft::read(dir).unwrap().unwrap(), original);
    assert_eq!(history().versions[0].revision, second.revision);
    draft::restore(dir, &second.revision, Some(&first.revision)).unwrap();
    assert_eq!(draft::read(dir).unwrap().unwrap(), latest);
    assert_eq!(history().versions.len(), 1);
    assert_eq!(fs::read_to_string(dir.join("map.txt")).unwrap(), MAP);
}

#[test]
fn history_rejects_wrong_map_traversal_and_tampering() {
    let t = fixture();
    let dir = t.path();
    let first = save(dir, edit());
    let other = json!({"ops":[{"op":"height","id":1,"z":1.5}]}).to_string();
    let second = draft::submit(dir, &other, Some(&first.revision), false, false).unwrap();
    let base = World::load(dir).unwrap();
    let restore = |id: &str| draft::restore(dir, id, Some(&second.revision));
    assert!(restore("../../draft").is_err());
    let map = dir.join("map.txt");
    fs::write(&map, MAP.replace("1.00", "2.00")).unwrap();
    assert!(restore(&first.revision).is_err());
    fs::write(&map, MAP).unwrap();
    let file = dir
        .join(".oh-my-map/history")
        .join(&base.fingerprint()[..16])
        .join(format!("{}.json", first.revision));
    fs::write(file, "{}").unwrap();
    assert!(restore(&first.revision).is_err());
    assert_eq!(draft::history(dir, &base, 0).unwrap().unreadable, 1);
    assert_eq!(
        draft::current(dir, &base).unwrap().revision,
        second.revision
    );
}

#[test]
fn history_paginates_without_losing_old_snapshots() {
    let t = fixture();
    let dir = t.path();
    let mut p = save(dir, edit());
    for i in 0..=draft::HISTORY_PAGE {
        let req = json!({"ops":[{"op":"height","id":1,"z":i+1}]}).to_string();
        p = draft::submit(dir, &req, Some(&p.revision), false, false).unwrap();
    }
    let base = World::load(dir).unwrap();
    let a = draft::history(dir, &base, 0).unwrap();
    let b = draft::history(dir, &base, a.next_offset.unwrap()).unwrap();
    assert_eq!(a.versions.len(), draft::HISTORY_PAGE);
    assert_eq!(b.versions.len(), 1);
    assert_eq!(b.next_offset, None);
    assert!(
        a.versions
            .iter()
            .all(|v| v.revision != b.versions[0].revision)
    );
}

#[cfg(unix)]
#[test]
fn linked_history_directory_cannot_redirect_writes() {
    let t = fixture();
    let dir = t.path();
    let p = save(dir, edit());
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.join(".oh-my-map/history")).unwrap();
    assert!(draft::submit(dir, &edit().to_string(), Some(&p.revision), true, false).is_err());
    assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
    assert_eq!(draft::sha(&draft::read(dir).unwrap().unwrap()), p.revision);
}
