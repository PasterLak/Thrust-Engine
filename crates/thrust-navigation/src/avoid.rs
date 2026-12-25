use thrust_core::math::Vec2;

pub(crate) const MOST_LINES: usize = 10;
const EPSILON: f32 = 1e-5;

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Line {
    pub point: Vec2,
    pub along: Vec2,
}

pub(crate) struct Meeting {
    pub way: Vec2,
    pub closing: Vec2,
    pub room: f32,
    pub share: f32,
}

impl Meeting {
    pub fn line(&self, velocity: Vec2, horizon: f32, delta: f32) -> Line {
        let Self {
            way,
            closing,
            room,
            share,
        } = *self;
        let away = way.length_squared();
        let meets = away > room * room;
        let time = if meets { horizon } else { delta };
        let inside = closing - way / time;
        let speed = inside.length_squared();
        let ahead = inside.dot(way);
        let (along, change) = if !meets || (ahead < 0.0 && ahead * ahead > room * room * speed) {
            let length = speed.sqrt();
            let unit = if length > EPSILON {
                inside / length
            } else {
                -way.normalize_or(Vec2::X)
            };
            (Vec2::new(unit.y, -unit.x), unit * (room / time - length))
        } else {
            let leg = (away - room * room).sqrt();
            let along = if way.perp_dot(inside) > 0.0 {
                Vec2::new(way.x * leg - way.y * room, way.x * room + way.y * leg) / away
            } else {
                -Vec2::new(way.x * leg + way.y * room, way.y * leg - way.x * room) / away
            };
            (along, along * closing.dot(along) - closing)
        };
        Line {
            point: velocity + change * share,
            along,
        }
    }
}

fn along_line(lines: &[Line], index: usize, most: f32, wish: Vec2, direction: bool) -> Option<Vec2> {
    let line = lines[index];
    let middle = line.point.dot(line.along);
    let space = middle * middle + most * most - line.point.length_squared();
    if space < 0.0 {
        return None;
    }
    let (mut low, mut high) = (-middle - space.sqrt(), -middle + space.sqrt());
    for other in &lines[..index] {
        let turn = line.along.perp_dot(other.along);
        let gap = other.along.perp_dot(line.point - other.point);
        if turn.abs() <= EPSILON {
            if gap < 0.0 {
                return None;
            }
            continue;
        }
        let at = gap / turn;
        if turn >= 0.0 {
            high = high.min(at);
        } else {
            low = low.max(at);
        }
        if low > high {
            return None;
        }
    }
    let at = if direction {
        if wish.dot(line.along) > 0.0 { high } else { low }
    } else {
        line.along.dot(wish - line.point).clamp(low, high)
    };
    Some(line.point + line.along * at)
}

fn within(lines: &[Line], most: f32, wish: Vec2, direction: bool) -> Result<Vec2, (usize, Vec2)> {
    let mut result = if direction {
        wish * most
    } else {
        wish.clamp_length_max(most)
    };
    for (index, line) in lines.iter().enumerate() {
        if line.along.perp_dot(line.point - result) > 0.0 {
            result = along_line(lines, index, most, wish, direction).ok_or((index, result))?;
        }
    }
    Ok(result)
}

pub(crate) fn solve(lines: &[Line], most: f32, wish: Vec2) -> Vec2 {
    let (failed, mut result) = match within(lines, most, wish, false) {
        Ok(result) => return result,
        Err(failed) => failed,
    };
    let mut distance = 0.0;
    for (index, line) in lines.iter().enumerate().skip(failed) {
        if line.along.perp_dot(line.point - result) <= distance {
            continue;
        }
        let mut shared = [Line::default(); MOST_LINES];
        let mut count = 0;
        for other in &lines[..index] {
            let turn = line.along.perp_dot(other.along);
            let point = if turn.abs() <= EPSILON {
                if line.along.dot(other.along) > 0.0 {
                    continue;
                }
                (line.point + other.point) * 0.5
            } else {
                line.point + line.along * (other.along.perp_dot(line.point - other.point) / turn)
            };
            let along = (other.along - line.along).normalize_or_zero();
            shared[count] = Line { point, along };
            count += 1;
        }
        let up = Vec2::new(-line.along.y, line.along.x);
        if let Ok(better) = within(&shared[..count], most, up, true) {
            result = better;
        }
        distance = line.along.perp_dot(line.point - result);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use thrust_core::Random;
    use thrust_core::math::vec2;

    #[test]
    fn two_walkers_pass_without_touching() {
        let mut places = [vec2(-4.0, 0.0), vec2(4.0, 0.01)];
        let mut speeds = [vec2(1.4, 0.0), vec2(-1.4, 0.0)];
        for _ in 0..400 {
            let next = [0, 1].map(|me| {
                let meeting = Meeting {
                    way: places[1 - me] - places[me],
                    closing: speeds[me] - speeds[1 - me],
                    room: 0.6,
                    share: 0.5,
                };
                solve(
                    &[meeting.line(speeds[me], 1.5, 0.02)],
                    1.4,
                    [vec2(1.4, 0.0), vec2(-1.4, 0.0)][me],
                )
            });
            speeds = next;
            places = [0, 1].map(|me| places[me] + speeds[me] * 0.02);
            assert!(places[0].distance(places[1]) > 0.595);
        }
        assert!(places[0].x > 3.0 && places[1].x < -3.0);
    }

    #[test]
    fn a_solution_is_the_nearest_allowed_speed() {
        let mut random = Random::new(4);
        for _ in 0..300 {
            let lines: Vec<Line> = (0..5)
                .map(|_| {
                    let out = Vec2::from_angle(random.range(0.0, std::f32::consts::TAU));
                    Line {
                        point: out * random.range(0.1, 1.0),
                        along: vec2(-out.y, out.x),
                    }
                })
                .collect();
            let wish = vec2(random.range(-1.0, 1.0), random.range(-1.0, 1.0));
            let result = solve(&lines, 1.0, wish);
            let free = |spot: Vec2| {
                lines
                    .iter()
                    .all(|line| line.along.perp_dot(line.point - spot) <= 1e-3)
            };
            assert!(free(result) && result.length() < 1.001);
            for _ in 0..200 {
                let other = vec2(random.range(-1.0, 1.0), random.range(-1.0, 1.0));
                let better = other.distance(wish) < result.distance(wish) - 2e-3;
                assert!(other.length() > 1.0 || !free(other) || !better);
            }
        }
    }
}
