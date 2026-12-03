//! Play with Workspace.AuthorityMode Server (rustudio_core::authority):
//! the settings it plays with.

use crate::game::Game;
use rbx_dom_weak::types::{Enum, Variant};
use rbx_dom_weak::ustr;
use rustudio_engine::runtime::security::GAME;
use rustudio_engine::runtime::Side;

fn tick(game: &mut Game, n: usize) {
    let ctx = egui::Context::default();
    for _ in 0..n {
        game.play_tick(&ctx, 1.0 / 60.0, &mut (), true, false);
    }
}

fn server_place() -> Game {
    let mut game = Game::new(None);
    rustudio_core::authority::set_server(&mut game.doc);
    game
}

/// Studio 0.749: game scripts read Workspace.AuthorityMode on
/// both sides; a script can't write it.
#[test]
fn game_scripts_can_read_authority_mode() {
    for (server, want) in [(true, "Server"), (false, "Automatic")] {
        let mut game = if server { server_place() } else { Game::new(None) };
        game.start_play_joined();
        tick(&mut game, 3);
        for side in [Side::Server, Side::Client] {
            let code = format!(
                r#"assert(workspace.AuthorityMode == Enum.AuthorityMode.{want}, tostring(workspace.AuthorityMode))
                local ok = pcall(function() workspace.AuthorityMode = Enum.AuthorityMode.{want} end)
                assert(not ok, "a game script wrote AuthorityMode")"#
            );
            assert_eq!(game.run_luau_as(side, &code, GAME), None, "{side:?} {want}");
        }
    }
}

/// Review Focus 1: a Server place whose file says Immediate signals and no
/// streaming (an older build tool) still plays Deferred and streamed;
/// scripts read the file's StreamingEnabled and the edit document keeps it.
#[test]
fn play_uses_the_required_settings_whatever_the_file_says() {
    let mut game = server_place();
    let ws = game.doc.workspace().unwrap();
    let inst = game.doc.dom.get_by_ref_mut(ws).unwrap();
    inst.properties.insert(ustr("SignalBehavior"), Variant::Enum(Enum::from_u32(1)));
    inst.properties.insert(ustr("StreamingEnabled"), Variant::Bool(false));
    game.start_play_joined();
    tick(&mut game, 10);
    let play = game.play.as_ref().unwrap();
    assert!(play.authority.server && play.authority.deferred_signals && play.authority.streaming);
    assert!(play.map.streaming());
    let deferred = r#"
        local ev = Instance.new("BindableEvent")
        local ran = false
        ev.Event:Connect(function() ran = true end)
        ev:Fire()
        assert(not ran, "the handler ran inside Fire (Immediate)")
        assert(workspace.StreamingEnabled == false, "StreamingEnabled reads the file's value")
    "#;
    for side in [Side::Server, Side::Client] {
        assert_eq!(game.run_luau_as(side, deferred, GAME), None, "{side:?}");
    }
    let saved = game.play.as_ref().unwrap().saved_doc.as_ref().unwrap();
    let ws = saved.workspace().unwrap();
    assert_eq!(
        saved.dom.get_by_ref(ws).unwrap().properties.get(&ustr("SignalBehavior")),
        Some(&Variant::Enum(Enum::from_u32(1)))
    );
}
