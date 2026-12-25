use thrust_core::Result;
use thrust_platform::{Save, Saves, languages, log};

pub fn try_out() -> Result<()> {
    let saves = Saves::open("ThrustBrowser")?;
    let visits = saves.read("visits").map_or(0, |loaded| loaded.save.body.len());
    let save = Save {
        version: 1,
        info: b"street".to_vec(),
        body: vec![7; visits % 100 + 1],
    };
    saves.write("visits", &save)?;
    let same = saves.read("visits")?.save == save && saves.list()?.len() == 1;
    log(&format!("save kept {same}"));
    log(&format!("languages {}", languages().join(" ")));
    Ok(())
}
