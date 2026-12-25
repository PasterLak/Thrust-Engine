#ifndef THRUST_GLOBES
#define THRUST_GLOBES

static const float SUNLIGHT = 8.9127;

float3 turnBack(float4 turn, float3 value) {
    float3 across = cross(turn.xyz, value);
    return value - 2.0 * turn.w * across + 2.0 * cross(turn.xyz, across);
}

float3 turnAxis(float4 turn) {
    float3 up = float3(0.0, 1.0, 0.0);
    float3 across = cross(turn.xyz, up);
    return up + 2.0 * turn.w * across + 2.0 * cross(turn.xyz, across);
}

float cornerNoise(int3 cell) {
    uint3 mixed = uint3(cell) * uint3(0x9E3779B1, 0x85EBCA77, 0xC2B2AE3D);
    uint value = mixed.x ^ mixed.y ^ mixed.z;
    value = (value ^ value >> 15) * 0x2C1B3C6D;
    value = (value ^ value >> 12) * 0x297A2D39;
    return float((value ^ value >> 15) >> 8) / 16777216.0;
}

float solidNoise(float3 p) {
    float3 low = floor(p);
    float3 f = p - low;
    f = f * f * (3.0 - 2.0 * f);
    int3 cell = int3(low);
    float4 lines = float4(
        lerp(cornerNoise(cell), cornerNoise(cell + int3(1, 0, 0)), f.x),
        lerp(cornerNoise(cell + int3(0, 1, 0)), cornerNoise(cell + int3(1, 1, 0)), f.x),
        lerp(cornerNoise(cell + int3(0, 0, 1)), cornerNoise(cell + int3(1, 0, 1)), f.x),
        lerp(cornerNoise(cell + int3(0, 1, 1)), cornerNoise(cell + int3(1, 1, 1)), f.x));
    float2 sides = lerp(lines.xz, lines.yw, f.y);
    return lerp(sides.x, sides.y, f.z);
}

float roughNoise(float3 p, float fine) {
    float sum = 0.0;
    float share = 0.5;
    for (int i = 0; i < 6; i++) {
        sum += lerp(0.5, solidNoise(p), 1.0 - smoothstep(0.25, 0.7, fine)) * share;
        p = p.yzx * 2.03 + 11.3;
        fine *= 2.03;
        share *= 0.5;
    }
    return sum * 1.016;
}

float cloudShare(Globes* globes, int i, float3 local, float rough, float fine) {
    float clouds = globes->sizes[i].w;
    float cap = smoothstep(0.86, 0.95, abs(local.y - 9.0) + (rough - 0.5) * 0.2);
    float body = roughNoise(local * float3(3.0, 5.0, 3.0) + 4.0 * rough, fine * 5.0);
    return max(cap, smoothstep(0.62 - clouds * 0.25, 0.78 - clouds * 0.2, body));
}

float3 groundColor(Globes* globes, int i, float3 normal, float fine) {
    float3 local = turnBack(globes->turns[i], normal) + 9.0;
    float bands = globes->sizes[i].z;
    float rough = roughNoise(local * 2.2, fine * 2.2);
    float share = smoothstep(0.47, 0.55, rough);
    if (bands > 0.0) {
        float bent = (local.y - 9.0) * bands + (rough - 0.5) * 0.7;
        float wave = 0.5 + 0.32 * sin(bent * 2.0) + 0.18 * sin(bent * 5.3 + 1.0);
        share = lerp(0.5, wave, 1.0 - smoothstep(0.2, 0.8, fine * bands));
    }
    float3 color = lerp(globes->grounds[i].rgb, globes->seconds[i].rgb, share) * (0.8 + 0.4 * roughNoise(local * 7.0, fine * 7.0));
    if (globes->sizes[i].w > 0.0) color = lerp(color, float3(0.75), cloudShare(globes, i, local, rough, fine));
    return color;
}

float ringCover(Globes* globes, int i, float reach, float fine) {
    float inner = globes->glows[i].w;
    float outer = globes->airs[i].w;
    float part = (reach - inner) / max(outer - inner, 1e-4);
    float edge = fine / max(outer - inner, 1e-4) + 0.004;
    float inside = smoothstep(0.0, edge, part) * (1.0 - smoothstep(1.0 - edge, 1.0, part));
    float gap = 1.0 - 0.9 * smoothstep(0.025, 0.012, abs(part - 0.68));
    return globes->seconds[i].w * inside * gap * (0.45 + 0.55 * valueNoise(float2(part * 38.0, 3.0)));
}

float eclipse(Frame* frame, Globes* globes, int i, float3 place) {
    float light = 1.0;
    float3 sun = globes->suns[i].xyz;
    for (int j = 0; j < int(frame->globeCount); j++) {
        if (j == i || globes->glows[j].x > 0.0) continue;
        float3 way = globes->ways[j].xyz * (globes->ways[j].w * globes->sizes[j].y) - place;
        float ahead = dot(way, sun);
        if (ahead <= 0.0) continue;
        float radius = globes->sizes[j].y;
        float blur = max(ahead * globes->suns[i].w, radius * 1e-3);
        float cover = saturate((radius + blur - length(cross(way, sun))) / (2.0 * min(blur, radius)));
        light *= 1.0 - cover * min(1.0, radius * radius / (blur * blur));
    }
    return light;
}

