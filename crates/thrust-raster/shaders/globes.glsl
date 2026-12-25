const float SUNLIGHT = 8.9127;

BLOCK(Globes) {
    vec4 ways[16];
    vec4 sizes[16];
    vec4 grounds[16];
    vec4 seconds[16];
    vec4 glows[16];
    vec4 airs[16];
    vec4 turns[16];
    vec4 suns[16];
    vec4 rings[16];
} NAMED(globes);

vec3 turnBack(vec4 turn, vec3 value) {
    vec3 across = cross(turn.xyz, value);
    return value - 2.0 * turn.w * across + 2.0 * cross(turn.xyz, across);
}

vec3 turnAxis(vec4 turn) {
    vec3 up = vec3(0.0, 1.0, 0.0);
    vec3 across = cross(turn.xyz, up);
    return up + 2.0 * turn.w * across + 2.0 * cross(turn.xyz, across);
}

float solidNoise(vec3 p) {
    float cell = floor(p.z);
    float part = p.z - cell;
    vec2 step = vec2(37.0, 17.0);
    return mix(valueNoise(p.xy + cell * step), valueNoise(p.xy + (cell + 1.0) * step), part * part * (3.0 - 2.0 * part));
}

float roughNoise(vec3 p, float fine) {
    float sum = 0.0;
    float share = 0.5;
    for (int i = 0; i < 6; i++) {
        sum += mix(0.5, solidNoise(p), 1.0 - ramp(0.25, 0.7, fine)) * share;
        p = p.yzx * 2.03 + 11.3;
        fine *= 2.03;
        share *= 0.5;
    }
    return sum * 1.016;
}

float cloudShare(int i, vec3 local, float rough, float fine) {
    float clouds = globes.sizes[i].w;
    float cap = ramp(0.86, 0.95, abs(local.y - 9.0) + (rough - 0.5) * 0.2);
    float body = roughNoise(local * vec3(3.0, 5.0, 3.0) + 4.0 * rough, fine * 5.0);
    return max(cap, ramp(0.62 - clouds * 0.25, 0.78 - clouds * 0.2, body));
}

vec3 groundColor(int i, vec3 normal, float fine) {
    vec3 local = turnBack(globes.turns[i], normal) + 9.0;
    float bands = globes.sizes[i].z;
    float rough = roughNoise(local * 2.2, fine * 2.2);
    float share = ramp(0.47, 0.55, rough);
    if (bands > 0.0) {
        float bent = (local.y - 9.0) * bands + (rough - 0.5) * 0.7;
        float wave = 0.5 + 0.32 * sin(bent * 2.0) + 0.18 * sin(bent * 5.3 + 1.0);
        share = mix(0.5, wave, 1.0 - ramp(0.2, 0.8, fine * bands));
    }
    vec3 color = mix(globes.grounds[i].rgb, globes.seconds[i].rgb, share) * (0.8 + 0.4 * roughNoise(local * 7.0, fine * 7.0));
    if (globes.sizes[i].w > 0.0) color = mix(color, vec3(0.75), cloudShare(i, local, rough, fine));
    return color;
}

float ringCover(int i, float reach, float fine) {
    float inner = globes.glows[i].w;
    float outer = globes.airs[i].w;
    float part = (reach - inner) / max(outer - inner, 1e-4);
    float edge = fine / max(outer - inner, 1e-4) + 0.004;
    float inside = ramp(0.0, edge, part) * (1.0 - ramp(1.0 - edge, 1.0, part));
    float gap = 1.0 - 0.9 * ramp(0.025, 0.012, abs(part - 0.68));
    return globes.seconds[i].w * inside * gap * (0.45 + 0.55 * valueNoise(vec2(part * 38.0, 3.0)));
}

float eclipse(int i, vec3 place) {
    float light = 1.0;
    vec3 sun = globes.suns[i].xyz;
    for (int j = 0; j < int(frame.space.x); j++) {
        if (j == i || globes.glows[j].x > 0.0) continue;
        vec3 way = globes.ways[j].xyz * (globes.ways[j].w * globes.sizes[j].y) - place;
        float ahead = dot(way, sun);
        if (ahead <= 0.0) continue;
        float radius = globes.sizes[j].y;
        float blur = max(ahead * globes.suns[i].w, radius * 1e-3);
        float cover = saturate((radius + blur - length(cross(way, sun))) / (2.0 * min(blur, radius)));
        light *= 1.0 - cover * min(1.0, radius * radius / (blur * blur));
    }
    return light;
}

vec4 ringColor(int i, vec3 direction, float fine, out float away) {
    away = 1e30;
    if (globes.seconds[i].w <= 0.0) return vec4(0.0);
    vec3 axis = turnAxis(globes.turns[i]);
    vec3 middle = globes.ways[i].xyz * globes.ways[i].w;
    float slope = dot(direction, axis);
    float meet = dot(middle, axis) / (abs(slope) < 1e-6 ? 1e-6 : slope);
    if (meet <= 0.0) return vec4(0.0);
    vec3 place = direction * meet - middle;
    float cover = ringCover(i, length(place), fine);
    if (cover <= 0.0) return vec4(0.0);
    away = meet;
    vec3 sun = globes.suns[i].xyz;
    float light = dot(place, sun) < 0.0 ? ramp(0.985, 1.015, length(cross(place, sun))) : 1.0;
    return vec4(globes.rings[i].rgb * (SUNLIGHT * 0.6 * light), 1.0) * cover;
}

