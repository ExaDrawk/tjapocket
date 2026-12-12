//! NAMEPLATE's dan and title plates (LuaNameplate.cs:12-41, CNamePlate.cs:149-164): each call reaches the nameplate
//! script's `draw(mode, ...)` with mode 1 (dan) or 2 (title), and `DrawNameplateTitleById` looks its plate up in the
//! catalogue. Frames only: outside a draw nothing is handed over.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use common::Tree;
use mlua::{MultiValue, Value};
use tja_lua::api::nameplate::{set_player_nameplate_renderer, PlayerNameplateDraw};
use tja_lua::World;
use tja_render::Frame;

const NAMEPLATES: &str = r#"{
  "pack": "opentaiko",
  "name": { "strings": { "default": "OpenTaiko" } },
  "nameplates": [
    { "key": "0", "title": "Beginner", "type": 0, "rarity": "Common" },
    { "key": "1", "title": "Clear Oni", "type": 39, "rarity": "Common" },
    { "key": "5", "title": "Mythic", "type": 12, "rarity": "Uncommon" }
  ]
}"#;

/// Records each `draw_plate`: the mode and what each argument is, by its Lua kind.
type PlateCalls = Vec<(i64, Vec<String>)>;
struct PlateRecorder(Rc<RefCell<PlateCalls>>);

impl PlayerNameplateDraw for PlateRecorder {
    fn draw(&self, _world: &World, _x: f32, _y: f32, _opacity: f32, _player: usize, _now_ms: f64) {}

    fn draw_plate(&self, _world: &World, mode: i64, args: MultiValue) {
        let kinds = args
            .iter()
            .map(|value| match value {
                Value::Integer(i) => i.to_string(),
                Value::Number(n) => n.to_string(),
                Value::String(s) => s.to_str().unwrap().to_string(),
                Value::UserData(_) => "userdata".to_string(),
                other => other.type_name().to_string(),
            })
            .collect();
        self.0.borrow_mut().push((mode, kinds));
    }
}

#[test]
fn dan_and_title_plates_reach_the_script_modes_one_and_two_inside_a_frame() {
    let tree = Tree::new("nameplate-plates");
    tree.write("Databases/Nameplates/Nameplates.json", NAMEPLATES);
    let world = tree.world();
    let seen = Rc::new(RefCell::new(Vec::new()));
    set_player_nameplate_renderer(&world, Rc::new(PlateRecorder(seen.clone())));
    let stage = tree.stage(
        &world,
        "plates",
        r#"
        font = TEXT:Create(24)
        function draw()
            NAMEPLATE:DrawDanPlate(10, 20, 255, 4, font)
            NAMEPLATE:DrawTitlePlate(30, 40, 128, 39, font, 1, 1)
            NAMEPLATE:DrawNameplateTitleById(1, 50, 60, 255, font)
            NAMEPLATE:DrawNameplateTitleById(5, 70, 80, 255, font)
            NAMEPLATE:DrawNameplateTitleById(99, 0, 0, 255, font)
        end
        "#,
    );
    // on start, then one frame: nothing is handed over outside the frame
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
    assert!(seen.borrow().is_empty());

    let mut pixels = vec![0u32; 64 * 64];
    world.scope_frame(&mut Frame::new(&mut pixels, 64, 64), || {
        stage.borrow_mut().draw_frame();
    });
    let calls = seen.borrow().clone();
    let text = |s: &str| s.to_string();
    assert_eq!(
        calls,
        vec![
            // DrawDanPlate: mode 1, the arguments as given (the text is the font's texture)
            (
                1,
                vec![
                    text("10"),
                    text("20"),
                    text("255"),
                    text("4"),
                    text("userdata")
                ]
            ),
            // DrawTitlePlate: mode 2, the id as its key
            (
                2,
                vec![
                    text("30"),
                    text("40"),
                    text("128"),
                    text("39"),
                    text("userdata"),
                    text("1"),
                    text("1")
                ]
            ),
            // DrawNameplateTitleById(1): the catalogue's type 39, lang rarity of Common (1, HRarity.cs:16), its key
            (
                2,
                vec![
                    text("50"),
                    text("60"),
                    text("255"),
                    text("39"),
                    text("userdata"),
                    text("1"),
                    text("1")
                ]
            ),
            // DrawNameplateTitleById(5): type 12, Uncommon (lang rarity 2, HRarity.cs:17)
            (
                2,
                vec![
                    text("70"),
                    text("80"),
                    text("255"),
                    text("12"),
                    text("userdata"),
                    text("2"),
                    text("5")
                ]
            ),
        ],
        "key 99 is not in the catalogue, so it draws nothing"
    );
}
