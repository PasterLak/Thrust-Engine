#ifndef THRUST_AIR
#define THRUST_AIR
#include "lamp_shine.slang"

static const float SPECK_CELL = 0.22;
static const int SPECK_STEPS = 34;
static const float SPECK_REACH = 3.6;

static const float MOON_SHAFT = 90.0;
static const float MOON_TO_WINDOW = 16.0;

bool isMoon(Frame* frame, Light light) {
    return (light.flags & LAMP_SPOT) != 0 && dot(decodeVertexNormal(light.axis), frame->moonDirection) < -0.999;
}

float groundFog(Frame* frame, float3 p) {
    if (frame->interior.groundFog.y <= 0.0) return 0.0;
    float height = p.y - frame->interior.groundFog.x;
    if (height > 1.3) return 0.0;
    float3 drift = float3(frame->time * 0.045, frame->time * 0.012, frame->time * -0.03);
    float patches = valueNoise3(p * float3(1.1, 2.6, 1.1) + drift) * 0.7 + valueNoise3(p * float3(3.1, 5.0, 3.1) - drift * 2.0) * 0.3;
    return frame->interior.groundFog.y * exp(-max(height, 0.0) / 0.3) * smoothstep(0.25, 0.8, patches);
}

float roomDensity(Frame* frame, float3 p) {
    return frame->interior.haze * (0.7 + 0.6 * valueNoise3(p * 1.3 + frame->time * 0.05)) + groundFog(frame, p);
}

float moonShaft(Frame* frame, Light light, float3 away) {
    if (!isMoon(frame, light)) return 1.0;
    return MOON_SHAFT * smoothstep(0.05, 0.6, dot(-away, decodeVertexNormal(light.axis)) - MOON_TO_WINDOW);
}

float3 torchAt(Frame* frame, float3 position, out float3 toward) {
    Light light = frame->lights[frame->interior.beam - 1];
    float3 away = position - light.position;
    float squared = max(dot(away, away), 1e-4);
    toward = away / sqrt(squared);
    float window = saturate(1.0 - squared / (light.radius * light.radius));
    return lampShine(frame, light, toward) * (window * window / (squared + 0.3));
}

float3 torchHaze(Frame* frame, float3 color, float3 direction, float distance, float offset) {
    if (frame->interior.beam == 0) return color;
    static const int STEPS = 6;
    float reach = min(distance, 6.0);
    float stride = reach / float(STEPS);
    float3 sum = float3(0.0);
    for (int i = 0; i < STEPS; i++) {
        float3 position = frame->eye + direction * ((float(i) + offset) * stride);
        float3 toward;
        float3 value = torchAt(frame, position, toward);
        sum += value * (frame->interior.haze * 0.55 + groundFog(frame, position));
    }
    return color + sum * (stride * 0.13);
}

float3 airSpecks(Frame* frame, float2 uv, float3 direction, float distance) {
    float footprint = 2.0 * frame->tanY / float(frame->outputSize.y);
    float3 start = frame->eye / SPECK_CELL;
    float3 cell = floor(start);
    float3 stride = float3(direction.x < 0.0 ? -1.0 : 1.0, direction.y < 0.0 ? -1.0 : 1.0, direction.z < 0.0 ? -1.0 : 1.0);
    float3 slope = 1.0 / max(abs(direction), 1e-5);
    float3 next = (stride * (cell - start) + (0.5 + 0.5 * stride)) * slope;
    float reach = min(distance, SPECK_REACH);
    float3 sum = float3(0.0);
    for (int i = 0; i < SPECK_STEPS; i++) {
        float seed = hash31(cell);
        if (seed < 0.55) {
            float turn = frame->time * (0.12 + seed * 0.3);
            float3 wander = float3(sin(turn + seed * 91.0), sin(turn * 0.7 + seed * 57.0), cos(turn * 0.9 + seed * 33.0)) * 0.2;
            float3 inside = float3(hash31(cell + 11.0), hash31(cell + 23.0), hash31(cell + 41.0)) * 0.56 - 0.28;
            float3 center = (cell + 0.5 + inside + wander) * SPECK_CELL - frame->eye;
            float along = dot(center, direction);
            if (along > 0.25 && along < reach) {
                float size = lerp(0.0005, 0.0015, frac(seed * 57.31));
                float blur = max(size, footprint * along * 1.25);
                float gap = length(center - direction * along) / blur;
                if (gap < 1.6) {
                    float cover = exp(-gap * gap * 1.8) * (size * size) / (blur * blur);
                    float4 air = sampleFog(frame->fog, uv, fogSlice(along) - 0.5);
                    float3 value = air.rgb / max(air.a, 1e-4) * 2.6;
                    value *= smoothstep(0.5, 2.5, luminance(value));
                    if (frame->interior.beam != 0) {
                        float3 toward;
                        value += torchAt(frame, frame->eye + center, toward) * 0.25;
                    }
                    float twinkle = 0.55 + 0.45 * sin(frame->time * (1.0 + seed * 3.0) + seed * 200.0);
                    sum += value * (cover * twinkle * smoothstep(0.25, 0.5, along) * smoothstep(reach, reach * 0.75, along));
                }
            }
        }
        if (next.x < next.y && next.x < next.z) {
            if (next.x * SPECK_CELL > reach) break;
            cell.x += stride.x;
            next.x += slope.x;
        } else if (next.y < next.z) {
            if (next.y * SPECK_CELL > reach) break;
            cell.y += stride.y;
            next.y += slope.y;
        } else {
            if (next.z * SPECK_CELL > reach) break;
            cell.z += stride.z;
            next.z += slope.z;
        }
    }
    return sum * frame->interior.specks;
}

