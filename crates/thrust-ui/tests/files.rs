mod support;

use support::Stage;
use thrust_ui::{Align, Event, Kind, Node, Paint, Panel, Part, PictureId, Place, Tone, Tree};

fn whole() -> Tree {
    let mut tree = Tree::default();
    let panel = Panel {
        place: Place::TopLeft,
        width: 640.0,
        most: Some(900.0),
        ..Panel::default()
    };
    let menu = tree.add(tree.root(), Node::new("menu", Kind::Panel(panel)));
    let row = tree.add(menu, Node::new("row", Kind::Row));
    tree.add(
        row,
        Node::button("play", "Play \"now\"\n\\ \r")
            .hint("Go on")
            .part(Part::Fixed(200.0)),
    );
    let mut off = Node::new("big one", Kind::Button("Erase".into(), Tone::Danger));
    (off.enabled, off.shown, off.paint) = (false, false, Some(Paint::light()));
    tree.add(row, off);
    let words = || vec!["One".to_owned(), "Two words".to_owned()];
    let kinds = [
        Kind::Grid(3),
        Kind::Tiles(90.0),
        Kind::Aligned(80.0, Align::End),
        Kind::Window([40.0, 60.0], 300.0),
        Kind::Sideways(80.0, 900.0),
        Kind::Shade,
        Kind::Rows(90.0),
        Kind::Scroll(120.0),
        Kind::Rest,
        Kind::Fold("More".into()),
        Kind::Pages(1),
        Kind::Title("Title".into()),
        Kind::Label("Label".into()),
        Kind::Text("Text ü 日".into(), Align::Middle, Some([1, 2, 3, 4])),
        Kind::Rich("[accent]Rich[/]".into()),
        Kind::Line,
        Kind::Gap(12.5),
        Kind::Entry("Name".into(), "Value".into()),
        Kind::Toggle("On".into(), true),
        Kind::Choice {
            text: "Pick".into(),
            value: 1,
            names: words(),
            list: true,
        },
        Kind::Tabs(1, words()),
        Kind::Field {
            text: "Name".into(),
            value: "=a b=".into(),
            most: 9,
        },
        Kind::Area {
            value: "a\nb".into(),
            height: 90.0,
            most: 50,
        },
        Kind::Number {
            text: "Count".into(),
            value: 2.5,
            range: [f64::MIN, f64::MAX],
            step: 0.5,
            decimals: 1,
            unit: " m".into(),
        },
        Kind::Progress("Done".into(), 0.4),
        Kind::Picture(PictureId(7), [32.0, 48.0]),
        Kind::Slot {
            picture: None,
            count: 3,
            chosen: true,
            side: 50.0,
            payload: Some(u64::MAX),
        },
        Kind::Own(33.0),
    ];
    for (index, kind) in kinds.into_iter().enumerate() {
        tree.add(menu, Node::new(&format!("n{index}"), kind));
    }
    tree.add(menu, Node::slider("loud", "Loud", 0.3));
    tree
}

fn same(a: &Tree, b: &Tree, [left, right]: [thrust_ui::NodeId; 2]) {
    assert_eq!(a.children(left).len(), b.children(right).len());
    for (left, right) in a.children(left).iter().zip(b.children(right)) {
        assert_eq!(a.get(*left), b.get(*right));
        same(a, b, [*left, *right]);
    }
}

#[test]
fn a_tree_is_written_and_read_again() {
    let tree = whole();
    let text = tree.save();
    let read = Tree::load(&text).unwrap();
    same(&tree, &read, [tree.root(), read.root()]);
    assert_eq!(read.save(), text);
    let short =
        "panel menu place=top width=500\n  title t text=Hello\n\n  button go text=\"Go on\" tone=accent\n";
    let read = Tree::load(short).unwrap();
    assert!(read.find("menu/go").is_some());
    let named = Tree::load_with("picture p picture=sword", |name| {
        (name == "sword").then_some(PictureId(4))
    });
    assert_eq!(
        named.unwrap().save_with(|_| "sword".into()),
        "picture \"p\" picture=\"sword\" size=64,64\n"
    );
    let wrong = [
        "button",
        "door a",
        "    line a",
        "button a text=\"open",
        "slider a value=x",
        "line a\n   line b",
        "picture a picture=none",
    ];
    for text in wrong {
        let error = Tree::load(text).err().map(|error| error.to_string());
        assert!(error.is_some_and(|error| error.contains("line ")), "{text}");
    }
}

#[test]
fn a_window_of_a_tree_closes() {
    let mut tree = Tree::load("window bag at=100,100 width=300\n  label a text=Inside\n").unwrap();
    let bag = tree.find("bag").unwrap();
    let mut stage = Stage::new();
    stage.run(3, &mut |ui| tree.show(ui));
    stage.click_on("close window", &mut |ui| tree.show(ui));
    assert_eq!(tree.events(), [(bag, Event::Closed)]);
    stage.run(2, &mut |ui| tree.show(ui));
    assert!(!stage.shows("Inside"));
}

#[test]
fn a_damaged_tree_does_no_harm() {
    thrust_counting::harm_text(&whole().save(), 3000, 1 << 26, |text| {
        let _ = Tree::load(text);
    });
}
