use thrust_ui::{Kind, Look, Memory, Node, Place, Ruler, Tree, Ui, UiInput};

const SIZE: [f32; 2] = [1920.0, 1080.0];

fn cost(what: &str, show: &mut dyn FnMut(&mut Ui<'_>)) {
    let (mut memory, input) = (Memory::default(), UiInput::default());
    let mut frame = || memory.frame(&mut Ruler, &Look::default(), &input, SIZE, &mut *show);
    (0..50).for_each(|_| frame());
    thrust_counting::bench(what, frame);
}

#[test]
#[ignore = "benchmark"]
fn bench_interface() {
    let names: Vec<String> = (0..1000).map(|index| format!("Entry {index}")).collect();
    cost("ui/1000 rows in a scroll", &mut |ui| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.scroll("list", 400.0, |ui| {
                for name in &names {
                    ui.button(name);
                }
            });
        });
    });
    cost("ui/100000 rows in a list", &mut |ui| {
        ui.panel("menu", Place::Middle, 500.0, |ui| {
            ui.list("list", 400.0, [100_000, 40], |ui, _| {
                ui.button("Entry");
            });
        });
    });
    let text = "A long page of help with quite usual words in it. ".repeat(100);
    cost("ui/5000 letters of text", &mut |ui| {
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
    cost("ui/1000 nodes in a grid of a tree", &mut |ui| tree.show(ui));
}
