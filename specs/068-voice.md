# 068 Voice

## Goal
Players talk to each other in the world of the game, clearly through lost and late packets, with little traffic.

## Interface
Feature `voice` of `thrust-audio`, quick messages in `thrust-net`.
- `Microphone::start(name, desc)` listens on a thread of its own, `names` lists the devices. `next_packet` gives packets of up to 320 bytes to send. `set_gate` chooses: `Voice` opens when somebody speaks, `Open` and `Closed` make push to talk. `is_talking` is for a sign on the screen. Nothing is recorded before `start`, and dropping it stops the device.
- `speech()` returns a `Mouth` and a `Speech` per other player. `mouth.accept(&packet)` takes what arrives in any order. `Speech` is a `Stream`, so `Space::stream` places it in the world with distance, walls and rooms, and `Sound::group` gives voices a volume of their own. `loudness` drives a mouth.
- `Talker` is the part behind the microphone, for tests and own sources.
- `Guest::murmur` and `Host::murmur` send up to 1024 bytes at once without repeats, `murmur` of `Authority` and `Forecast` receives them. The host decides who hears whom, for example by distance, and puts the number of the player in front.

## How it works
- Packets hold 20 ms. The voice gate follows the quietest sound of the room, opens after 40 ms of louder sound, sends the 40 ms before as well and closes after 0.4 s.
- Rumble below 80 Hz is cut, a slow gain brings everybody to the same loudness.
- Opus (`opus-pure`, D113) with 24 kbit/s and a copy of the packet before for lines with losses.
- The receiver waits 60 ms, longer when packets come late, up to 200 ms, and shortens the wait after 10 s without trouble and in pauses. A missing packet comes from the copy in the next one, or is guessed for up to 100 ms.

## Limits
- No echo cancelling: players without headphones send what their speakers play. No noise removal except the gate, so a keyboard is heard while somebody speaks.
- Browsers can hear others but have no microphone yet. Macs and phones ask the player, the game needs an entry for the microphone in its manifest.
- `Peers` for duels has no murmurs.
- The codec takes about four small pieces of memory for each lost packet, on the thread of the sound. Without losses it takes none.

## Cost
A packet of 20 ms takes 107 µs to encode on the voice thread and 9 µs to decode per speaker, 2.5 kB/s while speaking, on a 12th Gen Intel(R) Core(TM) i7-12700K beside other programs.

## Acceptance
Headless tests with a synthetic speaker: speech is heard within 160 ms over a line of 50 ms, silence sends nothing, a steady fan does not open the gate. At 10 % loss and 60 ms jitter under 3 % of the spoken time is silent, at 30 % loss and 150 ms under 12 %. Random packets do no harm. `cargo run --release -p thrust-audio --features voice --example voice -- 20` plays the own voice back through a bad line.
