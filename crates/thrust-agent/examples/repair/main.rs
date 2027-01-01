mod task;
mod yard;

use std::path::Path;
use std::process::ExitCode;
use thrust_agent::{Agent, Client};
use thrust_core::{Error, Result};

const USAGE: &str = "repair play <level> | repair ask <endpoint file> <request> | repair judge <state file>";

fn run(arguments: &[&str]) -> Result<()> {
    match arguments {
        ["play", level] => {
            let level = level.parse().map_err(Error::wrap("repair.level", level))?;
            let mut yard = task::broken(level)?;
            let mut agent = Agent::start(yard::setup("repair"))?;
            println!("{}", task::brief());
            println!("the yard waits at {}", agent.endpoint().display());
            agent.serve(&mut yard);
        }
        ["ask", endpoint, request] => {
            let request = request
                .parse()
                .map_err(Error::wrap("repair.request", "not a request in JSON"))?;
            println!("{}", Client::connect(Path::new(endpoint))?.request(&request)?);
        }
        ["judge", file] => {
            let delivered = task::judge_file(Path::new(file))?;
            println!("repaired, {delivered:?} crates from three starts");
        }
        _ => return Err(Error::new("repair.usage", USAGE)),
    }
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
