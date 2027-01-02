#include "sprite_common.slang"

float4 noiseAt(Frame* frame, float2 uv) {
    return textures[frame->sprites->noise].Sample(samplers[0], uv);
}

float4 turnedNoise(Frame* frame, float2 uv) {
    return textures[frame->sprites->noise].SampleLevel(samplers[0], uv, 1.0);
}

float unit(Frame* frame) {
    return frame->sprites->glow / max(frame->exposure[0] * frame->brightness, 1e-6);
}

float4 finish(Frame* frame, Spot spot, float3 color, float alpha) {
    color = color * spot.fog.a + spot.fog.rgb * alpha;
    return float4(clamp(color, 0.0, 60000.0), alpha);
}

float4 shining(Frame* frame, Spot spot, float3 color) {
    float3 light = color * unit(frame);
    float seen = saturate(luminance(color)) * 0.3;
    float4 result = finish(frame, spot, light, 0.0);
    return float4(result.rgb, seen);
}

float4 lampLight(Frame* frame, Spot spot, Sprite sprite, uint2 pixel, float3 position) {
    float3 toward = sprite.position - position;
    float distance = length(toward);
    if (distance >= sprite.size) discard;
    float edge = saturate(1.0 - pow(distance / sprite.size, 4.0));
    float reach = edge * edge / (1.0 + distance * distance);
    float3 normal = decodeOct(textures[frame->normals].Load(int3(pixel, 0)).xy);
    float3 albedo = textures[frame->albedo].Load(int3(pixel, 0)).rgb;
    float facing = saturate(dot(normal, toward / max(distance, 1e-3)) * 0.8 + 0.2);
    return float4(albedo * albedo * sprite.color * (reach * facing * unit(frame)), 0.0);
}

float4 stain(Frame* frame, Spot spot, Sprite sprite, uint2 pixel, float3 position) {
    float2 away = position.xz - sprite.position.xz;
    float plane = sprite.position.y + dot(away, sprite.axis.zw);
    if (abs(position.y - plane) > 0.25 + sprite.size * 0.12) discard;
    if (textures[frame->material].Load(int3(pixel, 0)).z > 0.75) discard;
    float2 turn = sprite.axis.xy;
    float2 p = float2(dot(away, turn), dot(away, float2(-turn.y, turn.x))) / sprite.size;
    if (any(abs(p) > 1.0)) discard;
    float r = length(p);
    float seed = sprite.seed * 7.0;
    float4 n1 = turnedNoise(frame, (p * 0.5 + 0.5) * 0.7 + seed * 0.13);
    float4 n2 = turnedNoise(frame, float2(atan2(p.y, p.x) * 0.16 + seed, seed * 0.31));
    float edge = r + (n2.r - 0.5) * 0.45 + (n1.g - 0.5) * 0.25;
    float3 color;
    float alpha;
    if (sprite.shape == CRATER) {
        float hole = smoothstep(0.42, 0.2, edge);
        float rim = smoothstep(0.32, 0.5, edge) * smoothstep(0.78, 0.52, edge);
        float scorch = smoothstep(1.0, 0.35, edge);
        float2 out = r > 1e-3 ? away / max(length(away), 1e-3) : float2(0.0);
        float facing = dot(float3(out.x, 0.0, out.y), frame->lightDirection);
        float bowl = smoothstep(0.45, 0.0, edge);
        float3 soil = float3(0.075, 0.06, 0.045) * (0.7 + 0.6 * n1.r);
        float3 lit = soil * (spot.ambient * 0.9 + frame->lightColor * clamp(0.5 + facing * 0.6 * bowl, 0.15, 1.1));
        float3 bank = float3(0.19, 0.15, 0.11) * (spot.ambient + frame->lightColor * clamp(0.6 - facing * 0.5, 0.2, 1.0));
        color = lerp(float3(0.018, 0.015, 0.012), lit, smoothstep(0.0, 0.9, hole));
        color = lerp(color, bank, rim * 0.7);
        alpha = max(max(hole * 0.96, rim * 0.6), scorch * 0.75 * (0.55 + 0.45 * n1.b));
    } else if (sprite.shape == BURN) {
        color = float3(0.02, 0.018, 0.016) * (0.6 + 0.8 * n1.r);
        alpha = smoothstep(1.0, 0.3, edge) * 0.85 * (0.5 + 0.5 * n1.b);
    } else {
        float core = smoothstep(0.35, 0.0, edge);
        color = lerp(float3(0.035, 0.03, 0.025), float3(0.012, 0.01, 0.008), core) * (0.7 + 0.6 * n1.r);
        alpha = smoothstep(1.0, 0.2, edge) * (0.55 + 0.45 * n1.b) * 0.85 + core * 0.1;
    }
    alpha = saturate(alpha * sprite.opacity);
    if (alpha < 0.004) discard;
    return finish(frame, spot, color * alpha, alpha);
}

