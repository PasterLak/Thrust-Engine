use thrust_counting::allocations_here;
use thrust_ui::{Column, Curve, Kind, Node, Part, Rows};
use thrust_ui::{Look, Memory, Place, Ruler, Slide, Tree, Ui, UiInput};

const SIZE: [f32; 2] = [1920.0, 1080.0];

fn allocated(show: &mut dyn FnMut(&mut Ui<'_>)) -> usize {
    let (mut memory, input) = (Memory::default(), UiInput::default());
    let mut run = |frames: usize| {
        for _ in 0..frames {
            memory.frame(&mut Ruler, &Look::default(), &input, SIZE, &mut *show);
        }
    };
    run(200);
    let before = allocations_here();
    run(200);
    allocations_here() - before
}

#[test]
fn an_interface_at_rest_allocates_nothing() {
    let (mut volume, mut choice, mut name) = (0.5, 0, String::from("Name"));
    let rows: Vec<String> = (0..300).map(|index| format!("Row {index}")).collect();
    let count = allocated(&mut |ui| {
        ui.panel("menu", Place::Middle, 640.0, |ui| {
            ui.title("A title that is cut because there is not enough room for it here");
            ui.slider("Volume", &mut volume, &Slide::default());
            ui.pick("Size", &mut choice, &rows);
            ui.field("Name", &mut name, 20);
            ui.text("A text of several words that needs more than one line in a panel of this width");
            ui.scroll("rows", 300.0, |ui| {
                for row in &rows {
                    ui.entry(row, "value");
                }
            });
        });
    });
    assert_eq!(count, 0);
}

#[test]
fn windows_and_tables_at_rest_allocate_nothing() {
    let mut rows = Rows {
        count: 900,
        ..Rows::default()
    };
    let columns = ["Name", "Size"].map(|name| Column {
        name,
        part: Part::Share(1.0),
    });
    let curve = Curve {
        name: "Speed",
        values: &[0.2, 0.8, 0.5],
        color: [255; 4],
    };
    let count = allocated(&mut |ui| {
        for name in ["One", "Two"] {
            ui.window(name, [90.0, 90.0], 500.0, |ui| {
                ui.rich("Press [key:E] to [accent]open[/] it, then go through the door");
                ui.table("files", 300.0, &columns, &mut rows, |ui, _, column| {
                    ui.cell(["file", "size"][column]);
                });
                ui.graph(100.0, 0.0..=1.0, &[curve]);
            });
        }
        ui.appear("box", true, |ui| {
            ui.panel("menu", Place::Top, 300.0, |ui| ui.label("x"))
        });
    });
    assert_eq!(count, 0);
}

#[test]
fn a_tree_at_rest_allocates_nothing() {
    let mut tree = Tree::default();
    let panel = tree.add(tree.root(), Node::panel("menu", Place::Middle, 640.0));
    let row = tree.add(panel, Node::new("row", Kind::Row));
    for name in ["a", "b", "c"] {
        tree.add(row, Node::button(name, name).hint("a hint"));
    }
    let grid = tree.add(panel, Node::new("grid", Kind::Grid(3)));
    for name in ["d", "e", "f", "g"] {
        tree.add(grid, Node::slider(name, name, 0.5));
    }
    assert_eq!(allocated(&mut |ui| tree.show(ui)), 0);
}
