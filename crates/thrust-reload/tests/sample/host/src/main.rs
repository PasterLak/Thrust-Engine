use std::io::{BufRead, stdin};
use std::path::Path;
use std::time::{Duration, Instant};
use thrust_core::{Error, Result};
use thrust_ecs::World;
use thrust_jobs::{Jobs, JobsConfig};
use thrust_reload::Reloader;

struct Host {
    world: World,
    jobs: Jobs,
    reloader: Reloader,
}

fn describe(outcome: Result<String>) -> String {
    outcome.unwrap_or_else(|error| format!("error {} {}", error.code, error.message.replace('\n', " ")))
}

impl Host {
    fn new() -> Result<Self> {
        let path = std::env::args().nth(1).unwrap_or_default();
        let config = JobsConfig {
            workers: 4,
            guests: 5,
        };
        let jobs = Jobs::new(config).map_err(|error| Error::new(error.code(), error))?;
        let mut world = World::default();
        let reloader = Reloader::open(Path::new(&path), &mut world)?;
        Ok(Self {
            world,
            jobs,
            reloader,
        })
    }

    fn wait(&mut self) -> Result<String> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if let Some(reload) = self.reloader.poll(&mut self.world)? {
                return Ok(format!(
                    "migrated [{}] removed [{}]",
                    reload.migrated.join(" "),
                    reload.removed.join(" ")
                ));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok("nothing changed".into())
    }

    fn answer(&mut self, line: &str) -> Result<String> {
        let words: Vec<_> = line.split(' ').collect();
        match words[..] {
            ["run", count] => {
                for _ in 0..count.parse().unwrap_or(0) {
                    self.reloader.run(&mut self.world, &self.jobs)?;
                }
                Ok("ran".into())
            }
            ["wait"] => self.wait(),
            ["reload", count] => {
                let start = Instant::now();
                for _ in 0..count.parse().unwrap_or(0) {
                    self.reloader.reload(&mut self.world)?;
                    self.reloader.run(&mut self.world, &self.jobs)?;
                }
                eprintln!("{count} reloads in {:?}", start.elapsed());
                Ok("reloaded".into())
            }
            ["hash"] => Ok(self.world.state_hash(self.reloader.types().codecs())?.to_string()),
            ["memory"] => Ok(format!("{:?}", self.world.memory())),
            ["resource", name] => {
                let kind = self.reloader.types().find_resource(name)?;
                Ok(format!("{}", (kind.pick)(&self.world, &[]).unwrap_or_default()))
            }
            ["first", name] => {
                let kind = self.reloader.types().find_component(name)?;
                let mut entities = self.world.entities();
                let value = entities.find_map(|entity| (kind.pick)(&self.world, entity, &[]));
                Ok(format!("{}", value.unwrap_or_default()))
            }
            _ => Ok("unknown command".into()),
        }
    }
}

fn dynamic() -> Result<()> {
    let mut host = Host::new()?;
    println!("ready");
    for line in stdin().lock().lines().map_while(std::result::Result::ok) {
        println!("{}", describe(host.answer(&line)));
    }
    Ok(())
}

#[cfg(feature = "shipping")]
fn shipping() -> Result<()> {
    let jobs = Jobs::new(JobsConfig::default()).map_err(|error| Error::new(error.code(), error))?;
    let mut world = World::default();
    let mut schedule = game::PROJECT.begin(&mut world)?;
    (0..10).try_for_each(|_| schedule.run(&mut world, &jobs))?;
    println!("shipped {}", world.len());
    Ok(())
}

fn main() -> Result<()> {
    #[cfg(feature = "shipping")]
    if std::env::args().len() == 1 {
        return shipping();
    }
    dynamic()
}
