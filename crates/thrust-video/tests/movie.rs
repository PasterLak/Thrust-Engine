use thrust_core::Result;
use thrust_video::{Movie, MovieDesc, Reel};

const FRAMES: usize = 90;

fn movie(looped: bool) -> Result<Movie> {
    let reel = Reel::new(&include_bytes!("count.ivf")[..])?;
    assert_eq!((reel.frames(), reel.rate()), (FRAMES, 30.0));
    Movie::new(reel, &MovieDesc { threads: 2, looped })
}

fn number(movie: &Movie) -> usize {
    let pixels = movie.pixels().unwrap_or(&[0; 128 * 64]);
    (0..7).fold(0, |number, bit| {
        let light = pixels[32 * 128 + bit * 16 + 8] & 255;
        number | usize::from(light > 128) << bit
    })
}

#[test]
fn every_moment_shows_its_own_picture() -> Result<()> {
    let mut movie = movie(false)?;
    for step in 0..170 {
        let seconds = f64::from(step) / 60.0;
        let new = movie.wait(seconds)?;
        assert_eq!(new, step % 2 == 0);
        assert_eq!(number(&movie), step as usize / 2);
        assert_eq!(movie.frame(), Some(step as usize / 2));
    }
    movie.wait(100.0)?;
    assert!(number(&movie) == FRAMES - 1 && movie.ended(100.0) && !movie.ended(2.9));
    Ok(())
}

#[test]
fn it_jumps_back_and_forth() -> Result<()> {
    let mut movie = movie(false)?;
    for frame in [70, 3, 4, 88, 0, 45, 44, 89, 1] {
        movie.wait(frame as f64 / 30.0)?;
        assert_eq!(number(&movie), frame);
    }
    Ok(())
}

#[test]
fn a_loop_goes_on_without_a_gap() -> Result<()> {
    let mut movie = movie(true)?;
    for frame in 80..200 {
        assert!(movie.wait(frame as f64 / 30.0)?);
        assert_eq!(number(&movie), frame % FRAMES);
    }
    Ok(())
}

#[test]
fn show_never_runs_ahead_and_catches_up() -> Result<()> {
    let mut movie = movie(false)?;
    let start = std::time::Instant::now();
    let (mut seen, mut last) = (0, 0);
    while start.elapsed().as_secs_f64() < 1.0 {
        let seconds = start.elapsed().as_secs_f64();
        if movie.show(seconds)? {
            let frame = number(&movie);
            assert!(frame >= last && frame <= (seconds * 30.0 + 1e-3) as usize);
            (seen, last) = (seen + 1, frame);
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    assert!(last >= 27 && seen >= 20, "{seen} pictures, the last is {last}");
    Ok(())
}
