#ifndef THRUST_GROUND_LOOK
#define THRUST_GROUND_LOOK

float4 soilLook(Vertex vertex) {
    uint2 packed = asuint(vertex.uv);
    return float4(packed.x & 0xffff, packed.x >> 16, packed.y & 0xffff, packed.y >> 16) / 65535.0;
}

float soilCorner(int2 cell) {
    uint value = uint(cell.x) * 0x9E3779B1 ^ uint(cell.y) * 0x85EBCA77;
    value = (value ^ value >> 15) * 0x2C1B3C6D;
    value = (value ^ value >> 12) * 0x297A2D39;
    return float((value ^ value >> 15) >> 8) / 16777216.0;
}

float soilNoise(float2 p) {
    float2 low = floor(p);
    float2 f = p - low;
    f = f * f * (3.0 - 2.0 * f);
    int2 cell = int2(low);
    float2 sides = lerp(float2(soilCorner(cell), soilCorner(cell + int2(1, 0))), float2(soilCorner(cell + int2(0, 1)), soilCorner(cell + int2(1, 1))), f.y);
    return lerp(sides.x, sides.y, f.x);
}

float2 rippled(float2 place) {
    float middle = soilNoise(place);
    return float2(soilNoise(place + float2(0.35, 0.0)) - middle, soilNoise(place + float2(0.0, 0.35)) - middle);
}

static const uint SWELLS = 12;

float3 swell(float2 place, float time, float away) {
    float2 bent = place + (float2(soilNoise(place * 0.043), soilNoise(place * 0.043 + 71.0)) - 0.5) * 9.0;
    float3 found = float3(0.0);
    float wide = 23.0;
    for (uint index = 0; index < SWELLS; ++index) {
        float angle = 0.6 + sin(float(index) * 2.4) * 1.15;
        float2 way = float2(cos(angle), sin(angle));
        float rate = 6.2831853 / wide;
        float phase = dot(way, bent) * rate - sqrt(9.81 * rate) * time + float(index) * 1.9;
        float kept = 1.0 - smoothstep(0.15, 0.5, away * 0.004 / wide);
        float steep = 0.045;
        found.xy += way * (cos(phase) * exp(sin(phase) - 1.0) * 1.7 * steep * kept);
        found.z += steep * steep * 0.5 * (1.0 - kept);
        wide *= 0.69;
    }
    return found;
}

void shadeSoil(Frame* frame, Triangle triangle, float3 weights, float away, inout Surface surface) {
    float4 look = soilLook(triangle.a) * weights.x + soilLook(triangle.b) * weights.y + soilLook(triangle.c) * weights.z;
    float water = smoothstep(0.35, 0.65, look.a);
    float2 spot = surface.place.xz;
    float near = 1.0 - smoothstep(60.0, 500.0, away);
    float middle = 1.0 - smoothstep(900.0, 6000.0, away);
    float mottled = 1.0;
    float2 bumps = float2(0.0);
    if (middle > 0.0) {
        mottled += (soilNoise(spot * 0.09) + soilNoise(spot * 0.021) - 1.0) * 0.45 * middle;
        bumps += (rippled(spot * 0.23) * 0.4 + rippled(spot * 0.05) * 0.5) * middle;
    }
    if (near > 0.0) {
        mottled += (soilNoise(spot * 1.7) - 0.5) * 0.5 * near + (soilNoise(spot * 9.0) - 0.5) * 0.4 * near * near;
        bumps += (rippled(spot * 2.1) * 0.5 + rippled(spot * 8.0) * 0.4) * near;
    }
    float rough = 0.95;
    if (water > 0.0) {
        float3 waves = swell(spot, frame->time, away);
        bumps = lerp(bumps, waves.xy, water);
        rough = lerp(rough, sqrt(sqrt(0.0001 + waves.z * 2.0)), water);
    }
    surface.albedo = look.rgb * lerp(mottled, 1.0, water);
    surface.shading = normalize(surface.smooth - float3(bumps.x, 0.0, bumps.y));
    surface.roughness = rough;
    surface.metal = 0.0;
}

#endif
