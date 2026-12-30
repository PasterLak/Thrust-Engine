#ifndef THRUST_SKY
#define THRUST_SKY
#include "common.slang"
#include "quiet.slang"

static const float EARTH = 6360000.0;
static const float ATMOSPHERE = 6420000.0;
static const float3 RAYLEIGH = float3(5.802e-6, 13.558e-6, 33.1e-6);
static const float3 OZONE = float3(0.65e-6, 1.881e-6, 0.085e-6);
static const float MIE = 5.0e-6;

float sphereExit(float3 origin, float3 direction, float radius) {
    float b = dot(origin, direction);
    float d = b * b - dot(origin, origin) + radius * radius;
    return d < 0.0 ? -1.0 : -b + sqrt(d);
}

float3 densities(float height) {
    return float3(exp(-height / 8000.0), exp(-height / 1200.0), max(0.0, 1.0 - abs(height - 25000.0) / 15000.0));
}

float3 extinction(float3 depth) {
    return exp(-(RAYLEIGH * depth.x + MIE * 1.1 * depth.y + OZONE * depth.z));
}

float3 lightDepth(float3 position, float3 direction) {
    float end = sphereExit(position, direction, ATMOSPHERE);
    float b = dot(position, direction);
    float shadow = b * b - dot(position, position) + EARTH * EARTH;
    if (b < 0.0 && shadow > 0.0) return float3(1e9);
    float3 sum = float3(0.0);
    float stride = end / 6.0;
    for (int i = 0; i < 6; i++) {
        sum += densities(length(position + direction * (stride * (i + 0.5))) - EARTH);
    }
    return sum * stride;
}

float3 atmosphere(float3 direction, float3 sun, float intensity) {
    float3 origin = float3(0.0, EARTH + 50.0, 0.0);
    float end = sphereExit(origin, direction, ATMOSPHERE);
    float mu = dot(direction, sun);
    float g = 0.78;
    float rayleighPhase = 3.0 / (16.0 * PI) * (1.0 + mu * mu);
    float miePhase = 3.0 / (8.0 * PI) * ((1.0 - g * g) * (1.0 + mu * mu)) /
                     ((2.0 + g * g) * pow(1.0 + g * g - 2.0 * g * mu, 1.5));
    float3 depth = float3(0.0);
    float3 rayleigh = float3(0.0);
    float3 mie = float3(0.0);
    float3 multiple = float3(0.0);
    float previous = 0.0;
    for (int i = 0; i < 20; i++) {
        float next = end * pow((i + 1.0) / 20.0, 2.0);
        float stride = next - previous;
        float3 position = origin + direction * (previous + stride * 0.5);
        previous = next;
        float3 density = densities(length(position) - EARTH) * stride;
        depth += density;
        float3 toEye = extinction(depth);
        float3 toLight = extinction(lightDepth(position, sun));
        rayleigh += density.x * toEye * toLight;
        mie += density.y * toEye * toLight;
        float glow = smoothstep(-0.12, 0.3, sun.y);
        multiple += (RAYLEIGH * density.x + MIE * density.y) * toEye * glow;
    }
    float3 single = rayleigh * RAYLEIGH * rayleighPhase + mie * MIE * miePhase;
    return intensity * (single + multiple * 0.022);
}

static const float CLOUD_BASE = 1.3;
static const float CLOUD_TOP = 3.3;

float2 cloudDrift(Frame* frame, float time) {
    return frame->windHeading * (time * -0.012);
}

float2 cloudWeather(Frame* frame, float2 p, float cover) {
    float wide = volumeNoise(frame, float3(p * 0.021, 0.31)).a;
    float middle = volumeNoise(frame, float3(p.y * 0.067 + 0.4, p.x * 0.067, 0.77)).a;
    float local = saturate(cover + (wide - 0.5) * 1.7 * (1.0 - cover * 0.8) + (middle - 0.5) * 0.45);
    return float2(local, saturate(0.5 + (middle - 0.5) * 2.6 + (wide - 0.5) * 1.2));
}