float4 streak(Frame* frame, Spot spot, Sprite sprite) {
    float2 p = spot.place;
    float a = smoothstep(1.0, 0.0, abs(p.y)) * smoothstep(1.0, 0.6, abs(p.x));
    a *= lerp(0.55, 1.0, exp(-p.y * p.y * 6.0));
    if (a < 0.004) discard;
    return shining(frame, spot, sprite.color * a);
}

float4 flare(Frame* frame, Spot spot, Sprite sprite, float r) {
    float angle = atan2(spot.place.y, spot.place.x) + sprite.seed * 6.2831;
    float rays = pow(abs(cos(angle * 2.5)), 18.0) * exp(-r * 2.2) * 0.9;
    float n = turnedNoise(frame, float2(angle * 0.16, sprite.seed + sprite.age)).r;
    float a = exp(-r * r * 9.0) + rays * (0.6 + 0.8 * n);
    if (a < 0.004) discard;
    return shining(frame, spot, sprite.color * a);
}

float4 chip(Frame* frame, Spot spot, Sprite sprite, float r) {
    float2 p = spot.place;
    float angle = atan2(p.y, p.x);
    float edge = 0.62 + (turnedNoise(frame, float2(angle * 0.16 + sprite.seed, sprite.seed * 0.7)).g - 0.5) * 0.7;
    float alpha = (1.0 - smoothstep(edge - 0.1, edge, r)) * sprite.opacity;
    if (alpha < 0.01) discard;
    float n = noiseAt(frame, (p * 0.5 + 0.5) * 0.5 + sprite.seed).r;
    float3 light = spot.ambient * 0.9 + frame->lightColor * 0.45 * saturate(0.6 + p.y * 0.5);
    return finish(frame, spot, sprite.color * (0.5 + 0.9 * n) * light * alpha, alpha);
}

float4 fire(Frame* frame, Spot spot, Sprite sprite, float r, float soft) {
    float2 uv = spot.place * 0.5 + 0.5;
    float seed = sprite.seed;
    float age = sprite.age;
    float n = noiseAt(frame, uv * 0.6 + float2(seed, seed * 0.37 - age * 0.35)).r * 0.65
        + noiseAt(frame, uv * 1.4 - float2(seed * 0.21, age * 0.25)).g * 0.35;
    float body = smoothstep(1.0, 0.35, r + (n - 0.5) * 1.25);
    float erosion = smoothstep(age * 0.9 - 0.05, age * 0.9 + 0.3, n * body + 0.18);
    float alpha = body * erosion * sprite.opacity * soft;
    if (alpha < 0.004) discard;
    float warmth = saturate((1.0 - r * 1.1) * (1.15 - age * 1.5) + (n - 0.5) * 1.3);
    float3 flame = lerp(float3(0.45, 0.06, 0.01), float3(3.4, 1.15, 0.22), smoothstep(0.1, 0.5, warmth));
    flame = lerp(flame, float3(8.0, 4.8, 1.9), smoothstep(0.7, 1.0, warmth)) * (max(sprite.heat, 0.2) * unit(frame));
    float3 soot = float3(0.04, 0.035, 0.03) * (spot.ambient + frame->lightColor * 0.4);
    float3 color = lerp(soot, flame, smoothstep(0.05, 0.3, warmth));
    return finish(frame, spot, color * alpha, alpha * (1.0 - smoothstep(0.25, 0.8, warmth) * 0.8));
}

