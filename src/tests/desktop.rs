//! [INPUT]: egui 键盘事件、合成长条地图和独立的临时草稿
//! [OUTPUT]: 地图缩放、按需面板、立体机位、同视角对比及历史预览与刷新时的验收保护
//! [POS]: viewer 私有状态的回归测试，不打开系统窗口
//! [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
use super::*;
use std::fs;

const MAP: &str = "4\n0 0 0\n300 0 0\n300 1 0\n0 1 0\n2\n3 0 3 0 1 2\n3 0 3 0 2 3\n";
const FIRST: &str = r#"{"ops":[{"op":"face","id":0,"to":11}]}"#;
const SECOND: &str = r#"{"ops":[{"op":"height","id":2,"z":0.125}]}"#;

fn session(ctx: &Context) -> (tempfile::TempDir, App) {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    fs::write(dir.join("map.txt"), MAP).unwrap();
    draft::submit(dir, FIRST, None, false, false).unwrap();
    let w = World::load(dir).unwrap();
    let app = App::load(ctx, dir.to_path_buf(), w, true, None, None).unwrap();
    (d, app)
}
fn key(ctx: &Context, app: &mut App, key: Key, pressed: bool, modifiers: eg::Modifiers) {
    let input = eg::RawInput {
        modifiers,
        events: vec![eg::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.keys(ctx));
}
#[test]
fn zoom_preserves_the_point_under_the_cursor() {
    let world = World::parse(MAP.to_owned()).unwrap();
    let mut cam = Camera::new(&world, Rect::from_min_size(pos2(0., 0.), vec2(820., 540.)));
    let cursor = pos2(517., 271.);
    let at = cam.at(cursor);
    for scale in [2., 4., 0.25, 0.5] {
        cam.zoom(scale, cursor);
        assert!(cam.pos(at).distance(cursor) < 0.001);
    }
}
#[test]
fn three_d_search_centers_the_actual_town_at_close_range() {
    let ctx = Context::default();
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("map.txt"),
        MAP.replace("300 1 0", "300 1 2"),
    )
    .unwrap();
    crate::tests::parties(dir.path(), &[("p_town_1", [156., 0.5], 0x4400)]);
    let w = World::load(dir.path()).unwrap();
    let mut app = App::load(
        &ctx,
        dir.path().to_owned(),
        w,
        false,
        Some("p_town_1".into()),
        None,
    )
    .unwrap();
    assert_eq!(app.current()["rendering"]["backend"], "atlas");
    app.open_terrain();
    let state = app.current();
    assert_eq!(state["camera"]["center"], serde_json::json!([156., 0.5]));
    assert_eq!(state["camera"]["z"], state["pin"]["height"]);
    assert!(state["camera"]["span"].as_f64().unwrap() <= 12.01);
    assert_eq!(state["rendering"]["backend"], "cpu");
}
#[test]
fn review_starts_collapsed_and_space_compares_without_moving() {
    let ctx = Context::default();
    let (_d, mut app) = session(&ctx);
    assert!(app.pane.is_none() && !app.searching && !app.showing_base());
    let center = app.camera.center;
    assert_eq!(app.world().faces[0].terrain, 11);
    key(&ctx, &mut app, Key::Space, true, eg::Modifiers::NONE);
    assert_eq!(app.world().faces[0].terrain, 3);
    key(&ctx, &mut app, Key::Space, false, eg::Modifiers::NONE);
    assert_eq!(app.world().faces[0].terrain, 11);
    assert_eq!(center, app.camera.center);
    key(&ctx, &mut app, Key::K, true, eg::Modifiers::COMMAND);
    assert!(app.searching);
    key(&ctx, &mut app, Key::Escape, true, eg::Modifiers::NONE);
    assert!(!app.searching);
    app.toggle(Pane::Risk);
    assert!(app.pane == Some(Pane::Risk));
    app.toggle(Pane::Risk);
    assert!(app.pane.is_none());
}
#[test]
fn refresh_invalidates_confirmation_but_preserves_the_review_camera() {
    let ctx = Context::default();
    let (d, mut app) = session(&ctx);
    app.camera.focus([200., 0.65], false);
    app.camera.jump();
    let pos = (app.camera.center, app.camera.scale);
    app.confirm = true;
    let rev = app.revision.as_deref().unwrap();
    let new = draft::submit(d.path(), SECOND, Some(rev), true, false).unwrap();
    app.refresh(&ctx, false).unwrap();
    assert!(!app.confirm);
    assert_eq!(app.plan().unwrap().revision, new.revision);
    assert_eq!(app.world().points[2][2], 0.125);
    assert_eq!(pos, (app.camera.center, app.camera.scale));
    assert_eq!(fs::read_to_string(d.path().join("map.txt")).unwrap(), MAP);
}

#[test]
fn tilted_view_reports_the_visible_revision_and_preserves_its_camera() {
    let ctx = Context::default();
    let (d, mut app) = session(&ctx);
    key(&ctx, &mut app, Key::Num3, true, eg::Modifiers::NONE);
    app.layers.mesh = true;
    let state = app.current();
    assert_eq!(state["camera"]["mode"], "3d");
    assert_eq!(state["camera"]["wire"], true);
    assert_eq!(state["view"], "draft");
    key(&ctx, &mut app, Key::Space, true, eg::Modifiers::NONE);
    assert_eq!(app.current()["view"], "original");
    assert_eq!(app.current()["camera"], state["camera"]);
    key(&ctx, &mut app, Key::Space, false, eg::Modifiers::NONE);
    draft::submit(d.path(), SECOND, app.revision.as_deref(), true, false).unwrap();
    app.refresh(&ctx, false).unwrap();
    assert_ne!(app.current()["draft_revision"], state["draft_revision"]);
    assert_eq!(app.current()["camera"], state["camera"]);
    app.toggle_terrain();
    assert_eq!(app.current()["camera"]["mode"], "map");
}

#[test]
fn history_preview_is_read_only_and_a_new_save_cancels_restore() {
    let ctx = Context::default();
    setup(&ctx);
    let (d, mut app) = session(&ctx);
    let id = app.plan().unwrap().revision.clone();
    let latest = draft::submit(d.path(), SECOND, Some(&id), true, false).unwrap();
    app.refresh(&ctx, false).unwrap();
    app.toggle(Pane::Draft);
    app.show_versions(0);
    assert_eq!(app.history.as_ref().unwrap().versions[0].revision, id);
    let draw = |a: &mut App| {
        ctx.run(
            eg::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(980., 630.))),
                ..Default::default()
            },
            |ctx| {
                a.toolbar(ctx);
                a.panels(ctx);
            },
        )
    };
    draw(&mut app);
    app.preview_version(&ctx, &id);
    assert_eq!(app.current()["view"], "history");
    assert_eq!(app.current()["history_revision"], id);
    assert_eq!(app.current()["draft_revision"], latest.revision);
    assert!(draft::apply(d.path(), app.plan().unwrap()).is_err());
    app.confirm = true;
    draw(&mut app);
    let next = draft::submit(d.path(), SECOND, Some(&latest.revision), false, false).unwrap();
    app.refresh(&ctx, false).unwrap();
    assert!(!app.confirm);
    assert_eq!(app.current()["view"], "draft");
    assert_eq!(app.plan().unwrap().revision, next.revision);
    app.preview_version(&ctx, &id);
    app.confirm_restore(&ctx);
    assert_eq!(app.current()["view"], "draft");
    assert_eq!(app.plan().unwrap().revision, id);
    assert_eq!(fs::read_to_string(d.path().join("map.txt")).unwrap(), MAP);
}
