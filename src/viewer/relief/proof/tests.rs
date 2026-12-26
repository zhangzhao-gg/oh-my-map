//! [INPUT]: 合成地图与真实 CLI 参数
//! [OUTPUT]: 取景范围、目录防覆盖、阻断报告、路线变化、候选和草稿隔离的回归断言
//! [POS]: 仅使用临时目录和 CPU 后端
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use crate::{Args, tests::grid};
use clap::Parser;
fn proof(dir: &Path, out: &Path, args: &[&str]) -> Result<Value> {
    let opt = Args::try_parse_from(
        [
            "p",
            "proof",
            "--backend",
            "cpu",
            "--width",
            "259",
            "--height",
            "179",
            "--out",
            out.to_str().unwrap(),
        ]
        .into_iter()
        .chain(args.iter().copied()),
    )?;
    crate::run(dir, opt.action.unwrap(), opt.draft)
}
#[test]
fn proposal_outputs_a_full_review_without_changing_any_draft() {
    let d = grid(10, 6, |_, _| 3);
    let dir = d.path();
    let out = dir.join("地图验收");
    let raw = fs::read(dir.join("map.txt")).unwrap();
    let data=json!({"ops":[{"op":"remesh","spacing":0.6,"polygon":[[3,0],[7,0],[7,6],[3,6]],"cover":{"ground":1}}],
    "routes":[{"from":"1,3","to":"9,3","land_only":true}]}).to_string();
    let draft = draft::submit(
        dir,
        r#"{"ops":[{"op":"height","id":15,"z":1}]}"#,
        None,
        false,
        false,
    )
    .unwrap();
    let result = proof(dir, &out, &["--request", &data]).unwrap();
    assert_eq!(result["source"], "proposal");
    assert_eq!(result["blocked"], true);
    assert_eq!(
        result["checks"]["route_comparison"][0]["reachable_before"],
        true
    );
    assert_eq!(
        result["checks"]["route_comparison"][0]["reachable_after"],
        false
    );
    assert_eq!(result["rendering"]["after"]["backend"], "cpu");
    let pairs = result["images"].as_array().unwrap();
    assert_eq!(pairs.len(), 3);
    for pair in pairs {
        assert!(pair["pixels_changed"].as_u64().unwrap() > 0);
        for side in ["before", "after"] {
            let bytes = fs::read(out.join(pair[side].as_str().unwrap())).unwrap();
            assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(&bytes[16..20], &259u32.to_be_bytes());
        }
    }
    let html = fs::read_to_string(out.join("index.html")).unwrap();
    assert!(html.contains("有阻断项") && !html.contains("{{"));
    assert!(html.contains("指定路线 0/1 可通行") && html.contains("→ 不通"));
    let report: Value =
        serde_json::from_slice(&fs::read(out.join("report.json")).unwrap()).unwrap();
    assert_eq!(result["revision"], report["revision"]);
    assert_eq!(report["request"]["ops"][0]["op"], "remesh");
    assert_eq!(fs::read_dir(&out).unwrap().count(), 8);
    assert!(proof(dir, &out, &["--draft"]).is_err());
    assert_eq!(fs::read_to_string(out.join("index.html")).unwrap(), html);
    assert_eq!(
        draft::current(dir, &World::load(dir).unwrap())
            .unwrap()
            .revision,
        draft.revision
    );
    assert_eq!(raw, fs::read(dir.join("map.txt")).unwrap());
}

#[test]
fn mod_text_is_only_rendered_as_plain_text() {
    let report = json!({"checks":{"route_comparison":[{"query":{"from":"<a>","to":"城&镇"}}]},
        "findings":[{"message":"</li><script>"}],"rendering":{"after":{"assets":{"warnings":["<img src=x>"]}}}});
    let html = details::render(&report);
    assert!(html.contains("&lt;a&gt; → 城&amp;镇"));
    assert!(!html.contains("<script>") && !html.contains("<img"));
}
#[test]
fn steep_proposals_fit_in_the_same_camera_as_the_original() {
    let d = grid(6, 6, |_, _| 3);
    let req = r#"{"ops":[{"op":"height","id":24,"z":19}]}"#;
    let result = proof(
        d.path(),
        &d.path().join("peak"),
        &["--request", req, "--yaw", "71"],
    )
    .unwrap();
    let camera: View = serde_json::from_value(result["images"][0]["view"].clone()).unwrap();
    for z in [0., 19.] {
        let [x, y, _] = camera.lens().project([3., 3., z]);
        assert!(
            (6.0..253.).contains(&x) && (6.0..173.).contains(&y),
            "{x} {y}"
        );
    }
    assert_eq!(result["images"][1]["view"]["span"], camera.span);
    assert!(result["checks"]["over_45_degrees"].as_u64().unwrap() > 0);
}
#[test]
fn require_one_version_and_do_not_publish_on_failure() {
    let d = grid(4, 4, |_, _| 3);
    let dir = d.path();
    let out = dir.join("review");
    let req = r#"{"ops":[{"op":"height","id":12,"z":2}]}"#;
    for args in [
        &[][..],
        &["--draft"],
        &["--request", "{}"],
        &["--draft", "--request", req],
        &["--request", req, "--span", "0"],
    ] {
        assert!(proof(dir, &out, args).is_err());
        assert!(!out.exists());
        assert!(!dir.join(".oh-my-map").exists());
    }
    let saved = draft::submit(dir, req, None, false, false).unwrap();
    let data = proof(dir, &out, &["--draft"]).unwrap();
    assert_eq!(data["revision"], saved.revision);
    assert_eq!(data["source"], "draft");
    assert_eq!(data["checks"]["affected_faces"], 6);
    assert_eq!(data["images"][2]["view"]["wire"], true);
    assert_eq!(data["images"][1]["view"]["tilt"], 0.);
}
