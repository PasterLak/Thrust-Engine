struct Speck {
    vec4 birth;
    vec4 thrown;
    vec4 lit;
    vec4 sort;
};

struct Flight {
    vec3 place;
    vec3 speed;
    bool resting;
    bool gone;
};

struct Spot {
    vec3 world;
    vec3 glowing;
    vec3 lighted;
    vec2 corner;
    float opacity;
    int form;
    bool shown;
};

Flight flightAt(Speck speck, Kind kind, float age) {
    float drag = kind.air.x;
    float pull = kind.motion.z;
    float impact = kind.motion.w;
    float landing = speck.sort.z;
    vec3 last = swarm.clock.xyz * kind.air.y - vec3(0.0, pull / drag, 0.0);
    float time = clamp(age, 0.0, landing);
    float slowed = exp(-drag * time);
    vec3 back = swarm.moved[int(speck.sort.w)].xyz;
    Flight flight;
    flight.place = speck.birth.xyz - back + last * time + (speck.thrown.xyz - last) * ((1.0 - slowed) / drag);
    flight.speed = last + (speck.thrown.xyz - last) * slowed;
    flight.resting = false;
    flight.gone = false;
    if (age > landing) {
        flight.gone = impact < 0.0;
        flight.resting = true;
        flight.place.y = speck.lit.w - back.y + 0.004;
        time = age - landing;
        for (int i = 0; i < 4 && flight.resting; i++) {
            flight.speed = vec3(flight.speed.x * 0.7, -flight.speed.y, flight.speed.z * 0.7) * max(impact, 0.0);
            if (length(flight.speed) < 0.25) break;
            float whole = 2.0 * flight.speed.y / max(pull, 0.001);
            float passed = min(time, whole);
            flight.place += flight.speed * passed - vec3(0.0, 0.5 * pull * passed * passed, 0.0);
            flight.speed.y -= pull * passed;
            flight.resting = time >= whole;
            time -= whole;
        }
        if (flight.resting) flight.speed = vec3(0.0);
    }
    return flight;
}

Spot colored(Speck speck, Kind kind, float share, float strength) {
    vec3 tint = mix(kind.color.rgb, kind.last.rgb, share);
    Spot spot;
    spot.world = vec3(0.0);
    spot.corner = vec2(0.0);
    spot.glowing = tint * (kind.motion.x * strength);
    spot.lighted = tint * speck.lit.rgb;
    spot.opacity = kind.motion.y * strength;
    spot.form = int(kind.shape.w);
    spot.shown = true;
    return spot;
}

Spot speckSpot(Speck speck, int number, bool casting) {
    Kind kind = swarm.kinds[int(speck.sort.x)];
    float age = swarm.clock.w - speck.birth.w;
    float life = speck.thrown.w;
    Flight flight = flightAt(speck, kind, clamp(age, 0.0, life));
    float seed = speck.sort.y;
    vec3 forward = frame.forward;
    vec3 right = frame.right;
    vec3 up = frame.up;
    vec3 away = flight.place - frame.eye;
    float ahead = dot(away, forward);
    if (casting) {
        forward = -frame.light;
        right = normalize(cross(forward, abs(forward.y) < 0.9 ? vec3(0.0, 1.0, 0.0) : vec3(1.0, 0.0, 0.0)));
        up = cross(right, forward);
        away = forward;
        ahead = 1000.0;
    }
    float share = clamp(age / life, 0.0, 1.0);
    float radius = mix(kind.color.w, kind.last.w, share) * (0.35 + 0.3 * seed);
    float wide = casting ? radius : max(radius, ahead * frame.tanY / frame.size.y * 1.2);
    float cover = radius / max(wide, 1e-6);
    vec3 view = away / max(length(away), 1e-4);
    vec3 along = vec3(0.0);
    float tail = 0.0;
    if (kind.shape.x > 0.0) {
        vec3 swept = flight.speed * kind.shape.x;
        swept -= view * dot(swept, view);
        tail = length(swept) * 0.5;
        if (tail > 1e-5) along = swept / (tail * 2.0);
    }
    float turning = flight.resting ? 0.0 : age * kind.shape.y;
    vec3 side;
    if (tail > 1e-5) {
        side = normalize(cross(along, view));
    } else {
        float turn = seed * 6.2831853 + turning * (seed - 0.5) * 2.0;
        along = up * cos(turn) + right * sin(turn);
        side = right * cos(turn) - up * sin(turn);
        cover *= cover;
    }
    float near = clamp((ahead - 0.08) / (wide * 2.0 + 0.02), 0.0, 1.0);
    Spot spot = colored(speck, kind, share, cover * clamp((1.0 - share) / kind.shape.z, 0.0, 1.0) * near);
    if (spot.form == 2) side *= 0.55 + 0.45 * abs(sin(seed * 40.0 + turning));
    spot.shown = age >= 0.0 && age < life && !flight.gone && ahead > 0.08 && (!casting || spot.opacity > 0.0);
    spot.corner = vec2(float(number & 1), float(number >> 1)) * 2.0 - 1.0;
    spot.world = flight.place - along * tail + side * (spot.corner.x * wide) + along * (spot.corner.y * (tail + wide));
    return spot;
}

Spot trailSpot(Speck speck, int number) {
    Kind kind = swarm.kinds[int(speck.sort.x)];
    float age = swarm.clock.w - speck.birth.w;
    float life = speck.thrown.w;
    float lasting = kind.air.z;
    float along = float(number >> 1) / 6.0;
    float then = max(age - lasting * along, 0.0);
    float gap = lasting / 24.0;
    vec3 place = flightAt(speck, kind, then).place;
    vec3 heading = flightAt(speck, kind, then + gap).place - flightAt(speck, kind, max(then - gap, 0.0)).place;
    vec3 away = place - frame.eye;
    float ahead = dot(away, frame.forward);
    vec3 side = cross(heading, away);
    side = dot(side, side) < 1e-14 ? vec3(frame.right) : normalize(side);
    float share = clamp(age / life, 0.0, 1.0);
    float radius = mix(kind.color.w, kind.last.w, share) * (0.35 + 0.3 * speck.sort.y) * (1.0 - 0.6 * along);
    float wide = max(radius, ahead * frame.tanY / frame.size.y * 1.2);
    float strength = clamp((1.0 - share) / kind.shape.z, 0.0, 1.0) * radius / max(wide, 1e-6);
    Spot spot = colored(speck, kind, share, strength * clamp((ahead - 0.08) * 4.0, 0.0, 1.0));
    spot.form = 3;
    spot.shown = lasting > 0.0 && age > 0.0 && age < life && !flightAt(speck, kind, age).gone;
    spot.corner = vec2(float(number & 1) * 2.0 - 1.0, along);
    spot.world = place + side * (spot.corner.x * wide);
    return spot;
}