float cloudBody(Frame* frame, float3 p, float2 weather, float height) {
    float ceiling = lerp(lerp(0.22, 1.0, weather.y), 1.0, frame->rain * 0.6);
    float profile = smoothstep(0.0, 0.07, height) * (1.0 - smoothstep(ceiling * 0.3, ceiling, height));
    float need = 1.02 - weather.x * 0.58 - frame->rain * 0.24;
    float shape = volumeNoise(frame, p * float3(0.23, 0.3, 0.23)).r;
    if ((shape * 0.72 + 0.28) * lerp(0.6, 1.0, profile) <= need) return 0.0;
    float lumps = volumeNoise(frame, float3(p.z * 0.61, p.y * 0.7, -p.x * 0.61) + 0.37).g;
    float mass = shape * 0.72 + lumps * 0.28;
    return saturate((mass * lerp(0.6, 1.0, profile) - need) / max(1.0 - need, 0.05) * 2.2) * profile;
}

float cloudDensity(Frame* frame, float3 p, float cover, bool detailed) {
    float height = (p.y - CLOUD_BASE) / (CLOUD_TOP - CLOUD_BASE);
    if (height <= 0.0 || height >= 1.0) return 0.0;
    float2 weather = cloudWeather(frame, p.xz, cover);
    float body = cloudBody(frame, p, weather, height);
    if (body <= 0.0 || !detailed) return body;
    float4 fine = volumeNoise(frame, p * 1.37 + float3(0.0, 0.0, 0.2));
    float4 finest = volumeNoise(frame, p.zxy * 4.9);
    float wisps = fine.g * 0.55 + fine.b * 0.25 + finest.g * 0.2;
    float erosion = lerp(1.0 - wisps, wisps, saturate(height * 5.0));
    return saturate(body - (1.0 - erosion) * 0.62 * (1.0 - body * 0.65));
}

float cloudShadow(Frame* frame, float3 position) {
    if (STUDIO || hasBackdrop(frame)) return 1.0;
    float3 toward = frame->lightDirection;
    float level = CLOUD_BASE + 0.35;
    float2 p = anchored(position).xz * 0.001 + toward.xz / max(toward.y, 0.12) * level + cloudDrift(frame, frame->time);
    float body = cloudBody(frame, float3(p.x, level, p.y), cloudWeather(frame, p, frame->cloudCover), 0.175);
    return lerp(1.0, 0.3, smoothstep(0.02, 0.45, body) * (1.0 - frame->rain * 0.8) * frame->air);
}

float2 encodeSky(float3 d) {
    d.y = max(d.y, 0.0);
    float2 p = d.xz / (abs(d.x) + abs(d.y) + abs(d.z));
    return float2(p.x + p.y, p.x - p.y) * 0.5 + 0.5;
}

float3 decodeSky(float2 uv) {
    float2 e = uv * 2.0 - 1.0;
    float2 p = float2(e.x + e.y, e.x - e.y) * 0.5;
    return normalize(float3(p.x, 1.0 - abs(p.x) - abs(p.y), p.y));
}

float3 backdropLight(Frame* frame, float3 direction, float lod) {
    float2 turn = frame->backdropTurn;
    float3 d = float3(turn.x * direction.x - turn.y * direction.z, direction.y, turn.y * direction.x + turn.x * direction.z);
    d /= abs(d.x) + abs(d.y) + abs(d.z);
    float2 place = d.y >= 0.0 ? d.xz : (1.0 - abs(d.zx)) * select(d.xz >= 0.0, 1.0, -1.0);
    float level = lod > 0.0 ? max(lod + frame->backdropLevel, 0.0) : 0.0;
    return textures[frame->backdrop].SampleLevel(samplers[1], place * 0.5 + 0.5, level).rgb * frame->backdropStrength;
}

float3 skyRadiance(Frame* frame, float3 direction, float lod) {
    if (STUDIO) return frame->studioAmbient;
    if (hasOwnAir(frame)) return lerp(frame->studioSky, frame->studioAmbient, saturate(lod / 3.0));
    if (hasBackdrop(frame)) return backdropLight(frame, direction, lod);
    float3 sky = textures[frame->sky].SampleLevel(samplers[1], encodeSky(direction), lod > 0.0 ? lod + 1.585 : 0.0).rgb;
    float below = saturate(-direction.y * 6.0);
    return lerp(sky, sky * float3(0.30, 0.28, 0.24), below) * frame->air;
}

