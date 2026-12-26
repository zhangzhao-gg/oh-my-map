//! [INPUT]: 隔离的用户数据目录、合成地图、egui 输入和命令行提示词
//! [OUTPUT]: macOS 窗口图标、启动页、最近路径、后台切换和活动窗口信息的回归验证
//! [POS]: launcher 私有测试，不访问真实 MOD、系统剪贴板或用户历史
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use serde_json::json;
use std::{fs, time::Duration};
use tempfile::{TempDir, tempdir};

#[cfg(target_os = "macos")]
#[test]
fn both_renderers_keep_the_macos_bundle_icon() {
    for renderer in [eframe::Renderer::Wgpu, eframe::Renderer::Glow] {
        let viewport = window_options(renderer).viewport;
        assert_eq!(viewport.icon.as_deref(), Some(&eg::IconData::default()));
    }
}

const MAP: &str = "4\n0 0 0\n300 0 0\n300 1 0\n0 1 0\n2\n3 0 3 0 1 2\n3 0 3 0 2 3\n";
fn fixture() -> (TempDir, PathBuf, Local) {
    let t = tempdir().unwrap();
    let root = t.path().canonicalize().unwrap();
    let dir = root.join("示例 MOD");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("map.txt"), MAP).unwrap();
    let local = Local::at(Some(root.join("settings")));
    (t, dir, local)
}
fn wait_for_load(desktop: &mut Desktop) {
    let done = desktop
        .loading
        .as_ref()
        .unwrap()
        .ready
        .recv_timeout(Duration::from_secs(10))
        .unwrap();
    desktop.finish(done);
}
#[test]
fn recent_paths_are_bounded_deduplicated_and_never_delete_the_map() {
    let (_t, dir, mut local) = fixture();
    for n in 0..7 {
        local.remember(&dir.join(format!("test {n}"))).unwrap()
    }
    local.remember(&dir).unwrap();
    local.remember(&dir).unwrap();
    local.reload();
    assert_eq!(local.recent.len(), 5);
    assert_eq!(local.recent[0], dir);
    assert_eq!(local.recent[1], dir.join("test 6"));
    local.forget(&dir).unwrap();
    local.reload();
    assert!(!local.recent.contains(&dir));
    assert_eq!(fs::read_to_string(dir.join("map.txt")).unwrap(), MAP);
    assert!(!dir.join(".oh-my-map").exists());
}
#[test]
fn current_does_not_guess_from_recents_or_stale_sessions() {
    let (t, dir, mut local) = fixture();
    local.remember(&dir).unwrap();
    let orphan = t.path().join("settings/window-orphan");
    fs::create_dir_all(&orphan).unwrap();
    fs::write(orphan.join("live"), "").unwrap();
    fs::write(orphan.join("map.json"), json!({"module":"old"}).to_string()).unwrap();
    assert_eq!(local.current().unwrap()["status"], "none");
    let mut first = local.session().unwrap();
    first.publish(json!({"module":dir})).unwrap();
    assert_eq!(local.current().unwrap()["module"], json!(dir));
    let mut second = local.session().unwrap();
    second
        .publish(json!({"module":dir.join("second")}))
        .unwrap();
    let v = local.current().unwrap();
    assert_eq!(v["status"], "multiple");
    assert!(v["module"].is_null());
    assert_eq!(v["windows"].as_array().unwrap().len(), 2);
    drop(second);
    first
        .publish(json!({"module":dir,"pin":{"xy":[5,6]}}))
        .unwrap();
    assert_eq!(local.current().unwrap()["pin"]["xy"], json!([5, 6]));
    drop(first);
    assert_eq!(local.current().unwrap()["status"], "none");
}
#[test]
fn opening_a_draft_and_returning_home_does_not_modify_any_mod_files() {
    let (_t, dir, local) = fixture();
    let draft = crate::draft::submit(
        &dir,
        r#"{"ops":[{"op":"face","id":0,"to":11}]}"#,
        None,
        false,
        false,
    )
    .unwrap();
    let ctx = Context::default();
    let mut desktop = Desktop::new(&ctx, local, None).unwrap();
    assert!(desktop.map.is_none());
    desktop
        .handle(&ctx, Action::Open(dir.join("map.txt")))
        .unwrap();
    wait_for_load(&mut desktop);
    let info = desktop.local.current().unwrap();
    assert_eq!(info["module"], json!(dir));
    assert_eq!(info["view"], "draft");
    assert_eq!(info["draft_revision"], draft.revision);
    desktop.leave(&ctx);
    assert_eq!(desktop.local.current().unwrap()["status"], "none");
    assert_eq!(desktop.local.recent, vec![dir.clone()]);
    desktop.handle(&ctx, Action::Forget(dir.clone())).unwrap();
    assert!(desktop.local.recent.is_empty());
    assert_eq!(
        crate::draft::sha(&crate::draft::read(&dir).unwrap().unwrap()),
        draft.revision
    );
    assert_eq!(fs::read_to_string(dir.join("map.txt")).unwrap(), MAP);
}
#[test]
fn failed_switch_restores_the_previous_window_and_does_not_store_the_invalid_directory() {
    let (t, dir, local) = fixture();
    let ctx = Context::default();
    let target = Target {
        dir: dir.clone(),
        draft: false,
        terrain: false,
        query: None,
        focus: Some("10,0.5".into()),
    };
    let mut desktop = Desktop::new(&ctx, local, Some(target)).unwrap();
    assert_eq!(
        desktop.local.current().unwrap()["pin"]["xy"],
        json!([10.0, 0.5])
    );
    desktop
        .handle(&ctx, Action::Open(t.path().to_owned()))
        .unwrap();
    assert_eq!(desktop.local.current().unwrap()["status"], "none");
    wait_for_load(&mut desktop);
    assert_eq!(desktop.local.current().unwrap()["module"], json!(dir));
    assert_eq!(desktop.local.recent, vec![dir]);
}
#[test]
fn dropping_a_folder_or_its_map_resolves_the_same_target() {
    let (_t, dir, _) = fixture();
    assert_eq!(
        resolve(&dir).unwrap(),
        resolve(&dir.join("map.txt")).unwrap()
    );
    fs::write(dir.join("parties.txt"), "").unwrap();
    assert!(resolve(&dir.join("parties.txt")).is_err());
    assert!(resolve(&dir.join("missing")).is_err());
}
#[test]
fn home_copy_is_generic_even_if_a_recent_mod_exists() {
    let (_t, dir, mut local) = fixture();
    local.remember(&dir).unwrap();
    let ctx = Context::default();
    let mut desktop = Desktop::new(&ctx, local, None).unwrap();
    let cursor = eg::pos2(264., 340.);
    let click = |pressed| eg::Event::PointerButton {
        pos: cursor,
        button: eg::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mut frame = |events| {
        ctx.run(
            eg::RawInput {
                screen_rect: Some(eg::Rect::from_min_size(
                    eg::Pos2::ZERO,
                    eg::vec2(820., 540.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                assert!(desktop.page(ctx).is_none());
            },
        )
    };
    frame(vec![]);
    frame(vec![eg::Event::PointerMoved(cursor), click(true)]);
    let output = frame(vec![click(false)]);
    let text = output
        .platform_output
        .commands
        .iter()
        .find_map(|cmd| match cmd {
            eg::OutputCommand::CopyText(s) => Some(s),
            _ => None,
        })
        .unwrap();
    assert_eq!(text, &crate::prompt(None));
    assert!(text.contains("program current"));
    assert!(!text.contains("示例 MOD"));
    assert!(crate::prompt(Some(&dir)).contains("示例 MOD"));
}
