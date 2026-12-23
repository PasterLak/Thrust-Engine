#![allow(clippy::unwrap_used)]

mod common;

use common::{Game, Steer, setup};
use serde_json::json;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use thrust_agent::{Agent, Client, Endpoint, Flow};

fn endpoint(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("thrust-agent-link-{}", std::process::id()));
    folder.join(name).with_extension("json")
}

fn serve(name: &'static str) -> (PathBuf, JoinHandle<()>) {
    let file = endpoint(name);
    let place = file.clone();
    let server = thread::spawn(move || {
        let mut agent = Agent::start_at(setup(name), &place).unwrap();
        agent.serve(&mut Game::new());
    });
    while !file.is_file() {
        thread::sleep(Duration::from_millis(2));
    }
    (file, server)
}

#[test]
fn a_client_controls_a_served_project_until_it_quits() {
    let (file, server) = serve("serve");
    let step = json!({"do": "time", "action": "step", "count": 3});
    let mut client = Client::connect(&file).unwrap();
    assert_eq!(client.request(&step).unwrap()["ok"]["step"], 3);
    drop(client);
    let mut client = Client::connect(&file).unwrap();
    assert_eq!(client.request(&step).unwrap()["ok"]["step"], 6);
    client.request(&json!({"do": "quit"})).unwrap();
    server.join().unwrap();
    assert!(!file.exists());
    assert!(Client::connect(&file).is_err());
}

#[test]
fn strangers_and_noise_are_turned_away() {
    let (file, server) = serve("strangers");
    let port = Endpoint::read(&file).unwrap().port;
    for greeting in [
        "wrong\n".to_string(),
        "\n".into(),
        "GET / HTTP/1.1\r\n\r\n".into(),
        "x".repeat(5000),
    ] {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.write_all(greeting.as_bytes()).unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        assert!(answer.is_empty());
    }
    let token = Endpoint::read(&file).unwrap().token;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .write_all(format!("{token}\nnot json\n[1]\n{{\"do\":\"quit\"}}\n").as_bytes())
        .unwrap();
    let mut answers = String::new();
    let _ = stream.read_to_string(&mut answers);
    assert!(answers.contains("agent.not_json") && answers.contains("agent.arguments"));
    server.join().unwrap();
}

#[test]
fn a_live_project_runs_pauses_and_resumes_when_the_client_leaves() {
    let file = endpoint("live");
    let mut live = setup("live");
    live.running = true;
    let mut agent = Agent::start_at(live, &file).unwrap();
    let mut game = Game::new();
    let input = Steer { x: 1.0, fail: false };
    let second = Duration::from_millis(50);
    assert_eq!(agent.frame(&mut game, &input, second), Flow::Continue);
    let (steps, place) = (agent.step(), game.player_x());
    assert!((2..=3).contains(&steps) && place == steps as f32);

    let client = thread::spawn(move || {
        let mut client = Client::connect(&file).unwrap();
        client.request(&json!({"do": "time", "action": "pause"})).unwrap();
        client
    });
    let begun = Instant::now();
    while !client.is_finished() && begun.elapsed() < Duration::from_secs(10) {
        agent.frame(&mut game, &input, Duration::ZERO);
        thread::sleep(Duration::from_millis(1));
    }
    let client = client.join().unwrap();
    let paused = agent.step();
    agent.frame(&mut game, &input, second);
    assert_eq!(agent.step(), paused);
    drop(client);
    let begun = Instant::now();
    while agent.step() == paused && begun.elapsed() < Duration::from_secs(10) {
        agent.frame(&mut game, &input, second);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(agent.step() > paused);
}