float4 ringColor(Globes* globes, int i, float3 direction, float fine, out float away) {
    away = 1e30;
    if (globes->seconds[i].w <= 0.0) return float4(0.0);
    float3 axis = turnAxis(globes->turns[i]);
    float3 middle = globes->ways[i].xyz * globes->ways[i].w;
    float slope = dot(direction, axis);
    float meet = dot(middle, axis) / (abs(slope) < 1e-6 ? 1e-6 : slope);
    if (meet <= 0.0) return float4(0.0);
    float3 place = direction * meet - middle;
    float cover = ringCover(globes, i, length(place), fine);
    if (cover <= 0.0) return float4(0.0);
    away = meet;
    float3 sun = globes->suns[i].xyz;
    float light = dot(place, sun) < 0.0 ? smoothstep(0.985, 1.015, length(cross(place, sun))) : 1.0;
    return float4(globes->rings[i].rgb * (SUNLIGHT * 0.6 * light), 1.0) * cover;
}

float4 globeColor(Frame* frame, Globes* globes, int i, float3 direction, float angle, bool discs) {
    float4 way = globes->ways[i];
    float3 sun = globes->suns[i].xyz;
    float3 glow = globes->glows[i].rgb;
    if (!discs && glow.x > 0.0) return float4(0.0);
    float ahead = dot(direction, way.xyz);
    float aside = length(cross(direction, way.xyz));
    float fine = way.w * angle;
    if (fine > 0.8) {
        float cover = saturate(1.4 - aside * way.w / fine) * min(1.0 / (fine * fine), 1.0);
        float phase = 0.5 - 0.5 * dot(sun, way.xyz);
        float3 ground = lerp(globes->grounds[i].rgb, globes->seconds[i].rgb, 0.5) * (SUNLIGHT * 0.7 * phase * phase);
        return ahead > 0.0 ? float4(ground + glow, 1.0) * cover : float4(0.0);
    }
    float ringAway;
    float4 ring = ringColor(globes, i, direction, fine, ringAway);
    float4 body = float4(0.0);
    float height = globes->sizes[i].x;
    float over = height * aside - ahead * ahead / (1.0 + aside);
    float reach = way.w * aside;
    float depth = globes->grounds[i].w;
    float away = 1e30;
    float air = height < 0.05 ? 1.0 - frame->air : 1.0;
    float cover = ahead > 0.0 ? saturate(0.5 - over / fine) : 0.0;
    if (ahead > 0.0) {
        if (cover > 0.0) {
            away = height * (2.0 + height) / (way.w * ahead + sqrt(max(-over * (1.0 + reach), 0.0)));
            float3 normal = normalize(direction * away - way.xyz * way.w);
            float facing = saturate(-dot(normal, direction));
            float slope = dot(normal, sun);
            if (glow.x > 0.0) {
                body = float4(glow * (0.35 + 0.65 * sqrt(facing)), 1.0);
            } else {
                float light = smoothstep(-0.01, 0.02, slope) * max(slope, 0.0);
                if (light > 0.0) {
                    light *= eclipse(frame, globes, i, direction * (away * globes->sizes[i].y));
                    float3 axis = turnAxis(globes->turns[i]);
                    float meet = -dot(normal, axis) / (abs(dot(sun, axis)) < 1e-4 ? 1e-4 : dot(sun, axis));
                    if (globes->seconds[i].w > 0.0 && meet > 0.0) light *= 1.0 - ringCover(globes, i, length(normal + sun * meet), 0.01);
                }
                float3 color = groundColor(globes, i, normal, fine * away / way.w / max(facing, 0.15)) * light;
                if (depth > 0.0) {
                    float haze = (1.0 - exp(-0.075 / (facing + 0.05))) * smoothstep(-0.2, 0.35, slope) * air;
                    color = lerp(color, globes->airs[i].rgb, haze);
                }
                body = float4(color * SUNLIGHT, 1.0);
            }
            body *= cover;
        }
        if (glow.x > 0.0) body.rgb += glow * (0.02 * (1.0 - cover) * exp(-max(over, 0.0) * 3.0) + 0.004 * (1.0 - cover) / (1.0 + over * over));
    }
    if (depth > 0.0 && cover < 1.0) {
        float along = way.w * ahead / sqrt(2.0 * depth);
        float part = ahead > 0.0 ? 0.5 + 0.5 * along / sqrt(along * along + 0.5) : 0.5 / (1.0 - along * 1.5);
        float3 nearest = normalize(direction * max(way.w * ahead, 0.0) - way.xyz * way.w);
        float column = 1.0 - exp(-2.2 * part * exp(-max(ahead > 0.0 ? over : height, 0.0) / depth));
        float light = smoothstep(-0.3, 0.3, dot(nearest, sun)) * column * air * (1.0 - cover);
        body.rgb += globes->airs[i].rgb * (SUNLIGHT * light);
        body.a += (1.0 - body.a) * column * 0.6 * air;
    }
    return ringAway < away ? ring + body * (1.0 - ring.a) : body + ring * (1.0 - body.a);
}

float4 globesAlong(Frame* frame, float3 direction, bool discs) {
    Globes* globes = frame->globes;
    float angle = 2.0 * frame->tanY / float(frame->size.y);
    float4 sum = float4(0.0);
    for (int i = 0; i < int(frame->globeCount) && sum.a < 0.999; i++) sum += globeColor(frame, globes, i, direction, angle, discs) * (1.0 - sum.a);
    float nearest = globes->sizes[0].x * globes->sizes[0].y;
    float path = direction.y < 0.0 ? max(nearest, 2.0) / max(-direction.y, 1e-4) : 1e9;
    float3 passed = exp(-min(path, 9000.0 / (abs(direction.y) + 0.03)) * frame->air * float3(1.0e-5, 1.8e-5, 3.8e-5));
    float level = saturate(direction.y * 60.0 + 0.5);
    float3 bent = normalize(float3(direction.x, max(direction.y, 0.03), direction.z));
    float3 between = skyRadiance(frame, bent, 2.0) * (1.0 - passed) * (1.0 - level) * sum.a;
    return float4(sum.rgb * passed + between, sum.a * (1.0 - level * frame->air));
}

#endif
