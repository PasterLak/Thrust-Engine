#ifndef THRUST_MIXING
#define THRUST_MIXING

float4 unpackColor(uint packed) {
    return float4((uint4(packed) >> uint4(0, 8, 16, 24)) & 255) / 255.0;
}

float4 mixColors(float4 from, float4 to, float share) {
    float alpha = lerp(from.a, to.a, share);
    return float4(lerp(from.rgb * from.a, to.rgb * to.a, share) / max(alpha, 1e-5), alpha);
}

#endif