vec4 globeColor(int i, vec3 direction, float angle) {
    vec4 way = globes.ways[i];
    vec3 sun = globes.suns[i].xyz;
    vec3 glow = globes.glows[i].rgb;
    float ahead = dot(direction, way.xyz);
    float aside = length(cross(direction, way.xyz));
    float fine = way.w * angle;
    if (fine > 0.8) {
        float cover = saturate(1.4 - aside * way.w / fine) * min(1.0 / (fine * fine), 1.0);
        float phase = 0.5 - 0.5 * dot(sun, way.xyz);
        vec3 ground = mix(globes.grounds[i].rgb, globes.seconds[i].rgb, 0.5) * (SUNLIGHT * 0.7 * phase * phase);
        return ahead > 0.0 ? vec4(ground + glow, 1.0) * cover : vec4(0.0);
    }
    float ringAway;
    vec4 ring = ringColor(i, direction, fine, ringAway);
    vec4 body = vec4(0.0);
    float height = globes.sizes[i].x;
    float over = height * aside - ahead * ahead / (1.0 + aside);
    float reach = way.w * aside;
    float depth = globes.grounds[i].w;
    float away = 1e30;
    float air = height < 0.05 ? 1.0 - frame.space.y : 1.0;
    float cover = ahead > 0.0 ? saturate(0.5 - over / fine) : 0.0;
    if (ahead > 0.0) {
        if (cover > 0.0) {
            away = height * (2.0 + height) / (way.w * ahead + sqrt(max(-over * (1.0 + reach), 0.0)));
            vec3 normal = normalize(direction * away - way.xyz * way.w);
            float facing = saturate(-dot(normal, direction));
            float slope = dot(normal, sun);
            if (glow.x > 0.0) {
                body = vec4(glow * (0.35 + 0.65 * sqrt(facing)), 1.0);
            } else {
                float light = ramp(-0.01, 0.02, slope) * max(slope, 0.0);
                if (light > 0.0) {
                    light *= eclipse(i, direction * (away * globes.sizes[i].y));
                    vec3 axis = turnAxis(globes.turns[i]);
                    float meet = -dot(normal, axis) / (abs(dot(sun, axis)) < 1e-4 ? 1e-4 : dot(sun, axis));
                    if (globes.seconds[i].w > 0.0 && meet > 0.0) light *= 1.0 - ringCover(i, length(normal + sun * meet), 0.01);
                }
                vec3 color = groundColor(i, normal, fine * away / way.w / max(facing, 0.15)) * light;
                if (depth > 0.0) {
                    float haze = (1.0 - exp(-0.075 / (facing + 0.05))) * ramp(-0.2, 0.35, slope) * air;
                    color = mix(color, globes.airs[i].rgb, haze);
                }
                body = vec4(color * SUNLIGHT, 1.0);
            }
            body *= cover;
        }
        if (glow.x > 0.0) body.rgb += glow * (0.02 * (1.0 - cover) * exp(-max(over, 0.0) * 3.0) + 0.004 * (1.0 - cover) / (1.0 + over * over));
    }
    if (depth > 0.0 && cover < 1.0) {
        float along = way.w * ahead / sqrt(2.0 * depth);
        float part = ahead > 0.0 ? 0.5 + 0.5 * along / sqrt(along * along + 0.5) : 0.5 / (1.0 - along * 1.5);
        vec3 nearest = normalize(direction * max(way.w * ahead, 0.0) - way.xyz * way.w);
        float column = 1.0 - exp(-2.2 * part * exp(-max(ahead > 0.0 ? over : height, 0.0) / depth));
        float light = ramp(-0.3, 0.3, dot(nearest, sun)) * column * air * (1.0 - cover);
        body.rgb += globes.airs[i].rgb * (SUNLIGHT * light);
        body.a += (1.0 - body.a) * column * 0.6 * air;
    }
    return ringAway < away ? ring + body * (1.0 - ring.a) : body + ring * (1.0 - body.a);
}

vec4 globesAlong(vec3 direction) {
    float angle = 2.0 * frame.tanY / frame.size.y;
    vec4 sum = vec4(0.0);
    for (int i = 0; i < int(frame.space.x) && sum.a < 0.999; i++) sum += globeColor(i, direction, angle) * (1.0 - sum.a);
    float nearest = globes.sizes[0].x * globes.sizes[0].y;
    float path = direction.y < 0.0 ? max(nearest, 2.0) / max(-direction.y, 1e-4) : 1e9;
    vec3 passed = exp(-min(path, 9000.0 / (abs(direction.y) + 0.03)) * frame.space.y * vec3(1.0e-5, 1.8e-5, 3.8e-5));
    float level = saturate(direction.y * 60.0 + 0.5);
    vec3 bent = normalize(vec3(direction.x, max(direction.y, 0.03), direction.z));
    vec3 between = skyRadiance(bent, 2.0) * (1.0 - passed) * (1.0 - level) * sum.a;
    return vec4(sum.rgb * passed + between, sum.a * (1.0 - level * frame.space.y));
}