float3 skyAmbient(Frame* frame, float3 normal) {
    if (hasOwnAir(frame)) return frame->studioAmbient;
    if (hasBackdrop(frame)) return backdropLight(frame, normal, 7.0);
    float3 bent = normalize(normal + float3(0.0, 0.6, 0.0));
    float open = 0.5 + 0.5 * normal.y;
    return skyRadiance(frame, float3(bent.x, max(bent.y, 0.1), bent.z), 7.0) * lerp(0.35, 1.0, open);
}

#include "globes.slang"

float3 celestial(Frame* frame, float3 direction, bool discs) {
    if (STUDIO || hasOwnAir(frame)) return frame->studioSky;
    float3 color = skyRadiance(frame, direction, 0.0);
    if (hasBackdrop(frame)) {
        float away = length(direction - frame->sunDirection) * 2.0 / frame->lightAngle;
        return discs ? color + smoothstep(1.05, 0.95, away) * frame->lightColor * 60.0 : color;
    }
    bool space = !QUIET && frame->globeCount > 0;
    if (direction.y < 0.0 && !space) return color;
    float vacuum = 1.0 - frame->air;
    float veil = direction.y < 0.0 ? 1.0 : textures[frame->sky].SampleLevel(samplers[1], encodeSky(direction), 0.0).a;
    veil = lerp(veil, 1.0, vacuum);
    float4 far = float4(0.0);
    if (space) far = globesAlong(frame, direction, discs) * veil;
    color *= 1.0 - far.a;
    float dark = max(smoothstep(0.05, -0.18, frame->sunDirection.y), vacuum) * (1.0 - far.a);
    if (dark > 0.0) {
        float2 grid = encodeSky(float3(direction.x, abs(direction.y), direction.z)) * 420.0 + (direction.y < 0.0 ? 500.0 : 0.0);
        float2 cell = floor(grid);
        float seed = hash21(cell);
        if (seed > 0.985) {
            float2 center = float2(hash21(cell + 7.1), hash21(cell + 3.7)) * 0.6 + 0.2;
            float falloff = saturate(1.0 - length(grid - cell - center) * 3.5);
            float twinkle = 0.75 + 0.25 * sin(frame->time * 3.0 + seed * 9000.0);
            color += falloff * falloff * twinkle * (seed - 0.985) * 9.0 * dark * veil * lerp(saturate(direction.y * 6.0), 30.0, vacuum);
        }
        float moon = dot(direction, frame->moonDirection);
        if (moon > 0.95 && !space) {
            float away = sqrt(max(2.0 - 2.0 * moon, 0.0));
            float disc = smoothstep(0.01555, 0.0149, away);
            float3 across, upward;
            basis(frame->moonDirection, across, upward);
            float2 face = float2(dot(direction, across), dot(direction, upward)) / 0.0155;
            float maria = smoothstep(0.42, 0.62, fbm(face * 1.7 + 6.3, 4));
            float shade = lerp(1.0, 0.55, maria) * (0.92 + 0.16 * fbm(face * 9.0 + 3.0, 2)) * sqrt(saturate(1.15 - dot(face, face) * 0.45));
            color = lerp(color, shade * float3(0.95, 0.96, 0.92) * 0.85, disc * dark * veil);
            float scatter = exp(-away * 42.0) * 0.011 + exp(-away * 11.0) * 0.0022;
            color += scatter * lerp(0.35, 1.0, veil) * dark * (1.0 - disc) * float3(0.75, 0.85, 1.0);
        }
    }
    if (discs && frame->sunDirection.y > -0.02 && !space) {
        float sun = smoothstep(0.99996, 0.99998, dot(direction, frame->sunDirection));
        color += sun * frame->lightColor * 60.0 * veil * (1.0 - frame->night);
    }
    return color + far.rgb;
}

#endif
