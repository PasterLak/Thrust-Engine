use std::path::Path;
use std::thread;

const PLACE: &str = "/sys/devices/system/cpu";
const SPEEDS: [&str; 2] = ["cpu_capacity", "cpufreq/cpuinfo_max_freq"];

pub fn fast_cores() -> usize {
    let usable = thread::available_parallelism().map_or(1, usize::from);
    let speeds = SPEEDS.map(|name| read(Path::new(PLACE), usable, name));
    let fast = speeds.iter().flatten().map(|speeds| count_fast(speeds)).next();
    fast.unwrap_or(usable).clamp(1, usable)
}

fn read(place: &Path, cores: usize, name: &str) -> Option<Vec<u32>> {
    let speed = |core| {
        let text = std::fs::read_to_string(place.join(format!("cpu{core}")).join(name)).ok()?;
        text.trim().parse().ok()
    };
    (0..cores).map(speed).collect()
}

fn count_fast(speeds: &[u32]) -> usize {
    let best = speeds.iter().copied().max().unwrap_or(0);
    speeds.iter().filter(|speed| **speed >= best.div_ceil(2)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_cores_are_left_out_and_equal_ones_all_count() {
        assert_eq!(count_fast(&[325, 325, 325, 325, 830, 830, 830, 1024]), 4);
        assert_eq!(count_fast(&[1024; 8]), 8);
        assert!((1..=thread::available_parallelism().unwrap().get()).contains(&fast_cores()));
    }

    #[test]
    fn a_missing_core_makes_the_list_unknown() {
        let root = std::env::temp_dir().join(format!("thrust-cores-{}", std::process::id()));
        std::fs::create_dir_all(root.join("cpu0")).unwrap();
        std::fs::write(root.join("cpu0/cpu_capacity"), "512\n").unwrap();
        assert_eq!(read(&root, 1, "cpu_capacity"), Some(vec![512]));
        assert_eq!(read(&root, 2, "cpu_capacity"), None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
