# README pictures

`shots.tsv` holds the camera of every picture in the main README, so each can be taken again from the same place.

| Column | Meaning |
|---|---|
| `name` | File name, `<name>.jpg` |
| `preset`, `time` | Time of day in ThrustVillage, as number and word |
| `x`, `z` | Camera position in metres |
| `height` | Eye height in metres above the ground or the sea |
| `target_x`, `target_z` | Point the camera looks at. It sets the yaw |
| `pitch` | Up and down angle in radians, positive is up |
| `mode` | `plain` is Ultra quality with the built-in renderer. `neural` adds DLSS at native resolution and the neural pass at full scale, and needs the NVIDIA libraries |
| `yaw_degrees`, `pitch_degrees` | The same rotation in degrees, for reading only. Yaw 0 looks along +x, 90 along +z |
| `fov` | Vertical field of view in degrees. Empty means 57.3 |
| `weather` | Settings such as `snow=1`, separated by colons. Empty means dry summer weather |

The clock is fixed. Pictures are rendered at 1920x1080 and stored at 1600x900.

In the ThrustVillage folder, `bash tools/readme-shots.sh` takes all of them again and `bash tools/readme-shots.sh hero,harbor` only some. Set `OUT` to a folder to compare before replacing.

Pictures saved by ThrustVillage hold their camera, weather, time and settings as PNG text. `cargo run --release -- --shots <folder> --from <picture.png>` takes the same picture again. A new picture needs a row in `shots.tsv` and a place in the main README.

`faces.jpg` and `vr-lab.jpg` are collages from the ThrustFace and ThrustVrLab projects, stored 2000 pixels wide. They have no row in `shots.tsv`. `faces.jpg` shows licensed head scans: keep their credits in the main README, and never add the scans themselves to this repository.
