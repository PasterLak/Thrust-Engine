const float AIR_SCALE = 8000.0;

vec2 rippled(vec2 place) {
    float middle = valueNoise(place);
    return vec2(valueNoise(place + vec2(0.35, 0.0)) - middle, valueNoise(place + vec2(0.0, 0.35)) - middle);
}

const int SWELLS = 12;

vec2 swell(vec2 place, float time, float away) {
    vec2 bent = place + (vec2(valueNoise(place * 0.043), valueNoise(place * 0.043 + 71.0)) - 0.5) * 9.0;
    vec2 found = vec2(0.0);
    float wide = 23.0;
    for (int index = 0; index < SWELLS; ++index) {
        float angle = 0.6 + sin(float(index) * 2.4) * 1.15;
        vec2 way = vec2(cos(angle), sin(angle));
        float rate = 6.2831853 / wide;
        float phase = dot(way, bent) * rate - sqrt(9.81 * rate) * time + float(index) * 1.9;
        float kept = 1.0 - ramp(0.15, 0.5, away * 0.004 / wide);
        found += way * (cos(phase) * exp(sin(phase) - 1.0) * 0.0765 * kept);
        wide *= 0.69;
    }
    return found;
}

vec4 shadeGround(vec3 place, vec3 facing, vec4 look) {
    int i = int(frame.space.w);
    float air = frame.space.y;
    vec3 toEye = frame.eye - place;
    float away = length(toEye);
    seenAway = away;
    vec3 view = toEye / away;
    float radius = globes.sizes[i].y;
    vec3 fromMiddle = -toEye - globes.ways[i].xyz * (globes.ways[i].w * radius);
    vec3 up = normalize(fromMiddle);
    float low = max(length(fromMiddle) - radius, 0.0);
    float high = globes.sizes[i].x * radius;
    vec3 sun = globes.suns[i].xyz;
    float day = ramp(-0.01, 0.02, dot(up, sun));
    float water = ramp(0.35, 0.65, look.a);

    vec2 spot = place.xz + frame.anchor.xz;
    float near = 1.0 - ramp(60.0, 500.0, away);
    float middle = 1.0 - ramp(900.0, 6000.0, away);
    vec3 normal = normalize(facing);
    vec3 albedo = look.rgb;
    vec2 bumps = vec2(0.0);
    float mottled = 1.0;
    if (middle > 0.0) {
        mottled += (valueNoise(spot * 0.09) + valueNoise(spot * 0.021) - 1.0) * 0.45 * middle;
        bumps += (rippled(spot * 0.23) * 0.4 + rippled(spot * 0.05) * 0.5) * middle;
    }
    if (near > 0.0) {
        mottled += (valueNoise(spot * 1.7) - 0.5) * 0.5 * near + (valueNoise(spot * 9.0) - 0.5) * 0.4 * near * near;
        bumps += (rippled(spot * 2.1) * 0.5 + rippled(spot * 8.0) * 0.4) * near;
    }
    albedo *= mix(mottled, 1.0, water);
    if (water > 0.0) bumps = mix(bumps, swell(spot, frame.time, away), water);
    normal = normalize(mix(normal, up, water) - vec3(bumps.x, 0.0, bumps.y));

    float veil = 0.0;
    if (air < 1.0 && globes.sizes[i].w > 0.0) {
        vec3 around = turnBack(globes.turns[i], up) + 9.0;
        float fine = 2.0 * frame.tanY / frame.size.y * away / radius;
        veil = cloudShare(i, around, roughNoise(around * 2.2, fine * 2.2), fine) * (1.0 - air);
    }
    float cover = frame.snow * ramp(0.35, 0.7, normal.y) * (1.0 - water) * air;
    albedo = mix(albedo, vec3(0.8, 0.83, 0.87), cover);

    float depth = dot(-toEye, frame.forward);
    vec3 direct = mix(vec3(SUNLIGHT), frame.lightColor, air) * day * sunVisibility(place, facing, depth);
    float open = 0.55 + 0.45 * dot(normal, up);
    vec3 indirect = skyLight(normal) * open;
    if (globes.grounds[i].w > 0.0) indirect += globes.airs[i].rgb * (SUNLIGHT * 0.06 * (1.0 - air) * ramp(-0.1, 0.3, dot(up, sun)));
    if (away < 150.0) indirect += lampLight(place, normal, depth, false);
    vec3 color = albedo * (direct * saturate(dot(normal, sun)) + indirect);
    if (water > 0.0) {
        vec3 bent = reflect(-view, normal);
        bent = normalize(vec3(bent.x, max(bent.y, 0.02), bent.z));
        float fresnel = 0.02 + 0.98 * pow(1.0 - saturate(dot(normal, view)), 5.0);
        vec3 shine = skyRadiance(bent, 1.0) * min(fresnel, 0.6) + keySpecular(normal, view, sun, vec3(0.02), 0.28) * direct;
        color = mix(color, color + shine, water);
    }
    color = mix(color, vec3(0.75) * SUNLIGHT * day * saturate(dot(up, sun)), veil);

    if (globes.grounds[i].w > 0.0) {
        float rise = max(abs(high - low), 1.0);
        float mean = AIR_SCALE * abs(exp(-low / AIR_SCALE) - exp(-high / AIR_SCALE)) / rise;
        float path = min(away, mix(rise / max(dot(view, up), 0.06), away, air)) * mean;
        if (rise < 2.0) path = away * exp(-low / AIR_SCALE);
        vec3 deep = path * vec3(6.0e-6, 1.1e-5, 2.1e-5);
        deep += min(path, away) * (frame.mist * 0.00012 + frame.rain * 0.003 + frame.snowfall * 0.003) * air;
        vec3 passed = exp(-deep);
        vec3 level = normalize(vec3(-view.x, max(-view.y, 0.03) + 0.05, -view.z));
        vec3 thrown = skyRadiance(level, 3.0) + mix(globes.airs[i].rgb, vec3(0.5), 0.35) * (SUNLIGHT * 0.33 * (1.0 - air) * ramp(-0.2, 0.35, dot(up, sun)));
        color = color * passed + thrown * (1.0 - passed);
    }
    return finish(color, 1.0);
}