float4 onScreen(Frame* frame, float3 position) {
    float4 clip = transform(frame->viewProjection, position);
    float depth = max(clip.w, 1e-3);
    return float4(clip.x / depth * 0.5 + 0.5, 0.5 - clip.y / depth * 0.5, clip.w, 0.0);
}

bool isBehind(Frame* frame, float3 position, float distance) {
    static const float FLAMES = 0.12;
    return distance < length(position - frame->eye) - FLAMES;
}

float3 fireSparks(Frame* frame, float2 uv, float distance) {
    if (frame->interior.heatSize <= 0.0) return float3(0.0);
    float4 middle = onScreen(frame, frame->interior.heat);
    if (middle.z < 0.4 || middle.z > 12.0) return float3(0.0);
    float2 span = float2(frame->tanX, frame->tanY) * 2.0;
    if (length((uv - middle.xy) * span) * middle.z > 1.0) return float3(0.0);
    float pixel = span.y / float(frame->outputSize.y);
    float3 sum = float3(0.0);
    for (int i = 0; i < 22; i++) {
        float seed = hash21(float2(float(i), 3.7));
        float clock = frame->time * (0.28 + seed * 0.35) + seed * 17.0;
        float turn = floor(clock);
        float age = clock - turn;
        float2 chance = float2(hash21(float2(float(i), turn)), hash21(float2(turn, float(i) + 9.0)));
        float curl = sin(age * 9.0 + seed * 40.0) * 0.05 * age;
        float3 offset = float3((chance.x - 0.5) * (0.55 + 0.35 * age) + curl, -0.5 + pow(age, 0.8) * (0.25 + chance.y * 0.35), 0.06 + age * 0.26);
        float4 place = onScreen(frame, frame->interior.heat + offset);
        if (place.z < 0.3 || isBehind(frame, frame->interior.heat + offset, distance)) continue;
        float2 away = (uv - place.xy) * span * place.z;
        away.y *= 0.65;
        float radius = max(0.0075 * (1.2 - age), pixel * place.z * 0.8);
        float gap = dot(away, away) / (radius * radius);
        float heat = saturate(age * 10.0) * (1.0 - age) * (0.75 + 0.25 * sin(frame->time * 31.0 + seed * 50.0));
        sum += (float3(1.0, 0.42, 0.1) * exp(-gap) * 5.0 + float3(1.0, 0.16, 0.02) * exp(-gap * 0.09) * 0.35) * heat;
    }
    return sum;
}

float2 heatShimmer(Frame* frame, float2 uv, float distance) {
    if (frame->interior.heatSize <= 0.0) return float2(0.0);
    float4 middle = onScreen(frame, frame->interior.heat);
    if (middle.z < 0.3 || middle.z > 9.0 || isBehind(frame, frame->interior.heat, distance)) return float2(0.0);
    float extent = frame->interior.heatSize / middle.z;
    float2 away = float2((uv.x - middle.x) * frame->tanX * 2.0, (uv.y - middle.y) * frame->tanY * 2.0) / extent;
    float mask = exp(-away.x * away.x * 2.2 - away.y * away.y * (away.y < 0.0 ? 0.5 : 5.0));
    if (mask < 0.02) return float2(0.0);
    float2 p = float2(away.x * 7.0, away.y * 5.0 + frame->time * 3.4);
    float2 wave = float2(valueNoise(p) + 0.5 * valueNoise(p * 2.3 + 5.0), valueNoise(p + 19.0) + 0.5 * valueNoise(p * 2.3 + 31.0)) - 0.75;
    return wave * (mask * extent * 0.014);
}

#endif