float4 smoke(Frame* frame, Spot spot, Sprite sprite, float r, float soft) {
    float2 p = spot.place;
    float2 uv = p * 0.5 + 0.5;
    float seed = sprite.seed;
    float age = sprite.age;
    float4 n1 = noiseAt(frame, uv * 0.55 + float2(seed * 0.37, seed * 0.71) + float2(age * 0.04, age * 0.09));
    float4 n2 = noiseAt(frame, uv * 1.35 - float2(seed * 0.53, age * 0.05));
    float n = n1.r * 0.68 + n2.g * 0.32;
    float density = smoothstep(1.0, 0.22, r + (n - 0.5) * 0.95);
    density *= smoothstep(age * 0.55 - 0.1, age * 0.55 + 0.3, n2.g * 0.6 + n1.r * 0.5);
    float3 toEye = frame->eye - spot.world;
    float distance = length(toEye);
    float coverage = sprite.size / max(distance, 1.0);
    float thin = lerp(0.55, 1.0, smoothstep(40.0, 180.0, distance)) * (1.0 - 0.35 * smoothstep(0.06, 0.3, coverage));
    float alpha = density * saturate(sprite.opacity) * smoothstep(4.0, 30.0, distance) * thin * frame->sprites->haze * soft;
    if (alpha < 0.003) discard;
    float2 turn = sprite.axis.xy;
    float2 turned = float2(p.x * turn.x - p.y * turn.y, p.x * turn.y + p.y * turn.x);
    float3 normal = normalize(sideways(frame, sprite.position) * turned.x + frame->up * turned.y + toEye / distance * sqrt(max(0.08, 1.0 - r * r)));
    float diffuse = saturate(dot(normal, frame->lightDirection) * 0.6 + 0.4);
    float shade = lerp(0.42, 1.15, n) * lerp(0.65, 1.05, n2.b);
    float sky = 0.6 + 0.4 * saturate(normal.y);
    float3 lit = sprite.color * (spot.ambient * (sky * 0.7) + frame->lightColor * (pow(diffuse, 1.5) * 1.1)) * shade;
    float glow = sprite.heat * pow(max(1.0 - age * 1.6, 0.0), 2.5) * smoothstep(1.0, 0.0, r);
    lit += float3(3.2, 1.2, 0.32) * (glow * (0.6 + 0.6 * n) * unit(frame));
    return finish(frame, spot, lit * alpha, alpha);
}

[shader("fragment")]
float4 main(Spot spot): SV_Target {
    Frame* frame = push.frame;
    Sprite sprite = frame->sprites->list[spot.index];
    uint2 pixel = uint2(spot.position.xy);
    float behind = textures[frame->depth].Load(int3(pixel, 0)).r;
    if (sprite.shape >= SCORCH) {
        if (behind >= FAR) discard;
        float3 position = frame->eye + primaryDirection(frame, pixelUv(frame, pixel)) * behind;
        return sprite.shape == LAMP ? lampLight(frame, spot, sprite, pixel, position) : stain(frame, spot, sprite, pixel, position);
    }
    float gap = behind - length(spot.world - frame->eye);
    if (gap <= 0.0) discard;
    float r = length(spot.place);
    if (sprite.shape == STREAK) return streak(frame, spot, sprite);
    if (sprite.shape == FLARE) return flare(frame, spot, sprite, r);
    if (sprite.shape == CHIP) return chip(frame, spot, sprite, r);
    if (sprite.shape == FIRE) return fire(frame, spot, sprite, r, saturate(gap / max(sprite.size * 0.6, 0.05)));
    if (sprite.shape == SMOKE) return smoke(frame, spot, sprite, r, saturate(gap / max(sprite.size * 0.7, 0.05)));
    float a = exp(-r * r * 4.5);
    if (a < 0.004) discard;
    return shining(frame, spot, sprite.color * (a * saturate(gap / max(sprite.size * 0.5, 0.05))));
}
