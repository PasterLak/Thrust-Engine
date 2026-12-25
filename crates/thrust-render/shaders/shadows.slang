#ifndef THRUST_SHADOWS
#define THRUST_SHADOWS

float compareMap(uint slot, float2 uv, float size, float depth) {
    float2 place = uv * size - 0.5;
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

float sunMap(Frame* frame, float3 position, float3 normal) {
    ShadowHead* head = frame->shadows;
    if (head == nullptr) return 1.0;
    for (uint i = 0; i < ROOF_VIEW; i++) {
        ShadowView view = head->views[i];
        float4 p = float4(position + (normal * 1.6 + frame->lightDirection * 0.6) * view.texel, 1.0);
        float2 local = float2(dot(view.rows[0], p), dot(view.rows[1], p));
        float edge = max(abs(local.x), abs(local.y));
        if (edge > 0.99) continue;
        float lit = compareMap(view.map, local * 0.5 + 0.5, 2.0 / (view.texel * view.scale), dot(view.rows[2], p));
        return i + 1 == ROOF_VIEW ? lerp(lit, 1.0, smoothstep(0.9, 0.99, edge)) : lit;
    }
    return 1.0;
}

#endif
