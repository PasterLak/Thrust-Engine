#ifndef THRUST_SHADOWS
#define THRUST_SHADOWS

static const uint SUN_CELLS = SUN_SIDE * SUN_SIDE;
static const uint SUN_ENTRIES = SUN_CELLS * SUN_LEVELS;
static const uint SUN_PAGES = 768;
static const uint2 SUN_GRID = uint2(32, 24);
static const uint SUN_MAPPED = 1u << 31;
static const uint SUN_READY = 1u << 30;
static const uint SUN_PAGE_MASK = 1023;
static const float SUN_PAGE = 128.0;
static const float SUN_BORDER = 4.0;
static const float SUN_INNER = SUN_PAGE - 2.0 * SUN_BORDER;
static const float SUN_TEXEL = 1.0 / SUN_INNER;
static const uint SUN_AIR_COARSER = 3;

float2 sunFlat(SunHead* sun, float3 position) {
    return float2(dot(sun->axes[0].xyz, position), dot(sun->axes[1].xyz, position));
}

float sunHeight(SunHead* sun, float3 position) {
    return dot(sun->axes[2], float4(position, 1.0));
}

float2 sunCell(SunHead* sun, float2 flat, uint level) {
    return flat / float(1u << level) + sun->offsets[level];
}

uint sunEntry(SunHead* sun, uint level, int2 cell) {
    int2 whole = (sun->first[level] + cell) & int(SUN_SIDE - 1);
    return level * SUN_CELLS + uint(whole.y) * SUN_SIDE + uint(whole.x);
}

int2 sunCellOf(SunHead* sun, uint entry) {
    int2 whole = int2(int(entry % SUN_SIDE), int(entry / SUN_SIDE % SUN_SIDE));
    return (whole - sun->first[entry / SUN_CELLS]) & int(SUN_SIDE - 1);
}

float2 sunCorner(uint page) {
    return float2(uint2(page % SUN_GRID.x, page / SUN_GRID.x)) * SUN_PAGE;
}

float sunCoarser(SunHead* sun) {
    static const uint EMPTY = 2;
    return sun->reset == EMPTY ? 0.0 : sun->coarser[sun->turn & 1];
}

uint sunLevel(Frame* frame, float3 position) {
    SunHead* sun = frame->sun;
    float texels = length(position - frame->eye) * sun->pixel / SUN_TEXEL;
    return uint(clamp(log2(max(texels, 1.0)) + sunCoarser(sun) + 0.5, 0.0, float(SUN_LEVELS - 1)));
}

float compareMap(uint slot, float2 place, float2 size, float depth) {
    place -= 0.5;
    float2 base = floor(place);
    float2 f = place - base;
    float4 across = float4(1.0 - f.x, 1.0, 1.0, f.x);
    float4 along = float4(1.0 - f.y, 1.0, 1.0, f.y);
    float sum = 0.0;
    for (int i = 0; i < 4; i++) {
        int2 corner = int2(i & 1, i >> 1) * 2;
        float4 stored = textures[slot].GatherRed(samplers[1], (base + float2(corner)) / size);
        float4 lit = float4(stored <= depth);
        float2 x = i % 2 == 0 ? across.xy : across.zw;
        float2 y = i < 2 ? along.xy : along.zw;
        sum += dot(lit, float4(x.x * y.y, x.y * y.y, x.y * y.x, x.x * y.x));
    }
    return sum / 9.0;
}

float sunMap(Frame* frame, float3 position, float3 normal, uint coarser = 0) {
    SunHead* sun = frame->sun;
    if (sun == nullptr) return 1.0;
    float2 flat = sunFlat(sun, position);
    for (uint level = min(sunLevel(frame, position) + coarser, SUN_LEVELS - 1); level < SUN_LEVELS; level++) {
        float2 local = sunCell(sun, flat, level);
        if (any(local < 0.0) || any(local >= float(SUN_SIDE))) continue;
        int2 cell = int2(local);
        uint entry = sun->entries[sunEntry(sun, level, cell)];
        if ((entry & SUN_READY) == 0) continue;
        float3 lifted = position + (normal * 1.5 + frame->lightDirection * 0.5) * (SUN_TEXEL * float(1u << level));
        float2 inside = (sunCell(sun, sunFlat(sun, lifted), level) - float2(cell)) * SUN_INNER + SUN_BORDER;
        float2 place = sunCorner(entry & SUN_PAGE_MASK) + inside;
        return compareMap(sun->atlas, place, float2(SUN_GRID) * SUN_PAGE, sunHeight(sun, lifted));
    }
    return 1.0;
}

#endif
