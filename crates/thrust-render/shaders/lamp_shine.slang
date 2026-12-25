#ifndef THRUST_LAMP_SHINE
#define THRUST_LAMP_SHINE
#include "surface.slang"
#include "interior.slang"

static const uint LAMP_NIGHT = 1;
static const uint LAMP_SPOT = 2;
static const uint LAMP_PANEL = 4;
static const uint LAMP_SHINING = 8;
static const uint NO_LAMP = 0xffffffff;
bool lampIs(Light light, uint kind) {
    return !INTERIOR && (light.flags & kind) != 0;
}

static const uint2 PROFILE_SIZE = uint2(32, 64);

float lampPower(Frame* frame, Light light) {
    return (light.flags & LAMP_NIGHT) != 0 ? frame->night : 1.0;
}

float profileStrength(Frame* frame, uint profile, float3 away, float3 axis, float3 up) {
    float down = acos(clamp(dot(away, axis), -1.0, 1.0)) / PI * float(PROFILE_SIZE.y - 1);
    float turn = frac(atan2(dot(away, cross(axis, up)), dot(away, up)) / (2.0 * PI)) * float(PROFILE_SIZE.x);
    uint2 low = uint2(uint(turn) % PROFILE_SIZE.x, min(uint(down), PROFILE_SIZE.y - 2));
    uint right = (low.x + 1) % PROFILE_SIZE.x;
    float* table = frame->lampProfiles + profile * PROFILE_SIZE.x * PROFILE_SIZE.y;
    float2 part = float2(frac(turn), down - float(low.y));
    float above = lerp(table[low.y * PROFILE_SIZE.x + low.x], table[low.y * PROFILE_SIZE.x + right], part.x);
    float below = lerp(table[(low.y + 1) * PROFILE_SIZE.x + low.x], table[(low.y + 1) * PROFILE_SIZE.x + right], part.x);
    return lerp(above, below, part.y);
}

float3 lampShine(Frame* frame, Light light, float3 away, bool textured = true) {
    float3 color = light.color * lampPower(frame, light);
    if ((light.flags & LAMP_SPOT) != 0) {
        float3 axis = decodeVertexNormal(light.axis);
        float along = dot(away, axis);
        float share = saturate((along - light.shape.x) * light.shape.y);
        if (share <= 0.0) return float3(0.0);
        color *= share * share;
        if (textured && light.cookie != NO_LAMP) {
            float3 up = decodeVertexNormal(light.up);
            float edge = max(light.shape.x, 0.05);
            float spread = edge / sqrt(max(1.0 - edge * edge, 1e-4));
            float2 uv = float2(dot(away, cross(axis, up)), -dot(away, up)) * (spread * 0.5 / max(along, 1e-3)) + 0.5;
            if (PRECISE && isRich(frame) && frame->interior.beam != 0 && all(light.position == frame->lights[frame->interior.beam - 1].position)) color *= torchPattern(uv);
            color *= sampleMap(frame->materials[light.cookie].albedo, uv, 1.0).rgb;
        }
    }
    if (!INTERIOR && light.profile != NO_LAMP) {
        color *= profileStrength(frame, light.profile, away, decodeVertexNormal(light.axis), decodeVertexNormal(light.up));
    }
    return color;
}

#endif
