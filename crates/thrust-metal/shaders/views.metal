struct Lens {
    float4x4 matrix;
    int cascade;
};

static float2 upward(constant Frame& frame, float4 position) {
    return float2(position.x, frame.size.y - position.y);
}

static float4 reversed(constant Frame& frame, float4 position) {
    float exact = NEAR * (FAR - position.w) / (FAR - NEAR);
    position.z = frame.passing.x > 0.0 ? (position.w - position.z) * 0.5 : exact;
    return position;
}

static float4 seen(constant Frame& frame, float3 world) {
    return reversed(frame, frame.viewProjection * float4(world, 1.0));
}

static float4 shadowed(constant Frame& frame, constant Lens& lens, float3 world) {
    float4x4 matrix = lens.matrix;
    if (lens.cascade >= 0) matrix = frame.cascades[lens.cascade];
    float4 position = matrix * float4(world, 1.0);
    position.z = (position.z + position.w) * 0.5;
    return position;
}
