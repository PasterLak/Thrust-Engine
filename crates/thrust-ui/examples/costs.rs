use std::time::Instant;
use thrust_ui::{Kind, Look, Memory, Node, Place, Ruler, Tree, Ui, UiInput};

const SIZE: [f32; 2] = [1920.0, 1080.0];

fn cost(what: &str, show: &mut dyn FnMut(&mut Ui<'_>)) {
    let (mut memory, input) = (Memory::default(), UiInput::default());
    let mut best = f64::MAX;
    for frame in 0..200 {
        let start = Instant::now();
        memory.frame(&mut Ruler, &Look::default(), &input, SIZE, &mut *show);
        if frame > 50 {
            best = best.min(start.elapsed().as_secs_f64() * 1e6);
        }
    }
    println!("{what}: {best:.1} \u{b5}s a frame");
}

fn main() {
    for (count, same) in [
        (100, false),
        (1000, false),
        (3000, false),
        (100, true),
        (1000, true),
    ] {
        let name = |index: usize| {
            if same {
                "Delete".into()
            } else {
                format!("Entry {index}")
            }
        };
        let names: Vec<String> = (0..count).map(name).collect();
        let kind = if same { "rows of one name" } else { "rows" };
        cost(&format!("{count} {kind} in a scroll"), &mut |ui| {
            ui.panel("menu", Place::Middle, 500.0, |ui| {
                ui.scroll("list", 400.0, |ui| {
                    for name in &names {
                        ui.button(name);
                    }
                });
            });
        });
    }
    cost("100000 rows in a list", &mut |ui| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.list("list", 400.0, [100_000, 40], |ui, _| {
                ui.button("Entry");
            });
        });
    });
    let text = "A long page of help with quite usual words in it. ".repeat(100);
    cost("5000 letters of text", &mut |ui| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.scroll("page", 400.0, |ui| ui.text(&text))
        });
    });
    let mut tree = Tree::default();
    let panel = tree.add(tree.root(), Node::panel("menu", Place::Middle, 900.0));
    let grid = tree.add(panel, Node::new("grid", Kind::Grid(10)));
    for index in 0..1000 {
        tree.add(grid, Node::button(&format!("cell {index}"), "Cell"));
    }
    cost("1000 nodes in a grid of a tree", &mut |ui| tree.show(ui));
}
